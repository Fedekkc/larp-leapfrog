//! larp-leapfrog 3 (`docs/LEAPFROG3-BENCH.md`): one bench for all recorders' builds of structures for rays (`CLANCY_FORK_BENCH_SHARED=1`;
//! the profile has `0` since 3.2, until it has been seen on a card).
//!
//! Upstream gives each recorder a buffer of its own for builds to work in, of 32 MiB and up, and keeps it. Here a list of ours takes a piece of a
//! few buffers that all share, and gives it back when the card is through with that list. What matters is one thing: **two lists the card may run at
//! the same time never have the same bytes**, or a structure is built wrong and rays may not come back from it. So:
//!
//! * A piece belongs to one list, from before anything that writes there is recorded until its [`Lease`] is dropped. The lease lies with the list's
//!   memory ([`super::recorder::Lists::keep`]) and goes with it: when the queue's fence says the card is through, or when the list will never run.
//!   Nothing is concluded from the order in which lists are recorded or sent, nor from how many frames ago that was.
//! * Within a list the piece is used again only behind a barrier, as upstream does with its own (`structures.rs`, `finish`).
//! * Lists of the compute queues (there are four, and which one it will be is not known while a list is recorded) share no *buffer* with any other
//!   list at the same time: Direct3D promises only that one queue may write a buffer while others read it.
//!
//! Nobody ever waits for a piece: the list that is being recorded may be what the card would have to run first. Where there is no room under
//! `CLANCY_FORK_BENCH_MB` a buffer is made for the time being.
//!
//! The book-keeping ([`Pool`]) knows nothing of the card and has its tests here.
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

const MIB: u64 = 1 << 20;
/// What is asked for a list at first, so that many small builds can run beside each other. (What it did not use goes back at its end.)
pub(super) const PIECE: u64 = 8 * MIB;
/// Buffers for lists of the graphics queue are at least so big, as upstream's.
const BLOCK: u64 = 32 * MIB;
/// Pieces begin and end on so many bytes.
const ALIGN: u64 = 64 << 10;
/// A buffer nobody has a piece of goes after so long, and one that was made for the time being sooner. (Not at once: large builds come in rows.)
const IDLE: Duration = Duration::from_secs(20);
const IDLE_TEMPORARY: Duration = Duration::from_secs(2);
/// How often the log hears of it.
const MINUTE: Duration = Duration::from_secs(60);

/// `CLANCY_FORK_BENCH_MB`: no less than one buffer.
const USUAL_MOST: u64 = 128;
const MOST: (u64, u64) = (32, 1024);

/// What the switches say: the most bytes that stay, or nothing: each recorder has its own.
fn wanted(get: impl Fn(&str) -> Option<String>) -> Option<u64> {
    let on = get("CLANCY_FORK_BENCH_SHARED").is_some_and(|v| !super::fork_profile::is_no(&v));
    let most = get("CLANCY_FORK_BENCH_MB").and_then(|v| v.trim().parse().ok()).unwrap_or(USUAL_MOST);
    on.then(|| most.clamp(MOST.0, MOST.1) * MIB)
}

/// Whose list wants room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Queue {
    Graphics,
    /// One of the four, nobody knows which.
    Compute,
}

#[derive(Clone, Copy, Debug)]
struct Taken {
    lease: u64,
    list: u64,
    queue: Queue,
    at: u64,
    len: u64,
}

struct Block<B> {
    buffer: B,
    bytes: u64,
    temporary: bool,
    /// By their places.
    taken: Vec<Taken>,
    /// Since when nobody has any of it.
    idle: Instant,
}

impl<B> Block<B> {
    /// Whether a list may write here beside those that do.
    fn may(&self, list: u64, queue: Queue) -> bool {
        self.taken.iter().all(|t| t.list == list || (t.queue, queue) == (Queue::Graphics, Queue::Graphics))
    }

