//! [fork] Liberador de VRAM (`CLANCY_FORK_LIBERADOR=1`; off by default: with it off nothing
//! here runs, no texture is noted and no priority changes).
//!
//! Why (play.log of a 108 min run on an 8 GB card): the card's own use sat ~900 MB over the
//! system's budget the whole run, and the system (WDDM's video memory manager) chose by itself
//! what went to the PC's memory; the GPU time of the same draws grew 12.7 -> 16.9 ms and the
//! wait for the GPU 6.8 -> 17.2 ms. The system picks what to move by residency priority, and
//! among equals by its own rule: this module makes the layer choose instead, with what it
//! already knows of what each frame uses.
//!
//! What was already there (reused, not duplicated):
//! - `crate::residency`: priorities set once at creation (render targets and depth HIGH, UAV
//!   textures and fed/CVV buffers elevated, card heaps of placed buffers HIGH, the alias pool's
//!   heaps HIGH, staging LOW; read-only textures left at NORMAL).
//! - `crate::host::moment` / `note_used` / `long_ago`: the layer's clock of last use (frames and
//!   tenths of a second), which `crate::shadow` keeps for its copies of title memory.
//! - `crate::host::HostList::uses`: every texture a draw reads or writes, every copy source and
//!   every target goes through it once per list, as recorded.
//!
//! What this adds, each part behind the switch:
//! 1. **Use per texture**: `HostList::uses` notes the moment on the texture's host copy
//!    (`crate::resource::HostTexture::fork_note_use`), and a texture of the title's own memory
//!    (committed, read-only: not a target, depth or UAV texture, and not in the alias pool's
//!    heap) is registered here the first time it is used.
//! 2. **Cold first**: while the card's use is over the budget less
//!    `CLANCY_FORK_LIBERADOR_MARGIN_MB` (default 128), a registered texture not used for
//!    `CLANCY_FORK_LIBERADOR_COLD_S` seconds (default 20) goes to `LOW`, and one not used for
//!    `CLANCY_FORK_LIBERADOR_MIN_S` (default 120) to `MINIMUM`, so the system moves those and
//!    not what every frame reads. A texture used again goes back to `NORMAL` on the recording
//!    thread at that use, before its list is submitted. Once the use has stayed
//!    `CLANCY_FORK_LIBERADOR_HYST_MB` (256) under the line for `CLANCY_FORK_LIBERADOR_CALM_S`
//!    (60) s, every texture goes back to `NORMAL`. Hot things go up: the tiles heaps of reserved
//!    buffers (`crate::heaps` `Kind::CardTiles`, LOW before: geometry and ray tracing's memory
//!    read every frame) and the shader-visible view heaps are made HIGH
//!    (`CLANCY_FORK_LIBERADOR_HOT`, default on with the switch).
//!    Nothing is evicted by hand (`Evict`/`MakeResident`): shaders reach views through the
//!    whole view heap by index, so the layer cannot know before a submission every texture it
//!    reads; an evicted texture read by the card removes the device. Priorities only order what
//!    the system moves; a texture moved is still read (slower) where the card finds it.
//! 3. **Governor without the pool**: with this switch the VRAM governor (`crate::forkvram`) never
//!    lowers the title's streaming pool budget nor its texture detail (`crate::pager`
//!    `fork_set_pool` refuses any value but 0); what it does is let go of the layer's kept mip
//!    textures (`crate::mips`: levels the title released, a cache), with hysteresis.
//! 4. **Holes**: heaps of the layer's placed buffers under 10% in use are counted in the line;
//!    nothing is moved out of them (their buffers' GPU addresses are in the title's and the
//!    layer's structures and in ray tracing's prebuilt structures: a move would need every
//!    reference rewritten).
//!
//! A line `fork liberador:` every `CLANCY_FORK_LIBERADOR_LOG_S` seconds (default 5).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESIDENCY_PRIORITY, D3D12_RESIDENCY_PRIORITY_LOW, D3D12_RESIDENCY_PRIORITY_MINIMUM,
    D3D12_RESIDENCY_PRIORITY_NORMAL, ID3D12Device, ID3D12Device1, ID3D12Pageable,
};
use windows::core::Interface;

