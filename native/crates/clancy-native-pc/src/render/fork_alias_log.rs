//! larp-leapfrog 3 (`docs/LEAPFROG3-ALIAS.md`): writes down what is needed to reckon, away from the game, how much of the card's memory the textures the
//! game draws into would save if they shared it as they do on the console. `CLANCY_FORK_ALIAS_LOG=1`; without it none of this is there but a look at a
//! flag. Nothing here changes what is drawn, and nothing is asked of the card.
//!
//! The file is `leapfrog3-pages.csv` beside the log, lines of `kind,...` (`tools/leapfrog3/alias_estimate.py` reads them; [`HEAD`] says what is in each).
//! It has no paths, names or addresses. The engine numbers the pages of its pool of targets: two textures on the same number are never needed at the same
//! time. What each frame does with them is written down for a few frames in a row every so often ([`every`]).
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

use super::recorder::Renderer;
use super::resources::{self, What};
use super::textures::{Shape, Tex};
use super::{card, frames, sizes};

const FILE: &str = "leapfrog3-pages.csv";
/// The file grows no further than this.
const MOST: u64 = 32 << 20;
/// Frames in a row that are written down. (The first and the last are not whole.)
const LOOK: u32 = 4;
const EVERY: u32 = 150;
const PAGE: u64 = 64 << 10;
/// The numbers of pages end here ([`crate::system`]'s pool).
const NUMBERS: u64 = 0x1_0000;

const HEAD: &str = "#leapfrog3-pages 1
#T,frame,ms,id,width,height,depth,mips,title_format,card_format,samples,dimension,title_flags,card_flags,bytes,twins,in_place,in_pool,title_bytes,skew,pages(first:count;0=unknown)
#X,frame,ms,id
#P,frame,ranges,range_mib,told,known,distinct,bad
#S,frame,ms,world,used_mib,budget_mib,textures,textures_mib
#A,frame,id:age:least;...
#F,frame,ms
#B,frame,list(the last of the frame)
#L,list,segment,compute,id:first:mask;...
#R,queue,list
#D,frame,barriers,from_undefined,discards,both
#W,frame
#E,why
";

/// What is done with a texture. (The bits of a mask; `first` is one of them.)
pub(super) mod did {
    /// Shaders read it, as far as the engine said so.
    pub const READ: u8 = 1;
    pub const WRITTEN: u8 = 2;
    pub const TARGET: u8 = 4;
    pub const DEPTH: u8 = 8;
    pub const COPIED: u8 = 16;
    /// A pass of our own had it: the upscaler, the fog, the water.
    pub const OURS: u8 = 32;
    /// The engine took it into use: a barrier out of the undefined layout.
    pub const TAKEN: u8 = 64;
    pub const COPIED_INTO: u8 = 128;
}
use did::*;

fn yes(said: Option<&str>) -> bool {
    said.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"))
}

/// `CLANCY_FORK_ALIAS_LOG`.
fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| yes(std::env::var("CLANCY_FORK_ALIAS_LOG").ok().as_deref()))
}

/// Every so many frames a look begins (`CLANCY_FORK_ALIAS_EVERY`).
fn every() -> u32 {
    static EACH: OnceLock<u32> = OnceLock::new();
    *EACH.get_or_init(|| asked_every(std::env::var("CLANCY_FORK_ALIAS_EVERY").ok().as_deref()))
}

