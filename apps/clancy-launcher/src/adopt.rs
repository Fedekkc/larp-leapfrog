//! [larp-leapfrog] The fork installed over a folder of Clancy (the launcher opened in one: its
//! `bin\clancy.exe` is not the fork's, or there is no `LEAPFROG_VERSION`), and back.
//!
//! From a release of github.com/Fedekkc/larp-leapfrog (the newest, test builds too where the
//! test channel is chosen or there is no release yet), or from a zip downloaded by hand: a
//! release's `larp-leapfrog-<v>.zip`, or GitHub Actions' artifact zip, which holds that zip and
//! its `.sha256`. Before anything is written, what the fork replaces is copied to
//! `backups\clancy-<VERSION>-<date>\`; `data`, `cache`, `logs`, the DLLs and the ini files are
//! never touched (Clancy's `launcher.ini` gets only `update_check = off`, so that Clancy's
//! launcher does not install Clancy over the fork). "Back to Clancy" puts the newest of those
//! backups back, the fork's files set aside in `backups\leapfrog-<v>-<date>\`: nothing is deleted.

use std::path::{Path, PathBuf};

use crate::paths::{FORK_VERSION_FILE, INI, LAUNCHER_EXE, Root};
use crate::update::{self, Progress, Release};

/// Clancy's own launcher, beside which the fork's is opened.
pub const CLANCY_LAUNCHER: &str = "Clancy Launcher.exe";
/// Clancy's launcher's settings (its `update_check`).
pub const CLANCY_INI: &str = "launcher.ini";
/// The folder of the backups (the saves' automatic ones are there too, as `saves-*`).
pub const BACKUPS: &str = "backups";
/// A backup of Clancy's files: `clancy-<VERSION>-<yyyyMMdd-HHmmss>`.
const CLANCY_PREFIX: &str = "clancy-";
/// The file in a backup that lists what it holds, and what `update_check` Clancy's ini had.
pub const MANIFEST: &str = "LEAPFROG_RESPALDO.txt";
/// Clancy's files the fork replaces, named (with any file of the zip the folder already has).
const NAMED: &[&str] = &["bin/clancy.exe", "VERSION", CLANCY_LAUNCHER, "Clancy.cmd"];
/// Never backed up nor restored: the player's things, the DLLs fetched by the launcher, the ini
/// files, the fork's own launcher and marker.
const NEVER: &[&str] = &[
    "data",
    "cache",
    "logs",
    BACKUPS,
    "bin/D3D12",
    "bin/fsr",
    "bin/dlss",
    "bin/xess",
    "bin/sdl",
    "bin/streamline",
    CLANCY_INI,
    INI,
    LAUNCHER_EXE,
    FORK_VERSION_FILE,
];
const SHADERS: &str = "bin/shader-replace";

/// A path of `rel` (`/`-separated) under `dir`.
fn under(dir: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(dir.to_path_buf(), |p, part| p.join(part))
}

fn never(rel: &str) -> bool {
    let low = rel.to_ascii_lowercase();
    NEVER.iter().any(|n| {
        let n = n.to_ascii_lowercase();
        low == n || low.starts_with(&format!("{n}/"))
    })
}

/// Every file under `dir`, as `/`-separated paths relative to it, sorted.
fn files_of(dir: &Path) -> Vec<String> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let rel = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
            match e.file_type() {
                Ok(t) if t.is_dir() => walk(&e.path(), &rel, out),
                Ok(t) if t.is_file() => out.push(rel),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, "", &mut out);
    out.sort();
    out
}

fn copy_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(from, to).map(|_| ())
}

/// A folder name under `parent` that is not taken: `name`, else `name-2`, `name-3`...
fn free(parent: &Path, name: &str) -> PathBuf {
    let first = parent.join(name);
    if !first.exists() {
        return first;
    }
    (2..10_000).map(|n| parent.join(format!("{name}-{n}"))).find(|p| !p.exists()).unwrap_or(first)
}

// ---- where the fork comes from ----

