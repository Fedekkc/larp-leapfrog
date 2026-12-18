//! [larp-leapfrog] What the fork adds to the launcher and is plain file work: the fork's
//! switches in `bin\clancy-fork.env` (read by the fork's `clancy.exe` at its start, only
//! `CLANCY_FORK_*`, see `apps/clancy/src/fork_env.rs`), whether `bin\clancy.exe` is the fork's,
//! and the saves' backups by hand (`data\<title>\saves_respaldo_<time>`). Nothing here deletes:
//! a restore moves the saves of now aside (a backup of its own) before it copies one in.

use std::path::{Path, PathBuf};

/// The file beside `clancy.exe` the fork's switches are read from.
pub const ENV_FILE: &str = "clancy-fork.env";

/// The fork's switches the launcher's Leapfrog page sets, with the value it writes when the
/// file has none: all off. The CPU/GPU overlap is on in the executable when the file does not
/// name it, and it crashed the card once (device removed, 11/12): [`ensure_explicit`] writes it
/// off before PLAY wherever the file does not say.
pub const SWITCHES: &[(&str, &str)] = &[
    ("CLANCY_FORK_OVERLAP", "0"),
    ("CLANCY_FORK_OVERLAP_MAX", "2"),
    ("CLANCY_FORK_VRAM", "0"),
    ("CLANCY_FORK_PRESSURE", "0"),
    ("CLANCY_FORK_PRESSURE_MAX", "3"),
    ("CLANCY_FORK_FG_PACE", "0"),
    ("CLANCY_FORK_SWAP_NATIVE", "0"),
    ("CLANCY_FORK_TEARING", "0"),
    // [2.3.0] The four leads' switches (FORK.md), all off: the defaults the executable has without them.
    ("CLANCY_FORK_SESSION_PROBE", "0"),
    ("CLANCY_FORK_PAUSE_CAP", "0"),
    // [2.8.0] HIGH by default in the executable (geometry and ray tracing read every frame); `low`
    // is upstream's.
    ("CLANCY_FORK_TILES_PRIO", "high"),
    ("CLANCY_FORK_STREAM_COLD", "0"),
    ("CLANCY_FORK_SHADER_OPT", "0"),
    ("CLANCY_FORK_REPLACE", "0"),
    // [2.4.0] H1 (docs/H1.md), all as upstream: the share of the budget copies may take, the
    // promotion of windows asked every frame, the card heaps not zeroed.
    ("CLANCY_FORK_PLACE_LIMIT", "80"),
    ("CLANCY_FORK_PROMOTE", "0"),
    ("CLANCY_FORK_HEAP_NOT_ZEROED", "0"),
    // [2.6.0] The budget guard (docs/GUARD.md): off; its margin under the DXGI budget.
    ("CLANCY_FORK_BUDGET_GUARD", "0"),
    ("CLANCY_FORK_BUDGET_GUARD_MARGIN_MB", "256"),
    // [2.7.0] The purge (docs/PURGE.md): off; its key; the automatic trigger off.
    ("CLANCY_FORK_PURGE", "0"),
    ("CLANCY_FORK_PURGE_KEY", "ctrl+f12"),
    ("CLANCY_FORK_PURGE_AUTO", "0"),
];

/// The one opt-in shader replacement of `shaders/replace-fork` the page's switch names
/// (`CLANCY_FORK_REPLACE`; docs/LEAD_SHADERS.md).
pub const REPLACE_HASH: &str = "48426bae580a080c";

/// The default of a switch ("" for a name the page does not know).
pub fn default_of(key: &str) -> &'static str {
    SWITCHES.iter().find(|(k, _)| *k == key).map_or("", |(_, v)| v)
}

/// `bin\clancy-fork.env` as lines, kept as they are (comments, the governor's numbers the
/// page does not show) but for the values the page changes.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ForkEnv {
    lines: Vec<String>,
    /// The file was there when read.
    pub exists: bool,
    /// Its lines ended in CR LF (the batch files write it so); LF otherwise.
    crlf: bool,
}

