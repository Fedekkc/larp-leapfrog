//! A slot of the title's two small pools is taken by its own bit, build 1.0.2.1 only
//! (`CLANCY_SLOT_POOLS`, on unless `0` or `off`).
//!
//! The title waits for its batches of jobs with 40 events, and has 16 locks beside them. Each pool is
//! a 64-bit word with a bit for each free slot. The take picks the lowest one (`tzcnt`), but clears
//! its bit with a mask it turns in 32 bits (`mov edx, -2; rol edx, cl; movsxd rdx, edx`). Taking slot
//! 31 so clears every bit above it too, and those slots are never free again; one above it clears the
//! bit of another (slot 33 that of slot 1), and the next take gets the same slot: two batches wait
//! with one event. With no bit left it takes slot 64, past the pool: the batch is not waited for, its
//! owner takes its memory back, and a worker calls a job that is gone. A PC meets this where many
//! batches are out at once: with more processors than the console, or workers held up for a moment.
//!
//! Both takes are the layer's here: the lowest free slot, its own bit. With none free they wait for
//! one. The title gives slots back as before (its mask there is made in 64 bits).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// BLAKE3 of build 1.0.2.1's image, the only build the offsets below describe.
const RETAIL_BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "CLANCY_SLOT_POOLS";

/// A pool: its take (no arguments, the slot's address), whole, whose first instruction is seven bytes
/// (`mov rax, [rip+free]`); where its word and its first slot are; a slot's bytes; how many.
struct Pool {
    take: usize,
    code: &'static [u8],
    free: usize,
    slots: usize,
    stride: usize,
    count: u32,
}

const ENTRY: usize = 7;

const POOLS: [Pool; 2] = [
    Pool {
        take: 0x55D_43A0,
        code: &[
            0x48, 0x8B, 0x05, 0x59, 0x1B, 0xA1, 0x04, 0xF3, 0x48, 0x0F, 0xBC, 0xC8, 0xBA, 0xFE, 0xFF, 0xFF, 0xFF, 0xD3, 0xC2, 0x48,
            0x63, 0xD2, 0x48, 0x21, 0xC2, 0xF0, 0x48, 0x0F, 0xB1, 0x15, 0x3E, 0x1B, 0xA1, 0x04, 0x75, 0xE3, 0x48, 0x8D, 0x05, 0xF5,
            0x17, 0xA1, 0x04, 0x48, 0x8D, 0x04, 0xC8, 0xC3,
        ],
        free: 0x9FE_5F00,
        slots: 0x9FE_5BC0,
        stride: 8,
        count: 40,
    },
    Pool {
        take: 0xAD_5DB0,
        code: &[
            0x48, 0x8B, 0x05, 0x51, 0x01, 0x51, 0x09, 0xF3, 0x48, 0x0F, 0xBC, 0xC8, 0xBA, 0xFE, 0xFF, 0xFF, 0xFF, 0xD3, 0xC2, 0x48,
            0x63, 0xD2, 0x48, 0x21, 0xC2, 0xF0, 0x48, 0x0F, 0xB1, 0x15, 0x36, 0x01, 0x51, 0x09, 0x75, 0xE3, 0xC1, 0xE1, 0x05, 0x48,
            0x8D, 0x05, 0xE2, 0xFD, 0x50, 0x09, 0x48, 0x8D, 0x84, 0x01, 0x40, 0x01, 0x00, 0x00, 0xC3,
        ],
        free: 0x9FE_5F08,
        slots: 0x9FE_5D00,
        stride: 0x20,
        count: 16,
    },
];

static BASE: AtomicUsize = AtomicUsize::new(0);
/// Takes that found none free.
static WAITED: AtomicU64 = AtomicU64::new(0);

/// Takes the lowest free slot of the `count` whose bits `free` has, and whether it was waited for.
fn take(free: &AtomicU64, count: u32) -> (usize, bool) {
    let all = (1u64 << count) - 1;
    let mut looks = 0u32;
    let mut word = free.load(Ordering::Acquire);
    loop {
        let there = word & all;
        if there == 0 {
            looks = looks.saturating_add(1);
            if looks == 16384 {
                tracing::warn!("slot pools: all {count} slots of one of the game's pools are taken; it waits for one ({SWITCH})");
            }
            match looks {
                0..64 => std::hint::spin_loop(),
                64..16384 => std::thread::yield_now(),
                _ => std::thread::sleep(std::time::Duration::from_millis(1)),
            }
            word = free.load(Ordering::Acquire);
            continue;
        }
        let slot = there.trailing_zeros();
        match free.compare_exchange_weak(word, word & !(1 << slot), Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return (slot as usize, looks != 0),
            Err(now) => word = now,
        }
    }
}

