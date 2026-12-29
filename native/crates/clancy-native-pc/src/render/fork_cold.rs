//! larp-leapfrog 3 (`docs/LEAPFROG3-CACHE.md`): which of the files' textures lie on the card when not all of them fit.
//!
//! Upstream sends the textures of the emptiest heap beside the card, and every new one once the card is full: what was asked for a moment ago is read
//! over the bus, and what nobody has looked at for an hour keeps its place. Nobody knows what the card reads. What is known is when the title last
//! **asked** for a texture (a handle for it, other levels of it, a view of it written, [`Mark::touch`]) and whether anybody still has it
//! ([`Mark::keep`]): a texture is *hot* for [`HOT`] seconds after that, *cold* after [`COLD`], and in between neither, so that none goes to and fro.
//! That is a guess at what is read ([`Sum::read`]): a texture the title asked for once and draws all the time (the player's own) looks cold.
//!
//! * `CLANCY_FORK_COLD=1` (asked for by name: the profile has `0` since 3.2, until it has been seen on a card): of the heaps that may leave the card, the one the card is likely to read least of goes ([`out_key`]), what
//!   the title asked for last moves first, and finds the places that are free on the card; the one it reads most of comes back first ([`back_key`]);
//!   and hot textures beside the card move into places that are free on it, the hottest first ([`Exchange::plan`]).
//! * `=2`: cold textures on the card make room for hot ones beside it as well, one for one.
//! * `0`: upstream's choice.
//!
//! No more than `CLANCY_FORK_COLD_MBPS` (8) MiB a second move so, and as much again because a heap was chosen that is not the emptiest ([`afforded`]);
//! none again within [`DWELL`] seconds, and none for less than [`BAND`]. Once a minute
//! a line says how hot what lies beside the card is ([`Minute`]), whatever the switch says: that is what two runs are held against each other by.
//!
//! All of it is pure; [`super::files_card`] does what it says.
use std::cmp::Reverse;
use std::collections::VecDeque;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::time::Instant;

use super::fork_profile;

const MIB: u64 = 1 << 20;

/// A texture the title asked for no longer ago than this (seconds) is hot, and one it has not asked for since this is cold.
pub(super) const HOT: u32 = 30;
pub(super) const COLD: u32 = 120;
/// One that moved for this module stays where it is for so long.
pub(super) const DWELL: u32 = 30;
/// One that goes back within so long of having come is counted: it went to and fro.
const FRO: u32 = 600;
/// Cold textures make room only when so many bytes of hot ones wait for it.
pub(super) const BAND: u64 = 8 * MIB;
/// So much of what is free on the card is left to new textures.
const SLACK: u64 = 8 * MIB;
/// Smaller textures stay where they are: moving one costs more than reading it.
pub(super) const LEAST: u64 = 64 << 10;
/// Bytes a second that move, and the most the player may ask for.
const RATE: u64 = 8 * MIB;
const RATE_MOST: u64 = 64 * MIB;
/// Textures that move at a look, each way.
const AT_ONCE: usize = 64;
/// A place on the card is free so long after its texture was sent beside it, at the latest.
const OWED: u32 = 5;
/// Seconds' worth of the rate that is saved up for a heap that is not the emptiest ([`refill`]).
const SAVED: u32 = 8;
/// How often the line comes (seconds).
const MINUTE: u32 = 60;

/// What the environment asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Settings {
    /// 0: upstream's choice. 1: the coldest heap goes, the hottest textures come back. 2: cold textures make room for hot ones too.
    pub(super) level: u8,
    /// Bytes a second that move for it.
    pub(super) rate: u64,
    /// The line a minute (`CLANCY_FORK_WATCH`).
    pub(super) watch: bool,
}

impl Settings {
    pub(super) const OFF: Settings = Settings { level: 0, rate: RATE, watch: false };

    /// `get`: the fork's switches as the profile has them (none when the fork is off).
    pub(super) fn of(get: impl Fn(&str) -> Option<String>, watch: bool) -> Settings {
        let level = match get("CLANCY_FORK_COLD").map(|v| v.trim().to_ascii_lowercase()) {
            None => 0,
            Some(v) if v.is_empty() || fork_profile::is_no(&v) => 0,
            Some(v) if v == "2" => 2,
            Some(_) => 1,
        };
        let rate = get("CLANCY_FORK_COLD_MBPS").and_then(|v| v.trim().parse::<u64>().ok()).map_or(RATE, |m| m.saturating_mul(MIB).clamp(MIB, RATE_MOST));
        Settings { level, rate, watch }
    }

