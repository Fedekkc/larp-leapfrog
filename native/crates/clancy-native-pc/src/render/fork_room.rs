//! larp-leapfrog 3 (`docs/LEAPFROG3.md`): "make room and bring it back" for cards with little memory.
//!
//! On an 8 GB card the game lives right at the budget Windows gives it (a player's RX 6600: 86 MiB free at the median, 384 MiB free in 0.7 % of
//! the looks). When Windows (VidMM) moves some of our memory into ordinary memory it leaves it there, and upstream's way back
//! ([`super::files_card::Card::fetch_back`]) waits for 384 MiB of room that such a card never has (its reclaim did too until 3.1.6, which runs by itself
//! with 128 MiB of room, or with none when 256 MiB are outside: [`super::strayed::take_reclaim_if_needed`]). This keeps
//! the room the files' textures may take under the budget by itself:
//!
//! * **track** (`CLANCY_FORK_TRACK`): the files' room follows DXGI's budget less a fixed margin and less what Windows moved out, with a dead band
//!   and a slow rise, so that upstream's own relief (textures beside the card, textures kept for later let go) begins before Windows has to act.
//! * **squeeze** (`CLANCY_FORK_SQUEEZE=1`; off unless asked for, until it has been seen on a card): with much moved out for a while and no room to bring it back, the room is lowered more until there is;
//!   then textures move into new memory and render targets and ray heaps are made resident again, and the room rises slowly, with a cool-down
//!   that grows when it did not help.
//! * **release** (`CLANCY_FORK_RELEASE`): while Windows has moved something out, or while squeezing, empty heaps of the buffers go back at once
//!   instead of being kept for the next one who might want them ([`Act::press`]). The files' own empty heaps go at once only while squeezing
//!   ([`Act::empties`]): upstream 3.1.4 keeps one of them as a spare on a full card, and a look at the budget with memory outside is no reason to
//!   undo that.
//!
//! Whether there is room to bring it back (`CLANCY_FORK_ROOM_NET`): DXGI's usage still counts what Windows moved out, so it is taken off before the room it
//! needs is added ([`fits`]). `0` counts it twice, as the first version did.
//!
//! All of it is pure logic, stepped from [`super::files_card::Card::budget`]; the card does what [`Act`] says.
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;

/// Cards with less than this (AMD) get all of it by default.
pub(super) const SMALL_CARD: u64 = 10 * GIB;
pub(super) const AMD: u32 = 0x1002;

/// Default margin under the budget, and how much more a squeeze takes.
const MARGIN: u64 = 300 * MIB;
const SQUEEZE: u64 = 256 * MIB;
/// Outside the card from so much on counts (less: the two counters are not from the same moment, [`super::strayed::WORTH_A_WORD`]).
const WORTH: u64 = 64 * MIB;
/// A squeeze begins with so much outside for so long. (A player's moves of 80 to 112 MiB came back by themselves within 15 s.)
pub(super) const TRIGGER: u64 = 128 * MIB;
const SUSTAIN: Duration = Duration::from_secs(15);
/// The room under the budget that bringing `outside` back needs: what is outside (up to [`NEED_PART`]) and a little more.
const NEED_PART: u64 = 256 * MIB;
const NEED_MORE: u64 = 64 * MIB;
const NEED_LEAST: u64 = 160 * MIB;
/// Upstream's, when the fork is off: what [`super::files_card::Card::fetch_back`] wants (`ROOM` there). (Its reclaim wanted as much until 3.1.6, which
/// has 128 MiB for it, [`super::strayed::RECLAIM_ROOM`]: that one is asked through [`super::fork_owner::fits`].)
const NEED_UPSTREAM: u64 = 384 * MIB;
/// Dead band of the tracked room: it falls when the target is so far below it, and rises only when so far above.
const BAND: u64 = 32 * MIB;
/// It rises by so much at most, so often.
const RISE: u64 = 64 * MIB;
const RISE_EVERY: Duration = Duration::from_secs(10);
/// A squeeze gives up after so long without room.
const SQUEEZE_LONGEST: Duration = Duration::from_secs(45);
/// After room was made, the textures move for at least so long, and at most so long before the room begins to rise again.
const HOLD_LEAST: Duration = Duration::from_secs(10);
const HOLD_MOST: Duration = Duration::from_secs(60);
/// Between two squeezes; doubled each time one did not bring what was outside under [`TRIGGER`], up to the last.
const COOLDOWN: Duration = Duration::from_secs(60);
const COOLDOWN_MOST: Duration = Duration::from_secs(960);
/// The room never goes lower than so far under the budget, nor under half of it.
const DEEPEST: u64 = 1280 * MIB;
/// What is outside lowers the tracked room only once it has been there for so long, and by no more than so much: the counter it comes from is read every
/// three seconds and may lag behind DXGI's.
const FALLS_AFTER: Duration = Duration::from_secs(5);
const FALLS_MOST: u64 = 256 * MIB;
/// There has to be room for so long before anything is moved into it.
const ROOMY: Duration = Duration::from_secs(5);
/// Windows moves something out of a card that is full: within so much of its budget, no longer ago than this when the counter first says so. Else it is
/// not believed ([`Room::believes`]).
const FULL: u64 = 128 * MIB;
const FULL_WITHIN: Duration = Duration::from_secs(30);

