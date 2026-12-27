//! The small host copies of `crate::shadow` packed into heaps they share.
//!
//! A copy of memory the GPU owns and a buffer object's copy (`Shadow`'s
//! `owned_copy` and `uploaded_copy`) are buffers of their bytes on 64 KiB,
//! most of them 64 KiB. Made committed, each takes an allocation of its own
//! on an AMD card of at least [`SLAB`] bytes: a Radeon Memory Visualizer
//! trace of a 6-minute drive (RX 6600 XT, 8 GB, driver 26.11.2) had 5,770
//! such copies alive in 256 KiB allocations each, 1.4 GB of the card's
//! memory for 361 MB of copies. Their pool counts them at 64 KiB
//! (`crate::hostmem`), so the rest was memory nothing named.
//!
//! Here a copy of up to [`MOST`] bytes is placed in a heap of [`SLAB`]
//! bytes of the card's memory, buffers only, from the heap's first byte up:
//! four copies of 64 KiB to a heap. A place is used once. The heap is new
//! and made zeroed, so a copy placed in it is zeroed as a committed one is,
//! with no clear. A heap a copy no longer fits into is let go here; each
//! copy placed in it holds it (private data), so it goes with the last of
//! them, and the pool counts it whole until then.
//!
//! Copies come and go by the thousand a minute, and a heap stays as long as
//! any of its copies: replaying the trace's copies, heaps of 256 KiB held
//! 421 MB at its end, of 1 MiB 530, of 16 MiB 1,264 (1,488 committed).
//!
//! Packing saves memory and nothing else, so it is for a card short of it
//! (`crate::cardmem::pack_copies`); elsewhere every copy is made committed
//! as before. A copy that cannot be placed is made committed too.
//!
//! A heap was made by the thread whose copy found no room, every fourth copy.
//! On a full card the driver takes tens of milliseconds for one, and where the
//! thread was the one in the once-a-frame pass over the heap's buffer views
//! (`crate::draw`), every recording thread waited for it. With
//! `CLANCY_COPY_HEAPS_AHEAD` (on by default) a few heaps stand ready
//! ([`READY`]), made on the thread of `crate::ahead` as they are taken; a thread
//! that finds none ready makes its own, as before.
//!
//! Lock order: a [`Shelf`]'s lock is taken with no lock of `crate::shadow`'s
//! held, and nothing is called under it; a heap is made with it let go.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Condvar, Mutex};

use windows::Win32::Graphics::Direct3D12::{ID3D12Heap, ID3D12Resource};

use crate::hostmem::Pool;

/// A heap's bytes: what an AMD driver gives a committed buffer of 64 KiB.
pub(crate) const SLAB: u64 = 256 << 10;
/// The largest copy packed. One of a whole heap's bytes saves nothing.
pub(crate) const MOST: u64 = SLAB - STEP;
/// The step a buffer is placed on in a heap
/// (`D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT`).
const STEP: u64 = 64 << 10;
/// Heaps that stand ready on a shelf, at most: 8 MB of the card's memory.
const READY: usize = 32;

/// `CLANCY_COPY_HEAPS_AHEAD` (read once): on unless turned off, and only with
/// the thread that makes them (`CLANCY_UPLOAD_AHEAD`).
fn ahead_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = clancy_core::switch::on_by_default("CLANCY_COPY_HEAPS_AHEAD") && crate::ahead::on();
        tracing::info!(on, ready = READY, "host copies: the heaps they are packed into made ahead (CLANCY_COPY_HEAPS_AHEAD)");
        on
    })
}

/// Where the next copy goes in the heap being filled.
#[derive(Debug, Default)]
struct Cutter {
    used: u64,
}

impl Cutter {
    /// The offset of a copy of `size` bytes in the heap, from where the
    /// last copy ended; `None` where it does not fit (a new heap is due).
    fn cut(&mut self, size: u64) -> Option<u64> {
        // Bounded before rounding: a size near `u64::MAX` would overflow.
        if size > MOST {
            return None;
        }
        let size = size.max(1).next_multiple_of(STEP);
        let at = self.used;
        if at + size > SLAB {
            return None;
        }
        self.used = at + size;
        Some(at)
    }
}