    pub(super) fn line(&self) -> String {
        match self.level {
            0 => format!("off (upstream chooses what lies beside the card){}", if self.watch { "; the line a minute comes all the same" } else { "" }),
            level => format!(
                "the heap the title asked least of leaves the card first, hot textures (asked for within {HOT} s) come back into free places first{}; {} MiB a second at the most, cold after {COLD} s, none again within {DWELL} s",
                if level >= 2 { ", cold ones make room for them" } else { "" },
                self.rate / MIB
            ),
        }
    }
}

static SETTINGS: OnceLock<Settings> = OnceLock::new();

/// The settings are read, once [`fork_profile`] knows the card. (Not kept in tests: other modules' tests in the same process go by upstream's.)
pub(super) fn begin() -> Settings {
    let watch = !std::env::var("CLANCY_FORK_WATCH").ok().is_some_and(|v| fork_profile::is_no(&v));
    let s = Settings::of(fork_profile::var, watch);
    if cfg!(test) {
        return Settings::OFF;
    }
    *SETTINGS.get_or_init(|| s)
}

pub(super) fn settings() -> Settings {
    SETTINGS.get().copied().unwrap_or(Settings::OFF)
}

/// Seconds since the first look at the clock, from 1 on: what the marks are in. (A texture is touched from every thread that draws: none of them asks
/// Windows for the time.)
static NOW: AtomicU32 = AtomicU32::new(1);
static BEGAN: OnceLock<Instant> = OnceLock::new();

pub(super) fn now() -> u32 {
    NOW.load(Relaxed)
}

/// Whoever looks after the textures looks at the clock.
pub(super) fn look() -> u32 {
    let s = BEGAN.get_or_init(Instant::now).elapsed().as_secs().min(u64::from(u32::MAX >> 2)) as u32 + 1;
    NOW.fetch_max(s, Relaxed).max(s)
}

/// What is known of a texture's use.
#[derive(Debug)]
pub(super) struct Mark {
    touched: AtomicU32,
    /// When it last moved for this module (0: never), and in the highest bit whether that was to beside the card.
    moved: AtomicU32,
    kept: AtomicBool,
}

const BESIDE: u32 = 1 << 31;

impl Mark {
    /// Of a texture the title asks for just now.
    pub(super) fn new() -> Mark {
        Mark::at(now())
    }

    fn at(second: u32) -> Mark {
        Mark { touched: AtomicU32::new(second), moved: AtomicU32::new(0), kept: AtomicBool::new(false) }
    }

    /// The title asked for it, or wrote a view of it.
    pub(super) fn touch(&self) {
        self.touched.store(now(), Relaxed);
    }

    pub(super) fn touched(&self) -> u32 {
        self.touched.load(Relaxed)
    }

    /// Nobody has it any more (it is kept for later), or somebody has it again.
    pub(super) fn keep(&self, kept: bool) {
        self.kept.store(kept, Relaxed);
    }

    /// It moved for this module, beside the card or back.
    pub(super) fn went(&self, beside: bool) {
        self.moved.store(now() & !BESIDE | if beside { BESIDE } else { 0 }, Relaxed);
    }

    /// The same of one with so many bytes, at this moment.
    pub(super) fn seen(&self, bytes: u64) -> One {
        let moved = self.moved.load(Relaxed);
        One { bytes, touched: self.touched(), moved: (moved != 0).then_some((moved & !BESIDE, moved & BESIDE != 0)), kept: self.kept.load(Relaxed) }
    }
}

/// A texture as the plan sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct One {
    pub(super) bytes: u64,
    pub(super) touched: u32,
    /// When it last moved for this module, and whether that was to beside the card.
    pub(super) moved: Option<(u32, bool)>,
    pub(super) kept: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Heat {
    Cold,
    Warm,
    Hot,
}

pub(super) fn heat(now: u32, one: &One) -> Heat {
    let age = now.saturating_sub(one.touched);
    if one.kept || age >= COLD {
        Heat::Cold
    } else if age <= HOT {
        Heat::Hot
    } else {
        Heat::Warm
    }
}

