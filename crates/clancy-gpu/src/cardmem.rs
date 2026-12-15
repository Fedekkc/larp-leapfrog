//! The card's memory as one budget for the whole layer: what the system
//! allows, what the layer aims to stay under, and what each pool may be
//! asked to give up for it.
//!
//! The system accounts a budget of the card's own memory to the process and
//! does not refuse what goes past it: it moves the excess to the PC's
//! memory, the card then reads it from there, and frames take seconds until
//! the device is removed (two release runs on a card with a budget of
//! 7.1 GB, as a Series S: 11.8 and 13.6 GB in use at the removal). Nothing
//! of the title's sizes itself by the host's card (its budgets are constants
//! by console), so the bound is the layer's to keep. `crate::hostmem` is
//! the account of what each pool holds; this module is what is done with it.
//!
//! **The figures.** The system's budget and use ([`figures`]) are asked once
//! a frame and held: every reader in a frame goes by the same figures, and
//! a copy made on a title thread costs no call into the system. The launch
//! may name a lower budget (`clancy run --card-budget`, [`ask`]): for a
//! card other programs share, and for a run on a large card that is to
//! behave as a small one.
//!
//! **The target** is the budget less a margin ([`Figures::target`]): the
//! system's budget moves by hundreds of MB while a title runs, and what no
//! pool names (the runtime's and the driver's own) grows with it. The layer
//! aims to keep the use at or under the target.
//!
//! **The classes.** A pool is of one class ([`Class`]), which says what is
//! done with it when the use nears the target, in this order:
//! - a cache is dropped (the kept mip textures, `crate::mips` `Store::trim`;
//!   free space of the layer's heaps);
//! - what can be placed in the PC's memory instead is placed there
//!   ([`may_place`], asked when a copy is made);
//! - the title's own demand is left to the title, which bounds it by its
//!   stream budget: that budget stepped down while the world ran had the
//!   title retry refused loads tens of thousands of times a frame and shed
//!   slowly, so nothing here moves it; the player can ask for coarser
//!   streamed textures (the texture detail, [`ask_texture_drop`]), and the
//!   streaming pressure ([`Pressure`]) thins far textures first while the
//!   pool refuses or the card is past its target, which the title then
//!   streams by its own level choice;
//! - the rest is required and is never refused.
//!
//! What was given up is counted in every build and said with the account's
//! line ([`line`]).

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use crate::hostmem::Pool;

/// What may be done with a pool's memory when the use nears the target
/// (module comment), in the order it is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Class {
    /// Held to save work, made again from what the title or the layer still
    /// has: dropped first.
    Cache = 0,
    /// On the card for speed, with a variant in the PC's memory.
    Placeable,
    /// What the title streams, bounded by its own stream budget.
    TitleDemand,
    /// What the title's frame cannot do without.
    Required,
}

/// Every class, in [`Class`]'s order, with its name in the line.
pub(crate) const CLASSES: [(Class, &str); 4] = [
    (Class::Cache, "cache"),
    (Class::Placeable, "placeable"),
    (Class::TitleDemand, "the title's streaming"),
    (Class::Required, "required"),
];

/// The class of `pool`'s memory on the card. The streamed textures are two
/// classes in one pool: the kept ones are a cache, counted apart by the
/// caller (`crate::mips::kept_bytes`).
pub(crate) fn class(pool: Pool) -> Class {
    match pool {
        Pool::Streamed | Pool::Geometry => Class::TitleDemand,
        Pool::Copies | Pool::Bind => Class::Placeable,
        Pool::Textures
        | Pool::FedHeap
        | Pool::RayTracing
        | Pool::FrameGen
        | Pool::Sharpen
        | Pool::Upload
        | Pool::ReadBack
        | Pool::Diagnostics
        | Pool::AliasPool => Class::Required,
    }
}

/// The budget the launch asked for, in bytes; 0: the system's.
static ASKED: AtomicU64 = AtomicU64::new(0);

/// The launch names a budget of the card's memory (`clancy run
/// --card-budget`), in bytes: it takes the place of the system's where it
/// is lower. Call before the title runs.
pub fn ask(budget: Option<u64>) {
    ASKED.store(budget.unwrap_or(0), Relaxed);
    if let Some(b) = budget {
        tracing::info!("card memory: budget {} MB (--card-budget); the lower of it and the system's holds", b >> 20);
    }
}

/// The budget the launch named ([`ask`]), in bytes; 0 for none.
pub(crate) fn asked() -> u64 {
    ASKED.load(Relaxed)
}

/// The card's memory as the layer goes by it, in bytes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Figures {
    /// The budget: the system's, or the launch's where that is lower.
    pub(crate) budget: u64,
    /// The system's own budget.
    pub(crate) system: u64,
    /// The card's own memory in use, by the system's count.
    pub(crate) used: u64,
}

impl Figures {
    /// What the layer aims to stay under: the budget less a thirty-second
    /// of it, at least [`MARGIN_LEAST`].
    pub(crate) fn target(&self) -> u64 {
        self.budget.saturating_sub((self.budget / 32).max(MARGIN_LEAST))
    }

    /// The free space the streamed textures' heaps are held at while the
    /// use is near the target (`crate::mips` `Store::trim`): what the
    /// textures of the next frames take with no heap made. A sixteenth of
    /// the budget, between [`RESERVE_LEAST`] and [`RESERVE_MOST`].
    pub(crate) fn reserve(&self) -> u64 {
        (self.budget / 16).clamp(RESERVE_LEAST, RESERVE_MOST)
    }
}

/// The least margin between the budget and the target. (A sixteenth of the
/// budget, at least 256 MB, held a 6 GB card at 4.7-4.8 GB of a budget of
/// 5226 MB that never moved, with streamed textures thinned for want of
/// room.)
const MARGIN_LEAST: u64 = 160 << 20;
/// The bounds of [`Figures::reserve`].
const RESERVE_LEAST: u64 = 256 << 20;
const RESERVE_MOST: u64 = 1 << 30;

/// How long figures are held when no frame begins (a load).
const HELD: Duration = Duration::from_millis(50);

/// The last look at the system: the frame and the time of it, what it
/// gave, and the bytes of the streamed textures' heaps then.
struct Look {
    frame: u64,
    at: Option<Instant>,
    figures: Option<Figures>,
    heaps: u64,
}

static LOOK: Mutex<Look> = Mutex::new(Look { frame: 0, at: None, figures: None, heaps: 0 });

/// The card's room under the target at the last look, with the count of
/// looks it is from, in one word ([`room`]): the count in the high 32 bits,
/// the room in the low 32 in [`ROOM_UNIT`]s, [`NO_FIGURES`] where the system
/// reports none. One word, so a reader never pairs one look's count with
/// another look's room: two words, however ordered, let a reader take the
/// count of one look and the room of the next. Before a look: count 0, no
/// figures.
static ROOM_LOOK: AtomicU64 = AtomicU64::new(NO_FIGURES as u64);
/// The room's unit in [`ROOM_LOOK`]: the pager's own (it counts its use in
/// 64 KiB). A room is rounded down to it, never up past what the look gave.
const ROOM_UNIT: u64 = 64 << 10;
const NO_FIGURES: u32 = u32::MAX;

/// A look that gave `room` (`None`: no figures), published in `word` in one
/// store with the next count of looks (wrapping at 32 bits; a count is only
/// compared with another for change).
fn publish_room(word: &AtomicU64, room: Option<u64>) {
    let units = room.map_or(NO_FIGURES, |r| (r / ROOM_UNIT).min(u64::from(NO_FIGURES - 1)) as u32);
    let _ = word.fetch_update(std::sync::atomic::Ordering::Release, Relaxed, |w| {
        Some(((w >> 32).wrapping_add(1) & 0xFFFF_FFFF) << 32 | u64::from(units))
    });
}

/// The count of looks and the room (`None`: no figures) in `word`, both of
/// one look ([`publish_room`]).
fn read_room(word: &AtomicU64) -> (u64, Option<u64>) {
    let w = word.load(std::sync::atomic::Ordering::Acquire);
    let units = w as u32;
    (w >> 32, (units != NO_FIGURES).then(|| u64::from(units) * ROOM_UNIT))
}

/// The card's room under the target as of the last look ([`ROOM_LOOK`]),
/// `None` where the system reports no figures, with the count of looks it
/// is from: without a look, for a caller under a lock of the title's, which
/// a look (this module's lock, the system's figures, the heaps' count)
/// must not be taken under (`crate::pager`'s loan). The room is the card's
/// free memory under the target past everything on it now, whoever's.
pub(crate) fn room() -> (u64, Option<u64>) {
    read_room(&ROOM_LOOK)
}

/// A look at the card that gave `room` (`None`: no figures), for tests.
#[cfg(test)]
pub(crate) fn set_room(room: Option<u64>) {
    publish_room(&ROOM_LOOK, room);
}

/// The figures of this frame and the streamed textures' heaps' bytes at the
/// look that gave them; the system is asked at the first call of a frame
/// (and after [`HELD`] where none begins). `None`: the system reports none,
/// or no host is made yet (the frame line's telemetry asks too, and must
/// not make one).
fn look() -> (Option<Figures>, u64) {
    // Before the look is kept: a later caller with a host gets its own.
    let Some(host) = crate::host::host_if_initialized() else {
        return (None, 0);
    };
    let frame = crate::frame::current();
    let mut l = LOOK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if l.at.is_some_and(|at| l.frame == frame && at.elapsed() < HELD) {
        return (l.figures, l.heaps);
    }
    let asked = ASKED.load(Relaxed);
    l.figures = host.video_memory().map(|[system, used, ..]| Figures {
        budget: if asked == 0 { system } else { system.min(asked) },
        system,
        used,
    });
    l.heaps = crate::texheap::bytes().map_or(0, |[heaps, _]| heaps);
    publish_room(&ROOM_LOOK, l.figures.map(|f| f.target().saturating_sub(f.used)));
    PLACED_SINCE.store(0, Relaxed);
    (l.frame, l.at) = (frame, Some(Instant::now()));
    add(LOOKS, 1);
    if l.figures.is_some_and(|f| f.used > f.target()) {
        add(LOOKS_OVER, 1);
    }
    (l.figures, l.heaps)
}