/// Whether a copy of `size` bytes is one to pack. `MOST` is on a step, so a
/// size up to it stays up to it once rounded; nothing is rounded here, so a
/// size near `u64::MAX` cannot overflow.
fn packed(size: u64) -> bool {
    size <= MOST
}
const _: () = assert!(MOST.is_multiple_of(STEP));

/// The heap being filled.
struct Filling<H> {
    heap: H,
    cutter: Cutter,
}

/// What a [`Shelf`] holds.
struct Stock<H> {
    /// The heap being filled.
    filling: Option<Filling<H>>,
    /// A thread that found no room and no heap ready makes the next one.
    making: bool,
    /// Heaps made ahead, nothing placed in them yet.
    ready: Vec<H>,
}

/// A heap being filled, and whether a thread makes the next one. The lock is
/// never held in a call to the host: a heap's creation there may take tens of
/// ms, and held it kept out every copy that had room.
struct Shelf<H> {
    state: Mutex<Stock<H>>,
    made: Condvar,
}

impl<H: Clone> Shelf<H> {
    const fn new() -> Self {
        Shelf { state: Mutex::new(Stock { filling: None, making: false, ready: Vec::new() }), made: Condvar::new() }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, Stock<H>> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Makes a heap with `new_heap` where fewer than `most` stand ready. Whether more are due:
    /// one at a time, since the thread that makes them has other work that a title thread may
    /// need sooner.
    fn stock(&self, most: usize, new_heap: impl FnOnce() -> Option<H>) -> bool {
        if self.state().ready.len() >= most {
            return false;
        }
        let Some(heap) = new_heap() else { return false };
        let mut state = self.state();
        state.ready.push(heap);
        let more = state.ready.len() < most;
        drop(state);
        // One that waits for another thread's making takes this one.
        self.made.notify_all();
        more
    }

    /// A place for `size` bytes in the heap being filled, else in one that
    /// stands ready (`taken` is called then, with no lock held), or in a new one
    /// from `new_heap` where there is none. One thread makes a heap at a time;
    /// another without room waits for it and looks again.
    fn place(&self, size: u64, taken: impl FnOnce(), new_heap: impl FnOnce() -> Option<H>) -> Option<(H, u64)> {
        /// Lets the next maker in, however this one ends.
        struct Turn<'a, H: Clone>(&'a Shelf<H>);
        impl<H: Clone> Drop for Turn<'_, H> {
            fn drop(&mut self) {
                self.0.state().making = false;
                self.0.made.notify_all();
            }
        }
        if !packed(size) {
            return None;
        }
        let mut state = self.state();
        loop {
            if let Some(f) = state.filling.as_mut()
                && let Some(offset) = f.cutter.cut(size)
            {
                return Some((f.heap.clone(), offset));
            }
            if let Some(heap) = state.ready.pop() {
                let mut cutter = Cutter::default();
                let offset = cutter.cut(size)?;
                let old = state.filling.replace(Filling { heap: heap.clone(), cutter });
                drop(state);
                // Perhaps the heap's last reference: released with no lock held.
                drop(old);
                taken();
                return Some((heap, offset));
            }
            if !state.making {
                break;
            }
            state = self.made.wait(state).unwrap_or_else(|e| e.into_inner());
        }
        state.making = true;
        drop(state);
        let turn = Turn(self);
        let heap = new_heap()?;
        let mut state = self.state();
        // Another took one that was made ahead meanwhile, and it has room: this one is kept.
        if let Some(f) = state.filling.as_mut()
            && let Some(offset) = f.cutter.cut(size)
        {
            let place = (f.heap.clone(), offset);
            state.ready.push(heap);
            drop(state);
            return Some(place);
        }
        let mut cutter = Cutter::default();
        let offset = cutter.cut(size)?;
        let old = state.filling.replace(Filling { heap: heap.clone(), cutter });
        drop(state);
        drop(turn);
        // Perhaps the heap's last reference: released with no lock held.
        drop(old);
        taken();
        Some((heap, offset))
    }
}

static FILLING: Shelf<ID3D12Heap> = Shelf::new();