use crate::resource::HostTexture;

const MB: u64 = 1 << 20;

/// The least frames a cold texture's last use lies back (`crate::host::long_ago` asks both).
const COLD_FRAMES: u64 = 30;

/// A texture's priority as set here (`HostTexture::fork_prio`): 0 the system's `NORMAL`.
pub(crate) const PRIO_NORMAL: u8 = 0;
pub(crate) const PRIO_LOW: u8 = 1;
pub(crate) const PRIO_MIN: u8 = 2;

struct Params {
    on: bool,
    margin: u64,
    hyst: u64,
    cold_ms: u64,
    min_ms: u64,
    calm_ms: u64,
    batch: usize,
    hot: bool,
    shed: bool,
    log_s: u64,
}

fn env_u64(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(default)
}

fn env_on(name: &str) -> Option<bool> {
    std::env::var(name).ok().map(|v| {
        let v = v.trim();
        v == "1"
            || v.eq_ignore_ascii_case("on")
            || v.eq_ignore_ascii_case("true")
            || v.eq_ignore_ascii_case("yes")
    })
}

fn params() -> &'static Params {
    static P: OnceLock<Params> = OnceLock::new();
    P.get_or_init(|| {
        let on = env_on("CLANCY_FORK_LIBERADOR").unwrap_or(false);
        let cold_s = env_u64("CLANCY_FORK_LIBERADOR_COLD_S", 20).max(2);
        let p = Params {
            on,
            margin: env_u64("CLANCY_FORK_LIBERADOR_MARGIN_MB", 128) * MB,
            hyst: env_u64("CLANCY_FORK_LIBERADOR_HYST_MB", 256) * MB,
            cold_ms: cold_s * 1000,
            min_ms: env_u64("CLANCY_FORK_LIBERADOR_MIN_S", 120).max(cold_s) * 1000,
            calm_ms: env_u64("CLANCY_FORK_LIBERADOR_CALM_S", 60).max(5) * 1000,
            batch: env_u64("CLANCY_FORK_LIBERADOR_BATCH", 4096).clamp(64, 65536) as usize,
            hot: on && env_on("CLANCY_FORK_LIBERADOR_HOT").unwrap_or(true),
            shed: on && env_on("CLANCY_FORK_LIBERADOR_SHED").unwrap_or(true),
            log_s: env_u64("CLANCY_FORK_LIBERADOR_LOG_S", 5).max(1),
        };
        if on {
            tracing::info!(
                margin_mb = p.margin / MB,
                hyst_mb = p.hyst / MB,
                cold_s = p.cold_ms / 1000,
                min_s = p.min_ms / 1000,
                calm_s = p.calm_ms / 1000,
                batch = p.batch,
                hot = p.hot,
                shed = p.shed,
                "fork liberador: on (CLANCY_FORK_LIBERADOR=1): cold textures' residency priority lowered over the budget, \
                 hot heaps raised, the title's streaming budget never lowered"
            );
        }
        p
    })
}

/// Whether the liberador is on (`CLANCY_FORK_LIBERADOR=1`).
#[inline]
pub(crate) fn on() -> bool {
    params().on
}

/// Whether hot heaps (tiles heaps, view heaps) are raised to `HIGH` (`CLANCY_FORK_LIBERADOR_HOT`,
/// default on with the liberador).
#[inline]
pub(crate) fn hot() -> bool {
    params().hot
}

/// Textures used once, waiting to be taken into the registry at the next look (kept apart so a
/// recording thread never waits for a look).
static PENDING: Mutex<Vec<Weak<HostTexture>>> = Mutex::new(Vec::new());
/// Textures registered, looked at every line.
static REG: Mutex<Vec<Weak<HostTexture>>> = Mutex::new(Vec::new());

