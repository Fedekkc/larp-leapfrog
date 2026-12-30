//! larp-leapfrog 3 (`docs/LEAPFROG3-OWNER.md`): one owner of the card's budget (`CLANCY_FORK_OWNER`; `0`: as leapfrog3.1).
//!
//! * **Who goes first** when the card is short ([`plan`]): render textures that are surely over with ([`super::stale`]), textures of the files kept for
//!   later, textures of the files that lie on the card, a bench for ray builds that nobody uses. Never a target that is drawn into, nor structures rays
//!   walk through: there is no class for those.
//! * **What need not come back** ([`Owner::look`]): Windows puts away what counts least first, and those are the render textures nobody writes any more. So
//!   as much of what is outside as there are such textures is taken off before anybody makes room to bring it back. Windows does not say which it took:
//!   that is a guess, held to the least there was of them since something went out, and it is put to the test once in a while (the reclaim runs all the
//!   same: if memory comes back, the guess was wrong, and it is not made again).
//! * **What was asked back**, by class, for the log and the minute's line ([`asked_back`]). (Which classes go is upstream's since 3.1.9: buffer heaps and
//!   file heaps too. The fork's own `CLANCY_FORK_OWNER_BUFFERS` is no more.)
//!
//! All of it is logic; [`super::files_card::Card::budget`] steps it, before [`super::fork_room`]. (The simulator, `tools/leapfrog3/sim`, runs this file too.)
use std::time::{Duration, Instant};

const MIB: u64 = 1 << 20;
/// As in [`super::fork_room`]: less outside is not spoken of, and from so much on it is brought back.
const WORTH: u64 = 64 * MIB;
const MUCH: u64 = 128 * MIB;
/// All of what is outside was taken for textures nobody needs for so long: the guess is tested.
const TESTS_AFTER: Duration = Duration::from_secs(20);
/// The reclaim has so long to run (it rests for a minute after each, and waits for room), and then the counters have so long to say what came of it.
const RUNS_WITHIN: Duration = Duration::from_secs(90);
const TELLS_AFTER: Duration = Duration::from_secs(10);
/// Until the next one if it could not run.
const RESTS: Duration = Duration::from_secs(120);
/// Until the next test of what stayed outside through one.
const TESTS_AGAIN: Duration = Duration::from_secs(1200);
/// The log hears of the plan so often at the most.
const SAYS_EVERY: Duration = Duration::from_secs(60);

/// What goes, in this order.
pub(super) const CLASSES: [&str; 4] = ["dead render textures", "files' textures kept for later", "files' textures", "idle benches and empty heaps"];

/// How much of each class goes for `want` bytes, of what there is `on_card`: the next one only when the one before has no more.
pub(super) fn plan(on_card: [u64; 4], want: u64) -> [u64; 4] {
    let mut left = want;
    on_card.map(|there| {
        let goes = there.min(left);
        left -= goes;
        goes
    })
}

/// What [`super::fork_room::Room::step`] is to be told.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Seen {
    /// In use, and outside, without the textures nobody needs that lie out there.
    pub(super) used: u64,
    pub(super) outside: u64,
    /// Those.
    pub(super) dead: u64,
    /// The reclaim is to run whatever [`Self::outside`] says.
    pub(super) tests: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Test {
    /// Not before then, unless [`WORTH`] more is outside than there was.
    Rests(Option<(Instant, u64)>),
    /// Asked for, with so much outside, after so many reclaims.
    Asked { since: Instant, outside: u64, reclaims: u64 },
    /// It ran.
    Ran { since: Instant, outside: u64 },
}

/// See the module.
#[derive(Debug)]
pub(super) struct Owner {
    on: bool,
    /// The guess holds as far as anybody knows.
    trusts: bool,
    /// The least there was of textures nobody needs since something is outside.
    least: Option<u64>,
    /// Since when all that is outside has been taken for those.
    hides: Option<Instant>,
    test: Test,
    said: Option<Instant>,
    pub(super) say: Vec<String>,
}

impl Owner {
    pub(super) fn new(on: bool) -> Owner {
        Owner { on, trusts: true, least: None, hides: None, test: Test::Rests(None), said: None, say: Vec::new() }
    }

