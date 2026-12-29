//! larp-leapfrog 3 (`docs/LEAPFROG3-PREVENCION.md`): what stays free on a small card before more of the files' textures lie on it.
//!
//! Upstream leaves 256 MiB free once the card was too full, less what counts least there ([`super::stale`]), and 64 MiB (`CLOSEST`) at the least. A
//! player's game grew by 84 MiB (p95) to 267 MiB (p99) within five seconds: 64 do not hold that, and Windows chose what went. Here:
//!
//! * **reserve** (`CLANCY_FORK_RESERVE_MB`, 192; 0: upstream's 64): with ray tracing on, so much is the least, and the card counts as too full from
//!   there on instead of from the last byte on.
//! * **return** (`CLANCY_FORK_RETURN`): [`super::fork_room`] keeps a margin (300 MiB) under the budget already. Upstream's 64 to 256 MiB came on top
//!   of it, and the textures beside the card only came back with 508 to 700 MiB free, which such a card never has. Both are measured from the budget now,
//!   and the larger one counts: with the margin they come back from 444 MiB on.
//!
//! The way back needs 128 MiB and a heap more than the way out ([`super::limit::comfort`]): that is what keeps them from going to and fro.
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

use super::{fork_profile, limit};

const MIB: u64 = 1 << 20;
const MOST: u64 = 1 << 30;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Settings {
    /// The least that stays free with ray tracing (0: upstream's).
    reserve: u64,
    /// The margin under the budget counts as part of what stays free.
    joined: bool,
}

impl Settings {
    const OFF: Settings = Settings { reserve: 0, joined: false };

    fn of(get: impl Fn(&str) -> Option<String>) -> Settings {
        Settings {
            reserve: get("CLANCY_FORK_RESERVE_MB").and_then(|v| v.trim().parse::<u64>().ok()).map_or(0, |m| m.saturating_mul(MIB).min(MOST)),
            joined: get("CLANCY_FORK_RETURN").is_some_and(|v| !fork_profile::is_no(&v)),
        }
    }

    /// Of a `budget`, how much there may be before the card is too full. `capped`: what [`super::fork_room`] leaves of it.
    fn full(&self, budget: u64, capped: u64, rays: bool) -> u64 {
        if rays { capped.min(budget.saturating_sub(self.reserve)) } else { capped }
    }

    /// Up to where the files' textures fill the card once it was. `behind`: what counts least on it.
    fn line(&self, budget: u64, capped: u64, behind: u64, rays: bool) -> u64 {
        let least = if rays { self.reserve.max(limit::CLOSEST) } else { limit::CLOSEST };
        let free = limit::CLOSE.saturating_sub(behind).max(least);
        if self.joined { capped.min(budget.saturating_sub(free)) } else { capped.saturating_sub(free) }
    }
}

static SETTINGS: OnceLock<Settings> = OnceLock::new();
/// What stays free under the budget, and the bytes of the files' textures beside the card, when that was looked at last.
static CUSHION: AtomicU64 = AtomicU64::new(0);
static BESIDE: AtomicU64 = AtomicU64::new(0);
static SAID: AtomicU64 = AtomicU64::new(0);

/// The settings are read, once [`fork_profile`] knows the card.
pub(super) fn begin() {
    if !cfg!(test) {
        let _ = SETTINGS.set(Settings::of(fork_profile::var));
    }
}

fn settings() -> Settings {
    SETTINGS.get().copied().unwrap_or(Settings::OFF)
}

/// Rays find something in this run. (Not asked before there is a world: the answer stands from the first time on, and the player's choice comes first.)
fn rays() -> bool {
    static WORLD: AtomicBool = AtomicBool::new(false);
    if super::frames::world_drawn() {
        WORLD.store(true, Relaxed);
    }
    WORLD.load(Relaxed) && super::light::rays()
}

/// For [`limit::Fullness`]: the room of a `budget` of which `capped` is left.
pub(super) fn full(budget: u64, capped: u64) -> u64 {
    let s = settings();
    if s.reserve == 0 { capped } else { s.full(budget, capped, rays()) }
}

/// What is left until the files' textures go beside the card, with `used` bytes of a `budget` of which `capped` is left; `beside`: bytes of them that
/// are there now.
pub(super) fn left(budget: u64, [used, capped]: [u64; 2], beside: u64) -> i64 {
    BESIDE.store(beside, Relaxed);
    let s = settings();
    if s == Settings::OFF || !limit::unasked() {
        CUSHION.store(budget.saturating_sub(capped).max(s.reserve), Relaxed);
        return limit::left_for_files([used, capped]);
    }
    let line = s.line(budget, capped, limit::behind(), rays());
    let free = budget.saturating_sub(line);
    CUSHION.store(free, Relaxed);
    if free.abs_diff(SAID.load(Relaxed)) >= 128 * MIB {
        SAID.store(free, Relaxed);
        tracing::info!(
            "leapfrog3: reserve: {} MiB of the card's {} stay free: with less the files' textures go beside it, from {} on they come back ({} MiB used, {} MiB beside it)",
            free / MIB,
            budget / MIB,
            (free + limit::comfort(0) as u64) / MIB,
            used / MIB,
            beside / MIB
        );
    }
    line as i64 - used as i64
}

