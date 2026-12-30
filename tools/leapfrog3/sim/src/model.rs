//! The memory of the card, as simply as the log allows (`docs/LEAPFROG3-SIM.md` says which number is measured and which is supposed).
use std::time::{Duration, Instant};

use crate::rooms::{Decide, owner::Owner, room};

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
    /// Of `exo`, the memory behind the structures for rays (nought: not known).
    pub rays: f64,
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
    /// Chance that what Windows moved out is something the reclaim touches and brings back: until 3.1.8 (render textures somebody writes, and the
    /// heaps of the structures for rays); with 3.1.9's heaps of buffers and of the frames' data too, which go with every reclaim; and with the heaps of
    /// the files' textures as well, which go only with 128 MiB of headroom (`hooks.rs`).
    pub back: f64,
    pub back_buffers: f64,
    pub back_files: f64,
    /// 3.1.9 on a Radeon (`CLANCY_RT_STAYS_MAPPED`, `field.rs`): the memory behind the structures for rays never goes again.
    pub rays_stay: bool,
    /// Part of what Windows moves out that it takes from the render textures nobody writes any more, as far as there are any.
    pub dead_first: f64,
    /// Part of those that may sleep (`Textures::over_with`: flat ones of 1 MiB or more that nothing else stands for; with the fork, not what the
    /// window showed either), and MiB of them a second that do (`asleep.rs`: the largest one, then the next nine frames later).
    pub may_sleep: f64,
    pub sleep_rate: f64,
    /// Which upstream runs where there is no fork. (With one: [`Fork::upstream`].)
    pub upstream: Upstream,
    /// Upstream's own switches, with the fork or without: `CLANCY_NATIVE_PICTURES_SLEEP` (3.1.8) and `CLANCY_CARD_RECLAIM`.
    pub pictures_sleep: bool,
    pub card_reclaim: bool,
}

/// Upstream's reclaim (`strayed.rs`, `hooks.rs`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Upstream {
    /// Until 3.1.5: asked for once the files' textures have moved, and run with 384 MiB of room. (The log is of such a one.)
    V313,
    /// From 3.1.6: by itself, a minute apart: from 128 MiB outside with 128 MiB of room, from 256 MiB with none (`take_reclaim_if_needed`).
    V316,
    /// From 3.1.8: that, ten seconds apart when 32 MiB more are outside than at the last one (`RECLAIM_SPIKE_*`); and render textures that are over
    /// with sleep in ordinary memory while the card is short (`asleep.rs`, `card::short`): they are no longer of the card's.
    V318,
    /// From 3.1.9: that, and the reclaim has the heaps of the buffers and, with headroom, of the files' textures ([`Physics::back_buffers`],
    /// [`Physics::back_files`]); on a Radeon the structures' memory stays ([`Physics::rays_stay`]).
    V319,
}

impl Upstream {
    fn sleeps(self) -> bool {
        matches!(self, Upstream::V318 | Upstream::V319)
    }
}

impl Physics {
    /// All that Windows moves out is reached by the reclaim with this chance, whatever the upstream (the tables' "reclaim recupera").
    pub fn reaching(self, back: f64) -> Physics {
        Physics { back, back_buffers: back, back_files: back, ..self }
    }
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
    /// `CLANCY_FORK_OWNER`.
    pub owner: bool,
    /// `CLANCY_FORK_SQUEEZE`, `CLANCY_FORK_RECLAIM`: off unless asked for since 3.2.
    pub squeezes: bool,
    pub reclaim: bool,
    /// The upstream it stands on.
    pub upstream: Upstream,
}

impl Fork {
    /// As it is by default (a test holds these to `fork_room.rs`): "PRUEBA 1" of `docs/LEAPFROG3-INSTALAR.md`.
    pub const REAL: Fork = Fork { margin: 300, squeeze: 256, trigger: 0, sustain: 0, net: true, owner: true, squeezes: false, reclaim: false, upstream: Upstream::V319 };
    /// With `CLANCY_FORK_SQUEEZE=1` and `CLANCY_FORK_RECLAIM=1` ("PRUEBA 2"): what 3.1 with the owner did unasked.
    pub const FULL: Fork = Fork { squeezes: true, reclaim: true, ..Fork::REAL };
    /// leapfrog3.1 (its own `fork_room.rs`), and 3.0 (the same with the old count): as they were, on the upstream of their day.
    pub const V31: Fork = Fork { sustain: 1, owner: false, upstream: Upstream::V313, ..Fork::FULL };
    pub const BEFORE: Fork = Fork { squeeze: 448, net: false, ..Fork::V31 };

