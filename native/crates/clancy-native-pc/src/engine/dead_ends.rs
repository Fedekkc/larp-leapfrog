//! Three places where the title dies or never comes back, build 1.0.2.1 only. Each has its switch, on
//! unless `0` or `off`.
//!
//! * `CLANCY_BROKEN_HALVES`: what was fixed to an object that breaks in two goes over to its other half.
//!   The title asks the first half's skeleton for the name of the bone it was fixed to, by the bone's
//!   number, and the other half for the bone of that name. The skeleton is put together anew as the
//!   object breaks, often of fewer pieces; the question does not compare the number with the count, so
//!   one from before walks on into a piece that is gone (`0xc0000005` at title+0x4da10d5). It is
//!   compared here. A number with no bone gets a bone of name 0, and a half with no skeleton knows no
//!   bone: the title goes on to the next thing.
//! * `CLANCY_LIST_SEARCH`: what a frame draws is in a table searched by number, groups of 16 places one
//!   after the other. A group with a place never used is the end, had the number been put in; one search
//!   (for one thing, of a function that returns nothing) does not look for that and goes round for ever
//!   where the number is not there (title+0x50eb750),
//!   the frame waits for it, and the title ends itself 30 s later. It leaves by its own way out here.
//! * `CLANCY_END_STOP`: as a session ends, a pool of the scripts' objects with some left in it is a stop
//!   for a debugger (`int3` at title+0x3dde8ad), after which the title takes the pool down all the same.
//!   Without a debugger that is a crash on the way out. The stop is a no-op here.
//!
//! (Three more are in [`super::shared_shader`], [`super::uploads`] and [`super::requests`].)

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// BLAKE3 of build 1.0.2.1's image, the only build the offsets below describe.
const RETAIL_BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const HALVES: &str = "CLANCY_BROKEN_HALVES";
const SEARCH: &str = "CLANCY_LIST_SEARCH";
const STOP: &str = "CLANCY_END_STOP";

