//! larp-leapfrog 3 (`docs/LEAPFROG3-SIM.md`): five minutes instead of an hour. What Windows does to an 8 GB card after 47 minutes of play is brought
//! about on purpose: for a while so much memory of the card's is taken that not all of ours fits, and given back again. The log then says how
//! much Windows moved out, and whether and when it came back (`tools/leapfrog3/pressure_report.py` reads it).
//!
//! * `CLANCY_FORK_TEST_PRESSURE_MB=N`: so much (at most [`MOST`]; without it, or with 0, none of this is there, not even the thread);
//! * `CLANCY_FORK_TEST_PRESSURE_AFTER_S` (60): so long after the world was first drawn;
//! * `CLANCY_FORK_TEST_PRESSURE_HOLD_S` (90): held for so long once all of it is there.
//!
//! Nothing of the game's is touched: the memory is heaps of our own that nobody ever uses, which count more than all the rest, so that Windows
//! takes the game's and not these. They are gone when the time is over, when one cannot be made, when the card is lost, and with the process.
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;

use super::card;

const MIB: u64 = 1 << 20;
/// No more than this, whatever is asked for.
const MOST: u64 = 2048;
/// MiB taken a second, in one heap.
const PIECE: u64 = 64;
const LONGEST_WAIT: u64 = 7200;
const LONGEST_HOLD: u64 = 600;
/// The memory is said so often, until so long after it was given back.
const SAID: u64 = 5;
const WATCHED: u64 = 300;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Plan {
    mib: u64,
    after: u64,
    hold: u64,
}

/// What is to be done in a second.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Turn {
    Wait,
    Take,
    Hold,
    Give,
}

impl Plan {
    fn from_env(get: impl Fn(&str) -> Option<String>) -> Option<Plan> {
        let number = |name: &str| get(name).and_then(|v| v.trim().parse::<u64>().ok());
        let mib = number("CLANCY_FORK_TEST_PRESSURE_MB").unwrap_or(0).min(MOST) / PIECE * PIECE;
        (mib > 0).then(|| Plan {
            mib,
            after: number("CLANCY_FORK_TEST_PRESSURE_AFTER_S").unwrap_or(60).min(LONGEST_WAIT),
            hold: number("CLANCY_FORK_TEST_PRESSURE_HOLD_S").unwrap_or(90).min(LONGEST_HOLD),
        })
    }

    /// `world`: seconds since the world was drawn; `held`: MiB there are; `full`: seconds since that was all of it.
    fn turn(&self, world: u64, held: u64, full: Option<u64>) -> Turn {
        match full {
            Some(s) if s >= self.hold => Turn::Give,
            Some(_) => Turn::Hold,
            None if world < self.after => Turn::Wait,
            None if held < self.mib => Turn::Take,
            None => Turn::Hold,
        }
    }
}

/// Begins with it, if it is asked for. (Once: whoever sends the files' textures to the card asks when there is one.)
pub(super) fn begin() {
    let Some(plan) = Plan::from_env(|name| std::env::var(name).ok()) else { return };
    let made = std::thread::Builder::new().name("leapfrog3-pressure".into()).spawn(move || run(plan));
    if let Err(why) = made {
        tracing::warn!("leapfrog3: test pressure: aborted: no thread: {why}");
    }
}

fn memory() -> String {
    let [used, room, _] = card::memory().unwrap_or_default().map(|bytes| bytes / MIB);
    format!("{used} of {room} MiB used, {} MiB outside", super::strayed::bytes() / MIB)
}

