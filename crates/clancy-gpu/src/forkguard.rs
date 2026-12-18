//! [fork] The budget guard (`CLANCY_FORK_BUDGET_GUARD=1`, off by default; docs/GUARD.md).
//!
//! **What it is for.** A 2 h 24 min game on an 8 GB RX 6600 (2.5.0, 1080p FSR performance, the
//! session probe with VidMM's figures) held the card's own memory at 6.6-6.8 GB of a DXGI budget
//! of 7.07 GB for an hour with nothing demoted and a flat frame per draw; at minute ~74 the use
//! went past the budget, VidMM demoted 128 MB and each draw took 2-3 times as long; at minute 91
//! another step (+630 MB in a minute, 384-400 MB demoted), and the game stayed at 21-23 fps from
//! there. Between minutes 20 and 90 the streamed textures did not grow on average: the geometry
//! pieces did (~670 to ~950 MB), with the title's copies, the bind tables and ray tracing; the
//! crossings came with the streamed textures' swings (+300-400 MB in a minute) on top of that
//! higher floor. Upstream's means (the streaming pressure, the elastic pool, the kept mips'
//! trim, the compaction, the quiet spare heaps) all start at the layer's target (the budget less
//! a thirty-second, ~221 MB there) and the pressure stops at level 2 until the budget itself is
//! passed; once the use falls back under the target it lets go within seconds, and the use rides
//! the target.
//!
//! **What it does.** Every frame line (about 5 s, `crate::forkvram::tick`) the guard compares
//! the card's memory the process *asks* for (the system's count of the card's own memory in use
//! plus VidMM's demoted bytes, [`asked`]; the use alone where VidMM's counter is not known) with
//! the budget less `_MARGIN_MB` (256) and moves
//! one level at a time (at most one step per `_DOWN_S`, 10 s), with hysteresis: it comes down a
//! level only after `_UP_S` (60 s) with the asked bytes `_HYST_MB` (256) under that line, the wait
//! doubling when a level comes back soon after (at most 10 min). A growth of VidMM's demoted
//! bytes counts as over; demoted bytes that stay hold the level. The levels, each with the ones
//! before it:
//! 1. the layer's caches: no kept mip textures (`crate::mips`), the quiet spare card heaps let
//!    go (`crate::heaps::let_go_quiet_spares`), the streamed textures' heaps compacted as past
//!    the target (`crate::mips` `compact`);
//! 2. to 5. the streaming pressure's floor 1 to 4 (`_MAX`, 4 by default: floor 3) (`crate::cardmem::band_drop`): far streamed
//!    textures thinned first, the nearest last, by the title's own level choice, exactly as
//!    upstream does past the budget; and, in the world only, a cap on the title's pool budget
//!    (`crate::pager::fork_guard_pool`) lowered by `_POOL_STEP_MB` a look, never under the
//!    pool's use plus `_POOL_ROOM_MB` (256) nor under `_POOL_MIN_MB` (2300).
//!
//! **Why the asked bytes and not the use** (2.7.1). The 1440p session (play.log, minutes 60-80,
//! budget 6581 MB) had the use 50-370 MB *under* the budget for twenty minutes while VidMM went
//! on demoting (640 to 1305 MB): a guard on the use saw room and held; the asked bytes (use plus
//! demoted) were over the budget the whole time, and VidMM brings nothing back while they are.
//!
//! **Why the pool's cap does not hang the title** (the old governor did: its pool and category
//! budgets lowered while the world ran, the title asked for refused loads ~300 M times a minute in
//! the pause menu and stopped answering the pad): the title's category budgets, which its fit
//! sheds by, are never touched; the cap stands over the pool's use with room for the next
//! hand-outs, and a settle never takes the budget under the use (`crate::pager` `repaid`); the
//! first hand-out refused for the budget while the cap is set lets it go at once
//! (`crate::pager` `refuse`), so the title's retry finds the budget it had, and the cap stays off
//! for `_POOL_COOL_S` (120 s); out of the world (under 1000 draws a frame: menus, loads, the
//! pause) there is no cap. It holds the pool's growth between two looks; it sheds nothing.
//!
//! What can be given back safely is the streamed textures (by distance) and the layer's caches.
//! The geometry pieces cannot: they are the title's live buffers at fixed addresses
//! (`crate::pieces`); the line says their bytes against the chunks that hold them, to tell
//! growth of the title's demand from space the chunks hold past it.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

const MB: u64 = 1 << 20;

