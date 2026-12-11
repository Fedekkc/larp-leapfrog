//! [fork] Variables for the fork's switches from a file beside `clancy.exe`
//! (`clancy-fork.env`): the Clancy launcher passes on only the `CLANCY_*` variables it sets
//! itself (its own are removed, `clancy-launcher` `play.rs` `start`) plus its `extra` setting,
//! so the fork's switches come from this file when the game is started from the launcher.
//!
//! One `NAME=VALUE` a line; `#` or `;` starts a comment line. Only `CLANCY_FORK_*` names are
//! taken (and `CLANCY_AB`, the A/B phases of `clancy-gpu` `ab.rs`), and only where the
//! environment does not already have them (the launcher's `extra` or a command prompt's `set`
//! win). No file: nothing changes.

/// Reads the file and sets its variables; what was set, for the log once logging is up.
/// Call first in `main`, before any thread starts.
pub fn load() -> Vec<String> {
    let Some(path) = std::env::current_exe().ok().map(|exe| exe.with_file_name("clancy-fork.env")) else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let mut set = Vec::new();
    for line in text.lines() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let Some((name, value)) = line.split_once('=') else { continue };
        let (name, value) = (name.trim().to_ascii_uppercase(), value.trim());
        let ok = (name == "CLANCY_AB" || (name.len() > 12 && name.starts_with("CLANCY_FORK_")))
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        if !ok || std::env::var_os(&name).is_some() {
            continue;
        }
        // SAFETY: called first in `main`, before any other thread of the process starts.
        unsafe { std::env::set_var(&name, value) };
        set.push(format!("{name}={value}"));
    }
    set
}
