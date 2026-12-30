//! What Windows has moved out of the card's memory (`docs/PC_RENDER.md`, "What Windows moved out comes back").
//!
//! For a moment the programs of a PC want more of the card than it has: Windows puts some of it into ordinary memory, where the card reads it over the
//! bus, and leaves it there when there is room again. Its answer to a program that asks how much it has (DXGI's) counts that as if it still lay on the card.
//! The counters Task Manager reads know better: the PC's memory that this process has in use for the card grows by it.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, Once, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12Pageable};
use windows_sys::Win32::System::Performance::*;

use super::card;

/// How often the counters are read.
const EVERY: Duration = Duration::from_secs(3);

/// Less than this is not spoken of: the two answers it is the difference of are not from the same moment.
pub(crate) const WORTH_A_WORD: u64 = 64 << 20;
/// Still outside the card after file textures moved: reclaim active render targets and ray heaps.
pub(super) const RECLAIM_OUTSIDE: u64 = 128 << 20;
/// Outside threshold that triggers a hot-resource residency reclaim even when VRAM is at/over budget
/// (e.g. 8 GB cards where WDDM demoted hot render targets during a mission/cutscene spike and never promotes them back).
pub(super) const RECLAIM_FORCED_OUTSIDE: u64 = 256 << 20;
/// Room required under the card's budget to reclaim demoted allocations on the normal path.
pub(super) const RECLAIM_ROOM: u64 = 128 << 20;
/// Minimum interval between routine reclaim passes.
const RECLAIM_COOLDOWN: Duration = Duration::from_secs(60);
/// Shorter cooldown when Windows just evicted another >= 32 MiB since the last reclaim pass.
const RECLAIM_SPIKE_COOLDOWN: Duration = Duration::from_secs(10);
const RECLAIM_SPIKE_BYTES: u64 = 32 << 20;
/// Pageables evicted and made resident together per batch.
const RECLAIM_CHUNK: usize = 16;

static BYTES: AtomicU64 = AtomicU64::new(0);
static RECLAIM_WANTED: AtomicBool = AtomicBool::new(false);
static LAST_RECLAIM: Mutex<Option<(Instant, u64)>> = Mutex::new(None);

/// Bytes of ours that count as the card's and lie outside, when that was looked at last.
pub(crate) fn bytes() -> u64 {
    BYTES.load(Relaxed)
}

/// `CLANCY_CARD_RECLAIM=0`: never evict and re-make-resident active render targets/ray heaps.
pub(super) fn reclaim_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| !std::env::var("CLANCY_CARD_RECLAIM").is_ok_and(|v| matches!(v.trim(), "0" | "off")))
}

/// How often, and how far apart, memory that was put away is asked back before that is given up.
pub(super) const TRIES: u32 = 200;
pub(super) const BETWEEN: Duration = Duration::from_millis(5);
/// Some did not come back.
static BROKEN: AtomicBool = AtomicBool::new(false);

pub(super) fn until_it_works(tries: u32, between: Duration, mut does: impl FnMut() -> bool) -> bool {
    (0..tries).any(|n| {
        if n > 0 {
            std::thread::sleep(between);
        }
        does()
    })
}

/// Schedules a one-shot residency reclaim at the next frame boundary.
pub(super) fn ask_reclaim() {
    if reclaim_on() {
        RECLAIM_WANTED.store(true, Relaxed);
    }
}

/// Takes a pending reclaim request, or triggers one automatically when significant VRAM has been
/// demoted to system RAM (`outside >= RECLAIM_OUTSIDE` with headroom, or `outside >= RECLAIM_FORCED_OUTSIDE`
/// on a full card so hot render targets are promoted back ahead of cold textures), respecting cooldown.
///
/// (larp-leapfrog 3: who asks says whether there is headroom, [`has_headroom`] or with `CLANCY_FORK_RECLAIM=1` the fork's count
/// ([`super::fork_owner::fits`]); `outside` is what the fork believes of the counter ([`super::fork_room::outside`]). Never again once memory did not
/// come back ([`BROKEN`]).)
pub(super) fn take_reclaim_if_needed(outside: u64, has_headroom: bool) -> bool {
    if !reclaim_on() || BROKEN.load(Relaxed) {
        return false;
    }
    let requested = RECLAIM_WANTED.swap(false, Relaxed);
    if !should_reclaim(requested, outside, has_headroom) {
        return false;
    }
    let mut last = LAST_RECLAIM.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((when, prev_outside)) = *last {
        let spiked = outside >= prev_outside.saturating_add(RECLAIM_SPIKE_BYTES);
        let wait = if spiked { RECLAIM_SPIKE_COOLDOWN } else { RECLAIM_COOLDOWN };
        if when.elapsed() < wait {
            return false;
        }
    }
    *last = Some((Instant::now(), outside));
    true
}

