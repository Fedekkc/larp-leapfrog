//! The launcher's type, colours and small widgets: groups of rows on glass (a hairline between
//! rows, not a card each), pill switches without words, segmented choices, pill buttons, notes.
//! Everything is drawn with `glass.rs`; no font icons (the marks are drawn too).

use eframe::egui::{self, Align2, Color32, CornerRadius, FontFamily, FontId, Rect, RichText, Sense, Stroke, StrokeKind, pos2, vec2};

use super::App;
use crate::fork;
use crate::glass::{self, pal};

/// The title bar's height.
pub const TITLE_H: f32 = 46.0;

/// See-through whites for fields and lines (premultiplied: `w(n)` is white at n/255).
pub mod c {
    use eframe::egui::Color32;
    const fn w(n: u8) -> Color32 {
        Color32::from_rgba_premultiplied(n, n, n, n)
    }
    pub const FIELD: Color32 = w(18);
    pub const FIELD_HOVER: Color32 = w(30);
    pub const FIELD_DOWN: Color32 = w(12);
    pub const FIELD_LINE: Color32 = w(40);
    pub const FIELD_OFF: Color32 = w(8);
    pub const HAIRLINE: Color32 = w(20);
}

pub fn body() -> FontId {
    FontId::new(13.5, FontFamily::Proportional)
}
pub fn note_font() -> FontId {
    FontId::new(12.0, FontFamily::Proportional)
}
pub fn small() -> FontId {
    FontId::new(11.0, FontFamily::Proportional)
}
pub fn semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}
pub fn light(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("light".into()))
}
pub fn black_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("black".into()))
}

/// Text at a point.
pub fn text_at(ui: &egui::Ui, pos: egui::Pos2, anchor: Align2, s: &str, font: FontId, color: Color32) -> Rect {
    ui.painter().text(pos, anchor, s, font, color)
}

/// A spaced capital line (the overline of a group or a gauge), its width.
pub fn caps_galley(ui: &egui::Ui, s: &str, size: f32, color: Color32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.append(&s.to_uppercase(), 0.0, egui::TextFormat { font_id: semi(size), color, extra_letter_spacing: size * 0.12, ..Default::default() });
    ui.painter().layout_job(job)
}

/// A spaced capital line at a point.
pub fn caps_at(ui: &egui::Ui, pos: egui::Pos2, anchor: Align2, s: &str, size: f32, color: Color32) -> Rect {
    let g = caps_galley(ui, s, size, color);
    let rect = anchor.anchor_size(pos, g.size());
    ui.painter().galley(rect.min, g, color);
    rect
}

/// A group of rows: its spaced title with a mark of `tone`, then the rows on one glass block.
pub fn group<R>(ui: &mut egui::Ui, title: &str, tone: Color32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.add_space(14.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    let dot = Rect::from_center_size(pos2(r.left() + 5.0, r.center().y), vec2(7.0, 7.0));
    ui.painter().rect_filled(dot, CornerRadius::same(2), tone);
    caps_at(ui, pos2(r.left() + 16.0, r.center().y), Align2::LEFT_CENTER, title, 10.5, pal::SUB);
    ui.add_space(6.0);
    let at = ui.painter().add(egui::Shape::Noop);
    let inner = egui::Frame::new().inner_margin(egui::Margin { left: 16, right: 14, top: 2, bottom: 2 }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui)
    });
    let mut cv = glass::Canvas::new(ui.painter());
    glass::panel(&mut cv, inner.response.rect, 16.0, 0.045, 0.0);
    cv.set(ui.painter(), at);
    inner.inner
}

