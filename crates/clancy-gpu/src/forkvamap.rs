//! [fork 2.8.1] Card address ranges the layer let go of lately, for device-removed reports.
//!
//! The removal of 2.8.0 on an RX 6600 (DEVICE_HUNG with a page fault at `0x5668ea000`) could not
//! be placed: DRED named no allocation alive or freed there (with some 16,000 objects let go a
//! second its list of freed ones is short), and the report only measured the fault against the
//! title's memory copies and the view heaps. The layer's own address ranges that go away while
//! the device lives are kept here, newest last, with the time they went: chunks of reserved
//! buffers mapped to NULL and reserved buffers ended (`crate::sparse`), heaps of host copies
//! placed again let go (`crate::ownedslab`). [`near`] says which of them held the faulting
//! address and how long before the report; `crate::sparse::fork_near` and
//! `crate::ownedslab::fork_near` say what holds it now.

use std::collections::VecDeque;
use std::sync::Mutex;

/// The ranges kept: at a few hundred unmappings a second, the last seconds.
const MOST: usize = 4096;

/// A range let go: its first address, its bytes, what it was, and when (`crate::host::now_us`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Gone {
    pub(crate) start: u64,
    pub(crate) bytes: u64,
    pub(crate) what: &'static str,
    pub(crate) at_us: u64,
}

/// The last [`MOST`] (or `most`) ranges let go, oldest first.
pub(crate) struct Ring {
    most: usize,
    gone: VecDeque<Gone>,
}

impl Ring {
    pub(crate) const fn new(most: usize) -> Ring {
        Ring { most, gone: VecDeque::new() }
    }

    pub(crate) fn push(&mut self, gone: Gone) {
        if self.most == 0 || gone.bytes == 0 {
            return;
        }
        if self.gone.len() == self.most {
            self.gone.pop_front();
        }
        self.gone.push_back(gone);
    }

    /// The ranges that held `va`, newest first, at most `count`.
    pub(crate) fn holding(&self, va: u64, count: usize) -> Vec<Gone> {
        self.gone
            .iter()
            .rev()
            .filter(|g| va >= g.start && va - g.start < g.bytes)
            .take(count)
            .copied()
            .collect()
    }

    /// The range ending closest below `va` (none holding it), for a fault a little past an end.
    pub(crate) fn below(&self, va: u64) -> Option<Gone> {
        self.gone
            .iter()
            .filter(|g| g.start.saturating_add(g.bytes) <= va)
            .max_by_key(|g| (g.start + g.bytes, g.at_us))
            .copied()
    }

    pub(crate) fn len(&self) -> usize {
        self.gone.len()
    }
}

static RING: Mutex<Ring> = Mutex::new(Ring::new(MOST));

/// Notes `[start, start + bytes)` let go now as `what`.
pub(crate) fn note(start: u64, bytes: u64, what: &'static str) {
    if start == 0 {
        return;
    }
    let gone = Gone { start, bytes, what, at_us: crate::host::now_us() };
    RING.lock().unwrap_or_else(|e| e.into_inner()).push(gone);
}

/// For device-removed reports: the ranges let go lately that held `va` (and how long ago), or the
/// nearest below it.
pub(crate) fn near(va: u64) -> String {
    // A report may come from a thread that panicked holding the lock: never wait.
    let Ok(ring) = RING.try_lock() else {
        return "; the layer's ranges let go lately: busy".into();
    };
    describe(&ring, va, crate::host::now_us())
}

fn describe(ring: &Ring, va: u64, now_us: u64) -> String {
    let ago = |g: &Gone| now_us.saturating_sub(g.at_us) as f64 / 1000.0;
    let holding = ring.holding(va, 4);
    if !holding.is_empty() {
        let list: Vec<String> = holding
            .iter()
            .map(|g| format!("{} {:#x}+{:#x} (offset {:#x}) {:.1} ms before", g.what, g.start, g.bytes, va - g.start, ago(g)))
            .collect();
        return format!("; inside ranges the layer let go lately (newest first, of {}): {}", ring.len(), list.join(", "));
    }
    match ring.below(va) {
        Some(g) => format!(
            "; in no range the layer let go lately (of {}); the nearest below: {} {:#x}+{:#x}, {:#x} past its end, {:.1} ms before",
            ring.len(),
            g.what,
            g.start,
            g.bytes,
            va - g.start - g.bytes,
            ago(&g)
        ),
        None => format!("; in no range the layer let go lately (of {})", ring.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gone(start: u64, bytes: u64, at_us: u64) -> Gone {
        Gone { start, bytes, what: "chunk", at_us }
    }

    #[test]
    fn the_ring_keeps_the_newest_and_finds_what_held_an_address() {
        let mut ring = Ring::new(3);
        ring.push(gone(0x1000, 0x1000, 1));
        ring.push(gone(0x5000, 0x1000, 2));
        ring.push(gone(0x1000, 0x2000, 3));
        ring.push(gone(0x9000, 0x1000, 4));
        assert_eq!(ring.len(), 3, "the oldest went");
        assert_eq!(ring.holding(0x1800, 4), vec![gone(0x1000, 0x2000, 3)]);
        assert_eq!(ring.holding(0x6000, 4), Vec::<Gone>::new(), "an end is not inside");
        assert_eq!(ring.below(0x8000), Some(gone(0x5000, 0x1000, 2)));
        assert_eq!(ring.below(0x1000), None);
        ring.push(gone(0x20000, 0, 5));
        assert_eq!(ring.len(), 3, "an empty range is not kept");
    }

    #[test]
    fn the_report_says_inside_or_the_nearest_below() {
        let mut ring = Ring::new(8);
        ring.push(Gone { start: 0x5660_0000, bytes: 0x40_0000, what: "a reserved buffer's chunk (geometry)", at_us: 1_000 });
        let inside = describe(&ring, 0x5661_0000, 3_500);
        assert!(inside.contains("inside ranges the layer let go lately"), "{inside}");
        assert!(inside.contains("offset 0x10000"), "{inside}");
        assert!(inside.contains("2.5 ms before"), "{inside}");
        let past = describe(&ring, 0x56d0_0000, 3_500);
        assert!(past.contains("0x300000 past its end"), "{past}");
        assert_eq!(describe(&Ring::new(8), 1, 0), "; in no range the layer let go lately (of 0)");
    }
}