/// Upstream's headroom for the normal path: [`RECLAIM_ROOM`] under the card's budget.
pub(super) fn has_headroom(used: u64, room: u64) -> bool {
    used.saturating_add(RECLAIM_ROOM) <= room
}

/// Upstream's rule (3.1.6), by itself for the tests.
fn should_reclaim(requested: bool, outside: u64, has_headroom: bool) -> bool {
    (requested && outside >= RECLAIM_OUTSIDE && has_headroom) || (outside >= RECLAIM_OUTSIDE && has_headroom) || outside >= RECLAIM_FORCED_OUTSIDE
}

/// Evicts and immediately makes resident `items` in small batches while the GPU is idle,
/// prompting WDDM to promote allocations that were demoted to system RAM back into local VRAM.
/// When `cold` is non-empty, its residency priority is lowered first so WDDM evicts cold textures
/// rather than the hot render targets being promoted.
/// Returns `(reclaimed_count, reclaimed_bytes)`.
pub(super) fn reclaim_pageables(device: &ID3D12Device, items: &[(ID3D12Pageable, u64)], cold: &[ID3D12Pageable]) -> (usize, u64) {
    use windows::Win32::Graphics::Direct3D12::{
        D3D12_RESIDENCY_PRIORITY_HIGH, D3D12_RESIDENCY_PRIORITY_LOW, ID3D12Device1,
    };
    use windows::core::Interface;
    if let Ok(dev1) = device.cast::<ID3D12Device1>() {
        if !cold.is_empty() {
            let list: Vec<Option<ID3D12Pageable>> = cold.iter().map(|p| Some(p.clone())).collect();
            let prios = vec![D3D12_RESIDENCY_PRIORITY_LOW; list.len()];
            // SAFETY: live pageables; both slices live for the call.
            let _ = unsafe { dev1.SetResidencyPriority(list.len() as u32, list.as_ptr(), prios.as_ptr()) };
        }
        if !items.is_empty() {
            let list: Vec<Option<ID3D12Pageable>> = items.iter().map(|(p, _)| Some(p.clone())).collect();
            let prios = vec![D3D12_RESIDENCY_PRIORITY_HIGH; list.len()];
            // SAFETY: live pageables; both slices live for the call.
            let _ = unsafe { dev1.SetResidencyPriority(list.len() as u32, list.as_ptr(), prios.as_ptr()) };
        }
    }
    let (mut count, mut bytes) = (0usize, 0u64);
    for chunk in items.chunks(RECLAIM_CHUNK) {
        let list: Vec<Option<ID3D12Pageable>> = chunk.iter().map(|(p, _)| Some(p.clone())).collect();
        // SAFETY: caller holds all queues idle; every pageable in `list` is live for the call.
        // Evict + MakeResident preserves contents and GPU VAs.
        if let Err(why) = unsafe { device.Evict(&list) } {
            tracing::warn!("PC renderer: residency reclaim Evict failed: {why}");
            break;
        }
        if let Err(why) = unsafe { device.MakeResident(&list) } {
            tracing::warn!("PC renderer: residency reclaim MakeResident failed: {why}");
            // Retry individually so nothing stays evicted if a single item cannot fit.
            // (larp-leapfrog 3: and again for a while: the card must never read one that is not there. Windows counts how often one was
            // asked for: one that is there already only counts once more, and is not put away by us again.)
            for item in &list {
                // SAFETY: as above.
                let back = || unsafe { device.MakeResident(std::slice::from_ref(item)) }.is_ok();
                if !until_it_works(TRIES, BETWEEN, back) {
                    tracing::error!("leapfrog3: reclaim: memory of the card's does not come back after {} tries: there is no reclaim any more", TRIES);
                    BROKEN.store(true, Relaxed);
                }
            }
            break;
        }
        count += chunk.len();
        bytes += chunk.iter().map(|(_, b)| *b).sum::<u64>();
    }
    (count, bytes)
}

