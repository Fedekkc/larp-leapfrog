//! The panels that slide over the cockpit: Saves from the left, Performance from the right,
//! Settings from below. Each is one scrolling sheet of glass; its groups follow what the player
//! wants to do (keep my saves; see why it ran as it did and make it run better; set how it
//! looks, flows and plays), and between them they hold everything the launcher does.

use std::sync::mpsc::channel;

use eframe::egui::{self, Align, Align2, Color32, Rect, RichText, Sense, Stroke, pos2, vec2};

use super::look::{self, TITLE_H, button, group, notice, row, semi, status_row, text_row, toggle};
use super::{App, Check, Sheet, Then, Work};
use crate::glass::{self, pal};
use crate::paths::{self, GameExe, Kind};
use crate::texts::fmt;
use crate::{deps, fork, medicion, play, services, system, win_fx};

/// The Settings panel's sections: their text key and colour. Two columns where it is wide.
const SECTIONS: [(&str, Color32); 8] = [
    ("sec_screen", pal::AQUA),
    ("sec_smooth", pal::LIME),
    ("sec_detail", pal::AQUA),
    ("sec_pads", pal::LIME),
    ("sec_game", pal::AQUA),
    ("sec_tech", pal::WARN),
    ("sec_launcher", pal::LIME),
    // Clancy 1.8's Game options page: F10's options the rows above do not choose (`upstream18`).
    ("sec_options", pal::AQUA),
];
/// The Launcher section (the update note opens it).
pub const SECTION_LAUNCHER: usize = 6;
/// The Smoothness section (frame generation; the 8 GB note opens it).
pub const SECTION_SMOOTH: usize = 1;

/// How a panel comes in: fast, then slowing.
fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