/// Whether the fork's thresholds are in use (for [`super::strayed`] and [`super::files_card`]).
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Whether what is outside is taken off what is used ([`fits`]); never without the fork.
static NET: AtomicBool = AtomicBool::new(false);

/// What is outside as [`Room::believes`] has it (while the fork is on).
static BELIEVED: AtomicU64 = AtomicU64::new(0);

/// What of `counted` bytes outside ([`super::strayed::bytes`]) is to be believed: all of it while the fork is off.
pub(super) fn outside(counted: u64) -> u64 {
    if active() { BELIEVED.load(Relaxed).min(counted) } else { counted }
}

pub(super) fn active() -> bool {
    ACTIVE.load(Relaxed)
}

/// The room under the budget needed to bring `outside` bytes back: upstream's 384 MiB, or with the fork what is outside (up to 256 MiB) and
/// 64 MiB more, 160 MiB at the least.
fn need_if(active: bool, outside: u64) -> u64 {
    if active { need_by(outside) } else { NEED_UPSTREAM }
}

fn need_by(outside: u64) -> u64 {
    outside.min(NEED_PART).saturating_add(NEED_MORE).max(NEED_LEAST)
}

/// Whether there is room in `room` to bring `outside` bytes back, with `used` by DXGI's count: for the reclaim and [`super::files_card::Card::fetch_back`].
pub(super) fn fits(used: u64, outside: u64, room: u64) -> bool {
    fits_if(active(), NET.load(Relaxed), used, outside, room)
}

fn fits_if(active: bool, net: bool, used: u64, outside: u64, room: u64) -> bool {
    on_card(used, outside, net).saturating_add(need_if(active, outside)) <= room
}

/// What of `used` really lies on the card (`net`), or all of it: DXGI goes on counting what Windows moved out.
fn on_card(used: u64, outside: u64, net: bool) -> u64 {
    if net { used.saturating_sub(outside) } else { used }
}

/// What is asked of the fork, from the environment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Settings {
    pub(super) track: bool,
    pub(super) squeeze: bool,
    pub(super) release: bool,
    /// What is outside is not counted as used too ([`on_card`]).
    pub(super) net: bool,
    pub(super) margin: u64,
    pub(super) squeeze_bytes: u64,
}

impl Settings {
    pub(super) const OFF: Settings = Settings { track: false, squeeze: false, release: false, net: false, margin: MARGIN, squeeze_bytes: SQUEEZE };

    pub(super) fn any(&self) -> bool {
        self.track || self.squeeze || self.release
    }

    /// `CLANCY_FORK=0` turns all of it off, `=1` on whatever the card; else it is on for AMD cards under 10 GB. `CLANCY_FORK_TRACK`,
    /// `CLANCY_FORK_RELEASE`, `CLANCY_FORK_ROOM_NET` `=0` turn one off; `CLANCY_FORK_SQUEEZE=1` turns that one on (it is off unless asked for: it lowers
    /// the room a great deal and moves textures, and nobody has seen it on a card yet); `CLANCY_FORK_MARGIN_MB`, `CLANCY_FORK_SQUEEZE_MB` change those.
    pub(super) fn from_env(get: impl Fn(&str) -> Option<String>, vendor: u32, dedicated: u64) -> Settings {
        let said = |name: &str| get(name).map(|v| v.trim().to_ascii_lowercase());
        let no = |v: &str| matches!(v, "0" | "off" | "false" | "no");
        let yes = |v: &str| matches!(v, "1" | "on" | "true" | "yes");
        let on = match said("CLANCY_FORK") {
            Some(v) if no(&v) => false,
            Some(v) if yes(&v) => true,
            _ => vendor == AMD && dedicated > 0 && dedicated < SMALL_CARD,
        };
        if !on {
            return Settings::OFF;
        }
        let part = |name: &str| !said(name).is_some_and(|v| no(&v));
        let mib = |name: &str, default: u64, most: u64| said(name).and_then(|v| v.parse::<u64>().ok()).map_or(default, |m| m.saturating_mul(MIB).min(most));
        Settings {
            track: part("CLANCY_FORK_TRACK"),
            squeeze: said("CLANCY_FORK_SQUEEZE").is_some_and(|v| yes(&v)),
            release: part("CLANCY_FORK_RELEASE"),
            net: part("CLANCY_FORK_ROOM_NET"),
            margin: mib("CLANCY_FORK_MARGIN_MB", MARGIN, GIB),
            squeeze_bytes: mib("CLANCY_FORK_SQUEEZE_MB", SQUEEZE, GIB),
        }
    }

