//! Which pipelines are finished for this program (`docs/PC_RENDER.md`, "Pipelines before play").
//!
//! What [`super::compiled`] keeps is the first half of the compiler's work (with AMD's driver only a reference). The other half, the code the card runs, the
//! driver keeps in a file of its own or gives to Windows, in a folder that belongs to the path of the program ([`Place`]), and says nowhere what is there. So
//! the names of those that are finished are written down here, one file for each such folder. It begins with the card, its driver and the time Windows' file
//! was made: if somebody empties the folder, as Windows offers when it tidies up, there is another file afterwards, and everything is finished once more.
//!
//! The driver writes its files behind our back, the last of it when the process ends. One that was ended from outside, or a PC that lost its power, leaves
//! pipelines here that the driver never wrote: of 370 made so on a Radeon 328 were gone, and each held a draw for two seconds. So the file also says how many
//! names there were when a process last ended in good order ([`Finished::sure`]). Those behind them do not count: they are made again from the first half,
//! which takes a moment where the driver has them after all.
use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use super::compiled::{HEAD, Name};
use super::driver::Place;

/// (1 also named some where Windows had been told to keep nothing, 2 did not say which are sure.)
const TAG: &[u8; 8] = b"HPCDONE3";
const EACH: usize = size_of::<Name>();

/// See the module.
pub(super) struct Finished {
    /// The file, whose names are written at its end only, and what stands in it.
    known: Mutex<(File, HashSet<Name>)>,
}

/// So many names are sure once this process has ended ([`Finished::sure`]).
pub(super) struct Sure {
    file: File,
    names: u64,
}

impl Sure {
    /// Where the number stands: behind the tag, the card and the time.
    const AT: u64 = (TAG.len() + HEAD + 8) as u64;

    /// For the end, when nothing is made any more.
    pub(super) fn say(mut self) -> std::io::Result<()> {
        self.file.seek(SeekFrom::Start(Self::AT))?;
        self.file.write_all(&self.names.to_le_bytes())
    }
}

impl Finished {
    /// `folder`: where the first halves are kept, `head`: what theirs begin with ([`super::compiled::card`]).
    pub(super) fn open(folder: &Path, head: &[u8; HEAD], place: &Place) -> std::io::Result<Finished> {
        let begins = [&TAG[..], head, &place.made.to_le_bytes()].concat();
        let mut file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(folder.join(format!("finished-{}.bin", place.name)))?;
        let (mut have, mut known) = (Vec::new(), HashSet::new());
        file.read_to_end(&mut have)?;
        if let Some((sure, names)) = have.strip_prefix(&begins[..]).and_then(|have| have.split_first_chunk::<8>()) {
            let names = names.as_chunks::<EACH>().0;
            let sure = usize::try_from(u64::from_le_bytes(*sure)).map_or(names.len(), |sure| sure.min(names.len()));
            if sure < names.len() {
                tracing::info!("PC renderer: the last one that compiled was ended from outside: {} pipelines are looked at again", names.len() - sure);
            }
            known.extend(names[..sure].iter().map(|name| Name::from_le_bytes(*name)));
            let whole = (begins.len() + 8 + sure * EACH) as u64;
            file.set_len(whole)?;
            file.seek(SeekFrom::Start(whole))?;
        } else {
            file.set_len(0)?;
            file.seek(SeekFrom::Start(0))?;
            file.write_all(&[&begins[..], &[0; 8]].concat())?;
        }
        Ok(Finished { known: Mutex::new((file, known)) })
    }

    /// All there are now, for [`Sure::say`].
    pub(super) fn sure(&self) -> std::io::Result<Sure> {
        let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(Sure { file: known.0.try_clone()?, names: known.1.len() as u64 })
    }

    pub(super) fn has(&self, name: Name) -> bool {
        self.known.lock().unwrap_or_else(PoisonError::into_inner).1.contains(&name)
    }

    /// The driver has finished it. (If that cannot be written down, it is done once more at another start.)
    pub(super) fn add(&self, name: Name) {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if known.1.insert(name) {
            let _ = known.0.write_all(&name.to_le_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::compiled::tests::folder;

    #[test]
    fn only_what_was_there_at_an_end_in_good_order_counts() {
        let at = folder("finished-sure");
        std::fs::create_dir_all(&at).unwrap();
        let open = || Finished::open(&at, &[1; HEAD], &Place { name: "5b2c".into(), made: 100, bytes: 0 }).unwrap();
        let first = open();
        [7, 8].into_iter().for_each(|name| first.add(name));
        // Ended from outside: nothing was sure yet.
        drop(first);
        let again = open();
        assert!(!again.has(7) && !again.has(8));
        [8, 9].into_iter().for_each(|name| again.add(name));
        let sure = again.sure().unwrap();
        drop(again);
        sure.say().unwrap();
        let again = open();
        assert!(again.has(8) && again.has(9) && !again.has(7));
        // What comes behind them stands in the file, and does not count either.
        again.add(7);
        drop(again);
        let again = open();
        assert!(again.has(8) && again.has(9) && !again.has(7));
        // A file from before says nothing of it.
        drop(again);
        let file = at.join("finished-5b2c.bin");
        std::fs::write(&file, [&b"HPCDONE2"[..], &[1; HEAD], &100u64.to_le_bytes(), &7u128.to_le_bytes()].concat()).unwrap();
        assert!(!open().has(7));
        let _ = std::fs::remove_dir_all(&at);
    }

    #[test]
    fn what_is_finished_is_known_the_next_time_for_the_same_driver_and_place() {
        let at = folder("finished");
        std::fs::create_dir_all(&at).unwrap();
        let place = |name: &str, made| Place { name: name.into(), made, bytes: 0 };
        let open = |head: u8, place: &Place| Finished::open(&at, &[head; HEAD], place).unwrap();
        let here = place("5b2c", 100);
        let first = open(1, &here);
        assert!(!first.has(7));
        [7, 8, 7, u128::MAX].into_iter().for_each(|name| first.add(name));
        assert!(first.has(7) && first.has(u128::MAX) && !first.has(9));
        let ends = |of: Finished| of.sure().unwrap().say().unwrap();
        ends(first);
        let file = at.join("finished-5b2c.bin");
        let len = || std::fs::metadata(&file).unwrap().len();
        assert_eq!(len() as usize, 8 + HEAD + 8 + 8 + 3 * EACH, "each once");
        // Another program's are its own.
        assert!(!open(1, &place("77", 100)).has(7));
        // Killed while it wrote the last one.
        OpenOptions::new().write(true).open(&file).unwrap().set_len(len() - 1).unwrap();
        let again = open(1, &here);
        assert!(again.has(7) && again.has(8) && !again.has(u128::MAX));
        again.add(9);
        ends(again);
        let again = open(1, &here);
        assert!(again.has(8) && again.has(9));
        drop(again);
        // Another driver, or the folder was emptied: nothing is.
        assert!(!open(2, &here).has(7));
        let other = open(2, &here);
        other.add(7);
        ends(other);
        assert!(open(2, &here).has(7) && !open(2, &place("5b2c", 101)).has(7));
        let _ = std::fs::remove_dir_all(&at);
    }
}
