//! [fork] The purge (`CLANCY_FORK_PURGE=1`, off by default; docs/PURGE.md): a key (Ctrl+F12 by
//! default, `_KEY`) or, with `_AUTO=1`, VidMM's demoted bytes past `_AUTO_MB` (256) with the
//! requested bytes (in use plus demoted) over the budget less `_MARGIN_MB` (256), the budget
//! guard's criterion since 2.7.1 (`crate::forkguard::over_line`), start a short
//! window (`_SECONDS`, 8) in which every safe lever of the budget guard (`crate::forkguard`) is at
//! its most, whatever the guard's own level or switch:
//!
//! - the kept mip textures let go (`crate::mips` `Store::trim`, limit 0), the quiet spare card
//!   heaps let go (`crate::heaps::let_go_quiet_spares`, as past the target), the streamed
//!   textures' heaps compacted as past the target (`crate::mips` `compact`);
//! - the streaming pressure at its last level (`crate::cardmem::band_drop` through
//!   [`crate::forkguard::pressure_floor`]): the title's own level choice thins far streamed
//!   textures first, as upstream does past the budget.
//!
//! What it never does: touch the title's category budgets or its pool's budget (the old
//! governor's hang, docs/GUARD.md), free or move anything the title or the ray tracing holds by
//! GPU address (geometry pieces, tiles, the alias pool), evict by hand, or call `MakeResident`.
//!
//! **Why no `MakeResident`.** Microsoft's page says it "explicitly pages-in data" and is
//! ref-counted, objects being made resident at creation: it is the way back from `Evict`. VidMM's
//! demotion keeps an allocation resident (in a PC segment, still read by the GPU), so on a
//! demoted heap the call would only raise the count, which an `Evict` would have to balance; and
//! nothing in the documentation says it promotes. The measured log (2.5.0 session at 1440p, play.log
//! minutes 60-80) shows the card's usage 50-370 MB under the budget for twenty minutes while
//! 640-1305 MB stayed demoted: VidMM did not bring them back while the process's *requested*
//! local bytes (usage plus demoted) stayed over the budget. So the purge measures and aims at
//! the requested bytes, and leaves the moving back to VidMM.
//!
//! **The one residency call.** With `_TILES=1` (default) the tiles heaps (`crate::heaps`
//! `Kind::CardTiles`: ray tracing's structures, the positions' pool, streamed geometry, read every
//! frame) go from upstream's LOW to HIGH (`D3D12_RESIDENCY_PRIORITY_HIGH`), and so does every
//! tiles heap made after: on the card they were the only LOW objects, so VidMM's first pick to
//! demote. Only `ID3D12Heap`s, checked with `crate::forkfree::admissible` (never a descriptor
//! heap: on AMD that call removed the device), the first refused or failed call turning these
//! calls off for the session.
//!
//! Lines `fork purge:` at the start (what was asked, the figures before), at the window's end,
//! and 30 s and 120 s after it, each with the card's use, the requested bytes, the demoted bytes,
//! ours in the PC's segments and the world's ms a frame at 4000 draws over 30 s.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

const MB: u64 = 1 << 20;
/// Draws a frame from which a second counts as the world (as `crate::forksesion`).
const WORLD_DRAWS: f64 = 1000.0;
/// The seconds the ms at 4000 draws is taken over, before and after.
const MEASURE_MS: u64 = 30_000;
/// The later report, after the window's end.
const LATE_MS: u64 = 120_000;
/// The least time between two purges asked by the key.
const KEY_GAP_MS: u64 = 15_000;
/// The longest the automatic cooldown grows to after purges that gave nothing back.
const LONGEST_COOLDOWN_MS: u64 = 900_000;
/// Demoted bytes a purge must have taken off by its late report to count as having helped.
const HELPED: u64 = 64 * MB;
/// Between two readings of the key.
const POLL_EVERY_MS: u64 = 50;

/// A key and its modifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Key {
    pub(crate) vk: u8,
    pub(crate) ctrl: bool,
    pub(crate) shift: bool,
    pub(crate) alt: bool,
}

