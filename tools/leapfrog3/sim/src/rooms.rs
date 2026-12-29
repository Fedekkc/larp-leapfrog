//! The engine's `fork_room.rs` (`build.rs`): the real one (0, 0), and those with another threshold or wait.
#![allow(dead_code)]
use std::time::Instant;

/// All `fork_room.rs` wants of the engine.
pub mod strayed {
    pub const RECLAIM_ROOM: u64 = 384 << 20;
}

/// Its `Act`, whichever variant it comes from.
pub struct Did {
    pub cap: Option<u64>,
    pub fetch: bool,
    pub reclaim: bool,
    pub say: Vec<String>,
}

pub trait Decide {
    /// What of `outside` it takes for true.
    fn believed(&mut self, budget: u64, used: u64, outside: u64, now: Instant) -> u64;
    fn step(&mut self, budget: u64, used: u64, outside: u64, moving: bool, now: Instant) -> Did;
}

include!(concat!(env!("OUT_DIR"), "/rooms.rs"));

/// Margin and squeeze (MiB) the engine takes unasked on a small AMD card, whether it counts what is outside once, and whether it squeezes.
#[cfg(test)]
pub fn usual() -> (u64, u64, bool, bool) {
    let s = real::Settings::from_env(|_| None, 0x1002, 8 << 30);
    (s.margin >> 20, s.squeeze_bytes >> 20, s.net, s.squeeze)
}
