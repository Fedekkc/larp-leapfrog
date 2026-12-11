//! Fork (`CLANCY_FORK_OVERLAP=1`, EXPERIMENTAL and off by default; off, nothing here runs), ported from larp-leapfrog
//! (leapfrog 2: on Clancy it was on in a run that lost the device, 11/12, a page fault: off until it is understood)
//! (`LARP_FORK_OVERLAP` v3, measured there ~18 -> ~21 fps):
//! lets the title record ahead while the card still runs its last
//! submissions.
//!
//! With flights ([`crate::host::late`]) a fence the title signals on a queue
//! behind flights in the air is set only when the relay lands everything
//! before it (`Late::Signal`). The title's render thread ends each frame
//! polling its fence's memory (`Sleep(0)`, `crate::framewaits`), so it
//! records the next frame only once the card has run the whole frame.
//!
//! v3. A fence the title signals on a DIRECT queue in [`STREAK`] of its
//! frames in a row is taken; the title's frame is its present
//! ([`presented`]; v2 used `crate::frame::current`, which counts every poll
//! of the origin event that hands out a token, about five a present).
//! Its signals behind flights wait in order ([`Tracked::pending`]); of
//! them, the title is shown (memory, `GetCompletedValue`, events) at most
//! the first [`most`] (`CLANCY_FORK_OVERLAP_MAX`, default 2), and only those
//! of the same frame as the oldest one not landed: never a value of a frame
//! whose frame before the card has not finished. The layer's own looks keep
//! the truth (`crate::fence::value`); a list's memory wait at a fence shown
//! ahead settles the flights ([`ahead_in`]).
//!
//! What the title does once it sees a value: rewrites what the card may
//! still read. Its graphics heap (transient pool, frame heaps) goes to the
//! card by the copy queue (`crate::heapfeed`, `Host::copy_send`), which
//! waits for nothing on the other queues: a rewrite would land under a
//! flight still reading it (the v2 run lost the device entering the
//! world). So while a fence is taken the copy queue waits for everything
//! sent to the other host queues before its copies ([`copies_behind`]).
//! Read-backs the title reads after the fence are one submission older.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// Frames (presents) in a row with signals on a direct queue before a fence
/// is taken.
const STREAK: u32 = 8;
/// `D3D12_COMMAND_LIST_TYPE_DIRECT`.
const DIRECT: u32 = 0;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        // Off unless `CLANCY_FORK_OVERLAP=1` (leapfrog 2: experimental; leapfrog 1 had it on), and only with flights
        // (`crate::host::late`: not with `CLANCY_GPU_TIMING`).
        let asked = std::env::var("CLANCY_FORK_OVERLAP").is_ok_and(|v| v.trim() == "1");
        let on = asked && crate::host::late();
        if on {
            tracing::info!(
                "fork: CLANCY_FORK_OVERLAP on (leapfrog v3, EXPERIMENTAL; off without CLANCY_FORK_OVERLAP=1): of a fence the title \
                 signals on its direct queue every frame, at most {} signals of the frame the card runs are shown to \
                 it ahead of the card (CLANCY_FORK_OVERLAP_MAX); the copy queue waits for the other queues while a \
                 fence is taken; counters in the lines \"fork overlap\"",
                most()
            );
        } else if asked {
            tracing::info!("fork: CLANCY_FORK_OVERLAP off: CLANCY_GPU_TIMING is on (no flights)");
        } else {
            tracing::info!("fork: CLANCY_FORK_OVERLAP off (experimental; CLANCY_FORK_OVERLAP=1 turns it on)");
        }
        on
    })
}

/// Signals at most shown ahead of the card per fence
/// (`CLANCY_FORK_OVERLAP_MAX`, 1 to 64, default 2).
fn most() -> usize {
    static MOST: OnceLock<usize> = OnceLock::new();
    *MOST.get_or_init(|| {
        std::env::var("CLANCY_FORK_OVERLAP_MAX").ok().and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(2).clamp(1, 64)
    })
}

/// The title's presents so far: its frames.
static PRESENTS: AtomicU64 = AtomicU64::new(0);