/// Whether a texture of this heat that lies there (`beside` the card, or on it) may move for this module at this level.
pub(super) fn wanted(level: u8, heat: Heat, beside: bool) -> bool {
    match (beside, heat) {
        (true, Heat::Hot) => level >= 1,
        (false, Heat::Cold) => level >= 2,
        _ => false,
    }
}

/// Bytes of some textures, by their heat. (`cold` has those nobody has, `kept`, in it.)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Sum {
    pub(super) hot: u64,
    pub(super) warm: u64,
    pub(super) cold: u64,
    pub(super) kept: u64,
}

impl Sum {
    pub(super) fn add(&mut self, now: u32, one: &One) {
        match heat(now, one) {
            Heat::Hot => self.hot += one.bytes,
            Heat::Warm => self.warm += one.bytes,
            Heat::Cold => self.cold += one.bytes,
        }
        if one.kept {
            self.kept += one.bytes;
        }
    }

    pub(super) fn all(&self) -> u64 {
        self.hot + self.warm + self.cold
    }

    /// MiB of them the card is likely to read: all that is hot, half of what is neither, a quarter of what is cold (the title may draw it all the
    /// same), and nothing of what nobody has. In whole MiB: what differs by less is the same.
    pub(super) fn read(&self) -> u64 {
        (self.hot + self.warm / 2 + self.cold.saturating_sub(self.kept) / 4) / MIB
    }
}

/// Of the heaps that may leave the card, the one with the least of this goes: the one the card reads least of, and of those the emptiest.
pub(super) fn out_key(sum: &Sum, used: u64) -> (u64, u64) {
    (sum.read(), used)
}

/// Of the heaps that may come back, the one with the most of this does: the one the card reads most of, and of those the emptiest.
pub(super) fn back_key(sum: &Sum, used: u64) -> (u64, Reverse<u64>) {
    (sum.read(), Reverse(used))
}

/// Upstream would empty the heap `least` (which, and its bytes in use), this module `chosen`: that one it is, and the bytes it has more are spent, if
/// there are so many `tokens`; else upstream's.
pub(super) fn afforded(least: (usize, u64), chosen: (usize, u64), tokens: u64) -> (usize, u64) {
    let more = chosen.1.saturating_sub(least.1);
    if more <= tokens { (chosen.0, more) } else { (least.0, 0) }
}

/// The bytes that may move for that, after so many seconds: no more than eight seconds' worth is saved up (a whole heap or two).
pub(super) fn refill(tokens: u64, rate: u64, seconds: u32) -> u64 {
    tokens.saturating_add(rate * u64::from(seconds.min(SAVED))).min(rate * u64::from(SAVED))
}

/// What is to move at a look: which of the textures on the card go beside it, and which of those beside it come back.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Plan {
    pub(super) out: Vec<usize>,
    pub(super) back: Vec<usize>,
    /// How many of them go back where they came from not long ago.
    pub(super) fro: u32,
}

/// Hot textures beside the card for places on it, at a rate.
#[derive(Debug, Default)]
pub(super) struct Exchange {
    /// Bytes that may move now, and when that was counted last.
    tokens: u64,
    at: u32,
    /// Bytes sent beside the card whose places are not free yet, and when.
    owed: VecDeque<(u32, u64)>,
}

