//! [fork] Hypothesis H1 of the long-session lead (docs/H1.md): with the card's memory past its
//! budget, copies of title memory are made, and remade, in the PC's memory, which the card then
//! reads over the bus. Four parts, all off by default but the telemetry, which rides on the session
//! probe (`CLANCY_FORK_SESSION_PROBE=1`, `crate::forksesion`):
//!
//! - **Telemetry** ([`probe_part`]): on the probe's minute line, the copies alive by place (card or
//!   PC; title buffers' copies and windows outside buffers), the bytes of copies asked for a frame
//!   by place (each copy counted once a frame with its whole size: what the card may read of it
//!   over the bus, an upper bound), the asks `crate::cardmem::may_place` refused by caller, the
//!   windows left in the PC's memory for room (`crate::shadow::MAPPED[2]`), and the graphics
//!   kernel's own figures (VidMM, [`vidmm`]): the process's use, budget and demoted bytes of the
//!   local and non-local segment groups, per segment the process's committed bytes and evictions,
//!   and the adapter's paging transfers a minute. No vendor or third-party library.
//! - **`CLANCY_FORK_PLACE_LIMIT`** ([`place_limit`]): `80` (default, upstream: a copy goes to the
//!   card while the use stays under four fifths of the budget), `target` (under the layer's target,
//!   the budget less a sixteenth), `off` (no limit by the budget's share; the caps of each kind of
//!   copy still hold).
//! - **`CLANCY_FORK_PROMOTE=1`** ([`promote`]): a window outside buffers whose copy is in the PC's
//!   memory and is asked for `CLANCY_FORK_PROMOTE_FRAMES` (30) frames in a row is let go as
//!   `crate::shadow::let_go_idle` lets windows go, and its next ask makes it again in the card's
//!   memory (a ticket past `may_place`, [`take_ticket`]); room is made first by letting go the
//!   coldest window copy in the card's memory (its next ask makes it in the PC's). At most one a
//!   submission, at most `CLANCY_FORK_PROMOTE_MBPS` (32) MB a second, and a window moved either way
//!   is left alone for [`COOLDOWN_MS`].
//! - **`CLANCY_FORK_HEAP_NOT_ZEROED=1`** (`crate::heaps`, [`heap_not_zeroed`]).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

/// How [`crate::cardmem::may_place`] bounds copies in the card's memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlaceLimit {
    /// Four fifths of the budget (upstream).
    Eighty,
    /// The layer's target (`crate::cardmem::Figures::target`).
    Target,
    /// No bound by the budget's share.
    Off,
}

/// `CLANCY_FORK_PLACE_LIMIT`'s value read: anything else than `target` or `off` is upstream's.
pub(crate) fn place_limit_from(value: Option<&str>) -> PlaceLimit {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("target" | "objetivo") => PlaceLimit::Target,
        Some("off" | "0" | "none") => PlaceLimit::Off,
        _ => PlaceLimit::Eighty,
    }
}

/// The bound of the card's use under which a copy may be placed: `None` for none.
pub(crate) fn limit_bytes(limit: PlaceLimit, budget: u64, target: u64) -> Option<u64> {
    match limit {
        PlaceLimit::Eighty => Some(budget / 10 * 8),
        PlaceLimit::Target => Some(target),
        PlaceLimit::Off => None,
    }
}

/// `CLANCY_FORK_PLACE_LIMIT`, read once.
pub(crate) fn place_limit() -> PlaceLimit {
    static LIMIT: OnceLock<PlaceLimit> = OnceLock::new();
    *LIMIT.get_or_init(|| {
        let limit = place_limit_from(std::env::var("CLANCY_FORK_PLACE_LIMIT").ok().as_deref());
        tracing::info!(
            "fork: copies of title memory in the card's memory (CLANCY_FORK_PLACE_LIMIT) {}",
            match limit {
                PlaceLimit::Eighty => "80: while the card's use stays under 4/5 of the budget (upstream)",
                PlaceLimit::Target => "target: while the card's use stays under the layer's target",
                PlaceLimit::Off => "off: no bound by the budget's share (each kind's own cap still holds)",
            }
        );
        limit
    })
}

/// `CLANCY_FORK_HEAP_NOT_ZEROED=1`: the card's heaps of placed buffers (`crate::heaps`) made with
/// `D3D12_HEAP_FLAG_CREATE_NOT_ZEROED`.
pub(crate) fn heap_not_zeroed() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("CLANCY_FORK_HEAP_NOT_ZEROED").is_ok_and(|v| v.trim() == "1");
        tracing::info!(
            "fork: card heaps of placed buffers not zeroed at their making (CLANCY_FORK_HEAP_NOT_ZEROED) on={on}"
        );
        on
    })
}

