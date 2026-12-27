//! A thread that asks a frame pool for room before the pools are set up waits for them (build 1.0.2.1).
//!
//! The pools each frame's memory is taken from keep what they have left in a word each (title+0x77AE340, six of
//! them). The boot writes the words on one thread while others begin: one that asks first reads 0, which is no pool
//! at all, and the title ends itself at an `int3` (title+0x31F50). The word is written moments later, so the thread
//! waits here, 1 ms at a time for at most 10 s, and goes on behind the title's read with the word as it is then. A
//! pool that is set up and full (its word is not 0) is left to the title. The code is compared before the wait is
//! turned on and before each wait.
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
/// Behind that test.
const GOES_ON: usize = 0x3_1EF4;
const STOP: usize = 0x3_1F50;
const STOP_CODE: [u8; 5] = [0xCC, 0x48, 0x89, 0xE9, 0xE8];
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
    base != 0 && base.checked_add(LOOK).and_then(read) == Some(LOOK_CODE) && base.checked_add(STOP).and_then(read) == Some(STOP_CODE)
}

/// For the vectored handler: the stop on a pool not set up yet waits for it and goes on behind the title's read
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
    let at = base + WORDS + ctx.R12 as usize * 8;
    let began = Instant::now();
    loop {
        let word = u64::from_le_bytes(read(at)?);
        if word != 0 {
            (ctx.R14, ctx.Rip) = (word, (base + GOES_ON) as u64);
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
        let word = i32::from_le_bytes(LOOK_CODE[3..7].try_into().unwrap()) as isize;
        assert_eq!((LOOK + 7).wrapping_add_signed(word), WORDS);
        // The test of the flag and its jump take 9 bytes.
        assert_eq!(LOOK + LOOK_CODE.len() + 9, GOES_ON);
    }

    #[test]
    fn a_thread_waits_for_the_pools_to_be_set_up_and_goes_on_with_its_word() {
        let mut image = vec![0u8; WORDS + 8 * POOLS as usize];
        let base = image.as_mut_ptr() as usize;
        image[LOOK..LOOK + LOOK_CODE.len()].copy_from_slice(&LOOK_CODE);
        assert!(!known(base) && !known(0));
        image[STOP..STOP + STOP_CODE.len()].copy_from_slice(&STOP_CODE);
        assert!(known(base));

        // SAFETY: plain data.
        let (mut ctx, mut fault): (CONTEXT, EXCEPTION_RECORD) = unsafe { std::mem::zeroed() };
        let stop = base + STOP;
        ctx.Rip = stop as u64;
        ctx.R12 = 1;
        fault.ExceptionCode = EXCEPTION_BREAKPOINT;
        fault.ExceptionAddress = stop as *mut _;
        let none = || panic!("no wait here");
        // Nobody sets it up: the crash report's.
        assert!(wait(base, &fault, &mut ctx, Duration::ZERO, none).is_none());
        assert_eq!((ctx.Rip, ctx.R14), (stop as u64, 0));

        const WORD: u64 = 0x0040_0000_0000_0000;
        let mut pauses = 0;
        let waited = wait(base, &fault, &mut ctx, WAIT_MOST, || {
            pauses += 1;
            // Another pool's word first.
            let pool = if pauses == 3 { 1 } else { 2 };
            // SAFETY: inside the image, which nothing else uses meanwhile.
            unsafe { ((base + WORDS + pool * 8) as *mut u64).write_unaligned(WORD) };
        });
        assert!(waited.is_some());
        assert_eq!((pauses, ctx.Rip, ctx.R14), (3, (base + GOES_ON) as u64, WORD));

        // A pool that was there and is full, a number there is no pool of, another exception there.
        ctx.Rip = stop as u64;
        assert!(wait(base, &fault, &mut ctx, WAIT_MOST, none).is_none());
        (ctx.R14, ctx.R12) = (0, POOLS);
        assert!(wait(base, &fault, &mut ctx, WAIT_MOST, none).is_none());
        ctx.R12 = 1;
        fault.ExceptionFlags = 1;
        assert!(wait(base, &fault, &mut ctx, WAIT_MOST, none).is_none());
        fault.ExceptionFlags = 0;
        fault.ExceptionAddress = (stop - 1) as *mut _;
        assert!(wait(base, &fault, &mut ctx, WAIT_MOST, none).is_none());
        fault.ExceptionAddress = (stop + 1) as *mut _;
        ctx.Rip = stop as u64 + 1;

        assert!(wait(base, &fault, &mut ctx, WAIT_MOST, none).is_some());

        assert!(wait_for_frame_pools("another build", base).is_err());
        assert!(wait_for_frame_pools(RETAIL_BUILD, base).is_ok());
        assert_eq!(BASE.swap(0, Relaxed), base);
        image[STOP] = 0x90;
        assert!(wait_for_frame_pools(RETAIL_BUILD, base).is_err());
    }
}