/// The release to install into a folder of Clancy, of the tags of the releases' list: the
/// newest by [`update::order_of`]; a release before test builds unless `tests`, test builds only
/// where there is no release. `None`: nothing published yet.
pub fn pick_release(tags: &[String], tests: bool) -> Option<Release> {
    let all: Vec<Release> = tags.iter().filter_map(|t| update::release_of_tag(t)).collect();
    let newest = |only_releases: bool| all.iter().filter(|r| !only_releases || !r.is_test()).max_by_key(|r| r.order).cloned();
    if tests { newest(false) } else { newest(true).or_else(|| newest(false)) }
}

/// The release of github.com/Fedekkc/larp-leapfrog to install (`Ok(None)`: none published yet).
pub fn latest_release(tests: bool) -> anyhow::Result<Option<Release>> {
    let json = clancy_net::text(crate::paths::RELEASES_API)?;
    Ok(pick_release(&update::tags_in_json(&json), tests))
}

/// The folder Windows downloads to (`%USERPROFILE%\Downloads`).
pub fn downloads() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Downloads")).filter(|d| d.is_dir())
}

/// The newest `larp-leapfrog-*.zip` in `dir` (a release's, or GitHub Actions' artifact).
pub fn newest_zip(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
            n.starts_with("larp-leapfrog-") && n.ends_with(".zip") && e.file_type().is_ok_and(|t| t.is_file())
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .max_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)))
        .map(|(_, p)| p)
}

/// Whether a zip's SHA-256 was checked against its `.sha256`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hash {
    Checked,
    /// No `.sha256` beside it: the player is asked before it is installed.
    Missing,
}

/// A release unzipped and checked, ready to be installed.
#[derive(Clone, Debug)]
pub struct Prepared {
    /// The work folder (deleted once installed or declined).
    pub work: PathBuf,
    /// The release's files.
    pub x: PathBuf,
    pub version: String,
    pub hash: Hash,
    /// Where it came from (shown): the zip's path or the release's tag.
    pub from: String,
}

impl Prepared {
    pub fn discard(&self) {
        let _ = std::fs::remove_dir_all(&self.work);
    }
}

fn work_dir(name: &str) -> anyhow::Result<PathBuf> {
    let work = std::env::temp_dir().join(format!("leapfrog-adopt-{name}"));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work)?;
    Ok(work)
}

fn say(progress: &Progress, s: impl Into<String>) {
    if let Ok(mut p) = progress.lock() {
        *p = s.into();
    }
}

/// `release` downloaded, its SHA-256 checked, unzipped and checked (its `LEAPFROG_VERSION` the tag's).
pub fn prepare_release(release: &Release, progress: &Progress) -> anyhow::Result<Prepared> {
    let work = work_dir(&release.version_text())?;
    let result = (|| {
        let zip = work.join(release.name());
        clancy_net::download(&release.zip_url(), &zip, |done, total| {
            say(
                progress,
                match total {
                    Some(t) if t > 0 => format!("{} / {} MB", done >> 20, t >> 20),
                    _ => format!("{} MB", done >> 20),
                },
            );
        })?;
        let sum = clancy_net::text(&format!("{}.sha256", release.zip_url()))?;
        update::check_hash(&zip, &sum)?;
        say(progress, "unzip");
        let x = work.join("x");
        clancy_net::unzip(&zip, &x, &[])?;
        let version = update::release_in(&x, &release.version_text())?;
        Ok(Prepared { work: work.clone(), x, version, hash: Hash::Checked, from: release.tag.clone() })
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&work);
    }
    result
}

/// What an unzipped zip holds: a release's files (`bin\clancy.exe` at its root), or GitHub
/// Actions' artifact (a `larp-leapfrog-*.zip`, and maybe its `.sha256`).
#[derive(Debug, PartialEq, Eq)]
pub enum Holds {
    Release,
    Artifact { zip: PathBuf, sum: Option<PathBuf> },
    Nothing,
}

pub fn holds(dir: &Path) -> Holds {
    if dir.join("bin").join("clancy.exe").is_file() {
        return Holds::Release;
    }
    let Some(zip) = newest_zip(dir) else { return Holds::Nothing };
    let sum = sum_beside(&zip);
    Holds::Artifact { zip, sum }
}

