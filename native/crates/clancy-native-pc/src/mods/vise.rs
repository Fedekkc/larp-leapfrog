//! The script host of `mods\vise\` (its plugins, its Luau scripts and the mods made for them), started by this program as `clancy.exe` starts it
//! (`apps/clancy/src/script_host.rs`): without the `xinput1_4.dll` that is its own way in, which the launcher never installs.
//!
//! Just before the game's first code, after all of ours is in place: the host leaves alone what it does not find as its profile has it. It is told where
//! the game is, started with its folder, and waited for up to [`WAIT`]. `CLANCY_VISE=0` and `CLANCY_NO_MODS=1` keep it out.
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The longest the game waits for the host to find it, hook it and load its plugins.
const WAIT: Duration = Duration::from_secs(5);

/// The host's folder inside a mods folder.
const FOLDER: &str = "vise";
/// The host's library in that folder.
const CORE: &str = "vise_core.dll";

/// `vise_core_get_status`'s states.
const STATE_STOPPED: i32 = 0;
const STATE_WAITING: i32 = 1;
const STATE_ACTIVE: i32 = 2;
const STATE_FAILED: i32 = 3;

/// The first `<dir>\vise\vise_core.dll` that is a file (`is_file`), with its mods folder.
fn find(dirs: &[PathBuf], is_file: impl Fn(&Path) -> bool) -> Option<(PathBuf, PathBuf)> {
    dirs.iter().find_map(|dir| {
        let core = dir.join(FOLDER).join(CORE);
        is_file(&core).then(|| (dir.clone(), core))
    })
}

/// Whether the host found in a mods folder may be loaded: neither its folder nor its library is a
/// link (`linked`), and the library's real path (`core_real`) is under the mods folder's real path
/// (`mods_real`), compared by whole components and without case (Windows paths).
fn inside(mods_real: &Path, core_real: &Path, linked: bool) -> Result<(), &'static str> {
    if linked {
        return Err("its folder or vise_core.dll is a link");
    }
    let lower = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    let (mods, core) = (lower(mods_real), lower(core_real));
    if core.starts_with(&mods) && core != mods {
        Ok(())
    } else {
        Err("vise_core.dll is not inside the mods folder")
    }
}

/// Who already brought the host in: the path of a `vise_core.dll` in the process
/// (`core_loaded`), else its `xinput1_4.dll` stand-in (`stand_in`, the path of that module).
fn already_there(core_loaded: Option<String>, stand_in: Option<String>) -> Option<String> {
    core_loaded
        .map(|path| format!("vise_core.dll is already in the game ({path})"))
        .or_else(|| stand_in.map(|path| format!("its xinput1_4.dll is already in the game ({path})")))
}

/// What a state of `vise_core_get_status` means for the wait: `None` while it still looks for the
/// title, else how it ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Settled {
    Active,
    Failed,
    Stopped,
    Unknown(i32),
}

fn settled(state: i32) -> Option<Settled> {
    match state {
        STATE_WAITING => None,
        STATE_ACTIVE => Some(Settled::Active),
        STATE_FAILED => Some(Settled::Failed),
        STATE_STOPPED => Some(Settled::Stopped),
        other => Some(Settled::Unknown(other)),
    }
}

/// `vise_core_status_info_t` (40 bytes; the host accepts 24 or more).
#[repr(C)]
#[derive(Default)]
struct Status {
    size: u32,
    state: i32,
    loaded_plugins: u32,
    failed_plugins: u32,
    matched_image_base: u64,
    tick_count: u64,
    luau_watch_active: u32,
    reserved: u32,
}

/// Starts the host for the game at `base` (`size` bytes) if it is in one of the `dirs` and nothing keeps it out. Nothing it finds stops the game.
pub(crate) fn start(dirs: &[PathBuf], base: usize, size: u32) {
    let Some((mods, core)) = find(dirs, Path::is_file) else { return };
    if std::env::var("CLANCY_VISE").is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "false" | "off" | "no")) {
        tracing::info!(path = %core.display(), "VISE not started: CLANCY_VISE=0");
        return;
    }
    if let Some(who) = already_there(loaded_module(CORE), stand_in()) {
        tracing::info!(path = %core.display(), "VISE not started again: {who}");
        return;
    }
    let root = core.parent().map(Path::to_path_buf).unwrap_or_default();
    let linked = is_link(&root) || is_link(&core);
    let checked = match (std::fs::canonicalize(&mods), std::fs::canonicalize(&core)) {
        (Ok(mods_real), Ok(core_real)) => inside(&mods_real, &core_real, linked),
        _ => Err("its path cannot be resolved"),
    };
    match checked {
        Ok(()) => run(&root, &core, base, size),
        Err(why) => tracing::warn!(path = %core.display(), "VISE not started: {why}"),
    }
}

