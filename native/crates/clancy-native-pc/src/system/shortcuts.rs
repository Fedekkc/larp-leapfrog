//! Windows' keyboard shortcuts that put a question over the game.
//!
//! Shift pressed five times makes Windows ask whether to turn on Sticky Keys, and the question takes the keyboard; Shift is the sprint key. The right
//! Shift held for eight seconds does the same for Filter Keys, Num Lock held for five for Toggle Keys. While the game's window is in front these three
//! shortcuts are off; they come back when it no longer is, when the game ends and when it crashes.
//!
//! A feature that is in use is left alone, shortcut and all. So are a shortcut already off and a change made meanwhile. Nothing is saved: the change is
//! for this Windows session, and the registry is only read. A game killed from outside puts nothing back; the next run sees Windows' settings differ from
//! the saved ones by the shortcuts alone, and restores the saved ones. `CLANCY_STICKY_KEYS=0` leaves them to Windows. (Origin: NOTICE.md.)
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, TryLockError};
use std::time::Duration;

/// The feature is on (`SKF_STICKYKEYSON` and the like).
const IN_USE: u32 = 1;
/// Its shortcut works, and asks before turning it on (`SKF_HOTKEYACTIVE`, `SKF_CONFIRMHOTKEY`).
const SHORTCUT: u32 = 4 | 8;

struct Feature {
    name: &'static str,
    /// The words of its structure: the size in bytes, the flags, then its own.
    words: usize,
    /// `SPI_GET...` and `SPI_SET...`.
    read: u32,
    write: u32,
    /// Its key under `HKCU\Control Panel\Accessibility`, whose `Flags` are the flags the user has saved.
    key: &'static str,
}

const FEATURES: [Feature; 3] = [
    Feature { name: "Sticky Keys", words: 2, read: 0x3a, write: 0x3b, key: "StickyKeys" },
    Feature { name: "Toggle Keys", words: 2, read: 0x34, write: 0x35, key: "ToggleKeys" },
    Feature { name: "Filter Keys", words: 6, read: 0x32, write: 0x33, key: "Keyboard Response" },
];

/// A structure of any of the three; the words past `Feature::words` are 0.
type Settings = [u32; 6];

/// Per feature, the settings to put back.
#[derive(Default)]
struct Held([Option<Settings>; 3]);

trait Keyboard {
    fn read(&self, feature: &Feature) -> Option<Settings>;
    fn saved_flags(&self, feature: &Feature) -> Option<u32>;
    fn write(&self, feature: &Feature, settings: Settings) -> bool;
}

fn without_shortcut(mut settings: Settings) -> Settings {
    settings[1] &= !SHORTCUT;
    settings
}

/// What to put back later if the shortcut is to go off now: the settings as they are, or, where only the shortcut
/// is missing from the saved ones (a killed run), with the saved flags.
fn worth_holding(keyboard: &impl Keyboard, feature: &Feature) -> Option<Settings> {
    let mut found = keyboard.read(feature)?;
    if found[1] & SHORTCUT == 0 {
        found[1] = keyboard.saved_flags(feature).filter(|saved| saved & !SHORTCUT == found[1])?;
    }
    (found[1] & IN_USE == 0 && found[1] & SHORTCUT != 0).then_some(found)
}

/// Turns the shortcuts off; the names of those newly held. Safe to repeat.
fn set_aside(keyboard: &impl Keyboard, held: &mut Held) -> Vec<&'static str> {
    let mut names = Vec::new();
    for (feature, place) in FEATURES.iter().zip(&mut held.0) {
        if let Some(kept) = *place {
            // Another program has put back just what is held: off again.
            if keyboard.read(feature) == Some(kept) {
                keyboard.write(feature, without_shortcut(kept));
            }
        } else if let Some(found) = worth_holding(keyboard, feature)
            && keyboard.write(feature, without_shortcut(found))
        {
            *place = Some(found);
            names.push(feature.name);
        }
    }
    names
}

/// Puts back what is held, unless it was changed meanwhile.
fn put_back(keyboard: &impl Keyboard, held: &mut Held) {
    for (feature, place) in FEATURES.iter().zip(&mut held.0) {
        if let Some(kept) = place.take()
            && keyboard.read(feature) == Some(without_shortcut(kept))
        {
            keyboard.write(feature, kept);
        }
    }
}

