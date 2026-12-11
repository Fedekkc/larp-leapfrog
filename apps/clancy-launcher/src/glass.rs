//! [larp-leapfrog] The "liquid glass" look in egui: translucent panels over Windows 11's
//! backdrop (or the window's own gradient where there is none), a thin rim brighter at the top
//! (the specular edge), soft shadows, large radii, pills, the gauges' rings, and the launcher's
//! own mark: a geometric frog in mid-leap, drawn from a handful of shapes (no font, no image).
//! Gradients are egui's own anti-aliased shapes with their vertices coloured by position.

use eframe::egui::epaint::tessellator::{Tessellator, path};
use eframe::egui::epaint::{PathShape, RoundedRect, TessellationOptions};
use eframe::egui::{Color32, CornerRadius, Mesh, Painter, Pos2, Rect, Shadow, Shape, Stroke, Vec2, pos2, vec2};

/// Shapes being made for one painter (its scale and clip), added at once: to the painter
/// ([`Canvas::paint`]) or into a place kept for them under what came after ([`Canvas::set`]).
pub struct Canvas {
    ppp: f32,
    clip: Rect,
    shapes: Vec<Shape>,
}

impl Canvas {
    pub fn new(painter: &Painter) -> Canvas {
        Canvas { ppp: painter.pixels_per_point(), clip: painter.clip_rect(), shapes: Vec::new() }
    }

    pub fn add(&mut self, shape: impl Into<Shape>) {
        self.shapes.push(shape.into());
    }

    pub fn paint(self, painter: &Painter) {
        painter.add(Shape::Vec(self.shapes));
    }

    /// Into the place `at` kept on `painter` (so that it lies under what was painted since).
    pub fn set(self, painter: &Painter, at: eframe::egui::layers::ShapeIdx) {
        painter.set(at, Shape::Vec(self.shapes));
    }
}

/// `draw` on a canvas of `painter`, painted at once.
pub fn on(painter: &Painter, draw: impl FnOnce(&mut Canvas)) {
    let mut c = Canvas::new(painter);
    draw(&mut c);
    c.paint(painter);
}

/// The palette: pond water and a leaping frog. Lime (the frog) and aqua (the water) as the
/// accent's two ends over deep teal ink; amber and coral for warnings; text in a cool white.
pub mod pal {
    use eframe::egui::Color32;
    /// The accent's two ends: frog lime and pond aqua.
    pub const ACCENT_A: Color32 = Color32::from_rgb(0xA8, 0xE6, 0x3C);
    pub const ACCENT_B: Color32 = Color32::from_rgb(0x22, 0xD3, 0xC5);
    /// Single-colour marks: lime (selection, the frog), aqua (information, focus).
    pub const LIME: Color32 = ACCENT_A;
    pub const AQUA: Color32 = ACCENT_B;
    /// Text on the accent.
    pub const ON_ACCENT: Color32 = Color32::from_rgb(8, 30, 24);
    pub const TEXT: Color32 = Color32::from_rgb(236, 243, 240);
    pub const SUB: Color32 = Color32::from_rgb(162, 182, 176);
    pub const DIM: Color32 = Color32::from_rgb(110, 128, 123);
    pub const GOOD: Color32 = ACCENT_A;
    pub const WARN: Color32 = Color32::from_rgb(255, 181, 71);
    pub const BAD: Color32 = Color32::from_rgb(255, 94, 108);
    /// The window's own background where there is no backdrop: top and bottom.
    pub const SOLID_TOP: Color32 = Color32::from_rgb(13, 27, 30);
    pub const SOLID_BOTTOM: Color32 = Color32::from_rgb(5, 12, 14);
    /// Dialogs and the panels over the cockpit (no blur behind them: nearly opaque ink).
    pub const POPUP: Color32 = Color32::from_rgba_premultiplied(14, 25, 27, 246);
    pub const SHEET: Color32 = Color32::from_rgba_premultiplied(10, 21, 23, 251);
    pub const CLOSE_HOVER: Color32 = Color32::from_rgb(232, 17, 35);
}

