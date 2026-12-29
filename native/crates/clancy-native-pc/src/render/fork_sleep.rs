//! larp-leapfrog 3 (`docs/LEAPFROG3-OWNER.md`): render textures that are surely over with sleep outside the card (`CLANCY_FORK_SLEEP=1`; off by default).
//!
//! [`super::stale`] says which nobody writes any more. Windows puts those away first, but only once the card is too full, and then it may take others
//! too. Here they go before that, one by one. The card must never read memory that is not there (it would be lost), and programs can name any view by a
//! number out of the game's data, so nobody could be asked whether one of them still does. Hence the order:
//!
//! 1. The texture leaves the books ([`super::textures::Textures::doze`]): whoever asks for it from here on wakes it.
//! 2. Every slot that shows it shows nothing, and is written down as one whose texture is not born yet ([`super::views::Views::doze`]).
//! 3. The card gets through every list that was begun before that. No list begun later can have a view of it, and nobody has the texture itself: the
//!    books' is the only [`std::sync::Arc`] of it there is.
//! 4. Only now is it put away (`Evict`).
//!
//! It wakes the other way round, on the thread that asks: `MakeResident`, which returns when it is there; the books; its views
//! ([`super::views::Views::born`]). What reads it in a way nobody hears of finds nothing in its view: black, and no access.
//!
//! Only plain pictures of the frame's kind sleep ([`suits`]).
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::recorder::Renderer;
use super::textures::{DEPTH, Tex};
use super::{fork_owner, fork_profile, fork_room, stale, strayed};

const MIB: u64 = 1 << 20;
/// Nobody wrote it, and nobody asked for it, for so many frames more than it takes to be over with.
const LONGER: u32 = 600;
/// Smaller ones are not worth it.
const LEAST: u64 = 2 * MIB;
/// So much goes to sleep in a minute at the most, and so many at a time.
const A_MINUTE: u64 = 128 * MIB;
const AT_ONCE: usize = 2;
/// Looked for every so many frames.
const EVERY: u32 = 60;
/// More of them than this wake in a minute: they are not over with, and none goes to sleep any more.
const WAKES: usize = 6;
const MINUTE: Duration = Duration::from_secs(60);
/// One that somebody still has after so long stays awake.
const PATIENCE: Duration = Duration::from_secs(20);

/// Some sleep, or are about to.
static ANY: AtomicBool = AtomicBool::new(false);
static OFF: AtomicBool = AtomicBool::new(false);
static FRAMES: AtomicU32 = AtomicU32::new(0);
static POLICY: Mutex<Policy> = Mutex::new(Policy::NEW);
pub(super) static COUNTS: Counts = Counts::NEW;

#[derive(Default)]
pub(super) struct Counts {
    pub(super) slept: AtomicU64,
    pub(super) woke: AtomicU64,
    /// Those that woke before they were put away.
    pub(super) dozed: AtomicU64,
    pub(super) held: AtomicU64,
    /// Of those put away now.
    pub(super) bytes: AtomicU64,
    pub(super) longest_us: AtomicU64,
}

impl Counts {
    const NEW: Counts =
        Counts { slept: AtomicU64::new(0), woke: AtomicU64::new(0), dozed: AtomicU64::new(0), held: AtomicU64::new(0), bytes: AtomicU64::new(0), longest_us: AtomicU64::new(0) };
}

/// Whether anything is, or may be, asleep: what every draw asks.
#[inline]
pub(super) fn any() -> bool {
    ANY.load(Relaxed)
}

pub(super) fn some() {
    ANY.store(true, Relaxed);
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    // (Asked for by name only: the profile does not turn it on.)
    *ON.get_or_init(|| {
        let on = fork_room::active() && fork_profile::var("CLANCY_FORK_SLEEP").is_some_and(|v| !fork_profile::is_no(&v));
        if on {
            tracing::info!("leapfrog3: sleep: on: render textures that are over with go to sleep outside the card, up to {} MiB a minute", A_MINUTE / MIB);
        }
        on
    }) && !OFF.load(Relaxed)
}

