//! What Clancy 1.9's launcher added (its pages Graphics, Controls, Mods and Support), drawn the
//! cockpit's way (larp-leapfrog 2.5): the DLSS upscaler's version and Ray Reconstruction's file,
//! the native keyboard and mouse controls (truekeys, an optional mod), the shader caches' sizes
//! with the old ones' and the driver's cleanup, the offline store's owned content, the opacity
//! micromaps' switch grey on cards that use none, and the card that cannot run the game said
//! plainly. The work behind them is upstream's (`deps.rs`, `nativekeys.rs`, `cachesize.rs`,
//! `options.rs`, `system.rs`, `play.rs`); only the drawing is the fork's. Not taken: the
//! supporters' list and the Discord button (Clancy's, docs/LAUNCHER_UPSTREAM.md).

use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;

use eframe::egui::{self, Align2, vec2};

use super::look::{self, button, notice, row, toggle};
use super::{App, Then, Work};
use crate::glass::pal;
use crate::paths::{self, Kind};
use crate::texts::fmt;
use crate::{cachesize, deps, nativekeys, options, play};

impl App {
    /// Whether numbers in this language take a decimal comma.
    pub(super) fn comma(&self) -> bool {
        !matches!(self.lang.code(), "en" | "zh-CN" | "zh-TW")
    }

    /// The game's own options `values` written into its `settings.ini` (live while it runs).
    pub(super) fn write_game_options(&mut self, values: &[(&'static str, String)]) {
        if values.is_empty() {
            return;
        }
        let written = self.root.layer.as_ref().and_then(|l| options::Files::of(l, self.s.get("game_dir"))).map(|files| options::set_values(&files.settings, values));
        if let Some(Err(e)) = written {
            self.say(format!("{}: {e}", self.t("opt_not_written")), Kind::Warning);
        }
        self.opts.read = None;
    }

    /// A game option's value in its `settings.ini` now (`default` where it has none).
    pub(super) fn game_option(&self, key: &str, default: &str) -> String {
        self.root
            .layer
            .as_ref()
            .and_then(|l| options::Files::of(l, self.s.get("game_dir")))
            .and_then(|f| options::value_in(&options::read_text(&f.settings), key))
            .unwrap_or_else(|| default.to_owned())
    }

    /// Once a frame, from `poll`: the shader caches' sizes (measured once, again after a
    /// cleanup; old ones past 3 GB offered for removal once a session) and the native controls
    /// (set up again by themselves when the game's folder lost them or an older launcher put
    /// them there).
    pub(super) fn poll19(&mut self, ctx: &egui::Context) {
        if self.cache_sizes.is_none()
            && self.cache_sizes_rx.is_none()
            && let Some(layer) = &self.root.layer
        {
            let cache = paths::cache_dir(&layer.home, self.s.get("cache_dir"));
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                let _ = tx.send(cachesize::measure(&cache));
            });
            self.cache_sizes_rx = Some(rx);
        }
        if let Some(rx) = &self.cache_sizes_rx
            && let Ok(sizes) = rx.try_recv()
        {
            self.cache_sizes_rx = None;
            let seen = self.s.get("cache_old_seen").parse::<u64>().unwrap_or(0);
            if !self.old_offered && sizes.old_mb >= 3072 && sizes.old_mb >= seen + 2048 && !paths::game_running() {
                self.old_offered = true;
                let text = fmt(self.t("m_cache_old_offer"), &[&cachesize::gb(sizes.old_mb, self.comma())]);
                self.ask_or(text, Kind::Question, Then::RemoveOld(sizes.old.clone()), Then::DeclineOld(sizes.old_mb));
            }
            self.cache_sizes = Some(sizes);
            ctx.request_repaint();
        }
        if !self.keys_tried && self.task.is_none() && self.ok() && self.s.on("native_keys") {
            self.keys_tried = true;
            // Not there, or put there by an older launcher (its installer keeps the player's
            // changed bindings); one the player set up by hand is left as it is.
            let ours = self.s.get("native_keys_version");
            if !nativekeys::installed(Path::new(self.s.get("game_dir").trim())) || (!ours.is_empty() && ours != nativekeys::VERSION) {
                self.start_task(Work::NativeKeys(true, true));
            }
        }
    }

    /// Settings > Smoothness: the DLSS upscaler's version, where DLSS is here (an older one is
    /// fetched when picked).
    pub(super) fn dlss_version_row(&mut self, ui: &mut egui::Ui) {
        if !self.has_nvidia || !play::has_dlss(self.root.layer.as_ref()) {
            return;
        }
        let chosen = self.s.get("upscaler").starts_with("dlss ");
        let was = self.s.get("dlss_version").to_owned();
        self.picker_row(ui, "dlss_version", "dlss_version", "dlss_version_note", chosen && self.task.is_none());
        let now = self.s.get("dlss_version").to_owned();
        if now != was
            && let Some(n) = deps::DLSS_OLDER.iter().position(|(v, _)| *v == now)
            && play::dlss_older_dir(self.root.layer.as_ref(), &now).is_none()
            && self.task.is_none()
        {
            self.start_task(Work::Deps(vec![deps::Set::DlssOlder(n)]));
        }
    }

    /// Settings > Detail: the opacity micromaps' switch, grey and off on a card the layer uses
    /// none on (what was chosen stays saved); not told without the Agility SDK, whose runtime
    /// reports the tier.
    pub(super) fn omm_row(&mut self, ui: &mut egui::Ui) {
        if self.hw.as_ref().is_some_and(|h| h.omm == Some(false)) && play::has_agility(self.root.layer.as_ref()) {
            row(ui, self.t("rt_omm"), self.t("rt_omm_no"), false, |ui| {
                toggle(ui, &mut false);
            });
        } else {
            self.toggle_row(ui, "rt_omm", "rt_omm", "rt_omm_note", true);
        }
    }

