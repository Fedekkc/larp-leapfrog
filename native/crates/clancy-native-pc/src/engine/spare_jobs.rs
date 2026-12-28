//! Room for more jobs than the title's pool has (`CLANCY_SPARE_JOBS`).
//!
//! What the title hands to its workers it takes from a pool of a fixed count, and a job goes back once a worker has done
//! it. Where the pool is empty the thread that wants one waits, up to 10,000 looks, and then the title stops itself.
//! Workers want jobs too: one that ends a task of the crowd's hands on what is left to clean up. With the pool empty all
//! of them come to wait there, nobody is left to do a job, and none ever goes back: the picture stands, then the game
//! ends. More processors than the console's and more frames a second bring it on.
//!
//! With the pool empty the job is now one of [`COUNT`] of the layer's, and goes back to them when it is done. The pool
//! itself is taken from and given to by the title's own code, as before. A caller that wants the job's number in the pool
//! as well (none in the title's code) waits as before, and so do all once the layer's are taken too.
//!
//! On by default: it only stands in for that wait. `CLANCY_SPARE_JOBS=0` (or `off`) leaves the title's code. Nothing is
//! placed unless the code is the one read.
//!
//! (Behind a job of the pool's own the title counts the pages of the pool's memory in use, where it keeps such a count. Ours are no part of
//! that memory: the count is passed by on the way out and on the way back.)

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

/// In a request's flags (at 8): the caller wants the job's number in the pool as well.
const NUMBERED: u8 = 0x10;
/// The bytes of a job, and where the pool has them.
const JOB: usize = 0x130;
const STRIDE: usize = 8;

/// The look at the pool's head, `mov rax, [r12 + 0x20]; cmp eax, 0x1FFFE; je`.
const LOOK: (usize, [u8; 12]) = (0x5_4907, [0x49, 0x8B, 0x44, 0x24, 0x20, 0x3D, 0xFE, 0xFF, 0x01, 0x00, 0x74, 0x6F]);
/// The wait's first instruction, `mov [rsp + 0x28], r14`: the pool in `r12`, the request in `rsi`.
const EMPTY: (usize, [u8; 5]) = (0x5_4982, [0x4C, 0x89, 0x74, 0x24, 0x28]);
/// Where the wait ends (`mov rdi, [rsp + 0x30]; mov r14, [rsp + 0x28]`), and behind it where the title goes on with its job in `rbx`.
const ENDS: (usize, [u8; 10]) = (0x5_4A3B, [0x48, 0x8B, 0x7C, 0x24, 0x30, 0x4C, 0x8B, 0x74, 0x24, 0x28]);
const TAKEN_AT: usize = ENDS.0 + ENDS.1.len();
/// Where a job (`rsi`) goes back to the pool: the load of the pool into `rcx`.
const GIVE: (usize, [u8; 7]) = (0x256_FD63, [0x48, 0x8B, 0x0D, 0x86, 0xAB, 0x0D, 0x05]);
/// The end of that (`cmp qword [rcx + 0x18], 0; jne`), and where the title goes on once it is back.
const GAVE: (usize, [u8; 7]) = (0x256_FDEE, [0x48, 0x83, 0x79, 0x18, 0x00, 0x75, 0x2A]);
const GIVEN_AT: usize = GAVE.0 + GAVE.1.len();
/// The offset in the image of the pool's address.
const POOL_AT: usize = 0x764_A8F0;

const COUNT: usize = 16_384;
/// A job's place, on a cache line of its own as the pool's are.
const PLACE: usize = JOB.next_multiple_of(64);

/// Where the title's pool is named.
static POOL: AtomicUsize = AtomicUsize::new(0);
/// The first place, once a job was wanted; 0 before.
static FIRST: AtomicUsize = AtomicUsize::new(0);
/// Jobs handed out.
static LENT: AtomicU64 = AtomicU64::new(0);

/// Those that came back, and how many were ever taken from the end.
struct Places {
    back: Vec<u32>,
    used: usize,
}