/// A key's name (`ctrl+f12`, `shift+alt+f11`, `pause`, `f12`): modifiers `ctrl`, `shift`, `alt`
/// joined by `+`, then one key of F1-F24, A-Z, 0-9, Pause, Insert, Home, End, PageUp, PageDown,
/// ScrollLock; `None` for anything else (or `off`, `none`, `0`).
pub(crate) fn parse_key(text: &str) -> Option<Key> {
    let mut key = Key { vk: 0, ctrl: false, shift: false, alt: false };
    let parts: Vec<String> = text.split('+').map(|p| p.trim().to_ascii_lowercase()).collect();
    let (last, mods) = parts.split_last()?;
    for m in mods {
        match m.as_str() {
            "ctrl" | "control" => key.ctrl = true,
            "shift" => key.shift = true,
            "alt" => key.alt = true,
            _ => return None,
        }
    }
    key.vk = match last.as_str() {
        "pause" => 0x13,
        "insert" | "ins" => 0x2D,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "scrolllock" => 0x91,
        k if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() => k.as_bytes()[0].to_ascii_uppercase(),
        k if k.starts_with('f') => {
            let n: u8 = k[1..].parse().ok()?;
            if !(1..=24).contains(&n) {
                return None;
            }
            0x6F + n
        }
        _ => return None,
    };
    // A bare letter or digit would fire while playing: it needs Ctrl or Alt.
    if last.len() == 1 && !(key.ctrl || key.alt) {
        return None;
    }
    Some(key)
}

/// The purge's settings, read once (`CLANCY_FORK_PURGE*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Params {
    pub(crate) on: bool,
    pub(crate) key: Option<Key>,
    pub(crate) window_ms: u64,
    pub(crate) auto: bool,
    pub(crate) auto_mb: u64,
    pub(crate) cooldown_ms: u64,
    pub(crate) margin: u64,
    pub(crate) tiles: bool,
}

fn flag(v: Option<&str>) -> bool {
    v.map(str::trim).is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("on") || v.eq_ignore_ascii_case("true") || v.eq_ignore_ascii_case("yes"))
}

/// The settings from the variables' values (`get`: a name to its value).
pub(crate) fn params_from(get: impl Fn(&str) -> Option<String>) -> Params {
    let num = |name: &str, default: u64| get(name).and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(default);
    Params {
        on: flag(get("CLANCY_FORK_PURGE").as_deref()),
        key: parse_key(get("CLANCY_FORK_PURGE_KEY").as_deref().unwrap_or("ctrl+f12")),
        window_ms: num("CLANCY_FORK_PURGE_SECONDS", 8).clamp(2, 60) * 1000,
        auto: flag(get("CLANCY_FORK_PURGE_AUTO").as_deref()),
        auto_mb: num("CLANCY_FORK_PURGE_AUTO_MB", 256).clamp(64, 4096) * MB,
        cooldown_ms: num("CLANCY_FORK_PURGE_COOLDOWN_S", 120).clamp(30, 3600) * 1000,
        margin: num("CLANCY_FORK_PURGE_MARGIN_MB", 256).clamp(0, 2048) * MB,
        tiles: get("CLANCY_FORK_PURGE_TILES").is_none_or(|v| v.trim() != "0"),
    }
}

fn params() -> &'static Params {
    static P: OnceLock<Params> = OnceLock::new();
    P.get_or_init(|| {
        let p = params_from(|name| std::env::var(name).ok());
        if p.on {
            tracing::info!(
                key = ?p.key,
                window_s = p.window_ms / 1000,
                auto = p.auto,
                auto_mb = p.auto_mb / MB,
                cooldown_s = p.cooldown_ms / 1000,
                margin_mb = p.margin / MB,
                tiles_high = p.tiles,
                "fork purge: CLANCY_FORK_PURGE on (every safe lever at its most for a short window, on the key or \
                 when VidMM demotes; docs/PURGE.md)"
            );
        }
        p
    })
}

/// Why a purge started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Why {
    Key,
    Auto,
}

/// What is due at a second ([`Ctl::due`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    WindowOver,
    After30,
    After120,
}

/// The purge's state between seconds.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Ctl {
    pub(crate) start: Option<u64>,
    pub(crate) why: Option<Why>,
    /// Stages reported of the last purge (0 none, 3 all).
    pub(crate) reported: u8,
    /// The automatic cooldown now (0: the settings').
    pub(crate) cooldown_ms: u64,
    pub(crate) count: u32,
    pub(crate) refused: u32,
}

