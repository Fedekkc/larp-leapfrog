//! Colour filters of ours on the finished picture: saturation, contrast, a warm
//! or cool white, a tint of one colour, and the cinema look, a vivid
//! three-strip film look written here.
//!
//! # The working colour
//!
//! Linear light. In SDR the plane's colour taken out of its 2.2 power
//! (the curve the exposure offset uses), Rec. 709 primaries, 0 to 1. Under
//! the HDR10 output, the PQ signal taken to nits, Rec. 2020
//! primaries, divided by the paper white: 1 is
//! paper white and the highlights go on above it, uncut; only the PQ curve's
//! own top, 10 000 nits, holds them.
//!
//! # The filters, in their order ([`reference`], the shader's `graded`)
//!
//! 1. White balance: the colour times gains (red up and blue down for a
//!    warmer white), scaled so that their luminance is 1 ([`gains`]).
//! 2. Cinema look ([`CINE_SEPARATION`]): each channel pulled away from the
//!    mean of the other two, as if each of the three records were printed
//!    with less of the others in it, then the luminance put back as it was.
//!    It also adds to the warmth and to the contrast ([`Grade::effective`]).
//! 3. Tint: a blend towards the pixel's luminance in the tint colour (a
//!    hue at 60 % saturation, its luminance 1): 1 is a picture in shades of
//!    that colour alone.
//! 4. Saturation: the distance of each channel from the luminance, times
//!    the saturation; below 0 is taken to 0.
//! 5. Contrast. Under HDR10 a power around the middle grey (0.18 of paper
//!    white), `0.18 (c / 0.18)^k`, which leaves 0 at 0 and cuts nothing
//!    above white. In SDR an S curve on the encoded value around its middle,
//!    which keeps black at 0 and white at 1: no highlight is cut by it.
//!
//! Only the 2.2 curve's top cuts in SDR, as before (a saturation above 1
//! can take a channel past 1).

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use super::finish::Finish;

/// One of the filters' settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// 0 (black and white) to 1.5, 1 unchanged.
    Saturation,
    /// 0.5 to 1.5, 1 unchanged.
    Contrast,
    /// -1 (cool) to 1 (warm), 0 unchanged.
    Warmth,
    /// The tint's hue in degrees, 0 to 360.
    TintHue,
    /// 0 (off) to 1.
    TintStrength,
    /// The cinema look's strength, 0 (off) to 1.
    Cine,
    // The finishing filters' (`super::finish`).
    /// The early colour film's strength, 0 (off) to 1.
    TwoStrip,
    /// The local contrast's, 0 (off) to 1.
    Clarity,
    /// The fine sharpening's, 0 (off) to 1.
    Sharpness,
    /// The shadows' hue in degrees, 0 to 360.
    ShadowHue,
    /// The lights' hue in degrees, 0 to 360.
    LightHue,
    /// How much of the two hues, 0 (off) to 1.
    Split,
    /// How much of the pink goes out of the greys, 0 (off) to 1.
    NeutralGreys,
    /// The film grain's strength, 0 (off) to 1.
    Grain,
    /// The vignette's strength, 0 (off) to 1.
    Vignette,
}

const PARTS: usize = 15;

impl Part {
    fn index(self) -> usize {
        match self {
            Part::Saturation => 0,
            Part::Contrast => 1,
            Part::Warmth => 2,
            Part::TintHue => 3,
            Part::TintStrength => 4,
            Part::Cine => 5,
            Part::TwoStrip => 6,
            Part::Clarity => 7,
            Part::Sharpness => 8,
            Part::ShadowHue => 9,
            Part::LightHue => 10,
            Part::Split => 11,
            Part::Grain => 12,
            Part::Vignette => 13,
            Part::NeutralGreys => 14,
        }
    }

