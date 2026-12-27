//! The heavy stretches of a background thread's work, at a lower priority than the rest of it.
//!
//! The storage workers inflate, unpack and detile beside the title's threads, which need the
//! processor more: run below them, a title's thread that becomes ready takes a worker's place at
//! once. But a worker takes the layer's locks too (the mip handles' for a few microseconds a
//! read) and calls the host's device, which has its own. Stopped there by the title's threads,
//! it keeps what it holds until a processor is free, and threads of the title that ask for it wait
//! as long. So a worker has the title's own priority, and is below it only in a
//! stretch of plain computing that holds nothing ([`stretch`]).

use std::cell::Cell;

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

/// A heavy stretch, until it is dropped.
#[must_use]
pub struct Stretch(bool);

/// This thread computes, holding no lock, until the guard goes. Nothing on a thread that did not
/// ask for it ([`below`]), nor inside another stretch.
pub fn stretch() -> Stretch {
    let asked = ASKED.take();
    if asked {
        set(true);
    }
    Stretch(asked)
}

impl Drop for Stretch {
    fn drop(&mut self) {
        if self.0 {
            set(false);
            ASKED.set(true);
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL, THREAD_PRIORITY_NORMAL};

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
        })
        .join()
        .unwrap();
    }
}