impl Ctl {
    /// Whether the window is on at `now`.
    pub(crate) fn active(&self, now: u64, p: &Params) -> bool {
        self.start.is_some_and(|s| now >= s && now < s + p.window_ms)
    }

    /// Whether the last purge's reports are still to come.
    fn reporting(&self) -> bool {
        self.start.is_some() && self.reported < 3
    }

    /// A press of the key at `now`: started, or why not.
    pub(crate) fn press(&mut self, now: u64, p: &Params) -> Result<(), &'static str> {
        if !p.on {
            return Err("off");
        }
        if self.active(now, p) {
            self.refused += 1;
            return Err("a purge is on");
        }
        if self.start.is_some_and(|s| now < s + KEY_GAP_MS) {
            self.refused += 1;
            return Err("too soon after the last one");
        }
        self.begin(now, Why::Key);
        Ok(())
    }

    /// Whether the automatic trigger starts a purge at `now`, with VidMM's local group `group`
    /// (in use, budget, demoted) and the world drawn or not. [2.7.1] The guard's criterion
    /// (`crate::forkguard::over_line`): the asked bytes (in use plus demoted) over the budget
    /// less the margin, with at least `_AUTO_MB` demoted.
    pub(crate) fn auto_due(&self, now: u64, p: &Params, group: Option<(u64, u64, u64)>, world: bool) -> bool {
        let cooldown = if self.cooldown_ms == 0 { p.cooldown_ms } else { self.cooldown_ms };
        p.on && p.auto
            && world
            && !self.reporting()
            && group.is_some_and(|(usage, budget, demoted)| {
                demoted >= p.auto_mb
                    && crate::forkguard::over_line(crate::forkguard::asked(usage, Some(demoted)), budget, p.margin)
            })
            && self.start.is_none_or(|s| now >= s + p.window_ms + cooldown)
    }

    fn begin(&mut self, now: u64, why: Why) {
        self.start = Some(now);
        self.why = Some(why);
        self.reported = 0;
        self.count += 1;
    }

    /// The next report due at `now`, once each.
    pub(crate) fn due(&mut self, now: u64, p: &Params) -> Option<Stage> {
        let s = self.start?;
        let end = s + p.window_ms;
        let (stage, at) = match self.reported {
            0 => (Stage::WindowOver, end),
            1 => (Stage::After30, end + MEASURE_MS),
            2 => (Stage::After120, end + LATE_MS),
            _ => return None,
        };
        (now >= at).then(|| {
            self.reported += 1;
            stage
        })
    }

    /// The late report's demoted bytes against those before: an automatic purge that gave
    /// nothing back doubles the cooldown (at most 15 min); one that did sets it back.
    pub(crate) fn settle(&mut self, p: &Params, before: Option<u64>, after: Option<u64>) {
        let helped = matches!((before, after), (Some(b), Some(a)) if a + HELPED <= b);
        let now = if self.cooldown_ms == 0 { p.cooldown_ms } else { self.cooldown_ms };
        self.cooldown_ms = if helped {
            p.cooldown_ms
        } else if self.why == Some(Why::Auto) {
            (now * 2).min(LONGEST_COOLDOWN_MS)
        } else {
            now
        };
    }
}

/// A second of the frame line, for the ms at 4000 draws.
#[derive(Clone, Copy, Debug)]
struct Sec {
    at: u64,
    secs: f64,
    frames: f64,
    draws: f64,
}

/// The last seconds (at most 200 s).
#[derive(Default)]
pub(crate) struct Ring(VecDeque<Sec>);

impl Ring {
    pub(crate) fn push(&mut self, at: u64, secs: f64, frames: f64, draws: f64) {
        self.0.push_back(Sec { at, secs, frames, draws });
        while self.0.front().is_some_and(|s| s.at + 200_000 < at) {
            self.0.pop_front();
        }
    }