/// The card's memory as the layer goes by it this frame; `None`: the
/// system reports no figures.
pub(crate) fn figures() -> Option<Figures> {
    look().0
}

/// How long [`await_frees`] waits at most.
const FREES_MOST: Duration = Duration::from_millis(1500);
/// Between two of [`await_frees`]'s readings.
const FREES_STEP: Duration = Duration::from_millis(20);
/// A fall smaller than this between two readings is the use standing.
const FREES_STEADY: u64 = 16 << 20;
/// The readings in a row the use stands for before [`await_frees`] stops.
const FREES_STEADY_READS: usize = 3;

/// After a settle at a change of the alias pool's layout (`crate::poolheap`): waits, up to
/// [`FREES_MOST`], while the card's own memory in use still falls (the targets the title let go
/// of, freed once what used them landed), then has the next [`figures`] look again, so what is
/// made next is weighed and made with them gone. Says what it waited for when the use fell.
pub(crate) fn await_frees() {
    let Some(host) = crate::host::host_if_initialized() else {
        return;
    };
    let start = Instant::now();
    let most = (FREES_MOST.as_millis() / FREES_STEP.as_millis()) as usize;
    let read = || host.video_memory().map(|[_, used, ..]| used);
    let mut first = true;
    let waited = settle_reads(
        || {
            if !std::mem::take(&mut first) {
                std::thread::sleep(FREES_STEP);
            }
            read()
        },
        most,
    );
    LOOK.lock().unwrap_or_else(std::sync::PoisonError::into_inner).at = None;
    if let Some((from, to, _)) = waited
        && to.saturating_add(FREES_STEADY) < from
    {
        tracing::info!(
            from_mb = from >> 20,
            to_mb = to >> 20,
            ms = start.elapsed().as_millis() as u64,
            "card memory: waited at a change of the alias pool's layout for the targets let go of to be freed"
        );
    }
}

/// Reads the use with `read` (up to `most` readings) until it stands for [`FREES_STEADY_READS`]
/// readings in a row: the first reading, the last and the readings taken. `None`: no figures.
fn settle_reads(mut read: impl FnMut() -> Option<u64>, most: usize) -> Option<(u64, u64, usize)> {
    let first = read()?;
    let (mut last, mut reads, mut standing) = (first, 1, 0);
    while reads < most.max(1) && standing < FREES_STEADY_READS {
        let Some(now) = read() else { break };
        reads += 1;
        standing = if now.saturating_add(FREES_STEADY) < last { 0 } else { standing + 1 };
        last = now;
    }
    Some((first, last, reads))
}

/// The texture detail the player asked for (`clancy_game` `settings.rs`
/// `Target::TextureDetail`): how many levels below the title's choice every
/// streamed texture is asked for, 0 to 2. The title's own band choice is
/// replaced whole by one that takes this many bands off its answer
/// (`apps/clancy` `hooks.rs` `stream_band`); the title then drops the
/// levels through its own jobs and sets its own views. Textures loaded
/// whole with their resource have no bands and keep every level.
static TEXTURE_DROP: AtomicU64 = AtomicU64::new(0);

/// Whether the title's band choice is the layer's (`stream_band` placed).
static TEXTURE_DROP_PLACED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The player's texture detail: `levels` below the title's choice.
pub fn ask_texture_drop(levels: u32) {
    let levels = levels.min(MOST_TEXTURE_DROP);
    if TEXTURE_DROP.swap(u64::from(levels), Relaxed) != u64::from(levels) {
        tracing::info!("card memory: streamed textures {levels} levels below the title's choice");
    }
}

/// The most levels [`ask_texture_drop`] takes: the bands are four, and the
/// coarsest stays.
const MOST_TEXTURE_DROP: u32 = 2;

/// The levels below the title's choice; read at every band the title
/// chooses.
pub fn texture_drop() -> u32 {
    TEXTURE_DROP.load(Relaxed) as u32
}

/// The levels below the title's choice for a texture the title put in
/// `band` (0 the coarsest, 3 the finest and nearest): the player's texture
/// detail, or the streaming pressure's where that asks for more
/// ([`Pressure`]). Called at every band the title chooses; the pressure is
/// stepped by the frame ([`pressure_tick`]), not here: the title chooses
/// bands only when it looks at a texture again, which may be seldom.
pub fn band_drop(band: u32) -> u32 {
    BAND_CALLS.fetch_add(1, Relaxed);
    texture_drop().max(adaptive_drop(PRESSURE_LEVEL.load(Relaxed) as u32, band))
}

/// Bands chosen since the start, for the pressure's periodic line.
static BAND_CALLS: AtomicU64 = AtomicU64::new(0);

/// The levels the streaming pressure `level` takes off a texture in `band`:
/// the farthest bands first, the nearest last and never by more than one
/// level ([`NEAR_MOST_DROP`]), so what is in front of the camera keeps the
/// most detail at every level.
///
/// | level | bands 0-1 (far) | band 2 | band 3 (near) |
/// |-------|-----------------|--------|---------------|
/// | 0     | 0               | 0      | 0             |
/// | 1     | 1               | 0      | 0             |
/// | 2     | 1               | 1      | 0             |
/// | 3     | 2               | 1      | 1             |
/// | 4     | 2               | 2      | 1             |
pub(crate) fn adaptive_drop(level: u32, band: u32) -> u32 {
    let far = band <= 1;
    let drop = match level {
        0 => 0,
        1 => u32::from(far),
        2 => u32::from(band <= 2),
        3 => 1 + u32::from(far),
        _ => MOST_TEXTURE_DROP,
    };
    if band >= 3 { drop.min(NEAR_MOST_DROP) } else { drop }
}

/// The most levels the streaming pressure takes off the nearest band: two
/// levels down left what is close up low-res for the whole session on 8 GB
/// cards held past their budget, where thinning could not bring the card back
/// under anyway. The player's texture detail ([`ask_texture_drop`]) may still
/// ask for more.
const NEAR_MOST_DROP: u32 = 1;

/// The streaming pressure: how far the streamed textures are thinned below
/// the title's choice, by distance ([`adaptive_drop`]), so the title's
/// streamed pool and the card hold what is near and needed now.
///
/// The title's streaming is sized for a console's memory. On a small card
/// its pool fills, and the title then retries the loads refused at the
/// pool's budget without end: tens of millions of refusals a minute, each
/// under its pager's lock, the CPU spent on them and the refused models
/// (roads, faces) and their lighting left out. Thinning far textures
/// gives that room back to what is near, which the title then streams by its
/// own jobs; its own priorities and prefetch by motion stay its own.
///
/// Stepped once a frame: up one level after [`RAISE_FRAMES`] frames in a row
/// with refusals at the pool's budget or the card's use past its target;
/// down one after a calm of [`LOWER_FRAMES`] frames (no refusals, the pool
/// under [`POOL_FULL_MILLI`] of what it could hold, the card under its target), the calm
/// asked for doubling each time a lowering is undone soon after
/// ([`BOUNCE_MS`]), up to [`MOST_BOUNCES`] doublings. A card with room
/// stays at level 0: nothing changes there.
///
/// **The dwell.** Every change of level makes the title drop textures or ask
/// for them again, with bursts of refusals: a level that moves every second
/// is worse than one held. So a level stays at least [`RAISE_DWELL_MS`] before
/// a raise and [`LOWER_DWELL_MS`] before a lowering, whatever presses (the
/// first raise of the session is made at once).
///
/// **The lever.** Past [`LEVER_LEVEL`] thinning is worth more blur only while
/// it lowers what the streamed textures hold (`Sample::streamed`): streamed
/// textures are 8-12 % of an 8 GB card's use, and a card past its budget for
/// other reasons stayed at the top level for the whole session with no gain.
/// So a raise past [`LEVER_LEVEL`] is made only where the streamed textures
/// fell by [`LEVER_LEAST`] since the last change of level (else the level
/// holds), and past [`CARD_OVER_MOST`] the card's own use holds the level only
/// while they stay that much under, or for [`LEVER_MS`] after the change
/// (the title takes a while to look at its textures again). Once a level
/// comes down for that while the card is past its budget, nothing raises the
/// pressure past [`CARD_OVER_MOST`] again, refusals included, and a level
/// over it steps down a dwell at a time: until the card is back under its
/// budget, and for [`NO_LEVER_MS`] at least. Without that, refusals took a
/// card held past its budget from 2 back to 3 and 4 within a second, again
/// and again, and the frame time spiked at every change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Pressure {
    pub(crate) level: u32,
    /// Frames in a row under pressure, and calm.
    hot: u32,
    calm: u32,
    /// Lowerings undone soon after, which lengthen the calm asked for.
    bounces: u32,
    /// Milliseconds of steps since the start ([`Sample::ms`]).
    clock: u64,
    /// The clock at the last change of level and at the last lowering.
    changed_at: Option<u64>,
    lowered_at: Option<u64>,
    /// The streamed textures' bytes at the last change of level.
    at_change: u64,
    /// A raise past [`LEVER_LEVEL`] held now for want of a fall.
    pub(crate) held: bool,
    /// The level came down because thinning did not lower the streamed
    /// textures while the card was past its budget (at the clock
    /// `no_lever_at`): nothing raises it past [`CARD_OVER_MOST`] until the
    /// card is back under its budget, [`NO_LEVER_MS`] at least.
    pub(crate) no_lever: bool,
    no_lever_at: u64,
}