    /// The value at the default: no change.
    pub const fn default_value(self) -> f32 {
        match self {
            Part::Saturation | Part::Contrast => 1.0,
            Part::TintHue | Part::LightHue => 30.0,
            Part::ShadowHue => 180.0,
            Part::Warmth
            | Part::TintStrength
            | Part::Cine
            | Part::TwoStrip
            | Part::Clarity
            | Part::Sharpness
            | Part::Split
            | Part::NeutralGreys
            | Part::Grain
            | Part::Vignette => 0.0,
        }
    }

    /// The values it takes.
    pub const fn range(self) -> (f32, f32) {
        match self {
            Part::Saturation => (0.0, 1.5),
            Part::Contrast => (0.5, 1.5),
            Part::Warmth => (-1.0, 1.0),
            Part::TintHue | Part::ShadowHue | Part::LightHue => (0.0, 360.0),
            Part::TintStrength
            | Part::Cine
            | Part::TwoStrip
            | Part::Clarity
            | Part::Sharpness
            | Part::Split
            | Part::NeutralGreys
            | Part::Grain
            | Part::Vignette => (0.0, 1.0),
        }
    }
}

/// The settings asked for, as `f32` bits, by [`Part::index`].
static ASKED: [AtomicU32; PARTS] = [
    AtomicU32::new(0x3F80_0000), // 1.0
    AtomicU32::new(0x3F80_0000), // 1.0
    AtomicU32::new(0),
    AtomicU32::new(0x41F0_0000), // 30.0
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0x4334_0000), // 180.0
    AtomicU32::new(0x41F0_0000), // 30.0
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
];

/// Asks for a value of `part` (`None`: its default), taken at the next
/// present; clamped to its range.
pub fn ask(part: Part, value: Option<f64>) {
    let v = clamp(part, value.map(|v| v as f32));
    ASKED[part.index()].store(v.to_bits(), Relaxed);
}

/// `value` of `part` within its range; its default where none or not finite.
fn clamp(part: Part, value: Option<f32>) -> f32 {
    let (low, high) = part.range();
    match value {
        Some(v) if v.is_finite() => v.clamp(low, high),
        _ => part.default_value(),
    }
}

/// The value of `part` asked for.
pub fn get(part: Part) -> f32 {
    f32::from_bits(ASKED[part.index()].load(Relaxed))
}

/// The filters' settings, one value each.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grade {
    pub saturation: f32,
    pub contrast: f32,
    pub warmth: f32,
    pub tint_hue: f32,
    pub tint_strength: f32,
    pub cine: f32,
    /// The finishing filters.
    pub finish: Finish,
}

impl Default for Grade {
    fn default() -> Self {
        Grade {
            saturation: Part::Saturation.default_value(),
            contrast: Part::Contrast.default_value(),
            warmth: Part::Warmth.default_value(),
            tint_hue: Part::TintHue.default_value(),
            tint_strength: Part::TintStrength.default_value(),
            cine: Part::Cine.default_value(),
            finish: Finish::default(),
        }
    }
}

/// How far a channel moves from the mean of the other two at the cinema
/// look's full strength.
pub const CINE_SEPARATION: f32 = 0.5;
/// What the cinema look at full strength adds to the warmth.
pub const CINE_WARMTH: f32 = 0.15;
/// What the cinema look at full strength multiplies the contrast by, less one.
pub const CINE_CONTRAST: f32 = 0.12;
/// The white balance's gain on red (and its loss on blue) at warmth 1.
pub const WARMTH_GAIN: f32 = 0.12;
/// The tint colour's saturation (HSV).
pub const TINT_SATURATION: f32 = 0.6;
/// The middle grey the HDR contrast turns around, in paper white.
pub const MIDDLE_GREY: f32 = 0.18;

/// Rec. 709's luminance weights (SDR).
pub const LUMA_709: [f32; 3] = [0.2126, 0.7152, 0.0722];
/// Rec. 2020's (HDR10).
pub const LUMA_2020: [f32; 3] = [0.2627, 0.6780, 0.0593];

/// Rec. 709 to Rec. 2020 primaries, linear (the matrix `brought`
/// of `shaders/screen.hlsl` takes the interface to HDR10 with).
pub(crate) const BT709_TO_2020: [[f32; 3]; 3] = [
    [0.627_403_9, 0.329_283, 0.043_313_1],
    [0.069_097_3, 0.919_540_4, 0.011_362_3],
    [0.016_391_4, 0.088_013_3, 0.895_595_3],
];