impl ForkEnv {
    pub fn parse(text: &str) -> ForkEnv {
        let crlf = text.contains("\r\n") || !text.contains('\n');
        let lines = text.lines().map(|l| l.trim_end_matches('\r').to_owned()).collect();
        ForkEnv { lines, exists: true, crlf }
    }

    pub fn load(path: &Path) -> ForkEnv {
        match std::fs::read_to_string(path) {
            Ok(t) => ForkEnv::parse(&t),
            Err(_) => ForkEnv { lines: Vec::new(), exists: false, crlf: true },
        }
    }

    /// The line index and value of the last line that names `key` (as `fork_env.rs` reads it:
    /// names in any case, `#` and `;` lines are comments).
    fn find(&self, key: &str) -> Option<(usize, String)> {
        let mut found = None;
        for (i, line) in self.lines.iter().enumerate() {
            let l = line.trim().trim_start_matches('\u{feff}');
            if l.is_empty() || l.starts_with('#') || l.starts_with(';') {
                continue;
            }
            if let Some((name, value)) = l.split_once('=')
                && name.trim().eq_ignore_ascii_case(key)
            {
                // The executable takes the first one it sees (it sets a name only once).
                if found.is_none() {
                    found = Some((i, value.trim().to_owned()));
                }
            }
        }
        found
    }

    /// The value the file gives `key`, else the page's default.
    pub fn get(&self, key: &str) -> String {
        self.find(key).map_or_else(|| default_of(key).to_owned(), |(_, v)| v)
    }

    /// Whether `key` is on (`1`; for the VRAM governor also `on`, `true`, `yes`, as it reads it).
    pub fn on(&self, key: &str) -> bool {
        let v = self.get(key);
        let v = v.trim();
        if key == "CLANCY_FORK_OVERLAP" {
            // Read as "anything but 0" by the executable (forkoverlap.rs).
            return v != "0";
        }
        v == "1" || (key == "CLANCY_FORK_VRAM" && (v.eq_ignore_ascii_case("on") || v.eq_ignore_ascii_case("true") || v.eq_ignore_ascii_case("yes")))
    }

    /// `key` set to `value`: in place where a line names it, else a line added at the end.
    pub fn set(&mut self, key: &str, value: &str) {
        match self.find(key) {
            Some((i, _)) => self.lines[i] = format!("{key}={value}"),
            None => {
                if self.lines.is_empty() {
                    self.lines.push("# Variables del fork (larp-leapfrog), leidas por clancy.exe al arrancar. Solo CLANCY_FORK_*.".to_owned());
                    self.lines.push("# Escrito por el launcher de larp-leapfrog (pagina Leapfrog); se puede editar a mano.".to_owned());
                }
                self.lines.push(format!("{key}={value}"));
            }
        }
    }

    pub fn set_on(&mut self, key: &str, on: bool) {
        self.set(key, if on { "1" } else { "0" });
    }

    pub fn text(&self) -> String {
        let eol = if self.crlf { "\r\n" } else { "\n" };
        let mut out = self.lines.join(eol);
        out.push_str(eol);
        out
    }

    /// Writes the file; the first time the launcher writes over one it did not make, that one is
    /// kept beside it as `clancy-fork.env.antes-del-launcher`.
    pub fn save(&mut self, path: &Path) -> std::io::Result<()> {
        if path.is_file() {
            let keep = path.with_file_name(format!("{ENV_FILE}.antes-del-launcher"));
            if !keep.exists() {
                std::fs::copy(path, &keep)?;
            }
        }
        std::fs::write(path, self.text())?;
        self.exists = true;
        Ok(())
    }
}

/// Before PLAY: the switches whose executable default differs from the page's (the overlap)
/// written into the file where it does not name them, so that what the page shows is what runs.
/// True when the file was written.
pub fn ensure_explicit(bin: &Path) -> std::io::Result<bool> {
    let path = bin.join(ENV_FILE);
    let mut env = ForkEnv::load(&path);
    if env.find("CLANCY_FORK_OVERLAP").is_some() {
        return Ok(false);
    }
    env.set("CLANCY_FORK_OVERLAP", default_of("CLANCY_FORK_OVERLAP"));
    env.save(&path)?;
    Ok(true)
}

