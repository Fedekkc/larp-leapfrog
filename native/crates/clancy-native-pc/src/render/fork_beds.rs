//! larp-leapfrog 3 (`docs/LEAPFROG3-OWNER.md`): what the fork holds upstream's sleeping pictures to ([`super::asleep`], since 3.1.8).
//!
//! Upstream copies a render texture that is surely over with into ordinary memory the card can read, shows that copy wherever the texture was shown, and
//! puts the texture itself away (`Evict`). The fork did the same its own way until 3.2 (`CLANCY_FORK_SLEEP`, gone: there is one way now, upstream's, and
//! its switch is `CLANCY_NATIVE_PICTURES_SLEEP=0`). What is left of it are the precautions, on upstream's path:
//!
//! * **Which never sleep** ([`stays`]): what the window showed once, whose queue is none of the engine's and may read it while those are at rest, and what
//!   a program binds that must not wait for its memory ([`super::fork_owner::is_vital`]).
//! * **When one is put away** ([`ready`]): upstream waits six frames after the views were turned. Here the card also has to be through with every list
//!   that was begun before they were, which is what could still read it. Until then it lies on the card and beside it.
//! * **How often they wake** ([`woke`]): more than [`WAKES`] in a minute, and what counts as over with is not: none goes to sleep any more in this
//!   session. (Those that sleep wake as before.)
//! * **Counted** for the minute's line ([`super::fork_watch`]).
//!
//! All of it with the fork active; `CLANCY_FORK=0`: upstream's alone.
use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

const MIB: u64 = 1 << 20;
/// More of them than this wake in a minute: they are not over with.
const WAKES: usize = 6;
const MINUTE: Duration = Duration::from_secs(60);

static OFF: AtomicBool = AtomicBool::new(false);
static WOKE: Mutex<VecDeque<Instant>> = Mutex::new(VecDeque::new());
pub(super) static COUNTS: Counts = Counts { woke: AtomicU64::new(0), dozed: AtomicU64::new(0), lost: AtomicU64::new(0), longest_us: AtomicU64::new(0) };

pub(super) struct Counts {
    /// Those that came back from outside the card, and those that were written again before they had left it.
    pub(super) woke: AtomicU64,
    pub(super) dozed: AtomicU64,
    /// Those that did not come back: whoever writes one gets another.
    pub(super) lost: AtomicU64,
    pub(super) longest_us: AtomicU64,
}

fn active() -> bool {
    super::fork_room::active()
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

/// None goes to sleep any more.
pub(super) fn off() -> bool {
    OFF.load(Relaxed)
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
    let many = too_many(&mut WOKE.lock().unwrap_or_else(|e| e.into_inner()), Instant::now());
    if many && !OFF.swap(true, Relaxed) {
        tracing::warn!("leapfrog3: beds: more than {WAKES} old pictures woke in a minute: none goes to sleep any more in this session (CLANCY_FORK=0: upstream's alone)");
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
    }
}