/// The `.sha256` of a zip beside it (`x.zip.sha256`), if there is one.
pub fn sum_beside(zip: &Path) -> Option<PathBuf> {
    let mut s = zip.as_os_str().to_owned();
    s.push(".sha256");
    Some(PathBuf::from(s)).filter(|p| p.is_file())
}

fn checked(zip: &Path, sum: Option<&Path>) -> anyhow::Result<Hash> {
    match sum {
        Some(s) => {
            let text = std::fs::read_to_string(s)?;
            update::check_hash(zip, &text)?;
            Ok(Hash::Checked)
        }
        None => Ok(Hash::Missing),
    }
}

/// A zip downloaded by hand unzipped and checked: a release's zip (its `.sha256` beside it, if
/// there), or GitHub Actions' artifact (the zip inside, by the `.sha256` inside). There is no tag:
/// its `LEAPFROG_VERSION` must be its own `VERSION`.
pub fn prepare_zip(zip: &Path, progress: &Progress) -> anyhow::Result<Prepared> {
    let work = work_dir("zip")?;
    let result = (|| {
        say(progress, "unzip");
        let a = work.join("a");
        clancy_net::unzip(zip, &a, &[])?;
        let (x, hash) = match holds(&a) {
            Holds::Release => {
                let hash = checked(zip, sum_beside(zip).as_deref())?;
                (a, hash)
            }
            Holds::Artifact { zip: inner, sum } => {
                let hash = checked(&inner, sum.as_deref())?;
                let x = work.join("x");
                clancy_net::unzip(&inner, &x, &[])?;
                (x, hash)
            }
            Holds::Nothing => anyhow::bail!("{} is not a larp-leapfrog zip (no bin\\clancy.exe, no larp-leapfrog-*.zip inside)", zip.display()),
        };
        let own = update::first_line(&x.join("VERSION")).unwrap_or_default();
        let version = update::release_in(&x, &own)?;
        Ok(Prepared { work: work.clone(), x, version, hash, from: zip.display().to_string() })
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&work);
    }
    result
}

// ---- the backup, the install, and back ----

/// `text` (an ini of `key = value` lines) with `key` set to `value`: its line replaced, or one
/// added at the end; the other lines and the line ends as they were.
pub fn set_ini(text: &str, key: &str, value: &str) -> String {
    // Windows' line end, unless the file has only `\n` ones.
    let nl = if text.contains('\n') && !text.contains("\r\n") { "\n" } else { "\r\n" };
    let mut out = String::with_capacity(text.len() + 32);
    let mut found = false;
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        let is_key = body.split_once('=').is_some_and(|(k, _)| k.trim().trim_start_matches('\u{feff}') == key);
        if is_key && !found {
            found = true;
            out.push_str(&format!("{key} = {value}"));
            out.push_str(&line[body.len()..]);
        } else {
            out.push_str(line);
        }
    }
    if !found {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(nl);
        }
        out.push_str(&format!("{key} = {value}{nl}"));
    }
    out
}

/// The value of `key` in an ini's text, if it names it.
pub fn ini_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|l| l.split_once('=').filter(|(k, _)| k.trim().trim_start_matches('\u{feff}') == key).map(|(_, v)| v.trim().to_owned()))
}

/// What a backup holds: its files (`/`-separated) and Clancy's `update_check` before the fork.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Manifest {
    pub files: Vec<String>,
    pub update_check: Option<String>,
}

impl Manifest {
    fn text(&self) -> String {
        let mut out = String::from("# larp-leapfrog: what the fork replaced in this folder of Clancy (\"Volver a Clancy\" puts it back)\r\n");
        if let Some(u) = &self.update_check {
            out.push_str(&format!("update_check = {u}\r\n"));
        }
        for f in &self.files {
            out.push_str(&format!("file = {f}\r\n"));
        }
        out
    }

    fn parse(text: &str) -> Manifest {
        let mut m = Manifest::default();
        for line in text.lines() {
            match line.split_once(" = ") {
                Some(("file", f)) => m.files.push(f.trim().to_owned()),
                Some(("update_check", v)) => m.update_check = Some(v.trim().to_owned()),
                _ => {}
            }
        }
        m
    }