    /// `used` bytes by DXGI's count, `outside` of them in ordinary memory, `dead` bytes of render textures that count least, `reclaims` so far.
    pub(super) fn look(&mut self, used: u64, outside: u64, dead: u64, reclaims: u64, now: Instant) -> Seen {
        let all = Seen { used, outside, dead: 0, tests: false };
        if !self.on {
            return all;
        }
        if outside < WORTH {
            (self.least, self.hides, self.test) = (None, None, Test::Rests(None));
            return all;
        }
        // (One that somebody writes again comes back with him, or stays outside: then it is one that is missed.)
        let least = self.least.map_or(dead, |l| l.min(dead));
        self.least = Some(least);
        self.tested(outside, reclaims, now);
        if !self.trusts {
            return all;
        }
        let dead = least.min(outside);
        let lives = outside - dead;
        if outside >= MUCH && lives < MUCH {
            let since = *self.hides.get_or_insert(now);
            let rested = matches!(self.test, Test::Rests(until) if until.is_none_or(|(at, was)| now >= at || outside >= was + WORTH));
            if rested && now.saturating_duration_since(since) >= TESTS_AFTER {
                self.test = Test::Asked { since: now, outside, reclaims };
                self.say.push(format!("owner: {} MiB outside are taken for textures nobody needs: put to the test by a reclaim", outside / MIB));
            }
        } else {
            self.hides = None;
        }
        Seen { used: used.saturating_sub(dead), outside: lives, dead, tests: matches!(self.test, Test::Asked { .. }) }
    }

    fn tested(&mut self, outside: u64, reclaims: u64, now: Instant) {
        match self.test {
            Test::Asked { outside: before, reclaims: were, .. } if reclaims > were => self.test = Test::Ran { since: now, outside: before },
            Test::Asked { since, .. } if now.saturating_duration_since(since) >= RUNS_WITHIN => self.test = Test::Rests(Some((now + RESTS, outside))),
            Test::Ran { since, outside: before } if now.saturating_duration_since(since) >= TELLS_AFTER => {
                self.test = Test::Rests(Some((now + TESTS_AGAIN, outside)));
                self.trusts = outside + WORTH > before;
                self.say.push(if self.trusts {
                    format!("owner: a reclaim brought nothing back ({} MiB outside before, {} now): it is not what the picture needs", before / MIB, outside / MIB)
                } else {
                    format!("owner: a reclaim brought memory back ({} MiB outside before, {} now): from here on all that is outside counts", before / MIB, outside / MIB)
                });
            }
            _ => {}
        }
    }

    /// Who goes for `want` bytes. (Now and then a line for the log.)
    pub(super) fn plans(&mut self, on_card: [u64; 4], want: u64, seen: &Seen, now: Instant) -> [u64; 4] {
        if !self.on {
            return [0; 4];
        }
        let goes = plan(on_card, want);
        if want >= WORTH && self.said.is_none_or(|s| now.saturating_duration_since(s) >= SAYS_EVERY) {
            self.said = Some(now);
            let each: Vec<String> = CLASSES.iter().zip(goes.iter().zip(on_card)).map(|(name, (goes, there))| format!("{} of {} MiB of {name}", goes / MIB, there / MIB)).collect();
            self.say.push(format!("owner: {} MiB short; outside: {} MiB nobody needs, {} MiB to bring back; goes first: {}", want / MIB, seen.dead / MIB, seen.outside / MIB, each.join(", then ")));
        }
        goes
    }
}

// ENGINE: what is below is not the simulator's.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

/// How many reclaims ran, and what of the plan waits for who does it.
static RECLAIMS: AtomicU64 = AtomicU64::new(0);
static TESTS: AtomicBool = AtomicBool::new(false);
static OUTSIDE: AtomicU64 = AtomicU64::new(u64::MAX);
/// Bytes of textures kept for later, and of benches and heaps with nothing in them: who has them says so.
static KEPT: AtomicU64 = AtomicU64::new(0);
static IDLE: AtomicU64 = AtomicU64::new(0);

pub(super) fn reclaims() -> u64 {
    RECLAIMS.load(Relaxed)
}

/// What a look came to, for [`super::hooks`] and [`super::files_card::Card::fetch_back`].
pub(super) fn found(seen: &Seen) {
    OUTSIDE.store(seen.outside, Relaxed);
    TESTS.store(seen.tests, Relaxed);
}

/// What of `believed` bytes outside is to come back.
pub(super) fn to_bring_back(believed: u64) -> u64 {
    if TESTS.load(Relaxed) { believed } else { OUTSIDE.load(Relaxed).min(believed) }
}

pub(super) fn set_kept(bytes: u64) {
    KEPT.store(bytes, Relaxed);
}

pub(super) fn set_idle(bytes: u64) {
    IDLE.store(bytes, Relaxed);
}