/// The guard's settings, read once (`CLANCY_FORK_BUDGET_GUARD*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Params {
    pub(crate) on: bool,
    /// Under the budget: the line the use is kept under.
    pub(crate) margin: u64,
    /// Under that line: the use a level comes down at.
    pub(crate) hyst: u64,
    /// The least time between two steps up, and the calm a step down needs (ms).
    pub(crate) down_ms: u64,
    pub(crate) up_ms: u64,
    /// The highest level (1 caches, 2-5 the pressure's floor 1-4).
    pub(crate) most: u32,
    /// The pool's cap: on, floor, step a look, room over the use, time off after a yield (ms).
    pub(crate) pool: bool,
    pub(crate) pool_min: u64,
    pub(crate) pool_step: u64,
    pub(crate) pool_room: u64,
    pub(crate) pool_cool_ms: u64,
    /// Between two `fork guard:` lines with no change (ms).
    pub(crate) log_ms: u64,
}

/// The highest level: caches, then the pressure's floor 1 to 4.
pub(crate) const MOST_LEVEL: u32 = 5;
/// The highest level by default: the pressure's floor 3 (far bands two levels down, the
/// nearest one); past the budget upstream's own pressure still goes to 4.
const DEFAULT_LEVEL: u32 = 4;
/// The longest wait before a step down (ms).
const LONGEST_UP_MS: u64 = 600_000;
/// A step up this soon after a step down doubles the wait for the next step down (ms).
const BOUNCE_MS: u64 = 90_000;

fn flag(v: Option<&str>) -> bool {
    v.map(str::trim).is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("on") || v.eq_ignore_ascii_case("true") || v.eq_ignore_ascii_case("yes"))
}

/// The settings from the variables' values (`get`: a name to its value).
pub(crate) fn params_from(get: impl Fn(&str) -> Option<String>) -> Params {
    let num = |name: &str, default: u64| get(name).and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(default);
    Params {
        on: flag(get("CLANCY_FORK_BUDGET_GUARD").as_deref()),
        margin: num("CLANCY_FORK_BUDGET_GUARD_MARGIN_MB", 256).clamp(64, 2048) * MB,
        hyst: num("CLANCY_FORK_BUDGET_GUARD_HYST_MB", 256).clamp(32, 2048) * MB,
        down_ms: num("CLANCY_FORK_BUDGET_GUARD_DOWN_S", 10).clamp(5, 600) * 1000,
        up_ms: num("CLANCY_FORK_BUDGET_GUARD_UP_S", 60).clamp(10, 600) * 1000,
        most: (num("CLANCY_FORK_BUDGET_GUARD_MAX", u64::from(DEFAULT_LEVEL)) as u32).clamp(1, MOST_LEVEL),
        pool: get("CLANCY_FORK_BUDGET_GUARD_POOL").is_none_or(|v| v.trim() != "0"),
        pool_min: num("CLANCY_FORK_BUDGET_GUARD_POOL_MIN_MB", 2300).max(2000) * MB,
        pool_step: num("CLANCY_FORK_BUDGET_GUARD_POOL_STEP_MB", 64).clamp(16, 512) * MB,
        pool_room: num("CLANCY_FORK_BUDGET_GUARD_POOL_ROOM_MB", 256).clamp(64, 2048) * MB,
        pool_cool_ms: num("CLANCY_FORK_BUDGET_GUARD_POOL_COOL_S", 120).clamp(10, 3600) * 1000,
        log_ms: num("CLANCY_FORK_BUDGET_GUARD_LOG_S", 10).clamp(5, 60) * 1000,
    }
}

fn params() -> &'static Params {
    static P: OnceLock<Params> = OnceLock::new();
    P.get_or_init(|| {
        let p = params_from(|name| std::env::var(name).ok());
        tracing::info!(
            on = p.on,
            margin_mb = p.margin / MB,
            hyst_mb = p.hyst / MB,
            down_s = p.down_ms / 1000,
            up_s = p.up_ms / 1000,
            most = p.most,
            pool = p.pool,
            pool_min_mb = p.pool_min / MB,
            pool_step_mb = p.pool_step / MB,
            pool_room_mb = p.pool_room / MB,
            "fork guard: CLANCY_FORK_BUDGET_GUARD (the card's memory asked, in use plus VidMM's demoted, kept under \
             the budget less the margin; the use alone where VidMM's counter is not known; docs/GUARD.md)"
        );
        p
    })
}

