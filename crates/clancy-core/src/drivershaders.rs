//! Whether the driver still has the shaders it compiled for us.
//!
//! What AMD's Windows driver gives as a pipeline's cached blob is a reference
//! of under 1 KB: the compiled code stays in the driver's own cache
//! (`%LOCALAPPDATA%\AMD\DxcCache`). With that cache emptied (a cleaning
//! program, the launcher's own button, the driver's settings) the driver
//! takes the blob all the same and compiles the pipeline again: 0.2 to 3 s in
//! the call that was to be a load, at the menu or in the middle of play, while
//! every pipeline counted as ready.
//!
//! The driver names its files there by the FNV-1a hash of the executable's
//! file name in UTF-16, so which are ours is known. A whole preparation writes
//! them down ([`save`]); later one of them missing, made anew or shorter says
//! that shaders are gone ([`state`]), and the next preparation then has every
//! pipeline loaded rather than passed over. A run whose loads take as long as
//! compiles says so too ([`mark_lost`]): what goes missing inside a file cannot
//! be seen from outside.
//!
//! Used by the runtime and by the launcher, which looks before each PLAY.

use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// The record, in the folder of a card's and driver's pipelines.
pub const FILE: &str = "driver-shaders-v1.txt";
/// The first line of a record.
const HEAD: &str = "clancy driver shaders 1";
/// The line [`mark_lost`] adds.
const LOST: &str = "lost";

/// What the record says of the driver's files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// No record, or not one of this executable: nothing is known.
    Unknown,
    /// Every file written down is there.
    Kept,
    /// One is gone, was made anew or is shorter, or a run found its shaders gone.
    Lost,
}

/// One of the driver's files: its name, when it was made and its length.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    name: String,
    made: u128,
    len: u64,
}

/// The start of the driver's files' names for the executable `exe` (its file
/// name): the 32-bit FNV-1a hash of its UTF-16 text, in hex with no zeros before it, and a dot.
fn prefix(exe: &str) -> String {
    let hash = exe
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .fold(0x811c_9dc5_u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
    format!("{hash:x}.")
}

/// The folder of AMD's compiled shaders on this PC.
pub fn folder() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|local| PathBuf::from(local).join("AMD").join("DxcCache"))
}

