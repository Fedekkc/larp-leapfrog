//! Fences: a 64-bit value and the events waiting for it. Nothing runs on a
//! GPU yet, so only signals (the title's, later our queues') move one.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::object::{self, E_NOTIMPL, FENCE, HRESULT, Iid, Object, S_OK, Table, This, guid};
use crate::resource::PAGEABLE_IIDS;

pub(crate) const FENCE_IIDS: [Iid; 4] = [
    guid(
        0x0a753dcf,
        0xc4d8,
        0x4b91,
        [0xad, 0xf6, 0xbe, 0x5a, 0x60, 0xd9, 0x5a, 0x76],
    ),
    PAGEABLE_IIDS[0],
    PAGEABLE_IIDS[1],
    PAGEABLE_IIDS[2],
];

#[repr(C)]
struct Fence {
    object: Object,
    /// Titles also read it straight from memory, at the fence's GPU
    /// address.
    value: AtomicU64,
    flags: u32,
    /// Fork (`crate::forkoverlap`): the value the card really reached. With
    /// `LARP_FORK_OVERLAP` off it always equals `value` and is not read.
    truth: AtomicU64,
    /// Fork: the value last shown ahead of the truth (`show_ahead`); 0 once
    /// the truth has reached it.
    ahead: AtomicU64,
    /// Events to set once the value reaches theirs (handles as integers).
    waiters: Mutex<Vec<(u64, usize)>>,
}

fn fence<'a>(this: This) -> &'a Fence {
    // SAFETY: called from fence methods only.
    unsafe { &*this.cast::<Fence>() }
}

pub(crate) extern "system" fn create(
    _: This,
    initial: u64,
    flags: u32,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    tracing::debug!(initial, flags, "fence: made");
    let fence = Box::new(Fence {
        object: Object::new(&FUNCTIONS),
        value: AtomicU64::new(initial),
        flags,
        truth: AtomicU64::new(initial),
        ahead: AtomicU64::new(0),
        waiters: Mutex::new(Vec::new()),
    });
    object::hand_out(FENCE, fence, iid, &FENCE_IIDS, out)
}

fn set_event(event: usize) {
    // SAFETY: the title passed an event handle.
    unsafe { windows_sys::Win32::System::Threading::SetEvent(event as *mut c_void) };
}

extern "system" fn query(this: This, iid: *const Iid, out: *mut This) -> HRESULT {
    object::answer(
        FENCE,
        iid,
        object::is(iid, &FENCE_IIDS).then_some(this),
        out,
    )
}
extern "system" fn release(this: This) -> u32 {
    object::release_boxed::<Fence>(this)
}
/// The title's call: the value.
extern "system" fn completed(this: This) -> u64 {
    let _zone = larp_tracy::zone_fine!("fence: completed value");
    fence(this).value.load(Ordering::Acquire)
}
/// The value, for the layer's own looks (with `LARP_FORK_OVERLAP`, the
/// card's true one, not the one shown to the title ahead of it).
pub(crate) fn value(this: This) -> u64 {
    let fence = fence(this);
    let shown = fence.value.load(Ordering::Acquire);
    // Only while a value is shown ahead (never without `LARP_FORK_OVERLAP`,
    // and never with no fence taken): the memory may also be moved by a
    // list's bottom-of-pipe write, which `truth` does not see, so the truth
    // is read only while the memory still holds the value shown ahead.
    if crate::forkoverlap::on() {
        let ahead = fence.ahead.load(Ordering::Acquire);
        if ahead != 0 && shown == ahead {
            return fence.truth.load(Ordering::Acquire).min(shown);
        }
    }
    shown
}

/// Fork: the card's true value and the one shown, for `crate::forkoverlap`.
#[allow(dead_code)]
pub(crate) fn truth_and_shown(this: This) -> (u64, u64) {
    let fence = fence(this);
    let shown = fence.value.load(Ordering::Acquire);
    let ahead = fence.ahead.load(Ordering::Acquire);
    if ahead != 0 && shown == ahead {
        (fence.truth.load(Ordering::Acquire).min(shown), shown)
    } else {
        (shown, shown)
    }
}

/// Fork: where the value lives (what the title polls, and what a list's
/// bottom-of-pipe write into the fence's memory writes).
pub(crate) fn value_address(this: This) -> usize {
    (&raw const fence(this).value) as usize
}

