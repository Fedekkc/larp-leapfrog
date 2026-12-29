//! The memory of the card, as simply as the log allows (`docs/LEAPFROG3-SIM.md` says which number is measured and which is supposed).
use std::time::{Duration, Instant};

use crate::rooms::{Decide, room};

/// Seconds between two looks at the budget (`files_card.rs`, `TIDY`).
pub const STEP: f64 = 0.25;
pub const MIB: u64 = 1 << 20;
/// One chance for Windows to act in so many seconds at the most.
pub const SLOT: f64 = 60.0;
/// "Sustained": so much outside for so long.
pub const MUCH: f64 = 128.0;
pub const LONG: f64 = 60.0;

/// One moment of a session, whatever the fork does: `exo` is all that DXGI counts as ours on the card but for the files' textures.
#[derive(Clone, Copy, Default)]
pub struct At {
    pub exo: f64,
    /// The files' textures, wherever they lie.
    pub files: f64,
    /// Render textures that count least (`limit::set_behind`).
    pub least: f64,
}

/// How the card and Windows behave.
#[derive(Clone, Copy)]
pub struct Physics {
    /// MiB of the files' heaps a second that go beside the card, or come back.
    pub rate: f64,
    /// Over the budget by so much counts as a chance for Windows to act.
    pub over_by: f64,
    /// Chance that such a moment ends in a lasting move out, and in one that passes by itself.
    pub lasting: f64,
    pub passing: f64,
    /// Chance that what Windows moved out is something the reclaim touches and brings back.
    pub back: f64,
}

/// What Windows did in the log, to be done again where the simulated card is over its budget at that time too.
#[derive(Clone, Copy)]
pub struct Event {
    pub at: f64,
    pub mib: f64,
    /// Seconds it stays (none: for good).
    pub stays: Option<f64>,
}