pub(crate) fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// What the shader is given: the values after the cinema look's share,
/// and the colours in the working primaries.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Effective {
    pub gains: [f32; 3],
    pub saturation: f32,
    pub tint: [f32; 3],
    pub tint_strength: f32,
    pub luma: [f32; 3],
    pub contrast: f32,
    pub separation: f32,
}

impl Effective {
    /// The root constants, in the order of the shader's `Grade`.
    pub(crate) fn constants(&self) -> [u32; 16] {
        let f = [
            self.gains[0],
            self.gains[1],
            self.gains[2],
            self.saturation,
            self.tint[0],
            self.tint[1],
            self.tint[2],
            self.tint_strength,
            self.luma[0],
            self.luma[1],
            self.luma[2],
            self.contrast,
            self.separation,
            0.0,
            0.0,
            0.0,
        ];
        f.map(f32::to_bits)
    }
}

/// The white balance's gains at `warmth` (-1 to 1), their luminance 1 by
/// `luma`.
pub(crate) fn gains(warmth: f32, luma: [f32; 3]) -> [f32; 3] {
    let w = warmth.clamp(-1.0, 1.0);
    let raw = [1.0 + WARMTH_GAIN * w, 1.0, 1.0 - WARMTH_GAIN * w];
    let y = dot(raw, luma);
    raw.map(|g| g / y)
}

/// The tint colour of `hue` degrees: HSV at [`TINT_SATURATION`] and full
/// value in Rec. 709, taken to Rec. 2020 under HDR10, its luminance 1.
pub(crate) fn tint_colour(hue: f32, hdr: bool) -> [f32; 3] {
    let h = hue.rem_euclid(360.0) / 60.0;
    let s = TINT_SATURATION;
    let f = h - h.floor();
    let (p, q, t) = (1.0 - s, 1.0 - s * f, 1.0 - s * (1.0 - f));
    let rgb = match h as u32 {
        0 => [1.0, t, p],
        1 => [q, 1.0, p],
        2 => [p, 1.0, t],
        3 => [p, q, 1.0],
        4 => [t, p, 1.0],
        _ => [1.0, p, q],
    };
    let (rgb, luma) = if hdr {
        (BT709_TO_2020.map(|row| dot(row, rgb)), LUMA_2020)
    } else {
        (rgb, LUMA_709)
    };
    let y = dot(rgb, luma);
    rgb.map(|c| c / y)
}

impl Grade {
    /// The settings asked for.
    pub fn current() -> Grade {
        Grade {
            saturation: get(Part::Saturation),
            contrast: get(Part::Contrast),
            warmth: get(Part::Warmth),
            tint_hue: get(Part::TintHue),
            tint_strength: get(Part::TintStrength),
            cine: get(Part::Cine),
            finish: Finish {
                two_strip: get(Part::TwoStrip),
                clarity: get(Part::Clarity),
                sharpness: get(Part::Sharpness),
                shadow_hue: get(Part::ShadowHue),
                light_hue: get(Part::LightHue),
                split: get(Part::Split),
                neutral_greys: get(Part::NeutralGreys),
                grain: get(Part::Grain),
                vignette: get(Part::Vignette),
            },
        }
    }

    /// Whether it changes nothing (the tint's hue alone changes nothing).
    pub fn is_identity(&self) -> bool {
        const E: f32 = 1e-4;
        (self.saturation - 1.0).abs() <= E
            && (self.contrast - 1.0).abs() <= E
            && self.warmth.abs() <= E
            && self.tint_strength <= E
            && self.cine <= E
            && self.finish.is_identity()
    }