/// One look's figures for [`Ctl::step`].
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Input {
    pub(crate) now_ms: u64,
    /// The card's own memory in use and the budget, by the system's count.
    pub(crate) used: u64,
    pub(crate) budget: u64,
    /// VidMM's demoted bytes of the process now (`None`: not known).
    pub(crate) demoted: Option<u64>,
    /// The title's pool: the budget set at the start (0: none, the title's own), use, yields.
    pub(crate) pool_base: u64,
    pub(crate) pool_used: u64,
    pub(crate) pool_yields: u64,
    /// The world is drawn (1000 draws a frame or more): no menu, load or pause.
    pub(crate) world: bool,
}

/// What a look decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Output {
    pub(crate) level: u32,
    pub(crate) what: &'static str,
    /// The streaming pressure's floor (0 to 4).
    pub(crate) floor: u32,
    /// The caches let go (kept mips, quiet spare heaps, compaction).
    pub(crate) caches: bool,
    /// The cap on the title's pool budget (0: none).
    pub(crate) pool_cap: u64,
}

/// The guard's state between looks.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Ctl {
    pub(crate) level: u32,
    last_change: Option<u64>,
    last_down: Option<u64>,
    calm_since: Option<u64>,
    up_wait: u64,
    demoted: Option<u64>,
    pub(crate) pool_cap: u64,
    pool_off_until: u64,
    yields_seen: u64,
    pub(crate) ups: u64,
    pub(crate) downs: u64,
}

/// The card's memory the process asks for: the use plus VidMM's demoted bytes (`requested`,
/// as the session probe's `asked` column); the use alone where VidMM's counter is not known.
pub(crate) fn asked(used: u64, demoted: Option<u64>) -> u64 {
    used.saturating_add(demoted.unwrap_or(0))
}

/// Whether the asked bytes stand over the budget less the margin (the guard's and the
/// automatic purge's criterion, `crate::forkpurge`).
pub(crate) fn over_line(asked: u64, budget: u64, margin: u64) -> bool {
    budget != 0 && asked > budget.saturating_sub(margin)
}

/// The pressure's floor at guard `level`: none at 0 and 1 (caches only), then 1 to 4.
pub(crate) fn floor_of(level: u32) -> u32 {
    level.saturating_sub(1).min(crate::cardmem::MOST_PRESSURE)
}

/// The pool's cap after one look: `cap` now (0: none), lowered by `step` toward the floor (the
/// pool's `used` and `room` over it, at least `min`), which it follows up as the use grows;
/// 0 (none) where it would stand at or over `base`, the budget set at the start.
pub(crate) fn next_pool_cap(cap: u64, base: u64, used: u64, room: u64, min: u64, step: u64) -> u64 {
    if base == 0 {
        return 0;
    }
    let floor = used.saturating_add(room).max(min).next_multiple_of(64 << 10);
    let from = if cap == 0 { base } else { cap };
    let next = from.saturating_sub(step).max(floor);
    if next >= base { 0 } else { next }
}

impl Ctl {
    /// One look (every frame line, ~5 s).
    pub(crate) fn step(&mut self, p: &Params, i: Input) -> Output {
        if self.up_wait == 0 {
            self.up_wait = p.up_ms;
        }
        let line = i.budget.saturating_sub(p.margin);
        let asked = asked(i.used, i.demoted);
        let demoted_grew = match (self.demoted, i.demoted) {
            (Some(before), Some(now)) => now > before,
            (None, Some(now)) => now > 0,
            _ => false,
        };
        let demoted_held = i.demoted.is_some_and(|d| d > 0);
        self.demoted = i.demoted;
        let since = self.last_change.map_or(u64::MAX, |t| i.now_ms.saturating_sub(t));
        let mut what = "holds";
        if i.budget == 0 {
            what = "no budget";
        } else if asked > line || demoted_grew {
            self.calm_since = None;
            if self.level >= p.most {
                what = "over, at its last level";
            } else if since >= p.down_ms {
                if self.last_down.is_some_and(|t| i.now_ms.saturating_sub(t) < BOUNCE_MS) {
                    self.up_wait = (self.up_wait * 2).min(LONGEST_UP_MS);
                }
                self.level += 1;
                self.ups += 1;
                self.last_change = Some(i.now_ms);
                what = "up a level";
            } else {
                what = "over, waiting";
            }
        } else if asked.saturating_add(p.hyst) < line && !demoted_held {
            let calm = *self.calm_since.get_or_insert(i.now_ms);
            if self.level > 0 {
                if i.now_ms.saturating_sub(calm) >= self.up_wait && since >= self.up_wait {
                    self.level -= 1;
                    self.downs += 1;
                    self.last_change = Some(i.now_ms);
                    self.last_down = Some(i.now_ms);
                    self.calm_since = Some(i.now_ms);
                    what = "down a level";
                } else {
                    what = "room, waiting";
                }
            } else {
                what = "calm";
                if since >= LONGEST_UP_MS {
                    self.up_wait = p.up_ms;
                }
            }
        } else {
            self.calm_since = None;
        }
        // The pool's cap: let go at a yield (and kept off a while), out of the world, under
        // level 2, or with no budget set at the start.
        if i.pool_yields > self.yields_seen {
            self.yields_seen = i.pool_yields;
            self.pool_cap = 0;
            self.pool_off_until = i.now_ms.saturating_add(p.pool_cool_ms);
        }
        self.pool_cap = if !p.pool || self.level < 2 || !i.world || i.now_ms < self.pool_off_until {
            0
        } else {
            next_pool_cap(self.pool_cap, i.pool_base, i.pool_used, p.pool_room, p.pool_min, p.pool_step)
        };
        Output { level: self.level, what, floor: floor_of(self.level), caches: self.level >= 1, pool_cap: self.pool_cap }
    }
}

