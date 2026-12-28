//! Memory of the game's that the card can be shown where it lies ("Memory" in docs/PC_SYSTEM.md).
//!
//! The console's processors see the same memory. Here the card sees of the game's what the renderer opens for it (`render::space`), and
//! Windows opens memory in two ways, each with a catch. By its address: then it reads the first byte of every page and writes it back, and
//! what another thread wrote there in between is lost. (The engine's heap for small blocks keeps its books in just those places. It lost a
//! step of them now and then, and two threads had the same block.) By the handle of a section: then nobody's bytes are touched, but Windows
//! keeps the section for good, whatever is closed and even when the process is gone: each start of the game cost the PC 2 GB until its next.
//!
//! So a piece is opened by its address when it is new. Before anybody has it, there is nothing in it to lose.
//!
//! Then it is put away until the renderer shows it to the card. On AMD's cards the first of them stay in the card's reach instead ([`stay`]):
//! a card was lost reading one that had been put away and never shown.
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{OnceLock, PoisonError, RwLock};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12Device13, ID3D12Heap, ID3D12Pageable};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory4};
use windows::core::Interface;
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

use super::memory::{PAGE, commit, range};
use crate::d3d::err;
use crate::render::slow::{self, On};

/// Whole pages of 64 KiB, and the heap they are for the card (none: there was no card when they were new). They stay as long as the process does.
#[derive(Clone, Debug)]
pub(crate) struct Piece {
    pub(crate) from: usize,
    pub(crate) to: usize,
    pub(crate) heap: Option<ID3D12Heap>,
}

/// By where they begin.
static PIECES: RwLock<BTreeMap<usize, Piece>> = RwLock::new(BTreeMap::new());
/// Who opens them.
static CARD: OnceLock<ID3D12Device13> = OnceLock::new();
/// How many bytes of new pieces may still stay in the card's reach.
static STAY: AtomicU64 = AtomicU64::new(0);

/// How many bytes of the pieces stay in the card's reach from when they are new (`CLANCY_PIECES_STAY`, in MiB; 0: none). Unless asked for,
/// 3 GiB on AMD's cards and none on others. Windows keeps them in the PC's memory for good, so no more than an eighth of that.
fn stay(amd: bool, memory: u64, asked: Option<&str>) -> u64 {
    match asked.and_then(|v| v.trim().parse::<u64>().ok()) {
        Some(mib) => mib.saturating_mul(1 << 20),
        None if amd => (3 << 30).min(memory / 8),
        None => 0,
    }
}

/// Whether a card of AMD's has this device.
fn amd(card: &ID3D12Device13) -> bool {
    // SAFETY: plain questions.
    let maker = unsafe {
        let of = |f: IDXGIFactory4| f.EnumAdapterByLuid::<IDXGIAdapter1>(card.GetAdapterLuid())?.GetDesc1();
        CreateDXGIFactory1().and_then(of).map_or(0, |d| d.VendorId)
    };
    maker == 0x1002
}

/// The PC's memory in bytes (0: it does not say).
fn memory() -> u64 {
    let mut all = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: a structure of ours that says its size.
    if unsafe { GlobalMemoryStatusEx(&mut all) } == 0 { 0 } else { all.ullTotalPhys }
}

/// Whether a new piece of so many bytes is one of those that stay; it is counted then.
fn stays(left: &AtomicU64, bytes: usize) -> bool {
    left.fetch_update(Relaxed, Relaxed, |left| left.checked_sub(bytes as u64)).is_ok()
}

/// What is new from here on is opened with this device.
pub(crate) fn open_with(device: &ID3D12Device) -> Result<(), String> {
    let device = device.cast().map_err(err("a device that opens memory in place"))?;
    CARD.get_or_init(|| {
        let bytes = stay(amd(&device), memory(), std::env::var("CLANCY_PIECES_STAY").ok().as_deref());
        STAY.store(bytes, Relaxed);
        tracing::info!("memory: up to {} MiB of the game's stay in the card's reach (CLANCY_PIECES_STAY)", bytes >> 20);
        device
    });
    Ok(())
}

/// The piece an address lies in. (None: nothing is there, or it came from somewhere else.)
pub(crate) fn around(address: usize) -> Option<Piece> {
    let pieces = PIECES.read().unwrap_or_else(PoisonError::into_inner);
    pieces.range(..=address).next_back().map(|(_, piece)| piece).filter(|piece| address < piece.to).cloned()
}