/// Code of the title's at an offset, compared before anything is written.
type Code = (usize, &'static [u8]);

/// `(skeleton, number, out) -> the bone's record`, whole, and its one call by a thing that goes over.
const BONE: Code = (
    0x4DA_1090,
    &[
        0x41, 0xC7, 0x00, 0x00, 0x00, 0x00, 0x00, 0x45, 0x31, 0xC9, 0x4C, 0x8B, 0x59, 0x18, 0x41, 0x0F, 0xB7, 0x43, 0x6C, 0x39,
        0xD0, 0x7F, 0x1B, 0x41, 0xBA, 0x04, 0x00, 0x00, 0x00, 0x4E, 0x8B, 0x1C, 0xD1, 0x41, 0x01, 0xC1, 0x29, 0xC2, 0x49, 0xFF,
        0xC2, 0x41, 0x0F, 0xB7, 0x43, 0x6C, 0x39, 0xC2, 0x7D, 0xEB, 0x49, 0x8B, 0x4B, 0x28, 0x48, 0x63, 0xC2, 0x48, 0x8D, 0x14,
        0x80, 0x48, 0xC1, 0xE2, 0x04, 0x48, 0x8D, 0x04, 0x11, 0x0F, 0xB7, 0x4C, 0x11, 0x4E, 0x44, 0x01, 0xC9, 0x41, 0x89, 0x08,
        0xC3,
    ],
);
const BONE_CALL: (usize, [u8; 5]) = (0x131_A8FA, [0xE8, 0x91, 0x67, 0xA8, 0x03]);
/// `(skeleton, out, name) -> found`, whole, and the call that follows the one above.
const NAMED: Code = (
    0x6_E840,
    &[
        0x56, 0x48, 0x83, 0xEC, 0x30, 0x44, 0x89, 0xC0, 0x48, 0x89, 0xD6, 0x4C, 0x8D, 0x44, 0x24, 0x2C, 0x89, 0xC2, 0xE8, 0x89,
        0x5E, 0x00, 0x00, 0x84, 0xC0, 0x74, 0x0B, 0x8B, 0x44, 0x24, 0x2C, 0x89, 0x46, 0x04, 0xB0, 0x01, 0xEB, 0x06, 0x31, 0xC0,
        0xC6, 0x46, 0x04, 0x00, 0x88, 0x06, 0x48, 0x83, 0xC4, 0x30, 0x5E, 0xC3,
    ],
);
const NAMED_CALL: (usize, [u8; 5]) = (0x131_A940, [0xE8, 0xFB, 0x3E, 0xD5, 0xFE]);

/// The search's look at a group (its number in `eax`, the groups at `rdx`), up to the test of its places.
const LOOK: Code = (
    0x50E_B80F,
    &[
        0x44, 0x21, 0xD0, 0x48, 0x8D, 0x1C, 0xC0, 0x48, 0xC1, 0xE3, 0x04, 0xC5, 0xF9, 0x74, 0x0C, 0x1A, 0xC5, 0x79, 0xD7, 0xD9,
        0x45, 0x85, 0xDB, 0x0F, 0x84, 0xA5, 0x01, 0x00, 0x00, 0x48, 0x01, 0xD3, 0x45, 0x0F, 0xB7, 0xF3,
    ],
);
/// Its way out: the frame taken down, the registers given back, `ret`.
const LEAVE: Code =
    (0x50E_B910, &[0x48, 0x83, 0xC4, 0x28, 0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5C, 0x41, 0x5D, 0x41, 0x5E, 0x41, 0x5F, 0xC3]);
/// `inc eax`, and the jump back to the look.
const NEXT: Code = (0x50E_B9D1, &[0xFF, 0xC0, 0xE9, 0x37, 0xFE, 0xFF, 0xFF]);
const NEXT_JUMP: usize = NEXT.0 + 2;

/// The pool's marks cleared, the stop, and the pool taken down.
const END: Code = (
    0x3DD_E89C,
    &[
        0x83, 0x7E, 0x2C, 0x00, 0x74, 0x0B, 0x49, 0xC1, 0xE0, 0x02, 0x31, 0xD2, 0xE8, 0xD3, 0x1C, 0x16, 0x02, 0xCC, 0x8B, 0x3E,
        0x85, 0xFF, 0x74, 0x46,
    ],
);
const END_STOP: usize = 0x3DD_E8AD;

type Bone = unsafe extern "system" fn(*const u8, i32, *mut u32) -> *const u8;
type Named = unsafe extern "system" fn(*const u8, *mut u8, u32) -> u8;

static BONE_AT: AtomicUsize = AtomicUsize::new(0);
static NAMED_AT: AtomicUsize = AtomicUsize::new(0);
static LOOK_AT: AtomicUsize = AtomicUsize::new(0);
static LEAVE_AT: AtomicUsize = AtomicUsize::new(0);
static MISSING: AtomicU64 = AtomicU64::new(0);
static ENDED: AtomicU64 = AtomicU64::new(0);

/// In a skeleton: how many pieces, their addresses, how many bones; in a piece: its bones' records, how
/// many.
const PIECES_AT: usize = 0x14;
const PIECE_AT: usize = 0x18;
const BONES_AT: usize = 0x1D4;
const PIECE_RECORDS_AT: usize = 0x28;
const PIECE_BONES_AT: usize = 0x6C;
const MOST_PIECES: u32 = 48;

/// A bone's record, 80 bytes, its name (at 1Ch) 0: no bone's.
#[repr(C, align(16))]
struct Record([u8; 80]);
static NO_BONE: Record = Record([0; 80]);

/// Whether the skeleton has a bone of this number.
///
/// # Safety
/// `skeleton` is null or one of the title's, its pieces there up to its count.
unsafe fn has(skeleton: *const u8, number: i32) -> bool {
    if skeleton.is_null() {
        return false;
    }
    // SAFETY: by the contract.
    unsafe {
        let pieces = skeleton.add(PIECES_AT).cast::<u32>().read();
        let bones = skeleton.add(BONES_AT).cast::<i32>().read();
        if !(1..=MOST_PIECES).contains(&pieces) || !(0..bones).contains(&number) {
            return false;
        }
        let mut left = number as u32;
        for i in 0..pieces as usize {
            let piece = skeleton.add(PIECE_AT + 8 * i).cast::<*const u8>().read();
            if piece.is_null() {
                return false;
            }
            let here = u32::from(piece.add(PIECE_BONES_AT).cast::<u16>().read());
            if left < here {
                return !piece.add(PIECE_RECORDS_AT).cast::<*const u8>().read().is_null();
            }
            left -= here;
        }
    }
    false
}

fn missing() {
    let n = MISSING.fetch_add(1, Ordering::Relaxed) + 1;
    if n.is_power_of_two() {
        tracing::warn!("dead ends: a thing was fixed to a bone that is gone since its object broke; {n} so far ({HALVES})");
    }
}

/// In place of the question to the first half.
///
/// # Safety
/// Called by the title alone, with the arguments of the function it stands for.
unsafe extern "system" fn bone(skeleton: *const u8, number: i32, out: *mut u32) -> *const u8 {
    // SAFETY: by the contract; the title's function, set before this was put in place.
    unsafe {
        if has(skeleton, number) {
            return std::mem::transmute::<usize, Bone>(BONE_AT.load(Ordering::Relaxed))(skeleton, number, out);
        }
        missing();
        out.write(0);
    }
    NO_BONE.0.as_ptr()
}

/// In place of the question to the other half.
///
/// # Safety
/// As [`bone`].
unsafe extern "system" fn named(skeleton: *const u8, out: *mut u8, name: u32) -> u8 {
    // SAFETY: as in [`bone`]; not found is said as the title's function says it.
    unsafe {
        if !skeleton.is_null() {
            return std::mem::transmute::<usize, Named>(NAMED_AT.load(Ordering::Relaxed))(skeleton, out, name);
        }
        missing();
        out.write(0);
        out.add(4).write(0);
    }
    0
}

extern "system" fn ended() {
    let n = ENDED.fetch_add(1, Ordering::Relaxed) + 1;
    if n.is_power_of_two() {
        tracing::warn!("dead ends: the game searched for something it no longer draws, without end; {n} searches ended ({SEARCH})");
    }
}

/// In place of the jump back to the look: `eax` is the next group's number (the one looked at is the one
/// before), the groups are at `rdx`, 144 bytes each, the first 16 the marks of its places; 80h is a place
/// never used. The look makes `rbx`, `r11`, `xmm1` and the flags anew. The way out uses none of the
/// registers a call may change, and the search calls from this frame itself, so it is aligned and has
/// room for the callee.
#[unsafe(naked)]
unsafe extern "system" fn next_group() {
    core::arch::naked_asm!(
        "lea ebx, [rax - 1]",
        "lea rbx, [rbx + rbx*8]",
        "shl rbx, 4",
        "vmovdqu xmm1, xmmword ptr [rdx + rbx]",
        "vpsignb xmm1, xmm1, xmm1", // The absolute value: 80h alone keeps its top bit.
        "vpmovmskb r11d, xmm1",
        "test r11d, r11d",
        "jnz 2f",
        "jmp qword ptr [rip + {look}]",
        "2:",
        "call {ended}",
        "jmp qword ptr [rip + {leave}]",
        look = sym LOOK_AT,
        leave = sym LEAVE_AT,
        ended = sym ended,
    )
}

/// Whether the switch is on and the title's code at `base` is that of `codes`; says why not.
///
/// # Safety
/// The retail image is mapped at `base`.
unsafe fn may(switch: &'static str, base: usize, codes: &[Code]) -> bool {
    if !super::stays_on(switch) {
        tracing::info!("dead ends: left as the game has it ({switch})");
        return false;
    }
    // SAFETY: by the contract.
    let same = codes.iter().all(|&(at, code)| unsafe { std::slice::from_raw_parts((base + at) as *const u8, code.len()) } == code);
    if !same {
        tracing::warn!("dead ends: the game's code is not the one read; left as it is ({switch})");
    }
    same
}

/// Puts the three in place in the image at `base`, if it is the build above. Called before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    static ONCE: OnceLock<()> = OnceLock::new();
    if ONCE.set(()).is_err() {
        return;
    }
    if blake3_hex != RETAIL_BUILD {
        tracing::info!("dead ends: none for this build ({HALVES}, {SEARCH}, {STOP})");
        return;
    }
    let said = |switch: &str, done: Result<(), clancy_native_loader::DetourError>| match done {
        Ok(()) => tracing::info!("dead ends: closed ({switch})"),
        Err(e) => tracing::warn!("dead ends: left as it is ({switch}): {e}"),
    };
    // SAFETY (all three): the retail image (its hash) mapped at `base`, the code around each place compared
    // first and that at the place itself again by the loader, and no title code runs yet. The two hooks have
    // the signatures of the functions they stand for and either is good without the other; `next_group` goes
    // on where the jump went or by the function's own way out; a no-op stands for a one-byte stop.
    unsafe {
        if may(HALVES, base, &[BONE, NAMED]) {
            BONE_AT.store(base + BONE.0, Ordering::Relaxed);
            NAMED_AT.store(base + NAMED.0, Ordering::Relaxed);
            let first = clancy_native_loader::call_site(base + BONE_CALL.0, &BONE_CALL.1, bone as *const () as usize);
            said(HALVES, first.and_then(|()| clancy_native_loader::call_site(base + NAMED_CALL.0, &NAMED_CALL.1, named as *const () as usize)));
        }
        if may(SEARCH, base, &[LOOK, LEAVE, NEXT]) {
            LOOK_AT.store(base + LOOK.0, Ordering::Relaxed);
            LEAVE_AT.store(base + LEAVE.0, Ordering::Relaxed);
            let jump = NEXT.1.last_chunk::<5>().expect("a jump of five bytes");
            said(SEARCH, clancy_native_loader::jmp_site(base + NEXT_JUMP, jump, next_group as *const () as usize));
        }
        if may(STOP, base, &[END]) {
            said(STOP, clancy_native_loader::patch(base + END_STOP, &[0xCC], &[0x90]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_code_goes_where_the_table_says() {
        let to = |at: usize, code: &[u8]| (at + 5).wrapping_add_signed(i32::from_le_bytes(code[1..5].try_into().unwrap()) as isize);
        assert_eq!(to(BONE_CALL.0, &BONE_CALL.1), BONE.0);
        assert_eq!(to(NAMED_CALL.0, &NAMED_CALL.1), NAMED.0);
        assert_eq!(to(NEXT_JUMP, &NEXT.1[2..]), LOOK.0);
        assert_eq!(END.1[END_STOP - END.0], 0xCC);
        assert_eq!((BONE.1.last(), NAMED.1.last(), LEAVE.1.last()), (Some(&0xC3), Some(&0xC3), Some(&0xC3)));
    }

    #[test]
    fn a_bone_is_there_only_within_the_counts() {
        let piece = |bones: u16, records: usize| {
            let mut p = [0u64; 16];
            p[PIECE_RECORDS_AT / 8] = records as u64;
            // SAFETY: within the array.
            unsafe { p.as_mut_ptr().cast::<u8>().add(PIECE_BONES_AT).cast::<u16>().write(bones) };
            p
        };
        let (a, b, unread) = (piece(3, 1), piece(2, 1), piece(4, 0));
        let skeleton = |pieces: u32, bones: i32| {
            let mut s = [0u64; 64];
            for (i, p) in [&a, &b, &unread].into_iter().enumerate() {
                s[PIECE_AT / 8 + i] = p.as_ptr() as u64;
            }
            // SAFETY: within the array.
            unsafe {
                s.as_mut_ptr().cast::<u8>().add(PIECES_AT).cast::<u32>().write(pieces);
                s.as_mut_ptr().cast::<u8>().add(BONES_AT).cast::<i32>().write(bones);
            }
            s
        };
        // SAFETY: skeletons made here.
        let has = |s: &[u64; 64], n: i32| unsafe { super::has(s.as_ptr().cast(), n) };
        let two = skeleton(2, 5);
        assert_eq!([-1, 0, 2, 3, 4, 5, 900].map(|n| has(&two, n)), [false, true, true, true, true, false, false]);
        assert!(!has(&skeleton(1, 5), 3), "the piece it was in is given back");
        assert!(!has(&skeleton(0, 5), 0) && !has(&skeleton(49, 5), 0));
        assert!(!has(&skeleton(3, 9), 5), "a piece with no records");
        // SAFETY: null is allowed; `out` is there.
        unsafe {
            assert!(!super::has(std::ptr::null(), 0));
            let mut out = 7u32;
            assert_eq!(bone(std::ptr::null(), 0, &mut out).add(0x1C).cast::<u32>().read(), 0);
            assert_eq!(out, 0);
            let mut found = [9u8; 8];
            assert_eq!((named(std::ptr::null(), found.as_mut_ptr(), 1), found[0], found[4]), (0, 0, 0));
        }
    }

    /// A group of the title's: 16 marks, then 16 numbers with what goes with each.
    #[repr(C, align(16))]
    #[derive(Clone, Copy)]
    struct Group([u8; 16], [u64; 16]);

    /// Goes to [`next_group`] as the search does, by a jump from an aligned frame with room for a callee.
    /// What comes back by the look is `eax`; by the way out, 8000_0000h.
    #[cfg(windows)]
    fn from_the_jump(next: u32, groups: &[Group]) -> u32 {
        let group: u32;
        // SAFETY: the code reads the groups, may call [`ended`], and comes back to the label by `r15`; `rbx`
        // and `rsp` are given back, the registers a call may change are named.
        unsafe {
            std::arch::asm!(
                "mov r12, rbx",
                "mov r14, rsp",
                "and rsp, -16",
                "sub rsp, 0x40",
                "lea r15, [rip + 2f]",
                "jmp r13",
                "2:",
                "mov rsp, r14",
                "mov rbx, r12",
                inout("eax") next => group,
                in("rdx") groups.as_ptr(),
                in("r13") next_group as *const () as usize,
                out("r12") _,
                out("r14") _,
                out("r15") _,
                clobber_abi("system"),
            );
        }
        group
    }

    #[test]
    #[cfg(windows)]
    fn a_group_with_a_place_never_used_is_the_end() {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc};
        // SAFETY: a page of the test's own, kept: `jmp r15`, and `mov eax, 80000000h; jmp r15`.
        let page = unsafe {
            let page = VirtualAlloc(std::ptr::null(), 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) as *mut u8;
            assert!(!page.is_null());
            let (look, leave) = ([0x41u8, 0xFF, 0xE7], [0xB8u8, 0, 0, 0, 0x80, 0x41, 0xFF, 0xE7]);
            std::ptr::copy_nonoverlapping(look.as_ptr(), page, look.len());
            std::ptr::copy_nonoverlapping(leave.as_ptr(), page.add(0x10), leave.len());
            page as usize
        };
        LOOK_AT.store(page, Ordering::Relaxed);
        LEAVE_AT.store(page + 0x10, Ordering::Relaxed);
        let full = Group([0x11; 16], [0; 16]);
        let (mut given_back, mut ends) = (full, full);
        given_back.0[3] = 0xFE;
        ends.0[15] = 0x80;
        let groups = [full, given_back, ends, full];
        assert_eq!([1, 2, 3, 4].map(|next| from_the_jump(next, &groups)), [1, 2, 1 << 31, 4]);
        assert_eq!(ENDED.load(Ordering::Relaxed), 1);
    }
}