pub enum Windows<'a> {
    /// The log's own.
    Measured(&'a [Event]),
    /// By chance, one number for every [`SLOT`] and use: the same for every setting that is compared.
    Chance(&'a [[f64; 3]]),
}

#[derive(Clone, Copy)]
pub struct Fork {
    pub margin: u64,
    pub squeeze: u64,
    /// 0, 0: the real module.
    pub trigger: u64,
    pub sustain: u64,
    /// `CLANCY_FORK_ROOM_NET`: what is outside is not counted as used too.
    pub net: bool,
}

impl Fork {
    /// As it is by default (a test holds these to `fork_room.rs`), and as leapfrog3.0 was.
    pub const REAL: Fork = Fork { margin: 300, squeeze: 256, trigger: 0, sustain: 0, net: true };
    pub const BEFORE: Fork = Fork { squeeze: 448, net: false, ..Fork::REAL };

    fn room(&self) -> Box<dyn Decide> {
        let (margin, squeeze) = (self.margin.to_string(), self.squeeze.to_string());
        let net = if self.net { "1" } else { "0" };
        room(self.trigger, self.sustain, move |name| match name {
            "CLANCY_FORK_MARGIN_MB" => Some(margin.clone()),
            "CLANCY_FORK_SQUEEZE_MB" => Some(squeeze.clone()),
            "CLANCY_FORK_ROOM_NET" => Some(net.to_owned()),
            _ => None,
        })
    }
}

#[derive(Clone, Debug, Default)]
pub struct Out {
    /// Second of the first lasting move out.
    pub first: Option<f64>,
    /// MiB x minutes outside, and minutes with [`MUCH`] or more there.
    pub mib_min: f64,
    pub minutes: f64,
    /// Second in which 64 MiB or more were outside for the last time.
    pub last: Option<f64>,
    pub squeezes: u32,
    pub squeeze_s: f64,
    /// Squeezes that found no room.
    pub in_vain: u32,
    pub reclaims: u32,
    /// MiB of the files' textures sent beside the card, all told, and how many lay there on average.
    pub sent: f64,
    pub beside: f64,
    pub outside: f64,
    /// Chances Windows had.
    pub chances: u32,
    /// Samples of (used, card's files), every five seconds.
    pub used: Vec<(f64, f64)>,
}

struct Block {
    mib: f64,
    until: f64,
    lasting: bool,
    back: bool,
}

/// `Card::fetch_back` (upstream's, whose numbers the fork changes).
#[derive(Clone, Copy)]
enum Back {
    No,
    Wanted(f64),
    Moving(f64),
    Over(f64),
}

/// The room bringing `outside` back needs (`fork_room::need`).
fn need(outside: f64, fork: Option<Fork>) -> f64 {
    match fork {
        None => 384.0,
        Some(_) => (outside.min(256.0) + 64.0).max(160.0),
    }
}

/// Plays a session of `ats` (one every [`STEP`]) through the card, with the fork or without.
pub fn play(ats: &[At], budget: impl Fn(usize) -> f64, begins_on_card: f64, fork: Option<Fork>, ph: Physics, windows: &Windows) -> Out {
    let (mut out, clock) = (Out::default(), Instant::now());
    let mut decider = fork.map(|f| f.room());
    let mut card = begins_on_card.min(ats[0].files);
    // `limit::Fullness`.
    let (mut over, mut over_since) = (false, None::<f64>);
    let mut blocks: Vec<Block> = Vec::new();
    // (`strayed::watch` reads its counter every 3 s.)
    let mut seen = 0.0;
    let (mut back, mut stayed) = (Back::No, 0.0f64);
    let (mut wanted, mut last_reclaim) = (false, f64::NEG_INFINITY);
    let mut much_since = None::<f64>;
    let mut last_chance = f64::NEG_INFINITY;
    let (mut squeezing, mut fired) = (None::<f64>, vec![false; if let Windows::Measured(e) = windows { e.len() } else { 0 }]);
    let mut files_before = ats[0].files;
    for (i, at) in ats.iter().enumerate() {
        let (t, budget) = (i as f64 * STEP, budget(i));
        // The title's own wishes: new textures go on the card while there is room for a heap, others beside it; those it drops lay anywhere.
        let grown = at.files - files_before;
        if grown < 0.0 {
            card *= at.files / files_before;
        }
        files_before = at.files;
        blocks.retain(|b| b.until > t);
        let used = at.exo + card;
        let outside: f64 = blocks.iter().map(|b| b.mib).sum();
        if i % 12 == 0 {
            seen = outside;
        }
        // The fork's look at the budget, and what upstream does with the room.
        let mut room = budget;
        if let Some(d) = &mut decider {
            let did = d.step((budget * MIB as f64) as u64, (used * MIB as f64) as u64, (seen * MIB as f64) as u64, matches!(back, Back::Moving(_) | Back::Wanted(_)), clock + Duration::from_secs_f64(t));
            room = did.cap.map_or(room, |c| room.min(c as f64 / MIB as f64));
            if did.fetch && !matches!(back, Back::Moving(_)) {
                back = Back::Moving(t + card / ph.rate);
            }
            wanted |= did.reclaim;
            for s in &did.say {
                if s.contains("lower until there is") {
                    out.squeezes += 1;
                    squeezing = Some(t);
                } else if s.contains("no room after") {
                    out.in_vain += 1;
                } else if s.starts_with("squeeze: over") {
                    out.squeeze_s += squeezing.take().map_or(0.0, |s| t - s);
                }
            }
        }
        let turns = if over { used + 1024.0 <= room } else { used > room };
        match (turns, over_since) {
            (false, _) => over_since = None,
            (true, None) => over_since = Some(t),
            (true, Some(s)) if t - s >= if over { 20.0 } else { 3.0 } => (over, over_since) = (!over, None),
            _ => {}
        }
        // `limit::left_for_files`, `files_card::turns`, `Card::take`.
        let left = room - if over { (256.0 - at.least).max(64.0) } else { (room / 10.0).max(512.0) } - used;
        if grown > 0.0 && (!over || left >= 16.0) {
            card += grown;
        }
        let most = ph.rate * STEP;
        if over && left < 0.0 {
            let gone = most.min(-left).min(card);
            card -= gone;
            out.sent += gone;
        } else if left >= if over { 128.0 + 16.0 } else { 512.0 + 16.0 } {
            card = (card + most).min(at.files);
        }
        // Upstream's way back. (`fork_room::fits`: for it and for the reclaim.)
        let counted = if fork.is_some_and(|f| f.net) { used - seen } else { used };
        let least = if fork.is_some() { 128.0 } else { 192.0 };
        let roomy = seen >= stayed + least && counted + need(seen, fork) <= room;
        back = match back {
            Back::No if roomy => Back::Wanted(t),
            Back::No => {
                stayed = stayed.min(seen);
                Back::No
            }
            Back::Wanted(_) if !roomy => Back::No,
            Back::Wanted(s) if t - s >= 10.0 => Back::Moving(t + card / ph.rate),
            Back::Moving(until) if t >= until => Back::Over(t),
            Back::Over(s) if t - s >= 10.0 => {
                wanted |= seen >= MUCH && counted + need(seen, fork) <= room;
                stayed = seen;
                Back::No
            }
            b => b,
        };
        if std::mem::take(&mut wanted) && t - last_reclaim >= 60.0 {
            // (The engine counts the minute from here even if there is no room after all.)
            last_reclaim = t;
            if counted + need(seen, fork) <= budget && seen >= MUCH {
                out.reclaims += 1;
                blocks.retain(|b| !b.back);
            }
        }
        // Windows.
        let above = used - budget;
        match windows {
            Windows::Measured(events) => {
                for (e, fired) in events.iter().zip(&mut fired) {
                    if !*fired && above > 0.0 && (e.at - 6.0..e.at + 4.0).contains(&(t + crate::trace::BEGINS)) {
                        *fired = true;
                        blocks.push(Block { mib: e.mib, until: e.stays.map_or(f64::INFINITY, |s| t + s), lasting: e.stays.is_none_or(|s| s >= LONG), back: ph.back >= 0.5 });
                    }
                }
                if above > ph.over_by && t - last_chance >= SLOT {
                    (last_chance, out.chances) = (t, out.chances + 1);
                }
            }
            Windows::Chance(by) => {
                if above > ph.over_by && t - last_chance >= SLOT {
                    (last_chance, out.chances) = (t, out.chances + 1);
                    let [whether, how_long, which] = by[(t / SLOT) as usize];
                    if whether < ph.lasting {
                        // The log's first stayed for good; the two later ones for some minutes.
                        let first = !blocks.iter().any(|b| b.until.is_infinite());
                        let (mib, until) = if first { (256.0, f64::INFINITY) } else { (175.0, t + 120.0 + 180.0 * how_long) };
                        blocks.push(Block { mib, until, lasting: true, back: which < ph.back });
                    } else if whether < ph.lasting + ph.passing {
                        blocks.push(Block { mib: 80.0 + 48.0 * how_long, until: t + 5.0 + 5.0 * how_long, lasting: false, back: false });
                    }
                }
            }
        }
        let outside: f64 = blocks.iter().map(|b| b.mib).sum();
        if outside >= MUCH && blocks.iter().any(|b| b.lasting) {
            let since = *much_since.get_or_insert(t);
            if t - since >= LONG && out.first.is_none() {
                out.first = Some(since);
            }
        } else {
            much_since = None;
        }
        if outside >= 64.0 {
            out.last = Some(t);
        }
        out.mib_min += outside * STEP / 60.0;
        out.minutes += if outside >= MUCH { STEP / 60.0 } else { 0.0 };
        out.beside += at.files - card;
        out.outside += outside;
        if i % 20 == 0 {
            out.used.push((at.exo + card, card));
        }
    }
    let n = ats.len() as f64;
    out.beside /= n;
    out.outside /= n;
    out.squeeze_s /= f64::from(out.squeezes.max(1));
    out
}
