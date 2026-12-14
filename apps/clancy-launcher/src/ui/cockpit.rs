//! The cockpit: the title bar, the four gauges (the card's memory now, the last game's fps,
//! frame generation, and whether the last game ended with the card lost), PLAY with what it
//! will start, the notes that need the player, and the three doors to the panels.
//!
//! Nothing here moves by itself: the gauges sweep to a new value and the frog leaps (at the
//! start, on a click, when PLAY is pointed at), then the window rests and paints nothing.

use eframe::egui::{self, Align2, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

use super::look::{self, caps_at, semi, text_at};
use super::{App, Check, Sheet, Then};
use crate::glass::{self, pal};
use crate::paths::{self, Kind};
use crate::play;
use crate::system;
use crate::texts::{Lang, fmt};

/// How long the frog's leap takes (s).
const HOP: f64 = 0.9;

/// A gauge as drawn: its spaced name, the number in its middle and the word under it, the line
/// under the ring, its fill (0-1, `None`: only the track), a second mark (0-1), its colour, and
/// for frame generation the ring cut into segments (`Some((lit, of))`).
struct Gauge {
    id: &'static str,
    name: String,
    value: String,
    unit: String,
    detail: String,
    tip: String,
    fill: Option<f32>,
    mark: Option<f32>,
    tone: Color32,
    segments: Option<(u32, u32)>,
}

/// A frame generation choice (`xess 2x`) as its maker's name and multiple (`XeSS`, 2); `off` is 1.
fn fg_parts(mode: &str) -> (&'static str, u32) {
    let mult: u32 = mode.rsplit(' ').next().and_then(|x| x.trim_end_matches('x').parse().ok()).unwrap_or(1);
    let backend = match mode.split(' ').next().unwrap_or("") {
        "xess" => "XeSS",
        "dlss" => "DLSS",
        "mvfg" => "MVFG",
        "fsr" => "FSR",
        _ => "",
    };
    (backend, if backend.is_empty() { 1 } else { mult })
}

/// A number in the language's way (one decimal).
fn one(lang: Lang, v: f64) -> String {
    let s = format!("{v:.1}");
    if lang.decimal_comma() { s.replace('.', ",") } else { s }
}

/// The colour of a share of the card's memory: lime, then amber past 85 %, coral past 97 %.
fn memory_tone(share: f32) -> Color32 {
    if share > 0.97 {
        pal::BAD
    } else if share > 0.85 {
        pal::WARN
    } else {
        pal::LIME
    }
}

impl App {
    /// The frog's phase now (0 at rest), asking for the next frame while it leaps.
    pub(super) fn hop_phase(&self, ctx: &egui::Context) -> f32 {
        let t = ctx.input(|i| i.time) - self.hop_at;
        if (0.0..HOP).contains(&t) {
            ctx.request_repaint();
            (t / HOP) as f32
        } else {
            0.0
        }
    }

    fn hop(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if now - self.hop_at >= HOP {
            self.hop_at = now;
            ctx.request_repaint();
        }
    }

    /// The title bar (the window has no system one): the frog and the name, the version, the
    /// language, and minimize / maximize / close. Dragged, it moves the window; a double click
    /// maximizes it.
    pub(super) fn title_bar(&mut self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        let ctx = ui.ctx().clone();
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let drag = ui.interact(rect, ui.scope_id().with("title-bar"), Sense::click_and_drag());
        if drag.double_clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
        } else if drag.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        let cy = rect.center().y + 1.0;
        let frog = Rect::from_center_size(pos2(rect.left() + 34.0, cy - 2.0), vec2(30.0, 30.0));
        let phase = self.hop_phase(&ctx);
        glass::on(ui.painter(), |cv| glass::frog(cv, frog, phase));
        if ui.interact(frog, ui.scope_id().with("frog"), Sense::click()).clicked() {
            self.hop(&ctx);
        }
        // The name: "larp" light, "leapfrog" black.
        let a = text_at(ui, pos2(frog.right() + 10.0, cy), Align2::LEFT_CENTER, "larp-", look::light(17.0), pal::SUB);
        let b = text_at(ui, pos2(a.right() + 1.0, cy), Align2::LEFT_CENTER, "leapfrog", look::black_font(17.0), pal::TEXT);
        let chip = format!("{}  ·  Clancy {}", self.root.shown_version(), self.root.clancy_version());
        let g = ui.painter().layout_no_wrap(chip, look::small(), pal::SUB);
        let chip_rect = Rect::from_min_size(pos2(b.right() + 12.0, cy - 10.0), vec2(g.size().x + 18.0, 20.0));
        glass::on(ui.painter(), |cv| {
            glass::gradient(cv, chip_rect, 10.0, glass::white(0.06), glass::white(0.03), glass::Dir::Down);
            glass::rim(cv, chip_rect, 10.0, 1.0, glass::white(0.18), glass::white(0.03));
        });
        ui.painter().galley(chip_rect.center() - g.size() / 2.0, g, pal::SUB);
        // The window's buttons, from the right: close, maximize, minimize.
        let bw = 46.0;
        let mut x = rect.right();
        for (n, tip) in [(0, "win_close"), (1, "win_max"), (2, "win_min")] {
            let r = Rect::from_min_max(pos2(x - bw, rect.top()), pos2(x, rect.top() + 36.0));
            x -= bw;
            let resp = ui.interact(r, ui.scope_id().with(("win", n)), Sense::click()).on_hover_text(self.t(tip));
            let hover = ctx.animate_bool_responsive(resp.id, resp.hovered());
            let p = ui.painter();
            if hover > 0.0 {
                let fill = if n == 0 { pal::CLOSE_HOVER.gamma_multiply(hover) } else { glass::white(0.10 * hover) };
                p.rect_filled(r, CornerRadius { ne: if n == 0 && !maximized { 8 } else { 0 }, ..Default::default() }, fill);
            }
            let k = r.center();
            let s = Stroke::new(1.0, if n == 0 && hover > 0.5 { Color32::WHITE } else { pal::TEXT });
            match n {
                0 => {
                    p.line_segment([k + vec2(-5.0, -5.0), k + vec2(5.0, 5.0)], s);
                    p.line_segment([k + vec2(-5.0, 5.0), k + vec2(5.0, -5.0)], s);
                }
                1 if maximized => {
                    p.rect_stroke(Rect::from_center_size(k + vec2(-1.0, 1.0), vec2(8.0, 8.0)), CornerRadius::same(1), s, StrokeKind::Middle);
                    p.line_segment([k + vec2(-2.0, -5.0), k + vec2(5.0, -5.0)], s);
                    p.line_segment([k + vec2(5.0, -5.0), k + vec2(5.0, 2.0)], s);
                }
                1 => {
                    p.rect_stroke(Rect::from_center_size(k, vec2(10.0, 10.0)), CornerRadius::same(2), s, StrokeKind::Middle);
                }
                _ => {
                    p.line_segment([k + vec2(-5.0, 0.0), k + vec2(5.0, 0.0)], s);
                }
            }
            if resp.clicked() {
                match n {
                    0 => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                    1 => ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized)),
                    _ => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
                }
            }
        }
        // The launcher's language.
        let mut lang_value = self.lang.code().to_owned();
        let langs: Vec<String> = Lang::ALL.iter().map(|l| l.code().to_owned()).collect();
        let names: Vec<String> = Lang::ALL.iter().map(|l| l.name().to_owned()).collect();
        let lang_rect = Rect::from_min_size(pos2(x - 10.0 - 132.0, cy - 15.0), vec2(132.0, 30.0));
        let mut changed = false;
        if lang_rect.left() > chip_rect.right() + 8.0 {
            ui.scope_builder(egui::UiBuilder::new().max_rect(lang_rect), |ui| {
                changed = look::picker(ui, "ui_language", &langs, &names, &mut lang_value, 116.0);
            })
            .response
            .on_hover_text(self.t("lang_tip"));
        }
        if changed {
            self.s.set("ui_language", lang_value.as_str());
            self.lang = App::lang_of(&lang_value);
            if self.chinese() {
                super::fonts(&ctx, true);
            }
            self.lang_arg = None;
        }
    }

    // ---- the gauges ----

    fn gauge_vram(&self) -> Gauge {
        let mut g = Gauge {
            id: "g-vram",
            name: self.t("g_vram").to_owned(),
            value: "—".to_owned(),
            unit: "GB".to_owned(),
            detail: self.t("g_vram_none").to_owned(),
            tip: self.t("g_vram_tip").to_owned(),
            fill: None,
            mark: None,
            tone: pal::LIME,
            segments: None,
        };
        let gb = |mb: u32| one(self.lang, f64::from(mb) / 1024.0);
        let last = self.last.as_ref().and_then(|l| Some((l.vram_peak_mb?, l.vram_budget_mb?)));
        match &self.vram {
            Some(v) if v.budget_mb > 0 => {
                if let Some(u) = v.used_mb {
                    let share = u as f32 / v.budget_mb as f32;
                    g.fill = Some(share.min(1.0));
                    g.tone = memory_tone(share);
                    g.value = gb(u);
                    g.unit = fmt(self.t("g_of_gb"), &[&gb(v.budget_mb)]);
                    g.detail = self.t("g_vram_live").to_owned();
                } else {
                    g.value = gb(v.budget_mb);
                    g.unit = self.t("g_budget_gb").to_owned();
                    g.detail = self.t("g_vram_budget_only").to_owned();
                }
                if let Some((peak, _)) = last {
                    g.mark = Some((peak as f32 / v.budget_mb as f32).min(1.0));
                    // [medicion] Over the budget in the last game, and which way it went.
                    let over = self.vram_over_line();
                    g.detail = format!("{}\n{}", g.detail, over.unwrap_or_else(|| fmt(self.t("g_vram_peak"), &[&gb(peak)])));
                }
                g.tip = fmt(self.t("g_vram_tip_live"), &[&v.adapter, &gb(v.dedicated_mb), &gb(v.budget_mb)]);
            }
            _ => {
                if let Some((peak, budget)) = last {
                    let share = peak as f32 / budget.max(1) as f32;
                    g.fill = Some(share.min(1.0));
                    g.tone = memory_tone(share);
                    g.value = gb(peak);
                    g.unit = fmt(self.t("g_of_gb"), &[&gb(budget)]);
                    g.detail = self.t("g_vram_last").to_owned();
                    if let Some(over) = self.vram_over_line() {
                        g.detail = format!("{}\n{over}", g.detail);
                    }
                }
            }
        }
        if let Some(over) = self.last.as_ref().and_then(|l| l.vram_over_pct).filter(|p| *p >= 1.0) {
            g.tip = format!("{}\n{}", g.tip, fmt(self.t("g_vram_over"), &[&format!("{over:.0}")]));
        }
        if let Some(l) = &self.last
            && let Some(over) = l.over_mb
        {
            let ends = match (l.over_first, l.over_last) {
                (Some(a), Some(b)) => fmt(self.t("mz_over_ends"), &[&format!("{a:+.0}"), &format!("{b:+.0}")]),
                _ => String::new(),
            };
            g.tip = format!("{}\n{}", g.tip, fmt(self.t("mz_p_over"), &[&format!("{over:+.0}"), &ends, &format!("{:.0}", l.shared_mb.unwrap_or(0.0))]));
            if over > 0.0 && g.tone == pal::LIME {
                g.tone = pal::WARN;
            }
        }
        g
    }

    /// [medicion] The last game's memory over the budget for a gauge's line: its median in the
    /// world, with a word when the end was 100 MB or more past the start.
    fn vram_over_line(&self) -> Option<String> {
        let l = self.last.as_ref()?;
        let over = l.over_mb?;
        let arrow = match (l.over_first, l.over_last) {
            (Some(a), Some(b)) if b - a >= 100.0 => self.t("mz_g_up"),
            (Some(a), Some(b)) if a - b >= 100.0 => self.t("mz_g_down"),
            _ => "",
        };
        let gb = one(self.lang, over / 1024.0);
        let gb = if over >= 0.0 { format!("+{gb}") } else { gb };
        Some(fmt(self.t("mz_g_over"), &[&gb, arrow]))
    }

    fn gauge_fps(&self) -> Gauge {
        let cap = play::frame_rate(self.s.get("frame_rate")) as f32;
        let mut g = Gauge {
            id: "g-fps",
            name: self.t("g_fps").to_owned(),
            value: "—".to_owned(),
            unit: "fps".to_owned(),
            detail: self.t("g_no_run").to_owned(),
            tip: self.t("g_fps_tip").to_owned(),
            fill: None,
            mark: None,
            tone: pal::AQUA,
            segments: None,
        };
        let Some(last) = &self.last else { return g };
        match (last.fps_median, last.fps_p10) {
            (Some(m), Some(p)) => {
                // [medicion] The fps on the standard mix of scenes where the run had enough of
                // them (comparable from one game to the next), else the raw median.
                let shown = last.fps_std.unwrap_or(m);
                g.value = format!("{shown:.0}");
                g.unit = self.t(if last.fps_std.is_some() { "mz_g_std" } else { "g_fps_median" }).to_owned();
                g.fill = Some((shown as f32 / cap).min(1.0));
                g.mark = Some((p as f32 / cap).min(1.0));
                g.detail = fmt(self.t("g_fps_worst"), &[&format!("{p:.0}")]);
                g.tone = if (p as f32) < cap * 0.75 { pal::WARN } else { pal::AQUA };
                if let Some(d) = last.drop_pct {
                    let key = if d <= -3.0 {
                        "mz_g_fell"
                    } else if d >= 3.0 {
                        "mz_g_rose"
                    } else {
                        "mz_g_steady"
                    };
                    g.detail = format!("{}\n{}", g.detail, fmt(self.t(key), &[&format!("{:.0}", d.abs())]));
                    if d <= -10.0 {
                        g.tone = pal::WARN;
                    }
                }
                if last.fps_std.is_some() {
                    g.tip = format!("{}\n{}", g.tip, fmt(self.t("mz_g_std_tip"), &[&one(self.lang, shown), &one(self.lang, m)]));
                }
                if let (Some(d), Some(h), Some(a), Some(b)) = (last.drop_pct, last.trend_pct_h, last.fps_first, last.fps_last) {
                    g.tip = format!(
                        "{}\n{}",
                        g.tip,
                        fmt(self.t(if last.drop_15 { "mz_trend_15" } else { "mz_trend_half" }), &[&format!("{d:+.0}"), &format!("{h:+.0}"), &one(self.lang, a), &one(self.lang, b)])
                    );
                }
                if let Some(ms) = last.gpu_ms {
                    g.tip = format!("{}\n{}", g.tip, fmt(self.t("g_fps_gpu"), &[&one(self.lang, ms), &last.world_lines.to_string(), &format!("{cap:.0}")]));
                }
            }
            _ if last.has_frames() => g.detail = self.t("g_fps_menus").to_owned(),
            _ => {}
        }
        g
    }

    fn gauge_fg(&self) -> Gauge {
        let mode = self.s.get("frame_generation").to_owned();
        let (backend, mult) = fg_parts(&mode);
        let on = mult > 1;
        let mut g = Gauge {
            id: "g-fg",
            name: self.t("g_fg").to_owned(),
            value: if on { format!("{mult}×") } else { self.t("g_off").to_owned() },
            unit: if on { backend.to_owned() } else { String::new() },
            detail: self.t(if on { "g_fg_wait" } else { "g_fg_off" }).to_owned(),
            tip: self.t("g_fg_tip").to_owned(),
            fill: None,
            mark: None,
            tone: if on { pal::LIME } else { pal::SUB },
            segments: on.then_some((1, mult)),
        };
        if let Some(last) = &self.last
            && on
        {
            if last.generated() {
                g.segments = Some((mult, mult));
                g.detail = match (last.fg_ratio, last.fsr_pictures) {
                    (Some(r), _) => fmt(self.t("g_fg_ratio"), &[&one(self.lang, r)]),
                    (None, Some(p)) => fmt(self.t("g_fg_pictures"), &[&format!("{p:.0}")]),
                    _ => self.t("g_fg_did").to_owned(),
                };
            } else if last.has_frames() {
                g.detail = self.t("g_fg_didnt").to_owned();
                g.tone = pal::WARN;
            }
            if let Some(m) = &last.fg_mode {
                g.tip = format!("{}\n{}", g.tip, fmt(self.t("g_fg_started"), &[m]));
            }
        }
        g
    }

    fn gauge_crash(&self) -> Gauge {
        let mut g = Gauge {
            id: "g-crash",
            name: self.t("g_crash").to_owned(),
            value: "—".to_owned(),
            unit: String::new(),
            detail: self.t("g_no_run").to_owned(),
            tip: self.t("g_crash_tip").to_owned(),
            fill: None,
            mark: None,
            tone: pal::LIME,
            segments: None,
        };
        let Some(last) = &self.last else { return g };
        if !last.has_frames() && last.removed.is_none() {
            return g;
        }
        let when = self.last_at.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| paths::local_time(d.as_secs() as i64)).unwrap_or_default();
        g.fill = Some(1.0);
        if let Some(line) = &last.removed {
            g.value = self.t("g_crash_yes").to_owned();
            g.unit = "device removed".to_owned();
            g.tone = pal::BAD;
            g.detail = if self.fork_env.on("CLANCY_FORK_OVERLAP") { self.t("g_crash_overlap").to_owned() } else { when.clone() };
            g.tip = format!("{}\n{line}", fmt(self.t("g_crash_tip_yes"), &[&when]));
        } else {
            g.value = "OK".to_owned();
            g.unit = self.t("g_crash_no").to_owned();
            g.detail = fmt(self.t("g_crash_minutes"), &[&format!("{:.0}", last.minutes.max(0.0))]);
            g.tip = format!("{}\n{when}", g.tip);
        }
        g
    }

    /// A gauge in `rect` (its column): the ring, its number and word, its name and line under
    /// it. A click opens the Performance panel.
    fn draw_gauge(&mut self, ui: &egui::Ui, rect: Rect, g: &Gauge, d: f32) {
        let ctx = ui.ctx().clone();
        let center = pos2(rect.center().x, rect.top() + d / 2.0 + 4.0);
        let r = d / 2.0 - 8.0;
        let width = (d * 0.075).clamp(7.0, 12.0);
        let resp = ui.interact(Rect::from_center_size(center, vec2(d, d)), ui.scope_id().with(g.id), Sense::click());
        let hover = ctx.animate_bool_responsive(resp.id, resp.hovered());
        let fill = ctx.animate_value_with_time(resp.id.with("fill"), g.fill.unwrap_or(0.0), 0.7);
        let mark = ctx.animate_value_with_time(resp.id.with("mark"), g.mark.unwrap_or(0.0), 0.7);
        let tone = g.tone;
        glass::on(ui.painter(), |cv| {
            // A disc of glass behind the ring, lit a little on hover.
            glass::glow(cv, center, r * 1.35, tone.gamma_multiply(0.06 + 0.06 * hover));
            let disc = Rect::from_center_size(center, vec2(r * 2.0 - width * 2.2, r * 2.0 - width * 2.2));
            glass::gradient(cv, disc, disc.width() / 2.0, glass::white(0.05 + 0.02 * hover), glass::white(0.015), glass::Dir::Down);
            glass::rim(cv, disc, disc.width() / 2.0, 1.0, glass::white(0.16), glass::white(0.02));
            // The track.
            glass::arc(cv, center, r, width, glass::SWEEP_FROM, glass::SWEEP_FROM + glass::SWEEP, true, |_| glass::white(0.07));
            match g.segments {
                Some((lit, of)) => {
                    let gap = 0.10;
                    let each = (glass::SWEEP - gap * (of as f32 - 1.0)) / of as f32;
                    for k in 0..of {
                        let a0 = glass::SWEEP_FROM + k as f32 * (each + gap);
                        let color = if k < lit { glass::mix(pal::ACCENT_A, pal::ACCENT_B, k as f32 / of.max(2) as f32).gamma_multiply(if tone == pal::WARN { 0.6 } else { 1.0 }) } else { glass::white(0.12) };
                        glass::arc(cv, center, r, width, a0, a0 + each, true, |_| color);
                    }
                }
                None if fill > 0.002 => {
                    let lo = glass::mix(tone, glass::white(0.9), 0.0).gamma_multiply(0.55);
                    glass::arc(cv, center, r, width, glass::SWEEP_FROM, glass::sweep_angle(fill), true, |t| glass::mix(lo, tone, t));
                }
                None => {}
            }
            // The second mark: a thin inner arc (the worst 10 %) or a tick (the last game's peak).
            if g.mark.is_some() && mark > 0.002 {
                if g.id == "g-fps" {
                    glass::arc(cv, center, r - width - 3.0, 3.0, glass::SWEEP_FROM, glass::sweep_angle(mark), true, |_| tone.gamma_multiply(0.55));
                } else {
                    let a = glass::sweep_angle(mark);
                    let dir = vec2(a.cos(), a.sin());
                    cv.add(egui::Shape::line_segment([center + dir * (r - width), center + dir * (r + width)], Stroke::new(2.0, pal::TEXT)));
                }
            }
        });
        // The number and its word.
        let vsize = (d * 0.25).clamp(26.0, 44.0);
        let v = text_at(ui, center + vec2(0.0, -vsize * 0.12), Align2::CENTER_CENTER, &g.value, look::light(vsize), pal::TEXT);
        if !g.unit.is_empty() {
            let unit = ui.painter().layout(g.unit.clone(), look::small(), pal::SUB, r * 1.5);
            ui.painter().galley(pos2(center.x - unit.size().x / 2.0, v.bottom() - 2.0), unit, pal::SUB);
        }
        if g.id == "g-crash" && g.fill.is_some() {
            // A tick or a bang above the number.
            let at = center + vec2(0.0, -r * 0.62);
            let s = Stroke::new(2.2, tone);
            if tone == pal::BAD {
                ui.painter().line_segment([at + vec2(0.0, -6.0), at + vec2(0.0, 3.0)], s);
                ui.painter().circle_filled(at + vec2(0.0, 7.5), 1.4, tone);
            } else {
                ui.painter().line(vec![at + vec2(-6.0, 0.0), at + vec2(-1.5, 4.5), at + vec2(6.5, -4.5)], s);
            }
        }
        // The name and the line under the ring.
        let name_y = center.y + r + 4.0;
        caps_at(ui, pos2(center.x, name_y), Align2::CENTER_TOP, &g.name, 10.5, if hover > 0.5 { pal::TEXT } else { pal::SUB });
        let detail = ui.painter().layout(g.detail.clone(), look::note_font(), pal::SUB, rect.width() - 8.0);
        let mut detail_rect = Rect::from_min_size(pos2(center.x - detail.size().x / 2.0, name_y + 18.0), detail.size());
        if detail_rect.bottom() > rect.bottom() {
            detail_rect = detail_rect.translate(vec2(0.0, rect.bottom() - detail_rect.bottom()));
        }
        ui.painter().with_clip_rect(rect).galley(detail_rect.min, detail, pal::SUB);
        if resp.on_hover_text(&g.tip).clicked() {
            self.sheet = Sheet::Perf;
        }
    }

    // ---- the notes that need the player ----

    /// What the player should see before PLAY: (text, tone, the panel it opens, the Settings
    /// section to show).
    fn alerts(&self) -> Vec<(String, Color32, Sheet, Option<usize>)> {
        let mut out = Vec::new();
        // Clancy 1.8: Windows holding the PC back (battery saver, the battery, a saving plan or
        // power mode), read in `poll` every few seconds.
        if let Some(why) = self.power.1 {
            out.push((fmt(self.t("power_note"), &[self.t(why)]), pal::WARN, Sheet::Perf, None));
        }
        if let Check::New(r) = &self.check {
            out.push((fmt(self.t("a_update"), &[&r.version_text()]), pal::AQUA, Sheet::Settings, Some(super::sheets::SECTION_LAUNCHER)));
        }
        let layer = self.root.layer.as_ref();
        if layer.is_none() {
            out.push((self.t("a_no_layer").to_owned(), pal::BAD, Sheet::Perf, None));
        } else if !play::has_agility(layer) {
            out.push((self.t("a_agility").to_owned(), pal::WARN, Sheet::Perf, None));
        }
        if self.game_state() != paths::GameExe::Ok {
            out.push((self.t("a_game").to_owned(), pal::WARN, Sheet::Saves, None));
        }
        // Clancy 1.8.4's frame generation warning on cards of 8 GB or less: opens Settings >
        // Smoothness, where frame generation is chosen and the warning is said in full.
        if self.fg_on_small_card() {
            out.push((self.t("a_fg_small").to_owned(), pal::WARN, Sheet::Settings, Some(super::sheets::SECTION_SMOOTH)));
        }
        if self.fork_env.on("CLANCY_FORK_OVERLAP") {
            out.push((self.t("a_overlap").to_owned(), pal::WARN, Sheet::Perf, None));
        }
        if let Some(d) = self.hw.as_ref().and_then(|h| h.driver.clone())
            && d.age_days() > system::DRIVER_OLD_DAYS
            && self.s.get("driver_dismissed") != d.version
        {
            out.push((self.t("a_driver").to_owned(), pal::WARN, Sheet::Perf, None));
        }
        // A folder of Clancy has the banner (with its button) instead.
        if self.fork_exe == Some(false) && !self.needs_fork() {
            out.push((self.t("a_not_fork").to_owned(), pal::WARN, Sheet::Perf, None));
        }
        if let Some(v) = &self.installed {
            out.push((fmt(self.t("a_fork_installed"), &[v]), pal::GOOD, Sheet::Perf, None));
        }
        out
    }

    /// The line of what PLAY starts: console, size, upscaler, frame generation, the cap.
    fn summary(&self) -> String {
        let res = match self.s.get("resolution") {
            "default" => self.t("s_res_default").to_owned(),
            "monitor" => self.t("s_res_monitor").to_owned(),
            r => r.replace('x', "×"),
        };
        let up = self.label_of("upscaler", self.s.get("upscaler"));
        let up = up.split(" (").next().unwrap_or(&up).to_owned();
        let fg = match fg_parts(self.s.get("frame_generation")) {
            (_, 0 | 1) => None,
            (backend, n) => Some(format!("{backend} {n}×")),
        };
        let mut parts = vec![self.label_of("console", self.s.get("console")), res, up];
        parts.extend(fg);
        parts.push(format!("{} fps", play::frame_rate(self.s.get("frame_rate"))));
        parts.join("  ·  ")
    }

    /// The PC in one line: the card (as DXGI names it, else as `clancy.exe adapter` does), its
    /// memory, the RAM, the screen.
    fn pc_line(&self) -> String {
        let mut parts = Vec::new();
        let gpu = self.vram.as_ref().map(|v| (v.adapter.clone(), f64::from(v.dedicated_mb) / 1024.0)).or_else(|| self.hw.as_ref().filter(|h| h.gpu != "?").map(|h| (h.gpu.clone(), h.vram_gb)));
        if let Some((name, gb)) = gpu {
            parts.push(format!("{name}  {gb:.0} GB"));
        }
        if let Some(h) = &self.hw {
            if h.ram_gb > 0.0 {
                parts.push(fmt(self.t("pc_ram"), &[&format!("{:.0}", h.ram_gb)]));
            }
            if h.screen_w > 0 {
                parts.push(format!("{}×{}  {} Hz", h.screen_w, h.screen_h, h.hz));
            }
        }
        parts.join("   ·   ")
    }

    // ---- the cockpit ----

    pub(super) fn cockpit(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let full = ui.max_rect();
        let pad = (full.width() * 0.04).clamp(20.0, 44.0);
        // The doors at the foot.
        let dock_h = 84.0;
        let dock = Rect::from_min_max(pos2(full.left() + pad, full.bottom() - 18.0 - dock_h), pos2(full.right() - pad, full.bottom() - 18.0));
        // Above them, from the top: the gauges (four columns), the PC's line, the notes, PLAY
        // and what it starts; the room left shared between the gaps.
        let col_w = ((full.width() - 2.0 * pad) / 4.0).min(250.0);
        let alerts = self.alerts();
        let alerts_h = if alerts.is_empty() { 0.0 } else { 40.0 };
        let banner_h = if self.needs_fork() { 78.0 } else { 0.0 };
        let fixed = 24.0 + banner_h + alerts_h + 66.0 + 34.0;
        let free = dock.top() - full.top() - fixed;
        let gauges_h = (free * 0.72).clamp(190.0, 300.0);
        let d = (gauges_h - 72.0).min(col_w - 28.0).max(110.0);
        let gap = ((free - gauges_h) / 3.0).max(6.0);
        let top = full.top() + gap * 0.8;
        let row_w = col_w * 4.0;
        let x0 = full.center().x - row_w / 2.0;
        let gauges = [self.gauge_vram(), self.gauge_fps(), self.gauge_fg(), self.gauge_crash()];
        for (i, g) in gauges.iter().enumerate() {
            let rect = Rect::from_min_size(pos2(x0 + col_w * i as f32, top), vec2(col_w, gauges_h));
            self.draw_gauge(ui, rect, g, d);
        }
        // The PC, as one line of telemetry.
        let pc = self.pc_line();
        let line_y = top + gauges_h + gap * 0.6;
        if !pc.is_empty() {
            let mut job = egui::text::LayoutJob::default();
            job.append(&pc, 0.0, egui::TextFormat { font_id: semi(11.0), color: pal::DIM, extra_letter_spacing: 0.8, ..Default::default() });
            let g = ui.painter().layout_job(job);
            let w = g.size().x.min(full.width() - 2.0 * pad);
            let at = pos2(full.center().x - w / 2.0, line_y);
            let rule = |x0: f32, x1: f32| ui.painter().hline(x0..=x1, line_y + g.size().y / 2.0, Stroke::new(1.0, look::c::HAIRLINE));
            if w + 120.0 < row_w {
                rule(x0 + 20.0, at.x - 14.0);
                rule(at.x + w + 14.0, x0 + row_w - 20.0);
            }
            ui.painter().with_clip_rect(Rect::from_min_size(at, vec2(w, 20.0))).galley(at, g, pal::DIM);
        }
        // PLAY, the notes above it, the summary under it.
        let mut y = line_y + 24.0 + gap * 0.9;
        if banner_h > 0.0 {
            let w = (full.width() - 2.0 * pad).min(860.0);
            self.fork_banner(ui, Rect::from_min_size(pos2(full.center().x - w / 2.0, y), vec2(w, banner_h - 14.0)));
            y += banner_h;
        }
        if !alerts.is_empty() {
            self.draw_alerts(ui, pos2(full.center().x, y + 14.0), &alerts, full.width() - 2.0 * pad);
        }
        let play_h = 66.0;
        let play_w = (full.width() * 0.3).clamp(260.0, 360.0);
        let play_rect = Rect::from_min_size(pos2(full.center().x - play_w / 2.0, y + alerts_h), vec2(play_w, play_h));
        self.play_button(ui, &ctx, play_rect);
        let summary = self.summary();
        let g = ui.painter().layout_no_wrap(summary, look::note_font(), pal::SUB);
        let enter = ui.painter().layout_no_wrap("Enter".to_owned(), look::small(), pal::SUB);
        let total = g.size().x + 12.0 + enter.size().x + 14.0;
        let sx = full.center().x - total / 2.0;
        let sy = play_rect.bottom() + 12.0;
        let clip = Rect::from_min_max(pos2(full.left() + pad, sy - 2.0), pos2(full.right() - pad, sy + 20.0));
        ui.painter().with_clip_rect(clip).galley(pos2(sx.max(clip.left()), sy), g.clone(), pal::SUB);
        let key = Rect::from_min_size(pos2(sx + g.size().x + 12.0, sy - 2.0), vec2(enter.size().x + 14.0, 20.0));
        if key.right() < clip.right() {
            glass::on(ui.painter(), |cv| {
                glass::gradient(cv, key, 6.0, glass::white(0.06), glass::white(0.03), glass::Dir::Down);
                glass::rim(cv, key, 6.0, 1.0, glass::white(0.20), glass::white(0.05));
            });
            ui.painter().galley(key.center() - enter.size() / 2.0, enter, pal::SUB);
        }
        self.dock(ui, dock);
    }

    /// The notes as pills in a row, centred at `at`; a click opens their panel.
    fn draw_alerts(&mut self, ui: &egui::Ui, at: egui::Pos2, alerts: &[(String, Color32, Sheet, Option<usize>)], max_w: f32) {
        let shown: Vec<_> = alerts.iter().take(3).collect();
        let galleys: Vec<_> = shown.iter().map(|a| ui.painter().layout_no_wrap(a.0.clone(), look::semi(12.0), pal::TEXT)).collect();
        let gap = 8.0;
        let widths: Vec<f32> = galleys.iter().map(|g| (g.size().x + 40.0).min(max_w / shown.len() as f32 - gap)).collect();
        let total: f32 = widths.iter().sum::<f32>() + gap * (shown.len() as f32 - 1.0);
        let mut x = at.x - total / 2.0;
        for ((a, g), w) in shown.iter().zip(galleys).zip(widths) {
            let r = Rect::from_min_size(pos2(x, at.y - 14.0), vec2(w, 28.0));
            x += w + gap;
            let resp = ui.interact(r, ui.scope_id().with(("alert", &a.0)), Sense::click());
            let hover = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
            let tone = a.1;
            glass::on(ui.painter(), |cv| {
                glass::gradient(cv, r, 14.0, tone.gamma_multiply(0.18 + 0.08 * hover), tone.gamma_multiply(0.08 + 0.05 * hover), glass::Dir::Right);
                glass::rim(cv, r, 14.0, 1.0, tone.gamma_multiply(0.55), glass::white(0.03));
            });
            ui.painter().circle_filled(pos2(r.left() + 15.0, r.center().y), 3.5, tone);
            ui.painter().with_clip_rect(r.shrink2(vec2(10.0, 0.0))).galley(pos2(r.left() + 26.0, r.center().y - g.size().y / 2.0), g, pal::TEXT);
            if resp.on_hover_text(&a.0).clicked() {
                self.sheet = a.2;
                self.jump = a.3;
            }
        }
    }

    /// [larp-leapfrog] The banner of a folder of Clancy: its `clancy.exe` is not the fork's, and
    /// the buttons that install the fork here (from a zip downloaded, or from GitHub).
    fn fork_banner(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let tone = pal::WARN;
        glass::on(ui.painter(), |cv| {
            glass::glow(cv, rect.center(), rect.width() * 0.4, tone.gamma_multiply(0.06));
            glass::gradient(cv, rect, 18.0, tone.gamma_multiply(0.22), tone.gamma_multiply(0.07), glass::Dir::Right);
            glass::rim(cv, rect, 18.0, 1.2, tone.gamma_multiply(0.7), glass::white(0.04));
            glass::arc(cv, pos2(rect.left() + 30.0, rect.center().y), 12.0, 2.0, 0.0, std::f32::consts::TAU, false, |_| tone);
        });
        ui.painter().text(pos2(rect.left() + 30.0, rect.center().y), Align2::CENTER_CENTER, "!", look::black_font(14.0), tone);
        let busy = self.adopt_progress();
        let (mut zip, mut github) = (false, false);
        let buttons_w = if busy.is_some() { 260.0 } else { 372.0 };
        let text_rect = Rect::from_min_max(pos2(rect.left() + 54.0, rect.top() + 10.0), pos2(rect.right() - buttons_w - 16.0, rect.bottom() - 8.0));
        let title = ui.painter().layout(self.t("adopt_banner").to_owned(), semi(13.5), pal::TEXT, text_rect.width());
        let note = ui.painter().layout(self.t("adopt_banner_note").to_owned(), look::note_font(), pal::SUB, text_rect.width());
        let th = title.size().y + 3.0 + note.size().y;
        let ty = rect.center().y - th / 2.0;
        let title_h = title.size().y;
        ui.painter().with_clip_rect(text_rect).galley(pos2(text_rect.left(), ty), title, pal::TEXT);
        ui.painter().with_clip_rect(text_rect).galley(pos2(text_rect.left(), ty + title_h + 3.0), note, pal::SUB);
        let right = Rect::from_min_max(pos2(rect.right() - buttons_w - 8.0, rect.top()), pos2(rect.right() - 14.0, rect.bottom()));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(right).layout(egui::Layout::right_to_left(egui::Align::Center)));
        match busy {
            Some(p) => {
                child.add(egui::Label::new(egui::RichText::new(p).font(look::note_font()).color(pal::TEXT)).truncate());
            }
            None => {
                child.add_enabled_ui(self.task.is_none(), |ui| {
                    github = look::button(ui, self.t("b_adopt_github"), false, 96.0, 34.0).on_hover_text(self.t("b_adopt_github_tip")).clicked();
                    ui.add_space(4.0);
                    zip = look::button(ui, self.t("b_adopt_zip"), true, 200.0, 34.0).on_hover_text(self.t("b_adopt_zip_tip")).clicked();
                });
            }
        }
        if zip {
            self.adopt_from_zip();
        }
        if github {
            self.adopt_from_github();
        }
    }

    /// PLAY: a wide pill of the accent's gradient, its word in Segoe UI Black, spaced. While this
    /// folder's game runs (Clancy 1.8's END GAME) it ends it instead, after a question: a dark
    /// pill with a red rim and a stop square.
    fn play_button(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, rect: Rect) {
        let ending = !self.running.1.is_empty();
        let enabled = self.root.layer.is_some() && self.task.is_none();
        let resp = ui.interact(rect, ui.scope_id().with("play"), if enabled { Sense::click() } else { Sense::hover() });
        let hover = ctx.animate_bool_responsive(resp.id, resp.hovered() && enabled);
        if resp.hovered() && enabled && !ctx.data(|d| d.get_temp::<bool>(resp.id.with("was")).unwrap_or(false)) {
            self.hop(ctx);
        }
        ctx.data_mut(|d| d.insert_temp(resp.id.with("was"), resp.hovered()));
        let down = resp.is_pointer_button_down_on();
        let r = rect.height() / 2.0;
        glass::on(ui.painter(), |cv| {
            if enabled {
                glass::glow(cv, rect.center() + vec2(0.0, 8.0), rect.width() * 0.62, pal::ACCENT_B.gamma_multiply(0.16 + 0.10 * hover));
            }
            glass::button_face(cv, rect, r, !ending, enabled, hover, down);
        });
        if ending {
            ui.painter().rect_stroke(rect.shrink(1.0), CornerRadius::same((r - 1.0) as u8), Stroke::new(1.5, pal::BAD), StrokeKind::Inside);
        }
        let label = self.t(if ending { "end_game" } else { "play" }).to_uppercase();
        let mut job = egui::text::LayoutJob::default();
        let color = if !enabled {
            pal::DIM
        } else if ending {
            pal::TEXT
        } else {
            pal::ON_ACCENT
        };
        job.append(&label, 0.0, egui::TextFormat { font_id: look::black_font(22.0), color, extra_letter_spacing: 3.0, ..Default::default() });
        let g = ui.painter().layout_job(job);
        let tri = 14.0;
        let total = tri + 14.0 + g.size().x;
        let left = rect.center().x - total / 2.0;
        let cy = rect.center().y;
        if ending {
            ui.painter().rect_filled(Rect::from_center_size(pos2(left + tri / 2.0, cy), vec2(tri, tri)), CornerRadius::same(2), pal::BAD);
        } else {
            ui.painter().add(egui::Shape::convex_polygon(vec![pos2(left, cy - tri * 0.6), pos2(left + tri, cy), pos2(left, cy + tri * 0.6)], color, Stroke::NONE));
        }
        ui.painter().galley(pos2(left + tri + 14.0, cy - g.size().y / 2.0), g, color);
        if resp.has_focus() {
            ui.painter().rect_stroke(rect.expand(3.0), CornerRadius::same((r + 3.0) as u8), Stroke::new(1.5, pal::TEXT), StrokeKind::Outside);
        }
        if resp.on_hover_text(self.t(if ending { "end_game_tip" } else { "play_tip" })).clicked() {
            if ending {
                self.ask(self.t("m_end_game"), Kind::Question, Then::EndOnly(self.running.1.clone()));
            } else {
                self.play(ctx, 0);
            }
        }
    }

    /// The three doors: Saves, Performance, Settings.
    fn dock(&mut self, ui: &egui::Ui, rect: Rect) {
        let gap = 14.0;
        let w = ((rect.width() - 2.0 * gap) / 3.0).min(300.0);
        let total = w * 3.0 + gap * 2.0;
        let perf_sub = match self.last.as_ref().and_then(|l| l.fps_median) {
            Some(m) => fmt(self.t("d_perf_run"), &[&format!("{m:.0}")]),
            None => self.t("d_perf_sub").to_owned(),
        };
        let doors = [
            (Sheet::Saves, self.t("d_saves"), self.t("d_saves_sub").to_owned(), "Ctrl+1"),
            (Sheet::Perf, self.t("d_perf"), perf_sub, "Ctrl+2"),
            (Sheet::Settings, self.t("d_settings"), self.t("d_settings_sub").to_owned(), "Ctrl+3"),
        ];
        for (i, (sheet, title, sub, key)) in doors.into_iter().enumerate() {
            let r = Rect::from_min_size(pos2(rect.center().x - total / 2.0 + (w + gap) * i as f32, rect.top()), vec2(w, rect.height()));
            let resp = ui.interact(r, ui.scope_id().with(("door", i)), Sense::click());
            let hover = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
            let open = self.sheet == sheet;
            let lift = r.translate(vec2(0.0, -2.0 * hover));
            glass::on(ui.painter(), |cv| {
                glass::panel(cv, lift, 22.0, 0.055 + 0.03 * hover, 10.0 + 6.0 * hover);
                if open {
                    glass::rim(cv, lift, 22.0, 1.5, pal::LIME.gamma_multiply(0.8), pal::AQUA.gamma_multiply(0.3));
                }
            });
            let icon_c = pos2(lift.left() + 38.0, lift.center().y);
            glass::on(ui.painter(), |cv| {
                let disc = Rect::from_center_size(icon_c, vec2(42.0, 42.0));
                glass::gradient(cv, disc, 21.0, pal::ACCENT_A.gamma_multiply(0.20 + 0.10 * hover), pal::ACCENT_B.gamma_multiply(0.14 + 0.08 * hover), glass::Dir::Diagonal);
                glass::rim(cv, disc, 21.0, 1.0, glass::white(0.30), glass::white(0.04));
            });
            door_icon(ui, sheet, icon_c);
            let tx = lift.left() + 70.0;
            let text_w = lift.right() - 14.0 - tx;
            text_at(ui, pos2(tx, lift.center().y - 10.0), Align2::LEFT_CENTER, title, semi(15.0), pal::TEXT);
            let g = ui.painter().layout_no_wrap(sub, look::note_font(), pal::SUB);
            ui.painter().with_clip_rect(Rect::from_min_size(pos2(tx, lift.top()), vec2(text_w, lift.height()))).galley(pos2(tx, lift.center().y + 3.0), g, pal::SUB);
            let k = ui.painter().layout_no_wrap(key.to_owned(), look::small(), pal::DIM);
            if text_w > 150.0 {
                ui.painter().galley(pos2(lift.right() - 14.0 - k.size().x, lift.top() + 12.0), k, pal::DIM);
            }
            if resp.clicked() {
                self.sheet = if open { Sheet::None } else { sheet };
            }
        }
    }
}