/// Something went wrong, or too many wake: none goes to sleep from here on. (Those that sleep wake as before.)
pub(super) fn stop(why: &str) {
    if !OFF.swap(true, Relaxed) {
        tracing::warn!("leapfrog3: sleep: off for the rest of this session: {why}");
    }
}

/// What a texture is, for [`suits`].
#[derive(Clone, Copy, Debug)]
pub(super) struct Kind {
    pub(super) size: [u64; 2],
    /// The title draws or computes into it. (What it only copies into is looked up while views are written, where nothing can wake.)
    pub(super) drawn: bool,
    pub(super) flat: bool,
    pub(super) depth: bool,
    pub(super) twins: bool,
    pub(super) in_place: bool,
    pub(super) shown: bool,
    pub(super) bytes: u64,
    pub(super) least: bool,
    /// Frames since somebody wrote or copied it, and since somebody asked for it at all.
    pub(super) written: u32,
    pub(super) asked: u32,
}

impl Kind {
    fn of(t: &Tex, now: u32) -> Kind {
        Kind {
            size: [t.title.width, t.title.height.into()],
            drawn: t.title.drawn(),
            flat: !t.title.volume() && t.title.slices() == 1 && t.title.samples == 1,
            depth: t.flags & DEPTH != 0,
            twins: t.twins.iter().any(Option::is_some),
            in_place: t.in_place.is_some(),
            shown: t.shown.load(Relaxed) || t.vital.load(Relaxed),
            bytes: t.bytes,
            least: t.used.is_least(),
            written: now.saturating_sub(t.used.last()),
            asked: now.saturating_sub(t.used.asked()),
        }
    }
}

/// Whether one may sleep: a flat picture as wide as a frame's that is over with for long. Not what is square (maps of shadows and of the world, which are
/// read without being written), depth, what has twins, what the title's processor reads, or what the window ever showed, whose queue is another.
pub(super) fn suits(k: &Kind) -> bool {
    k.least
        && k.drawn
        && k.flat
        && !(k.depth || k.twins || k.in_place || k.shown)
        && k.size[0] >= 640
        && k.size[1] >= 360
        && k.size[0] != k.size[1]
        && k.bytes >= LEAST
        && k.written >= stale::OLD_PICTURE + LONGER
        && k.asked >= LONGER
}

/// How much may go to sleep, and whether it is worth it.
struct Policy {
    slept: VecDeque<(Instant, u64)>,
    woke: VecDeque<Instant>,
}

impl Policy {
    const NEW: Policy = Policy { slept: VecDeque::new(), woke: VecDeque::new() };

    fn may(&mut self, bytes: u64, now: Instant) -> bool {
        while self.slept.front().is_some_and(|(at, _)| now.saturating_duration_since(*at) >= MINUTE) {
            self.slept.pop_front();
        }
        if self.slept.iter().map(|(_, b)| b).sum::<u64>() + bytes > A_MINUTE {
            return false;
        }
        self.slept.push_back((now, bytes));
        true
    }

    /// One woke. Whether that is too many.
    fn wakes(&mut self, now: Instant) -> bool {
        self.woke.push_back(now);
        while self.woke.front().is_some_and(|at| now.saturating_duration_since(*at) >= MINUTE) {
            self.woke.pop_front();
        }
        self.woke.len() > WAKES
    }
}

/// One that was put away is there again.
pub(super) fn woke(bytes: u64, took: Duration) {
    let c = &COUNTS;
    let n = c.woke.fetch_add(1, Relaxed);
    c.bytes.fetch_sub(bytes, Relaxed);
    c.longest_us.fetch_max(took.as_micros() as u64, Relaxed);
    let many = POLICY.lock().unwrap_or_else(|e| e.into_inner()).wakes(Instant::now());
    if n < 16 {
        tracing::info!("leapfrog3: sleep: one of {} MiB woke in {:.1} ms", bytes / MIB, took.as_secs_f64() * 1e3);
    }
    if many {
        stop("too many of them wake");
    }
}

