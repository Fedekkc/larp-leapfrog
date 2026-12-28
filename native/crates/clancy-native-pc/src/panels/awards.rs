//! The achievements' page over the whole picture, as [`crate::achievements`] fills it, in the look of the menu's card and the panels. Laid out on
//! 1920 x 1080 and scaled: the build, the title and all progress at the top, the tabs under them, eight rows a page on the left with a bar, the
//! chosen one on a card at the right, and the buttons at the bottom. Behind it the player's own picture ([`set_background`]), darkened, or the ground.

use std::sync::{Arc, Mutex};

use super::awards_glyphs as glyphs;
use crate::achievements::page::Go;
use super::overlay::canvas::{Align, Canvas, Face, Type, measure, rounded_cover};
use super::overlay::medium::{ACCENT, AMBER, GREEN, LABEL, LINE, QUIET, SOFT, WHITE, ty};

/// One row of the list.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct HubRow {
    /// The achievement's index (id - 1), for its picture.
    pub(crate) index: usize,
    pub(crate) name: String,
    pub(crate) points: u32,
    /// The share of players who have it ("35.4%"), and whether that makes it rare.
    pub(crate) share: String,
    pub(crate) rare: bool,
    pub(crate) unlocked: bool,
    pub(crate) pinned: bool,
}

/// The selected achievement, on the right.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct HubDetail {
    /// The achievement's index (id - 1), for its picture.
    pub(crate) index: usize,
    pub(crate) name: String,
    pub(crate) description: String,
    /// "Unlocked" or "Locked".
    pub(crate) status: String,
    pub(crate) unlocked: bool,
    pub(crate) points: u32,
    /// "35.4% of players".
    pub(crate) share: String,
    /// The unlock date, or the percent reached while locked (may be empty).
    pub(crate) note: String,
}

/// What the hub shows, in the reader's language.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct HubView {
    pub(crate) title: String,
    pub(crate) tabs: Vec<String>,
    pub(crate) tab: usize,
    /// "54 achievements" (and the order, when it is not the title's) and "12 unlocked", over the list.
    pub(crate) count_left: String,
    pub(crate) count_right: String,
    /// The rows of the page shown, and which of them is selected.
    pub(crate) rows: Vec<HubRow>,
    pub(crate) selected: usize,
    /// The page shown and how many there are (the scroll bar).
    pub(crate) page: usize,
    pub(crate) pages: usize,
    /// "3 / 54" under the list, or the empty text.
    pub(crate) counter: String,
    pub(crate) empty: Option<String>,
    pub(crate) detail: Option<HubDetail>,
    pub(crate) progress_label: String,
    /// 0..=1.
    pub(crate) progress: f32,
    pub(crate) score: String,
    pub(crate) score_label: String,
    pub(crate) earned: String,
    pub(crate) earned_label: String,
    /// The footer: the captions of the order, of the primary action (pin/unpin) and of Back.
    pub(crate) sort: String,
    pub(crate) primary: Option<String>,
    pub(crate) back: String,
    /// Pad prompts (LB, RB, A, B) as Xbox or PlayStation buttons, or keys (Q, E, Enter, Esc).
    pub(crate) prompts: Prompts,
    /// A line under the list (a save failure), may be empty.
    pub(crate) note: String,
}

/// What the prompts show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Prompts {
    #[default]
    Keys,
    Xbox,
    PlayStation,
}

/// The prompts the page uses; the first four have pictures.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Button {
    Prev,
    Next,
    Select,
    Back,
    Sort,
}

impl Prompts {
    fn key(self, b: Button) -> &'static str {
        match b {
            Button::Prev => "Q",
            Button::Next => "E",
            Button::Select => "Enter",
            Button::Back => "Esc",
            Button::Sort => "Space",
        }
    }

    /// The button's picture, straight-alpha BGRA `glyphs::SIDE` square; none for keys and for Sort's.
    fn glyph(self, b: Button) -> Option<&'static [u8]> {
        static DECODED: std::sync::OnceLock<Vec<Vec<u8>>> = std::sync::OnceLock::new();
        let all = DECODED.get_or_init(|| {
            [glyphs::XB_LB, glyphs::XB_RB, glyphs::XB_A, glyphs::XB_B, glyphs::PS_LB, glyphs::PS_RB, glyphs::PS_A, glyphs::PS_B]
                .iter()
                .map(|rle| glyphs::decode(rle))
                .collect()
        });
        let set = match self {
            _ if matches!(b, Button::Sort) => return None,
            Prompts::Keys => return None,
            Prompts::Xbox => 0,
            Prompts::PlayStation => 4,
        };
        all.get(set + b as usize).map(Vec::as_slice)
    }
}

/// The background picture: width, height and BGR pixels.
type Picture = (u32, u32, Arc<Vec<u8>>);

static BACKGROUND: Mutex<Option<Picture>> = Mutex::new(None);
/// The background scaled to the last output size painted.
static SCALED: Mutex<Option<((u32, u32), Arc<Vec<u8>>)>> = Mutex::new(None);