/// New memory in one piece, whole pages of 64 KiB. Its addresses begin on `align` (0: on such a page).
pub(crate) fn new(bytes: usize, align: usize) -> Option<usize> {
    let bytes = bytes.next_multiple_of(PAGE);
    range(bytes, align, false).filter(|&at| fill(at, bytes))
}

/// Memory in one piece behind whole pages of a range that have none.
pub(super) fn fill(at: usize, bytes: usize) -> bool {
    if !commit(at, bytes) {
        return false;
    }
    let began = Instant::now();
    let heap = CARD.get().and_then(|card| match opened(card, at, bytes) {
        Ok(heap) => Some(heap),
        Err(e) => {
            tracing::error!("memory: the card cannot be shown {bytes:#x} bytes at {at:#x}: {e}");
            None
        }
    });
    slow::spent(On::Memory, began.elapsed());
    PIECES.write().unwrap_or_else(PoisonError::into_inner).insert(at, Piece { from: at, to: at + bytes, heap });
    true
}

fn opened(card: &ID3D12Device13, at: usize, bytes: usize) -> windows::core::Result<ID3D12Heap> {
    // SAFETY: memory of ours that nobody else knows of yet.
    unsafe {
        let heap: ID3D12Heap = card.OpenExistingHeapFromAddress1(at as *const c_void, bytes)?;
        // (Much of it the card is never shown: until it is, Windows may do with the pages as with any other. See `render::space`.)
        if !stays(&STAY, bytes) {
            card.Evict(&[Some(heap.cast::<ID3D12Pageable>()?)])?;
        }
        Ok(heap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_pieces_stay_in_reach_of_amds_cards() {
        const GIB: u64 = 1 << 30;
        assert_eq!((stay(true, 32 * GIB, None), stay(true, 16 * GIB, None), stay(false, 32 * GIB, None)), (3 * GIB, 2 * GIB, 0));
        assert_eq!((stay(true, 32 * GIB, Some("0")), stay(false, 0, Some(" 512 ")), stay(true, 32 * GIB, Some("x"))), (0, GIB / 2, 3 * GIB));
        let left = AtomicU64::new(100);
        assert_eq!([60, 50, 40, 1].map(|bytes| stays(&left, bytes)), [true, false, true, false]);
        assert!(memory() > GIB);
    }

    #[test]
    fn an_address_leads_to_its_piece() {
        let at = new(3 * PAGE + 1, 2 << 20).unwrap();
        assert!(at.is_multiple_of(2 << 20) && at >= 1 << 32 && at + 4 * PAGE < 1 << 40);
        let piece = around(at + 4 * PAGE - 1).unwrap();
        assert_eq!((piece.from, piece.to), (at, at + 4 * PAGE));
        assert!(around(at - 1).is_none_or(|p| p.from != at) && around(at + 4 * PAGE).is_none_or(|p| p.from != at));
        // SAFETY: memory of this test's: it is there to its last byte, and empty.
        unsafe {
            let last = (at + 4 * PAGE - 1) as *mut u8;
            assert_eq!(last.read(), 0);
            last.write(5);
        }
    }

    #[test]
    fn pieces_fill_a_range_in_any_order() {
        let at = range(16 * PAGE, 0, false).unwrap();
        // From the middle, up to its neighbours, at both ends, and one that is all there is between two others.
        for (first, pages) in [(6, 2), (8, 1), (0, 1), (15, 1), (3, 3), (1, 2)] {
            assert!(around(at + first * PAGE).is_none() && fill(at + first * PAGE, pages * PAGE), "pages {first} to {}", first + pages);
            let piece = around(at + (first + pages) * PAGE - 1).unwrap();
            assert_eq!((piece.from, piece.to), (at + first * PAGE, at + (first + pages) * PAGE));
            // SAFETY: memory of this test's.
            unsafe { ((at + first * PAGE) as *mut usize).write(first) };
        }
        assert!(around(at + 9 * PAGE).is_none() && around(at + 14 * PAGE).is_none());
        // SAFETY: as above.
        assert!([0, 1, 3, 6, 8, 15].iter().all(|&first| unsafe { ((at + first * PAGE) as *const usize).read() } == first));
    }
}