/// The files of `exe` in `folder`, by name; none when it cannot be read.
fn files(folder: &Path, exe: &str) -> Vec<Entry> {
    let prefix = prefix(exe);
    let Ok(read) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut found: Vec<Entry> = read
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            if !name.starts_with(&prefix) {
                return None;
            }
            // Of the file itself: a folder's listing can hold an open file's old length.
            let meta = std::fs::metadata(e.path()).ok()?;
            let made = meta.created().ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos();
            Some(Entry { name, made, len: meta.len() })
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

fn text(exe: &str, files: &[Entry]) -> String {
    let mut text = format!("{HEAD}\n{}\n", prefix(exe));
    for f in files {
        text.push_str(&format!("{}\t{}\t{}\n", f.name, f.made, f.len));
    }
    text
}

/// The files a record's `text` names and whether it says lost; `None` for
/// another executable's, or anything that is not a record.
fn read(text: &str, exe: &str) -> Option<(Vec<Entry>, bool)> {
    let mut lines = text.lines();
    if lines.next()? != HEAD || lines.next()? != prefix(exe) {
        return None;
    }
    let (mut files, mut lost) = (Vec::new(), false);
    for line in lines {
        if line == LOST {
            lost = true;
            continue;
        }
        let mut parts = line.split('\t');
        let (name, made, len) = (parts.next()?, parts.next()?, parts.next()?);
        files.push(Entry { name: name.to_owned(), made: made.parse().ok()?, len: len.parse().ok()? });
    }
    (lost || !files.is_empty()).then_some((files, lost))
}

/// What the record in `pipelines` says of the files of `exe` in the driver's `folder`.
pub fn state_in(pipelines: &Path, folder: &Path, exe: &str) -> State {
    let Ok(text) = std::fs::read_to_string(pipelines.join(FILE)) else { return State::Unknown };
    let Some((kept, lost)) = read(&text, exe) else { return State::Unknown };
    if lost {
        return State::Lost;
    }
    let now = files(folder, exe);
    let there = |k: &Entry| now.iter().any(|n| n.name == k.name && n.made == k.made && n.len >= k.len);
    if kept.iter().all(there) { State::Kept } else { State::Lost }
}

/// [`state_in`] with this PC's folder ([`State::Unknown`] without one).
pub fn state(pipelines: &Path, exe: &str) -> State {
    folder().map_or(State::Unknown, |folder| state_in(pipelines, &folder, exe))
}

/// [`state`] of the record written last among those of the folders in `pipelines` (one for each
/// card and driver): for the launcher, which does not know the folder a run uses.
pub fn latest(pipelines: &Path, exe: &str) -> State {
    let Ok(read) = std::fs::read_dir(pipelines) else { return State::Unknown };
    let last = read
        .flatten()
        .filter_map(|e| Some((std::fs::metadata(e.path().join(FILE)).ok()?.modified().ok()?, e.path())))
        .max_by_key(|(at, _)| *at);
    last.map_or(State::Unknown, |(_, dir)| state(&dir, exe))
}

/// Writes down the files of `exe` in the driver's `folder`; how many. With
/// none there is nothing to compare later: an earlier record is taken away.
pub fn save_in(pipelines: &Path, folder: &Path, exe: &str) -> io::Result<usize> {
    let found = files(folder, exe);
    if found.is_empty() {
        match std::fs::remove_file(pipelines.join(FILE)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => return Ok(0),
        }
    }
    write(pipelines, &text(exe, &found))?;
    Ok(found.len())
}

/// [`save_in`] with this PC's folder.
pub fn save(pipelines: &Path, exe: &str) -> io::Result<usize> {
    folder().map_or(Ok(0), |folder| save_in(pipelines, &folder, exe))
}

/// Says in the record that shaders of `exe` are gone, whatever the files look like.
pub fn mark_lost(pipelines: &Path, exe: &str) -> io::Result<()> {
    let kept = std::fs::read_to_string(pipelines.join(FILE)).ok().and_then(|t| read(&t, exe)).map_or(Vec::new(), |(f, _)| f);
    write(pipelines, &format!("{}{LOST}\n", text(exe, &kept)))
}

/// Written beside and renamed over: a reader finds the old record or the new one.
fn write(pipelines: &Path, text: &str) -> io::Result<()> {
    let tmp = pipelines.join(format!("{FILE}.{}.tmp", std::process::id()));
    let written = std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, pipelines.join(FILE)));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = "clancy.exe";

    fn dirs(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("clancy-drivershaders-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (pipelines, driver) = (root.join("pipelines"), root.join("driver"));
        std::fs::create_dir_all(&pipelines).unwrap();
        std::fs::create_dir_all(&driver).unwrap();
        (root, pipelines, driver)
    }

    /// The names seen in a driver's folder for two executables.
    #[test]
    fn the_drivers_files_are_named_by_the_executable() {
        assert_eq!(prefix("clancy.exe"), "6c732161.");
        assert_eq!(prefix("clancy-dctest.exe"), "a442ba5d.");
    }

    #[test]
    fn files_that_grow_are_kept_and_ones_gone_or_shorter_are_lost() {
        let (root, pipelines, driver) = dirs("files");
        let ours = [driver.join("6c732161.a.0.parc"), driver.join("6c732161.b.1.parc")];
        assert_eq!(state_in(&pipelines, &driver, EXE), State::Unknown);
        assert_eq!(save_in(&pipelines, &driver, EXE).unwrap(), 0, "nothing of ours there: no record");
        assert_eq!(state_in(&pipelines, &driver, EXE), State::Unknown);
        for f in &ours {
            std::fs::write(f, [1u8; 100]).unwrap();
        }
        std::fs::write(driver.join("11111111.a.0.parc"), [1u8; 100]).unwrap();
        assert_eq!(save_in(&pipelines, &driver, EXE).unwrap(), 2);
        assert_eq!(state_in(&pipelines, &driver, EXE), State::Kept);
        assert_eq!(state_in(&pipelines, &driver, "other.exe"), State::Unknown, "another executable's record");
        // Another program's file gone, ours longer and one more: kept.
        std::fs::remove_file(driver.join("11111111.a.0.parc")).unwrap();
        std::fs::write(driver.join("6c732161.a.2.parc"), [1u8; 5]).unwrap();
        std::fs::OpenOptions::new().write(true).open(&ours[0]).unwrap().set_len(500).unwrap();
        assert_eq!(state_in(&pipelines, &driver, EXE), State::Kept);
        std::fs::OpenOptions::new().write(true).open(&ours[0]).unwrap().set_len(50).unwrap();
        assert_eq!(state_in(&pipelines, &driver, EXE), State::Lost, "shorter");
        save_in(&pipelines, &driver, EXE).unwrap();
        std::fs::remove_file(&ours[1]).unwrap();
        assert_eq!(state_in(&pipelines, &driver, EXE), State::Lost, "gone");
        std::fs::remove_dir_all(&driver).unwrap();
        assert_eq!(state_in(&pipelines, &driver, EXE), State::Lost, "the whole folder gone");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_run_that_found_shaders_gone_is_believed_until_the_next_record() {
        let (root, pipelines, driver) = dirs("mark");
        std::fs::write(driver.join("6c732161.a.0.parc"), [1u8; 100]).unwrap();
        mark_lost(&pipelines, EXE).unwrap();
        assert_eq!(state_in(&pipelines, &driver, EXE), State::Lost, "with no record before");
        save_in(&pipelines, &driver, EXE).unwrap();
        assert_eq!(state_in(&pipelines, &driver, EXE), State::Kept);
        mark_lost(&pipelines, EXE).unwrap();
        mark_lost(&pipelines, EXE).unwrap();
        assert_eq!(state_in(&pipelines, &driver, EXE), State::Lost);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn what_is_not_a_record_says_nothing() {
        let files = vec![Entry { name: "6c732161.a".into(), made: 7, len: 9 }];
        let good = text(EXE, &files);
        assert_eq!(read(&good, EXE), Some((files, false)));
        for bad in ["", "x", HEAD, "clancy driver shaders 1\n6c732161.\n", &good[..good.len() - 4], &good.replace('\t', " ")] {
            assert_eq!(read(bad, EXE), None, "{bad:?}");
        }
    }
}