/// The promotion's parameters (`CLANCY_FORK_PROMOTE=1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Promote {
    /// Frames in a row a copy in the PC's memory is asked for before it is moved.
    pub(crate) frames: u32,
    /// The most bytes moved a second.
    pub(crate) bytes_per_sec: u64,
}

/// The promotion's parameters from the switches' values; `None`: off.
pub(crate) fn promote_from(on: Option<&str>, frames: Option<&str>, mbps: Option<&str>) -> Option<Promote> {
    if on.map(str::trim) != Some("1") {
        return None;
    }
    let frames = frames.and_then(|v| v.trim().parse::<u32>().ok()).unwrap_or(30).clamp(2, 600);
    let mb = mbps.and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(32).clamp(4, 512);
    Some(Promote { frames, bytes_per_sec: mb << 20 })
}

/// `CLANCY_FORK_PROMOTE`, read once.
pub(crate) fn promote() -> Option<Promote> {
    static P: OnceLock<Option<Promote>> = OnceLock::new();
    *P.get_or_init(|| {
        let var = |k: &str| std::env::var(k).ok();
        let p = promote_from(
            var("CLANCY_FORK_PROMOTE").as_deref(),
            var("CLANCY_FORK_PROMOTE_FRAMES").as_deref(),
            var("CLANCY_FORK_PROMOTE_MBPS").as_deref(),
        );
        tracing::info!(
            "fork: windows' copies moved from the PC's memory to the card's when asked every frame (CLANCY_FORK_PROMOTE) {}",
            p.map_or_else(
                || "off".to_owned(),
                |p| format!(
                    "on: after {} frames in a row, at most {} MB/s, the coldest card copy let go first",
                    p.frames,
                    p.bytes_per_sec >> 20
                )
            )
        );
        p
    })
}

/// Whether the asks by place are counted: the probe or the promotion is on.
pub(crate) fn tracking() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::forksesion::probe_on() || promote().is_some())
}

/// Where a copy of title memory lives, for the counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// A title buffer's copy with its side in the card's memory.
    BufCard = 0,
    /// A title buffer's copy of [the card's least] or more in the PC's memory.
    BufPcBig = 1,
    /// A title buffer's copy under it (never in the card's memory).
    BufPcSmall = 2,
    /// A window outside buffers mapped in the card's memory.
    WinCard = 3,
    /// A window in the PC's memory.
    WinPc = 4,
}

const PLACES: usize = 5;

/// Bytes of copies asked for since the last probe line, by [`Place`] (each copy once a frame).
static ASKED: [AtomicU64; PLACES] = [const { AtomicU64::new(0) }; PLACES];

/// Refusals of `may_place` since the last probe line, by caller: a title buffer's card side
/// (`card_for`), a window (`window_mapped_for`), a buffer object's or taken buffer's mapped copy
/// (`upload_mapped_reserve`); and their bytes.
static REFUSED: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];

/// A refusal of `may_place` for `bytes` by `caller` (0, 1, 2: see [`REFUSED`]).
pub(crate) fn refused(caller: usize, bytes: u64) {
    REFUSED[caller].fetch_add(1, Relaxed);
    REFUSED[3 + caller].fetch_add(bytes, Relaxed);
}

/// A copy at `place` of `bytes` from title address `start` asked for the first time in `frame`.
pub(crate) fn asked(place: Place, start: u64, bytes: u64, frame: u64) {
    ASKED[place as usize].fetch_add(bytes, Relaxed);
    if place == Place::WinPc && promote().is_some() {
        let mut s = streaks();
        step(s.entry(start).or_insert(Streak { last: frame, run: 0, quiet_until: 0 }), frame);
    }
}

/// A window's streak with an ask in `frame`: one more frame in a row, the same frame again, or a
/// gap (a new streak).
fn step(e: &mut Streak, frame: u64) {
    e.run = if e.run == 0 || e.last + 1 == frame {
        e.run + 1
    } else if e.last == frame {
        e.run
    } else {
        1
    };
    e.last = frame;
}

/// The copies alive by [`Place`]: count and bytes each.
pub(crate) type Census = [[u64; 2]; PLACES];

// ---- promotion ----

/// How long a window moved either way is left alone.
pub(crate) const COOLDOWN_MS: u64 = 30_000;
/// How long a copy in the card's memory went unasked to be let go for room (and frames).
pub(crate) const COLD_MS: u64 = 1_000;
pub(crate) const COLD_FRAMES: u64 = 30;