    pub(super) fn line(&self) -> String {
        let s = |b: bool| if b { "on" } else { "off" };
        format!("track {} (margin {} MiB), squeeze {} ({} MiB), release {}, net room {}", s(self.track), self.margin / MIB, s(self.squeeze), self.squeeze_bytes / MIB, s(self.release), s(self.net))
    }
}

/// What the card is to do after a step.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Act {
    /// The room for the files' textures is no more than this.
    pub(super) cap: Option<u64>,
    /// Empty heaps of the buffers go back at once ([`super::card::press`]).
    pub(super) press: bool,
    /// The files' empty heaps go back at once too, the spare one with them ([`super::files_card::Card::empties`]): only while squeezing.
    pub(super) empties: bool,
    /// The files' textures move into new memory now ([`super::files_card::Card::fetch_now`]).
    pub(super) fetch: bool,
    /// Render targets and ray heaps Windows moved out are made resident again ([`super::strayed::ask_reclaim`]): not only after the textures
    /// moved, for what Windows moves out of such a card is mostly not theirs.
    pub(super) reclaim: bool,
    /// For the log, each line.
    pub(super) say: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Calm,
    /// The room is lowered by `extra` until there is room under the budget.
    Squeeze { since: Instant },
    /// There was room: the textures move. Then the room rises again.
    Hold { since: Instant },
    /// It rises by [`RISE`] every [`RISE_EVERY`].
    Rise { last: Instant },
}

/// See the module.
#[derive(Debug)]
pub(super) struct Room {
    s: Settings,
    phase: Phase,
    /// The tracked room, once there is one.
    tracked: Option<u64>,
    tracked_rose: Option<Instant>,
    /// What was last said of it.
    tracked_said: u64,
    /// Taken off it while squeezing and rising.
    extra: u64,
    /// Since when [`TRIGGER`] or more has been outside.
    outside_since: Option<Instant>,
    /// Since when anything worth a word has, and since when there has been room to bring it back.
    any_since: Option<Instant>,
    roomy_since: Option<Instant>,
    /// When the card was full last, and whether what is outside now is believed (nothing is: none).
    full: Option<Instant>,
    believed: Option<bool>,
    /// No squeeze before then, and how long the next cool-down is.
    rest_until: Option<Instant>,
    cooldown: Duration,
    /// What was outside when the last squeeze began.
    began_with: u64,
}

impl Room {
    pub(super) fn new(s: Settings) -> Room {
        // (Not in tests: other modules' tests in the same process go by upstream's thresholds.)
        #[cfg(not(test))]
        {
            ACTIVE.store(s.any(), Relaxed);
            NET.store(s.any() && s.net, Relaxed);
        }
        Room {
            s,
            phase: Phase::Calm,
            tracked: None,
            tracked_rose: None,
            tracked_said: 0,
            extra: 0,
            outside_since: None,
            any_since: None,
            roomy_since: None,
            full: None,
            believed: None,
            rest_until: None,
            cooldown: COOLDOWN,
            began_with: 0,
        }
    }

    /// The lowest the room goes with a budget of `budget`.
    fn floor(budget: u64) -> u64 {
        budget.saturating_sub(DEEPEST).max(budget / 2)
    }

    /// The counters say that `outside` bytes lie in ordinary memory. Whether that is so is decided when it begins: Windows does it to a card that is
    /// full, and a counter that lags behind the other says it at any time (and then for good, for it is a difference to the least there ever was).
    /// What is not believed counts as nothing until the counter has said so itself. Asked before every [`Self::step`].
    pub(super) fn believes(&mut self, budget: u64, used: u64, outside: u64, now: Instant) -> u64 {
        if used.saturating_add(FULL) >= budget {
            self.full = Some(now);
        }
        if outside < WORTH {
            self.believed = None;
        } else if self.believed.is_none() {
            self.believed = Some(self.full.is_some_and(|f| now.saturating_duration_since(f) <= FULL_WITHIN));
        }
        let it = if self.believed == Some(true) { outside } else { 0 };
        #[cfg(not(test))]
        BELIEVED.store(it, Relaxed);
        it
    }

