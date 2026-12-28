//! Four defects of the title's own in the picture, build 1.0.2.1 only. Each has its switch, on unless
//! `0` or `off`, and nothing is written unless the code around it is the code read.
//!
//! * `CLANCY_FAST_TURNS`: above about 330 degrees a second the title turns the last frame's camera
//!   towards this one's and makes the motion vectors from it. In a flick of the mouse they tell a part of
//!   the turn, and what goes by them (the upscalers, frame generation) draws edges twice. The limit is
//!   60 degrees a frame here, which no hand turns by; a look behind at once still meets it.
//! * `CLANCY_FIRST_MOVE`: the way a drawable came since the last frame is stored for the filter of the
//!   ray-traced sun shadows. One just made has no old place, and its way is its whole place on the map; what
//!   stands still is not stored again, so the shadows of a fence or a palm go without the filter, as dots.
//!   The first way, and one of 64 metres or more in a frame, is none here.
//! * `CLANCY_WATER_GLASS`: glass is drawn again after the water with a copy of the scene to show through it,
//!   and the title binds its black picture over that copy: windows are black with the camera under water.
//!   The test that decides reads the flag that pass alone sets.
//! * `CLANCY_PHONE_EXPOSURE`: every look a script sets makes the exposure jump to its target for three
//!   frames. The phone's look, which blurs what is behind it, no longer does.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicI32, AtomicU32, AtomicUsize, Ordering};

/// BLAKE3 of build 1.0.2.1's image, the only build the offsets below describe.
const RETAIL_BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const TURNS: &str = "CLANCY_FAST_TURNS";
const MOVE: &str = "CLANCY_FIRST_MOVE";
const GLASS: &str = "CLANCY_WATER_GLASS";
const PHONE: &str = "CLANCY_PHONE_EXPOSURE";