/// Sets the page's background picture (`w` x `h` BGR).
pub(crate) fn set_background(w: u32, h: u32, bgr: Vec<u8>) {
    if w == 0 || h == 0 || bgr.len() != (w * h * 3) as usize {
        return;
    }
    *BACKGROUND.lock().unwrap_or_else(|e| e.into_inner()) = Some((w, h, Arc::new(bgr)));
    *SCALED.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The background scaled to cover `w` x `h` (cut at the sides or top and bottom), once a size.
fn background_for(w: u32, h: u32) -> Option<Arc<Vec<u8>>> {
    let (sw, sh, src) = BACKGROUND.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    let mut scaled = SCALED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((size, px)) = scaled.as_ref()
        && *size == (w, h)
    {
        return Some(px.clone());
    }
    let px = Arc::new(cover(&src, sw, sh, w, h));
    *scaled = Some(((w, h), px.clone()));
    Some(px)
}

/// `src` (`sw` x `sh` BGR) scaled, bilinear, to cover `w` x `h`, centred.
fn cover(src: &[u8], sw: u32, sh: u32, w: u32, h: u32) -> Vec<u8> {
    let s = (w as f32 / sw as f32).max(h as f32 / sh as f32);
    let (ox, oy) = ((sw as f32 * s - w as f32) / 2.0, (sh as f32 * s - h as f32) / 2.0);
    let mut out = vec![0u8; (w * h * 3) as usize];
    for y in 0..h {
        let v = ((y as f32 + 0.5 + oy) / s - 0.5).clamp(0.0, (sh - 1) as f32);
        let (v0, fv) = (v as u32, v.fract());
        let v1 = (v0 + 1).min(sh - 1);
        for x in 0..w {
            let u = ((x as f32 + 0.5 + ox) / s - 0.5).clamp(0.0, (sw - 1) as f32);
            let (u0, fu) = (u as u32, u.fract());
            let u1 = (u0 + 1).min(sw - 1);
            let at = |uu: u32, vv: u32, c: u32| f32::from(src[((vv * sw + uu) * 3 + c) as usize]);
            for c in 0..3 {
                let top = at(u0, v0, c) * (1.0 - fu) + at(u1, v0, c) * fu;
                let low = at(u0, v1, c) * (1.0 - fu) + at(u1, v1, c) * fu;
                out[((y * w + x) * 3 + c) as usize] = (top * (1.0 - fv) + low * fv).round() as u8;
            }
        }
    }
    out
}

/// The pictures, by index: `ICON_SIDE` square straight-alpha BGRA, set once read.
static ICONS: Mutex<Option<Arc<Vec<Option<Vec<u8>>>>>> = Mutex::new(None);
/// The pictures' side in pixels.
pub(crate) const ICON_SIDE: u32 = 128;

/// Sets the achievements' pictures (index = id - 1; `None` draws a mark instead).
pub(crate) fn set_icons(icons: Vec<Option<Vec<u8>>>) {
    *ICONS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(icons));
}