/// One frame's figures for [`Pressure::step`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct Sample {
    /// Hand-outs refused at the pool's budget or for room since the last step.
    pub(crate) refused: u64,
    /// The pool's use in thousandths of what it could hold: its budget, or
    /// what the elastic one may rise to.
    pub(crate) pool_milli: u64,
    /// The level the card's own use raises the pressure to ([`card_most`]):
    /// 0 while it is under the layer's target.
    pub(crate) card_most: u32,
    /// Bytes of streamed textures on the card: what thinning lowers.
    pub(crate) streamed: u64,
    /// Milliseconds since the last step.
    pub(crate) ms: u64,
}

pub(crate) const MOST_PRESSURE: u32 = 4;
/// The most the card past its target raises the pressure to (far and middle
/// bands thinned, the nearest whole).
const CARD_OVER_MOST: u32 = 2;
/// The level the pressure settles at once thinning was found not to be the lever
/// (`no_lever`): far bands two levels down, the middle and the nearest one. At
/// [`CARD_OVER_MOST`] the refusals of a full pool raised it again and again (every
/// change a wave of drops and reads, frames past 50 ms doubled on a card short of
/// memory); at [`MOST_PRESSURE`] the nearest lost two levels for the session.
const NO_LEVER_MOST: u32 = 3;
/// The level past which a raise needs the last one to have lowered the
/// streamed textures ([`Pressure`], **The lever**).
const LEVER_LEVEL: u32 = 3;
/// What the streamed textures must fall by since the last change of level for
/// thinning to count as the lever.
const LEVER_LEAST: u64 = 64 << 20;
/// Time after a change of level in which the card's use still holds it
/// without a fall: the title thins a texture only when it looks at it again.
const LEVER_MS: u64 = 15_000;
/// The least time a level stands before a raise, and before a lowering
/// ([`Pressure`], **The dwell**).
const RAISE_DWELL_MS: u64 = 10_000;
const LOWER_DWELL_MS: u64 = 30_000;
/// The least time the pressure stays at [`CARD_OVER_MOST`] at most once
/// thinning was found not to be the lever.
const NO_LEVER_MS: u64 = 30_000;

/// The level the card's use alone raises the pressure to: none under the
/// target; [`CARD_OVER_MOST`] past it; every level past the budget itself.
/// Past the budget the system moves the process's memory out to the
/// machine's RAM, and the frames that touch it then stall for seconds (8 GB
/// cards at high texture detail, and ones already a level down). Past
/// [`CARD_OVER_MOST`] only while thinning lowers the streamed textures
/// ([`Pressure`], **The lever**); the level comes back down to
/// [`CARD_OVER_MOST`] once the use is under the budget again.
fn card_most(f: Option<Figures>) -> u32 {
    match f {
        Some(f) if f.used > f.budget => MOST_PRESSURE,
        Some(f) if f.used > f.target() => CARD_OVER_MOST,
        _ => 0,
    }
}
const RAISE_FRAMES: u32 = 8;
const LOWER_FRAMES: u32 = 450;
/// A raise this soon after a lowering undoes it (a bounce).
const BOUNCE_MS: u64 = 30_000;
const MOST_BOUNCES: u32 = 3;
/// The pool is full at this many thousandths of what it could hold.
const POOL_FULL_MILLI: u64 = 950;

impl Default for Pressure {
    fn default() -> Self {
        Self::NEW
    }
}

impl Pressure {
    /// At level 0, with no change behind it.
    const NEW: Pressure = Pressure {
        level: 0,
        hot: 0,
        calm: 0,
        bounces: 0,
        clock: 0,
        changed_at: None,
        lowered_at: None,
        at_change: 0,
        held: false,
        no_lever: false,
        no_lever_at: 0,
    };

    /// Steps by one frame's figures; the new level if it changed.
    pub(crate) fn step(&mut self, s: Sample) -> Option<u32> {
        self.clock = self.clock.saturating_add(s.ms);
        let since = |at: Option<u64>, clock: u64| at.map_or(u64::MAX, |at| clock.saturating_sub(at));
        let since_change = since(self.changed_at, self.clock);
        // Thinning lowered the streamed textures since the last change.
        let fell = s.streamed.saturating_add(LEVER_LEAST) <= self.at_change;
        if self.no_lever && s.card_most < MOST_PRESSURE && self.clock - self.no_lever_at >= NO_LEVER_MS {
            self.no_lever = false;
        }
        let top = if self.no_lever { NO_LEVER_MOST } else { MOST_PRESSURE };
        if self.level > top {
            // Thinning was not the lever: down to the cap, a dwell at a time,
            // whatever presses.
            self.hot = 0;
            self.calm = 0;
            return (since_change >= LOWER_DWELL_MS).then(|| self.lower(s.streamed));
        }
        // The card past its target raises only to CARD_OVER_MOST and holds
        // there: much of its use is no streamed texture's (the runtime's,
        // the title's targets and geometry), and thinning the near ones for
        // it would leave them blurred for good. Past its budget it raises
        // further, and holds a level past CARD_OVER_MOST, only while thinning
        // is the lever (the struct's comment). Refusals raise to the top, a
        // raise past LEVER_LEVEL held without a fall.
        let lever_now = self.level < LEVER_LEVEL || fell || since_change < LEVER_MS;
        let lever = !self.no_lever && lever_now;
        let card_most = if lever { s.card_most } else { s.card_most.min(CARD_OVER_MOST) };
        let card_pressed = self.level < card_most;
        let pressed = s.refused > 0 || card_pressed;
        if pressed {
            self.calm = 0;
            self.hot = self.hot.saturating_add(1);
            if self.hot >= RAISE_FRAMES && self.level < top {
                if since_change < RAISE_DWELL_MS {
                    // Pressed past the dwell: raised as soon as it is over.
                    return None;
                }
                self.hot = 0;
                if self.level >= LEVER_LEVEL && !fell {
                    // The last raise did not lower the streamed textures: hold.
                    self.held = true;
                    return None;
                }
                if since(self.lowered_at, self.clock) <= BOUNCE_MS {
                    self.bounces = (self.bounces + 1).min(MOST_BOUNCES);
                }
                self.level += 1;
                self.changed(s.streamed);
                return Some(self.level);
            }
            return None;
        }
        self.hot = 0;
        // Full but taking what it asks: hold, past LEVER_LEVEL only while
        // thinning is the lever.
        if (s.pool_milli >= POOL_FULL_MILLI && lever_now)
            || (card_most > 0 && self.level <= card_most)
            || (self.no_lever && self.level == NO_LEVER_MOST)
        {
            self.calm = 0;
            return None;
        }
        self.calm = self.calm.saturating_add(1);
        if self.level > 0 && self.calm >= LOWER_FRAMES << self.bounces && since_change >= LOWER_DWELL_MS {
            // Down while the card is past its budget: thinning was not the lever.
            if s.card_most > CARD_OVER_MOST && !lever && !self.no_lever {
                self.no_lever = true;
                self.no_lever_at = self.clock;
            }
            let level = self.lower(s.streamed);
            if level == 0 {
                self.bounces = self.bounces.saturating_sub(1);
            }
            return Some(level);
        }
        None
    }

    /// One level down with `streamed` bytes of streamed textures on the card.
    fn lower(&mut self, streamed: u64) -> u32 {
        self.calm = 0;
        self.level -= 1;
        self.lowered_at = Some(self.clock);
        self.changed(streamed);
        self.level
    }

    /// The level changed with `streamed` bytes of streamed textures on the card.
    fn changed(&mut self, streamed: u64) {
        self.at_change = streamed;
        self.changed_at = Some(self.clock);
        self.held = false;
    }
}

/// [`Pressure::level`], read at every band.
static PRESSURE_LEVEL: AtomicU64 = AtomicU64::new(0);
/// The frame the pressure was last stepped in.
static PRESSURE_FRAME: AtomicU64 = AtomicU64::new(u64::MAX);
/// The pressure, the refusal counts (all, for the budget) at its last step,
/// whether the pool's budget is still rising ([`Rise`]), and when it was stepped.
#[allow(clippy::type_complexity)]
static PRESSURE: Mutex<(Pressure, [u64; 2], Rise, Option<Instant>)> =
    Mutex::new((Pressure::NEW, [0; 2], Rise::NEW, None));

/// Frames the pool's budget may stand still before a refusal at it counts as a
/// shortage again although the elastic budget could still rise ([`Rise`]).
const RISE_FRAMES: u32 = 30;

/// Whether the title's pool budget has actually risen of late. A refusal at the
/// budget is no shortage while the elastic budget rises for it (`crate::pager`
/// "The elastic budget"); one whose budget could rise by the card's figures but
/// does not (taken back, held by a pause, at a bound the figures do not show) is
/// one: an 8 GB card sat at its 3000 MB budget with millions of refusals a minute
/// and no pressure at all while the card had room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rise {
    /// The budget at the last step, and frames since it last rose.
    last: u64,
    still: u32,
}

impl Rise {
    pub(crate) const NEW: Rise = Rise { last: 0, still: 0 };

    /// Steps by the pool's `budget` this frame: whether it rose within the last
    /// [`RISE_FRAMES`] frames.
    pub(crate) fn step(&mut self, budget: u64) -> bool {
        self.still = if budget > self.last { 0 } else { self.still.saturating_add(1) };
        self.last = budget;
        self.still < RISE_FRAMES
    }
}

/// The refusals of a frame that count as a shortage: all of them (`refused`),
/// less those at the budget (`for_budget`) while the elastic budget may rise for
/// them (`grows`) and has actually been rising (`rising`, [`Rise`]).
pub(crate) fn shortage(refused: u64, for_budget: u64, grows: bool, rising: bool) -> u64 {
    if grows && rising { refused.saturating_sub(for_budget) } else { refused }
}