/// Code of the title's at an offset, compared before anything is written.
type Code = (usize, &'static [u8]);

/// `vmulss xmm12, frame's time, [degrees a second]`: the most degrees a frame turns by.
const TURN: Code = (0x87_52A1, &[0xC5, 0x32, 0x59, 0x25, 0xBF, 0x23, 0xA5, 0x08]);
/// The turn in degrees compared with it, and the jump of one above it.
const TURN_TEST: Code = (0x87_52CF, &[0xC4, 0x41, 0x78, 0x2E, 0xDC, 0x0F, 0x87, 0x26, 0x03, 0x00, 0x00]);
const MOST_TURN: f32 = 60.0;

/// `vmovss xmm12, [rip+to]`, as long as the instruction at `at` it stands for; `None` out of its reach.
fn most_turn(at: usize, number: usize) -> Option<[u8; 8]> {
    let to = i32::try_from(number as i64 - (at as i64 + 8)).ok()?.to_le_bytes();
    Some([0xC5, 0x7A, 0x10, 0x25, to[0], to[1], to[2], to[3]])
}

/// The end of the packing of the way in `eax`, and its store at F4h of the drawable in `rdi`.
const WAY: Code = (0x8_FBCB, &[0x45, 0x09, 0xD3, 0x41, 0x81, 0xE3, 0x00, 0xFC, 0xFB, 0xFF, 0x44, 0x09, 0xD8, 0x89, 0x87, 0xF4, 0x00, 0x00, 0x00, 0xEB, 0x05]);
const WAY_STORE: Code = (0x8_FBD8, &[0x89, 0x87, 0xF4, 0x00, 0x00, 0x00]);
/// Where the way begins to be 64 metres: the top five bits are its exponent, over 24, and its largest part
/// has nine bits.
const FAR: u32 = 22 << 27;
/// In place of the store, called: `eax` the way, `rdi` the drawable, `rsi` its old matrix, whose place in
/// whole metres is three numbers from 30h. No register and no flag changes.
#[rustfmt::skip]
const STORE: [u8; 46] = {
    let far = FAR.to_le_bytes();
    [
        0x9C,                                 // pushfq
        0x3D, far[0], far[1], far[2], far[3], // cmp eax, FAR
        0x73, 0x12,                           // jae still
        0x83, 0x7E, 0x30, 0x00, 0x75, 0x18,   // cmp dword [rsi+30h], 0; jne moved
        0x83, 0x7E, 0x34, 0x00, 0x75, 0x12,   // cmp dword [rsi+34h], 0; jne moved
        0x83, 0x7E, 0x38, 0x00, 0x75, 0x0C,   // cmp dword [rsi+38h], 0; jne moved
        // still:
        0xC7, 0x87, 0xF4, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // mov dword [rdi+0F4h], 0
        0x9D, 0xC3,                           // popfq; ret
        // moved:
        0x89, 0x87, 0xF4, 0x00, 0x00, 0x00,   // mov [rdi+0F4h], eax
        0x9D, 0xC3,                           // popfq; ret
    ]
};

/// `pass | 20h == 2Bh`: glass, or glass in a mirror, gets the black picture (`esi` the pass, `edi` whether
/// it is the one after the water).
const BLACK_BEHIND: Code = (0x20_5046, &[0x89, 0xF0, 0x83, 0xC8, 0x20, 0x83, 0xF8, 0x2B]);
/// `lea eax, [rsi-0Bh]; and al, 0DFh; or al, dil`: as before, and not after the water.
const SCENE_BEHIND: [u8; 8] = [0x8D, 0x46, 0xF5, 0x24, 0xDF, 0x40, 0x08, 0xF8];
const GLASS_AROUND: [Code; 4] = [
    (0x20_4CC0, &[0x89, 0xD6]),
    (0x20_4CD8, &[0x44, 0x89, 0xCF, 0x44, 0x89, 0xC5]),
    BLACK_BEHIND,
    (0x20_504E, &[0x0F, 0x84, 0xEA, 0x02, 0x00, 0x00, 0x89, 0xE9, 0x89, 0xFA, 0x41, 0x89, 0xD8]),
];

/// A script's look set by name, one cleared, and the exposure asked to jump, each whole.
const SET: Code = (
    0x3C2_3680,
    &[
        0x48, 0x83, 0xEC, 0x28, 0x89, 0xCA, 0x48, 0x8D, 0x0D, 0x33, 0x32, 0xF2, 0x06, 0xE8, 0xAE, 0xE9, 0xA5, 0xFC, 0x89, 0x05,
        0x6C, 0x84, 0xF2, 0x06, 0xC7, 0x05, 0x6A, 0x84, 0xF2, 0x06, 0xFF, 0xFF, 0xFF, 0xFF, 0xB9, 0x03, 0x00, 0x00, 0x00, 0x48,
        0x83, 0xC4, 0x28, 0xE9, 0x40, 0xA2, 0xF5, 0x01,
    ],
);
const SET_ENTRY: usize = 6;
const CLEAR: Code = (
    0x3C3_5F40,
    &[
        0x48, 0xB8, 0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x80, 0x3F, 0xB9, 0x03, 0x00, 0x00, 0x00, 0x48, 0x89, 0x05, 0xAE, 0x5B,
        0xF1, 0x06, 0xC7, 0x05, 0xAC, 0x5B, 0xF1, 0x06, 0xFF, 0xFF, 0xFF, 0xFF, 0xC6, 0x05, 0xB1, 0x5B, 0xF1, 0x06, 0x00, 0xE9,
        0x84, 0x79, 0xF4, 0x01,
    ],
);
const CLEAR_ENTRY: usize = 10;
const ASK: Code = (0x5B7_D8F0, &[0x89, 0x0D, 0x0A, 0xBF, 0xAD, 0x01, 0xC3]);
/// The frames the exposure still jumps for, and the look in place (-1: none).
const AT_ONCE: usize = 0x765_9800;
const LOOK: usize = 0xAB4_BB04;
/// The frames asked for, and the name of the phone's look.
const ASKED: u32 = 3;
const PHONES: u32 = 0x89FC_4A95;
const NO_LOOK: i32 = -1;

static BASE: AtomicUsize = AtomicUsize::new(0);
static TITLE_SET: AtomicUsize = AtomicUsize::new(0);
static TITLE_CLEAR: AtomicUsize = AtomicUsize::new(0);
static PHONE_LOOK: AtomicI32 = AtomicI32::new(NO_LOOK);

/// Runs `title`; where the look is the phone's, the count it asked for goes back to what it was.
fn eased<R>(at_once: &AtomicU32, phone: bool, title: impl FnOnce() -> R) -> R {
    let before = at_once.load(Ordering::Relaxed);
    let result = title();
    if phone {
        let _ = at_once.compare_exchange(ASKED, before, Ordering::Relaxed, Ordering::Relaxed);
    }
    result
}

fn is_phone(look: i32, phone: i32) -> bool {
    look != NO_LOOK && look == phone
}

fn at_once() -> &'static AtomicU32 {
    // SAFETY: a number of the title's in the mapped image, on four bytes.
    unsafe { AtomicU32::from_ptr((BASE.load(Ordering::Relaxed) + AT_ONCE) as *mut u32) }
}

fn look() -> i32 {
    // SAFETY: as in [`at_once`].
    unsafe { ((BASE.load(Ordering::Relaxed) + LOOK) as *const i32).read_volatile() }
}

extern "system" fn set(name: u32) -> u64 {
    // SAFETY: the title's function, stored as this was put in place.
    let title: extern "system" fn(u32) -> u64 = unsafe { std::mem::transmute(TITLE_SET.load(Ordering::Acquire)) };
    let phone = name == PHONES;
    let result = eased(at_once(), phone, || title(name));
    if phone {
        PHONE_LOOK.store(look(), Ordering::Relaxed);
    }
    result
}