// ---- the test game of 2.3.0 (docs/PLAN_PRUEBA_2.3.0.md) ----

/// Beside `clancy-fork.env` while the test game is on: the file as it was before (or a line that
/// says there was none) and the launcher's `extra` of before. Ending the test puts both back.
pub const TEST_BACKUP: &str = "clancy-fork.env.antes-de-prueba";
const TEST_NO_FILE: &str = "# larp-leapfrog: no habia clancy-fork.env antes de la prueba";
const TEST_EXTRA: &str = "# extra-antes = ";
const TEST_MARK: &str = "# prueba-2.3.0 tramo=";

/// The switches of the test game's stretch `tramo` (1 or 2): every switch of the page at its
/// default but these. Both stretches have the long-session probe; the pause cap is read once, when
/// the game starts (`forksesion.rs`), so it is already on in stretch 1 for the pause at its end (it
/// does nothing while a frame has 500 draws or more: play is not capped).
pub fn test_values(tramo: u8) -> Vec<(&'static str, &'static str)> {
    let mut v: Vec<(&'static str, &'static str)> = SWITCHES.to_vec();
    let mut put = |k: &str, val: &'static str| {
        if let Some(slot) = v.iter_mut().find(|(key, _)| *key == k) {
            slot.1 = val;
        }
    };
    put("CLANCY_FORK_SESSION_PROBE", "1");
    if tramo == 1 {
        put("CLANCY_FORK_PAUSE_CAP", "30");
    } else {
        put("CLANCY_FORK_TILES_PRIO", "high");
        put("CLANCY_FORK_STREAM_COLD", "1");
    }
    v
}

/// The stretch of the test game on now (`None`: no test game: no backup beside the file).
pub fn test_stretch(bin: &Path) -> Option<u8> {
    if !bin.join(TEST_BACKUP).is_file() {
        return None;
    }
    let env = ForkEnv::load(&bin.join(ENV_FILE));
    let n = env.lines.iter().find_map(|l| l.strip_prefix(TEST_MARK).and_then(|n| n.trim().parse::<u8>().ok()));
    Some(n.unwrap_or(1))
}

/// Puts the test game's stretch `tramo` in `bin\clancy-fork.env`: the file of before (and `extra`)
/// kept in [`TEST_BACKUP`] the first time, then a file with only the stretch's switches (no other
/// line of the fork's: nothing else on). The `extra` to use: `CLANCY_CARD_TIMES=1` added.
pub fn test_apply(bin: &Path, tramo: u8, extra: &str) -> std::io::Result<String> {
    let path = bin.join(ENV_FILE);
    let backup = bin.join(TEST_BACKUP);
    if !backup.exists() {
        let before = std::fs::read_to_string(&path).unwrap_or_else(|_| format!("{TEST_NO_FILE}\r\n"));
        std::fs::write(&backup, format!("{TEST_EXTRA}{}\r\n{before}", extra.replace(['\r', '\n'], " ")))?;
    }
    let mut env = ForkEnv { lines: Vec::new(), exists: path.is_file(), crlf: true };
    env.lines.push("# Partida de prueba completa de larp-leapfrog 2.3.0 (docs/PLAN_PRUEBA_2.3.0.md), escrita por el launcher.".to_owned());
    env.lines.push(format!("# El archivo de antes esta en {TEST_BACKUP}: \"Terminar la prueba\" lo vuelve a poner."));
    env.lines.push(format!("{TEST_MARK}{tramo}"));
    for (k, v) in test_values(tramo) {
        env.lines.push(format!("{k}={v}"));
    }
    std::fs::write(&path, env.text())?;
    Ok(crate::medicion::extra_set(extra, "CLANCY_CARD_TIMES", Some("1")))
}