    /// What the shader is given in SDR or under HDR10 (`hdr`).
    pub(crate) fn effective(&self, hdr: bool) -> Effective {
        let luma = if hdr { LUMA_2020 } else { LUMA_709 };
        let cine = self.cine.clamp(0.0, 1.0);
        Effective {
            gains: gains(self.warmth + CINE_WARMTH * cine, luma),
            saturation: self.saturation.clamp(0.0, 1.5),
            tint: tint_colour(self.tint_hue, hdr),
            tint_strength: self.tint_strength.clamp(0.0, 1.0),
            luma,
            contrast: self.contrast.clamp(0.5, 1.5) * (1.0 + CINE_CONTRAST * cine),
            separation: CINE_SEPARATION * cine,
        }
    }
}

/// Steps 1 to 4 on a linear colour, as the shader's `graded` runs them
/// (the reference the tests hold the shader to).
#[cfg(test)]
pub(crate) fn graded(c: [f32; 3], e: &Effective) -> [f32; 3] {
    let mut c = [
        c[0].max(0.0) * e.gains[0],
        c[1].max(0.0) * e.gains[1],
        c[2].max(0.0) * e.gains[2],
    ];
    let y = dot(c, e.luma);
    if e.separation > 0.0 {
        let others = [
            0.5 * (c[1] + c[2]),
            0.5 * (c[2] + c[0]),
            0.5 * (c[0] + c[1]),
        ];
        let s = [0, 1, 2].map(|i| (c[i] + e.separation * (c[i] - others[i])).max(0.0));
        let ys = dot(s, e.luma);
        c = if ys > 1e-6 {
            s.map(|v| v * (y / ys))
        } else {
            s
        };
    }
    c = [0, 1, 2].map(|i| c[i] + (y * e.tint[i] - c[i]) * e.tint_strength);
    let y = dot(c, e.luma);
    [0, 1, 2].map(|i| (y + (c[i] - y) * e.saturation).max(0.0))
}

/// The SDR contrast: an S curve on an encoded value `x` (0 to 1) around
/// its middle, `k` its steepness there.
#[cfg(test)]
pub(crate) fn s_curve(x: f32, k: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x < 0.5 {
        0.5 * (2.0 * x).powf(k)
    } else {
        1.0 - 0.5 * (2.0 - 2.0 * x).powf(k)
    }
}

/// The whole of it on one colour of the plane as it is encoded (SDR: the
/// 2.2 power, 0 to 1; HDR10: the PQ signal), `exposure` the exposure
/// offset's factor, `paper_white` in nits: the colour the shader writes.
#[cfg(test)]
pub(crate) fn reference(
    encoded: [f32; 3],
    grade: &Grade,
    hdr: bool,
    exposure: f32,
    paper_white: f32,
) -> [f32; 3] {
    let e = grade.effective(hdr);
    if hdr {
        let lin = encoded.map(|v| pq_to_nits(v) * exposure / paper_white);
        let g = graded(lin, &e);
        g.map(|v| {
            nits_to_pq(MIDDLE_GREY * (v.max(0.0) / MIDDLE_GREY).powf(e.contrast) * paper_white)
        })
    } else {
        let lin = encoded.map(|v| v.max(0.0).powf(2.2) * exposure);
        let g = graded(lin, &e);
        g.map(|v| s_curve(v.clamp(0.0, 1.0).powf(1.0 / 2.2), e.contrast))
    }
}

/// The light of a PQ signal, in nits.
pub(crate) fn pq_to_nits(pq: f32) -> f32 {
    let p = pq.max(0.0).powf(1.0 / 78.843_75);
    let num = (p - 0.835_937_5).max(0.0);
    let den = (18.851_563 - 18.6875 * p).max(1e-6);
    (num / den).powf(1.0 / 0.159_301_76) * 10000.0
}