    /// Settings > Controls: the native keyboard and mouse controls (truekeys, GPL-3.0), set up in
    /// the game's folder or taken out at once; the keys are edited in its `truekeys.ini`.
    pub(super) fn native_keys_row(&mut self, ui: &mut egui::Ui) {
        let was = self.s.on("native_keys");
        let can = self.task.is_none() && self.ok();
        self.toggle_row(ui, "native_keys", "native_keys", "native_keys_note", can);
        let now = self.s.on("native_keys");
        if now != was && can {
            self.start_task(Work::NativeKeys(now, false));
        }
        if play::native_keys_active(&self.s) {
            let ini = PathBuf::from(self.s.get("game_dir").trim()).join(nativekeys::INI);
            let mut open = false;
            row(ui, self.t("grp_keys"), self.t("lf_keys_file"), ini.is_file(), |ui| open = button(ui, self.t("b_show_file"), false, 100.0, 30.0).clicked());
            if open {
                paths::show_in_folder(&ini);
            }
        }
        if let Some(task) = &self.task
            && let Work::NativeKeys(..) = task.work
        {
            let p = task.progress.lock().map(|p| p.clone()).unwrap_or_default();
            notice(ui, &format!("… {p}"), pal::AQUA);
        }
    }

    /// Settings > Game: the offline store's content this copy owns (the Ultimate Edition, the
    /// Vice City pack, more store IDs by hand), as upstream's Advanced page has them.
    pub(super) fn store_rows(&mut self, ui: &mut egui::Ui) {
        self.toggle_row(ui, "store_ultimate", "store_ultimate", "store_ultimate_note", true);
        self.toggle_row(ui, "store_vice_city", "store_vice_city", "store_vice_city_note", true);
        let mut owned = self.s.get("store_owned").to_owned();
        let mut focused = false;
        look::row_under(ui, self.t("store_owned_title"), self.t("store_owned_note"), true, |ui| {
            let resp = ui.add_sized(
                vec2(ui.available_width().min(420.0), 30.0),
                egui::TextEdit::singleline(&mut owned).hint_text(self.t("store_owned_hint")).font(look::body()).align(Align2::LEFT_CENTER).margin(vec2(10.0, 6.0)),
            );
            focused = resp.has_focus();
        });
        self.s.set("store_owned", if focused { owned.as_str() } else { owned.trim() });
    }

    /// Performance > upkeep: the shader caches' sizes, the old ones' removal and the driver's
    /// own caches (Clancy 1.9's Support > shader cache).
    pub(super) fn cache_sizes_rows(&mut self, ui: &mut egui::Ui) {
        let comma = self.comma();
        let sizes = self.cache_sizes.clone();
        let note = match &sizes {
            None => self.t("cache_measuring").to_owned(),
            Some(z) => fmt(self.t("t_cache_sizes"), &[&cachesize::gb(z.total_mb, comma), &cachesize::gb(z.total_mb.saturating_sub(z.old_mb), comma), &cachesize::gb(z.old_mb, comma)]),
        };
        let old = sizes.as_ref().is_some_and(|z| !z.old.is_empty());
        let mut act = "";
        row(ui, self.t("b_clear_old"), &note, old, |ui| {
            if button(ui, self.t("b_clear"), false, 100.0, 30.0).clicked() {
                act = "old";
            }
        });
        if let Some(z) = &sizes
            && !z.drivers.is_empty()
        {
            // Those under 100 MB are not named (they are emptied with the others).
            let big: Vec<_> = z.drivers.iter().filter(|(_, _, mb)| *mb >= 100).collect();
            let shown = if big.is_empty() { z.drivers.iter().collect() } else { big };
            let list = shown.iter().map(|(name, _, mb)| format!("{name} {} GB", cachesize::gb(*mb, comma))).collect::<Vec<_>>().join(" · ");
            row(ui, self.t("t_driver_cache"), &format!("{list}. {}", self.t("t_driver_cache_note")), true, |ui| {
                if button(ui, self.t("b_clear"), false, 100.0, 30.0).clicked() {
                    act = "driver";
                }
            });
        }
        match act {
            "old" => {
                if let Some(z) = &self.cache_sizes {
                    let ask = fmt(self.t("m_cache_old_ask"), &[&cachesize::gb(z.old_mb, self.comma())]);
                    self.ask(ask, Kind::Question, Then::RemoveOld(z.old.clone()));
                }
            }
            "driver" => {
                if let Some(z) = &self.cache_sizes {
                    let total: u64 = z.drivers.iter().map(|(_, _, mb)| mb).sum();
                    let ask = fmt(self.t("m_driver_ask"), &[&cachesize::gb(total, self.comma())]);
                    self.ask(ask, Kind::Question, Then::ClearDriver(z.drivers.iter().map(|(_, d, _)| d.clone()).collect()));
                }
            }
            _ => {}
        }
    }

    /// A line for the card that cannot run the game, or whose name another program put in place
    /// (Performance > the parts); `None` where neither.
    pub(super) fn gpu_note(&self) -> Option<(bool, String)> {
        let hw = self.hw.as_ref()?;
        if hw.unsupported {
            return Some((true, fmt(self.t("m_gpu_unsupported"), &[&hw.gpu])));
        }
        hw.spoofed.as_ref().map(|said| (false, fmt(self.t("m_gpu_spoofed"), &[said, &hw.gpu])))
    }
}
