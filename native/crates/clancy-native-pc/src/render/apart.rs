//! Counts that many threads add to all the time, each on lines of the processor's cache of its own (`docs/PC_RENDER.md`, "The recorder").
//!
//! A line that several threads write goes from one's cache to the next one's with every write, which costs more than what is counted there. The engine
//! writes some 5,000 entries and records of views a frame, and each was counted two to four times in one place. Here a thread has a line, which it
//! shares only when there are more threads than lines; who wants to know the sum adds them up, once every some hundred frames.
//!
//! `CLANCY_NATIVE_RENDER_APART=0` has all threads add to one line again, to compare the two.
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering, Ordering::Relaxed};

/// Lines (a power of two: more than there are threads of the engine's that write views).
const LINES: usize = 32;

#[repr(align(64))]
#[derive(Default)]
struct Line(AtomicU64);

/// A sum since the start, with [`AtomicU64`]'s names for what is done with it.
#[derive(Default)]
pub(crate) struct Apart([Line; LINES]);

/// Whether threads keep out of each other's way here.
#[inline]
fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| super::stays_on("CLANCY_NATIVE_RENDER_APART"))
}

/// The line of the calling thread.
#[inline]
fn line() -> usize {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    thread_local!(static MINE: usize = if on() { NEXT.fetch_add(1, Relaxed) % LINES } else { 0 });
    MINE.with(|&n| n)
}

impl Apart {
    #[inline]
    pub(crate) fn fetch_add(&self, n: u64, _: Ordering) {
        self.0[line()].0.fetch_add(n, Relaxed);
    }

    pub(crate) fn load(&self, _: Ordering) -> u64 {
        self.0.iter().fold(0, |sum, l| sum.wrapping_add(l.0.load(Relaxed)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_lost_whoever_counts() {
        let count = Apart::default();
        std::thread::scope(|s| {
            for n in 1..=2 * LINES as u64 {
                let count = &count;
                s.spawn(move || (0..1000).for_each(|_| count.fetch_add(n, Relaxed)));
            }
        });
        let lines = 2 * LINES as u64;
        assert_eq!(count.load(Relaxed), 1000 * lines * (lines + 1) / 2);
        assert_eq!((align_of::<Apart>(), size_of::<Apart>()), (64, 64 * LINES));
    }

    /// What it costs to count from six threads at once, in one place and apart (a measurement, to run by name).
    #[test]
    #[ignore = "a measurement"]
    fn what_a_count_costs() {
        const TIMES: u64 = 5_000_000;
        let (one, apart) = (AtomicU64::new(0), Apart::default());
        let time = |f: &(dyn Fn() + Sync)| {
            let began = std::time::Instant::now();
            std::thread::scope(|s| (0..6).for_each(|_| _ = s.spawn(|| (0..TIMES).for_each(|_| f()))));
            began.elapsed().as_nanos() as f64 / TIMES as f64
        };
        for _ in 0..3 {
            println!("in one place {:.1} ns, apart {:.1} ns", time(&|| _ = one.fetch_add(1, Relaxed)), time(&|| apart.fetch_add(1, Relaxed)));
        }
    }
}
