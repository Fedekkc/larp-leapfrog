//! [fork] Lead VRAM (`v2-lead-vram`): what the system moves off an 8 GB card, chosen by the
//! layer. Two switches, both off by default; with both off nothing here makes a call and no line
//! is written.
//!
//! Why (Clancy 1.8.2 play.log, 2h44 on an RX 6600 8 GB, session watch lines): the card's own
//! use sits 750-1050 MB over the system's budget in the world, and the PC's memory shared with
//! the card holds 914-1045 MB, of which 620-748 MB are the layer's own upload, read-back and
//! staging heaps (there by design). What the system moved off the card is the rest, ~200-300 MB.
//! The system picks what to move by residency priority (`crate::residency`): render targets,
//! the alias pool and the card heaps of placed buffers are HIGH, UAV and fed buffers elevated,
//! streamed textures NORMAL, and **the tiles heaps of reserved buffers LOW**
//! (`crate::heaps` `Kind::CardTiles`, upstream's `else Low` branch): ray tracing's structures,
//! the positions' pool and the buffers of streamed geometry (690-800 MB of geometry and
//! 310-590 MB of ray tracing in that log), read every frame. On the card they are the only LOW
//! objects, so they are the system's first pick.
//!
//! 1. `CLANCY_FORK_TILES_PRIO=low|normal|elevated|high` (default `low`, upstream's): the
//!    priority each new tiles heap gets ([`tiles_priority`]). `normal` makes no call (the
//!    system's default). With `CLANCY_FORK_LIBERADOR_HOT=1` they are HIGH anyway.
//! 2. `CLANCY_FORK_STREAM_COLD=1`: the heaps of D3D12 Memory Allocator that the title's streamed
//!    textures are placed in (`crate::texheap`, 32 MB each) get their priority from their
//!    textures' use, which `HostList::uses` notes ([`used`]): a heap none of whose textures was
//!    used for `_COLD_S` seconds (30) goes to LOW, for `_MIN_S` (120) to MINIMUM, while the
//!    card's use is over the budget less `_MARGIN_MB` (128). A use puts it back to NORMAL on the
//!    recording thread, before its list is submitted. After `_CALM_S` (60) s under that line every
//!    heap goes back to NORMAL. A heap that holds a target, depth or UAV texture is never lowered.
//!    So the system moves cold streamed textures before anything a frame reads.
//!
//! Only `ID3D12Heap`s are given a priority (`crate::forkfree::admissible`, the same rule as the
//! liberador's; never a descriptor heap, a placed or a reserved resource), nothing is evicted by
//! hand, and the first refused or failed call turns the calls off for the session (said once,
//! as an error, with the device's removed reason). A texture read only by work that does not
//! pass through `HostList::uses` (a shader reaching the view heap by index) can sit in a heap
//! marked cold: it is read more slowly, never wrongly.
//!
//! Line `fork stream:` every `CLANCY_FORK_STREAM_LOG_S` s (30) while either switch is on.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESIDENCY_PRIORITY, D3D12_RESIDENCY_PRIORITY_LOW, D3D12_RESIDENCY_PRIORITY_MINIMUM,
    D3D12_RESIDENCY_PRIORITY_NORMAL, ID3D12Device, ID3D12Device1, ID3D12Heap, ID3D12Pageable,
};
use windows::core::Interface;

const MB: u64 = 1 << 20;

/// The least frames a cold heap's last use lies back (`crate::host::long_ago` asks both).
const COLD_FRAMES: u64 = 30;

/// The most heaps in one `SetResidencyPriority` call.
const BATCH: usize = 1024;

// ---------------------------------------------------------------------------------------------
// 1. Tiles heaps' priority
// ---------------------------------------------------------------------------------------------

/// The priority asked for the tiles heaps (`CLANCY_FORK_TILES_PRIO`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TilesPrio {
    /// Upstream's: `D3D12_RESIDENCY_PRIORITY_LOW` (`CLANCY_FORK_TILES_PRIO=low`).
    Low,
    /// The system's default (no call).
    Normal,
    /// `crate::residency::Priority::Elevated` (between NORMAL and HIGH).
    Elevated,
    /// `crate::residency::Priority::Critical` (HIGH), as the card heaps of placed buffers: the
    /// default from 2.8.0.
    High,
}