/// Cards under this are small cards ([`small_card`]).
const SMALL_CARD: u64 = 10 << 30;

/// Whether the card is a small one (under [`SMALL_CARD`] of its own memory, or a `--card-budget`
/// under that, as the streamed memory's automatic budget takes it); `None` before the host is
/// made, or where its memory is not known.
pub(crate) fn small_card() -> Option<bool> {
    let mut memory = crate::host::host_if_initialized()?.adapter_memory();
    let named = asked();
    if named != 0 && (memory == 0 || named < memory) {
        memory = named;
    }
    (memory != 0).then_some(memory < SMALL_CARD)
}

/// A switch `name` that is on by default on a small card ([`small_card`]) and off on a larger
/// one; `0` or `1` says it for every card. Settled once the card is known (`false` before).
pub(crate) fn small_card_switch(name: &'static str, cell: &std::sync::OnceLock<bool>) -> bool {
    if let Some(&on) = cell.get() {
        return on;
    }
    let asked = std::env::var(name).ok().map(|v| v.trim().to_owned());
    let on = match asked.as_deref() {
        Some("0") => false,
        Some("1") => true,
        _ => match small_card() {
            Some(small) => small,
            None => return false,
        },
    };
    *cell.get_or_init(|| {
        tracing::info!(on, small_card = small_card(), "{name}");
        on
    })
}

/// Whether the streaming pressure may thin far textures past the card's target: on by default on
/// a small card, where it holds the card's use down at the price of less detail in far textures
/// (the user's choice for 8 GB cards), off on a larger one ([`small_card_switch`],
/// `CLANCY_STREAM_PRESSURE`). Off, the level stays 0 (the title's own detail); the elastic
/// budget and the summary line go on.
fn pressure_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    small_card_switch("CLANCY_STREAM_PRESSURE", &ON)
}

/// Steps the pressure once for the title's frame `frame`; called as the
/// frame begins (`crate::frame`). A second call for the same frame does
/// nothing.
pub(crate) fn pressure_tick(frame: u64) {
    let last = PRESSURE_FRAME.load(Relaxed);
    if last == frame || PRESSURE_FRAME.compare_exchange(last, frame, Relaxed, Relaxed).is_err() {
        return;
    }
    let Some((refused_total, used, budget)) = crate::pager::pressure_sample() else { return };
    let Ok(mut g) = PRESSURE.try_lock() else { return };
    let (p, seen, rise, stepped_at) = &mut *g;
    let now = Instant::now();
    let ms = stepped_at.map_or(0, |at| now.saturating_duration_since(at).as_millis() as u64);
    *stepped_at = Some(now);
    let refused = refused_total[0].saturating_sub(seen[0]);
    let for_budget = refused_total[1].saturating_sub(seen[1]);
    *seen = refused_total;
    let f = figures();
    let card_most = card_most(f);
    // The elastic budget follows the pool's use down, so against the budget
    // alone the pool reads as full for good and the level never comes back
    // down; and a refusal the budget rises for is no shortage, as long as the
    // budget does rise.
    let (grows, roof) = f
        .and_then(|f| crate::pager::elastic_room(used, budget, f.used, texture_heap_room(), f.target()))
        .unwrap_or((false, budget));
    let short = shortage(refused, for_budget, grows, rise.step(budget));
    let pool_milli = if roof == 0 { 0 } else { (u128::from(used) * 1000 / u128::from(roof)) as u64 };
    if frame.is_multiple_of(SUMMARY_FRAMES) {
        summary(p.level, used, budget, refused);
    }
    let streamed = crate::texheap::bytes().map_or(0, |[_, taken]| taken);
    let (held, no_lever) = (p.held, p.no_lever);
    let stepped = pressure_on().then(|| p.step(Sample { refused: short, pool_milli, card_most, streamed, ms })).flatten();
    if let Some(level) = stepped {
        PRESSURE_LEVEL.store(u64::from(level), Relaxed);
        tracing::info!(
            level,
            pool_mb = used >> 20,
            budget_mb = budget >> 20,
            refused,
            card_most,
            streamed_mb = streamed >> 20,
            "streaming pressure: streamed textures thinned to level {level} of {MOST_PRESSURE} (0: as the title \
             chooses): {}",
            thinned(level)
        );
    }
    if p.held && !held {
        tracing::info!(
            level = p.level,
            streamed_mb = streamed >> 20,
            at_last_change_mb = p.at_change >> 20,
            "streaming pressure: held at level {}: the streamed textures did not fall by {} MB since the last \
             level, so thinning more would blur them for nothing",
            p.level,
            LEVER_LEAST >> 20
        );
    }
    if p.no_lever && !no_lever {
        tracing::info!(
            level = p.level,
            streamed_mb = streamed >> 20,
            card_mb = f.map_or(0, |f| f.used >> 20),
            "streaming pressure: the card is past its budget but thinning did not lower the streamed textures; \
             the level comes back down to {NO_LEVER_MOST}, a step every {} s, and nothing (refusals neither) raises it \
             past that until the card is back under its budget, {} s at least",
            LOWER_DWELL_MS / 1000,
            NO_LEVER_MS / 1000
        );
    }
    drop(g);
    // The pool's budget follows a new scene's demand while the card has room
    // (`crate::pager` "The elastic budget"), outside the pressure's lock.
    if let Some(f) = figures() {
        crate::pager::elastic_tick(f.used, texture_heap_room(), f.target());
    }
}

/// What the pressure `level` takes off each band, in words, for its line.
fn thinned(level: u32) -> String {
    let (far, middle, near) = (adaptive_drop(level, 0), adaptive_drop(level, 2), adaptive_drop(level, 3));
    format!("far textures {far} levels down, middle {middle}, nearest {near}")
}

/// Free space in the texture heaps the pool's next textures are placed in,
/// less one heap (the allocator keeps one empty): room under the card's
/// target for the elastic budget (`crate::pager`).
fn texture_heap_room() -> u64 {
    crate::texheap::bytes().map_or(0, |[heaps, taken]| {
        heaps.saturating_sub(taken).saturating_sub(crate::texheap::block())
    })
}

/// Frames between two [`summary`] lines (about half a minute at 30).
const SUMMARY_FRAMES: u64 = 900;

/// The card's memory in one line, in every build: the use against the
/// budget and target, the streamed textures' heaps and what they hold, the
/// compaction (`crate::mips` `compact`), the pool and the pressure. The
/// figures a run on a small card is judged by.
fn summary(level: u32, pool: u64, pool_budget: u64, refused: u64) {
    let mb = |b: u64| b >> 20;
    let Some(f) = figures() else { return };
    let (heaps, taken) = crate::texheap::blocks()
        .zip(crate::texheap::bytes())
        .map_or((0, 0), |([_, pooled, all], [_, taken])| (pooled, taken.saturating_sub(all.saturating_sub(pooled))));
    let [moved, moved_bytes, dropped, no_room] = crate::mips::compacted();
    let a = crate::hostmem::now();
    let pools = a
        .largest(crate::hostmem::Place::Card)
        .iter()
        .map(|(pool, bytes)| format!("{pool:?} {}", mb(*bytes)))
        .collect::<Vec<_>>()
        .join(", ");
    let free = mb(a.free[crate::hostmem::Place::Card as usize]);
    tracing::info!(
        pools = %pools,
        free_in_layer_heaps_mb = free,
        card_mb = mb(f.used),
        budget_mb = mb(f.budget),
        target_mb = mb(f.target()),
        heaps_mb = mb(heaps),
        taken_mb = mb(taken),
        kept_mb = mb(crate::mips::kept_bytes()),
        moved,
        moved_mb = mb(moved_bytes),
        dropped,
        no_room,
        pool_mb = mb(pool),
        pool_budget_mb = mb(pool_budget),
        refused,
        level,
        // (Each host pipeline's code lies in the card's memory in no pool:
        // what the driver holds grows with them.)
        pipelines = { let [made, loaded, ..] = crate::pipeline::host_counts(); made + loaded },
        "card memory summary"
    );
}

// ---------------------------------------------------------------------------
// The minute's streaming figures, at INFO in every build: the session watch's
// minute line (`crate::sessionwatch`) ends with them, so a player's log shows
// whether textures wait for the pool's budget, for the pressure or for storage.

/// DirectStorage requests done since the start, of them failed, and their
/// nanoseconds from Submit to done in all ([`storage_request_done`]).
static STORAGE: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
/// The title's texture upgrades a frame as its settings block holds it, and
/// whether it is the player's choice (bit 32); [`UPGRADES_UNREAD`] before the
/// first apply.
static UPGRADES: AtomicU64 = AtomicU64::new(UPGRADES_UNREAD);
const UPGRADES_UNREAD: u64 = u64::MAX;
/// The totals at the last minute's line: refusals, storage done, failed, ns.
static MINUTE_SEEN: Mutex<[u64; 4]> = Mutex::new([0; 4]);

/// A DirectStorage request ended, `ok` or not, `latency` after its Submit
/// (`clancy_hle` dstorage, on its worker).
pub fn storage_request_done(latency: Duration, ok: bool) {
    STORAGE[0].fetch_add(1, Relaxed);
    if !ok {
        STORAGE[1].fetch_add(1, Relaxed);
    }
    STORAGE[2].fetch_add(u64::try_from(latency.as_nanos()).unwrap_or(u64::MAX), Relaxed);
}

/// The title's texture upgrades a frame as its settings apply puts it in the
/// block (`clancy_hle` settings): `value`, the player's choice where `asked`,
/// else the title's own.
pub fn texture_upgrades_setting(value: u32, asked: bool) {
    UPGRADES.store(u64::from(value) | (u64::from(asked) << 32), Relaxed);
}