    /// One look: Windows gives `budget` (already less what the player asked for), we use `used`, `outside` of it lies in ordinary memory
    /// ([`super::strayed::bytes`]), and the files' textures are `moving` into new memory.
    pub(super) fn step(&mut self, budget: u64, used: u64, outside: u64, moving: bool, now: Instant) -> Act {
        let mut act = Act::default();
        if !self.s.any() || budget == 0 {
            return act;
        }
        let outside = if outside >= WORTH { outside } else { 0 };
        let floor = Room::floor(budget);
        // (a) The tracked room.
        if outside == 0 {
            self.any_since = None;
        } else {
            self.any_since.get_or_insert(now);
        }
        let lasts = self.any_since.is_some_and(|s| now.saturating_duration_since(s) >= FALLS_AFTER);
        let tracked = if self.s.track {
            let less = if lasts { outside.min(FALLS_MOST) } else { 0 };
            let target = budget.saturating_sub(self.s.margin).saturating_sub(less).max(floor);
            let next = match self.tracked {
                None => target,
                Some(t) if target + BAND < t => target,
                Some(t) if target > t + BAND && self.tracked_rose.is_none_or(|r| now.saturating_duration_since(r) >= RISE_EVERY) => {
                    self.tracked_rose = Some(now);
                    t + (target - t).min(RISE)
                }
                Some(t) => t,
            };
            if self.tracked.is_none() || next.abs_diff(self.tracked_said) >= 128 * MIB {
                act.say.push(format!(
                    "track: files' room {} MiB (budget {} MiB, margin {} MiB, outside {} MiB, used {} MiB)",
                    next / MIB,
                    budget / MIB,
                    self.s.margin / MIB,
                    outside / MIB,
                    used / MIB
                ));
                self.tracked_said = next;
            }
            self.tracked = Some(next);
            next
        } else {
            budget
        };
        // (b) The squeeze.
        let need = need_by(outside);
        let on_card = on_card(used, outside, self.s.net);
        let free = budget.saturating_sub(on_card);
        let roomy = on_card.saturating_add(need) <= budget;
        if roomy {
            self.roomy_since.get_or_insert(now);
        } else {
            self.roomy_since = None;
        }
        let steady = self.roomy_since.is_some_and(|s| now.saturating_duration_since(s) >= ROOMY);
        if outside < WORTH {
            self.cooldown = COOLDOWN;
        }
        if outside >= TRIGGER {
            self.outside_since.get_or_insert(now);
        } else {
            self.outside_since = None;
        }
        let sustained = self.outside_since.is_some_and(|s| now.saturating_duration_since(s) >= SUSTAIN);
        if self.s.squeeze {
            match self.phase {
                Phase::Calm => {
                    let rested = self.rest_until.is_none_or(|r| now >= r);
                    if sustained && rested {
                        self.began_with = outside;
                        if steady {
                            // (Room enough already: only bring it back.)
                            act.fetch = true;
                            act.reclaim = true;
                            self.phase = Phase::Hold { since: now };
                            act.say.push(format!(
                                "squeeze: {} MiB outside and {} MiB free under the budget: moving textures into new memory and reclaiming",
                                outside / MIB,
                                free / MIB
                            ));
                        } else if !roomy {
                            self.extra = self.s.squeeze_bytes;
                            self.phase = Phase::Squeeze { since: now };
                            act.say.push(format!(
                                "squeeze: {} MiB outside for {} s, {} MiB free of the {} MiB needed: files' room {} MiB lower until there is",
                                outside / MIB,
                                SUSTAIN.as_secs(),
                                free / MIB,
                                need / MIB,
                                self.extra / MIB
                            ));
                        }
                    }
                }
                Phase::Squeeze { since } => {
                    if steady {
                        act.fetch = outside >= WORTH;
                        act.reclaim = outside >= WORTH;
                        self.phase = Phase::Hold { since: now };
                        act.say.push(format!(
                            "squeeze: room made in {:.0} s ({} MiB free, {} MiB outside): moving textures into new memory and reclaiming",
                            now.saturating_duration_since(since).as_secs_f64(),
                            free / MIB,
                            outside / MIB
                        ));
                    } else if !roomy && now.saturating_duration_since(since) >= SQUEEZE_LONGEST {
                        self.phase = Phase::Rise { last: now };
                        act.say.push(format!(
                            "squeeze: no room after {} s ({} MiB free of {} MiB needed): giving up, room rises again",
                            SQUEEZE_LONGEST.as_secs(),
                            free / MIB,
                            need / MIB
                        ));
                    }
                }
                Phase::Hold { since } => {
                    let held = now.saturating_duration_since(since);
                    if held >= HOLD_MOST || (held >= HOLD_LEAST && !moving) {
                        self.phase = Phase::Rise { last: now };
                        // (Once more on the way out: the reclaim's own cool-down says whether it runs.)
                        act.reclaim = outside >= TRIGGER && roomy;
                        act.say.push(format!(
                            "squeeze: textures moved ({:.0} s), {} MiB still outside: room rises {} MiB every {} s",
                            held.as_secs_f64(),
                            outside / MIB,
                            RISE / MIB,
                            RISE_EVERY.as_secs()
                        ));
                    }
                }
                Phase::Rise { last } => {
                    if self.extra == 0 {
                        self.end(outside, now, &mut act);
                    } else if now.saturating_duration_since(last) >= RISE_EVERY {
                        self.extra = self.extra.saturating_sub(RISE);
                        self.phase = Phase::Rise { last: now };
                        if self.extra == 0 {
                            self.end(outside, now, &mut act);
                        }
                    }
                }
            }
        }
        let squeezing = matches!(self.phase, Phase::Squeeze { .. });
        // (c) Empty heaps go back at once.
        act.press = self.s.release && (outside >= WORTH || squeezing);
        act.empties = self.s.release && squeezing;
        let cap = tracked.saturating_sub(self.extra).max(floor);
        act.cap = (self.s.track || self.extra > 0).then_some(cap.min(budget));
        act
    }