/// In place of the take of pool `POOL`.
extern "system" fn slot<const POOL: usize>() -> usize {
    let (base, pool) = (BASE.load(Ordering::Relaxed), &POOLS[POOL]);
    // SAFETY: the pool's word in the mapped image, on eight bytes, which the title changes with atomic
    // instructions.
    let free = unsafe { AtomicU64::from_ptr((base + pool.free) as *mut u64) };
    let (slot, waited) = take(free, pool.count);
    if waited {
        let n = WAITED.fetch_add(1, Ordering::Relaxed) + 1;
        if n.is_power_of_two() {
            tracing::warn!("slot pools: all {} slots of one of the game's pools were taken, and it waited for one; {n} so far ({SWITCH})", pool.count);
        }
    }
    base + pool.slots + slot * pool.stride
}

/// Puts both takes in place in the image at `base`, if it is the build above and the switch is on.
/// Called before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    static ONCE: OnceLock<()> = OnceLock::new();
    if ONCE.set(()).is_err() {
        return;
    }
    if !clancy_core::switch::on_by_default(SWITCH) {
        tracing::info!("slot pools: off ({SWITCH})");
        return;
    }
    if blake3_hex != RETAIL_BUILD {
        tracing::info!("slot pools: none for this build ({SWITCH})");
        return;
    }
    // SAFETY: the retail image (its hash), mapped at `base`.
    let same = |p: &Pool| unsafe { std::slice::from_raw_parts((base + p.take) as *const u8, p.code.len()) } == p.code;
    if !POOLS.iter().all(same) {
        tracing::warn!("slot pools: the game's code is not the one read; left as it is");
        return;
    }
    BASE.store(base, Ordering::Relaxed);
    for (pool, hook) in POOLS.iter().zip([slot::<0> as *const () as usize, slot::<1> as *const () as usize]) {
        // SAFETY: the start of a function compared whole, its entry one whole instruction; the hook has
        // its signature and does all it did; no title code runs yet.
        match unsafe { clancy_loader::replace(base + pool.take, &pool.code[..ENTRY], hook) } {
            Ok(()) => tracing::info!("slot pools: a slot of the pool of {} at title+{:#x} is taken by its own bit ({SWITCH})", pool.count, pool.take),
            Err(e) => tracing::warn!("slot pools: title+{:#x} left as it is: {e}", pool.take),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_code_names_the_pools_in_the_table() {
        for p in &POOLS {
            let at = |i: usize| i32::from_le_bytes(p.code[i..i + 4].try_into().unwrap());
            let free = |end: usize, i: usize| (p.take + end).wrapping_add_signed(at(i) as isize);
            assert_eq!((free(7, 3), free(34, 30)), (p.free, p.free));
            assert_eq!(p.code.last(), Some(&0xC3));
        }
    }

    #[test]
    fn every_slot_is_taken_once() {
        let free = AtomicU64::new((1 << 40) - 1);
        for slot in 0..40 {
            assert_eq!(take(&free, 40), (slot, false));
            assert_eq!(free.load(Ordering::Relaxed), (1u64 << 40) - (2 << slot), "its own bit alone");
        }
        for slot in [37, 31, 5] {
            free.fetch_or(1 << slot, Ordering::Relaxed);
            assert_eq!(take(&free, 40), (slot, false));
        }
        assert_eq!(free.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn with_none_free_one_is_waited_for() {
        // A bit past the slots is none of them.
        let free = AtomicU64::new(1 << 40);
        std::thread::scope(|threads| {
            let taken = threads.spawn(|| take(&free, 40));
            std::thread::sleep(std::time::Duration::from_millis(20));
            assert!(!taken.is_finished());
            free.fetch_or(1 << 33, Ordering::Release);
            assert_eq!(taken.join().unwrap(), (33, true));
        });
        assert_eq!(free.load(Ordering::Relaxed), 1 << 40);
    }

    #[test]
    fn no_slot_is_two_threads_at_once() {
        let free = AtomicU64::new((1 << 6) - 1);
        let held: [std::sync::atomic::AtomicBool; 6] = Default::default();
        std::thread::scope(|threads| {
            for _ in 0..8 {
                threads.spawn(|| {
                    for _ in 0..2000 {
                        let slot = take(&free, 6).0;
                        assert!(!held[slot].swap(true, Ordering::AcqRel));
                        held[slot].store(false, Ordering::Release);
                        free.fetch_or(1 << slot, Ordering::Release);
                    }
                });
            }
        });
        assert_eq!(free.load(Ordering::Relaxed), (1 << 6) - 1);
    }
}
