//! larp-leapfrog 3 (`docs/LEAPFROG3-OWNER.md`): render textures that never go first, whatever the card is short of.
//!
//! What two programs bind counts more than anything else for Windows (`SetResidencyPriority`, the maximum: it is asked to leave them where they are), and
//! never sleeps ([`super::fork_beds::stays`]). Nothing here moves or puts away anything. With the fork active; `CLANCY_FORK_OWNER=0`: not.
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use super::fork_profile;

/// `GatherRaymarchedLocalLightsClassified16` (the lamps' light in the fog) and `CS_ScreenProbes_ActivateRays` (indirect light). A player's frame went from
/// 50 to 77 ms when 431 MiB lay outside instead of 256, nearly all of it in one dispatch of each.
const VITAL: [u64; 2] = [0x6697_dff1_5287_e544, 0x39f0_e9ae_b156_a61c];
/// What they bind is looked at every so many frames.
const LOOKS: u32 = 600;

/// The textures this program (by its number) binds are to be known: they never go ([`super::views::Views::vital`]).
#[inline]
pub(super) fn is_vital(program: Option<u64>) -> bool {
    static SEEN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
    let Some(i) = program.and_then(|p| VITAL.iter().position(|v| *v == p)) else { return false };
    if !fork_profile::active() || !on() {
        return false;
    }
    // (Its frame and one; noughts: never.)
    let (now, seen) = (super::stale::now(), SEEN[i].load(Relaxed));
    let due = is_due(seen, now);
    if due {
        SEEN[i].store(u64::from(now) + 1, Relaxed);
    }
    due
}

fn is_due(seen: u64, now: u32) -> bool {
    seen == 0 || u64::from(now) + 1 >= seen + u64::from(LOOKS)
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| fork_profile::var("CLANCY_FORK_OWNER").is_none_or(|v| !fork_profile::is_no(&v)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_they_bind_is_looked_at_now_and_then() {
        assert!(is_due(0, 0) && is_due(0, 5000));
        assert!(!is_due(101, 100) && !is_due(101, 100 + LOOKS - 1) && is_due(101, 100 + LOOKS));
        assert!(!is_vital(None) && !is_vital(Some(1)) && !is_vital(Some(VITAL[0])), "off without a profile");
    }
}
