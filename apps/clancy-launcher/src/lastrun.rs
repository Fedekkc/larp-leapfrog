//! [larp-leapfrog] The last game's numbers, read from `logs\play.log` (the launcher makes it anew
//! at each PLAY: it is the last run's): what `tools\bench_resumen.py` of larp-leapfrog 1 reads,
//! ported without regular expressions and kept to what the cockpit shows. One pass over the
//! lines, no copy of the file but the line being read.
//!
//! - fps in the world: the lines `N fps, N ms/frame (...; N ms on the GPU; ...), N draws/frame`
//!   of `clancy_gpu::host` (one every ~5 s, the game's Presents, not the generated pictures)
//!   with more than [`WORLD_DRAWS`] draws a frame; their median and their 10th percentile
//!   (the worst 10 %), nearest rank as the script takes it.
//! - the card's memory: `card memory, the system's count: the card's own in use U MB of a budget
//!   of B MB` (the game's own DXGI count), the largest U, the median B, and how often U > B.
//! - frame generation: XeSS's `P presents a second, S pictures shown` (generating where S > 1.2 P),
//!   FSR's `AMD's swap chain showed N pictures a second`, and the mode the layer started with.
//! - a crash of the card: `device removed`, `DEVICE_REMOVED`, `0x887A0005/6`, `host GPU failure`.
//! - [frente medicion] the scene-normalized numbers of `tools/leapfrog_analisis.py` (the same
//!   bins, standard mix, fit and windows, so that the cockpit and the report agree): the fps on
//!   the standard mix of scenes ([`STD_MIX`]) and the trend of the run corrected by scene (each
//!   world line's ms/frame against the median of its draws bin), and the card's memory over its
//!   budget at the start and at the end.

use std::path::Path;

/// Draws a frame above which a frame line is of the world, not of a menu or a loading screen
/// (`WORLD_DRAWS` of `sessionwatch.rs`, the script's `--draws`).
pub const WORLD_DRAWS: u32 = 1000;

/// Draws a frame: the bins' lower bounds (`BINS` of `tools/leapfrog_analisis.py`).
pub const BINS: [u32; 11] = [1000, 2000, 3000, 3500, 4000, 4500, 5000, 5500, 6000, 7000, 8000];
/// The standard mix of scenes, % of the world's lines in each bin: the three long runs on the
/// RX 6600 (December 2026, 2546 lines). `STD_MIX` of the script.
pub const STD_MIX: [f64; 11] = [6.4, 13.1, 7.1, 9.4, 8.3, 7.4, 8.5, 6.9, 16.2, 10.2, 6.5];
/// Lines a bin needs to count.
const MIN_BIN: usize = 6;

/// The most of the log read (its end): a session of hours stays far below.
const MOST_BYTES: u64 = 64 << 20;

/// What the last run's log says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LastRun {
    /// Frame lines in the world and elsewhere (menus, loading).
    pub world_lines: usize,
    pub other_lines: usize,
    /// fps in the world: median and 10th percentile.
    pub fps_median: Option<f64>,
    pub fps_p10: Option<f64>,
    /// The card's time a frame in the world, median (ms).
    pub gpu_ms: Option<f64>,
    /// The card's own memory: the most in use, the median in use, the median budget (MB).
    pub vram_peak_mb: Option<u32>,
    pub vram_median_mb: Option<u32>,
    pub vram_budget_mb: Option<u32>,
    /// Of the memory lines, the share with more in use than the budget (0-100).
    pub vram_over_pct: Option<f64>,
    /// Frame generation: the mode the layer started (`FSR 2x`), XeSS's windows and those that
    /// generated, pictures a Present where it did (median), FSR's pictures a second (median).
    pub fg_mode: Option<String>,
    pub xess_windows: usize,
    pub xess_generating: usize,
    pub fg_ratio: Option<f64>,
    pub fsr_pictures: Option<f64>,
    /// The first line that says the card was lost, cut to 200 characters, and how many did.
    pub removed: Option<String>,
    pub removed_lines: usize,
    /// Minutes between the first and the last time stamp.
    pub minutes: f64,
    /// [medicion] fps on the standard mix of scenes ([`STD_MIX`]): INFERRED.
    pub fps_std: Option<f64>,
    /// The run's trend corrected by scene, % an hour (least squares).
    pub trend_pct_h: Option<f64>,
    /// The end against the start, corrected by scene (%), and the windows: the first and last
    /// 15 minutes of the world (`true`) when it lasted 40 or more, else its two halves.
    pub drop_pct: Option<f64>,
    pub drop_15: bool,
    /// Raw fps in those windows (medians).
    pub fps_first: Option<f64>,
    pub fps_last: Option<f64>,
    /// The card's memory over its budget in the world (MB, medians): all of it, the start, the end.
    pub over_mb: Option<f64>,
    pub over_first: Option<f64>,
    pub over_last: Option<f64>,
    /// The PC's memory shared with the card in use, median in the world (MB): the spill to RAM.
    pub shared_mb: Option<f64>,
}

