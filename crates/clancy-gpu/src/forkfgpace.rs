//! [fork] Pacing of clancy's own frame generation pictures (`CLANCY_FORK_FG_PACE=1`, off by default), ported from
//! larp-leapfrog (`LARP_FORK_FG_PACE` v2; measured there with FSR FG 2x: larp's Present 20 -> 12 ms, generated
//! pictures let go 27.7/s -> 2.5/s, 23.5 -> 25.2 fps). Only FSR/DLSS generation through `crate::dlssfg`'s pacer:
//! not AMD's proxy swap chain (`crate::fsrfg`), not Intel's XeSS FG (`crate::xefg`, which paces itself), not
//! Streamline.
//!
//! What clancy 1.7.1 already does in that pacer (kept as it is): the steps start when the card has made the first
//! generated picture (`CLANCY_FG_PACE_MADE`), overdue generated pictures are skipped (`take_due`), and the title's
//! late picture is shown at the next frame BEFORE that frame is copied into ours (`catch_up` runs first), so the
//! order bug larp had (new real, generated, new real) does not happen here.
//!
//! What this adds, with the switch: (1) each picture waits at least 7/8 of a step (the moving average of the title's
//! frame time over the pictures per frame) after the last Present of ours STARTED, never past the next picture's own
//! time; a generated picture whose next one is already due is let go without its Present; a title picture still
//! waiting when the next frame comes is let go (shown there, it went right before that frame's first generated
//! picture: two Presents in one refresh); (2) the moving average takes a quarter of each new frame time (not a
//! half); (3) the last [`FINE`] of a wait is on a high resolution waitable timer
//! (`CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`; a plain one before Windows 10 1803), not on the condition variable's
//! millisecond timeout. A line "fork fg pace" every 5 s: the times between our Presents by bucket, the pictures
//! held for spacing, the timer's lateness and how long our Present took.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// The last part of a wait, on the high resolution timer.
pub(crate) const FINE: Duration = Duration::from_millis(2);

/// `CLANCY_FORK_FG_PACE=1` (read once).
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("CLANCY_FORK_FG_PACE").is_ok_and(|v| v.trim() == "1");
        tracing::info!(
            "fork: frame generation pacing (CLANCY_FORK_FG_PACE) on={on}: pictures at least 7/8 of a step apart from \
             the last Present of ours, step = moving average of the title's frame time / pictures a frame, last {} ms \
             on a high resolution timer; counters in the lines \"fork fg pace\"",
            FINE.as_millis()
        );
        on
    })
}

struct State {
    /// When the last Present of ours returned.
    last: Option<Instant>,
    /// When the last Present of ours started.
    start: Option<Instant>,
    /// Generated pictures let go unshown (the next one was due), title pictures let go at the next frame.
    skipped: u64,
    late_kept: u64,
    logged: Option<Instant>,
    /// Times between our Presents (us), since the last line.
    gaps: Vec<u32>,
    /// The due time last held back (counted once).
    held_for: Option<Instant>,
    held: u64,
    held_us: u64,
    held_max_us: u64,
    timer_waits: u64,
    late_us: u64,
    late_max_us: u64,
    presents: u64,
    present_us: u64,
    present_max_us: u64,
    interval_us: u64,
    gap_us: u64,
}

static STATE: Mutex<State> = Mutex::new(State {
    last: None,
    start: None,
    skipped: 0,
    late_kept: 0,
    logged: None,
    gaps: Vec::new(),
    held_for: None,
    held: 0,
    held_us: 0,
    held_max_us: 0,
    timer_waits: 0,
    late_us: 0,
    late_max_us: 0,
    presents: 0,
    present_us: 0,
    present_max_us: 0,
    interval_us: 0,
    gap_us: 0,
});

/// Whether the timer made was a high resolution one (for the line).
static HIGH_RESOLUTION: AtomicBool = AtomicBool::new(false);

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// When a picture due `at` may be shown: not before 7/8 of a step after the last Present of ours started, the step
/// being `interval` (the title's frame time, a moving average) over the `each + 1` pictures of a frame, and never
/// after `limit` (the next picture's time). Held: the time added past both `at` and `now`, once per picture.
pub(crate) fn due(at: Instant, now: Instant, interval: Duration, each: u32, limit: Option<Instant>) -> Instant {
    let gap = (interval / (each + 1)).mul_f32(0.875).min(Duration::from_millis(50));
    let mut s = state();
    s.interval_us = interval.as_micros() as u64;
    s.gap_us = gap.as_micros() as u64;
    let Some(start) = s.start else { return at };
    let earliest = limit.map_or(start + gap, |limit| (start + gap).min(limit));
    if earliest <= at {
        return at;
    }
    let from = if at > now { at } else { now };
    if earliest > from && s.held_for != Some(at) {
        s.held_for = Some(at);
        let us = earliest.duration_since(from).as_micros() as u64;
        s.held += 1;
        s.held_us += us;
        s.held_max_us = s.held_max_us.max(us);
    }
    earliest
}

/// Waits until `at` (at most [`FINE`] away) on the high resolution timer, else sleeps.
pub(crate) fn wait_until(at: Instant) {
    let now = Instant::now();
    if at <= now {
        return;
    }
    let left = at - now;
    if !timer_wait(left) {
        std::thread::sleep(left);
    }
    let late = Instant::now().saturating_duration_since(at).as_micros() as u64;
    let mut s = state();
    s.timer_waits += 1;
    s.late_us += late;
    s.late_max_us = s.late_max_us.max(late);
}

