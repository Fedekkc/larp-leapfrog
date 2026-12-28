//! The finishing filters of ours on the finished picture, beside the colour
//! filters of `super::color`: an early colour film of two strips, local
//! contrast, fine sharpening, one hue for the shadows and another for the
//! lights, greys without pink, film grain and a vignette. Each is off by
//! default and written here from the general maths.
//!
//! # The interface
//!
//! It is laid over afterwards and is not filtered. What the title draws into its picture itself is filtered with it: the two that look around a pixel
//! are made not to show there. The local contrast leaves out a neighbour whose light is too far from the pixel's ([`REACH`]), so a letter does not
//! weigh on what is beside it, the sharpening's step is bounded ([`FINE_LIMIT`]), and both fade out at black and at white.
//!
//! # The working values
//!
//! *Encoded light*: the luminance of the plane's encoded colour, over white's:
//! 0 is black and 1 is white (in SDR the 2.2 power's signal; under HDR10 the
//! PQ signal over the paper white's, so the highlights go on above 1).
//! *Linear light*: as `super::color`'s.
//!
//! # The filters, in their order ([`reference`], the shader's `finished`)
//!
//! 1. Sharpening and local contrast, on the encoded light alone, so no hue
//!    moves ([`detail`]): the pixel moves away from the mean of its four
//!    neighbours, by a bounded step, and from eight taps on two rings around
//!    it. Both weigh `4 x (1 - x)`: nothing at black, at white and above it.
//! 2. The exposure offset, as without the filters.
//! 3. The two strips ([`strips`]): the colour is recorded twice, its red on
//!    one strip and its green and blue on the other, and printed in two inks,
//!    a vermilion and a blue-green, that make white together. Greys stay grey
//!    and the luminance is put back as it was.
//! 4. The colour filters (`super::color::graded`).
//! 5. The two tones: a blend towards the pixel's luminance in a hue, the
//!    shadows' at black, the lights' at white, the two mixed between.
//! 6. The greys without pink: where the plane's own pixel was nearly grey and
//!    not dark, what red and blue both have over green goes down, the
//!    luminance put back. The title's sunlit roads are a little mauve, which
//!    the saturation and the cinema look make pink. A blue, a red or a green
//!    has none of it and is left to the bit, whatever its strength.
//! 7. The vignette: the light over `(1 + s r^2)^2`, `r` 1 in the corners, the
//!    shape of a lens's natural falloff (the cosine's fourth power).
//! 8. The contrast and the encoding, as `super::color`'s.
//! 9. The grain: the encoded colour times `1 + g n (1 - x)`, `n` one draw a
//!    grain ([`noise`]): none in black, none in white. The pattern holds for a
//!    twenty-fourth of a second ([`seed_now`]), whatever the frame rate, so
//!    generated frames wear their neighbours' grain and a high frame rate does
//!    not wash it out.

#[cfg(test)]
use super::color::dot;
use super::color::{BT709_TO_2020, tint_colour};

/// The finishing filters' settings, one value each.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Finish {
    /// The two strips, 0 (off) to 1.
    pub two_strip: f32,
    /// The local contrast, 0 (off) to 1.
    pub clarity: f32,
    /// The fine sharpening, 0 (off) to 1.
    pub sharpness: f32,
    /// The shadows' hue, in degrees.
    pub shadow_hue: f32,
    /// The lights' hue, in degrees.
    pub light_hue: f32,
    /// How much of the two hues, 0 (off) to 1.
    pub split: f32,
    /// How much of the pink goes out of the greys, 0 (off) to 1.
    pub neutral_greys: f32,
    /// The grain, 0 (off) to 1.
    pub grain: f32,
    /// The vignette, 0 (off) to 1.
    pub vignette: f32,
}

impl Default for Finish {
    fn default() -> Self {
        use super::color::Part;
        Finish {
            two_strip: Part::TwoStrip.default_value(),
            clarity: Part::Clarity.default_value(),
            sharpness: Part::Sharpness.default_value(),
            shadow_hue: Part::ShadowHue.default_value(),
            light_hue: Part::LightHue.default_value(),
            split: Part::Split.default_value(),
            neutral_greys: Part::NeutralGreys.default_value(),
            grain: Part::Grain.default_value(),
            vignette: Part::Vignette.default_value(),
        }
    }
}