fn icons() -> Option<Arc<Vec<Option<Vec<u8>>>>> {
    ICONS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The grid the page is laid out on.
const GRID: (f32, f32) = (1920.0, 1080.0);
/// The list's sides, the card's, and where both begin and end.
const LIST: (f32, f32) = (96.0, 1040.0);
const CARD: (f32, f32) = (1096.0, 1824.0);
const TOP: f32 = 252.0;
const BOTTOM: f32 = 956.0;
const ROW: f32 = (BOTTOM - TOP) / 8.0;
/// The ground, as the panels' darkest, and how much of it lies over the player's picture.
const GROUND: [u8; 3] = [13, 14, 17];
const OVER_PICTURE: f32 = 0.86;

const BRAND: Type = ty(Face::Names, 17.0, 400, 0.12, false);
const TITLE: Type = ty(Face::Large, 46.0, 600, 0.0, false);
const TAB: Type = ty(Face::Names, 18.0, 400, 0.08, false);
const HEAD: Type = ty(Face::Names, 16.0, 400, 0.12, false);
const NAME: Type = ty(Face::Ui, 24.0, 600, 0.0, false);
const FIGURE: Type = ty(Face::Figures, 20.0, 400, 0.0, true);
const SCORE: Type = ty(Face::Large, 30.0, 600, 0.0, true);
const SMALL: Type = ty(Face::Ui, 17.0, 400, 0.0, false);
const BIG_NAME: Type = ty(Face::Large, 34.0, 600, 0.0, false);
const BODY: Type = ty(Face::Ui, 21.0, 400, 0.0, false);
const CAP: Type = ty(Face::Names, 16.0, 400, 0.04, false);
const KEY: Type = ty(Face::Ui, 19.0, 400, 0.0, false);

/// Where the grid lands on the output: scale and offset.
#[derive(Clone, Copy)]
struct Fit {
    s: f32,
    x: f32,
    y: f32,
}

impl Fit {
    fn new(w: u32, h: u32) -> Fit {
        let s = (w as f32 / GRID.0).min(h as f32 / GRID.1);
        Fit { s, x: (w as f32 - GRID.0 * s) / 2.0, y: (h as f32 - GRID.1 * s) / 2.0 }
    }

    fn rect(self, (x, y, w, h): Rect) -> Rect {
        (self.x + x * self.s, self.y + y * self.s, w * self.s, h * self.s)
    }
}

/// A rectangle `(x, y, w, h)` on the grid.
type Rect = (f32, f32, f32, f32);

struct Paint {
    c: Canvas,
    f: Fit,
    /// What a click does, and where on the grid.
    spots: Vec<(Rect, Go)>,
}

/// The page as last painted: its size, and what a click does where.
static SPOTS: Mutex<Option<([u32; 2], Vec<(Rect, Go)>)>> = Mutex::new(None);

/// What a click at `(x, y)` in a window of that size does on the page last painted.
pub(super) fn hit((x, y): (i32, i32), (wide, high): (i32, i32)) -> Option<Go> {
    let spots = SPOTS.lock().unwrap_or_else(|e| e.into_inner());
    let ([w, h], spots) = spots.as_ref()?;
    if wide <= 0 || high <= 0 {
        return None;
    }
    let f = Fit::new(*w, *h);
    let at = ((x as f32 + 0.5) * *w as f32 / wide as f32, (y as f32 + 0.5) * *h as f32 / high as f32);
    let on = |rect: Rect| {
        let (l, t, w, h) = f.rect(rect);
        at.0 >= l && at.1 >= t && at.0 < l + w && at.1 < t + h
    };
    spots.iter().find(|(rect, _)| on(*rect)).map(|&(_, go)| go)
}

impl Paint {
    fn rect(&mut self, rect: Rect, radius: f32, colour: [u8; 3], alpha: f32) {
        self.c.round_rect(self.f.rect(rect), radius * self.f.s, colour, alpha);
    }

    fn ring(&mut self, rect: Rect, radius: f32, colour: [u8; 3], alpha: f32) {
        self.c.round_ring(self.f.rect(rect), radius * self.f.s, (1.2 * self.f.s).max(1.0), colour, alpha);
    }

    fn hairline(&mut self, from: f32, to: f32, y: f32) {
        let (x, y, w, _) = self.f.rect((from, y, to - from, 0.0));
        self.c.round_rect((x, y.round(), w, (1.2 * self.f.s).round().max(1.0)), 0.0, LINE, 0.09);
    }

    fn line(&mut self, points: &[(f32, f32)], colour: [u8; 3], width: f32) {
        let points: Vec<_> = points.iter().map(|&(x, y)| (self.f.x + x * self.f.s, self.f.y + y * self.f.s)).collect();
        self.c.polyline(&points, &vec![colour; points.len() - 1], width * self.f.s, 1.0);
    }

    fn wide(&self, t: Type, text: &str) -> f32 {
        measure(t.at(self.f.s), text) / self.f.s
    }

    /// `text` from `x`, or ending there. Returns its width.
    fn write(&mut self, x: f32, baseline: f32, t: Type, colour: [u8; 3], align: Align, text: &str) -> f32 {
        let (x, y, ..) = self.f.rect((x, baseline, 0.0, 0.0));
        self.c.write(x, y, t.at(self.f.s), colour, 1.0, align, text) / self.f.s
    }

    /// `text` with its middle at `x`.
    fn middle(&mut self, x: f32, baseline: f32, t: Type, colour: [u8; 3], text: &str) {
        self.write(x - self.wide(t, text) / 2.0, baseline, t, colour, Align::Left, text);
    }

    /// `text` cut with an ellipsis to fit `room`.
    fn fit(&self, t: Type, text: &str, room: f32) -> String {
        if self.wide(t, text) <= room {
            return text.to_owned();
        }
        let mut cut = text.to_owned();
        while cut.pop().is_some() {
            let shown = format!("{}\u{2026}", cut.trim_end());
            if self.wide(t, &shown) <= room {
                return shown;
            }
        }
        String::new()
    }

    /// `text` in lines no wider than `room`, at most `most` of them: between words, or between the letters where there are no spaces.
    fn wrap(&self, t: Type, text: &str, room: f32, most: usize) -> Vec<String> {
        let mut lines = vec![String::new()];
        for word in text.split_inclusive(' ') {
            let letters: Vec<String> = if self.wide(t, word) > room { word.chars().map(String::from).collect() } else { vec![word.to_owned()] };
            for piece in letters {
                let line = lines.last_mut().expect("there is one");
                if !line.is_empty() && self.wide(t, format!("{line}{piece}").trim_end()) > room {
                    lines.push(piece);
                } else {
                    line.push_str(&piece);
                }
            }
        }
        if lines.len() > most {
            let rest = lines.split_off(most - 1).concat();
            lines.push(self.fit(t, &rest, room));
        }
        lines
    }

    /// A square straight-alpha BGRA picture, `side` pixels a side, on the grid's square `(x, y, size)`; grey and dark when `dim`.
    fn image(&mut self, bgra: &[u8], side: u32, (x, y, size): (f32, f32, f32), radius: f32, dim: bool) {
        if side == 0 || bgra.len() < (side * side * 4) as usize {
            return;
        }
        let rect = self.f.rect((x, y, size, size));
        let (x0, y0, size, _) = rect;
        let step = side as f32 / size;
        let sample = |u: f32, v: f32| {
            let (u, v) = (u.clamp(0.0, (side - 1) as f32), v.clamp(0.0, (side - 1) as f32));
            let (u0, v0) = (u as u32, v as u32);
            let (u1, v1) = ((u0 + 1).min(side - 1), (v0 + 1).min(side - 1));
            let at = |u: u32, v: u32, c: usize| f32::from(bgra[((v * side + u) * 4) as usize + c]);
            [0, 1, 2, 3].map(|c| {
                let line = |v| at(u0, v, c) + (at(u1, v, c) - at(u0, v, c)) * u.fract();
                line(v0) + (line(v1) - line(v0)) * v.fract()
            })
        };
        for py in y0.floor() as i32..(y0 + size).ceil() as i32 {
            for px in x0.floor() as i32..(x0 + size).ceil() as i32 {
                let (cx, cy) = (px as f32 + 0.5, py as f32 + 0.5);
                let cover = rounded_cover(cx, cy, rect, radius * self.f.s);
                if cover <= 0.0 {
                    continue;
                }
                let [b, g, r, a] = sample((cx - x0) * step - 0.5, (cy - y0) * step - 0.5);
                let colour = if dim { [(0.299 * r + 0.587 * g + 0.114 * b) * 0.5; 3] } else { [r, g, b] };
                self.c.put(px, py, colour.map(|v| v.round() as u8), a / 255.0 * cover);
            }
        }
    }

    /// An achievement's picture, or a tile with what it is worth where there is none.
    fn tile(&mut self, icons: Option<&[Option<Vec<u8>>]>, index: usize, points: u32, unlocked: bool, (x, y, size): (f32, f32, f32)) {
        let radius = size * 0.13;
        if let Some(Some(bgra)) = icons.and_then(|i| i.get(index)) {
            self.image(bgra, ICON_SIDE, (x, y, size), radius, !unlocked);
            return;
        }
        let rect = (x, y, size, size);
        self.rect(rect, radius, if unlocked { ACCENT } else { LINE }, if unlocked { 0.92 } else { 0.06 });
        if !unlocked {
            self.ring(rect, radius, LINE, 0.10);
        }
        let (figure, ink) = (ty(Face::Large, size * 0.40, 600, 0.0, false), if unlocked { WHITE } else { LABEL });
        self.middle(x + size / 2.0, y + size * 0.56, figure, ink, &points.to_string());
        self.middle(x + size / 2.0, y + size * 0.83, ty(Face::Names, size * 0.22, 400, 0.04, false), ink, "G");
    }

    /// A tick or a lock in a square of `size` at `(x, y)`.
    fn state(&mut self, unlocked: bool, x: f32, y: f32, size: f32) {
        let at = |u: f32, v: f32| (x + u * size, y + v * size);
        if unlocked {
            return self.line(&[at(0.12, 0.55), at(0.40, 0.82), at(0.90, 0.24)], GREEN, size * 0.13);
        }
        self.line(&[at(0.30, 0.48), at(0.30, 0.28), at(0.40, 0.14), at(0.60, 0.14), at(0.70, 0.28), at(0.70, 0.48)], QUIET, size * 0.10);
        self.rect((x + size * 0.16, y + size * 0.46, size * 0.68, size * 0.46), size * 0.09, QUIET, 1.0);
    }

    /// How wide [`Paint::prompt`] is.
    fn prompt_wide(&self, prompts: Prompts, b: Button) -> f32 {
        if prompts == Prompts::Keys { (self.wide(CAP, prompts.key(b)) + 18.0).max(PROMPT) } else { PROMPT }
    }

    /// The pad's button or the key, its middle on `mid`. Returns its width.
    fn prompt(&mut self, prompts: Prompts, b: Button, x: f32, mid: f32) -> f32 {
        let wide = self.prompt_wide(prompts, b);
        let top = mid - PROMPT / 2.0;
        if let Some(bgra) = prompts.glyph(b) {
            self.image(bgra, glyphs::SIDE, (x, top, PROMPT), 0.0, false);
        } else if prompts == Prompts::Keys {
            let rect = (x, top, wide, PROMPT);
            self.rect(rect, 6.0, LINE, 0.08);
            self.ring(rect, 6.0, LINE, 0.28);
            self.middle(x + wide / 2.0, mid + 6.0, CAP, SOFT, prompts.key(b));
        } else {
            self.left_button(prompts, x, mid);
        }
        wide
    }

    /// The left of a pad's four buttons (X, or the square), drawn to match the pictures of the others.
    fn left_button(&mut self, prompts: Prompts, x: f32, mid: f32) {
        let (side, white) = (PROMPT, [255; 3]);
        self.rect((x, mid - side / 2.0, side, side), side / 2.0, white, 1.0);
        if prompts == Prompts::Xbox {
            return self.middle(x + side / 2.0, mid + side * 0.25, ty(Face::Large, side * 0.72, 600, 0.0, false), [0; 3], "X");
        }
        let (edge, line) = (side * 0.46, side * 0.09);
        for (inset, colour) in [(0.0, [0; 3]), (line, white)] {
            let w = edge - 2.0 * inset;
            self.rect((x + (side - w) / 2.0, mid - w / 2.0, w, w), 0.0, colour, 1.0);
        }
    }
}

/// How high keys and the pad's buttons are.
const PROMPT: f32 = 30.0;

/// The ground, over the player's picture where there is one.
fn ground(c: &mut Canvas) {
    let behind = background_for(c.w, c.h);
    let [r, g, b] = GROUND;
    match behind {
        None => c.px.chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[r, g, b, 255])),
        Some(bgr) => {
            let over = |ground: u8, under: u8| (f32::from(ground) * OVER_PICTURE + f32::from(under) * (1.0 - OVER_PICTURE)) as u8;
            c.px.chunks_exact_mut(4).zip(bgr.chunks_exact(3)).for_each(|(p, u)| p.copy_from_slice(&[over(r, u[2]), over(g, u[1]), over(b, u[0]), 255]));
        }
    }
}

