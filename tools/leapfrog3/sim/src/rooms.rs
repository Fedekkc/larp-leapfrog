//! The engine's `fork_room.rs` (`build.rs`): the real one (0, 0, false), and those with another threshold, wait or idea of the room needed.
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
    fn step(&mut self, budget: u64, used: u64, outside: u64, moving: bool, now: Instant) -> Did;
}

include!(concat!(env!("OUT_DIR"), "/rooms.rs"));
