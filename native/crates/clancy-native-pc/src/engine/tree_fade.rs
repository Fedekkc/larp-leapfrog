//! Longer tree imposter-to-3D dither crossfade (`CLANCY_TREE_FADE`).
//!
//! In build 1.0.2.1, `CS_Tree_BatchCull` crossfades trees between flat imposters and 3D meshes
//! over a fixed 5 m band loaded at `0x035a_40d8` (trees only). At driving speed (~20 m/s), 5 m
//! completes in ~0.25 s and reads like sudden pop-in. Replacing that 9-byte load with a
//! RIP-relative load of the game's own `10.0` (`0x0615_9bd0`, default) or `15.0` (`0x0615_b980`)
//! float constant lengthens the smooth crossfade without touching LOD masks.
//! `CLANCY_TREE_FADE=0` (or `5` / `off`) keeps stock 5 m; `CLANCY_TREE_FADE=15` uses 15 m.
//! (Origin: NOTICE.md.)

const LOAD: usize = 0x035a_40d8;
const STOCK: [u8; 9] = [0xc4, 0xc1, 0x7a, 0x10, 0x87, 0x34, 0x03, 0x00, 0x00];
const TEN: usize = 0x0615_9bd0;
const FIFTEEN: usize = 0x0615_b980;

/// `vmovss xmm0, dword ptr [rip + (TEN - (LOAD + 8))]; nop`
const PATCH_10M: [u8; 9] = [0xc5, 0xfa, 0x10, 0x05, 0xf0, 0x5a, 0xbb, 0x02, 0x90];
/// `vmovss xmm0, dword ptr [rip + (FIFTEEN - (LOAD + 8))]; nop`
const PATCH_15M: [u8; 9] = [0xc5, 0xfa, 0x10, 0x05, 0xa0, 0x78, 0xbb, 0x02, 0x90];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fade {
    Ten,
    Fifteen,
}

impl Fade {
    const fn meters(self) -> f32 {
        match self {
            Fade::Ten => 10.0,
            Fade::Fifteen => 15.0,
        }
    }

    const fn rva(self) -> usize {
        match self {
            Fade::Ten => TEN,
            Fade::Fifteen => FIFTEEN,
        }
    }

    const fn bytes(self) -> &'static [u8; 9] {
        match self {
            Fade::Ten => &PATCH_10M,
            Fade::Fifteen => &PATCH_15M,
        }
    }
}

fn parse(value: Option<&str>) -> Option<Fade> {
    let raw = value?.trim();
    if raw.is_empty() || raw.eq_ignore_ascii_case("default") || raw == "10" || raw.eq_ignore_ascii_case("on") || raw == "1" {
        return Some(Fade::Ten);
    }
    if raw == "15" {
        return Some(Fade::Fifteen);
    }
    if ["0", "5", "off", "false", "no"].iter().any(|s| raw.eq_ignore_ascii_case(s)) {
        return None;
    }
    Some(Fade::Ten)
}

/// Installs the tree crossfade patch before the title runs.
///
/// # Safety
/// The build's image is mapped at `base` and nothing of it runs yet.
pub(super) unsafe fn install(build: &str, base: usize) {
    if build != crate::title::BUILD {
        return;
    }
    let env = std::env::var("CLANCY_TREE_FADE").ok();
    let Some(fade) = parse(env.as_deref().or(Some("default"))) else {
        tracing::info!("the engine: tree imposter crossfade kept at stock 5 m (CLANCY_TREE_FADE)");
        return;
    };
    let want = fade.meters().to_le_bytes();
    // SAFETY: `base` is the mapped image of `title::BUILD`; `fade.rva()` is inside `.rdata`.
    let const_ok = unsafe { std::slice::from_raw_parts((base + fade.rva()) as *const u8, 4) == want };
    if !const_ok {
        tracing::warn!("the engine: tree fade constant at +{:#x} differs from {}; kept at stock 5 m", fade.rva(), fade.meters());
        return;
    }
    // SAFETY: verified target constant and image idle.
    match unsafe { super::mend(base, LOAD, &STOCK, fade.bytes(), "tree imposter crossfade") } {
        Ok(()) => tracing::info!("the engine: tree imposter-to-3D crossfade lengthened from 5 m to {} m (CLANCY_TREE_FADE=0: stock 5 m)", fade.meters()),
        Err(why) => tracing::warn!("{why}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rip_relative_displacements_point_to_constants() {
        let disp = |patch: &[u8; 9]| i32::from_le_bytes(*patch[4..8].first_chunk().unwrap()) as isize;
        assert_eq!((LOAD + 8) as isize + disp(&PATCH_10M), TEN as isize);
        assert_eq!((LOAD + 8) as isize + disp(&PATCH_15M), FIFTEEN as isize);
    }

    #[test]
    fn env_parsing_selects_fade_band() {
        assert_eq!(parse(Some("default")), Some(Fade::Ten));
        assert_eq!(parse(Some("10")), Some(Fade::Ten));
        assert_eq!(parse(Some("15")), Some(Fade::Fifteen));
        assert_eq!(parse(Some("0")), None);
        assert_eq!(parse(Some("5")), None);
        assert_eq!(parse(Some("off")), None);
    }
}
