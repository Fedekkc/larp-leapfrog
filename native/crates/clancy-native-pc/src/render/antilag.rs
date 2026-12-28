//! AMD's low latency mode, "Anti-Lag 2". Its driver holds the engine's thread right before a tick of the game reads the pads, for as long as the frame
//! that tick makes would only wait for the card. It is asked at every such tick ([`before_a_tick`]).
//!
//! It rests while pictures are made between the engine's, for those are paced already, and always while XeSS makes them, whose library has a low latency
//! of its own. If the player asks for it (`antilag2 = frame_gen`) it goes on beside FSR's. The driver then has to know where a frame's work ends
//! ([`frame_ends`]) and whether what is shown next is the engine's or made between ([`shows`]). Three threads speak to it so, as AMD means it: nothing
//! here makes one of them wait for another.
//!
//! Nothing is loaded before the option is on, and on another maker's card nothing happens but one line in the log.
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::OnceLock;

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

/// `APIData_v2`: what the driver is told of a frame while pictures are generated.
#[repr(C)]
struct Told {
    size: u32,
    version: u32,
    flags: u32,
    frame: u64,
    reserved: [u64; 19],
}
const _: () = assert!(size_of::<Told>() == 176);

/// What is shown next is said, and it is one that was made; a frame's work is all with the card.
const TYPE_SAID: u32 = 1 << 2;
const MADE: u32 = 1 << 3;
const ENDS: u32 = 1 << 5;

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
// SAFETY: AMD's own header has the thread that reads the pads, the one that draws and the one that shows call it, with nothing between them.
unsafe impl Send for Api {}
// SAFETY: as above.
unsafe impl Sync for Api {}

impl Api {
    fn table(&self) -> &Table {
        // SAFETY: a live interface; its first word is its table.
        unsafe { &**self.0.cast::<*const Table>() }
    }

    /// Holds the thread until the tick may begin. (Only this call does so, and only while the mode is on.)
    fn wait(&self) -> HRESULT {
        // SAFETY: a live interface; nothing at all is how the header asks for the wait.
        unsafe { (self.table().update)(self.0, std::ptr::null_mut()) }
    }

    fn tell(&self, flags: u32) -> HRESULT {
        let mut told = Told { size: size_of::<Told>() as u32, version: 2, flags, frame: 0, reserved: [0; 19] };
        // SAFETY: a live interface, and a structure that says its size and version.
        unsafe { (self.table().update)(self.0, (&raw mut told).cast()) }
    }

    /// The mode from here on: said when it changes, not with every frame.
    fn mode(&self, mode: u32) -> HRESULT {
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
/// Whether it goes on beside FSR's generated pictures, and whether it does so now: the driver is told of each picture then.
static BESIDE: AtomicBool = AtomicBool::new(false);
static TELLS: AtomicBool = AtomicBool::new(false);
static TICKS: AtomicU64 = AtomicU64::new(0);
/// What it was told of frames: taken, refused.
static TOLD: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
/// The interface, or why there is none; looked for when it is first wanted.
static API: OnceLock<Result<Api, String>> = OnceLock::new();

/// Off unless it is asked for: what it holds back can cost a frame or two a second. 2: beside FSR's frame generation too.
pub(crate) fn set(value: Option<f64>) {
    WANTED.store(value.is_some_and(|v| v != 0.0), Relaxed);
    BESIDE.store(value == Some(2.0), Relaxed);
}

/// Who makes pictures between the engine's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Between {
    Nobody,
    /// We do. (On AMD's cards that is by FSR.)
    Ours,
    Intel,
}

/// Whether it is to run.
fn runs(wanted: bool, beside: bool, between: Between) -> bool {
    wanted && (between == Between::Nobody || beside && between == Between::Ours)
}

/// The engine's thread, right before a tick reads the pads.
pub(super) fn before_a_tick(between: Between) {
    let runs = runs(WANTED.load(Relaxed), BESIDE.load(Relaxed), between);
    let ran = RUNS.load(Relaxed);
    if !runs && !ran {
        return;
    }
    let Ok(api) = API.get_or_init(|| {
        let api = super::card::get().ok_or_else(|| "there is no device".to_owned()).and_then(|card| load(&card.device));
        match &api {
            Ok(_) => tracing::info!("Anti-Lag 2: the driver has it"),
            Err(why) => tracing::info!("Anti-Lag 2: not there: {why}"),
        }
        api
    }) else {
        return;
    };
    let mut answer = HRESULT(0);
    if runs != ran {
        answer = api.mode(if runs { ON } else { OFF });
    }
    if runs && answer.is_ok() {
        answer = api.wait();
    }
    if answer.is_err() {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| tracing::warn!("Anti-Lag 2: the driver refuses: {answer:?} (said once)"));
        RUNS.store(false, Relaxed);
        TELLS.store(false, Relaxed);
        return;
    }
    TICKS.fetch_add(runs.into(), Relaxed);
    let generated = between != Between::Nobody;
    TELLS.store(runs && generated, Relaxed);
    if RUNS.swap(runs, Relaxed) != runs {
        let how = match (runs, generated) {
            (true, false) => "on",
            (true, true) => "on, beside FSR's generated pictures",
            (false, true) => "off while pictures are generated",
            (false, false) => "off",
        };
        tracing::info!("Anti-Lag 2: {how}");
    }
}