/// Under this a strength is none.
const OFF: f32 = 1e-4;

impl Finish {
    /// Whether it changes nothing (the two hues alone change nothing).
    pub fn is_identity(&self) -> bool {
        [
            self.two_strip,
            self.clarity,
            self.sharpness,
            self.split,
            self.neutral_greys,
            self.grain,
            self.vignette,
        ]
        .iter()
        .all(|&s| s <= OFF)
    }
}

/// How far from the pixel's encoded light a neighbour's may be before it
/// weighs nothing in the local contrast (a letter's edge, a roof on the sky).
pub(crate) const REACH: f32 = 0.25;
/// What the local contrast adds of the pixel's distance from what is around
/// it, at full strength.
pub(crate) const CLARITY_GAIN: f32 = 2.0;
/// The two rings of the local contrast, in texels at 1440 lines: four taps on
/// each, each between four texels.
pub(crate) const RINGS: [[f32; 2]; 2] = [[4.5, 1.5], [10.5, 4.5]];
/// What the sharpening adds of the pixel's distance from its four neighbours'
/// mean, at full strength.
pub(crate) const FINE_GAIN: f32 = 1.2;
/// The sharpening's largest step in encoded light, at full strength.
pub(crate) const FINE_LIMIT: f32 = 0.06;
/// How much of the two hues goes into the picture at full strength.
pub(crate) const SPLIT_MOST: f32 = 0.5;
/// The grain's largest swing at full strength, as a part of the encoded light.
pub(crate) const GRAIN_MOST: f32 = 0.5;
/// Up to here a pixel is a grey to the filter of the pink (what its smallest
/// channel lacks of its largest, on linear light), and from there it is a
/// colour, which that filter leaves alone.
pub(crate) const GREY: f32 = 0.25;
pub(crate) const COLOURED: f32 = 0.6;
/// Grains a second: a film's frames.
const GRAINS_A_SECOND: u128 = 24;

/// What each strip records of the linear red, green and blue: the first the
/// red, the second the green with a little of the blue, so that a lawn stays
/// grey-green rather than brown. Each adds up to 1.
const RECORDS: [[f64; 3]; 2] = [[1.0, 0.0, 0.0], [0.0, 0.85, 0.15]];
/// What the first strip's ink, a vermilion, gives red, green and blue; the
/// second's, a blue-green, gives the rest of white.
const INK: [f64; 3] = [1.0, 0.16, 0.10];
/// How much further apart the two records are printed than they were taken.
const APART: f64 = 0.25;

type Matrix = [[f64; 3]; 3];

fn times(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

fn inverse(m: &Matrix) -> Matrix {
    let cofactor = |i: usize, j: usize| {
        let at = |r: usize, c: usize| m[(i + r) % 3][(j + c) % 3];
        at(1, 1) * at(2, 2) - at(1, 2) * at(2, 1)
    };
    let whole: f64 = (0..3).map(|j| m[0][j] * cofactor(0, j)).sum();
    std::array::from_fn(|i| std::array::from_fn(|j| cofactor(j, i) / whole))
}

/// The two strips at `strength`, on the linear colour in Rec. 709's primaries
/// (SDR) or in Rec. 2020's (`hdr`): recorded and printed in the first, so the
/// inks are the same two colours in both.
pub(crate) fn strips(strength: f32, hdr: bool) -> [[f32; 3]; 3] {
    let apart = |i: usize, j: usize| RECORDS[i][j] + APART * (RECORDS[i][j] - RECORDS[1 - i][j]);
    let mut m: Matrix = std::array::from_fn(|i| {
        std::array::from_fn(|j| INK[i] * apart(0, j) + (1.0 - INK[i]) * apart(1, j))
    });
    if hdr {
        let wide: Matrix = BT709_TO_2020.map(|row| row.map(f64::from));
        m = times(&wide, &times(&m, &inverse(&wide)));
    }
    let s = f64::from(strength.clamp(0.0, 1.0));
    std::array::from_fn(|i| {
        std::array::from_fn(|j| (f64::from(u8::from(i == j)) * (1.0 - s) + m[i][j] * s) as f32)
    })
}

/// Which filters are on, as the shader's `parts`.
const LOCAL: u32 = 1;
const STRIPS: u32 = 2;
const TWO_TONES: u32 = 4;
const VIGNETTE: u32 = 8;
const GRAIN: u32 = 16;
const GREYS: u32 = 32;

/// The picture the filters run on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Frame {
    /// The plane read, in texels.
    pub plane: [u32; 2],
    /// Where it is drawn, in the target's pixels.
    pub shown: [f32; 2],
    pub hdr: bool,
    /// In nits, for HDR10.
    pub paper_white: f32,
    /// The grain's pattern.
    pub seed: u32,
}