/// Looks at it from now on, on a thread of its own: Windows takes its time with its counters. (Wine has none of them.)
pub(super) fn begin(card: LUID) {
    static BEGUN: Once = Once::new();
    BEGUN.call_once(|| {
        if !crate::panels::on_wine() {
            let _ = std::thread::Builder::new().name("pc-strayed".into()).spawn(move || watch(card));
        }
    });
}

fn watch(luid: LUID) {
    let (mut counter, mut usual) = (None, Usual::default());
    loop {
        std::thread::sleep(EVERY);
        // (By now there is a card.)
        if card::shares_memory() {
            tracing::info!("PC renderer: the card shares the PC's memory: nothing counts as moved out of it");
            return;
        }
        // (There is no counter until the card has given this process something.)
        if counter.is_none() {
            counter = Counter::of(luid);
        }
        let Some((shared, [_, _, beside])) = counter.as_ref().and_then(Counter::read).zip(card::memory()) else { continue };
        BYTES.store(outside(shared, beside, &mut usual), Relaxed);
    }
}

/// So many looks in a row have to say that less is always there before it counts as so.
const IN_A_ROW: usize = 4;

/// What the counter has more than DXGI at all times.
#[derive(Default)]
struct Usual {
    least: Option<u64>,
    lately: VecDeque<u64>,
}

/// The counter has `shared`, DXGI `beside`. A little more is always there, for what is none of ours to place: the least there ever was.
///
/// (larp-leapfrog 3: the least that lasted for [`IN_A_ROW`] looks. The two answers are not from the same moment: the counter had not heard yet of what DXGI
/// already counted, once, and as the least only ever falls, all that was missing in that moment counted as outside the card for the rest of the session. It
/// does not grow again with time: what Windows really moved out stays there for half an hour, and would become what is always there.)
fn outside(shared: u64, beside: u64, usual: &mut Usual) -> u64 {
    let more = shared.saturating_sub(beside);
    if usual.lately.len() == IN_A_ROW {
        usual.lately.pop_front();
    }
    usual.lately.push_back(more);
    let lasted = usual.lately.iter().copied().max().unwrap_or(more);
    if usual.least.is_none() || usual.lately.len() == IN_A_ROW {
        usual.least = Some(usual.least.map_or(lasted, |u| u.min(lasted)));
    }
    more.saturating_sub(usual.least.unwrap_or(more))
}

/// `\GPU Process Memory(..)\Shared Usage` of this process. Its query is closed with it.
struct Counter {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}

impl Counter {
    fn of(card: LUID) -> Option<Counter> {
        let path = format!(
            "\\GPU Process Memory(pid_{}_luid_0x{:08X}_0x{:08X}_phys_0)\\Shared Usage\0",
            std::process::id(),
            card.HighPart,
            card.LowPart
        );
        let path: Vec<u16> = path.encode_utf16().collect();
        let mut it = Counter { query: std::ptr::null_mut(), counter: std::ptr::null_mut() };
        // SAFETY: room for both handles, and a text with an end.
        unsafe {
            if PdhOpenQueryW(std::ptr::null(), 0, &mut it.query) != 0 {
                return None;
            }
            (PdhAddEnglishCounterW(it.query, path.as_ptr(), 0, &mut it.counter) == 0).then_some(())?;
        }
        it.read().map(|_| it)
    }

    fn read(&self) -> Option<u64> {
        let mut value = PDH_FMT_COUNTERVALUE::default();
        // SAFETY: the query's own counter, and room for the value, asked for as a large integer.
        unsafe {
            let good = PdhCollectQueryData(self.query) == 0
                && PdhGetFormattedCounterValue(self.counter, PDH_FMT_LARGE, std::ptr::null_mut(), &mut value) == 0
                && value.CStatus <= 1;
            good.then(|| value.Anonymous.largeValue.max(0) as u64)
        }
    }
}