fn tells(flags: u32) {
    if !TELLS.load(Relaxed) {
        return;
    }
    if let Some(Ok(api)) = API.get() {
        let answer = api.tell(flags);
        TOLD[usize::from(answer.is_err())].fetch_add(1, Relaxed);
    }
}

/// The thread that draws has given the card the last of a frame, which goes to be shown now.
pub(super) fn frame_ends() {
    tells(ENDS);
}

/// The thread that shows, right before a present: whether the picture was made between two of the engine's.
pub(super) fn shows(made: bool) {
    tells(if made { TYPE_SAID | MADE } else { TYPE_SAID });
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
    let [told, refused] = TOLD.each_ref().map(|n| n.swap(0, Relaxed));
    (ticks > 0).then(|| {
        let of_frames = if told + refused > 0 { format!("; told {told} times of frames beside FSR's, refused {refused}") } else { String::new() };
        format!("Anti-Lag 2: asked before {ticks} ticks{of_frames}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_goes_on_beside_fsrs_pictures_only_if_asked_and_never_beside_intels() {
        use Between::*;
        assert_eq!([Nobody, Ours, Intel].map(|b| runs(true, false, b)), [true, false, false]);
        assert_eq!([Nobody, Ours, Intel].map(|b| runs(true, true, b)), [true, true, false]);
        assert_eq!([Nobody, Ours, Intel].map(|b| runs(false, false, b)), [false; 3]);
    }

    #[test]
    fn the_words_of_a_frame_lie_as_the_driver_reads_them() {
        use std::mem::offset_of;
        assert_eq!([offset_of!(Told, version), offset_of!(Told, flags), offset_of!(Told, frame), offset_of!(Told, reserved)], [4, 8, 16, 24]);
        assert_eq!([TYPE_SAID, TYPE_SAID | MADE, ENDS], [4, 12, 32]);
    }

    /// (On AMD's cards with a driver that has it; elsewhere it says why not.)
    #[test]
    fn a_driver_that_has_it_takes_both_words() {
        let Some(gpu) = crate::render::testgpu::Gpu::get() else { return };
        match load(&gpu.device) {
            Ok(api) => {
                assert!(api.mode(ON).is_ok());
                for _ in 0..3 {
                    assert!(api.wait().is_ok() && api.tell(ENDS).is_ok() && api.tell(TYPE_SAID | MADE).is_ok() && api.tell(TYPE_SAID).is_ok());
                }
                assert!(api.mode(OFF).is_ok());
                println!("the driver takes all of them");
            }
            Err(why) => println!("{why}"),
        }
    }
}