static PLACES: Mutex<Places> = Mutex::new(Places { back: Vec::new(), used: 0 });

fn places() -> MutexGuard<'static, Places> {
    PLACES.lock().unwrap_or_else(|e| e.into_inner())
}

impl Places {
    fn take(&mut self) -> Option<usize> {
        if let Some(place) = self.back.pop() {
            return Some(place as usize);
        }
        (self.used < COUNT).then(|| {
            self.used += 1;
            self.used - 1
        })
    }
}

/// A job of ours for the title, whose pool is `pool`: 0 with none left, or a job of other bytes than the known ones.
unsafe extern "system" fn lend(pool: *const u8) -> usize {
    // SAFETY: the title's pool, whose jobs' bytes are a word of it.
    let stride = unsafe { pool.add(STRIDE).cast::<u32>().read() } as usize;
    if stride > PLACE {
        return 0;
    }
    let mut places = places();
    let mut first = FIRST.load(Ordering::Acquire);
    if first == 0 {
        // (Zeroed memory of this size comes from the system untouched: only the places used are ever in RAM.)
        let room = std::alloc::Layout::from_size_align(COUNT * PLACE, 64).expect("a plain layout");
        // SAFETY: not of size 0.
        first = unsafe { std::alloc::alloc_zeroed(room) } as usize;
        if first == 0 {
            return 0;
        }
        FIRST.store(first, Ordering::Release);
    }
    let Some(place) = places.take() else { return 0 };
    drop(places);
    let lent = LENT.fetch_add(1, Ordering::Relaxed) + 1;
    if lent.is_power_of_two() {
        tracing::warn!("spare jobs: the title's pool of jobs was empty; {lent} of ours stood in so far (CLANCY_SPARE_JOBS)");
    }
    first + place * PLACE
}

/// A job is done: whether it was one of ours, which is then free again.
extern "system" fn take_back(job: usize) -> bool {
    let first = FIRST.load(Ordering::Acquire);
    if first == 0 || !(first..first + COUNT * PLACE).contains(&job) {
        return false;
    }
    places().back.push(((job - first) / PLACE) as u32);
    true
}

/// Where the title begins to wait for a job, in place of `mov [rsp + 0x28], r14`. The pool is in `r12`, the request in
/// `rsi`; with a job of ours in `rbx` the title goes on behind its wait. It has its stack on 16 bytes here, and nothing
/// in the registers a call may change.
#[unsafe(naked)]
unsafe extern "system" fn wanted() {
    core::arch::naked_asm!(
        "test byte ptr [rsi + 8], {numbered}",
        "jnz 2f",
        "sub rsp, 0x28",
        "mov rcx, r12",
        "call {lend}",
        "add rsp, 0x28",
        "test rax, rax",
        "jz 2f",
        "mov rbx, rax",
        "add qword ptr [rsp], {taken}",
        "ret",
        "2:",
        "mov qword ptr [rsp + 0x30], r14", // (its own place, behind this call's way back)
        "ret",
        numbered = const NUMBERED,
        lend = sym lend,
        taken = const TAKEN,
    )
}

/// Where the title gives the job in `rsi` back, in place of the load of its pool into `rcx`. One of ours never was in
/// the pool: the title goes on behind it.
#[unsafe(naked)]
unsafe extern "system" fn done() {
    core::arch::naked_asm!(
        "sub rsp, 0x28",
        "mov rcx, rsi",
        "call {take_back}",
        "add rsp, 0x28",
        "test al, al",
        "jnz 2f",
        "mov rcx, qword ptr [rip + {pool}]",
        "mov rcx, qword ptr [rcx]",
        "ret",
        "2:",
        "add qword ptr [rsp], {given}",
        "ret",
        take_back = sym take_back,
        pool = sym POOL,
        given = const GIVEN,
    )
}

/// How far behind the two places the title goes on, from where they return to.
const TAKEN: usize = TAKEN_AT - EMPTY.0 - EMPTY.1.len();
const GIVEN: usize = GIVEN_AT - GIVE.0 - GIVE.1.len();

