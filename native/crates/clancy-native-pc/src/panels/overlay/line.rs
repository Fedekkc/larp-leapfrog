//! The frame rate in a small box of the cards' look, while no card says it (F4, the menu's "FPS at the top").
use std::sync::Arc;

use super::super::Pane;
use super::canvas::{Align, Canvas, Face, Type, measure, rounded_cover};
use super::medium::{LINE, WHITE, ty};
use super::{Frame, ground, look, small};

const TEXT: Type = ty(Face::Figures, 14.0, 400, 0.0, true);

/// As it was painted last: from which text, for which picture, in which look.
#[derive(Default)]
pub(in super::super) struct Line {
    before: Option<(String, [u32; 2], look::Look, f32, Arc<Pane>)>,
}

/// `frame`: milliseconds; `shown`: pictures a second, if some are generated.
fn said(frame: f32, shown: Option<u32>) -> String {
    let text = clancy_native_core::i18n::text;
    let line = format!("{} {:.1}", text("hud.fps"), 1000.0 / frame.max(0.001));
    shown.map_or(line.clone(), |n| format!("{line}  {} {n}", text("hud.frame_generation")))
}

fn paint(text: &str, height: u32, frame: &Frame) -> Canvas {
    let k = small::scale(height) * frame.scale;
    let (w, h) = (((measure(TEXT.at(k), text) + 20.0 * k).ceil()) as u32, (24.0 * k).ceil() as u32);
    let mut c = Canvas::new(w, h);
    c.write(10.0 * k, 17.0 * k, TEXT.at(k), WHITE, 1.0, Align::Left, text);
    let card = (0.0, 0.0, w as f32, h as f32);
    c.round_ring(card, 7.0 * k, (0.9 * k).max(1.0), LINE, 0.10);
    ground(&mut c, frame, |x, y| rounded_cover(x, y, card, 7.0 * k));
    c
}

impl Line {
    /// The box for a picture of this size. None: there is no frame yet.
    pub(in super::super) fn pane(&mut self, frame: Option<f32>, shown: Option<u32>, picture: [u32; 2]) -> Option<Arc<Pane>> {
        let (text, frame) = (said(frame?, shown), Frame::of(look::now()));
        if let Some((said, over, looked, scale, pane)) = &self.before
            && (said, over, looked, scale) == (&text, &picture, &frame.look, &frame.scale)
        {
            return Some(pane.clone());
        }
        let pane = Arc::new(frame.pane(&paint(&text, picture[1], &frame), picture));
        self.before = Some((text, picture, frame.look, frame.scale, pane.clone()));
        Some(pane)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_says_the_shown_pictures_with_frame_generation() {
        let plain = said(16.9, None);
        assert!(plain.ends_with(" 59.2"), "{plain}");
        let more = said(16.9, Some(118));
        assert!(more.starts_with(&plain) && more.ends_with(" 118"), "{more}");
    }
}