/// The page for a picture of that size; none on one too small to read it.
pub(super) fn paint(v: &HubView, [w, h]: [u32; 2]) -> Option<super::Pane> {
    let f = Fit::new(w, h);
    if f.s < 0.3 {
        return None;
    }
    let mut p = Paint { c: Canvas::new(w, h), f, spots: Vec::new() };
    ground(&mut p.c);
    let icons = icons();
    let icons = icons.as_deref().map(Vec::as_slice);
    head(&mut p, v);
    list(&mut p, v, icons);
    if let Some(d) = &v.detail {
        card(&mut p, d, icons);
    }
    foot(&mut p, v);
    *SPOTS.lock().unwrap_or_else(|e| e.into_inner()) = Some(([w, h], std::mem::take(&mut p.spots)));
    Some(super::Pane { at: [0, 0], size: [w, h], texels: p.c.texels() })
}

/// The build, the title, all progress at the right, and the tabs.
fn head(p: &mut Paint, v: &HubView) {
    let (left, right) = (LIST.0, CARD.1);
    let name = p.write(left, 74.0, BRAND, ACCENT, Align::Left, "CLANCY");
    p.write(left + name + 8.0, 74.0, ty(Face::Ui, 16.0, 400, 0.0, false), QUIET, Align::Left, env!("CARGO_PKG_VERSION"));
    let title = p.fit(TITLE, &v.title, LIST.1 - LIST.0);
    p.write(left - 2.0, 126.0, TITLE, WHITE, Align::Left, &title);

    // All progress: its share, its bar, and the two sums under it.
    let from = CARD.0;
    p.write(from, 74.0, HEAD, LABEL, Align::Left, &v.progress_label.to_uppercase());
    p.write(right, 76.0, SCORE, WHITE, Align::Right, &format!("{:.0}%", v.progress * 100.0));
    p.rect((from, 90.0, right - from, 6.0), 3.0, LINE, 0.12);
    if v.progress > 0.0 {
        p.rect((from, 90.0, ((right - from) * v.progress).clamp(6.0, right - from), 6.0), 3.0, ACCENT, 1.0);
    }
    let sum = p.write(from, 126.0, FIGURE, WHITE, Align::Left, &v.earned);
    p.write(from + sum + 9.0, 126.0, SMALL, LABEL, Align::Left, &v.earned_label.to_lowercase());
    let label = p.write(right, 126.0, SMALL, LABEL, Align::Right, &v.score_label);
    p.write(right - label - 9.0, 126.0, FIGURE, WHITE, Align::Right, &v.score);

    let mut x = left;
    x += p.prompt(v.prompts, Button::Prev, x, 181.0) + 12.0;
    for (i, label) in v.tabs.iter().enumerate() {
        let (word, lit) = (label.to_uppercase(), i == v.tab);
        let wide = p.wide(TAB, &word) + 30.0;
        p.spots.push(((x, 164.0, wide, 34.0), Go::Tab(i)));
        p.rect((x, 164.0, wide, 34.0), 8.0, if lit { ACCENT } else { LINE }, if lit { 0.92 } else { 0.06 });
        p.write(x + 15.0, 187.5, TAB, if lit { WHITE } else { SOFT }, Align::Left, &word);
        x += wide + 8.0;
    }
    p.prompt(v.prompts, Button::Next, x + 4.0, 181.0);
}