/// A world line: seconds since the log's first stamp, fps, ms a frame, draws, the card's memory
/// over its budget and the shared in use (from the memory line after it).
#[derive(Clone, Copy, Debug)]
struct Sample {
    t: f64,
    fps: f64,
    ms: f64,
    draws: u32,
    over: Option<f64>,
    shared: Option<f64>,
}

fn bin_of(draws: u32) -> Option<usize> {
    BINS.iter().rposition(|&lo| draws >= lo)
}

/// Slope and intercept by least squares; `None` under 3 points or with x constant.
fn linfit(pts: &[(f64, f64)]) -> Option<(f64, f64)> {
    let n = pts.len() as f64;
    if pts.len() < 3 {
        return None;
    }
    let mx = pts.iter().map(|p| p.0).sum::<f64>() / n;
    let my = pts.iter().map(|p| p.1).sum::<f64>() / n;
    let sxx: f64 = pts.iter().map(|p| (p.0 - mx).powi(2)).sum();
    if sxx == 0.0 {
        return None;
    }
    let b = pts.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum::<f64>() / sxx;
    Some((b, my - b * mx))
}

/// The scene-normalized numbers of the world's lines, as the script reckons them.
fn normalized(r: &mut LastRun, w: &[Sample]) {
    let mut ms_of: Vec<Vec<f64>> = vec![Vec::new(); BINS.len()];
    let mut draws_of: Vec<Vec<f64>> = vec![Vec::new(); BINS.len()];
    for s in w {
        if let Some(k) = bin_of(s.draws) {
            ms_of[k].push(s.ms);
            draws_of[k].push(f64::from(s.draws));
        }
    }
    let expected: Vec<Option<f64>> = ms_of.iter_mut().map(|v| if v.len() >= MIN_BIN { median(v) } else { None }).collect();
    // ms = a + b draws over the bins' medians, each weighted by its lines (50 at most).
    let mut pts = Vec::new();
    let mut xs = Vec::new();
    for k in 0..BINS.len() {
        if let (Some(ms), Some(d)) = (expected[k], median(&mut draws_of[k])) {
            pts.extend(std::iter::repeat_n((d, ms), ms_of[k].len().min(50)));
            xs.push(d);
        }
    }
    let fit = linfit(&pts).filter(|_| xs.len() >= 3).map(|(b, a)| {
        let lo = xs.iter().copied().fold(f64::MAX, f64::min);
        let hi = xs.iter().copied().fold(f64::MIN, f64::max);
        (a, b, lo, hi)
    });
    let mut tot = 0.0;
    let mut whole = true;
    for (k, w) in STD_MIX.iter().enumerate() {
        let ms = expected[k].or_else(|| {
            let lo = f64::from(BINS[k]);
            let hi = BINS.get(k + 1).map_or(lo * 1.15, |&h| f64::from(h));
            let c = (lo + hi) / 2.0;
            fit.filter(|f| f.2 * 0.85 <= c && c <= f.3 * 1.15).map(|f| f.0 + f.1 * c)
        });
        match ms {
            Some(ms) => tot += w / 100.0 * ms,
            None => whole = false,
        }
    }
    if whole && tot > 0.0 {
        r.fps_std = Some(1000.0 / tot);
    }
    // The trend: each line's expected ms (its bin's median) over its own.
    let idx: Vec<(f64, f64)> = w.iter().filter_map(|s| Some((s.t / 60.0, expected[bin_of(s.draws)?]? / s.ms))).collect();
    let mut over_all: Vec<f64> = w.iter().filter_map(|s| s.over).collect();
    r.over_mb = median(&mut over_all);
    let mut shared: Vec<f64> = w.iter().filter_map(|s| s.shared).collect();
    r.shared_mb = median(&mut shared);
    if idx.len() < 24 || w.is_empty() {
        return;
    }
    if let Some((b, _)) = linfit(&idx) {
        r.trend_pct_h = Some((b * 60.0 * 100.0 * 10.0).round() / 10.0);
    }
    let (first, last) = (w[0].t, w[w.len() - 1].t);
    let span = last - first;
    let (end_a, start_b) = if span >= 40.0 * 60.0 {
        r.drop_15 = true;
        (first + 15.0 * 60.0, last - 15.0 * 60.0)
    } else if span >= 10.0 * 60.0 {
        (first + span / 2.0, first + span / 2.0)
    } else {
        return;
    };
    let mut a: Vec<f64> = idx.iter().filter(|p| p.0 * 60.0 <= end_a).map(|p| p.1).collect();
    let mut b: Vec<f64> = idx.iter().filter(|p| p.0 * 60.0 >= start_b).map(|p| p.1).collect();
    if a.len() >= 6 && b.len() >= 6 {
        r.drop_pct = Some(((median(&mut b).unwrap_or(1.0) / median(&mut a).unwrap_or(1.0) - 1.0) * 1000.0).round() / 10.0);
    }
    let pick = |early: bool, f: &dyn Fn(&Sample) -> Option<f64>| {
        let mut v: Vec<f64> = w.iter().filter(|s| if early { s.t <= end_a } else { s.t >= start_b }).filter_map(f).collect();
        median(&mut v)
    };
    r.fps_first = pick(true, &|s| Some(s.fps));
    r.fps_last = pick(false, &|s| Some(s.fps));
    r.over_first = pick(true, &|s| s.over);
    r.over_last = pick(false, &|s| s.over);
}

