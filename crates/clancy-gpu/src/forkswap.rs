//! [fork] The window's swap chain (all off by default), ported from larp-leapfrog (`LARP_FORK_SWAP_NATIVE`,
//! `LARP_FORK_TEARING`).
//!
//! clancy 1.7.1 already has what SWAP_NATIVE did in larp: the launcher's `screen_size = on` sets
//! `CLANCY_DISPLAY_SIZE=host` (`crate::dxgi::asked_display_size`), the swap chain is then the monitor's size and,
//! not oversized, allows tearing. So these switches only act where that is off:
//!
//! - `CLANCY_FORK_SWAP_NATIVE=1`: without `CLANCY_DISPLAY_SIZE`, the swap chain at the monitor's size (its own
//!   pixels) where the planes' size is larger and of the same shape (within 1 %). The picture is drawn to the buffer
//!   (the present's existing path for a picture of another size). Intel's XeSS FG generates at the swap chain's
//!   size, so it gets cheaper too; FSR FG generates at the picture's.
//! - `CLANCY_FORK_TEARING=1`: tearing allowed (where the system has it) even with a swap chain larger than the
//!   monitor (the host's check turns it off there: "No Signal on Alt+Enter" on a DSC monitor). Risky.
//!
//! With either, or `CLANCY_FORK_FG_PACE=1`, a line "fork swap" every 5 s: how long the title's Present took.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;

fn flag(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| v.trim() == "1")
}

/// `CLANCY_FORK_SWAP_NATIVE=1` (read once).
pub(crate) fn native() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = flag("CLANCY_FORK_SWAP_NATIVE");
        tracing::info!("fork: swap chain at the monitor's size (CLANCY_FORK_SWAP_NATIVE) on={on}");
        on
    })
}

/// `CLANCY_FORK_TEARING=1` (read once).
pub(crate) fn tearing() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = flag("CLANCY_FORK_TEARING");
        tracing::info!("fork: tearing even with a swap chain larger than the monitor (CLANCY_FORK_TEARING) on={on}");
        on
    })
}

/// The monitor of the title's window (the primary one if there is none yet), in its own pixels; asked once.
fn monitor(window: fn() -> Option<HWND>) -> Option<(u32, u32)> {
    static SIZE: OnceLock<Option<(u32, u32)>> = OnceLock::new();
    *SIZE.get_or_init(|| {
        use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow};
        #[link(name = "user32")]
        unsafe extern "system" {
            fn SetThreadDpiAwarenessContext(context: isize) -> isize;
        }
        /// `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2`.
        const PER_MONITOR: isize = -4;
        let hwnd = window().unwrap_or(HWND(std::ptr::null_mut()));
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        // SAFETY: plain queries; the thread's DPI awareness is put back.
        let known = unsafe {
            let was = SetThreadDpiAwarenessContext(PER_MONITOR);
            let known = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY), &mut mi).as_bool();
            if was != 0 {
                SetThreadDpiAwarenessContext(was);
            }
            known
        };
        let w = (mi.rcMonitor.right - mi.rcMonitor.left).max(0) as u32;
        let h = (mi.rcMonitor.bottom - mi.rcMonitor.top).max(0) as u32;
        (known && w != 0 && h != 0).then_some((w, h))
    })
}

/// The swap chain's size for a picture of `picture`: the monitor's with `CLANCY_FORK_SWAP_NATIVE=1` where the picture
/// is larger and of the same shape; else the picture's. `window`: the title's window, if any.
pub(crate) fn size(picture: (u32, u32), window: fn() -> Option<HWND>) -> (u32, u32) {
    if !native() {
        return picture;
    }
    let monitor = monitor(window);
    let (pw, ph) = picture;
    let chosen = match monitor {
        Some((mw, mh)) if pw != 0 && ph != 0 && (mw < pw || mh < ph) => {
            let (pa, ma) = (f64::from(pw) / f64::from(ph), f64::from(mw) / f64::from(mh));
            if (ma - pa).abs() / pa < 0.01 { (mw, mh) } else { picture }
        }
        _ => picture,
    };
    static SAID: Mutex<Option<((u32, u32), (u32, u32))>> = Mutex::new(None);
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    if *said != Some((picture, chosen)) {
        *said = Some((picture, chosen));
        tracing::info!(
            picture = format_args!("{pw}x{ph}"),
            monitor = ?monitor,
            swap_chain = format_args!("{}x{}", chosen.0, chosen.1),
            "fork swap: native size (CLANCY_FORK_SWAP_NATIVE): the swap chain {} (only where the picture is larger than \
             the monitor and of its shape)",
            if chosen == picture { "keeps the picture's size" } else { "takes the monitor's size" }
        );
    }
    chosen
}

/// The title's Present returned after `took`, on a swap chain of `size`, `torn` whether it allows tearing: the line
/// "fork swap" every 5 s.
pub(crate) fn host_presented(took: Duration, size: [u32; 2], torn: bool) {
    if !(native() || tearing() || crate::forkfgpace::on()) {
        return;
    }
    struct Meter {
        since: Option<Instant>,
        n: u64,
        us: u64,
        max: u64,
    }
    static METER: Mutex<Meter> = Mutex::new(Meter { since: None, n: 0, us: 0, max: 0 });
    let now = Instant::now();
    let took = took.as_micros() as u64;
    let mut m = METER.lock().unwrap_or_else(|e| e.into_inner());
    m.n += 1;
    m.us += took;
    m.max = m.max.max(took);
    let since = *m.since.get_or_insert(now);
    let seconds = now.duration_since(since).as_secs_f64();
    if seconds < 5.0 {
        return;
    }
    let (n, us, max) = (m.n, m.us, m.max);
    *m = Meter { since: Some(now), n: 0, us: 0, max: 0 };
    drop(m);
    tracing::info!(
        "fork swap: the title's Present took {:.2} ms mean, {:.1} longest, {:.1} a second; swap chain {}x{}, tearing {}",
        us as f64 / n as f64 / 1e3,
        max as f64 / 1e3,
        n as f64 / seconds,
        size[0],
        size[1],
        torn
    );
}