/// A frame that counts ended ([`super::ends`]), on the thread that ends it.
pub(super) fn frame(r: &Renderer) {
    if any() {
        r.textures.wake_those();
        let (slept, bytes) = r.textures.put_away(&r.device, PATIENCE, |when| r.lists.through(when));
        if slept > 0 {
            let c = &COUNTS;
            tracing::info!(
                "leapfrog3: sleep: {slept} more with {} MiB sleep: {} MiB in all ({} went, {} woke, longest {:.1} ms; {} woke before that, {} somebody still had)",
                bytes / MIB,
                c.bytes.load(Relaxed) / MIB,
                c.slept.load(Relaxed),
                c.woke.load(Relaxed),
                c.longest_us.load(Relaxed) as f64 / 1e3,
                c.dozed.load(Relaxed),
                c.held.load(Relaxed)
            );
        }
    }
    if !on() || !FRAMES.fetch_add(1, Relaxed).is_multiple_of(EVERY) {
        return;
    }
    let wanted = fork_owner::dead_to_go().max(if strayed::bytes() >= strayed::WORTH_A_WORD { u64::MAX } else { 0 });
    if wanted == 0 {
        return;
    }
    let now = stale::now();
    let mut some: Vec<_> = r.textures.all().into_iter().filter(|(_, t)| suits(&Kind::of(t, now))).collect();
    // (The oldest first.)
    some.sort_by_key(|(_, t)| t.used.last());
    let mut left = wanted;
    for (object, t) in some.into_iter().take(AT_ONCE) {
        let (id, bytes) = (t.id, t.bytes);
        drop(t);
        if left == 0 || !POLICY.lock().unwrap_or_else(|e| e.into_inner()).may(bytes, Instant::now()) {
            break;
        }
        left = left.saturating_sub(bytes);
        puts_to_sleep(&r.textures, &r.views, object, id);
    }
}

/// The first two steps for the texture `id` of an object.
pub(super) fn puts_to_sleep(textures: &super::textures::Textures, views: &super::views::Views, object: usize, id: u32) {
    if !textures.doze(object, id) {
        return;
    }
    views.doze(object, id);
    // (From this moment on: no list that is begun later finds a view of it.)
    if !textures.dozes(object, id, Instant::now()) {
        // Somebody woke it meanwhile, maybe before the last of its views was written down.
        views.born(object);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEAD: Kind = Kind {
        size: [2560, 1440],
        drawn: true,
        flat: true,
        depth: false,
        twins: false,
        in_place: false,
        shown: false,
        bytes: 28 * MIB,
        least: true,
        written: stale::OLD_PICTURE + LONGER,
        asked: LONGER,
    };

    #[test]
    fn only_plain_pictures_nobody_wants_sleep() {
        assert!(suits(&DEAD));
        let not = [
            Kind { size: [2048, 2048], ..DEAD },
            Kind { size: [512, 288], ..DEAD },
            Kind { flat: false, ..DEAD },
            Kind { drawn: false, ..DEAD },
            Kind { depth: true, ..DEAD },
            Kind { twins: true, ..DEAD },
            Kind { in_place: true, ..DEAD },
            Kind { shown: true, ..DEAD },
            Kind { bytes: MIB, ..DEAD },
            Kind { least: false, ..DEAD },
            Kind { written: DEAD.written - 1, ..DEAD },
            Kind { asked: LONGER - 1, ..DEAD },
        ];
        assert!(not.iter().all(|k| !suits(k)));
    }

    #[test]
    fn so_much_a_minute_and_no_more_once_they_wake() {
        let (mut p, t0) = (Policy::NEW, Instant::now());
        let at = |sec: u64| t0 + Duration::from_secs(sec);
        assert_eq!([(100, 0), (28, 1), (1, 2), (100, 59), (100, 60), (28, 61)].map(|(mib, sec)| p.may(mib * MIB, at(sec))), [true, true, false, false, true, true]);
        assert!((0..WAKES as u64).all(|n| !p.wakes(at(n))));
        assert!(!p.wakes(at(60)), "the first of them was a minute ago");
        assert!(p.wakes(at(60)));
    }
}
