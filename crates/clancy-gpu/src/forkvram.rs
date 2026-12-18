//! [fork] VRAM governor for 8 GB cards (`CLANCY_FORK_VRAM=1`). **No-op since 2.5.0** (Clancy
//! 1.9.0's streaming pressure and elastic pool do it: `params`); what follows is what it did.
//! (Was off by default: with it off
//! nothing here runs and every value it hands out is the neutral one).
//!
//! Keeps the card's own memory in use (the system's count, the frame line's "card memory"
//! line) under the system's budget less a margin, stepping one level at a time with
//! hysteresis, in this order:
//! 1. streamed textures one more level below the title's choice (what `texture_detail` does,
//!    `crate::cardmem::texture_drop`), up to `CLANCY_FORK_VRAM_MAX_DROP` (default 2) levels;
//! 2. the title's streaming pool budget and its category budgets (`crate::pager`) lowered by
//!    `CLANCY_FORK_VRAM_POOL_STEP_MB` a level, never under `CLANCY_FORK_VRAM_FLOOR_MB`
//!    (default 2300: the launcher refuses under 2000 because the title stops itself on a
//!    starved pool; 2300 is the automatic budget of 6 GB cards);
//! 3. from level 1 on, the layer's kept mip textures (a cache) are not kept (`crate::mips`).
//!
//! With `CLANCY_FORK_LIBERADOR=1` none of the ladder above runs: `crate::forkfree` decides
//! (step 3 alone, with hysteresis), and the pool budget is never lowered.
//!
//! Residency priorities (render targets high, streamed textures normal, staging low) are
//! already set by `crate::residency`; nothing is evicted by hand here.
//!
//! It goes back up one level at a time once the use stays `CLANCY_FORK_VRAM_HYST_MB` under
//! the target for `CLANCY_FORK_VRAM_UP_S` seconds; a level that comes back down soon after
//! going up doubles that wait (at most 10 min). A line `fork vram:` every
//! `CLANCY_FORK_VRAM_LOG_S` seconds (default 5).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

const MB: u64 = 1 << 20;

struct Params {
    on: bool,
    margin: u64,
    hyst: u64,
    down_s: u64,
    up_s: u64,
    floor: u64,
    step: u64,
    max_drop: u32,
    log_s: u64,
}

fn env_u64(name: &str, default: u64) -> u64 {
    std::env::var(name).ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(default)
}

fn params() -> &'static Params {
    static P: OnceLock<Params> = OnceLock::new();
    P.get_or_init(|| {
        let asked = std::env::var("CLANCY_FORK_VRAM").is_ok_and(|v| {
            let v = v.trim();
            v == "1" || v.eq_ignore_ascii_case("on") || v.eq_ignore_ascii_case("true") || v.eq_ignore_ascii_case("yes")
        });
        // [2.5.0] A documented no-op on Clancy 1.9.0: upstream's streaming pressure (on by
        // default under 10 GB, every band past the budget: ceb155c, 82211d0, 36b96fe) and its
        // elastic pool budget do what the governor did (textures thinned, the title's pool
        // held), from the same figures; two loops on the same budget would fight. The switch is
        // `CLANCY_STREAM_PRESSURE` (FORK.md). The `fork vram2:` line and the leads' ticks
        // (`tick`) go on.
        if asked {
            tracing::warn!(
                "fork vram: CLANCY_FORK_VRAM is a no-op since larp-leapfrog 2.5.0 (Clancy 1.9.0's streaming pressure \
                 and elastic pool do it; CLANCY_STREAM_PRESSURE=0/1)"
            );
        }
        let on = false;
        let p = Params {
            on,
            margin: env_u64("CLANCY_FORK_VRAM_MARGIN_MB", 300) * MB,
            hyst: env_u64("CLANCY_FORK_VRAM_HYST_MB", 250) * MB,
            down_s: env_u64("CLANCY_FORK_VRAM_DOWN_S", 10),
            up_s: env_u64("CLANCY_FORK_VRAM_UP_S", 30).max(5),
            floor: env_u64("CLANCY_FORK_VRAM_FLOOR_MB", 2300).max(2000) * MB,
            step: env_u64("CLANCY_FORK_VRAM_POOL_STEP_MB", 250).max(64) * MB,
            max_drop: env_u64("CLANCY_FORK_VRAM_MAX_DROP", 2).min(3) as u32,
            log_s: env_u64("CLANCY_FORK_VRAM_LOG_S", 5).max(1),
        };
        if on {
            tracing::info!(
                margin_mb = p.margin / MB,
                hyst_mb = p.hyst / MB,
                down_s = p.down_s,
                up_s = p.up_s,
                floor_mb = p.floor / MB,
                step_mb = p.step / MB,
                max_drop = p.max_drop,
                "fork vram: governor on (CLANCY_FORK_VRAM=1)"
            );
        }
        p
    })
}

