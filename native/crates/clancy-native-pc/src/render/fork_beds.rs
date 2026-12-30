//! larp-leapfrog 3 (`docs/LEAPFROG3-OWNER.md`): what the fork holds upstream's sleeping pictures to ([`super::asleep`], since 3.1.8).
//!
//! Upstream copies a render texture that is surely over with into ordinary memory the card can read, shows that copy wherever the texture was shown, and
//! puts the texture itself away (`Evict`). The fork did the same its own way until 3.2 (`CLANCY_FORK_SLEEP`, gone: there is one way now, upstream's, and
//! its switch is `CLANCY_NATIVE_PICTURES_SLEEP=0`). What is left of it are the precautions, on upstream's path:
//!
//! * **Which never sleep** ([`stays`]): what the window showed once, whose queue is none of the engine's and may read it while those are at rest, and what
//!   a program binds that must not wait for its memory ([`super::fork_vital::is_vital`]).
//! * **When one is put away** ([`ready`]): upstream waits six frames after the views were turned. Here the card also has to be through with every list
//!   that was begun before they were, which is what could still read it. Until then it lies on the card and beside it.
//! * **How often they wake** ([`woke`]): more than [`WAKES`] in a minute, and what counts as over with is not: none goes to sleep for [`RESTS`], and
//!   the third time none any more in this session. (Those that sleep wake as before. A menu or the map that is opened again wakes several at once,
//!   which is no harm: hence a rest and not the end at the first time.)
//! * **Counted** for the minute's line ([`super::fork_watch`]).
//!
//! All of it with the fork active; `CLANCY_FORK=0`: upstream's alone.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const MIB: u64 = 1 << 20;
/// More of them than this wake in a minute: they are not over with.
const WAKES: usize = 6;
const MINUTE: Duration = Duration::from_secs(60);
/// Then none goes to sleep for so long, and after so many times never again.
const RESTS: Duration = Duration::from_secs(600);
const TIMES: u64 = 3;

/// Milliseconds since [`began`] until which none goes to sleep (`u64::MAX`: never again).
static OFF_UNTIL: AtomicU64 = AtomicU64::new(0);
static WOKE: Mutex<VecDeque<Instant>> = Mutex::new(VecDeque::new());
pub(super) static COUNTS: Counts =
    Counts { woke: AtomicU64::new(0), dozed: AtomicU64::new(0), lost: AtomicU64::new(0), longest_us: AtomicU64::new(0), rests: AtomicU64::new(0) };

fn began() -> Instant {
    static BEGAN: OnceLock<Instant> = OnceLock::new();
    *BEGAN.get_or_init(Instant::now)
}

pub(super) struct Counts {
    /// Those that came back from outside the card, and those that were written again before they had left it.
    pub(super) woke: AtomicU64,
    pub(super) dozed: AtomicU64,
    /// Those that did not come back: whoever writes one gets another.
    pub(super) lost: AtomicU64,
    pub(super) longest_us: AtomicU64,
    /// How often too many woke.
    pub(super) rests: AtomicU64,
}

fn active() -> bool {
    super::fork_profile::active()
}

/// Whether a texture never sleeps: the window showed it, or it never goes.
#[inline]
pub(super) fn stays(shown: bool, vital: bool) -> bool {
    (shown || vital) && active()
}

/// Whether one may be put away: no view shows it since `unseen`, and the card is `through` with every list begun before that.
pub(super) fn ready(unseen: Option<Instant>, through: &dyn Fn(Instant) -> bool) -> bool {
    !active() || is_ready(unseen, through)
}

fn is_ready(unseen: Option<Instant>, through: &dyn Fn(Instant) -> bool) -> bool {
    unseen.is_some_and(through)
}

/// None goes to sleep now.
pub(super) fn off() -> bool {
    let until = OFF_UNTIL.load(Relaxed);
    until != 0 && (until == u64::MAX || (began().elapsed().as_millis() as u64) < until)
}

/// Too many woke for the `time`th time at `now` (milliseconds): until when none goes to sleep.
fn rests_until(time: u64, now: u64) -> u64 {
    if time >= TIMES { u64::MAX } else { now + RESTS.as_millis() as u64 }
}

/// One that slept is in the books again (`was_out`: it had left the card, and asking it back took so long).
pub(super) fn woke(bytes: u64, was_out: bool, took: Duration) {
    if !was_out {
        COUNTS.dozed.fetch_add(1, Relaxed);
    } else {
        let n = COUNTS.woke.fetch_add(1, Relaxed);
        COUNTS.longest_us.fetch_max(took.as_micros() as u64, Relaxed);
        if n < 16 {
            tracing::info!("leapfrog3: beds: an old picture of {} MiB came back to the card in {:.1} ms", bytes / MIB, took.as_secs_f64() * 1e3);
        }
    }
    if !active() {
        return;
    }
    let mut woke = WOKE.lock().unwrap_or_else(|e| e.into_inner());
    if too_many(&mut woke, Instant::now()) && !off() {
        // (Those count no more: the next minute begins anew.)
        woke.clear();
        let time = COUNTS.rests.fetch_add(1, Relaxed) + 1;
        let until = rests_until(time, began().elapsed().as_millis() as u64);
        OFF_UNTIL.store(until, Relaxed);
        if until == u64::MAX {
            tracing::warn!("leapfrog3: beds: more than {WAKES} old pictures woke in a minute for the {time}th time: none goes to sleep any more in this session (CLANCY_NATIVE_PICTURES_SLEEP=0: never)");
        } else {
            tracing::warn!("leapfrog3: beds: more than {WAKES} old pictures woke in a minute: none goes to sleep for {} minutes (time {time} of {TIMES}; after that never again in this session)", RESTS.as_secs() / 60);
        }
    }
}

/// One that was to wake is gone instead: it did not fit any more, or (`was_out`) the card did not take it back.
pub(super) fn lost(was_out: bool) {
    if was_out {
        COUNTS.lost.fetch_add(1, Relaxed);
    }
}

/// One woke at `now`. Whether that is too many.
fn too_many(woke: &mut VecDeque<Instant>, now: Instant) -> bool {
    woke.push_back(now);
    while woke.front().is_some_and(|at| now.saturating_duration_since(*at) >= MINUTE) {
        woke.pop_front();
    }
    woke.len() > WAKES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn none_is_put_away_before_the_card_is_through_with_what_could_read_it() {
        let t0 = Instant::now();
        let through = |until: Instant| move |when: Instant| when <= until;
        assert!(!is_ready(None, &through(t0)), "its views are being turned");
        assert!(!is_ready(Some(t0 + Duration::from_millis(5)), &through(t0)), "a list begun before that is on its way");
        assert!(is_ready(Some(t0), &through(t0)));
    }

    #[test]
    fn no_more_sleep_once_they_wake_too_often() {
        let (mut woke, t0) = (VecDeque::new(), Instant::now());
        let at = |sec: u64| t0 + Duration::from_secs(sec);
        assert!((0..WAKES as u64).all(|n| !too_many(&mut woke, at(n))));
        assert!(!too_many(&mut woke, at(60)), "the first of them was a minute ago");
        assert!(too_many(&mut woke, at(60)));
        // Ten minutes of rest the first two times, and then for good.
        assert_eq!([1, 2, 3, 4].map(|time| rests_until(time, 5_000)), [605_000, 605_000, u64::MAX, u64::MAX]);
    }
}
