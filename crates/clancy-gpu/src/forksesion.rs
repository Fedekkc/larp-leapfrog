//! [fork] Long sessions (frente "sesión larga", docs/LEAD_SESION.md). Two switches, both off by default:
//!
//! - `CLANCY_FORK_SESSION_PROBE=1`: a line "fork session probe" a minute with what the session watch
//!   (`crate::sessionwatch`) does not say and the degradation's hypotheses need: the world's frame time
//!   per 1000 draws (a figure comparable between scenes of different weight), the GPU work a frame that
//!   is not draws (dispatches, the title's barriers, ray-tracing builds, updates and top-level builds),
//!   the ray-tracing structures alive, the card's clock against its top clock, memory clock,
//!   temperature against the driver's warning point, fan and power (the graphics kernel's
//!   `D3DKMTQueryAdapterInfo`, as the performance panel reads them: no vendor library), and the
//!   process's commit, working set and handles. Costs: one atomic add per title barrier call, and a
//!   few queries once a minute. Since 2.4.0 the line also carries H1's part (`crate::forkh1`): copies of
//!   title memory by place (card or PC) and the bytes asked of each a frame, `may_place`'s refusals,
//!   and the graphics kernel's (VidMM's) figures of the process; the asks by place cost one atomic
//!   swap per copy and frame while the probe is on.
//! - `CLANCY_FORK_PAUSE_CAP=<fps>` (10 to 240; 0 or unset: off): after [`PAUSE_AFTER`] of frames with
//!   under [`PAUSE_DRAWS`] draws (a pause menu, a load, the start menu), the title's presents are held
//!   to that rate; the first frame with more draws lifts it. Logs of 1.8.2 show the pause menu at
//!   60 fps keeping the card ~73% busy for 40 minutes at a time; at 30 the card rests (heat, power)
//!   between stretches of play. Nothing of the card's memory or of the title's is touched: it only
//!   waits before the present, as a frame limiter does.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Draws a frame under which a frame counts as a pause for the cap.
const PAUSE_DRAWS: u64 = 500;
/// Time of such frames in a row before the cap holds.
const PAUSE_AFTER: Duration = Duration::from_secs(5);
/// The longest wait a present is held.
const LONGEST_WAIT: Duration = Duration::from_millis(100);
/// Draws a frame from which a second counts as the world (as `crate::sessionwatch`).
const WORLD_DRAWS: f64 = 1000.0;
/// Seconds between two probe lines.
const EVERY: f64 = 60.0;

/// [fork] Whether the last second drew the world ([`WORLD_DRAWS`] a frame or more).
static IN_WORLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// [fork] Whether the last second drew the world (not a menu, a load or the pause), for the
/// budget guard (`crate::forkguard`); kept whatever the probe's switch.
pub(crate) fn in_world() -> bool {
    IN_WORLD.load(Relaxed)
}

/// The title's barrier calls' barriers since the last probe line.
static BARRIERS: AtomicU64 = AtomicU64::new(0);
/// Presents held by the cap, and their ms, since the last probe line (and in all).
static CAPPED: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

pub(crate) fn probe_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("CLANCY_FORK_SESSION_PROBE").is_ok_and(|v| v.trim() == "1");
        tracing::info!(
            "fork: long session probe (CLANCY_FORK_SESSION_PROBE) on={on}: a line \"fork session probe\" a minute \
             (world ms a frame per 1000 draws, dispatches, barriers, ray tracing, the card's clock and temperature, \
             the process's memory and handles)"
        );
        on
    })
}

/// The cap's rate from `CLANCY_FORK_PAUSE_CAP`'s value.
fn cap_from(value: Option<&str>) -> Option<f64> {
    let fps: f64 = value?.trim().parse().ok()?;
    (fps > 0.0).then(|| fps.clamp(10.0, 240.0))
}