impl TilesPrio {
    fn name(self) -> &'static str {
        match self {
            TilesPrio::Low => "low (upstream's)",
            TilesPrio::Normal => "normal",
            TilesPrio::Elevated => "elevated",
            TilesPrio::High => "high",
        }
    }
}

/// `CLANCY_FORK_TILES_PRIO`'s value read: `low` (or `0`, `off`, `upstream`: upstream's LOW),
/// `normal`, `elevated`; anything else, or nothing, `high` (2.8.0's default: the tiles heaps hold
/// streamed geometry, ray tracing's structures and the positions' pool, read every frame, and
/// LOW made them VidMM's first pick to demote, in whole 64 MB heaps; docs/ETAPA1.md).
pub(crate) fn parse_tiles(value: Option<&str>) -> TilesPrio {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("low" | "0" | "off" | "upstream") => TilesPrio::Low,
        Some("normal") => TilesPrio::Normal,
        Some("elevated") => TilesPrio::Elevated,
        _ => TilesPrio::High,
    }
}

fn tiles_setting() -> TilesPrio {
    static P: OnceLock<TilesPrio> = OnceLock::new();
    *P.get_or_init(|| {
        let p = parse_tiles(std::env::var("CLANCY_FORK_TILES_PRIO").ok().as_deref());
        tracing::info!(
            priority = p.name(),
            hot_switch = crate::forkfree::hot(),
            "fork stream: tiles heaps of reserved buffers (ray tracing's structures and positions, streamed \
             geometry) made at this residency priority (CLANCY_FORK_TILES_PRIO; high by default from 2.8.0, low: upstream's)"
        );
        p
    })
}

/// The priority of a new tiles heap (`crate::heaps`, `Kind::CardTiles`), `None` for the system's
/// NORMAL (no call).
pub(crate) fn tiles_priority() -> Option<crate::residency::Priority> {
    match tiles_setting() {
        TilesPrio::Low => Some(crate::residency::Priority::Low),
        TilesPrio::Normal => None,
        TilesPrio::Elevated => Some(crate::residency::Priority::Elevated),
        TilesPrio::High => Some(crate::residency::Priority::Critical),
    }
}

/// Tiles heaps alive: count and bytes.
static TILES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// A tiles heap of `size` bytes was made (`crate::heaps`).
pub(crate) fn tiles_heap_made(size: u64) {
    TILES[0].fetch_add(1, Relaxed);
    TILES[1].fetch_add(size, Relaxed);
}

/// A tiles heap of `size` bytes was released (`crate::heaps`).
pub(crate) fn tiles_heap_gone(size: u64) {
    let _ = TILES[0].fetch_update(Relaxed, Relaxed, |n| Some(n.saturating_sub(1)));
    let _ = TILES[1].fetch_update(Relaxed, Relaxed, |b| Some(b.saturating_sub(size)));
}

// ---------------------------------------------------------------------------------------------
// 2. Cold streamed-texture heaps
// ---------------------------------------------------------------------------------------------

struct Params {
    on: bool,
    margin: u64,
    cold_ms: u64,
    min_ms: u64,
    calm_ms: u64,
    log_ms: u64,
}

fn env_u64(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(default)
}

fn params() -> &'static Params {
    static P: OnceLock<Params> = OnceLock::new();
    P.get_or_init(|| {
        let on = std::env::var("CLANCY_FORK_STREAM_COLD").is_ok_and(|v| {
            let v = v.trim();
            v == "1" || v.eq_ignore_ascii_case("on") || v.eq_ignore_ascii_case("true")
        });
        let cold_s = env_u64("CLANCY_FORK_STREAM_COLD_S", 30).max(2);
        let p = Params {
            on,
            margin: env_u64("CLANCY_FORK_STREAM_MARGIN_MB", 128) * MB,
            cold_ms: cold_s * 1000,
            min_ms: env_u64("CLANCY_FORK_STREAM_MIN_S", 120).max(cold_s) * 1000,
            calm_ms: env_u64("CLANCY_FORK_STREAM_CALM_S", 60) * 1000,
            log_ms: env_u64("CLANCY_FORK_STREAM_LOG_S", 30).max(5) * 1000,
        };
        if on {
            tracing::info!(
                cold_s,
                min_s = p.min_ms / 1000,
                margin_mb = p.margin / MB,
                calm_s = p.calm_ms / 1000,
                "fork stream: on (CLANCY_FORK_STREAM_COLD=1): streamed textures' heaps none of whose textures \
                 was used lately go to LOW, then MINIMUM, while the card is over its budget; back to NORMAL at a use"
            );
        }
        p
    })
}

