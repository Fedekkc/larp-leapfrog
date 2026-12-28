//! The screens of the PC, and the one the game's window opens on (F1's "Monitor", `monitor`).
//!
//! They are counted as Windows names them (`\\.\DISPLAY1`, `\\.\DISPLAY2`), from 1. A screen that was chosen and is not there leaves the main one,
//! which it is without a choice too.
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering::{Acquire, Release};

use windows_sys::Win32::Foundation::{LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW};

/// The player's: 0 is the main one.
static CHOSEN: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy)]
pub(crate) struct Screen {
    /// Windows' number of it.
    number: u32,
    main: bool,
    pub(crate) all: RECT,
    /// What the taskbar leaves of it.
    pub(crate) free: RECT,
}

impl Screen {
    pub(crate) fn size(&self) -> [i32; 2] {
        [self.all.right - self.all.left, self.all.bottom - self.all.top]
    }

    pub(crate) fn main(&self) -> bool {
        self.main
    }
}

pub(crate) fn choose(n: Option<usize>) {
    CHOSEN.store(n.unwrap_or(0), Release);
}

/// The number at the end of `\\.\DISPLAY2`; a name without one comes last.
fn number(name: &[u16]) -> u32 {
    let name = String::from_utf16_lossy(name);
    let name = name.trim_end_matches('\0');
    name.trim_start_matches(|c: char| !c.is_ascii_digit()).parse().unwrap_or(u32::MAX)
}

/// The screens there are now, in their order.
pub(crate) fn all() -> Vec<Screen> {
    unsafe extern "system" fn one(monitor: HMONITOR, _: HDC, _: *mut RECT, to: LPARAM) -> i32 {
        // SAFETY: a structure that says its size; `to` is the list of the call below, which waits for this.
        unsafe {
            let mut info: MONITORINFOEXW = std::mem::zeroed();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(monitor, (&raw mut info).cast::<MONITORINFO>()) != 0 {
                let of = &info.monitorInfo;
                (*(to as *mut Vec<Screen>)).push(Screen { number: number(&info.szDevice), main: of.dwFlags & 1 != 0, all: of.rcMonitor, free: of.rcWork });
            }
        }
        1
    }
    let mut found: Vec<Screen> = Vec::new();
    // SAFETY: the list outlives the call, which asks for each screen on this thread.
    unsafe { EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(one), &raw mut found as LPARAM) };
    found.sort_by_key(|s| s.number);
    found
}

/// Which of `screens` the window opens on; whether that is what was asked for.
fn pick(screens: &[Screen], chosen: usize) -> Option<(usize, bool)> {
    match chosen.checked_sub(1) {
        Some(i) if i < screens.len() => Some((i, true)),
        asked => screens.iter().position(|s| s.main).or((!screens.is_empty()).then_some(0)).map(|i| (i, asked.is_none())),
    }
}

/// The place in `screens`, from 1, of the one the launcher names (`CLANCY_MONITOR`: `\\.\DISPLAY2`, or a place); 0: the main one. One that is not
/// there counts past the last, as an unplugged one does.
fn named(screens: &[Screen], asked: &str) -> usize {
    let asked = asked.trim();
    if asked.is_empty() || asked.eq_ignore_ascii_case("primary") {
        return 0;
    }
    if let Ok(place) = asked.parse() {
        return place;
    }
    let name: Vec<u16> = asked.encode_utf16().collect();
    screens.iter().position(|s| s.number == number(&name)).unwrap_or(screens.len()) + 1
}

/// Where the window opens. None: Windows names no screen.
pub(crate) fn first() -> Option<Screen> {
    let (screens, mut chosen) = (all(), CHOSEN.load(Acquire));
    if chosen == 0 {
        chosen = std::env::var("CLANCY_MONITOR").map_or(0, |asked| named(&screens, &asked));
    }
    let (i, asked) = pick(&screens, chosen)?;
    if !asked {
        tracing::warn!("window: screen {chosen} was chosen and is not there ({} are): it opens on the main one", screens.len());
    }
    Some(screens[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(number: u32, main: bool, left: i32) -> Screen {
        let all = RECT { left, top: 0, right: left + 1920, bottom: 1080 };
        Screen { number, main, all, free: all }
    }

    #[test]
    fn the_chosen_screen_or_the_main_one_where_it_is_gone() {
        let two = [screen(1, false, -1920), screen(2, true, 0)];
        assert_eq!(pick(&two, 0), Some((1, true)), "none chosen: the main one");
        assert_eq!(pick(&two, 1), Some((0, true)));
        assert_eq!(pick(&two, 2), Some((1, true)));
        assert_eq!(pick(&two, 3), Some((1, false)), "unplugged: the main one");
        assert_eq!(pick(&two[..1], 2), Some((0, false)), "no main one is named: the first");
        assert_eq!(pick(&[], 1), None);
    }

    #[test]
    fn the_launcher_names_a_screen_as_windows_does() {
        let two = [screen(1, true, 0), screen(3, false, 1920)];
        let of = |asked| named(&two, asked);
        assert_eq!([of(r"\\.\DISPLAY3"), of(r"\\.\DISPLAY1"), of("2"), of("primary"), of(" ")], [2, 1, 2, 0, 0]);
        assert_eq!(pick(&two, of(r"\\.\DISPLAY9")), Some((0, false)), "unplugged: the main one");
    }

    #[test]
    fn windows_names_are_counted() {
        let of = |name: &str| number(&name.encode_utf16().chain([0, 0]).collect::<Vec<_>>());
        assert_eq!([of(r"\\.\DISPLAY1"), of(r"\\.\DISPLAY12"), of("WinDisc")], [1, 12, u32::MAX]);
    }

    #[test]
    fn the_screens_of_this_pc_have_one_main_one() {
        let all = all();
        // (A session without a desktop may have none.)
        if !all.is_empty() {
            assert_eq!(all.iter().filter(|s| s.main()).count(), 1);
            assert!(all.iter().all(|s| s.size().iter().all(|&n| n > 0)));
        }
    }
}
