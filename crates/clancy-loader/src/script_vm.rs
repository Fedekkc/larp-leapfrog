//! Faults in the title's script interpreter (`hooks::script`).
//!
//! A script that reads a field of an object that is null faults there with
//! a small address: the field's offset. The crash report says so, and for
//! the read the videogame mission's reports all stop at it names the
//! functions behind the call whose result was null, to find which of the
//! engine's answers is missing here.
//!
//! `CLANCY_SCRIPT_NULL_READS=1` (off unless set) lets the script go on
//! instead: a read inside the interpreter of an address under 64 KiB into a
//! register (`mov`, `movzx`, `movsx`, `movsxd`) gives 0 and steps over the
//! instruction, as a field of an object that is there and empty would. Only
//! reads, only the interpreter's own code, and each place once in the log.
//! A test to tell whether the mission passes with that field empty, not a
//! fix: the script may fault on the next use of the same object, or wait.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

use iced_x86::{Decoder, DecoderOptions, Mnemonic, OpKind, Register};
use windows_sys::Win32::Foundation::EXCEPTION_ACCESS_VIOLATION;
use windows_sys::Win32::System::Diagnostics::Debug::{CONTEXT, EXCEPTION_POINTERS};

use crate::hooks::script;

/// Addresses under this are no object: a null one plus a field's offset.
const NULL_PAGE_END: usize = 0x1_0000;

fn switched_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var("CLANCY_SCRIPT_NULL_READS")
            .is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true"))
    })
}

/// What a register read from memory becomes when the read is taken as 0: a
/// 32- or 64-bit destination is 0 whole (a 32-bit write clears the upper
/// half); an 8- or 16-bit one keeps the bits above it.
fn zeroed(old: u64, size: usize) -> u64 {
    match size {
        1 => old & !0xff,
        2 => old & !0xffff,
        _ => 0,
    }
}

/// The register a read of `code` (the instruction's bytes) at `ip` fills
/// (`0` is `rax` ... `15` is `r15`, the encoding's order), its size in bytes
/// and the instruction's length; `None` for any other instruction, or a
/// destination `ah`, `ch`, `dh` or `bh`.
fn register_read(code: &[u8], ip: u64) -> Option<(u8, usize, usize)> {
    let mut decoder = Decoder::with_ip(64, code, ip, DecoderOptions::NONE);
    let insn = decoder.decode();
    if insn.is_invalid()
        || !matches!(insn.mnemonic(), Mnemonic::Mov | Mnemonic::Movzx | Mnemonic::Movsx | Mnemonic::Movsxd)
        || insn.op_count() != 2
        || insn.op0_kind() != OpKind::Register
        || insn.op1_kind() != OpKind::Memory
    {
        return None;
    }
    let dest = insn.op0_register();
    if !dest.is_gpr() || matches!(dest, Register::AH | Register::CH | Register::DH | Register::BH) {
        return None;
    }
    let n = (dest.full_register() as u32).checked_sub(Register::RAX as u32)?;
    (n < 16).then_some((n as u8, dest.size(), insn.len()))
}

/// The first places taken, each said once in the log.
static PLACES: [AtomicUsize; 16] = [const { AtomicUsize::new(0) }; 16];
static TAKEN: AtomicU64 = AtomicU64::new(0);

/// Whether `rva` is taken for the first time (or the list is full).
fn first_time(rva: usize) -> bool {
    for slot in &PLACES {
        match slot.compare_exchange(0, rva, Relaxed, Relaxed) {
            Ok(_) => return true,
            Err(seen) if seen == rva => return false,
            Err(_) => {}
        }
    }
    false
}

/// For the vectored handler: a read of a null object's field inside the
/// script interpreter, with `CLANCY_SCRIPT_NULL_READS=1`, gives 0 and the
/// thread goes on after the instruction (`true`: continue execution).
///
/// # Safety
/// `info` comes from the system, for an exception being dispatched on this
/// thread, with its record and context non-null.
pub(crate) unsafe fn null_read(info: *mut EXCEPTION_POINTERS) -> bool {
    // SAFETY: the caller checked both pointers.
    let (record, context) = unsafe { (&*(*info).ExceptionRecord, &mut *(*info).ContextRecord) };
    if record.ExceptionCode != EXCEPTION_ACCESS_VIOLATION
        || record.NumberParameters < 2
        || record.ExceptionInformation[0] != 0
        || record.ExceptionInformation[1] >= NULL_PAGE_END
        || !switched_on()
    {
        return false;
    }
    let rip = context.Rip as usize;
    let Some((image, rva)) = crate::crash::module_and_offset(rip) else {
        return false;
    };
    if !crate::hooks::is_1_0_2_1(&image) || !script::INTERPRETER.contains(&rva) {
        return false;
    }
    // SAFETY: the interpreter's code, which the CPU just fetched; its
    // function ends far from the end of the image's code.
    let code = unsafe { std::slice::from_raw_parts(rip as *const u8, 15) };
    let Some((n, size, len)) = register_read(code, rip as u64) else {
        return false;
    };
    let register = crate::crash::gpr(context, n);
    *register = zeroed(*register, size);
    context.Rip += len as u64;
    let taken = TAKEN.fetch_add(1, Relaxed) + 1;
    if first_time(rva) {
        tracing::warn!(
            at = format_args!("title+{rva:#x}"),
            address = format_args!("{:#x}", record.ExceptionInformation[1]),
            taken,
            "script: a read of a null object's field gave 0 (CLANCY_SCRIPT_NULL_READS); said once a place"
        );
    }
    true
}