/// A heap's priority as set here.
const P_NORMAL: u8 = 0;
const P_LOW: u8 = 1;
const P_MIN: u8 = 2;

/// An allocator heap of streamed textures, as tracked: held by every texture of it that was used
/// (`HostTexture::fork_heap`), so it is not released before them; the registry holds it weakly.
pub(crate) struct HeapRec {
    heap: ID3D12Heap,
    bytes: u64,
    /// Last use of any of its textures (`crate::host::moment`).
    last: AtomicU64,
    /// The priority set here (`P_*`).
    prio: AtomicU8,
    /// It holds a target, depth or UAV texture: never lowered.
    pinned: AtomicBool,
}

// SAFETY: D3D12 objects are free-threaded; the rest is atomics.
unsafe impl Send for HeapRec {}
// SAFETY: as above.
unsafe impl Sync for HeapRec {}

/// The heaps tracked, by the heap's address.
static REGISTRY: Mutex<Option<HashMap<usize, Weak<HeapRec>>>> = Mutex::new(None);

/// Calls still allowed (cleared by the first refused or failed one).
static ALIVE: AtomicBool = AtomicBool::new(true);

/// Counts: heaps lowered, raised at a use, calls ok, calls failed, restored at calm.
static N: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

fn on() -> bool {
    params().on && ALIVE.load(Relaxed)
}

/// The record of `texture`'s allocator heap, made at the first use of a texture of it.
fn find(texture: &windows::Win32::Graphics::Direct3D12::ID3D12Resource) -> Option<Arc<HeapRec>> {
    let heap = crate::texheap::fork_heap_object(texture)?;
    let key = heap.as_raw() as usize;
    let mut registry = REGISTRY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let map = registry.get_or_insert_with(HashMap::new);
    if let Some(rec) = map.get(&key).and_then(Weak::upgrade) {
        return Some(rec);
    }
    // SAFETY: a plain query of a live heap.
    let bytes = unsafe { heap.GetDesc() }.SizeInBytes;
    let rec = Arc::new(HeapRec {
        heap,
        bytes,
        last: AtomicU64::new(0),
        prio: AtomicU8::new(P_NORMAL),
        pinned: AtomicBool::new(false),
    });
    map.insert(key, Arc::downgrade(&rec));
    Some(rec)
}

/// `HostList::uses` named `copy`: its heap's use noted, and its priority back to NORMAL if it
/// was lowered (on this thread, before the list is submitted). Nothing while the switch is off.
pub(crate) fn used(copy: &Arc<crate::resource::HostTexture>) {
    if !on() || copy.pooled() {
        return;
    }
    let Some(rec) = copy.fork_heap(find) else {
        return;
    };
    crate::host::note_used(&rec.last);
    if copy.flags() & 7 != 0 && !rec.pinned.load(Relaxed) {
        rec.pinned.store(true, Relaxed);
    }
    if rec.prio.load(Relaxed) != P_NORMAL && rec.prio.swap(P_NORMAL, Relaxed) != P_NORMAL {
        N[1].fetch_add(1, Relaxed);
        if let Some(host) = crate::host::host_if_initialized() {
            set_heaps(
                &host.device,
                &[(&rec.heap, D3D12_RESIDENCY_PRIORITY_NORMAL)],
            );
        }
    }
}

fn prio_of(p: u8) -> D3D12_RESIDENCY_PRIORITY {
    match p {
        P_MIN => D3D12_RESIDENCY_PRIORITY_MINIMUM,
        P_LOW => D3D12_RESIDENCY_PRIORITY_LOW,
        _ => D3D12_RESIDENCY_PRIORITY_NORMAL,
    }
}

/// The priority a heap should have: NORMAL unless pressing and unpinned; then LOW when cold,
/// MINIMUM when very cold. Never raises (a use does).
pub(crate) fn wanted(pressing: bool, pinned: bool, cold: bool, very_cold: bool) -> u8 {
    if !pressing || pinned {
        P_NORMAL
    } else if very_cold {
        P_MIN
    } else if cold {
        P_LOW
    } else {
        P_NORMAL
    }
}

