//! Diagnostics: switches that change while the title runs, so that one run
//! measures both sides in the same scene. `CLANCY_AB=<seconds>,<switch>[,<switch>..]`:
//! every so many seconds, at a present, the next phase begins; switch number
//! n is on in the phases whose number has bit n, so that all combinations
//! come one after another, again and again. Each phase's frame times are
//! logged at its end (the frames of its first second left out). A switch
//! named here does not go by its own variable any more.
//!
//! [fork] Ported from larp-leapfrog's `forkab` (`LARP_AB`): `CLANCY_AB` is also
//! read from `bin\clancy-fork.env` (`apps/clancy` `fork_env.rs`); each fps line
//! gets ` | A/B side A bits 0` (the letter is the bits' number from A on: one
//! switch, A = off, B = on) or ` | A/B side mixed` when a phase turned within
//! the line's window; the phase lines carry their side and the process's
//! processor time a frame. `tools/bench_resumen.py` reads both. An entry may
//! be a bundle `CLANCY_A+CLANCY_B` (one bit). Only switches read through
//! [`Switch`] or [`pick`] (`clancy_gpu::switched`) change while the title runs;
//! `CLANCY_FORK_AB_NOOP` changes nothing and measures the measurement's noise.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

/// The most switches: 256 combinations.
const MOST: usize = 8;

/// [fork] The switches known to be read at each ask (through [`Switch`] or
/// [`pick`]); any other name is warned about once, as its sides may compare
/// the title with itself.
const HOT: &[&str] = &["CLANCY_FORK_AB_NOOP"];

struct Asked {
    seconds: f64,
    switches: Vec<String>,
}

fn parse(text: &str) -> Option<Asked> {
    let mut parts = text.split(',').map(str::trim);
    let seconds = parts.next()?.parse::<f64>().ok().filter(|s| *s > 1.0)?;
    let switches: Vec<String> = parts.filter(|s| !s.is_empty()).map(str::to_string).collect();
    (!switches.is_empty() && switches.len() <= MOST).then_some(Asked { seconds, switches })
}

fn asked() -> Option<&'static Asked> {
    static ASKED: OnceLock<Option<Asked>> = OnceLock::new();
    ASKED.get_or_init(|| parse(&std::env::var("CLANCY_AB").ok()?)).as_ref()
}

/// [fork] Whether CLANCY_AB is set and well formed.
pub(crate) fn active() -> bool {
    asked().is_some()
}

/// [fork] The parts of an entry: itself, or a bundle's (`CLANCY_A+CLANCY_B`, one bit).
fn parts(entry: &str) -> impl Iterator<Item = &str> {
    entry.split('+').map(str::trim).filter(|p| !p.is_empty())
}

/// [fork] The lines about CLANCY_AB, once, at the first present (the log is
/// up by then).
fn announce() {
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| {
        let Ok(text) = std::env::var("CLANCY_AB") else {
            return;
        };
        let Some(asked) = asked() else {
            tracing::warn!(
                "fork A/B: CLANCY_AB={text} is not <seconds>,<switch>[,..] (seconds above 1, 1 to {MOST} \
                 switches); no switch changes"
            );
            return;
        };
        tracing::info!(
            "fork A/B: CLANCY_AB={text}: every {} s at a present the next phase; phase 0 (side A) has every \
             switch off; the fps lines say their side",
            asked.seconds
        );
        if NOOP.wanted() {
            tracing::info!("fork A/B: CLANCY_FORK_AB_NOOP changes nothing: its sides must differ by noise alone");
        }
        for name in asked.switches.iter().flat_map(|e| parts(e)) {
            if !HOT.contains(&name) {
                tracing::warn!(
                    "fork A/B: {name} changes while the title runs only where its code asks crate::ab or \
                     clancy_gpu::switched; read once, its sides compare the title with itself"
                );
            }
        }
    });
}

/// The switches that are on now, a bit each.
static BITS: AtomicU32 = AtomicU32::new(0);
/// [fork] The phase under way (its number).
static PHASE_NUMBER: AtomicU64 = AtomicU64::new(0);

/// The switches that are on now, a bit each (for the metrics' lines).
pub(crate) fn bits() -> u32 {
    BITS.load(Relaxed)
}