    pub fn load(backup: &Path) -> Option<Manifest> {
        std::fs::read_to_string(backup.join(MANIFEST)).ok().map(|t| Manifest::parse(&t))
    }
}

/// Clancy's files that the release `x` replaces in `dir`, copied to
/// `dir\backups\clancy-<VERSION>-<stamp>\` (with a [`MANIFEST`]); that folder. The files named
/// ([`NAMED`]), the whole `bin\shader-replace`, and any other file of the zip the folder has;
/// never what [`NEVER`] names.
pub fn backup_clancy(dir: &Path, x: &Path, stamp: &str) -> anyhow::Result<PathBuf> {
    use anyhow::Context;
    let version = update::first_line(&dir.join("VERSION")).unwrap_or_else(|| "sin-version".to_owned());
    let version: String = version.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' { c } else { '_' }).collect();
    let backups = dir.join(BACKUPS);
    let dest = free(&backups, &format!("{CLANCY_PREFIX}{version}-{stamp}"));
    let mut files: Vec<String> = NAMED.iter().map(|s| (*s).to_owned()).collect();
    files.extend(files_of(x));
    files.extend(files_of(&under(dir, SHADERS)).into_iter().map(|f| format!("{SHADERS}/{f}")));
    files.retain(|f| !never(f) && under(dir, f).is_file());
    files.sort();
    files.dedup();
    std::fs::create_dir_all(&dest).with_context(|| format!("creating {}", dest.display()))?;
    for f in &files {
        copy_file(&under(dir, f), &under(&dest, f)).with_context(|| format!("backing up {f}"))?;
    }
    let manifest = Manifest { files, update_check: None };
    std::fs::write(dest.join(MANIFEST), manifest.text())?;
    Ok(dest)
}

/// Clancy's launcher kept from updating (it would install Clancy over the fork): where it is in
/// `dir`, its `launcher.ini` copied into `backup` and given `update_check = off` (made where
/// there was none), the value before kept in the backup's manifest. Whether it was there.
pub fn block_clancy_updates(dir: &Path, backup: &Path) -> anyhow::Result<bool> {
    if !dir.join(CLANCY_LAUNCHER).is_file() {
        return Ok(false);
    }
    let ini = dir.join(CLANCY_INI);
    let text = std::fs::read_to_string(&ini).unwrap_or_default();
    if ini.is_file() {
        std::fs::copy(&ini, backup.join(CLANCY_INI))?;
    }
    let before = ini_value(&text, "update_check").unwrap_or_else(|| "on".to_owned());
    let mut m = Manifest::load(backup).unwrap_or_default();
    m.update_check = Some(before);
    std::fs::write(backup.join(MANIFEST), m.text())?;
    std::fs::write(&ini, set_ini(&text, "update_check", "off"))?;
    Ok(true)
}

/// What the install did.
#[derive(Clone, Debug)]
pub struct Installed {
    pub version: String,
    pub backup: PathBuf,
    /// Clancy's launcher is there and its updates were turned off.
    pub blocked: bool,
}

/// The fork installed over this folder of Clancy: the backup, the release copied over (as an
/// update is), `LEAPFROG_VERSION`, Clancy's updates off. The game must be closed.
pub fn install(root: &Root, p: &Prepared, stamp: &str, progress: &Progress) -> anyhow::Result<Installed> {
    use anyhow::bail;
    if !root.packaged {
        bail!("this is no release folder (no bin\\clancy.exe beside the launcher)");
    }
    if crate::paths::game_running() {
        bail!("close the game first");
    }
    say(progress, "backup");
    let backup = backup_clancy(&root.dir, &p.x, stamp)?;
    say(progress, "copy");
    update::copy_over(&root.dir, &p.x)?;
    std::fs::write(root.dir.join(FORK_VERSION_FILE), format!("{}\r\n", p.version))?;
    let blocked = block_clancy_updates(&root.dir, &backup)?;
    Ok(Installed { version: p.version.clone(), backup, blocked })
}