static HELD: Mutex<Held> = Mutex::new(Held([None; 3]));
/// The game is ending: nothing is set aside any more.
static ENDED: AtomicBool = AtomicBool::new(false);

/// The held settings, waiting a moment at most: a crash can come with the lock taken.
fn held() -> Option<MutexGuard<'static, Held>> {
    for _ in 0..20 {
        match HELD.try_lock() {
            Ok(held) => return Some(held),
            Err(TryLockError::Poisoned(held)) => return Some(held.into_inner()),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(1)),
        }
    }
    None
}

/// The game's window comes to the front, or is there no longer. (Any number of times; the window's own thread.)
pub(crate) fn in_front(is: bool) {
    static WANTED: OnceLock<bool> = OnceLock::new();
    if !*WANTED.get_or_init(|| crate::engine::stays_on("CLANCY_STICKY_KEYS")) || ENDED.load(Ordering::SeqCst) {
        return;
    }
    let Some(mut held) = held() else { return };
    if !is {
        return put_back(&system::Windows, &mut held);
    }
    let names = set_aside(&system::Windows, &mut held);
    static SAID: AtomicBool = AtomicBool::new(false);
    if !names.is_empty() && !SAID.swap(true, Ordering::Relaxed) {
        tracing::info!("keyboard: the shortcuts of {} are off while the game is in front, such as Shift pressed five times (CLANCY_STICKY_KEYS=0: not)", names.join(", "));
    }
}

/// The game ends or has crashed: the shortcuts come back and stay. Call before any way out of the process.
pub(crate) fn restore() {
    ENDED.store(true, Ordering::SeqCst);
    if let Some(mut held) = held() {
        put_back(&system::Windows, &mut held);
    }
}

mod system {
    use super::{Feature, Keyboard, Settings};
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW;

    pub(super) struct Windows;

    impl Keyboard for Windows {
        fn read(&self, feature: &Feature) -> Option<Settings> {
            let mut settings = Settings::default();
            let bytes = (feature.words * 4) as u32;
            settings[0] = bytes;
            // SAFETY: a buffer at least as large as the size said.
            let done = unsafe { SystemParametersInfoW(feature.read, bytes, settings.as_mut_ptr().cast(), 0) };
            (done != 0).then_some(settings)
        }

        fn saved_flags(&self, feature: &Feature) -> Option<u32> {
            let wide = |s: String| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
            let path = wide(format!("Control Panel\\Accessibility\\{}", feature.key));
            let name = wide("Flags".to_owned());
            let mut text = [0u16; 16];
            let mut bytes = size_of_val(&text) as u32;
            // SAFETY: terminated names, and a buffer of the size said; it only reads.
            let failed = unsafe {
                RegGetValueW(
                    HKEY_CURRENT_USER,
                    path.as_ptr(),
                    name.as_ptr(),
                    RRF_RT_REG_SZ,
                    std::ptr::null_mut(),
                    text.as_mut_ptr().cast(),
                    &mut bytes,
                )
            };
            let end = text.iter().position(|&c| c == 0)?;
            (failed == 0).then(|| String::from_utf16_lossy(&text[..end]).trim().parse().ok())?
        }