/// Ends the test game: the file of before put back (or taken away, when there was none) and the
/// backup removed. The `extra` of before; `None` when no test game was on.
pub fn test_end(bin: &Path) -> std::io::Result<Option<String>> {
    let path = bin.join(ENV_FILE);
    let backup = bin.join(TEST_BACKUP);
    let Ok(text) = std::fs::read_to_string(&backup) else { return Ok(None) };
    let (extra, rest) = match text.strip_prefix(TEST_EXTRA) {
        Some(t) => {
            let (first, rest) = t.split_once('\n').unwrap_or((t, ""));
            (first.trim_end_matches('\r').trim().to_owned(), rest)
        }
        None => (String::new(), text.as_str()),
    };
    if rest.trim() == TEST_NO_FILE {
        if path.is_file() {
            std::fs::remove_file(&path)?;
        }
    } else {
        std::fs::write(&path, rest)?;
    }
    std::fs::remove_file(&backup)?;
    Ok(Some(extra))
}

/// Whether `exe` is the fork's `clancy.exe` (it names `CLANCY_FORK_OVERLAP`); `None` when it
/// cannot be read. Reads the whole file (tens of MB): call it off the window's thread.
pub fn is_fork_exe(exe: &Path) -> Option<bool> {
    let bytes = std::fs::read(exe).ok()?;
    let needle = b"CLANCY_FORK_OVERLAP";
    Some(bytes.windows(needle.len()).any(|w| w == needle))
}

// ---- saves ----

/// The title the saves are under when the game folder does not say (the game's own id).
pub const DEFAULT_TITLE: &str = "7952987A";

/// The title's data folder (`<home>\data\<title>`).
pub fn title_dir(home: &Path, title: Option<&str>) -> PathBuf {
    home.join("data").join(title.unwrap_or(DEFAULT_TITLE))
}

/// A folder name under `parent` that is not taken: `name`, else `name-2`, `name-3`...
fn free_name(parent: &Path, name: &str) -> PathBuf {
    let first = parent.join(name);
    if !first.exists() {
        return first;
    }
    (2..10_000).map(|n| parent.join(format!("{name}-{n}"))).find(|p| !p.exists()).unwrap_or(first)
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<u64> {
    std::fs::create_dir_all(to)?;
    let mut n = 0;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let path = e.path();
        if path.is_dir() {
            n += copy_tree(&path, &to.join(e.file_name()))?;
        } else {
            std::fs::copy(&path, to.join(e.file_name()))?;
            n += 1;
        }
    }
    Ok(n)
}

/// `<title>\saves` copied to `<title>\saves_respaldo_<stamp><suffix>`; the folder made, or
/// `None` when there are no saves.
pub fn backup_saves(title: &Path, stamp: &str, suffix: &str) -> std::io::Result<Option<PathBuf>> {
    let saves = title.join("saves");
    if !saves.is_dir() {
        return Ok(None);
    }
    let to = free_name(title, &format!("saves_respaldo_{stamp}{suffix}"));
    copy_tree(&saves, &to)?;
    Ok(Some(to))
}