/// Every so many frames `bytes` is asked.
pub(super) fn look_at_idle(bytes: impl FnOnce() -> u64) {
    static FRAMES: AtomicU64 = AtomicU64::new(0);
    if super::fork_room::active() && FRAMES.fetch_add(1, Relaxed).is_multiple_of(60) {
        set_idle(bytes());
    }
}

/// `CLANCY_FORK_RECLAIM=1`: the fork asks for reclaims of its own, and they run with the room the fork counts. Unasked (the profile has `0`, until it
/// has been seen on a card) the fork never asks for one, and upstream's own runs with as much room as upstream wants for it.
pub(super) fn reclaim_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| reclaim_asked(super::fork_profile::var("CLANCY_FORK_RECLAIM").as_deref()))
}

fn reclaim_asked(said: Option<&str>) -> bool {
    said.is_some_and(|v| !v.trim().is_empty() && !super::fork_profile::is_no(v))
}

/// Upstream's reclaim (3.1.6) runs without headroom from so much outside on ([`super::strayed::RECLAIM_FORCED_OUTSIDE`]). Whether the fork holds it back:
/// the counter has that much, and what is believed of it, or missed, is less.
fn holds_back(counted: u64, missed: u64, forced: u64) -> bool {
    counted >= forced && missed < forced
}

/// Says so once a minute, with the three numbers: a log shows whether the reclaim did not run because of the fork.
pub(super) fn held_back(counted: u64, believed: u64, missed: u64) {
    static SAID: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    if !super::fork_room::active() || !super::strayed::reclaim_on() || !holds_back(counted, missed, super::strayed::RECLAIM_FORCED_OUTSIDE) {
        return;
    }
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    if said.is_none_or(|s| s.elapsed() >= SAYS_EVERY) {
        *said = Some(Instant::now());
        tracing::info!(
            "leapfrog3: reclaim: {} MiB outside by the counter, {} believed, {} missed: upstream's reclaim for much outside waits (CLANCY_FORK_OWNER=0: what is believed counts; CLANCY_FORK=0: all the counter says)",
            counted / MIB,
            believed / MIB,
            missed / MIB
        );
    }
}

/// Whether there is room for a reclaim of `outside` bytes.
pub(super) fn fits(used: u64, outside: u64, room: u64) -> bool {
    if reclaim_on() { super::fork_room::fits(used, outside, room) } else { super::strayed::has_headroom(used, room) }
}

/// `GatherRaymarchedLocalLightsClassified16` (the lamps' light in the fog) and `CS_ScreenProbes_ActivateRays` (indirect light). A player's frame went from
/// 50 to 77 ms when 431 MiB lay outside instead of 256, nearly all of it in one dispatch of each.
const VITAL: [u64; 2] = [0x6697_dff1_5287_e544, 0x39f0_e9ae_b156_a61c];
/// What they bind is looked at every so many frames.
const LOOKS: u32 = 600;

/// The textures this program (by its number) binds are to be known: they never go ([`super::views::Views::vital`]).
#[inline]
pub(super) fn is_vital(program: Option<u64>) -> bool {
    static SEEN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
    let Some(i) = program.and_then(|p| VITAL.iter().position(|v| *v == p)) else { return false };
    if !super::fork_room::active() || !on() {
        return false;
    }
    // (Its frame and one; noughts: never.)
    let (now, seen) = (super::stale::now(), SEEN[i].load(Relaxed));
    let due = seen == 0 || u64::from(now) + 1 >= seen + u64::from(LOOKS);
    if due {
        SEEN[i].store(u64::from(now) + 1, Relaxed);
    }
    due
}

/// `CLANCY_FORK_OWNER`.
pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| super::fork_profile::var("CLANCY_FORK_OWNER").is_none_or(|v| !super::fork_profile::is_no(&v)))
}

/// The bytes of each class, `dead` and those of the files' textures on the card given.
pub(super) fn stock(dead: u64, files: u64) -> [u64; 4] {
    let kept = KEPT.load(Relaxed).min(files);
    [dead, kept, files - kept, IDLE.load(Relaxed)]
}

/// The classes a reclaim asks back, in the order they go in: what never goes, ray heaps, render textures, and upstream 3.1.9's buffer heaps and
/// file heaps.
pub(super) const ASKED: usize = 5;
/// Of the last reclaim: the bytes that were put away and asked back of each class, and how long all of it took (microseconds).
static LAST: [AtomicU64; ASKED] = [const { AtomicU64::new(0) }; ASKED];
static LAST_TOOK: AtomicU64 = AtomicU64::new(0);
/// Of all reclaims: the same bytes, and the longest (microseconds).
static EVER: [AtomicU64; ASKED] = [const { AtomicU64::new(0) }; ASKED];
static LONGEST: AtomicU64 = AtomicU64::new(0);