    /// The smallest gap of at least `least` bytes, as (index in `taken`, place, length).
    fn gap(&self, least: u64) -> Option<(usize, u64, u64)> {
        let mut from = 0;
        let ends = self.taken.iter().map(|t| (t.at, t.at + t.len)).chain([(self.bytes, self.bytes)]);
        let gaps = ends.enumerate().map(|(i, (at, end))| (i, std::mem::replace(&mut from, end), at));
        gaps.map(|(i, from, to)| (i, from, to - from)).filter(|gap| gap.2 >= least).min_by_key(|gap| gap.2)
    }
}

/// A piece of a buffer: nobody else has any of it until its lease is dropped.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Piece<B> {
    pub(super) lease: u64,
    pub(super) buffer: B,
    pub(super) at: u64,
    pub(super) bytes: u64,
}

enum Got<B> {
    Piece(Piece<B>),
    /// A buffer of so many bytes is to be made ([`Pool::made`] or [`Pool::not_made`] follows).
    Make { bytes: u64, temporary: bool },
}

/// Which bytes of which buffer are whose.
struct Pool<B> {
    most: u64,
    blocks: Vec<Block<B>>,
    /// Bytes that are being made right now: those that stay, and those for the time being.
    coming: [u64; 2],
    /// Buffers without pieces, for whoever frees them.
    gone: Vec<B>,
    next: u64,
    peak: u64,
    temporary: u64,
    full: u64,
    said: Option<Instant>,
}

impl<B: Clone> Pool<B> {
    fn new(most: u64) -> Self {
        Pool { most, blocks: Vec::new(), coming: [0; 2], gone: Vec::new(), next: 0, peak: 0, temporary: 0, full: 0, said: None }
    }

    fn bytes_of(&self, temporary: bool) -> u64 {
        self.blocks.iter().filter(|b| b.temporary == temporary).map(|b| b.bytes).sum::<u64>() + self.coming[usize::from(temporary)]
    }

    fn bytes(&self) -> u64 {
        self.bytes_of(false) + self.bytes_of(true)
    }

    /// At least `need` bytes for a list, better `want`.
    fn take(&mut self, need: u64, want: u64, list: u64, queue: Queue) -> Got<B> {
        let need = need.max(1).next_multiple_of(ALIGN);
        let want = want.max(need).next_multiple_of(ALIGN);
        if let Some(piece) = self.fit(want, want, list, queue, false) {
            return Got::Piece(piece);
        }
        let least = if queue == Queue::Graphics { BLOCK } else { PIECE };
        // (As upstream has it, or just enough where that is too much.)
        let sizes = [want.next_power_of_two().max(least), want.next_multiple_of(MIB)];
        let room = |pool: &Self| sizes.into_iter().find(|bytes| pool.bytes_of(false) + bytes <= pool.most);
        let mut size = room(self);
        if size.is_none() {
            // Less will do before another one is made; and those nobody has a piece of make way for one that fits.
            if let Some(piece) = self.fit(need, want, list, queue, false) {
                return Got::Piece(piece);
            }
            self.let_go(|b| !b.temporary);
            size = room(self);
        }
        if let Some(bytes) = size {
            self.coming[0] += bytes;
            return Got::Make { bytes, temporary: false };
        }
        self.full += 1;
        if let Some(piece) = self.fit(need, want, list, queue, true) {
            return Got::Piece(piece);
        }
        let bytes = want.next_multiple_of(MIB);
        self.coming[1] += bytes;
        Got::Make { bytes, temporary: true }
    }

    fn fit(&mut self, need: u64, want: u64, list: u64, queue: Queue, temporary: bool) -> Option<Piece<B>> {
        let gaps = self.blocks.iter().enumerate().filter(|(_, b)| b.temporary == temporary && b.may(list, queue));
        let (block, (index, at, len)) = gaps.filter_map(|(n, b)| Some((n, b.gap(need)?))).min_by_key(|(_, gap)| gap.2)?;
        Some(self.put(block, index, at, len.min(want), list, queue))
    }