/// How the card stands, for the budgets of what is streamed (`system/fork_stream.rs`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stand {
    /// What we have of the card, what Windows gives us, and what is to stay free of that.
    pub(crate) used: u64,
    pub(crate) budget: u64,
    pub(crate) cushion: u64,
    /// Textures nobody shows any more, which make room.
    pub(crate) later: u64,
    /// The files' textures beside the card, and what Windows moved out.
    pub(crate) beside: u64,
    pub(crate) outside: u64,
    /// The PC has memory to spare.
    pub(crate) spare: bool,
}

/// Nothing: nobody knows, or `CLANCY_FORK_STREAM=0`, or the fork is off.
pub(crate) fn stand() -> Option<Stand> {
    static ON: OnceLock<bool> = OnceLock::new();
    // (Only once the card is known.)
    SETTINGS.get()?;
    if !*ON.get_or_init(|| fork_profile::var("CLANCY_FORK_STREAM").is_some_and(|v| !fork_profile::is_no(&v))) {
        return None;
    }
    let [used, budget] = super::card::memory_used()?;
    Some(Stand {
        used,
        budget,
        cushion: CUSHION.load(Relaxed),
        later: super::handles::files().map_or(0, |files| files.kept_for_later()),
        beside: BESIDE.load(Relaxed),
        outside: super::strayed::bytes(),
        spare: limit::ordinary_has(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A player's RX 6600, and what a margin of 300 MiB leaves.
    const BUDGET: u64 = 6646;
    const CAPPED: u64 = BUDGET - 300;
    const ON: Settings = Settings { reserve: 192 * MIB, joined: true };

    fn line(s: Settings, capped: u64, behind: u64, rays: bool) -> u64 {
        s.line(BUDGET * MIB, capped * MIB, behind * MIB, rays) / MIB
    }

    #[test]
    fn it_is_off_unless_the_profile_gives_values() {
        assert_eq!(Settings::of(|_| None), Settings::OFF);
        let get = |name: &str| Some(if name.ends_with("RESERVE_MB") { "192" } else { "1" }.to_owned());
        assert_eq!(Settings::of(get), ON);
        assert_eq!(Settings::of(|_| Some("0".into())), Settings::OFF);
        assert_eq!(Settings::of(|_| Some("99999999".into())).reserve, MOST);
    }

    #[test]
    fn with_rays_no_less_than_the_reserve_stays_free() {
        // Without a margin: upstream's 256 less what counts least, and 192 instead of 64 at the least.
        assert_eq!([0, 40, 100, 5000].map(|behind| BUDGET - line(ON, BUDGET, behind, true)), [256, 216, 192, 192]);
        assert_eq!([0, 100, 5000].map(|behind| BUDGET - line(ON, BUDGET, behind, false)), [256, 156, 64], "without rays as upstream");
        // The card is too full from there on.
        assert_eq!(ON.full(BUDGET * MIB, BUDGET * MIB, true) / MIB, BUDGET - 192);
        assert_eq!(ON.full(BUDGET * MIB, BUDGET * MIB, false) / MIB, BUDGET);
        assert_eq!(ON.full(BUDGET * MIB, CAPPED * MIB, true) / MIB, CAPPED, "the margin is more already");
    }

    #[test]
    fn the_margin_and_the_reserve_are_not_added_up() {
        for behind in [0, 100, 5000] {
            assert_eq!(line(ON, CAPPED, behind, true), CAPPED);
        }
        // The first stage alone: 364 to 556 stayed free.
        let alone = Settings { joined: false, reserve: 0 };
        assert_eq!([0, 5000].map(|behind| BUDGET - line(alone, CAPPED, behind, true)), [556, 364]);
        // A smaller margin of the player's leaves the reserve.
        assert_eq!(BUDGET - line(ON, BUDGET - 100, 5000, true), 192);
        // While a squeeze lowers the room, that is what counts.
        assert_eq!(line(ON, CAPPED - 448, 0, true), CAPPED - 448);
    }

    #[test]
    fn a_player_s_jumps_fit_into_what_stays_free() {
        let free = BUDGET - line(ON, CAPPED, 5000, true);
        assert!(free >= 267, "p99 of what was more within five seconds");
        assert!(BUDGET - line(ON, BUDGET, 5000, true) >= 84, "p95 without the margin");
    }
}
