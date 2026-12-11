//! [fork] VRAM governor for 8 GB cards (`CLANCY_FORK_VRAM=1`; off by default: with it off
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
//! Residency priorities (render targets high, streamed textures normal, staging low) are
//! already set by `crate::residency`; nothing is evicted by hand here.
//!
//! It goes back up one level at a time once the use stays `CLANCY_FORK_VRAM_HYST_MB` under
//! the target for `CLANCY_FORK_VRAM_UP_S` seconds; a level that comes back down soon after
//! going up doubles that wait (at most 10 min). A line `fork vram:` every
//! `CLANCY_FORK_VRAM_LOG_S` seconds (default 5).

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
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
        let on = std::env::var("CLANCY_FORK_VRAM").is_ok_and(|v| {
            let v = v.trim();
            v == "1" || v.eq_ignore_ascii_case("on") || v.eq_ignore_ascii_case("true") || v.eq_ignore_ascii_case("yes")
        });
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

#[cfg(test)]
mod tests {
    use super::*;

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