impl Exchange {
    /// `card`: the cold textures on the card that may go (none: none goes). `beside`: the hot ones beside it. `free`, `longest`: bytes nobody has in the
    /// heaps on the card, and the longest stretch of them.
    pub(super) fn plan(&mut self, s: &Settings, now: u32, card: &[One], beside: &[One], free: u64, longest: u64) -> Plan {
        let passed = u64::from(now.saturating_sub(self.at).min(2));
        self.at = now;
        self.tokens = (self.tokens + s.rate * passed).min(2 * s.rate);
        while self.owed.front().is_some_and(|&(at, _)| now.saturating_sub(at) >= OWED) {
            self.owed.pop_front();
        }
        let mut plan = Plan::default();
        if s.level == 0 {
            return plan;
        }
        let rests = |o: &One| o.moved.is_some_and(|(at, _)| now.saturating_sub(at) < DWELL);
        let fro = |o: &One, beside: bool| u32::from(o.moved.is_some_and(|(at, to)| to != beside && now.saturating_sub(at) < FRO));
        // The hottest first, and of those the largest.
        let mut hot: Vec<usize> = (0..beside.len()).filter(|&i| beside[i].bytes >= LEAST && heat(now, &beside[i]) == Heat::Hot && !rests(&beside[i])).collect();
        hot.sort_by_key(|&i| (Reverse(beside[i].touched), Reverse(beside[i].bytes), i));
        let mut holes = free.saturating_sub(SLACK);
        let mut waits = Vec::new();
        for i in hot {
            let bytes = beside[i].bytes;
            if plan.back.len() < AT_ONCE && bytes <= longest && bytes <= holes && bytes <= self.tokens {
                holes -= bytes;
                self.tokens -= bytes;
                plan.fro += fro(&beside[i], false);
                plan.back.push(i);
            } else {
                waits.push(bytes);
            }
        }
        let coming = holes + self.owed.iter().map(|o| o.1).sum::<u64>();
        let want = waits.iter().sum::<u64>().saturating_sub(coming);
        if s.level < 2 || want < BAND {
            return plan;
        }
        // One cold texture for each hot one that waits, of its size or the next larger: its place is the one the hot one fits into. Of one size, what
        // nobody has goes first, then what the title asked for longest ago.
        let mut cold: Vec<usize> = (0..card.len()).filter(|&i| card[i].bytes >= LEAST && heat(now, &card[i]) == Heat::Cold && !rests(&card[i])).collect();
        cold.sort_by_key(|&i| (card[i].bytes, !card[i].kept, card[i].touched, i));
        let mut gone = vec![false; cold.len()];
        let mut sent = 0;
        for bytes in waits {
            if plan.out.len() >= AT_ONCE || sent >= want {
                break;
            }
            let from = cold.partition_point(|&i| card[i].bytes < bytes);
            let Some(n) = (from..cold.len()).find(|&n| !gone[n]) else { continue };
            let its = card[cold[n]].bytes;
            // (A much larger one is not given up for it.)
            if its > self.tokens || its > 4 * bytes {
                continue;
            }
            gone[n] = true;
            self.tokens -= its;
            sent += its;
            plan.fro += fro(&card[cold[n]], true);
            plan.out.push(cold[n]);
        }
        if sent > 0 {
            self.owed.push_back((now, sent));
        }
        plan
    }
}

/// What the card counted since it began: textures and bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Counts {
    /// That went beside the card, whoever sent them, and of their bytes those that were hot; that came back.
    pub(super) went: [u64; 2],
    pub(super) went_hot: u64,
    pub(super) came: [u64; 2],
    /// Bytes of new textures that were made beside the card.
    pub(super) born: u64,
    /// That this module sent beside the card, and brought back; those it could not move; those that went to and fro.
    pub(super) out: [u64; 2],
    pub(super) back: [u64; 2],
    pub(super) missed: u64,
    pub(super) fro: u64,
}

/// What lies where at a look.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Stand {
    pub(super) card: Sum,
    pub(super) beside: Sum,
    /// Bytes beside the card the title asked for within the last minute, and bytes there of textures of a MiB and more.
    pub(super) used: u64,
    pub(super) big: u64,
}

impl Stand {
    /// A texture that lies there.
    pub(super) fn add(&mut self, now: u32, one: &One, beside: bool) {
        if beside {
            self.beside.add(now, one);
            if !one.kept && now.saturating_sub(one.touched) < MINUTE {
                self.used += one.bytes;
            }
            if one.bytes >= MIB {
                self.big += one.bytes;
            }
        } else {
            self.card.add(now, one);
        }
    }
}

/// The line a minute.
#[derive(Debug, Default)]
pub(super) struct Minute {
    began: u32,
    looks: u64,
    /// Sums over the looks: hot, neither, cold beside the card; hot on it.
    sums: [u64; 4],
    hot_most: u64,
    beside_most: u64,
    last: Counts,
}