/// A row of a group: its title and note on the left, the control on the right; a hairline
/// above it but for the first.
pub fn row(ui: &mut egui::Ui, title: &str, note: &str, enabled: bool, control: impl FnOnce(&mut egui::Ui)) {
    if ui.cursor().top() > ui.max_rect().top() + 1.0 {
        let y = ui.cursor().top();
        ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0, c::HAIRLINE));
    }
    ui.add_space(9.0);
    egui::Sides::new().shrink_left().spacing(20.0).show(
        ui,
        |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(RichText::new(title).font(semi(13.5)).color(if enabled { pal::TEXT } else { pal::DIM }));
                if !note.is_empty() {
                    ui.add(egui::Label::new(RichText::new(note).font(note_font()).color(if enabled { pal::SUB } else { pal::DIM })).wrap());
                }
            });
        },
        |ui| {
            ui.add_enabled_ui(enabled, control);
        },
    );
    ui.add_space(9.0);
}

/// A row whose control goes under its title and note (a wide one: segmented choices).
pub fn row_under(ui: &mut egui::Ui, title: &str, note: &str, enabled: bool, control: impl FnOnce(&mut egui::Ui)) {
    if ui.cursor().top() > ui.max_rect().top() + 1.0 {
        let y = ui.cursor().top();
        ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0, c::HAIRLINE));
    }
    ui.add_space(9.0);
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.label(RichText::new(title).font(semi(13.5)).color(if enabled { pal::TEXT } else { pal::DIM }));
    if !note.is_empty() {
        ui.add(egui::Label::new(RichText::new(note).font(note_font()).color(if enabled { pal::SUB } else { pal::DIM })).wrap());
    }
    ui.spacing_mut().item_spacing.y = 6.0;
    ui.add_space(6.0);
    ui.add_enabled_ui(enabled, control);
    ui.add_space(9.0);
}

/// The width segmented choices of these labels take.
pub fn segmented_width(ui: &egui::Ui, labels: &[String]) -> f32 {
    labels.iter().map(|l| ui.painter().layout_no_wrap(l.clone(), semi(12.5), pal::TEXT).size().x + 26.0).sum::<f32>() + 6.0
}

/// A row that is only text (a fact, or a note across the group).
pub fn text_row(ui: &mut egui::Ui, s: &str, color: Color32) {
    if ui.cursor().top() > ui.max_rect().top() + 1.0 {
        let y = ui.cursor().top();
        ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0, c::HAIRLINE));
    }
    ui.add_space(9.0);
    ui.add(egui::Label::new(RichText::new(s).font(note_font()).color(color)).wrap());
    ui.add_space(9.0);
}

/// An on/off switch (a pill of 44 x 24, no word: the lime is "on"); true when it changed.
pub fn toggle(ui: &mut egui::Ui, value: &mut bool) -> bool {
    let enabled = ui.is_enabled();
    let (rect, resp) = ui.allocate_exact_size(vec2(48.0, 30.0), Sense::click());
    let mut changed = false;
    if resp.clicked() {
        *value = !*value;
        changed = true;
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *value);
    let hover = ui.ctx().animate_bool_responsive(resp.id.with("h"), resp.hovered() && enabled);
    let sw = Rect::from_min_size(pos2(rect.right() - 44.0, rect.center().y - 12.0), vec2(44.0, 24.0));
    let mut cv = glass::Canvas::new(ui.painter());
    glass::gradient(&mut cv, sw, 12.0, glass::white(0.09 + 0.05 * hover), glass::white(0.05 + 0.04 * hover), glass::Dir::Down);
    if enabled && t > 0.0 {
        glass::gradient(&mut cv, sw, 12.0, glass::lighten(pal::ACCENT_A, 0.08 * hover).gamma_multiply(t), glass::lighten(pal::ACCENT_B, 0.08 * hover).gamma_multiply(t), glass::Dir::Right);
    }
    glass::rim(&mut cv, sw, 12.0, 1.0, glass::white(if enabled { 0.32 } else { 0.10 }), glass::white(0.05));
    let d = 18.0;
    let x = sw.left() + 3.0 + (sw.width() - 6.0 - d) * t;
    let knob = Rect::from_min_size(pos2(x, sw.center().y - d / 2.0), vec2(d, d));
    glass::shadow(&mut cv, knob, d / 2.0, 3.0);
    let k = if enabled { Color32::from_rgb(248, 252, 250) } else { pal::DIM };
    glass::gradient(&mut cv, knob, d / 2.0, k, glass::mix(k, Color32::from_rgb(206, 222, 216), 0.7), glass::Dir::Down);
    cv.paint(ui.painter());
    if resp.has_focus() {
        ui.painter().rect_stroke(sw.expand(3.0), CornerRadius::same(15), Stroke::new(1.5, pal::AQUA), StrokeKind::Outside);
    }
    changed
}

