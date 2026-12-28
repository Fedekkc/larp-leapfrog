//! TrueKeys, a mod for mouse and keyboard, which its installer (the launcher's "Native keyboard and mouse") puts in the game's folder in the name of
//! the game's FidelityFX loader. On the console that library begins with the game, and so does the mod. Here nothing asks for it
//! ([`crate::system::absent`] answers in its place, and goes on doing so), so it is loaded for its own sake: once the program is there, before anything of
//! ours is in it, and only if it is found. It knows the game by the size the program shows ([`crate::system::program::shows_the_original`]).
//!
//! It can be a plug-in in a `mods` folder as well (`truekeys.asi`), which the mods' loader or a plug-in host has loaded by now: then it is not loaded
//! again, and is left the controls the same way.
//!
//! Whether it started is seen in the program: it turns the call that looks up the interface's files to itself, and begins with its controls at the
//! first one. Only then the keyboard and the mouse are left to it. Its log, `truekeys.log`, is in the game's folder.
//!
//! `CLANCY_TRUEKEYS=0`: it is not loaded, and Clancy's own controls stay on. `CLANCY_NO_MODS=1` is about the `mods` folders and leaves it alone: its
//! installer is the switch it has. (origin: NOTICE.md)

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// The game's FidelityFX loader, whose name it takes, and what it calls the original.
const LOADER: &str = "amd_fidelityfx_loader_xbox.dll";
const ORIGINAL: &str = "amd_fidelityfx_loader_xbox_original.dll";
/// Larger than any loader: such a file is not read.
const TOO_LARGE: u64 = 64 << 20;

/// What its library calls the function it begins with, in all its forms.
const ITS_BEGINNING: &std::ffi::CStr = c"truekeys_dll_main";

/// The call that looks up a file of the interface, and the function it is of.
const LOOKUP_CALL: usize = 0x1A3_00B0;
const LOOKUP: usize = 0x1A3_0100;

fn read(path: &Path) -> Option<Vec<u8>> {
    let there = std::fs::metadata(path).ok()?;
    if !there.is_file() || there.len() == 0 || there.len() > TOO_LARGE {
        return None;
    }
    std::fs::read(path).ok()
}

/// The library that stands in for the loader in the `game`'s folder. (Other mods may keep the original by that name too: it has to name itself.)
fn stand_in(game: &Path) -> Option<PathBuf> {
    let original = read(&game.join(ORIGINAL))?;
    let path = game.join(LOADER);
    let loader = read(&path)?;
    let its = || loader.windows(8).any(|part| part.eq_ignore_ascii_case(b"truekeys"));
    (loader != original && its()).then_some(path)
}

/// Whether `code`, at [`LOOKUP_CALL`], is a call of something else than the game's own function.
fn turned(code: [u8; 5]) -> bool {
    let [0xE8, distance @ ..] = code else { return false };
    (LOOKUP_CALL + 5).wrapping_add_signed(i32::from_le_bytes(distance) as isize) != LOOKUP
}

/// The bytes of that call in the program at `base`.
fn lookup(base: usize) -> [u8; 5] {
    // SAFETY: inside the code of this process's program, which `start` has found to be the game's build.
    unsafe { ((base + LOOKUP_CALL) as *const [u8; 5]).read_unaligned() }
}

/// It changes the pads' calls with its first step, which is in that lookup.
fn after_a_lookup(_: usize, _: usize) {
    static SEEN: AtomicBool = AtomicBool::new(false);
    if !SEEN.load(Relaxed) && clancy_native_input::look_for_truekeys_pads() {
        SEEN.store(true, Relaxed);
    }
}

/// Whether one of the libraries in this process is its.
fn is_loaded() -> bool {
    use windows_sys::Win32::Foundation::HMODULE;
    use windows_sys::Win32::System::LibraryLoader::GetProcAddress;
    use windows_sys::Win32::System::ProcessStatus::EnumProcessModules;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut modules: Vec<HMODULE> = vec![std::ptr::null_mut(); 1024];
    let mut needed = 0u32;
    // SAFETY: room for as many as are said, in this process.
    if unsafe { EnumProcessModules(GetCurrentProcess(), modules.as_mut_ptr(), size_of_val(&modules[..]) as u32, &mut needed) } == 0 {
        return false;
    }
    modules.truncate(needed as usize / size_of::<HMODULE>());
    // SAFETY: libraries of this process, before the game runs: none goes meanwhile. A name that ends in a zero.
    modules.into_iter().any(|module| unsafe { GetProcAddress(module, ITS_BEGINNING.as_ptr().cast()) }.is_some())
}

