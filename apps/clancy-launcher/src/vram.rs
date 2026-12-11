//! [larp-leapfrog] The card's memory now, for the cockpit's gauge: the budget Windows gives a
//! process on the adapter (DXGI's `QueryVideoMemoryInfo`, local segment: the figure the game's
//! own "card memory" line compares against) and what is in use on that adapter by every process
//! (the performance counter `\GPU Adapter Memory(*)\Dedicated Usage` of its LUID: DXGI's own
//! usage is this launcher's only, a few MB). DXGI is loaded at run time (`dxgi.dll`, no import
//! library) and its objects called through their tables, as `windows-sys` has no COM.
//!
//! Read on a thread of its own every few seconds ([`watch`]); the window is told only when the
//! numbers move, so that it paints nothing while they hold.

use std::ffi::c_void;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use windows_sys::core::{GUID, HRESULT};

/// The card's memory as last read (MB).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Vram {
    /// The adapter's name (`AMD Radeon RX 6600`).
    pub adapter: String,
    /// Its own memory.
    pub dedicated_mb: u32,
    /// The budget Windows gives a process on it (local segment).
    pub budget_mb: u32,
    /// In use on it by every process (`None`: the counter could not be read).
    pub used_mb: Option<u32>,
}

const IID_IDXGI_FACTORY1: GUID = GUID::from_u128(0x770aae78_f26f_4dba_a829_253c83d1b387);
const IID_IDXGI_ADAPTER3: GUID = GUID::from_u128(0x645967a4_1392_4310_a798_8053ce3e93fd);
const DXGI_ADAPTER_FLAG_SOFTWARE: u32 = 2;
const DXGI_MEMORY_SEGMENT_GROUP_LOCAL: u32 = 0;

#[repr(C)]
struct AdapterDesc1 {
    description: [u16; 128],
    vendor_id: u32,
    device_id: u32,
    sub_sys_id: u32,
    revision: u32,
    dedicated_video_memory: usize,
    dedicated_system_memory: usize,
    shared_system_memory: usize,
    luid_low: u32,
    luid_high: i32,
    flags: u32,
}

#[repr(C)]
#[derive(Default)]
struct MemoryInfo {
    budget: u64,
    current_usage: u64,
    available_for_reservation: u64,
    current_reservation: u64,
}

type Object = *mut c_void;

/// The `n`th entry of a COM object's table.
///
/// # Safety
/// `obj` is a live COM object whose table has more than `n` entries.
unsafe fn method(obj: Object, n: usize) -> *const c_void {
    // SAFETY: a COM object starts with the pointer to its table of functions.
    unsafe { *(*(obj as *const *const *const c_void)).add(n) }
}

/// `IUnknown::Release`.
///
/// # Safety
/// `obj` is a live COM object this code holds a reference to.
unsafe fn release(obj: Object) {
    // SAFETY: Release is entry 2 of every COM table.
    unsafe {
        let f: unsafe extern "system" fn(Object) -> u32 = std::mem::transmute(method(obj, 2));
        f(obj);
    }
}

/// An adapter of DXGI, held between reads.
struct Adapter {
    adapter3: Object,
    name: String,
    dedicated_mb: u32,
    /// The counter's instance prefix of its LUID (`luid_0x00000000_0x0000d1a2`).
    luid: String,
}

impl Drop for Adapter {
    fn drop(&mut self) {
        // SAFETY: the reference taken by QueryInterface, released once.
        unsafe { release(self.adapter3) };
    }
}