impl Minute {
    /// A look. The minute's line when it is over, if anything lay beside the card in it or moved.
    pub(super) fn look(&mut self, now: u32, level: u8, stand: &Stand, counts: &Counts) -> Option<String> {
        if self.began == 0 {
            (self.began, self.last) = (now, *counts);
        }
        self.looks += 1;
        let b = &stand.beside;
        for (sum, bytes) in self.sums.iter_mut().zip([b.hot, b.warm, b.cold, stand.card.hot]) {
            *sum += bytes;
        }
        self.hot_most = self.hot_most.max(b.hot);
        self.beside_most = self.beside_most.max(b.all());
        if now.saturating_sub(self.began) < MINUTE {
            return None;
        }
        let mib = |bytes: u64| bytes / MIB;
        let mean = |sum: u64| sum / self.looks.max(1) / MIB;
        let (c, l) = (counts, &self.last);
        let moved = c.went != l.went || c.came != l.came || c.born != l.born || c.missed != l.missed;
        let line = (self.beside_most > 0 || moved).then(|| {
            format!(
                "level={level} s={} beside_mib={} beside_used_mib={} beside_hot_mib={} beside_hot_max={} beside_warm_mib={} beside_cold_mib={} beside_kept_mib={} beside_big_mib={} \
                 card_mib={} card_hot_mib={} card_cold_mib={} card_kept_mib={} went_n={} went_mib={} went_hot_mib={} came_n={} came_mib={} born_beside_mib={} \
                 cold_out_n={} cold_out_mib={} cold_back_n={} cold_back_mib={} missed={} fro={}",
                now - self.began,
                mib(b.all()),
                mib(stand.used),
                mean(self.sums[0]),
                mib(self.hot_most),
                mean(self.sums[1]),
                mean(self.sums[2]),
                mib(b.kept),
                mib(stand.big),
                mib(stand.card.all()),
                mean(self.sums[3]),
                mib(stand.card.cold),
                mib(stand.card.kept),
                c.went[0] - l.went[0],
                mib(c.went[1] - l.went[1]),
                mib(c.went_hot - l.went_hot),
                c.came[0] - l.came[0],
                mib(c.came[1] - l.came[1]),
                mib(c.born - l.born),
                c.out[0] - l.out[0],
                mib(c.out[1] - l.out[1]),
                c.back[0] - l.back[0],
                mib(c.back[1] - l.back[1]),
                c.missed - l.missed,
                c.fro - l.fro,
            )
        });
        *self = Minute { began: now, last: *counts, ..Minute::default() };
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KIB: u64 = 1 << 10;

    fn one(bytes: u64, touched: u32) -> One {
        One { bytes, touched, moved: None, kept: false }
    }

    fn on(level: u8) -> Settings {
        Settings { level, rate: RATE, watch: true }
    }

    fn set<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| pairs.iter().find(|(k, _)| *k == name).map(|(_, v)| (*v).to_owned())
    }

    #[test]
    fn the_switch_is_off_without_the_profile_and_has_two_levels() {
        assert_eq!(Settings::of(set(&[]), true), Settings { watch: true, ..Settings::OFF });
        assert_eq!(Settings::of(set(&[("CLANCY_FORK_COLD", "0")]), false), Settings::OFF);
        assert_eq!(Settings::of(set(&[("CLANCY_FORK_COLD", " off ")]), false).level, 0);
        assert_eq!(Settings::of(set(&[("CLANCY_FORK_COLD", "1")]), false).level, 1);
        assert_eq!(Settings::of(set(&[("CLANCY_FORK_COLD", "on")]), false).level, 1);
        assert_eq!(Settings::of(set(&[("CLANCY_FORK_COLD", "2")]), false).level, 2);
        let rate = |v: &str| Settings::of(set(&[("CLANCY_FORK_COLD", "1"), ("CLANCY_FORK_COLD_MBPS", v)]), false).rate / MIB;
        assert_eq!([rate("8"), rate("0"), rate("1000"), rate("x"), rate(" 16 ")], [8, 1, 64, 8, 16]);
        assert!(on(0).line().starts_with("off") && on(1).line().contains("8 MiB a second") && !on(1).line().contains("make room") && on(2).line().contains("make room"));
    }

    #[test]
    fn a_texture_is_hot_for_a_while_cold_much_later_and_neither_in_between() {
        let at = |age: u32| heat(1000, &one(MIB, 1000 - age));
        assert_eq!([at(0), at(HOT), at(HOT + 1), at(COLD - 1), at(COLD), at(900)], [Heat::Hot, Heat::Hot, Heat::Warm, Heat::Warm, Heat::Cold, Heat::Cold]);
        assert_eq!(heat(1000, &One { kept: true, ..one(MIB, 1000) }), Heat::Cold, "what nobody has is cold at once");
        assert_eq!(heat(5, &one(MIB, 9)), Heat::Hot, "a mark from a moment after the look");
        // The band between them is what keeps one from going to and fro: nothing moves while it is neither.
        assert!((0..=2).all(|level| !wanted(level, Heat::Warm, true) && !wanted(level, Heat::Warm, false)));
        assert!(!wanted(0, Heat::Hot, true) && wanted(1, Heat::Hot, true) && !wanted(1, Heat::Cold, false) && wanted(2, Heat::Cold, false));
        assert!(!wanted(2, Heat::Hot, false) && !wanted(2, Heat::Cold, true), "what lies well stays");
    }