fn run(plan: Plan) {
    let second = Duration::from_secs(1);
    tracing::info!("leapfrog3: test pressure: armed: {} MiB, {} s after the world is drawn, held for {} s", plan.mib, plan.after, plan.hold);
    while !super::frames::world_drawn() {
        std::thread::sleep(second);
    }
    let Some(card) = card::get() else {
        tracing::warn!("leapfrog3: test pressure: aborted: no card");
        return;
    };
    let world = Instant::now();
    let mut heaps: Vec<ID3D12Heap> = Vec::new();
    let mut full: Option<Instant> = None;
    let mut seconds = 0;
    loop {
        // SAFETY: a plain question.
        if let Err(why) = unsafe { card.device.GetDeviceRemovedReason() } {
            tracing::warn!("leapfrog3: test pressure: aborted: the card's device is gone: {why}");
            return;
        }
        let held = heaps.len() as u64 * PIECE;
        match plan.turn(world.elapsed().as_secs(), held, full.map(|f| f.elapsed().as_secs())) {
            Turn::Wait | Turn::Hold => {}
            Turn::Take => {
                if heaps.is_empty() {
                    tracing::info!("leapfrog3: test pressure: begin: {}", memory());
                }
                // (What Windows moves out goes into the PC's own memory: there has to be some.)
                let more = if super::limit::ordinary_has(plan.mib * MIB) { piece(&card.device) } else { Err("the PC has too little memory of its own left".into()) };
                match more {
                    Ok(heap) => heaps.push(heap),
                    Err(why) => {
                        drop(heaps);
                        tracing::warn!("leapfrog3: test pressure: aborted: {why}; {held} MiB given back: {}", memory());
                        return;
                    }
                }
                if heaps.len() as u64 * PIECE >= plan.mib {
                    full = Some(Instant::now());
                    tracing::info!("leapfrog3: test pressure: full: {} MiB taken: {}", plan.mib, memory());
                }
            }
            Turn::Give => break,
        }
        if !heaps.is_empty() && seconds % SAID == 0 {
            tracing::info!("leapfrog3: test pressure: holding {} MiB: {}", heaps.len() as u64 * PIECE, memory());
        }
        seconds += 1;
        std::thread::sleep(second);
    }
    drop(heaps);
    let given = Instant::now();
    tracing::info!("leapfrog3: test pressure: released: {} MiB: {}", plan.mib, memory());
    while given.elapsed().as_secs() < WATCHED {
        std::thread::sleep(Duration::from_secs(SAID));
        tracing::info!("leapfrog3: test pressure: {} s after: {}", given.elapsed().as_secs(), memory());
    }
    tracing::info!("leapfrog3: test pressure: over");
}

/// [`PIECE`] MiB of the card's that nobody uses.
fn piece(device: &ID3D12Device) -> Result<ID3D12Heap, String> {
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: PIECE * MIB,
        Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS | D3D12_HEAP_FLAG_CREATE_NOT_ZEROED,
        ..Default::default()
    };
    let mut heap: Option<ID3D12Heap> = None;
    // SAFETY: a plain creation.
    unsafe { device.CreateHeap(&desc, &mut heap) }.map_err(crate::d3d::err("a heap to press with"))?;
    let heap = heap.ok_or("no heap to press with")?;
    card::stays(device, &heap, true);
    Ok(heap)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(pairs: &[(&str, &str)]) -> Option<Plan> {
        Plan::from_env(|name| pairs.iter().find(|(k, _)| name == format!("CLANCY_FORK_TEST_PRESSURE_{k}")).map(|(_, v)| v.to_string()))
    }

    #[test]
    fn nothing_is_taken_unasked_and_never_more_than_two_gigabytes() {
        assert_eq!(asked(&[]), None);
        assert_eq!(asked(&[("MB", "0")]), None);
        assert_eq!(asked(&[("MB", "a lot"), ("HOLD_S", "5")]), None);
        assert_eq!(asked(&[("MB", "-64")]), None);
        assert_eq!(asked(&[("MB", "768")]), Some(Plan { mib: 768, after: 60, hold: 90 }));
        assert_eq!(asked(&[("MB", "99999"), ("AFTER_S", "5"), ("HOLD_S", "99999")]), Some(Plan { mib: 2048, after: 5, hold: 600 }));
        assert_eq!(asked(&[("MB", "100")]).map(|p| p.mib), Some(64), "whole pieces, and no more than was asked for");
    }

    #[test]
    fn it_is_taken_a_piece_a_second_held_and_given_back() {
        let plan = Plan { mib: 192, after: 10, hold: 5 };
        let (mut held, mut full, mut turns) = (0, None::<u64>, Vec::new());
        for world in 0..30 {
            let turn = plan.turn(world, held, full.map(|f| world - f));
            turns.push(turn);
            match turn {
                Turn::Take => {
                    held += PIECE;
                    if held >= plan.mib {
                        full = Some(world);
                    }
                }
                Turn::Give => break,
                _ => {}
            }
        }
        let expected = [vec![Turn::Wait; 10], vec![Turn::Take; 3], vec![Turn::Hold; 4], vec![Turn::Give]].concat();
        assert_eq!((turns, held), (expected, 192));
    }
}