fn pause_cap() -> Option<f64> {
    static CAP: OnceLock<Option<f64>> = OnceLock::new();
    *CAP.get_or_init(|| {
        let cap = cap_from(std::env::var("CLANCY_FORK_PAUSE_CAP").ok().as_deref());
        tracing::info!(
            "fork: frame cap in pauses (CLANCY_FORK_PAUSE_CAP) {}",
            cap.map_or_else(
                || "off".to_owned(),
                |c| format!(
                    "on at {c:.0} fps after {} s of frames under {PAUSE_DRAWS} draws",
                    PAUSE_AFTER.as_secs()
                )
            )
        );
        cap
    })
}

/// The title's barrier call with `count` barriers (`crate::list`).
pub(crate) fn barriers(count: u32) {
    if probe_on() {
        BARRIERS.fetch_add(u64::from(count), Relaxed);
    }
}

/// The cap's state between presents.
#[derive(Default)]
struct Cap {
    drawn: u64,
    /// Since when the frames have had under [`PAUSE_DRAWS`] draws.
    low_since: Option<Instant>,
    last: Option<Instant>,
}

impl Cap {
    /// The wait before this present: `draws` since the last one, at `now`.
    fn wait(&mut self, draws: u64, now: Instant, fps: f64) -> Option<Duration> {
        if draws >= PAUSE_DRAWS {
            self.low_since = None;
            return None;
        }
        let since = *self.low_since.get_or_insert(now);
        if now.duration_since(since) < PAUSE_AFTER {
            return None;
        }
        let due = self.last? + Duration::from_secs_f64(1.0 / fps);
        (due > now).then(|| (due - now).min(LONGEST_WAIT))
    }
}

/// The title's present (`crate::queue`), before anything of it runs.
pub(crate) fn presented() {
    // [2.7.0] The purge's key (`crate::forkpurge`, `CLANCY_FORK_PURGE=1`): read at most every 50 ms.
    crate::forkpurge::presented();
    let Some(fps) = pause_cap() else { return };
    static CAP: Mutex<Option<Cap>> = Mutex::new(None);
    let drawn = crate::draw::drawn();
    let wait = {
        let mut cap = CAP.lock().unwrap_or_else(|e| e.into_inner());
        let cap = cap.get_or_insert_with(Cap::default);
        let draws = drawn.saturating_sub(std::mem::replace(&mut cap.drawn, drawn));
        cap.wait(draws, Instant::now(), fps)
    };
    if let Some(wait) = wait {
        std::thread::sleep(wait);
        CAPPED[0].fetch_add(1, Relaxed);
        CAPPED[1].fetch_add(wait.as_micros() as u64, Relaxed);
        CAPPED[2].fetch_add(1, Relaxed);
    }
    if let Some(cap) = CAP.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        cap.last = Some(Instant::now());
    }
}

/// The probe's minute being gathered.
#[derive(Default)]
struct Probe {
    secs: f64,
    frames: f64,
    world_secs: f64,
    world_frames: f64,
    world_gpu_ms: f64,
    world_draws: f64,
    minutes: u32,
    dispatched: u64,
    rt: [u64; 3],
}

/// The minute's figures read by [`line`].
struct Figures {
    dispatches: u64,
    barriers: u64,
    rt: [u64; 5],
    card: Option<crate::overlay::ForkCard>,
    process: [u64; 3],
    capped: [u64; 3],
}

fn opt(v: Option<f32>, unit: &str) -> String {
    v.map_or_else(|| "?".to_owned(), |v| format!("{v:.0}{unit}"))
}