        /// The last argument is 0: for this session, nothing written to the registry.
        fn write(&self, feature: &Feature, mut settings: Settings) -> bool {
            let bytes = (feature.words * 4) as u32;
            // SAFETY: as in `read`.
            unsafe { SystemParametersInfoW(feature.write, bytes, settings.as_mut_ptr().cast(), 0) != 0 }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    /// A keyboard of the tests': none of them touches this PC's settings.
    struct Fake {
        now: RefCell<[Settings; 3]>,
        saved: [u32; 3],
        writes: Cell<usize>,
        refuses: bool,
    }

    fn at(feature: &Feature) -> usize {
        FEATURES.iter().position(|f| f.key == feature.key).unwrap()
    }

    impl Keyboard for Fake {
        fn read(&self, feature: &Feature) -> Option<Settings> {
            Some(self.now.borrow()[at(feature)])
        }

        fn saved_flags(&self, feature: &Feature) -> Option<u32> {
            Some(self.saved[at(feature)])
        }

        fn write(&self, feature: &Feature, settings: Settings) -> bool {
            if !self.refuses {
                self.now.borrow_mut()[at(feature)] = settings;
                self.writes.set(self.writes.get() + 1);
            }
            !self.refuses
        }
    }

    /// Windows' flags on a new PC, and the same without the shortcuts.
    const NEW_PC: [u32; 3] = [510, 62, 126];
    const QUIET: [u32; 3] = [498, 50, 114];

    fn fake(flags: [u32; 3]) -> Fake {
        let [sticky, toggle, filter] = flags;
        let now = [[8, sticky, 0, 0, 0, 0], [8, toggle, 0, 0, 0, 0], [24, filter, 1000, 1000, 500, 0]];
        Fake { now: RefCell::new(now), saved: flags, writes: Cell::new(0), refuses: false }
    }

    fn flags(k: &Fake) -> [u32; 3] {
        k.now.borrow().map(|s| s[1])
    }

    #[test]
    fn the_shortcuts_are_off_in_the_game_and_back_after_it() {
        let (k, mut held) = (fake(NEW_PC), Held::default());
        let before = *k.now.borrow();
        assert_eq!(set_aside(&k, &mut held), ["Sticky Keys", "Toggle Keys", "Filter Keys"]);
        assert_eq!(flags(&k), QUIET);
        assert_eq!(k.now.borrow()[2][2..], before[2][2..], "nothing but the flags changes");
        assert!(set_aside(&k, &mut held).is_empty(), "a second look changes nothing");
        assert_eq!(k.writes.get(), 3);
        put_back(&k, &mut held);
        assert_eq!(*k.now.borrow(), before);
        put_back(&k, &mut held);
        assert_eq!(k.writes.get(), 6);
    }

    #[test]
    fn a_feature_in_use_or_a_shortcut_already_off_is_left_alone() {
        let flags_then = [511, 50, 127];
        let (k, mut held) = (fake(flags_then), Held::default());
        assert!(set_aside(&k, &mut held).is_empty());
        put_back(&k, &mut held);
        assert_eq!((flags(&k), k.writes.get()), (flags_then, 0));
    }

    #[test]
    fn what_a_killed_game_left_off_comes_back_from_the_saved_settings() {
        let (mut k, mut held) = (fake(QUIET), Held::default());
        k.saved = NEW_PC;
        assert_eq!(set_aside(&k, &mut held).len(), 3);
        put_back(&k, &mut held);
        assert_eq!(flags(&k), NEW_PC);
    }

    #[test]
    fn saved_settings_that_differ_in_more_than_the_shortcut_are_not_used() {
        let (mut k, mut held) = (fake(QUIET), Held::default());
        k.saved = [NEW_PC[0] ^ 0x100, QUIET[1], NEW_PC[2] | 1];
        assert!(set_aside(&k, &mut held).is_empty());
        put_back(&k, &mut held);
        assert_eq!((flags(&k), k.writes.get()), (QUIET, 0));
    }

    #[test]
    fn a_change_the_player_makes_meanwhile_is_kept() {
        let (k, mut held) = (fake(NEW_PC), Held::default());
        set_aside(&k, &mut held);
        k.now.borrow_mut()[0][1] = 511;
        put_back(&k, &mut held);
        assert_eq!(flags(&k), [511, 62, 126]);
    }

    #[test]
    fn shortcuts_another_program_puts_back_during_the_game_are_set_aside_again() {
        let (k, mut held) = (fake(NEW_PC), Held::default());
        set_aside(&k, &mut held);
        k.now.borrow_mut()[0][1] = NEW_PC[0];
        set_aside(&k, &mut held);
        assert_eq!(flags(&k), QUIET);
        put_back(&k, &mut held);
        assert_eq!(flags(&k), NEW_PC);
    }

    #[test]
    fn a_refusal_of_windows_holds_nothing() {
        let (mut k, mut held) = (fake(NEW_PC), Held::default());
        k.refuses = true;
        assert!(set_aside(&k, &mut held).is_empty());
        k.refuses = false;
        put_back(&k, &mut held);
        assert_eq!(k.writes.get(), 0);
    }

    /// On Windows (or Wine): the three calls take the sizes said. Reads only.
    #[test]
    fn windows_answers_for_the_three() {
        for feature in &FEATURES {
            if let Some(settings) = system::Windows.read(feature) {
                assert_eq!(settings[0], feature.words as u32 * 4, "{}", feature.name);
            }
        }
    }
}
