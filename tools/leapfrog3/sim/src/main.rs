//! larp-leapfrog 3: what the fork's memory logic does over a session, without a card (`docs/LEAPFROG3-SIM.md`).
//!
//!     cargo run --release                     the tables, on the console
//!     cargo run --release -- --write FILE     into FILE, between its two marks
//!     cargo run --release -- --check FILE     fails if FILE holds others
//!     ... --sessions N                        fewer sessions than 1000, for a quick look
mod model;
mod rooms;
mod trace;

use std::fmt::Write;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use model::*;
use trace::{BEGINS, Dice, EVENTS, Trace};

const SEED: u64 = 3_130_047;
const SESSION: f64 = 7200.0;
const BUDGETS: [f64; 3] = [6278.0, 6646.0, 7071.0];
/// Longer frames per 256 MiB outside the card, and per 256 MiB of files' textures beside it: [least, taken, most].
const SLOWER_OUTSIDE: [f64; 3] = [0.03, 0.08, 0.19];
const SLOWER_BESIDE: [f64; 3] = [0.0, 0.03, 0.06];

fn trace() -> Trace {
    trace::read(include_str!("../trace_rx6600.csv"))
}

/// What is supposed of the card, of Windows and of upstream (3.1.9 on a Radeon, with its switches as they come) where nothing else is said.
/// (`back_buffers`, `back_files`: `docs/LEAPFROG3-SIM.md` says how the code leads to them.)
const USUAL: Physics =
    Physics { rate: 16.0, over_by: 50.0, lasting: 0.0, passing: 0.0, back: 0.5, back_buffers: 0.7, back_files: 0.8, rays_stay: true, dead_first: 1.0, may_sleep: 0.75, sleep_rate: 32.0, upstream: Upstream::V319, pictures_sleep: true, card_reclaim: true };

/// The log's chances: how many of them ended in a lasting move out (3: minutes 48, 57 and 71), how many in a passing one (3).
fn physics(tr: &Trace, over_by: f64) -> (Physics, u32) {
    let ph = Physics { over_by, ..USUAL };
    // (Counted as the log's own upstream would have had them: nothing slept there.)
    let chances = play(&tr.ats, |i| tr.budget[i], tr.begins_on_card, None, Physics { upstream: Upstream::V313, ..ph }, &Windows::Measured(&[])).chances;
    let each = 3.0 / f64::from(chances);
    (Physics { lasting: each, passing: each, ..ph }, chances)
}

#[derive(Clone, Copy)]
struct Case {
    fork: Option<Fork>,
    ph: Physics,
    /// None: one of [`BUDGETS`] for each session.
    budget: Option<f64>,
    more: f64,
}

/// What a session came to; fps as the change of the time a frame takes against nothing outside and nothing beside.
#[derive(Clone, Copy, Default)]
struct Came {
    first: Option<f64>,
    minutes: f64,
    mib_min: f64,
    live: f64,
    live_minutes: f64,
    asleep: f64,
    beside: f64,
    squeezes: f64,
    squeeze_s: f64,
    in_vain: f64,
    reclaims: f64,
    sent: f64,
}

fn came(o: &Out) -> Came {
    Came {
        first: o.first,
        minutes: o.minutes,
        mib_min: o.mib_min,
        live: o.live,
        live_minutes: o.live_minutes,
        asleep: o.asleep,
        beside: o.beside,
        squeezes: o.squeezes.into(),
        squeeze_s: o.squeeze_s,
        in_vain: o.in_vain.into(),
        reclaims: o.reclaims.into(),
        sent: o.sent,
    }
}