/// One minute of streaming, for its line ([`StreamMinute::text`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct StreamMinute {
    pub(crate) pool: Option<crate::pager::PoolMinute>,
    /// Hand-outs refused in the minute.
    pub(crate) refused: u64,
    /// The pressure's level; `None` where it is off.
    pub(crate) level: Option<u32>,
    /// DirectStorage requests done in the minute, failed of them, and their mean
    /// time from Submit to done in ms.
    pub(crate) storage: [u64; 2],
    pub(crate) storage_ms: f64,
    /// The texture upgrades a frame, and whether the player chose it.
    pub(crate) upgrades: Option<(u32, bool)>,
}

impl StreamMinute {
    pub(crate) fn text(&self) -> String {
        let mb = |b: u64| b >> 20;
        let pool = self.pool.map_or_else(
            || "pool not open".to_owned(),
            |p| {
                let elastic = if p.base != 0 && p.most > p.base {
                    format!(", elastic {}-{}", mb(p.base), mb(p.most))
                } else {
                    String::new()
                };
                format!("pool {} of {} MB ({}{elastic})", mb(p.used), mb(p.budget), p.from)
            },
        );
        let level = self.level.map_or_else(|| "off".to_owned(), |l| format!("{l} of {MOST_PRESSURE}"));
        let failed = if self.storage[1] > 0 { format!(" ({} failed)", self.storage[1]) } else { String::new() };
        let upgrades = match self.upgrades {
            None => "not read".to_owned(),
            Some((v, true)) => format!("{v} (asked)"),
            Some((v, false)) => format!("{v} (the title's)"),
        };
        format!(
            "streaming: {pool}, {} refused this minute, pressure level {level}, DirectStorage {} requests done{failed} \
             at {:.1} ms mean from submit, texture upgrades a frame {upgrades}",
            self.refused, self.storage[0], self.storage_ms
        )
    }
}

/// The minute since the last call, for the session watch's minute line.
pub(crate) fn stream_minute() -> String {
    let pool = crate::pager::pool_minute();
    let now = [
        pool.map_or(0, |p| p.refused),
        STORAGE[0].load(Relaxed),
        STORAGE[1].load(Relaxed),
        STORAGE[2].load(Relaxed),
    ];
    let mut seen = MINUTE_SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let d: Vec<u64> = now.iter().zip(seen.iter()).map(|(n, s)| n.saturating_sub(*s)).collect();
    *seen = now;
    drop(seen);
    let upgrades = UPGRADES.load(Relaxed);
    StreamMinute {
        pool,
        refused: d[0],
        level: pressure_on().then(pressure_level),
        storage: [d[1], d[2]],
        storage_ms: if d[1] == 0 { 0.0 } else { d[3] as f64 / d[1] as f64 / 1e6 },
        upgrades: (upgrades != UPGRADES_UNREAD).then_some((upgrades as u32, upgrades >> 32 != 0)),
    }
    .text()
}

/// The streaming pressure's level now, for the menu and the panel.
pub fn pressure_level() -> u32 {
    PRESSURE_LEVEL.load(Relaxed) as u32
}

/// The title's band choice is the layer's: [`ask_texture_drop`] reaches it.
pub fn texture_drop_placed() {
    TEXTURE_DROP_PLACED.store(true, Relaxed);
}

/// The texture detail's line for the menu: empty when it takes effect.
pub fn texture_drop_status() -> String {
    if TEXTURE_DROP_PLACED.load(Relaxed) {
        String::new()
    } else {
        clancy_core::i18n::text("status.texture_drop_inactive").to_owned()
    }
}

/// Whether the streamed textures' heaps may grow by `bytes`: the use, with
/// what those heaps grew by since the frame's look, stays at or under the
/// target. With no figures, they may.
pub(crate) fn may_grow(bytes: u64) -> bool {
    let (Some(f), at_look) = look() else { return true };
    let grown = crate::texheap::bytes().map_or(0, |[heaps, _]| heaps.saturating_sub(at_look));
    f.used + grown + bytes <= f.target()
}

/// Whether a copy of title memory of `bytes` may be made in the card's
/// memory instead of the PC's (`crate::shadow`): with it the use stays
/// under four fifths of the budget. Copies are made as the world loads,
/// before its textures and targets are on the card: the fifth is theirs.
/// With no figures, it may. What was allowed since the frame's look is
/// counted with the use: a load makes many copies between two looks.
pub(crate) fn may_place(bytes: u64) -> bool {
    let Some(f) = figures() else { return true };
    reserve_placement(&PLACED_SINCE, f.used, f.budget / 10 * 8, bytes)
}

fn reserve_placement(placed: &AtomicU64, used: u64, limit: u64, bytes: u64) -> bool {
    placed.fetch_update(Relaxed, Relaxed, |current| {
        let next = current.checked_add(bytes)?;
        (next <= limit.checked_sub(used)?).then_some(next)
    }).is_ok()
}

/// Whether the host copies of the title's alias pool share memory as the
/// title's resources share pages (`crate::poolheap`), as on the console:
/// on every card. Sharing saves memory and nothing else (the same
/// resources, the same barriers between those the title has share): with a
/// host copy each a 16 GB card held 11.9 GB in the world at native and
/// went past its budget when the title made its targets again; shared,
/// 9.9 GB at the same place (b2t1, share1). `CLANCY_ALIAS_SHARE=0` gives
/// each its own memory.
///
/// Off by default on every card (the user, 08/12): shared members left the water's edge dotted
/// on some cards even where the title shares all of their pages (an RX 9070 XT: gone only with
/// no sharing, and smoother, the player said; an RTX 3060 12 GB and an RTX 5060 8 GB had the
/// dots too). Against the sharing cards of 10 GB or more had (`CLANCY_ALIAS_SHARE_MIN=1`) it
/// costs nothing: the members' own memory came to the pool's 2.2 GB (4453 MB of textures and
/// copies against 4473 with the pool, same total card memory, frame times the same within
/// noise; sh-off/sh-on, RX 7800 XT, 1440p). Against 8 GB cards' (`0`: any page shared) about
/// 1.1 GB more at 1440p native, less with an upscaler; they went past their budget even shared
/// (1.5.1): `CLANCY_ALIAS_SHARE=1` turns sharing back on.
pub(crate) fn share_pool() -> bool {
    sharing() != Sharing::Apart
}

/// How the alias pool's members get card memory (`CLANCY_ALIAS_SHARE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sharing {
    /// `0`: each its own memory.
    Apart,
    /// `1`: shared as the title shares pages (`crate::poolheap`).
    Shared,
    /// Unset: each its own where that fits ([`apart_fits`]), shared where it does not, chosen
    /// at each layout (the title's targets made, and made again).
    Auto,
}

pub(crate) fn sharing() -> Sharing {
    static WAY: std::sync::LazyLock<Sharing> =
        std::sync::LazyLock::new(|| sharing_asked(std::env::var("CLANCY_ALIAS_SHARE").ok().as_deref()));
    *WAY
}

fn sharing_asked(var: Option<&str>) -> Sharing {
    match var.map(str::trim) {
        None => Sharing::Auto,
        Some("0") => Sharing::Apart,
        Some(_) => Sharing::Shared,
    }
}

/// The room [`apart_fits`] leaves past the members, the use and the stream: what the world
/// loads after the targets (its geometry, ray tracing structures, copies of title memory).
pub(crate) const APART_SLACK: u64 = 3 << 29;

/// Whether `bytes` more of card memory (the members' own, unshared) fit: the use now, them,
/// what the title may still stream ([`crate::pager::stream_left`]) and [`APART_SLACK`] under
/// the layer's target. No figures: they do not (shared, the safe side).
pub(crate) fn apart_fits(bytes: u64) -> bool {
    figures().is_some_and(|f| fits_apart(f, bytes, crate::pager::stream_left().unwrap_or(0)))
}

/// Cards whose budget is under this get [`APART_SLACK_SMALL`] in place of [`APART_SLACK`].
const APART_SMALL_UNDER: u64 = 9 << 30;

/// The room left on a card under [`APART_SMALL_UNDER`]. The choice is made at the start, before
/// the world: on an 8 GB card (RX 6600, 7147 MB target) the members' own 1571 MB fitted by 15 MB
/// with [`APART_SLACK`], then the world's geometry, textures, copies and ray tracing structures
/// (2.9 GB on such a card) took it past its budget for the whole session, at 13 fps where it
/// had 22; shared, the members take 593 MB.
const APART_SLACK_SMALL: u64 = 3 << 30;

/// The room [`fits_apart`] leaves on a card of these figures.
pub(crate) fn apart_slack(f: Figures) -> u64 {
    if f.budget < APART_SMALL_UNDER { APART_SLACK_SMALL } else { APART_SLACK }
}

fn fits_apart(f: Figures, bytes: u64, stream_left: u64) -> bool {
    f.used.saturating_add(bytes).saturating_add(stream_left).saturating_add(apart_slack(f)) <= f.target()
}

#[test]
fn the_wait_for_frees_ends_when_the_use_stands_or_at_its_most() {
    const MB: u64 = 1 << 20;
    let run = |seq: &[u64], most: usize| {
        let mut it = seq.iter().map(|&mb| mb * MB);
        settle_reads(|| it.next(), most).map(|(a, b, n)| (a / MB, b / MB, n))
    };
    // The old targets freed over three readings, then the use stands three in a row.
    assert_eq!(run(&[12555, 11800, 10400, 9400, 9405, 9398, 9401, 9000], 75), Some((12555, 9401, 7)));
    // Standing from the start: four readings.
    assert_eq!(run(&[9000, 9000, 9000, 9000, 1], 75), Some((9000, 9000, 4)));
    // Still falling at the most.
    assert_eq!(run(&[9000, 8000, 7000, 6000, 5000], 3), Some((9000, 7000, 3)));
    // The readings end: what was read.
    assert_eq!(run(&[9000, 8000], 75), Some((9000, 8000, 2)));
    // No figures.
    assert_eq!(run(&[], 75), None);
}