fn run(root: &Path, core: &Path, base: usize, size: u32) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };

    type Bootstrap = unsafe extern "C" fn(*const u16) -> i32;
    type SetImage = unsafe extern "C" fn(*const core::ffi::c_void, u64);
    type GetStatus = unsafe extern "C" fn(*mut Status) -> i32;

    let wide = |p: &Path| p.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<u16>>();
    // The time the player waits counts from here: loading it and its bootstrap (its log, its
    // profiles) are part of it.
    let begun = std::time::Instant::now();
    // Its own folder and System32 only, as its stand-in loads it: never a library of the
    // program's folder or of the current directory.
    // SAFETY: a NUL-terminated full path; the library is kept for the whole run (its worker and
    // its hooks in the title live as long as the process).
    let module = unsafe {
        LoadLibraryExW(
            wide(core).as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    };
    if module.is_null() {
        // SAFETY: no other call in between.
        let code = unsafe { GetLastError() };
        tracing::warn!(path = %core.display(), error = code, "VISE did not load");
        return;
    }
    // SAFETY: lookups in the module just loaded; each is cast to the type the host declares.
    let (bootstrap, set_image, get_status) = unsafe {
        (
            GetProcAddress(module, c"vise_core_bootstrap".as_ptr().cast())
                .map(|f| std::mem::transmute::<_, Bootstrap>(f)),
            GetProcAddress(module, c"vise_core_set_game_image".as_ptr().cast())
                .map(|f| std::mem::transmute::<_, SetImage>(f)),
            GetProcAddress(module, c"vise_core_get_status".as_ptr().cast())
                .map(|f| std::mem::transmute::<_, GetStatus>(f)),
        )
    };
    let Some(bootstrap) = bootstrap else {
        tracing::warn!(path = %core.display(), "VISE not started: vise_core.dll has no vise_core_bootstrap");
        return;
    };
    if let Some(set_image) = set_image {
        // SAFETY: the mapped title, which stays mapped for the whole run; the host checks it
        // against its profiles before it uses it.
        unsafe { set_image(base as *const core::ffi::c_void, u64::from(size)) };
    }
    // SAFETY: a NUL-terminated folder path, read during the call.
    let started = unsafe { bootstrap(wide(root).as_ptr()) };
    if started != 1 {
        tracing::warn!(path = %root.display(), result = started, "VISE did not start (see vise.log in its folder)");
        return;
    }
    tracing::info!(path = %root.display(), base = %format_args!("{base:#x}"), hint = set_image.is_some(), "VISE started");
    let Some(get_status) = get_status else {
        return;
    };
    let status = || {
        let mut s = Status { size: std::mem::size_of::<Status>() as u32, ..Status::default() };
        // SAFETY: our own struct, its size given as the host asks.
        let ok = unsafe { get_status(&mut s) } != 0;
        ok.then_some(s)
    };
    let mut last;
    let outcome = loop {
        last = status();
        if let Some(end) = last.as_ref().and_then(|s| settled(s.state)) {
            break Some(end);
        }
        if begun.elapsed() >= WAIT {
            break None;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let ms = begun.elapsed().as_millis();
    let log = root.join("vise.log");
    let (loaded, failed, matched) = last.map_or((0, 0, 0), |s| (s.loaded_plugins, s.failed_plugins, s.matched_image_base));
    match outcome {
        Some(Settled::Active) => {
            tracing::info!(
                loaded,
                failed,
                matched = %format_args!("{matched:#x}"),
                same = matched == base as u64,
                ms,
                "VISE active: the title found and hooked, plugins loaded"
            );
        }
        Some(end) => {
            tracing::warn!(?end, ms, "VISE stopped before it was active (see {})", log.display());
        }
        None => {
            tracing::warn!(
                ms,
                "VISE still looking for the title after {} s: the title starts now and VISE goes on by itself \
                 (a build it has no profile for is never found; see {})",
                WAIT.as_secs(),
                log.display()
            );
        }
    }
}

/// Whether `path` is a link (a reparse point: symbolic link, junction).
fn is_link(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
}

/// The path of a module of that file name in the process, if there is one.
fn loaded_module(name: &str) -> Option<String> {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
    let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    // SAFETY: a lookup by a NUL-terminated name; nothing is loaded.
    let module = unsafe { GetModuleHandleW(wide.as_ptr()) };
    if module.is_null() {
        return None;
    }
    let mut buf = [0u16; 1024];
    // SAFETY: our own buffer and its length.
    let n = unsafe { GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) } as usize;
    Some(String::from_utf16_lossy(&buf[..n.min(buf.len())]))
}

/// The host's `xinput1_4.dll` stand-in, if it is in the process: an `xinput1_4.dll` that exports
/// `vise_xinput_proxy_marker` (Windows' own does not).
fn stand_in() -> Option<String> {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    let path = loaded_module("xinput1_4.dll")?;
    let wide: Vec<u16> = "xinput1_4.dll".encode_utf16().chain(Some(0)).collect();
    // SAFETY: lookups in a module of the process; nothing is loaded or called.
    let marked = unsafe {
        let module = GetModuleHandleW(wide.as_ptr());
        !module.is_null() && GetProcAddress(module, c"vise_xinput_proxy_marker".as_ptr().cast()).is_some()
    };
    marked.then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_mods_folder_with_the_host_is_the_one() {
        let dirs = [PathBuf::from(r"C:\c\mods"), PathBuf::from(r"C:\c\bin\mods"), PathBuf::from(r"C:\l\clancy\mods")];
        let there = |at: &'static [&'static str]| move |p: &Path| at.iter().any(|a| Path::new(a) == p);
        assert_eq!(find(&dirs, there(&[])), None);
        assert_eq!(
            find(&dirs, there(&[r"C:\c\bin\mods\vise\vise_core.dll", r"C:\l\clancy\mods\vise\vise_core.dll"])),
            Some((PathBuf::from(r"C:\c\bin\mods"), PathBuf::from(r"C:\c\bin\mods\vise\vise_core.dll")))
        );
        assert_eq!(
            find(&dirs, there(&[r"C:\l\clancy\mods\vise\vise_core.dll", r"C:\c\mods\vise\vise_core.dll"])),
            Some((PathBuf::from(r"C:\c\mods"), PathBuf::from(r"C:\c\mods\vise\vise_core.dll")))
        );
        // At the top of mods\, or turned off, it is not the host's folder.
        assert_eq!(find(&dirs, there(&[r"C:\c\mods\vise_core.dll", r"C:\c\mods\vise\vise_core.dll.off"])), None);
    }

    #[test]
    fn only_a_real_file_inside_the_mods_folder_is_loaded() {
        let mods = Path::new(r"\\?\C:\Games\Clancy\mods");
        assert_eq!(inside(mods, Path::new(r"\\?\C:\Games\Clancy\mods\vise\vise_core.dll"), false), Ok(()));
        assert_eq!(inside(mods, Path::new(r"\\?\c:\games\CLANCY\Mods\vise\vise_core.dll"), false), Ok(()), "case");
        for outside in [
            r"\\?\C:\Games\Clancy\mods2\vise\vise_core.dll",
            r"\\?\C:\Games\Clancy\vise\vise_core.dll",
            r"\\?\D:\elsewhere\vise_core.dll",
            r"\\?\C:\Games\Clancy\mods",
        ] {
            assert!(inside(mods, Path::new(outside), false).is_err(), "{outside}");
        }
        assert_eq!(
            inside(mods, Path::new(r"\\?\C:\Games\Clancy\mods\vise\vise_core.dll"), true),
            Err("its folder or vise_core.dll is a link")
        );
    }

    #[test]
    fn a_host_already_in_the_game_is_not_started_again() {
        assert_eq!(already_there(None, None), None);
        let core = already_there(Some(r"C:\g\bin\vise_core.dll".into()), Some(r"C:\g\bin\xinput1_4.dll".into()));
        assert_eq!(core.as_deref(), Some(r"vise_core.dll is already in the game (C:\g\bin\vise_core.dll)"));
        let stand_in = already_there(None, Some(r"C:\g\bin\xinput1_4.dll".into()));
        assert_eq!(stand_in.as_deref(), Some(r"its xinput1_4.dll is already in the game (C:\g\bin\xinput1_4.dll)"));
    }

    #[test]
    fn the_wait_ends_on_any_state_but_looking_for_the_title() {
        assert_eq!(settled(STATE_WAITING), None);
        assert_eq!(settled(STATE_ACTIVE), Some(Settled::Active));
        assert_eq!(settled(STATE_FAILED), Some(Settled::Failed));
        assert_eq!(settled(STATE_STOPPED), Some(Settled::Stopped));
        assert_eq!(settled(7), Some(Settled::Unknown(7)));
    }

    #[test]
    fn the_status_is_the_hosts_40_bytes() {
        assert_eq!(std::mem::size_of::<Status>(), 40);
        assert_eq!(std::mem::offset_of!(Status, matched_image_base), 16);
        assert_eq!(std::mem::offset_of!(Status, tick_count), 24);
    }
}