/// Puts both in place in the image at `base`, unless the switch has turned it off. Call before the title runs.
pub(super) fn install(hash: &str, base: usize) {
    if !crate::title::BUILD.eq_ignore_ascii_case(hash) {
        return;
    }
    if !super::stays_on("CLANCY_SPARE_JOBS") {
        tracing::info!("spare jobs: off (CLANCY_SPARE_JOBS)");
        return;
    }
    if let Some(at) = other_code(base) {
        tracing::warn!("spare jobs: the title's code at +{at:#x} is not the one read; left as it is");
        return;
    }
    POOL.store(base + POOL_AT, Ordering::Relaxed);
    // (The way back first: without it no job of ours may go out.)
    for (rva, old, hook) in [(GIVE.0, &GIVE.1[..], done as *const () as usize), (EMPTY.0, &EMPTY.1[..], wanted as *const () as usize)] {
        // SAFETY: one whole instruction of this exact image each, entered at its start alone; what stands in for it does
        // what it did, or goes on where the title does with a job; no title code runs yet.
        if let Err(e) = unsafe { clancy_native_loader::call_stub(base + rva, old, &super::jump_to(hook)) } {
            tracing::warn!("spare jobs: title+{rva:#x} left as it is: {e}");
            return;
        }
    }
    tracing::info!("hook: an empty pool of jobs is no wait without end (CLANCY_SPARE_JOBS)");
}