/// A window's asks in a row, by its start address.
#[derive(Clone, Copy, Debug)]
struct Streak {
    last: u64,
    run: u32,
    /// `crate::host::now_ms` until which the window is not moved again.
    quiet_until: u64,
}

fn streaks() -> std::sync::MutexGuard<'static, HashMap<u64, Streak>> {
    static S: OnceLock<Mutex<HashMap<u64, Streak>>> = OnceLock::new();
    S.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// Moves done since the last probe line and in all: promoted, of them with a card copy let go for
/// room, refused for want of room, refused by the rate, tickets used.
static MOVES: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
static MOVES_ALL: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

fn moved(kind: usize) {
    MOVES[kind].fetch_add(1, Relaxed);
    MOVES_ALL[kind].fetch_add(1, Relaxed);
}

/// The starts of windows in the PC's memory asked for at least `frames` frames in a row up to
/// `frame` (or the one before) and not quiet at `now_ms`. Old streaks are dropped.
pub(crate) fn hot(frame: u64, frames: u32, now_ms: u64) -> Vec<u64> {
    let mut s = streaks();
    s.retain(|_, e| e.last + 600 >= frame || e.quiet_until > now_ms);
    s.iter()
        .filter(|(_, e)| e.run >= frames && e.last + 1 >= frame && e.quiet_until <= now_ms)
        .map(|(k, _)| *k)
        .collect()
}

/// Whether the window at `start` is quiet (moved lately) at `now_ms`.
pub(crate) fn quiet(start: u64, now_ms: u64) -> bool {
    streaks().get(&start).is_some_and(|e| e.quiet_until > now_ms)
}

/// The window at `start` is left alone until `now_ms` + [`COOLDOWN_MS`], its streak begun again.
pub(crate) fn quiet_now(start: u64, now_ms: u64) {
    let mut s = streaks();
    let e = s.entry(start).or_insert(Streak { last: 0, run: 0, quiet_until: 0 });
    e.run = 0;
    e.quiet_until = now_ms + COOLDOWN_MS;
}

/// The rate's bucket: bytes allowed now, refilled at the promotion's rate up to a second's worth.
struct Bucket {
    bytes: u64,
    at_ms: u64,
}

/// Takes `bytes` from a bucket at `rate` a second, at `now_ms`; whether there were enough.
fn take_rate(b: &mut Bucket, rate: u64, bytes: u64, now_ms: u64) -> bool {
    let refill = now_ms.saturating_sub(b.at_ms).saturating_mul(rate) / 1000;
    b.bytes = b.bytes.saturating_add(refill).min(rate.max(bytes));
    b.at_ms = now_ms;
    if b.bytes >= bytes {
        b.bytes -= bytes;
        true
    } else {
        false
    }
}

/// Whether the rate lets `bytes` move now.
pub(crate) fn rate_allows(p: Promote, bytes: u64) -> bool {
    static B: Mutex<Bucket> = Mutex::new(Bucket { bytes: 0, at_ms: 0 });
    let mut b = B.lock().unwrap_or_else(|e| e.into_inner());
    let ok = take_rate(&mut b, p.bytes_per_sec, bytes, crate::host::now_ms());
    if !ok {
        moved(3);
    }
    ok
}

/// Tickets past `may_place` for the next making of the window at a start, with when given.
fn tickets() -> std::sync::MutexGuard<'static, Vec<(u64, u64)>> {
    static T: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());
    T.lock().unwrap_or_else(|e| e.into_inner())
}

/// A window let go to be made again in the card's memory: `victim` whether a card copy was let go
/// for its room.
pub(crate) fn promoted(start: u64, victim: Option<u64>, now_ms: u64) {
    moved(0);
    if let Some(v) = victim {
        moved(1);
        quiet_now(v, now_ms);
    }
    quiet_now(start, now_ms);
    let mut t = tickets();
    t.retain(|&(_, at)| at + 10_000 > now_ms);
    t.push((start, now_ms));
}

/// No room for a promotion.
pub(crate) fn no_room() {
    moved(2);
}

/// Whether the making of the window at `start` has a ticket (taken).
pub(crate) fn take_ticket(start: u64) -> bool {
    if promote().is_none() {
        return false;
    }
    let mut t = tickets();
    let Some(i) = t.iter().position(|&(s, _)| s == start) else { return false };
    t.swap_remove(i);
    moved(4);
    true
}

// ---- the probe's part ----