/// The pressure's floor and whether the caches go, as the last look left them (read by
/// `crate::cardmem`, `crate::mips`, `crate::heaps`).
/// [fork 2.8.0] VidMM's demoted bytes of the process as last read ([`demoted_recent`]; `u64::MAX`:
/// not known) and when (`crate::host::now_ms`; 0: never).
static DEMOTED_SEEN: AtomicU64 = AtomicU64::new(u64::MAX);
static DEMOTED_AT: AtomicU64 = AtomicU64::new(0);
/// How often [`demoted_recent`] asks VidMM again.
const DEMOTED_EVERY_MS: u64 = 1000;

/// [fork 2.8.0] VidMM's demoted bytes of the process (the local group's `Demoted[]` summed),
/// read again at most once a second whoever asks (one `D3DKMTQueryStatistics`): for the elastic
/// budget's check of the asked bytes (`crate::pager`), every frame. `None`: not known.
pub(crate) fn demoted_recent() -> Option<u64> {
    let now = crate::host::now_ms().max(1);
    let at = DEMOTED_AT.load(Relaxed);
    if (at == 0 || now >= at + DEMOTED_EVERY_MS) && DEMOTED_AT.compare_exchange(at, now, Relaxed, Relaxed).is_ok() {
        let d = crate::forkh1::vidmm::local_now().map_or(u64::MAX, |g| g.demoted);
        DEMOTED_SEEN.store(d, Relaxed);
    }
    let d = DEMOTED_SEEN.load(Relaxed);
    (d != u64::MAX).then_some(d)
}

static FLOOR: AtomicU32 = AtomicU32::new(0);
static CACHES: AtomicBool = AtomicBool::new(false);
/// What the levers gave back, since the start: kept mips dropped, card heaps let go, bytes the
/// compaction moved, all for the guard alone.
static KEPT_SHED: AtomicU64 = AtomicU64::new(0);
static COMPACTED: AtomicU64 = AtomicU64::new(0);

/// The streaming pressure's floor (0: none; `crate::cardmem::band_drop`).
pub(crate) fn pressure_floor() -> u32 {
    // [2.7.0] The purge's window (`crate::forkpurge`, `CLANCY_FORK_PURGE=1`): the pressure's last level.
    FLOOR.load(Relaxed).max(crate::forkpurge::floor())
}

/// Whether the kept mip textures go (`crate::mips` `Store::trim`).
pub(crate) fn shed_caches() -> bool {
    CACHES.load(Relaxed) || crate::forkpurge::active()
}

/// Whether the quiet spare card heaps go now (`crate::heaps::let_go_quiet_spares`).
pub(crate) fn let_go_spares() -> bool {
    CACHES.load(Relaxed) || crate::forkpurge::active()
}

/// Whether the streamed textures' heaps are compacted as past the target (`crate::mips`).
pub(crate) fn compact() -> bool {
    CACHES.load(Relaxed) || crate::forkpurge::active()
}

/// Kept mip textures' bytes let go for the guard (`crate::mips` `Store::trim`).
pub(crate) fn kept_shed(bytes: u64) {
    KEPT_SHED.fetch_add(bytes, Relaxed);
}

/// Bytes the compaction moved for the guard alone (`crate::mips` `compact`).
pub(crate) fn compacted(bytes: u64) {
    COMPACTED.fetch_add(bytes, Relaxed);
}