    /// The world's ms a frame at 4000 draws over the seconds in `from..to` (ms), as the probe's
    /// per-1000-draws figure times four; `None` with no second of the world there.
    pub(crate) fn ms_at_4000(&self, from: u64, to: u64) -> Option<f64> {
        let (mut secs, mut frames, mut drawn) = (0.0, 0.0, 0.0);
        for s in self.0.iter().filter(|s| s.at > from && s.at <= to && s.draws >= WORLD_DRAWS) {
            secs += s.secs;
            frames += s.frames;
            drawn += s.draws * s.frames;
        }
        (frames > 0.0 && drawn > 0.0).then(|| {
            let ms = secs * 1000.0 / frames;
            ms * 4000.0 / (drawn / frames)
        })
    }
}

/// The figures a report says.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Snap {
    pub(crate) usage: Option<u64>,
    pub(crate) budget: Option<u64>,
    pub(crate) requested: Option<u64>,
    pub(crate) demoted: Option<u64>,
    pub(crate) pc_ours: Option<u64>,
    pub(crate) ms4000: Option<f64>,
}

fn mb(v: Option<u64>) -> String {
    v.map_or_else(|| "?".to_owned(), |b| format!("{} MB", b / MB))
}

fn ms(v: Option<f64>) -> String {
    v.map_or_else(|| "? (no second in the world)".to_owned(), |m| format!("{m:.1} ms (~{:.1} fps at 4000 draws)", 1000.0 / m.max(1e-6)))
}

fn delta(now: Option<u64>, then: Option<u64>) -> String {
    match (now, then) {
        (Some(n), Some(t)) => format!("{:+} MB", (n / MB) as i64 - (t / MB) as i64),
        _ => "?".to_owned(),
    }
}

/// A snapshot's text, with the change from `before`.
pub(crate) fn snap_text(s: &Snap, before: Option<&Snap>, margin: u64) -> String {
    let b = before.copied().unwrap_or_default();
    let line = s.budget.map(|bu| bu.saturating_sub(margin));
    let under = match (s.requested, line) {
        (Some(r), Some(l)) if r <= l => "under",
        (Some(_), Some(_)) => "over",
        _ => "?",
    };
    format!(
        "card's own in use {} ({}), budget {}, requested (in use + demoted) {} ({}, {} the budget less {} MB), VidMM \
         demoted {} ({}), ours in the PC's segments {} ({}), world ms a frame at 4000 draws over 30 s {}",
        mb(s.usage),
        delta(s.usage, b.usage),
        mb(s.budget),
        mb(s.requested),
        delta(s.requested, b.requested),
        under,
        margin / MB,
        mb(s.demoted),
        delta(s.demoted, b.demoted),
        mb(s.pc_ours),
        delta(s.pc_ours, b.pc_ours),
        ms(s.ms4000),
    )
}

// ---------------------------------------------------------------------------------------------
// The live part
// ---------------------------------------------------------------------------------------------

/// The window is on (read by `crate::forkguard`'s levers every frame).
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// A press seen by [`presented`], taken by [`second`].
static PRESSED: AtomicBool = AtomicBool::new(false);
/// The tiles heaps have been raised: new ones are made HIGH (`crate::heaps`).
static TILES_HIGH: AtomicBool = AtomicBool::new(false);
/// The tiles' calls turned off after a refusal or failure.
static TILES_OFF: AtomicBool = AtomicBool::new(false);

/// Whether the purge's window is on.
pub(crate) fn active() -> bool {
    ACTIVE.load(Relaxed)
}

/// The streaming pressure's floor the purge asks (the last level while on, else 0).
pub(crate) fn floor() -> u32 {
    if active() { crate::cardmem::MOST_PRESSURE } else { 0 }
}

/// Whether new tiles heaps are made HIGH (after a purge raised the others).
pub(crate) fn tiles_high() -> bool {
    TILES_HIGH.load(Relaxed) && !TILES_OFF.load(Relaxed)
}

