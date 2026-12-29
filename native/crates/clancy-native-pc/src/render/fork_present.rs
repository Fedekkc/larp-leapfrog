//! larp-leapfrog 3: where a frame's time goes between the engine and the window, once a minute (`leapfrog3: present: key=value ...`;
//! `docs/LEAPFROG3-PRESENT.md`). `CLANCY_FORK_PRESENT=0`: none.
//!
//! A frame of 40 ms whose passes seem to take 15 looks as if 25 were lost somewhere: in the limit of the frame rate, in the present, in Intel's low
//! latency. Each of those waits is counted where it happens, and held against what the card worked on our lists ([`super::work`]): so the line says which
//! of them holds the frames back ([`limit`]). Nothing is asked of the card for it: the card's work is known from the seconds in which the regular lines
//! and [`super::fork_watch`] ask anyway, and the rest is clocks of the processor around calls that are made in any case.
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use super::slow::On;
use super::{frames, generate, slow, work};

const MINUTE: Duration = Duration::from_secs(60);

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| wanted(std::env::var("CLANCY_FORK_PRESENT").ok().as_deref()))
}

fn wanted(said: Option<&str>) -> bool {
    !said.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

/// Since the start: microseconds asleep in the limit of the frame rate, in the window's present and how many of those there were, asleep before a tick
/// for low latency; pictures given to the window that the engine drew, and generated ones.
static PACED: AtomicU64 = AtomicU64::new(0);
static PRESENT: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static LATENCY: AtomicU64 = AtomicU64::new(0);
static GIVEN: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];

/// The engine slept so long for its frame's time to come ([`super::pace`]).
#[inline]
pub(super) fn paced(slept: Duration) {
    PACED.fetch_add(slept.as_micros() as u64, Relaxed);
}

/// The window's present took so long: with Intel's swap chain that is where its pictures are made and where it waits for the card.
#[inline]
pub(super) fn presented(took: Duration) {
    PRESENT[0].fetch_add(took.as_micros() as u64, Relaxed);
    PRESENT[1].fetch_add(1, Relaxed);
}

/// A tick slept so many microseconds first, as low latency wanted (Intel's, NVIDIA's or the driver's).
#[inline]
pub(super) fn slept_for_latency(microseconds: u64) {
    LATENCY.fetch_add(microseconds, Relaxed);
}

/// The window was given a picture.
#[inline]
pub(super) fn given(generated: bool) {
    GIVEN[usize::from(generated)].fetch_add(1, Relaxed);
}

/// All the sums at one moment.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Sums {
    /// Microseconds.
    paced: u64,
    present: u64,
    presents: u64,
    latency: u64,
    /// Nanoseconds, all threads together ([`slow::sums`]).
    handing: u64,
    card_wait: u64,
    real: u64,
    generated: u64,
    /// Frames whose lists had a clock, the milliseconds the card worked in them, and how long they took.
    timed: u64,
    card_ms: f64,
    span_ms: f64,
}

impl Sums {
    fn now() -> Sums {
        let all = slow::sums();
        let (timed, card_ms, span_ms) = work::fork_sums().unwrap_or_default();
        Sums {
            paced: PACED.load(Relaxed),
            present: PRESENT[0].load(Relaxed),
            presents: PRESENT[1].load(Relaxed),
            latency: LATENCY.load(Relaxed),
            handing: all[On::Screen as usize],
            card_wait: all[On::Card as usize],
            real: GIVEN[0].load(Relaxed),
            generated: GIVEN[1].load(Relaxed),
            timed,
            card_ms,
            span_ms,
        }
    }

    fn since(&self, before: &Sums) -> Sums {
        Sums {
            paced: self.paced.saturating_sub(before.paced),
            present: self.present.saturating_sub(before.present),
            presents: self.presents.saturating_sub(before.presents),
            latency: self.latency.saturating_sub(before.latency),
            handing: self.handing.saturating_sub(before.handing),
            card_wait: self.card_wait.saturating_sub(before.card_wait),
            real: self.real.saturating_sub(before.real),
            generated: self.generated.saturating_sub(before.generated),
            timed: self.timed.saturating_sub(before.timed),
            card_ms: (self.card_ms - before.card_ms).max(0.0),
            span_ms: (self.span_ms - before.span_ms).max(0.0),
        }
    }
}