/// White at `a` (0-1) opacity, premultiplied.
pub fn white(a: f32) -> Color32 {
    Color32::from_white_alpha((a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// Black at `a` (0-1) opacity.
pub fn black(a: f32) -> Color32 {
    Color32::from_black_alpha((a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// Between two (premultiplied) colours, channel by channel.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let (a, b) = (a.to_array(), b.to_array());
    let m = |i: usize| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t).round() as u8;
    Color32::from_rgba_premultiplied(m(0), m(1), m(2), m(3))
}

/// Which way a gradient runs.
#[derive(Clone, Copy)]
pub enum Dir {
    /// Top to bottom.
    Down,
    /// Left to right.
    Right,
    /// Top left to bottom right.
    Diagonal,
}

fn along(rect: Rect, p: Pos2, dir: Dir) -> f32 {
    let w = rect.width().max(1.0);
    let h = rect.height().max(1.0);
    match dir {
        Dir::Down => (p.y - rect.top()) / h,
        Dir::Right => (p.x - rect.left()) / w,
        Dir::Diagonal => ((p.x - rect.left()) / w + (p.y - rect.top()) / h) / 2.0,
    }
}

fn outline(rect: Rect, radius: f32) -> Vec<Pos2> {
    let mut pts = Vec::new();
    // A hair under half the side: at exactly half the path repeats a point (a spike once
    // feathered).
    let r = radius.min(rect.height() / 2.0 - 0.3).min(rect.width() / 2.0 - 0.3).max(0.0);
    path::rounded_rectangle(&mut pts, RoundedRect::new(rect, r));
    pts
}

/// `shape` tessellated in white (its anti-aliasing in the alpha), then coloured by `color_at`.
fn painted(cv: &mut Canvas, shape: &PathShape, color_at: impl Fn(Pos2) -> Color32) {
    let options = TessellationOptions { feathering: true, ..Default::default() };
    let mut t = Tessellator::new(cv.ppp, options, [1, 1], Vec::new());
    t.set_clip_rect(cv.clip);
    let mut mesh = Mesh::default();
    t.tessellate_path(shape, &mut mesh);
    for v in &mut mesh.vertices {
        let coverage = f32::from(v.color.a()) / 255.0;
        v.color = color_at(v.pos).gamma_multiply(coverage);
    }
    cv.add(Shape::mesh(mesh));
}

/// A rounded rectangle filled with a gradient from `a` to `b`.
pub fn gradient(cv: &mut Canvas, rect: Rect, radius: f32, a: Color32, b: Color32, dir: Dir) {
    let shape = PathShape::convex_polygon(outline(rect, radius), Color32::WHITE, Stroke::NONE);
    painted(cv, &shape, |p| mix(a, b, along(rect, p, dir)));
}

/// The rim of a rounded rectangle, `top` at its top fading to `bottom` (the specular edge).
pub fn rim(cv: &mut Canvas, rect: Rect, radius: f32, width: f32, top: Color32, bottom: Color32) {
    let r = rect.shrink(width / 2.0);
    let shape = PathShape::closed_line(outline(r, (radius - width / 2.0).max(0.0)), Stroke::new(width, Color32::WHITE));
    // Bright along the top edge only: the gradient is spent in the first third.
    painted(cv, &shape, |p| mix(top, bottom, (along(r, p, Dir::Down) * 2.6).min(1.0)));
}

/// A soft drop shadow under a rounded rectangle.
pub fn shadow(cv: &mut Canvas, rect: Rect, radius: f32, lift: f32) {
    let s = Shadow { offset: [0, (lift * 0.5).round() as i8], blur: (lift * 2.0).round().min(255.0) as u8, spread: 0, color: black(0.30) };
    cv.add(s.as_shape(rect, CornerRadius::same(radius.round().min(255.0) as u8)));
}

/// A glass panel: shadow, a faint white fill (`fill`: its opacity), and the rim.
pub fn panel(cv: &mut Canvas, rect: Rect, radius: f32, fill: f32, lift: f32) {
    if lift > 0.0 {
        shadow(cv, rect, radius, lift);
    }
    // A touch more light at the top than at the bottom, as glass lit from above.
    gradient(cv, rect, radius, white(fill * 1.35), white(fill * 0.7), Dir::Down);
    rim(cv, rect, radius, 1.0, white(0.30), white(0.06));
}

/// A soft round glow (`color` at the centre, nothing at `radius`): the colour under the glass.
pub fn glow(cv: &mut Canvas, center: Pos2, radius: f32, color: Color32) {
    let n = 64;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, color);
    // Two rings: the colour falls off smoothly rather than as a cone.
    let mid = color.gamma_multiply(0.45);
    for i in 0..n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        let d = vec2(a.cos(), a.sin());
        mesh.colored_vertex(center + d * radius * 0.5, mid);
        mesh.colored_vertex(center + d * radius, Color32::TRANSPARENT);
    }
    for i in 0..n {
        let j = (i + 1) % n;
        let (m0, o0, m1, o1) = (1 + 2 * i, 2 + 2 * i, 1 + 2 * j, 2 + 2 * j);
        mesh.add_triangle(0, m0 as u32, m1 as u32);
        mesh.add_triangle(m0 as u32, o0 as u32, m1 as u32);
        mesh.add_triangle(m1 as u32, o0 as u32, o1 as u32);
    }
    cv.add(Shape::mesh(mesh));
}

/// The window's background: over the backdrop (`glass`) a dark teal veil that keeps text
/// readable even where the backdrop is bright; otherwise an opaque gradient. Then the pond's
/// light: aqua behind the gauges, a little lime where the frog sits.
pub fn background(cv: &mut Canvas, rect: Rect, glass: bool) {
    if glass {
        gradient(cv, rect, 0.0, Color32::from_rgba_premultiplied(3, 12, 13, 125), Color32::from_rgba_premultiplied(2, 8, 9, 175), Dir::Down);
    } else {
        gradient(cv, rect, 0.0, pal::SOLID_TOP, pal::SOLID_BOTTOM, Dir::Down);
    }
    let k = if glass { 0.13 } else { 0.18 };
    let big = rect.width().max(rect.height());
    glow(cv, pos2(rect.center().x, rect.top() + rect.height() * 0.36), big * 0.55, pal::ACCENT_B.gamma_multiply(k));
    glow(cv, pos2(rect.left() + rect.width() * 0.06, rect.top()), big * 0.30, pal::ACCENT_A.gamma_multiply(k * 0.8));
}

/// A pill (or rounded) button's face: the accent's gradient (`primary`) or glass; hover and
/// press as brightness; a sheen over the top half.
pub fn button_face(cv: &mut Canvas, rect: Rect, radius: f32, primary: bool, enabled: bool, hover: f32, down: bool) {
    if primary && enabled {
        // The shadow under the pill (narrower and lower: none spills above it).
        let lift = 10.0 + 6.0 * hover;
        let under = Rect::from_min_max(pos2(rect.left() + radius * 0.6, rect.center().y), pos2(rect.right() - radius * 0.6, rect.bottom()));
        shadow(cv, under.translate(vec2(0.0, lift * 0.4)), radius * 0.5, lift);
        let lift = if down { -0.10 } else { 0.10 * hover };
        let (a, b) = (lighten(pal::ACCENT_A, lift), lighten(pal::ACCENT_B, lift));
        gradient(cv, rect, radius, a, b, Dir::Right);
        // The sheen: white fading out by the middle.
        let top = Rect::from_min_max(rect.min, pos2(rect.right(), rect.center().y + 2.0));
        // Inset by half the radius, so that its corners stay inside the pill's curve.
        let sheen = Rect::from_min_max(pos2(top.left() + radius * 0.5, top.top() + 1.5), pos2(top.right() - radius * 0.5, top.bottom()));
        gradient(cv, sheen, (radius - 1.0).min(sheen.height() / 2.0).max(0.0), white(0.30), white(0.0), Dir::Down);
        rim(cv, rect, radius, 1.0, white(0.55), white(0.10));
    } else {
        let fill = if !enabled {
            0.03
        } else if down {
            0.06
        } else {
            0.08 + 0.06 * hover
        };
        gradient(cv, rect, radius, white(fill * 1.3), white(fill * 0.8), Dir::Down);
        rim(cv, rect, radius, 1.0, white(if enabled { 0.28 } else { 0.10 }), white(0.05));
    }
}

/// A colour made lighter (`by` > 0) or darker (`by` < 0), alpha kept.
pub fn lighten(c: Color32, by: f32) -> Color32 {
    if by >= 0.0 {
        let a = c.a();
        mix(c, Color32::from_rgba_premultiplied(a, a, a, a), by)
    } else {
        let [r, g, b, a] = c.to_array();
        let k = 1.0 + by;
        Color32::from_rgba_premultiplied((f32::from(r) * k) as u8, (f32::from(g) * k) as u8, (f32::from(b) * k) as u8, a)
    }
}

/// An arc of a ring around `center` (radius `r` to its middle, `width` across) from angle `a0`
/// to `a1` (radians, clockwise on screen from the right), coloured along by `color_at` (0 at
/// `a0`, 1 at `a1`), its edges anti-aliased; with `caps`, round ends.
#[allow(clippy::too_many_arguments)]
pub fn arc(cv: &mut Canvas, center: Pos2, r: f32, width: f32, a0: f32, a1: f32, caps: bool, color_at: impl Fn(f32) -> Color32) {
    if a1 <= a0 || width <= 0.0 {
        return;
    }
    let aa = 1.0 / cv.ppp;
    let n = (((a1 - a0) * r / 3.0).ceil() as usize).clamp(8, 512);
    let (ro, ri) = (r + width / 2.0, (r - width / 2.0).max(0.0));
    let mut mesh = Mesh::default();
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let a = a0 + (a1 - a0) * t;
        let d = vec2(a.cos(), a.sin());
        let c = color_at(t);
        mesh.colored_vertex(center + d * (ro + aa), Color32::TRANSPARENT);
        mesh.colored_vertex(center + d * ro, c);
        mesh.colored_vertex(center + d * ri, c);
        mesh.colored_vertex(center + d * (ri - aa).max(0.0), Color32::TRANSPARENT);
    }
    for i in 0..n as u32 {
        let (k, j) = (i * 4, (i + 1) * 4);
        for b in 0..3 {
            mesh.add_triangle(k + b, k + b + 1, j + b);
            mesh.add_triangle(k + b + 1, j + b + 1, j + b);
        }
    }
    cv.add(Shape::mesh(mesh));
    if caps {
        for (a, t) in [(a0, 0.0), (a1, 1.0)] {
            cv.add(Shape::circle_filled(center + vec2(a.cos(), a.sin()) * r, width / 2.0, color_at(t)));
        }
    }
}

/// Where a gauge's sweep starts (lower left) and how far it goes: 270 degrees, open below.
pub const SWEEP_FROM: f32 = std::f32::consts::PI * 0.75;
pub const SWEEP: f32 = std::f32::consts::PI * 1.5;

/// The angle of a gauge's fraction `t` (0-1) along its sweep.
pub fn sweep_angle(t: f32) -> f32 {
    SWEEP_FROM + SWEEP * t.clamp(0.0, 1.0)
}

/// What a part of the frog is painted with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// The accent's gradient (lime to aqua across the frog).
    Skin,
    /// The eye's white and its pupil.
    Eye,
    Pupil,
    /// Light on the back (the glass's sheen).
    Shine,
    /// The belly, a lighter green.
    Belly,
}

