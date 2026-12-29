//! larp-leapfrog 3: the card's time of the lists that bring a picture to the window ([`super::screen`]), for [`super::fork_passes`]. They are none of the
//! engine's lists, so the renderer's clock has no place for them. In them: the finished picture, the menu and overlay, and pictures in between that the
//! renderer makes itself (not Intel's, whose library has lists of its own).
use std::ffi::c_void;
use std::sync::{Mutex, OnceLock, PoisonError};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::{clock, fork_passes};
use crate::d3d::err;

/// Such lists that have a place, by themselves (there are eight for each of two queues).
const LISTS: usize = 32;
/// The kind of all of it, as [`clock::part`] would number it.
const KIND: u64 = 0x6c66_7061_7373_0001;
pub(super) const NAME: &str = "our own: the picture for the window";

struct Window {
    heap: ID3D12QueryHeap,
    answers: ID3D12Resource,
    seen: usize,
    /// The list of each place, and whether it has a first timestamp (1), or both (2).
    lists: Mutex<Vec<(usize, u8)>>,
}

// SAFETY: D3D12 objects are free-threaded; a list's places are its own.
unsafe impl Send for Window {}
// SAFETY: as above.
unsafe impl Sync for Window {}

impl Window {
    fn new(device: &ID3D12Device) -> Result<Window, String> {
        let count = (2 * LISTS) as u32;
        let of = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: count, NodeMask: 0 };
        let there = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
        let desc = super::space::buffer_desc(u64::from(count) * 8, D3D12_RESOURCE_FLAG_NONE);
        let (mut heap, mut answers): (Option<ID3D12QueryHeap>, Option<ID3D12Resource>) = (None, None);
        let mut seen: *mut c_void = std::ptr::null_mut();
        // SAFETY: plain creations; the descriptions live for the calls. The buffer stays mapped as long as it lives.
        unsafe {
            device.CreateQueryHeap(&of, &mut heap).map_err(err("timestamps"))?;
            device
                .CreateCommittedResource(&there, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut answers)
                .map_err(err("room for timestamps"))?;
            let (heap, answers) = (heap.ok_or("no timestamps")?, answers.ok_or("no room for timestamps")?);
            answers.Map(0, None, Some(&mut seen)).map_err(err("timestamps for the processor"))?;
            Ok(Window { heap, answers, seen: seen as usize, lists: Mutex::default() })
        }
    }

    /// A list was begun anew: the card is through with what was in it, which is handed on. `looks`: it gets timestamps again.
    fn begins(&self, list: &ID3D12GraphicsCommandList7, looks: bool) -> Option<[u64; 2]> {
        let mut lists = self.lists.lock().unwrap_or_else(PoisonError::into_inner);
        let own = list.as_raw() as usize;
        let i = match lists.iter().position(|l| l.0 == own) {
            Some(i) => i,
            None if looks && lists.len() < LISTS => {
                lists.push((own, 0));
                lists.len() - 1
            }
            None => return None,
        };
        // SAFETY: the answers of this list, which the card has written.
        let before = (lists[i].1 == 2).then(|| unsafe { ((self.seen + 16 * i) as *const [u64; 2]).read_volatile() });
        lists[i].1 = u8::from(looks);
        if looks {
            // SAFETY: a list that is open; a place of its own in the heap.
            unsafe { list.EndQuery(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, 2 * i as u32) };
        }
        before
    }

    /// It is closed next.
    fn ends(&self, list: &ID3D12GraphicsCommandList7) {
        let mut lists = self.lists.lock().unwrap_or_else(PoisonError::into_inner);
        let own = list.as_raw() as usize;
        let Some(i) = lists.iter().position(|l| *l == (own, 1)) else { return };
        // SAFETY: as above; the answers have a place for each.
        unsafe {
            list.EndQuery(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, 2 * i as u32 + 1);
            list.ResolveQueryData(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, 2 * i as u32, 2, &self.answers, 16 * i as u64);
        }
        lists[i].1 = 2;
    }
}

static ALL: OnceLock<Option<Window>> = OnceLock::new();

/// A list for the window was begun anew.
#[inline]
pub(super) fn begins(device: &ID3D12Device, list: &ID3D12GraphicsCommandList7) {
    if !fork_passes::on() {
        return;
    }
    let all = ALL.get_or_init(|| Window::new(device).inspect_err(|why| tracing::warn!("leapfrog3: the window's lists are not timed: {why}")).ok());
    if let Some(at) = all.as_ref().and_then(|w| w.begins(list, clock::running().is_some())) {
        fork_passes::landed(fork_passes::WINDOW, &[KIND], &at);
    }
}

/// It is closed next.
#[inline]
pub(super) fn ends(list: &ID3D12GraphicsCommandList7) {
    if fork_passes::on()
        && let Some(Some(w)) = ALL.get()
    {
        w.ends(list);
    }
}

/// For the clock's names.
pub(super) fn name(names: &mut std::collections::HashMap<u64, String>) {
    names.insert(KIND, NAME.into());
}

#[cfg(test)]
mod tests {
    use super::super::testgpu::Gpu;
    use super::*;

    /// (Where there is no card nothing is tested.)
    #[test]
    fn a_list_for_the_window_is_timed_when_it_is_begun_again() {
        let Some(gpu) = Gpu::get() else { return };
        let w = Window::new(&gpu.device).expect("timestamps");
        let mut own = None;
        let mut run = |looks: bool| {
            let mut before = None;
            gpu.run(|list| {
                let list: ID3D12GraphicsCommandList7 = list.cast().unwrap();
                before = w.begins(own.as_ref().unwrap_or(&list), false);
                if looks {
                    w.begins(&list, true);
                    w.ends(&list);
                }
                own = Some(list);
            });
            before
        };
        assert_eq!(run(true), None);
        let [from, to] = run(false).expect("two timestamps");
        assert!(from > 0 && from <= to);
        assert_eq!(run(false), None, "once is enough");
        assert!(gpu.complaints().is_empty(), "{:?}", gpu.complaints());
    }
}