impl LastRun {
    /// Whether frame generation made pictures in the last run.
    pub fn generated(&self) -> bool {
        self.xess_generating > 0 || self.fsr_pictures.is_some_and(|p| p > 0.0)
    }

    /// Whether there is anything to show (a log with frame lines).
    pub fn has_frames(&self) -> bool {
        self.world_lines + self.other_lines > 0
    }
}

/// `logs\play.log` of `home` read, or `None` when there is none.
pub fn read(log: &Path) -> Option<LastRun> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(log).ok()?;
    let len = f.metadata().ok()?.len();
    if len > MOST_BYTES {
        f.seek(SeekFrom::Start(len - MOST_BYTES)).ok()?;
    }
    let mut bytes = Vec::with_capacity(len.min(MOST_BYTES) as usize);
    f.read_to_end(&mut bytes).ok()?;
    Some(parse(&String::from_utf8_lossy(&bytes)))
}

/// A line without its colour codes (`ESC [ ... m`).
fn plain(line: &str) -> std::borrow::Cow<'_, str> {
    if !line.contains('\u{1b}') {
        return std::borrow::Cow::Borrowed(line);
    }
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' && chars.peek() == Some(&'[') {
            chars.next();
            for d in chars.by_ref() {
                if d == 'm' || !(d.is_ascii_digit() || d == ';') {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    std::borrow::Cow::Owned(out)
}

/// The number that ends `text` (digits and dots, after its last space or `(`).
fn last_number(text: &str) -> Option<f64> {
    let start = text.rfind(|c: char| !(c.is_ascii_digit() || c == '.')).map_or(0, |i| i + 1);
    text[start..].parse().ok()
}

/// The number right before `marker` in `line`.
fn number_before(line: &str, marker: &str) -> Option<f64> {
    last_number(&line[..line.find(marker)?])
}

/// A frame line of `clancy_gpu::host`: fps, the card's ms, draws a frame.
fn frame_line(line: &str) -> Option<(f64, f64, u32)> {
    let at = line.find("clancy_gpu::host: ")? + "clancy_gpu::host: ".len();
    let rest = &line[at..];
    let (fps, rest) = rest.split_once(" fps, ")?;
    let fps: f64 = fps.trim().parse().ok()?;
    if !rest.contains(" ms/frame (") || !rest.contains(" ms preparing") {
        return None;
    }
    let gpu = number_before(rest, " ms on the GPU;")?;
    let draws = number_before(rest, " draws/frame")?;
    Some((fps, gpu, draws as u32))
}

/// The card memory line: in use and budget (MB).
fn memory_line(line: &str) -> Option<(u32, u32)> {
    let at = line.find("card memory, the system's count: the card's own in use ")? + "card memory, the system's count: the card's own in use ".len();
    let rest = &line[at..];
    let (used, rest) = rest.split_once(" MB of a budget of ")?;
    let budget = rest.split_once(" MB")?.0;
    Some((used.trim().parse().ok()?, budget.trim().parse().ok()?))
}

/// The card memory line's PC memory shared with the card in use (MB).
fn shared_of(line: &str) -> Option<f64> {
    let at = line.find("the PC's shared with the card in use ")? + "the PC's shared with the card in use ".len();
    line[at..].split_once(" MB")?.0.trim().parse().ok()
}

/// XeSS's line: Presents and pictures a second.
fn xess_line(line: &str) -> Option<(f64, f64)> {
    let at = line.find("XeSS frame generation: ")? + "XeSS frame generation: ".len();
    let rest = &line[at..];
    let (p, rest) = rest.split_once(" presents a second, ")?;
    let s = rest.split_once(" pictures shown;")?.0;
    Some((p.trim().parse().ok()?, s.trim().parse().ok()?))
}

/// FSR's line: pictures a second.
fn fsr_line(line: &str) -> Option<f64> {
    let at = line.find("FSR frame generation: AMD's swap chain showed ")? + "FSR frame generation: AMD's swap chain showed ".len();
    line[at..].split_once(" pictures a second")?.0.trim().parse().ok()
}

/// The mode the layer started frame generation in: `frame generation by FSR at the start, 1
/// generated to each frame (2x)` -> `FSR 2x`.
fn fg_start(line: &str) -> Option<String> {
    let at = line.find("frame generation by ")? + "frame generation by ".len();
    let rest = &line[at..];
    let (name, rest) = rest.split_once(" at the start")?;
    let x = rest.rsplit_once('(')?.1.split_once(')')?.0;
    Some(format!("{} {x}", name.trim()))
}

/// Whether the line says the card was lost (not DRED's "data on" line).
fn removed_line(line: &str) -> bool {
    if line.contains("data on (CLANCY_D3D12_DRED)") {
        return false;
    }
    let l = line.to_ascii_lowercase();
    ["device removed", "device_removed", "0x887a0005", "0x887a0006", "host gpu failure"].iter().any(|k| l.contains(k))
}

/// Seconds into the day of a line's time stamp (`2026-12-11T18:47:05.02Z ...`).
fn stamp(line: &str) -> Option<f64> {
    let b = line.as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let h: f64 = line.get(11..13)?.parse().ok()?;
    let m: f64 = line.get(14..16)?.parse().ok()?;
    let end = line[17..].find(|c: char| !(c.is_ascii_digit() || c == '.')).map_or(line.len(), |i| 17 + i);
    let s: f64 = line[17..end].parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + s)
}

/// The median (the mean of the middle two for an even count), as Python's `statistics.median`.
pub fn median(v: &mut [f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    Some(if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 })
}

/// The `q`th percentile by nearest rank of sorted `v`, as the script's `pct` (Python's `round`:
/// halves to even).
pub fn percentile(v: &[f64], q: f64) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    let i = (q / 100.0 * (v.len() - 1) as f64).round_ties_even().max(0.0) as usize;
    Some(v[i.min(v.len() - 1)])
}