    fn end(&mut self, outside: u64, now: Instant, act: &mut Act) {
        let helped = outside < TRIGGER;
        let rest = self.cooldown;
        self.rest_until = Some(now + rest);
        self.cooldown = if helped { COOLDOWN } else { (self.cooldown * 2).min(COOLDOWN_MOST) };
        self.phase = Phase::Calm;
        act.say.push(format!("squeeze: over ({} MiB outside before, {} MiB now): next one in {} s at the earliest", self.began_with / MIB, outside / MIB, rest.as_secs()));
    }

    #[cfg(test)]
    fn phase_name(&self) -> &'static str {
        match self.phase {
            Phase::Calm => "calm",
            Phase::Squeeze { .. } => "squeeze",
            Phase::Hold { .. } => "hold",
            Phase::Rise { .. } => "rise",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON: Settings = Settings { track: true, squeeze: true, release: true, net: true, margin: MARGIN, squeeze_bytes: SQUEEZE };
    /// The player's log: a budget of 6646 MiB.
    const BUDGET: u64 = 6646 * MIB;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let pairs: Vec<(String, String)> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        move |name| pairs.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
    }

    fn at(t0: Instant, sec: u64) -> Instant {
        t0 + Duration::from_secs(sec)
    }

    #[test]
    fn on_by_default_for_small_amd_cards_only_and_zero_turns_it_off() {
        let none = env(&[]);
        // (The squeeze only when asked for.)
        const USUAL: Settings = Settings { squeeze: false, ..ON };
        assert_eq!(Settings::from_env(&none, AMD, 8 * GIB), USUAL);
        assert_eq!(Settings::from_env(env(&[("CLANCY_FORK_SQUEEZE", "1")]), AMD, 8 * GIB), ON);
        assert_eq!(Settings::from_env(env(&[("CLANCY_FORK_SQUEEZE", " ")]), AMD, 8 * GIB), USUAL, "an empty one asks for nothing");
        assert_eq!(Settings::from_env(&none, AMD, 16 * GIB), Settings::OFF);
        assert_eq!(Settings::from_env(&none, 0x10DE, 8 * GIB), Settings::OFF);
        assert_eq!(Settings::from_env(&none, AMD, 0), Settings::OFF, "a card that says nothing");
        assert_eq!(Settings::from_env(env(&[("CLANCY_FORK", "0")]), AMD, 8 * GIB), Settings::OFF);
        assert_eq!(Settings::from_env(env(&[("CLANCY_FORK", "1")]), 0x10DE, 24 * GIB), USUAL);
        let s = Settings::from_env(env(&[("CLANCY_FORK_SQUEEZE", "0"), ("CLANCY_FORK_MARGIN_MB", "200"), ("CLANCY_FORK_SQUEEZE_MB", "99999")]), AMD, 8 * GIB);
        assert_eq!((s.track, s.squeeze, s.release, s.margin, s.squeeze_bytes), (true, false, true, 200 * MIB, GIB));
        assert!(!Settings::OFF.any());
    }

    #[test]
    fn off_does_nothing() {
        let mut r = Room::new(Settings::OFF);
        assert_eq!(r.step(BUDGET, BUDGET + GIB, GIB, false, Instant::now()), Act::default());
        assert_eq!(need_if(false, 300 * MIB), NEED_UPSTREAM, "upstream's room when off");
    }

    #[test]
    fn what_bringing_back_needs() {
        assert_eq!([0, 64, 175, 256, 320, 2000].map(|m| need_by(m * MIB) / MIB), [160, 160, 239, 320, 320, 320]);
    }