/// The minute's line from the gathered seconds and the figures.
fn line(p: &Probe, f: &Figures, rt_before: [u64; 3]) -> String {
    let per = |v: u64| {
        if p.frames > 0.0 {
            v as f64 / p.frames
        } else {
            0.0
        }
    };
    let world = if p.world_frames > 0.0 {
        let ms = p.world_secs * 1000.0 / p.world_frames;
        let draws = p.world_draws / p.world_frames;
        format!(
            "in the world {:.0} s: {:.1} fps, {ms:.1} ms a frame, {:.1} ms waiting for the GPU, {draws:.0} draws a frame, \
             {:.2} ms a frame per 1000 draws",
            p.world_secs,
            p.world_frames / p.world_secs.max(1e-9),
            p.world_gpu_ms / p.world_frames,
            if draws > 0.0 {
                ms * 1000.0 / draws
            } else {
                0.0
            },
        )
    } else {
        "no second in the world".to_owned()
    };
    let card = f.card.map_or_else(
        || "card figures unknown".to_owned(),
        |c| {
            format!(
                "card: clock {} of {} MHz, memory {} MHz, {} (warning at {}), fan {}, power {}",
                opt(c.mhz, ""),
                opt(c.max_mhz, ""),
                opt(c.vram_mhz, ""),
                opt(c.celsius, " C"),
                opt(c.warning_celsius, " C"),
                c.fan_rpm
                    .map_or_else(|| "?".to_owned(), |r| format!("{r} rpm")),
                opt(c.power, "%"),
            )
        },
    );
    format!(
        "fork session probe (CLANCY_FORK_SESSION_PROBE): minute {}: {world}; per frame (all {:.0} frames): {:.0} \
         dispatches, {:.0} title barriers, ray tracing {:.2} builds {:.2} updates {:.2} top-level builds; ray-tracing \
         structures alive {} ({} MB); {card}; process: commit {} MB, working set {} MB, handles {}; pause cap: {} \
         presents held {} ms (in all {})",
        p.minutes,
        p.frames,
        per(f.dispatches),
        per(f.barriers),
        per(f.rt[0].saturating_sub(rt_before[0])),
        per(f.rt[1].saturating_sub(rt_before[1])),
        per(f.rt[2].saturating_sub(rt_before[2])),
        f.rt[3],
        f.rt[4] >> 20,
        f.process[0] >> 20,
        f.process[1] >> 20,
        f.process[2],
        f.capped[0],
        f.capped[1] / 1000,
        f.capped[2],
    )
}

/// The process's commit, working set and handles.
fn process() -> [u64; 3] {
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};
    let mut c = PROCESS_MEMORY_COUNTERS {
        cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    let mut handles = 0u32;
    // SAFETY: our own process, a sized structure and a writable count.
    unsafe {
        K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb);
        GetProcessHandleCount(GetCurrentProcess(), &mut handles);
    }
    [
        c.PagefileUsage as u64,
        c.WorkingSetSize as u64,
        u64::from(handles),
    ]
}

