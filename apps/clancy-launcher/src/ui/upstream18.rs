//! What Clancy 1.8's launcher added, drawn the cockpit's way (larp-leapfrog 2.1): F10's options
//! the other rows do not choose (a section of Settings), the native mods and OptiScaler (a group
//! of Performance), Windows' GPU timeout and the shader cache's folder (Performance, upkeep), and
//! the saves of a backup or another install brought in (Saves); from 1.8.4, Prepare shaders
//! (Performance, upkeep) and the frame generation warning on cards of 8 GB or less (the cockpit's
//! notes and Settings > Smoothness). The work behind them is
//! upstream's (`options.rs`, `mods.rs`, `optiscaler.rs`, `paths::tdr_delay`, `play::saves_source`);
//! only the drawing is the fork's.

use std::path::PathBuf;
use std::sync::mpsc::channel;

use eframe::egui::{self, Align2, Color32, RichText, vec2};

use super::look::{self, button, group, notice, picker, row, semi, text_row, toggle};
use super::{App, ModsView, Then, Work};
use crate::glass::pal;
use crate::paths::{self, Kind};
use crate::texts::fmt;
use crate::{mods, optiscaler, options, play};

impl App {
    // ---- Clancy 1.8.4 ----

    /// Clancy 1.8.4's frame generation warning: frame generation set on a card of 8 GB or less,
    /// whose own frames take video memory the card has little of (upstream: the crash reports of
    /// 8 GB cards show the card at or past its budget). The card's size from the hardware read,
    /// else from DXGI's adapter (`vram.rs`).
    pub(super) fn fg_on_small_card(&self) -> bool {
        if self.s.get("frame_generation") == "off" {
            return false;
        }
        let gb = self.hw.as_ref().map(|h| h.vram_gb).filter(|&g| g > 0.0).or_else(|| self.vram.as_ref().map(|v| f64::from(v.dedicated_mb) / 1024.0).filter(|&g| g > 0.0));
        gb.is_some_and(|g| g < 9.0)
    }

    /// Clancy 1.8.4's Tools > Prepare shaders, as a row of Performance > upkeep: the game started
    /// only to make the pipelines earlier games listed (`play::prepare`, `CLANCY_PRELOAD=1`), with
    /// the time it has run while it does.
    pub(super) fn prepare_row(&mut self, ui: &mut egui::Ui) {
        let running = self.preparing.as_ref().map(|(_, began)| super::clock(began.elapsed()));
        let note = match &running {
            Some(took) => fmt(self.t("m_preparing"), &[took]),
            None => self.t("t_prepare_note").to_owned(),
        };
        let can = self.root.layer.is_some() && self.preparing.is_none() && self.task.is_none();
        let mut go = false;
        row(ui, self.t("t_prepare"), &note, can, |ui| go = button(ui, self.t("b_prepare"), false, 100.0, 30.0).clicked());
        if go {
            self.prepare_shaders();
        }
    }

    /// Prepare's checks, as upstream's: a game folder, no game running, a list of pipelines.
    fn prepare_shaders(&mut self) {
        let Some(layer) = self.root.layer.clone() else {
            self.say(self.t("m_no_layer"), Kind::Warning);
            return;
        };
        if self.game_state() != paths::GameExe::Ok {
            self.say(self.t("m_folder"), Kind::Warning);
            return;
        }
        if !paths::game_processes_of(&layer.exe).is_empty() || paths::game_running() {
            self.say(self.t("m_close_game"), Kind::Warning);
            return;
        }
        if !play::has_pipeline_list(&self.s, &layer) {
            self.say(self.t("m_prepare_none"), Kind::Info);
            return;
        }
        self.save_choices();
        match play::prepare(&self.s, &layer) {
            Ok(child) => self.preparing = Some((child, std::time::Instant::now())),
            Err(e) => self.say(fmt(self.t("m_failed"), &[&e.to_string()]), Kind::Error),
        }
    }

    /// The preparation said when the game it started has left (from `poll`).
    pub(super) fn poll_prepare(&mut self) {
        if let Some((child, began)) = &mut self.preparing
            && let Ok(Some(status)) = child.try_wait()
        {
            let took = super::clock(began.elapsed());
            self.preparing = None;
            if status.success() {
                self.say(fmt(self.t("m_prepared"), &[&took]), Kind::Info);
            } else {
                let code = status.code().map_or_else(|| "?".to_owned(), |c| format!("{c:#x}"));
                self.say(fmt(self.t("m_prepare_failed"), &[&code]), Kind::Warning);
            }
        }
    }