/// The heap being filled of card memory the CPU maps ([`mapped_buffer`]).
static FILLING_MAPPED: Shelf<ID3D12Heap> = Shelf::new();

/// Copies placed in heaps here, heaps made, and copies made committed for a
/// place refused.
static PLACED: AtomicU64 = AtomicU64::new(0);
static HEAPS: AtomicU64 = AtomicU64::new(0);
static REFUSED: AtomicU64 = AtomicU64::new(0);

/// A place for a copy of `size` bytes: a heap and the offset in it. A new
/// heap where the one being filled has no room.
fn place(size: u64) -> Option<(ID3D12Heap, u64)> {
    FILLING.place(size, || ask_ahead(stock_card), new_heap)
}

/// One heap made ahead for [`FILLING`], and the next asked for behind the thread's other work.
fn stock_card() {
    if FILLING.stock(READY, new_heap) {
        ask_ahead(stock_card);
    }
}

/// [`stock_card`] for [`FILLING_MAPPED`].
fn stock_mapped() {
    if FILLING_MAPPED.stock(READY, new_mapped_heap) {
        ask_ahead(stock_mapped);
    }
}

/// Asks the thread of `crate::ahead` to fill a shelf, where heaps are made ahead; not while the
/// PC's memory is tight.
fn ask_ahead(fill: fn()) {
    if ahead_on() && !crate::lowram::tight() {
        crate::ahead::ask(fill);
    }
}

fn new_heap() -> Option<ID3D12Heap> {
    let heap = crate::host::host()?.buffer_heap(Pool::Copies, SLAB)?;
    crate::host::name(&heap, || "small host copies, a heap of them".to_owned());
    said_first_heap();
    Some(heap)
}

fn new_mapped_heap() -> Option<ID3D12Heap> {
    let heap = crate::host::host()?.mapped_buffer_heap(Pool::Copies, SLAB)?;
    crate::host::name(&heap, || "small host copies the CPU writes, a heap of them in card memory it maps".to_owned());
    Some(heap)
}

/// The first heap of copies made: said once.
fn said_first_heap() {
    if HEAPS.fetch_add(1, Relaxed) == 0 {
        tracing::info!(
            slab = SLAB,
            most = MOST,
            "host copies: copies of up to {} KiB packed into heaps of {} KiB of the card's memory they share \
             (every AMD card, any card with a budget under 10 GB, or CLANCY_PACK_COPIES=1)",
            MOST >> 10,
            SLAB >> 10
        );
    }
}

/// [`buffer`] in heaps of card memory the CPU maps (`D3D12_HEAP_TYPE_GPU_UPLOAD`,
/// `crate::host::Host::mapped_buffer_heap`), for the copies the CPU writes
/// there (`crate::shadow`, `CLANCY_BUFOBJ_MAPPED`): packed whatever
/// [`crate::cardmem::pack_copies`] says, since a committed one takes
/// [`SLAB`] bytes of an AMD card's memory for 64 KiB. `None` where it is
/// not packed or no such heap could be made: the caller makes it
/// committed.
pub(crate) fn mapped_buffer(
    size: u64,
    make: impl FnOnce(&ID3D12Heap, u64) -> Option<ID3D12Resource>,
) -> Option<ID3D12Resource> {
    if !packed(size) {
        return None;
    }
    let placed = FILLING_MAPPED
        .place(size, || ask_ahead(stock_mapped), new_mapped_heap)
        .and_then(|(heap, offset)| make(&heap, offset).filter(|buffer| hold(buffer, &heap)));
    match placed {
        Some(_) => PLACED.fetch_add(1, Relaxed),
        None => REFUSED.fetch_add(1, Relaxed),
    };
    placed
}