impl Drop for Counter {
    fn drop(&mut self) {
        if !self.query.is_null() {
            // SAFETY: opened above, and nobody has it any more.
            unsafe { PdhCloseQuery(self.query) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::testgpu::Gpu;
    use super::*;

    #[test]
    fn what_is_always_there_does_not_count() {
        let mut usual = Usual::default();
        let seen = [(1748, 1720), (1717, 1689), (2607, 1745), (1773, 1745)].map(|(shared, beside)| outside(shared, beside, &mut usual));
        assert_eq!(seen, [0, 0, 834, 0]);
    }

    #[test]
    fn a_counter_that_lags_for_a_moment_leaves_nothing_behind() {
        let mut usual = Usual::default();
        let mut look = |shared: u64, beside: u64| outside(shared, beside, &mut usual);
        (0..5).for_each(|_| assert_eq!(look(1100, 1000), 0));
        // DXGI counts 100 more beside the card, and the counter hears of it two looks later.
        assert_eq!([look(1100, 1100), look(1120, 1100), look(1200, 1100), look(1200, 1100)], [0; 4]);
        // What is outside for half an hour goes on being outside.
        assert!((0..600).all(|_| look(1456, 1100) == 256));
        // Less for long enough: that is what is always there.
        (0..4).for_each(|_| assert_eq!(look(1130, 1100), 0));
        assert_eq!(look(1230, 1100), 100);
    }

    /// Upstream 3.1.6: with headroom from 128 MiB outside on, asked for or not; without it from 256 MiB on.
    #[test]
    fn a_reclaim_comes_by_itself_with_headroom_or_with_much_outside() {
        const MIB: u64 = 1 << 20;
        for requested in [false, true] {
            assert!(!should_reclaim(requested, 127 * MIB, true));
            assert!(should_reclaim(requested, 128 * MIB, true));
            assert!(!should_reclaim(requested, 255 * MIB, false));
            assert!(should_reclaim(requested, 256 * MIB, false));
        }
        assert!(has_headroom(8000 * MIB - RECLAIM_ROOM, 8000 * MIB) && !has_headroom(8000 * MIB - RECLAIM_ROOM + 1, 8000 * MIB));
        assert_eq!((RECLAIM_OUTSIDE, RECLAIM_ROOM, RECLAIM_FORCED_OUTSIDE), (128 * MIB, 128 * MIB, 256 * MIB));
    }

    #[test]
    fn what_cannot_come_back_at_once_is_tried_again() {
        let mut left = 3;
        assert!(until_it_works(5, Duration::ZERO, || { left -= 1; left == 0 }));
        let mut tried = 0;
        assert!(!until_it_works(5, Duration::ZERO, || { tried += 1; false }));
        assert_eq!(tried, 5);
    }

    #[test]
    fn windows_knows_what_this_process_has() {
        let Some(gpu) = Gpu::get() else { return };
        // SAFETY: a plain question.
        let luid = unsafe { gpu.device.GetAdapterLuid() };
        let counter = Counter::of(luid).expect("the counter of this process");
        println!("{} MiB of the PC's memory for the card", counter.read().expect("its value") >> 20);
    }

    #[test]
    fn evict_and_make_resident_keeps_contents_and_address() {
        use windows::Win32::Graphics::Direct3D12::*;
        use windows::core::Interface;
        let Some(gpu) = Gpu::get() else { return };
        let props = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: 65536,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let mut res: Option<ID3D12Resource> = None;
        unsafe { gpu.device.CreateCommittedResource(&props, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut res) }.unwrap();
        let res = res.unwrap();
        let va_before = unsafe { res.GetGPUVirtualAddress() };
        let pageable: ID3D12Pageable = res.cast().unwrap();
        let (n, b) = reclaim_pageables(&gpu.device, &[(pageable, 65536)], &[]);
        assert_eq!((n, b), (1, 65536));
        assert_eq!(unsafe { res.GetGPUVirtualAddress() }, va_before);
        assert_eq!(gpu.complaints(), Vec::<String>::new());
    }
}
