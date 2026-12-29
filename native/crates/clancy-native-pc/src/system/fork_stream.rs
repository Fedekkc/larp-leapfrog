//! larp-leapfrog 3 (`docs/LEAPFROG3-PREVENCION.md`): the budgets of what is streamed ([`super::aim`]) follow what the card really gives us.
//!
//! Upstream lets them grow while 128 MiB are left before a tenth of the card (664 MiB of a budget of 6646), and takes them back in the very second there
//! is less. Here the goal is what is streamed now and what is left of the budget after everything else we have, the reserve
//! (`render/fork_reserve.rs`) and the textures that already lie beside the card for want of room:
//!
//! * it takes 15 seconds without room until they fall, two sixteenths a second as upstream: a peak that passes changes nothing;
//! * they rise by a sixteenth every five seconds after ten with room, only while nothing of ours lies beside the card, and not again for a
//!   minute after they fell (two, four, eight, where that did not last).
//!
//! Never under what upstream begins with nor over the console's: [`super::aim::Aim`] sees to that. `CLANCY_FORK_STREAM=0` (the profile's since 3.2; `=1` asks for this): upstream's way. With
//! `CLANCY_STREAM_BUDGET_MB` nothing of this runs.
use std::time::{Duration, Instant};

use super::aim::ROOM;

const MIB: u64 = 1 << 20;
const FALLS_AFTER: Duration = Duration::from_secs(15);
const RISES_AFTER: Duration = Duration::from_secs(10);
const RISES_EVERY: Duration = Duration::from_secs(5);
const REST: Duration = Duration::from_secs(60);
const REST_MOST: Duration = Duration::from_secs(480);
/// What rose and stayed for so long was right: the next rest is a short one again.
const LASTED: Duration = Duration::from_secs(300);
/// Of the textures' budget the engine leaves so much alone.
const LEFT_ALONE: u64 = 200 * MIB;
/// Outside the card from so much on counts.
const WORTH: u64 = 64 * MIB;

/// A look, once a second.
#[derive(Clone, Copy, Debug)]
pub(super) struct Look {
    pub(super) used: u64,
    pub(super) budget: u64,
    pub(super) cushion: u64,
    pub(super) later: u64,
    pub(super) beside: u64,
    pub(super) outside: u64,
    /// What there is of all kinds, and what they may have.
    pub(super) streamed: u64,
    pub(super) shares: u64,
    /// The world has stood for a while, and the PC has memory to spare.
    pub(super) more: bool,
    /// The budgets are where they began.
    pub(super) at_least: bool,
}

impl Look {
    /// What is left of the card for what is streamed; below nought: what is too much.
    fn left(&self) -> i64 {
        self.budget as i64 - self.cushion as i64 - self.used.saturating_sub(self.later) as i64 - self.beside as i64
    }

    /// The same for more of it: textures kept for later stay, and what the budgets allow already but is not there yet is on its way.
    fn left_for_more(&self) -> i64 {
        let coming = self.shares.saturating_sub(LEFT_ALONE).saturating_sub(self.streamed);
        self.budget as i64 - self.cushion as i64 - self.used as i64 - coming as i64
    }

    /// How much could be streamed in.
    fn goal(&self) -> u64 {
        self.streamed.saturating_add_signed(self.left())
    }

    fn says(&self, what: &str) -> String {
        format!(
            "stream: {what}: goal {} MiB, {} streamed in, budgets {} (card: {} of {} MiB used, {} to stay free, {} of textures beside it)",
            self.goal() / MIB,
            self.streamed / MIB,
            self.shares / MIB,
            self.used / MIB,
            self.budget / MIB,
            self.cushion / MIB,
            self.beside / MIB
        )
    }
}

#[derive(Debug, Default)]
pub(super) struct Stream {
    none_since: Option<Instant>,
    room_since: Option<Instant>,
    falling: bool,
    rising: bool,
    rose: Option<Instant>,
    rest_until: Option<Instant>,
    rest: Option<Duration>,
}

impl Stream {
    pub(super) const fn new() -> Stream {
        Stream { none_since: None, room_since: None, falling: false, rising: false, rose: None, rest_until: None, rest: None }
    }

    /// What [`super::aim::Aim::step`] is to take for what the card has left (nought: all stays), and a line for the log.
    pub(super) fn step(&mut self, look: &Look, now: Instant) -> (i64, Option<String>) {
        // (How long it has been so, without a break.)
        let since = |at: &mut Option<Instant>, so: bool| {
            if !so {
                *at = None;
            }
            if so { now.saturating_duration_since(*at.get_or_insert(now)) } else { Duration::ZERO }
        };
        let left = look.left();
        let none = since(&mut self.none_since, left < 0);
        if left < 0 {
            self.room_since = None;
            self.rising = false;
            if none < FALLS_AFTER || look.at_least {
                self.falling = false;
                return (0, None);
            }
            if self.falling {
                return (left, None);
            }
            self.falling = true;
            let lasted = self.rose.is_none_or(|r| now.saturating_duration_since(r) >= LASTED);
            let rest = if lasted { REST } else { self.rest.map_or(REST, |r| (r * 2).min(REST_MOST)) };
            self.rest = Some(rest);
            self.rest_until = Some(now + rest);
            return (left, Some(look.says("no room for 15 s, the budgets fall")));
        }
        self.falling = false;
        let more = look.left_for_more();
        let room = since(&mut self.room_since, more >= ROOM && look.more && look.beside == 0 && look.outside < WORTH);
        if self.room_since.is_none() {
            self.rising = false;
        }
        let rested = self.rest_until.is_none_or(|r| now >= r) && self.rose.is_none_or(|r| now.saturating_duration_since(r) >= RISES_EVERY);
        if room < RISES_AFTER || !rested {
            return (0, None);
        }
        self.rose = Some(now);
        let first = !std::mem::replace(&mut self.rising, true);
        (more, first.then(|| look.says("there is room, the budgets may rise")))
    }
}