#[test]
fn sharing_is_chosen_unless_asked_for() {
    assert_eq!(sharing_asked(None), Sharing::Auto);
    assert_eq!(sharing_asked(Some("0")), Sharing::Apart);
    assert_eq!(sharing_asked(Some(" 1 ")), Sharing::Shared);
}

#[test]
fn members_go_apart_only_where_the_stream_and_the_slack_still_fit() {
    const GB: u64 = 1 << 30;
    // A 16 GB card early on: 2 GB used, 2.2 GB of members, 6 GB to stream.
    let big = Figures { budget: 15 * GB, system: 15 * GB, used: 2 * GB };
    assert!(fits_apart(big, 2 * GB + GB / 5, 6 * GB));
    // An 8 GB card at 1440p: 1 GB used, 2.2 GB of members, 2.4 GB to stream.
    let small = Figures { budget: 7 * GB + GB / 5, system: 7 * GB + GB / 5, used: GB };
    assert!(!fits_apart(small, 2 * GB + GB / 5, 2 * GB + 2 * GB / 5));
    // The same card with an upscaler, 0.6 GB of members: shared too, for the world's 3 GB.
    assert!(!fits_apart(small, 3 * GB / 5, 2 * GB + 2 * GB / 5));
    // The 8 GB card at the start: 1428 MB used, 1571 MB of members, 2597 MB to stream.
    const MB: u64 = 1 << 20;
    let start = Figures { budget: 7378 * MB, system: 7378 * MB, used: 1428 * MB };
    assert!(!fits_apart(start, 1571 * MB, 2597 * MB));
    // A 12 GB card keeps the slack it had: 1.4 GB used, 2 GB of members, 4.5 GB to stream.
    let mid = Figures { budget: 11475 * MB, system: 11475 * MB, used: 1400 * MB };
    assert_eq!(apart_slack(mid), APART_SLACK);
    assert!(fits_apart(mid, 2 * GB, 4608 * MB));
}

/// Whether the small host copies are packed into heaps they share
/// (`crate::copyheaps`): on every AMD card, and on any card whose budget is under
/// [`SHARE_UNDER`] ([`packs_on`]). A committed buffer of 64 KiB takes 256 KiB on
/// AMD's driver (about 430 MB more on an RX 6600 XT, upstream's measure), whatever
/// the card's size: on AMD by the user's choice (08/12), against this tree's rule of
/// no vendor-only paths; on another driver four copies in a heap of 256 KiB take what
/// four committed would. `CLANCY_PACK_COPIES=1` or `0` says it for the run, whatever the card.
pub(crate) fn pack_copies() -> bool {
    static ASKED: std::sync::LazyLock<Option<bool>> =
        std::sync::LazyLock::new(|| match std::env::var("CLANCY_PACK_COPIES").as_deref() {
            Ok("1") => Some(true),
            Ok("0") => Some(false),
            _ => None,
        });
    // By the first figures there are, and then for the run, as
    // [`share_pool`].
    static BY_CARD: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    ASKED.unwrap_or_else(|| match BY_CARD.get() {
        Some(&pack) => pack,
        None => figures().is_some_and(|f| {
            *BY_CARD.get_or_init(|| packs_on(crate::host::host().is_some_and(|h| h.is_amd()), f.budget))
        }),
    })
}

/// [`pack_copies`]' rule by the card: an AMD card's, or a budget under [`SHARE_UNDER`].
fn packs_on(amd: bool, budget: u64) -> bool {
    amd || budget < SHARE_UNDER
}

#[test]
fn copies_are_packed_on_amd_cards_and_on_any_card_under_ten_gb() {
    assert!(packs_on(true, 15 << 30));
    assert!(packs_on(true, 7_365 << 20));
    assert!(packs_on(false, 7_365 << 20));
    assert!(!packs_on(false, 15 << 30));
}

/// The budget under which the alias pool's host copies share memory
/// ([`share_pool`]): as a Series S, with a host copy each, the layer held
/// 9.4 to 9.7 GB on the card. (The system's budget is under the card's
/// size: a card of 10 GB has about 9.)
const SHARE_UNDER: u64 = 10 << 30;

/// The bytes [`may_place`] allowed since the last look at the system.
static PLACED_SINCE: AtomicU64 = AtomicU64::new(0);

// What was given up and what went past the target, since the last line.
const LOOKS: usize = 0;
const LOOKS_OVER: usize = 1;
/// Kept textures dropped for the target, and their bytes.
pub(crate) const KEPT_DROPPED: usize = 2;
pub(crate) const KEPT_DROPPED_BYTES: usize = 3;
/// Textures placed in a heap made past the target (no room in the heaps
/// there were), and textures larger than a heap, given one of their own.
pub(crate) const PAST_TARGET: usize = 4;
pub(crate) const OWN_HEAP: usize = 5;
/// Streamed textures placed; those of them placed on 4 KiB, and the bytes
/// that took less than the default alignment would have
/// (`crate::texheap`).
pub(crate) const PLACED: usize = 6;
pub(crate) const PLACED_SMALL: usize = 7;
pub(crate) const PLACED_SMALL_SAVED: usize = 8;
const COUNTS: usize = 9;

static COUNT: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];

/// Counts `n` of `what` (one of the constants above).
pub(crate) fn add(what: usize, n: u64) {
    COUNT[what].fetch_add(n, Relaxed);
}