impl App {
    /// The panels being shown or sliding away, over a veil on the cockpit (a click on it closes
    /// them).
    pub(super) fn sheets(&mut self, ctx: &egui::Context) {
        let screen = ctx.content_rect();
        let area = Rect::from_min_max(pos2(screen.left(), screen.top() + TITLE_H), screen.max);
        let kinds = [Sheet::Saves, Sheet::Perf, Sheet::Settings];
        let ts = kinds.map(|k| ctx.animate_bool_with_time(egui::Id::unique(("lf-sheet", k as u8)), self.sheet == k, 0.24));
        let veil = ts.iter().copied().fold(0.0, f32::max);
        if veil <= 0.0 {
            return;
        }
        egui::Area::new(egui::Id::unique("lf-veil")).order(egui::Order::Middle).fixed_pos(area.min).constrain(false).show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(area.size(), Sense::click());
            ui.painter().rect_filled(r, 0.0, glass::black(0.42 * veil));
            if resp.clicked() {
                self.sheet = Sheet::None;
            }
        });
        for (k, t) in kinds.into_iter().zip(ts) {
            if t <= 0.0 {
                continue;
            }
            let e = ease(t);
            let rect = match k {
                Sheet::Saves => {
                    let w = (area.width() * 0.62).min(520.0);
                    Rect::from_min_size(pos2(area.left() + 12.0 - (w + 30.0) * (1.0 - e), area.top() + 6.0), vec2(w, area.height() - 18.0))
                }
                Sheet::Perf => {
                    let w = (area.width() * 0.72).min(640.0);
                    Rect::from_min_size(pos2(area.right() - 12.0 - w + (w + 30.0) * (1.0 - e), area.top() + 6.0), vec2(w, area.height() - 18.0))
                }
                _ => {
                    let h = area.height() - 18.0;
                    Rect::from_min_size(pos2(area.left() + 12.0, area.top() + 6.0 + (h + 30.0) * (1.0 - e)), vec2(area.width() - 24.0, h))
                }
            };
            egui::Area::new(egui::Id::unique(("lf-sheet-area", k as u8))).order(egui::Order::Foreground).fixed_pos(rect.min).constrain(false).show(ctx, |ui| {
                ui.set_clip_rect(area);
                self.sheet_frame(ui, k, rect);
            });
        }
    }

    /// A panel: its glass, its title and close button, (Settings) its sections' chips, and its
    /// contents in a scrolling area.
    fn sheet_frame(&mut self, ui: &mut egui::Ui, k: Sheet, rect: Rect) {
        let (_, bg) = ui.allocate_exact_size(rect.size(), Sense::click_and_drag());
        let _ = bg;
        glass::on(ui.painter(), |cv| {
            glass::shadow(cv, rect, 24.0, 28.0);
            glass::gradient(cv, rect, 24.0, pal::SHEET, glass::mix(pal::SHEET, Color32::from_rgba_premultiplied(6, 14, 16, 252), 0.8), glass::Dir::Down);
            glass::gradient(cv, rect, 24.0, glass::white(0.035), glass::white(0.0), glass::Dir::Down);
            glass::rim(cv, rect, 24.0, 1.0, glass::white(0.26), glass::white(0.05));
        });
        let (title, sub) = match k {
            Sheet::Saves => (self.t("d_saves"), self.t("sh_saves_sub")),
            Sheet::Perf => (self.t("d_perf"), self.t("sh_perf_sub")),
            _ => (self.t("d_settings"), self.t("sh_settings_sub")),
        };
        let icon_c = pos2(rect.left() + 40.0, rect.top() + 38.0);
        glass::on(ui.painter(), |cv| {
            let disc = Rect::from_center_size(icon_c, vec2(40.0, 40.0));
            glass::gradient(cv, disc, 20.0, pal::ACCENT_A.gamma_multiply(0.24), pal::ACCENT_B.gamma_multiply(0.16), glass::Dir::Diagonal);
            glass::rim(cv, disc, 20.0, 1.0, glass::white(0.30), glass::white(0.04));
        });
        super::cockpit::door_icon(ui, k, icon_c);
        look::text_at(ui, pos2(rect.left() + 70.0, rect.top() + 28.0), Align2::LEFT_CENTER, title, look::black_font(20.0), pal::TEXT);
        let sub_g = ui.painter().layout_no_wrap(sub.to_owned(), look::note_font(), pal::SUB);
        ui.painter().with_clip_rect(Rect::from_min_max(rect.min, pos2(rect.right() - 60.0, rect.bottom()))).galley(pos2(rect.left() + 70.0, rect.top() + 42.0), sub_g, pal::SUB);
        // Close.
        let close = Rect::from_center_size(pos2(rect.right() - 34.0, rect.top() + 34.0), vec2(32.0, 32.0));
        let resp = ui.interact(close, ui.scope_id().with(("close", k as u8)), Sense::click()).on_hover_text(self.t("sh_close"));
        let hover = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
        glass::on(ui.painter(), |cv| {
            glass::gradient(cv, close, 16.0, glass::white(0.06 + 0.08 * hover), glass::white(0.03 + 0.05 * hover), glass::Dir::Down);
            glass::rim(cv, close, 16.0, 1.0, glass::white(0.22), glass::white(0.04));
        });
        let s = Stroke::new(1.5, pal::TEXT);
        let kc = close.center();
        ui.painter().line_segment([kc + vec2(-5.0, -5.0), kc + vec2(5.0, 5.0)], s);
        ui.painter().line_segment([kc + vec2(-5.0, 5.0), kc + vec2(5.0, -5.0)], s);
        if resp.clicked() {
            self.sheet = Sheet::None;
        }
        let mut top = rect.top() + 70.0;
        if k == Sheet::Settings {
            top = self.section_chips(ui, pos2(rect.left() + 24.0, top + 4.0), rect.right() - 24.0) + 6.0;
        }
        let body = Rect::from_min_max(pos2(rect.left() + 8.0, top), pos2(rect.right() - 8.0, rect.bottom() - 10.0));
        ui.painter().hline(body.x_range().shrink(16.0), top, Stroke::new(1.0, look::c::HAIRLINE));
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            egui::ScrollArea::vertical().id_salt(("lf-sheet-scroll", k as u8)).auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin { left: 16, right: 16, top: 0, bottom: 16 }).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match k {
                        Sheet::Saves => self.sheet_saves(ui),
                        Sheet::Perf => self.sheet_perf(ui),
                        _ => self.sheet_settings(ui),
                    }
                });
            });
        });
    }

    /// The Settings panel's sections as chips: a click scrolls to one. Their bottom.
    fn section_chips(&mut self, ui: &mut egui::Ui, at: egui::Pos2, right: f32) -> f32 {
        let mut x = at.x;
        let mut y = at.y;
        for (i, (key, tone)) in SECTIONS.iter().enumerate() {
            let g = ui.painter().layout_no_wrap(self.t(key).to_owned(), semi(12.5), pal::TEXT);
            let w = g.size().x + 34.0;
            if x + w > right && x > at.x {
                x = at.x;
                y += 36.0;
            }
            let r = Rect::from_min_size(pos2(x, y), vec2(w, 28.0));
            x += w + 8.0;
            let resp = ui.interact(r, ui.scope_id().with(("chip", i)), Sense::click());
            let hover = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
            glass::on(ui.painter(), |cv| {
                glass::gradient(cv, r, 14.0, glass::white(0.06 + 0.06 * hover), glass::white(0.03 + 0.04 * hover), glass::Dir::Down);
                glass::rim(cv, r, 14.0, 1.0, glass::white(0.20), glass::white(0.04));
            });
            ui.painter().circle_filled(pos2(r.left() + 14.0, r.center().y), 3.5, *tone);
            ui.painter().galley(pos2(r.left() + 24.0, r.center().y - g.size().y / 2.0), g, pal::TEXT);
            if resp.clicked() {
                self.jump = Some(i);
            }
        }
        y + 28.0
    }

    // ---- Saves ----

    fn sheet_saves(&mut self, ui: &mut egui::Ui) {
        // The game folder: a field and Browse, and what it holds.
        let mut dir = self.s.get("game_dir").to_owned();
        let mut browse = false;
        let state = match self.game_state() {
            GameExe::Ok => (pal::GOOD, self.t("game_ok").to_owned()),
            GameExe::Empty(n) => (pal::BAD, fmt(self.t("game_empty"), &[&paths::format_bytes(n)])),
            GameExe::Cloud => (pal::BAD, self.t("game_cloud").to_owned()),
            GameExe::Missing => (pal::BAD, if dir.trim().is_empty() { self.t("game_none") } else { self.t("game_wrong") }.to_owned()),
        };
        group(ui, self.t("grp_game"), pal::LIME, |ui| {
            ui.add_space(10.0);
            ui.label(RichText::new(self.t("game_folder")).font(semi(13.5)));
            ui.add(egui::Label::new(RichText::new(self.t("browse_desc")).font(look::note_font()).color(pal::SUB)).wrap());
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let bw = ui.fonts_mut(|f| f.layout_no_wrap(self.t("browse").to_owned(), semi(13.0), pal::TEXT).size().x) + 32.0;
                ui.add_sized(vec2(ui.available_width() - bw - 10.0, 32.0), egui::TextEdit::singleline(&mut dir).font(look::body()).align(Align2::LEFT_CENTER).margin(vec2(10.0, 6.0)));
                browse = button(ui, self.t("browse"), false, bw, 32.0).clicked();
            });
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(12.0, 22.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 4.0, state.0);
                ui.add(egui::Label::new(RichText::new(&state.1).font(look::note_font()).color(pal::SUB)).wrap());
            });
            ui.add_space(8.0);
        });
        if browse && self.folder_rx.is_none() {
            let (tx, rx) = channel();
            let (title, start) = (self.t("browse_desc"), dir.clone());
            std::thread::spawn(move || {
                let _ = tx.send(paths::pick_folder(title, &start, false));
            });
            self.folder_rx = Some((rx, "game_dir"));
        }
        self.s.set("game_dir", dir.trim_end_matches('\\'));
        let layer = self.root.layer.clone();
        let title = self.title_dir();
        let id = title.as_ref().and_then(|t| t.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let (mut backup, mut open, mut import) = (false, false, false);
        group(ui, self.t("grp_saves"), pal::AQUA, |ui| {
            row(ui, self.t("sv_backup"), &fmt(self.t("sv_backup_note"), &[&id]), title.is_some(), |ui| {
                backup = button(ui, self.t("b_backup"), true, 110.0, 32.0).clicked();
            });
            row(ui, self.t("t_saves"), self.t("t_saves_note"), layer.is_some(), |ui| {
                open = button(ui, self.t("b_open"), false, 110.0, 32.0).clicked();
            });
            // Clancy 1.8's Tools > Saves > Import: a backup or another install's saves put in
            // place of these, which are backed up first.
            row(ui, self.t("sv_import"), self.t("sv_import_note"), layer.is_some(), |ui| {
                import = button(ui, self.t("b_import"), false, 110.0, 32.0).clicked();
            });
            self.toggle_row(ui, "save_backup", "save_backup", "save_backup_note", true);
        });
        if backup {
            self.backup_now();
        }
        if import {
            self.pick_import();
        }
        if open && let Some(l) = &layer {
            let d = l.home.join("data");
            let _ = std::fs::create_dir_all(&d);
            paths::open(&d.display().to_string());
        }
        // The backups: this launcher's and by hand (beside saves), and the ones PLAY makes.
        let mut list: Vec<(String, std::path::PathBuf, String)> = Vec::new();
        if let Some(t) = &title {
            for (name, path, files) in fork::backups(t) {
                let kind = if name.ends_with("-antes-de-restaurar") {
                    self.t("sv_kind_before")
                } else if name.starts_with("saves_respaldo_") {
                    self.t("sv_kind_manual")
                } else {
                    self.t("sv_kind_other")
                };
                list.push((name, path, format!("{kind}  ·  {}", fmt(self.t("sv_files"), &[&files.to_string()]))));
            }
        }
        if let Some(l) = &layer
            && let Ok(rd) = std::fs::read_dir(l.home.join("backups"))
        {
            let mut auto: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.join("saves").is_dir()).collect();
            auto.sort();
            for p in auto.into_iter().rev() {
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                list.push((name, p.join("saves"), self.t("sv_auto").to_owned()));
            }
        }
        let mut restore: Option<(String, std::path::PathBuf)> = None;
        group(ui, self.t("sv_restore"), pal::LIME, |ui| {
            text_row(ui, self.t("sv_restore_note"), pal::SUB);
            if list.is_empty() {
                text_row(ui, self.t("sv_none"), pal::DIM);
            }
            for (name, path, what) in &list {
                row(ui, &backup_title(name), what, true, |ui| {
                    if button(ui, self.t("b_restore"), false, 100.0, 30.0).clicked() {
                        restore = Some((name.clone(), path.clone()));
                    }
                });
            }
        });
        if let Some((name, path)) = restore {
            self.ask_restore(&name, path);
        }
        // Saves of another install beside this one (looked for once, when the panel opens).
        if self.other_saves.is_none() {
            self.other_saves = Some(services::other_saves(&self.root));
        }
        if let Some(Some((folder, count, newest))) = self.other_saves.clone() {
            let mut copy = false;
            group(ui, self.t("sv_other"), pal::AQUA, |ui| {
                let note = fmt(self.t("sv_other_note"), &[&folder.display().to_string(), &count.to_string(), &paths::local_time(newest)]);
                row(ui, self.t("sv_other_title"), &note, true, |ui| {
                    copy = button(ui, self.t("b_copy_here"), false, 100.0, 32.0).clicked();
                });
            });
            if copy {
                self.import_saves(&folder);
            }
        }
    }

    // ---- Performance ----

    fn sheet_perf(&mut self, ui: &mut egui::Ui) {
        self.perf_last_run(ui);
        self.perf_medicion(ui);
        // The suggestion for this PC.
        let note = match &self.hw {
            Some(hw) => fmt(
                self.t("reco_note"),
                &[&hw.gpu, &format!("{:.0}", hw.vram_gb), &hw.screen_w.to_string(), &hw.screen_h.to_string(), &hw.hz.to_string(), &format!("{:.0}", hw.ram_gb)],
            ),
            None => self.t("reco_wait").to_owned(),
        };
        let mut reco = false;
        let has_hw = self.hw.is_some();
        group(ui, self.t("reco"), pal::LIME, |ui| {
            row(ui, self.t("p_reco_title"), &note, has_hw, |ui| reco = button(ui, self.t("b_reco"), true, 110.0, 32.0).clicked());
        });
        if reco {
            self.recommend(false, false);
        }
        // The card's memory: the fork's governor and the game's own texture choices.
        let has = self.root.layer.is_some();
        group(ui, self.t("grp_lf_mem"), pal::AQUA, |ui| {
            // [2.5.0] The fork's governor and far texture pressure are Clancy 1.9.0's own now
            // (streaming pressure on by default under 10 GB, the elastic pool): one note, no
            // switches (CLANCY_FORK_VRAM / CLANCY_FORK_PRESSURE are no-ops, FORK.md).
            row(ui, self.t("lf_pressure_up"), self.t("lf_pressure_up_note"), true, |_| {});
            // [2.6.0] The budget guard (`CLANCY_FORK_BUDGET_GUARD`, docs/GUARD.md): off by default.
            let guard = self.env_toggle_row(ui, "CLANCY_FORK_BUDGET_GUARD", "lf_guard", "lf_guard_note", has);
            self.env_choice_row(ui, "CLANCY_FORK_BUDGET_GUARD_MARGIN_MB", "lf_guard_margin", "lf_guard_margin_note", &["256", "384", "512"], has && guard);
            // [2.7.0] The purge (`CLANCY_FORK_PURGE`, docs/PURGE.md): off by default; its key and the automatic trigger.
            let purge = self.env_toggle_row(ui, "CLANCY_FORK_PURGE", "lf_purge", "lf_purge_note", has);
            self.env_choice_row(ui, "CLANCY_FORK_PURGE_KEY", "lf_purge_key", "lf_purge_key_note", &["ctrl+f12", "ctrl+f11", "alt+f12", "pause"], has && purge);
            self.env_toggle_row(ui, "CLANCY_FORK_PURGE_AUTO", "lf_purge_auto", "lf_purge_auto_note", has && purge);
            self.picker_row(ui, "texture_detail", "texture", "texture_note", true);
            self.picker_row(ui, "stream_budget", "budget", "budget_note", true);
            self.picker_row(ui, "texture_upgrades", "upgrades", "upgrades_note", true);
        });
        self.perf_experimental(ui);
        self.perf_parts(ui);
        self.perf_mods(ui);
        self.perf_upkeep(ui);
    }

    /// [medicion] The profiles for 8 GB cards (applied together, undone from their backup), the
    /// 10-minute benchmark and where its logs go (`medicion.rs`, docs/LEAD_MEDICION.md).
    fn perf_medicion(&mut self, ui: &mut egui::Ui) {
        let has = self.root.layer.is_some();
        let ini = self.root.ini();
        let backup = medicion::backup_path(&ini);
        let now = medicion::current(&self.s);
        let values: Vec<String> = medicion::PROFILES.iter().map(|p| p.id.to_owned()).collect();
        let labels: Vec<String> = medicion::PROFILES.iter().map(|p| self.t(&format!("mz_p_{}", p.id)).to_owned()).collect();
        let mut cur = now.unwrap_or("").to_owned();
        let (mut picked, mut undo, mut bench, mut folder) = (false, false, false, false);
        let state = match now {
            Some(id) => fmt(self.t("mz_now"), &[self.t(&format!("mz_p_{id}"))]),
            None => self.t("mz_now_custom").to_owned(),
        };
        let note = format!("{}\n{state}", self.t(&format!("mz_note_{}", if cur.is_empty() { "custom" } else { cur.as_str() })));
        group(ui, self.t("mz_group"), pal::LIME, |ui| {
            look::row_under(ui, self.t("mz_profile"), &note, true, |ui| {
                picked = look::segmented(ui, "mz-profile", &values, &labels, &mut cur);
            });
            let has_backup = backup.is_file();
            row(ui, self.t("mz_undo"), self.t(if has_backup { "mz_undo_note" } else { "mz_undo_none" }), has_backup, |ui| {
                undo = button(ui, self.t("mz_b_undo"), false, 100.0, 32.0).clicked();
            });
            row(ui, self.t("mz_bench"), self.t("mz_bench_note"), has, |ui| {
                bench = button(ui, self.t("mz_b_bench"), true, 140.0, 32.0).clicked();
            });
            self.toggle_row(ui, "lf_bench_camera", "mz_camera", "mz_camera_note", has);
            row(ui, self.t("mz_report"), self.t("mz_report_note"), has, |ui| {
                folder = button(ui, self.t("mz_b_folder"), false, 100.0, 32.0).clicked();
            });
        });
        if picked && Some(cur.as_str()) != now {
            match medicion::apply(&mut self.s, &cur, &backup) {
                Ok(changed) => {
                    let lines: Vec<String> = changed.iter().map(|(k, a, b)| format!("{k}: {a}  ->  {b}")).collect();
                    let name = self.t(&format!("mz_p_{cur}"));
                    self.say(fmt(self.t("mz_applied"), &[name, &lines.join("\n"), &backup.display().to_string()]), Kind::Info);
                }
                Err(e) => self.say(fmt(self.t("mz_not_applied"), &[&backup.display().to_string(), &e.to_string()]), Kind::Warning),
            }
        }
        if undo {
            match medicion::undo(&mut self.s, &backup) {
                Ok(true) => self.say(self.t("mz_undone"), Kind::Info),
                Ok(false) => {}
                Err(e) => self.say(fmt(self.t("mz_not_applied"), &[&backup.display().to_string(), &e.to_string()]), Kind::Warning),
            }
        }
        if folder && let Some(l) = &self.root.layer {
            let d = l.home.join("logs").join("bench");
            let _ = std::fs::create_dir_all(&d);
            paths::open(&d.display().to_string());
        }
        if bench {
            self.bench_at = Some(std::time::Instant::now());
            self.sheet = Sheet::None;
            let ctx = ui.ctx().clone();
            self.play(&ctx, 0);
        }
    }

    /// The last game, line by line, and the logs.
    fn perf_last_run(&mut self, ui: &mut egui::Ui) {
        let crash = services::last_crash(self.root.layer.as_ref());
        let (mut logs, mut zip, mut report) = (false, false, false);
        let mut facts: Vec<(Color32, String)> = Vec::new();
        match &self.last {
            Some(l) if l.has_frames() || l.removed.is_some() => {
                if let Some(at) = self.last_at.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()) {
                    facts.push((pal::SUB, fmt(self.t("p_when"), &[&paths::local_time(at.as_secs() as i64), &format!("{:.0}", l.minutes)])));
                }
                match (l.fps_median, l.fps_p10) {
                    (Some(m), Some(p)) => facts.push((pal::AQUA, fmt(self.t("p_fps"), &[&self.num(&format!("{m:.1}")), &self.num(&format!("{p:.1}")), &l.world_lines.to_string(), &l.other_lines.to_string()]))),
                    _ => facts.push((pal::DIM, self.t("g_fps_menus").to_owned())),
                }
                if let Some(ms) = l.gpu_ms {
                    facts.push((pal::AQUA, fmt(self.t("p_gpu"), &[&self.num(&format!("{ms:.1}"))])));
                }
                // [medicion] Corrected by scene: the standard fps and the run's trend.
                if let Some(std) = l.fps_std {
                    let trend = match (l.drop_pct, l.trend_pct_h) {
                        (Some(d), Some(h)) => fmt(
                            self.t(if l.drop_15 { "mz_trend_15" } else { "mz_trend_half" }),
                            &[&self.num(&format!("{d:+.0}")), &self.num(&format!("{h:+.0}")), &self.num(&format!("{:.1}", l.fps_first.unwrap_or(0.0))), &self.num(&format!("{:.1}", l.fps_last.unwrap_or(0.0)))],
                        ),
                        _ => self.t("mz_trend_short").to_owned(),
                    };
                    let tone = if l.drop_pct.is_some_and(|d| d <= -10.0) { pal::WARN } else { pal::AQUA };
                    facts.push((tone, fmt(self.t("mz_p_std"), &[&self.num(&format!("{std:.1}")), &trend])));
                }
                if let (Some(peak), Some(med), Some(b)) = (l.vram_peak_mb, l.vram_median_mb, l.vram_budget_mb) {
                    let over = l.vram_over_pct.unwrap_or(0.0);
                    let tone = if over >= 5.0 { pal::WARN } else { pal::LIME };
                    facts.push((tone, fmt(self.t("p_vram"), &[&peak.to_string(), &med.to_string(), &b.to_string(), &format!("{over:.0}")])));
                }
                if let Some(over) = l.over_mb {
                    let ends = match (l.over_first, l.over_last) {
                        (Some(a), Some(b)) => fmt(self.t("mz_over_ends"), &[&format!("{a:+.0}"), &format!("{b:+.0}")]),
                        _ => String::new(),
                    };
                    let tone = if over > 0.0 { pal::WARN } else { pal::LIME };
                    facts.push((tone, fmt(self.t("mz_p_over"), &[&format!("{over:+.0}"), &ends, &format!("{:.0}", l.shared_mb.unwrap_or(0.0))])));
                }
                let fg = match (l.fg_ratio, l.fsr_pictures, &l.fg_mode) {
                    (Some(r), _, m) => fmt(self.t("p_fg_xess"), &[&self.num(&format!("{r:.2}")), &l.xess_generating.to_string(), &l.xess_windows.to_string(), m.as_deref().unwrap_or("XeSS")]),
                    (None, Some(p), m) => fmt(self.t("p_fg_fsr"), &[&format!("{p:.0}"), m.as_deref().unwrap_or("FSR")]),
                    (None, None, Some(m)) => fmt(self.t("p_fg_none"), &[m]),
                    _ => self.t("p_fg_off").to_owned(),
                };
                facts.push((pal::LIME, fg));
                match &l.removed {
                    Some(line) => facts.push((pal::BAD, fmt(self.t("p_removed"), &[&l.removed_lines.to_string(), line]))),
                    None => facts.push((pal::GOOD, self.t("p_no_removed").to_owned())),
                }
            }
            _ => facts.push((pal::DIM, self.t("p_no_log").to_owned())),
        }
        let has = self.root.layer.is_some();
        group(ui, self.t("p_last"), pal::AQUA, |ui| {
            for (tone, f) in &facts {
                if ui.cursor().top() > ui.max_rect().top() + 1.0 {
                    let y = ui.cursor().top();
                    ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0, look::c::HAIRLINE));
                }
                ui.add_space(8.0);
                ui.horizontal_top(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(12.0, 18.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 3.5, *tone);
                    ui.add(egui::Label::new(RichText::new(f).font(look::note_font()).color(pal::TEXT)).wrap());
                });
                ui.add_space(8.0);
            }
            ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), Stroke::new(1.0, look::c::HAIRLINE));
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(has, |ui| {
                    logs = button(ui, self.t("p_b_logs"), false, 100.0, 32.0).on_hover_text(self.t("t_logs_note")).clicked();
                    zip = button(ui, self.t("b_zip"), false, 100.0, 32.0).on_hover_text(self.t("t_zip_note")).clicked();
                    if crash.is_some() {
                        report = button(ui, self.t("p_b_report"), false, 100.0, 32.0).clicked();
                    }
                });
            });
            ui.add_space(10.0);
        });
        let Some(l) = self.root.layer.clone() else { return };
        if logs {
            let d = l.home.join("logs");
            let _ = std::fs::create_dir_all(&d);
            paths::open(&d.display().to_string());
        }
        if zip && services::log_zip(&l).is_none() {
            self.say(self.t("m_no_zip"), Kind::Warning);
        }
        if report && let Some(c) = crash {
            let when = paths::local_time(c.when);
            self.report(&c, &when);
        }
    }

    /// The fork's experimental switches, with their warnings; whether `clancy.exe` is the fork's;
    /// the fork's file.
    fn perf_experimental(&mut self, ui: &mut egui::Ui) {
        let layer = self.root.layer.clone();
        let has = layer.is_some();
        let (dot, state) = match (has, self.fork_exe) {
            (false, _) => (pal::BAD, self.t("m_no_layer")),
            (true, Some(true)) => (pal::GOOD, self.t("lf_exe_fork")),
            (true, Some(false)) => (pal::WARN, self.t("lf_exe_not")),
            (true, None) => (pal::SUB, self.t("lf_exe_wait")),
        };
        let (mut show, mut reset) = (false, false);
        let test = layer.as_ref().and_then(|l| fork::test_stretch(&l.bin));
        let (mut test_go, mut test_next, mut test_end) = (false, false, false);
        group(ui, self.t("p_experimental"), pal::WARN, |ui| {
            text_row(ui, self.t("lf_intro"), pal::SUB);
            status_row(ui, dot, self.t("lf_exe"), state, "", None, 150.0);
            self.adopt_rows(ui);
            notice(ui, self.t("lf_overlap_warn"), pal::BAD);
            ui.add_space(4.0);
            let overlap = self.env_toggle_row(ui, "CLANCY_FORK_OVERLAP", "lf_overlap", "lf_overlap_note", has);
            self.env_choice_row(ui, "CLANCY_FORK_OVERLAP_MAX", "lf_overlap_max", "lf_overlap_max_note", &["1", "2", "3", "4"], has && overlap);
            notice(ui, self.t("lf_adv_warn"), pal::WARN);
            ui.add_space(4.0);
            self.env_toggle_row(ui, "CLANCY_FORK_FG_PACE", "lf_fg_pace", "lf_fg_pace_note", has);
            self.env_toggle_row(ui, "CLANCY_FORK_SWAP_NATIVE", "lf_swap_native", "lf_swap_native_note", has);
            self.env_toggle_row(ui, "CLANCY_FORK_TEARING", "lf_tearing", "lf_tearing_note", has);
            // [2.3.0] The four leads' switches (FORK.md), all off by default.
            notice(ui, self.t("lf_23_warn"), pal::WARN);
            ui.add_space(4.0);
            self.env_toggle_row(ui, "CLANCY_FORK_SESSION_PROBE", "lf_probe", "lf_probe_note", has);
            self.env_choice_row(ui, "CLANCY_FORK_PAUSE_CAP", "lf_pause_cap", "lf_pause_cap_note", &["0", "30", "45", "60"], has);
            self.env_choice_row(ui, "CLANCY_FORK_TILES_PRIO", "lf_tiles_prio", "lf_tiles_prio_note", &["low", "normal", "elevated", "high"], has);
            self.env_toggle_row(ui, "CLANCY_FORK_STREAM_COLD", "lf_stream_cold", "lf_stream_cold_note", has);
            self.env_toggle_row(ui, "CLANCY_FORK_SHADER_OPT", "lf_shader_opt", "lf_shader_opt_note", has);
            self.env_value_toggle_row(ui, "CLANCY_FORK_REPLACE", fork::REPLACE_HASH, "lf_replace", "lf_replace_note", has);
            // [2.4.0] H1 (docs/H1.md): the copies of title memory and the card's heaps, all as upstream by default.
            notice(ui, self.t("lf_24_warn"), pal::WARN);
            ui.add_space(4.0);
            self.env_choice_row(ui, "CLANCY_FORK_PLACE_LIMIT", "lf_place_limit", "lf_place_limit_note", &["80", "target", "off"], has);
            self.env_toggle_row(ui, "CLANCY_FORK_PROMOTE", "lf_promote", "lf_promote_note", has);
            self.env_toggle_row(ui, "CLANCY_FORK_HEAP_NOT_ZEROED", "lf_heap_nz", "lf_heap_nz_note", has);
            let test_note = match test {
                None => self.t("lf_test_note").to_owned(),
                Some(1) => self.t("lf_test_on1").to_owned(),
                Some(_) => self.t("lf_test_on2").to_owned(),
            };
            row(ui, self.t("lf_test"), &test_note, has, |ui| match test {
                None => test_go = button(ui, self.t("b_lf_test"), true, 140.0, 30.0).clicked(),
                Some(n) => {
                    test_end = button(ui, self.t("b_lf_test_end"), false, 100.0, 30.0).clicked();
                    if n == 1 {
                        test_next = button(ui, self.t("b_lf_test2"), true, 100.0, 30.0).clicked();
                    }
                }
            });
            if let Some(l) = &layer {
                let path = l.bin.join(fork::ENV_FILE);
                let note = if self.fork_env.exists { path.display().to_string() } else { self.t("lf_file_none").to_owned() };
                row(ui, self.t("lf_file"), &note, true, |ui| show = button(ui, self.t("b_show_file"), false, 100.0, 30.0).clicked());
                row(ui, self.t("lf_reset"), self.t("lf_reset_note"), true, |ui| reset = button(ui, self.t("b_lf_reset"), false, 100.0, 30.0).clicked());
            }
        });
        let Some(l) = layer else { return };
        if show {
            let path = l.bin.join(fork::ENV_FILE);
            if path.is_file() {
                paths::show_in_folder(&path);
            } else {
                paths::open(&l.bin.display().to_string());
            }
        }
        if reset {
            for (k, v) in fork::SWITCHES {
                self.fork_env.set(k, v);
            }
            self.save_env();
        }
        // [2.3.0] The test game (docs/PLAN_PRUEBA_2.3.0.md): its switches only take effect at the game's start.
        if (test_go || test_next || test_end) && paths::game_running() {
            self.say(self.t("m_close_game"), Kind::Warning);
            return;
        }
        let backup = l.bin.join(fork::TEST_BACKUP).display().to_string();
        // The stretch that ended: its play.log kept (the next game writes over it).
        if (test_next || test_end) && let Some(n) = test {
            let logs = l.home.join("logs");
            let _ = std::fs::copy(logs.join("play.log"), logs.join(format!("prueba-2.3.0-tramo{n}.log")));
        }
        if test_go || test_next {
            let tramo = if test_next { 2 } else { 1 };
            match fork::test_apply(&l.bin, tramo, self.s.get("extra")) {
                Ok(extra) => {
                    self.s.set("extra", extra);
                    self.fork_env = fork::ForkEnv::load(&l.bin.join(fork::ENV_FILE));
                    self.say(fmt(self.t("m_lf_test_on"), &[&tramo.to_string(), &backup]), Kind::Info);
                }
                Err(e) => self.say(fmt(self.t("m_lf_write"), &[&backup, &e.to_string()]), Kind::Warning),
            }
        }
        if test_end {
            match fork::test_end(&l.bin) {
                Ok(Some(extra)) => {
                    self.s.set("extra", extra);
                    self.fork_env = fork::ForkEnv::load(&l.bin.join(fork::ENV_FILE));
                    self.say(self.t("m_lf_test_off"), Kind::Info);
                }
                Ok(None) => {}
                Err(e) => self.say(fmt(self.t("m_lf_write"), &[&backup, &e.to_string()]), Kind::Warning),
            }
        }
    }

    /// What the game needs beside it: the layer, the DLLs (each fetched from its source and
    /// checked), Resizable BAR, the driver, the game, the cache.
    fn perf_parts(&mut self, ui: &mut egui::Ui) {
        let layer = self.root.layer.clone();
        let l = layer.as_ref();
        if self.cache_mb.is_none()
            && let Some(layer) = l
        {
            self.cache_mb = Some(paths::folder_mb(&paths::cache_dir(&layer.home, self.s.get("cache_dir"))));
        }
        let found = self.t("found").to_owned();
        let mut rows: Vec<(&str, Color32, String, String, Option<deps::Set>)> = Vec::new();
        match l {
            Some(layer) => rows.push(("st_layer", pal::GOOD, found.clone(), layer.exe.display().to_string(), None)),
            None => rows.push(("st_layer", pal::BAD, self.t("not_found").to_owned(), String::new(), None)),
        }
        // Clancy 1.9: a card that cannot run the game, or whose name another program replaced.
        if let Some((bad, note)) = self.gpu_note() {
            let short = if bad { self.t("gpu_unsupported") } else { self.t("gpu_spoofed") };
            rows.push(("st_gpu", if bad { pal::BAD } else { pal::WARN }, short.to_owned(), note, None));
        }
        let dll = |has: bool, key: &'static str, dir: &str, missing: &str, warn: Color32, set: deps::Set, rows: &mut Vec<_>| {
            if has {
                rows.push((key, pal::GOOD, found.clone(), l.map(|l| l.bin.join(dir).display().to_string()).unwrap_or_default(), None));
            } else {
                rows.push((key, warn, missing.to_owned(), String::new(), Some(set)));
            }
        };
        dll(play::has_agility(l), "st_agility", "D3D12", self.t("agility_missing"), pal::BAD, deps::Set::Agility, &mut rows);
        dll(play::has_fsr(l), "st_fsr", "fsr", self.t("fsr_missing"), pal::WARN, deps::Set::Fsr, &mut rows);
        if self.has_nvidia {
            // Clancy 1.9: a folder from before has the upscaler but not Ray Reconstruction's file.
            let missing = if play::has_dlss(l) { self.t("dlss_no_rr") } else { self.t("dlss_missing") };
            dll(play::has_dlss_all(l), "st_dlss", "dlss", missing, pal::WARN, deps::Set::Dlss, &mut rows);
        }
        dll(play::has_xess(l), "st_xess", "xess", self.t("xess_missing"), pal::WARN, deps::Set::Xess, &mut rows);
        if self.has_nvidia {
            dll(play::has_streamline(l), "st_streamline", "streamline", self.t("streamline_missing"), pal::WARN, deps::Set::Streamline, &mut rows);
        }
        if self.s.on("sdl_pads") {
            dll(play::has_sdl(l), "st_sdl", "sdl", self.t("sdl_missing"), pal::WARN, deps::Set::Sdl, &mut rows);
        }
        // Resizable BAR: off in use but on in the card (or unknown) is this Windows or driver,
        // not the BIOS (1.7.5).
        match self.hw.as_ref().map(|h| (h.rebar, h.bar)) {
            Some((Some(true), _)) => rows.push(("st_rebar", pal::GOOD, self.t("rebar_on").to_owned(), self.t("rebar_tip").to_owned(), None)),
            Some((Some(false), Some(false))) => rows.push(("st_rebar", pal::WARN, self.t("rebar_off").to_owned(), self.t("rebar_tip").to_owned(), None)),
            Some((Some(false), _)) => rows.push(("st_rebar", pal::WARN, self.t("rebar_unused").to_owned(), self.t("rebar_unused_tip").to_owned(), None)),
            _ => {}
        }
        let driver = self.hw.as_ref().and_then(|h| h.driver.clone());
        if let Some(d) = &driver {
            let old = d.age_days() > system::DRIVER_OLD_DAYS;
            let text = fmt(self.t(if old { "drv_state_old" } else { "drv_state" }), &[&d.month_year(), &d.version]);
            rows.push(("st_driver", if old { pal::WARN } else { pal::GOOD }, text, d.page.to_owned(), None));
        }
        let game = match self.game_state() {
            GameExe::Ok => (pal::GOOD, self.t("game_ok").to_owned()),
            GameExe::Empty(n) => (pal::BAD, fmt(self.t("game_empty"), &[&paths::format_bytes(n)])),
            GameExe::Cloud => (pal::BAD, self.t("game_cloud").to_owned()),
            GameExe::Missing => (pal::BAD, if self.s.get("game_dir").trim().is_empty() { self.t("game_none") } else { self.t("game_wrong") }.to_owned()),
        };
        rows.push(("st_game", game.0, game.1, self.s.get("game_dir").to_owned(), None));
        match (l, self.cache_mb) {
            (Some(layer), Some(mb)) => rows.push((
                "st_cache",
                pal::GOOD,
                if mb == 0 { self.t("cache_empty").to_owned() } else { fmt(self.t("cache_mb"), &[&mb.to_string()]) },
                paths::cache_dir(&layer.home, self.s.get("cache_dir")).display().to_string(),
                None,
            )),
            _ => rows.push(("st_cache", pal::BAD, "-".to_owned(), String::new(), None)),
        }
        let busy = self.task.is_some();
        let can = !busy && l.is_some();
        let mut get: Option<deps::Set> = None;
        let (mut drv_open, mut drv_dismiss) = (false, false);
        group(ui, self.t("p_parts"), pal::LIME, |ui| {
            text_row(ui, self.t("p_parts_note"), pal::SUB);
            let name_w = rows.iter().map(|r| ui.fonts_mut(|f| f.layout_no_wrap(self.t(r.0).to_owned(), semi(13.0), pal::TEXT).size().x)).fold(0.0, f32::max) + 20.0;
            for (key, dot, value, tip, set) in &rows {
                let action = set.map(|_| (self.t("get_it"), can));
                let tip = match set {
                    Some(s) => format!("{}\n{}", self.t("get_it_tip"), page_of(*s)),
                    None => tip.clone(),
                };
                if status_row(ui, *dot, self.t(key), value, &tip, action, name_w) {
                    get = *set;
                }
            }
            if let Some(d) = &driver
                && d.age_days() > system::DRIVER_OLD_DAYS
                && self.s.get("driver_dismissed") != d.version
            {
                let note = fmt(self.t("drv_old_note"), &[&d.month_year(), &d.version]);
                row(ui, self.t("drv_old"), &note, true, |ui| {
                    drv_dismiss = button(ui, self.t("b_driver_dismiss"), false, 90.0, 30.0).clicked();
                    drv_open = button(ui, self.t("b_driver"), false, 90.0, 30.0).clicked();
                });
            }
        });
        if let Some(task) = &self.task
            && let Work::Deps(_) = task.work
        {
            let p = task.progress.lock().map(|p| p.clone()).unwrap_or_default();
            notice(ui, &format!("… {p}"), pal::AQUA);
        }
        if let Some(set) = get {
            self.start_task(Work::Deps(vec![set]));
        }
        if let Some(d) = driver {
            if drv_open {
                paths::open(d.page);
            }
            if drv_dismiss {
                self.s.set("driver_dismissed", d.version.as_str());
            }
        }
    }

    /// Memory, NVIDIA's shader heap, the cache, the in-game counters.
    fn perf_upkeep(&mut self, ui: &mut egui::Ui) {
        let layer = self.root.layer.clone();
        let (mut vm, mut heap, mut cache) = (false, false, false);
        let heap_mb = if self.has_nvidia { layer.as_ref().and_then(services::nv_heap_mb) } else { None };
        group(ui, self.t("p_upkeep"), pal::AQUA, |ui| {
            self.toggle_row(ui, "memory_check", "mem_check", "mem_check_note", true);
            row(ui, self.t("p_vm"), self.t("p_vm_note"), true, |ui| vm = button(ui, self.t("b_open"), false, 100.0, 30.0).clicked());
            if self.has_nvidia {
                let note = match heap_mb {
                    Some(mb) => fmt(self.t("p_nv_heap_note"), &[&mb.to_string()]),
                    None => self.t("p_nv_heap_unknown").to_owned(),
                };
                row(ui, self.t("p_nv_heap"), &note, layer.is_some(), |ui| heap = button(ui, self.t("b_show_file"), false, 100.0, 30.0).clicked());
            }
            row(ui, self.t("t_cache"), self.t("t_cache_note"), layer.is_some(), |ui| cache = button(ui, self.t("b_clear"), false, 100.0, 30.0).clicked());
            self.cache_sizes_rows(ui);
            self.prepare_row(ui);
            self.tdr_row(ui);
            self.toggle_row(ui, "perf_panel", "perf", "perf_note", true);
            self.toggle_row(ui, "metrics", "metrics", "metrics_note", true);
            self.cache_folder_row(ui);
        });
        if vm {
            self.run(Then::VirtualMemory, &ui.ctx().clone());
        }
        if heap {
            let cmd = self.root.dir.join("nvidia-shader-heap.cmd");
            if cmd.is_file() {
                paths::show_in_folder(&cmd);
            } else {
                paths::open(&self.root.dir.display().to_string());
            }
        }
        if cache && let Some(l) = layer {
            if paths::game_running() {
                self.say(self.t("m_close_game"), Kind::Warning);
            } else {
                let dir = paths::cache_dir(&l.home, self.s.get("cache_dir"));
                let ask = fmt(self.t("m_clear"), &[&paths::folder_mb(&dir).to_string()]);
                self.ask(ask, Kind::Question, Then::ClearCache(dir));
            }
        }
    }

    // ---- Settings ----

    fn sheet_settings(&mut self, ui: &mut egui::Ui) {
        let wide = ui.available_width() >= 860.0;
        if wide {
            let w = (ui.available_width() - 24.0) / 2.0;
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(w, 0.0), egui::Layout::top_down(Align::Min), |ui| {
                    ui.set_width(w);
                    for i in [0, 1, 2] {
                        self.section(ui, i);
                    }
                });
                ui.add_space(24.0);
                ui.allocate_ui_with_layout(vec2(w, 0.0), egui::Layout::top_down(Align::Min), |ui| {
                    ui.set_width(w);
                    for i in [3, 4, 5, 6] {
                        self.section(ui, i);
                    }
                });
            });
            self.section(ui, 7);
        } else {
            for i in 0..SECTIONS.len() {
                self.section(ui, i);
            }
        }
    }

    /// A section of Settings, scrolled to when its chip was clicked.
    fn section(&mut self, ui: &mut egui::Ui, i: usize) {
        let top = ui.cursor().top();
        if self.jump == Some(i) {
            ui.scroll_to_rect(Rect::from_min_size(pos2(ui.max_rect().left(), top), vec2(10.0, 40.0)), Some(Align::TOP));
            self.jump = None;
        }
        match i {
            0 => self.set_screen(ui),
            1 => self.set_smooth(ui),
            2 => self.set_detail(ui),
            3 => self.set_pads(ui),
            4 => self.set_game(ui),
            5 => self.set_tech(ui),
            6 => self.set_launcher(ui),
            _ => {
                let (name, tone) = SECTIONS[7];
                self.set_options(ui, self.t(name), tone);
            }
        }
    }

    fn set_screen(&mut self, ui: &mut egui::Ui) {
        let (name, tone) = SECTIONS[0];
        let monitors = system::displays().len() > 1 || self.s.get("monitor") != "primary";
        let lang = self.lang;
        group(ui, self.t(name), tone, |ui| {
            self.segmented_row(ui, "window_mode", "window", "window_note", true);
            if monitors {
                self.picker_row(ui, "monitor", "monitor", "monitor_note", true);
            }
            self.picker_row(ui, "resolution", "resolution", "resolution_note", true);
            self.toggle_row(ui, "screen_size", "screen", "screen_note", true);
            self.toggle_row(ui, "hdr", "hdr", "hdr_note", true);
            let mut tenths = (self.s.get("exposure").parse::<f64>().unwrap_or(0.0) * 10.0).round() as i32;
            row(ui, self.t("exposure"), self.t("exposure_note"), true, |ui| {
                let v = f64::from(tenths) / 10.0;
                let mut shown = if tenths == 0 { "0.0".to_owned() } else { format!("{v:+.1}") };
                if lang.decimal_comma() {
                    shown = shown.replace('.', ",");
                }
                let r = ui.add_sized(vec2(150.0, 30.0), egui::Slider::new(&mut tenths, -20..=20).show_value(false).handle_shape(egui::style::HandleShape::Circle).trailing_fill(true));
                if r.double_clicked() {
                    tenths = 0;
                }
                ui.label(RichText::new(shown).font(semi(13.0)));
            });
            let v = f64::from(tenths) / 10.0;
            self.s.set("exposure", if tenths == 0 { "0".to_owned() } else { format!("{v:.1}") });
        });
        notice(ui, self.t("live_note"), pal::AQUA);
    }

    fn set_smooth(&mut self, ui: &mut egui::Ui) {
        let (name, tone) = SECTIONS[1];
        let fsr = play::has_fsr(self.root.layer.as_ref());
        let mut rate = play::frame_rate(self.s.get("frame_rate"));
        group(ui, self.t(name), tone, |ui| {
            row(ui, self.t("rate"), self.t("rate_note"), true, |ui| {
                for (v, label) in [(60, "60"), (30, "30")] {
                    if button(ui, label, rate == v, 44.0, 30.0).clicked() {
                        rate = v;
                    }
                }
                ui.add_sized(vec2(84.0, 30.0), egui::DragValue::new(&mut rate).range(play::RATE_RANGE).speed(0.25).suffix(" FPS"));
            });
            let rate = rate.clamp(*play::RATE_RANGE.start(), *play::RATE_RANGE.end());
            self.s.set("frame_rate", rate.to_string());
            self.toggle_row(ui, "vsync", "vsync", "vsync_note", true);
            self.toggle_row(ui, "even_pacing", "pacing", "pacing_note", true);
            // The upscaler: three presets, then the list.
            let presets = [("pre_fps", "fsr performance"), ("pre_balanced", "fsr quality"), ("pre_best", "fsr native")];
            let mut cur = presets
                .iter()
                .find(|(_, v)| self.s.get("upscaler") == *v && self.s.get("fsr_version") == "newest" && self.s.get("sharpening") == "default")
                .map_or(String::new(), |(_, v)| (*v).to_owned());
            let values: Vec<String> = presets.iter().map(|p| p.1.to_owned()).collect();
            let labels: Vec<String> = presets.iter().map(|p| self.t(p.0).to_owned()).collect();
            let mut picked = false;
            look::row_under(ui, self.t("presets"), &fmt(self.t("pre_tip"), &[self.t("v_fsr_quality")]), fsr, |ui| {
                picked = look::segmented(ui, "presets", &values, &labels, &mut cur);
            });
            if picked {
                self.s.set("upscaler", cur.as_str());
                self.s.set("fsr_version", "newest");
                self.s.set("sharpening", "default");
            }
            self.picker_row(ui, "upscaler", "upscaler", "upscaler_note", true);
            let uses_fsr = fsr && self.s.get("upscaler") != "game taa";
            self.picker_row(ui, "fsr_version", "fsr_version", "fsr_version_note", uses_fsr);
            self.dlss_version_row(ui);
            self.picker_row(ui, "sharpening", "sharpening", "sharpening_note", uses_fsr);
            self.picker_row(ui, "frame_generation", "framegen", "framegen_note", uses_fsr);
            if self.has_nvidia {
                let usable = play::streamline_usable(&self.s, self.root.layer.as_ref());
                self.picker_row(ui, "fg_backend", "fg_backend", "fg_backend_note", usable);
            }
        });
        let up = self.s.get("upscaler");
        if !fsr {
            notice(ui, self.t("no_fsr"), pal::WARN);
        } else if up.ends_with(" native") && self.s.get("console") == "series-s" {
            notice(ui, self.t("native_series_s"), pal::WARN);
        } else if !up.ends_with(" native") && up != "game taa" {
            notice(ui, self.t("upscaling_note"), pal::AQUA);
        }
        // Clancy 1.8.4: frame generation on a card of 8 GB or less.
        if self.fg_on_small_card() {
            notice(ui, self.t("fg_small_card"), pal::WARN);
        }
    }

    fn set_detail(&mut self, ui: &mut egui::Ui) {
        let (name, tone) = SECTIONS[2];
        group(ui, self.t(name), tone, |ui| {
            self.toggle_row(ui, "quality_ultra", "ultra", "ultra_note", true);
            self.omm_row(ui);
            self.toggle_row(ui, "weather_fix", "weather", "weather_note", true);
        });
    }

    fn set_pads(&mut self, ui: &mut egui::Ui) {
        let (name, tone) = SECTIONS[3];
        let was = self.s.on("sdl_pads");
        group(ui, self.t(name), tone, |ui| {
            // Clancy 1.9: with the native controls on, the game takes keyboard and mouse itself.
            let native = play::native_keys_active(&self.s);
            self.segmented_row(ui, "input", "input", if native { "input_native" } else { "input_note" }, !native);
            self.native_keys_row(ui);
            self.toggle_row(ui, "first_person", "first_person", "first_person_note", true);
            self.picker_row(ui, "mouse_sens", "sens", "", true);
            self.toggle_row(ui, "invert_y", "invert", "invert_note", true);
            // Under SDL the DualSense's trigger effects and light bar are not sent: off there.
            let sdl = self.s.on("sdl_pads");
            self.toggle_row(ui, "ds_triggers", "triggers", if sdl { "triggers_sdl" } else { "triggers_note" }, !sdl);
            self.toggle_row(ui, "sdl_pads", "sdl", "sdl_note", true);
        });
        // Turned on with SDL3 not here: fetched at once (as the parts' Get would).
        if !was && self.s.on("sdl_pads") && !play::has_sdl(self.root.layer.as_ref()) && self.task.is_none() && self.root.layer.is_some() {
            self.start_task(Work::Deps(vec![deps::Set::Sdl]));
        }
        if let Some(task) = &self.task
            && let Work::Deps(_) = task.work
        {
            let p = task.progress.lock().map(|p| p.clone()).unwrap_or_default();
            notice(ui, &format!("… {p}"), pal::AQUA);
        }
        notice(ui, self.t("pad_note"), pal::AQUA);
    }

    fn set_game(&mut self, ui: &mut egui::Ui) {
        let (name, tone) = SECTIONS[4];
        group(ui, self.t(name), tone, |ui| {
            self.segmented_row(ui, "console", "console", "console_note", true);
            self.picker_row(ui, "language", "game_language", "game_language_note", true);
            self.picker_row(ui, "prompts", "prompts", "prompts_note", true);
            self.toggle_row(ui, "skip_intro", "skip_intro", "skip_intro_note", true);
            self.segmented_row(ui, "audio_lock", "audio_lock", "audio_lock_note", true);
            self.store_rows(ui);
        });
    }

    fn set_tech(&mut self, ui: &mut egui::Ui) {
        let (name, tone) = SECTIONS[5];
        let mut extra = self.s.get("extra").to_owned();
        group(ui, self.t(name), tone, |ui| {
            self.toggle_row(ui, "pipelines_all", "all_pipes", "all_pipes_note", true);
            self.picker_row(ui, "pipeline_wait", "wait", "wait_note", true);
            // Clancy 1.8: above-normal priority and Windows' Games task; on by default since 1.9 (be9bed7).
            self.toggle_row(ui, "priority", "prio", "prio_note", true);
            self.toggle_row(ui, "mmcss", "mmcss", "mmcss_note", true);
            if ui.cursor().top() > ui.max_rect().top() + 1.0 {
                let y = ui.cursor().top();
                ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0, look::c::HAIRLINE));
            }
            ui.add_space(9.0);
            ui.label(RichText::new(self.t("extra_title")).font(semi(13.5)));
            ui.add(egui::Label::new(RichText::new(self.t("extra")).font(look::note_font()).color(pal::SUB)).wrap());
            ui.add_space(4.0);
            ui.add_sized(vec2(ui.available_width(), 32.0), egui::TextEdit::singleline(&mut extra).font(look::body()).align(Align2::LEFT_CENTER).margin(vec2(10.0, 6.0)));
            ui.add_space(10.0);
        });
        self.s.set("extra", extra.trim());
    }

    fn set_launcher(&mut self, ui: &mut egui::Ui) {
        let (name, tone) = SECTIONS[6];
        let mut act = "";
        // The window's background, at once.
        let values = vec!["acrylic".to_owned(), "mica".to_owned(), "solid".to_owned()];
        let labels = vec![self.t("v_acrylic").to_owned(), self.t("v_mica").to_owned(), self.t("v_solid").to_owned()];
        let mut look_cur = self.s.get("lf_backdrop").to_owned();
        if !values.contains(&look_cur) {
            look_cur = values[0].clone();
        }
        let mut look_changed = false;
        let mut close = self.s.on("close_on_play");
        let note = format!(
            "{}{}",
            fmt(self.t("upd_current"), &[self.root.shown_version()]),
            match &self.check {
                Check::Idle => String::new(),
                Check::Checking(_) => self.t("upd_checking").to_owned(),
                Check::Latest => self.t("upd_latest").to_owned(),
                Check::New(r) => fmt(self.t("upd_new"), &[&r.version_text()]),
                Check::Failed(e) => fmt(self.t("upd_failed"), &[e]),
                Check::Dev => self.t("upd_not_fork").to_owned(),
            }
        );
        let upd_label = match &self.check {
            Check::New(r) => fmt(self.t("b_update"), &[&r.version_text()]),
            _ => self.t("b_check").to_owned(),
        };
        let can = !matches!(self.check, Check::Dev | Check::Checking(_)) && self.task.is_none();
        let notes_url = if let Check::New(r) = &self.check { Some(r.notes_url()) } else { None };
        group(ui, self.t(name), tone, |ui| {
            look::row_under(ui, self.t("look"), self.t("look_note"), true, |ui| {
                look_changed = look::segmented(ui, "lf_backdrop", &values, &labels, &mut look_cur);
            });
            row(ui, self.t("close_on_play"), self.t("close_on_play_note"), true, |ui| {
                toggle(ui, &mut close);
            });
            row(ui, self.t("t_update"), &note, true, |ui| {
                if let Some(url) = &notes_url
                    && button(ui, self.t("b_notes"), false, 90.0, 30.0).clicked()
                {
                    paths::open(url);
                }
                ui.add_enabled_ui(can, |ui| {
                    if button(ui, &upd_label, notes_url.is_some(), 110.0, 30.0).clicked() {
                        act = "update";
                    }
                });
            });
            self.toggle_row(ui, "update_tests", "upd_tests", "upd_tests_note", !matches!(self.check, Check::Dev));
            row(ui, self.t("t_reset"), self.t("t_reset_note"), true, |ui| {
                if button(ui, self.t("b_reset"), false, 100.0, 30.0).clicked() {
                    act = "reset";
                }
            });
        });
        self.s.set("close_on_play", if close { "on" } else { "off" });
        if look_changed {
            self.s.set("lf_backdrop", look_cur.as_str());
            win_fx::apply(win_fx::Backdrop::of(&look_cur));
        }
        if look_cur != "solid" && !win_fx::glass_active() && self.frames > 2 {
            notice(ui, self.t("look_off"), pal::AQUA);
        }
        if let Some(task) = &self.task
            && let Work::Update(_) = task.work
        {
            let p = task.progress.lock().map(|p| p.clone()).unwrap_or_default();
            notice(ui, &format!("… {p}"), pal::AQUA);
        }
        self.about(ui);
        match act {
            "reset" => self.ask(self.t("m_reset"), Kind::Question, Then::Reset),
            "update" => self.on_update(),
            _ => {}
        }
    }

    /// [larp-leapfrog] In a folder of Clancy: "Install larp-leapfrog in this folder" (from a zip
    /// downloaded, or from GitHub). In the fork installed over one: "Back to Clancy", and the
    /// note that Clancy's launcher beside it no longer updates.
    fn adopt_rows(&mut self, ui: &mut egui::Ui) {
        let (mut zip, mut github, mut back) = (false, false, false);
        let free = self.task.is_none() && !self.adopting();
        if self.needs_fork() {
            notice(ui, self.t("adopt_what"), pal::WARN);
            look::row_under(ui, self.t("adopt_title"), self.t("adopt_note"), true, |ui| {
                ui.add_enabled_ui(free, |ui| {
                    ui.horizontal(|ui| {
                        zip = button(ui, self.t("b_adopt_zip"), true, 150.0, 30.0).on_hover_text(self.t("b_adopt_zip_tip")).clicked();
                        github = button(ui, self.t("b_adopt_github"), false, 96.0, 30.0).on_hover_text(self.t("b_adopt_github_tip")).clicked();
                    });
                });
            });
        }
        if let Some(b) = self.can_go_back() {
            if self.root.dir.join(crate::adopt::CLANCY_LAUNCHER).is_file() {
                notice(ui, self.t("m_adopt_blocked"), pal::AQUA);
            }
            let name = b.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            row(ui, self.t("back_title"), &fmt(self.t("back_note"), &[&format!("backups\\{name}")]), true, |ui| {
                ui.add_enabled_ui(free, |ui| back = button(ui, self.t("b_back"), false, 120.0, 30.0).clicked());
            });
        }
        if let Some(p) = self.adopt_progress() {
            notice(ui, &p, pal::AQUA);
        }
        if zip {
            self.adopt_from_zip();
        }
        if github {
            self.adopt_from_github();
        }
        if back {
            self.ask_back();
        }
    }

    /// About: the frog, the fork, its credits (Clancy, larp, VIctory) and its licence.
    fn about(&mut self, ui: &mut egui::Ui) {
        let (mut fork_page, mut clancy_page) = (false, false);
        let phase = self.hop_phase(ui.ctx());
        group(ui, self.t("grp_about"), pal::LIME, |ui| {
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let (r, resp) = ui.allocate_exact_size(vec2(72.0, 72.0), Sense::click());
                glass::on(ui.painter(), |cv| glass::frog(cv, r, phase));
                if resp.clicked() {
                    self.hop_at = ui.ctx().input(|i| i.time);
                }
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 1.0;
                        ui.label(RichText::new("larp-").font(look::light(22.0)).color(pal::SUB));
                        ui.label(RichText::new("leapfrog").font(look::black_font(22.0)).color(pal::TEXT));
                    });
                    ui.label(RichText::new(format!("v{}  ·  {}", self.root.shown_version(), self.t("subtitle"))).font(look::note_font()).color(pal::SUB));
                });
            });
            ui.add_space(10.0);
            ui.add(egui::Label::new(RichText::new(fmt(self.t("ab_text"), &[self.root.clancy_version()])).font(look::body()).color(pal::TEXT)).wrap());
            ui.add_space(6.0);
            for key in ["ab_credits", "ab_logo", "ab_license", "ab_not_clancy"] {
                ui.add(egui::Label::new(RichText::new(self.t(key)).font(look::note_font()).color(pal::SUB)).wrap());
                ui.add_space(3.0);
            }
            self.adopt_rows(ui);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                fork_page = button(ui, self.t("b_fork_page"), true, 130.0, 32.0).on_hover_text(self.t("t_page_note")).clicked();
                clancy_page = button(ui, self.t("b_clancy_page"), false, 100.0, 32.0).clicked();
            });
            ui.add_space(12.0);
        });
        if fork_page {
            paths::open(paths::REPO_URL);
        }
        if clancy_page {
            paths::open(paths::CLANCY_URL);
        }
    }
}

