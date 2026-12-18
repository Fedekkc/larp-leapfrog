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
//! Lock order: [`FILLING`] is taken with no lock of `crate::shadow`'s held,
//! and under it only the host device is called, to make a heap.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::{ID3D12Heap, ID3D12Resource};

use crate::hostmem::Pool;

/// A heap's bytes: what an AMD driver gives a committed buffer of 64 KiB.
pub(crate) const SLAB: u64 = 256 << 10;
/// The largest copy packed. One of a whole heap's bytes saves nothing.
pub(crate) const MOST: u64 = SLAB - STEP;
/// The step a buffer is placed on in a heap
/// (`D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT`).
const STEP: u64 = 64 << 10;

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
struct Filling {
    heap: ID3D12Heap,
    cutter: Cutter,
}

static FILLING: Mutex<Option<Filling>> = Mutex::new(None);

/// The heap being filled of card memory the CPU maps ([`mapped_buffer`]).
static FILLING_MAPPED: Mutex<Option<Filling>> = Mutex::new(None);

/// Copies placed in heaps here, heaps made, and copies made committed for a
/// place refused.
static PLACED: AtomicU64 = AtomicU64::new(0);
static HEAPS: AtomicU64 = AtomicU64::new(0);
static REFUSED: AtomicU64 = AtomicU64::new(0);

/// A place for a copy of `size` bytes: a heap and the offset in it. A new
/// heap where the one being filled has no room.
fn place(size: u64) -> Option<(ID3D12Heap, u64)> {
    place_in(&FILLING, size, || {
        let heap = crate::host::host()?.buffer_heap(Pool::Copies, SLAB)?;
        crate::host::name(&heap, || "small host copies, a heap of them".to_owned());
        said_first_heap();
        Some(heap)
    })
}

/// A place for a copy of `size` bytes in the heap `filling` is filling, or
/// in a new one from `new_heap` where it has no room.
fn place_in(
    filling: &Mutex<Option<Filling>>,
    size: u64,
    new_heap: impl FnOnce() -> Option<ID3D12Heap>,
) -> Option<(ID3D12Heap, u64)> {
    let mut filling = filling.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(f) = filling.as_mut()
        && let Some(offset) = f.cutter.cut(size)
    {
        return Some((f.heap.clone(), offset));
    }
    let heap = new_heap()?;
    let mut cutter = Cutter::default();
    let offset = cutter.cut(size)?;
    *filling = Some(Filling { heap: heap.clone(), cutter });
    Some((heap, offset))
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
    let placed = place_in(&FILLING_MAPPED, size, || {
        let heap = crate::host::host()?.mapped_buffer_heap(Pool::Copies, SLAB)?;
        crate::host::name(&heap, || "small host copies the CPU writes, a heap of them in card memory it maps".to_owned());
        Some(heap)
    })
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

/// [fork] The bytes of a heap of the PC's memory that small copies the CPU writes share
/// ([`pc_mapped_buffer`]); a copy over half of it has a heap of its own.
const PC_SLAB: u64 = 2 << 20;

/// [fork] The heap of the PC's memory being filled, and how far.
struct PcFilling {
    heap: ID3D12Heap,
    used: u64,
}

static FILLING_PC: Mutex<Option<PcFilling>> = Mutex::new(None);

/// [fork] A buffer of `size` bytes in the PC's memory, write-combined and mapped for the CPU
/// (written, never read), that shaders read over the bus and may write: the place
/// `crate::shadow` puts a buffer object's or a taken buffer's copy instead of card memory the
/// CPU maps while the card is past its target (`CLANCY_FORK_COPIES_PC=1`,
/// `crate::forkvram::copies_to_pc`). The same rules as [`mapped_buffer`]'s heaps: a place is
/// used once in a heap made zeroed, each copy holds its heap ([`hold`]), so a copy starts
/// zeroed as a committed one does. `None` where no heap or buffer could be made (the caller
/// goes on as before).
pub(crate) fn pc_mapped_buffer(size: u64) -> Option<(ID3D12Resource, *mut u8)> {
    let host = crate::host::host()?;
    let len = size.max(1).next_multiple_of(STEP);
    let (heap, offset) = if len > PC_SLAB / 2 {
        (pc_heap(len)?, 0)
    } else {
        let mut filling = FILLING_PC.lock().unwrap_or_else(|e| e.into_inner());
        match filling.as_mut() {
            Some(f) if f.used + len <= PC_SLAB => {
                let at = f.used;
                f.used += len;
                (f.heap.clone(), at)
            }
            _ => {
                let heap = pc_heap(PC_SLAB)?;
                *filling = Some(PcFilling { heap: heap.clone(), used: len });
                (heap, 0)
            }
        }
    };
    let buffer = host.uav_buffer_from(&heap, offset, size).filter(|buffer| hold(buffer, &heap))?;
    let mut data: *mut std::ffi::c_void = std::ptr::null_mut();
    let range = windows::Win32::Graphics::Direct3D12::D3D12_RANGE { Begin: 0, End: 0 };
    // SAFETY: a buffer placed in a CPU-visible heap; mapped for its life (no range read).
    let ok = unsafe { buffer.Map(0, Some(&range), Some(&mut data)) }.is_ok() && !data.is_null();
    ok.then_some((buffer, data.cast::<u8>()))
}

/// [fork] A heap of `bytes` of the PC's memory, write-combined for the CPU, buffers only,
/// counted with the copies (in the PC's memory, `crate::hostmem`).
fn pc_heap(bytes: u64) -> Option<ID3D12Heap> {
    use windows::Win32::Graphics::Direct3D12::*;
    let host = crate::host::host()?;
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: bytes,
        Properties: D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_CUSTOM,
            CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_COMBINE,
            MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
            ..Default::default()
        },
        Alignment: 0,
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    };
    let mut heap: Option<ID3D12Heap> = None;
    // SAFETY: plain creation.
    let made = unsafe { host.device.CreateHeap(&desc, &mut heap) };
    let Some(heap) = made.as_ref().ok().and(heap) else {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(error = ?made.err(), bytes, "fork vram2: no heap of the PC's memory for copies (said once)");
        });
        return None;
    };
    crate::hostmem::heap(Pool::Copies, &heap);
    crate::residency::set_heap(&host.device, &heap, crate::residency::Priority::Low);
    crate::host::name(&heap, || "fork: copies the CPU writes, a heap of them in the PC's memory".to_owned());
    Some(heap)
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
    use super::{Cutter, MOST, SLAB, packed};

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
}