/// Once a second, from the frame line (`crate::host`): its seconds, frames, ms a frame waiting for
/// the card and draws a frame.
pub(crate) fn second(secs: f64, frames: f64, gpu_ms: f64, draws: f64) {
    // [fork] For the budget guard (`crate::forkguard`): whether this second drew the world.
    IN_WORLD.store(draws >= WORLD_DRAWS, Relaxed);
    // [2.7.0] The purge (`crate::forkpurge`): its seconds, a press or the automatic trigger, its reports.
    crate::forkpurge::second(secs, frames, draws);
    if !probe_on() {
        return;
    }
    static PROBE: Mutex<Option<Probe>> = Mutex::new(None);
    let mut slot = PROBE.lock().unwrap_or_else(|e| e.into_inner());
    let p = slot.get_or_insert_with(|| {
        let rt = crate::rt::fork_counts();
        Probe {
            dispatched: crate::draw::dispatched(),
            rt: [rt[0], rt[1], rt[2]],
            ..Probe::default()
        }
    });
    p.secs += secs;
    p.frames += frames;
    if draws >= WORLD_DRAWS {
        p.world_secs += secs;
        p.world_frames += frames;
        p.world_gpu_ms += gpu_ms * frames;
        p.world_draws += draws * frames;
    }
    if p.secs < EVERY {
        return;
    }
    p.minutes += 1;
    let dispatched = crate::draw::dispatched();
    let rt = crate::rt::fork_counts();
    let figures = Figures {
        dispatches: dispatched.saturating_sub(p.dispatched),
        barriers: BARRIERS.swap(0, Relaxed),
        rt,
        card: crate::overlay::fork_card(),
        process: process(),
        capped: [
            CAPPED[0].swap(0, Relaxed),
            CAPPED[1].swap(0, Relaxed),
            CAPPED[2].load(Relaxed),
        ],
    };
    let text = line(p, &figures, p.rt);
    let frames = p.frames;
    *p = Probe {
        minutes: p.minutes,
        dispatched,
        rt: [rt[0], rt[1], rt[2]],
        ..Probe::default()
    };
    drop(slot);
    // [fork] H1 (`crate::forkh1`, docs/H1.md): copies of title memory by place and VidMM's figures,
    // gathered with no lock of the probe held.
    let h1 = crate::forkh1::probe_part(frames);
    // [fork] The budget guard's state and what each lever gave back (empty while it is off).
    let guard = crate::forkguard::probe_part();
    // [2.7.0] The purge's count (empty while it is off).
    let purge = crate::forkpurge::probe_part();
    // [2.8.0] Where the card's memory sits (`crate::forkmem`, docs/ETAPA1.md).
    let mem28 = crate::forkmem::probe_part();
    tracing::info!("{text}; {h1}{guard}{purge}{mem28}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cap_reads_its_rate_and_is_off_otherwise() {
        assert_eq!(cap_from(None), None);
        assert_eq!(cap_from(Some("0")), None);
        assert_eq!(cap_from(Some("off")), None);
        assert_eq!(cap_from(Some(" 30 ")), Some(30.0));
        assert_eq!(cap_from(Some("5")), Some(10.0));
        assert_eq!(cap_from(Some("1000")), Some(240.0));
    }

    #[test]
    fn the_cap_holds_only_after_a_long_stretch_of_few_draws_and_lets_go_at_once() {
        let t0 = Instant::now();
        let mut cap = Cap {
            last: Some(t0),
            ..Cap::default()
        };
        // Few draws, but not yet for PAUSE_AFTER.
        assert_eq!(cap.wait(100, t0, 30.0), None);
        let t = t0 + Duration::from_secs(4);
        cap.last = Some(t);
        assert_eq!(cap.wait(100, t + Duration::from_millis(16), 30.0), None);
        // Past it: the present waits to 1/30 s after the last.
        let t = t0 + Duration::from_secs(6);
        cap.last = Some(t);
        let w = cap
            .wait(100, t + Duration::from_millis(16), 30.0)
            .expect("held");
        assert!(
            w > Duration::from_millis(16) && w < Duration::from_millis(18),
            "{w:?}"
        );
        // A frame of the world: no wait, and the stretch starts again.
        assert_eq!(cap.wait(4000, t + Duration::from_millis(40), 30.0), None);
        assert_eq!(cap.wait(100, t + Duration::from_millis(80), 30.0), None);
        // A present already late is not held.
        let mut cap = Cap {
            last: Some(t0),
            low_since: Some(t0),
            ..Cap::default()
        };
        assert_eq!(cap.wait(10, t0 + Duration::from_secs(10), 30.0), None);
    }

    #[test]
    fn the_line_says_the_world_per_1000_draws_and_the_rates_per_frame() {
        let p = Probe {
            secs: 60.0,
            frames: 1200.0,
            world_secs: 50.0,
            world_frames: 1000.0,
            world_gpu_ms: 12_000.0,
            world_draws: 4_000_000.0,
            minutes: 7,
            ..Probe::default()
        };
        let f = Figures {
            dispatches: 120_000,
            barriers: 240_000,
            rt: [1200, 2400, 1300, 50, 300 << 20],
            card: None,
            process: [9000 << 20, 7000 << 20, 4321],
            capped: [0, 0, 0],
        };
        let l = line(&p, &f, [0, 0, 100]);
        assert!(
            l.contains("minute 7: in the world 50 s: 20.0 fps, 50.0 ms a frame, 12.0 ms waiting"),
            "{l}"
        );
        assert!(
            l.contains("4000 draws a frame, 12.50 ms a frame per 1000 draws"),
            "{l}"
        );
        assert!(l.contains("100 dispatches, 200 title barriers, ray tracing 1.00 builds 2.00 updates 1.00 top-level"), "{l}");
        assert!(l.contains("alive 50 (300 MB); card figures unknown; process: commit 9000 MB, working set 7000 MB, handles 4321"), "{l}");
    }
}