/// A backup's folder name as a date (`saves_respaldo_20261211-101500` -> `2026-12-11 10:15`),
/// or the name itself where it holds none.
fn backup_title(name: &str) -> String {
    let digits: Vec<&str> = name.split(['_', '-']).filter(|p| p.len() >= 6 && p.chars().all(|c| c.is_ascii_digit())).collect();
    match digits.as_slice() {
        [d, t, ..] if d.len() == 8 && t.len() == 6 => format!("{}-{}-{} {}:{}", &d[..4], &d[4..6], &d[6..], &t[..2], &t[2..4]),
        _ => name.to_owned(),
    }
}

/// The page a DLL set is fetched from.
fn page_of(set: deps::Set) -> &'static str {
    match set {
        deps::Set::Agility => paths::AGILITY_PAGE,
        deps::Set::Fsr => paths::FSR_PAGE,
        deps::Set::Dlss | deps::Set::DlssOlder(_) => paths::DLSS_PAGE,
        deps::Set::Xess => paths::XESS_PAGE,
        deps::Set::Sdl => paths::SDL_PAGE,
        deps::Set::Streamline => paths::STREAMLINE_PAGE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backups_are_named_by_their_date() {
        assert_eq!(backup_title("saves_respaldo_20261211-101500"), "2026-12-11 10:15");
        assert_eq!(backup_title("saves_respaldo_20261211-101500-antes-de-restaurar-2"), "2026-12-11 10:15");
        assert_eq!(backup_title("saves-20261210-213005"), "2026-12-10 21:30");
        assert_eq!(backup_title("saves_clancy_partida_nueva"), "saves_clancy_partida_nueva");
    }
}
