//! The threads that decode.
//!
//! The engine's mixer must never wait for a decoder, so the decoding happens on two or three threads of our own, at the priority of the mixer's
//! own thread: what they do is due within a few of its steps (5 ms each). They take orders from one list, the most urgent kind first: a block of
//! reverb is asked for in the very next step, a voice has some steps' worth of samples in hand, a stream tens of milliseconds.
//!
//! An order only says where to look. What there is to do is found there, under that place's own lock: an order too many does no harm, and no
//! voice ever waits for another one's decoding. The threads run as long as the program does.
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};

use crate::{Sound, lock};

/// Where a thread is to look: the reverb stream, the voice, the Opus stream of that number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Job {
    Block(usize),
    Voice(usize),
    Packet(usize),
}

/// How soon somebody must look there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Haste {
    /// There is time until a thread comes by, or until there are enough orders to be worth waking one: that takes the engine's thread longer
    /// than all the rest of an order.
    Later,
    /// One thread must be awake.
    Soon,
    /// It is due in the mixer's next step: another thread, if one has nothing to do, for the one that is awake may be held up.
    Now,
}

#[derive(Default)]
struct Orders {
    blocks: VecDeque<usize>,
    voices: VecDeque<usize>,
    packets: VecDeque<usize>,
    /// How many threads are at work, and how many have nothing to do.
    awake: usize,
    resting: usize,
}

/// As many voices as may wait for each thread that is awake before another is woken.
const MANY: usize = 12;

/// Whether a resting thread should be woken for queued work of urgency `haste`.
fn should_wake(resting: usize, awake: usize, waiting: usize, haste: Haste) -> bool {
    let due = haste == Haste::Now || haste == Haste::Soon && awake == 0;
    resting > 0 && waiting > 0 && (due || waiting > MANY * awake.max(1))
}

impl Orders {
    fn next(&mut self) -> Option<Job> {
        let block = self.blocks.pop_front().map(Job::Block);
        block.or_else(|| self.voices.pop_front().map(Job::Voice)).or_else(|| self.packets.pop_front().map(Job::Packet))
    }
}

pub struct Crew {
    orders: Mutex<Orders>,
    more: Condvar,
    begun: AtomicBool,
}

impl Crew {
    pub fn new() -> Crew {
        // Every place has one order in the list at most, so the lists never grow.
        let room = || VecDeque::with_capacity(crate::xma::VOICES);
        let orders = Orders { blocks: room(), voices: room(), packets: room(), awake: 0, resting: 0 };
        Crew { orders: Mutex::new(orders), more: Condvar::new(), begun: AtomicBool::new(false) }
    }

    /// Leaves an order.
    pub fn send(&self, job: Job, haste: Haste) {
        let mut orders = lock(&self.orders);
        match job {
            Job::Block(at) => orders.blocks.push_back(at),
            Job::Voice(at) => orders.voices.push_back(at),
            Job::Packet(at) => orders.packets.push_back(at),
        }
        self.wake(orders, haste);
    }

    /// An order that was left before can wait no longer.
    pub fn hurry(&self, haste: Haste) {
        self.wake(lock(&self.orders), haste);
    }

    fn wake(&self, orders: MutexGuard<Orders>, haste: Haste) {
        let waiting = orders.blocks.len() + orders.voices.len() + orders.packets.len();
        let wake = should_wake(orders.resting, orders.awake, waiting, haste);
        drop(orders);
        if wake {
            self.more.notify_one();
        }
    }

    fn wait(&self) -> Job {
        let mut orders = lock(&self.orders);
        loop {
            if let Some(job) = orders.next() {
                return job;
            }
            (orders.awake, orders.resting) = (orders.awake - 1, orders.resting + 1);
            orders = self.more.wait(orders).unwrap_or_else(PoisonError::into_inner);
            (orders.awake, orders.resting) = (orders.awake + 1, orders.resting - 1);
        }
    }

    /// The next order, if there is one: for the tests, which do the threads' work themselves.
    #[cfg(test)]
    pub fn take(&self) -> Option<Job> {
        lock(&self.orders).next()
    }

    /// How many threads are awake and resting: for tests synchronizing with real worker threads.
    #[cfg(test)]
    pub fn counts(&self) -> (usize, usize) {
        let orders = lock(&self.orders);
        (orders.awake, orders.resting)
    }
}

impl Sound {
    /// Begins the threads, the first time it is called.
    pub fn begin(&'static self) {
        if self.crew.begun.swap(true, Relaxed) {
            return;
        }
        let processors = std::thread::available_parallelism().map_or(4, |n| n.get());
        let count = if processors >= 8 { 3 } else { 2 };
        for n in 1..=count {
            if let Err(e) = std::thread::Builder::new().name(format!("clancy sound {n}")).spawn(move || self.run()) {
                tracing::error!("sound: thread {n} of {count} did not begin: {e}");
            }
        }
        tracing::info!("sound: {count} threads decode, at the mixer's priority");
    }