/// What the minute's part is made of.
pub(crate) struct Part {
    pub(crate) census: Census,
    pub(crate) asked: [u64; PLACES],
    pub(crate) frames: f64,
    pub(crate) mapped: [u64; 3],
    pub(crate) refused: [u64; 6],
    pub(crate) moves: [u64; 5],
    pub(crate) moves_all: [u64; 5],
    pub(crate) limit: PlaceLimit,
    pub(crate) promote: bool,
    pub(crate) vidmm: String,
}

fn mb(b: u64) -> u64 {
    b >> 20
}

/// The minute's part as text.
pub(crate) fn part_text(p: &Part) -> String {
    let c = &p.census;
    let per = |b: u64| if p.frames > 0.0 { b as f64 / p.frames / 1_048_576.0 } else { 0.0 };
    let pc_asked = p.asked[Place::BufPcBig as usize] + p.asked[Place::BufPcSmall as usize] + p.asked[Place::WinPc as usize];
    let card_asked = p.asked[Place::BufCard as usize] + p.asked[Place::WinCard as usize];
    let mut s = format!(
        "H1 copies alive: title buffers on the card {} ({} MB), in the PC {} ({} MB) of them 1 MB or more {} ({} MB); \
         windows on the card {} ({} MB), in the PC {} ({} MB); asked a frame (whole copies, once a frame): from the PC \
         {:.1} MB (buffers 1 MB+ {:.1}, small {:.1}, windows {:.1}), from the card {:.1} MB; may_place refused this \
         minute: buffers {} ({} MB), windows {} ({} MB), mapped uploads {} ({} MB); windows left in the PC's memory \
         for room in all {} (mapped alive {} MB, made {}); place limit {}",
        c[0][0],
        mb(c[0][1]),
        c[1][0] + c[2][0],
        mb(c[1][1] + c[2][1]),
        c[1][0],
        mb(c[1][1]),
        c[3][0],
        mb(c[3][1]),
        c[4][0],
        mb(c[4][1]),
        per(pc_asked),
        per(p.asked[1]),
        per(p.asked[2]),
        per(p.asked[4]),
        per(card_asked),
        p.refused[0],
        mb(p.refused[3]),
        p.refused[1],
        mb(p.refused[4]),
        p.refused[2],
        mb(p.refused[5]),
        p.mapped[2],
        mb(p.mapped[0]),
        p.mapped[1],
        match p.limit {
            PlaceLimit::Eighty => "80",
            PlaceLimit::Target => "target",
            PlaceLimit::Off => "off",
        },
    );
    if p.promote {
        s.push_str(&format!(
            "; promote: {} windows moved to the card ({} with a cold card copy let go), {} without room, {} held by \
             the rate, {} made with a ticket (in all {} moved, {} let go)",
            p.moves[0], p.moves[1], p.moves[2], p.moves[3], p.moves[4], p.moves_all[0], p.moves_all[1]
        ));
    }
    s.push_str("; ");
    s.push_str(&p.vidmm);
    s
}

/// The minute's part of the probe line (`crate::forksesion`), over `frames` frames.
pub(crate) fn probe_part(frames: f64) -> String {
    let take = |a: &[AtomicU64]| -> Vec<u64> { a.iter().map(|x| x.swap(0, Relaxed)).collect() };
    let asked = take(&ASKED);
    let refused = take(&REFUSED);
    let moves = take(&MOVES);
    let part = Part {
        census: crate::shadow::fork_h1_census(),
        asked: std::array::from_fn(|i| asked[i]),
        frames,
        mapped: std::array::from_fn(|i| crate::shadow::MAPPED[i].load(Relaxed)),
        refused: std::array::from_fn(|i| refused[i]),
        moves: std::array::from_fn(|i| moves[i]),
        moves_all: std::array::from_fn(|i| MOVES_ALL[i].load(Relaxed)),
        limit: place_limit(),
        promote: promote().is_some(),
        vidmm: vidmm::line(),
    };
    part_text(&part)
}

// ---- the graphics kernel's figures ----

pub(crate) mod vidmm {
    //! The graphics kernel's (VidMM's) figures of the process and the adapter, by
    //! `D3DKMTQueryStatistics` (gdi32): no library. A query that fails is said once and left out.

    use std::sync::Mutex;
    use windows_sys::Wdk::Graphics::Direct3D::*;