/// A shape of the frog, in a unit square (y down).
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Disc(Pos2, f32, Tone),
    /// A stroke with round ends: from, to, half its width.
    Capsule(Pos2, Pos2, f32, Tone),
    /// An ellipse: centre, radii, turned by an angle (radians).
    Oval(Pos2, Vec2, f32, Tone),
}

/// `v` turned by `a` (radians, clockwise on screen).
fn turned(v: Vec2, a: f32) -> Vec2 {
    let (s, c) = a.sin_cos();
    vec2(v.x * c - v.y * s, v.x * s + v.y * c)
}

fn lerp2(a: Pos2, b: Pos2, t: f32) -> Pos2 {
    a + (b - a) * t
}

/// The frog's joints and shapes in one pose (unit square, y down, facing right).
#[derive(Clone, Copy)]
struct Pose {
    body: Pos2,
    body_turn: f32,
    head: Pos2,
    brow: Pos2,
    shoulder: Pos2,
    elbow: Pos2,
    hand: Pos2,
    hip: Pos2,
    knee: Pos2,
    ankle: Pos2,
    toe: Pos2,
}

/// In the air: the body stretched up and to the right, the back leg straight out behind, the
/// front one reaching for the landing. The mark's own pose.
const LEAP: Pose = Pose {
    body: pos2(0.53, 0.47),
    body_turn: -0.58,
    head: pos2(0.72, 0.31),
    brow: pos2(0.69, 0.21),
    shoulder: pos2(0.66, 0.47),
    elbow: pos2(0.78, 0.56),
    hand: pos2(0.91, 0.57),
    hip: pos2(0.37, 0.57),
    knee: pos2(0.21, 0.62),
    ankle: pos2(0.15, 0.80),
    toe: pos2(0.02, 0.90),
};