/// One `SetResidencyPriority` call per [`BATCH`] heaps; false (and the calls off for the
/// session) at the first refusal or failure.
fn set_heaps(device: &ID3D12Device, items: &[(&ID3D12Heap, D3D12_RESIDENCY_PRIORITY)]) -> bool {
    for chunk in items.chunks(BATCH) {
        if !ALIVE.load(Relaxed) {
            return false;
        }
        let mut objects: Vec<Option<ID3D12Pageable>> = Vec::with_capacity(chunk.len());
        let mut prios = Vec::with_capacity(chunk.len());
        for (heap, prio) in chunk {
            if let Err(why) =
                crate::forkfree::admissible(crate::forkfree::ObjKind::Heap, prio.0 as u32, true)
            {
                disable(device, &format!("not admissible: {why:?}"), None);
                return false;
            }
            let Ok(pageable) = heap.cast::<ID3D12Pageable>() else {
                disable(device, "a heap without ID3D12Pageable", None);
                return false;
            };
            objects.push(Some(pageable));
            prios.push(*prio);
        }
        let Ok(device1) = device.cast::<ID3D12Device1>() else {
            disable(device, "no ID3D12Device1", None);
            return false;
        };
        // SAFETY: both arrays have `objects.len()` entries, every object a live heap of the
        // host's device (made by its allocator) held for the call, every priority admissible.
        let r = unsafe {
            device1.SetResidencyPriority(objects.len() as u32, objects.as_ptr(), prios.as_ptr())
        };
        if let Err(e) = r {
            N[3].fetch_add(1, Relaxed);
            disable(device, "SetResidencyPriority failed", Some(&e));
            return false;
        }
        N[2].fetch_add(1, Relaxed);
    }
    true
}

fn disable(device: &ID3D12Device, why: &str, error: Option<&windows::core::Error>) {
    if !ALIVE.swap(false, Relaxed) {
        return;
    }
    // SAFETY: a plain query of the live device.
    let removed = unsafe { device.GetDeviceRemovedReason() }.err();
    tracing::error!(
        why,
        error = ?error,
        device_removed = ?removed,
        "fork stream: a residency priority call was refused or failed: no other call this session (no retry)"
    );
}

struct State {
    calm_since: Option<std::time::Instant>,
    last_line: Option<std::time::Instant>,
}

static STATE: Mutex<State> = Mutex::new(State {
    calm_since: None,
    last_line: None,
});

