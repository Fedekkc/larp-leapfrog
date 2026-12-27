//! Blocks of memory used again rather than given back.
//!
//! The process heap serves blocks of a few KB to several MB under one lock, and gives the pages
//! of the ones freed back to Windows, so that the next block faults every page in anew. A holder
//! that goes through thousands of such blocks a second (decoded storage kept for a while, a
//! texture's bytes between their read and their copy) had its threads wait there for each other,
//! and for every other thread that asked the heap for anything. [`Blocks`] keeps what such a
//! holder lets go of, up to a bound, for its next.
//!
//! `CLANCY_BLOCK_REUSE=0` turns it off: every block comes from the heap and goes back to it.

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

/// The smallest size kept; smaller requests take a block of it.
const LEAST: usize = 4096;
/// Sizes a doubling is split in: a block is at most a quarter larger than asked for.
const STEPS: usize = 4;
/// The largest size kept.
pub const MOST: usize = 16 << 20;
const CLASSES: usize = (MOST / LEAST).trailing_zeros() as usize * STEPS + 1;

/// The size of a block for `len` bytes and its class; none over [`MOST`].
fn class(len: usize) -> Option<(usize, usize)> {
    if len > MOST {
        return None;
    }
    if len <= LEAST {
        return Some((LEAST, 0));
    }
    // `len - 1` lies in [2^p, 2^(p+1)): the steps of that doubling.
    let p = (len - 1).ilog2() as usize;
    let step = (1 << p) / STEPS;
    let nth = (len - (1 << p)).div_ceil(step);
    Some(((1 << p) + nth * step, (p - LEAST.trailing_zeros() as usize) * STEPS + nth))
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = crate::switch::on_by_default("CLANCY_BLOCK_REUSE");
        tracing::info!(on, "memory of decoded storage and of texture reads: blocks used again (CLANCY_BLOCK_REUSE)");
        on
    })
}

/// Blocks let go of, by size, for the next request of that size.
pub struct Blocks {
    kept: [Mutex<Vec<Vec<u8>>>; CLASSES],
    bytes: AtomicUsize,
}

impl Default for Blocks {
    fn default() -> Self {
        Self::new()
    }
}

impl Blocks {
    pub const fn new() -> Self {
        Self { kept: [const { Mutex::new(Vec::new()) }; CLASSES], bytes: AtomicUsize::new(0) }
    }

    /// A block kept, of the class `len` bytes go in: empty, with room for them.
    fn reused(&self, len: usize) -> Option<Vec<u8>> {
        let (size, i) = class(len).filter(|_| on())?;
        let block = self.kept[i].lock().unwrap_or_else(|e| e.into_inner()).pop()?;
        self.bytes.fetch_sub(size, Relaxed);
        Some(block)
    }

    /// The size asked of the heap for `len` bytes: their class's, so that the block can be kept.
    fn room(len: usize) -> usize {
        class(len).filter(|_| on()).map_or(len, |(size, _)| size)
    }

    /// An empty vector with room for `len` bytes, or none without memory for it. What the block
    /// held before is not read through it: its length is 0.
    pub fn take(&self, len: usize) -> Option<Vec<u8>> {
        self.reused(len).or_else(|| {
            let mut block = Vec::new();
            block.try_reserve_exact(Self::room(len)).ok()?;
            Some(block)
        })
    }

    /// `len` zeros. A new block is asked of the heap as zeros, which for a large one are pages
    /// nothing has touched yet; only one used again is written over.
    pub fn zeroed(&self, len: usize) -> Vec<u8> {
        match self.reused(len) {
            Some(mut block) => {
                block.resize(len, 0);
                block
            }
            None => {
                let mut block = vec![0; Self::room(len)];
                block.truncate(len);
                block
            }
        }
    }

    /// `block` is done with: kept while the blocks kept are under `most` bytes with it, else
    /// freed.
    pub fn give(&self, mut block: Vec<u8>, most: usize) {
        let size = block.capacity();
        // One not of a class's size came from elsewhere.
        let Some((_, i)) = class(size).filter(|&(s, _)| s == size && on()) else { return };
        if self.bytes.fetch_add(size, Relaxed) + size > most {
            self.bytes.fetch_sub(size, Relaxed);
            return;
        }
        block.clear();
        self.kept[i].lock().unwrap_or_else(|e| e.into_inner()).push(block);
    }

