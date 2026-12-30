//! What Windows has moved out of the card's memory (`docs/PC_RENDER.md`, "What Windows moved out comes back").
//!
//! For a moment the programs of a PC want more of the card than it has: Windows puts some of it into ordinary memory, where the card reads it over the
//! bus, and leaves it there when there is room again. Its answer to a program that asks how much it has (DXGI's) counts that as if it still lay on the card.
//! The counters Task Manager reads know better: the PC's memory that this process has in use for the card grows by it.
use std::collections::VecDeque;
use std::sync::Once;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use windows::Win32::Foundation::LUID;
use windows_sys::Win32::System::Performance::*;

use super::card;

/// How often the counters are read.
const EVERY: Duration = Duration::from_secs(3);
/// Less than this is not spoken of: the two answers it is the difference of are not from the same moment.
pub(crate) const WORTH_A_WORD: u64 = 64 << 20;

static BYTES: AtomicU64 = AtomicU64::new(0);

/// Bytes of ours that count as the card's and lie outside, when that was looked at last.
pub(crate) fn bytes() -> u64 {
    BYTES.load(Relaxed)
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

    #[test]
    fn windows_knows_what_this_process_has() {
        let Some(gpu) = Gpu::get() else { return };
        // SAFETY: a plain question.
        let luid = unsafe { gpu.device.GetAdapterLuid() };
        let counter = Counter::of(luid).expect("the counter of this process");
        println!("{} MiB of the PC's memory for the card", counter.read().expect("its value") >> 20);
    }
}
