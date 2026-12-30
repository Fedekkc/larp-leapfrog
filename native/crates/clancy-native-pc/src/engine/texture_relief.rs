//! Coarser textures far out while the card is over its memory (`docs/PC_SYSTEM.md`, "Streamed resources").
//!
//! On a card with little memory the engine's budgets go down by themselves ([`crate::system`]'s `aim.rs`). They have a least, and the engine goes over
//! them where a place needs more: a card with 8 GB can exceed what Windows gives it and stop answering. So when nothing else is left to give back,
//! every distance counts for more where the engine chooses how fine a texture is wanted ([`super::small`]'s `level`): what is near stays as fine as
//! it is, what is farther gets coarser, by no more than one level. Step by step it comes back once there is room.
//!
//! Off: `CLANCY_AUTO_TEXTURES=0`. (Without it, or with it only beyond the first threshold, the finest textures land beside a full card and the scene
//! takes 8 to 9 ms to draw for 4: a held camera downtown, 34.5 frames a second for 38.)
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// So many steps lead to things counting as twice as far away. (Each of the engine's levels is about that.)
const STEPS: u32 = 4;
/// Seconds the card is over its memory before the next step: what the last one gave back takes a while to go.
const WAITS: u32 = 4;
/// So much has to be left, for so many seconds, before a step is taken back. (Taking it back costs memory again.)
const ROOM: i64 = 640 << 20;
const RESTS: u32 = 60;

/// What every squared distance is multiplied by.
static FARTHER: AtomicU32 = AtomicU32::new(1.0f32.to_bits());
static STATE: Mutex<(Relief, Option<Instant>)> = Mutex::new((Relief::NEW, None));

#[inline]
pub(super) fn farther() -> f32 {
    f32::from_bits(FARTHER.load(Relaxed))
}

#[derive(Debug, PartialEq)]
struct Relief {
    step: u32,
    /// Seconds in a row without room, and with much.
    over: u32,
    calm: u32,
}

impl Relief {
    const NEW: Relief = Relief { step: 0, over: 0, calm: 0 };

    /// A second has passed. `left`: what the card has before it is near its limit (below nought: what is over); `least`: nothing else gives any back.
    fn second(&mut self, left: Option<i64>, least: bool) -> u32 {
        let (over, calm) = left.map_or((false, false), |left| (left < 0 && least, left >= ROOM));
        self.over = if over { self.over + 1 } else { 0 };
        self.calm = if calm { self.calm + 1 } else { 0 };
        if self.over >= WAITS {
            (self.step, self.over) = ((self.step + 1).min(STEPS), 0);
        } else if self.calm >= RESTS {
            (self.step, self.calm) = (self.step.saturating_sub(1), 0);
        }
        self.step
    }
}

fn reach(step: u32) -> f32 {
    4f32.powf(step as f32 / STEPS as f32)
}

/// Once a frame, from the engine's thread; `now` says what [`Relief::second`] wants to know, and is asked once a second.
pub(crate) fn frame(now: impl FnOnce() -> (Option<i64>, bool)) {
    static ON: OnceLock<bool> = OnceLock::new();
    if !*ON.get_or_init(|| !std::env::var("CLANCY_AUTO_TEXTURES").is_ok_and(|v| matches!(v.trim(), "0" | "off"))) {
        return;
    }
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let (relief, last) = &mut *state;
    if last.is_some_and(|last| last.elapsed() < Duration::from_secs(1)) {
        return;
    }
    *last = Some(Instant::now());
    let before = relief.step;
    let (left, least) = now();
    let step = relief.second(left, least);
    if step == before {
        return;
    }
    FARTHER.store(reach(step).to_bits(), Relaxed);
    let left = left.unwrap_or(0) >> 20;
    tracing::info!("the engine: textures far out are {step} of {STEPS} steps coarser than asked for: the card has {left} MiB left before it is near its limit");
    static TOLD: AtomicBool = AtomicBool::new(false);
    if step == STEPS && !TOLD.swap(true, Relaxed) {
        use clancy_native_core::i18n::text;
        crate::panels::lasting_notice(text("notice.card.full"), text("notice.card.full.text"));
    }
}

/// For the log; nothing while textures are as they are asked for.
pub(crate) fn line() -> Option<String> {
    let step = STATE.lock().unwrap_or_else(|e| e.into_inner()).0.step;
    (step != 0).then(|| format!("textures far out {step} of {STEPS} steps coarser, for the card is full"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn textures_get_coarser_step_by_step_while_the_card_is_over_its_memory() {
        let mut r = Relief::NEW;
        let mut after = |seconds: u32, left: Option<i64>, least: bool| (0..seconds).map(|_| r.second(left, least)).last();
        assert_eq!(after(20, Some(-1), false), Some(0), "the budgets go first");
        assert_eq!((after(WAITS - 1, Some(-1), true), after(1, Some(-1), true)), (Some(0), Some(1)));
        assert_eq!((after(3 * WAITS, Some(-1), true), after(99, Some(-1), true)), (Some(STEPS), Some(STEPS)));
        // It stays while there is little room, or nobody knows, and comes back slowly.
        assert_eq!((after(500, Some(ROOM - 1), true), after(500, None, true)), (Some(STEPS), Some(STEPS)));
        assert_eq!((after(RESTS, Some(ROOM), true), after(RESTS - 1, Some(ROOM), true)), (Some(STEPS - 1), Some(STEPS - 1)));
        assert_eq!(after(1 + 9 * RESTS, Some(ROOM), true), Some(0));
    }

    #[test]
    fn a_peak_of_a_second_changes_nothing() {
        let mut r = Relief::NEW;
        for _ in 0..100 {
            (0..WAITS - 1).for_each(|_| assert_eq!(r.second(Some(-1), true), 0));
            r.second(Some(0), true);
        }
    }

    #[test]
    fn things_count_as_twice_as_far_at_the_most() {
        assert_eq!((reach(0), reach(STEPS)), (1.0, 4.0));
        assert!((1..=STEPS).all(|s| reach(s) > reach(s - 1)));
    }
}