    fn run(&self) {
        // SAFETY: the thread's own handle and a priority there is.
        if let Err(e) = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) } {
            tracing::warn!("sound: a decoding thread keeps the usual priority: {e}");
        }
        lock(&self.crew.orders).awake += 1;
        loop {
            self.work(self.crew.wait());
        }
    }

    /// Does what there is to do where `job` says.
    pub fn work(&self, job: Job) {
        let done = catch_unwind(AssertUnwindSafe(|| match job {
            Job::Block(at) => self.compute_block(at),
            Job::Voice(at) => self.decode_voice(at),
            Job::Packet(at) => self.decode_packet(at),
        }));
        if done.is_err() {
            once!(error, "sound: {job:?} was given up after an error of ours");
            // The engine waits for an answer to these two; a voice is looked at again with its next update.
            match job {
                Job::Block(at) => self.give_up_block(at),
                Job::Packet(at) => self.give_up_packet(at),
                Job::Voice(_) => {}
            }
        }
    }
}

/// For the tests with real threads: whether `done` comes true within some seconds.
#[cfg(test)]
pub fn soon(mut done: impl FnMut() -> bool) -> bool {
    let begun = std::time::Instant::now();
    while !done() {
        if begun.elapsed().as_secs() >= 10 {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_most_urgent_kind_comes_first_and_each_kind_in_its_order() {
        let crew = Crew::new();
        for job in [Job::Packet(1), Job::Voice(7), Job::Block(3), Job::Voice(2), Job::Block(1), Job::Packet(0)] {
            crew.send(job, Haste::Soon);
        }
        let order: Vec<Job> = std::iter::from_fn(|| crew.take()).collect();
        assert_eq!(order, [Job::Block(3), Job::Block(1), Job::Voice(7), Job::Voice(2), Job::Packet(1), Job::Packet(0)]);
    }

    #[test]
    fn should_wake_follows_haste_and_backlog_thresholds() {
        // No resting thread or no queued work: never wake.
        for haste in [Haste::Later, Haste::Soon, Haste::Now] {
            assert!(!should_wake(0, 0, 1, haste));
            assert!(!should_wake(0, 1, MANY * 4, haste));
            assert!(!should_wake(2, 0, 0, haste));
            assert!(!should_wake(2, 1, 0, haste));
        }
        // Haste::Now always wakes a resting thread when work is queued, even if another is awake.
        assert!(should_wake(2, 0, 1, Haste::Now));
        assert!(should_wake(2, 1, 1, Haste::Now));
        assert!(should_wake(1, 2, 1, Haste::Now));
        // Haste::Soon wakes only when nobody is awake or the backlog exceeds MANY per awake thread.
        assert!(should_wake(2, 0, 1, Haste::Soon));
        assert!(!should_wake(2, 1, 1, Haste::Soon));
        assert!(!should_wake(2, 1, MANY, Haste::Soon));
        assert!(should_wake(2, 1, MANY + 1, Haste::Soon));
        // Haste::Later wakes only on backlog overflow.
        assert!(!should_wake(2, 0, MANY, Haste::Later));
        assert!(should_wake(2, 0, MANY + 1, Haste::Later));
        assert!(!should_wake(2, 1, MANY, Haste::Later));
        assert!(should_wake(2, 1, MANY + 1, Haste::Later));
        assert!(!should_wake(1, 2, 2 * MANY, Haste::Later));
        assert!(should_wake(1, 2, 2 * MANY + 1, Haste::Later));
    }

    #[test]
    fn haste_now_wakes_a_resting_thread_while_another_is_busy() {
        use std::sync::atomic::Ordering::{Acquire, Release};

        let crew = Crew::new();
        let busy_started = AtomicBool::new(false);
        let release = (Mutex::new(false), Condvar::new());
        let done_1 = AtomicBool::new(false);
        let done_2 = AtomicBool::new(false);

        std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    lock(&crew.orders).awake += 1;
                    loop {
                        match crew.wait() {
                            Job::Block(usize::MAX) => {
                                lock(&crew.orders).awake -= 1;
                                break;
                            }
                            Job::Block(0) => {
                                busy_started.store(true, Release);
                                let mut go = lock(&release.0);
                                while !*go {
                                    go = release.1.wait(go).unwrap_or_else(PoisonError::into_inner);
                                }
                            }
                            Job::Voice(1) => done_1.store(true, Release),
                            Job::Voice(2) => done_2.store(true, Release),
                            other => panic!("unexpected job {other:?}"),
                        }
                    }
                });
            }

            assert!(soon(|| crew.counts() == (0, 2)));
            // Occupy one thread with a slow job; the second remains resting.
            crew.send(Job::Block(0), Haste::Now);
            assert!(soon(|| busy_started.load(Acquire) && crew.counts() == (1, 1)));

            // Haste::Soon with 1 waiting <= MANY leaves the resting thread asleep; hurry(Haste::Now) wakes it.
            crew.send(Job::Voice(1), Haste::Soon);
            assert_eq!(crew.counts(), (1, 1));
            assert!(!done_1.load(Acquire));
            crew.hurry(Haste::Now);
            assert!(soon(|| done_1.load(Acquire)));

            // Once thread 2 rests again, send(..., Haste::Now) directly wakes it while thread 1 is still busy.
            assert!(soon(|| crew.counts() == (1, 1)));
            crew.send(Job::Voice(2), Haste::Now);
            assert!(soon(|| done_2.load(Acquire)));

            // Release the blocked thread and shut down both workers cleanly.
            *lock(&release.0) = true;
            release.1.notify_all();
            assert!(soon(|| crew.counts() == (0, 2)));
            crew.send(Job::Block(usize::MAX), Haste::Now);
            crew.send(Job::Block(usize::MAX), Haste::Now);
        });
    }
}