/// The PQ signal of a light in nits.
pub(crate) fn nits_to_pq(nits: f32) -> f32 {
    let y = (nits / 10000.0).clamp(0.0, 1.0);
    let p = y.powf(0.159_301_76);
    ((0.835_937_5 + 18.851_563 * p) / (1.0 + 18.6875 * p)).powf(78.843_75)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 3], b: [f32; 3], tolerance: f32) -> bool {
        a.iter()
            .zip(&b)
            .all(|(x, y)| (x - y).abs() <= tolerance * y.abs().max(1.0))
    }

    #[test]
    fn the_defaults_change_nothing_and_are_off() {
        let g = Grade::default();
        assert!(g.is_identity());
        // The tint's hue alone is no change.
        assert!(Grade {
            tint_hue: 200.0,
            ..g
        }
        .is_identity());
        for hdr in [false, true] {
            let e = g.effective(hdr);
            assert!(close(e.gains, [1.0; 3], 1e-6), "{e:?}");
            assert_eq!(e.separation, 0.0);
            assert_eq!(e.contrast, 1.0);
            for c in [
                [0.0, 0.0, 0.0],
                [0.2, 0.5, 0.9],
                [1.0, 1.0, 1.0],
                [3.0, 0.5, 7.0],
            ] {
                assert!(close(graded(c, &e), c, 1e-5), "{c:?}");
            }
        }
        // The encoded picture comes back as it was (to the curves' rounding).
        let sdr = reference([0.3, 0.6, 0.95], &g, false, 1.0, 150.0);
        assert!(close(sdr, [0.3, 0.6, 0.95], 1e-4), "{sdr:?}");
        let hdr = reference([0.3, 0.6, 0.75], &g, true, 1.0, 150.0);
        assert!(close(hdr, [0.3, 0.6, 0.75], 1e-3), "{hdr:?}");
    }

    #[test]
    fn any_filter_turns_it_on() {
        let g = Grade::default();
        for on in [
            Grade {
                saturation: 1.1,
                ..g
            },
            Grade { contrast: 0.9, ..g },
            Grade { warmth: -0.2, ..g },
            Grade {
                tint_strength: 0.1,
                ..g
            },
            Grade { cine: 0.25, ..g },
        ] {
            assert!(!on.is_identity(), "{on:?}");
        }
    }

    #[test]
    fn a_value_is_held_in_its_range_and_none_is_the_default() {
        assert_eq!(clamp(Part::Saturation, Some(3.0)), 1.5);
        assert_eq!(clamp(Part::Saturation, Some(-0.1)), 0.0);
        assert_eq!(clamp(Part::Contrast, Some(0.1)), 0.5);
        assert_eq!(clamp(Part::Grain, Some(2.0)), 1.0);
        assert_eq!(clamp(Part::Warmth, Some(-7.0)), -1.0);
        assert_eq!(clamp(Part::TintHue, Some(400.0)), 360.0);
        assert_eq!(clamp(Part::Cine, Some(f32::NAN)), 0.0);
        assert_eq!(clamp(Part::Contrast, None), 1.0);
        assert_eq!(clamp(Part::TintHue, None), 30.0);
        for part in [
            Part::Saturation,
            Part::Contrast,
            Part::Warmth,
            Part::TintHue,
            Part::TintStrength,
            Part::Cine,
            Part::TwoStrip,
            Part::Clarity,
            Part::Sharpness,
            Part::ShadowHue,
            Part::LightHue,
            Part::Split,
            Part::NeutralGreys,
            Part::Grain,
            Part::Vignette,
        ] {
            assert_eq!(
                f32::from_bits(ASKED[part.index()].load(Relaxed)),
                part.default_value(),
                "{part:?}"
            );
        }
    }

    #[test]
    fn saturation_tint_and_cine_keep_the_luminance() {
        // No channel taken below 0 by the saturation (which would add light).
        let c = [0.5, 0.35, 0.2];
        for hdr in [false, true] {
            let luma = if hdr { LUMA_2020 } else { LUMA_709 };
            for g in [
                Grade {
                    saturation: 1.4,
                    ..Grade::default()
                },
                Grade {
                    saturation: 0.6,
                    ..Grade::default()
                },
                Grade {
                    tint_strength: 0.7,
                    tint_hue: 210.0,
                    ..Grade::default()
                },
                Grade {
                    cine: 1.0,
                    warmth: -CINE_WARMTH,
                    ..Grade::default()
                },
            ] {
                let out = graded(c, &g.effective(hdr));
                assert!(
                    (dot(out, luma) - dot(c, luma)).abs() < 1e-5,
                    "{g:?}: {out:?}"
                );
            }
        }
    }

    #[test]
    fn saturation_is_the_distance_from_the_luminance_scaled() {
        let e = Grade {
            saturation: 1.5,
            ..Grade::default()
        }
        .effective(false);
        let c = [0.5, 0.25, 0.125];
        let y = dot(c, LUMA_709);
        let want = c.map(|v| y + (v - y) * 1.5);
        assert!(close(graded(c, &e), want, 1e-6));
        // Grey stays grey whatever the saturation, the contrast or the look.
        let grey = [0.4; 3];
        for g in [
            Grade {
                saturation: 0.5,
                ..Grade::default()
            },
            Grade {
                contrast: 1.5,
                ..Grade::default()
            },
            Grade {
                cine: 1.0,
                warmth: -CINE_WARMTH,
                ..Grade::default()
            },
        ] {
            let out = graded(grey, &g.effective(false));
            assert!(close(out, grey, 1e-5), "{g:?}: {out:?}");
        }
    }

    #[test]
    fn warmth_raises_red_and_lowers_blue_at_one_luminance() {
        for hdr in [false, true] {
            let luma = if hdr { LUMA_2020 } else { LUMA_709 };
            let warm = gains(1.0, luma);
            let cool = gains(-1.0, luma);
            assert!(warm[0] > 1.0 && warm[2] < 1.0, "{warm:?}");
            assert!(cool[0] < 1.0 && cool[2] > 1.0, "{cool:?}");
            assert!((dot(warm, luma) - 1.0).abs() < 1e-6);
            assert!((dot(cool, luma) - 1.0).abs() < 1e-6);
            // The ratio of red to blue: (1 + g) / (1 - g).
            assert!((warm[0] / warm[2] - (1.0 + WARMTH_GAIN) / (1.0 - WARMTH_GAIN)).abs() < 1e-5);
        }
    }

    #[test]
    fn the_tint_colour_has_its_hue_and_luminance_one() {
        let red = tint_colour(0.0, false);
        assert!(red[0] > red[1] && (red[1] - red[2]).abs() < 1e-6, "{red:?}");
        let blue = tint_colour(240.0, false);
        assert!(
            blue[2] > blue[0] && (blue[0] - blue[1]).abs() < 1e-6,
            "{blue:?}"
        );
        let green = tint_colour(120.0, false);
        assert!(
            green[1] > green[0] && (green[0] - green[2]).abs() < 1e-6,
            "{green:?}"
        );
        // HSV at 60 %: the smallest channel 0.4 of the largest.
        assert!((red[1] / red[0] - (1.0 - TINT_SATURATION)).abs() < 1e-6);
        for hue in [0.0, 30.0, 95.0, 180.0, 275.0, 330.0, 360.0] {
            assert!(
                (dot(tint_colour(hue, false), LUMA_709) - 1.0).abs() < 1e-5,
                "{hue}"
            );
            assert!(
                (dot(tint_colour(hue, true), LUMA_2020) - 1.0).abs() < 1e-5,
                "{hue}"
            );
        }
        // Full strength: the luminance in the tint colour alone.
        let e = Grade {
            tint_strength: 1.0,
            tint_hue: 0.0,
            ..Grade::default()
        }
        .effective(false);
        let c = [0.2, 0.7, 0.4];
        let y = dot(c, LUMA_709);
        assert!(close(graded(c, &e), red.map(|t| t * y), 1e-5));
    }

    #[test]
    fn the_cinema_look_pulls_the_channels_apart() {
        let e = Grade {
            cine: 1.0,
            ..Grade::default()
        }
        .effective(false);
        assert_eq!(e.separation, CINE_SEPARATION);
        assert!((e.contrast - (1.0 + CINE_CONTRAST)).abs() < 1e-6);
        assert!(e.gains[0] > e.gains[2], "warmer");
        // Without the warmth it adds: each channel further from the others,
        // at the same luminance.
        let e = Effective {
            gains: [1.0; 3],
            ..e
        };
        let c = [0.5, 0.3, 0.2];
        let out = graded(c, &e);
        assert!(out[0] - out[1] > c[0] - c[1], "{out:?}");
        assert!(out[1] - out[2] > c[1] - c[2], "{out:?}");
        assert!((dot(out, LUMA_709) - dot(c, LUMA_709)).abs() < 1e-5);
    }

    #[test]
    fn the_sdr_contrast_keeps_black_white_and_the_middle() {
        for k in [0.5, 0.8, 1.0, 1.3, 1.5 * (1.0 + CINE_CONTRAST)] {
            assert_eq!(s_curve(0.0, k), 0.0);
            assert_eq!(s_curve(1.0, k), 1.0);
            assert!((s_curve(0.5, k) - 0.5).abs() < 1e-6);
            let mut last = -1.0;
            for i in 0..=100 {
                let v = s_curve(i as f32 / 100.0, k);
                assert!(v >= last, "{k}: not rising at {i}");
                last = v;
            }
        }
        // Above 1, darks darker and lights lighter; below, flatter.
        assert!(s_curve(0.25, 1.4) < 0.25 && s_curve(0.75, 1.4) > 0.75);
        assert!(s_curve(0.25, 0.7) > 0.25 && s_curve(0.75, 0.7) < 0.75);
        assert_eq!(s_curve(0.3, 1.0), 0.3);
    }

    #[test]
    fn hdr_highlights_go_on_above_white() {
        // 600 nits on a 150-nit paper white: 4 times white, kept.
        let pq = nits_to_pq(600.0);
        for g in [
            Grade {
                saturation: 1.3,
                ..Grade::default()
            },
            Grade {
                contrast: 1.4,
                ..Grade::default()
            },
            Grade {
                cine: 1.0,
                ..Grade::default()
            },
            Grade {
                contrast: 0.6,
                ..Grade::default()
            },
        ] {
            let out = reference([pq; 3], &g, true, 1.0, 150.0);
            let nits = out.map(pq_to_nits);
            assert!(nits.iter().all(|&n| n > 150.0), "{g:?}: {nits:?}");
        }
        // The contrast's power around the middle grey: white at 4x paper
        // white goes to 0.18 (4 / 0.18)^1.4 of it.
        let out = reference(
            [pq; 3],
            &Grade {
                contrast: 1.4,
                ..Grade::default()
            },
            true,
            1.0,
            150.0,
        );
        let want = MIDDLE_GREY * (4.0f32 / MIDDLE_GREY).powf(1.4) * 150.0;
        assert!(
            (pq_to_nits(out[0]) - want).abs() < want * 2e-3,
            "{} {want}",
            pq_to_nits(out[0])
        );
        // The middle grey is kept.
        let grey = nits_to_pq(MIDDLE_GREY * 150.0);
        let out = reference(
            [grey; 3],
            &Grade {
                contrast: 1.4,
                ..Grade::default()
            },
            true,
            1.0,
            150.0,
        );
        assert!((out[0] - grey).abs() < 1e-3, "{out:?} {grey}");
    }

    #[test]
    fn the_constants_are_in_the_shader_s_order() {
        let e = Grade {
            saturation: 1.2,
            contrast: 0.8,
            warmth: 0.4,
            tint_hue: 90.0,
            tint_strength: 0.3,
            cine: 0.5,
            ..Grade::default()
        }
        .effective(true);
        let k = e.constants().map(f32::from_bits);
        assert_eq!(&k[0..3], &e.gains);
        assert_eq!(k[3], 1.2);
        assert_eq!(&k[4..7], &e.tint);
        assert_eq!(k[7], 0.3);
        assert_eq!(&k[8..11], &LUMA_2020);
        assert_eq!(k[11], e.contrast);
        assert_eq!(k[12], CINE_SEPARATION * 0.5);
        assert_eq!(&k[13..], &[0.0; 3]);
    }
}