/// What holds the frames back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Limit {
    /// The limit of the frame rate: the engine sleeps for its frame's time.
    Cap,
    /// The card: it works on our lists nearly all of the time.
    Card,
    /// The present, with a card that is not busy with our lists: whoever makes pictures between, the screen's refresh or the desktop.
    Present,
    /// None of them: the engine itself (or the card was not timed, and it may be the card).
    Engine,
    /// The card was not timed and nothing else explains it.
    Unknown,
}

impl Limit {
    fn word(self) -> &'static str {
        match self {
            Limit::Cap => "cap",
            Limit::Card => "gpu",
            Limit::Present => "present",
            Limit::Engine => "engine",
            Limit::Unknown => "unknown",
        }
    }
}

/// So much of a frame asleep in the limit, and it is the limit that holds the frames. (A frame that only just misses its time sleeps a little too.)
const CAP_HOLDS: f64 = 0.15;
/// The card works so much of the time on our lists: nothing else can hold the frames. (What is made between frames and the desktop take the rest.)
const CARD_HOLDS: f64 = 0.80;
/// So much of a frame inside the present, with a card that is not that busy.
const PRESENT_HOLDS: f64 = 0.50;

/// See [`Limit`]. Milliseconds a frame: all of it, asleep in the limit, in the present; and what the card worked of how long, where that was timed.
fn limit(frame: f64, paced: f64, present: f64, card: Option<(f64, f64)>) -> Limit {
    if frame <= 0.0 {
        return Limit::Unknown;
    }
    let busy = card.filter(|&(_, span)| span > 0.0).map(|(worked, span)| worked / span);
    match busy {
        _ if paced / frame >= CAP_HOLDS => Limit::Cap,
        Some(busy) if busy >= CARD_HOLDS => Limit::Card,
        Some(_) if present / frame >= PRESENT_HOLDS => Limit::Present,
        Some(_) => Limit::Engine,
        None => Limit::Unknown,
    }
}

/// A minute's line: `took` since the last, the most frames a second the settings allow, and how many pictures are made to each frame.
fn line(minute: u64, took: Duration, of: &Sums, cap: Option<u32>, made: u32) -> String {
    let frames = of.real.max(1) as f64;
    let frame = took.as_secs_f64() * 1000.0 / frames;
    let each_us = |us: u64| us as f64 / 1000.0 / frames;
    let each_ns = |ns: u64| ns as f64 / 1e6 / frames;
    let (paced, present) = (each_us(of.paced), each_us(of.present));
    let card = (of.timed > 0).then(|| (of.card_ms / of.timed as f64, of.span_ms / of.timed as f64));
    let limit = limit(frame, paced, present, card);
    let seconds = took.as_secs_f64().max(0.001);
    let mut text = format!("present: min={minute} frames={} frame_ms={frame:.2} real_fps={:.1} shown_fps={:.1}", of.real, of.real as f64 / seconds, (of.real + of.generated) as f64 / seconds);
    text += &match card {
        Some((worked, span)) => format!(" gpu_ms={worked:.2} gpu_span_ms={span:.2} gpu_gap_ms={:.2} gpu_frames={}", (span - worked).max(0.0), of.timed),
        None => " gpu_ms=na gpu_span_ms=na gpu_gap_ms=na gpu_frames=0".into(),
    };
    text += &format!(
        " limiter_ms={paced:.2} present_ms={present:.2} handing_ms={:.2} card_wait_ms={:.2} latency_sleep_ms={:.2}",
        each_ns(of.handing),
        each_ns(of.card_wait),
        each_us(of.latency),
    );
    text += &match cap {
        Some(cap) if cap > 0 => format!(" cap={cap} cap_ms={:.2}", 1000.0 / f64::from(cap)),
        _ => " cap=none cap_ms=0.00".into(),
    };
    text += &match made {
        0 => " fg=off".to_owned(),
        made => format!(" fg={}x", made + 1),
    };
    text + &format!(" generated={} limit={}", of.generated, limit.word())
}

struct Minute {
    began: Instant,
    before: Sums,
    number: u64,
}

static NOW: Mutex<Option<Minute>> = Mutex::new(None);