/// Levels below the title's choice the governor asks streamed textures for (0: none);
/// `crate::cardmem::texture_drop` takes the larger of it and the player's.
static DROP: AtomicU32 = AtomicU32::new(0);
/// Whether the layer's caches are to be let go (`crate::mips` keeps no mip textures).
static SHED: AtomicBool = AtomicBool::new(false);

pub(crate) fn texture_drop_floor() -> u32 {
    DROP.load(Relaxed)
}

pub(crate) fn shed_caches() -> bool {
    SHED.load(Relaxed)
}

struct State {
    level: u32,
    last_change: Option<Instant>,
    last_up: Option<Instant>,
    last_log: Option<Instant>,
    up_wait: u64,
    /// The use when the current stretch over the target began (level 0 -> 1).
    start_used: u64,
    steps_down: u64,
    steps_up: u64,
}

static STATE: Mutex<State> = Mutex::new(State {
    level: 0,
    last_change: None,
    last_up: None,
    last_log: None,
    up_wait: 0,
    start_used: 0,
    steps_down: 0,
    steps_up: 0,
});

/// Levels of texture drop the governor may add over the player's `user`.
fn drop_steps(user: u32, max_drop: u32) -> u32 {
    max_drop.saturating_sub(user)
}

/// Pool steps from `base` down to `floor` (0 where no pool budget was lowered at the start:
/// cards of 10 GB or more, where the title's own stands).
fn pool_steps(base: u64, floor: u64, step: u64) -> u32 {
    if base == 0 || base <= floor || step == 0 {
        return 0;
    }
    (base - floor).div_ceil(step) as u32
}

/// What `level` applies: the governor's texture drop (0: none) and the pool budget (0: the
/// starting one).
fn plan(level: u32, user: u32, max_drop: u32, base: u64, floor: u64, step: u64) -> (u32, u64) {
    if level == 0 {
        return (0, 0);
    }
    let d = drop_steps(user, max_drop);
    if level <= d {
        return (user + level, 0);
    }
    let k = u64::from(level - d);
    let drop = if d > 0 { max_drop } else { 0 };
    if pool_steps(base, floor, step) == 0 {
        return (drop, 0);
    }
    let pool = base.saturating_sub(k * step).max(floor) & !0xFFFF;
    (drop, pool)
}

