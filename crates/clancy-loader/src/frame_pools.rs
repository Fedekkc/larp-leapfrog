//! A thread that asks a frame pool for room before the pools are set up waits for them (build 1.0.2.1).
//!
//! The pools each frame's memory is taken from keep what they have left in a word each (title+0x77AE340, six of
//! them). The boot writes the words on one thread while others begin: one that asks first reads 0, which is no pool
//! at all, and the title ends itself at an `int3` (title+0x31F50). The rest of the pool is written moments later: its
//! word, its base, its offset and the address of its first buffer, in that order. The thread waits here for all of
//! them, 1 ms at a time for at most 10 s.
//!
//! The title took a lock right before the stop and gives it back right behind it, so that is where the thread goes on:
//! behind the `int3`, with a 0 for the word it read and for what it wanted of it. The title then gives the lock back
//! and tries to change the word from 0, which it no longer is, and begins anew with the word as it is. What it had
//! worked out of the pool's other fields before (`rbx`) is worked out again here.
//!
//! A pool that is set up (it has a base) and has no room is left to the title. The code is compared before the wait
//! is turned on and before each wait.
//!
//! `CLANCY_FRAME_POOL_WAIT=0` (read by the caller) leaves the `int3`.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{EXCEPTION_BREAKPOINT, GetLastError, SetLastError};
use windows_sys::Win32::System::Diagnostics::Debug::{CONTEXT, EXCEPTION_POINTERS, EXCEPTION_RECORD};

/// BLAKE3 of build 1.0.2.1's image, the only build the offsets describe.
const RETAIL_BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

/// The pools' words.
const WORDS: usize = 0x77A_E340;
const POOLS: u64 = 6;
/// The title's read of the word: `lea rax, [WORDS]`, `mov r14, [rax+r12*8]`; behind it a test of a flag that was
/// set on the way to the stop.
const LOOK: usize = 0x3_1EE0;
const LOOK_CODE: [u8; 11] = [0x48, 0x8D, 0x05, 0x59, 0xC4, 0x77, 0x07, 0x4E, 0x8B, 0x34, 0xE0];
/// The lock given back: `mov rcx, rbp`, `call`, and the jump to the compare.
const GOES_ON: usize = STOP + 1;
/// `mov rcx, rbp; call title+0x4b40` (the lock), the stop, `mov rcx, rbp; call title+0x4d9dab0`, `jmp title+0x31f1e`.
const LOCK: usize = 0x3_1F48;
const STOP: usize = 0x3_1F50;
const STOP_CODE: [u8; 19] = [
    0x48, 0x89, 0xE9, 0xE8, 0xF0, 0x2B, 0xFD, 0xFF, 0xCC, 0x48, 0x89, 0xE9, 0xE8, 0x57, 0xBB, 0xD6, 0x04, 0xEB, 0xC3,
];
/// By pool: how many buffers it has (`u32`), its offset (`u32`), its base, and its first buffer (three a pool).
const COUNTS: usize = 0x77A_E280;
const OFFSETS: usize = 0x77A_E2A0;
const BASES: usize = 0x77A_E310;
const BUFFERS: usize = 0x77A_E1D0;
/// The longest wait; then the game ends where it did.
const WAIT_MOST: Duration = Duration::from_secs(10);

/// The image the wait is on for, 0 for none.
static BASE: AtomicUsize = AtomicUsize::new(0);
static WAITED: AtomicU64 = AtomicU64::new(0);

/// Turns the wait on for the image at `base` whose BLAKE3 is `blake3_hex`, once its code is the code read. Call
/// before the title runs.
pub fn wait_for_frame_pools(blake3_hex: &str, base: usize) -> Result<(), String> {
    if blake3_hex != RETAIL_BUILD {
        return Err("none for this build".into());
    }
    if !known(base) {
        return Err(format!("the code at title+{LOOK:#x} or title+{STOP:#x} is not the code read"));
    }
    BASE.store(base, Relaxed);
    Ok(())
}

/// The `N` bytes at `at`, if they are readable. No allocation: it runs in the exception handler too.
fn read<const N: usize>(at: usize) -> Option<[u8; N]> {
    if at == 0 || !crate::crash::readable(at, N) {
        return None;
    }
    // SAFETY: `N` bytes at `at` are committed readable memory.
    Some(unsafe { (at as *const [u8; N]).read_unaligned() })
}

