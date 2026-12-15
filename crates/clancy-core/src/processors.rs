//! How many logical processors this process may run on, and whether that
//! makes a small processor for the layer's thread defaults.
//!
//! Counted from the process's affinity mask, not from the machine: a user who
//! limits the game to some of the processors (Task Manager, `start
//! /affinity`), or a test that pins it, gets the defaults of that many.

use std::sync::OnceLock;

/// At most this many logical processors is a small processor (six cores with
/// two threads each, or fewer): there the layer's helper threads compete with
/// the title's own for the processor, and its thread defaults are leaner.
pub const SMALL: usize = 12;

/// The logical processors this process may run on: those of its affinity
/// mask (`GetProcessAffinityMask`), else `available_parallelism` (4 when that
/// fails too). Read once.
pub fn usable() -> usize {
    static USABLE: OnceLock<usize> = OnceLock::new();
    *USABLE.get_or_init(|| {
        let usable = counted(process_mask(), std::thread::available_parallelism().map_or(4, |n| n.get()));
        tracing::info!(usable, small = is_small(usable), "processors: the process may run on {usable}");
        usable
    })
}

/// Whether `usable` logical processors make a small processor ([`SMALL`]).
pub fn is_small(usable: usize) -> bool {
    usable <= SMALL
}

/// [`is_small`] of this process's [`usable`] processors.
pub fn small() -> bool {
    is_small(usable())
}

/// The processors of `mask`, or `otherwise` (at least 1) with no mask: the
/// host answers none, or 0 for a process with threads in several groups.
fn counted(mask: Option<usize>, otherwise: usize) -> usize {
    match mask {
        Some(mask) if mask != 0 => mask.count_ones() as usize,
        _ => otherwise.max(1),
    }
}

#[cfg(windows)]
fn process_mask() -> Option<usize> {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessAffinityMask};
    let (mut process, mut system) = (0usize, 0usize);
    // SAFETY: the process's pseudo handle, and two masks to fill.
    let ok = unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut process, &mut system) } != 0;
    ok.then_some(process)
}

#[cfg(not(windows))]
fn process_mask() -> Option<usize> {
    None
}

#[cfg(test)]
mod tests {
    use super::{SMALL, counted, is_small, usable};

    #[test]
    fn the_mask_counts_its_processors() {
        assert_eq!(counted(Some(0xfff), 20), 12);
        assert_eq!(counted(Some(0b1010_0101), 20), 4);
        assert_eq!(counted(Some(usize::MAX), 4), usize::BITS as usize);
    }

    #[test]
    fn no_mask_or_an_empty_one_falls_back() {
        assert_eq!(counted(None, 20), 20);
        assert_eq!(counted(Some(0), 20), 20);
        assert_eq!(counted(None, 0), 1);
    }

    #[test]
    fn twelve_processors_or_fewer_are_small() {
        assert!(is_small(1));
        assert!(is_small(6));
        assert!(is_small(SMALL));
        assert!(!is_small(SMALL + 1));
        assert!(!is_small(20));
    }

    #[test]
    fn this_process_may_run_on_at_least_one() {
        assert!(usable() >= 1);
    }
}