/// Whether `switch` is on now, if it is one of those that change.
pub(crate) fn pick(switch: &str) -> Option<bool> {
    bit(switch).map(on)
}

/// The number of `switch` among those that change (alone or in a bundle).
pub(crate) fn bit(switch: &str) -> Option<u32> {
    Some(asked()?.switches.iter().position(|e| parts(e).any(|p| p == switch))? as u32)
}

/// Whether the switch of that number is on now.
pub(crate) fn on(bit: u32) -> bool {
    BITS.load(Relaxed) >> bit & 1 != 0
}

/// [fork] A switch: its variable (`1` = on), read once, unless CLANCY_AB
/// names it; then the phase's bit, read at each ask (one load).
pub(crate) struct Switch {
    name: &'static str,
    env: OnceLock<bool>,
    bit: OnceLock<Option<u32>>,
}

impl Switch {
    pub(crate) const fn new(name: &'static str) -> Self {
        Switch { name, env: OnceLock::new(), bit: OnceLock::new() }
    }

    fn env(&self) -> bool {
        *self.env.get_or_init(|| std::env::var(self.name).is_ok_and(|v| v.trim() == "1"))
    }

    /// Whether it is on now.
    #[inline]
    #[allow(dead_code, reason = "for the fork's switches that read it at each frame")]
    pub(crate) fn on(&self) -> bool {
        match *self.bit.get_or_init(|| bit(self.name)) {
            Some(b) => on(b),
            None => self.env(),
        }
    }

    /// Whether it can be on at some point of the run.
    pub(crate) fn wanted(&self) -> bool {
        self.bit.get_or_init(|| bit(self.name)).is_some() || self.env()
    }
}

/// [fork] `CLANCY_FORK_AB_NOOP`: changes nothing; `CLANCY_AB=30,CLANCY_FORK_AB_NOOP`
/// measures the noise of the measurement itself (its effect must be 0 within
/// its error).
static NOOP: Switch = Switch::new("CLANCY_FORK_AB_NOOP");

/// [fork] The side of `bits`: A for 0, B for 1, ...
fn side(bits: u32) -> char {
    char::from(b'A' + bits.min(25) as u8)
}

/// [fork] The mark of a line that covers the phases from `from` to now:
/// ` | A/B side B bits 1`, ` | A/B side mixed`, or nothing without CLANCY_AB.
fn mark_since(from: u64) -> String {
    if !active() {
        return String::new();
    }
    if from != PHASE_NUMBER.load(Relaxed) {
        return " | A/B side mixed".to_owned();
    }
    let bits = bits();
    format!(" | A/B side {} bits {bits}", side(bits))
}

/// [fork] The fps line's mark (`crate::host`): the phase at the last fps line
/// against the phase now.
pub(crate) fn fps_mark() -> String {
    static LAST: AtomicU64 = AtomicU64::new(0);
    if !active() {
        return String::new();
    }
    let now = PHASE_NUMBER.load(Relaxed);
    mark_since(LAST.swap(now, Relaxed))
}

/// [fork] The process's processor time (user + kernel), microseconds.
fn process_cpu() -> u64 {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: our own process and four valid out pointers.
    let ok = unsafe { GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut kernel, &mut user) };
    if ok == 0 {
        return 0;
    }
    let micros = |t: FILETIME| ((u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)) / 10;
    micros(user) + micros(kernel)
}

/// What the run has seen of the phase under way.
struct Phase {
    started: std::time::Instant,
    number: u64,
    began: std::time::Instant,
    last: std::time::Instant,
    drawn: u64,
    frames: Vec<f32>,
    draws: u64,
    /// [fork] The process's processor time when the phase's frames began to count.
    cpu: Option<u64>,
}

/// The frames' mean, median and nine tenths.
fn summary(frames: &mut [f32]) -> (f32, f32, f32) {
    if frames.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    let mean = frames.iter().sum::<f32>() / frames.len() as f32;
    frames.sort_by(f32::total_cmp);
    (mean, frames[frames.len() / 2], frames[frames.len() * 9 / 10])
}