/// The doors' marks, drawn: two saves stacked (Saves), a dial and its needle (Performance),
/// three sliders (Settings).
pub(super) fn door_icon(ui: &egui::Ui, sheet: Sheet, c: egui::Pos2) {
    let p = ui.painter();
    let s = Stroke::new(1.8, pal::TEXT);
    match sheet {
        Sheet::Saves => {
            p.rect_stroke(Rect::from_center_size(c + vec2(2.5, -2.5), vec2(14.0, 16.0)), CornerRadius::same(3), Stroke::new(1.5, pal::SUB), StrokeKind::Middle);
            let front = Rect::from_center_size(c + vec2(-2.0, 2.0), vec2(14.0, 16.0));
            p.rect_filled(front, CornerRadius::same(3), pal::SOLID_TOP);
            p.rect_stroke(front, CornerRadius::same(3), s, StrokeKind::Middle);
            p.line_segment([front.left_top() + vec2(4.0, 5.0), front.right_top() + vec2(-4.0, 5.0)], s);
        }
        Sheet::Perf => {
            let r = 9.0;
            let pts: Vec<egui::Pos2> = (0..=24).map(|i| c + vec2(0.0, 2.0) + egui::Vec2::angled(glass::sweep_angle(i as f32 / 24.0)) * r).collect();
            p.add(egui::Shape::line(pts, s));
            let a = glass::sweep_angle(0.7);
            p.line_segment([c + vec2(0.0, 2.0), c + vec2(0.0, 2.0) + egui::Vec2::angled(a) * (r - 2.0)], Stroke::new(2.0, pal::LIME));
            p.circle_filled(c + vec2(0.0, 2.0), 2.2, pal::TEXT);
        }
        _ => {
            for (k, x) in [(-5.0f32, -3.0f32), (0.0, 4.0), (5.0, -1.0)] {
                let y = c.y + k;
                p.line_segment([pos2(c.x - 9.0, y), pos2(c.x + 9.0, y)], Stroke::new(1.5, pal::SUB));
                p.circle_filled(pos2(c.x + x, y), 2.8, pal::TEXT);
            }
        }
    }
}