    // ---- Saves ----

    /// Tools > Saves > Import of upstream: a folder dialog on the backups folder (a backup is the
    /// likeliest pick); the answer goes to `import_picked`, which backs these saves up first.
    pub(super) fn pick_import(&mut self) {
        if paths::game_running() {
            self.say(self.t("m_close_game"), Kind::Warning);
        } else if let Some((layer, _)) = self.title_data()
            && self.folder_rx.is_none()
        {
            let backups = layer.home.join("backups");
            let start = if backups.is_dir() { backups } else { self.root.dir.clone() };
            let (tx, rx) = channel();
            let (title, start) = (self.t("import_pick").to_owned(), start.display().to_string());
            std::thread::spawn(move || {
                let _ = tx.send(paths::pick_folder(&title, &start, false));
            });
            self.folder_rx = Some((rx, "import"));
        }
    }

    // ---- Performance: upkeep ----

    /// Windows' GPU timeout: how long a card may take before Windows resets it (the run then ends
    /// with a device removal), read from the registry; raised to 10 s, or back to Windows' own, by
    /// `clancy.exe tdr` run as Administrator.
    pub(super) fn tdr_row(&mut self, ui: &mut egui::Ui) {
        let now = *self.tdr.0.get_or_insert_with(paths::tdr_delay);
        let note = fmt(self.t("t_tdr_note"), &[&now.unwrap_or(2).to_string()]);
        let busy = self.tdr.1.is_some();
        let has = self.root.layer.is_some();
        let mut run: Option<&'static str> = None;
        row(ui, self.t("t_tdr"), &note, has, |ui| {
            if now.is_some() {
                ui.add_enabled_ui(!busy, |ui| {
                    if button(ui, self.t("b_tdr_reset"), false, 100.0, 30.0).clicked() {
                        run = Some("tdr --reset");
                    }
                });
            }
            ui.add_enabled_ui(!busy && now.is_none_or(|s| s < 10), |ui| {
                if button(ui, self.t("b_tdr_raise"), true, 100.0, 30.0).clicked() {
                    run = Some("tdr --delay 10");
                }
            });
        });
        if let (Some(args), Some(layer)) = (run, &self.root.layer) {
            let exe = layer.exe.clone();
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                let _ = tx.send(paths::run_elevated(&exe, args));
            });
            self.tdr.1 = Some(rx);
        }
    }

    /// The shader cache's folder: typed (counts when the field is left), Browse (with a new-folder
    /// button) or Default (Clancy's own `cache`); a change offers to move what the old one holds.
    pub(super) fn cache_folder_row(&mut self, ui: &mut egui::Ui) {
        let Some(layer) = self.root.layer.clone() else { return };
        let mut dir = paths::cache_dir(&layer.home, self.s.get("cache_dir")).display().to_string();
        let (mut browse, mut default, mut typed) = (false, false, None);
        if ui.cursor().top() > ui.max_rect().top() + 1.0 {
            let y = ui.cursor().top();
            ui.painter().hline(ui.max_rect().x_range(), y, egui::Stroke::new(1.0, look::c::HAIRLINE));
        }
        ui.add_space(9.0);
        ui.label(RichText::new(self.t("cache_folder")).font(semi(13.5)));
        ui.add(egui::Label::new(RichText::new(self.t("cache_folder_note")).font(look::note_font()).color(pal::SUB)).wrap());
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let bw = 96.0;
            let field = (ui.available_width() - 2.0 * bw - 20.0).max(120.0);
            let edit = ui.add_sized(vec2(field, 32.0), egui::TextEdit::singleline(&mut dir).font(look::body()).align(Align2::LEFT_CENTER).margin(vec2(10.0, 6.0)));
            browse = button(ui, self.t("browse"), false, bw, 32.0).clicked();
            default = button(ui, self.t("b_default"), false, bw, 32.0).clicked();
            // A typed folder counts when the field is left: no moving, as a typed path may be
            // half written.
            if edit.lost_focus() && !dir.trim().is_empty() {
                typed = Some(PathBuf::from(dir.trim().trim_end_matches('\\')));
            }
        });
        ui.add_space(10.0);
        if let Some(t) = typed
            && t != paths::cache_dir(&layer.home, self.s.get("cache_dir"))
        {
            self.cache_folder_chosen(t);
        }
        if browse && self.folder_rx.is_none() {
            let (tx, rx) = channel();
            let (title, start) = (self.t("cache_folder_note").to_owned(), dir.clone());
            std::thread::spawn(move || {
                let _ = tx.send(paths::pick_folder(&title, &start, true));
            });
            self.folder_rx = Some((rx, "cache_dir"));
        }
        if default {
            self.cache_folder_chosen(layer.home.join("cache"));
        }
    }

    // ---- Performance: mods ----

    /// The mods `clancy.exe` loads (each with its switch: one turned off is renamed to `.off`),
    /// the switch for all of them, their folders, and OptiScaler / MFG Unlocker for frame
    /// generation on RTX 20 and 30 cards.
    pub(super) fn perf_mods(&mut self, ui: &mut egui::Ui) {
        let Some(layer) = self.root.layer.clone() else { return };
        let view = match &self.mods_view {
            Some(v) => v.clone(),
            None => {
                let dirs = mods::dirs(&layer);
                let list = mods::list(&dirs);
                let log = std::fs::read(layer.home.join("logs").join("play.log")).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
                let v = ModsView { failures: mods::failures(&log), dirs, list, opti: optiscaler::state(&layer.bin) };
                self.mods_view = Some(v.clone());
                v
            }
        };
        self.optiscaler_rows(ui, &layer, &view.opti);
        let mut act = "";
        let mut flip: Option<(usize, bool)> = None;
        group(ui, self.t("grp_mods"), pal::AQUA, |ui| {
            self.toggle_row(ui, "mods", "mods_load", "mods_load_note", true);
            let folders: Vec<String> = view.dirs.iter().map(|d| d.display().to_string()).collect();
            let note = fmt(self.t("mods_folders_note"), &[&folders.join("\n")]);
            row(ui, self.t("mods_folders"), &note, true, |ui| {
                if button(ui, self.t("b_refresh"), false, 90.0, 30.0).clicked() {
                    act = "refresh";
                }
                if button(ui, self.t("b_open"), false, 90.0, 30.0).clicked() {
                    act = "open";
                }
            });
            notice(ui, self.t("mods_trust"), pal::WARN);
            if view.list.is_empty() {
                text_row(ui, self.t("mods_none"), pal::DIM);
            }
            for (i, m) in view.list.iter().enumerate() {
                let kb = paths::thousands(m.size.div_ceil(1024), self.lang.thousands());
                let mut note = format!("{}  ·  {kb} KB", m.dir.display());
                if let Some(t) = m.modified {
                    note = format!("{note}  ·  {}", paths::local_time(t));
                }
                if let Some(first) = &m.shadowed_by {
                    note = format!("{note}\n{}", fmt(self.t("mod_shadowed"), &[&first.display().to_string()]));
                } else if let Some(f) = mods::failure_of(m, &view.failures) {
                    note = format!("{note}\n{}", fmt(self.t("mod_failed"), &[&f.code.to_string()]));
                }
                let mut on = m.on;
                row(ui, &m.name, &note, true, |ui| {
                    if toggle(ui, &mut on) {
                        flip = Some((i, on));
                    }
                });
            }
        });
        match act {
            "open" => {
                let dir = mods::main_dir(&layer);
                let _ = std::fs::create_dir_all(&dir);
                paths::open(&dir.display().to_string());
            }
            "refresh" => self.mods_view = None,
            _ => {}
        }
        if let Some((i, on)) = flip
            && let Some(m) = view.list.get(i)
        {
            if paths::game_running() {
                self.say(self.t("m_close_game"), Kind::Warning);
            } else if let Err(e) = mods::set_on(m, on) {
                self.say(fmt(self.t("m_mod_rename"), &[&m.path().display().to_string(), &e.to_string()]), Kind::Warning);
            }
            self.mods_view = None;
        }
    }

    /// OptiScaler and MFG Unlocker: each a switch that downloads and installs it into `bin`
    /// (asked first, checked by SHA-256), or removes what the launcher installed. Off on a card
    /// that is not NVIDIA's (Streamline is NVIDIA's), unless installed: it can always be turned off.
    fn optiscaler_rows(&mut self, ui: &mut egui::Ui, layer: &paths::Layer, st: &optiscaler::State) {
        use optiscaler::Part;
        let busy = self.task.is_some();
        let installed = st.manifest.optiscaler.is_some();
        let mut state = match &st.manifest.optiscaler {
            Some(v) if st.changed.is_empty() => fmt(self.t("os_state_on"), &[v]),
            Some(v) => fmt(self.t("os_state_changed"), &[v, &st.changed.join(", ")]),
            None if !st.foreign.is_empty() => fmt(self.t("os_state_foreign"), &[&st.foreign.join(", ")]),
            None => self.t("os_state_none").to_owned(),
        };
        if installed && !play::has_streamline(Some(layer)) {
            state = format!("{state}. {}", self.t("os_no_streamline"));
        }
        let note = format!("{}\n{state}", self.t(if self.has_nvidia { "os_note" } else { "os_note_other" }));
        let unlocker = st.manifest.unlocker.is_some();
        let mfg_state = match &st.manifest.unlocker {
            Some(v) => fmt(self.t("mfg_state_on"), &[v]),
            None if !st.foreign_unlocker.is_empty() => self.t("mfg_state_foreign").to_owned(),
            None => self.t("os_state_none").to_owned(),
        };
        let mfg_note = format!("{}\n{mfg_state}", fmt(self.t("mfg_note"), &[optiscaler::UNLOCKER_VERSION]));
        let (mut os_on, mut mfg_on) = (installed, unlocker);
        let mut click: Option<(Part, bool)> = None;
        let progress = match &self.task {
            Some(task) if matches!(task.work, Work::OptiScaler(..)) => Some(task.progress.lock().map(|p| p.clone()).unwrap_or_default()),
            _ => None,
        };
        group(ui, self.t("grp_fg_tools"), pal::LIME, |ui| {
            row(ui, self.t("os_title"), &note, (self.has_nvidia || installed) && !busy, |ui| {
                if toggle(ui, &mut os_on) {
                    click = Some((Part::OptiScaler, os_on));
                }
            });
            row(ui, self.t("mfg_title"), &mfg_note, (installed || unlocker) && !busy, |ui| {
                if toggle(ui, &mut mfg_on) {
                    click = Some((Part::Unlocker, mfg_on));
                }
            });
            if let Some(p) = &progress {
                notice(ui, &format!("… {p}"), pal::AQUA);
            }
        });
        let Some((part, on)) = click else { return };
        if paths::game_running() {
            self.say(self.t("m_close_game"), Kind::Warning);
            return;
        }
        let bin = layer.bin.display().to_string();
        let foreign = match part {
            Part::OptiScaler => &st.foreign,
            Part::Unlocker => &st.foreign_unlocker,
        };
        if on && !foreign.is_empty() {
            self.say(fmt(self.t("m_os_foreign"), &[&foreign.join(", "), &bin]), Kind::Warning);
        } else if on {
            let ask = match part {
                Part::OptiScaler => fmt(self.t("m_os_get"), &[optiscaler::VERSION, &(optiscaler::SIZE >> 20).to_string(), &bin, optiscaler::PAGE]),
                Part::Unlocker => fmt(self.t("m_mfg_get"), &[optiscaler::UNLOCKER_VERSION, &(optiscaler::UNLOCKER_SIZE >> 20).max(1).to_string(), &bin, optiscaler::UNLOCKER_PAGE]),
            };
            self.ask(ask, Kind::Question, Then::OptiScaler(part));
        } else {
            match optiscaler::remove(&layer.bin, part) {
                Ok(r) => {
                    let removed = if r.removed.is_empty() { "-".to_owned() } else { r.removed.join(", ") };
                    let mut text = fmt(self.t("m_os_removed"), &[&bin, &removed]);
                    if !r.kept.is_empty() {
                        text = format!("{text}\n\n{}", fmt(self.t("m_os_kept"), &[&r.kept.join(", ")]));
                    }
                    self.say(text, Kind::Info);
                }
                Err(e) => self.say(fmt(self.t("m_os_failed"), &[&format!("{e:#}")]), Kind::Warning),
            }
            self.mods_view = None;
        }
    }

    // ---- Settings: F10's options ----

    /// The options of F10 (the menu over the game) that the other rows do not choose, from
    /// `clancy settings-catalog` (asked once a language), written to F10's own files at once and
    /// read back every second (F10 may change them while the game runs).
    pub(super) fn set_options(&mut self, ui: &mut egui::Ui, title: &str, tone: Color32) {
        let Some(layer) = self.root.layer.clone() else {
            group(ui, title, tone, |ui| text_row(ui, self.t("opt_no_layer"), pal::WARN));
            return;
        };
        let lang = self.lang;
        let (unavailable, not_written, next_start) = (self.t("opt_unavailable"), self.t("opt_not_written"), self.t("opt_next_start"));
        let o = &mut self.opts;
        if let Some((l, rx)) = &o.rx
            && let Ok(cat) = rx.try_recv()
        {
            o.cat = Some((*l, cat));
            o.rx = None;
            o.read = None;
        }
        if o.cat.as_ref().is_none_or(|(l, _)| *l != lang) && o.rx.as_ref().is_none_or(|(l, _)| *l != lang) {
            let (tx, rx) = channel();
            let code = lang.code();
            let asked = layer.clone();
            let wake = ui.ctx().clone();
            std::thread::spawn(move || {
                let _ = tx.send(options::load(&asked, code));
                wake.request_repaint();
            });
            o.rx = Some((lang, rx));
        }
        let cat = match &self.opts.cat {
            Some((l, Some(cat))) if *l == lang => cat.clone(),
            Some((l, None)) if *l == lang => {
                group(ui, title, tone, |ui| text_row(ui, unavailable, pal::WARN));
                return;
            }
            _ => {
                group(ui, title, tone, |ui| text_row(ui, "…", pal::SUB));
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
                return;
            }
        };
        let Some(files) = options::Files::of(&layer, self.s.get("game_dir")) else {
            group(ui, title, tone, |ui| text_row(ui, self.t("opt_no_game"), pal::WARN));
            return;
        };
        let o = &mut self.opts;
        if o.files.as_ref() != Some(&files) || o.read.is_none_or(|t| t.elapsed().as_secs_f32() >= 1.0) {
            o.values = options::Values::read(&cat, &files);
            o.files = Some(files.clone());
            o.read = Some(std::time::Instant::now());
        }
        o.tab = o.tab.min(cat.tabs.len().saturating_sub(1));
        let managed = options::managed(&self.s);
        let mut reset = false;
        let mut shown: Vec<options::Opt> = Vec::new();
        group(ui, title, tone, |ui| {
            text_row(ui, self.t("opt_intro"), pal::SUB);
            // F10's tabs, as chips that wrap.
            ui.horizontal_wrapped(|ui| {
                for (n, tab) in cat.tabs.iter().enumerate() {
                    let sel = self.opts.tab == n;
                    if button(ui, &tab.name, sel, 0.0, 30.0).clicked() {
                        self.opts.tab = n;
                    }
                }
            });
            ui.add_space(6.0);
            let tab = &cat.tabs[self.opts.tab];
            if tab.untested() {
                notice(ui, self.t("opt_untested"), pal::WARN);
            }
            if let Some(e) = &self.opts.error {
                notice(ui, e, pal::BAD);
            }
            for section in &tab.sections {
                let opts: Vec<&options::Opt> = section.opts.iter().filter(|o| !managed.contains(&o.key.as_str())).collect();
                if opts.is_empty() {
                    continue;
                }
                ui.add_space(6.0);
                ui.label(RichText::new(&section.title).font(semi(12.5)).color(pal::SUB));
                for opt in opts {
                    let values: Vec<String> = opt.values.iter().map(|v| v.0.clone()).collect();
                    let labels: Vec<String> = opt.values.iter().map(|v| v.1.clone()).collect();
                    let mut cur = self.opts.values.get(opt).to_owned();
                    let note = if opt.when == options::When::Start { format!("{} {next_start}", opt.help) } else { opt.help.clone() };
                    let mut changed = false;
                    row(ui, &opt.name, &note, true, |ui| {
                        changed = picker(ui, &format!("opt_{}", opt.key), &values, &labels, &mut cur, 236.0);
                    });
                    if changed {
                        let o = &mut self.opts;
                        o.error = options::write(&files, &mut o.values, opt, &cur).err().map(|e| format!("{not_written}: {e}"));
                    }
                    shown.push(opt.clone());
                }
            }
            if shown.is_empty() {
                text_row(ui, self.t("opt_all_elsewhere"), pal::SUB);
            } else {
                ui.add_space(6.0);
                reset = button(ui, self.t("opt_reset"), false, 0.0, 30.0).on_hover_text(self.t("opt_reset_tip")).clicked();
                ui.add_space(10.0);
            }
        });
        if reset {
            let o = &mut self.opts;
            o.error = None;
            for opt in &shown {
                if o.values.get(opt) != opt.default
                    && let Err(e) = options::write(&files, &mut o.values, opt, &opt.default)
                {
                    o.error = Some(format!("{not_written}: {e}"));
                }
            }
        }
    }
}