/// Leaves it the keyboard and the mouse, and sees to it that it gets the pads. `code`: the call of the program at `base` that it has turned.
fn leave_controls(base: usize, code: &[u8; 5]) {
    clancy_native_input::leave_controls_to_truekeys();
    // SAFETY: a call by its bytes, just read; nothing of the game runs yet.
    if let Err(why) = unsafe { clancy_native_loader::call_after(base + LOOKUP_CALL, code, after_a_lookup, 0) } {
        tracing::warn!("TrueKeys: it will not see the pads: {why}");
    }
}

/// Looks for it in the `game`'s folder, loads it and leaves the keyboard and the mouse to it. After the other mods.
pub(crate) fn begin(game: &Path) {
    // SAFETY: the handle of this process's program; no reference is taken.
    let base = unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null()) } as usize;
    let before = lookup(base);
    let unwanted = std::env::var("CLANCY_TRUEKEYS").is_ok_and(|v| matches!(v.trim(), "0" | "off"));
    if turned(before) && is_loaded() {
        if unwanted {
            tracing::warn!("TrueKeys: started from the mods folder, and Clancy's own mouse and keyboard stay on as well (CLANCY_TRUEKEYS=0): take it out of there to be rid of it");
            return;
        }
        tracing::info!("TrueKeys: started from the mods folder");
        return leave_controls(base, &before);
    }
    let Some(path) = stand_in(game) else { return };
    if unwanted {
        tracing::info!("TrueKeys: in the game's folder, and not loaded (CLANCY_TRUEKEYS=0)");
        return;
    }
    if turned(before) {
        tracing::warn!("TrueKeys: not loaded: another mod has changed what it starts from");
        return;
    }
    // (Windows finds what lies beside it only with the whole path.)
    if let Err(code) = super::load_library(&std::path::absolute(&path).unwrap_or(path)) {
        tracing::warn!(error = code, "TrueKeys: could not be loaded. The game starts without it, with Clancy's own mouse and keyboard");
        return;
    }
    let code = lookup(base);
    if !turned(code) {
        tracing::warn!("TrueKeys: loaded, but it did not start (truekeys.log in the game's folder may say why). Clancy's own mouse and keyboard stay on");
        return;
    }
    tracing::info!("TrueKeys: started from the game's folder (its own log is truekeys.log there)");
    leave_controls(base, &code);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_found_by_its_name_in_the_loaders_place() {
        let dir = std::env::temp_dir().join(format!("clancy-truekeys-{}", std::process::id()));
        let found = |loader: Option<&[u8]>, original: Option<&[u8]>| {
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            for (name, bytes) in [(LOADER, loader), (ORIGINAL, original)] {
                bytes.into_iter().for_each(|bytes| std::fs::write(dir.join(name), bytes).unwrap());
            }
            stand_in(&dir).is_some()
        };
        assert!(found(Some(b"MZ..TrueKeys.log.."), Some(b"MZ stock")));
        assert!(!found(Some(b"MZ stock"), None), "the game as it is");
        assert!(!found(None, Some(b"MZ stock")));
        assert!(!found(Some(b"MZ another mod"), Some(b"MZ stock")));
        assert!(!found(Some(b"MZ truekeys"), Some(b"MZ truekeys")));
        assert!(!found(Some(b""), Some(b"MZ stock")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_process_without_it_says_so() {
        assert!(!is_loaded());
    }

    #[test]
    fn it_has_started_once_the_lookup_is_its() {
        let own = ((LOOKUP - LOOKUP_CALL - 5) as i32).to_le_bytes();
        assert!(!turned([0xE8, own[0], own[1], own[2], own[3]]));
        assert!(turned([0xE8, 0, 0, 0, 0x10]) && turned([0xE8, 0, 0, 0, 0xF0]));
        assert!(!turned([0; 5]) && !turned([0xE9, 0, 0, 0, 0x10]));
    }
}