/// What of each class went through when `done` of them all did, the first ones first: an item counts as its class's bytes by its count.
fn went(classes: &[(&str, usize, u64)], done: usize) -> Vec<u64> {
    let mut left = done;
    classes
        .iter()
        .map(|&(_, count, bytes)| {
            let n = count.min(left);
            left -= n;
            if count == 0 { 0 } else { (u128::from(bytes) * n as u128 / count as u128) as u64 }
        })
        .collect()
}

/// A reclaim ran: what was asked back of each class (how many, bytes), `done` of them all went through, in so many milliseconds. For the log, and
/// kept for [`super::fork_watch`] ([`asked_last`]).
pub(super) fn asked_back(classes: &[(&str, usize, u64)], done: usize, ms: f64) -> String {
    RECLAIMS.fetch_add(1, Relaxed);
    let through = went(classes, done);
    for (i, bytes) in through.iter().take(ASKED).enumerate() {
        LAST[i].store(*bytes, Relaxed);
        EVER[i].fetch_add(*bytes, Relaxed);
    }
    let took = (ms * 1000.0) as u64;
    LAST_TOOK.store(took, Relaxed);
    LONGEST.fetch_max(took, Relaxed);
    let each: Vec<String> = classes.iter().zip(&through).map(|((name, count, bytes), went)| format!("{name} {} of {} MiB in {count}", went / MIB, bytes / MIB)).collect();
    format!("owner: asked back in {ms:.1} ms: {}", each.join(", "))
}