    #[test]
    fn the_tracked_room_follows_the_budget_with_a_dead_band_and_rises_slowly() {
        let s = Settings { squeeze: false, release: false, ..ON };
        let (mut r, t0) = (Room::new(s), Instant::now());
        let mut cap = |budget: u64, outside: u64, sec: u64| r.step(budget, 0, outside, false, at(t0, sec)).cap.unwrap() / MIB;
        assert_eq!(cap(BUDGET, 0, 0), 6346, "budget less the margin");
        assert_eq!(cap(BUDGET - 20 * MIB, 0, 1), 6346, "inside the band: no change");
        assert_eq!(cap(BUDGET, 0, 2), 6346);
        assert_eq!(cap(BUDGET, 200 * MIB, 3), 6346, "what Windows moved out counts once it stays");
        assert_eq!(cap(BUDGET, 200 * MIB, 7), 6346);
        assert_eq!(cap(BUDGET, 200 * MIB, 8), 6146);
        assert_eq!(cap(BUDGET, 900 * MIB, 9), 6090, "and for 256 MiB at the most");
        assert_eq!(cap(BUDGET, 200 * MIB, 10), 6146, "rises by 64 MiB at the most");
        assert_eq!(cap(BUDGET, 30 * MIB, 11), 6146, "not before 10 s");
        assert_eq!(cap(BUDGET, 0, 20), 6210, "less than a word does not count");
        assert_eq!(cap(BUDGET, 0, 30), 6274);
        assert_eq!(cap(BUDGET, 0, 40), 6338);
        assert_eq!(cap(BUDGET, 0, 50), 6338, "within the band of the target");
        // A budget that wobbles by less than the band never moves it.
        let caps: Vec<u64> = (0..20).map(|i| cap(BUDGET + if i % 2 == 0 { 16 * MIB } else { 0 }, 0, 60 + 11 * i)).collect();
        assert!(caps.iter().all(|&c| c == 6338), "{caps:?}");
        assert_eq!(cap(900 * MIB, 400 * MIB, 300), 600, "a budget that falls counts at once");
        assert_eq!(cap(900 * MIB, 400 * MIB, 305), 450, "never under half the budget");
    }

    #[test]
    fn a_short_move_out_does_not_squeeze() {
        let (mut r, t0) = (Room::new(ON), Instant::now());
        for sec in 0..14 {
            r.step(BUDGET, 6800 * MIB, 300 * MIB, false, at(t0, sec));
            assert_eq!(r.phase_name(), "calm");
        }
        r.step(BUDGET, 6800 * MIB, 0, false, at(t0, 14));
        for sec in 15..29 {
            r.step(BUDGET, 6800 * MIB, 300 * MIB, false, at(t0, sec));
        }
        assert_eq!(r.phase_name(), "calm", "it came back in between: counted anew");
        r.step(BUDGET, 6800 * MIB, 300 * MIB, false, at(t0, 30));
        assert_eq!(r.phase_name(), "squeeze");
    }

    #[test]
    fn a_squeeze_makes_room_brings_back_rises_slowly_and_rests() {
        let (mut r, t0) = (Room::new(ON), Instant::now());
        // The player's 47th minute: 6900 of 6646 used, 300 outside, for 15 s.
        r.step(BUDGET, 6900 * MIB, 300 * MIB, false, at(t0, 0));
        let a = r.step(BUDGET, 6900 * MIB, 300 * MIB, false, at(t0, 15));
        assert_eq!(r.phase_name(), "squeeze");
        assert!(a.press && a.empties && !a.fetch && !a.reclaim);
        assert_eq!(a.cap.unwrap() / MIB, 6646 - 300 - 256 - 256);
        // Not yet room: of 6700 the 300 outside do not lie on the card: 6646 - 6400 = 246 < 320 needed.
        let a = r.step(BUDGET, 6700 * MIB, 300 * MIB, false, at(t0, 20));
        assert_eq!((r.phase_name(), a.fetch), ("squeeze", false));
        // Room: 6646 - (6600 - 300) = 346 >= 320. But it has to stay.
        r.step(BUDGET, 6600 * MIB, 300 * MIB, false, at(t0, 21));
        r.step(BUDGET, 6700 * MIB, 300 * MIB, false, at(t0, 22));
        let a = r.step(BUDGET, 6600 * MIB, 300 * MIB, false, at(t0, 27));
        assert_eq!((r.phase_name(), a.fetch), ("squeeze", false));
        let a = r.step(BUDGET, 6600 * MIB, 300 * MIB, true, at(t0, 32));
        assert_eq!(r.phase_name(), "hold");
        assert!(a.fetch && a.reclaim, "{a:?}");
        assert!(a.press && !a.empties, "the squeeze is over: the files' spare heap stays, {a:?}");
        assert!(!a.say.is_empty());
        assert_eq!(a.cap.unwrap() / MIB, 6646 - 300 - 256 - 256, "the room stays low while the textures move");
        // Still moving after the least hold: holds on.
        r.step(BUDGET, 6300 * MIB, 100 * MIB, true, at(t0, 43));
        assert_eq!(r.phase_name(), "hold");
        let a = r.step(BUDGET, 6300 * MIB, 0, false, at(t0, 45));
        assert_eq!(r.phase_name(), "rise");
        assert!(!a.press, "nothing outside, not squeezing: no press");
        let mut caps = Vec::new();
        for sec in 46..200 {
            let a = r.step(BUDGET, 6300 * MIB, 0, false, at(t0, sec));
            caps.push(a.cap.unwrap() / MIB);
            if r.phase_name() == "calm" {
                break;
            }
        }
        let rises: Vec<u64> = caps.windows(2).filter(|w| w[1] != w[0]).map(|w| w[1] - w[0]).collect();
        assert!(!rises.is_empty() && rises.iter().all(|&d| d <= 64), "{rises:?}");
        assert_eq!(*caps.last().unwrap(), 6346, "back to the tracked room");
        assert_eq!(r.phase_name(), "calm");
        // Within the cool-down nothing begins.
        let end = 46 + caps.len() as u64;
        for sec in end..end + 30 {
            r.step(BUDGET, 6900 * MIB, 300 * MIB, false, at(t0, sec));
        }
        assert_eq!(r.phase_name(), "calm");
    }

