//! The player's filters of the finished picture: colours, contrast, clarity, grain and the like ([`color`], [`finish`]). The window's draw
//! ([`super::screen`]) is the place for them: over the picture and under the interface, for every picture the window shows, generated ones as well.
//! While none is on there is nothing of them: the picture is drawn by the program it always was.
use clancy_native_game::settings::Filter;

pub(super) mod color;
pub(super) mod finish;

use color::{Grade, Part};

/// So many words the filters' program is given.
pub(super) const FINISH: usize = finish::CONSTANTS;
/// Those of `Grade` in `shaders/finished.hlsl`, the first of [`color::Effective::constants`].
pub(super) const GRADE: usize = 13;

/// How the filters are set, for one present: one of them is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Filters {
    pub(super) grade: Grade,
    /// The grain's pattern.
    pub(super) seed: u32,
}

/// What their program is given.
pub(super) struct Given {
    pub(super) finish: [u32; FINISH],
    pub(super) grade: [u32; GRADE],
}

impl Filters {
    /// None: none is on.
    pub(super) fn now() -> Option<Filters> {
        let grade = Grade::current();
        (!grade.is_identity()).then(|| Filters { grade, seed: finish::seed_now() })
    }

    /// For a picture of `texels`, `shown` so large. `white`: how bright white is on a screen in HDR, 0 on another. `warm`: what the colour temperature
    /// multiplies red, green and blue by.
    pub(super) fn of(&self, texels: [u32; 2], shown: [u32; 2], white: f32, warm: [f32; 3]) -> Given {
        let hdr = white > 0.0;
        let frame = finish::Frame { plane: texels, shown: shown.map(|n| n as f32), hdr, paper_white: white, seed: self.seed };
        let mut colours = self.grade.effective(hdr);
        colours.gains.iter_mut().zip(warm).for_each(|(gain, warm)| *gain *= warm);
        let mut grade = [0; GRADE];
        grade.copy_from_slice(&colours.constants()[..GRADE]);
        Given { finish: self.grade.finish.effective(&frame).constants(), grade }
    }
}

fn part(of: Filter) -> Part {
    match of {
        Filter::Saturation => Part::Saturation,
        Filter::Contrast => Part::Contrast,
        Filter::TintHue => Part::TintHue,
        Filter::TintStrength => Part::TintStrength,
        Filter::Cine => Part::Cine,
        Filter::TwoStrip => Part::TwoStrip,
        Filter::Clarity => Part::Clarity,
        Filter::Sharpness => Part::Sharpness,
        Filter::ShadowHue => Part::ShadowHue,
        Filter::LightHue => Part::LightHue,
        Filter::Split => Part::Split,
        Filter::NeutralGreys => Part::NeutralGreys,
        Filter::Grain => Part::Grain,
        Filter::Vignette => Part::Vignette,
    }
}

/// The player sets a filter (none: it does nothing). From the next picture on.
pub(crate) fn set(of: Filter, value: Option<f64>) {
    color::ask(part(of), value);
}

/// A number a filter takes; none: it is not one of its own.
pub(crate) fn value(of: Filter, text: &str) -> Option<f64> {
    let (least, most) = part(of).range();
    text.trim().trim_start_matches('+').parse::<f64>().ok().filter(|v| (f64::from(least)..=f64::from(most)).contains(v))
}