fn list(p: &mut Paint, v: &HubView, icons: Option<&[Option<Vec<u8>>]>) {
    let (left, right) = LIST;
    p.write(left, 236.0, HEAD, LABEL, Align::Left, &v.count_left.to_uppercase());
    p.write(right, 236.0, HEAD, LABEL, Align::Right, &v.count_right.to_uppercase());
    p.hairline(left, right, TOP - 4.0);
    if let Some(empty) = &v.empty {
        p.write(left, TOP + 52.0, BODY, LABEL, Align::Left, empty);
    }
    for (slot, row) in v.rows.iter().enumerate() {
        let (y, picked) = (TOP + slot as f32 * ROW, slot == v.selected);
        let mid = y + ROW / 2.0;
        p.spots.push(((left - 14.0, y, right - left + 28.0, ROW), Go::Row(slot)));
        if picked {
            p.rect((left - 14.0, y + 3.0, right - left + 28.0, ROW - 6.0), 10.0, ACCENT, 0.20);
            p.rect((left - 14.0, y + 16.0, 4.0, ROW - 32.0), 2.0, ACCENT, 1.0);
        } else if slot > 0 && slot != v.selected + 1 {
            p.hairline(left, right, y);
        }
        p.tile(icons, row.index, row.points, row.unlocked, (left, mid - 30.0, 60.0));
        let mut end = right;
        p.state(row.unlocked, end - 24.0, mid - 12.0, 24.0);
        end -= 48.0;
        p.write(end, mid + 7.0, FIGURE, if row.rare { AMBER } else { LABEL }, Align::Right, &row.share);
        end -= 86.0;
        if row.pinned {
            p.line(&[(end - 14.0, mid + 10.0), (end - 14.0, mid - 11.0), (end, mid - 11.0), (end, mid + 10.0), (end - 7.0, mid + 3.0), (end - 14.0, mid + 10.0)], AMBER, 2.2);
        }
        end -= 30.0;
        let name = p.fit(NAME, &row.name, end - left - 82.0);
        p.write(left + 82.0, mid + 8.5, NAME, if row.unlocked || picked { WHITE } else { SOFT }, Align::Left, &name);
    }
    if v.pages > 1 {
        let (x, tall) = (right + 24.0, BOTTOM - TOP);
        p.rect((x, TOP, 4.0, tall), 2.0, LINE, 0.08);
        let thumb = (tall / v.pages as f32).max(36.0);
        let offset = (tall - thumb) * v.page as f32 / (v.pages - 1) as f32;
        p.rect((x, TOP + offset, 4.0, thumb), 2.0, LINE, 0.42);
    }
}