/// The adapter with the most memory of its own, not the software one; `None` without DXGI.
fn adapter() -> Option<Adapter> {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    let dll = crate::paths::wide("dxgi.dll");
    // SAFETY: a terminated name; the module stays loaded for the process (never freed).
    let module = unsafe { LoadLibraryW(dll.as_ptr()) };
    if module.is_null() {
        return None;
    }
    // SAFETY: a terminated ANSI name of the module's export.
    let create = unsafe { GetProcAddress(module, c"CreateDXGIFactory1".as_ptr().cast()) }?;
    // SAFETY: CreateDXGIFactory1's own signature.
    let create: unsafe extern "system" fn(*const GUID, *mut Object) -> HRESULT = unsafe { std::mem::transmute(create) };
    let mut factory: Object = std::ptr::null_mut();
    // SAFETY: the IID and a place for the interface.
    if unsafe { create(&IID_IDXGI_FACTORY1, &mut factory) } < 0 || factory.is_null() {
        return None;
    }
    let mut best: Option<(usize, Object, AdapterDesc1)> = None;
    for i in 0..16u32 {
        let mut a: Object = std::ptr::null_mut();
        // SAFETY: IDXGIFactory1::EnumAdapters1 is entry 12 of its table.
        let enum_adapters: unsafe extern "system" fn(Object, u32, *mut Object) -> HRESULT = unsafe { std::mem::transmute(method(factory, 12)) };
        // SAFETY: the factory, an index, a place for the adapter.
        if unsafe { enum_adapters(factory, i, &mut a) } < 0 || a.is_null() {
            break;
        }
        // SAFETY: zeroed is a valid description (plain numbers).
        let mut desc: AdapterDesc1 = unsafe { std::mem::zeroed() };
        // SAFETY: IDXGIAdapter1::GetDesc1 is entry 10 of its table.
        let get_desc: unsafe extern "system" fn(Object, *mut AdapterDesc1) -> HRESULT = unsafe { std::mem::transmute(method(a, 10)) };
        // SAFETY: the adapter and a description of the layout DXGI writes.
        let ok = unsafe { get_desc(a, &mut desc) } >= 0;
        if ok && desc.flags & DXGI_ADAPTER_FLAG_SOFTWARE == 0 && best.as_ref().is_none_or(|b| desc.dedicated_video_memory > b.0) {
            if let Some((_, old, _)) = best.take() {
                // SAFETY: the adapter set aside, released once.
                unsafe { release(old) };
            }
            best = Some((desc.dedicated_video_memory, a, desc));
        } else {
            // SAFETY: an adapter not kept, released once.
            unsafe { release(a) };
        }
    }
    // SAFETY: the factory, released once.
    unsafe { release(factory) };
    let (_, a, desc) = best?;
    let mut a3: Object = std::ptr::null_mut();
    // SAFETY: QueryInterface is entry 0 of every COM table.
    let query: unsafe extern "system" fn(Object, *const GUID, *mut Object) -> HRESULT = unsafe { std::mem::transmute(method(a, 0)) };
    // SAFETY: the adapter, the IID of IDXGIAdapter3 (Windows 10), a place for it.
    let hr = unsafe { query(a, &IID_IDXGI_ADAPTER3, &mut a3) };
    // SAFETY: the adapter of EnumAdapters1, released once (the new interface holds its own).
    unsafe { release(a) };
    if hr < 0 || a3.is_null() {
        return None;
    }
    let len = desc.description.iter().position(|&c| c == 0).unwrap_or(desc.description.len());
    Some(Adapter {
        adapter3: a3,
        name: String::from_utf16_lossy(&desc.description[..len]).trim().to_owned(),
        dedicated_mb: (desc.dedicated_video_memory >> 20) as u32,
        luid: format!("luid_0x{:08x}_0x{:08x}", desc.luid_high as u32, desc.luid_low),
    })
}

impl Adapter {
    /// The budget of this process on the adapter's own memory (MB).
    fn budget_mb(&self) -> Option<u32> {
        let mut info = MemoryInfo::default();
        // SAFETY: IDXGIAdapter3::QueryVideoMemoryInfo is entry 14 of its table.
        let f: unsafe extern "system" fn(Object, u32, u32, *mut MemoryInfo) -> HRESULT = unsafe { std::mem::transmute(method(self.adapter3, 14)) };
        // SAFETY: node 0, the local segment, a structure of the layout DXGI writes.
        let ok = unsafe { f(self.adapter3, 0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info) } >= 0;
        ok.then_some((info.budget >> 20) as u32)
    }
}

/// The performance counter of the adapters' dedicated memory in use, held between reads.
struct Counter {
    query: *mut c_void,
    counter: *mut c_void,
}