    /// Blocks kept are freed, the largest first, until at most `most` bytes are left.
    pub fn shrink(&self, most: usize) {
        for kept in self.kept.iter().rev() {
            while self.bytes() > most {
                let Some(block) = kept.lock().unwrap_or_else(|e| e.into_inner()).pop() else { break };
                self.bytes.fetch_sub(block.capacity(), Relaxed);
            }
        }
    }

    /// Bytes kept.
    pub fn bytes(&self) -> usize {
        self.bytes.load(Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_length_has_the_least_class_that_holds_it() {
        let mut sizes: Vec<usize> = Vec::new();
        for len in (0..70_000).chain((1..=64).map(|i| i * (MOST / 64) - 1)).chain([MOST - 1, MOST]) {
            let (size, i) = class(len).unwrap();
            assert!(size >= len && i < CLASSES, "{len}");
            assert!(len <= LEAST || size - len <= len / STEPS + 1, "{len} in {size}");
            assert_eq!(class(size), Some((size, i)), "a class's own size stays in it");
            if sizes.last() != Some(&size) {
                sizes.push(size);
            }
        }
        assert!(sizes.is_sorted());
        assert_eq!(class(MOST), Some((MOST, CLASSES - 1)));
        assert_eq!(class(MOST + 1), None);
    }

    #[test]
    fn a_block_given_is_the_next_of_its_size_and_the_bound_holds() {
        let blocks = Blocks::new();
        let mut a = blocks.take(5000).unwrap();
        a.resize(5000, 7);
        let at = a.as_ptr();
        blocks.give(a, 1 << 20);
        assert_eq!(blocks.bytes(), 5120);
        let other = blocks.take(9000).unwrap();
        assert_ne!(other.as_ptr(), at, "another size");
        let b = blocks.take(5100).unwrap();
        assert_eq!((b.as_ptr(), b.len(), blocks.bytes()), (at, 0, 0));
        // Over the bound, of no class, or over the most: freed.
        blocks.give(b, 5119);
        blocks.give(Vec::with_capacity(5001), 1 << 20);
        blocks.give(blocks.take(MOST + 1).unwrap(), usize::MAX);
        assert_eq!(blocks.bytes(), 0);
        for n in [4096, 5120, 100_000] {
            blocks.give(blocks.take(n).unwrap(), 1 << 20);
        }
        assert!(blocks.bytes() > 0);
        blocks.shrink(10_000);
        assert_eq!(blocks.bytes(), 4096 + 5120, "the largest goes first");
        blocks.shrink(0);
        assert_eq!(blocks.bytes(), 0);
        assert!(blocks.kept.iter().all(|k| k.lock().unwrap().is_empty()));
    }

    #[test]
    fn zeros_are_zeros_in_a_new_block_and_in_one_used_again() {
        let blocks = Blocks::new();
        for len in [0, 1, 4096, 5000, 700_001, MOST, MOST + 1] {
            let mut b = blocks.zeroed(len);
            assert!(b.len() == len && b.iter().all(|&x| x == 0), "{len} new");
            b.fill(9);
            blocks.give(b, usize::MAX / 2);
            let b = blocks.zeroed(len);
            assert!(b.len() == len && b.iter().all(|&x| x == 0), "{len} again");
        }
    }

    #[test]
    fn threads_side_by_side_never_share_a_block() {
        static BLOCKS: Blocks = Blocks::new();
        std::thread::scope(|s| {
            for t in 0..8u8 {
                s.spawn(move || {
                    for i in 0..5000usize {
                        let len = 4096 + (i * 797) % 30_000;
                        let mut b = BLOCKS.take(len).unwrap();
                        b.resize(len, t);
                        assert!(b.iter().all(|&x| x == t));
                        BLOCKS.give(b, 256 << 10);
                        assert!(BLOCKS.bytes() <= (256 << 10) + 8 * 40_960);
                    }
                });
            }
        });
        BLOCKS.shrink(0);
        assert_eq!(BLOCKS.bytes(), 0);
    }
}