/// The title's present ends on this thread. `change`: called when another
/// phase begins, before any switch changes, with what `switch` is and what it
/// will be.
pub(crate) fn presented(change: impl Fn(&str, bool, bool)) {
    announce();
    let Some(asked) = asked() else {
        return;
    };
    static PHASE: Mutex<Option<Phase>> = Mutex::new(None);
    let now = std::time::Instant::now();
    let drawn = crate::draw::drawn();
    let mut phase = PHASE.lock().unwrap_or_else(|e| e.into_inner());
    let p = phase.get_or_insert_with(|| Phase {
        started: now,
        number: 0,
        began: now,
        last: now,
        drawn,
        frames: Vec::new(),
        draws: 0,
        cpu: None,
    });
    if (now - p.began).as_secs_f64() > 1.0 {
        if p.cpu.is_none() {
            p.cpu = Some(process_cpu());
        } else {
            p.frames.push((now - p.last).as_secs_f32() * 1000.0);
            p.draws += drawn.saturating_sub(p.drawn);
        }
    }
    (p.last, p.drawn) = (now, drawn);
    let number = ((now - p.started).as_secs_f64() / asked.seconds) as u64;
    if number == p.number {
        return;
    }
    let bits = |number: u64| (number % (1 << asked.switches.len())) as u32;
    let (was, will) = (bits(p.number), bits(number));
    let wall_ms: f32 = p.frames.iter().sum();
    let count = p.frames.len();
    let (mean, median, most) = summary(&mut p.frames);
    let on: Vec<&str> = asked.switches.iter().enumerate().filter(|(n, _)| was >> n & 1 != 0).map(|(_, s)| s.as_str()).collect();
    let cpu_ms = p.cpu.map_or(0.0, |at| process_cpu().saturating_sub(at) as f64 / 1000.0);
    let f = count.max(1) as f64;
    tracing::info!(
        "A/B phase {} side {} bits {was} on [{}]: {count} frames, mean {mean:.1} ms, median {median:.1}, p90 {most:.1}, \
         {:.0} draws a frame; processor {:.1} ms a frame ({:.2} threads busy)",
        p.number,
        side(was),
        on.join(" "),
        p.draws as f64 / f,
        cpu_ms / f,
        cpu_ms / f64::from(wall_ms.max(1.0)),
    );
    for (n, switch) in asked.switches.iter().enumerate() {
        change(switch, was >> n & 1 != 0, will >> n & 1 != 0);
    }
    BITS.store(will, Relaxed);
    PHASE_NUMBER.store(number, Relaxed);
    (p.number, p.began, p.draws, p.cpu) = (number, now, 0, None);
    p.frames.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_and_seconds_are_read_and_frames_summed_up() {
        let a = parse("10, CLANCY_A,CLANCY_B").unwrap();
        assert_eq!((a.seconds, a.switches), (10.0, vec!["CLANCY_A".to_string(), "CLANCY_B".to_string()]));
        assert!(parse("10").is_none());
        assert!(parse("x,CLANCY_A").is_none());
        assert!(parse("0,CLANCY_A").is_none());
        assert!(parse("30,A,B,C,D,E,F,G,H,I").is_none());
        assert_eq!(summary(&mut [30.0, 10.0, 20.0]), (20.0, 20.0, 30.0));
        assert_eq!(summary(&mut []), (0.0, 0.0, 0.0));
        assert_eq!(pick("CLANCY_NONE_SUCH"), None);
    }

    #[test]
    fn sides_bundles_and_marks() {
        assert_eq!((side(0), side(1), side(3), side(99)), ('A', 'B', 'D', 'Z'));
        assert_eq!(parts("CLANCY_A + CLANCY_B").collect::<Vec<_>>(), ["CLANCY_A", "CLANCY_B"]);
        // Without CLANCY_AB (the tests' environment) the fps line gets no mark.
        if std::env::var_os("CLANCY_AB").is_none() {
            assert_eq!(fps_mark(), "");
            assert!(!active());
        }
        // GetProcessTimes counts in scheduler ticks (~15.6 ms): early in a test run it can still
        // read 0, so work until it moves (or give up after 5 s of wall time).
        let start = std::time::Instant::now();
        let mut spin = 0u64;
        while process_cpu() == 0 && start.elapsed() < std::time::Duration::from_secs(5) {
            for i in 0..100_000u64 {
                spin = std::hint::black_box(spin.wrapping_mul(31).wrapping_add(i));
            }
        }
        assert!(process_cpu() > 0);
    }
}