/// Landed, gathered for the next leap: the back leg folded under the body.
const CROUCH: Pose = Pose {
    body: pos2(0.49, 0.60),
    body_turn: -0.30,
    head: pos2(0.69, 0.49),
    brow: pos2(0.67, 0.39),
    shoulder: pos2(0.64, 0.64),
    elbow: pos2(0.69, 0.76),
    hand: pos2(0.79, 0.82),
    hip: pos2(0.35, 0.65),
    knee: pos2(0.58, 0.73),
    ankle: pos2(0.37, 0.81),
    toe: pos2(0.20, 0.83),
};

/// The frog in a unit square at the phase `hop` of a leap (0 and 1: in the air, the mark's
/// pose; 0.5: landed and gathered), as the parts to paint, back to front.
pub fn frog_parts(hop: f32) -> Vec<Part> {
    let m = (std::f32::consts::PI * hop.clamp(0.0, 1.0)).sin();
    let mix = |a: Pos2, b: Pos2| lerp2(a, b, m);
    let (l, c) = (LEAP, CROUCH);
    let p = Pose {
        body: mix(l.body, c.body),
        body_turn: l.body_turn + (c.body_turn - l.body_turn) * m,
        head: mix(l.head, c.head),
        brow: mix(l.brow, c.brow),
        shoulder: mix(l.shoulder, c.shoulder),
        elbow: mix(l.elbow, c.elbow),
        hand: mix(l.hand, c.hand),
        hip: mix(l.hip, c.hip),
        knee: mix(l.knee, c.knee),
        ankle: mix(l.ankle, c.ankle),
        toe: mix(l.toe, c.toe),
    };
    let eye = p.brow + vec2(0.012, -0.004);
    vec![
        // The back leg behind the body: thigh, shin, the long foot.
        Part::Capsule(p.hip, p.knee, 0.07, Tone::Skin),
        Part::Capsule(p.knee, p.ankle, 0.048, Tone::Skin),
        Part::Capsule(p.ankle, p.toe, 0.032, Tone::Skin),
        // Body, head and the brow the eye sits on.
        Part::Oval(p.body, vec2(0.25, 0.14), p.body_turn, Tone::Skin),
        Part::Disc(p.head, 0.12, Tone::Skin),
        Part::Disc(p.brow, 0.072, Tone::Skin),
        // The belly, lighter; the sheen along the back.
        Part::Oval(p.body + turned(vec2(0.03, 0.06), p.body_turn), vec2(0.16, 0.055), p.body_turn, Tone::Belly),
        Part::Oval(p.body + turned(vec2(-0.02, -0.07), p.body_turn), vec2(0.14, 0.032), p.body_turn, Tone::Shine),
        // The front leg.
        Part::Capsule(p.shoulder, p.elbow, 0.038, Tone::Skin),
        Part::Capsule(p.elbow, p.hand, 0.03, Tone::Skin),
        // The eye.
        Part::Disc(eye, 0.044, Tone::Eye),
        Part::Disc(eye + vec2(0.012, -0.002), 0.022, Tone::Pupil),
    ]
}

