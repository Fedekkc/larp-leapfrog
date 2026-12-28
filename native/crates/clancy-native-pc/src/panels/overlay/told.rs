//! What the cards say, and in which words.
use clancy_native_core::i18n;

use super::sensors::Reading;
use crate::render::figures::Kept;
use crate::render::rr::State;

/// The last frames the whole card's graph has room for.
pub(super) const FRAMES: usize = 200;
/// What the card holds for a purpose has a line of its own from here on.
const LEAST: u64 = 64 << 20;
const FREE: [u8; 3] = [112, 132, 162];
const OTHER: [u8; 3] = [136, 140, 150];
pub(super) const UNNAMED: [u8; 3] = [84, 92, 110];

#[derive(Clone, Debug, Default)]
pub(super) struct Told {
    pub(super) playtime: Option<String>,
    /// Frames a second and milliseconds of one, over the last second.
    pub(super) rate: Option<(f32, f32)>,
    /// Pictures a second the screen shows, while some are generated.
    pub(super) shown: Option<f64>,
    /// The last frames in milliseconds, the oldest first.
    pub(super) times: Vec<f32>,
    /// Of the last minute: the slowest hundredth, the slowest thousandth, the longest.
    pub(super) lows: Option<[f32; 3]>,
    /// The processor and the card.
    pub(super) hardware: (String, String),
    pub(super) reading: Reading,
    /// How busy the card is by our own count, where Windows does not say.
    pub(super) busy: Option<f32>,
    /// Its lanes to the PC, if they are too few.
    pub(super) lanes: Option<u32>,
    /// The size the engine draws in for the upscaler, and how much that is of the picture's width in percent.
    pub(super) render: Option<([u32; 2], Option<u32>)>,
    pub(super) output: [u32; 2],
    pub(super) hdr: bool,
    pub(super) upscaler: String,
    /// ... and something of it that was asked for is not there.
    pub(super) lacks: bool,
    /// As [`crate::render::figures::Made::reflex`], and how long it holds a frame back.
    pub(super) reflex: u8,
    pub(super) holds: Option<f32>,
    /// The game's memory, the PC's that is used, and all of it.
    pub(super) ram: Option<[u64; 3]>,
    pub(super) commit: u64,
    pub(super) vram: Option<Vram>,
    /// Some of what belongs on the card lies beside it.
    pub(super) strayed: bool,
    pub(super) pipelines: u64,
    pub(super) waiting: u64,
}

/// The card's memory and the PC's that it reads (given, used), and what is in the first.
#[derive(Clone, Debug, Default)]
pub(super) struct Vram {
    pub(super) groups: [[u64; 2]; 2],
    pub(super) pools: Pools,
}

/// The bar's parts from the left, the lines under it, and how much the whole bar is.
#[derive(Clone, Debug, Default)]
pub(super) struct Pools {
    pub(super) stacked: Vec<(u64, [u8; 3])>,
    pub(super) rows: Vec<(&'static str, u64, [u8; 3])>,
    pub(super) scale: u64,
}

pub(super) fn pools([given, used]: [u64; 2], kept: &Kept) -> Pools {
    let mut parts = vec![
        (i18n::text("card.streamed"), kept.files, [86, 156, 255]),
        (i18n::text("card.later"), kept.later, [70, 108, 168]),
        (i18n::text("card.textures"), kept.drawn, [255, 146, 72]),
        (i18n::text("card.copies"), kept.buffers, [96, 206, 124]),
        (i18n::text("card.heaps_free"), kept.free, FREE),
    ];
    parts.sort_by_key(|p| std::cmp::Reverse(p.1));
    let named: u64 = parts.iter().map(|p| p.1).sum();
    let unnamed = used.saturating_sub(named);
    let stacked = parts.iter().map(|p| (p.1, p.2)).chain([(unnamed, UNNAMED)]).collect();
    let small: u64 = parts.iter().filter(|p| p.1 < LEAST).map(|p| p.1).sum();
    parts.push((i18n::text("card.unnamed_vram"), unnamed, UNNAMED));
    parts.sort_by_key(|p| std::cmp::Reverse(p.1));
    parts.retain(|p| p.1 >= LEAST);
    if small > 0 {
        parts.push((i18n::text("card.smaller_pools"), small, OTHER));
    }
    Pools { stacked, rows: parts, scale: given.max(used).max(named).max(1) }
}

/// The large figure, and the game's own rate beside it while the large one counts generated pictures too.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Headline {
    pub(super) big: f64,
    pub(super) small: Option<f64>,
}

/// (Both are counted over other whiles: what the screen shows is never said to be less than the game's.)
pub(super) fn headline(game: f64, shown: Option<f64>) -> Headline {
    shown.map_or(Headline { big: game, small: None }, |shown| Headline { big: shown.max(game), small: Some(game) })
}

pub(super) fn pill(rate: f64) -> String {
    format!("{} {rate:.0}", i18n::text("card.game_rate").to_uppercase())
}

pub(super) fn playtime(session: u64, total: Option<u64>) -> String {
    let time = |minutes: u64| format!("{}:{:02}", minutes / 60, minutes % 60);
    i18n::format("card.playtime", &[&time(session), &total.map_or_else(|| "?".to_owned(), time)])
}

/// What stands behind the upscaler's name of Ray Reconstruction, and whether something of it is missing. (The menu says why.)
pub(super) fn reconstruction(state: &State) -> (&'static str, bool) {
    match state {
        State::Off => ("", false),
        State::Waits | State::Makes => (" + RR", false),
        State::Filtered { .. } | State::Not(_) => (", RR: -", true),
    }
}
