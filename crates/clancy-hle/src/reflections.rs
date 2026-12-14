//! The title's own clean-up of its ray traced reflections, made to do more,
//! build 1.0.2.1 only: the settings' `reflection_denoise` row.
//!
//! The title traces about one reflection ray a pixel and hides the noise in
//! three steps: it blends each pixel with its past frames, filters it with
//! its neighbours, and blurs the result a number of times. How far it goes
//! is in values of its own (`0x146b4df20` to `0x146b4e03c`), which the
//! function that makes the frame's constants (`0x14358df90`) reads every
//! frame, so a change shows at once:
//!
//! - `0x146b4df4c`: how many past frames a reflection is blended with, 8 as
//!   built;
//! - `0x146b4df50`: the same for the faster of the two histories, 2 as
//!   built;
//! - `0x146b4e030`: how many times it is blurred, 4 as built, the one of the
//!   three that the title's reflection quality writes.
//!
//! In a mode of the title's own (the call at `0x14358e45d`) both histories
//! are 32 frames: [`MOST_FRAMES`], which is not passed here. More frames
//! leave a trail behind what moves in a reflection, more blur softens it;
//! that is the price, and why the title's own values are the default. No
//! shader is touched and no pass added.

use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};
use std::sync::Mutex;

/// The title's values, as places in its image.
const PLACES: [usize; 3] = [0x06b4_df4c, 0x06b4_df50, 0x06b4_e030];
const MOST_FRAMES: u32 = 32;
/// More blurs than this are taken as a value that is none of these (another
/// build, a place not yet filled).
const MOST_BLURS: u32 = 16;

static LEVEL: AtomicU8 = AtomicU8::new(0);

/// The option: 0 the title's own, 1 strong, 2 strongest.
pub fn set(level: u8) {
    LEVEL.store(level.min(2), Ordering::Release);
}

/// What the title has at each place, and what was written over it.
static KEPT: Mutex<Option<[(u32, u32); 3]>> = Mutex::new(None);

/// The values of `level` where the title's are `own`; `None`: values that
/// are not what these places hold, left alone.
fn raised(own: [u32; 3], level: u8) -> Option<[u32; 3]> {
    let [long, short, blurs] = own;
    if !(1..=MOST_FRAMES).contains(&long) || !(1..=MOST_FRAMES).contains(&short) || blurs > MOST_BLURS {
        return None;
    }
    let (times, more) = match level {
        0 => return Some(own),
        1 => (2, 2),
        _ => (4, 4),
    };
    // (no blur at all is the title's choice: its blur is skipped whole)
    let blurs = if blurs == 0 { 0 } else { (blurs + more).min(MOST_BLURS) };
    Some([(long * times).min(MOST_FRAMES), (short * times).min(MOST_FRAMES), blurs])
}

/// What to write at each place, given what is there now. A value that is
/// neither the title's kept one nor ours is the title's new one (its
/// graphics options changed).
fn next(kept: &mut Option<[(u32, u32); 3]>, now: [u32; 3], level: u8) -> Option<[u32; 3]> {
    if level == 0 && kept.is_none() {
        return None;
    }
    let own: [u32; 3] = std::array::from_fn(|i| match kept {
        Some(k) if now[i] == k[i].1 => k[i].0,
        _ => now[i],
    });
    let to = raised(own, level)?;
    *kept = (level != 0).then(|| std::array::from_fn(|i| (own[i], to[i])));
    (to != now).then_some(to)
}

/// Once a frame, before the title makes its constants.
///
/// # Safety
/// `base` is the mapped image of build 1.0.2.1.
pub(crate) unsafe fn frame(base: usize) {
    let level = LEVEL.load(Ordering::Acquire);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if level == 0 && kept.is_none() {
        return;
    }
    // SAFETY: aligned dwords of the title's data, which it reads and writes
    // as dwords.
    let at = PLACES.map(|p| unsafe { &*((base + p) as *const AtomicU32) });
    let now = at.each_ref().map(|a| a.load(Ordering::Relaxed));
    let Some(to) = next(&mut kept, now, level) else { return };
    for (a, v) in at.iter().zip(to) {
        a.store(v, Ordering::Relaxed);
    }
    tracing::info!(
        level,
        frames = ?(now[0], to[0]),
        fast_frames = ?(now[1], to[1]),
        blurs = ?(now[2], to[2]),
        "reflections: the title's clean-up changed (before, after)"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the image has them before the title's options are applied.
    const BUILT: [u32; 3] = [8, 2, 4];

    #[test]
    fn each_level_does_more_and_never_past_the_titles_own_most() {
        assert_eq!(raised(BUILT, 0), Some(BUILT));
        assert_eq!(raised(BUILT, 1), Some([16, 4, 6]));
        assert_eq!(raised(BUILT, 2), Some([32, 8, 8]));
        assert_eq!(raised([32, 32, 15], 2), Some([32, 32, 16]));
        assert_eq!(raised([8, 2, 0], 2), Some([32, 8, 0]), "no blur stays none");
    }

    #[test]
    fn values_that_are_not_these_are_left_alone() {
        for odd in [[0, 2, 4], [8, 0, 4], [8, 2, 1000], [0x3f80_0000, 2, 4]] {
            assert_eq!(raised(odd, 1), None, "{odd:?}");
        }
    }

    #[test]
    fn on_then_changed_then_off_gives_the_titles_values_back() {
        let mut kept = None;
        assert_eq!(next(&mut kept, BUILT, 0), None, "off from the start: nothing is touched");
        assert_eq!(next(&mut kept, BUILT, 1), Some([16, 4, 6]));
        assert_eq!(next(&mut kept, [16, 4, 6], 1), None, "written once");
        // From ours, not doubled again.
        assert_eq!(next(&mut kept, [16, 4, 6], 2), Some([32, 8, 8]));
        assert_eq!(next(&mut kept, [32, 8, 8], 0), Some(BUILT));
        assert!(kept.is_none());
    }

    #[test]
    fn a_value_the_title_writes_meanwhile_is_its_new_one() {
        let mut kept = None;
        assert_eq!(next(&mut kept, BUILT, 1), Some([16, 4, 6]));
        // Its reflection quality changed: 2 blurs.
        assert_eq!(next(&mut kept, [16, 4, 2], 1), Some([16, 4, 4]));
        assert_eq!(next(&mut kept, [16, 4, 4], 0), Some([8, 2, 2]));
    }
}
