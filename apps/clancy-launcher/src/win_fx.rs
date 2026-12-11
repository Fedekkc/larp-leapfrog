//! [larp-leapfrog] The window's look on Windows: dark mode, round corners, and Windows 11's
//! system backdrop (acrylic or Mica Alt) behind the launcher's translucent panels. Where the
//! backdrop is not there (Windows 10, Windows 11 before 22H2 but for Mica, transparency effects
//! turned off, or the player's choice), the window paints its own opaque gradient instead.

use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::Foundation::{HWND, LPARAM};

/// The window's background, as `launcher.ini` (`lf_backdrop`) keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backdrop {
    Acrylic,
    MicaAlt,
    Solid,
}

impl Backdrop {
    pub fn of(value: &str) -> Backdrop {
        match value {
            "mica" => Backdrop::MicaAlt,
            "solid" => Backdrop::Solid,
            _ => Backdrop::Acrylic,
        }
    }
}

/// Whether the system backdrop shows behind the window (the panels can be see-through).
static GLASS: AtomicBool = AtomicBool::new(false);

pub fn glass_active() -> bool {
    GLASS.load(Ordering::Relaxed)
}

const DWMWA_USE_IMMERSIVE_DARK_MODE_OLD: u32 = 19;
const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
/// Windows 11 21H2's own attribute for Mica (before `DWMWA_SYSTEMBACKDROP_TYPE`).
const DWMWA_MICA_EFFECT: u32 = 1029;
const DWMWCP_ROUND: u32 = 2;
const DWMSBT_NONE: u32 = 1;
const DWMSBT_TRANSIENTWINDOW: u32 = 3;
const DWMSBT_TABBEDWINDOW: u32 = 4;

fn reg_dword(root: windows_sys::Win32::System::Registry::HKEY, key: &str, value: &str) -> Option<u32> {
    use windows_sys::Win32::System::Registry::{RRF_RT_REG_DWORD, RegGetValueW};
    let (k, v) = (crate::paths::wide(key), crate::paths::wide(value));
    let mut data = 0u32;
    let mut size = 4u32;
    // SAFETY: terminated names; a DWORD and its size as the output.
    let r = unsafe { RegGetValueW(root, k.as_ptr(), v.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&raw mut data).cast(), &mut size) };
    (r == 0).then_some(data)
}

fn reg_text(root: windows_sys::Win32::System::Registry::HKEY, key: &str, value: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{RRF_RT_REG_SZ, RegGetValueW};
    let (k, v) = (crate::paths::wide(key), crate::paths::wide(value));
    let mut buf = [0u16; 64];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: terminated names; a buffer and its size in bytes as the output.
    let r = unsafe { RegGetValueW(root, k.as_ptr(), v.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut size) };
    if r != 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

/// Windows' build number (22000: Windows 11; 22621: 22H2, with `DWMWA_SYSTEMBACKDROP_TYPE`).
pub fn build() -> u32 {
    use windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE;
    reg_text(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber").and_then(|t| t.trim().parse().ok()).unwrap_or(0)
}

/// Whether Windows' transparency effects are on (Settings > Personalization > Colors).
pub fn transparency_on() -> bool {
    use windows_sys::Win32::System::Registry::HKEY_CURRENT_USER;
    reg_dword(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "EnableTransparency").is_none_or(|v| v != 0)
}

/// Whether the system backdrop can be had here at all (for the Appearance card's note).
pub fn backdrop_available() -> bool {
    build() >= 22000 && transparency_on()
}

/// The visible windows of this thread (the launcher's one).
fn windows() -> Vec<HWND> {
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumThreadWindows, IsWindowVisible};
    unsafe extern "system" fn each(hwnd: HWND, list: LPARAM) -> windows_sys::core::BOOL {
        // SAFETY: `list` is the vector `windows` passes, alive through the enumeration.
        unsafe {
            if IsWindowVisible(hwnd) != 0 {
                (*(list as *mut Vec<HWND>)).push(hwnd);
            }
        }
        1
    }
    let mut list: Vec<HWND> = Vec::new();
    // SAFETY: the windows of this thread, each given to `each` with the vector.
    unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(each), (&raw mut list) as LPARAM) };
    list
}

fn set(hwnd: HWND, attribute: u32, value: u32) -> bool {
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    // SAFETY: a window of this thread; an attribute of four bytes.
    unsafe { DwmSetWindowAttribute(hwnd, attribute, (&raw const value).cast(), 4) == 0 }
}

/// Dark mode, round corners and `want`'s backdrop on the launcher's window; whether the
/// backdrop is on (the panels can then be see-through). Call from the window's thread, once it
/// shows, and again when the choice changes.
pub fn apply(want: Backdrop) -> bool {
    use windows_sys::Win32::Graphics::Dwm::DwmExtendFrameIntoClientArea;
    use windows_sys::Win32::UI::Controls::MARGINS;
    let build = build();
    let can = build >= 22000 && transparency_on() && want != Backdrop::Solid;
    let mut glass = false;
    for hwnd in windows() {
        if !set(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, 1) {
            set(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE_OLD, 1);
        }
        set(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND);
        if !can {
            if build >= 22621 {
                set(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_NONE);
            } else if build >= 22000 {
                set(hwnd, DWMWA_MICA_EFFECT, 0);
            }
            continue;
        }
        // The frame over the whole window: the backdrop shows where the window is see-through.
        let m = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
        // SAFETY: a window of this thread; the margins live through the call.
        unsafe { DwmExtendFrameIntoClientArea(hwnd, &m) };
        let kind = if want == Backdrop::MicaAlt { DWMSBT_TABBEDWINDOW } else { DWMSBT_TRANSIENTWINDOW };
        let ok = if build >= 22621 {
            set(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, kind) || set(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TABBEDWINDOW)
        } else {
            // Windows 11 21H2: only Mica, by its own attribute.
            set(hwnd, DWMWA_MICA_EFFECT, 1)
        };
        glass |= ok;
    }
    GLASS.store(glass, Ordering::Relaxed);
    glass
}