/// The budget's part of the account's line (`crate::hostmem` `line`), with
/// `kept` bytes of kept textures and the account `a`; the counts are since
/// the last call.
pub(crate) fn line(a: &crate::hostmem::Account, kept: u64) -> String {
    let c: [u64; COUNTS] = std::array::from_fn(|i| COUNT[i].swap(0, Relaxed));
    let mb = |b: u64| b >> 20;
    let Some(f) = figures() else {
        return "; the card's budget: the system reports no figures, so nothing is bounded".to_owned();
    };
    let mut by = [0u64; CLASSES.len()];
    for (pool, bytes) in a.largest(crate::hostmem::Place::Card) {
        by[class(pool) as usize] += bytes;
    }
    // The kept textures are the streamed pool's cache; the heaps' free
    // space is nobody's.
    let kept = kept.min(by[Class::TitleDemand as usize]);
    by[Class::TitleDemand as usize] -= kept;
    by[Class::Cache as usize] += kept + a.free[crate::hostmem::Place::Card as usize];
    let named: u64 = by.iter().sum();
    by[Class::Required as usize] += f.used.saturating_sub(named);
    let classes = CLASSES.iter().map(|&(class, name)| format!("{name} {}", mb(by[class as usize]))).collect::<Vec<_>>().join(", ");
    let heaps = crate::texheap::blocks().map_or(String::new(), |[blocks, pooled, all]| {
        let taken = crate::texheap::bytes().map_or(0, |[_, taken]| taken.saturating_sub(all.saturating_sub(pooled)));
        let [moved, moved_bytes, kept, refused] = crate::mips::compacted();
        format!(
            "; the streamed textures' heaps: {blocks} of {} MB, {} MB of them taken, {} MB in heaps of one texture; \
             compacted since the start: {moved} textures moved ({} MB), {kept} kept ones dropped from sparse heaps, \
             {refused} moves with no room",
            mb(crate::texheap::block()),
            mb(taken),
            mb(all.saturating_sub(pooled)),
            mb(moved_bytes)
        )
    });
    format!(
        "; the card's budget: target {} of a budget of {}{}, the use {} it by {}; by class: {classes} (what no pool names \
         is with the required){heaps}; since the last line: {} of {} looks over the target, {} kept textures dropped for \
         it ({} MB), {} textures placed in a heap made past it, {} given a heap of their own; of {} streamed textures \
         placed {} on 4 KiB, {} MB less than at 64 KiB",
        mb(f.target()),
        mb(f.budget),
        if f.budget < f.system { " (--card-budget)" } else { "" },
        if f.used > f.target() { "over" } else { "under" },
        mb(f.used.abs_diff(f.target())),
        c[LOOKS_OVER],
        c[LOOKS],
        c[KEPT_DROPPED],
        mb(c[KEPT_DROPPED_BYTES]),
        c[PAST_TARGET],
        c[OWN_HEAP],
        c[PLACED],
        c[PLACED_SMALL],
        mb(c[PLACED_SMALL_SAVED]),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn a_look_is_read_with_its_own_room() {
        let word = AtomicU64::new(NO_FIGURES as u64);
        assert_eq!(read_room(&word), (0, None));
        publish_room(&word, Some(300 << 20));
        assert_eq!(read_room(&word), (1, Some(300 << 20)));
        // Rounded down to the pager's 64 KiB, never up past what was seen.
        publish_room(&word, Some((1 << 20) + 1));
        assert_eq!(read_room(&word), (2, Some(1 << 20)));
        publish_room(&word, None);
        assert_eq!(read_room(&word), (3, None));
        // More room than the word holds: the most it holds, still a room.
        publish_room(&word, Some(u64::MAX));
        assert_eq!(read_room(&word), (4, Some(u64::from(NO_FIGURES - 1) * ROOM_UNIT)));
        // The count wraps at 32 bits.
        word.store((0xFFFF_FFFF << 32) | u64::from(NO_FIGURES), Relaxed);
        publish_room(&word, Some(ROOM_UNIT));
        assert_eq!(read_room(&word), (0, Some(ROOM_UNIT)));
    }

    /// The room of the look with `count`, for the race test: a function of
    /// the count, so a read that pairs one look's count with another's room
    /// shows.
    fn room_of(count: u64) -> u64 {
        (count % 4093 + 1) * ROOM_UNIT
    }

    /// Review on #2203: a reader must never take one look's count with
    /// another look's room. A writer publishes looks whose room is a
    /// function of their count while readers on other threads check every
    /// read against it; one word leaves no state between a look's room and
    /// its count for a reader to fall into.
    #[test]
    fn a_reader_never_pairs_one_looks_count_with_anothers_room() {
        static WORD: AtomicU64 = AtomicU64::new(NO_FIGURES as u64);
        static DONE: AtomicBool = AtomicBool::new(false);
        let readers: Vec<_> = (0..3)
            .map(|_| {
                std::thread::spawn(|| {
                    let (mut reads, mut last) = (0u64, 0u64);
                    while !DONE.load(Relaxed) {
                        let (count, room) = read_room(&WORD);
                        if count == 0 {
                            assert_eq!(room, None, "before the first look");
                        } else {
                            assert_eq!(room, Some(room_of(count)), "look {count} read with another look's room");
                        }
                        assert!(count >= last, "a look read before one already read");
                        last = count;
                        reads += 1;
                    }
                    reads
                })
            })
            .collect();
        for count in 1..=200_000 {
            publish_room(&WORD, Some(room_of(count)));
        }
        DONE.store(true, Relaxed);
        let reads: u64 = readers.into_iter().map(|r| r.join().expect("a reader held")).sum();
        assert!(reads > 0);
        assert_eq!(read_room(&WORD), (200_000, Some(room_of(200_000))));
    }
}

#[cfg(test)]
mod placement_budget_tests {
    use super::*;

    #[test]
    fn only_one_racing_request_can_take_the_last_bytes() {
        let placed = AtomicU64::new(0);
        let barrier = std::sync::Barrier::new(8);
        let winners = std::thread::scope(|s| {
            let workers: Vec<_> = (0..8).map(|_| s.spawn(|| {
                barrier.wait();
                reserve_placement(&placed, 16, 24, 8)
            })).collect();
            workers.into_iter().map(|w| usize::from(w.join().unwrap())).sum::<usize>()
        });
        assert_eq!(winners, 1);
        assert_eq!(placed.load(Relaxed), 8);
        assert!(!reserve_placement(&placed, 25, 24, 0));
        assert!(!reserve_placement(&placed, 0, u64::MAX, u64::MAX));
        assert_eq!(placed.load(Relaxed), 8);
    }

    const MB: u64 = 1 << 20;
    /// A frame at 30 frames a second.
    const FRAME_MS: u64 = 33;
    const PRESSED: Sample = Sample { refused: 1000, pool_milli: 1000, card_most: 0, streamed: 1000 * MB, ms: FRAME_MS };
    const CALM: Sample = Sample { refused: 0, pool_milli: 700, card_most: 0, streamed: 1000 * MB, ms: FRAME_MS };
    const PAST_BUDGET: Sample = Sample { refused: 0, pool_milli: 500, card_most: MOST_PRESSURE, ..CALM };

    /// `s` with `mb` MB of streamed textures on the card.
    fn with(s: Sample, mb: u64) -> Sample {
        Sample { streamed: mb * MB, ..s }
    }

    /// Frames of `n` seconds.
    fn secs(n: u64) -> u32 {
        (n * 1000).div_ceil(FRAME_MS) as u32
    }

    fn run(p: &mut Pressure, s: Sample, frames: u32) -> Vec<u32> {
        (0..frames).filter_map(|_| p.step(s)).collect()
    }

    #[test]
    fn far_bands_are_thinned_first_and_the_nearest_by_one_level_at_most() {
        for level in 0..=MOST_PRESSURE {
            for band in 0..3 {
                assert!(adaptive_drop(level, band) >= adaptive_drop(level, band + 1), "level {level} band {band}");
            }
            assert!(adaptive_drop(level, 3) <= NEAR_MOST_DROP, "level {level}");
            if level < MOST_PRESSURE {
                for band in 0..=3 {
                    assert!(adaptive_drop(level, band) <= adaptive_drop(level + 1, band));
                }
            }
        }
        assert_eq!((0..=3).map(|b| adaptive_drop(0, b)).collect::<Vec<_>>(), [0, 0, 0, 0]);
        assert_eq!((0..=3).map(|b| adaptive_drop(1, b)).collect::<Vec<_>>(), [1, 1, 0, 0]);
        assert_eq!((0..=3).map(|b| adaptive_drop(3, b)).collect::<Vec<_>>(), [2, 2, 1, 1]);
        assert_eq!((0..=3).map(|b| adaptive_drop(MOST_PRESSURE, b)).collect::<Vec<_>>(), [2, 2, 2, 1]);
        assert_eq!(thinned(MOST_PRESSURE), "far textures 2 levels down, middle 2, nearest 1");
    }

    #[test]
    fn a_card_with_room_is_never_thinned() {
        let mut p = Pressure::default();
        assert!(run(&mut p, CALM, 10_000).is_empty());
        assert!(run(&mut p, Sample { pool_milli: 950, ..CALM }, 10_000).is_empty());
        assert_eq!(p.level, 0);
    }

    #[test]
    fn refusals_raise_a_dwell_apart_and_calm_lowers_slowly() {
        let mut p = Pressure::default();
        // The first raise at once, the next ones not before the raise dwell.
        assert_eq!(run(&mut p, PRESSED, RAISE_FRAMES), [1]);
        assert!(run(&mut p, PRESSED, secs(9)).is_empty());
        assert_eq!(run(&mut p, PRESSED, secs(2)), [2]);
        assert_eq!(run(&mut p, PRESSED, secs(11)), [3]);
        // Past 3 only once the last raise lowered the streamed textures.
        assert!(run(&mut p, PRESSED, secs(30)).is_empty());
        assert!(p.held);
        assert_eq!(run(&mut p, with(PRESSED, 900), RAISE_FRAMES), [4]);
        // Held at the most.
        assert!(run(&mut p, with(PRESSED, 900), secs(60)).is_empty());
        // A full pool that takes what it asks for holds the level while
        // thinning keeps the streamed textures down.
        assert!(run(&mut p, Sample { pool_milli: 990, ..with(CALM, 800) }, 10_000).is_empty());
        assert_eq!(run(&mut p, with(CALM, 800), LOWER_FRAMES - 1), Vec::<u32>::new());
        assert_eq!(run(&mut p, with(CALM, 800), 1), [3]);
        // The calm is long enough again after LOWER_FRAMES, the lowering dwell is not.
        assert!(run(&mut p, with(CALM, 800), secs(29)).is_empty());
        assert_eq!(run(&mut p, with(CALM, 800), secs(2)), [2]);
        // The card past its target presses as refusals do.
        let mut q = Pressure::default();
        assert_eq!(run(&mut q, Sample { card_most: CARD_OVER_MOST, pool_milli: 500, ..CALM }, RAISE_FRAMES), [1]);
    }

    /// A raise past level 3 needs the last raise to have lowered the streamed
    /// textures: without a fall the level holds there, pressed or not.
    #[test]
    fn a_raise_past_three_without_a_fall_holds() {
        let mut p = Pressure::default();
        assert_eq!(run(&mut p, PRESSED, secs(25)), [1, 2, 3]);
        assert!(!p.held);
        // Refused for as long as it takes, the streamed textures as they were
        // (or a little under): held at 3, never at 4.
        assert!(run(&mut p, with(PRESSED, 1000 - 63), 100_000).is_empty());
        assert_eq!(p.level, 3);
        assert!(p.held);
        // They fall: the next raise is made.
        assert_eq!(run(&mut p, with(PRESSED, 1000 - 64), RAISE_FRAMES), [4]);
        assert!(!p.held);
        // Lowered by a calm, pressed again at once: the lowering let the
        // streamed textures grow back, so no raise past 3 again.
        let mut q = Pressure::default();
        run(&mut q, PRESSED, secs(25));
        run(&mut q, with(PRESSED, 800), secs(11));
        assert_eq!(q.level, 4);
        assert_eq!(run(&mut q, with(CALM, 700), secs(31)), [3]);
        assert!(run(&mut q, with(PRESSED, 760), 10_000).is_empty());
        assert_eq!(q.level, 3);
    }

    #[test]
    fn a_small_cards_target_leaves_a_thirty_second_of_its_budget() {
        let f = |budget: u64| Figures { budget, system: budget, used: 0 };
        // A 6 GB laptop's budget: 5226 MB, the target 163 MB under it.
        assert_eq!(f(5226 << 20).target() >> 20, 5226 - 5226 / 32 - 1);
        // A small budget keeps the least margin.
        assert_eq!(f(4096 << 20).target(), (4096 - 160) << 20);
        // A large one a thirty-second.
        assert_eq!(f(16 << 30).target(), (16 << 30) - (512 << 20));
    }

    #[test]
    fn the_card_past_its_target_thins_far_bands_only_and_holds() {
        const OVER: Sample = Sample { refused: 0, pool_milli: 500, card_most: CARD_OVER_MOST, ..CALM };
        let mut p = Pressure::default();
        // Raised to the card's most and held there, however long.
        assert_eq!(run(&mut p, OVER, 100_000), (1..=CARD_OVER_MOST).collect::<Vec<_>>());
        // Refusals raise past it; the card past its target alone then
        // lowers back to its most, not below.
        let hot = Sample { refused: 5, pool_milli: 1000, ..OVER };
        assert_eq!(run(&mut p, hot, secs(11)), [3]);
        assert_eq!(run(&mut p, with(hot, 900), secs(11)), [4]);
        let levels = run(&mut p, with(OVER, 900), 1_000_000);
        assert_eq!(levels, [3, CARD_OVER_MOST]);
    }

    #[test]
    fn the_card_past_its_budget_thins_further_only_while_the_streamed_textures_fall() {
        let f = |used: u64| Some(Figures { budget: 8 << 30, system: 8 << 30, used });
        assert_eq!(card_most(None), 0);
        assert_eq!(card_most(f(7 << 30)), 0);
        assert_eq!(card_most(f((8 << 30) - (100 << 20))), CARD_OVER_MOST);
        assert_eq!(card_most(f(8 << 30)), CARD_OVER_MOST);
        assert_eq!(card_most(f((8 << 30) + 1)), MOST_PRESSURE);
        let past_target = Sample { card_most: CARD_OVER_MOST, ..PAST_BUDGET };

        // Thinning lowers the streamed textures: up to the top, held there
        // while they stay down.
        let mut p = Pressure::default();
        assert_eq!(run(&mut p, PAST_BUDGET, secs(25)), [1, 2, 3]);
        assert_eq!(run(&mut p, with(PAST_BUDGET, 900), secs(11)), [MOST_PRESSURE]);
        assert!(run(&mut p, with(PAST_BUDGET, 800), 100_000).is_empty());
        // Under the budget but past the target: back down to the target's most, held.
        assert_eq!(run(&mut p, with(past_target, 800), 1_000_000), [3, CARD_OVER_MOST]);
        // Under the target: down to the title's own detail.
        assert_eq!(run(&mut p, CALM, 1_000_000).last(), Some(&0));

        // The streamed textures do not fall (the card is past its budget for
        // other reasons): held at 3 while the title may still thin, then back
        // down to the target's most, and held there while past the budget.
        let mut p = Pressure::default();
        assert_eq!(run(&mut p, PAST_BUDGET, secs(25)), [1, 2, 3]);
        assert!(run(&mut p, PAST_BUDGET, secs(14)).is_empty());
        assert_eq!(run(&mut p, PAST_BUDGET, secs(20)), [CARD_OVER_MOST]);
        assert!(p.no_lever);
        assert!(run(&mut p, PAST_BUDGET, 1_000_000).is_empty());
    }

    /// The changes of a run of `seconds` past the card's budget, `refused` at a
    /// second of the run (and the streamed textures' MB), as (ms, level).
    fn past_budget_run(
        p: &mut Pressure,
        seconds: u64,
        sample: impl Fn(u64) -> (u64, u64),
    ) -> Vec<(u64, u32)> {
        let mut changes = Vec::new();
        for frame in 0..(seconds * 1000 / FRAME_MS) {
            let (refused, streamed_mb) = sample(frame * FRAME_MS / 1000);
            let s = Sample { refused, pool_milli: 1000, streamed: streamed_mb * MB, ..PAST_BUDGET };
            if let Some(level) = p.step(s) {
                changes.push((p.clock, level));
            }
        }
        changes
    }

    /// No change comes sooner after the one before than its dwell.
    fn assert_dwells(changes: &[(u64, u32)]) {
        for w in changes.windows(2) {
            let ((t0, l0), (t1, l1)) = (w[0], w[1]);
            let dwell = if l1 > l0 { RAISE_DWELL_MS } else { LOWER_DWELL_MS };
            assert!(t1 - t0 >= dwell, "{l0} at {t0} ms to {l1} at {t1} ms: {changes:?}");
        }
    }

    /// A card held past its budget for good (as a large card run with a lower
    /// `--card-budget`), with refusal bursts as the title drops and asks for
    /// textures again: once thinning was found not to lower the streamed
    /// textures, the refusals do not raise the level past 2 again, and no
    /// change comes sooner than its dwell. The level does not flap.
    #[test]
    fn the_level_does_not_flap_past_the_budget_with_refusals() {
        // Bursts of 28,850 refusals 3 s in every 20; the streamed textures fall
        // once (the raise to 4 is made), then stand.
        let bursts = |sec: u64| (if sec % 20 < 3 { 28_850 } else { 0 }, if sec < 25 { 1000 } else { 900 });
        let mut p = Pressure::default();
        let changes = past_budget_run(&mut p, 20 * 60, bursts);
        assert_dwells(&changes);
        let levels: Vec<u32> = changes.iter().map(|c| c.1).collect();
        assert_eq!(levels, [1, 2, 3, 4, NO_LEVER_MOST], "{changes:?}");
        assert!(p.no_lever);
        assert_eq!(p.level, NO_LEVER_MOST);

        // Refusals every frame, the streamed textures never falling: up to 3
        // and held there for good, nothing else.
        let mut p = Pressure::default();
        let changes = past_budget_run(&mut p, 20 * 60, |_| (5_000, 1000));
        assert_dwells(&changes);
        assert_eq!(changes.iter().map(|c| c.1).collect::<Vec<_>>(), [1, 2, 3]);

        // Refusals every frame, with the streamed textures swinging by more than
        // the lever each way every few seconds (the title dropping and asking
        // again): never more than one change a dwell, and few in all.
        let mut p = Pressure::default();
        let changes = past_budget_run(&mut p, 20 * 60, |sec| (5_000, if (sec / 4) % 2 == 0 { 1000 } else { 900 }));
        assert_dwells(&changes);
        assert!(changes.len() <= 6, "{changes:?}");
    }

    /// The cap thinning not being the lever sets lasts until the card is back
    /// under its budget, and NO_LEVER_MS at least.
    #[test]
    fn the_cap_lasts_until_the_card_is_under_its_budget_for_a_while() {
        let bursts = |sec: u64| (if sec % 20 < 3 { 28_850 } else { 0 }, if sec < 25 { 1000 } else { 900 });
        let mut p = Pressure::default();
        // Into the cap: the lowering from 4 sets it.
        let mut frames = 0;
        while !p.no_lever {
            past_budget_run(&mut p, 1, |s| bursts(frames / 30 + s));
            frames += 30;
        }
        let set = p.clock;
        // Under the budget (past the target) at once: the cap stays for the dwell,
        // refused or not.
        let under = Sample { refused: 5_000, pool_milli: 1000, card_most: CARD_OVER_MOST, ..with(PAST_BUDGET, 900) };
        while p.clock - set < NO_LEVER_MS - 1000 {
            p.step(under);
            assert!(p.no_lever);
            assert!(p.level <= 3);
        }
        assert!(run(&mut p, under, secs(2)).len() <= 1);
        assert!(!p.no_lever);
        assert!(p.level <= 3);
    }

    #[test]
    fn the_minutes_streaming_figures_are_one_line() {
        let pool = crate::pager::PoolMinute {
            used: 2999 * MB,
            budget: 3064 * MB,
            from: "automatic for this card's memory",
            base: 3000 * MB,
            most: 3977 * MB,
            refused: 0,
        };
        let m = StreamMinute {
            pool: Some(pool),
            refused: 13_072_305,
            level: Some(2),
            storage: [51_234, 0],
            storage_ms: 3.42,
            upgrades: Some((5, false)),
        };
        let line = m.text();
        assert_eq!(
            line,
            "streaming: pool 2999 of 3064 MB (automatic for this card's memory, elastic 3000-3977), 13072305 refused \
             this minute, pressure level 2 of 4, DirectStorage 51234 requests done at 3.4 ms mean from submit, texture \
             upgrades a frame 5 (the title's)"
        );
        assert!(!line.contains('\n'));
        let m = StreamMinute { pool: None, level: None, storage: [10, 2], upgrades: None, ..m };
        let line = m.text();
        assert!(line.starts_with("streaming: pool not open, "), "{line}");
        assert!(line.contains("pressure level off"), "{line}");
        assert!(line.contains("10 requests done (2 failed)"), "{line}");
        assert!(line.ends_with("texture upgrades a frame not read"), "{line}");
        let m = StreamMinute { pool: Some(crate::pager::PoolMinute { base: 0, most: 0, ..pool }), upgrades: Some((20, true)), ..m };
        let line = m.text();
        assert!(line.contains("(automatic for this card's memory), "), "{line}");
        assert!(line.ends_with("texture upgrades a frame 20 (asked)"), "{line}");
    }

    /// Refusals at a budget that could rise by the card's figures are no shortage
    /// while it does rise; with the budget standing still they are, and they raise
    /// the pressure.
    #[test]
    fn refusals_at_a_budget_that_does_not_rise_raise_the_pressure() {
        let frames = |rising_budget: bool| {
            let (mut p, mut rise) = (Pressure::default(), Rise::NEW);
            let mut budget = 3000 * MB;
            let mut raised = Vec::new();
            for _ in 0..(RISE_FRAMES + RAISE_FRAMES * 2) {
                if rising_budget {
                    budget += 32 * MB;
                }
                let refused = shortage(5000, 5000, true, rise.step(budget));
                raised.extend(p.step(Sample { refused, pool_milli: 1000, ..CALM }));
            }
            raised
        };
        // The elastic budget rises a step a frame: nothing is short.
        assert!(frames(true).is_empty());
        // It stands at 3000 MB: past RISE_FRAMES the refusals count.
        assert_eq!(frames(false), [1]);
        // Refusals for room count whatever the budget does.
        assert_eq!(shortage(10, 4, true, true), 6);
        assert_eq!(shortage(10, 4, false, true), 10);
        assert_eq!(shortage(10, 4, true, false), 10);
    }

    #[test]
    fn a_lowering_undone_soon_after_asks_for_a_longer_calm() {
        let mut p = Pressure::default();
        assert_eq!(run(&mut p, PRESSED, secs(11)), [1, 2]);
        assert_eq!(run(&mut p, CALM, secs(31)), [1]);
        // Pressed again soon after: a bounce.
        assert_eq!(run(&mut p, PRESSED, secs(11)), [2]);
        assert_eq!(p.bounces, 1);
        assert!(run(&mut p, CALM, (LOWER_FRAMES << 1) - 1).is_empty());
        assert_eq!(run(&mut p, CALM, 1), [1]);
        // Bounces are bounded.
        for _ in 0..10 {
            run(&mut p, PRESSED, secs(11));
            run(&mut p, CALM, (LOWER_FRAMES << MOST_BOUNCES) + secs(31));
        }
        assert!(p.bounces <= MOST_BOUNCES);
    }
}
