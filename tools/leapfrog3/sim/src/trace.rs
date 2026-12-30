//! The log's trace, and sessions made of pieces of it.
use crate::model::{At, Event, STEP};

pub const BEGINS: f64 = 200.0;
const GOES_OVER: f64 = 20.0;
/// A quarter of an hour.
const EARLY: usize = (900.0 / STEP) as usize;

/// What Windows moved out in the log (`outside` of the trace; seconds of the log): +80 and +128 that came back by themselves, 256 for good, 174 more for four minutes,
/// 96 for ten seconds, 175 more until the trace ends.
pub const EVENTS: [Event; 6] = [
    Event { at: 1879.4, mib: 80.0, stays: Some(6.0) },
    Event { at: 1913.4, mib: 128.0, stays: Some(8.0) },
    Event { at: 2907.4, mib: 256.0, stays: None },
    Event { at: 3427.6, mib: 100.0, stays: Some(260.0) },
    Event { at: 4050.9, mib: 96.0, stays: Some(10.0) },
    Event { at: 4289.2, mib: 175.0, stays: None },
];

pub struct Trace {
    /// Every [`STEP`] from [`BEGINS`] on.
    pub ats: Vec<At>,
    pub budget: Vec<f64>,
    /// Render textures in all: they only grow.
    pub grows: Vec<f64>,
    /// (used, budget, outside, fps) of the lines every five seconds.
    pub said: Vec<[f64; 5]>,
    pub begins_on_card: f64,
}

/// `at` between the two points around it.
struct Line<'a>(&'a [(f64, f64)], usize);

impl Line<'_> {
    fn at(&mut self, t: f64) -> f64 {
        while self.1 + 1 < self.0.len() && self.0[self.1 + 1].0 <= t {
            self.1 += 1;
        }
        let (t0, v0) = self.0[self.1];
        match self.0.get(self.1 + 1) {
            Some(&(t1, v1)) if t > t0 && t1 > t0 => v0 + (v1 - v0) * (t - t0) / (t1 - t0),
            _ => v0,
        }
    }
}

pub fn read(csv: &str) -> Trace {
    let mut lines = csv.lines();
    let head: Vec<&str> = lines.next().unwrap().split(',').collect();
    let col = |name: &str| head.iter().position(|h| *h == name).unwrap();
    let rows: Vec<Vec<f64>> = lines.map(|l| l.split(',').map(|v| v.parse().unwrap_or(0.0)).collect()).collect();
    let by = |when: usize, what: &dyn Fn(&[f64]) -> f64| {
        let mut all: Vec<(f64, f64)> = Vec::new();
        for r in &rows {
            if r[when] > all.last().map_or(0.0, |l| l.0) {
                all.push((r[when], what(r)));
            }
        }
        all
    };
    let (t, said) = (col("t"), col("files_t"));
    let used = by(t, &|r| r[col("used")]);
    let room = by(t, &|r| r[col("budget")]);
    let card = by(said, &|r| r[col("files_card")]);
    let files = by(said, &|r| r[col("files_card")] + r[col("files_beside")]);
    let least = by(said, &|r| r[col("rt_first")]);
    let grows = by(said, &|r| r[col("rt_total")]);
    let rays = by(said, &|r| r[col("rays_mib")]);
    let ends = used.last().unwrap().0;
    let n = ((ends - BEGINS) / STEP) as usize;
    let mut l = [&used, &room, &card, &files, &least, &grows, &rays].map(|v| Line(v, 0));
    let mut out = Trace { ats: Vec::with_capacity(n), budget: Vec::with_capacity(n), grows: Vec::with_capacity(n), said: Vec::new(), begins_on_card: 0.0 };
    for i in 0..n {
        let [used, room, card, files, least, grows, rays] = l.each_mut().map(|l| l.at(BEGINS + i as f64 * STEP));
        if i == 0 {
            out.begins_on_card = card;
        }
        out.ats.push(At { exo: used - card, files, least, rays });
        out.budget.push(room);
        out.grows.push(grows);
    }
    out.said = rows
        .iter()
        .filter(|r| r[col("kind")] == 0.0 && r[t] >= BEGINS)
        .map(|r| [r[t], r[col("used")], r[col("budget")], r[col("outside")], r[col("fps")]])
        .collect();
    out
}

/// SplitMix64: the same numbers everywhere.
pub struct Dice(pub u64);

impl Dice {
    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    fn upto(&mut self, n: usize) -> usize {
        (self.next() * n as f64) as usize
    }
}

impl Trace {
    /// Render textures in all after `t` seconds of a session: the log's, and beyond its end as over its last half hour.
    fn grown(&self, t: f64) -> f64 {
        let n = self.grows.len();
        let i = (t / STEP) as usize;
        let half = (1800.0 / STEP) as usize;
        let slope = (self.grows[n - 1] - self.grows[n - 1 - half]) / half as f64;
        self.grows.get(i).copied().unwrap_or(self.grows[n - 1] + slope * (i + 1).saturating_sub(n) as f64)
    }

    /// A session of `seconds` made of stretches of one to four minutes of the log, each going over into the next within
    /// [`GOES_OVER`] seconds; what grows with the time does so with the session's own. The first quarter of an hour comes from the log's first 25 minutes (memory was
    /// still filling up), the rest from behind its first quarter.
    pub fn session(&self, dice: &mut Dice, seconds: f64) -> Vec<At> {
        let n = (seconds / STEP) as usize;
        let mut out: Vec<At> = Vec::with_capacity(n);
        let own = |i: usize| self.ats[i].exo - self.grows[i];
        let mut last = None::<f64>;
        while out.len() < n {
            let len = ((60.0 + 180.0 * dice.next()) / STEP) as usize;
            let [first, end] = if out.len() < EARLY { [0, 5 * EARLY / 3] } else { [EARLY, self.ats.len()] };
            let at = first + dice.upto(end - len - first);
            let gap = last.map_or(0.0, |l| l - own(at));
            for i in at..at + len {
                if out.len() < n {
                    let t = out.len() as f64 * STEP;
                    let goes = (1.0 - (i - at) as f64 * STEP / GOES_OVER).max(0.0);
                    out.push(At { exo: own(i) + gap * goes + self.grown(t), ..self.ats[i] });
                }
            }
            last = Some(own(at + len - 1));
        }
        out
    }
}
