//! The photos of the game's phone, whose rows its readers have to find.
//!
//! A finished photo comes back from the card with its rows at the distance a copy of the card's can write (a multiple of 256 bytes). The three readers
//! of such a picture (the export, the whole JPEG and the cut one) work with rows that have nothing between them. Where the two differ they walked the
//! wrong rows, and the photo was black or slanted. After a reader's own beginning the distances are set to those of the rows as they lie; only for a
//! picture whose rows were written here, and only if they are as many as the reader counts. `CLANCY_PHOTO_LAYOUT=0` leaves that out.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering::*};
use std::sync::{Mutex, PoisonError};

/// Where the game's program begins; nothing before [`install`].
static BASE: AtomicUsize = AtomicUsize::new(0);

/// What sets up a reader's layout (its object, the picture's description), and the three calls of it.
const LAYOUT: usize = 0x1F7_A220;
const READERS: [(usize, [u8; 5]); 3] =
    [(0x249_ABBA, [0xE8, 0x61, 0xF6, 0xAD, 0xFF]), (0x249_C28C, [0xE8, 0x8F, 0xDF, 0xAD, 0xFF]), (0x249_C75B, [0xE8, 0xC0, 0xDA, 0xAD, 0xFF])];

/// Before any code of the game's runs. If one of the calls is another than it should be, all three stay as they are.
///
/// # Safety
/// `base` is where the program of this build is mapped.
pub(crate) unsafe fn install(base: usize) {
    BASE.store(base, Release);
    let set = std::env::var("CLANCY_PHOTO_LAYOUT").ok();
    if !wanted(set.as_deref()) {
        tracing::info!("photos: the phone's readers keep their own rows (CLANCY_PHOTO_LAYOUT)");
        return;
    }
    // SAFETY: inside the program's code, by contract.
    let there = |&(rva, old): &(usize, [u8; 5])| unsafe { ((base + rva) as *const [u8; 5]).read_unaligned() } == old;
    if !READERS.iter().all(there) {
        tracing::warn!("photos: the phone's readers are not where they should be, and keep their own rows");
        return;
    }
    for (rva, old) in &READERS {
        // SAFETY: a call that was just compared; ours has the signature of what it called, and calls that itself.
        if let Err(e) = unsafe { clancy_native_loader::call_site(base + rva, old, begin_reader as *const () as usize) } {
            tracing::warn!("photos: a reader of the phone's at +{rva:x} keeps its own rows: {e}");
        }
    }
}

fn wanted(set: Option<&str>) -> bool {
    !set.is_some_and(|set| ["0", "off", "false", "no"].iter().any(|no| set.trim().eq_ignore_ascii_case(no)))
}

/// Rows the card was told to write for the processor: where, how far apart, how many. The latest ones.
static ROWS: Mutex<VecDeque<(usize, u32, u32)>> = Mutex::new(VecDeque::new());
const KEPT: usize = 256;

/// The renderer copies a picture for one of the engine's readers to `address`.
pub(crate) fn rows_go_to(address: u64, pitch: u32, rows: u32) {
    let mut all = ROWS.lock().unwrap_or_else(PoisonError::into_inner);
    let address = address as usize;
    all.retain(|known| known.0 != address);
    if all.len() == KEPT {
        all.pop_front();
    }
    all.push_back((address, pitch, rows));
}

fn rows_at(address: usize) -> Option<(u32, u32)> {
    let all = ROWS.lock().unwrap_or_else(PoisonError::into_inner);
    all.iter().find(|known| known.0 == address).map(|&(_, pitch, rows)| (pitch, rows))
}

unsafe extern "system" fn begin_reader(layout: usize, desc: usize) -> usize {
    // SAFETY: the engine's function, which this call went to, and its own arguments.
    unsafe {
        let engines: unsafe extern "system" fn(usize, usize) -> usize = std::mem::transmute(BASE.load(Acquire) + LAYOUT);
        let answer = engines(layout, desc);
        as_they_lie(layout, desc);
        answer
    }
}