/// A list of choices (`width` wide); true when it changed.
pub fn picker(ui: &mut egui::Ui, id: &str, values: &[String], labels: &[String], current: &mut String, width: f32) -> bool {
    let index = values.iter().position(|v| v == current).unwrap_or(0);
    let shown = labels.get(index).cloned().unwrap_or_default();
    let mut picked = index;
    egui::ComboBox::from_id_salt(id).width(width).height(400.0).selected_text(RichText::new(shown).font(body())).show_ui(ui, |ui| {
        for (i, l) in labels.iter().enumerate() {
            ui.selectable_value(&mut picked, i, RichText::new(l).font(body()));
        }
    });
    if (picked != index || values.get(index) != Some(current)) && picked < values.len() {
        *current = values[picked].clone();
        return true;
    }
    false
}

/// A few choices side by side in one pill, the chosen one lit; true when it changed.
pub fn segmented(ui: &mut egui::Ui, id: &str, values: &[String], labels: &[String], current: &mut String) -> bool {
    let enabled = ui.is_enabled();
    let galleys: Vec<_> = labels.iter().map(|l| ui.painter().layout_no_wrap(l.clone(), semi(12.5), Color32::PLACEHOLDER)).collect();
    let widths: Vec<f32> = galleys.iter().map(|g| g.size().x + 26.0).collect();
    let (rect, _) = ui.allocate_exact_size(vec2(widths.iter().sum::<f32>() + 6.0, 32.0), Sense::hover());
    let mut cv = glass::Canvas::new(ui.painter());
    glass::gradient(&mut cv, rect, 16.0, glass::white(0.07), glass::white(0.04), glass::Dir::Down);
    glass::rim(&mut cv, rect, 16.0, 1.0, glass::white(0.20), glass::white(0.04));
    let mut x = rect.left() + 3.0;
    let mut changed = false;
    let mut labels_at = Vec::new();
    for (i, w) in widths.iter().enumerate() {
        let r = Rect::from_min_size(pos2(x, rect.top() + 3.0), vec2(*w, rect.height() - 6.0));
        x += w;
        let resp = ui.interact(r, ui.scope_id().with((id, i)), Sense::click());
        let sel = values.get(i) == Some(current);
        let hover = ui.ctx().animate_bool_responsive(resp.id, resp.hovered() && enabled && !sel);
        if sel {
            let (a, b) = if enabled { (pal::ACCENT_A, pal::ACCENT_B) } else { (glass::white(0.14), glass::white(0.10)) };
            glass::gradient(&mut cv, r, 13.0, a, b, glass::Dir::Right);
        } else if hover > 0.0 {
            glass::gradient(&mut cv, r, 13.0, glass::white(0.08 * hover), glass::white(0.05 * hover), glass::Dir::Down);
        }
        if resp.clicked() && enabled && !sel {
            *current = values[i].clone();
            changed = true;
        }
        labels_at.push((r.center(), sel));
    }
    cv.paint(ui.painter());
    for (g, (at, sel)) in galleys.into_iter().zip(labels_at) {
        let color = if !enabled {
            pal::DIM
        } else if sel {
            pal::ON_ACCENT
        } else {
            pal::SUB
        };
        ui.painter().galley(at - g.size() / 2.0, g, color);
    }
    changed
}