    fn room(&self) -> Box<dyn Decide> {
        let (margin, squeeze) = (self.margin.to_string(), self.squeeze.to_string());
        let net = if self.net { "1" } else { "0" };
        let squeezes = if self.squeezes { "1" } else { "0" };
        room(self.trigger, self.sustain, move |name| match name {
            "CLANCY_FORK_SQUEEZE" => Some(squeezes.to_owned()),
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
    /// The same of what is missed there, and MiB of it on average.
    pub live_minutes: f64,
    pub live: f64,
    /// MiB asleep on average.
    pub asleep: f64,
    /// And when it ended.
    pub slept: f64,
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
    /// What is missed, and what nobody needs.
    live: f64,
    dead: f64,
    /// Of `dead` once, and somebody writes it again.
    again: f64,
    until: f64,
    lasting: bool,
    /// The reclaim reaches it if it reaches more than this part of what there is.
    which: f64,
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
    let mut owner = Owner::new(fork.is_some_and(|f| f.owner));
    // (`fork_owner::reclaim_on`: else the fork asks for no reclaim, and upstream's own wants upstream's room.)
    let asks = fork.is_some_and(|f| f.reclaim);
    let upstream = fork.map_or(ph.upstream, |f| f.upstream);
    let sleeps = upstream.sleeps() && ph.pictures_sleep;
    let stays = upstream == Upstream::V319 && ph.rays_stay;
    let mut stayed_rays = 0.0f64;
    // (`card::short`: less than 768 MiB free, and from then on until 1024 are.)
    let (mut slept, mut short) = (0.0f64, false);
    let mut card = begins_on_card.min(ats[0].files);
    // `limit::Fullness`.
    let (mut over, mut over_since) = (false, None::<f64>);
    let mut blocks: Vec<Block> = Vec::new();
    // (`strayed::watch` reads its counter every 3 s.)
    let mut seen = 0.0;
    let (mut back, mut stayed) = (Back::No, 0.0f64);
    let (mut wanted, mut last_reclaim, mut outside_then) = (false, f64::NEG_INFINITY, 0.0f64);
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
        // Those asleep are not on the card, nor are they there for Windows to take.
        slept = slept.min(at.least * ph.may_sleep);
        let least = at.least - slept;
        // What somebody writes again is missed where it lies. (Render textures: the reclaim has all of those.)
        let mut dead: f64 = blocks.iter().map(|b| b.dead).sum();
        for b in &mut blocks {
            let again = (dead - least).clamp(0.0, b.dead);
            if again > 0.0 {
                (b.dead, b.again, dead) = (b.dead - again, b.again + again, dead - again);
            }
        }
        // (Blocks of the structures that ran empty keep their memory: the most there was of it is there.)
        stayed_rays = if stays { stayed_rays.max(at.rays) } else { at.rays };
        let exo = at.exo + stayed_rays - at.rays;
        let used = exo - slept + card;
        let outside: f64 = blocks.iter().map(|b| b.live + b.again + b.dead).sum();
        short = used + if short { 1024.0 } else { 768.0 } > budget;
        if sleeps && short {
            slept = (slept + ph.sleep_rate * STEP).min(at.least * ph.may_sleep);
        }
        if i % 12 == 0 {
            seen = outside;
        }
        // The fork's look at the budget, and what upstream does with the room.
        let mut room = budget;
        let mut missed = seen;
        if let Some(d) = &mut decider {
            let bytes = |mib: f64| (mib * MIB as f64) as u64;
            let now = clock + Duration::from_secs_f64(t);
            let believed = d.believed(bytes(budget), bytes(used), bytes(seen), now);
            let looks = owner.look(bytes(used), believed, bytes(least), out.reclaims.into(), now);
            missed = if looks.tests { seen } else { looks.outside as f64 / MIB as f64 };
            wanted |= looks.tests && asks;
            let did = d.step(bytes(budget), looks.used, looks.outside, matches!(back, Back::Moving(_) | Back::Wanted(_)), now);
            room = did.cap.map_or(room, |c| room.min(c as f64 / MIB as f64));
            if did.fetch && !matches!(back, Back::Moving(_)) {
                back = Back::Moving(t + card / ph.rate);
            }
            wanted |= did.reclaim && asks;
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
        let left = room - if over { (256.0 - least).max(64.0) } else { (room / 10.0).max(512.0) } - used;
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
        let from = if fork.is_some() { 128.0 } else { 192.0 };
        let roomy = missed >= stayed + from && counted + need(seen, fork) <= room;
        back = match back {
            Back::No if roomy => Back::Wanted(t),
            Back::No => {
                stayed = stayed.min(missed);
                Back::No
            }
            Back::Wanted(_) if !roomy => Back::No,
            Back::Wanted(s) if t - s >= 10.0 => Back::Moving(t + card / ph.rate),
            Back::Moving(until) if t >= until => Back::Over(t),
            Back::Over(s) if t - s >= 10.0 => {
                wanted |= missed >= MUCH && counted + need(seen, fork) <= room;
                stayed = missed;
                Back::No
            }
            b => b,
        };
        let mut reach = ph.back;
        let reclaims = match upstream {
            // (The engine counted the minute from here even if there was no room after all.)
            Upstream::V313 if std::mem::take(&mut wanted) && ph.card_reclaim && t - last_reclaim >= 60.0 => {
                last_reclaim = t;
                let fits = if asks { counted + need(seen, fork) <= budget } else { used + 384.0 <= budget };
                fits && missed >= MUCH
            }
            // By itself, whoever asked: what is missed (the engine tells it that, `hooks.rs`), with upstream's headroom or, asked for, the fork's.
            Upstream::V316 | Upstream::V318 | Upstream::V319 => {
                wanted = false;
                let headroom = if asks { counted + need(seen, fork) <= budget } else { used + 128.0 <= budget };
                let rests = if upstream.sleeps() && missed >= outside_then + 32.0 { 10.0 } else { 60.0 };
                // (The files' heaps by upstream's own count of the headroom, whoever counted it for the reclaim: `strayed::has_headroom`.)
                if upstream == Upstream::V319 {
                    reach = if used + 128.0 <= budget { ph.back_files } else { ph.back_buffers };
                }
                let runs = ph.card_reclaim && ((missed >= MUCH && headroom) || missed >= 256.0) && t - last_reclaim >= rests;
                if runs {
                    (last_reclaim, outside_then) = (t, missed);
                }
                runs
            }
            _ => false,
        };
        if reclaims {
            out.reclaims += 1;
            blocks.iter_mut().for_each(|b| (b.live, b.again) = (if b.which < reach { 0.0 } else { b.live }, 0.0));
            blocks.retain(|b| b.live + b.dead > 0.0);
        }
        // Windows.
        let taken = |mib: f64, blocks: &[Block]| {
            let dead = (mib * ph.dead_first).min((least - blocks.iter().map(|b| b.dead).sum::<f64>()).max(0.0));
            [mib - dead, dead]
        };
        let above = used - budget;
        match windows {
            Windows::Measured(events) => {
                for (e, fired) in events.iter().zip(&mut fired) {
                    if !*fired && above > 0.0 && (e.at - 6.0..e.at + 4.0).contains(&(t + crate::trace::BEGINS)) {
                        *fired = true;
                        let [live, dead] = taken(e.mib, &blocks);
                        blocks.push(Block { live, dead, again: 0.0, until: e.stays.map_or(f64::INFINITY, |s| t + s), lasting: e.stays.is_none_or(|s| s >= LONG), which: 0.499 });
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
                        let [live, dead] = taken(mib, &blocks);
                        blocks.push(Block { live, dead, again: 0.0, until, lasting: true, which });
                    } else if whether < ph.lasting + ph.passing {
                        let [live, dead] = taken(80.0 + 48.0 * how_long, &blocks);
                        blocks.push(Block { live, dead, again: 0.0, until: t + 5.0 + 5.0 * how_long, lasting: false, which: 1.0 });
                    }
                }
            }
        }
        let live: f64 = blocks.iter().map(|b| b.live + b.again).sum();
        let outside = live + blocks.iter().map(|b| b.dead).sum::<f64>();
        out.live += live;
        out.live_minutes += if live >= MUCH { STEP / 60.0 } else { 0.0 };
        out.asleep += slept;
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
            out.used.push((exo - slept + card, card));
        }
    }
    out.slept = slept;
    let n = ats.len() as f64;
    out.beside /= n;
    out.outside /= n;
    out.live /= n;
    out.asleep /= n;
    out.squeeze_s /= f64::from(out.squeezes.max(1));
    out
}