extern "system" fn clear() -> u64 {
    // SAFETY: as in [`set`].
    let title: extern "system" fn() -> u64 = unsafe { std::mem::transmute(TITLE_CLEAR.load(Ordering::Acquire)) };
    eased(at_once(), is_phone(look(), PHONE_LOOK.load(Ordering::Relaxed)), || title())
}

/// Whether the switch is on and the title's code at `base` is that of `codes`; says why not.
///
/// # Safety
/// The retail image is mapped at `base`.
unsafe fn may(switch: &'static str, base: usize, codes: &[Code]) -> bool {
    if !super::stays_on(switch) {
        tracing::info!("picture: left as the game has it ({switch})");
        return false;
    }
    // SAFETY: by the contract.
    let same = codes.iter().all(|&(at, code)| unsafe { std::slice::from_raw_parts((base + at) as *const u8, code.len()) } == code);
    if !same {
        tracing::warn!("picture: the game's code is not the one read; left as it is ({switch})");
    }
    same
}

/// Puts the four in place in the image at `base`, if it is the build above. Called before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    static ONCE: OnceLock<()> = OnceLock::new();
    if ONCE.set(()).is_err() {
        return;
    }
    if blake3_hex != RETAIL_BUILD {
        tracing::info!("picture: nothing for this build ({TURNS}, {MOVE}, {GLASS}, {PHONE})");
        return;
    }
    let said = |switch: &str, done: Result<(), clancy_native_loader::DetourError>| match done {
        Ok(()) => tracing::info!("picture: put right ({switch})"),
        Err(e) => tracing::warn!("picture: left as it is ({switch}): {e}"),
    };
    // SAFETY (all four): the retail image (its hash) mapped at `base`, the code around each place compared
    // first and that at the place itself again by the loader, and no title code runs yet. The turn's limit is
    // one whole instruction that writes xmm12 and no flag, as the one it stands for; its number is in memory
    // of ours that is never freed; the stub stands for one whole store and
    // changes nothing else; the glass's test is as long as the one it stands for and ends in the flag the next
    // jump reads; the two hooks have the signatures of the functions they stand before.
    unsafe {
        if may(TURNS, base, &[TURN, TURN_TEST]) {
            let at = base + TURN.0;
            said(TURNS, clancy_native_loader::near_data(at, 16).and_then(|number| {
                (number as *mut f32).write(MOST_TURN);
                let new = most_turn(at, number).ok_or(clancy_native_loader::DetourError::Reach(number))?;
                clancy_native_loader::patch(at, TURN.1, &new)
            }));
        }
        if may(MOVE, base, &[WAY]) {
            said(MOVE, clancy_native_loader::call_stub(base + WAY_STORE.0, WAY_STORE.1, &STORE));
        }
        if may(GLASS, base, &GLASS_AROUND) {
            said(GLASS, clancy_native_loader::patch(base + BLACK_BEHIND.0, BLACK_BEHIND.1, &SCENE_BEHIND));
        }
        if may(PHONE, base, &[SET, CLEAR, ASK]) {
            BASE.store(base, Ordering::Relaxed);
            let first = clancy_native_loader::detour(base + CLEAR.0, &CLEAR.1[..CLEAR_ENTRY], &[], clear as *const () as usize, &TITLE_CLEAR);
            said(PHONE, first.and_then(|()| clancy_native_loader::detour(base + SET.0, &SET.1[..SET_ENTRY], &[], set as *const () as usize, &TITLE_SET)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_code_goes_where_the_table_says() {
        let to = |(at, code): Code, i: usize, end: usize| {
            (at + end).wrapping_add_signed(i32::from_le_bytes(code[i..i + 4].try_into().unwrap()) as isize)
        };
        assert_eq!(most_turn(0x1000, 0x2000), Some([0xC5, 0x7A, 0x10, 0x25, 0xF8, 0x0F, 0, 0]));
        assert_eq!((TURN.1.len(), most_turn(0, 1 << 40)), (8, None));
        assert_eq!(&WAY.1[WAY_STORE.0 - WAY.0..][..6], WAY_STORE.1);
        assert_eq!((to(SET, 20, 24), to(SET, 44, 48)), (LOOK, ASK.0));
        assert_eq!((to(CLEAR, 18, 22), to(CLEAR, 40, 44)), (LOOK, ASK.0));
        assert_eq!(to(ASK, 2, 6), AT_ONCE);
    }

    #[test]
    fn the_phone_leaves_the_exposure_as_it_was_and_nothing_else_does() {
        for (phone, before, title, after) in [(true, 0, ASKED, 0), (true, 2, ASKED, 2), (false, 0, ASKED, ASKED), (true, 0, 2, 2)] {
            let count = AtomicU32::new(before);
            eased(&count, phone, || count.store(title, Ordering::Relaxed));
            assert_eq!(count.load(Ordering::Relaxed), after, "{phone} {before} {title}");
        }
        assert!(is_phone(3553, 3553) && !is_phone(63, 3553) && !is_phone(NO_LOOK, NO_LOOK));
    }

    /// `code` in a page of the test's own, kept.
    #[cfg(windows)]
    fn page_of(code: &[u8]) -> usize {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc};
        // SAFETY: a page longer than the code.
        unsafe {
            let page = VirtualAlloc(std::ptr::null(), 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
            assert!(!page.is_null());
            std::ptr::copy_nonoverlapping(code.as_ptr(), page.cast(), code.len());
            page as usize
        }
    }

    #[test]
    #[cfg(windows)]
    fn only_glass_after_the_water_keeps_the_scene_behind_it() {
        let run = |test: &[u8], pass: u32, after: bool| {
            // push rsi; push rdi; mov esi, ecx; mov edi, edx; the test; sete al; movzx eax, al; pop; pop; ret
            let code = [&[0x56, 0x57, 0x89, 0xCE, 0x89, 0xD7], test, &[0x0F, 0x94, 0xC0, 0x0F, 0xB6, 0xC0, 0x5F, 0x5E, 0xC3]].concat();
            // SAFETY: the code above.
            let f: extern "system" fn(u32, u32) -> u32 = unsafe { std::mem::transmute(page_of(&code)) };
            f(pass, 0xA5A5_A500 | u32::from(after)) != 0
        };
        for pass in [0x0C, 0x0E, 0x0B, 0x2B] {
            let glass = pass == 0x0B || pass == 0x2B;
            for after in [false, true] {
                assert_eq!(run(BLACK_BEHIND.1, pass, after), glass);
                assert_eq!(run(&SCENE_BEHIND, pass, after), glass && !after, "{pass:#x} {after}");
            }
        }
    }

    /// The title's packing: a sign and eight bits for each part, one exponent for the three.
    fn pack(way: [f32; 3]) -> u32 {
        let most = way.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let exponent = if most == 0.0 { 0 } else { (most.log2().floor() as i32 + 16).clamp(0, 31) };
        way.iter().enumerate().fold((exponent as u32) << 27, |word, (i, v)| {
            let part = (v.abs() / 2f32.powi(exponent - 24)) as u32 & 0x1FE;
            word | (part | u32::from(*v < 0.0)) << (9 * i)
        })
    }

    #[test]
    #[cfg(windows)]
    fn a_first_place_is_no_way_and_real_ways_stay() {
        let code = page_of(&STORE);
        let stored = |old: [i32; 3], way: u32| {
            let mut matrix = [0i32; 16];
            matrix[12..15].copy_from_slice(&old);
            matrix[15] = 0x1234;
            let mut drawable = [0xAAAA_AAAAu32; 0x40];
            for flags in [0x202u64, 0x202 | 0x8D5] {
                let (mut a, mut after) = (u64::from(way) | 0x55 << 32, flags);
                // SAFETY: the stub reads the matrix, writes the drawable and returns.
                unsafe {
                    std::arch::asm!(
                        "push {flags}", "popfq", "call {code}", "pushfq", "pop {flags}",
                        code = in(reg) code, flags = inout(reg) after,
                        inout("rax") a, in("rsi") matrix.as_ptr(), in("rdi") drawable.as_mut_ptr(),
                    );
                }
                assert_eq!((a, after & 0x8D5), (u64::from(way) | 0x55 << 32, flags & 0x8D5));
            }
            assert!(drawable.iter().enumerate().all(|(i, v)| i == 0xF4 / 4 || *v == 0xAAAA_AAAA));
            drawable[0xF4 / 4]
        };
        assert!(pack([0.0, -63.9, 1.0]) < FAR && pack([0.0, -64.0, 1.0]) >= FAR);
        let made = pack([-5332.0, 3505.0, 66.0]);
        assert_eq!([stored([0; 3], made), stored([0; 3], pack([12.0, -30.0, 5.0])), stored([-5332, 3505, 66], made)], [0; 3]);
        for way in [[0.0f32; 3], [0.024, -0.05, 0.0], [1.5, 0.2, -0.01], [-10.0, 12.0, 3.0], [0.0, 63.0, -63.0]] {
            for old in [[-5332, 3505, 66], [7, 0, 0], [0, -7, 0], [0, 0, 7]] {
                assert_eq!(stored(old, pack(way)), pack(way), "{way:?} from {old:?}");
            }
        }
    }
}