    /// A segment group's figures of the process.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub(crate) struct Group {
        pub(crate) budget: u64,
        pub(crate) requested: u64,
        pub(crate) usage: u64,
        pub(crate) demoted: u64,
        /// [fork 2.8.0] `Demoted[]` by allocation priority class (minimum, low, normal, high,
        /// maximum), whose sum is `demoted`.
        pub(crate) demoted_by_class: [u64; 5],
    }

    /// A segment's figures: the process's committed bytes, its allocations evicted in the
    /// kernel's period, its bytes evicted for preparation (since the start), and the segment's
    /// own (all processes): resident bytes, bytes evicted since the start; whether an aperture.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub(crate) struct Segment {
        pub(crate) id: u32,
        pub(crate) aperture: bool,
        pub(crate) committed: u64,
        pub(crate) evicted_allocs: u32,
        pub(crate) evicted_prep: u64,
        pub(crate) resident: u64,
        pub(crate) evicted: u64,
        /// [fork 2.8.0] The segment's `TotalBytesEvictedByPriority` (all processes, since the
        /// start), by class: minimum, low, normal, high, maximum.
        pub(crate) evicted_by_class: [u64; 5],
    }

    /// One minute's reading.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub(crate) struct Reading {
        pub(crate) local: Option<Group>,
        pub(crate) non_local: Option<Group>,
        pub(crate) segments: Vec<Segment>,
        /// The adapter's paging (all processes, since the start): filled, PC to card
        /// (`BytesTransferredFromApertureToMemory` + MDL to memory), card to PC (memory to
        /// aperture + memory to MDL).
        pub(crate) paging: Option<[u64; 3]>,
    }

    struct State {
        said: [bool; 4],
        last: Option<Reading>,
        process: usize,
    }

    static STATE: Mutex<Option<State>> = Mutex::new(None);

    fn query(
        kind: D3DKMT_QUERYSTATISTICS_TYPE,
        luid: (u32, i32),
        process: usize,
        set: impl FnOnce(&mut D3DKMT_QUERYSTATISTICS),
    ) -> Option<D3DKMT_QUERYSTATISTICS_RESULT> {
        let mut q = D3DKMT_QUERYSTATISTICS::default();
        q.Type = kind;
        q.AdapterLuid.LowPart = luid.0;
        q.AdapterLuid.HighPart = luid.1;
        q.hProcess = process as _;
        set(&mut q);
        // SAFETY: a sized request the kernel fills in (its result), from a mutable place.
        let status = unsafe { D3DKMTQueryStatistics(&mut q as *mut D3DKMT_QUERYSTATISTICS as *const _) };
        (status == 0).then_some(q.QueryResult)
    }

    fn read(luid: (u32, i32), process: usize, said: &mut [bool; 4]) -> Reading {
        let mut fail = |i: usize, what: &str| {
            if !said[i] {
                said[i] = true;
                tracing::info!("fork H1: D3DKMTQueryStatistics {what} gave nothing; left out of the probe line");
            }
        };
        let mut r = Reading::default();
        for (group, slot) in [(D3DKMT_MEMORY_SEGMENT_GROUP_LOCAL, 0), (D3DKMT_MEMORY_SEGMENT_GROUP_NON_LOCAL, 1)] {
            let got = query(D3DKMT_QUERYSTATISTICS_PROCESS_SEGMENT_GROUP, luid, process, |q| {
                q.Anonymous.QueryProcessSegmentGroup = group;
            });
            match got {
                Some(res) => {
                    // SAFETY: the member the type asked for.
                    let g = unsafe { res.ProcessSegmentGroupInformation };
                    let g = Group {
                        budget: g.Budget,
                        requested: g.Requested,
                        usage: g.Usage,
                        demoted: g.Demoted.iter().fold(0u64, |a, &b| a.saturating_add(b)),
                        demoted_by_class: g.Demoted,
                    };
                    if slot == 0 {
                        r.local = Some(g);
                    } else {
                        r.non_local = Some(g);
                    }
                }
                None => fail(0, "of the process's segment groups"),
            }
        }
        let Some(adapter) = query(D3DKMT_QUERYSTATISTICS_ADAPTER, luid, 0, |_| {}) else {
            fail(1, "of the adapter");
            return r;
        };
        // SAFETY: the member the type asked for.
        let adapter = unsafe { adapter.AdapterInformation };
        let p = adapter.PagingTransfer;
        r.paging = Some([
            p.BytesFilled,
            p.BytesTransferredFromApertureToMemory.saturating_add(p.BytesTransferredFromMdlToMemory),
            p.BytesTransferredFromMemoryToAperture.saturating_add(p.BytesTransferredFromMemoryToMdl),
        ]);
        for id in 0..adapter.NbSegments.min(16) {
            let Some(seg) = query(D3DKMT_QUERYSTATISTICS_SEGMENT, luid, 0, |q| {
                q.Anonymous.QuerySegment = D3DKMT_QUERYSTATISTICS_QUERY_SEGMENT { SegmentId: id };
            }) else {
                fail(2, "of a segment");
                continue;
            };
            let Some(mine) = query(D3DKMT_QUERYSTATISTICS_PROCESS_SEGMENT, luid, process, |q| {
                q.Anonymous.QueryProcessSegment = D3DKMT_QUERYSTATISTICS_QUERY_SEGMENT { SegmentId: id };
            }) else {
                fail(3, "of the process's segment");
                continue;
            };
            // SAFETY: the members the types asked for.
            let (seg, mine) = unsafe { (seg.SegmentInformation, mine.ProcessSegmentInformation) };
            r.segments.push(Segment {
                id,
                aperture: seg.Aperture != 0,
                committed: mine.BytesCommitted,
                evicted_allocs: mine.NbReferencedAllocationEvictedInPeriod,
                evicted_prep: mine.VideoMemory.TotalBytesEvictedDueToPreparation,
                resident: seg.BytesResident,
                evicted: seg.Memory.TotalBytesEvicted,
                evicted_by_class: seg.TotalBytesEvictedByPriority,
            });
        }
        r
    }

    fn mb(b: u64) -> u64 {
        b >> 20
    }

    /// The reading as text, with what grew since `last`.
    pub(crate) fn text(r: &Reading, last: Option<&Reading>) -> String {
        let group = |g: Option<Group>| {
            g.map_or_else(
                || "?".to_owned(),
                |g| format!("{} MB of a budget of {} (asked {}), demoted {} MB", mb(g.usage), mb(g.budget), mb(g.requested), mb(g.demoted)),
            )
        };
        let mut s = format!("vidmm: process local {}; non-local {}", group(r.local), group(r.non_local));
        for seg in r.segments.iter().filter(|s| s.committed > 0 || s.resident > 0) {
            let before = last.and_then(|l| l.segments.iter().find(|p| p.id == seg.id));
            let grew = |now: u64, then: Option<u64>| mb(now.saturating_sub(then.unwrap_or(now)));
            s.push_str(&format!(
                "; segment {} ({}): ours {} MB, {} of ours evicted lately, ours evicted for preparation +{} MB; all \
                 resident {} MB, evicted +{} MB",
                seg.id,
                if seg.aperture { "aperture" } else { "memory" },
                mb(seg.committed),
                seg.evicted_allocs,
                grew(seg.evicted_prep, before.map(|b| b.evicted_prep)),
                mb(seg.resident),
                grew(seg.evicted, before.map(|b| b.evicted)),
            ));
        }
        // [fork 2.8.0] What VidMM demoted of ours by allocation priority class, and what each
        // segment evicted by class since the last line (all processes): which class pays.
        let classes = |v: [u64; 5]| v.map(|b| mb(b).to_string()).join("/");
        if let Some(g) = r.local {
            s.push_str(&format!(
                "; demoted by priority class (minimum/low/normal/high/maximum) {} MB",
                classes(g.demoted_by_class)
            ));
        }
        for seg in r.segments.iter().filter(|s| s.evicted_by_class.iter().any(|&b| b > 0)) {
            let before = last.and_then(|l| l.segments.iter().find(|p| p.id == seg.id)).map(|b| b.evicted_by_class);
            let grew = std::array::from_fn::<u64, 5, _>(|i| seg.evicted_by_class[i].saturating_sub(before.map_or(seg.evicted_by_class[i], |b| b[i])));
            s.push_str(&format!("; segment {} evicted by priority class +{} MB", seg.id, classes(grew)));
        }
        if let Some(p) = r.paging {
            let then = last.and_then(|l| l.paging);
            let d = |i: usize| mb(p[i].saturating_sub(then.map_or(p[i], |t| t[i])));
            s.push_str(&format!(
                "; adapter paging since the last line (all processes): filled {} MB, to the card {} MB, to the PC {} MB",
                d(0),
                d(1),
                d(2)
            ));
        }
        s
    }

    /// The minute's figures as text ("vidmm: unknown" without an adapter).
    pub(crate) fn line() -> String {
        let Some(luid) = crate::host::host().and_then(|h| h.adapter_luid()) else {
            return "vidmm: unknown (no adapter)".to_owned();
        };
        let mut slot = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let st = slot.get_or_insert_with(|| State { said: [false; 4], last: None, process: open_self() });
        let r = read(luid, st.process, &mut st.said);
        let t = text(&r, st.last.as_ref());
        st.last = Some(r);
        t
    }

    /// [fork] The process's local segment group now (`crate::forkguard`, every few seconds): one
    /// query, no adapter figures; `None` without an adapter or where the query gives nothing.
    pub(crate) fn local_now() -> Option<Group> {
        let luid = crate::host::host().and_then(|h| h.adapter_luid())?;
        let process = {
            let mut slot = STATE.lock().unwrap_or_else(|e| e.into_inner());
            slot.get_or_insert_with(|| State { said: [false; 4], last: None, process: open_self() }).process
        };
        let res = query(D3DKMT_QUERYSTATISTICS_PROCESS_SEGMENT_GROUP, luid, process, |q| {
            q.Anonymous.QueryProcessSegmentGroup = D3DKMT_MEMORY_SEGMENT_GROUP_LOCAL;
        })?;
        // SAFETY: the member the type asked for.
        let g = unsafe { res.ProcessSegmentGroupInformation };
        Some(Group {
            budget: g.Budget,
            requested: g.Requested,
            usage: g.Usage,
            demoted: g.Demoted.iter().fold(0u64, |a, &b| a.saturating_add(b)),
            demoted_by_class: g.Demoted,
        })
    }

    /// [fork] The purge's figures now (`crate::forkpurge`, at a purge and its reports): the
    /// process's local group and the bytes of ours in the PC's segments (the aperture ones), as
    /// the probe's `segment N (aperture): ours` says them; `None` without an adapter.
    pub(crate) fn purge_now() -> Option<(Option<Group>, u64)> {
        let luid = crate::host::host_if_initialized().and_then(|h| h.adapter_luid())?;
        let mut slot = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let st = slot.get_or_insert_with(|| State { said: [false; 4], last: None, process: open_self() });
        let r = read(luid, st.process, &mut st.said);
        let pc = r.segments.iter().filter(|s| s.aperture).map(|s| s.committed).fold(0u64, u64::saturating_add);
        Some((r.local, pc))
    }

    /// A handle of our own process the kernel's process queries take (kept for the run).
    fn open_self() -> usize {
        use windows_sys::Win32::System::Threading::{
            GetCurrentProcess, GetCurrentProcessId, OpenProcess, PROCESS_QUERY_INFORMATION,
        };
        // SAFETY: our own process; a handle kept for the run.
        let h = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION, 0, GetCurrentProcessId()) };
        if h.is_null() {
            // SAFETY: the pseudo handle, valid in our process.
            unsafe { GetCurrentProcess() as usize }
        } else {
            h as usize
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_place_limit_reads_its_three_values() {
        assert_eq!(place_limit_from(None), PlaceLimit::Eighty);
        assert_eq!(place_limit_from(Some("80")), PlaceLimit::Eighty);
        assert_eq!(place_limit_from(Some("junk")), PlaceLimit::Eighty);
        assert_eq!(place_limit_from(Some(" Target ")), PlaceLimit::Target);
        assert_eq!(place_limit_from(Some("off")), PlaceLimit::Off);
        const GB: u64 = 1 << 30;
        assert_eq!(limit_bytes(PlaceLimit::Eighty, 10 * GB, 9 * GB), Some(8 * GB));
        assert_eq!(limit_bytes(PlaceLimit::Target, 10 * GB, 9 * GB), Some(9 * GB));
        assert_eq!(limit_bytes(PlaceLimit::Off, 10 * GB, 9 * GB), None);
    }

    #[test]
    fn the_promotion_is_off_unless_one_and_bounds_its_numbers() {
        assert_eq!(promote_from(None, None, None), None);
        assert_eq!(promote_from(Some("0"), Some("5"), None), None);
        assert_eq!(promote_from(Some("1"), None, None), Some(Promote { frames: 30, bytes_per_sec: 32 << 20 }));
        assert_eq!(promote_from(Some("1"), Some("1"), Some("9999")), Some(Promote { frames: 2, bytes_per_sec: 512 << 20 }));
    }

    #[test]
    fn the_rate_lets_through_a_second_worth_and_refills() {
        let mut b = Bucket { bytes: 0, at_ms: 0 };
        let rate = 32 << 20;
        assert!(take_rate(&mut b, rate, 4 << 20, 1000));
        for _ in 0..7 {
            assert!(take_rate(&mut b, rate, 4 << 20, 1000));
        }
        assert!(!take_rate(&mut b, rate, 4 << 20, 1000));
        assert!(!take_rate(&mut b, rate, 4 << 20, 1100));
        assert!(take_rate(&mut b, rate, 4 << 20, 1130));
        // Never more than a second's worth saved up.
        assert!(take_rate(&mut b, rate, 0, 100_000));
        assert_eq!(b.bytes, rate);
    }

    #[test]
    fn the_part_says_copies_by_place_and_the_asks_per_frame() {
        let mut census: Census = [[0; 2]; PLACES];
        census[0] = [12, 690 << 20];
        census[1] = [3, 48 << 20];
        census[2] = [400, 100 << 20];
        census[4] = [2, 8 << 20];
        let mut asked = [0u64; PLACES];
        asked[1] = 1000 << 20;
        asked[4] = 1000 << 20;
        asked[0] = 3000 << 20;
        let p = Part {
            census,
            asked,
            frames: 100.0,
            mapped: [4 << 20, 30, 7],
            refused: [5, 0, 1, 80 << 20, 0, 4 << 20],
            moves: [1, 1, 0, 0, 1],
            moves_all: [3, 2, 0, 0, 0],
            limit: PlaceLimit::Target,
            promote: true,
            vidmm: "vidmm: x".into(),
        };
        let t = part_text(&p);
        assert!(t.contains("title buffers on the card 12 (690 MB), in the PC 403 (148 MB) of them 1 MB or more 3 (48 MB)"), "{t}");
        assert!(t.contains("windows on the card 0 (0 MB), in the PC 2 (8 MB)"), "{t}");
        assert!(t.contains("from the PC 20.0 MB (buffers 1 MB+ 10.0, small 0.0, windows 10.0), from the card 30.0 MB"), "{t}");
        assert!(t.contains("buffers 5 (80 MB), windows 0 (0 MB), mapped uploads 1 (4 MB)"), "{t}");
        assert!(t.contains("for room in all 7 (mapped alive 4 MB, made 30); place limit target"), "{t}");
        assert!(t.contains("promote: 1 windows moved"), "{t}");
        assert!(t.ends_with("; vidmm: x"), "{t}");
    }

    #[test]
    fn a_streak_counts_frames_in_a_row_and_starts_again_after_a_gap() {
        // The promotion's state is global: a start no other test uses.
        let mut e = Streak { last: 10, run: 0, quiet_until: 0 };
        let mut run = |f: u64| {
            step(&mut e, f);
            e.run
        };
        assert_eq!(run(10), 1);
        assert_eq!(run(11), 2);
        assert_eq!(run(11), 2);
        assert_eq!(run(12), 3);
        assert_eq!(run(20), 1);
        assert_eq!(run(21), 2);
        let start = 0xdead_0000_0000;
        quiet_now(start, 1000);
        assert!(quiet(start, 1000 + COOLDOWN_MS - 1));
        assert!(!quiet(start, 1000 + COOLDOWN_MS));
    }

    #[test]
    fn the_vidmm_text_says_groups_segments_and_what_grew() {
        use vidmm::*;
        let a = Reading {
            local: Some(Group {
                budget: 6687 << 20,
                requested: 7000 << 20,
                usage: 7001 << 20,
                demoted: 300 << 20,
                demoted_by_class: [0, 256 << 20, 44 << 20, 0, 0],
            }),
            non_local: None,
            segments: vec![Segment { id: 1, aperture: false, committed: 6900 << 20, evicted_allocs: 3, evicted_prep: 100 << 20, resident: 7500 << 20, evicted: 1000 << 20, evicted_by_class: [0, 512 << 20, 0, 0, 0] }],
            paging: Some([10 << 20, 20 << 20, 30 << 20]),
        };
        let mut b = a.clone();
        b.segments[0].evicted_prep = 164 << 20;
        b.paging = Some([10 << 20, 520 << 20, 30 << 20]);
        let t = text(&b, Some(&a));
        assert!(t.starts_with("vidmm: process local 7001 MB of a budget of 6687 (asked 7000), demoted 300 MB; non-local ?"), "{t}");
        assert!(t.contains("segment 1 (memory): ours 6900 MB, 3 of ours evicted lately, ours evicted for preparation +64 MB; all resident 7500 MB, evicted +0 MB"), "{t}");
        assert!(t.contains("filled 0 MB, to the card 500 MB, to the PC 0 MB"), "{t}");
        assert!(t.contains("; demoted by priority class (minimum/low/normal/high/maximum) 0/256/44/0/0 MB"), "{t}");
        let mut c = b.clone();
        c.segments[0].evicted_by_class = [0, 576 << 20, 0, 0, 0];
        let t = text(&c, Some(&b));
        assert!(t.contains("; segment 1 evicted by priority class +0/64/0/0/0 MB"), "{t}");
    }
}