fn known(base: usize) -> bool {
    base != 0 && base.checked_add(LOOK).and_then(read) == Some(LOOK_CODE) && base.checked_add(LOCK).and_then(read) == Some(STOP_CODE)
}

/// For the vectored handler: the stop on a pool not set up yet waits for it and goes on behind the stop
/// (`true`: continue execution). See the module's notes.
///
/// # Safety
/// `info` comes from the system, for an exception being dispatched on this thread, with its record and context
/// non-null.
pub(crate) unsafe fn waited_for_a_pool(info: *mut EXCEPTION_POINTERS) -> bool {
    let base = BASE.load(Relaxed);
    // SAFETY: the caller checked both pointers.
    let (record, context) = unsafe { (&*(*info).ExceptionRecord, &mut *(*info).ContextRecord) };
    if base == 0 || record.ExceptionCode != EXCEPTION_BREAKPOINT {
        return false;
    }
    // SAFETY: this thread's last error, which the title's code must not see change.
    let last = unsafe { GetLastError() };
    let pool = context.R12;
    let waited = wait(base, record, context, WAIT_MOST, || std::thread::sleep(Duration::from_millis(1)));
    // SAFETY: as above.
    unsafe { SetLastError(last) };
    if let Some(waited) = waited {
        let n = WAITED.fetch_add(1, Relaxed) + 1;
        if n.is_power_of_two() {
            tracing::warn!(
                "frame pools: the game asked pool {pool} for room before it was set up (it would end at title+{STOP:#x}); it \
                 waited {:.1} ms and goes on ({n} times so far; CLANCY_FRAME_POOL_WAIT=0 ends the game there instead)",
                waited.as_secs_f64() * 1e3
            );
        }
    }
    waited.is_some()
}