#[cfg(windows)]
fn timer_wait(left: Duration) -> bool {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateWaitableTimerExW(attributes: *const c_void, name: *const u16, flags: u32, access: u32) -> *mut c_void;
        fn SetWaitableTimer(
            timer: *mut c_void,
            due: *const i64,
            period: i32,
            routine: *const c_void,
            argument: *const c_void,
            resume: i32,
        ) -> i32;
        fn WaitForSingleObject(handle: *mut c_void, milliseconds: u32) -> u32;
    }
    const CREATE_WAITABLE_TIMER_HIGH_RESOLUTION: u32 = 0x2;
    const TIMER_ALL_ACCESS: u32 = 0x001F_0003;
    thread_local! {
        // The pacing thread's timer, kept for the thread's life (the pacer never ends).
        static TIMER: usize = {
            // SAFETY: plain object creation, no attributes and no name.
            let mut made = unsafe {
                CreateWaitableTimerExW(std::ptr::null(), std::ptr::null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS)
            };
            if made.is_null() {
                // SAFETY: as above (a plain timer: Windows before 10 1803).
                made = unsafe { CreateWaitableTimerExW(std::ptr::null(), std::ptr::null(), 0, TIMER_ALL_ACCESS) };
            } else {
                HIGH_RESOLUTION.store(true, Relaxed);
            }
            made as usize
        };
    }
    let timer = TIMER.with(|t| *t) as *mut c_void;
    if timer.is_null() {
        return false;
    }
    // Relative, in 100 ns units.
    let due: i64 = -((left.as_nanos() / 100).clamp(1, i64::MAX as u128) as i64);
    // SAFETY: our timer; no completion routine.
    unsafe {
        if SetWaitableTimer(timer, &due, 0, std::ptr::null(), std::ptr::null(), 0) == 0 {
            return false;
        }
        WaitForSingleObject(timer, 1000) == 0
    }
}

#[cfg(not(windows))]
fn timer_wait(_left: Duration) -> bool {
    false
}

/// A Present of ours returned, having taken `took`: the time since the last one, and the line every 5 s.
pub(crate) fn presented(took: Duration) {
    if !on() {
        return;
    }
    let now = Instant::now();
    let mut s = state();
    s.start = Some(now.checked_sub(took).unwrap_or(now));
    if let Some(last) = s.last.replace(now) {
        let us = now.duration_since(last).as_micros().min(u128::from(u32::MAX)) as u32;
        // A pause (a menu, a loading screen): not a step between pictures.
        if us < 250_000 {
            s.gaps.push(us);
        }
    }
    let took = took.as_micros() as u64;
    s.presents += 1;
    s.present_us += took;
    s.present_max_us = s.present_max_us.max(took);
    let Some(logged) = s.logged else {
        s.logged = Some(now);
        return;
    };
    if now.duration_since(logged) < Duration::from_secs(5) {
        return;
    }
    let seconds = now.duration_since(logged).as_secs_f64();
    s.logged = Some(now);
    let mut gaps = std::mem::take(&mut s.gaps);
    let taken = (
        std::mem::take(&mut s.held),
        std::mem::take(&mut s.held_us),
        std::mem::take(&mut s.held_max_us),
        std::mem::take(&mut s.timer_waits),
        std::mem::take(&mut s.late_us),
        std::mem::take(&mut s.late_max_us),
        std::mem::take(&mut s.presents),
        std::mem::take(&mut s.present_us),
        std::mem::take(&mut s.present_max_us),
        s.interval_us,
        s.gap_us,
    );
    let (skipped, late_kept) = (std::mem::take(&mut s.skipped), std::mem::take(&mut s.late_kept));
    drop(s);
    let (held, held_us, held_max, waits, late_us, late_max, presents, present_us, present_max, interval, gap) = taken;
    if gaps.is_empty() {
        return;
    }
    gaps.sort_unstable();
    let median = f64::from(gaps[(gaps.len() - 1) / 2]) / 1e3;
    let within = |from: u32, to: u32| gaps.iter().filter(|&&t| t >= from * 1000 && t < to * 1000).count();
    let mean = |total: u64, n: u64| if n == 0 { 0.0 } else { total as f64 / n as f64 / 1e3 };
    tracing::info!(
        "fork fg pace: {:.1} Presents of ours a second; between them median {:.1} ms, by bucket <8 ms {}, 8-14 {}, \
         14-20 {}, 20-28 {}, 28-40 {}, >=40 {} (of {}); {} held for spacing, {:.2} ms mean, {:.1} longest; {} timer \
         waits ({}), woke {:.3} ms late mean, {:.3} longest; our Present took {:.2} ms mean, {:.1} longest; frame time \
         (moving average) {:.1} ms, least gap {:.1} ms; let go unshown: {} generated (next one due), {} title pictures \
         (next frame came)",
        presents as f64 / seconds,
        median,
        within(0, 8),
        within(8, 14),
        within(14, 20),
        within(20, 28),
        within(28, 40),
        within(40, u32::MAX / 1000),
        gaps.len(),
        held,
        mean(held_us, held),
        held_max as f64 / 1e3,
        waits,
        if HIGH_RESOLUTION.load(Relaxed) { "high resolution" } else { "plain or none" },
        mean(late_us, waits),
        late_max as f64 / 1e3,
        mean(present_us, presents),
        present_max as f64 / 1e3,
        interval as f64 / 1e3,
        gap as f64 / 1e3,
        skipped,
        late_kept,
    );
}

/// `n` generated pictures let go unshown: the next one was due already.
pub(crate) fn note_skipped(n: u64) {
    if on() {
        state().skipped += n;
    }
}

/// A title picture still waiting at the title's next frame, let go.
pub(crate) fn note_late_kept() {
    state().late_kept += 1;
}
