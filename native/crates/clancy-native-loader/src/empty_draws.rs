//! A draw of the title's whose pass has no pipeline (build b99f876b), left out instead of ending the game. On by default,
//! `CLANCY_NATIVE_EMPTY_DRAWS=0` leaves the crash.
//!
//! The title draws a mesh pass by pass (`+0x4e7e620`): it takes the pass's pipeline from its effect's list and compares it with the bound one, to
//! see what has to be set again. Whether there is one at all it looks at for the bound one alone. An empty place in the list ended the game there
//! (`+0x4e7e9a4`, read of 0x30), or, with none bound either, where the draw begins (`+0x33d53`, read of 0x79). Why the place was empty is not known.
//! The first goes on with the next pass, as after any other; the second gives the answer the title has there for a pipeline that is not compiled yet:
//! nothing was drawn.
use crate::script_null::read;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use windows_sys::Win32::Foundation::EXCEPTION_ACCESS_VIOLATION;
use windows_sys::Win32::System::Diagnostics::Debug::{CONTEXT, EXCEPTION_RECORD};

/// `mov r11, [r8 + 0x30] ; test r11, r11`: the next pass's pipeline read.
const COMPARED: (usize, [u8; 7]) = (0x4e7_e9a4, [0x4d, 0x8b, 0x58, 0x30, 0x4d, 0x85, 0xdb]);
/// `mov [rsp + 0x20], rdi`: a register put away on the way to that.
const PUT_AWAY: (usize, [u8; 5]) = (0x4e7_e987, [0x48, 0x89, 0x7c, 0x24, 0x20]);
/// `inc r13 ; mov qword [rdx + 0x12748], 0 ; cmp r15d, r13d`: on to the next pass. (`al` says there that the thread's own data is ready.)
const NEXT: (usize, [u8; 17]) = (0x4e7_e8c7, [0x49, 0xff, 0xc5, 0x48, 0xc7, 0x82, 0x48, 0x27, 1, 0, 0, 0, 0, 0, 0x45, 0x39, 0xef]);
/// `mov al, [rsi + 0x79] ; cmp [rbx + 0x1237d], al`: the bound pipeline read as a draw begins.
const BOUND: (usize, [u8; 9]) = (0x3_3d53, [0x8a, 0x46, 0x79, 0x38, 0x83, 0x7d, 0x23, 1, 0]);
/// `add rsp, 0x48 ; pop rbx ; ...`: the end of that function, its answer in `eax`.
const END: (usize, [u8; 8]) = (0x3_444c, [0x48, 0x83, 0xc4, 0x48, 0x5b, 0x5d, 0x5f, 0x5e]);

/// Where the title is mapped; nought: such a draw is left to crash.
static TITLE: AtomicUsize = AtomicUsize::new(0);
static LEFT_OUT: AtomicU64 = AtomicU64::new(0);

/// Has such draws left out in the title mapped at `base`, the build these places are of; whether it does.
pub fn leave_out_empty_draws(base: usize) -> bool {
    let wanted = std::env::var_os("CLANCY_NATIVE_EMPTY_DRAWS").is_none_or(|v| v != "0");
    let on = wanted && base != 0 && is_the_build(base);
    TITLE.store(if on { base } else { 0 }, Relaxed);
    on
}

fn is_the_build(base: usize) -> bool {
    fn there<const N: usize>(base: usize, (at, bytes): (usize, [u8; N])) -> bool {
        read(base + at) == Some(bytes)
    }
    there(base, COMPARED) && there(base, PUT_AWAY) && there(base, NEXT) && there(base, BOUND) && there(base, END)
}

/// Leaves such a draw out and lets the thread go on: whether it did.
pub(crate) fn recover(record: &EXCEPTION_RECORD, ctx: &mut CONTEXT) -> bool {
    let base = TITLE.load(Relaxed);
    if base == 0 || record.ExceptionCode != EXCEPTION_ACCESS_VIOLATION || record.NumberParameters != 2 || !recover_at(base, &record.ExceptionInformation[..2], ctx) {
        return false;
    }
    let n = LEFT_OUT.fetch_add(1, Relaxed) + 1;
    if n.is_power_of_two() {
        tracing::warn!("a draw of the title's without a pipeline is left out ({n} so far; CLANCY_NATIVE_EMPTY_DRAWS=0 leaves the crash)");
    }
    true
}

fn recover_at(base: usize, access: &[usize], ctx: &mut CONTEXT) -> bool {
    match (ctx.Rip as usize).wrapping_sub(base) {
        at if at == COMPARED.0 && access == [0, 0x30] && ctx.R8 == 0 => {
            let Some(rdi) = read(ctx.Rsp as usize + 0x20) else { return false };
            ctx.Rdi = u64::from_le_bytes(rdi);
            ctx.Rax = 1;
            ctx.Rip = (base + NEXT.0) as u64;
            true
        }
        at if at == BOUND.0 && access == [0, 0x79] && ctx.Rsi == 0 => {
            ctx.Rax = 0;
            ctx.Rip = (base + END.0) as u64;
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draw_without_a_pipeline_is_left_out_and_nothing_else() {
        let stack = [0u64, 0, 0, 0, 0x1234, 0];
        // SAFETY: plain numbers.
        let new = || unsafe { std::mem::zeroed::<CONTEXT>() };
        let base = 0x1_0000;
        let mut ctx = CONTEXT { Rip: (base + COMPARED.0) as u64, Rsp: stack.as_ptr() as u64, Rax: 9, Rdi: 7, R13: 2, ..new() };
        assert!(!recover_at(base, &[1, 0x30], &mut ctx) && !recover_at(base, &[0, 0x38], &mut ctx));
        ctx.R8 = 8;
        assert!(!recover_at(base, &[0, 0x30], &mut ctx));
        ctx.R8 = 0;
        assert!(recover_at(base, &[0, 0x30], &mut ctx));
        assert_eq!((ctx.Rip as usize, ctx.Rdi, ctx.Rax, ctx.R13), (base + NEXT.0, 0x1234, 1, 2));
        let mut ctx = CONTEXT { Rip: (base + BOUND.0) as u64, Rax: 5, Rsi: 1, ..new() };
        assert!(!recover_at(base, &[0, 0x79], &mut ctx));
        ctx.Rsi = 0;
        assert!(recover_at(base, &[0, 0x79], &mut ctx));
        assert_eq!((ctx.Rip as usize, ctx.Rax), (base + END.0, 0));
        ctx.Rip = 0x5555;
        assert!(!recover_at(base, &[0, 0x79], &mut ctx));
    }

    /// The places are the title's: with its program at hand (`CLANCY_TEST_TITLE`).
    #[test]
    #[ignore = "needs the prepared program of the game"]
    fn the_places_are_in_the_title() {
        let file = std::fs::read(std::env::var_os("CLANCY_TEST_TITLE").expect("CLANCY_TEST_TITLE names the program")).unwrap();
        let word = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap()) as usize;
        let pe = word(0x3c);
        let (count, options) = (usize::from(file[pe + 6]), usize::from(u16::from_le_bytes([file[pe + 20], file[pe + 21]])));
        let mut image = vec![0u8; 0x500_0000];
        for s in (0..count).map(|n| pe + 24 + options + 40 * n) {
            let (at, size, from) = (word(s + 12), word(s + 16), word(s + 20));
            if at < image.len() {
                let size = size.min(image.len() - at);
                image[at..at + size].copy_from_slice(&file[from..from + size]);
            }
        }
        assert!(is_the_build(image.as_ptr() as usize));
        image[BOUND.0] ^= 1;
        assert!(!is_the_build(image.as_ptr() as usize));
    }
}