    #[test]
    fn a_mark_says_when_the_title_asked_and_where_it_went() {
        let m = Mark::at(7);
        assert_eq!(m.seen(5), One { bytes: 5, touched: 7, moved: None, kept: false });
        m.keep(true);
        m.went(true);
        let seen = m.seen(5);
        assert_eq!((seen.kept, seen.moved), (true, Some((now(), true))));
        m.went(false);
        m.touch();
        m.keep(false);
        assert_eq!(m.seen(5), One { bytes: 5, touched: now(), moved: Some((now(), false)), kept: false });
        assert!(look() >= 1 && now() >= 1);
    }

    #[test]
    fn the_heap_the_card_reads_least_of_goes_first_and_of_those_the_emptiest() {
        let sum = |hot: u64, warm: u64, cold: u64| Sum { hot: hot * MIB, warm: warm * MIB, cold: cold * MIB, kept: 0 };
        // (hot, neither, cold) MiB in four heaps of 16.
        let heaps = [sum(2, 0, 0), sum(0, 0, 15), sum(8, 0, 4), sum(0, 4, 0)];
        let used = |s: &Sum| s.all();
        let out = (0..4).min_by_key(|&i| out_key(&heaps[i], used(&heaps[i])));
        // Upstream sends the emptiest, which is all hot. Here: 2, 3 (15 / 4), 9 and 2 MiB are read; of the two with 2 the emptier one.
        assert_eq!((0..4).min_by_key(|&i| used(&heaps[i])), Some(0));
        assert_eq!(out, Some(0));
        assert_eq!([0, 1, 2, 3].map(|i| heaps[i].read()), [2, 3, 9, 2]);
        // With more of it hot the full cold one goes before it.
        let heaps = [sum(5, 0, 0), sum(0, 0, 15), sum(8, 0, 4)];
        assert_eq!((0..3).min_by_key(|&i| out_key(&heaps[i], used(&heaps[i]))), Some(1));
        assert_eq!((0..3).max_by_key(|&i| back_key(&heaps[i], used(&heaps[i]))), Some(2), "and the hottest comes back first");
        // What differs by less than a MiB is the same: the emptiest, as upstream.
        let near = [Sum { hot: 300 * KIB, ..sum(0, 0, 8) }, Sum { hot: 900 * KIB, ..sum(0, 0, 5) }];
        assert_eq!((0..2).min_by_key(|&i| out_key(&near[i], used(&near[i]))), Some(1));
        assert_eq!((0..2).max_by_key(|&i| back_key(&near[i], used(&near[i]))), Some(1));
        // The fuller heap is chosen only if the bytes it has more may move; they are spent, and saved up again at the rate.
        assert_eq!(afforded((0, 2 * MIB), (1, 15 * MIB), 16 * MIB), (1, 13 * MIB));
        assert_eq!(afforded((0, 2 * MIB), (1, 15 * MIB), 12 * MIB), (0, 0));
        assert_eq!(afforded((3, 9 * MIB), (2, 4 * MIB), 0), (2, 0));
        assert_eq!([refill(0, RATE, 2), refill(60 * MIB, RATE, 2), refill(0, RATE, 900), refill(MIB, MIB, 1)].map(|t| t / MIB), [16, 64, 64, 2]);
        // What nobody has is not read at all.
        let mut kept = Sum::default();
        kept.add(100, &One { kept: true, ..one(8 * MIB, 100) });
        kept.add(100, &one(MIB, 100));
        assert_eq!((kept.cold, kept.kept, kept.hot, kept.read(), kept.all()), (8 * MIB, 8 * MIB, MIB, 1, 9 * MIB));
    }