/// The `n` 8-byte words at `address` as hex, or `None` where they are not
/// all readable.
fn words(address: usize, n: usize) -> Option<String> {
    if address < NULL_PAGE_END || !crate::crash::readable(address, n * 8) {
        return None;
    }
    let words: Vec<String> = (0..n)
        // SAFETY: readable, checked above.
        .map(|i| format!("{:x}", unsafe { ((address + i * 8) as *const u64).read_volatile() }))
        .collect();
    Some(words.join(" "))
}

fn word(address: usize) -> Option<usize> {
    // SAFETY: read only when readable.
    (address >= NULL_PAGE_END && crate::crash::readable(address, 8))
        .then(|| unsafe { (address as *const usize).read_volatile() })
}

/// The crash report's lines for a fault at `rva` of `image` (loaded at
/// `base`): for one in the script interpreter, what it means and the
/// interpreter's frame; for the videogame mission's, the call behind it.
pub(crate) fn report_lines(image: &str, base: usize, rva: usize, context: &CONTEXT) -> Vec<String> {
    let mut lines = Vec::new();
    if !crate::hooks::is_1_0_2_1(image) || !script::INTERPRETER.contains(&rva) {
        return lines;
    }
    lines.push(
        "  script: the fault is in the title's script interpreter; a small address is a field of a null object \
         the script read (CLANCY_SCRIPT_NULL_READS=1 reads it as 0, a test)"
            .to_owned(),
    );
    let thread = context.Rbp as usize;
    if let Some(frame) = word(thread + 0x48) {
        let program = word(frame + 8).unwrap_or(0);
        lines.push(format!(
            "  script frame {frame:#x}: {}; program {program:#x}: {}",
            words(frame, 6).unwrap_or_default(),
            words(program, 8).unwrap_or_default()
        ));
    }
    if rva != script::NULL_FIELD_LOAD {
        return lines;
    }
    let class = script::NULL_CALL_CLASS;
    let table = base + script::FUNCTIONS + class * 16;
    let methods = word(base + script::CLASSES + class * script::CLASS_SIZE + 0x28);
    let mut said = format!("  script: the null came from class {class}'s call (functions {:#x}:", table);
    let count = word(table).map_or(0, |w| w >> 32);
    let array = word(table + 8);
    for m in script::NULL_CALL_METHODS {
        let function = array.filter(|_| m < count).and_then(|a| word(a + m * 8));
        let described = methods.and_then(|a| words(a + m * 32, 4)).unwrap_or_default();
        said.push_str(&format!(
            " method {m} -> {} [{described}];",
            function.map_or_else(|| "?".to_owned(), crate::crash::locate)
        ));
    }
    said.push_str(&format!(" {count} in all)"));
    lines.push(said);
    // The script's stack (`rcx` at this opcode) still holds, above its top,
    // what the call took: the object made for it at +8 (and +16) and the
    // argument it was made from at +24. The running object is the frame's
    // first argument.
    let stack = context.Rcx as usize;
    let made = word(stack + 8).unwrap_or(0);
    let from = word(stack + 24).unwrap_or(0);
    let this = word(thread + 0x48)
        .and_then(|frame| word(frame + 0x10))
        .and_then(word)
        .unwrap_or(0);
    let path = |object: usize| {
        let parts = word(object + 0x10).and_then(|p| words(p, 8)).unwrap_or_default();
        format!("{object:#x}: {} [{parts}]", words(object, 6).unwrap_or_default())
    };
    lines.push(format!(
        "  script: made {}; from {}; running object {}",
        path(made),
        path(from),
        path(this)
    ));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_videogame_missions_read_is_a_register_read() {
        // title+0x3de5030: mov edx, [rdx]
        assert_eq!(register_read(&[0x8b, 0x12, 0xe9, 0xab, 0x2d, 0, 0], 0x1000), Some((2, 4, 2)));
        // mov rcx, [rcx+rdx+8]
        assert_eq!(register_read(&[0x48, 0x8b, 0x4c, 0x11, 0x08], 0), Some((1, 8, 5)));
        // movsx ecx, word [rcx+rdx+0x18]
        assert_eq!(register_read(&[0x0f, 0xbf, 0x4c, 0x11, 0x18], 0), Some((1, 4, 5)));
        // movzx r8d, byte [rsp+0x30]
        assert_eq!(register_read(&[0x44, 0x0f, 0xb6, 0x44, 0x24, 0x30], 0), Some((8, 4, 6)));
    }

    #[test]
    fn writes_and_other_instructions_are_left_alone() {
        // mov [rcx-8], edx
        assert_eq!(register_read(&[0x89, 0x51, 0xf8], 0), None);
        // shl qword [rdx-0x10], cl
        assert_eq!(register_read(&[0x48, 0xd3, 0x62, 0xf0], 0), None);
        // cmp edx, [rcx-8]
        assert_eq!(register_read(&[0x3b, 0x51, 0xf8], 0), None);
        // mov ah, [rcx]
        assert_eq!(register_read(&[0x8a, 0x21], 0), None);
        // vmovsd xmm0, [rcx-0x10]
        assert_eq!(register_read(&[0xc5, 0xfb, 0x10, 0x41, 0xf0], 0), None);
    }

    #[test]
    fn a_narrow_register_keeps_the_bits_above_it() {
        assert_eq!(zeroed(0x1122_3344_5566_7788, 8), 0);
        assert_eq!(zeroed(0x1122_3344_5566_7788, 4), 0);
        assert_eq!(zeroed(0x1122_3344_5566_7788, 2), 0x1122_3344_5566_0000);
        assert_eq!(zeroed(0x1122_3344_5566_7788, 1), 0x1122_3344_5566_7700);
    }

    #[test]
    fn a_place_is_said_once() {
        assert!(first_time(0x3de5030));
        assert!(!first_time(0x3de5030));
        assert!(first_time(0x3de5770));
    }
}
