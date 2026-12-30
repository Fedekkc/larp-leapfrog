//! larp-leapfrog 3 (`docs/LEAPFROG3.md`): a margin under the budget for the files' textures (`CLANCY_FORK_TRACK=1`; off since upstream 3.1.11).
//!
//! Upstream leaves 64 MiB free of what Windows gives us once the card was too full ([`super::limit`]), and says why: Windows bears about 256 MiB too
//! many, and with 192 MiB free 3 % of the frames a second went to textures read over the bus. This leaves [`MARGIN`] more, and as much more as Windows
//! moved out: the room follows DXGI's budget less both, with a dead band and a slow rise. It is here to hold one against the other on a card where
//! Windows moves out much all the same; the two add up, which is why nobody has both unasked.
//!
//! Pure logic, stepped from [`super::files_card::Card::budget`].
use std::time::{Duration, Instant};

use super::fork_profile;

const MIB: u64 = 1 << 20;
const MARGIN: u64 = 300 * MIB;
const MARGIN_MOST: u64 = 1024 * MIB;
/// Outside the card from so much on counts (less: the two counters are not from the same moment, [`super::strayed::WORTH_A_WORD`]).
const WORTH: u64 = 64 * MIB;
/// It falls when the target is so far below it, and rises only when so far above.
const BAND: u64 = 32 * MIB;
/// It rises by so much at most, so often.
const RISE: u64 = 64 * MIB;
const RISE_EVERY: Duration = Duration::from_secs(10);
/// It never goes lower than so far under the budget, nor under half of it.
const DEEPEST: u64 = 1280 * MIB;
/// What is outside lowers it only once it has been there for so long, and by no more than so much.
const FALLS_AFTER: Duration = Duration::from_secs(5);
const FALLS_MOST: u64 = 256 * MIB;

#[derive(Debug, Default)]
pub(super) struct Track {
    /// None: it is off.
    margin: Option<u64>,
    room: Option<u64>,
    rose: Option<Instant>,
    outside_since: Option<Instant>,
    /// What was last said of it.
    said: u64,
}

impl Track {
    /// As the environment asks, once [`fork_profile`] knows the card.
    pub(super) fn asked() -> Track {
        let track = Track::of(fork_profile::var);
        if let Some(margin) = track.margin {
            tracing::info!("leapfrog3: track: {} MiB more than upstream's stay free of the files' textures (CLANCY_FORK_TRACK)", margin / MIB);
        }
        track
    }

    fn of(get: impl Fn(&str) -> Option<String>) -> Track {
        let on = get("CLANCY_FORK_TRACK").is_some_and(|v| !v.trim().is_empty() && !fork_profile::is_no(&v));
        let margin = get("CLANCY_FORK_MARGIN_MB").and_then(|v| v.trim().parse::<u64>().ok()).map_or(MARGIN, |m| m.saturating_mul(MIB).min(MARGIN_MOST));
        Track { margin: on.then_some(margin), ..Track::default() }
    }

    /// One look: Windows gives `budget`, we use `used`, and `outside` of it lies in ordinary memory ([`super::strayed::bytes`]). The room of the files'
    /// textures, and a line for the log.
    pub(super) fn step(&mut self, budget: u64, used: u64, outside: u64, now: Instant) -> (u64, Option<String>) {
        let Some(margin) = self.margin.filter(|_| budget != 0) else { return (budget, None) };
        if outside < WORTH {
            self.outside_since = None;
        } else {
            self.outside_since.get_or_insert(now);
        }
        let lasts = self.outside_since.is_some_and(|s| now.saturating_duration_since(s) >= FALLS_AFTER);
        let less = if lasts { outside.min(FALLS_MOST) } else { 0 };
        let floor = budget.saturating_sub(DEEPEST).max(budget / 2);
        let target = budget.saturating_sub(margin).saturating_sub(less).max(floor);
        let next = match self.room {
            None => target,
            Some(room) if target + BAND < room => target,
            Some(room) if target > room + BAND && self.rose.is_none_or(|r| now.saturating_duration_since(r) >= RISE_EVERY) => {
                self.rose = Some(now);
                room + (target - room).min(RISE)
            }
            Some(room) => room,
        };
        let says = (self.room.is_none() || next.abs_diff(self.said) >= 128 * MIB).then(|| {
            self.said = next;
            let [next, budget, margin, outside, used] = [next, budget, margin, outside, used].map(|n| n / MIB);
            format!("track: files' room {next} MiB (budget {budget} MiB, margin {margin} MiB, outside {outside} MiB, used {used} MiB)")
        });
        self.room = Some(next);
        (next.min(budget), says)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUDGET: u64 = 6467 * MIB;

    #[test]
    fn it_is_off_unless_somebody_asks_and_changes_nothing_then() {
        let set = |on: &'static str, margin: &'static str| move |name: &str| Some(if name.ends_with("TRACK") { on } else { margin }.to_owned());
        assert!([Track::of(|_| None), Track::of(set("0", "300")), Track::of(set(" ", "300"))].iter().all(|t| t.margin.is_none()));
        assert_eq!([Track::of(set("1", "")), Track::of(set("1", "200")), Track::of(set("on", "99999"))].map(|t| t.margin), [MARGIN, 200 * MIB, MARGIN_MOST].map(Some));
        assert_eq!(Track::default().step(BUDGET, BUDGET, 500 * MIB, Instant::now()), (BUDGET, None));
    }

    #[test]
    fn it_follows_the_budget_and_what_is_outside() {
        let (mut t, t0) = (Track { margin: Some(MARGIN), ..Track::default() }, Instant::now());
        let mut at = |budget: u64, outside: u64, sec: u64| t.step(budget * MIB, 6000 * MIB, outside * MIB, t0 + Duration::from_secs(sec)).0 / MIB;
        assert_eq!(at(6467, 0, 0), 6167);
        assert_eq!((at(6467, 200, 1), at(6467, 200, 5)), (6167, 6167), "what passes by itself changes nothing");
        assert_eq!(at(6467, 200, 6), 5967);
        assert_eq!(at(6467, 5000, 7), 5911, "no more than so much of it");
        assert_eq!((at(6467, 0, 8), at(6467, 0, 9), at(6467, 0, 18)), (5975, 5975, 6039), "it rises slowly");
        assert_eq!(at(1000, 0, 19), 700);
        assert_eq!(at(400, 0, 20), 200, "half of it at the least");
    }
}