fn asked_every(said: Option<&str>) -> u32 {
    said.and_then(|v| v.trim().parse().ok()).map_or(EVERY, |n: u32| n.clamp(2 * LOOK, 100_000))
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Frames are being written down now. (All that recorders look at.)
static LOOKS: AtomicBool = AtomicBool::new(false);
static FRAME: AtomicU32 = AtomicU32::new(0);

#[inline]
pub(super) fn looks() -> bool {
    LOOKS.load(Relaxed)
}

// ---- The pages ---------------------------------------------------------------------------------------------------------------------------

/// The number behind each page of addresses.
#[derive(Default)]
struct Pages {
    numbers: HashMap<u64, u32>,
    ranges: u64,
    range_bytes: u64,
    told: u64,
    bad: u64,
}

static PAGES: Mutex<Option<Pages>> = Mutex::new(None);

impl Pages {
    /// The engine puts page `number` behind address `at`. (It is thought to hand over the number itself; should it be where in the table at `table` it
    /// stands, that is understood too, and what is neither is counted.)
    fn put(&mut self, at: u64, number: u64, table: u64) {
        self.told += 1;
        let number = match number {
            1..=NUMBERS => number,
            n if table != 0 && n >= table && n < table + 8 * NUMBERS && (n - table).is_multiple_of(8) => (n - table) / 8 + 1,
            _ => {
                self.bad += 1;
                return;
            }
        };
        self.numbers.insert(at / PAGE, number as u32);
    }

    /// The numbers behind `bytes` from `at` on, in runs: `first:count`, those nobody knows as 0.
    fn behind(&self, at: u64, bytes: u64) -> String {
        let mut runs: Vec<(u32, u32)> = Vec::new();
        for page in at / PAGE..(at + bytes).div_ceil(PAGE) {
            let number = self.numbers.get(&page).copied().unwrap_or(0);
            match runs.last_mut() {
                Some((first, count)) if number == if *first == 0 { 0 } else { *first + *count } => *count += 1,
                _ => runs.push((number, 1)),
            }
        }
        runs.iter().map(|(first, count)| format!("{first}:{count}")).collect::<Vec<_>>().join(";")
    }

    fn line(&self, frame: u32) -> String {
        let distinct = self.numbers.values().collect::<HashSet<_>>().len();
        format!("P,{frame},{},{},{},{},{distinct},{}", self.ranges, self.range_bytes >> 20, self.told, self.numbers.len(), self.bad)
    }
}

/// See [`Pages::put`].
pub(crate) fn page(at: usize, number: u64, table: usize) {
    if on() {
        lock(&PAGES).get_or_insert_default().put(at as u64, number, table as u64);
    }
}

/// The engine has a new range of addresses for its pool.
pub(crate) fn range(bytes: usize) {
    if on() {
        let mut pages = lock(&PAGES);
        let pages = pages.get_or_insert_default();
        (pages.ranges, pages.range_bytes) = (pages.ranges + 1, pages.range_bytes + bytes as u64);
    }
}

// ---- What a list does --------------------------------------------------------------------------------------------------------------------

/// What the list being recorded did with textures so far, in the order it first did.
#[derive(Default)]
pub(super) struct Heard {
    these: Vec<(u32, u8, u8)>,
    segment: u32,
}

impl Heard {
    #[inline]
    pub(super) fn hears(&mut self, id: u32, what: u8) {
        if looks() {
            self.put(id, what);
        }
    }

    fn put(&mut self, id: u32, what: u8) {
        match self.these.iter_mut().find(|t| t.0 == id) {
            Some((_, first, mask)) => {
                // (A copy says first that there is one, and then into which.)
                if what == COPIED_INTO && *mask == COPIED {
                    *first = COPIED_INTO;
                }
                *mask |= what;
            }
            None => self.these.push((id, what, what)),
        }
    }

    /// The engine's segment is over: what it said of textures counts no more.
    pub(super) fn segment(&mut self) {
        static SEGMENTS: AtomicU32 = AtomicU32::new(1);
        if on() {
            self.these.clear();
            self.segment = SEGMENTS.fetch_add(1, Relaxed);
        }
    }

    fn line(&mut self, list: u64, compute: bool) -> Option<String> {
        if self.these.is_empty() {
            return None;
        }
        let mut line = format!("L,{list},{},{},", self.segment, u8::from(compute));
        for (n, (id, first, mask)) in self.these.drain(..).enumerate() {
            let _ = write!(line, "{}{id}:{first}:{mask}", if n == 0 { "" } else { ";" });
        }
        Some(line)
    }

    /// The list is whole and goes to its queue.
    pub(super) fn ends(&mut self, list: u64, compute: bool) {
        if !looks() {
            self.these.clear();
        } else if let Some(line) = self.line(list, compute) {
            say(line);
        }
    }
}

/// List `list` goes to the card's queue `queue`, behind those before.
#[inline]
pub(super) fn ran(list: u64, queue: usize) {
    if looks() {
        say(format!("R,{queue},{list}"));
    }
}

/// The engine's frame ends in list `list`.
pub(super) fn ends_in(list: u64) {
    if looks() {
        say(format!("B,{},{list}", FRAME.load(Relaxed) + 1));
    }
}

/// Texture barriers of the engine's: all, those out of the undefined layout, those with the discard flag, those with both.
static BARRIERS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// One of them. (`flags`: `D3D12_TEXTURE_BARRIER::Flags`, which nobody else here reads.)
#[inline]
pub(super) fn barrier(before: u32, flags: impl FnOnce() -> u32) {
    if looks() {
        let (undefined, discard) = (before == UNDEFINED, flags() & 1 != 0);
        for (n, counts) in [true, undefined, discard, undefined && discard].into_iter().enumerate() {
            BARRIERS[n].fetch_add(counts.into(), Relaxed);
        }
    }
}
/// `D3D12_BARRIER_LAYOUT_UNDEFINED`, as the engine's barriers have it.
pub(super) const UNDEFINED: u32 = u32::MAX;

// ---- The file ----------------------------------------------------------------------------------------------------------------------------

/// Who writes it, on a thread of its own.
static OUT: OnceLock<Option<Sender<String>>> = OnceLock::new();
static SENT: AtomicU64 = AtomicU64::new(0);
static FULL: AtomicBool = AtomicBool::new(false);

fn say(mut line: String) {
    if FULL.load(Relaxed) {
        return;
    }
    line.push('\n');
    if SENT.fetch_add(line.len() as u64, Relaxed) + line.len() as u64 > MOST {
        if FULL.swap(true, Relaxed) {
            return;
        }
        LOOKS.store(false, Relaxed);
        tracing::info!("leapfrog3: alias log: {FILE} is as large as it may get ({} MiB): nothing more goes into it", MOST >> 20);
        line = "E,full\n".into();
    }
    if let Some(Some(out)) = OUT.get() {
        let _ = out.send(line);
    }
}

fn place(log: Option<PathBuf>, program: Option<PathBuf>) -> Option<PathBuf> {
    let beside = |p: PathBuf| p.parent().map(PathBuf::from).filter(|p| p.is_absolute());
    log.and_then(beside).or_else(|| program.and_then(beside).map(|p| p.join("logs"))).map(|p| p.join(FILE))
}

fn open() -> Option<Sender<String>> {
    let path = place(std::env::var_os("CLANCY_LOG_FILE").map(PathBuf::from), std::env::current_exe().ok())?;
    let file = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::File::create(&path));
    let mut file = match file {
        Ok(f) => std::io::BufWriter::with_capacity(1 << 16, f),
        Err(e) => {
            tracing::warn!("leapfrog3: alias log: {FILE} cannot be made: {e}");
            return None;
        }
    };
    let (out, lines) = channel::<String>();
    let write = move || {
        let mut fine = file.write_all(HEAD.as_bytes()).is_ok();
        while let Ok(line) = lines.recv() {
            fine = fine && file.write_all(line.as_bytes()).is_ok() && lines.try_iter().all(|l| file.write_all(l.as_bytes()).is_ok()) && file.flush().is_ok();
        }
    };
    std::thread::Builder::new().name("leapfrog3 alias log".into()).spawn(write).ok()?;
    tracing::info!("leapfrog3: alias log: on: {FILE} beside this log, {LOOK} frames of every {}, at most {} MiB", every(), MOST >> 20);
    Some(out)
}