    fn put(&mut self, block: usize, index: usize, at: u64, len: u64, list: u64, queue: Queue) -> Piece<B> {
        self.next += 1;
        let lease = self.next;
        let b = &mut self.blocks[block];
        b.taken.insert(index, Taken { lease, list, queue, at, len });
        Piece { lease, buffer: b.buffer.clone(), at, bytes: len }
    }

    /// The buffer [`Self::take`] wanted is there: the list that asked has the first piece of it.
    fn made(&mut self, buffer: B, bytes: u64, temporary: bool, want: u64, list: u64, queue: Queue) -> Piece<B> {
        self.not_made(bytes, temporary);
        self.temporary += u64::from(temporary);
        self.blocks.push(Block { buffer, bytes, temporary, taken: Vec::new(), idle: Instant::now() });
        self.peak = self.peak.max(self.bytes());
        self.put(self.blocks.len() - 1, 0, 0, want.max(1).next_multiple_of(ALIGN).min(bytes), list, queue)
    }

    fn not_made(&mut self, bytes: u64, temporary: bool) {
        self.coming[usize::from(temporary)] -= bytes;
    }

    /// The list is recorded and uses no more than the first `used` bytes of its piece.
    fn trim(&mut self, lease: u64, used: u64) {
        if let Some(t) = self.blocks.iter_mut().flat_map(|b| &mut b.taken).find(|t| t.lease == lease) {
            t.len = t.len.min(used.max(1).next_multiple_of(ALIGN));
        }
    }

    /// The card is through with the list, or it will never run.
    fn release(&mut self, lease: u64, now: Instant) {
        for b in &mut self.blocks {
            if let Some(i) = b.taken.iter().position(|t| t.lease == lease) {
                b.taken.remove(i);
                if b.taken.is_empty() {
                    b.idle = now;
                }
                return;
            }
        }
    }

    /// Those nobody has a piece of go, if `which` says so.
    fn let_go(&mut self, mut which: impl FnMut(&Block<B>) -> bool) {
        for b in self.blocks.extract_if(.., |b| b.taken.is_empty() && which(b)) {
            self.gone.push(b.buffer);
        }
    }

    /// Once a frame. What is to be freed: no list of the card's uses it any more. One buffer of the usual size stays.
    fn tidy(&mut self, now: Instant) -> Vec<B> {
        let old = |b: &Block<B>, after| now.saturating_duration_since(b.idle) >= after;
        let mut stays = true;
        self.let_go(|b| if b.temporary { old(b, IDLE_TEMPORARY) } else { !(b.bytes == BLOCK && std::mem::take(&mut stays)) && old(b, IDLE) });
        std::mem::take(&mut self.gone)
    }

    fn line(&self) -> String {
        let used: u64 = self.blocks.iter().flat_map(|b| &b.taken).map(|t| t.len).sum();
        format!(
            "bench: shared {} MiB (peak {}), {} temporary blocks ({} MiB now), 0 waits ({} times full); {} MiB in use in {} buffers, at most {} MiB stay",
            self.bytes() / MIB,
            self.peak / MIB,
            self.temporary,
            self.bytes_of(true) / MIB,
            self.full,
            used.div_ceil(MIB),
            self.blocks.len(),
            self.most / MIB,
        )
    }
}

/// The bench all recorders share.
pub(super) struct Shared<B>(Mutex<Pool<B>>);

/// Somebody's piece. Whoever has this says when the card is through with it, by dropping it.
pub(super) struct Lease<B: Clone> {
    of: Arc<Shared<B>>,
    lease: u64,
}

impl<B: Clone> Drop for Lease<B> {
    fn drop(&mut self) {
        self.of.pool().release(self.lease, Instant::now());
    }
}

impl<B: Clone> Shared<B> {
    /// Nothing: each recorder has its own.
    pub(super) fn wanted() -> Option<Arc<Self>> {
        wanted(super::fork_profile::var).map(Self::new)
    }

    pub(super) fn new(most: u64) -> Arc<Self> {
        Arc::new(Shared(Mutex::new(Pool::new(most))))
    }