/// A part's outline as a convex polygon (unit square).
fn part_outline(part: &Part) -> Vec<Pos2> {
    let n = 40;
    match part {
        Part::Disc(c, r, _) => (0..n).map(|i| *c + Vec2::angled(i as f32 / n as f32 * std::f32::consts::TAU) * *r).collect(),
        Part::Oval(c, rad, turn, _) => {
            let (s, co) = turn.sin_cos();
            (0..n)
                .map(|i| {
                    let a = i as f32 / n as f32 * std::f32::consts::TAU;
                    let (x, y) = (a.cos() * rad.x, a.sin() * rad.y);
                    *c + vec2(x * co - y * s, x * s + y * co)
                })
                .collect()
        }
        Part::Capsule(a, b, r, _) => {
            let d = *b - *a;
            let base = d.y.atan2(d.x);
            let half = n / 2;
            let mut pts: Vec<Pos2> = (0..=half).map(|i| *b + Vec2::angled(base - std::f32::consts::FRAC_PI_2 + i as f32 / half as f32 * std::f32::consts::PI) * *r).collect();
            pts.extend((0..=half).map(|i| *a + Vec2::angled(base + std::f32::consts::FRAC_PI_2 + i as f32 / half as f32 * std::f32::consts::PI) * *r));
            pts
        }
    }
}

fn tone_of(part: &Part) -> Tone {
    match part {
        Part::Disc(_, _, t) | Part::Capsule(_, _, _, t) | Part::Oval(_, _, _, t) => *t,
    }
}