// ---- A frame's end -----------------------------------------------------------------------------------------------------------------------

struct Books {
    began: Instant,
    /// Frames of this look still to come.
    left: u32,
    looks: u32,
    known: HashSet<u32>,
    /// How many were made, made again and released when it was last looked.
    counts: [u64; 3],
}

static BOOKS: Mutex<Option<Books>> = Mutex::new(None);

/// A frame of the engine's ended.
pub(super) fn frame(r: &Renderer) {
    if !on() || FULL.load(Relaxed) || OUT.get_or_init(open).is_none() {
        return;
    }
    let frame = FRAME.fetch_add(1, Relaxed) + 1;
    let mut books = lock(&BOOKS);
    let b = books.get_or_insert_with(|| Books { began: Instant::now(), left: 0, looks: 0, known: HashSet::new(), counts: [0; 3] });
    let ms = b.began.elapsed().as_millis();
    if looks() {
        say(format!("F,{frame},{ms}"));
        b.left -= 1;
        if b.left == 0 {
            LOOKS.store(false, Relaxed);
            let [all, undefined, discards, both] = BARRIERS.each_ref().map(|n| n.swap(0, Relaxed));
            say(format!("D,{frame},{all},{undefined},{discards},{both}"));
            say(format!("W,{frame}"));
        }
    }
    let begins = frame.is_multiple_of(every()) && !looks();
    let c = &r.textures.counts;
    let counts = [&c.made, &c.again, &c.released].map(|n| n.load(Relaxed));
    if !begins && counts == b.counts {
        return;
    }
    b.counts = counts;
    let all = r.textures.all();
    b.differ(frame, ms, &all);
    if begins {
        b.left = LOOK;
        b.looks += 1;
        b.begins(frame, ms, &all);
        say(format!("F,{frame},{ms}"));
        LOOKS.store(true, Relaxed);
    }
}