/// Sets the distances of a reader's rows and slices to those of the rows as they lie.
///
/// # Safety
/// `layout` is the reader's layout, begun, and `desc` the description of the item it reads (eight bytes into the item), or null.
unsafe fn as_they_lie(layout: usize, desc: usize) {
    if layout == 0 || desc <= 8 {
        return;
    }
    // SAFETY: by contract. The address the item is read from is that of its copy only as long as that is there.
    unsafe {
        let at = ((desc + 0x10) as *const usize).read_unaligned();
        if at == 0 || at != ((desc + 0x48) as *const usize).read_unaligned() {
            return;
        }
        let own = |offset: usize| ((layout + offset) as *const u32).read_unaligned();
        let Some([row, slice]) = rows_at(at).and_then(|lie| distances([own(0x18), own(0x20)], lie)) else { return };
        for offset in [0x08, 0x18] {
            ((layout + offset) as *mut [u32; 2]).write_unaligned([row, slice]);
        }
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| tracing::info!("photos: a picture is read with its rows {row} bytes apart"));
    }
}

/// The distances for a reader that counts `pitch` and `rows`, if the rows lie further apart and are as many.
fn distances([pitch, rows]: [u32; 2], (lie, there): (u32, u32)) -> Option<[u32; 2]> {
    (lie > pitch && rows == there && rows > 0).then(|| lie.checked_mul(rows).map(|slice| [lie, slice])).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reader_gets_the_rows_as_they_lie() {
        assert_eq!(distances([3456, 536], (3584, 536)), Some([3584, 3584 * 536]));
        for (own, lie) in [([3584, 536], (3584, 536)), ([3456, 536], (3584, 535)), ([3456, 0], (3584, 0)), ([1, 2], (u32::MAX, 2))] {
            assert_eq!(distances(own, lie), None);
        }
        let mut layout = [0u32; 9];
        (layout[6], layout[8]) = (3456, 536);
        // The item: what it is read from at +0x18, its copy at +0x50.
        let mut item = [0usize; 11];
        let read = |layout: &mut [u32; 9], item: &[usize; 11]| {
            // SAFETY: both are as large as what is looked at.
            unsafe { as_they_lie(layout.as_mut_ptr() as usize, item.as_ptr() as usize + 8) };
            [layout[2], layout[3], layout[6], layout[7]]
        };
        (item[3], item[10]) = (0x7654_3000, 0x7654_3000);
        assert_eq!(read(&mut layout, &item), [0, 0, 3456, 0], "nobody wrote rows there");
        rows_go_to(0x7654_3000, 3584, 536);
        item[10] = 0;
        assert_eq!(read(&mut layout, &item), [0, 0, 3456, 0], "its copy is gone");
        item[10] = item[3];
        assert_eq!(read(&mut layout, &item), [3584, 3584 * 536, 3584, 3584 * 536]);
        for off in ["0", " off ", "FALSE", "no"] {
            assert!(!wanted(Some(off)));
        }
        assert!(wanted(None) && wanted(Some("")) && wanted(Some("1")));
    }

    #[test]
    fn the_calls_lead_where_they_should() {
        for (rva, old) in READERS {
            let by = i32::from_le_bytes(old[1..].try_into().unwrap()) as isize;
            assert_eq!((rva + 5).checked_add_signed(by), Some(LAYOUT));
        }
    }

    #[test]
    #[ignore = "needs the game's executable (CLANCY_TEST_GAME_EXE)"]
    fn the_calls_are_the_builds() {
        let base = crate::engine::title_exe::mapped();
        // SAFETY: the copy, which nobody runs.
        unsafe { install(base) };
        for (rva, old) in READERS {
            // SAFETY: as above.
            assert_ne!(unsafe { ((base + rva) as *const [u8; 5]).read_unaligned() }, old, "{rva:#x}");
        }
    }
}
