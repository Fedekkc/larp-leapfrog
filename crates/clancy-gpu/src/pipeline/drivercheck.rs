//! Pipelines whose blob is there and whose compiled code the driver no longer has
//! (`clancy_core::drivershaders`): AMD's driver on Windows only, whose blobs are references.
//!
//! - A preload run that finds the driver's files changed since the last whole one, or no record of
//!   them, passes over no pipeline for its blob ([`recheck`]): each is loaded, which takes the driver
//!   a moment where it has the code, and has it compile where it has not.
//! - A run whose loads take as long as compiles ([`SLOW_US`], [`SLOW_LOADS`] of them) says so in the
//!   record ([`note_load`]): the launcher then prepares before the next game.
//!
//! `CLANCY_DRIVER_SHADERS_CHECK=0`: neither.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use clancy_core::drivershaders::{self, State};

/// A load from a blob that took this long was a compile: loads take 1 to 25 ms, and the longest
/// in play over 32 hours of players' logs took 75.
const SLOW_US: u64 = 200_000;
/// How many in a run say that shaders are gone: one can be a disk that slept.
const SLOW_LOADS: u64 = 3;

static SLOW: AtomicU64 = AtomicU64::new(0);

/// This executable's file name.
fn exe() -> Option<String> {
    std::env::current_exe().ok()?.file_name()?.to_str().map(str::to_owned)
}

/// Whether this host's blobs are references: an AMD card on Windows itself.
fn applies() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        clancy_core::switch::on_by_default("CLANCY_DRIVER_SHADERS_CHECK")
            && !crate::host::on_wine()
            && crate::host::host().is_some_and(|h| h.is_amd())
    })
}

/// What the record said when this run first asked.
fn state() -> State {
    static STATE: OnceLock<State> = OnceLock::new();
    *STATE.get_or_init(|| {
        let (true, Some(dir), Some(exe)) = (applies(), super::blobs::dir(), exe()) else { return State::Kept };
        let state = drivershaders::state(dir, &exe);
        if state == State::Lost {
            tracing::warn!(
                preload = super::make::preload_run(),
                "pipelines: the driver no longer has all the shaders it compiled for this game (its cache was emptied or \
                 made anew); prepare the shaders in the launcher, or it compiles them again as they are drawn"
            );
        }
        state
    })
}

/// Whether this run is to load every pipeline, its blob on disk or not.
pub(super) fn recheck() -> bool {
    // Asked first: a game that finds them gone says so too.
    state() != State::Kept && super::make::preload_run()
}

/// A load of `took` that ended well.
pub(super) fn note_load(took: Duration) {
    if u64::try_from(took.as_micros()).unwrap_or(u64::MAX) < SLOW_US || !applies() || super::make::preload_run() {
        return;
    }
    if SLOW.fetch_add(1, Relaxed) + 1 != SLOW_LOADS {
        return;
    }
    let (Some(dir), Some(exe)) = (super::blobs::dir(), exe()) else { return };
    match drivershaders::mark_lost(dir, &exe) {
        Ok(()) => tracing::warn!(
            loads = SLOW_LOADS,
            of_ms = SLOW_US / 1000,
            "pipelines: loads as long as compiles, the driver lacks shaders counted as ready; the launcher prepares them \
             again before the next game"
        ),
        Err(e) => tracing::debug!(error = %e, "pipelines: the driver's missing shaders are not written down"),
    }
}

/// At the end of a whole preload run: the driver's files as they are now.
pub(super) fn save() {
    let (true, Some(dir), Some(exe)) = (applies(), super::blobs::dir(), exe()) else { return };
    match drivershaders::save(dir, &exe) {
        Ok(files) => tracing::info!(files, rechecked = recheck(), "preload: the driver's shader files are written down"),
        Err(e) => tracing::warn!(error = %e, "preload: the driver's shader files are not written down"),
    }
}