/// The backups of Clancy's files in `dir` (`backups\clancy-*` with a manifest), the newest last
/// (by the date in the name: `clancy-<version>-<yyyyMMdd-HHmmss>[-n]`).
pub fn clancy_backups(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir.join(BACKUPS)) else { return Vec::new() };
    let mut found: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(CLANCY_PREFIX) && e.path().join(MANIFEST).is_file())
        .map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            (stamp_of(&name), e.path())
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, p)| p).collect()
}

/// The date of a backup's name (`20261211-201500`, then its `-n`), for the order.
fn stamp_of(name: &str) -> String {
    let parts: Vec<&str> = name.split('-').collect();
    let at = parts.windows(2).position(|w| w[0].len() == 8 && w[1].len() == 6 && w.iter().all(|p| p.bytes().all(|b| b.is_ascii_digit())));
    match at {
        Some(i) => {
            let n: u32 = parts.get(i + 2).and_then(|n| n.parse().ok()).unwrap_or(1);
            format!("{}-{}-{n:05}", parts[i], parts[i + 1])
        }
        None => String::new(),
    }
}

/// What going back did.
#[derive(Clone, Debug)]
pub struct Restored {
    /// The backup of Clancy put back.
    pub from: PathBuf,
    /// Where the fork's files went.
    pub fork: PathBuf,
}

