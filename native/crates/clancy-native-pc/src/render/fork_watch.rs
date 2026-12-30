//! larp-leapfrog 3: one line a minute that says how the session stands (`leapfrog3: watch: key=value ...`), so that two builds can be held against each
//! other (`docs/LEAPFROG3-MEDICION.md`, `tools/leapfrog3/watch.py`). `CLANCY_FORK_WATCH=0`: none.
//!
//! Everything in it is known to the renderer already; nothing is asked of the card but, in the last seconds of each minute, two timestamps a list
//! ([`super::work`], as the regular lines and the overlay do).
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use super::recorder::Renderer;
use super::slow::KINDS;
use super::{card, files_card, frames, strayed, work};

const MINUTE: Duration = Duration::from_secs(60);
/// How often the card's memory is asked about.
const SAMPLE: Duration = Duration::from_secs(1);
/// How busy the card is, is asked about for so long before a minute is over.
const BUSY: Duration = Duration::from_secs(6);
/// So much outside the card for so long is a demotion that does not pass by itself (what `docs/LEAPFROG3.md` measured: smaller ones come back).
const DEMOTED: u64 = 192;
const LASTS: Duration = Duration::from_secs(15);

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| wanted(std::env::var("CLANCY_FORK_WATCH").ok().as_deref()))
}