struct State {
    ctl: Ctl,
    ring: Ring,
    before: Option<Snap>,
    tiles: (usize, u64),
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn snap(ring: &Ring, from: u64, to: u64) -> Snap {
    let (group, pc) = match crate::forkh1::vidmm::purge_now() {
        Some((g, pc)) => (g, Some(pc)),
        None => (None, None),
    };
    Snap {
        usage: group.map(|g| g.usage),
        budget: group.map(|g| g.budget),
        requested: group.map(|g| g.requested),
        demoted: group.map(|g| g.demoted),
        pc_ours: pc,
        ms4000: ring.ms_at_4000(from, to),
    }
}

/// The key read while the game's window has the focus, at most every [`POLL_EVERY_MS`], from the
/// title's present (`crate::forksesion::presented`); a press (the key going down with its
/// modifiers held) is taken by the next [`second`].
pub(crate) fn presented() {
    let p = params();
    let Some(key) = p.key.filter(|_| p.on) else { return };
    static LAST: AtomicU64 = AtomicU64::new(0);
    static HELD: AtomicBool = AtomicBool::new(false);
    let now = crate::host::now_ms() + 1;
    let last = LAST.load(Relaxed);
    if last != 0 && now.saturating_sub(last) < POLL_EVERY_MS {
        return;
    }
    LAST.store(now, Relaxed);
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut pid = 0u32;
    // SAFETY: plain queries of the foreground window and the keys' state.
    let ours = unsafe {
        let window = GetForegroundWindow();
        !window.is_invalid() && GetWindowThreadProcessId(window, Some(&mut pid)) != 0 && pid == std::process::id()
    };
    if !ours {
        HELD.store(false, Relaxed);
        return;
    }
    // SAFETY: as above.
    let down = |vk: i32| unsafe { GetAsyncKeyState(vk) } as u16 & 0x8000 != 0;
    let held = down(i32::from(key.vk))
        && (!key.ctrl || down(0x11))
        && (!key.shift || down(0x10))
        && (!key.alt || down(0x12));
    if held && !HELD.swap(true, Relaxed) {
        PRESSED.store(true, Relaxed);
    } else if !held {
        HELD.store(false, Relaxed);
    }
}

/// Once a second, from the frame line (`crate::forksesion::second`).
pub(crate) fn second(secs: f64, frames: f64, draws: f64) {
    let p = params();
    if !p.on {
        return;
    }
    let now = crate::host::now_ms();
    let pressed = PRESSED.swap(false, Relaxed);
    let mut slot = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let s = slot.get_or_insert_with(|| State { ctl: Ctl::default(), ring: Ring::default(), before: None, tiles: (0, 0) });
    s.ring.push(now, secs, frames, draws);
    let mut started = None;
    if pressed {
        match s.ctl.press(now, p) {
            Ok(()) => started = Some(Why::Key),
            Err(why) => tracing::info!("fork purge: the key was pressed, nothing done: {why}"),
        }
    } else if p.auto && !s.ctl.active(now, p) {
        let group = crate::forkh1::vidmm::local_now().map(|g| (g.usage, g.budget, g.demoted));
        if s.ctl.auto_due(now, p, group, crate::forksesion::in_world()) {
            s.ctl.begin(now, Why::Auto);
            started = Some(Why::Auto);
        }
    }
    if let Some(why) = started {
        let before = snap(&s.ring, now.saturating_sub(MEASURE_MS), now);
        s.before = Some(before);
        ACTIVE.store(true, Relaxed);
        s.tiles = if p.tiles { raise_tiles() } else { (0, 0) };
        tracing::info!(
            "fork purge: #{} started ({}), {} s of every safe lever at its most (kept mips, quiet spare heaps, \
             compaction, streaming pressure {}; no category or pool budget touched); tiles heaps raised to HIGH: {} \
             ({} MB){}; before: {}",
            s.ctl.count,
            if why == Why::Key { "the key" } else { "VidMM's demoted bytes past the threshold, asked over the budget less the margin" },
            p.window_ms / 1000,
            crate::cardmem::MOST_PRESSURE,
            s.tiles.0,
            s.tiles.1 / MB,
            if TILES_OFF.load(Relaxed) { " (calls off after a refusal)" } else { "" },
            snap_text(&before, None, p.margin),
        );
    }
    ACTIVE.store(s.ctl.active(now, p), Relaxed);
    if let Some(stage) = s.ctl.due(now, p) {
        let start = s.ctl.start.unwrap_or(now);
        let end = start + p.window_ms;
        let (what, from, to) = match stage {
            Stage::WindowOver => ("window over", start, end),
            Stage::After30 => ("30 s after the window", end, end + MEASURE_MS),
            Stage::After120 => ("120 s after the window", now.saturating_sub(MEASURE_MS), now),
        };
        let figures = snap(&s.ring, from, to);
        let before = s.before;
        if stage == Stage::After120 {
            s.ctl.settle(p, before.and_then(|b| b.demoted), figures.demoted);
        }
        tracing::info!(
            "fork purge: #{} {what}: {}; against before: {}{}",
            s.ctl.count,
            snap_text(&figures, before.as_ref(), p.margin),
            match (figures.ms4000, before.and_then(|b| b.ms4000)) {
                (Some(a), Some(b)) => format!("ms at 4000 draws {b:.1} -> {a:.1} ({:+.0}%)", (a / b - 1.0) * 100.0),
                _ => "ms at 4000 draws not comparable".to_owned(),
            },
            if stage == Stage::After120 && p.auto {
                format!("; next automatic purge after {} s at the soonest", s.ctl.cooldown_ms / 1000)
            } else {
                String::new()
            },
        );
    }
}

/// The tiles heaps to HIGH (`SetResidencyPriority`, batches of 256), once per purge: the heaps
/// raised and their bytes. The first refusal or failure turns the calls off for the session.
fn raise_tiles() -> (usize, u64) {
    use windows::Win32::Graphics::Direct3D12::{D3D12_RESIDENCY_PRIORITY_HIGH, ID3D12Device1, ID3D12Pageable};
    use windows::core::Interface;
    if TILES_OFF.load(Relaxed) || !crate::residency::enabled() {
        return (0, 0);
    }
    let Some(host) = crate::host::host_if_initialized() else { return (0, 0) };
    let heaps = crate::heaps::fork_tiles_heaps();
    let off = |why: &str, e: Option<&windows::core::Error>| {
        TILES_OFF.store(true, Relaxed);
        // SAFETY: a plain query of the live device.
        let removed = unsafe { host.device.GetDeviceRemovedReason() }.err();
        tracing::error!(why, error = ?e, device_removed = ?removed, "fork purge: the tiles heaps' priority call was refused or failed: no other call this session");
    };
    let Ok(device1) = host.device.cast::<ID3D12Device1>() else {
        off("no ID3D12Device1", None);
        return (0, 0);
    };
    let (mut n, mut bytes) = (0, 0);
    for chunk in heaps.chunks(256) {
        let mut objects: Vec<Option<ID3D12Pageable>> = Vec::with_capacity(chunk.len());
        for (heap, _) in chunk {
            if let Err(why) = crate::forkfree::admissible(crate::forkfree::ObjKind::Heap, D3D12_RESIDENCY_PRIORITY_HIGH.0 as u32, true) {
                off(&format!("not admissible: {why:?}"), None);
                return (n, bytes);
            }
            let Ok(pageable) = heap.cast::<ID3D12Pageable>() else {
                off("a heap without ID3D12Pageable", None);
                return (n, bytes);
            };
            objects.push(Some(pageable));
        }
        let prios = vec![D3D12_RESIDENCY_PRIORITY_HIGH; objects.len()];
        // SAFETY: both arrays have `objects.len()` entries, every object a live heap of the host's
        // device (`crate::heaps`, clones held for the call), the priority HIGH (admissible).
        if let Err(e) = unsafe { device1.SetResidencyPriority(objects.len() as u32, objects.as_ptr(), prios.as_ptr()) } {
            off("SetResidencyPriority failed", Some(&e));
            return (n, bytes);
        }
        n += chunk.len();
        bytes += chunk.iter().map(|(_, b)| b).sum::<u64>();
    }
    TILES_HIGH.store(true, Relaxed);
    (n, bytes)
}

/// The purge's part of the session probe's minute line: empty while off.
pub(crate) fn probe_part() -> String {
    let p = params();
    if !p.on {
        return String::new();
    }
    let slot = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let (count, refused) = slot.as_ref().map_or((0, 0), |s| (s.ctl.count, s.ctl.refused));
    format!("; fork purge: {count} purges, {refused} presses refused, tiles heaps HIGH {}", tiles_high())
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: u64 = 1000;

    fn on(extra: &[(&str, &str)]) -> Params {
        let extra: Vec<(String, String)> = extra.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        params_from(move |n| {
            if n == "CLANCY_FORK_PURGE" {
                return Some("1".into());
            }
            extra.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone())
        })
    }