    #[test]
    fn a_squeeze_that_never_finds_room_gives_up_and_the_cooldown_grows() {
        let (mut r, t0) = (Room::new(ON), Instant::now());
        let mut sec = 0;
        let mut rounds = Vec::new();
        for _ in 0..4 {
            while r.phase_name() != "squeeze" {
                r.step(BUDGET, 6900 * MIB, 300 * MIB, false, at(t0, sec));
                sec += 1;
            }
            let began = sec;
            while r.phase_name() != "calm" {
                r.step(BUDGET, 6900 * MIB, 300 * MIB, false, at(t0, sec));
                sec += 1;
            }
            rounds.push((began, sec));
        }
        // The rests between grow: 60, 120, 240.
        let gaps: Vec<u64> = rounds.windows(2).map(|w| w[1].0 - w[0].1).collect();
        assert!(gaps[0] >= 60 && gaps[0] < 64 && gaps[1] >= 120 && gaps[1] < 124 && gaps[2] >= 240 && gaps[2] < 244, "{gaps:?} {rounds:?}");
    }

    #[test]
    fn with_room_already_it_only_brings_back() {
        let (mut r, t0) = (Room::new(ON), Instant::now());
        assert_eq!(r.believes(BUDGET, 6600 * MIB, 200 * MIB, t0), 200 * MIB, "the card was full when it began");
        assert_eq!(r.believes(BUDGET, 6000 * MIB, 200 * MIB, at(t0, 100)), 200 * MIB, "and it is not over because the card is not any more");
        r.step(BUDGET, 6000 * MIB, 200 * MIB, false, t0);
        let a = r.step(BUDGET, 6000 * MIB, 200 * MIB, false, at(t0, 15));
        assert_eq!(r.phase_name(), "hold");
        assert!(a.fetch && a.reclaim && a.press);
        assert_eq!(a.cap.unwrap() / MIB, 6646 - 300 - 200, "nothing taken off");
    }

    /// Around the player's 48th minute: some 6580 of 6646 MiB by DXGI's count, 256 of them outside the card.
    #[test]
    fn what_is_outside_is_not_asked_room_for_twice() {
        let at_15 = |net: bool, used: u64| {
            let (mut r, t0) = (Room::new(Settings { net, ..ON }), Instant::now());
            r.step(BUDGET, used * MIB, 256 * MIB, false, t0);
            let a = r.step(BUDGET, used * MIB, 256 * MIB, false, at(t0, 15));
            (r.phase_name(), a.fetch && a.reclaim)
        };
        assert_eq!(at_15(true, 6582), ("hold", true), "6326 + 320 = 6646: it fits to the byte");
        assert_eq!(at_15(true, 6583), ("squeeze", false));
        assert_eq!(at_15(false, 6582), ("squeeze", false), "CLANCY_FORK_ROOM_NET=0: 6582 + 320");
        assert_eq!(at_15(false, 6326), ("hold", true));
        assert_eq!([true, false].map(|net| on_card(100, 300, net)), [0, 100], "the two counts are not from the same moment");
    }

