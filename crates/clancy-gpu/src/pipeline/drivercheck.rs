//! Pipelines whose blob is there and whose compiled code the driver no longer has
//! (`clancy_core::drivershaders`): AMD's driver on Windows only, whose blobs are references.
//!
//! - A preload run that finds the driver's files changed since the last whole one, or no record of
//!   them, passes over no pipeline for its blob ([`recheck`]): each is loaded, which takes the driver
//!   a moment where it has the code, and has it compile where it has not.
//! - A run whose loads take as long as compiles ([`SLOW_US`], [`says_lost`]) says so in the
//!   record ([`note_load`]): the launcher then prepares before the next game.
//!
//! `CLANCY_DRIVER_SHADERS_CHECK=0`: neither.

use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use clancy_core::drivershaders::{self, State};

/// A load from a blob that took this long was a compile: loads take 1 to 25 ms, and the longest
/// in play over 32 hours of players' logs took 75.
const SLOW_US: u64 = 200_000;
/// How many in play, one after another ([`apart`]), say that shaders are gone: one can be a disk that slept.
const SLOW_IN_PLAY: u64 = 3;
/// And within this of the one before: a PC that stands still now and then over hours is no lost cache.
const TOGETHER: Duration = Duration::from_secs(300);
/// Before play all the workers load at once, which a slow disk alone can hold up: there it takes
/// this many of the last [`WINDOW`]. Not of all: the first hundreds may be there still, or be quick to compile.
const SLOW_BEFORE: u64 = 100;
/// The loads counted together before play; then the count begins anew.
const WINDOW: u64 = 200;

static LOADS: AtomicU64 = AtomicU64::new(0);
static SLOW: AtomicU64 = AtomicU64::new(0);
static SLOW_PLAYED: AtomicU64 = AtomicU64::new(0);
static SAID: AtomicBool = AtomicBool::new(false);

/// Whether that many slow loads, `slow` of them in this [`WINDOW`], say that the driver's shaders are gone.
fn says_lost(in_play: u64, slow: u64) -> bool {
    in_play >= SLOW_IN_PLAY || slow >= SLOW_BEFORE
}

/// This executable's file name.
fn exe() -> Option<String> {
    std::env::current_exe().ok()?.file_name()?.to_str().map(str::to_owned)
}

/// `CLANCY_DRIVER_SHADERS_CHECK`.
pub(super) fn asked() -> bool {
    clancy_core::switch::on_by_default("CLANCY_DRIVER_SHADERS_CHECK")
}

/// Whether this host's blobs are references: an AMD card on Windows itself.
fn applies() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        asked()
            && !crate::host::on_wine()
            && crate::host::host().is_some_and(|h| h.is_amd())
    })
}

/// What the record said when this run first asked.
fn state() -> State {
    static STATE: OnceLock<State> = OnceLock::new();
    *STATE.get_or_init(|| {
        let (true, Some(dir), Some(exe)) = (applies(), super::blobs::entries_dir(), exe()) else { return State::Kept };
        let state = drivershaders::state(dir, &exe);
        if state == State::Lost {
            tracing::warn!(
                preload = super::make::preload_run(),
                "pipelines: the driver no longer has all the shaders it compiled for this game (its cache was emptied or \
                 made anew); prepare the shaders in the launcher, or it compiles them again as they are drawn"
            );
        }
        state
    })
}

/// Whether this run is to load every pipeline, its blob on disk or not.
pub(super) fn recheck() -> bool {
    // Asked first: a game that finds them gone says so too.
    state() != State::Kept && super::make::preload_run()
}

/// The end of the last slow load in play that was counted: those under way at the same time count as one, which a
/// disk or the whole PC standing still for a moment would make of them.
static COUNTED: Mutex<Option<Instant>> = Mutex::new(None);

/// Whether a load from `began` to `ended` did not run beside the one `counted` last, which it then becomes.
fn apart(counted: &mut Option<Instant>, began: Instant, ended: Instant) -> bool {
    let apart = counted.is_none_or(|last| began >= last);
    if apart {
        *counted = Some(ended);
    }
    apart
}

/// A load from `began` that took `took` and ended well. In play: a title thread waits for it (`waited`), or the
/// menu has been let go, where the workers make what the game draws with.
pub(super) fn note_load(began: Instant, took: Duration, waited: bool) {
    let loads = LOADS.fetch_add(1, Relaxed) + 1;
    if loads % WINDOW == 0 {
        SLOW.store(0, Relaxed);
    }
    if u64::try_from(took.as_micros()).unwrap_or(u64::MAX) < SLOW_US || !applies() || super::make::preload_run() {
        return;
    }
    let slow = SLOW.fetch_add(1, Relaxed) + 1;
    let in_play = (waited || super::make::past_the_hold()) && {
        let mut counted = COUNTED.lock().unwrap_or_else(|e| e.into_inner());
        if counted.is_some_and(|last| began.saturating_duration_since(last) > TOGETHER) {
            SLOW_PLAYED.store(0, Relaxed);
        }
        apart(&mut counted, began, began + took)
    };
    let played = SLOW_PLAYED.fetch_add(in_play.into(), Relaxed) + u64::from(in_play);
    if !says_lost(played, slow) || SAID.swap(true, Relaxed) {
        return;
    }
    let (Some(dir), Some(exe)) = (super::blobs::entries_dir(), exe()) else { return };
    match drivershaders::mark_lost(dir, &exe) {
        Ok(()) => tracing::warn!(
            loads,
            slow,
            in_play = played,
            of_ms = SLOW_US / 1000,
            "pipelines: loads as long as compiles, the driver lacks shaders counted as ready; the launcher prepares them \
             again before the next game"
        ),
        Err(e) => tracing::debug!(error = %e, "pipelines: the driver's missing shaders are not written down"),
    }
}

/// At the end of a whole preload run: the driver's files as they are now.
pub(super) fn save() {
    let (true, Some(dir), Some(exe)) = (applies(), super::blobs::entries_dir(), exe()) else { return };
    match drivershaders::save(dir, &exe) {
        Ok(files) => tracing::info!(files, rechecked = recheck(), "preload: the driver's shader files are written down"),
        Err(e) => tracing::warn!(error = %e, "preload: the driver's shader files are not written down"),
    }
}

#[cfg(test)]
mod tests {
    use super::{SLOW_BEFORE, WINDOW, apart, says_lost};
    use std::time::{Duration, Instant};

    #[test]
    fn slow_loads_side_by_side_count_as_one() {
        let (at, ms) = (Instant::now(), Duration::from_millis);
        let mut counted = None;
        assert!(apart(&mut counted, at, at + ms(300)));
        assert!(!apart(&mut counted, at + ms(100), at + ms(900)), "beside the first");
        assert!(apart(&mut counted, at + ms(300), at + ms(600)), "after it");
    }

    #[test]
    fn a_few_slow_loads_in_play_or_most_of_those_before_it_say_so() {
        assert!(!says_lost(2, 2) && says_lost(3, 3));
        assert!(!says_lost(0, SLOW_BEFORE - 1) && says_lost(0, SLOW_BEFORE));
        assert_eq!(SLOW_BEFORE, WINDOW / 2, "most of them");
    }
}