/// The frog drawn in `rect` (a square) at the phase `hop` of its leap.
pub fn frog(cv: &mut Canvas, rect: Rect, hop: f32) {
    let s = rect.width().min(rect.height());
    let o = rect.center() - vec2(s, s) / 2.0;
    let at = |p: Pos2| o + p.to_vec2() * s;
    let skin_box = Rect::from_min_size(o, vec2(s, s));
    for part in frog_parts(hop) {
        let pts: Vec<Pos2> = part_outline(&part).into_iter().map(at).collect();
        let shape = PathShape::convex_polygon(pts, Color32::WHITE, Stroke::NONE);
        match tone_of(&part) {
            Tone::Skin => painted(cv, &shape, |p| mix(pal::ACCENT_A, pal::ACCENT_B, along(skin_box, p, Dir::Diagonal) * 1.3 - 0.15)),
            Tone::Shine => painted(cv, &shape, |_| white(0.28)),
            Tone::Belly => painted(cv, &shape, |p| lighten(mix(pal::ACCENT_A, pal::ACCENT_B, along(skin_box, p, Dir::Diagonal) * 1.3 - 0.15), 0.35)),
            Tone::Eye => painted(cv, &shape, |_| pal::TEXT),
            Tone::Pupil => painted(cv, &shape, |_| pal::ON_ACCENT),
        }
    }
}

/// Whether a point of the unit square is inside `part` (for the window's icon).
pub fn part_contains(part: &Part, p: Pos2) -> bool {
    match part {
        Part::Disc(c, r, _) => (p - *c).length() <= *r,
        Part::Oval(c, rad, turn, _) => {
            let d = p - *c;
            let (s, co) = (-turn).sin_cos();
            let (x, y) = (d.x * co - d.y * s, d.x * s + d.y * co);
            (x / rad.x).powi(2) + (y / rad.y).powi(2) <= 1.0
        }
        Part::Capsule(a, b, r, _) => {
            let ab = *b - *a;
            let t = ((p - *a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
            (p - (*a + ab * t)).length() <= *r
        }
    }
}

/// The frog's colour at a point of the unit square (the last part that holds it), or `None`.
pub fn frog_color_at(parts: &[Part], p: Pos2) -> Option<Color32> {
    parts.iter().rev().find(|part| part_contains(part, p)).map(|part| match tone_of(part) {
        Tone::Skin => mix(pal::ACCENT_A, pal::ACCENT_B, (p.x + p.y) / 2.0 * 1.3 - 0.15),
        // The sheen over the skin beneath it.
        Tone::Shine => lighten(mix(pal::ACCENT_A, pal::ACCENT_B, (p.x + p.y) / 2.0 * 1.3 - 0.15), 0.28),
        Tone::Belly => lighten(mix(pal::ACCENT_A, pal::ACCENT_B, (p.x + p.y) / 2.0 * 1.3 - 0.15), 0.35),
        Tone::Eye => pal::TEXT,
        Tone::Pupil => pal::ON_ACCENT,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixing_and_lightening() {
        assert_eq!(mix(Color32::BLACK, Color32::WHITE, 0.5), Color32::from_rgb(128, 128, 128));
        assert_eq!(mix(pal::ACCENT_A, pal::ACCENT_B, 0.0), pal::ACCENT_A);
        assert_eq!(lighten(Color32::from_rgb(100, 100, 100), -0.5), Color32::from_rgb(50, 50, 50));
        assert_eq!(white(1.0), Color32::WHITE);
    }

    #[test]
    fn the_frog_sits_inside_its_square_and_leaps() {
        let sitting = frog_parts(0.5);
        let air = frog_parts(0.0);
        let eye = |parts: &[Part]| parts.iter().find_map(|p| if let Part::Disc(c, _, Tone::Eye) = p { Some(*c) } else { None }).unwrap();
        // Higher in the air than sitting.
        assert!(eye(&air).y < eye(&sitting).y);
        // Its eye is the eye's colour, the middle of its body the accent's.
        assert_eq!(frog_color_at(&sitting, eye(&sitting) + vec2(-0.03, 0.0)), Some(pal::TEXT));
        assert!(frog_color_at(&sitting, pos2(0.47, 0.6)).is_some());
        assert_eq!(frog_color_at(&sitting, pos2(0.02, 0.02)), None);
        assert!((sweep_angle(1.0) - sweep_angle(0.0) - SWEEP).abs() < 1e-6);
    }
}