/// A pill button: the accent's gradient (`primary`) or glass.
pub fn button(ui: &mut egui::Ui, s: &str, primary: bool, min_width: f32, height: f32) -> egui::Response {
    let enabled = ui.is_enabled();
    let color = if !enabled {
        pal::DIM
    } else if primary {
        pal::ON_ACCENT
    } else {
        pal::TEXT
    };
    let galley = ui.painter().layout_no_wrap(s.to_owned(), semi(13.0), color);
    let w = (galley.size().x + 30.0).max(min_width);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, height), Sense::click());
    let hover = ui.ctx().animate_bool_responsive(resp.id, resp.hovered() && enabled);
    let mut cv = glass::Canvas::new(ui.painter());
    glass::button_face(&mut cv, rect, height / 2.0, primary, enabled, hover, resp.is_pointer_button_down_on());
    cv.paint(ui.painter());
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
    if resp.has_focus() {
        ui.painter().rect_stroke(rect.expand(2.0), CornerRadius::same((height / 2.0 + 2.0) as u8), Stroke::new(1.5, pal::AQUA), StrokeKind::Outside);
    }
    resp
}

/// A note across a panel, tinted by its tone (aqua: information; amber: a warning; coral: a
/// danger), with a mark of that tone.
pub fn notice(ui: &mut egui::Ui, s: &str, tone: Color32) {
    ui.add_space(6.0);
    let at = ui.painter().add(egui::Shape::Noop);
    let r = egui::Frame::new().inner_margin(egui::Margin { left: 38, right: 14, top: 10, bottom: 10 }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(egui::Label::new(RichText::new(s).font(note_font()).color(pal::TEXT)).wrap());
    });
    let outer = r.response.rect;
    let mut cv = glass::Canvas::new(ui.painter());
    glass::gradient(&mut cv, outer, 14.0, tone.gamma_multiply(0.16), tone.gamma_multiply(0.05), glass::Dir::Right);
    glass::rim(&mut cv, outer, 14.0, 1.0, tone.gamma_multiply(0.45), glass::white(0.03));
    let mark = pos2(outer.left() + 19.0, outer.top() + 19.0);
    glass::arc(&mut cv, mark, 7.0, 1.6, 0.0, std::f32::consts::TAU, false, |_| tone);
    cv.set(ui.painter(), at);
    ui.painter().text(mark, Align2::CENTER_CENTER, if tone == pal::AQUA { "i" } else { "!" }, semi(10.5), tone);
}

/// A status line of a group: a dot of `dot`, a name, a value (its tip on hover), and a button
/// (`action`) at the end; true when the button is clicked.
pub fn status_row(ui: &mut egui::Ui, dot: Color32, name: &str, value: &str, tip: &str, action: Option<(&str, bool)>, name_w: f32) -> bool {
    if ui.cursor().top() > ui.max_rect().top() + 1.0 {
        let y = ui.cursor().top();
        ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0, c::HAIRLINE));
    }
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.set_min_height(36.0);
        let (r, _) = ui.allocate_exact_size(vec2(14.0, 36.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 4.5, dot);
        let w = name_w.min(ui.available_width() * 0.56);
        ui.allocate_ui_with_layout(vec2(w, 36.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(w);
            ui.add(egui::Label::new(RichText::new(name).font(semi(13.0))).truncate());
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some((label, can)) = action {
                clicked = ui.add_enabled_ui(can, |ui| button(ui, label, false, 76.0, 28.0)).inner.clicked();
            }
            let resp = ui.add(egui::Label::new(RichText::new(value).font(note_font()).color(pal::SUB)).truncate());
            if !tip.is_empty() {
                resp.on_hover_text(tip);
            }
        });
    });
    clicked
}

impl App {
    /// A row with a switch of the launcher's settings (`key`: on/off).
    pub(super) fn toggle_row(&mut self, ui: &mut egui::Ui, key: &str, title: &str, note: &str, enabled: bool) {
        let mut v = self.s.on(key);
        row(ui, self.t(title), if note.is_empty() { "" } else { self.t(note) }, enabled, |ui| {
            toggle(ui, &mut v);
        });
        self.s.set(key, if v { "on" } else { "off" });
    }