#[cfg(test)]
mod tests {
    use super::super::aim::{Aim, KINDS, TEXTURES};
    use super::*;

    const OWN: [u64; KINDS] = [1029 * MIB, 96 * MIB, 100 * MIB, 80 * MIB, 100 * MIB, 16 * MIB, 8 * MIB, 16 * MIB, MIB, 0];

    /// A player's RX 6600 with `used` MiB; nothing kept for later, nothing beside.
    fn look(used: u64) -> Look {
        Look { used: used * MIB, budget: 6646 * MIB, cushion: 300 * MIB, later: 0, beside: 0, outside: 0, streamed: 790 * MIB, shares: 990 * MIB, more: true, at_least: false }
    }

    fn at(t0: Instant, sec: u64) -> Instant {
        t0 + Duration::from_secs(sec)
    }

    #[test]
    fn the_goal_is_what_the_budget_leaves() {
        let l = look(6000);
        assert_eq!((l.left() / MIB as i64, l.goal() / MIB), (346, 1136));
        let l = Look { beside: 815 * MIB, ..look(6300) };
        assert_eq!((l.left() / MIB as i64, l.goal() / MIB), (46 - 815, 21), "what lies beside the card has no room on it");
        assert_eq!(Look { later: 100 * MIB, ..look(6400) }.left() / MIB as i64, 46, "what is only kept makes room");
        assert_eq!(Look { streamed: 700 * MIB, ..look(6000) }.left_for_more() / MIB as i64, 256, "what is still to come counts");
    }

    #[test]
    fn a_peak_of_less_than_15_seconds_changes_nothing() {
        let (mut s, t0) = (Stream::new(), Instant::now());
        for sec in 0..300 {
            // 14 seconds over, one of rest, and again.
            let (left, says) = s.step(&look(if sec % 15 < 14 { 6600 } else { 6300 }), at(t0, sec));
            assert_eq!((left, says), (0, None), "{sec}");
        }
    }

    #[test]
    fn it_falls_after_15_seconds_and_says_so_once() {
        let (mut s, t0) = (Stream::new(), Instant::now());
        for sec in 0..15 {
            assert_eq!(s.step(&look(6600), at(t0, sec)).0, 0);
        }
        let (left, says) = s.step(&look(6600), at(t0, 15));
        assert!(left < 0 && says.unwrap().contains("fall"));
        assert_eq!(s.step(&look(6600), at(t0, 16)), (-254 * MIB as i64, None));
        assert_eq!(s.step(&Look { at_least: true, ..look(6600) }, at(t0, 17)), (0, None), "nothing more to take");
    }

    #[test]
    fn it_rises_slowly_and_only_with_nothing_beside_the_card() {
        let rises = |l: Look| {
            let (mut s, t0) = (Stream::new(), Instant::now());
            (0..60).filter(|&sec| s.step(&l, at(t0, sec)).0 > 0).collect::<Vec<u64>>()
        };
        assert_eq!(rises(look(6100)), [10, 15, 20, 25, 30, 35, 40, 45, 50, 55]);
        let none: [u64; 0] = [];
        assert_eq!(rises(look(6219)), none, "less than 128 MiB");
        for l in [Look { beside: 16 * MIB, ..look(5800) }, Look { outside: 64 * MIB, ..look(5800) }, Look { more: false, ..look(5800) }] {
            assert_eq!(rises(l), none);
        }
    }

    #[test]
    fn a_rise_that_does_not_last_is_tried_less_and_less_often() {
        let (mut s, t0) = (Stream::new(), Instant::now());
        let (mut falls, mut higher) = (Vec::new(), false);
        for sec in 0..1500 {
            // What it gets is too much each time.
            let l = Look { at_least: !higher, ..look(if higher { 6500 } else { 6000 }) };
            let (left, _) = s.step(&l, at(t0, sec));
            if left < 0 {
                falls.push(sec);
            }
            higher = if left == 0 { higher } else { left > 0 };
        }
        let gaps: Vec<u64> = falls.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(gaps.len() >= 4 && gaps.windows(2).all(|g| g[1] >= g[0]) && gaps[0] >= 60 && gaps[3] >= 480, "{gaps:?}");
    }

    /// The whole of it with the engine's budgets: what is streamed takes what it gets, and everything else wobbles by a player's p95.
    #[test]
    fn with_the_budgets_it_settles_and_does_not_swing() {
        let (mut s, t0) = (Stream::new(), Instant::now());
        let mut aim = Aim::new(OWN, 2725 * MIB, 3977 * MIB);
        let least = aim.now;
        let mut changes = 0;
        for sec in 0..1800 {
            let mut kinds = aim.now;
            kinds[TEXTURES] -= LEFT_ALONE;
            let streamed: u64 = kinds.iter().sum();
            let others = (5050 + if sec % 10 < 5 { 84 } else { 0 }) * MIB;
            let l = Look { used: others + streamed, streamed, shares: aim.now.iter().sum(), at_least: aim.end() == Some(false), ..look(0) };
            let (left, _) = s.step(&l, at(t0, sec));
            changes += usize::from(aim.step(kinds, Some(left), left > 0));
            assert!(l.used < 6646 * MIB, "never over the budget");
        }
        assert!(aim.now[TEXTURES] > least[TEXTURES], "it had room for more");
        assert!(changes <= 16, "{changes}");
    }
}
