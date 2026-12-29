//! `render/fork_room.rs` as leapfrog3.1 had it (b3563f9c), for the rows that are called so. It does not change any more.
//!
//! larp-leapfrog 3 (`docs/LEAPFROG3.md`): "make room and bring it back" for cards with little memory.
//!
//! On an 8 GB card the game lives right at the budget Windows gives it (a player's RX 6600: 86 MiB free at the median, 384 MiB free in 0.7 % of
//! the looks). When Windows (VidMM) moves some of our memory into ordinary memory it leaves it there, and upstream's way back
//! ([`super::files_card::Card::fetch_back`] and [`super::strayed::ask_reclaim`]) waits for 384 MiB of room that such a card never has. This keeps
//! the room the files' textures may take under the budget by itself:
//!
//! * **track** (`CLANCY_FORK_TRACK`): the files' room follows DXGI's budget less a fixed margin and less what Windows moved out, with a dead band
//!   and a slow rise, so that upstream's own relief (textures beside the card, textures kept for later let go) begins before Windows has to act.
//! * **squeeze** (`CLANCY_FORK_SQUEEZE`): with much moved out for a while and no room to bring it back, the room is lowered more until there is;
//!   then textures move into new memory and render targets and ray heaps are made resident again, and the room rises slowly, with a cool-down
//!   that grows when it did not help.
//! * **release** (`CLANCY_FORK_RELEASE`): while Windows has moved something out, or while squeezing, empty heaps go back at once instead of being
//!   kept for the next one who might want them.
//!
//! Whether there is room to bring it back (`CLANCY_FORK_ROOM_NET`): DXGI's usage still counts what Windows moved out, so it is taken off before the room it
//! needs is added ([`fits`]). `0` counts it twice, as the first version did.
//!
//! All of it is pure logic, stepped from [`super::files_card::Card::budget`]; the card does what [`Act`] says.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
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
/// Upstream's, when the fork is off.
const NEED_UPSTREAM: u64 = super::strayed::RECLAIM_ROOM;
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

/// Whether the fork's thresholds are in use (for [`super::strayed`] and [`super::files_card`]).
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Whether what is outside is taken off what is used ([`fits`]); never without the fork.
static NET: AtomicBool = AtomicBool::new(false);

pub(super) fn active() -> bool {
    ACTIVE.load(Relaxed)
}

/// The room under the budget needed to bring `outside` bytes back: upstream's 384 MiB, or with the fork what is outside (up to 256 MiB) and
/// 64 MiB more, 160 MiB at the least.
pub(super) fn need(outside: u64) -> u64 {
    if active() { need_by(outside) } else { NEED_UPSTREAM }
}

fn need_by(outside: u64) -> u64 {
    outside.min(NEED_PART).saturating_add(NEED_MORE).max(NEED_LEAST)
}

/// Whether there is room in `room` to bring `outside` bytes back, with `used` by DXGI's count: for the reclaim and [`super::files_card::Card::fetch_back`].
pub(super) fn fits(used: u64, outside: u64, room: u64) -> bool {
    on_card(used, outside, NET.load(Relaxed)).saturating_add(need(outside)) <= room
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
    /// `CLANCY_FORK_SQUEEZE`, `CLANCY_FORK_RELEASE`, `CLANCY_FORK_ROOM_NET` `=0` turn one off; `CLANCY_FORK_MARGIN_MB`, `CLANCY_FORK_SQUEEZE_MB` change those.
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
        let mib = |name: &str, default: u64, most: u64| said(name).and_then(|v| v.parse::<u64>().ok()).map_or(default, |m| (m * MIB).min(most));
        Settings {
            track: part("CLANCY_FORK_TRACK"),
            squeeze: part("CLANCY_FORK_SQUEEZE"),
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
    /// Empty heaps go back at once ([`super::card::press`]).
    pub(super) press: bool,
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
            rest_until: None,
            cooldown: COOLDOWN,
            began_with: 0,
        }
    }

    /// The lowest the room goes with a budget of `budget`.
    fn floor(budget: u64) -> u64 {
        budget.saturating_sub(DEEPEST).max(budget / 2)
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
        let tracked = if self.s.track {
            let target = budget.saturating_sub(self.s.margin).saturating_sub(outside).max(floor);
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
                        if roomy {
                            // (Room enough already: only bring it back.)
                            act.fetch = true;
                            act.reclaim = true;
                            self.phase = Phase::Hold { since: now };
                            act.say.push(format!(
                                "squeeze: {} MiB outside and {} MiB free under the budget: moving textures into new memory and reclaiming",
                                outside / MIB,
                                free / MIB
                            ));
                        } else {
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
                    if roomy {
                        act.fetch = outside >= WORTH;
                        act.reclaim = outside >= WORTH;
                        self.phase = Phase::Hold { since: now };
                        act.say.push(format!(
                            "squeeze: room made in {:.0} s ({} MiB free, {} MiB outside): moving textures into new memory and reclaiming",
                            now.saturating_duration_since(since).as_secs_f64(),
                            free / MIB,
                            outside / MIB
                        ));
                    } else if now.saturating_duration_since(since) >= SQUEEZE_LONGEST {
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