/// The window shows a frame.
pub(super) fn frame() {
    if !on() || !frames::world_drawn() {
        return;
    }
    let now = Instant::now();
    let said = {
        let mut minute = NOW.lock().unwrap_or_else(PoisonError::into_inner);
        let m = minute.get_or_insert_with(|| Minute { began: now, before: Sums::now(), number: 0 });
        let took = now.saturating_duration_since(m.began);
        (took >= MINUTE).then(|| {
            let sums = Sums::now();
            let text = line(m.number, took, &sums.since(&m.before), frames::most(), generate::to_a_frame());
            *m = Minute { began: now, before: sums, number: m.number + 1 };
            text
        })
    };
    if let Some(text) = said {
        tracing::info!("leapfrog3: {text}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_on_unless_somebody_says_no() {
        assert!(wanted(None) && wanted(Some("1")) && wanted(Some("")));
        assert!(!wanted(Some("0")) && !wanted(Some(" Off ")) && !wanted(Some("no")));
    }

    #[test]
    fn what_holds_the_frames_is_told_apart() {
        // A player's RX 6600 in the world with XeSS making pictures (limit 40): frames of 41 ms, the card at work 36.6 of them, nothing slept in the
        // limit, and nearly all of the frame inside the present.
        assert_eq!(limit(40.97, 0.0, 35.4, Some((36.63, 40.97))), Limit::Card);
        // The same card with a limit of 30 and nothing made between: 26.9 ms of work, 32.5 asleep in the limit.
        assert_eq!(limit(33.3, 32.5, 0.6, Some((26.9, 33.3))), Limit::Cap);
        // In a menu at its limit of 40.
        assert_eq!(limit(25.0, 24.3, 0.6, Some((4.3, 25.0))), Limit::Cap);
        // A present that waits (for the refresh, or for whoever makes pictures) while the card has little to do.
        assert_eq!(limit(33.3, 0.0, 30.0, Some((9.0, 33.3))), Limit::Present);
        // Neither: the engine's own threads.
        assert_eq!(limit(33.3, 0.5, 1.0, Some((9.0, 33.3))), Limit::Engine);
        // Nobody timed the card.
        assert_eq!(limit(41.0, 0.0, 35.0, None), Limit::Unknown);
        assert_eq!(limit(33.3, 32.5, 0.6, None), Limit::Cap);
        assert_eq!(limit(0.0, 0.0, 0.0, None), Limit::Unknown);
        assert_eq!(limit(41.0, 0.0, 35.0, Some((0.0, 0.0))), Limit::Unknown);
    }

    #[test]
    fn a_minute_is_one_line_of_keys_and_values() {
        let before = Sums { paced: 1_000, present: 2_000, presents: 10, latency: 500, handing: 3_000_000, card_wait: 1_000_000, real: 100, generated: 90, timed: 30, card_ms: 300.0, span_ms: 400.0 };
        let now = Sums {
            paced: 1_000,
            present: 2_000 + 1464 * 35_400,
            presents: 10 + 1464,
            latency: 500 + 1464 * 8_900,
            handing: 3_000_000 + 1464 * 36_000_000,
            card_wait: 1_000_000 + 1464 * 14_300_000,
            real: 100 + 1464,
            generated: 90 + 1464,
            timed: 30 + 600,
            card_ms: 300.0 + 600.0 * 36.63,
            span_ms: 400.0 + 600.0 * 40.97,
        };
        let said = line(7, Duration::from_millis(59_980), &now.since(&before), Some(40), 1);
        assert_eq!(
            said,
            "present: min=7 frames=1464 frame_ms=40.97 real_fps=24.4 shown_fps=48.8 gpu_ms=36.63 gpu_span_ms=40.97 gpu_gap_ms=4.34 gpu_frames=600 \
             limiter_ms=0.00 present_ms=35.40 handing_ms=36.00 card_wait_ms=14.30 latency_sleep_ms=8.90 cap=40 cap_ms=25.00 fg=2x generated=1464 limit=gpu"
        );
        // Nothing timed, no limit, nothing made between; and no frame at all divides by nothing.
        let said = line(0, Duration::from_secs(60), &Sums { real: 1800, paced: 1800 * 1_000, ..Sums::default() }, None, 0);
        assert_eq!(
            said,
            "present: min=0 frames=1800 frame_ms=33.33 real_fps=30.0 shown_fps=30.0 gpu_ms=na gpu_span_ms=na gpu_gap_ms=na gpu_frames=0 limiter_ms=1.00 \
             present_ms=0.00 handing_ms=0.00 card_wait_ms=0.00 latency_sleep_ms=0.00 cap=none cap_ms=0.00 fg=off generated=0 limit=unknown"
        );
        assert!(line(1, Duration::from_secs(60), &Sums::default(), Some(60), 0).contains("frames=0 "));
    }

    #[test]
    fn sums_never_go_back() {
        let (a, b) = (Sums { paced: 5, card_ms: 2.0, ..Sums::default() }, Sums { paced: 3, card_ms: 1.0, ..Sums::default() });
        assert_eq!(b.since(&a), Sums::default());
    }
}