/// One look, with the system's figures of the card's own memory (`used`, `budget`, bytes);
/// called with every frame line (about every 5 s, `crate::host`).
pub(crate) fn tick(used: u64, budget: u64) {
    vram2_line(used, budget);
    // [fork] The budget guard (`CLANCY_FORK_BUDGET_GUARD=1`, `crate::forkguard`): its own switch.
    crate::forkguard::tick(used, budget);
    // [fork] Lead VRAM (`crate::forkstream`): its own switches, whatever the governor's.
    crate::forkstream::tick(used, budget);
    // [fork] With the liberador on (`crate::forkfree`), the governor only lets go of the layer's
    // kept mip textures, with the liberador's hysteresis: no texture drop over the player's, no
    // pool budget under the title's (the pool step below, `plan`, is what lowered it).
    if crate::forkfree::on() {
        let shed = crate::forkfree::tick(used, budget);
        DROP.store(0, Relaxed);
        crate::pager::fork_set_pool(0);
        SHED.store(shed, Relaxed);
        return;
    }
    let p = params();
    if !p.on || budget == 0 {
        return;
    }
    let mut s = STATE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if s.up_wait == 0 {
        s.up_wait = p.up_s;
    }
    let user = crate::cardmem::user_texture_drop();
    let base = crate::pager::fork_pool_base();
    let most = drop_steps(user, p.max_drop) + pool_steps(base, p.floor, p.step);
    let target = budget.saturating_sub(p.margin);
    let since = s.last_change.map_or(u64::MAX, |t| t.elapsed().as_secs());
    let mut what = "holds";
    if used > target {
        if s.level < most && since >= p.down_s {
            if s.level == 0 {
                s.start_used = used;
            }
            if s.last_up.is_some_and(|t| t.elapsed().as_secs() < 90) {
                s.up_wait = (s.up_wait * 2).min(600);
            }
            s.level += 1;
            s.steps_down += 1;
            s.last_change = Some(Instant::now());
            what = "down a level";
        } else if s.level >= most {
            what = "at its last level";
        } else {
            what = "over, waiting";
        }
    } else if used.saturating_add(p.hyst) < target {
        if s.level > 0 && since >= s.up_wait {
            s.level -= 1;
            s.steps_up += 1;
            let now = Instant::now();
            s.last_change = Some(now);
            s.last_up = Some(now);
            what = "up a level";
        } else if s.level > 0 {
            what = "room, waiting";
        } else if since >= 600 {
            s.up_wait = p.up_s;
        }
    }
    let (drop, pool) = plan(s.level, user, p.max_drop, base, p.floor, p.step);
    DROP.store(drop, Relaxed);
    crate::pager::fork_set_pool(pool);
    SHED.store(s.level > 0, Relaxed);

    let due = s.last_log.is_none_or(|t| t.elapsed().as_secs() >= p.log_s) || what.contains("level");
    if !due {
        return;
    }
    s.last_log = Some(Instant::now());
    let (pool_used, pool_budget) = crate::pager::fork_title_use().unwrap_or((0, 0));
    let freed = if s.level > 0 { s.start_used.saturating_sub(used) } else { 0 };
    tracing::info!(
        "fork vram: card's own in use {} MB of a budget of {} MB (target {} MB, margin {} MB); level {}/{} ({}); \
         streamed textures {} levels below the title's (player {}, governor {}, far-first pressure {}); title's pool in use {} MB of {} MB \
         (start {} MB, governor {}); kept mips {} MB{}; freed since this stretch began {} MB; steps down {} up {}, \
         wait to go up {} s",
        used / MB,
        budget / MB,
        target / MB,
        p.margin / MB,
        s.level,
        most,
        what,
        crate::cardmem::texture_drop(),
        user,
        drop,
        crate::cardmem::pressure_level(),
        pool_used / MB,
        pool_budget / MB,
        base / MB,
        if pool == 0 { "none".to_owned() } else { format!("{} MB", pool / MB) },
        crate::mips::kept_bytes() / MB,
        if s.level > 0 { " (not kept)" } else { "" },
        freed / MB,
        s.steps_down,
        s.steps_up,
        s.up_wait,
    );
}

// ---------------------------------------------------------------------------------------------
// [fork] Fase 2: card memory given back structurally, each behind its own switch, off by
// default, with a `fork vram2:` line (every `CLANCY_FORK_VRAM_LOG_S` s, default 5) when any is
// on:
// - `CLANCY_FORK_HEAP_SPLIT=1` (`crate::heaps::fork_split`): long-lived card buffers (ray
//   tracing's structures) in heaps of their own, pieces cut best fit;
// - `CLANCY_FORK_COPIES_PC=1` ([`copies_to_pc`]): while the card is past its target, buffer
//   objects' and taken buffers' copies (CPU-written) go to the PC's memory, write-combined,
//   instead of the card's.

struct Params2 {
    pc: bool,
    pc_most: u64,
    hyst: u64,
    calm_ms: u64,
    log_s: u64,
}

fn params2() -> &'static Params2 {
    static P: OnceLock<Params2> = OnceLock::new();
    P.get_or_init(|| {
        let p = Params2 {
            pc: std::env::var("CLANCY_FORK_COPIES_PC").is_ok_and(|v| v.trim() == "1"),
            pc_most: env_u64("CLANCY_FORK_COPIES_PC_MAX_KB", 1024).clamp(64, 64 << 10) << 10,
            hyst: env_u64("CLANCY_FORK_COPIES_PC_HYST_MB", 256) * MB,
            calm_ms: env_u64("CLANCY_FORK_COPIES_PC_CALM_S", 30).max(5) * 1000,
            log_s: env_u64("CLANCY_FORK_VRAM_LOG_S", 5).max(1),
        };
        if p.pc {
            tracing::info!(
                max_kb = p.pc_most >> 10,
                hyst_mb = p.hyst / MB,
                calm_s = p.calm_ms / 1000,
                "fork vram2: CPU-written copies made in the PC's memory while the card is past its target (CLANCY_FORK_COPIES_PC=1)"
            );
        }
        p
    })
}