    #[test]
    fn the_settings_default_off_ctrl_f12_eight_seconds_manual() {
        let off = params_from(|_| None);
        assert!(!off.on && !off.auto);
        assert_eq!(off.key, Some(Key { vk: 0x7B, ctrl: true, shift: false, alt: false }));
        assert_eq!(off.window_ms, 8 * S);
        assert_eq!(off.auto_mb, 256 * MB);
        assert_eq!(off.cooldown_ms, 120 * S);
        assert!(off.tiles);
        let p = on(&[("CLANCY_FORK_PURGE_SECONDS", "999"), ("CLANCY_FORK_PURGE_AUTO", "1"), ("CLANCY_FORK_PURGE_TILES", "0")]);
        assert!(p.on && p.auto && !p.tiles);
        assert_eq!(p.window_ms, 60 * S);
    }

    #[test]
    fn keys_parse_with_modifiers_and_a_bare_letter_is_refused() {
        assert_eq!(parse_key("F11"), Some(Key { vk: 0x7A, ctrl: false, shift: false, alt: false }));
        assert_eq!(parse_key(" Shift + Alt + f24 "), Some(Key { vk: 0x87, ctrl: false, shift: true, alt: true }));
        assert_eq!(parse_key("ctrl+p"), Some(Key { vk: b'P', ctrl: true, shift: false, alt: false }));
        assert_eq!(parse_key("pause").map(|k| k.vk), Some(0x13));
        assert_eq!(parse_key("p"), None, "a letter alone would fire while playing");
        assert_eq!(parse_key("shift+w"), None);
        assert_eq!(parse_key("f25"), None);
        assert_eq!(parse_key("super+f12"), None);
        assert_eq!(parse_key("off"), None);
        assert_eq!(parse_key(""), None);
    }