/// The title presents (`crate::queue`'s present, as it begins): the
/// signals after this belong to its next frame.
pub(crate) fn presented() {
    if on() {
        PRESENTS.fetch_add(1, Relaxed);
    }
}

#[derive(Default)]
struct Tracked {
    /// Where its value lives.
    address: usize,
    /// Queue kinds that signalled it (bit per kind, 31 for none).
    kinds: u32,
    /// The title frame (present count) of its last signal.
    frame: u64,
    /// Title frames in a row with a signal of it.
    streak: u32,
    /// Its signals behind flights not landed, in order: value, title frame.
    pending: VecDeque<(u64, u64)>,
    /// The highest value shown ahead, and the highest that landed: ahead
    /// while the first is above the second.
    shown: u64,
    landed: u64,
    /// When the oldest value shown and not landed was shown.
    shown_at: Option<(u64, Instant)>,
    /// Since the last report: signals, of them behind flights, title frames
    /// with a signal.
    signals: u64,
    lates: u64,
    frames: u64,
}

impl Tracked {
    fn taken(&self) -> bool {
        self.kinds == 1 << DIRECT && self.streak >= STREAK
    }
    fn why_not(&self) -> &'static str {
        if self.kinds & (1 << DIRECT) == 0 {
            "not on a direct queue"
        } else if self.kinds != 1 << DIRECT {
            "also on another queue"
        } else if self.streak < STREAK {
            "not every frame"
        } else {
            "taken"
        }
    }
    /// The value to show now, if above what is shown: the last of the first
    /// [`most`] pending signals that are of the oldest pending one's frame.
    fn target(&self) -> Option<u64> {
        if !self.taken() {
            return None;
        }
        let &(_, frame) = self.pending.front()?;
        let v = self.pending.iter().take(most()).take_while(|p| p.1 == frame).map(|p| p.0).max()?;
        (v > self.shown.max(self.landed)).then_some(v)
    }
}

static FENCES: Mutex<Option<HashMap<usize, Tracked>>> = Mutex::new(None);

/// Taken fences now, and whether one ever was (for [`copies_behind`]
/// without the lock: once a fence was taken the copies stay behind, so a
/// value still shown ahead when a fence stops being taken is covered).
static TAKEN: AtomicUsize = AtomicUsize::new(0);
static EVER: AtomicBool = AtomicBool::new(false);

/// Since the last report: shown ahead at the signal, at a landing,
/// microseconds shown ahead summed, values landed after being shown,
/// signals of taken fences not shown at their signal, lists' memory waits
/// at a fence shown ahead (settled), copy sends put behind the other queues.
static STATS: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];

/// Bottom-of-pipe writes landed since the last report, by address: count,
/// of them values, the last value.
static WRITES: Mutex<Option<HashMap<usize, (u64, u64, u64)>>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut HashMap<usize, Tracked>) -> R) -> R {
    let mut map = FENCES.lock().unwrap_or_else(|e| e.into_inner());
    f(map.get_or_insert_with(HashMap::new))
}

fn recount(map: &HashMap<usize, Tracked>) {
    let n = map.values().filter(|t| t.taken()).count();
    TAKEN.store(n, Relaxed);
    if n > 0 {
        EVER.store(true, Relaxed);
    }
}

/// The title called a queue's `Signal` of `fence` to `value`, on a queue of
/// `kind` (`u32::MAX`: none) (`crate::queue`, every signal, before it is
/// held, sent behind flights or set).
pub(crate) fn counted(fence: usize, kind: u32, _value: u64) {
    if !on() {
        return;
    }
    let frame = PRESENTS.load(Relaxed);
    let address = crate::fence::value_address(fence as crate::object::This);
    with(|map| {
        let t = map.entry(fence).or_default();
        t.address = address;
        t.kinds |= 1 << kind.min(31);
        t.signals += 1;
        if t.frame != frame || t.streak == 0 {
            t.streak = if t.frame + 1 == frame { t.streak.saturating_add(1) } else { 1 };
            t.frame = frame;
            t.frames += 1;
        }
        recount(map);
    });
}