/// A log's text read.
pub fn parse(text: &str) -> LastRun {
    let mut r = LastRun::default();
    let (mut fps, mut gpu) = (Vec::new(), Vec::new());
    let (mut used, mut budget, mut over) = (Vec::new(), Vec::new(), 0usize);
    let (mut ratios, mut fsr) = (Vec::new(), Vec::new());
    let (mut first, mut last) = (None, None);
    // [medicion] the world's lines, with the time from the first stamp (past midnight: a day on).
    let (mut world, mut prev, mut wraps, mut now, mut last_world) = (Vec::<Sample>::new(), None::<f64>, 0.0, 0.0, false);
    for raw in text.lines() {
        let line = plain(raw);
        if let Some(t) = stamp(&line) {
            if prev.is_some_and(|p| t + 3600.0 < p) {
                wraps += 86_400.0;
            }
            prev = Some(t);
            now = t + wraps - first.unwrap_or(t);
            first.get_or_insert(t);
            last = Some(t);
        }
        if let Some((f, g, draws)) = frame_line(&line) {
            last_world = draws > WORLD_DRAWS;
            if draws > WORLD_DRAWS {
                r.world_lines += 1;
                fps.push(f);
                gpu.push(g);
                let ms = number_before(&line, " ms/frame (").filter(|m| *m > 0.0).unwrap_or(1000.0 / f.max(0.1));
                world.push(Sample { t: now, fps: f, ms, draws, over: None, shared: None });
            } else {
                r.other_lines += 1;
            }
        } else if let Some((u, b)) = memory_line(&line) {
            if last_world && let Some(s) = world.last_mut() {
                s.over = Some(f64::from(u) - f64::from(b));
                s.shared = shared_of(&line);
            }
            used.push(f64::from(u));
            budget.push(f64::from(b));
            over += usize::from(u > b);
            r.vram_peak_mb = Some(r.vram_peak_mb.map_or(u, |p| p.max(u)));
        } else if let Some((p, s)) = xess_line(&line) {
            r.xess_windows += 1;
            if p > 0.0 && s > p * 1.2 {
                r.xess_generating += 1;
                ratios.push(s / p);
            }
        } else if let Some(n) = fsr_line(&line) {
            fsr.push(n);
        } else if let Some(mode) = fg_start(&line) {
            r.fg_mode = Some(mode);
        } else if removed_line(&line) {
            r.removed_lines += 1;
            if r.removed.is_none() {
                r.removed = Some(line.chars().take(200).collect());
            }
        }
    }
    r.fps_median = median(&mut fps);
    r.fps_p10 = percentile(&fps, 10.0);
    r.gpu_ms = median(&mut gpu);
    r.vram_median_mb = median(&mut used).map(|v| v.round() as u32);
    r.vram_budget_mb = median(&mut budget).map(|v| v.round() as u32);
    if !used.is_empty() {
        r.vram_over_pct = Some(over as f64 * 100.0 / used.len() as f64);
    }
    r.fg_ratio = median(&mut ratios);
    r.fsr_pictures = median(&mut fsr);
    normalized(&mut r, &world);
    if let (Some(a), Some(b)) = (first, last) {
        // A run past midnight: the clock went round once.
        let span = if b >= a { b - a } else { b + 86_400.0 - a };
        r.minutes = span / 60.0;
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "\
2026-12-11T18:47:06.671854Z  INFO clancy_gpu::xefg: XeSS frame generation: its swap chain presents version=\"1.3.1\" asked=2 most=2 multiplier=2
2026-12-11T18:47:06.700000Z  INFO clancy_gpu::dlssfg: frame generation by XeSS at the start, 1 generated to each frame (2x); changed in the layer's menu
2026-12-11T18:47:11.762850Z  INFO clancy_gpu::xefg: XeSS frame generation: 47.9 presents a second, 47.9 pictures shown; between presents longest 578.7 ms, 5 over 50 ms, 3 over 100 ms; 244 without inputs, 0 paused; XeLL waited 0.0 ms a present, longest 0.1
\u{1b}[2m2026-12-11T18:47:11.762986Z\u{1b}[0m \u{1b}[32m INFO\u{1b}[0m clancy_gpu::host: 47.9 fps, 20.9 ms/frame (0.3 ms preparing: copies 0.0 ms 0.0 MB; 0.0 ms on the GPU; 0.0 ms copying back 0.0 MB), 1 draws/frame; dropped per frame: 0 without a host pipeline (86948 being made), 0 indirect executions; the card about 11% busy
2026-12-11T18:47:11.763000Z  INFO clancy_gpu::host:   card memory, the system's count: the card's own in use 3100 MB of a budget of 7400 MB, the PC's shared with the card in use 300 MB of 16000 MB
2026-12-11T18:52:11.000000Z  INFO clancy_gpu::host: 58.0 fps, 17.2 ms/frame (4.1 ms preparing: copies 0.2 ms 1.0 MB; 15.0 ms on the GPU; 0.0 ms copying back 0.0 MB), 2400 draws/frame; dropped per frame: 0
2026-12-11T18:52:11.100000Z  INFO clancy_gpu::host:   card memory, the system's count: the card's own in use 7600 MB of a budget of 7400 MB, the PC's shared with the card in use 900 MB of 16000 MB
2026-12-11T18:52:16.000000Z  INFO clancy_gpu::host: 52.0 fps, 19.2 ms/frame (4.1 ms preparing: copies 0.2 ms 1.0 MB; 17.0 ms on the GPU; 0.0 ms copying back 0.0 MB), 2600 draws/frame; dropped per frame: 0
2026-12-11T18:52:16.100000Z  INFO clancy_gpu::xefg: XeSS frame generation: 52.0 presents a second, 103.5 pictures shown; between presents longest 30.0 ms, 0 over 50 ms, 0 over 100 ms; 0 without inputs, 0 paused; XeLL waited 0.0 ms a present, longest 0.1
2026-12-11T18:52:21.000000Z  INFO clancy_gpu::host: 40.0 fps, 25.0 ms/frame (4.1 ms preparing: copies 0.2 ms 1.0 MB; 22.0 ms on the GPU; 0.0 ms copying back 0.0 MB), 3000 draws/frame; dropped per frame: 0
2026-12-11T18:52:26.000000Z  INFO clancy::hooks: debug data on (CLANCY_D3D12_DRED): device removed reasons are logged
2026-12-11T18:57:05.000000Z ERROR clancy_gpu::host: host GPU failure: DXGI_ERROR_DEVICE_REMOVED (0x887A0005) at Present
2026-12-11T18:57:05.100000Z ERROR clancy_gpu::host: device removed reason 0x887A0006
";

    #[test]
    fn the_last_run_is_read_as_the_script_reads_it() {
        let r = parse(LOG);
        assert_eq!((r.world_lines, r.other_lines), (3, 1));
        // 58, 52, 40: median 52; p10 = index round(0.1 * 2) = 0 -> 40.
        assert_eq!(r.fps_median, Some(52.0));
        assert_eq!(r.fps_p10, Some(40.0));
        assert_eq!(r.gpu_ms, Some(17.0));
        assert_eq!((r.vram_peak_mb, r.vram_median_mb, r.vram_budget_mb), (Some(7600), Some(5350), Some(7400)));
        assert_eq!(r.vram_over_pct, Some(50.0));
        assert_eq!((r.xess_windows, r.xess_generating), (2, 1));
        assert!((r.fg_ratio.unwrap() - 103.5 / 52.0).abs() < 1e-9);
        assert!(r.generated());
        assert_eq!(r.fg_mode.as_deref(), Some("XeSS 2x"));
        // The DRED "data on" line is not a crash; the two after it are.
        assert_eq!(r.removed_lines, 2);
        assert!(r.removed.as_deref().unwrap().contains("host GPU failure"));
        assert!((r.minutes - (18.0 * 3600.0 + 57.0 * 60.0 + 5.1 - (18.0 * 3600.0 + 47.0 * 60.0 + 6.671854)) / 60.0).abs() < 1e-6);
    }

    /// [medicion] An hour in the world over five kinds of scene, the frames 10 % slower at the
    /// end than at the start for the same scene: the trend corrected by scene sees it.
    #[test]
    fn the_trend_is_corrected_by_scene() {
        let mut log = String::new();
        for i in 0..720u32 {
            let t = f64::from(i) * 5.0;
            let draws = [1500u32, 2500, 4200, 6500, 8500][(i % 5) as usize];
            let ms = (30.0 + 0.004 * f64::from(draws)) * (1.0 + 0.1 * t / 3600.0);
            let (h, m, s) = (10 + i * 5 / 3600, (i * 5 / 60) % 60, (i * 5) % 60);
            log.push_str(&format!("2026-12-14T{h:02}:{m:02}:{s:02}.000000Z  INFO clancy_gpu::host: {:.1} fps, {ms:.1} ms/frame (1.0 ms preparing: copies 0.1 ms 0.1 MB; 9.0 ms on the GPU; 0.0 ms copying back 0.0 MB), {draws} draws/frame; dropped per frame: 0\n", 1000.0 / ms));
            log.push_str(&format!("2026-12-14T{h:02}:{m:02}:{s:02}.000000Z  INFO clancy_gpu::host:   card memory, the system's count: the card's own in use {} MB of a budget of 6700 MB, the PC's shared with the card in use 900 MB of 15000 MB\n", 7400 + i / 2));
        }
        let r = parse(&log);
        assert!(r.fps_std.is_some_and(|f| (15.0..25.0).contains(&f)), "{:?}", r.fps_std);
        assert!(r.drop_15);
        assert!(r.drop_pct.is_some_and(|d| (-9.0..-4.0).contains(&d)), "{:?}", r.drop_pct);
        assert!(r.trend_pct_h.is_some_and(|h| (-12.0..-6.0).contains(&h)), "{:?}", r.trend_pct_h);
        assert!(r.over_last.unwrap() > r.over_first.unwrap());
        assert_eq!(r.shared_mb, Some(900.0));
    }

    #[test]
    fn percentiles_and_medians_as_python() {
        let mut v = vec![4.0, 1.0, 3.0, 2.0];
        assert_eq!(median(&mut v), Some(2.5));
        // round(0.1 * 9) = round(0.9) = 1; round(0.1 * 5) = round(0.5) = 0 (to even).
        let ten: Vec<f64> = (1..=10).map(f64::from).collect();
        assert_eq!(percentile(&ten, 10.0), Some(2.0));
        let six: Vec<f64> = (1..=6).map(f64::from).collect();
        assert_eq!(percentile(&six, 10.0), Some(1.0));
        assert_eq!(percentile(&[], 10.0), None);
    }

    #[test]
    fn an_empty_or_quiet_log() {
        let r = parse("nothing here\n");
        assert!(!r.has_frames());
        assert_eq!(r.fps_median, None);
        assert_eq!(r.removed, None);
        assert!(!r.generated());
    }
}