impl Counter {
    fn open() -> Option<Counter> {
        use windows_sys::Win32::System::Performance::{PdhAddEnglishCounterW, PdhCollectQueryData, PdhOpenQueryW};
        let mut query = std::ptr::null_mut();
        // SAFETY: the live data (no log file), a place for the query.
        if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) } != 0 {
            return None;
        }
        let path = crate::paths::wide(r"\GPU Adapter Memory(*)\Dedicated Usage");
        let mut counter = std::ptr::null_mut();
        // SAFETY: the query, a terminated English path, a place for the counter.
        if unsafe { PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) } != 0 {
            // SAFETY: the query just opened, closed once.
            unsafe { windows_sys::Win32::System::Performance::PdhCloseQuery(query) };
            return None;
        }
        // SAFETY: the query; a first sample (an instant counter needs one).
        unsafe { PdhCollectQueryData(query) };
        Some(Counter { query, counter })
    }

    /// Bytes in use on the instances whose name starts with `luid` (MB).
    fn used_mb(&self, luid: &str) -> Option<u32> {
        use windows_sys::Win32::System::Performance::{PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_LARGE, PDH_MORE_DATA, PdhCollectQueryData, PdhGetFormattedCounterArrayW};
        // SAFETY: the query opened by `open`.
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return None;
        }
        let (mut size, mut count) = (0u32, 0u32);
        // SAFETY: asking the size: no buffer.
        let r = unsafe { PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_LARGE, &mut size, &mut count, std::ptr::null_mut()) };
        if r != PDH_MORE_DATA || size == 0 {
            return None;
        }
        // Items first, their names after them in the same buffer: aligned for the items.
        let item = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        let mut buf: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); (size as usize).div_ceil(item)];
        // SAFETY: a buffer of at least `size` bytes, aligned for the items.
        if unsafe { PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_LARGE, &mut size, &mut count, buf.as_mut_ptr()) } != 0 {
            return None;
        }
        let mut total: i64 = 0;
        let mut any = false;
        for it in buf.iter().take(count as usize) {
            if it.szName.is_null() || it.FmtValue.CStatus > 1 {
                continue;
            }
            // SAFETY: a terminated name inside the buffer, alive while `buf` is.
            let name = unsafe {
                let mut n = 0;
                while *it.szName.add(n) != 0 {
                    n += 1;
                }
                String::from_utf16_lossy(std::slice::from_raw_parts(it.szName, n))
            };
            if name.to_ascii_lowercase().starts_with(luid) {
                // SAFETY: PDH_FMT_LARGE fills the 64-bit member.
                total += unsafe { it.FmtValue.Anonymous.largeValue };
                any = true;
            }
        }
        any.then(|| (total.max(0) >> 20) as u32)
    }
}

impl Drop for Counter {
    fn drop(&mut self) {
        // SAFETY: the query opened by `open`, closed once.
        unsafe { windows_sys::Win32::System::Performance::PdhCloseQuery(self.query) };
    }
}

/// Whether two reads differ enough to be shown (64 MB, or the adapter or budget changed).
pub fn moved(a: &Vram, b: &Vram) -> bool {
    let far = |x: Option<u32>, y: Option<u32>| match (x, y) {
        (Some(x), Some(y)) => x.abs_diff(y) >= 64,
        (x, y) => x.is_some() != y.is_some(),
    };
    a.adapter != b.adapter || a.budget_mb.abs_diff(b.budget_mb) >= 64 || far(a.used_mb, b.used_mb)
}

/// The card's memory read every `every` on a thread of its own; each read that [`moved`] from
/// the last sent, then `wake` called (the window's repaint). Ends when the receiver is dropped,
/// or at once where there is no DXGI (nothing is ever sent).
pub fn watch(every: Duration, wake: impl Fn() + Send + 'static) -> Receiver<Vram> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let Some(adapter) = adapter() else { return };
        let counter = Counter::open();
        let mut last: Option<Vram> = None;
        loop {
            let now = Vram {
                adapter: adapter.name.clone(),
                dedicated_mb: adapter.dedicated_mb,
                budget_mb: adapter.budget_mb().unwrap_or(0),
                used_mb: counter.as_ref().and_then(|c| c.used_mb(&adapter.luid)),
            };
            if last.as_ref().is_none_or(|l| moved(l, &now)) {
                if tx.send(now.clone()).is_err() {
                    return;
                }
                wake();
                last = Some(now);
            }
            std::thread::sleep(every);
        }
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_real_move_is_shown() {
        let a = Vram { adapter: "X".into(), dedicated_mb: 8176, budget_mb: 7400, used_mb: Some(5000) };
        let mut b = a.clone();
        b.used_mb = Some(5040);
        assert!(!moved(&a, &b));
        b.used_mb = Some(5100);
        assert!(moved(&a, &b));
        b.used_mb = None;
        assert!(moved(&a, &b));
        let mut c = a.clone();
        c.budget_mb = 7300;
        assert!(moved(&a, &c));
    }
}