/// For the minute's line: bytes of each class in the last reclaim and in all, and milliseconds of the last and of the longest.
pub(super) fn asked_last() -> ([u64; ASKED], [u64; ASKED], [u64; 2]) {
    let n = |v: &AtomicU64| v.load(Relaxed);
    (std::array::from_fn(|i| n(&LAST[i])), std::array::from_fn(|i| n(&EVER[i])), [n(&LAST_TOOK) / 1000, n(&LONGEST) / 1000])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(t0: Instant, sec: u64) -> Instant {
        t0 + Duration::from_secs(sec)
    }

    #[test]
    fn the_next_class_goes_only_when_the_one_before_has_no_more() {
        let there = [100, 50, 300, 20];
        assert_eq!(plan(there, 0), [0; 4]);
        assert_eq!(plan(there, 80), [80, 0, 0, 0]);
        assert_eq!(plan(there, 130), [100, 30, 0, 0]);
        assert_eq!(plan(there, 460), [100, 50, 300, 10]);
        assert_eq!(plan(there, u64::MAX), there, "and there is no class for what is in use");
    }

    #[test]
    fn what_nobody_needs_does_not_have_to_come_back() {
        let (mut o, t0) = (Owner::new(true), Instant::now());
        let mut look = |outside: u64, dead: u64, sec: u64| {
            let s = o.look(6600 * MIB, outside * MIB, dead * MIB, 0, at(t0, sec));
            (s.used / MIB, s.outside / MIB, s.dead / MIB)
        };
        assert_eq!(look(0, 400, 0), (6600, 0, 0));
        assert_eq!(look(256, 408, 1), (6344, 0, 256));
        assert_eq!(look(256, 120, 2), (6480, 136, 120), "somebody writes some of them again: they are missed out there");
        assert_eq!(look(256, 400, 3), (6480, 136, 120), "others that are over with by now were not what went");
        assert_eq!(look(30, 400, 4), (6600, 30, 0));
        assert_eq!(look(300, 200, 5), (6400, 100, 200), "counted anew");
    }

    #[test]
    fn off_it_changes_nothing() {
        let (mut o, now) = (Owner::new(false), Instant::now());
        assert_eq!(o.look(6600, 256 * MIB, 400 * MIB, 0, now), Seen { used: 6600, outside: 256 * MIB, dead: 0, tests: false });
        assert_eq!((o.plans([1; 4], 1000 * MIB, &Seen::default(), now), o.say.len()), ([0; 4], 0));
    }

    /// Up to the test; then the reclaim runs, and so much is outside after it.
    fn put_to_the_test(after: u64) -> (Owner, Seen) {
        let (mut o, t0) = (Owner::new(true), Instant::now());
        let look = |o: &mut Owner, outside: u64, reclaims: u64, sec: u64| o.look(6600 * MIB, outside * MIB, 400 * MIB, reclaims, at(t0, sec));
        assert!(!look(&mut o, 256, 0, 0).tests && !look(&mut o, 256, 0, 19).tests);
        assert!(look(&mut o, 256, 0, 20).tests);
        assert!(look(&mut o, 256, 0, 50).tests, "until it runs");
        assert!(!look(&mut o, 256, 1, 51).tests);
        look(&mut o, after, 1, 62);
        let seen = look(&mut o, 256, 1, 63);
        assert!(!look(&mut o, 256, 1, 700).tests, "not again so soon");
        (o, seen)
    }

    #[test]
    fn a_guess_that_was_wrong_is_not_made_again() {
        let (mut o, seen) = put_to_the_test(256);
        assert!(o.trusts && seen.outside == 0, "nothing came back: it was right");
        assert!(o.look(6600 * MIB, 320 * MIB, 400 * MIB, 1, Instant::now() + Duration::from_secs(701)).tests, "more went out: that may be something else");
        let (o, seen) = put_to_the_test(100);
        assert!(!o.trusts && seen.outside == 256 * MIB, "something did");
        assert_eq!(o.say.len(), 2, "{:?}", o.say);
    }

    #[test]
    fn a_test_nobody_could_run_says_nothing() {
        let (mut o, t0) = (Owner::new(true), Instant::now());
        let mut look = |sec: u64| o.look(6600 * MIB, 256 * MIB, 400 * MIB, 0, at(t0, sec)).tests;
        assert_eq!([0, 20, 109, 110, 200, 230].map(&mut look), [false, true, true, false, false, true]);
        assert!(o.trusts);
    }

    #[test]
    fn the_log_hears_of_the_plan_once_a_minute() {
        let (mut o, t0) = (Owner::new(true), Instant::now());
        let seen = Seen { outside: 40 * MIB, dead: 216 * MIB, ..Seen::default() };
        for sec in 0..120 {
            assert_eq!(o.plans([200 * MIB, 0, 164 * MIB, 32 * MIB], 300 * MIB, &seen, at(t0, sec)), [200 * MIB, 0, 100 * MIB, 0]);
        }
        assert_eq!(o.say.len(), 2);
        assert!(o.say[0].starts_with("owner: 300 MiB short; outside: 216 MiB nobody needs, 40 MiB to bring back; goes first: 200 of 200 MiB of dead render textures, then 0 of 0 MiB of files' textures kept for later, then 100 of 164"), "{}", o.say[0]);
    }

    #[test]
    fn the_fork_asks_for_reclaims_only_when_told_to() {
        assert_eq!([None, Some(""), Some("0"), Some(" off "), Some("1"), Some("on")].map(reclaim_asked), [false, false, false, false, true, true]);
        // Upstream's reclaim for much outside is held back only where the counter would start it and what is missed would not.
        assert_eq!([(255, 0), (256, 255), (414, 0), (256, 256), (414, 300)].map(|(counted, missed)| holds_back(counted * MIB, missed * MIB, 256 * MIB)), [false, true, true, false, false]);
    }

    #[test]
    fn a_reclaim_says_what_went_of_each_class() {
        let classes = [("what never goes", 2, 64 * MIB), ("ray heaps", 100, 200 * MIB), ("render textures", 0, 0), ("buffer heaps", 400, 1600 * MIB), ("file heaps", 4, 256 * MIB)];
        assert_eq!(went(&classes, 506), [64 * MIB, 200 * MIB, 0, 1600 * MIB, 256 * MIB]);
        // (It broke off in the buffers' heaps: the files' were never put away.)
        assert_eq!(went(&classes, 202), [64 * MIB, 200 * MIB, 0, 400 * MIB, 0]);
        let before = reclaims();
        let line = asked_back(&classes, 202, 12.34);
        assert_eq!(line, "owner: asked back in 12.3 ms: what never goes 64 of 64 MiB in 2, ray heaps 200 of 200 MiB in 100, render textures 0 of 0 MiB in 0, buffer heaps 400 of 1600 MiB in 400, file heaps 0 of 256 MiB in 4");
        let (last, ever, [took, longest]) = asked_last();
        assert_eq!((last.map(|b| b / MIB), took, reclaims()), ([64, 200, 0, 400, 0], 12, before + 1));
        assert!(ever[3] >= 400 * MIB && longest >= 12);
    }

    #[test]
    fn what_is_kept_is_part_of_the_files() {
        set_kept(50);
        set_idle(7);
        assert_eq!([stock(3, 200), stock(3, 20)], [[3, 50, 150, 7], [3, 20, 0, 7]]);
        (set_kept(0), set_idle(0));
    }
}