impl Books {
    /// Those that are new, and those that are gone.
    fn differ(&mut self, frame: u32, ms: u128, all: &[(usize, std::sync::Arc<Tex>)]) {
        let there: HashSet<u32> = all.iter().map(|(_, t)| t.id).collect();
        let mut gone: Vec<u32> = self.known.difference(&there).copied().collect();
        gone.sort_unstable();
        gone.iter().for_each(|id| say(format!("X,{frame},{ms},{id}")));
        let mut new: Vec<_> = all.iter().filter(|(_, t)| !self.known.contains(&t.id)).collect();
        new.sort_by_key(|(_, t)| t.id);
        let mut pages = lock(&PAGES);
        let pages = pages.get_or_insert_default();
        for (object, t) in new {
            // (No object lies this low.)
            let (at, bytes) = match (*object >= 0x1_0000).then(|| resources::what(*object)).flatten() {
                Some(What::Texture { desc, address }) if t.fits(&Shape::of(&desc)) => (address, sizes::of(&desc).map_or(0, |s| s.bytes)),
                _ => (0, 0),
            };
            say(told(t, frame, ms, (at, bytes), crate::system::memory::in_pool(at), pages));
        }
        self.known = there;
    }

    fn begins(&self, frame: u32, ms: u128, all: &[(usize, std::sync::Arc<Tex>)]) {
        say(lock(&PAGES).get_or_insert_default().line(frame));
        let [used, budget] = card::memory_used().unwrap_or_default();
        let bytes: u64 = all.iter().map(|(_, t)| t.bytes).sum();
        say(format!("S,{frame},{ms},{},{},{},{},{}", u8::from(frames::world_drawn()), used >> 20, budget >> 20, all.len(), bytes >> 20));
        let now = all.iter().map(|(_, t)| t.used.last()).max().unwrap_or(0);
        let ages: Vec<String> = all.iter().map(|(_, t)| format!("{}:{}:{}", t.id, now.saturating_sub(t.used.last()), u8::from(t.used.is_least()))).collect();
        say(format!("A,{frame},{}", ages.join(";")));
        if self.looks.is_multiple_of(10) {
            tracing::info!(
                "leapfrog3: alias log: {} looks, {} textures there with {} MiB, {:.1} MiB written",
                self.looks,
                all.len(),
                bytes >> 20,
                SENT.load(Relaxed) as f64 / f64::from(1 << 20)
            );
        }
    }
}