/// Fork (`crate::forkoverlap`): the title is shown `value` before the card
/// reaches it: memory, `GetCompletedValue` and the events waiting for it.
/// Never lowers what is shown; the truth stays.
pub(crate) fn show_ahead(this: This, value: u64) {
    let fence = fence(this);
    let mut waiters = fence.waiters.lock().unwrap_or_else(|e| e.into_inner());
    if fence.value.load(Ordering::Acquire) >= value {
        return;
    }
    fence.ahead.store(value, Ordering::Release);
    fence.value.store(value, Ordering::Release);
    waiters.retain(|&(wanted, event)| {
        let reached = wanted <= value;
        if reached {
            set_event(event);
        }
        !reached
    });
}
extern "system" fn set_event_on_completion(this: This, value: u64, event: *mut c_void) -> HRESULT {
    let _zone = larp_tracy::zone!("fence: SetEventOnCompletion");
    let fence = fence(this);
    let mut waiters = fence.waiters.lock().unwrap_or_else(|e| e.into_inner());
    if fence.value.load(Ordering::Acquire) >= value {
        if !event.is_null() {
            set_event(event as usize);
        }
        return S_OK;
    }
    if event.is_null() {
        // With submissions sent to the card and not waited for
        // (`crate::host::late`) the signal may be behind them: they are
        // settled, which sets it.
        if crate::host::late() {
            drop(waiters);
            crate::host::settle_for_fence();
            if fence.value.load(Ordering::Acquire) >= value {
                return S_OK;
            }
            tracing::warn!(value, "fence: a blocking wait (no event) is not implemented; refused");
            return E_NOTIMPL;
        }
        // shortcut: a null event means "block until reached"; nothing can
        // reach it while no GPU work runs, so fail instead of hanging.
        tracing::warn!(value, "fence: a blocking wait (no event) is not implemented; refused");
        return E_NOTIMPL;
    }
    waiters.push((value, event as usize));
    #[cfg(feature = "diagnostics")]
    crate::copystat::fence_asked(event as usize);
    S_OK
}
/// Moves the fence to `value` and sets the events that waited for it.
pub(crate) fn set(this: This, value: u64) {
    let fence = fence(this);
    let mut waiters = fence.waiters.lock().unwrap_or_else(|e| e.into_inner());
    fence.truth.store(value, Ordering::Release);
    // Fork: what was shown ahead of the card stays shown until the truth
    // passes it (only with `LARP_FORK_OVERLAP`; else exactly as before).
    let shown = if crate::forkoverlap::on() {
        let ahead = fence.ahead.load(Ordering::Acquire);
        if ahead > value {
            ahead
        } else {
            fence.ahead.store(0, Ordering::Release);
            value
        }
    } else {
        value
    };
    fence.value.store(shown, Ordering::Release);
    let value = shown;
    crate::framewaits::reached(this as usize, value);
    waiters.retain(|&(wanted, event)| {
        let reached = wanted <= value;
        if reached {
            set_event(event);
            #[cfg(feature = "diagnostics")]
            crate::copystat::fence_set(event);
        }
        !reached
    });
}
pub(crate) extern "system" fn signal(this: This, value: u64) -> HRESULT {
    set(this, value);
    // A queue may have waited for it: what it held runs now.
    crate::queue::release_held(false, crate::queue::Releaser::Fence);
    S_OK
}

extern "system" fn creation_flags(this: This) -> u32 {
    fence(this).flags
}
/// Where the value lives (GPU addresses are CPU addresses).
extern "system" fn gpu_address(this: This) -> u64 {
    (&raw const fence(this).value) as u64
}

/// IUnknown 3, object 4, device child 1, fence 3, fence 1 (2, a console
/// one among them).
static FUNCTIONS: Table<24> = {
    let mut f = object::d3d12_object(object::missing_table::<FENCE, 24>());
    f[0] = query as *const ();
    f[2] = release as *const ();
    f[7] = object::parent_device as *const (); // 0x38
    f[8] = completed as *const (); // 0x40
    f[9] = set_event_on_completion as *const (); // 0x48
    f[10] = signal as *const (); // 0x50
    f[11] = creation_flags as *const (); // 0x58
    f[12] = gpu_address as *const (); // 0x60
    Table(f)
};