/// How many root constants the filters take, after the draw's and the colour
/// filters'.
pub(crate) const CONSTANTS: usize = 30;

/// What the shader is given (`Finish` in `shaders/filters.hlsl`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Effective {
    pub strips: [[f32; 3]; 3],
    pub clarity: f32,
    pub sharpness: f32,
    pub split: f32,
    pub shadow: [f32; 3],
    pub light: [f32; 3],
    pub grain: f32,
    pub vignette: f32,
    /// One texel of the plane.
    pub texel: [f32; 2],
    /// The rings' scale.
    pub spread: f32,
    /// The encoded value of white.
    pub white: f32,
    /// Half the picture's sides over half its diagonal.
    pub across: [f32; 2],
    pub seed: u32,
    /// Pixels a side of a grain.
    pub cell: u32,
    pub parts: u32,
    pub greys: f32,
}

impl Finish {
    pub(crate) fn effective(&self, frame: &Frame) -> Effective {
        let on = |s: f32, part: u32| if s > OFF { part } else { 0 };
        let size = frame.plane.map(|v| v.max(1) as f32);
        let shown = frame.shown.map(|v| v.max(1.0));
        let diagonal = shown[0].hypot(shown[1]);
        let strength = |s: f32| s.clamp(0.0, 1.0);
        Effective {
            strips: strips(self.two_strip, frame.hdr),
            clarity: strength(self.clarity) * CLARITY_GAIN,
            sharpness: strength(self.sharpness) * FINE_GAIN,
            split: strength(self.split) * SPLIT_MOST,
            shadow: tint_colour(self.shadow_hue, frame.hdr),
            light: tint_colour(self.light_hue, frame.hdr),
            grain: strength(self.grain) * GRAIN_MOST,
            vignette: strength(self.vignette),
            texel: size.map(|v| 1.0 / v),
            // (On a smaller picture the rings keep their texels: closer, the
            // taps would be the four neighbours'.)
            spread: (size[1] / 1440.0).max(1.0),
            white: if frame.hdr {
                super::color::nits_to_pq(frame.paper_white)
            } else {
                1.0
            },
            across: shown.map(|v| v / diagonal),
            seed: frame.seed,
            // One pixel up to 1440 lines, two on a 4K screen.
            cell: ((shown[1] / 1440.0).round() as u32).max(1),
            parts: on(self.clarity.max(self.sharpness), LOCAL)
                | on(self.two_strip, STRIPS)
                | on(self.split, TWO_TONES)
                | on(self.vignette, VIGNETTE)
                | on(self.grain, GRAIN)
                | on(self.neutral_greys, GREYS),
            greys: strength(self.neutral_greys),
        }
    }
}

impl Effective {
    /// The root constants, in the order of the shader's `Finish`.
    pub(crate) fn constants(&self) -> [u32; CONSTANTS] {
        let f = f32::to_bits;
        let row = |c: [f32; 3], with: f32| [f(c[0]), f(c[1]), f(c[2]), f(with)];
        let rows = [
            row(self.strips[0], self.clarity),
            row(self.strips[1], self.sharpness),
            row(self.strips[2], self.split),
            row(self.shadow, self.grain),
            row(self.light, self.vignette),
            [
                f(self.texel[0]),
                f(self.texel[1]),
                f(self.spread),
                f(self.white),
            ],
            [f(self.across[0]), f(self.across[1]), self.seed, self.cell],
        ];
        let mut out = [0; CONSTANTS];
        for (i, v) in rows.iter().flatten().enumerate() {
            out[i] = *v;
        }
        out[CONSTANTS - 2] = self.parts;
        out[CONSTANTS - 1] = f(self.greys);
        out
    }
}