    #[test]
    fn hot_textures_come_back_into_free_places_the_hottest_first() {
        let mut e = Exchange::default();
        let beside = [one(2 * MIB, 990), one(4 * MIB, 999), one(MIB, 999), one(MIB, 900), one(32 * KIB, 999), one(3 * MIB, 960)];
        // 5 MiB free beyond what is left to new ones: the hottest, and of those the largest; then what still fits.
        let plan = e.plan(&on(1), 1000, &[], &beside, SLACK + 5 * MIB, 4 * MIB);
        assert_eq!(plan, Plan { out: Vec::new(), back: vec![1, 2], fro: 0 });
        // (Cold, small and lukewarm ones stay.) Nothing is free: nothing moves, and at this level nothing makes room.
        let cold = [one(4 * MIB, 100)];
        assert_eq!(e.plan(&on(1), 1002, &cold, &beside, SLACK, 0), Plan::default());
        // No stretch is long enough for it.
        assert_eq!(e.plan(&on(1), 1004, &[], &beside[..1], SLACK + 64 * MIB, MIB), Plan::default());
        assert_eq!(e.plan(&on(0), 1006, &[], &beside, SLACK + 64 * MIB, 16 * MIB), Plan::default(), "off");
    }

    #[test]
    fn no_more_moves_in_a_second_than_the_rate_allows() {
        let mut e = Exchange::default();
        let beside: Vec<One> = (0..40).map(|_| one(MIB, 1000)).collect();
        let free = SLACK + 64 * MIB;
        // The first look has two seconds' worth, then every second brings one.
        assert_eq!(e.plan(&on(1), 1000, &[], &beside, free, 16 * MIB).back.len(), 16);
        assert_eq!(e.plan(&on(1), 1000, &[], &beside, free, 16 * MIB).back.len(), 0);
        assert_eq!(e.plan(&on(1), 1001, &[], &beside, free, 16 * MIB).back.len(), 8);
        assert_eq!(e.plan(&on(1), 1011, &[], &beside, free, 16 * MIB).back.len(), 16, "what was not used is not saved up beyond two seconds");
        let slow = Settings { rate: MIB, ..on(1) };
        let mut e = Exchange::default();
        assert_eq!(e.plan(&slow, 1000, &[], &beside, free, 16 * MIB).back.len(), 2);
        // And no more textures than fit a few lists.
        let many: Vec<One> = (0..200).map(|_| one(64 * KIB, 1000)).collect();
        let mut e = Exchange::default();
        assert_eq!(e.plan(&on(1), 1000, &[], &many, free, 16 * MIB).back.len(), AT_ONCE);
    }

    #[test]
    fn cold_textures_make_room_one_for_one_and_only_for_enough() {
        let card = [one(MIB, 100), one(2 * MIB, 500), one(2 * MIB, 300), one(2 * MIB, 950), one(4 * MIB, 200), one(40 * MIB, 100), One { kept: true, ..one(2 * MIB, 999) }];
        // 6 MiB of hot ones wait: less than the band, nothing goes.
        let few = [one(2 * MIB, 1000); 3];
        let mut e = Exchange::default();
        assert_eq!(e.plan(&on(2), 1000, &card, &few, 0, 0), Plan::default());
        // 10 MiB wait: each gets the place of a cold one of its size. What nobody has first, then the one asked for longest ago; then the next larger;
        // never the lukewarm one (3), nor one many times its size (5).
        let hot = [one(2 * MIB, 1000); 5];
        let plan = e.plan(&on(2), 1002, &card, &hot, 0, 0);
        assert_eq!(plan, Plan { out: vec![6, 2, 1, 4], back: Vec::new(), fro: 0 });
        // Their places are not free yet: until they are, or five seconds have passed, the same ones do not send more.
        assert_eq!(e.plan(&on(2), 1004, &card, &hot, 0, 0), Plan::default());
        assert_eq!(e.plan(&on(2), 1006, &card, &hot, 10 * MIB + SLACK, 2 * MIB).back.len(), 5);
        // At level 1 none of it.
        let mut e = Exchange::default();
        assert_eq!(e.plan(&on(1), 1000, &card, &hot, 0, 0), Plan::default());
    }