/// Back to Clancy: the newest backup of Clancy's files put back over `dir`. The fork's files it
/// replaces (and its `bin\shader-replace`, its `LEAPFROG_VERSION`) go first to
/// `backups\leapfrog-<v>-<stamp>\`; Clancy's `update_check` as it was. Nothing is deleted.
pub fn restore(dir: &Path, stamp: &str) -> anyhow::Result<Restored> {
    use anyhow::{Context, bail};
    let Some(from) = clancy_backups(dir).pop() else { bail!("no backup of Clancy in {}", dir.join(BACKUPS).display()) };
    let m = Manifest::load(&from).unwrap_or_default();
    let fork_v = update::first_line(&dir.join(FORK_VERSION_FILE)).unwrap_or_else(|| "sin-version".to_owned());
    let fork_v: String = fork_v.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' { c } else { '_' }).collect();
    let fork = free(&dir.join(BACKUPS), &format!("leapfrog-{fork_v}-{stamp}"));
    std::fs::create_dir_all(&fork)?;
    // The fork's files set aside: a copy of each one Clancy's backup replaces; the replacement
    // shaders and the marker moved.
    let mut kept = Vec::new();
    for f in m.files.iter().filter(|f| !f.starts_with(&format!("{SHADERS}/")) && !never(f)) {
        let now = under(dir, f);
        if now.is_file() {
            copy_file(&now, &under(&fork, f)).with_context(|| format!("setting aside {f}"))?;
            kept.push(f.clone());
        }
    }
    let shaders = under(dir, SHADERS);
    if shaders.is_dir() && m.files.iter().any(|f| f.starts_with(&format!("{SHADERS}/"))) {
        let to = under(&fork, SHADERS);
        std::fs::create_dir_all(to.parent().unwrap_or(&fork))?;
        std::fs::rename(&shaders, &to).context("setting aside bin\\shader-replace")?;
        kept.extend(files_of(&to).into_iter().map(|f| format!("{SHADERS}/{f}")));
    }
    let marker = dir.join(FORK_VERSION_FILE);
    if marker.is_file() {
        std::fs::rename(&marker, fork.join(FORK_VERSION_FILE)).context("setting aside LEAPFROG_VERSION")?;
    }
    std::fs::write(fork.join(MANIFEST), Manifest { files: kept, update_check: None }.text())?;
    // Clancy's files back.
    for f in m.files.iter().filter(|f| !never(f)) {
        let src = under(&from, f);
        if src.is_file() {
            copy_file(&src, &under(dir, f)).with_context(|| format!("putting back {f}"))?;
        }
    }
    // Clancy's update check as it was.
    let ini = dir.join(CLANCY_INI);
    if let Some(before) = &m.update_check
        && ini.is_file()
    {
        let text = std::fs::read_to_string(&ini)?;
        std::fs::write(&ini, set_ini(&text, "update_check", before))?;
    }
    Ok(Restored { from, fork })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lf-adopt-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn put(dir: &Path, rel: &str, text: &str) {
        let p = under(dir, rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn read(dir: &Path, rel: &str) -> String {
        std::fs::read_to_string(under(dir, rel)).unwrap_or_else(|_| "<none>".into())
    }

    /// A folder of Clancy 1.7.5 and the fork's release unzipped.
    fn clancy_and_release(name: &str) -> (PathBuf, PathBuf) {
        let t = tmp(name);
        let (dir, x) = (t.join("Clancy"), t.join("x"));
        for (f, s) in [
            ("bin/clancy.exe", "clancy 1.7.5"),
            ("bin/shader-replace/a.cso", "clancy a"),
            ("bin/shader-replace/old.cso", "clancy old"),
            ("bin/D3D12/D3D12Core.dll", "agility"),
            ("bin/fsr/amd.dll", "fsr"),
            ("VERSION", "1.7.5\r\n"),
            ("Clancy Launcher.exe", "clancy launcher"),
            ("Clancy.cmd", "clancy cmd"),
            ("README.txt", "clancy readme"),
            ("launcher.ini", "; Clancy\r\ngame_dir = D:\\g\r\nupdate_check = on\r\nlast_tab = game\r\n"),
            ("data/7952987A/saves/u/a.sav", "save"),
            ("cache/x.bin", "cache"),
            ("logs/play.log", "log"),
        ] {
            put(&dir, f, s);
        }
        for (f, s) in [
            ("bin/clancy.exe", "fork 2.0.0 CLANCY_FORK_OVERLAP"),
            ("bin/shader-replace/a.cso", "fork a"),
            ("bin/shader-replace/new.cso", "fork new"),
            ("bin/clancy-fork.env", "CLANCY_FORK_OVERLAP=0"),
            ("VERSION", "2.0.0\r\n"),
            ("LEAPFROG_VERSION", "2.0.0\r\n"),
            ("larp-leapfrog Launcher.exe", "fork launcher"),
            ("Clancy.cmd", "fork cmd"),
            ("README.txt", "fork readme"),
            ("NOTICE", "notice"),
        ] {
            put(&x, f, s);
        }
        (dir, x)
    }

    #[test]
    fn the_release_to_install_is_the_newest_and_a_test_build_only_where_asked_or_alone() {
        let tags = |t: &[&str]| t.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(pick_release(&tags(&[]), false), None);
        assert_eq!(pick_release(&tags(&[]), true), None);
        // Only test builds (the fork's first pre-release): taken even off the test channel.
        let only_tests = tags(&["v2.0.0-test.1", "v2.0.0-test.2", "v2026.12.06"]);
        assert_eq!(pick_release(&only_tests, false).unwrap().tag, "v2.0.0-test.2");
        let mixed = tags(&["v2.0.1-test.1", "v2.0.0", "v1.9.0", "v2.0.0-test.3", "v2.0.0-linux.1"]);
        assert_eq!(pick_release(&mixed, false).unwrap().tag, "v2.0.0");
        assert_eq!(pick_release(&mixed, true).unwrap().tag, "v2.0.1-test.1");
        // From GitHub's list as it answers (no release: an empty list).
        assert_eq!(pick_release(&update::tags_in_json("[]"), false), None);
        let json = r#"[{"tag_name":"v2.0.0-test.1","prerelease":true}]"#;
        assert_eq!(pick_release(&update::tags_in_json(json), false).unwrap().name(), "larp-leapfrog-2.0.0-test.1.zip");
    }

    #[test]
    fn a_zip_is_a_release_or_an_artifact_and_the_newest_is_found() {
        let t = tmp("find");
        assert_eq!(newest_zip(&t), None);
        assert_eq!(holds(&t), Holds::Nothing);
        put(&t, "otra-cosa.zip", "z");
        put(&t, "larp-leapfrog-2.0.0-1a2b3c4d.zip", "inner");
        put(&t, "larp-leapfrog-2.0.0-1a2b3c4d.zip.sha256", "AB  larp-leapfrog-2.0.0-1a2b3c4d.zip\n");
        std::thread::sleep(std::time::Duration::from_millis(20));
        let dl = t.join("dl");
        put(&dl, "larp-leapfrog-2.0.0-1a2b3c4d.zip", "older");
        std::thread::sleep(std::time::Duration::from_millis(20));
        put(&dl, "larp-leapfrog-0123456789abcdef0123456789abcdef01234567.zip", "artifact");
        assert_eq!(newest_zip(&dl).unwrap().file_name().unwrap(), "larp-leapfrog-0123456789abcdef0123456789abcdef01234567.zip");
        assert_eq!(holds(&t), Holds::Artifact { zip: t.join("larp-leapfrog-2.0.0-1a2b3c4d.zip"), sum: Some(t.join("larp-leapfrog-2.0.0-1a2b3c4d.zip.sha256")) });
        assert_eq!(sum_beside(&dl.join("larp-leapfrog-2.0.0-1a2b3c4d.zip")), None);
        put(&t, "bin/clancy.exe", "x");
        assert_eq!(holds(&t), Holds::Release);
        assert_eq!(update::hash_in("abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789  x.zip\n").unwrap().len(), 64);
        assert_eq!(update::hash_in("nope"), None);
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn a_zip_without_a_tag_must_name_its_own_version() {
        let (_, x) = clancy_and_release("version");
        assert_eq!(update::release_in(&x, "2.0.0").unwrap(), "2.0.0");
        assert!(update::release_in(&x, "1.7.5").is_err());
        put(&x, "LEAPFROG_VERSION", "nope\r\n");
        assert!(update::release_in(&x, "nope").is_err());
        std::fs::remove_file(under(&x, "bin/clancy.exe")).unwrap();
        put(&x, "LEAPFROG_VERSION", "2.0.0\r\n");
        assert!(update::release_in(&x, "2.0.0").is_err());
    }

    #[test]
    fn an_ini_gets_one_key_changed_and_the_rest_kept() {
        let t = "; c\r\ngame_dir = D:\\g\r\nupdate_check = on\r\nlast_tab = game\r\n";
        assert_eq!(set_ini(t, "update_check", "off"), "; c\r\ngame_dir = D:\\g\r\nupdate_check = off\r\nlast_tab = game\r\n");
        assert_eq!(set_ini("a = 1", "update_check", "off"), "a = 1\r\nupdate_check = off\r\n");
        assert_eq!(set_ini("a = 1\n", "update_check", "off"), "a = 1\nupdate_check = off\n");
        assert_eq!(set_ini("", "update_check", "off"), "update_check = off\r\n");
        assert_eq!(ini_value(t, "update_check").as_deref(), Some("on"));
        assert_eq!(ini_value(t, "nope"), None);
    }

    #[test]
    fn the_backup_holds_what_the_fork_replaces_and_never_the_players_things() {
        let (dir, x) = clancy_and_release("backup");
        let b = backup_clancy(&dir, &x, "20261211-201500").unwrap();
        assert_eq!(b, dir.join("backups").join("clancy-1.7.5-20261211-201500"));
        let m = Manifest::load(&b).unwrap();
        assert_eq!(
            m.files,
            [
                "Clancy Launcher.exe",
                "Clancy.cmd",
                "README.txt",
                "VERSION",
                "bin/clancy.exe",
                "bin/shader-replace/a.cso",
                "bin/shader-replace/old.cso"
            ]
        );
        assert_eq!(read(&b, "bin/clancy.exe"), "clancy 1.7.5");
        for never in ["data", "cache", "logs", "bin/D3D12", "bin/fsr", "launcher.ini", "LEAPFROG_VERSION"] {
            assert!(!under(&b, never).exists(), "{never} backed up");
        }
        // A second one the same second: a name of its own.
        let b2 = backup_clancy(&dir, &x, "20261211-201500").unwrap();
        assert_eq!(b2.file_name().unwrap(), "clancy-1.7.5-20261211-201500-2");
        assert_eq!(clancy_backups(&dir), [b.clone(), b2]);
        // Clancy's updates off, the ini backed up first, the rest of it kept.
        assert!(block_clancy_updates(&dir, &b).unwrap());
        assert_eq!(read(&dir, "launcher.ini"), "; Clancy\r\ngame_dir = D:\\g\r\nupdate_check = off\r\nlast_tab = game\r\n");
        assert!(read(&b, "launcher.ini").contains("update_check = on"));
        let m = Manifest::load(&b).unwrap();
        assert_eq!((m.update_check.as_deref(), m.files.len()), (Some("on"), 7));
        // No Clancy launcher: nothing to block.
        let (d2, _) = clancy_and_release("noclancy");
        std::fs::remove_file(d2.join("Clancy Launcher.exe")).unwrap();
        assert!(!block_clancy_updates(&d2, &b).unwrap());
    }

    #[test]
    fn back_to_clancy_puts_its_files_back_and_sets_the_forks_aside() {
        let (dir, x) = clancy_and_release("restore");
        assert!(restore(&dir, "20261211-210000").is_err(), "no backup yet");
        // The install as `install` does it, without robocopy: backup, copy (shaders mirrored), marker, ini.
        let b = backup_clancy(&dir, &x, "20261211-201500").unwrap();
        std::fs::remove_dir_all(under(&dir, "bin/shader-replace")).unwrap();
        for f in files_of(&x) {
            copy_file(&under(&x, &f), &under(&dir, &f)).unwrap();
        }
        block_clancy_updates(&dir, &b).unwrap();
        put(&dir, "data/7952987A/saves/u/b.sav", "played with the fork");
        assert_eq!(read(&dir, "bin/clancy.exe"), "fork 2.0.0 CLANCY_FORK_OVERLAP");
        let r = restore(&dir, "20261211-210000").unwrap();
        assert_eq!(r.from, b);
        assert_eq!(r.fork, dir.join("backups").join("leapfrog-2.0.0-20261211-210000"));
        // Clancy's again.
        for (f, s) in [
            ("bin/clancy.exe", "clancy 1.7.5"),
            ("VERSION", "1.7.5\r\n"),
            ("Clancy.cmd", "clancy cmd"),
            ("README.txt", "clancy readme"),
            ("bin/shader-replace/a.cso", "clancy a"),
            ("bin/shader-replace/old.cso", "clancy old"),
            ("Clancy Launcher.exe", "clancy launcher"),
        ] {
            assert_eq!(read(&dir, f), s, "{f}");
        }
        assert!(!under(&dir, "bin/shader-replace/new.cso").exists());
        assert!(!dir.join("LEAPFROG_VERSION").exists());
        assert!(read(&dir, "launcher.ini").contains("update_check = on"));
        assert!(read(&dir, "launcher.ini").contains("game_dir = D:\\g"));
        // The fork's files set aside, nothing lost; the player's things untouched.
        assert_eq!(read(&r.fork, "bin/clancy.exe"), "fork 2.0.0 CLANCY_FORK_OVERLAP");
        assert_eq!(read(&r.fork, "bin/shader-replace/new.cso"), "fork new");
        assert_eq!(read(&r.fork, "LEAPFROG_VERSION"), "2.0.0\r\n");
        assert_eq!(read(&dir, "data/7952987A/saves/u/b.sav"), "played with the fork");
        assert_eq!(read(&dir, "bin/D3D12/D3D12Core.dll"), "agility");
        assert_eq!(read(&dir, "larp-leapfrog Launcher.exe"), "fork launcher");
        // The backup itself is still there (it can be put back again).
        assert_eq!(read(&b, "bin/clancy.exe"), "clancy 1.7.5");
        // The fork's backup is no Clancy one.
        assert_eq!(clancy_backups(&dir), [b]);
    }

    #[test]
    fn backups_are_ordered_by_their_date() {
        assert_eq!(stamp_of("clancy-1.7.5-20261211-201500"), "20261211-201500-00001");
        assert_eq!(stamp_of("clancy-1.7.5-20261211-201500-2"), "20261211-201500-00002");
        assert!(stamp_of("clancy-1.7.10-20261101-000000") < stamp_of("clancy-1.7.5-20261211-201500"));
        assert_eq!(stamp_of("clancy-x"), "");
    }
}