/// The grain's pattern now: another every twenty-fourth of a second.
pub(crate) fn seed_now() -> u32 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    seed_at(START.get_or_init(std::time::Instant::now).elapsed())
}

fn seed_at(run: std::time::Duration) -> u32 {
    (run.as_micros() * GRAINS_A_SECOND / 1_000_000) as u32
}

/// The numbers above as `shaders/filters.hlsl` has to have them: `cargo test` holds the one to the other.
#[cfg(test)]
pub(crate) fn said_in_the_shader() -> String {
    let [[a, b], [c, d]] = RINGS;
    format!(
        "#define REACH {REACH:?}\n#define FINE_LIMIT {FINE_LIMIT:?}\n#define GREY {GREY:?}\n#define COLOURED {COLOURED:?}\n#define A {a:?}\n#define B {b:?}\n#define C {c:?}\n#define D {d:?}\n"
    )
}

/// The filters on the processor: what the tests hold the shader to.
#[cfg(test)]
pub(crate) mod reference {
    use super::*;
    use super::super::color::{Grade, MIDDLE_GREY, graded, nits_to_pq, pq_to_nits, s_curve};

    /// The shader's `noise`.
    pub(crate) fn noise(at: [u32; 2], seed: u32) -> f32 {
        let mut h = at[0].wrapping_mul(0x9E37_79B1)
            ^ at[1].wrapping_mul(0x85EB_CA77)
            ^ seed.wrapping_mul(0xC2B2_AE3D);
        h ^= h >> 16;
        h = h.wrapping_mul(0x85EB_CA6B);
        h ^= h >> 13;
        h = h.wrapping_mul(0xC2B2_AE35);
        h ^= h >> 16;
        ((h & 0xFFFF) as f32 - (h >> 16) as f32) / 65535.0
    }

    /// The encoded light `x` becomes `x` times this, `near` the mean of its
    /// four neighbours' and `rings` the eight taps'.
    pub(crate) fn detail(x: f32, near: f32, rings: [f32; 8], e: &Effective) -> f32 {
        let d = e.sharpness * (x - near);
        let fine = d / (1.0 + d.abs() / FINE_LIMIT);
        let around: f32 = rings
            .iter()
            .map(|r| {
                let d = r - x;
                d * (1.0 - d.abs() / REACH).clamp(0.0, 1.0)
            })
            .sum();
        1.0 + 4.0 * (1.0 - x).clamp(0.0, 1.0) * (fine - e.clarity * around / 8.0)
    }

    pub(crate) fn two_strip(c: [f32; 3], m: &[[f32; 3]; 3], luma: [f32; 3]) -> [f32; 3] {
        let print = m.map(|row| dot(row, c).max(0.0));
        let (y, yp) = (dot(c, luma), dot(print, luma));
        if yp > 1e-6 {
            print.map(|v| v * (y / yp))
        } else {
            print
        }
    }

    pub(crate) fn two_tones(c: [f32; 3], e: &Effective, luma: [f32; 3]) -> [f32; 3] {
        let y = dot(c, luma);
        let at = y.clamp(0.0, 1.0).powf(1.0 / 2.2);
        let high = at * at * (3.0 - 2.0 * at);
        [0, 1, 2].map(|i| {
            let tint = e.shadow[i] + (e.light[i] - e.shadow[i]) * high;
            c[i] + (y * tint - c[i]) * e.split
        })
    }

