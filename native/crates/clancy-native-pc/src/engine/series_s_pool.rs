//! On Series S, raises the game's main graphics heap table entry from 1,277 MiB to the Series X's
//! 2,199 MiB (`CLANCY_SERIES_S_POOL`, on unless `0`). Long Series S sessions with ray tracing
//! otherwise exhaust the smaller heap and hit the allocator's assertion at `+0x2219650`.
//! Only the memory the game actually uses is backed on the PC. (Origin: NOTICE.md.)

const SERIES_S_AT: usize = 0x618_6268;
const SERIES_X_AT: usize = 0x618_62B8;
const SERIES_S_BYTES: u64 = 1_277 << 20;
const SERIES_X_BYTES: u64 = 2_199 << 20;

/// Replaces the Series S main graphics heap size with the Series X's before the title runs.
///
/// # Safety
/// The build's image is mapped at `base` and nothing of it runs yet.
pub(super) unsafe fn install(build: &str, base: usize) {
    if build != crate::title::BUILD || crate::system::model() != "Xbox Series S" || !super::stays_on("CLANCY_SERIES_S_POOL") {
        return;
    }
    let own = SERIES_S_BYTES.to_le_bytes();
    let larger = SERIES_X_BYTES.to_le_bytes();
    // SAFETY: `base` is the mapped image of `title::BUILD`; `SERIES_X_AT` is inside `.rdata`.
    let x_ok = unsafe { std::slice::from_raw_parts((base + SERIES_X_AT) as *const u8, 8) == larger };
    if !x_ok {
        tracing::warn!("the engine: graphics heap size table differs from expected; Series S keeps 1277 MiB (CLANCY_SERIES_S_POOL)");
        return;
    }
    // SAFETY: verified table layout and image idle.
    match unsafe { super::mend(base, SERIES_S_AT, &own, &larger, "Series S graphics heap size") } {
        Ok(()) => tracing::info!("the engine: Series S main graphics heap raised from 1277 MiB to 2199 MiB (CLANCY_SERIES_S_POOL=0: keep 1277)"),
        Err(why) => tracing::warn!("{why}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_offsets_and_sizes_match_build() {
        assert_eq!(SERIES_X_AT - SERIES_S_AT, 0x50);
        assert_eq!(SERIES_S_BYTES.to_le_bytes(), [0, 0, 0xD0, 0x4F, 0, 0, 0, 0]);
        assert_eq!(SERIES_X_BYTES.to_le_bytes(), [0, 0, 0x70, 0x89, 0, 0, 0, 0]);
    }
}