    #[test]
    fn what_moved_stays_for_a_while_and_what_goes_back_is_counted() {
        let mut e = Exchange::default();
        let free = SLACK + 64 * MIB;
        let came = |at: u32, beside: bool| One { moved: Some((at, beside)), ..one(2 * MIB, 1000) };
        // It went beside the card ten seconds ago and is hot again: it rests.
        assert_eq!(e.plan(&on(1), 1000, &[], &[came(990, true)], free, 16 * MIB), Plan::default());
        // After the rest it comes back, and that is one that went to and fro.
        assert_eq!(e.plan(&on(1), 1000, &[], &[came(1000 - DWELL, true)], free, 16 * MIB), Plan { out: Vec::new(), back: vec![0], fro: 1 });
        // One that came back long ago, or went the same way before, is none.
        let mut e = Exchange::default();
        assert_eq!(e.plan(&on(1), 1000, &[], &[came(1000 - FRO, true), came(900, false)], free, 16 * MIB), Plan { out: Vec::new(), back: vec![0, 1], fro: 0 });
        // The other way: a cold one that came back to the card a while ago goes again only after its rest, and is counted.
        let hot = [one(2 * MIB, 1000); 5];
        let cold = |at: u32| [One { moved: Some((at, false)), ..one(2 * MIB, 100) }];
        let mut e = Exchange::default();
        assert_eq!(e.plan(&on(2), 1000, &cold(990), &hot, 0, 0), Plan::default());
        assert_eq!(e.plan(&on(2), 1002, &cold(900), &hot, 0, 0), Plan { out: vec![0], back: Vec::new(), fro: 1 });
        // The shortest way round for one texture: out, hot again at once, back after the rest, cold again two minutes later, out after that.
        assert!(DWELL + COLD >= 150 && HOT < COLD);
    }

    #[test]
    fn the_line_a_minute_says_how_hot_what_lies_beside_the_card_is() {
        let mut m = Minute::default();
        let mut stand = Stand::default();
        let now = 2000;
        stand.add(now, &one(300 * MIB, now - 10), true);
        stand.add(now, &one(200 * MIB, now - 50), true);
        stand.add(now, &one(100 * MIB, now - 90), true);
        stand.add(now, &one(400 * MIB + 512 * KIB, now - 500), true);
        stand.add(now, &One { kept: true, ..one(15 * MIB, now) }, true);
        stand.add(now, &one(512 * KIB, now - 500), true);
        stand.add(now, &one(500 * MIB, now), false);
        stand.add(now, &one(60 * MIB, now - 300), false);
        assert_eq!((stand.used / MIB, stand.big / MIB, stand.beside.all() / MIB, stand.card.all() / MIB), (500, 1015, 1016, 560));
        let mut counts = Counts::default();
        assert_eq!(m.look(now, 1, &stand, &counts), None);
        counts = Counts { went: [120, 96 * MIB], went_hot: 40 * MIB, came: [30, 20 * MIB], born: 300 * MIB, out: [3, 6 * MIB], back: [28, 19 * MIB], missed: 2, fro: 1 };
        assert_eq!(m.look(now + 30, 1, &stand, &counts), None);
        let line = m.look(now + 60, 1, &stand, &counts).expect("a line");
        assert_eq!(
            line,
            "level=1 s=60 beside_mib=1016 beside_used_mib=500 beside_hot_mib=300 beside_hot_max=300 beside_warm_mib=300 beside_cold_mib=416 beside_kept_mib=15 beside_big_mib=1015 \
             card_mib=560 card_hot_mib=500 card_cold_mib=60 card_kept_mib=0 went_n=120 went_mib=96 went_hot_mib=40 came_n=30 came_mib=20 born_beside_mib=300 \
             cold_out_n=3 cold_out_mib=6 cold_back_n=28 cold_back_mib=19 missed=2 fro=1"
        );
        // The next minute counts anew, and with nothing beside the card and nothing moved there is no line.
        let none = Stand { beside: Sum::default(), used: 0, big: 0, ..stand };
        assert_eq!(m.look(now + 90, 1, &none, &counts), None);
        assert_eq!(m.look(now + 121, 1, &none, &counts), None);
        counts.went = [121, 97 * MIB];
        assert_eq!(m.look(now + 150, 0, &none, &counts), None);
        let line = m.look(now + 181, 0, &none, &counts).expect("something moved");
        assert!(line.starts_with("level=0 s=60 beside_mib=0 ") && line.contains(" went_n=1 went_mib=1 ") && line.ends_with("missed=0 fro=0"), "{line}");
    }
}