/// The buffer of a copy of `size` bytes, placed by `make` in a heap shared
/// with other copies at the offset given, where copies are packed
/// (`crate::cardmem::pack_copies`) and it is small enough. `None` where it
/// is not packed: the caller makes it committed.
pub(crate) fn buffer(size: u64, make: impl FnOnce(&ID3D12Heap, u64) -> Option<ID3D12Resource>) -> Option<ID3D12Resource> {
    if !packed(size) || !crate::cardmem::pack_copies() {
        return None;
    }
    let placed = place(size).and_then(|(heap, offset)| make(&heap, offset).filter(|buffer| hold(buffer, &heap)));
    match placed {
        Some(_) => PLACED.fetch_add(1, Relaxed),
        None => REFUSED.fetch_add(1, Relaxed),
    };
    placed
}

/// Copies placed, heaps made and places refused, since the start (for the
/// copies' lines).
#[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
pub(crate) fn counts() -> [u64; 3] {
    [PLACED.load(Relaxed), HEAPS.load(Relaxed), REFUSED.load(Relaxed)]
}

/// `buffer`, placed in `heap`, holds it until the host destroys it.
/// `false` where it cannot be made to (said once): the caller lets the
/// buffer go and makes the copy committed.
fn hold(buffer: &ID3D12Resource, heap: &ID3D12Heap) -> bool {
    // {3C7B1E52-9A40-4F0D-8B6E-2D5A91C0F7A3}
    const KEY: windows::core::GUID = windows::core::GUID::from_u128(0x3c7b1e52_9a40_4f0d_8b6e_2d5a91c0f7a3);
    // SAFETY: a plain call on a live object; the host takes a reference of
    // its own to the heap and releases it when it destroys the buffer.
    match unsafe { buffer.SetPrivateDataInterface(&KEY, heap) } {
        Ok(()) => true,
        Err(e) => {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| {
                tracing::warn!(error = %e, "host copies: a copy placed in a shared heap could not be made to hold it: made committed (said once)")
            });
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Cutter, MOST, SLAB, Shelf, packed};

    const K64: u64 = 64 << 10;

    #[test]
    fn four_copies_of_64_kib_fill_a_heap_and_a_fifth_needs_another() {
        let mut c = Cutter::default();
        assert_eq!(c.cut(K64), Some(0));
        assert_eq!(c.cut(K64), Some(K64));
        assert_eq!(c.cut(K64), Some(2 * K64));
        assert_eq!(c.cut(K64), Some(3 * K64));
        assert_eq!(c.cut(K64), None);
    }

    #[test]
    fn copies_are_placed_on_64_kib_and_never_past_the_heap() {
        let mut c = Cutter::default();
        // A copy's size is on 64 KiB; anything less takes a whole step.
        assert_eq!(c.cut(1), Some(0));
        assert_eq!(c.cut(K64 + 1), Some(K64));
        assert_eq!(c.cut(K64), Some(3 * K64));
        assert_eq!(c.cut(1), None);

        let mut c = Cutter::default();
        assert_eq!(c.cut(3 * K64), Some(0));
        assert_eq!(c.cut(2 * K64), None, "no room left: a new heap");
        assert_eq!(c.cut(K64), Some(3 * K64), "what fits still goes in");
        assert_eq!(c.cut(K64), None);
    }

    #[test]
    fn only_copies_smaller_than_a_heap_are_packed() {
        assert!(packed(0));
        assert!(packed(K64));
        assert!(packed(MOST));
        assert!(!packed(MOST + 1));
        assert!(!packed(SLAB));
        assert!(!packed(16 << 20));
        assert_eq!(Cutter::default().cut(SLAB), None);
    }

    #[test]
    fn sizes_near_the_largest_u64_are_refused_without_overflow() {
        // Rounding these up to 64 KiB would overflow (the second is the
        // first that does; the third is the last step below it).
        for size in [u64::MAX, u64::MAX - K64 + 2, u64::MAX - K64 + 1] {
            assert!(!packed(size), "{size:#x}");
            assert_eq!(Cutter::default().cut(size), None, "{size:#x}");
            let mut c = Cutter::default();
            assert_eq!(c.cut(K64), Some(0));
            assert_eq!(c.cut(size), None, "{size:#x}");
            assert_eq!(c.cut(K64), Some(K64), "a refused size leaves the heap as it was");
        }
    }

    #[test]
    fn a_copy_with_room_does_not_wait_for_a_heap_being_made() {
        use std::sync::mpsc::channel;
        let shelf = Shelf::<u32>::new();
        assert_eq!(shelf.place(K64, || (), || Some(1)), Some((1, 0)));
        let (began, making) = channel();
        let (go, wait) = channel::<()>();
        std::thread::scope(|s| {
            let shelf = &shelf;
            // Fills the rest but one step, then asks for more than is left.
            let steps = SLAB / K64;
            for i in 1..steps - 1 {
                assert_eq!(shelf.place(K64, || (), || None), Some((1, i * K64)));
            }
            let maker = s.spawn(move || {
                shelf.place(2 * K64, || (), || {
                    began.send(()).unwrap();
                    // Were the shelf held meanwhile, the take below would wait this out and get another place.
                    let _ = wait.recv_timeout(std::time::Duration::from_secs(5));
                    Some(2)
                })
            });
            making.recv().unwrap();
            // The step left is taken while the other thread makes its heap.
            assert_eq!(shelf.place(K64, || (), || None), Some((1, SLAB - K64)));
            // One without room waits, and takes from the heap made.
            let waiter = s.spawn(move || shelf.place(K64, || (), || Some(3)));
            // The maker may be done already where the take above waited it out.
            let _ = go.send(());
            assert_eq!(maker.join().unwrap(), Some((2, 0)));
            assert_eq!(waiter.join().unwrap(), Some((2, 2 * K64)));
        });
    }

    #[test]
    fn a_heap_refused_lets_the_next_one_be_made() {
        let shelf = Shelf::<u32>::new();
        assert_eq!(shelf.place(K64, || (), || None), None);
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| shelf.place(K64, || (), || panic!("a test's")))).is_err());
        assert_eq!(shelf.place(MOST + 1, || (), || Some(1)), None);
        assert_eq!(shelf.place(K64, || (), || Some(4)), Some((4, 0)));
    }

    #[test]
    fn a_heap_that_stands_ready_is_taken_before_one_is_made() {
        let shelf = Shelf::<u32>::new();
        let next = std::cell::Cell::new(10);
        let make = || {
            next.set(next.get() + 1);
            Some(next.get())
        };
        while shelf.stock(2, make) {}
        assert_eq!(next.get(), 12, "as many as asked");
        while shelf.stock(2, make) {}
        assert_eq!(next.get(), 12, "none more while they stand ready");
        let taken = std::cell::Cell::new(0);
        let place = |size| shelf.place(size, || taken.set(taken.get() + 1), || Some(1));
        assert_eq!(place(MOST), Some((12, 0)));
        assert_eq!(place(K64), Some((12, MOST)), "the room left first");
        assert_eq!(taken.get(), 1, "told only when a heap is begun");
        assert_eq!(place(MOST), Some((11, 0)));
        assert_eq!(place(MOST), Some((1, 0)), "none ready: made where it ran out");
        assert_eq!(taken.get(), 3);
        assert!(!shelf.stock(2, || None));
        assert_eq!(place(MOST), Some((1, 0)), "a refusal leaves the shelf as it was");
    }

    #[test]
    fn one_that_waits_for_a_heap_takes_one_made_ahead_meanwhile() {
        use std::sync::mpsc::channel;
        let shelf = Shelf::<u32>::new();
        let (began, making) = channel();
        let (go, wait) = channel::<()>();
        std::thread::scope(|s| {
            let shelf = &shelf;
            let maker = s.spawn(move || {
                shelf.place(K64, || (), || {
                    began.send(()).unwrap();
                    let _ = wait.recv_timeout(std::time::Duration::from_secs(5));
                    Some(1)
                })
            });
            making.recv().unwrap();
            let waiter = s.spawn(move || shelf.place(K64, || (), || Some(3)));
            shelf.stock(1, || Some(2));
            assert_eq!(waiter.join().unwrap(), Some((2, 0)), "not held up by the other's making");
            go.send(()).unwrap();
            // The one taken meanwhile has room: the maker uses that, and leaves its own ready.
            assert_eq!(maker.join().unwrap(), Some((2, K64)));
            assert_eq!(shelf.place(MOST, || (), || Some(4)), Some((1, 0)));
        });
    }
}