    #[test]
    fn a_press_opens_the_window_for_its_seconds_and_reports_three_times() {
        let p = on(&[]);
        let mut c = Ctl::default();
        assert!(!c.active(0, &p));
        assert_eq!(c.press(100 * S, &p), Ok(()));
        assert!(c.active(100 * S, &p) && c.active(107 * S, &p) && !c.active(108 * S, &p));
        assert_eq!(c.due(107 * S, &p), None);
        assert_eq!(c.due(108 * S, &p), Some(Stage::WindowOver));
        assert_eq!(c.due(109 * S, &p), None);
        assert_eq!(c.due(138 * S, &p), Some(Stage::After30));
        assert_eq!(c.due(200 * S, &p), None);
        assert_eq!(c.due(228 * S, &p), Some(Stage::After120));
        assert_eq!(c.due(999 * S, &p), None);
    }

    #[test]
    fn presses_during_the_window_or_too_soon_are_refused_and_off_does_nothing() {
        let p = on(&[]);
        let mut c = Ctl::default();
        c.press(0, &p).unwrap();
        assert_eq!(c.press(3 * S, &p), Err("a purge is on"));
        assert_eq!(c.press(10 * S, &p), Err("too soon after the last one"));
        assert_eq!(c.press(15 * S, &p), Ok(()));
        assert_eq!((c.count, c.refused), (2, 2));
        let mut off = p;
        off.on = false;
        assert_eq!(Ctl::default().press(0, &off), Err("off"));
    }