fn wanted(said: Option<&str>) -> bool {
    !said.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

/// [`super::slow::On`] in a word each, and what none of them explains: the card, Windows or the engine itself.
const CAUSES: [&str; KINDS + 1] = [
    "programs",
    "textures",
    "making_textures",
    "mapping",
    "heaps",
    "buffers",
    "pages",
    "lists",
    "waiting_for_card",
    "screen",
    "windows_memory",
    "driver",
    "compiling",
    "disk_programs",
    "report",
    "texture_books",
    "space_books",
    "unexplained",
];
/// At least this part of what a frame took too long has to be in something for it to be the cause.
const ENOUGH: f32 = 0.3;

/// What the frames of a minute were like, and how much of the card's memory was free.
struct Watch {
    /// Since the first frame of the world.
    since: Option<Instant>,
    began: Option<Instant>,
    sampled: Option<Instant>,
    minute: u64,
    /// Milliseconds.
    times: Vec<f32>,
    /// MiB, one a second.
    free: Vec<f32>,
    out: Vec<f32>,
    /// Pictures a second with the generated ones; percent.
    generated: Vec<f32>,
    busy: Option<f32>,
    /// Frames of more than 50 and 100 ms, and those much longer than the ones around them.
    hitches: [u32; 3],
    /// Milliseconds too long, by cause.
    causes: [f32; KINDS + 1],
    /// How long the longest of each kind lasts in a frame as they usually are.
    usual: [f32; KINDS],
    out_since: Option<Instant>,
    /// Seconds in the world when the first demotion began that stayed.
    demoted: Option<u64>,
}

/// What the renderer has of the card's memory when a minute is over (bytes).
#[derive(Default, Clone, Copy)]
struct Memory {
    used: u64,
    budget: u64,
    outside: u64,
    textures: u64,
    over_with: u64,
    /// Heaps of the files' textures on the card, free in them, beside the card, and textures kept for later.
    files: [u64; 4],
    snapshots: u64,
    /// Heaps of the engine's buffers on the card, and how many of those are empty.
    buffers: u64,
    empty: u64,
    /// Structures for rays, triangles beside them, and what builds work in. (The first two are the heaps that are there, not what is dealt out of
    /// them: with upstream 3.1.9's `CLANCY_RT_STAYS_MAPPED`, on by itself on Radeon, a heap never goes again, so both are the most there ever was.)
    rays: [u64; 3],
    /// What the engine streams: all, its textures, and their budget.
    streamed: [u64; 3],
    /// Upstream's sleeping pictures ([`super::asleep`], 3.1.8): how many are off the card and their bytes, how many wait to leave it and theirs
    /// ([`super::textures::Textures::fork_asleep`]); and so far: put to sleep, come back from outside, written again before they left, not come back.
    asleep: [u64; 4],
    /// (And how often the fork stopped them for waking too often, [`super::fork_beds`].)
    slept: [u64; 5],
    /// Upstream's reclaims so far ([`super::fork_owner::asked_last`]): how many; the bytes put away and asked back by the last one and by all of them, of
    /// what never goes, ray heaps, render textures, buffer heaps and file heaps (3.1.9); milliseconds of the last and of the longest.
    reclaims: u64,
    asked: [u64; 5],
    asked_ever: [u64; 5],
    asked_ms: [u64; 2],
}

impl Watch {
    const NEW: Watch = Watch {
        since: None,
        began: None,
        sampled: None,
        minute: 0,
        times: Vec::new(),
        free: Vec::new(),
        out: Vec::new(),
        generated: Vec::new(),
        busy: None,
        hitches: [0; 3],
        causes: [0.0; KINDS + 1],
        usual: [0.0; KINDS],
        out_since: None,
        demoted: None,
    };

    /// The window shows a frame that took so many milliseconds, where one usually takes `usual` (nought: nobody knows); `held`: the longest of each kind.
    fn shown(&mut self, took: f32, usual: f32, long: bool, held: &[f32; KINDS]) {
        self.times.push(took);
        self.hitches[0] += u32::from(took > 50.0);
        self.hitches[1] += u32::from(took > 100.0);
        if !long {
            self.usual.iter_mut().zip(held).for_each(|(u, h)| *u += (h - *u) / 16.0);
            return;
        }
        self.hitches[2] += 1;
        let more = (took - usual).max(0.0);
        // (The engine's threads sleep until the card is so far in every frame: only what is more than usual counts.)
        let (cause, time) = held.iter().zip(&self.usual).map(|(h, u)| h - u).enumerate().fold((KINDS, 0.0), |most, now| if now.1 > most.1 { now } else { most });
        self.causes[if time >= ENOUGH * more { cause } else { KINDS }] += more;
    }

    /// Once a second: MiB.
    fn sample(&mut self, now: Instant, free: Option<f32>, outside: u64, generated: Option<u32>) {
        self.free.extend(free);
        self.out.push(outside as f32);
        self.generated.push(generated.unwrap_or(0) as f32);
        if outside < DEMOTED {
            self.out_since = None;
            return;
        }
        let since = *self.out_since.get_or_insert(now);
        if self.demoted.is_none() && now.saturating_duration_since(since) >= LASTS {
            self.demoted = Some(self.since.map_or(0, |first| since.saturating_duration_since(first).as_secs()));
        }
    }

    /// The minute is over: its line, and the next one begins.
    fn line(&mut self, now: Instant, m: &Memory) -> String {
        self.minute += 1;
        let world = self.since.map_or(0, |first| now.saturating_duration_since(first).as_secs());
        let frames = self.times.len();
        let fps = |ms: Option<f32>| ms.filter(|ms| *ms > 0.0).map(|ms| 1000.0 / ms);
        let one = |n: Option<f32>| n.map_or("na".to_owned(), |n| format!("{n:.1}"));
        let whole = |n: Option<f32>| n.map_or("na".to_owned(), |n| format!("{n:.0}"));
        let mib = |bytes: u64| bytes >> 20;
        let [h50, h100, long] = self.hitches;
        // (The slowest frames are the last of the times.)
        let (median, slow) = (at(&mut self.times, 50), at(&mut self.times, 95));
        let mut causes: Vec<(f32, &str)> = self.causes.iter().copied().zip(CAUSES).filter(|c| c.0 > 0.0).collect();
        causes.sort_by(|a, b| b.0.total_cmp(&a.0));
        let all: f32 = causes.iter().map(|c| c.0).sum();
        let cause = |i: usize| causes.get(i).map_or("none".to_owned(), |(ms, name)| format!("{name}:{:.0}%", 100.0 * ms / all));
        let line = format!(
            "watch: min={} world_s={world} frames={frames} fps_p50={} fps_p5={} fps_gen={} gpu_pct={} used_mib={} budget_mib={} free_p5={} free_p50={} out_mib={} out_p50={} out_max={} demoted_at_s={} \
             tex_mib={} tex_over_mib={} files_mib={} files_free_mib={} files_beside_mib={} files_kept_mib={} snap_mib={} buf_mib={} buf_empty={} rays_mib={} rays_tri_mib={} bench_mib={} \
             stream_mib={} stream_tex_mib={} stream_tex_budget_mib={} h50={h50} h100={h100} long={long} cause={} cause2={} \
             asleep_n={} asleep_mib={} asleep_wait_mib={} slept={} woke={} woke_early={} woke_lost={} sleep_rests={} \
             rc_n={} rc_ms={} rc_ms_max={} rc_tex_mib={} rc_rays_mib={} rc_buf_mib={} rc_files_mib={} rc_all_tex_mib={} rc_all_rays_mib={} rc_all_buf_mib={} rc_all_files_mib={}",
            self.minute,
            one(fps(median)),
            one(fps(slow)),
            whole(at(&mut self.generated, 50)),
            whole(self.busy),
            mib(m.used),
            mib(m.budget),
            whole(at(&mut self.free, 5)),
            whole(at(&mut self.free, 50)),
            mib(m.outside),
            whole(at(&mut self.out, 50)),
            whole(at(&mut self.out, 100)),
            self.demoted.map_or("na".to_owned(), |s| s.to_string()),
            mib(m.textures),
            mib(m.over_with),
            mib(m.files[0]),
            mib(m.files[1]),
            mib(m.files[2]),
            mib(m.files[3]),
            mib(m.snapshots),
            mib(m.buffers),
            m.empty,
            mib(m.rays[0]),
            mib(m.rays[1]),
            mib(m.rays[2]),
            mib(m.streamed[0]),
            mib(m.streamed[1]),
            mib(m.streamed[2]),
            cause(0),
            cause(1),
            m.asleep[0],
            mib(m.asleep[1]),
            mib(m.asleep[3]),
            m.slept[0],
            m.slept[1],
            m.slept[2],
            m.slept[3],
            m.slept[4],
            m.reclaims,
            m.asked_ms[0],
            m.asked_ms[1],
            mib(m.asked[0] + m.asked[2]),
            mib(m.asked[1]),
            mib(m.asked[3]),
            mib(m.asked[4]),
            mib(m.asked_ever[0] + m.asked_ever[2]),
            mib(m.asked_ever[1]),
            mib(m.asked_ever[3]),
            mib(m.asked_ever[4]),
        );
        [&mut self.times, &mut self.free, &mut self.out, &mut self.generated].into_iter().for_each(Vec::clear);
        (self.busy, self.hitches, self.causes, self.began) = (None, [0; 3], [0.0; KINDS + 1], Some(now));
        line
    }
}

/// The value so many hundredths of them do not exceed. Sorts them.
fn at(all: &mut [f32], hundredths: usize) -> Option<f32> {
    all.sort_unstable_by(f32::total_cmp);
    let last = all.len().checked_sub(1)?;
    Some(all[(last * hundredths + 50) / 100])
}

static WATCH: Mutex<Watch> = Mutex::new(Watch::NEW);
static STREAMED: Mutex<[u64; 3]> = Mutex::new([0; 3]);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The window shows a frame ([`super::slow::Slow::frame`]).
pub(super) fn shown(took: Duration, usual: Duration, long: bool, held: &[Duration; KINDS]) {
    if on() && frames::world_drawn() {
        let ms = |d: Duration| d.as_secs_f32() * 1000.0;
        lock(&WATCH).shown(ms(took), ms(usual), long, &held.map(ms));
    }
}

/// Bytes of what the engine streams: all of it, its textures, and their budget. (Once a second; only on cards whose budgets follow the room there is.)
pub(crate) fn streamed(now: [u64; 3]) {
    *lock(&STREAMED) = now;
}

/// A frame ends, on the thread that records it.
pub(super) fn frame(r: &Renderer) {
    if !on() || !frames::world_drawn() {
        return;
    }
    let now = Instant::now();
    let over = {
        let mut w = lock(&WATCH);
        w.since.get_or_insert(now);
        let gone = now.saturating_duration_since(*w.began.get_or_insert(now));
        if w.sampled.is_none_or(|last| now.saturating_duration_since(last) >= SAMPLE) {
            w.sampled = Some(now);
            let free = card::memory_used().map(|[used, room]| (room as f64 - used as f64) as f32 / (1 << 20) as f32);
            w.sample(now, free, strayed::bytes() >> 20, frames::with_generated());
            if gone + BUSY >= MINUTE {
                w.busy = work::share().or(w.busy);
            }
        }
        gone >= MINUTE
    };
    if over {
        let began = Instant::now();
        let memory = memory(r);
        let line = lock(&WATCH).line(now, &memory);
        tracing::info!("leapfrog3: {line}");
        super::slow::spent(super::slow::On::Report, began.elapsed());
    }
}

/// What the minute's line costs the thread that ends the frame (larp-leapfrog 3.2): nothing here waits for the books of the engine's buffers
/// ([`super::space::Space::fork_empty_heaps`] gives its last answer while somebody else has them). The textures are counted with their list locked for
/// reading, as the debug view does: one pass over a few hundred of them, and whoever makes or drops a texture meanwhile waits for that pass. The
/// files' heaps are locked for one sum. All of it is counted as [`super::slow::On::Report`], so a frame it made long says so in the line itself.
fn memory(r: &Renderer) -> Memory {
    let [used, budget] = card::memory_used().unwrap_or_default();
    let (textures, over_with) = r.textures.all().iter().fold((0, 0), |(all, over), (_, t)| (all + t.bytes, over + if t.used.is_least() { t.bytes } else { 0 }));
    let ([on_card, free, beside], snapshots) = files_card::fork_memory().unwrap_or_default();
    let (rays, triangles) = r.rays.fork_memory();
    let (asked, asked_ever, asked_ms) = super::fork_owner::asked_last();
    Memory {
        reclaims: super::fork_owner::reclaims(),
        asked,
        asked_ever,
        asked_ms,
        used,
        budget,
        outside: strayed::bytes(),
        textures,
        over_with,
        files: [on_card, free, beside, r.views.files.kept_for_later()],
        snapshots,
        buffers: r.space.bytes_on_card(),
        empty: r.space.fork_empty_heaps(),
        rays: [rays, triangles, r.rays.counts.bench_bytes.load(std::sync::atomic::Ordering::Relaxed)],
        streamed: *lock(&STREAMED),
        asleep: r.textures.fork_asleep(),
        slept: {
            let n = |n: &std::sync::atomic::AtomicU64| n.load(std::sync::atomic::Ordering::Relaxed);
            let c = &super::fork_beds::COUNTS;
            [n(&r.textures.counts.sleeps), n(&c.woke), n(&c.dozed), n(&c.lost), n(&c.rests)]
        },
    }
}

#[cfg(test)]
mod tests {
    use super::super::slow::On;
    use super::*;

    const NONE: [f32; KINDS] = [0.0; KINDS];

    fn held(on: On, ms: f32) -> [f32; KINDS] {
        let mut all = NONE;
        all[on as usize] = ms;
        all
    }

    #[test]
    fn it_is_on_unless_somebody_says_no() {
        assert!(wanted(None) && wanted(Some("1")) && wanted(Some("")));
        assert!(!wanted(Some("0")) && !wanted(Some(" OFF ")));
    }

    #[test]
    fn a_hundredth_is_found() {
        let mut all: Vec<f32> = (0..=100).rev().map(|n| n as f32).collect();
        assert_eq!([0, 5, 50, 95, 100].map(|p| at(&mut all, p)), [Some(0.0), Some(5.0), Some(50.0), Some(95.0), Some(100.0)]);
        assert_eq!((at(&mut [7.0], 5), at(&mut [], 50)), (Some(7.0), None));
    }

    #[test]
    fn a_long_frame_counts_for_what_took_longer_than_usual() {
        let mut w = Watch::NEW;
        // Every frame the engine's threads sleep for the card, 40 ms of 60.
        (0..200).for_each(|_| w.shown(60.0, 60.0, false, &held(On::Card, 40.0)));
        assert!((w.usual[On::Card as usize] - 40.0).abs() < 0.1);
        // The sleep is as ever, and nothing of ours took long.
        w.shown(160.0, 60.0, true, &held(On::Card, 41.0));
        assert!((w.causes[KINDS] - 100.0).abs() < 0.1);
        // It sleeps for longer: the card.
        w.shown(140.0, 60.0, true, &held(On::Card, 118.0));
        assert!((w.causes[On::Card as usize] - 80.0).abs() < 0.1);
        let mut both = held(On::Card, 45.0);
        both[On::Compiled as usize] = 300.0;
        w.shown(360.0, 60.0, true, &both);
        assert!((w.causes[On::Compiled as usize] - 300.0).abs() < 0.1);
        assert_eq!(w.hitches, [203, 3, 3]);
    }

    #[test]
    fn a_demotion_counts_once_it_stays() {
        let first = Instant::now();
        let at = |s: u64| first + Duration::from_secs(s);
        let mut w = Watch { since: Some(first), ..Watch::NEW };
        (0..10).for_each(|s| w.sample(at(s), Some(80.0), 300, None));
        w.sample(at(10), Some(80.0), 100, None);
        assert_eq!(w.demoted, None, "it came back");
        (2820..2835).for_each(|s| w.sample(at(s), Some(80.0), 200, None));
        assert_eq!(w.demoted, None);
        w.sample(at(2835), Some(80.0), 200, None);
        assert_eq!(w.demoted, Some(2820));
        // The first one stays what it is.
        (4000..4100).for_each(|s| w.sample(at(s), None, 500, None));
        assert_eq!(w.demoted, Some(2820));
    }

    #[test]
    fn a_minute_is_one_line_of_keys_and_values() {
        let first = Instant::now();
        let at = |s: u64| first + Duration::from_secs(s);
        let mut w = Watch { since: Some(first), began: Some(first), ..Watch::NEW };
        (0..60).for_each(|s| w.sample(at(s), Some(s as f32), 0, Some(30)));
        (0..100).for_each(|n| w.shown(if n < 90 { 50.0 } else { 100.0 }, 50.0, false, &NONE));
        w.shown(150.0, 50.0, true, &held(On::Compiled, 90.0));
        w.busy = Some(97.4);
        let mib = |n: u64| n << 20;
        let m = Memory {
            used: mib(6500),
            budget: mib(6646),
            outside: mib(70),
            textures: mib(1500),
            over_with: mib(300),
            files: [2000, 100, 50, 25].map(mib),
            snapshots: mib(16),
            buffers: mib(900),
            empty: 2,
            rays: [400, 60, 64].map(mib),
            streamed: [1800, 700, 691].map(mib),
            asleep: [7, mib(190), 1, mib(28)],
            slept: [9, 1, 0, 0, 0],
            reclaims: 3,
            asked: [32, 400, 96, 1500, 0].map(mib),
            asked_ever: [96, 1200, 300, 4500, 240].map(mib),
            asked_ms: [84, 310],
        };
        let line = w.line(at(60), &m);
        assert_eq!(
            line,
            "watch: min=1 world_s=60 frames=101 fps_p50=20.0 fps_p5=10.0 fps_gen=30 gpu_pct=97 used_mib=6500 budget_mib=6646 free_p5=3 free_p50=30 out_mib=70 out_p50=0 out_max=0 demoted_at_s=na \
             tex_mib=1500 tex_over_mib=300 files_mib=2000 files_free_mib=100 files_beside_mib=50 files_kept_mib=25 snap_mib=16 buf_mib=900 buf_empty=2 rays_mib=400 rays_tri_mib=60 bench_mib=64 \
             stream_mib=1800 stream_tex_mib=700 stream_tex_budget_mib=691 h50=11 h100=1 long=1 cause=compiling:100% cause2=none \
             asleep_n=7 asleep_mib=190 asleep_wait_mib=28 slept=9 woke=1 woke_early=0 woke_lost=0 sleep_rests=0 \
             rc_n=3 rc_ms=84 rc_ms_max=310 rc_tex_mib=128 rc_rays_mib=400 rc_buf_mib=1500 rc_files_mib=0 rc_all_tex_mib=396 rc_all_rays_mib=1200 rc_all_buf_mib=4500 rc_all_files_mib=240"
        );
        assert!(line.split(' ').skip(1).all(|word| word.split_once('=').is_some_and(|(key, value)| !key.is_empty() && !value.is_empty())));
        // The next one begins anew.
        let next = w.line(at(120), &m);
        assert!(next.starts_with("watch: min=2 world_s=120 frames=0 fps_p50=na fps_p5=na fps_gen=na gpu_pct=na "), "{next}");
        assert!(next.contains(" h50=0 h100=0 long=0 cause=none cause2=none asleep_n=7 "), "{next}");
    }
}