/// One look, with the system's figures of the card's own memory (`used`, `budget`, bytes),
/// from the frame line (`crate::forkvram::tick`, about every 5 s).
pub(crate) fn tick(used: u64, budget: u64) {
    let p = params();
    let tiles = tiles_setting();
    if !p.on && tiles == TilesPrio::Low {
        return;
    }
    let now = std::time::Instant::now();
    let mut s = STATE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // [ heaps, bytes ] by priority: NORMAL, LOW, MINIMUM, pinned.
    let mut by = [[0u64; 2]; 4];
    let mut changed = 0usize;
    if p.on && ALIVE.load(Relaxed) && budget > 0 {
        let pressing = used + p.margin > budget;
        let restore = if pressing {
            s.calm_since = None;
            false
        } else {
            let since = *s.calm_since.get_or_insert(now);
            now.duration_since(since).as_millis() as u64 >= p.calm_ms
        };
        let live: Vec<Arc<HeapRec>> = {
            let mut registry = REGISTRY
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let map = registry.get_or_insert_with(HashMap::new);
            map.retain(|_, w| w.strong_count() > 0);
            map.values().filter_map(Weak::upgrade).collect()
        };
        let mut set: Vec<(&ID3D12Heap, D3D12_RESIDENCY_PRIORITY)> = Vec::new();
        for rec in &live {
            let last = rec.last.load(Relaxed);
            let pinned = rec.pinned.load(Relaxed);
            let cold = last != 0 && crate::host::long_ago(last, p.cold_ms, COLD_FRAMES);
            let very_cold = last != 0 && crate::host::long_ago(last, p.min_ms, COLD_FRAMES);
            let cur = rec.prio.load(Relaxed);
            let want = if restore {
                P_NORMAL
            } else {
                wanted(pressing, pinned, cold, very_cold)
            };
            // Lower here; raise only at calm (a use raises at once, in `used`).
            if (want > cur || (restore && cur != P_NORMAL))
                && rec
                    .prio
                    .compare_exchange(cur, want, Relaxed, Relaxed)
                    .is_ok()
            {
                set.push((&rec.heap, prio_of(want)));
                N[if restore { 4 } else { 0 }].fetch_add(1, Relaxed);
            }
        }
        changed = set.len();
        if !set.is_empty()
            && let Some(host) = crate::host::host_if_initialized()
        {
            set_heaps(&host.device, &set);
        }
        for rec in &live {
            let i = if rec.pinned.load(Relaxed) {
                3
            } else {
                rec.prio.load(Relaxed) as usize
            };
            by[i][0] += 1;
            by[i][1] += rec.bytes;
        }
    }
    if s.last_line
        .is_some_and(|t| now.duration_since(t).as_millis() < p.log_ms as u128)
    {
        return;
    }
    s.last_line = Some(now);
    drop(s);
    let mb = |b: u64| b / MB;
    tracing::info!(
        "fork stream: card's own in use {} MB of a budget of {} MB (over by {} MB); tiles heaps {} ({} MB) at {}; \
         streamed heaps tracked (CLANCY_FORK_STREAM_COLD {}{}): NORMAL {} ({} MB), LOW {} ({} MB), MINIMUM {} ({} MB), \
         pinned {} ({} MB); changed now {}; lowered {}, raised at a use {}, restored {}; calls {} ok, {} failed",
        mb(used),
        mb(budget),
        mb(used.saturating_sub(budget)),
        TILES[0].load(Relaxed),
        mb(TILES[1].load(Relaxed)),
        if crate::forkfree::hot() {
            "high (liberador's hot switch)"
        } else {
            tiles.name()
        },
        if p.on { "on" } else { "off" },
        if p.on && !ALIVE.load(Relaxed) {
            ", calls off after a refusal or failure"
        } else {
            ""
        },
        by[0][0],
        mb(by[0][1]),
        by[1][0],
        mb(by[1][1]),
        by[2][0],
        mb(by[2][1]),
        by[3][0],
        mb(by[3][1]),
        changed,
        N[0].load(Relaxed),
        N[1].load(Relaxed),
        N[4].load(Relaxed),
        N[2].load(Relaxed),
        N[3].load(Relaxed),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_priority_is_upstreams_low_unless_asked() {
        assert_eq!(parse_tiles(None), TilesPrio::High);
        assert_eq!(parse_tiles(Some("")), TilesPrio::High);
        assert_eq!(parse_tiles(Some("0")), TilesPrio::Low);
        assert_eq!(parse_tiles(Some(" LOW ")), TilesPrio::Low);
        assert_eq!(parse_tiles(Some("upstream")), TilesPrio::Low);
        assert_eq!(parse_tiles(Some("bogus")), TilesPrio::High);
        assert_eq!(parse_tiles(Some(" Normal ")), TilesPrio::Normal);
        assert_eq!(parse_tiles(Some("elevated")), TilesPrio::Elevated);
        assert_eq!(parse_tiles(Some("HIGH")), TilesPrio::High);
        assert_eq!(parse_tiles(Some("1")), TilesPrio::High);
    }

    #[test]
    fn a_heap_is_lowered_only_when_pressing_unpinned_and_cold() {
        assert_eq!(wanted(false, false, true, true), P_NORMAL);
        assert_eq!(wanted(true, true, true, true), P_NORMAL);
        assert_eq!(wanted(true, false, false, false), P_NORMAL);
        assert_eq!(wanted(true, false, true, false), P_LOW);
        assert_eq!(wanted(true, false, true, true), P_MIN);
    }

    #[test]
    fn the_priorities_set_here_are_admissible_for_a_heap() {
        for p in [P_NORMAL, P_LOW, P_MIN] {
            assert!(
                crate::forkfree::admissible(
                    crate::forkfree::ObjKind::Heap,
                    prio_of(p).0 as u32,
                    true
                )
                .is_ok()
            );
        }
    }
}