    #[test]
    fn the_automatic_purge_waits_for_the_threshold_the_world_and_its_cooldown() {
        let p = on(&[("CLANCY_FORK_PURGE_AUTO", "1")]);
        let mut c = Ctl::default();
        // The 1440p session's budget, 6581 MB; the use under it.
        let g = |usage: u64, demoted: u64| Some((usage * MB, 6581 * MB, demoted * MB));
        assert!(!c.auto_due(0, &p, g(6300, 200), true), "under 256 MB");
        assert!(!c.auto_due(0, &p, None, true), "VidMM unknown");
        assert!(!c.auto_due(0, &p, g(6300, 300), false), "not in the world");
        assert!(!c.auto_due(0, &p, g(5700, 300), true), "asked 6000 MB, under the budget less the margin: VidMM brings back");
        assert!(!c.auto_due(0, &p, Some((6300 * MB, 0, 300 * MB)), true), "no budget");
        assert!(c.auto_due(0, &p, g(6300, 300), true), "the use under the budget, asked over it");
        c.begin(0, Why::Auto);
        // Reports pending until 128 s; cooldown 120 s after the window: 128 s.
        assert!(!c.auto_due(60 * S, &p, g(6211, 900), true));
        while c.due(200 * S, &p).is_some() {}
        assert!(!c.auto_due(127 * S, &p, g(6211, 900), true));
        assert!(c.auto_due(128 * S, &p, g(6211, 900), true));
        // Off without its switch.
        let manual = on(&[]);
        assert!(!Ctl::default().auto_due(0, &manual, g(6211, 900), true));
    }

    #[test]
    fn a_purge_that_gave_nothing_back_doubles_the_cooldown_and_one_that_helped_resets_it() {
        let p = on(&[("CLANCY_FORK_PURGE_AUTO", "1")]);
        let mut c = Ctl { why: Some(Why::Auto), ..Ctl::default() };
        c.settle(&p, Some(800 * MB), Some(790 * MB));
        assert_eq!(c.cooldown_ms, 240 * S);
        c.settle(&p, Some(800 * MB), None);
        assert_eq!(c.cooldown_ms, 480 * S);
        c.settle(&p, Some(800 * MB), Some(900 * MB));
        c.settle(&p, Some(800 * MB), Some(900 * MB));
        assert_eq!(c.cooldown_ms, LONGEST_COOLDOWN_MS);
        c.settle(&p, Some(800 * MB), Some(600 * MB));
        assert_eq!(c.cooldown_ms, 120 * S);
    }

    #[test]
    fn ms_at_4000_draws_counts_only_world_seconds_in_the_range() {
        let mut r = Ring::default();
        // 30 s at 25 fps with 4000 draws: 40 ms a frame, 40 at 4000.
        for t in 1..=30 {
            r.push(t * S, 1.0, 25.0, 4000.0);
        }
        // 10 s of a menu: not counted.
        for t in 31..=40 {
            r.push(t * S, 1.0, 60.0, 200.0);
        }
        let m = r.ms_at_4000(0, 40 * S).unwrap();
        assert!((m - 40.0).abs() < 1e-9, "{m}");
        // 2000 draws at 50 fps: 20 ms a frame for half the draws, 40 at 4000.
        for t in 41..=50 {
            r.push(t * S, 1.0, 50.0, 2000.0);
        }
        let m = r.ms_at_4000(40 * S, 50 * S).unwrap();
        assert!((m - 40.0).abs() < 1e-9, "{m}");
        assert_eq!(r.ms_at_4000(30 * S, 40 * S), None);
        // The ring keeps 200 s.
        r.push(400 * S, 1.0, 25.0, 4000.0);
        assert_eq!(r.ms_at_4000(0, 50 * S), None);
    }

    /// The 1440p session (play.log, minutes 60-80): usage under the budget, requested over it.
    #[test]
    fn the_report_says_requested_against_the_budget_less_the_margin() {
        let before = Snap {
            usage: Some(6213 * MB),
            budget: Some(6581 * MB),
            requested: Some(7479 * MB),
            demoted: Some(1305 * MB),
            pc_ours: Some(2214 * MB),
            ms4000: Some(90.0),
        };
        let t = snap_text(&before, None, 256 * MB);
        assert!(t.contains("requested (in use + demoted) 7479 MB"), "{t}");
        assert!(t.contains("over the budget less 256 MB"), "{t}");
        assert!(t.contains("90.0 ms (~11.1 fps at 4000 draws)"), "{t}");
        let after = Snap { requested: Some(6200 * MB), demoted: Some(300 * MB), ..before };
        let t = snap_text(&after, Some(&before), 256 * MB);
        assert!(t.contains("(-1279 MB, under"), "{t}");
        assert!(t.contains("demoted 300 MB (-1005 MB)"), "{t}");
    }
}