/// Counters: [0] priority calls that took, [1] failed, [2] textures sent back to NORMAL at a use,
/// [3] lowered to LOW, [4] lowered to MINIMUM, [5] hot heaps raised, [6] pool budgets refused
/// (`crate::pager::fork_set_pool`), [7] shed switches.
static N: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
/// Cleared once the runtime says it has no `SetResidencyPriority`.
static SUPPORTED: AtomicBool = AtomicBool::new(true);

/// `HostList::uses` named `copy` (only with the liberador on): its use noted, its priority
/// back to `NORMAL` if it was lowered, and its first use registers it.
pub(crate) fn used(copy: &Arc<HostTexture>) {
    if !on() {
        return;
    }
    let first = copy.fork_note_use();
    if !copy.fork_candidate() {
        return;
    }
    if first {
        PENDING
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Arc::downgrade(copy));
    }
    if copy.fork_prio() != PRIO_NORMAL && copy.fork_set_prio(PRIO_NORMAL) != PRIO_NORMAL {
        N[2].fetch_add(1, Relaxed);
        if let Some(host) = crate::host::host_if_initialized()
            && let Ok(p) = copy.texture.cast::<ID3D12Pageable>()
        {
            set_many(&host.device, &[Some(p)], &[D3D12_RESIDENCY_PRIORITY_NORMAL]);
        }
    }
}

/// A pageable the layer knows is used every frame (a view heap, a tiles heap): raised to `HIGH`
/// with the liberador's hot switch.
pub(crate) fn hot_made(device: &ID3D12Device, pageable: &impl Interface) {
    if !hot() {
        return;
    }
    if let Ok(p) = pageable.cast::<ID3D12Pageable>() {
        let high = crate::residency::Priority::Critical.raw();
        if set_many(device, &[Some(p)], &[high]) {
            N[5].fetch_add(1, Relaxed);
        }
    }
}

/// [`crate::pager::fork_set_pool`] was asked to lower the title's pool budget while the
/// liberador is on: refused, counted.
pub(crate) fn pool_refused() {
    N[6].fetch_add(1, Relaxed);
}

/// One `SetResidencyPriority` call for a batch; false if it did not take.
fn set_many(
    device: &ID3D12Device,
    objects: &[Option<ID3D12Pageable>],
    prios: &[D3D12_RESIDENCY_PRIORITY],
) -> bool {
    if objects.is_empty() || !SUPPORTED.load(Relaxed) {
        return false;
    }
    let Ok(device1) = device.cast::<ID3D12Device1>() else {
        SUPPORTED.store(false, Relaxed);
        return false;
    };
    // SAFETY: both arrays are of `objects.len()` entries, every object a live pageable held
    // by the caller for the call.
    let r = unsafe {
        device1.SetResidencyPriority(objects.len() as u32, objects.as_ptr(), prios.as_ptr())
    };
    match r {
        Ok(()) => {
            N[0].fetch_add(objects.len() as u64, Relaxed);
            true
        }
        Err(e) => {
            N[1].fetch_add(objects.len() as u64, Relaxed);
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Relaxed) {
                tracing::warn!(error = %e, n = objects.len(), "fork liberador: SetResidencyPriority failed (said once; counted)");
            }
            false
        }
    }
}

/// What priority a texture last used at `moment` is to have: `pressing` while the use is over
/// the line (with hysteresis).
fn wanted(pressing: bool, cold: bool, very_cold: bool) -> u8 {
    if !pressing {
        PRIO_NORMAL
    } else if very_cold {
        PRIO_MIN
    } else if cold {
        PRIO_LOW
    } else {
        PRIO_NORMAL
    }
}

/// The hysteresis of the pressure: on past `line`; off once `used` has stayed `hyst` under it
/// for `calm_ms`; in between it holds (and calm starts over). The new state and calm start.
fn press_decide(
    on: bool,
    used: u64,
    line: u64,
    hyst: u64,
    calm_since: u64,
    now: u64,
    calm_ms: u64,
) -> (bool, u64) {
    if used > line {
        return (true, 0);
    }
    if used.saturating_add(hyst) >= line {
        return (on, 0);
    }
    if calm_since == 0 {
        return (on, now.max(1));
    }
    if now.saturating_sub(calm_since) >= calm_ms {
        (false, calm_since)
    } else {
        (on, calm_since)
    }
}