    /// A row with a list of the setting's choices; true when it changed.
    pub(super) fn picker_row(&mut self, ui: &mut egui::Ui, key: &str, title: &str, note: &str, enabled: bool) -> bool {
        let (values, labels) = self.choices(key);
        let mut cur = self.s.get(key).to_owned();
        let mut changed = false;
        row(ui, self.t(title), if note.is_empty() { "" } else { self.t(note) }, enabled, |ui| {
            changed = picker(ui, key, &values, &labels, &mut cur, 236.0);
        });
        self.keep_choice(key, cur, &values, changed);
        changed
    }

    /// A row with the setting's few choices side by side.
    pub(super) fn segmented_row(&mut self, ui: &mut egui::Ui, key: &str, title: &str, note: &str, enabled: bool) -> bool {
        let (values, labels) = self.choices(key);
        let mut cur = self.s.get(key).to_owned();
        let mut changed = false;
        let control = |ui: &mut egui::Ui| changed = segmented(ui, key, &values, &labels, &mut cur);
        // Beside the title where it leaves the title room, else under it.
        if segmented_width(ui, &labels) < ui.available_width() * 0.42 {
            row(ui, self.t(title), if note.is_empty() { "" } else { self.t(note) }, enabled, control);
        } else {
            row_under(ui, self.t(title), if note.is_empty() { "" } else { self.t(note) }, enabled, control);
        }
        self.keep_choice(key, cur, &values, changed);
        changed
    }

    /// A choice kept: an unknown value (an older one, a DLSS choice on another card) is the first.
    fn keep_choice(&mut self, key: &str, mut cur: String, values: &[String], changed: bool) {
        if changed || !values.contains(&cur) {
            if !values.contains(&cur) && !values.is_empty() {
                cur = values[0].clone();
            }
            self.s.set(key, cur);
        }
    }

    /// A row with a switch of the fork's file, written when it changes; whether it is on.
    pub(super) fn env_toggle_row(&mut self, ui: &mut egui::Ui, key: &str, title: &str, note: &str, enabled: bool) -> bool {
        let mut v = self.fork_env.on(key);
        let mut changed = false;
        row(ui, self.t(title), self.t(note), enabled, |ui| {
            changed = toggle(ui, &mut v);
        });
        if changed {
            self.fork_env.set_on(key, v);
            self.save_env();
        }
        v
    }

    /// A row with a switch of the fork's file whose "on" is `on_value` (not `1`): off writes `0`.
    pub(super) fn env_value_toggle_row(&mut self, ui: &mut egui::Ui, key: &str, on_value: &str, title: &str, note: &str, enabled: bool) -> bool {
        let cur = self.fork_env.get(key);
        let cur = cur.trim();
        let mut v = !(cur.is_empty() || cur == "0" || cur.eq_ignore_ascii_case("off"));
        let mut changed = false;
        row(ui, self.t(title), self.t(note), enabled, |ui| {
            changed = toggle(ui, &mut v);
        });
        if changed {
            self.fork_env.set(key, if v { on_value } else { "0" });
            self.save_env();
        }
        v
    }

    /// A row with a number of the fork's file, from `values`.
    pub(super) fn env_choice_row(&mut self, ui: &mut egui::Ui, key: &str, title: &str, note: &str, values: &[&str], enabled: bool) {
        let values: Vec<String> = values.iter().map(|v| (*v).to_owned()).collect();
        let mut cur = self.fork_env.get(key);
        if !values.contains(&cur) {
            cur = fork::default_of(key).to_owned();
        }
        let mut changed = false;
        row(ui, self.t(title), self.t(note), enabled, |ui| {
            changed = segmented(ui, key, &values, &values, &mut cur);
        });
        if changed {
            self.fork_env.set(key, &cur);
            self.save_env();
        }
    }
}