/// The chosen one.
fn card(p: &mut Paint, d: &HubDetail, icons: Option<&[Option<Vec<u8>>]>) {
    let (left, right) = CARD;
    let rect = (left, TOP, right - left, BOTTOM - TOP);
    p.rect(rect, 14.0, LINE, 0.04);
    p.ring(rect, 14.0, LINE, 0.10);
    let (from, room) = (left + 44.0, right - left - 88.0);
    p.tile(icons, d.index, d.points, d.unlocked, (from, TOP + 44.0, 200.0));

    // Beside the picture: whether the player has it, and since when or how far.
    let (x, side) = (from + 236.0, room - 236.0);
    p.state(d.unlocked, x, TOP + 76.0, 28.0);
    let status = p.fit(NAME, &d.status, side - 42.0);
    p.write(x + 42.0, TOP + 98.0, NAME, if d.unlocked { WHITE } else { SOFT }, Align::Left, &status);
    let note = p.fit(SMALL, &d.note, side);
    p.write(x, TOP + 132.0, SMALL, LABEL, Align::Left, &note);
    let points = p.write(x, TOP + 186.0, SCORE, WHITE, Align::Left, &d.points.to_string());
    p.write(x + points + 7.0, TOP + 186.0, HEAD, LABEL, Align::Left, "G");
    let share = p.fit(SMALL, &d.share, side);
    p.write(x, TOP + 220.0, SMALL, LABEL, Align::Left, &share);

    let mut y = TOP + 312.0;
    for line in p.wrap(BIG_NAME, &d.name, room, 2) {
        p.write(from, y, BIG_NAME, WHITE, Align::Left, &line);
        y += 44.0;
    }
    y += 6.0;
    p.hairline(from, from + room, y - 22.0);
    y += 14.0;
    for line in p.wrap(BODY, &d.description, room, 8) {
        p.write(from, y, BODY, SOFT, Align::Left, &line);
        y += 32.0;
    }
}