/// A texture's line. `lies`: where the engine has it, and how many bytes.
fn told(t: &Tex, frame: u32, ms: u128, lies: (u64, u64), in_pool: bool, pages: &Pages) -> String {
    let s = &t.title;
    let twins = t.twins.iter().flatten().count();
    format!(
        "T,{frame},{ms},{},{},{},{},{},{},{},{},{},{},{},{},{twins},{},{},{},{},{}",
        t.id,
        s.width,
        s.height,
        s.depth,
        s.mips,
        s.format,
        t.format,
        s.samples,
        s.dimension,
        s.flags,
        t.flags,
        t.bytes,
        u8::from(t.in_place.is_some()),
        u8::from(in_pool),
        lies.1,
        lies.0 % PAGE,
        if in_pool { pages.behind(lies.0, lies.1) } else { String::new() },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_off_unless_somebody_says_yes() {
        assert!(!yes(None) && !yes(Some("")) && !yes(Some("0")) && yes(Some(" 1 ")) && yes(Some("ON")));
        assert_eq!([None, Some("x"), Some("60"), Some("1"), Some("999999999")].map(asked_every), [EVERY, EVERY, 60, 2 * LOOK, 100_000]);
    }

    #[test]
    fn pages_are_told_in_runs() {
        let mut p = Pages::default();
        for (i, number) in [7, 8, 9, 40, 41, 3].into_iter().enumerate() {
            p.put(0x10_0000 + PAGE * i as u64, number, 0);
        }
        assert_eq!(p.behind(0x10_0000, 6 * PAGE), "7:3;40:2;3:1");
        // Part of a page counts as one, from wherever it begins; behind the last nobody knows.
        assert_eq!(p.behind(0x10_0000 + 100, 10), "7:1");
        assert_eq!(p.behind(0x10_0000 + PAGE - 1, 2), "7:2");
        assert_eq!(p.behind(0x10_0000 + 5 * PAGE, 3 * PAGE), "3:1;0:2");
        // Laid out anew: the last counts. No number, and a place in the table.
        p.put(0x10_0000, 0, 0x1000_0000);
        p.put(0x10_0000, 0x1000_0000 + 8 * 99, 0x1000_0000);
        p.put(0x10_0000, 0x1000_0001, 0x1000_0000);
        p.put(0x10_0000, NUMBERS + 1, 0);
        assert_eq!((p.behind(0x10_0000, 1), p.told, p.bad), ("100:1".into(), 10, 3));
        assert_eq!(p.line(5), "P,5,0,0,10,6,6,3");
    }

    #[test]
    fn a_list_says_what_it_did_first_and_what_in_all() {
        let mut h = Heard::default();
        assert_eq!(h.line(1, false), None);
        for (id, what) in [(5, READ), (6, COPIED), (6, COPIED_INTO), (5, TARGET), (7, COPIED), (8, READ), (8, COPIED), (8, COPIED_INTO)] {
            h.put(id, what);
        }
        assert_eq!(h.line(12, true).as_deref(), Some("L,12,0,1,5:1:5;6:128:144;7:16:16;8:1:145"));
        assert_eq!(h.line(13, true), None);
        // Nothing is heard while nobody looks.
        h.hears(5, READ);
        assert!(h.these.is_empty());
    }

    #[test]
    fn it_lies_beside_the_log() {
        let root = std::env::temp_dir();
        let (log, program) = (root.join("logs").join("native.log"), root.join("bin").join("game.exe"));
        assert_eq!(place(Some(log), Some(program.clone())), Some(root.join("logs").join(FILE)));
        assert_eq!(place(Some("native.log".into()), Some(program.clone())), Some(root.join("bin").join("logs").join(FILE)));
        assert_eq!((place(None, None), place(None, Some(program))), (None, Some(root.join("bin").join("logs").join(FILE))));
    }

    #[test]
    fn the_head_says_every_kind_of_line() {
        for kind in ["T", "X", "P", "S", "A", "F", "B", "L", "R", "D", "W", "E"] {
            assert!(HEAD.lines().any(|l| l.starts_with(&format!("#{kind},"))), "{kind}");
        }
    }
}