fn shown(t: &mut Tracked, v: u64) {
    t.shown = t.shown.max(v);
    if t.shown_at.is_none() {
        t.shown_at = Some((v, Instant::now()));
    }
}

/// The title's signal of `fence` to `value` went behind flights in the air
/// (`crate::host::late_signal`, after it joined the line).
pub(crate) fn signalled_late(fence: usize, value: u64) {
    if !on() {
        return;
    }
    let frame = PRESENTS.load(Relaxed);
    let show = with(|map| {
        let t = map.get_mut(&fence)?;
        t.lates += 1;
        if !t.taken() {
            t.pending.clear();
            return None;
        }
        t.pending.push_back((value, frame));
        let v = t.target();
        match v {
            Some(v) => shown(t, v),
            None => {
                STATS[4].fetch_add(1, Relaxed);
            }
        }
        v
    });
    if let Some(v) = show {
        STATS[0].fetch_add(1, Relaxed);
        crate::fence::show_ahead(fence as crate::object::This, v);
    }
}

/// The relay set `fence` to `value` (a `Late::Signal` landed).
pub(crate) fn landed(fence: usize, value: u64) {
    if !on() {
        return;
    }
    let show = with(|map| {
        let t = map.get_mut(&fence)?;
        t.landed = t.landed.max(value);
        while t.pending.front().is_some_and(|p| p.0 <= value) {
            t.pending.pop_front();
        }
        if let Some((v, at)) = t.shown_at
            && value >= v
        {
            STATS[2].fetch_add(at.elapsed().as_micros() as u64, Relaxed);
            STATS[3].fetch_add(1, Relaxed);
            t.shown_at = None;
            if t.shown > value {
                t.shown_at = Some((t.shown, Instant::now()));
            }
        }
        let v = t.target();
        if let Some(v) = v {
            shown(t, v);
        }
        v
    });
    if let Some(v) = show {
        STATS[1].fetch_add(1, Relaxed);
        crate::fence::show_ahead(fence as crate::object::This, v);
    }
}

/// Whether `[from, to)` holds the value of a fence shown ahead of the card
/// (a list's memory wait there must not read it: `crate::queue`).
pub(crate) fn ahead_in(from: usize, to: usize) -> bool {
    if !on() || !EVER.load(Relaxed) {
        return false;
    }
    // (No look at the fences themselves: one may have been released.)
    let ahead = with(|map| map.values().any(|t| t.shown > t.landed && t.address < to && from < t.address + 8));
    if ahead {
        STATS[5].fetch_add(1, Relaxed);
    }
    ahead
}

/// Whether the copy queue's next copies go behind everything sent to the
/// other host queues (`Host::copy_send_refs`): while a fence is taken, the
/// title may rewrite what a flight still reads.
pub(crate) fn copies_behind() -> bool {
    let behind = on() && EVER.load(Relaxed);
    if behind {
        STATS[6].fetch_add(1, Relaxed);
    }
    behind
}

/// The relay landed a bottom-of-pipe write at `at` (`value`: of a value).
pub(crate) fn wrote(at: usize, value: Option<u64>) {
    if !on() {
        return;
    }
    let mut w = WRITES.lock().unwrap_or_else(|e| e.into_inner());
    let e = w.get_or_insert_with(HashMap::new).entry(at).or_insert((0, 0, 0));
    e.0 += 1;
    if let Some(v) = value {
        e.1 += 1;
        e.2 = v;
    }
}

/// At a device removal (`crate::host`): the state of every taken fence.
pub(crate) fn removal_state() {
    if !on() {
        return;
    }
    let lines: Vec<String> = with(|map| {
        map.iter()
            .filter(|(_, t)| t.taken() || t.shown > 0)
            .map(|(&f, t)| {
                format!(
                    "{f:#x} (memory {:#x}): shown {} landed {} ({} ahead), {} signals in the air (oldest {:?}), title \
                     frame {} of {}",
                    t.address,
                    t.shown,
                    t.landed,
                    t.shown.saturating_sub(t.landed),
                    t.pending.len(),
                    t.pending.front(),
                    t.frame,
                    PRESENTS.load(Relaxed),
                )
            })
            .collect()
    });
    tracing::error!(
        "fork overlap at the removal: {} fences taken or shown ahead (at most {} signals ahead): {}",
        lines.len(),
        most(),
        if lines.is_empty() { "none".to_owned() } else { lines.join("; ") }
    );
}

