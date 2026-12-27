//! The heavy stretches of a background thread's work, at a lower priority than the rest of it.
//!
//! The storage workers inflate, unpack and detile beside the title's threads, which need the
//! processor more: run below them, a title's thread that becomes ready takes a worker's place at
//! once. But a worker takes the layer's locks too (the mip handles' for a few microseconds a
//! read) and calls the host's device, which has its own. Stopped there by the title's threads,
//! it keeps what it holds until a processor is free, and threads of the title that ask for it wait
//! as long. So a worker has the title's own priority, and is below it only in a
//! stretch of plain computing that takes no lock of its own ([`stretch`]). (What it writes may be
//! the title's memory, whose guard, where a page has one, takes the layer's for a moment.)
//!
//! Where requests are late their workers are raised, and no stretch lowers them ([`raised`]).

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether the workers are raised now, by another thread too.
static RAISED: AtomicBool = AtomicBool::new(false);

/// Said before the workers' priorities are set: whether they are raised over their own.
pub fn raised(on: bool) {
    RAISED.store(on, Ordering::Release);
}

/// Sets this thread's priority: below normal, or normal.
fn set(low: bool) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL, THREAD_PRIORITY_NORMAL,
        };
        // SAFETY: this thread's own handle.
        unsafe { SetThreadPriority(GetCurrentThread(), if low { THREAD_PRIORITY_BELOW_NORMAL } else { THREAD_PRIORITY_NORMAL }) };
    }
    #[cfg(not(windows))]
    let _ = low;
}

thread_local! {
    /// Whether this thread asked for it and is in no stretch now.
    static ASKED: Cell<bool> = const { Cell::new(false) };
}

/// This thread's heavy stretches run below normal from now on, the rest at the normal priority.
pub fn below() {
    set(false);
    ASKED.set(true);
}

/// Whether this thread is below normal.
fn is_low() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadPriority, THREAD_PRIORITY_NORMAL};
        // SAFETY: this thread's own handle.
        unsafe { GetThreadPriority(GetCurrentThread()) < THREAD_PRIORITY_NORMAL }
    }
    #[cfg(not(windows))]
    false
}

/// A heavy stretch, until it is dropped.
#[must_use]
pub struct Stretch(bool);

/// This thread computes, holding no lock, until the guard goes. Nothing on a thread that did not
/// ask for it ([`below`]), nor inside another stretch.
pub fn stretch() -> Stretch {
    let asked = !RAISED.load(Ordering::Acquire) && ASKED.take();
    if asked {
        set(true);
        // Raised between the look and the call: either this sees it, or the raise comes after.
        if RAISED.load(Ordering::Acquire) {
            set(false);
        }
    }
    Stretch(asked)
}

impl Drop for Stretch {
    fn drop(&mut self) {
        if self.0 {
            // (Raised meanwhile: left there, unless this thread lowered itself after.)
            if !RAISED.load(Ordering::Acquire) || is_low() {
                set(false);
            }
            ASKED.set(true);
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadPriority, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL, THREAD_PRIORITY_BELOW_NORMAL, THREAD_PRIORITY_NORMAL};

    use super::*;

    #[test]
    fn only_a_stretch_is_below() {
        // SAFETY: this thread's own handle.
        let now = || unsafe { GetThreadPriority(GetCurrentThread()) };
        std::thread::spawn(move || {
            drop(stretch());
            assert_eq!(now(), THREAD_PRIORITY_NORMAL, "not asked for");
            below();
            assert_eq!(now(), THREAD_PRIORITY_NORMAL);
            for _ in 0..2 {
                let outer = stretch();
                assert_eq!(now(), THREAD_PRIORITY_BELOW_NORMAL);
                drop(stretch());
                assert_eq!(now(), THREAD_PRIORITY_BELOW_NORMAL, "the outer one goes on");
                drop(outer);
                assert_eq!(now(), THREAD_PRIORITY_NORMAL);
            }
            // Raised within a stretch: it stays so behind it, and the next ones lower nothing.
            let stretched = stretch();
            raised(true);
            // SAFETY: this thread's own handle.
            unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
            drop(stretched);
            let next = stretch();
            assert_eq!(now(), THREAD_PRIORITY_ABOVE_NORMAL);
            drop(next);
            assert_eq!(now(), THREAD_PRIORITY_ABOVE_NORMAL);
            raised(false);
            drop(stretch());
            assert_eq!(now(), THREAD_PRIORITY_NORMAL);
        })
        .join()
        .unwrap();
    }
}