/// Whether copies go to the PC's memory now (hysteresis, [`pc_decide`]), when it last began
/// to be calm (ms, `crate::host::now_ms`; 0: not calm), and its switches.
static PC_MODE: AtomicBool = AtomicBool::new(false);
static PC_CALM_SINCE: AtomicU64 = AtomicU64::new(0);
static PC_SWITCHES: AtomicU64 = AtomicU64::new(0);
/// Copies in the PC's memory: bytes alive, count alive, made, refused (no heap or buffer),
/// asks (once a frame each) and their bytes since the last line.
static PC: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];

/// One step of the hysteresis: on past `target`; off once `used` has stayed `hyst` under it
/// for `calm_ms`; in between it holds (and calm starts over). The new mode and calm start.
fn pc_decide(mode: bool, used: u64, target: u64, hyst: u64, calm_since: u64, now: u64, calm_ms: u64) -> (bool, u64) {
    if used > target {
        return (true, 0);
    }
    if used.saturating_add(hyst) >= target {
        return (mode, 0);
    }
    if calm_since == 0 {
        return (mode, now.max(1));
    }
    if now.saturating_sub(calm_since) >= calm_ms { (false, calm_since) } else { (mode, calm_since) }
}

/// Whether a CPU-written copy of `size` bytes is to be made in the PC's memory
/// (`CLANCY_FORK_COPIES_PC=1`, `CLANCY_FORK_COPIES_PC_MAX_KB`, default 1024): while the card's
/// use is past the layer's target (`crate::cardmem::Figures::target`), until it has stayed
/// `CLANCY_FORK_COPIES_PC_HYST_MB` (256) under it for `CLANCY_FORK_COPIES_PC_CALM_S` (30) s.
/// Copies made there stay there for their life (nothing moves a live copy).
pub(crate) fn copies_to_pc(size: u64) -> bool {
    let p = params2();
    if !p.pc || size > p.pc_most {
        return false;
    }
    let Some(f) = crate::cardmem::figures() else { return PC_MODE.load(Relaxed) };
    let was = PC_MODE.load(Relaxed);
    let (mode, calm) = pc_decide(
        was,
        f.used,
        f.target(),
        p.hyst,
        PC_CALM_SINCE.load(Relaxed),
        crate::host::now_ms(),
        p.calm_ms,
    );
    PC_CALM_SINCE.store(calm, Relaxed);
    if mode != was && PC_MODE.compare_exchange(was, mode, Relaxed, Relaxed).is_ok() {
        PC_SWITCHES.fetch_add(1, Relaxed);
    }
    mode
}

pub(crate) fn pc_copy_made(bytes: u64) {
    PC[0].fetch_add(bytes, Relaxed);
    PC[1].fetch_add(1, Relaxed);
    PC[2].fetch_add(1, Relaxed);
}

pub(crate) fn pc_copy_refused() {
    PC[3].fetch_add(1, Relaxed);
}

pub(crate) fn pc_copy_gone(bytes: u64) {
    PC[0].fetch_sub(bytes, Relaxed);
    PC[1].fetch_sub(1, Relaxed);
}

pub(crate) fn pc_copy_asked(bytes: u64) {
    PC[4].fetch_add(1, Relaxed);
    PC[5].fetch_add(bytes, Relaxed);
}

