//! Stale render targets that nobody writes any more sleep in system RAM on a full small card.
//!
//! Lowering residency priority alone does not free VRAM when total usage exceeds the card's budget.
//! On small cards (<= 9 GiB) under VRAM pressure, texels of stale render targets (including depth
//! targets) are copied into a GPU-visible system-RAM stand-in texture, SRVs are redirected to it,
//! and the original VRAM texture is evicted with `ID3D12Device::Evict`. If the game ever writes to
//! the target again, the original texture is made resident again with nothing lost.
//!
//! `CLANCY_NATIVE_PICTURES_SLEEP=0`: disabled.
use std::sync::{Arc, OnceLock};

use super::recorder::Recorder;
use super::textures::Tex;
use super::{card, stale};

/// Frames until the card is through with a copy for certain.
const FRAMES: u32 = 8;
/// Frames to wait before scanning again when no stale picture was found.
const QUIET: u32 = 300;

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| super::stays_on("CLANCY_NATIVE_PICTURES_SLEEP"))
}

/// A picture whose texels are being copied to system RAM.
struct Job {
    object: usize,
    tex: Arc<Tex>,
    last: u32,
    beside: Arc<Tex>,
    frames: u32,
}

#[derive(Default)]
pub(super) struct Beds {
    job: Option<Job>,
    wait: u32,
}

impl Beds {
    /// Called at the end of each frame: scans for one stale picture, copies it to RAM, or evicts it.
    ///
    /// # Safety
    /// As [`Recorder::begin`].
    pub(super) unsafe fn frame(&mut self, r: &mut Recorder) {
        // SAFETY: the caller's.
        unsafe { self.frame_at(r, stale::now()) }
    }

    /// # Safety
    /// As [`Self::frame`], in frame `now`.
    pub(super) unsafe fn frame_at(&mut self, r: &mut Recorder, now: u32) {
        if let Some(job) = &mut self.job {
            job.frames += 1;
            if job.frames >= FRAMES
                && let Some(job) = self.job.take()
            {
                r.renderer().textures.sleeps(job.object, &job.tex, job.last, job.beside);
            }
            return;
        }
        if self.wait > 0 {
            self.wait -= 1;
            return;
        }
        // (larp-leapfrog 3: nor for a while after too many of them woke, [`super::fork_beds::off`].)
        if !on() || !card::small() || !card::short() || super::fork_beds::off() {
            return;
        }
        let Some((object, tex, last)) = r.renderer().textures.over_with(now) else {
            self.wait = QUIET;
            return;
        };
        let beside = match r.renderer().textures.stand_beside(&tex) {
            Ok(t) => Arc::new(t),
            Err(why) => {
                tracing::info!("PC renderer: an old picture stays on the card: {why}");
                self.wait = QUIET;
                return;
            }
        };
        // Pass an empty texture list so the read-only copy does not mark `tex` as recently used.
        // SAFETY: the caller's; both have the same shape and format, `tex` is at COMMON and `beside` is freshly created, and `Job` keeps both alive.
        if unsafe { r.aside(&[], |list| list.CopyResource(&beside.resource, &tex.resource)) } {
            self.job = Some(Job { object, tex, last, beside, frames: 0 });
        }
    }
}
