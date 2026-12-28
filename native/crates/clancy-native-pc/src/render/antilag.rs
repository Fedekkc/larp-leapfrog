//! AMD's low latency mode, "Anti-Lag 2". Its driver holds the engine's thread right before a tick of the game reads the pads, for as long as the frame
//! that tick makes would only wait for the card. It is asked at every such tick ([`before_a_tick`]) and rests while pictures are made between the
//! engine's, for those are paced already.
//!
//! Nothing is loaded before the option is on, and on another maker's card nothing happens but one line in the log.
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, PoisonError};

use windows::Win32::Graphics::Direct3D12::ID3D12Device;
use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
use windows::core::{GUID, HRESULT, Interface, s};

/// `IAmdExtAntiLagApi`.
const ANTI_LAG: GUID = GUID::from_u128(0x44085fbe_e839_40c5_bf38_0ebc5ab4d0a6);

/// `APIData_v1` of the SDK.
#[repr(C)]
struct Data {
    size: u32,
    version: u32,
    mode: u32,
    control: *const u8,
    control_len: u32,
    max_fps: u32,
}
const _: () = assert!(size_of::<Data>() == 32);

const ON: u32 = 1;
const OFF: u32 = 2;

/// `IUnknown` and `Update`.
#[repr(C)]
struct Table {
    _query: usize,
    _add: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    update: unsafe extern "system" fn(*mut c_void, *mut Data) -> HRESULT,
}

/// The driver's interface.
struct Api(*mut c_void);
// SAFETY: it is called by one thread at a time ([`API`]).
unsafe impl Send for Api {}

impl Api {
    fn table(&self) -> &Table {
        // SAFETY: a live interface; its first word is its table.
        unsafe { &**self.0.cast::<*const Table>() }
    }

    /// One frame's word to the driver, which returns when the tick may begin.
    fn update(&self, mode: u32) -> HRESULT {
        let mut data = Data { size: size_of::<Data>() as u32, version: 1, mode, control: std::ptr::null(), control_len: 0, max_fps: 0 };
        // SAFETY: a live interface, and a structure that says its size.
        unsafe { (self.table().update)(self.0, &mut data) }
    }
}

impl Drop for Api {
    fn drop(&mut self) {
        // SAFETY: the one reference this has.
        unsafe { (self.table().release)(self.0) };
    }
}

/// What the setting says.
static WANTED: AtomicBool = AtomicBool::new(false);
/// Whether the driver was last told that it is on.
static RUNS: AtomicBool = AtomicBool::new(false);
static TICKS: AtomicU64 = AtomicU64::new(0);
/// The interface, or why there is none; looked for when it is first wanted.
static API: OnceLock<Result<Mutex<Api>, String>> = OnceLock::new();

/// On by itself.
pub(crate) fn set(value: Option<f64>) {
    WANTED.store(value != Some(0.0), Relaxed);
}

/// What the driver is told at a tick; nothing where it is off and knows.
fn word(wanted: bool, generated: bool, runs: bool) -> Option<u32> {
    match wanted && !generated {
        true => Some(ON),
        false => runs.then_some(OFF),
    }
}

/// The engine's thread, right before a tick reads the pads.
pub(super) fn before_a_tick(generated: bool) {
    let Some(mode) = word(WANTED.load(Relaxed), generated, RUNS.load(Relaxed)) else { return };
    let Ok(api) = API.get_or_init(|| {
        let api = super::card::get().ok_or_else(|| "there is no device".to_owned()).and_then(|card| load(&card.device));
        match &api {
            Ok(_) => tracing::info!("Anti-Lag 2: the driver has it"),
            Err(why) => tracing::info!("Anti-Lag 2: not there: {why}"),
        }
        api.map(Mutex::new)
    }) else {
        return;
    };
    let answer = api.lock().unwrap_or_else(PoisonError::into_inner).update(mode);
    if answer.is_err() {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| tracing::warn!("Anti-Lag 2: the driver refuses: {answer:?} (said once)"));
        RUNS.store(false, Relaxed);
        return;
    }
    TICKS.fetch_add((mode == ON).into(), Relaxed);
    if RUNS.swap(mode == ON, Relaxed) != (mode == ON) {
        tracing::info!("Anti-Lag 2: {}", if mode == ON { "on" } else if generated { "off while pictures are generated" } else { "off" });
    }
}

fn load(device: &ID3D12Device) -> Result<Api, String> {
    type Create = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
    // SAFETY: the driver's own module, which is there where the device is one of its; its export has this signature.
    unsafe {
        let driver = GetModuleHandleA(s!("amdxc64.dll")).map_err(|_| "the card is not AMD's")?;
        let create = GetProcAddress(driver, s!("AmdExtD3DCreateInterface")).ok_or("the driver has no such interface")?;
        let create: Create = std::mem::transmute(create);
        let mut api = std::ptr::null_mut();
        let answer = create(device.as_raw(), &ANTI_LAG, &mut api);
        if answer.is_err() || api.is_null() {
            return Err(format!("the driver has no such interface ({answer:?})"));
        }
        Ok(Api(api))
    }
}

/// For the menu: nothing while it runs, else why it does not.
pub(crate) fn status() -> String {
    if !WANTED.load(Relaxed) || RUNS.load(Relaxed) {
        return String::new();
    }
    match API.get() {
        Some(Err(_)) => String::new(),
        _ if super::reflex::generated() => clancy_native_core::i18n::text("status.antilag2_frame_generation").to_owned(),
        _ => String::new(),
    }
}

pub(super) fn line() -> Option<String> {
    let ticks = TICKS.swap(0, Relaxed);
    (ticks > 0).then(|| format!("Anti-Lag 2: asked before {ticks} ticks"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_rests_while_pictures_are_generated_and_is_told_so_once() {
        assert_eq!(word(true, false, false), Some(ON));
        assert_eq!(word(true, false, true), Some(ON));
        assert_eq!(word(true, true, true), Some(OFF));
        assert_eq!(word(true, true, false), None);
        assert_eq!(word(false, false, true), Some(OFF));
        assert_eq!(word(false, false, false), None);
    }

    /// (On AMD's cards with a driver that has it; elsewhere it says why not.)
    #[test]
    fn a_driver_that_has_it_takes_both_words() {
        let Some(gpu) = crate::render::testgpu::Gpu::get() else { return };
        match load(&gpu.device) {
            Ok(api) => assert!(api.update(ON).is_ok() && api.update(OFF).is_ok()),
            Err(why) => println!("{why}"),
        }
    }
}