/// The first place whose code is not the one read.
fn other_code(base: usize) -> Option<usize> {
    let all = [(LOOK.0, &LOOK.1[..]), (EMPTY.0, &EMPTY.1[..]), (ENDS.0, &ENDS.1[..]), (GIVE.0, &GIVE.1[..]), (GAVE.0, &GAVE.1[..])];
    // SAFETY: mapped code of this build's image.
    all.into_iter().find(|(rva, code)| unsafe { std::slice::from_raw_parts((base + rva) as *const u8, code.len()) } != *code).map(|(rva, _)| rva)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[repr(C)]
    struct Pool {
        jobs: usize,
        stride: u32,
    }

    /// Calls `code` as the title's two places do, with `rsi` and `r12` as given: `rbx` and `rcx` after it, and where it
    /// came back to: 0 behind the call, 1 so many bytes (`far`) further on.
    fn called(code: usize, far: usize, rsi: usize, r12: usize) -> (usize, usize, u32, u64) {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc};
        // call rax; mov r8d, 0; ret, and at `far` behind the call: mov r8d, 1; ret
        let mut page = vec![0xFF, 0xD0, 0x41, 0xB8, 0, 0, 0, 0, 0xC3];
        page.resize(2 + far, 0xCC);
        page.extend([0x41, 0xB8, 1, 0, 0, 0, 0xC3]);
        let (rbx, rcx, way, kept): (usize, usize, u64, u64);
        // SAFETY: a page of the test's own (kept), run with an aligned stack that has room above it for the title's store.
        unsafe {
            let at = VirtualAlloc(std::ptr::null(), page.len(), MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) as *mut u8;
            assert!(!at.is_null());
            std::ptr::copy_nonoverlapping(page.as_ptr(), at, page.len());
            std::arch::asm!(
                "push rbx",
                "push rsi",
                "push rbp",
                "mov rbp, rsp",
                "and rsp, -16",
                "sub rsp, 0x48", // (the page is called too: its own call has the stack on 16 bytes)
                "xor ebx, ebx",
                "mov rsi, r9",
                "mov r14, r10",
                "mov qword ptr [rsp + 0x20], 0",
                "call r11",
                "mov r9, rbx",
                "mov r10, qword ptr [rsp + 0x20]",
                "mov rsp, rbp",
                "pop rbp",
                "pop rsi",
                "pop rbx",
                inout("rax") code => _,
                inout("r9") rsi => rbx,
                inout("r10") 0x5678_u64 => kept,
                inout("r11") at => _,
                in("r12") r12,
                out("r14") _,
                out("rcx") rcx,
                out("r8") way,
                out("rdx") _,
                out("xmm0") _, out("xmm1") _, out("xmm2") _, out("xmm3") _, out("xmm4") _, out("xmm5") _,
            );
        }
        (rbx, rcx, way as u32, kept)
    }

    /// One test, as all have the same places.
    #[test]
    fn an_empty_pool_lends_ours_and_each_comes_back_once() {
        let pool = Pool { jobs: 0x1000, stride: JOB as u32 };
        let pool_at = &raw const pool as usize;
        POOL.store(&raw const pool_at as usize, Ordering::Relaxed);
        let (plain, numbered) = ([0u64, 0], [0u64, u64::from(NUMBERED)]);
        let want = |request: &[u64; 2]| called(wanted as *const () as usize, TAKEN, request.as_ptr() as usize, pool_at);
        let give = |job: usize| called(done as *const () as usize, GIVEN, job, pool_at);

        // A job of the pool's own goes back to it by the title's code, whose first load is done.
        assert_eq!((give(0x1130).1, give(0x1130).2), (pool_at, 0));
        // One that wants its number waits, and the title's store is done.
        let (rbx, _, way, kept) = want(&numbered);
        assert_eq!((rbx, way, kept), (0, 0, 0x5678));

        let (a, _, way, _) = want(&plain);
        assert!(way == 1 && a != 0 && a.is_multiple_of(64));
        let (b, _, _, _) = want(&plain);
        assert!(a.abs_diff(b) >= JOB);
        assert_eq!(give(a).2, 1, "behind the title's own giving back");
        assert_eq!(want(&plain).0, a, "and is free again");
        assert_eq!(LENT.load(Ordering::Relaxed), 3);

        // All of them, each once, and then the title's own wait.
        let mut all: Vec<usize> = (2..COUNT).map(|_| want_fast(pool_at)).chain([a, b]).collect();
        all.sort_unstable();
        assert!(all.windows(2).all(|w| w[1] - w[0] >= JOB) && all[0] != 0);
        assert_eq!(want(&plain).2, 0);
        assert!(all.iter().all(|&job| take_back(job)));
        assert!(!take_back(all[COUNT - 1] + PLACE), "one past the last is not ours");

        let other = Pool { jobs: 0, stride: 0x1000 };
        // SAFETY: the test's own pool.
        assert_eq!(unsafe { lend((&raw const other).cast()) }, 0, "another build's longer job");
        let _ = pool.jobs + other.jobs;
    }

    fn want_fast(pool: usize) -> usize {
        // SAFETY: the test's own pool.
        unsafe { lend(pool as *const u8) }
    }

    #[test]
    fn the_give_names_the_pool() {
        let to = i32::from_le_bytes(GIVE.1[3..].try_into().unwrap());
        assert_eq!((GIVE.0 + 7).wrapping_add_signed(to as isize), POOL_AT);
        assert_eq!((TAKEN_AT, GIVEN_AT), (0x5_4A45, 0x256_FDF5));
    }

    /// The code is the one read, and nothing branches into the two instructions that are replaced.
    #[test]
    #[ignore = "needs the game's executable (CLANCY_TEST_GAME_EXE)"]
    fn the_two_places_are_entered_at_their_start_alone() {
        use iced_x86::{Decoder, DecoderOptions};
        let base = crate::engine::title_exe::mapped();
        assert_eq!(other_code(base), None);
        for (from, to, at, len) in [(LOOK.0, TAKEN_AT, EMPTY.0, EMPTY.1.len()), (GIVE.0, GIVEN_AT, GIVE.0, GIVE.1.len())] {
            // SAFETY: the copy.
            let code = unsafe { std::slice::from_raw_parts((base + from) as *const u8, to - from) };
            let inside = at as u64 + 1..(at + len) as u64;
            assert!(Decoder::with_ip(64, code, from as u64, DecoderOptions::NONE).into_iter().all(|i| !inside.contains(&i.near_branch64()) && !inside.contains(&i.ip())));
        }
    }
}