/// The folders beside `saves` a restore can take (`saves_*`: this launcher's backups and the
/// ones made by hand), newest first: (name, path, files).
pub fn backups(title: &Path) -> Vec<(String, PathBuf, u64)> {
    fn count(d: &Path) -> u64 {
        std::fs::read_dir(d).map_or(0, |r| {
            r.flatten().map(|e| if e.path().is_dir() { count(&e.path()) } else { 1 }).sum()
        })
    }
    let mut out: Vec<(String, PathBuf, u64, std::time::SystemTime)> = std::fs::read_dir(title)
        .map(|r| {
            r.flatten()
                .filter(|e| e.path().is_dir())
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    name.starts_with("saves_").then(|| {
                        let when = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
                        (name, e.path(), count(&e.path()), when)
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort_by(|a, b| b.3.cmp(&a.3).then_with(|| b.0.cmp(&a.0)));
    out.into_iter().map(|(n, p, c, _)| (n, p, c)).collect()
}

/// The saves of `backup` put in `<title>\saves`. The saves there now are first moved aside to
/// `saves_respaldo_<stamp>-antes-de-restaurar` (nothing is deleted); if the copy fails, they
/// are moved back and what was copied stays as `saves_restauracion_fallida_<stamp>`. The folder
/// the saves of before went to (`None`: there were none).
pub fn restore_saves(title: &Path, backup: &Path, stamp: &str) -> std::io::Result<Option<PathBuf>> {
    use std::io::{Error, ErrorKind};
    if !backup.is_dir() {
        return Err(Error::new(ErrorKind::NotFound, format!("{} no existe", backup.display())));
    }
    let saves = title.join("saves");
    if backup == saves {
        return Err(Error::new(ErrorKind::InvalidInput, "el respaldo es la carpeta saves misma"));
    }
    let aside = if saves.exists() {
        let to = free_name(title, &format!("saves_respaldo_{stamp}-antes-de-restaurar"));
        std::fs::rename(&saves, &to)?;
        Some(to)
    } else {
        None
    };
    if let Err(e) = copy_tree(backup, &saves) {
        let failed = free_name(title, &format!("saves_restauracion_fallida_{stamp}"));
        let _ = std::fs::rename(&saves, failed);
        if let Some(a) = &aside {
            let _ = std::fs::rename(a, &saves);
        }
        return Err(e);
    }
    Ok(aside)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("leapfrog-launcher-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_test_game_puts_its_switches_and_then_the_file_of_before_back() {
        let d = scratch("prueba");
        let env = d.join(ENV_FILE);
        std::fs::write(&env, "# mio\nCLANCY_FORK_LIBERADOR=1\n").unwrap();
        assert_eq!(test_stretch(&d), None);
        let extra = test_apply(&d, 1, "CLANCY_X=1").unwrap();
        assert_eq!(extra, "CLANCY_X=1;CLANCY_CARD_TIMES=1");
        assert_eq!(test_stretch(&d), Some(1));
        let e = ForkEnv::load(&env);
        assert!(e.on("CLANCY_FORK_SESSION_PROBE"));
        assert_eq!(e.get("CLANCY_FORK_PAUSE_CAP"), "30");
        assert_eq!(e.get("CLANCY_FORK_TILES_PRIO"), "high");
        assert_eq!(e.get("CLANCY_FORK_LIBERADOR"), "");
        assert_eq!(e.get("CLANCY_FORK_OVERLAP"), "0");
        test_apply(&d, 2, &extra).unwrap();
        assert_eq!(test_stretch(&d), Some(2));
        let e = ForkEnv::load(&env);
        assert_eq!(e.get("CLANCY_FORK_TILES_PRIO"), "high");
        assert!(e.on("CLANCY_FORK_STREAM_COLD"));
        assert_eq!(e.get("CLANCY_FORK_PAUSE_CAP"), "0");
        assert_eq!(test_end(&d).unwrap().as_deref(), Some("CLANCY_X=1"));
        assert_eq!(std::fs::read_to_string(&env).unwrap(), "# mio\nCLANCY_FORK_LIBERADOR=1\n");
        assert_eq!(test_stretch(&d), None);
        assert_eq!(test_end(&d).unwrap(), None);
        // No file before: none after.
        std::fs::remove_file(&env).unwrap();
        test_apply(&d, 1, "").unwrap();
        assert!(env.is_file());
        assert_eq!(test_end(&d).unwrap().as_deref(), Some(""));
        assert!(!env.exists());
    }

    #[test]
    fn env_keeps_its_lines_and_changes_only_values() {
        let text = "# c\r\nCLANCY_FORK_VRAM=1\r\nCLANCY_FORK_VRAM_MARGIN_MB=300\r\nclancy_fork_overlap = 0\r\n";
        let mut e = ForkEnv::parse(text);
        assert!(e.on("CLANCY_FORK_VRAM"));
        assert!(!e.on("CLANCY_FORK_OVERLAP"));
        assert_eq!(e.get("CLANCY_FORK_OVERLAP_MAX"), "2");
        assert!(!e.on("CLANCY_FORK_PRESSURE"));
        e.set_on("CLANCY_FORK_OVERLAP", true);
        e.set("CLANCY_FORK_PRESSURE_MAX", "2");
        assert_eq!(e.text(), "# c\r\nCLANCY_FORK_VRAM=1\r\nCLANCY_FORK_VRAM_MARGIN_MB=300\r\nCLANCY_FORK_OVERLAP=1\r\nCLANCY_FORK_PRESSURE_MAX=2\r\n");
        let none = ForkEnv::load(Path::new("/no/such/clancy-fork.env"));
        assert!(!none.exists && !none.on("CLANCY_FORK_OVERLAP") && !none.on("CLANCY_FORK_TEARING"));
        let lf = ForkEnv::parse("CLANCY_FORK_TEARING=1\n");
        assert!(lf.on("CLANCY_FORK_TEARING") && lf.text() == "CLANCY_FORK_TEARING=1\n");
    }

    #[test]
    fn env_save_keeps_the_first_file() {
        let d = scratch("env");
        let p = d.join(ENV_FILE);
        std::fs::write(&p, "CLANCY_FORK_VRAM=1\r\n").unwrap();
        let mut e = ForkEnv::load(&p);
        e.set_on("CLANCY_FORK_VRAM", false);
        e.save(&p).unwrap();
        e.set_on("CLANCY_FORK_VRAM", true);
        e.save(&p).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("clancy-fork.env.antes-del-launcher")).unwrap(), "CLANCY_FORK_VRAM=1\r\n");
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "CLANCY_FORK_VRAM=1\r\n");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_overlap_is_written_off_where_the_file_does_not_say() {
        let d = scratch("explicit");
        assert!(ensure_explicit(&d).unwrap());
        assert_eq!(std::fs::read_to_string(d.join(ENV_FILE)).unwrap().lines().last(), Some("CLANCY_FORK_OVERLAP=0"));
        assert!(!ensure_explicit(&d).unwrap());
        std::fs::write(d.join(ENV_FILE), "CLANCY_FORK_OVERLAP=1\r\n").unwrap();
        assert!(!ensure_explicit(&d).unwrap());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn saves_backup_and_restore_never_delete() {
        let d = scratch("saves");
        let t = title_dir(&d, Some("7952987A"));
        assert_eq!(backup_saves(&t, "x", "").unwrap(), None);
        std::fs::create_dir_all(t.join("saves").join("u")).unwrap();
        std::fs::write(t.join("saves").join("u").join("a.bin"), b"one").unwrap();
        let b1 = backup_saves(&t, "20261211-1000", "").unwrap().unwrap();
        assert!(b1.ends_with("saves_respaldo_20261211-1000"));
        let b1again = backup_saves(&t, "20261211-1000", "").unwrap().unwrap();
        assert!(b1again.ends_with("saves_respaldo_20261211-1000-2"));
        std::fs::write(t.join("saves").join("u").join("a.bin"), b"two").unwrap();
        std::fs::write(t.join("saves").join("new.bin"), b"n").unwrap();
        let aside = restore_saves(&t, &b1, "20261211-1100").unwrap().unwrap();
        assert_eq!(std::fs::read(t.join("saves").join("u").join("a.bin")).unwrap(), b"one");
        assert!(!t.join("saves").join("new.bin").exists());
        assert_eq!(std::fs::read(aside.join("new.bin")).unwrap(), b"n");
        assert_eq!(std::fs::read(aside.join("u").join("a.bin")).unwrap(), b"two");
        assert!(b1.join("u").join("a.bin").is_file());
        let names: Vec<String> = backups(&t).into_iter().map(|b| b.0).collect();
        assert_eq!(names.len(), 3);
        assert!(names.iter().all(|n| n.starts_with("saves_")));
        let _ = std::fs::remove_dir_all(&d);
    }
}