/// The place in the list, and what the buttons do.
fn foot(p: &mut Paint, v: &HubView) {
    let (left, mid) = (LIST.0, 1012.0);
    p.hairline(left, CARD.1, 976.0);
    let mut from = left;
    if !v.counter.is_empty() {
        from += p.write(from, mid + 7.0, FIGURE, LABEL, Align::Left, &v.counter) + 28.0;
    }
    if !v.note.is_empty() {
        p.write(from, mid + 6.0, SMALL, AMBER, Align::Left, &v.note);
    }
    let mut right = CARD.1;
    let all = [Some((&v.back, Button::Back)), v.primary.as_ref().map(|t| (t, Button::Select)), Some((&v.sort, Button::Sort))];
    for (caption, b) in all.into_iter().flatten() {
        let end = right;
        right -= p.write(right, mid + 7.0, KEY, SOFT, Align::Right, caption) + 10.0;
        right -= p.prompt_wide(v.prompts, b);
        p.prompt(v.prompts, b, right, mid);
        let go = [(Button::Back, Go::Back), (Button::Select, Go::Pin)].into_iter().find(|w| w.0 == b).map_or(Go::Order, |w| w.1);
        p.spots.push(((right, mid - PROMPT / 2.0, end - right, PROMPT), go));
        right -= 30.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is painted last is what the mouse finds.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    #[test]
    fn the_grid_fits_inside_any_output_and_is_centred() {
        let f = super::Fit::new(2560, 1440);
        assert!((f.s - 4.0 / 3.0).abs() < 1e-5 && f.x.abs() < 1e-3 && f.y.abs() < 1e-3);
        let wide = super::Fit::new(3440, 1440);
        assert!((wide.s - 4.0 / 3.0).abs() < 1e-5);
        assert!((wide.x - (3440.0 - 2560.0) / 2.0).abs() < 1e-3);
    }

    #[test]
    fn the_background_covers_the_output_and_keeps_its_middle() {
        // 4 x 2, left half black, right half white, onto 2 x 2: cut at the sides.
        let mut src = vec![0u8; 4 * 2 * 3];
        for y in 0..2 {
            for x in 2..4 {
                for c in 0..3 {
                    src[(y * 4 + x) * 3 + c] = 255;
                }
            }
        }
        let out = super::cover(&src, 4, 2, 2, 2);
        assert_eq!(out.len(), 2 * 2 * 3);
        assert!(out[0] < 128 && out[3] > 128, "{out:?}");
    }

    #[test]
    fn pad_prompts_have_pictures_and_keys_none() {
        use super::{Button, Prompts};
        for b in [Button::Prev, Button::Next, Button::Select, Button::Back] {
            assert!(Prompts::Xbox.glyph(b).is_some() && Prompts::PlayStation.glyph(b).is_some());
            assert!(Prompts::Keys.glyph(b).is_none());
        }
        assert!([Prompts::Keys, Prompts::Xbox, Prompts::PlayStation].iter().all(|p| p.glyph(Button::Sort).is_none()), "drawn, not another button's picture");
        assert_ne!(Prompts::Xbox.glyph(Button::Select), Prompts::PlayStation.glyph(Button::Select));
    }

    /// In every language the tabs stay on the page.
    #[test]
    fn the_tabs_fit_in_every_language() {
        let p = Paint { c: Canvas::new(8, 8), f: Fit::new(1920, 1080), spots: Vec::new() };
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../locales");
        let mut read = 0;
        for file in std::fs::read_dir(folder).unwrap().flatten() {
            let texts = std::fs::read_to_string(file.path()).unwrap();
            let word = |key: &str| {
                let from = texts.split_once(&format!("\"achievements.hub.{key}\": \""))?.1;
                Some(from.split('"').next()?.to_uppercase())
            };
            let Some(all) = ["all", "unlocked", "locked", "pinned", "rare"].into_iter().map(word).collect::<Option<Vec<_>>>() else { continue };
            let wide: f32 = all.iter().map(|w| p.wide(TAB, w) + 38.0).sum();
            assert!(LIST.0 + 2.0 * (PROMPT + 16.0) + wide < CARD.1, "{:?}: {wide}", file.file_name());
            read += 1;
        }
        assert!(read >= 12, "{read}");
    }

    #[test]
    fn the_page_covers_the_picture() {
        let view = super::HubView {
            title: "Achievements".into(),
            tabs: ["All", "Unlocked", "Locked", "Pinned"].map(String::from).to_vec(),
            tab: 1,
            count_left: "54".into(),
            count_right: "1".into(),
            rows: vec![super::HubRow { index: 0, name: "One".into(), points: 5, share: "0.6%".into(), rare: true, unlocked: true, pinned: true }],
            selected: 0,
            page: 0,
            pages: 2,
            counter: "1 / 54".into(),
            empty: None,
            detail: None,
            progress_label: "Progress".into(),
            progress: 0.5,
            score: "5 / 1000".into(),
            score_label: String::new(),
            earned: "1 / 54".into(),
            earned_label: String::new(),
            sort: "Sort".into(),
            primary: Some("Pin".into()),
            back: "Back".into(),
            prompts: super::Prompts::Xbox,
            note: String::new(),
        };
        let pane = super::paint(&view, [1280, 720]).expect("a page");
        assert_eq!((pane.at, pane.size, pane.texels.len()), ([0, 0], [1280, 720], 1280 * 720));
        assert!(pane.texels.iter().all(|t| t >> 24 == 0xFF), "nothing of the game shows through");
        // The chosen row has its red edge, and the mouse finds it, also in a window of another size.
        let [x, y] = [84.0, 252.0 + 44.0].map(|v| (v * 1280.0 / 1920.0) as usize);
        let [_, r, g, b] = pane.texels[y * 1280 + x].to_be_bytes();
        assert!(r > 200 && g < 80 && b < 80, "{r} {g} {b}");
        let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        super::paint(&view, [1280, 720]);
        assert_eq!([(300, 296), (1800, 1012), (160, 181), (1400, 600)].map(|at| hit(at, (1920, 1080))), [Some(Go::Row(0)), Some(Go::Back), Some(Go::Tab(0)), None]);
        assert_eq!(hit((150, 148), (960, 540)), Some(Go::Row(0)));
        assert!(super::paint(&view, [320, 200]).is_none());
    }

    fn example(prompts: Prompts, empty: bool) -> HubView {
        let row = |index: usize, name: &str| HubRow { index, name: name.into(), points: 15 + 5 * index as u32, share: format!("{}.4%", 61 - 8 * index), rare: index > 5, unlocked: index % 3 == 0, pinned: index == 2 };
        let names = ["No para\u{ed}so", "Para\u{ed}so perdido", "Sexo, festas e dinheiro sujo", "Vice City, meu bem!", "No topo do mundo, m\u{e3}e!", "Saiba a hora de parar", "Um nome muito comprido que n\u{e3}o cabe na linha da lista de conquistas do jogo", "Fim"];
        HubView {
            title: "Conquistas".into(),
            tabs: ["Todas", "Desbloqueadas", "Bloqueadas", "Fixadas", "Raras"].map(String::from).into(),
            tab: 0,
            count_left: "54 conquistas".into(),
            count_right: "12 desbloqueadas".into(),
            rows: if empty { Vec::new() } else { names.iter().enumerate().map(|(i, n)| row(i, n)).collect() },
            selected: 3,
            page: 1,
            pages: 7,
            counter: "4 / 54".into(),
            empty: empty.then(|| "Nenhum resultado".into()),
            detail: (!empty).then(|| HubDetail { index: 3, name: names[3].into(), description: "Termine o cap\u{ed}tulo 3.".into(), status: "Desbloqueada".into(), unlocked: true, points: 30, share: "37.4% dos jogadores".into(), note: "Desbloqueada em 2026-12-16".into() }),
            progress_label: "Progresso geral".into(),
            progress: 0.22,
            score: "285 / 1000".into(),
            score_label: "Gamerscore".into(),
            earned: "12 / 54".into(),
            earned_label: "Desbloqueadas".into(),
            sort: "Ordenar".into(),
            primary: (!empty).then(|| "Fixar".into()),
            back: "Voltar".into(),
            prompts,
            note: String::new(),
        }
    }

    /// Whatever the picture's shape, the page covers it and nothing of the game shows through; `CLANCY_NATIVE_TEST_PICTURE` (a folder) keeps them.
    #[test]
    fn the_page_covers_pictures_of_every_shape() {
        for (name, size, prompts, empty) in [("teclas", [1920, 1080], Prompts::Keys, false), ("xbox", [1280, 800], Prompts::Xbox, false), ("larga", [3440, 1440], Prompts::PlayStation, false), ("vazia", [1280, 720], Prompts::Keys, true)] {
            let pane = {
                let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
                paint(&example(prompts, empty), size).expect("large enough")
            };
            assert_eq!((pane.at, pane.size, pane.texels.len()), ([0, 0], size, (size[0] * size[1]) as usize));
            assert!(pane.texels.iter().all(|t| t >> 24 >= 254), "{name}");
            if let Ok(folder) = std::env::var("CLANCY_NATIVE_TEST_PICTURE") {
                let head = format!("P6 {} {} 255\n", size[0], size[1]).into_bytes();
                let bytes = head.into_iter().chain(pane.texels.iter().flat_map(|t| [(t >> 16) as u8, (t >> 8) as u8, *t as u8])).collect::<Vec<_>>();
                std::fs::write(std::path::Path::new(&folder).join(format!("{name}.ppm")), bytes).unwrap();
            }
        }
        assert!(paint(&example(Prompts::Keys, false), [320, 200]).is_none());
    }

    #[test]
    fn long_texts_are_cut_and_wrapped_to_their_room() {
        let p = Paint { c: Canvas::new(8, 8), f: Fit::new(1920, 1080), spots: Vec::new() };
        let text = "a word and another word and one more, over and over again";
        let lines = p.wrap(BODY, text, 200.0, 2);
        assert!(lines.len() == 2 && lines.iter().all(|l| p.wide(BODY, l.trim_end()) <= 200.0) && lines[1].ends_with('\u{2026}'), "{lines:?}");
        assert!(p.wide(BODY, &p.fit(BODY, text, 90.0)) <= 90.0);
        assert_eq!(p.wrap(BODY, "short", 200.0, 2), ["short"]);
        assert!(p.wrap(BODY, &"\u{5b57}".repeat(40), 200.0, 9).len() > 2, "without spaces too");
    }
}