/// The lines after the frame-rate line, `frames` being its frames.
pub(crate) fn report(frames: f64) {
    if !on() {
        return;
    }
    let s = STATS.each_ref().map(|c| c.swap(0, Relaxed));
    let f = frames.max(1.0);
    let (taken, fences, addresses) = with(|map| {
        let taken = map.values().filter(|t| t.taken()).count();
        let mut v: Vec<(String, u64)> = map
            .iter()
            .filter(|(_, t)| t.signals > 0)
            .map(|(&fence, t)| {
                (
                    format!(
                        "{fence:#x} (memory {:#x}) kinds {:#x}: {:.2} signals a frame, {:.0} % behind flights, in {:.0} % \
                         of the title's frames, {} in a row, {} in the air, {} ahead: {}",
                        t.address,
                        t.kinds,
                        t.signals as f64 / f,
                        t.lates as f64 * 100.0 / t.signals as f64,
                        t.frames as f64 * 100.0 / f,
                        t.streak,
                        t.pending.len(),
                        t.shown.saturating_sub(t.landed),
                        t.why_not()
                    ),
                    t.signals,
                )
            })
            .collect();
        for t in map.values_mut() {
            (t.signals, t.lates, t.frames) = (0, 0, 0);
        }
        v.sort_by_key(|x| std::cmp::Reverse(x.1));
        let addresses: Vec<usize> = map.values().map(|t| t.address).collect();
        (taken, v, addresses)
    });
    tracing::info!(
        "fork overlap: per frame over {frames:.0} frames: shown ahead {:.2} ({:.2} at the signal, {:.2} at a landing), \
         {:.2} ms ahead of the card on average, {:.2} landed after being shown, {:.2} not shown at their signal, \
         {:.2} memory waits at a fence shown ahead (settled), {:.2} copy sends behind the other queues; fences \
         taken now {taken} of {}, at most {} signals ahead",
        (s[0] + s[1]) as f64 / f,
        s[0] as f64 / f,
        s[1] as f64 / f,
        s[2] as f64 / 1e3 / s[3].max(1) as f64,
        s[3] as f64 / f,
        s[4] as f64 / f,
        s[5] as f64 / f,
        s[6] as f64 / f,
        fences.len(),
        most(),
    );
    for (line, _) in fences.iter().take(12) {
        tracing::info!("fork overlap: fence {line}");
    }
    let mut writes: Vec<(usize, (u64, u64, u64))> =
        WRITES.lock().unwrap_or_else(|e| e.into_inner()).take().map(|m| m.into_iter().collect()).unwrap_or_default();
    if !writes.is_empty() {
        writes.sort_by_key(|w| std::cmp::Reverse(w.1.0));
        let all: u64 = writes.iter().map(|w| w.1.0).sum();
        let in_fences: u64 = writes.iter().filter(|w| addresses.contains(&w.0)).map(|w| w.1.0).sum();
        let top: Vec<String> = writes
            .iter()
            .take(10)
            .map(|(at, (n, values, last))| {
                format!(
                    "{at:#x}{} {:.2} a frame ({:.2} values, last {last})",
                    if addresses.contains(at) { " [a fence's memory]" } else { "" },
                    *n as f64 / f,
                    *values as f64 / f
                )
            })
            .collect();
        tracing::info!(
            "fork overlap: bottom-of-pipe writes landed: {:.2} a frame at {} addresses, {:.2} a frame into a fence's \
             memory; the most: {}",
            all as f64 / f,
            writes.len(),
            in_fences as f64 / f,
            top.join("; ")
        );
    }
}