/// The `fork vram2:` line, with each frame line's figures (`tick`), when a fase 2 switch is on.
fn vram2_line(used: u64, budget: u64) {
    let p = params2();
    let split = crate::heaps::fork_split();
    if !p.pc && !split {
        return;
    }
    static LAST: Mutex<Option<(Instant, u64)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let frame = crate::frame::current();
    let frames = match *last {
        Some((t, _)) if t.elapsed().as_secs() < p.log_s => return,
        Some((_, f)) => frame.saturating_sub(f).max(1),
        None => 1,
    };
    *last = Some((Instant::now(), frame));
    drop(last);
    let ([short, tiles, long], long_released) = crate::heaps::fork_card_kinds();
    let free = short[1] + tiles[1] + long[1];
    let kind = |k: [u64; 4]| format!("{} heaps {} MB free ({} empty, largest hole {} MB)", k[0], k[1] / MB, k[2], k[3] / MB);
    let long_in_use = (long[0] * crate::heaps::fork_long_heap_bytes()).saturating_sub(long[1]);
    let asks = PC[4].swap(0, Relaxed);
    let asked = PC[5].swap(0, Relaxed);
    tracing::info!(
        "fork vram2: card's own in use {} MB of {} MB; placed-buffer heaps on the card (CLANCY_FORK_HEAP_SPLIT {}):          per-frame {}; tiles {}; long-lived {}; free in them {} MB; long-lived pieces kept out of the per-frame heaps          {} MB, long-lived heaps released {}; copies in the PC's memory (CLANCY_FORK_COPIES_PC {}, placing there now: {},          switches {}): {} MB alive in {} copies (card memory recovered), {} made, {} refused; asked per frame {:.1}          copies {:.2} MB (a floor of what shaders read of them over the bus)",
        used / MB,
        budget / MB,
        if split { "on" } else { "off" },
        kind(short),
        kind(tiles),
        kind(long),
        free / MB,
        long_in_use / MB,
        long_released,
        if p.pc { "on" } else { "off" },
        if PC_MODE.load(Relaxed) { "yes" } else { "no" },
        PC_SWITCHES.load(Relaxed),
        PC[0].load(Relaxed) / MB,
        PC[1].load(Relaxed),
        PC[2].load(Relaxed),
        PC[3].load(Relaxed),
        asks as f64 / frames as f64,
        asked as f64 / frames as f64 / MB as f64,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_go_to_the_pc_past_the_target_and_come_back_only_after_a_calm_stretch() {
        let (t, h, calm) = (6000 * MB, 256 * MB, 30_000);
        // Past the target: on, calm reset.
        assert_eq!(pc_decide(false, 6100 * MB, t, h, 0, 1_000, calm), (true, 0));
        // Under it but within the hysteresis: holds, calm reset.
        assert_eq!(pc_decide(true, 5900 * MB, t, h, 5_000, 6_000, calm), (true, 0));
        // Well under: calm starts, then holds until the calm stretch is over.
        assert_eq!(pc_decide(true, 5500 * MB, t, h, 0, 10_000, calm), (true, 10_000));
        assert_eq!(pc_decide(true, 5500 * MB, t, h, 10_000, 39_999, calm), (true, 10_000));
        assert_eq!(pc_decide(true, 5500 * MB, t, h, 10_000, 40_000, calm), (false, 10_000));
        // Off stays off while there is room.
        assert_eq!(pc_decide(false, 5500 * MB, t, h, 10_000, 90_000, calm), (false, 10_000));
    }

    #[test]
    fn the_ladder_drops_textures_first_then_the_pool_to_its_floor() {
        let (base, floor, step) = (2800 * MB, 2300 * MB, 250 * MB);
        // Player at full detail: two texture levels, then two pool steps.
        assert_eq!(drop_steps(0, 2) + pool_steps(base, floor, step), 4);
        assert_eq!(plan(0, 0, 2, base, floor, step), (0, 0));
        assert_eq!(plan(1, 0, 2, base, floor, step), (1, 0));
        assert_eq!(plan(2, 0, 2, base, floor, step), (2, 0));
        assert_eq!(plan(3, 0, 2, base, floor, step), (2, 2550 * MB));
        assert_eq!(plan(4, 0, 2, base, floor, step), (2, 2300 * MB));
        assert_eq!(plan(9, 0, 2, base, floor, step), (2, 2300 * MB));
        // Player already 2 levels down: the pool only.
        assert_eq!(plan(1, 2, 2, base, floor, step), (0, 2550 * MB));
        // No pool lowered at the start (large card): textures only.
        assert_eq!(pool_steps(0, floor, step), 0);
        assert_eq!(plan(3, 0, 2, 0, floor, step), (2, 0));
    }
}