    fn pool(&self) -> MutexGuard<'_, Pool<B>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Room for a build of `need` bytes in a list. Never waits for the card. (`make`: a buffer of so many bytes. It is not called under the lock.)
    pub(super) fn take(self: &Arc<Self>, need: u64, list: u64, queue: Queue, make: impl FnOnce(u64) -> Result<B, String>) -> Result<(Piece<B>, Lease<B>), String> {
        let want = need.max(PIECE);
        // (By itself: the lock is not kept for what follows.)
        let got = self.pool().take(need, want, list, queue);
        let piece = match got {
            Got::Piece(piece) => piece,
            Got::Make { bytes, temporary } => match make(bytes) {
                Ok(buffer) => self.pool().made(buffer, bytes, temporary, want, list, queue),
                Err(why) => {
                    self.pool().not_made(bytes, temporary);
                    return Err(why);
                }
            },
        };
        let lease = Lease { of: self.clone(), lease: piece.lease };
        Ok((piece, lease))
    }

    /// See [`Pool::trim`]. Only before the list is sent, and by whoever records it.
    pub(super) fn trim(&self, lease: u64, used: u64) {
        self.pool().trim(lease, used);
    }

    /// Once a frame: what is to be freed; and the buffers there are and their bytes.
    pub(super) fn frame(&self, now: Instant) -> (Vec<B>, [u64; 2]) {
        let mut pool = self.pool();
        let gone = pool.tidy(now);
        let said = pool.said.get_or_insert(now);
        if now.saturating_duration_since(*said) >= MINUTE {
            *said = now;
            tracing::info!("leapfrog3: {}", pool.line());
        }
        (gone, [pool.blocks.len() as u64, pool.bytes()])
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

    use super::Queue::{Compute, Graphics};
    use super::*;

    /// A buffer is its number here.
    struct Card {
        shared: Arc<Shared<u32>>,
        made: AtomicU32,
    }

    impl Card {
        fn new(most: u64) -> Card {
            Card { shared: Shared::new(most * MIB), made: AtomicU32::new(0) }
        }
        fn take(&self, mib: u64, list: u64, queue: Queue) -> (Piece<u32>, Lease<u32>) {
            self.shared.take(mib * MIB, list, queue, |_| Ok(self.made.fetch_add(1, Relaxed))).unwrap()
        }
        fn bytes(&self) -> [u64; 2] {
            let pool = self.shared.pool();
            [pool.bytes_of(false) / MIB, pool.bytes_of(true) / MIB]
        }
    }

    fn overlap(a: &Piece<u32>, b: &Piece<u32>) -> bool {
        a.buffer == b.buffer && a.at < b.at + b.bytes && b.at < a.at + a.bytes
    }

    #[test]
    fn it_is_shared_where_the_switches_say_so() {
        let of = |pairs: &'static [(&str, &str)]| wanted(|name| pairs.iter().find(|p| p.0 == name).map(|p| p.1.to_owned()));
        assert_eq!(of(&[]), None, "the fork is off");
        assert_eq!(of(&[("CLANCY_FORK_BENCH_SHARED", "0"), ("CLANCY_FORK_BENCH_MB", "128")]), None);
        assert_eq!(of(&[("CLANCY_FORK_BENCH_SHARED", "1")]), Some(128 * MIB));
        let most = |n: &'static str| wanted(|name| Some(if name.ends_with("MB") { n } else { "1" }.to_owned())).unwrap() / MIB;
        assert_eq!([" 96 ", "0", "99999", "much"].map(most), [96, 32, 1024, 128]);
    }

    /// Lists that are recorded in any order and that the card is through with in any order: whatever two of them have at the same time is apart, on
    /// both queues, and a buffer is never written by two queues.
    #[test]
    fn two_lists_the_card_may_run_at_the_same_time_never_share_a_byte() {
        for seed in 1..=40u64 {
            let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            let mut dice = |n: u64| {
                (x ^= x << 13, x ^= x >> 7, x ^= x << 17);
                x % n
            };
            let card = Card::new([32, 64, 128][seed as usize % 3]);
            let mut there: Vec<(u64, Queue, Piece<u32>, Lease<u32>)> = Vec::new();
            let mut lists = 0;
            for _ in 0..1500 {
                match dice(10) {
                    0..5 if there.len() < 40 => {
                        lists += 1;
                        let queue = if dice(3) == 0 { Compute } else { Graphics };
                        // (A list may need a second, larger one.)
                        for _ in 0..=dice(2) {
                            let need = match dice(12) {
                                0 => 1 + dice(200) * MIB,
                                _ => 1 + dice(6 * MIB),
                            };
                            let (mut piece, lease) = card.shared.take(need, lists, queue, |_| Ok(card.made.fetch_add(1, Relaxed))).unwrap();
                            assert!(piece.bytes >= need && piece.at % ALIGN == 0);
                            for (list, other, p, _) in &there {
                                assert!(!overlap(p, &piece), "seed {seed}: {p:?} and {piece:?}");
                                assert!(p.buffer != piece.buffer || *list == lists || (*other, queue) == (Graphics, Graphics), "seed {seed}: two queues write a buffer");
                            }
                            // What it did not use is another's from now on.
                            if dice(2) == 0 {
                                card.shared.trim(piece.lease, need);
                                piece.bytes = need;
                            }
                            there.push((lists, queue, piece, lease));
                        }
                    }
                    5..9 if !there.is_empty() => drop(there.swap_remove(dice(there.len() as u64) as usize)),
                    _ => {
                        let gone = card.shared.pool().tidy(Instant::now() + Duration::from_secs(dice(40)));
                        assert!(there.iter().all(|t| !gone.contains(&t.2.buffer)), "seed {seed}: a buffer goes that a list uses");
                    }
                }
                assert!(card.bytes()[0] <= card.shared.pool().most / MIB);
            }
        }
    }

    #[test]
    fn a_piece_is_anothers_only_when_the_card_is_through_with_its_list() {
        let card = Card::new(32);
        let (first, through) = card.take(8, 1, Graphics);
        let (second, _second) = card.take(8, 2, Graphics);
        assert_eq!((first.at, second.at, second.buffer), (0, 8 * MIB, first.buffer));
        // The first list is recorded; frames pass, and the card has not come to it.
        for _ in 0..100 {
            assert!(card.shared.frame(Instant::now() + Duration::from_secs(1000)).0.is_empty());
        }
        let (third, _third) = card.take(8, 3, Graphics);
        assert!(!overlap(&first, &third));
        // Now it has.
        drop(through);
        let (fourth, _fourth) = card.take(8, 4, Graphics);
        assert_eq!((fourth.buffer, fourth.at), (first.buffer, first.at));
    }

    #[test]
    fn what_a_list_did_not_use_is_free_when_it_is_recorded() {
        let card = Card::new(32);
        let (a, _a) = card.take(1, 1, Graphics);
        assert_eq!(a.bytes, PIECE);
        card.shared.trim(a.lease, 100_000);
        let (b, _b) = card.take(1, 2, Graphics);
        assert_eq!(b.at, 2 * ALIGN);
        // Never more than it had.
        card.shared.trim(a.lease, 1 << 40);
        assert!(card.shared.pool().blocks[0].taken[0].len == 2 * ALIGN);
    }

    #[test]
    fn a_full_bench_makes_one_for_the_time_being_and_nobody_waits() {
        let card = Card::new(64);
        let mut all: Vec<_> = (0..8).map(|list| card.take(8, list, Graphics)).collect();
        assert_eq!(card.bytes(), [64, 0]);
        let (extra, through) = card.take(8, 8, Graphics);
        assert!(card.bytes() == [64, 8] && all.iter().all(|a| !overlap(&a.0, &extra)));
        // Room under the limit counts first.
        all.pop();
        let (ninth, _ninth) = card.take(8, 9, Graphics);
        assert_ne!(ninth.buffer, extra.buffer);
        // It is used again for the next one that finds no room, and goes when it was idle for a while.
        drop(through);
        let (tenth, through) = card.take(8, 10, Graphics);
        assert_eq!((tenth.buffer, card.bytes()), (extra.buffer, [64, 8]));
        drop(through);
        assert!(card.shared.pool().tidy(Instant::now()).is_empty());
        assert_eq!(card.shared.pool().tidy(Instant::now() + IDLE_TEMPORARY), [extra.buffer]);
        assert_eq!(card.bytes(), [64, 0]);
        let line = card.shared.pool().line();
        assert!(line.starts_with("bench: shared 64 MiB (peak 72), 1 temporary blocks (0 MiB now), 0 waits (2 times full); 64 MiB in use in 2 buffers"), "{line}");
    }

    #[test]
    fn a_build_larger_than_the_whole_bench_gets_its_own() {
        let card = Card::new(128);
        let (_, small) = card.take(1, 1, Graphics);
        let (large, through) = card.take(300, 2, Graphics);
        assert!(large.bytes >= 300 * MIB && large.at == 0 && card.bytes() == [32, 300]);
        drop((small, through));
        let later = Instant::now() + IDLE;
        assert_eq!(card.shared.pool().tidy(later), [large.buffer], "the usual one stays");
        assert_eq!(card.bytes(), [32, 0]);
    }

    #[test]
    fn idle_buffers_make_way_for_one_that_fits() {
        let card = Card::new(128);
        let small: Vec<_> = (0..16).map(|list| card.take(8, list, Graphics)).collect();
        assert_eq!(card.bytes(), [128, 0]);
        drop(small);
        let (_, _large) = card.take(100, 20, Graphics);
        assert_eq!(card.bytes(), [128, 0]);
        assert_eq!(card.shared.pool().tidy(Instant::now()).len(), 4);
    }

    #[test]
    fn lists_of_the_compute_queues_share_no_buffer() {
        let card = Card::new(128);
        let (a, _a) = card.take(1, 1, Compute);
        let (b, _b) = card.take(1, 2, Compute);
        let (c, _c) = card.take(1, 3, Graphics);
        let (d, _d) = card.take(1, 4, Graphics);
        assert!(a.buffer != b.buffer && ![a.buffer, b.buffer].contains(&c.buffer) && c.buffer == d.buffer);
        assert_eq!(card.bytes(), [48, 0]);
    }

    #[test]
    fn a_buffer_that_cannot_be_made_counts_for_nothing() {
        let card = Card::new(64);
        for need in [1, 500] {
            assert!(card.shared.take(need * MIB, 1, Graphics, |_| Err("no".into())).is_err());
        }
        assert_eq!(card.bytes(), [0, 0]);
    }

    /// Threads that record at the same time, with buffers that take their time to be made: the limit holds.
    #[test]
    fn threads_that_ask_at_once_stay_under_the_limit() {
        let card = Card::new(64);
        std::thread::scope(|s| {
            for thread in 0..8u64 {
                let card = &card;
                s.spawn(move || {
                    for i in 0..200 {
                        let list = thread << 32 | i;
                        let make = |_| {
                            std::thread::yield_now();
                            Ok(card.made.fetch_add(1, Relaxed))
                        };
                        let (piece, lease) = card.shared.take(((i % 20) + 1) * MIB, list, Graphics, make).unwrap();
                        {
                            let pool = card.shared.pool();
                            assert!(pool.bytes_of(false) <= pool.most);
                            let block = pool.blocks.iter().find(|b| b.buffer == piece.buffer).unwrap();
                            assert!(block.taken.windows(2).all(|t| t[0].at + t[0].len <= t[1].at));
                        }
                        drop(lease);
                    }
                });
            }
        });
        assert!(card.shared.pool().blocks.iter().all(|b| b.taken.is_empty()));
    }
}