/// What the line and the probe say besides the controller.
#[derive(Default)]
struct State {
    ctl: Ctl,
    last_log: Option<u64>,
    /// The streamed textures on the card when the pressure's floor was first raised in this
    /// stretch, and the use when the stretch began (level 0 to 1).
    streamed_at_floor: Option<u64>,
    used_at_start: Option<u64>,
    /// The deepest the pool's cap went under the budget set at the start.
    pool_most_under: u64,
    last: Option<Output>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// One look, with the system's figures (`crate::forkvram::tick`, every frame line).
pub(crate) fn tick(used: u64, budget: u64) {
    let p = params();
    if !p.on {
        return;
    }
    let now_ms = crate::host::now_ms();
    let demoted = crate::forkh1::vidmm::local_now().map(|g| g.demoted);
    let (pool_base, pool_used, pool_budget, pool_yields) = crate::pager::fork_guard_pool_state().unwrap_or((0, 0, 0, 0));
    let input = Input {
        now_ms,
        used,
        budget,
        demoted,
        pool_base,
        pool_used,
        pool_yields,
        world: crate::forksesion::in_world(),
    };
    let mut slot = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let s = slot.get_or_insert_with(State::default);
    let was = s.ctl.level;
    let out = s.ctl.step(p, input);
    FLOOR.store(out.floor, Relaxed);
    CACHES.store(out.caches, Relaxed);
    crate::pager::fork_guard_pool(out.pool_cap);
    let streamed = card_pool(crate::hostmem::Pool::Streamed);
    if was == 0 && out.level > 0 {
        s.used_at_start = Some(used);
    }
    if out.floor > 0 && s.streamed_at_floor.is_none() {
        s.streamed_at_floor = Some(streamed);
    }
    if out.level == 0 {
        s.streamed_at_floor = None;
        s.used_at_start = None;
    }
    if out.pool_cap != 0 {
        s.pool_most_under = s.pool_most_under.max(pool_base.saturating_sub(out.pool_cap));
    }
    let changed = out.level != was;
    let due = changed || s.last_log.is_none_or(|t| now_ms.saturating_sub(t) >= p.log_ms);
    s.last = Some(out);
    if !due {
        return;
    }
    s.last_log = Some(now_ms);
    let mb = |b: u64| b / MB;
    let geo_live = crate::pieces::fork_live_bytes();
    let geo_held = crate::sparse::fork_held(crate::sparse::Class::Geometry);
    tracing::info!(
        "fork guard: asked (in use + demoted) {} of a budget of {} MB, line {} MB (margin {}, hysteresis {}): {}; card's \
         own in use {} MB; VidMM demoted {}; \
         level {}/{} ({}); pressure floor {} (Clancy's {}); caches {}; pool cap {} (budget {} MB, in use {} MB, set at \
         the start {} MB, yields {}); recovered: kept mips {} MB, quiet heaps {} MB, compaction moved {} MB, streamed \
         textures {} MB{}; since the stretch began {} MB; geometry pieces {} MB live in {} MB of chunks; card pools: {}; \
         steps up {} down {}, wait to come down {} s",
        demoted.map_or(format!("{} MB (the use alone: VidMM's counter not known)", mb(used)), |d| format!("{} MB", mb(asked(used, Some(d))))),
        mb(budget),
        mb(budget.saturating_sub(p.margin)),
        mb(p.margin),
        mb(p.hyst),
        if over_line(asked(used, demoted), budget, p.margin) { "over" } else { "under" },
        mb(used),
        demoted.map_or("?".to_owned(), |d| format!("{} MB", mb(d))),
        out.level,
        p.most,
        out.what,
        out.floor,
        crate::cardmem::pressure_level(),
        if out.caches { "let go" } else { "kept" },
        if out.pool_cap == 0 { "none".to_owned() } else { format!("{} MB", mb(out.pool_cap)) },
        mb(pool_budget),
        mb(pool_used),
        mb(pool_base),
        pool_yields,
        mb(KEPT_SHED.load(Relaxed)),
        mb(crate::heaps::fork_guard_spares()),
        mb(COMPACTED.load(Relaxed)),
        mb(streamed),
        s.streamed_at_floor.map_or(String::new(), |b| format!(" ({} MB when the floor rose)", mb(b))),
        s.used_at_start.map_or(0, |u| mb(u) as i64 - mb(used) as i64),
        mb(geo_live),
        mb(geo_held),
        pools_text(),
        s.ctl.ups,
        s.ctl.downs,
        s.ctl.up_wait / 1000,
    );
}

/// `pool`'s bytes on the card now.
fn card_pool(pool: crate::hostmem::Pool) -> u64 {
    crate::hostmem::now().largest(crate::hostmem::Place::Card).into_iter().find(|(p, _)| *p == pool).map_or(0, |(_, b)| b)
}

/// The layer's pools on the card, largest first, in MB.
fn pools_text() -> String {
    crate::hostmem::now()
        .largest(crate::hostmem::Place::Card)
        .iter()
        .map(|(pool, bytes)| format!("{pool:?} {}", bytes / MB))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The guard's part of the session probe's minute line (`crate::forksesion`): empty while off.
pub(crate) fn probe_part() -> String {
    let p = params();
    if !p.on {
        return String::new();
    }
    let slot = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(s) = slot.as_ref() else {
        return "; fork guard: no look yet".to_owned();
    };
    let out = s.last.unwrap_or(Output { level: 0, what: "no look yet", floor: 0, caches: false, pool_cap: 0 });
    let streamed = card_pool(crate::hostmem::Pool::Streamed);
    let (pool_base, _, _, yields) = crate::pager::fork_guard_pool_state().unwrap_or((0, 0, 0, 0));
    format!(
        "; fork guard: level {} ({}), pressure floor {}, recovered MB by lever: kept mips {}, quiet heaps {}, compaction \
         moved {}, streamed textures {}, pool cap {} (most {} under {} MB, yields {}); geometry pieces {} MB live in {} MB \
         of chunks; steps up {} down {}",
        out.level,
        out.what,
        out.floor,
        KEPT_SHED.load(Relaxed) / MB,
        crate::heaps::fork_guard_spares() / MB,
        COMPACTED.load(Relaxed) / MB,
        s.streamed_at_floor.map_or(0, |b| b as i64 / MB as i64 - streamed as i64 / MB as i64),
        if out.pool_cap == 0 { "none".to_owned() } else { format!("{} MB", out.pool_cap / MB) },
        s.pool_most_under / MB,
        pool_base / MB,
        yields,
        crate::pieces::fork_live_bytes() / MB,
        crate::sparse::fork_held(crate::sparse::Class::Geometry) / MB,
        s.ctl.ups,
        s.ctl.downs,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: u64 = 1000;

    fn p() -> Params {
        params_from(|name| (name == "CLANCY_FORK_BUDGET_GUARD").then(|| "1".to_owned()))
    }

    /// The RX 6600's look: a budget of 7071 MB, the pool set at 3000 MB.
    fn at(now_s: u64, used_mb: u64) -> Input {
        Input {
            now_ms: now_s * S,
            used: used_mb * MB,
            budget: 7071 * MB,
            demoted: Some(0),
            pool_base: 3000 * MB,
            pool_used: 2200 * MB,
            pool_yields: 0,
            world: true,
        }
    }

    #[test]
    fn the_settings_default_off_with_a_margin_of_256() {
        let off = params_from(|_| None);
        assert!(!off.on);
        assert_eq!(off.margin, 256 * MB);
        assert_eq!(off.hyst, 256 * MB);
        assert_eq!(off.pool_min, 2300 * MB);
        assert!(off.pool);
        assert_eq!(off.most, 4);
        let on = params_from(|n| match n {
            "CLANCY_FORK_BUDGET_GUARD" => Some("1".into()),
            "CLANCY_FORK_BUDGET_GUARD_MARGIN_MB" => Some(" 512 ".into()),
            "CLANCY_FORK_BUDGET_GUARD_POOL_MIN_MB" => Some("1000".into()),
            "CLANCY_FORK_BUDGET_GUARD_POOL" => Some("0".into()),
            "CLANCY_FORK_BUDGET_GUARD_MAX" => Some("9".into()),
            _ => None,
        });
        assert!(on.on);
        assert_eq!(on.margin, 512 * MB);
        assert_eq!(on.pool_min, 2000 * MB, "never under 2000: the title stops itself on a starved pool");
        assert!(!on.pool);
        assert_eq!(on.most, MOST_LEVEL);
    }

    #[test]
    fn under_the_line_nothing_moves() {
        let (p, mut c) = (p(), Ctl::default());
        for t in 0..100 {
            let o = c.step(&p, at(t * 5, 6700));
            assert_eq!((o.level, o.floor, o.caches, o.pool_cap), (0, 0, false, 0));
        }
    }

    #[test]
    fn over_the_line_it_steps_up_one_level_at_most_every_ten_seconds() {
        let (p, mut c) = (p(), Ctl::default());
        // 7071 - 256 = 6815: 6830 is over.
        assert_eq!(c.step(&p, at(0, 6830)).level, 1);
        assert_eq!(c.step(&p, at(5, 6830)).what, "over, waiting");
        assert_eq!(c.step(&p, at(10, 6830)).level, 2);
        assert_eq!(c.step(&p, at(15, 6830)).level, 2);
        let o = c.step(&p, at(20, 6830));
        assert_eq!((o.level, o.floor, o.caches), (3, 2, true));
        for t in 5..20 {
            c.step(&p, at(t * 5, 6900));
        }
        let o = c.step(&p, at(100, 6900));
        assert_eq!((o.level, o.floor, o.what), (4, 3, "over, at its last level"));
        // With CLANCY_FORK_BUDGET_GUARD_MAX=5, the pressure's last level too.
        let mut five = p;
        five.most = MOST_LEVEL;
        assert_eq!(c.step(&five, at(110, 6900)).floor, 4);
    }

    #[test]
    fn the_level_holds_inside_the_hysteresis_and_comes_down_after_a_calm_minute() {
        let (p, mut c) = (p(), Ctl::default());
        c.step(&p, at(0, 6830));
        c.step(&p, at(10, 6830));
        assert_eq!(c.level, 2);
        // 6815 - 256 = 6559: between it and the line the level holds, whatever the time.
        for t in 3..60 {
            assert_eq!(c.step(&p, at(t * 5, 6700)).level, 2);
        }
        // Under 6559: a minute of calm before each step down.
        assert_eq!(c.step(&p, at(300, 6500)).what, "room, waiting");
        assert_eq!(c.step(&p, at(355, 6500)).level, 2);
        assert_eq!(c.step(&p, at(360, 6500)).level, 1);
        assert_eq!(c.step(&p, at(400, 6500)).level, 1);
        assert_eq!(c.step(&p, at(420, 6500)).level, 0);
    }

    #[test]
    fn a_level_taken_back_soon_after_coming_down_doubles_the_wait() {
        let (p, mut c) = (p(), Ctl::default());
        c.step(&p, at(0, 6830));
        c.step(&p, at(5, 6500));
        assert_eq!(c.step(&p, at(65, 6500)).level, 0);
        // Over again within 90 s of the step down: up, and the next step down waits 2 min.
        assert_eq!(c.step(&p, at(80, 6830)).level, 1);
        c.step(&p, at(85, 6500));
        assert_eq!(c.step(&p, at(150, 6500)).level, 1);
        assert_eq!(c.step(&p, at(200, 6500)).level, 1);
        assert_eq!(c.step(&p, at(205, 6500)).level, 0);
    }

    #[test]
    fn vidmm_demoting_more_counts_as_over_and_what_stays_demoted_holds() {
        let (p, mut c) = (p(), Ctl::default());
        let demoted = |t: u64, mb: u64| Input { demoted: Some(mb * MB), ..at(t, 6400) };
        assert_eq!(c.step(&p, demoted(0, 0)).level, 0);
        assert_eq!(c.step(&p, demoted(5, 128)).level, 1);
        assert_eq!(c.step(&p, demoted(15, 128)).what, "holds");
        for t in 4..40 {
            assert_eq!(c.step(&p, demoted(t * 5, 128)).level, 1, "demoted bytes held: no step down");
        }
        c.step(&p, demoted(200, 0));
        assert_eq!(c.step(&p, demoted(260, 0)).level, 0);
    }

    #[test]
    fn the_pools_cap_steps_down_and_never_under_the_use_and_its_room_nor_the_floor() {
        let (base, min, step, room) = (3000 * MB, 2300 * MB, 64 * MB, 256 * MB);
        assert_eq!(next_pool_cap(0, base, 2200 * MB, room, min, step), 2936 * MB);
        assert_eq!(next_pool_cap(2936 * MB, base, 2200 * MB, room, min, step), 2872 * MB);
        // The floor: the use and its room, at least the minimum.
        assert_eq!(next_pool_cap(2500 * MB, base, 2200 * MB, room, min, step), 2456 * MB);
        assert_eq!(next_pool_cap(2456 * MB, base, 2200 * MB, room, min, step), 2456 * MB);
        assert_eq!(next_pool_cap(2456 * MB, base, 1500 * MB, room, min, step), 2392 * MB);
        assert_eq!(next_pool_cap(2340 * MB, base, 1500 * MB, room, min, step), min);
        // The use grew: the cap follows it up, and goes where it would reach the start's.
        assert_eq!(next_pool_cap(2456 * MB, base, 2400 * MB, room, min, step), 2656 * MB);
        assert_eq!(next_pool_cap(2656 * MB, base, 2800 * MB, room, min, step), 0);
        // No budget set at the start (the title's own): no cap.
        assert_eq!(next_pool_cap(0, 0, 2200 * MB, room, min, step), 0);
    }

    #[test]
    fn the_pools_cap_waits_for_level_two_lets_go_at_a_yield_and_stays_off_a_while() {
        let (p, mut c) = (p(), Ctl::default());
        assert_eq!(c.step(&p, at(0, 6830)).pool_cap, 0, "level 1: caches only");
        assert_eq!(c.step(&p, at(10, 6830)).pool_cap, 2936 * MB);
        assert_eq!(c.step(&p, at(15, 6830)).pool_cap, 2872 * MB);
        // A refusal for the budget let it go (`crate::pager` `refuse`): off for two minutes.
        let yielded = |t: u64| Input { pool_yields: 1, ..at(t, 6830) };
        assert_eq!(c.step(&p, yielded(20)).pool_cap, 0);
        assert_eq!(c.step(&p, yielded(135)).pool_cap, 0);
        assert_eq!(c.step(&p, yielded(140)).pool_cap, 2936 * MB);
        // Out of the world (menus, loads, the pause): none.
        assert_eq!(c.step(&p, Input { world: false, ..yielded(145) }).pool_cap, 0);
        // Switched off: none.
        let mut off = p;
        off.pool = false;
        assert_eq!(Ctl { level: 4, ..Ctl::default() }.step(&off, at(0, 6900)).pool_cap, 0);
    }

    #[test]
    fn the_floor_is_the_pressures_one_to_four_from_level_two() {
        assert_eq!((0..=6).map(floor_of).collect::<Vec<_>>(), [0, 0, 1, 2, 3, 4, 4]);
    }

    /// The 1440p session (play.log, minutes 60-80, budget 6581 MB): the use 50-370 MB under the
    /// budget while VidMM's demoted bytes went from 640 to 1305 MB. On the use alone the guard
    /// would see room; on the asked bytes (use plus demoted) it acts, and holds while they stay.
    #[test]
    fn under_the_budget_in_use_but_over_it_asked_it_acts() {
        let (p, mut c) = (p(), Ctl::default());
        let look = |t: u64, used_mb: u64, demoted_mb: u64| Input {
            budget: 6581 * MB,
            demoted: Some(demoted_mb * MB),
            ..at(t, used_mb)
        };
        // 6531 + 640 = 7171 asked, over 6581 - 256 = 6325, with the use under the budget.
        let o = c.step(&p, look(0, 6531, 640));
        assert_eq!((o.level, o.what), (1, "up a level"));
        // Nothing more demoted, the use well under the line: still over, asked.
        let o = c.step(&p, look(10, 6211, 640));
        assert_eq!((o.level, o.what), (2, "up a level"));
        for t in 3..40 {
            assert!(c.step(&p, look(t * 5, 6211 + t, 1305)).level >= 2);
        }
        assert_eq!(c.level, p.most);
        // Without VidMM's counter, the use alone: 6211 is under the line (6325), nothing moves.
        let mut blind = Ctl::default();
        assert_eq!(blind.step(&p, Input { demoted: None, ..look(0, 6211, 0) }).level, 0);
        assert_eq!(asked(6211 * MB, None), 6211 * MB);
        assert_eq!(asked(6211 * MB, Some(640 * MB)), 6851 * MB);
        assert!(over_line(6851 * MB, 6581 * MB, 256 * MB));
        assert!(!over_line(6851 * MB, 0, 256 * MB), "no budget: never over");
    }

    /// The 2.5.0 session (play.log): the use as the session watch gave it at minutes 20-95,
    /// a look every 5 s. The guard is up from the first minute that touches the line and
    /// reaches the last level by the first crossing (minute 73-74), where upstream's pressure
    /// went past level 2 only past the budget.
    #[test]
    fn on_the_measured_session_it_acts_before_the_budget_is_passed() {
        let minutes: [(u64, u64); 12] = [
            (20, 6620),
            (31, 6788),
            (32, 6957),
            (33, 7047),
            (40, 6760),
            (55, 6821),
            (69, 6871),
            (70, 6737),
            (73, 7127),
            (74, 7185),
            (90, 7066),
            (91, 7466),
        ];
        let (p, mut c) = (p(), Ctl::default());
        let mut level_at = std::collections::BTreeMap::new();
        let mut next = 0;
        for t in (20 * 60..92 * 60).step_by(5) {
            while next + 1 < minutes.len() && minutes[next + 1].0 * 60 <= t {
                next += 1;
            }
            let o = c.step(&p, at(t, minutes[next].1));
            level_at.insert(t / 60, o.level);
        }
        assert_eq!(level_at[&30], 0);
        assert!(level_at[&32] >= 2, "{level_at:?}");
        assert_eq!(level_at[&74], p.most, "{level_at:?}");
    }
}