struct State {
    pressing: bool,
    calm_since: u64,
    shed: bool,
    last_log: Option<Instant>,
}

static STATE: Mutex<State> = Mutex::new(State {
    pressing: false,
    calm_since: 0,
    shed: false,
    last_log: None,
});

/// One look, with the system's figures of the card's own memory (`used`, `budget`, bytes),
/// with every frame line (`crate::forkvram::tick`, about every 5 s). Whether the layer's kept
/// mip textures are to be let go (the governor's only lever with the liberador on).
pub(crate) fn tick(used: u64, budget: u64) -> bool {
    let p = params();
    if !p.on || budget == 0 {
        return false;
    }
    let now = crate::host::now_ms();
    let line = budget.saturating_sub(p.margin);
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let (pressing, calm) =
        press_decide(s.pressing, used, line, p.hyst, s.calm_since, now, p.calm_ms);
    s.pressing = pressing;
    s.calm_since = calm;
    let shed = p.shed && pressing;
    if shed != s.shed {
        N[7].fetch_add(1, Relaxed);
        s.shed = shed;
    }

    // The registry: new ones in, gone ones out, each texture's wanted priority.
    let mut reg = REG.lock().unwrap_or_else(|e| e.into_inner());
    reg.append(&mut PENDING.lock().unwrap_or_else(|e| e.into_inner()));
    reg.retain(|w| w.strong_count() > 0);
    // MB by state after this look: [normal, low, min], hot (used within cold_s), and how many.
    let mut bytes = [0u64; 3];
    let mut hot_bytes = 0u64;
    let mut changes: Vec<(Arc<HostTexture>, u8)> = Vec::new();
    for w in reg.iter() {
        let Some(t) = w.upgrade() else { continue };
        let at = t.fork_used_moment();
        let cold = crate::host::long_ago(at, p.cold_ms, COLD_FRAMES);
        let very_cold = cold && crate::host::long_ago(at, p.min_ms, COLD_FRAMES);
        if !cold {
            hot_bytes += t.fork_bytes();
        }
        let want = wanted(pressing, cold, very_cold);
        let have = t.fork_prio();
        let pushed = want != have && changes.len() < p.batch;
        if pushed {
            changes.push((t.clone(), want));
        }
        let state = if pushed { want } else { have };
        bytes[usize::from(state.min(2))] += t.fork_bytes();
    }
    let tracked = reg.len();
    drop(reg);
    drop(s);

    if !changes.is_empty()
        && let Some(host) = crate::host::host_if_initialized()
    {
        let mut objects = Vec::with_capacity(changes.len());
        let mut prios = Vec::with_capacity(changes.len());
        let mut set = Vec::with_capacity(changes.len());
        for (t, want) in &changes {
            if let Ok(pg) = t.texture.cast::<ID3D12Pageable>() {
                objects.push(Some(pg));
                prios.push(match *want {
                    PRIO_MIN => D3D12_RESIDENCY_PRIORITY_MINIMUM,
                    PRIO_LOW => D3D12_RESIDENCY_PRIORITY_LOW,
                    _ => D3D12_RESIDENCY_PRIORITY_NORMAL,
                });
                set.push((t, *want));
            }
        }
        if set_many(&host.device, &objects, &prios) {
            for (t, want) in set {
                // A use between the look and this call raised it already (`used`): a lowering
                // that raced one is put back just below.
                t.fork_set_prio(want);
                match want {
                    PRIO_LOW => N[3].fetch_add(1, Relaxed),
                    PRIO_MIN => N[4].fetch_add(1, Relaxed),
                    _ => 0,
                };
                if want != PRIO_NORMAL
                    && !crate::host::long_ago(t.fork_used_moment(), p.cold_ms, COLD_FRAMES)
                {
                    t.fork_set_prio(PRIO_NORMAL);
                    if let Ok(pg) = t.texture.cast::<ID3D12Pageable>() {
                        set_many(
                            &host.device,
                            &[Some(pg)],
                            &[D3D12_RESIDENCY_PRIORITY_NORMAL],
                        );
                    }
                }
            }
        }
    }

    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if s.last_log.is_some_and(|t| t.elapsed().as_secs() < p.log_s) {
        return shed;
    }
    s.last_log = Some(Instant::now());
    drop(s);
    let (sparse_n, sparse_size, sparse_used) = crate::heaps::fork_sparse();
    tracing::info!(
        "fork liberador: card's own in use {} MB of a budget of {} MB ({} MB over; line {} MB, {}); textures tracked {} \
         ({} MB): used within {} s {} MB, NORMAL {} MB, LOW {} MB, MINIMUM {} MB; changed this look {}; back to NORMAL at a use {}, \
         lowered to LOW {}, to MINIMUM {} (since the start); priority calls {} ok {} failed; hot heaps raised {}; kept mips {} MB \
         (letting go: {}, switches {}); title's pool budget lowerings refused {}; heaps of placed buffers under 10% in use: {} \
         ({} MB, {} MB in use, nothing moved)",
        used / MB,
        budget / MB,
        used.saturating_sub(budget) / MB,
        line / MB,
        if pressing { "pressing" } else { "calm" },
        tracked,
        (bytes[0] + bytes[1] + bytes[2]) / MB,
        p.cold_ms / 1000,
        hot_bytes / MB,
        bytes[0] / MB,
        bytes[1] / MB,
        bytes[2] / MB,
        changes.len(),
        N[2].load(Relaxed),
        N[3].load(Relaxed),
        N[4].load(Relaxed),
        N[0].load(Relaxed),
        N[1].load(Relaxed),
        N[5].load(Relaxed),
        crate::mips::kept_bytes() / MB,
        if shed { "yes" } else { "no" },
        N[7].load(Relaxed),
        N[6].load(Relaxed),
        sparse_n,
        sparse_size / MB,
        sparse_used / MB,
    );
    shed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pressure_starts_past_the_line_and_ends_after_a_calm_stretch() {
        let (line, h, calm) = (6600 * MB, 256 * MB, 60_000);
        assert_eq!(
            press_decide(false, 6700 * MB, line, h, 0, 1_000, calm),
            (true, 0)
        );
        assert_eq!(
            press_decide(true, 6500 * MB, line, h, 5_000, 6_000, calm),
            (true, 0)
        );
        assert_eq!(
            press_decide(true, 6000 * MB, line, h, 0, 10_000, calm),
            (true, 10_000)
        );
        assert_eq!(
            press_decide(true, 6000 * MB, line, h, 10_000, 69_999, calm),
            (true, 10_000)
        );
        assert_eq!(
            press_decide(true, 6000 * MB, line, h, 10_000, 70_000, calm),
            (false, 10_000)
        );
        assert_eq!(
            press_decide(false, 6000 * MB, line, h, 10_000, 90_000, calm),
            (false, 10_000)
        );
    }

    #[test]
    fn only_cold_textures_are_lowered_and_only_while_pressing() {
        assert_eq!(wanted(false, true, true), PRIO_NORMAL);
        assert_eq!(wanted(true, false, false), PRIO_NORMAL);
        assert_eq!(wanted(true, true, false), PRIO_LOW);
        assert_eq!(wanted(true, true, true), PRIO_MIN);
    }

    #[test]
    fn priorities_are_ordered() {
        assert!(D3D12_RESIDENCY_PRIORITY_MINIMUM.0 as u32 <= D3D12_RESIDENCY_PRIORITY_LOW.0 as u32);
        assert!(D3D12_RESIDENCY_PRIORITY_LOW.0 as u32 <= D3D12_RESIDENCY_PRIORITY_NORMAL.0 as u32);
        assert!(
            D3D12_RESIDENCY_PRIORITY_NORMAL.0 as u32
                <= crate::residency::Priority::Critical.raw().0 as u32
        );
    }
}