    /// For the reclaim and the textures' way back: upstream's count while the fork is off (as in tests).
    #[test]
    fn without_the_fork_the_room_is_counted_as_upstream_does() {
        assert!(fits(BUDGET - NEED_UPSTREAM, 256 * MIB, BUDGET));
        assert!(!fits(BUDGET - NEED_UPSTREAM + 1, 256 * MIB, BUDGET));
        assert!(!Settings::OFF.net);
        // With it: what is outside once ([`Settings::net`]) or twice, and less than upstream's room.
        let fits = |net: bool, used: u64| fits_if(true, net, used * MIB, 256 * MIB, BUDGET);
        assert_eq!([6582, 6583].map(|used| fits(true, used)), [true, false], "6326 + 320");
        assert_eq!([6326, 6327].map(|used| fits(false, used)), [true, false]);
        assert_eq!([need_if(true, 175 * MIB), need_if(false, 175 * MIB)], [239 * MIB, NEED_UPSTREAM]);
        assert!(fits_if(true, true, 100 * MIB, 300 * MIB, 320 * MIB) && !fits_if(true, true, 100 * MIB, 300 * MIB, 319 * MIB), "more outside than used");
        assert!(!Settings::from_env(env(&[("CLANCY_FORK_ROOM_NET", "0")]), AMD, 8 * GIB).net);
    }

    #[test]
    fn what_begins_with_room_on_the_card_is_the_counters_doing() {
        let (mut r, t0) = (Room::new(ON), Instant::now());
        let mut says = |used: u64, outside: u64, sec: u64| r.believes(BUDGET, used * MIB, outside * MIB, at(t0, sec)) / MIB;
        assert_eq!([says(5000, 0, 0), says(5000, 300, 1), says(6640, 300, 2), says(6640, 300, 900)], [0; 4], "it began on a card with room: for good");
        assert_eq!([says(6640, 20, 901), says(6400, 300, 930), says(5000, 280, 2000)], [0, 300, 280], "the counter came back in between, and this time it was full");
        assert_eq!([says(5000, 0, 2001), says(5000, 256, 2040)], [0, 0]);
    }

    #[test]
    fn a_number_that_is_too_large_is_the_most() {
        let s = Settings::from_env(env(&[("CLANCY_FORK_MARGIN_MB", "18446744073709551615"), ("CLANCY_FORK_SQUEEZE_MB", "17592186044417")]), AMD, 8 * GIB);
        assert_eq!((s.margin, s.squeeze_bytes), (GIB, GIB));
    }

    #[test]
    fn little_outside_never_squeezes() {
        let (mut r, t0) = (Room::new(ON), Instant::now());
        for sec in 0..600 {
            let a = r.step(BUDGET, 6900 * MIB, 100 * MIB, false, at(t0, sec));
            assert!(!a.fetch && !a.reclaim);
        }
        assert_eq!(r.phase_name(), "calm");
    }

    #[test]
    fn squeeze_alone_caps_only_while_it_squeezes() {
        let s = Settings { track: false, release: false, ..ON };
        let (mut r, t0) = (Room::new(s), Instant::now());
        assert_eq!(r.step(BUDGET, 6000 * MIB, 0, false, t0).cap, None);
        r.step(BUDGET, 6900 * MIB, 300 * MIB, false, t0);
        let a = r.step(BUDGET, 6900 * MIB, 300 * MIB, false, at(t0, 15));
        assert_eq!(a.cap.unwrap() / MIB, 6646 - 256);
        assert!(!a.press && !a.empties, "release is off");
    }

    #[test]
    fn without_a_squeeze_nothing_is_lowered_more_moved_or_reclaimed_and_the_spare_heap_stays() {
        // As it is unasked: track and release, no squeeze. A whole hour with 300 MiB outside and the card over its budget.
        let (mut r, t0) = (Room::new(Settings { squeeze: false, ..ON }), Instant::now());
        let mut pressed = 0;
        for sec in 0..3600 {
            let a = r.step(BUDGET, 6900 * MIB, 300 * MIB, sec % 7 == 0, at(t0, sec));
            assert!(!a.fetch && !a.reclaim && !a.empties, "{sec}: {a:?}");
            assert_eq!(r.phase_name(), "calm");
            assert!(a.cap.unwrap() >= BUDGET - MARGIN - FALLS_MOST, "the tracked room and no lower: {a:?}");
            assert!(a.say.iter().all(|line| line.starts_with("track:")), "{:?}", a.say);
            pressed += u32::from(a.press);
        }
        assert_eq!(pressed, 3600, "release: the buffers' empty heaps go, as before");
        // The files' own go at once only while a squeeze lowers the room.
        let (mut r, t0) = (Room::new(ON), Instant::now());
        assert!(!r.step(BUDGET, 6900 * MIB, 300 * MIB, false, t0).empties, "memory outside alone is no reason");
        assert!(r.step(BUDGET, 6900 * MIB, 300 * MIB, false, at(t0, 15)).empties);
    }
}