/// Every session through every case, on as many threads as there are: the same sessions and the same luck for all.
fn sessions(tr: &Trace, n: usize, whole_trace: bool, cases: &[Case]) -> Vec<Vec<Came>> {
    let next = AtomicUsize::new(0);
    let one = |s: usize| {
        let mut dice = Dice(SEED + 1_000_003 * s as u64);
        let ats = if whole_trace { tr.ats.clone() } else { tr.session(&mut dice, SESSION) };
        let luck: Vec<[f64; 3]> = (0..=(ats.len() as f64 * STEP / SLOT) as usize).map(|_| [dice.next(), dice.next(), dice.next()]).collect();
        let own = BUDGETS[s % 3];
        cases
            .iter()
            .map(|c| {
                let shifted: Vec<At>;
                let ats = if c.more == 0.0 {
                    &ats
                } else {
                    shifted = ats.iter().map(|a| At { exo: a.exo + c.more, ..*a }).collect();
                    &shifted
                };
                let budget = c.budget.unwrap_or(own);
                came(&play(ats, |i| if whole_trace { tr.budget[i] } else { budget }, tr.begins_on_card, c.fork, c.ph, &Windows::Chance(&luck)))
            })
            .collect::<Vec<_>>()
    };
    let mut all: Vec<(usize, Vec<Came>)> = std::thread::scope(|scope| {
        let work = || {
            let mut mine = Vec::new();
            loop {
                let s = next.fetch_add(1, Relaxed);
                if s >= n {
                    return mine;
                }
                mine.push((s, one(s)));
            }
        };
        let threads: Vec<_> = (0..std::thread::available_parallelism().map_or(4, usize::from)).map(|_| scope.spawn(work)).collect();
        threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    all.sort_by_key(|a| a.0);
    (0..cases.len()).map(|c| all.iter().map(|(_, r)| r[c]).collect()).collect()
}

fn mean(all: &[Came], of: impl Fn(&Came) -> f64) -> f64 {
    all.iter().map(of).sum::<f64>() / all.len() as f64
}

fn part(mut all: Vec<f64>, p: f64) -> f64 {
    all.sort_by(f64::total_cmp);
    all[((all.len() - 1) as f64 * p).round() as usize]
}

/// Percent of the sessions with a lasting move out by minute `m`.
fn by(all: &[Came], m: f64) -> f64 {
    100.0 * mean(all, |c| f64::from(u8::from(c.first.is_some_and(|f| f <= m * 60.0))))
}

/// Change of fps against `without`, percent: least, taken, most.
fn faster(with: &[Came], without: &[Came]) -> [f64; 3] {
    let out = (mean(without, |c| c.live) - mean(with, |c| c.live)) / 256.0;
    let beside = (mean(with, |c| c.beside) - mean(without, |c| c.beside)) / 256.0;
    // (The least: little for what is outside, much for what lies beside.)
    [0, 1, 2].map(|i| 100.0 * ((SLOWER_OUTSIDE[i] * out - SLOWER_BESIDE[2 - i] * beside).exp() - 1.0))
}

/// How many are held against each other.
const N: usize = 4;
const FORKS: [(&str, Option<Fork>); N] = [
    ("sin fork (3.1.9)", None),
    ("fork 3.0 (cuenta vieja)", Some(Fork::BEFORE)),
    ("PRUEBA 1: 3.3 sobre 3.1.9, por defecto", Some(Fork::REAL)),
    ("PRUEBA 2: 3.3 + RECLAIM + SQUEEZE", Some(Fork::FULL)),
];

fn table(out: &mut String, first: &str, rows: &[(String, &[Came], &[Came])]) {
    writeln!(out, "| {first} | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |").unwrap();
    writeln!(out, "|---|---|---|---|---|---|---|---|---|---|---|---|").unwrap();
    for (name, a, without) in rows {
        let m = |p| part(a.iter().map(|c| c.minutes).collect(), p);
        let f = faster(a, without);
        let some: Vec<Came> = a.iter().filter(|c| c.squeezes > 0.0).copied().collect();
        writeln!(
            out,
            "| {name} | {:.0} % | {:.0} % | {:.0} % | {:.0} / {:.0} / {:.0} | {:.0} | {:.1} ({:.1}) | {:.0} | {:.2} | {:.0} | {:.0} | {:+.1} % ({:+.1} a {:+.1}) |",
            by(a, 30.0),
            by(a, 60.0),
            by(a, 120.0),
            m(0.5),
            m(0.9),
            m(0.95),
            mean(a, |c| c.mib_min),
            mean(a, |c| c.squeezes),
            mean(a, |c| c.in_vain),
            if some.is_empty() { 0.0 } else { mean(&some, |c| c.squeeze_s) },
            mean(a, |c| c.reclaims),
            mean(a, |c| c.sent),
            mean(a, |c| c.beside),
            f[1],
            f[0],
            f[2],
        )
        .unwrap();
    }
    out.push('\n');
}

fn report(n: usize) -> String {
    let tr = trace();
    let (ph, chances) = physics(&tr, 50.0);
    let mut out = String::new();
    let w = &mut out;

    // 1. The log again.
    let again = |fork, ph| play(&tr.ats, |i| tr.budget[i], tr.begins_on_card, fork, ph, &Windows::Measured(&EVENTS));
    // (The log is of an upstream before 3.1.6: its reclaim waited to be asked for, and for 384 MiB.)
    let base = again(None, Physics { upstream: Upstream::V313, ..ph });
    let off: Vec<f64> = tr
        .said
        .iter()
        .filter_map(|s| base.used.get(((s[0] - BEGINS) / 5.0).round() as usize).map(|u| u.0 - s[1]))
        .collect();
    writeln!(w, "### T1. El modelo contra el log (sin fork)\n").unwrap();
    writeln!(w, "| | log | modelo |\n|---|---|---|").unwrap();
    let log_out: f64 = tr.said.iter().map(|s| s[3] * 5.0 / 60.0).sum();
    writeln!(w, "| uso, error medio absoluto / sesgo (MiB) | – | {:.0} / {:+.0} |", off.iter().map(|v| v.abs()).sum::<f64>() / off.len() as f64, off.iter().sum::<f64>() / off.len() as f64).unwrap();
    writeln!(w, "| primera democión sostenida (min) | 48.5 | {:.1} |", (base.first.unwrap_or(0.0) + BEGINS) / 60.0).unwrap();
    writeln!(w, "| MiB·min afuera | {log_out:.0} | {:.0} |", base.mib_min).unwrap();
    writeln!(w, "| momentos > 50 MiB sobre el budget (máx. 1/min) | – | {chances} → 3 sostenidas, 3 pasajeras |\n").unwrap();

    writeln!(w, "### T2. Traza real, con las demociones del log donde el uso simulado también pasa el budget\n").unwrap();
    writeln!(w, "| | primera sostenida (min) | MiB·min | min ≥128 afuera | squeezes (en vano) | reclaims | MiB a RAM | al lado (media) |\n|---|---|---|---|---|---|---|---|").unwrap();
    for (name, fork) in FORKS {
        let o = again(fork, ph);
        let first = o.first.map_or("nunca".into(), |f| format!("{:.1}", (f + BEGINS) / 60.0));
        writeln!(w, "| {name} | {first} | {:.0} | {:.1} | {} ({}) | {} | {:.0} | {:.0} |", o.mib_min, o.minutes, o.squeezes, o.in_vain, o.reclaims, o.sent, o.beside).unwrap();
    }
    w.push('\n');

    let case = |fork| Case { fork, ph, budget: None, more: 0.0 };
    let each = |ph: Physics, budget, more| FORKS.map(|(_, fork)| Case { fork, ph, budget, more });
    writeln!(w, "### T3. La misma traza ({:.0} min), {n} veces con la suerte de Windows al azar\n", tr.ats.len() as f64 * STEP / 60.0).unwrap();
    let r = sessions(&tr, n, true, &FORKS.map(|(_, f)| case(f)));
    table(w, "", &std::array::from_fn::<_, N, _>(|i| (FORKS[i].0.to_owned(), &r[i][..], &r[0][..])));

    // 2. Sessions.
    let mut cases = FORKS.map(|(_, f)| case(f)).to_vec();
    let mut names: Vec<(usize, String, usize)> = Vec::new();
    for b in BUDGETS {
        for (c, (name, _)) in each(ph, Some(b), 0.0).into_iter().zip(FORKS) {
            names.push((4, format!("budget {b:.0}, {name}"), cases.len() / N * N));
            cases.push(c);
        }
    }
    for m in [0, 200, 250, 300, 350, 400, 500] {
        names.push((9, format!("MARGIN {m}"), 0));
        cases.push(case(Some(Fork { margin: m, ..Fork::REAL })));
    }
    for (t, fork) in [(5, Fork::FULL), (6, Fork { net: false, ..Fork::FULL })] {
        let with = Fork { trigger: 128, sustain: 15, ..fork };
        let mut add = |name: String, f: Fork| {
            names.push((t, name, 0));
            cases.push(case(Some(f)));
        };
        for m in [200, 250, 300, 350, 400, 500] {
            add(format!("MARGIN {m}"), Fork { margin: m, ..with });
        }
        for m in [256, 384, 448, 640] {
            add(format!("SQUEEZE {m}"), Fork { squeeze: m, ..with });
        }
        for m in [128, 192, 256] {
            add(format!("umbral {m}"), Fork { trigger: m, ..with });
        }
        for m in [10, 15, 20, 30] {
            add(format!("espera {m} s"), Fork { sustain: m, ..with });
        }
        add("MARGIN 0".into(), Fork { margin: 0, ..with });
    }
    while cases.len() % N != 0 {
        names.push((0, String::new(), 0));
        cases.push(case(None));
    }
    let mut doubts: Vec<(String, Physics, f64)> = Vec::new();
    for back in [0.0, 1.0] {
        doubts.push((format!("reclaim recupera {:.0} %", back * 100.0), ph.reaching(back), 0.0));
    }
    doubts.push(("reclaim recupera 50 % (3.1.9 no alcanza más que 3.1.8)".into(), ph.reaching(0.5), 0.0));
    doubts.push(("los rayos no se quedan (`CLANCY_RT_STAYS_MAPPED=0`)".into(), Physics { rays_stay: false, ..ph }, 0.0));
    for (lasting, say) in [(0.07, "5 %"), (0.36, "95 %")] {
        doubts.push((format!("prob. sostenida {:.0} % (extremo {say})", lasting * 100.0), Physics { lasting, ..ph }, 0.0));
    }
    for over_by in [0.0, 100.0] {
        doubts.push((format!("cuenta desde +{over_by:.0} MiB"), physics(&tr, over_by).0, 0.0));
    }
    for rate in [6.0, 32.0] {
        doubts.push((format!("mudanza {rate:.0} MiB/s"), Physics { rate, ..ph }, 0.0));
    }
    doubts.push(("el juego pide +150 MiB".into(), ph, 150.0));
    let less = doubts.len();
    for more in [-150.0, -300.0, -450.0, -600.0] {
        doubts.push((format!("{more:+.0} MiB"), ph, more));
    }
    for (k, (name, ph, more)) in doubts.into_iter().enumerate() {
        let at = cases.len();
        for (c, (which, _)) in each(ph, None, more).into_iter().zip(FORKS) {
            names.push((if k < less { 7 } else { 8 }, format!("{name}: {which}"), at));
            cases.push(c);
        }
    }
    let r = sessions(&tr, n, false, &cases);

    writeln!(w, "### T4. Monte Carlo: {n} sesiones de {:.0} min, budget 6278/6646/7071 por tercios, semilla {SEED}\n", SESSION / 60.0).unwrap();
    let mut rows: Vec<(String, &[Came], &[Came])> = (0..N).map(|i| (FORKS[i].0.to_owned(), &r[i][..], &r[0][..])).collect();
    let of = |t: usize| names.iter().enumerate().filter(move |(_, n)| n.0 == t).map(|(i, (_, name, base))| (name.clone(), &r[i + N][..], &r[*base][..]));
    rows.extend(of(4));
    table(w, "", &rows);
    for (t, head) in [
        (9, "T5a. PRUEBA 1 (por defecto: sin squeeze ni reclaim del fork): solo el margen"),
        (5, "T5. Barrido con PRUEBA 2 (`CLANCY_FORK_SQUEEZE=1`, `CLANCY_FORK_RECLAIM=1`; un parámetro por vez; el resto: 300 / 256 / 128 / 15)"),
        (6, "T6. El mismo barrido con la cuenta vieja (`CLANCY_FORK_ROOM_NET=0`)"),
        (7, "T7. Sensibilidad a lo que se supone"),
        (8, "T8. Cuánto cambia si otra cosa (RT, streaming, reserva) hace que el juego pida menos (fps: solo por memoria)"),
    ] {
        writeln!(w, "### {head}\n").unwrap();
        table(w, "", &of(t).collect::<Vec<_>>());
    }

    // 3. Whether the sessions look like the log.
    writeln!(w, "### T9. Las sesiones sintéticas contra el log (sin fork, budget 6646)\n").unwrap();
    writeln!(w, "| | log | sintéticas |\n|---|---|---|").unwrap();
    let mut made: Vec<Vec<f64>> = Vec::new();
    for s in 0..n.min(200) {
        let mut dice = Dice(SEED + 1_000_003 * s as u64);
        let ats = tr.session(&mut dice, SESSION);
        made.push(play(&ats, |_| 6646.0, tr.begins_on_card, None, ph, &Windows::Measured(&[])).used.iter().map(|u| u.0).collect());
    }
    let log: Vec<Vec<f64>> = vec![tr.said.iter().map(|s| s[1]).collect()];
    let look = |all: &[Vec<f64>]| {
        let free: Vec<f64> = all.iter().flatten().map(|u| 6646.0 - u).collect();
        let jumps: Vec<f64> = all.iter().flat_map(|a| a.windows(2).map(|w| w[1] - w[0])).collect();
        let over = 100.0 * free.iter().filter(|f| **f < 0.0).count() as f64 / free.len() as f64;
        (format!("{:.0} / {:.0} / {:.0}", part(free.clone(), 0.05), part(free.clone(), 0.5), part(free, 0.95)), format!("{:+.0} / {:+.0}", part(jumps.clone(), 0.95), part(jumps, 0.99)), format!("{over:.1} %"))
    };
    let (a, b) = (look(&log), look(&made));
    writeln!(w, "| margen p5/p50/p95 (MiB) | {} | {} |\n| salto en 5 s p95/p99 (MiB) | {} | {} |\n| tiempo sobre el budget | {} | {} |", a.0, b.0, a.1, b.1, a.2, b.2).unwrap();

    // 4. The test in the game (`render/fork_pressure.rs`), in advance.
    for (n, (press, took)) in PRESSES.into_iter().enumerate() {
        let which = ["a", "b"][n];
        writeln!(w, "\n### T10{which}. La prueba de presión por adelantado, con {press:.0} MiB: segundos desde que se sueltan hasta que afuera < 64 MiB ({took:.0} MiB sacados; budget 6646; 15 min)\n").unwrap();
        writeln!(w, "| uso sin texturas de archivos (MiB) | sin fork | fork 3.0 (cuenta vieja) | PRUEBA 1 | PRUEBA 2 | cualquiera, si el reclaim no alcanza lo sacado |\n|---|---|---|---|---|---|").unwrap();
        for exo in [6150.0, 6250.0, 6350.0, 6450.0, 6550.0] {
            let row = [(None, 1.0), (Some(Fork::BEFORE), 1.0), (Some(Fork::REAL), 1.0), (Some(Fork::FULL), 1.0), (Some(Fork::FULL), 0.0)].map(|(fork, back)| pressed(press, took, exo, fork, ph.reaching(back)));
            writeln!(w, "| {exo:.0} | {} |", row.join(" | ")).unwrap();
        }
    }
    writeln!(w, "\n### T11. Un solo dueño, las muertas que duermen (3.1.8) y el reclaim completo (3.1.9): las sesiones de T4, según qué saca Windows primero y qué alcanza el reclaim\n").unwrap();
    out.push_str(&owners(&tr, ph, n));
    out.push_str(&measured(ph));
    out
}

/// leapfrog3.1 against the owner and upstream's sleepers, by what Windows takes first and what the reclaim reaches.
fn owners(tr: &Trace, ph: Physics, n: usize) -> String {
    // (The upstream it stands on or is, and upstream's two switches.)
    let on = |upstream| move |ph: Physics| Physics { upstream, ..ph };
    let quiet = |ph: Physics| Physics { pictures_sleep: false, card_reclaim: false, ..ph };
    let awake = |ph: Physics| Physics { pictures_sleep: false, ..ph };
    let loose = |ph: Physics| Physics { rays_stay: false, ..ph };
    let forks: [(&str, Option<Fork>, &dyn Fn(Physics) -> Physics); 12] = [
        ("sin fork (3.1.6)", None, &on(Upstream::V316)),
        ("sin fork (3.1.8)", None, &on(Upstream::V318)),
        ("sin fork (3.1.9)", None, &on(Upstream::V319)),
        ("3.1", Some(Fork::V31), &on(Upstream::V318)),
        ("3.2: PRUEBA 1 sobre 3.1.6", Some(Fork { upstream: Upstream::V316, ..Fork::REAL }), &on(Upstream::V318)),
        ("3.3: PRUEBA 1 sobre 3.1.8", Some(Fork { upstream: Upstream::V318, ..Fork::REAL }), &on(Upstream::V318)),
        ("PRUEBA 1 (3.3 sobre 3.1.9, por defecto)", Some(Fork::REAL), &on(Upstream::V319)),
        ("PRUEBA 1 sin que los rayos se queden (`CLANCY_RT_STAYS_MAPPED=0`)", Some(Fork::REAL), &loose),
        ("PRUEBA 1 sin dormir (`CLANCY_NATIVE_PICTURES_SLEEP=0`)", Some(Fork::REAL), &awake),
        ("PRUEBA 1 quieta (sin dormir ni reclaim; los rayos se quedan igual)", Some(Fork::REAL), &quiet),
        ("PRUEBA 2 sin owner", Some(Fork { owner: false, ..Fork::FULL }), &on(Upstream::V319)),
        ("PRUEBA 2", Some(Fork::FULL), &on(Upstream::V319)),
    ];
    let worlds = [
        ("primero las muertas, reclaim según el código (50 %; 3.1.9: 70/80 %)", ph),
        ("primero las muertas, reclaim 50 % también en 3.1.9", ph.reaching(0.5)),
        ("primero las muertas, reclaim 100 %", ph.reaching(1.0)),
        ("ninguna muerta entre lo que sale, reclaim según el código", Physics { dead_first: 0.0, ..ph }),
        ("ninguna muerta entre lo que sale, reclaim 100 %", Physics { dead_first: 0.0, ..ph }.reaching(1.0)),
        ("primero las muertas, reclaim según el código, duerme la mitad", Physics { may_sleep: 0.5, ..ph }),
    ];
    let cases: Vec<Case> = worlds.iter().flat_map(|(_, ph)| forks.iter().map(|(_, fork, with)| Case { fork: *fork, ph: with(*ph), budget: None, more: 0.0 })).collect();
    let r = sessions(tr, n, false, &cases);
    let mut w = String::new();
    writeln!(w, "| | P30 | P60 | P120 | min ≥128 afuera p50/p90 | min ≥128 de lo que hace falta p50/p90 | MiB afuera que hacen falta (media) | MiB dormidos (media) | squeezes (en vano) | reclaims | MiB a RAM | fps vs sin fork |").unwrap();
    writeln!(w, "|---|---|---|---|---|---|---|---|---|---|---|---|").unwrap();
    for (i, a) in r.iter().enumerate() {
        let m = |of: fn(&Came) -> f64, p| part(a.iter().map(of).collect(), p);
        let f = faster(a, &r[i / forks.len() * forks.len()]);
        writeln!(
            w,
            "| {}: {} | {:.0} % | {:.0} % | {:.0} % | {:.0} / {:.0} | {:.0} / {:.0} | {:.0} | {:.0} | {:.1} ({:.1}) | {:.2} | {:.0} | {:+.1} % ({:+.1} a {:+.1}) |",
            worlds[i / forks.len()].0,
            forks[i % forks.len()].0,
            by(a, 30.0),
            by(a, 60.0),
            by(a, 120.0),
            m(|c| c.minutes, 0.5),
            m(|c| c.minutes, 0.9),
            m(|c| c.live_minutes, 0.5),
            m(|c| c.live_minutes, 0.9),
            mean(a, |c| c.live),
            mean(a, |c| c.asleep),
            mean(a, |c| c.squeezes),
            mean(a, |c| c.in_vain),
            mean(a, |c| c.reclaims),
            mean(a, |c| c.sent),
            f[1],
            f[0],
            f[2],
        )
        .unwrap();
    }
    w
}

/// A session that was measured with 3.2 on 3.1.4 (`docs/LEAPFROG3-SIM.md`, T12): MiB when it began and a quarter of an hour later.
struct Measured {
    budget: f64,
    rays: [f64; 2],
    triangles: [f64; 2],
    bench: f64,
    buffers: [f64; 2],
    render: [f64; 2],
    dead: [f64; 2],
    /// The files' textures on the card, and beside it when it ended.
    files_on_card: [f64; 2],
    files_beside: f64,
    used: [f64; 2],
}

const MEASURED: Measured = Measured {
    budget: 6758.0,
    rays: [160.0, 986.0],
    triangles: [42.0, 246.0],
    bench: 256.0,
    buffers: [1584.0, 2188.0],
    render: [1685.0, 1860.0],
    dead: [70.0, 254.0],
    files_on_card: [696.0, 460.0],
    files_beside: 688.0,
    used: [5939.0, 7526.0],
};
/// It grew for so long, and went on for two minutes.
const GREW: f64 = 900.0;
const WENT_ON: f64 = 1020.0;

/// The measured session again, with what rays take scaled by `rays` (and no bench without them): the peak over the budget, when it was first
/// over it, MiB asleep and MiB of the files' textures on the card at the end, and how far over the budget it ended.
#[cfg(test)]
fn measured_with(ph: Physics, fork: Option<Fork>, rays: f64) -> [f64; 5] {
    measured_as(ph, fork, MEASURED.rays.map(|r| r * rays), rays)
}

/// What the structures took in another session of the same player's, with `CLANCY_FORK_RT=min` (3.2 on 3.1.6): 350 to 580 MiB.
const RAYS_AT_MIN: [f64; 2] = [350.0, 580.0];

/// The same with the structures' memory as given, and the triangles beside them scaled by `beside` (nought: no rays at all, and no bench).
fn measured_as(ph: Physics, fork: Option<Fork>, rays: [f64; 2], beside: f64) -> [f64; 5] {
    let m = &MEASURED;
    // (Of the files' textures no more left the card than did: the others are held to it, as whatever else DXGI counted and the line did not name.)
    let leave = m.files_on_card[0] - m.files_on_card[1];
    let other = m.used[0] - leave - m.rays[0] - m.triangles[0] - m.bench - m.buffers[0] - m.render[0];
    let ats: Vec<At> = (0..(WENT_ON / STEP) as usize)
        .map(|i| {
            let k = (i as f64 * STEP / GREW).min(1.0);
            let at = |v: [f64; 2]| v[0] + (v[1] - v[0]) * k;
            let bench = if beside > 0.0 { m.bench } else { 0.0 };
            At { exo: other + at(rays) + beside * at(m.triangles) + bench + at(m.buffers) + at(m.render), files: m.files_beside, least: at(m.dead), rays: 0.0 }
        })
        .collect();
    let o = play(&ats, |_| m.budget, leave, fork, ph, &Windows::Measured(&[]));
    let over = |u: &(f64, f64)| u.0 - m.budget;
    let peak = o.used.iter().map(over).fold(f64::MIN, f64::max);
    let first = o.used.iter().position(|u| over(u) > 0.0).map_or(f64::NAN, |i| i as f64 * 5.0 / 60.0);
    [peak, first, o.slept, m.files_on_card[1] + o.used.last().map_or(0.0, |u| u.1), o.used.last().map_or(0.0, |u| u.0 - m.budget)]
}

fn measured(ph: Physics) -> String {
    let mut w = String::new();
    let m = &MEASURED;
    writeln!(w, "\n### T12. La sesión medida con 3.2 sobre 3.1.4 (17 min, budget {:.0}; solo salen de la placa las {:.0} MiB de texturas de archivos que salieron): uso {:.0} → {:.0} MiB; rayos {:.0} → {:.0}, triángulos {:.0} → {:.0}, buffers {:.0} → {:.0}, texturas de render {:.0} → {:.0} (muertas {:.0} → {:.0})\n", m.budget, m.files_on_card[0] - m.files_on_card[1], m.used[0], m.used[1], m.rays[0], m.rays[1], m.triangles[0], m.triangles[1], m.buffers[0], m.buffers[1], m.render[0], m.render[1], m.dead[0], m.dead[1]).unwrap();
    writeln!(w, "| | pico sobre el budget (MiB) | pasa el budget en el min | MiB dormidos al final | archivos en placa al final (MiB) | sobre el budget al final (MiB) |\n|---|---|---|---|---|---|").unwrap();
    let old = Physics { upstream: Upstream::V316, ..ph };
    let on_318 = Some(Fork { upstream: Upstream::V318, ..Fork::REAL });
    let whole = |rays: f64| (MEASURED.rays.map(|r| r * rays), rays);
    let at_min = (RAYS_AT_MIN, RAYS_AT_MIN[1] / MEASURED.rays[1]);
    let rows: [(&str, Physics, Option<Fork>, ([f64; 2], f64)); 11] = [
        ("3.1.6 sin fork", old, None, whole(1.0)),
        ("3.2 (PRUEBA 1 sobre 3.1.6): lo medido", ph, Some(Fork { upstream: Upstream::V316, ..Fork::REAL }), whole(1.0)),
        ("3.3 sobre 3.1.8 (PRUEBA 1)", ph, on_318, whole(1.0)),
        ("3.1.9 sin fork", ph, None, whole(1.0)),
        ("3.3 sobre 3.1.9 (PRUEBA 1)", ph, Some(Fork::REAL), whole(1.0)),
        ("3.3 sobre 3.1.9, si durmieran todas las muertas", Physics { may_sleep: 1.0, ..ph }, Some(Fork::REAL), whole(1.0)),
        ("3.3 sobre 3.1.9 quieta (sin dormir ni reclaim)", Physics { pictures_sleep: false, card_reclaim: false, ..ph }, Some(Fork::REAL), whole(1.0)),
        ("RECOMENDADA RX 6600: 3.1.9 + `RT=min`, rayos como se midieron con `RT=min` (350 → 580 MiB)", ph, Some(Fork::REAL), at_min),
        ("3.1.9 + `RT=min`, si los rayos bajaran a la mitad (SUPUESTO)", ph, Some(Fork::REAL), whole(0.5)),
        ("3.1.9 + `RT=min` quieta", Physics { pictures_sleep: false, card_reclaim: false, ..ph }, Some(Fork::REAL), at_min),
        ("RT APAGADO: 3.1.9 + `RT=off` (sin rayos ni bench)", ph, Some(Fork::REAL), whole(0.0)),
    ];
    for (name, ph, fork, (rays, beside)) in rows {
        let [peak, first, asleep, card, ends] = measured_as(ph, fork, rays, beside);
        let first = if first.is_nan() { "nunca".to_owned() } else { format!("{first:.1}") };
        writeln!(w, "| {name} | {peak:+.0} | {first} | {asleep:.0} | {card:.0} | {ends:+.0} |").unwrap();
    }
    w
}

/// MiB the test takes, and MiB Windows is supposed to move out for it: the first time (`docs/LEAPFROG3-SIM.md`), and the whole of it.
const PRESSES: [(f64, f64); 2] = [(384.0, 128.0), (768.0, 256.0)];

/// The test's usual course: a minute, then 64 MiB more each second up to `press`, held for 90 s, and gone. Seconds until what Windows took is back.
fn pressed(press: f64, took: f64, exo: f64, fork: Option<Fork>, ph: Physics) -> String {
    let full = 60.0 + press / 64.0;
    let gone = full + 90.0;
    let ats: Vec<At> = (0..(900.0 / STEP) as usize)
        .map(|i| {
            let t = i as f64 * STEP;
            let held = if t < 60.0 || t >= gone { 0.0 } else { ((t - 60.0).floor() * 64.0 + 64.0).min(press) };
            At { exo: exo + held, files: 1100.0, least: 223.0, rays: 0.0 }
        })
        .collect();
    let took = [Event { at: BEGINS + full, mib: took, stays: None }];
    // (All of it is missed, or nobody could say when it is back.)
    let ph = Physics { dead_first: 0.0, ..ph };
    // (With so little pressed the card may never be over its budget: then Windows takes nothing, and there is nothing to wait for.)
    let Some(last) = play(&ats, |_| 6646.0, 6570.0 - exo, fork, ph, &Windows::Measured(&took)).last else { return "no saca nada".into() };
    if last < 890.0 { format!("{:.0} s", (last - gone).max(0.0)) } else { "no vuelve".into() }
}

const MARKS: [&str; 2] = ["<!-- tablas: tools/leapfrog3/sim -->\n", "<!-- fin de las tablas -->\n"];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let after = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1));
    let tables = report(after("--sessions").map_or(1000, |n| n.parse().expect("a number")));
    print!("{tables}");
    let Some(path) = after("--write").or(after("--check")) else { return };
    let text = std::fs::read_to_string(path).expect("the report").replace("\r\n", "\n");
    let (before, rest) = text.split_once(MARKS[0]).expect("its first mark");
    let (there, behind) = rest.split_once(MARKS[1]).expect("its second mark");
    if after("--write").is_some() {
        std::fs::write(path, format!("{before}{}{tables}{}{behind}", MARKS[0], MARKS[1])).unwrap();
    } else if there != tables {
        eprintln!("the tables in {path} are not these");
        std::process::exit(1);
    } else {
        eprintln!("the tables in {path} are these");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn again(tr: &Trace, fork: Option<Fork>, ph: Physics) -> Out {
        play(&tr.ats, |i| tr.budget[i], tr.begins_on_card, fork, ph, &Windows::Measured(&EVENTS))
    }

    #[test]
    fn without_the_fork_the_model_does_what_the_log_says() {
        let tr = trace();
        let then = Physics { upstream: Upstream::V313, pictures_sleep: false, ..physics(&tr, 50.0).0 };
        let o = again(&tr, None, then);
        let off: f64 = tr.said.iter().filter_map(|s| o.used.get(((s[0] - BEGINS) / 5.0).round() as usize).map(|u| (u.0 - s[1]).abs())).sum::<f64>() / tr.said.len() as f64;
        assert!(off < 50.0, "{off} MiB off on average");
        assert!(o.first.is_some_and(|f| (f + BEGINS - 2907.0).abs() < 10.0), "{:?}", o.first);
        assert_eq!((o.squeezes, o.reclaims), (0, 0));
        // 3.1.6 on the same card: its reclaim comes by itself, since more than 256 MiB are outside.
        assert!(again(&tr, None, Physics { upstream: Upstream::V316, ..then }).reclaims > 0);
    }

    #[test]
    fn the_variant_with_the_usual_numbers_is_the_real_module() {
        let tr = trace();
        let ph = physics(&tr, 50.0).0.reaching(1.0);
        for (margin, fork) in [(0, Fork::FULL), (300, Fork::FULL), (300, Fork::REAL)] {
            let real = Fork { margin, ..fork };
            assert_eq!(format!("{:?}", again(&tr, Some(real), ph)), format!("{:?}", again(&tr, Some(Fork { trigger: 128, sustain: 15, ..real }), ph)));
        }
        // What the tables call the fork as it is by default, is what the engine does unasked on such a card.
        assert_eq!(rooms::usual(), (Fork::REAL.margin, Fork::REAL.squeeze, Fork::REAL.net, Fork::REAL.squeezes));
        assert!(!Fork::REAL.squeezes && !Fork::REAL.reclaim && Fork::FULL.squeezes && Fork::FULL.reclaim);
    }

    #[test]
    fn what_nobody_needs_is_not_brought_back_and_what_sleeps_makes_room() {
        let ats = |dead_again: f64| -> Vec<At> { (0..(900.0 / STEP) as usize).map(|i| At { exo: 6500.0, files: 100.0, least: if i as f64 * STEP < 300.0 { 400.0 } else { dead_again }, rays: 0.0 }).collect() };
        let ph = Physics { upstream: Upstream::V316, ..USUAL }.reaching(1.0);
        let budget = |i: usize| if (400..440).contains(&i) { 6000.0 } else { 6646.0 };
        let took = [Event { at: BEGINS + 102.0, mib: 256.0, stays: None }];
        let run = |again, fork| play(&ats(again), budget, 0.0, Some(fork), ph, &Windows::Measured(&took));
        let (before, owner) = (run(400.0, Fork::V31), run(400.0, Fork::FULL));
        assert!(before.reclaims + before.squeezes > 0 && before.live == 0.0, "for nothing");
        assert!(owner.squeezes == 0 && owner.reclaims <= 1, "but for the test: {} {}", owner.squeezes, owner.reclaims);
        // The picture needs them again: they come back.
        let again = run(0.0, Fork::FULL);
        assert!(again.reclaims >= 1 && again.live_minutes < 4.0, "{} {}", again.reclaims, again.live_minutes);
        // Upstream 3.1.8 puts those to sleep while the card is short: they are not on it, and not there for Windows to take.
        let old = |fork: Fork| Fork { upstream: Upstream::V316, ..fork };
        let (asleep, awake) = (run(400.0, Fork::FULL), run(400.0, old(Fork::FULL)));
        assert!(asleep.asleep > 250.0 && awake.asleep == 0.0, "{} {}", asleep.asleep, awake.asleep);
        let ends = |o: &Out| o.used.last().map_or(0.0, |u| u.0);
        assert!(ends(&awake) - ends(&asleep) > 250.0 && asleep.slept == 300.0, "three quarters of them: {}", asleep.slept);
        let unasked = play(&ats(400.0), budget, 0.0, Some(Fork::FULL), Physics { pictures_sleep: false, ..ph }, &Windows::Measured(&took));
        assert_eq!(unasked.asleep, 0.0, "CLANCY_NATIVE_PICTURES_SLEEP=0");
    }

    /// Upstream 3.1.8: ten seconds after a reclaim instead of a minute when 32 MiB more are outside than there were at it.
    #[test]
    fn a_reclaim_comes_sooner_when_more_went_out_since_the_last() {
        let ats = vec![At { exo: 6200.0, files: 0.0, least: 0.0, rays: 0.0 }; (260.0 / STEP) as usize];
        // (Out of the reclaim's reach, so that what is outside stays.)
        let ph = USUAL.reaching(0.0);
        let budget = |i: usize| if (400..440).contains(&i) || (520..560).contains(&i) { 6000.0 } else { 6646.0 };
        let took = [Event { at: BEGINS + 102.0, mib: 256.0, stays: None }, Event { at: BEGINS + 132.0, mib: 100.0, stays: None }];
        let run = |upstream, took: &[Event]| play(&ats, budget, 0.0, None, Physics { upstream, ..ph }, &Windows::Measured(took)).reclaims;
        // One when the 256 are seen, and one a minute later each: at 105, 165 and 225 s.
        assert_eq!((run(Upstream::V316, &took[..1]), run(Upstream::V316, &took)), (3, 3));
        assert_eq!((run(Upstream::V318, &took[..1]), run(Upstream::V318, &took)), (3, 4), "at 135 s for the 100 more, and a minute apart from there");
        assert_eq!(play(&ats, budget, 0.0, None, Physics { card_reclaim: false, ..ph }, &Windows::Measured(&took)).reclaims, 0, "CLANCY_CARD_RECLAIM=0");
    }

    /// T12 is the measured session where nothing sleeps, and upstream's sleepers take what is dead off it, no more.
    #[test]
    fn the_measured_session_ends_where_it_was_measured() {
        let ph = USUAL;
        let before = measured_with(ph, Some(Fork { upstream: Upstream::V316, ..Fork::REAL }), 1.0);
        // (Within 20 MiB: what the line names grew by 14 MiB less than all that DXGI counted.)
        assert!((before[0] - (MEASURED.used[1] - MEASURED.budget)).abs() < 20.0 && before[3] == MEASURED.files_on_card[1], "{before:?}");
        let now = measured_with(ph, Some(Fork::REAL), 1.0);
        assert!((before[4] - now[4] - 0.75 * MEASURED.dead[1]).abs() < 1.0, "{now:?}");
        assert!(measured_with(ph, Some(Fork::REAL), 0.0)[0] < 0.0, "without rays it never is over");
    }

    #[test]
    fn a_session_is_the_same_each_time() {
        let tr = trace();
        let sum = || tr.session(&mut Dice(7), 600.0).iter().map(|a| a.exo).sum::<f64>();
        assert_eq!(sum(), sum());
        let mut d = Dice(0);
        assert_eq!((d.next() * (1u64 << 53) as f64) as u64, 0xE220_A839_7B1D_CDAF >> 11, "SplitMix64's first number");
    }

    #[test]
    fn what_windows_moved_out_comes_back_only_when_there_is_room_and_the_reclaim_reaches_it() {
        let ats = |exo: f64| vec![At { exo, files: 0.0, least: 0.0, rays: 0.0 }; (900.0 / STEP) as usize];
        let ph = Physics { upstream: Upstream::V316, ..USUAL }.reaching(1.0);
        // The budget falls for ten seconds and Windows takes 256 MiB.
        let budget = |i: usize| if (400..440).contains(&i) { 6000.0 } else { 6646.0 };
        let took = [Event { at: BEGINS + 102.0, mib: 256.0, stays: None }];
        let run = |exo, back, fork| play(&ats(exo), budget, 0.0, fork, ph.reaching(back), &Windows::Measured(&took));
        for fork in [Fork::BEFORE, Fork::FULL] {
            let o = run(6200.0, 1.0, Some(fork));
            assert!(o.reclaims == 1 && o.minutes < 1.0, "{} {}", o.reclaims, o.minutes);
        }
        assert!(run(6200.0, 0.0, Some(Fork::FULL)).minutes > 12.0, "out of the reclaim's reach");
        // 100 MiB free by DXGI's count, which still counts the 256: enough for them to come back, but not by leapfrog3.0's count.
        let (before, real) = (run(6546.0, 1.0, Some(Fork::BEFORE)), run(6546.0, 1.0, Some(Fork::FULL)));
        assert!(before.reclaims == 0 && before.minutes > 12.0 && before.in_vain > 0);
        assert!(real.reclaims == 1 && real.minutes < 1.0);
        // As it is unasked (3.2): the fork never squeezes and asks for no reclaim. Upstream's own (3.1.6) comes by itself: with 256 MiB outside wherever
        // the card stands,
        for exo in [6100.0, 6200.0, 6546.0] {
            let unasked = run(exo, 1.0, Some(Fork::REAL));
            assert!(unasked.squeezes == 0 && unasked.in_vain == 0, "{exo}");
            assert!(unasked.reclaims == 1 && unasked.minutes < 1.5, "{exo}: {} {}", unasked.reclaims, unasked.minutes);
            assert_eq!(run(exo, 1.0, None).reclaims, 1, "{exo}");
        }
        // with less than that only where 128 MiB are free by DXGI's count, with the fork or without;
        let took = [Event { at: BEGINS + 102.0, mib: 200.0, stays: None }];
        let less = |exo, fork, upstream| play(&ats(exo), budget, 0.0, fork, Physics { upstream, ..ph }.reaching(1.0), &Windows::Measured(&took));
        for fork in [None, Some(Fork::REAL)] {
            let (roomy, full) = (less(6200.0, fork, Upstream::V316), less(6546.0, fork, Upstream::V316));
            assert!(roomy.reclaims == 1 && roomy.minutes < 1.5 && full.reclaims == 0 && full.minutes > 12.0, "{} {} {} {}", roomy.reclaims, roomy.minutes, full.reclaims, full.minutes);
        }
        // Before 3.1.6 never by itself: asked for once the files' textures had moved, which wanted 384 MiB free.
        assert_eq!([6200.0, 6546.0].map(|exo| less(exo, None, Upstream::V313).reclaims), [1, 0]);
        assert_eq!(play(&ats(6546.0), budget, 0.0, None, Physics { upstream: Upstream::V313, ..ph }.reaching(1.0), &Windows::Measured(&[Event { at: BEGINS + 102.0, mib: 256.0, stays: None }])).reclaims, 0);
    }
    /// Upstream 3.1.9: the reclaim has the buffers' heaps whenever it runs, the files' heaps only with 128 MiB of headroom; and on a Radeon the
    /// structures' memory stays where it was at its most.
    #[test]
    fn the_whole_reclaim_reaches_more_and_the_structures_stay() {
        let ats = |exo: f64| vec![At { exo, files: 0.0, least: 0.0, rays: 0.0 }; (900.0 / STEP) as usize];
        let budget = |i: usize| if (400..440).contains(&i) { 6000.0 } else { 6646.0 };
        let took = [Event { at: BEGINS + 102.0, mib: 256.0, stays: None }];
        // (What the log's own moves out are is at 0.499 of all there is: 3.1.8 does not reach it here, the buffers' heaps do.)
        let ph = Physics { back: 0.4, back_buffers: 0.6, back_files: 0.6, ..USUAL };
        let run = |exo, upstream, ph: Physics| play(&ats(exo), budget, 0.0, None, Physics { upstream, ..ph }, &Windows::Measured(&took));
        for exo in [6200.0, 6600.0] {
            assert!(run(exo, Upstream::V318, ph).minutes > 12.0 && run(exo, Upstream::V319, ph).minutes < 1.5, "{exo}");
        }
        // It lies in the files' heaps: back where there is headroom, and never on a full card.
        let files = Physics { back_buffers: 0.4, ..ph };
        assert!(run(6200.0, Upstream::V319, files).minutes < 1.5 && run(6600.0, Upstream::V319, files).minutes > 12.0);
        assert_eq!((USUAL.back, USUAL.back_buffers, USUAL.back_files, USUAL.upstream, Fork::REAL.upstream), (0.5, 0.7, 0.8, Upstream::V319, Upstream::V319));
        // The structures took 600 MiB for a minute and 200 after it: with 3.1.9 on a Radeon the 400 stay in use.
        let rays: Vec<At> = (0..(300.0 / STEP) as usize).map(|i| At { exo: 6000.0, files: 0.0, least: 0.0, rays: if i < 240 { 600.0 } else { 200.0 } }).map(|a| At { exo: a.exo + a.rays, ..a }).collect();
        let ends = |upstream, rays_stay| play(&rays, |_| 7000.0, 0.0, None, Physics { upstream, rays_stay, ..USUAL }, &Windows::Measured(&[])).used.last().unwrap().0;
        assert_eq!([ends(Upstream::V318, true), ends(Upstream::V319, true), ends(Upstream::V319, false)], [6200.0, 6600.0, 6200.0]);
    }
}