    /// The colour `c` of a pixel that was `own` before the filters.
    pub(crate) fn no_pink(c: [f32; 3], own: [f32; 3], e: &Effective, luma: [f32; 3]) -> [f32; 3] {
        let step = |low: f32, high: f32, x: f32| {
            let t = ((x - low) / (high - low)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let top = own[0].max(own[1]).max(own[2]);
        let low = own[0].min(own[1]).min(own[2]);
        let grey = 1.0 - step(GREY, COLOURED, (top - low) / top.max(1e-6));
        let lit = step(0.1, 0.4, dot(own, luma).clamp(0.0, 1.0).powf(1.0 / 2.2));
        let pink = e.greys * grey * lit * (c[0].min(c[2]) - c[1]).max(0.0);
        let clean = [c[0] - pink, c[1], c[2] - pink];
        clean.map(|v| v * (dot(c, luma) / dot(clean, luma).max(1e-6)))
    }

    /// The light's divisor at `uv` of the picture.
    pub(crate) fn falloff(uv: [f32; 2], e: &Effective) -> f32 {
        let from = [0, 1].map(|i| (uv[i] * 2.0 - 1.0) * e.across[i]);
        (1.0 + e.vignette * (from[0] * from[0] + from[1] * from[1])).powi(2)
    }

    /// What is around a pixel, encoded as the plane has it.
    #[derive(Clone, Copy, Debug)]
    pub(crate) struct Around {
        pub near: [[f32; 3]; 4],
        pub rings: [[f32; 3]; 8],
    }

    impl Around {
        /// A flat area of `c`.
        pub(crate) fn flat(c: [f32; 3]) -> Around {
            Around {
                near: [c; 4],
                rings: [c; 8],
            }
        }
    }

    /// The whole of it on the pixel `at` of the target, `uv` of the picture:
    /// `encoded` the plane's colour there, the colour the shader writes.
    pub(crate) fn finished(
        encoded: [f32; 3],
        around: &Around,
        (uv, at): ([f32; 2], [u32; 2]),
        grade: &Grade,
        frame: &Frame,
        exposure: f32,
    ) -> [f32; 3] {
        let hdr = frame.hdr;
        let (e, colour) = (grade.finish.effective(frame), grade.effective(hdr));
        let light = |c: [f32; 3]| dot(c.map(|v| v.max(0.0)), colour.luma) / e.white;
        let mut gain = exposure;
        if e.parts & LOCAL != 0 {
            let x = light(encoded);
            let near = around.near.map(light).iter().sum::<f32>() / 4.0;
            let ratio = detail(x, near, around.rings.map(light), &e);
            gain *= if hdr {
                let was = pq_to_nits(x * e.white);
                if was > 1e-4 {
                    pq_to_nits(x * ratio * e.white) / was
                } else {
                    1.0
                }
            } else {
                ratio.powf(2.2)
            };
        }
        let mut lin = if hdr {
            encoded.map(|v| pq_to_nits(v) * gain / frame.paper_white)
        } else {
            encoded.map(|v| v.max(0.0).powf(2.2) * gain)
        };
        let own = lin;
        if e.parts & STRIPS != 0 {
            lin = two_strip(lin, &e.strips, colour.luma);
        }
        lin = graded(lin, &colour);
        if e.parts & TWO_TONES != 0 {
            lin = two_tones(lin, &e, colour.luma);
        }
        if e.parts & GREYS != 0 {
            lin = no_pink(lin, own, &e, colour.luma);
        }
        if e.parts & VIGNETTE != 0 {
            let fall = falloff(uv, &e);
            lin = lin.map(|v| v / fall);
        }
        let mut out = if hdr {
            lin.map(|v| {
                nits_to_pq(
                    MIDDLE_GREY
                        * (v.max(0.0) / MIDDLE_GREY).powf(colour.contrast)
                        * frame.paper_white,
                )
            })
        } else {
            lin.map(|v| s_curve(v.clamp(0.0, 1.0).powf(1.0 / 2.2), colour.contrast))
        };
        if e.parts & GRAIN != 0 {
            let x = dot(out, colour.luma) / e.white;
            let g =
                1.0 + e.grain * noise(at.map(|v| v / e.cell), e.seed) * (1.0 - x).clamp(0.0, 1.0);
            out = out.map(|v| (v * g).clamp(0.0, 1.0));
        }
        out
    }
}

#[cfg(test)]
mod tests;