/// How long it waited; `None`, with `ctx` as it was, for any other stop and for a pool still without its word
/// after `most`.
fn wait(base: usize, fault: &EXCEPTION_RECORD, ctx: &mut CONTEXT, most: Duration, mut pause: impl FnMut()) -> Option<Duration> {
    // Windows reports the `int3` itself, some others the byte after it.
    let stops = |at: usize| matches!(at.checked_sub(base), Some(rva) if rva == STOP || rva == STOP + 1);
    if fault.ExceptionCode != EXCEPTION_BREAKPOINT
        || fault.ExceptionFlags != 0
        || !stops(fault.ExceptionAddress as usize)
        || !stops(ctx.Rip as usize)
        // A word that was there is a pool with no room.
        || ctx.R14 != 0
        || ctx.R12 >= POOLS
        || !known(base)
    {
        return None;
    }
    let pool = ctx.R12 as usize;
    let long = |at: usize| Some(u64::from_le_bytes(read(base + at)?));
    let word = |at: usize| Some(u64::from(u32::from_le_bytes(read(base + at)?)));
    // Its base is written after its word: with a base and no word it is a pool that was used up.
    if long(BASES + 8 * pool)? != 0 && long(WORDS + 8 * pool)? == 0 {
        return None;
    }
    let began = Instant::now();
    loop {
        let (start, first) = (long(BASES + 8 * pool)?, long(BUFFERS + 24 * pool)?);
        if long(WORDS + 8 * pool)? != 0 && start != 0 && (first != 0 || word(COUNTS + 4 * pool)? == 0) {
            // (One more, for the offset of a pool with no buffer to tell that it is there.)
            pause();
            ctx.Rbx = word(OFFSETS + 4 * pool)?.wrapping_add(start).wrapping_sub(first);
            (ctx.R14, ctx.R15, ctx.Rip) = (0, 0, (base + GOES_ON) as u64);
            return Some(began.elapsed());
        }
        if began.elapsed() >= most {
            return None;
        }
        pause();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_titles_code_leads_to_these_places() {
        let rel = |code: &[u8], at: usize| i32::from_le_bytes(code[at..at + 4].try_into().unwrap()) as isize;
        assert_eq!((LOOK + 7).wrapping_add_signed(rel(&LOOK_CODE, 3)), WORDS);
        assert_eq!(STOP_CODE[STOP - LOCK], 0xCC);
        assert_eq!((LOCK + 8).wrapping_add_signed(rel(&STOP_CODE, 4)), 0x4B40, "the lock taken");
        assert_eq!((LOCK + 17).wrapping_add_signed(rel(&STOP_CODE, 13)), 0x4D9_DAB0, "and given back");
        assert_eq!((LOCK + 19).wrapping_add_signed(STOP_CODE[18] as i8 as isize), 0x3_1F1E, "the compare");
    }

    #[test]
    fn a_thread_waits_for_the_whole_pool_and_goes_on_where_the_lock_is_given_back() {
        let mut image = vec![0u8; WORDS + 8 * POOLS as usize];
        let base = image.as_mut_ptr() as usize;
        image[LOOK..LOOK + LOOK_CODE.len()].copy_from_slice(&LOOK_CODE);
        assert!(!known(base) && !known(0));
        image[LOCK..LOCK + STOP_CODE.len()].copy_from_slice(&STOP_CODE);
        assert!(known(base));
        // SAFETY (each call): inside the image, which nothing else uses meanwhile.
        let put = |at: usize, value: u64| unsafe { ((base + at) as *mut u64).write_unaligned(value) };
        let put32 = |at: usize, value: u32| unsafe { ((base + at) as *mut u32).write_unaligned(value) };

        // SAFETY: plain data.
        let (mut ctx, mut fault): (CONTEXT, EXCEPTION_RECORD) = unsafe { std::mem::zeroed() };
        let stop = base + STOP;
        (ctx.Rip, ctx.R12, ctx.R15, ctx.Rbx) = (stop as u64, 1, 0x100, 5);
        fault.ExceptionCode = EXCEPTION_BREAKPOINT;
        fault.ExceptionAddress = stop as *mut _;
        let none = || panic!("no wait here");
        // Nobody sets it up: the crash report's.
        assert!(wait(base, &fault, &mut ctx, Duration::ZERO, none).is_none());
        assert_eq!((ctx.Rip, ctx.R14, ctx.R15, ctx.Rbx), (stop as u64, 0, 0x100, 5));

        put32(COUNTS + 4, 2);
        let mut pauses = 0;
        let waited = wait(base, &fault, &mut ctx, WAIT_MOST, || {
            pauses += 1;
            // As the boot writes them, another pool's word first.
            match pauses {
                1 => put(WORDS + 16, 1 << 54),
                2 => put(WORDS + 8, 1 << 54),
                3 => put(BASES + 8, 0x7000),
                4 => put32(OFFSETS + 4, 0x30),
                5 => put(BUFFERS + 24, 0x1000),
                _ => {}
            }
        });
        assert!(waited.is_some());
        assert_eq!((pauses, ctx.Rip, ctx.R14, ctx.R15), (6, (stop + 1) as u64, 0, 0));
        assert_eq!(ctx.Rbx, 0x30 + 0x7000 - 0x1000);

        // Used up to the last byte, full, no pool of that number, another exception there.
        ctx.Rip = stop as u64;
        put(WORDS + 8, 0);
        assert!(wait(base, &fault, &mut ctx, WAIT_MOST, none).is_none());
        put(WORDS + 8, 1 << 54);
        ctx.R14 = 7;
        assert!(wait(base, &fault, &mut ctx, WAIT_MOST, none).is_none());
        (ctx.R14, ctx.R12) = (0, POOLS);
        assert!(wait(base, &fault, &mut ctx, WAIT_MOST, none).is_none());
        ctx.R12 = 1;
        fault.ExceptionFlags = 1;
        assert!(wait(base, &fault, &mut ctx, WAIT_MOST, none).is_none());
        fault.ExceptionFlags = 0;
        fault.ExceptionAddress = (stop - 1) as *mut _;
        assert!(wait(base, &fault, &mut ctx, WAIT_MOST, none).is_none());
        // Reported past itself.
        fault.ExceptionAddress = (stop + 1) as *mut _;
        ctx.Rip = stop as u64 + 1;
        assert!(wait(base, &fault, &mut ctx, WAIT_MOST, || {}).is_some());

        assert!(wait_for_frame_pools("another build", base).is_err());
        assert!(wait_for_frame_pools(RETAIL_BUILD, base).is_ok());
        assert_eq!(BASE.swap(0, Relaxed), base);
        image[STOP] = 0x90;
        assert!(wait_for_frame_pools(RETAIL_BUILD, base).is_err());
    }
}
