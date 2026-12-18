//! The window, as larp-leapfrog draws it: a cockpit on one screen, no pages. At the top a title
//! bar of its own (the frog, the name, the language, minimize / maximize / close); in the middle
//! the gauges of the card and of the last game (`cockpit.rs`), and PLAY; at the foot three
//! doors, Saves, Performance and Settings, that slide a panel over the cockpit (`sheets.rs`).
//! What the panels hold is ordered by what the player wants to do, and holds everything the
//! launcher does: the DLLs and their checks, the suggestion, the logs and the report's zip, the
//! cache, the memory check, NVIDIA's shader heap, every option of the game, the fork's switches
//! (`bin\clancy-fork.env`, the CPU/GPU overlap off unless turned on), the saves' backups, the
//! window's look, and About.
//!
//! The work behind it (the update check, the downloads, the update, the card's memory, the log)
//! runs on threads of its own so that the window is never held, and the window paints only when
//! something changes or moves: no frame is drawn while it stands still.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Align, Align2, CornerRadius, FontFamily, Layout, RichText, Sense, Stroke, vec2};

use crate::glass::{self, pal};
use crate::paths::{self, Ask, GameExe, Kind, Root};
use crate::settings::Settings;
use crate::system::{self, Hardware, RES_SIZES};
use crate::texts::{Lang, fmt, text};
use crate::update::{self, Progress, Release};
use crate::{adopt, cachesize, deps, fork, lastrun, medicion, mods, nativekeys, optiscaler, options, play, services, vram, win_fx};

mod cockpit;
mod look;
mod sheets;
mod upstream18;
mod upstream19;

/// The system fonts the launcher draws with, egui's own where one is missing: Segoe UI for the
/// text, its Semibold for labels, its Light for the gauges' numbers, its Black for the name and
/// PLAY. With `cjk`, Windows' Chinese fonts (Microsoft YaHei, JhengHei) behind them, for the
/// Chinese texts (Segoe UI has no Han characters); loaded only then (20 MB and more).
pub fn fonts(ctx: &egui::Context, cjk: bool) {
    let mut defs = egui::FontDefinitions::default();
    let dir = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("Fonts");
    let mut load = |name: &str, files: &[&str]| -> bool {
        for f in files {
            if let Ok(bytes) = std::fs::read(dir.join(f)) {
                defs.font_data.insert(name.to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
                return true;
            }
        }
        false
    };
    let regular = load("segoe", &["segoeui.ttf"]);
    let semi = load("segoe-semibold", &["seguisb.ttf"]);
    let light = load("segoe-light", &["segoeuil.ttf", "segoeuisl.ttf"]);
    let black = load("segoe-black", &["seguibl.ttf", "segoeuib.ttf"]);
    let mut fallback: Vec<String> = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    if cjk {
        for (name, files) in [("jhenghei", ["msjh.ttc", "msjh.ttf"]), ("yahei", ["msyh.ttc", "msyh.ttf"])] {
            if load(name, &files) {
                fallback.insert(0, name.to_owned());
            }
        }
    }
    let with = |first: &[&str]| -> Vec<String> { first.iter().map(|s| (*s).to_owned()).chain(fallback.iter().cloned()).collect() };
    if regular {
        defs.families.insert(FontFamily::Proportional, with(&["segoe"]));
    }
    let base: &[&str] = if regular { &["segoe"] } else { &[] };
    let first = |name: &'static str, ok: bool| -> Vec<String> { if ok { with(&[name]) } else { with(base) } };
    defs.families.insert(FontFamily::Name("semibold".into()), first("segoe-semibold", semi));
    defs.families.insert(FontFamily::Name("light".into()), first("segoe-light", light));
    defs.families.insert(FontFamily::Name("black".into()), if black { with(&["segoe-black"]) } else { first("segoe-semibold", semi) });
    ctx.set_fonts(defs);
}

/// The style of egui's own widgets (text fields, lists, sliders, scroll bars) as glass: see-
/// through fields with a light rim, round, popups of nearly opaque ink (nothing blurs behind
/// them), lime for selection and aqua for focus.
pub fn style(ctx: &egui::Context) {
    use look::c;
    ctx.global_style_mut(|s| {
        let v = &mut s.visuals;
        *v = egui::Visuals::dark();
        v.panel_fill = egui::Color32::TRANSPARENT;
        v.window_fill = pal::POPUP;
        v.window_stroke = Stroke::new(1.0, glass::white(0.14));
        v.window_corner_radius = CornerRadius::same(14);
        v.window_shadow = egui::Shadow { offset: [0, 10], blur: 32, spread: 0, color: glass::black(0.45) };
        v.popup_shadow = egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: glass::black(0.40) };
        v.menu_corner_radius = CornerRadius::same(12);
        v.extreme_bg_color = c::FIELD;
        v.faint_bg_color = c::FIELD_OFF;
        v.override_text_color = Some(pal::TEXT);
        v.selection.bg_fill = pal::LIME.gamma_multiply(0.45);
        v.selection.stroke = Stroke::new(1.0, pal::TEXT);
        v.hyperlink_color = pal::AQUA;
        for (w, fill, line) in [
            (&mut v.widgets.inactive, c::FIELD, c::FIELD_LINE),
            (&mut v.widgets.hovered, c::FIELD_HOVER, glass::white(0.26)),
            (&mut v.widgets.active, c::FIELD_DOWN, pal::AQUA),
            (&mut v.widgets.open, c::FIELD, pal::AQUA),
        ] {
            w.weak_bg_fill = fill;
            w.bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0, line);
            w.corner_radius = CornerRadius::same(10);
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, c::HAIRLINE);
        v.widgets.noninteractive.corner_radius = CornerRadius::same(10);
        v.slider_trailing_fill = true;
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.button_padding = vec2(14.0, 6.0);
        s.spacing.interact_size = vec2(40.0, 32.0);
        s.spacing.menu_margin = egui::Margin::same(8);
        s.spacing.scroll = egui::style::ScrollStyle { bar_width: 6.0, floating: true, ..egui::style::ScrollStyle::thin() };
        s.text_styles.insert(egui::TextStyle::Body, look::body());
        s.text_styles.insert(egui::TextStyle::Button, look::body());
        s.text_styles.insert(egui::TextStyle::Small, look::small());
    });
}

/// The panels that slide over the cockpit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sheet {
    None,
    /// Saves: the game folder, the saves and their backups (from the left).
    Saves,
    /// Performance: the last game, the card's memory, the fork's switches, the DLLs, the
    /// diagnosis (from the right).
    Perf,
    /// Settings: every option of the game and of the launcher (from below).
    Settings,
}

impl Sheet {
    /// `--page n`: 1 Saves, 2 Performance, 3 Settings, else none.
    fn of(n: usize) -> Sheet {
        match n {
            1 => Sheet::Saves,
            2 => Sheet::Perf,
            3 => Sheet::Settings,
            _ => Sheet::None,
        }
    }
}

enum Check {
    Idle,
    Checking(Receiver<Result<Option<Release>, String>>),
    Latest,
    New(Release),
    Failed(String),
    Dev,
}

enum Work {
    Deps(Vec<deps::Set>),
    Update(Release),
    /// The shader cache's contents moved from the first folder into the second.
    MoveCache(PathBuf, PathBuf),
    /// OptiScaler (or MFG Unlocker) installed in `bin`; NVIDIA Streamline fetched first (`true`).
    OptiScaler(optiscaler::Part, bool),
    /// [larp-leapfrog] The fork fetched (a release) or unzipped (a zip) and checked.
    Prepare(Source),
    /// [larp-leapfrog] The fork installed over this folder of Clancy.
    Adopt(adopt::Prepared),
    /// [larp-leapfrog] Clancy's files put back.
    BackToClancy,
    /// Clancy 1.9: the native keyboard and mouse controls (truekeys) set up in the game's folder
    /// (`true`) or taken out; the second: said only on a failure (a set-up again by itself).
    NativeKeys(bool, bool),
}

/// [larp-leapfrog] Where the fork comes from.
#[derive(Clone)]
enum Source {
    GitHub,
    Zip(PathBuf),
}

/// What a task gives back.
enum Done {
    Lines(Vec<String>),
    Prepared(adopt::Prepared),
    /// No release of the fork published yet.
    NoRelease,
    Installed(adopt::Installed),
    Restored(adopt::Restored),
}

struct Task {
    work: Work,
    progress: Progress,
    done: Receiver<Result<Done, String>>,
}

/// What an answer leads to.
enum Then {
    Nothing,
    /// The DLLs of a new folder.
    Deps(Vec<deps::Set>),
    /// The saves of a folder beside, copied in (`Some`) or declined.
    Saves(Option<PathBuf>),
    /// The saves of a folder chosen on the Tools page (a [`play::saves_source`]) put in place
    /// of these, which are backed up first.
    ImportSaves(PathBuf),
    /// The last crash, reported (its crash and its time as shown).
    Report(services::Crash, String),
    /// The suggestion's changes, applied: the launcher's, then the game's own options (Clancy
    /// 1.9: crowd, traffic and the distances, written into its `settings.ini`).
    Reco(Vec<(&'static str, String)>, Vec<(&'static str, String)>),
    /// PLAY again from its check number `n` (see [`App::play`]).
    Play(u8),
    /// This folder's game left running (`pids`), ended; then PLAY goes on.
    EndGame(Vec<u32>),
    /// This folder's running game (`pids`) ended, from the End game button.
    EndOnly(Vec<u32>),
    /// NVIDIA's shader heap: its file shown (true) or declined; then PLAY goes on.
    NvHeap(bool),
    Update(Release),
    /// The shader cache's folder emptied.
    ClearCache(PathBuf),
    /// Clancy 1.9: the shader cache's folders of old versions, drivers or cards removed; or
    /// declined at this size (MB: offered again only once they grew 2 GB more).
    RemoveOld(Vec<PathBuf>),
    DeclineOld(u64),
    /// Clancy 1.9: the video driver's own shader caches emptied.
    ClearDriver(Vec<PathBuf>),
    /// The shader cache's contents moved to the folder just chosen.
    MoveCache(PathBuf, PathBuf),
    Reset,
    /// The new launcher opened, this one closed (after an update).
    Relaunch,
    /// Windows' Performance Options opened (its Advanced tab has the page file).
    VirtualMemory,
    /// OptiScaler (or MFG Unlocker) downloaded and installed (the Mods page).
    OptiScaler(optiscaler::Part),
    /// [larp-leapfrog] The saves of this backup put in place (the ones of now set aside first).
    Restore(PathBuf),
    /// [larp-leapfrog] The fork prepared installed over this folder (or, declined, discarded).
    Adopt(adopt::Prepared),
    Discard(adopt::Prepared),
    /// [larp-leapfrog] Back to Clancy (the newest backup of its files put back).
    BackToClancy,
}

/// A question or a note, shown in the launcher's own window. Not Windows' message box:
/// called inside a frame, its box never showed (it waits for an idle queue the window's paint
/// never leaves) while it held the window, so that nothing took a click.
struct Dialog {
    text: String,
    kind: Kind,
    ask: Ask,
    yes: Then,
    no: Then,
}

pub struct App {
    root: Root,
    lang: Lang,
    s: Settings,
    saved: Settings,
    has_nvidia: bool,
    has_intel_mfg: bool,
    hw: Option<Hardware>,
    hw_rx: Option<Receiver<Hardware>>,
    frames: u32,
    check: Check,
    task: Option<Task>,
    cache_mb: Option<u64>,
    reco_pending_first: bool,
    lang_arg: Option<String>,
    /// The questions and notes waiting, the first one shown.
    dialogs: VecDeque<Dialog>,
    /// A folder dialog's answer, while it is open (on a thread of its own), and the setting it
    /// is for (`game_dir`, `cache_dir`, `import`).
    folder_rx: Option<(Receiver<Option<PathBuf>>, &'static str)>,
    /// When the power state was last read, and why Windows holds the PC back (`power_r_*`).
    power: (Option<std::time::Instant>, Option<&'static str>),
    /// The Mods page's list, read when the page is shown (again after a change or Refresh).
    mods_view: Option<ModsView>,
    /// The Game options page: what it shows, and the catalogue being asked for.
    opts: OptionsView,
    /// When this folder's running game was last looked for, and its processes (PLAY becomes
    /// End game while it runs).
    running: (Option<std::time::Instant>, Vec<u32>),
    /// Windows' GPU timeout as last read (`None` inside: not set, 2 s), and the answer of the
    /// Administrator run that changes it, while it runs (on a thread of its own).
    tdr: (Option<Option<u32>>, Option<Receiver<Option<u32>>>),
    /// Clancy 1.9: the shader caches' sizes (this version's, old ones', the driver's), measured
    /// off the window's thread; the old ones' removal offered once a session.
    cache_sizes: Option<cachesize::Sizes>,
    cache_sizes_rx: Option<Receiver<cachesize::Sizes>>,
    old_offered: bool,
    /// Clancy 1.9: the native controls looked at once a session (set up again if lost).
    keys_tried: bool,
    /// Clancy 1.8.4: the game started to prepare its shaders (Performance > upkeep), while it
    /// runs, and when it started.
    preparing: Option<(std::process::Child, std::time::Instant)>,
    /// [larp-leapfrog] `bin\clancy-fork.env` as last read.
    fork_env: fork::ForkEnv,
    /// Whether `bin\clancy.exe` is the fork's (`None`: not known yet), and its check's answer.
    fork_exe: Option<bool>,
    fork_exe_rx: Option<Receiver<Option<bool>>>,
    /// The panel open over the cockpit, and the one asked for at the start (`--page`).
    sheet: Sheet,
    /// The section of the Settings panel to scroll to (its chip clicked).
    jump: Option<usize>,
    /// The card's memory now (`vram.rs`), and its reader.
    vram: Option<vram::Vram>,
    vram_rx: Option<Receiver<vram::Vram>>,
    /// The last run's numbers (`lastrun.rs`): the log's time they are of, and the reader.
    last: Option<lastrun::LastRun>,
    last_at: Option<std::time::SystemTime>,
    last_rx: Option<Receiver<(Option<lastrun::LastRun>, Option<std::time::SystemTime>)>>,
    /// [medicion] The Benchmark button's press: the Play it asked for (through the dialogs
    /// before it) is a benchmark if it starts within 5 minutes.
    bench_at: Option<std::time::Instant>,
    /// When the frog last leapt (egui's time), for its animation.
    hop_at: f64,
    /// Saves of another install beside this one (looked for when the Saves panel opens).
    other_saves: Option<Option<(PathBuf, usize, i64)>>,
    /// [larp-leapfrog] The zip picked to install the fork from (Windows' dialog, or the newest
    /// in Downloads where the dialog does not open: `true`), while the dialog is open.
    zip_rx: Option<Receiver<(Option<PathBuf>, bool)>>,
    /// [larp-leapfrog] The fork's version just installed over this folder (said this session).
    installed: Option<String>,
}

/// The Game options page's state: F10's catalogue (asked of `clancy.exe` once a language) and
/// the values of its files (read again every second, as F10 may change them while the game runs).
#[derive(Default)]
struct OptionsView {
    /// The catalogue of a language: `None` when `clancy.exe` gave none.
    cat: Option<(Lang, Option<options::Catalog>)>,
    rx: Option<(Lang, Receiver<Option<options::Catalog>>)>,
    files: Option<options::Files>,
    values: options::Values,
    read: Option<std::time::Instant>,
    tab: usize,
    error: Option<String>,
}

/// What the Mods page shows of the mods folders.
#[derive(Clone, Default)]
struct ModsView {
    dirs: Vec<PathBuf>,
    list: Vec<mods::Mod>,
    /// The mods the last game's `play.log` says did not load.
    failures: Vec<mods::Failure>,
    /// OptiScaler in `bin`, as the launcher installed it.
    opti: optiscaler::State,
}

impl App {
    pub fn new(root: Root, lang_arg: Option<String>, page_arg: Option<usize>) -> App {
        let first_open = !root.ini().is_file();
        let s = Settings::load(&root.ini());
        let lang = Self::lang_of(lang_arg.as_deref().unwrap_or(s.get("ui_language")));
        let sheet = Sheet::of(page_arg.unwrap_or(0));
        let layer = root.layer.clone();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(system::hardware(layer.as_ref()));
        });
        let check = if !root.updatable() { Check::Dev } else { Check::Idle };
        let fork_env = root.layer.as_ref().map(|l| fork::ForkEnv::load(&l.bin.join(fork::ENV_FILE))).unwrap_or_default();
        let fork_exe_rx = Self::check_fork_exe(&root);
        let mut app = App {
            fork_env,
            fork_exe: None,
            fork_exe_rx,
            sheet,
            jump: None,
            vram: None,
            vram_rx: None,
            last: None,
            last_at: None,
            last_rx: None,
            bench_at: None,
            hop_at: f64::NEG_INFINITY,
            other_saves: None,
            zip_rx: None,
            installed: None,
            saved: s.clone(),
            s,
            lang,
            has_nvidia: system::has_nvidia(),
            has_intel_mfg: system::has_intel_mfg(),
            hw: None,
            hw_rx: Some(rx),
            frames: 0,
            check,
            task: None,
            cache_mb: None,
            reco_pending_first: first_open,
            lang_arg,
            dialogs: VecDeque::new(),
            folder_rx: None,
            power: (None, None),
            mods_view: None,
            opts: OptionsView::default(),
            running: (None, Vec::new()),
            tdr: (None, None),
            cache_sizes: None,
            cache_sizes_rx: None,
            old_offered: false,
            keys_tried: false,
            preparing: None,
            root,
        };
        app.take_f10_changes();
        app
    }

    /// The launcher's choices that F10 changed since the last Play ([`play::f10_changes`]), taken
    /// where the launcher's pages offer the value, so that they show what the game will use.
    fn take_f10_changes(&mut self) {
        let Some(layer) = self.root.layer.clone() else { return };
        let dlss = self.has_nvidia && play::has_dlss(Some(&layer));
        for (key, value) in play::f10_changes_of(&layer, self.s.get("game_dir"), dlss) {
            let (values, _) = self.choices(key);
            let offered = if values.is_empty() { value == "on" || value == "off" } else { values.contains(&value) };
            if offered {
                self.s.set(key, value);
            }
        }
    }

    /// Whether `bin\clancy.exe` is the fork's, read on a thread of its own.
    fn check_fork_exe(root: &Root) -> Option<Receiver<Option<bool>>> {
        root.layer.as_ref().map(|l| {
            let (tx, rx) = channel();
            let exe = l.exe.clone();
            std::thread::spawn(move || {
                let _ = tx.send(fork::is_fork_exe(&exe));
            });
            rx
        })
    }

    /// Whether the launcher speaks Chinese, so that the fonts carry Han characters.
    pub fn chinese(&self) -> bool {
        matches!(self.lang, Lang::ZhCn | Lang::ZhTw)
    }

    fn lang_of(code: &str) -> Lang {
        Lang::from_code(code).unwrap_or_else(|| {
            use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
            // SAFETY: a plain query.
            Lang::from_windows(unsafe { GetUserDefaultUILanguage() })
        })
    }

    fn t(&self, key: &str) -> &'static str {
        text(self.lang, key)
    }

    /// The choices kept in `launcher.ini`. One that cannot be written (a folder Windows'
    /// Controlled folder access or OneDrive guards, a read-only file) is said once a session:
    /// before, the choices were lost at the next start with nothing said.
    fn save_choices(&mut self) {
        static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let ini = self.root.ini();
        if let Err(e) = self.s.save(&ini)
            && !SAID.swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            self.say(fmt(self.t("m_choices_not_saved"), &[&ini.display().to_string(), &e.to_string()]), Kind::Warning);
        }
        self.saved = self.s.clone();
    }

    /// A note (OK) shown after the ones before it.
    fn say(&mut self, text: impl Into<String>, kind: Kind) {
        self.say_then(text, kind, Then::Nothing);
    }

    fn say_then(&mut self, text: impl Into<String>, kind: Kind, then: Then) {
        self.dialogs.push_back(Dialog { text: text.into(), kind, ask: Ask::Ok, yes: then, no: Then::Nothing });
    }

    /// A question: `yes` follows a Yes, nothing a No.
    fn ask(&mut self, text: impl Into<String>, kind: Kind, yes: Then) {
        self.ask_or(text, kind, yes, Then::Nothing);
    }

    fn ask_or(&mut self, text: impl Into<String>, kind: Kind, yes: Then, no: Then) {
        self.dialogs.push_back(Dialog { text: text.into(), kind, ask: Ask::YesNo, yes, no });
    }

    /// The first dialog waiting, over the window (which takes nothing else meanwhile); what
    /// its answer leads to once answered. Enter is Yes (OK), Escape No, as Windows' box had.
    fn show_dialog(&mut self, ctx: &egui::Context) -> Option<Then> {
        let d = self.dialogs.front()?;
        let (yes_label, no_label) = match d.ask {
            Ask::Ok => (self.t("b_ok"), None),
            Ask::YesNo => (self.t("b_yes"), Some(self.t("b_no"))),
        };
        let (mark, color) = match d.kind {
            Kind::Info => ("i", pal::AQUA),
            Kind::Question => ("?", pal::AQUA),
            Kind::Warning => ("!", pal::WARN),
            Kind::Error => ("!", pal::BAD),
        };
        let mut answer = None;
        let frame = egui::Frame::new()
            .fill(pal::POPUP)
            .stroke(Stroke::new(1.0, glass::white(0.16)))
            .corner_radius(CornerRadius::same(20))
            .shadow(egui::Shadow { offset: [0, 16], blur: 48, spread: 0, color: glass::black(0.55) })
            .inner_margin(egui::Margin::same(24));
        let shown = egui::Modal::new(egui::Id::unique("dialog")).frame(frame).backdrop_color(egui::Color32::from_black_alpha(150)).show(ctx, |ui| {
            let w = (ctx.content_rect().width() - 120.0).clamp(280.0, 560.0);
            ui.set_width(w);
            ui.horizontal_top(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
                glass::on(ui.painter(), |cv| glass::arc(cv, r.center(), 15.0, 2.5, 0.0, std::f32::consts::TAU, false, |_| color));
                ui.painter().text(r.center(), Align2::CENTER_CENTER, mark, look::black_font(16.0), color);
                ui.add_space(12.0);
                ui.add(egui::Label::new(RichText::new(&d.text).font(look::body()).color(pal::TEXT)).wrap());
            });
            ui.add_space(16.0);
            // As tall as the buttons (a layout of its own would take the height left).
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 34.0), Layout::right_to_left(Align::Center), |ui| {
                if let Some(no) = no_label
                    && look::button(ui, no, false, 96.0, 34.0).clicked()
                {
                    answer = Some(false);
                }
                ui.add_space(8.0);
                if look::button(ui, yes_label, true, 96.0, 34.0).clicked() {
                    answer = Some(true);
                }
            });
        });
        if answer.is_none() {
            let enter = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
            if enter {
                answer = Some(true);
            } else if shown.should_close() && !shown.backdrop_response.clicked() {
                // Escape (a click beside the box does not answer it).
                answer = Some(d.ask == Ask::Ok);
            }
        }
        let yes = answer?;
        let d = self.dialogs.pop_front()?;
        Some(if yes { d.yes } else { d.no })
    }

    /// What an answer leads to.
    fn run(&mut self, then: Then, ctx: &egui::Context) {
        match then {
            Then::Nothing => {}
            Then::Deps(sets) => self.start_task(Work::Deps(sets)),
            Then::Saves(None) => self.s.set("saves_import", "declined"),
            Then::Saves(Some(folder)) => self.import_saves(&folder),
            Then::ImportSaves(from) => self.replace_saves(&from),
            Then::Report(crash, when) => self.report(&crash, &when),
            Then::Reco(changes, game) => {
                for (k, v) in changes {
                    self.s.set(k, v);
                }
                self.write_game_options(&game);
            }
            Then::Play(n) => self.play(ctx, n),
            Then::EndGame(pids) => {
                let left = paths::end_processes(&pids);
                if left.is_empty() {
                    self.play(ctx, 4);
                } else {
                    self.say(self.t("m_running_stuck").to_owned(), Kind::Error);
                }
            }
            Then::EndOnly(pids) => {
                if !paths::end_processes(&pids).is_empty() {
                    self.say(self.t("m_end_stuck").to_owned(), Kind::Error);
                }
                self.running = (None, Vec::new());
            }
            Then::NvHeap(show) => {
                if show {
                    let cmd = self.root.dir.join("nvidia-shader-heap.cmd");
                    if cmd.is_file() {
                        paths::show_in_folder(&cmd);
                    } else {
                        paths::open(&self.root.dir.display().to_string());
                    }
                } else {
                    self.s.set("nv_heap", "declined");
                }
                self.play(ctx, 5);
            }
            Then::Update(rel) => {
                if paths::game_running() {
                    self.say(fmt(self.t("m_update_bad"), &[self.t("m_close_game")]), Kind::Warning);
                } else {
                    self.start_task(Work::Update(rel));
                }
            }
            Then::ClearCache(dir) => {
                services::clear_cache(&dir);
                self.cache_mb = None;
                self.cache_sizes = None;
            }
            Then::RemoveOld(dirs) => {
                if paths::game_running() {
                    self.say(self.t("m_close_game"), Kind::Warning);
                } else {
                    let freed = self.cache_sizes.as_ref().map_or(0, |s| s.old_mb);
                    let stayed = cachesize::remove(&dirs);
                    self.cache_sizes = None;
                    self.cache_mb = None;
                    if stayed == 0 {
                        self.say(fmt(self.t("m_cache_old_removed"), &[&cachesize::gb(freed, self.comma())]), Kind::Info);
                    } else {
                        self.say(self.t("m_cache_in_use"), Kind::Warning);
                    }
                }
            }
            Then::DeclineOld(mb) => self.s.set("cache_old_seen", mb.to_string()),
            Then::ClearDriver(dirs) => {
                if paths::game_running() {
                    self.say(self.t("m_close_game"), Kind::Warning);
                } else {
                    let stayed: usize = dirs.iter().map(|d| cachesize::empty(d)).sum();
                    self.cache_sizes = None;
                    self.say(self.t(if stayed == 0 { "m_driver_cleared" } else { "m_cache_in_use" }).to_owned(), if stayed == 0 { Kind::Info } else { Kind::Warning });
                }
            }
            Then::MoveCache(from, to) => {
                if paths::game_running() {
                    self.say(self.t("m_close_game"), Kind::Warning);
                } else {
                    self.start_task(Work::MoveCache(from, to));
                }
            }
            Then::Reset => {
                let dir = self.s.get("game_dir").to_owned();
                self.s.reset(&dir);
            }
            Then::Restore(backup) => self.restore_saves(&backup),
            Then::Adopt(prepared) => {
                if paths::game_running() {
                    prepared.discard();
                    self.say(fmt(self.t("m_adopt_bad"), &[self.t("m_close_game")]), Kind::Warning);
                } else {
                    self.start_task(Work::Adopt(prepared));
                }
            }
            Then::Discard(prepared) => prepared.discard(),
            Then::BackToClancy => {
                if paths::game_running() {
                    self.say(fmt(self.t("m_back_bad"), &[self.t("m_close_game")]), Kind::Warning);
                } else {
                    self.start_task(Work::BackToClancy);
                }
            }
            Then::VirtualMemory => {
                let _ = std::process::Command::new("SystemPropertiesPerformance.exe").spawn();
            }
            Then::OptiScaler(part) => {
                if paths::game_running() {
                    self.say(self.t("m_close_game"), Kind::Warning);
                } else {
                    // OptiScaler takes DLSS frame generation's inputs through Streamline: fetched with it.
                    let streamline = part == optiscaler::Part::OptiScaler && !play::has_streamline(self.root.layer.as_ref());
                    self.start_task(Work::OptiScaler(part, streamline));
                }
            }
            Then::Relaunch => {
                let _ = self.s.save(&self.root.ini());
                self.saved = self.s.clone();
                let _ = std::process::Command::new(self.root.dir.join(paths::LAUNCHER_EXE)).current_dir(&self.root.dir).spawn();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn num(&self, v: &str) -> String {
        if self.lang.decimal_comma() { v.replace('.', ",") } else { v.to_owned() }
    }

    fn game_state(&self) -> GameExe {
        paths::game_exe(self.s.get("game_dir"))
    }

    fn ok(&self) -> bool {
        let layer = self.root.layer.as_ref();
        layer.is_some() && play::has_agility(layer) && self.game_state() == GameExe::Ok
    }

    fn start_check(&mut self) {
        if !self.root.updatable() {
            self.check = Check::Dev;
            return;
        }
        let (tx, rx) = channel();
        let tests = self.s.on("update_tests");
        std::thread::spawn(move || {
            let r = if tests { update::latest_with_tests() } else { update::latest() };
            let _ = tx.send(r.map_err(|e| e.to_string()));
        });
        self.check = Check::Checking(rx);
    }

    /// The work of the first frames: the window's title bar, the saves of a folder beside, the
    /// last crash, the update check.
    fn first_frames(&mut self, ctx: &egui::Context) {
        self.frames += 1;
        if self.frames == 2 {
            win_fx::apply(win_fx::Backdrop::of(self.s.get("lf_backdrop")));
            update::tidy(&self.root);
            // The card's memory now, and the last run's log, read on threads of their own.
            let wake = ctx.clone();
            self.vram_rx = Some(vram::watch(std::time::Duration::from_secs(2), move || wake.request_repaint()));
            self.read_last_run(ctx);
            // The frog leaps once as the window opens.
            self.hop_at = ctx.input(|i| i.time);
        }
        if self.frames != 3 {
            return;
        }
        self.offer_installed();
        self.offer_deps();
        self.offer_saves();
        self.offer_crash();
        if self.s.get("update_check") == "on" {
            self.start_check();
        }
        ctx.request_repaint();
    }

    /// No Agility SDK in this folder (a new one): the DLLs from their sources, all at once.
    fn offer_deps(&mut self) {
        let layer = self.root.layer.as_ref();
        if layer.is_none() || play::has_agility(layer) {
            return;
        }
        let mut sets = vec![deps::Set::Agility];
        if !play::has_fsr(layer) {
            sets.push(deps::Set::Fsr);
        }
        if self.has_nvidia && !play::has_dlss(layer) {
            sets.push(deps::Set::Dlss);
        }
        self.ask(self.t("m_deps_first"), Kind::Question, Then::Deps(sets));
    }

    fn offer_saves(&mut self) {
        if self.s.get("saves_import") != "ask" {
            return;
        }
        let Some((folder, count, newest)) = services::other_saves(&self.root) else { return };
        let ask = fmt(self.t("m_saves_found"), &[&folder.display().to_string(), &count.to_string(), &paths::local_time(newest)]);
        self.ask_or(ask, Kind::Question, Then::Saves(Some(folder)), Then::Saves(None));
    }

    fn import_saves(&mut self, folder: &std::path::Path) {
        if paths::game_running() {
            self.say(self.t("m_close_game"), Kind::Warning);
            return;
        }
        let Some(layer) = self.root.layer.clone() else { return };
        let code = services::robocopy(&folder.join("data"), &layer.home.join("data"), &["/E"]);
        if code >= 8 {
            self.say(fmt(self.t("m_saves_failed"), &[&format!("robocopy {code}")]), Kind::Warning);
            return;
        }
        self.s.set("saves_import", "done");
        self.say(self.t("m_saves_copied"), Kind::Info);
    }

    /// The title's data folder of this install (`data\<title>`), from the game folder chosen.
    fn title_data(&mut self) -> Option<(paths::Layer, PathBuf)> {
        let layer = self.root.layer.clone()?;
        let Some(id) = paths::title_id(self.s.get("game_dir")) else {
            self.say(self.t("opt_no_game"), Kind::Warning);
            return None;
        };
        let data = layer.home.join("data").join(id);
        Some((layer, data))
    }

    /// A folder chosen to import saves from: where its saves are, and the question.
    fn import_picked(&mut self, picked: &std::path::Path) {
        let Some((_, data)) = self.title_data() else { return };
        let id = data.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let found = play::saves_source(picked, &id).map(|from| {
            let (n, newest) = services::files_in(&from.join("saves"));
            (from, n, newest)
        });
        let Some((from, n, newest)) = found.filter(|f| f.1 > 0) else {
            self.say(fmt(self.t("m_import_none"), &[&picked.display().to_string()]), Kind::Warning);
            return;
        };
        if paths::nested(&from, &data) {
            self.say(self.t("m_import_same"), Kind::Warning);
            return;
        }
        let when = newest.map_or_else(String::new, |t| {
            paths::local_time(t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64))
        });
        let ask = fmt(self.t("m_import_ask"), &[&from.display().to_string(), &n.to_string(), &when]);
        self.ask(ask, Kind::Question, Then::ImportSaves(from));
    }

    /// The saves of `from` in place of these, which go to the backups first.
    fn replace_saves(&mut self, from: &std::path::Path) {
        if paths::game_running() {
            self.say(self.t("m_close_game"), Kind::Warning);
            return;
        }
        let Some((layer, data)) = self.title_data() else { return };
        let backups = layer.home.join("backups");
        match play::replace_saves(from, &data, &backups, &paths::stamp_now()) {
            Ok(kept) => {
                let mut text = self.t("m_import_done").to_owned();
                if let Some(kept) = kept {
                    text = format!("{text}\n\n{}", fmt(self.t("m_import_kept"), &[&kept.display().to_string()]));
                }
                self.say(text, Kind::Info);
            }
            Err(e) => {
                let text = fmt(self.t("m_import_failed"), &[&e.to_string(), &backups.display().to_string()]);
                self.say(text, Kind::Warning);
            }
        }
    }

    fn offer_crash(&mut self) {
        let Some(crash) = services::last_crash(self.root.layer.as_ref()) else { return };
        if self.s.get("crash_seen").parse::<i64>().unwrap_or(0) >= crash.when {
            return;
        }
        // Kept at once: a launcher closed by force or by a crash would ask about it again.
        self.s.set("crash_seen", crash.when.to_string());
        self.save_choices();
        let mut what = crash.what.clone();
        if what.chars().count() > 300 {
            what = what.chars().take(300).collect::<String>() + "...";
        }
        let when = paths::local_time(crash.when);
        // Clancy 1.9: what to try, by the crash's kind.
        let ask = format!("{}\n\n{}", fmt(self.t("m_crash_found"), &[&when, &what]), self.t(services::crash_hint(&crash.what)));
        self.ask(ask, Kind::Warning, Then::Report(crash, when));
    }

    fn report(&mut self, crash: &services::Crash, when: &str) {
        let Some(layer) = self.root.layer.clone() else { return };
        let zip = services::log_zip(&layer);
        if zip.is_none() {
            self.say(self.t("m_no_zip"), Kind::Warning);
        }
        let hw = self.hw.clone().unwrap_or_else(|| system::hardware(Some(&layer)));
        // Clancy 1.9.9: the build the crash's entry names and what the game ran with.
        let stack = play::stack_of(&self.s, Some(&layer), self.has_nvidia, &services::play_log(&layer));
        let url = services::report_url(crash, &hw.gpu, hw.vram_gb, hw.ram_gb, &stack, when, zip.as_deref());
        paths::open(&url);
    }

    /// The suggestion against the choices now; applied if the player says so. `first`: the
    /// folder's first open (asked once, and only when something would change).
    /// Offers the suggestion for this PC: `first` at the first start and when the suggestion
    /// changed since the one this launcher's settings saw (`again`), asked from the Game page
    /// otherwise. Only the first and the asked one say when nothing would change.
    fn recommend(&mut self, first: bool, again: bool) {
        let Some(hw) = self.hw.clone() else { return };
        let mut lines = Vec::new();
        let mut changes = Vec::new();
        for (key, want) in system::recommendation(&hw) {
            let now = self.s.get(key).to_owned();
            if now != want {
                let name = match key {
                    "resolution" => self.t("resolution"),
                    "upscaler" => self.t("upscaler"),
                    "frame_rate" => self.t("rate"),
                    "console" => self.t("console"),
                    "stream_budget" => self.t("budget"),
                    "frame_generation" => self.t("framegen"),
                    "texture_upgrades" => self.t("upgrades"),
                    "dlss_version" => self.t("dlss_version"),
                    "hdr" => self.t("hdr"),
                    _ => self.t("texture"),
                };
                let (from, to) = if key == "hdr" {
                    let word = |v: &str| self.t(if v == "on" { "on" } else { "off" }).to_owned();
                    (word(&now), word(&want))
                } else {
                    (self.label_of(key, &now), self.label_of(key, &want))
                };
                lines.push(format!("{name}: {from}  ->  {to}"));
                changes.push((key, want));
            }
        }
        // Clancy 1.9: the game's own options, the crowd and traffic by the processor, the
        // distances on small cards.
        let mut game = Vec::new();
        for (key, want) in system::recommendation_game(&hw) {
            let default = if key.ends_with("_density") { "100%" } else { "1" };
            let now = self.game_option(key, default);
            if now != want {
                let name = match key {
                    "crowd_density" => self.t("dens_crowd"),
                    "traffic_density" => self.t("dens_traffic"),
                    "object_detail_distance" => self.t("dist_render"),
                    "grass_lod" => self.t("dist_grass"),
                    _ => self.t("dist_textures"),
                };
                let shown = |v: &str| v.replace('.', if self.comma() { "," } else { "." });
                lines.push(format!("{name}: {}  ->  {}", shown(&now), shown(&want)));
                game.push((key, want));
            }
        }
        if hw.ram_gb > 0.0 && hw.ram_gb < 15.5 {
            lines.push(self.t("reco_ram").to_owned());
        }
        let pc = if hw.cpu.is_empty() { format!("{}, {:.0} GB", hw.gpu, hw.vram_gb) } else { format!("{}, {:.0} GB, {}", hw.gpu, hw.vram_gb, hw.cpu) };
        if changes.is_empty() && game.is_empty() {
            if !first && !again {
                self.say(fmt(self.t("m_reco_same"), &[&pc]), Kind::Info);
            }
            return;
        }
        let key = if again {
            "m_reco_new"
        } else if first {
            "m_reco_first"
        } else {
            "m_reco"
        };
        self.ask(fmt(self.t(key), &[&pc, &lines.join("\n")]), Kind::Question, Then::Reco(changes, game));
    }

    /// The label a picker shows for `value` of `key`.
    fn label_of(&self, key: &str, value: &str) -> String {
        let (values, labels) = self.choices(key);
        values.iter().position(|v| v == value).map_or_else(|| value.to_owned(), |i| labels[i].clone())
    }

    /// A picker's values and labels.
    fn choices(&self, key: &str) -> (Vec<String>, Vec<String>) {
        let t = |k| self.t(k).to_owned();
        let pairs: Vec<(String, String)> = match key {
            "console" => vec![("series-x".into(), t("v_series_x")), ("series-s".into(), t("v_series_s"))],
            "language" => [
                ("auto", t("v_lang_auto")),
                ("en", "English".into()),
                ("pt-BR", "Português (Brasil)".into()),
                ("es", "Español".into()),
                ("de", "Deutsch".into()),
                ("fr", "Français".into()),
                ("pl", "Polski".into()),
                ("tr", "Türkçe".into()),
                ("zh-CN", "中文 (简体)".into()),
                ("zh-TW", "中文 (繁體)".into()),
            ]
            .into_iter()
            .map(|(v, l)| (v.to_owned(), l))
            .collect(),
            "prompts" => vec![("auto".into(), t("v_prompts_auto")), ("xbox".into(), t("v_xbox")), ("playstation".into(), t("v_playstation")), ("nintendo".into(), t("v_nintendo")), ("keys".into(), t("v_keys"))],
            "window_mode" => vec![("borderless".into(), t("v_borderless")), ("fullscreen".into(), t("v_fullscreen")), ("windowed".into(), t("v_windowed"))],
            // The monitors of the desktop: the primary first (Windows' own choice), then each by
            // its number, size and name.
            "monitor" => {
                let all = system::displays();
                let mut v = vec![("primary".to_owned(), t("v_mon_primary"))];
                for (i, d) in all.iter().enumerate() {
                    let mut label = fmt(&t("v_mon_n"), &[&(i + 1).to_string(), &d.width.to_string(), &d.height.to_string(), &d.hz.to_string()]);
                    if !d.name.is_empty() {
                        label = format!("{label}, {}", d.name);
                    }
                    if d.primary {
                        label = format!("{label} ({})", t("v_mon_is_primary"));
                    }
                    v.push((d.device.clone(), label));
                }
                v
            }
            "resolution" => {
                // On a monitor that is not 16:9 (ultrawide), the sizes of its own shape come
                // first, as full screen; the others keep their shape with black bars.
                let aspect = |s: &str| {
                    let (w, h) = s.split_once('x').unwrap_or(("16", "9"));
                    w.parse::<f64>().unwrap_or(16.0) / h.parse::<f64>().unwrap_or(9.0).max(1.0)
                };
                let screen = self
                    .hw
                    .as_ref()
                    .filter(|h| h.screen_w > 0 && h.screen_h > 0)
                    .map(|h| f64::from(h.screen_w) / f64::from(h.screen_h))
                    .filter(|a| (a - 16.0 / 9.0).abs() > 0.05);
                let mut sizes: Vec<&str> = RES_SIZES.to_vec();
                if let Some(a) = screen {
                    sizes.sort_by_key(|s| (aspect(s) - a).abs() >= 0.05);
                }
                // The monitor's own size, whatever it is (2560x1600, 5120x2160), where the game
                // takes it: always full screen.
                let monitor = system::monitor_resolution(self.s.get("monitor"))
                    .map(|m| ("monitor".to_owned(), fmt(&t("v_res_monitor"), &[&m.replace('x', " × ")])));
                std::iter::once(("default".to_owned(), t("v_res_default")))
                    .chain(monitor)
                    .chain(sizes.into_iter().map(|s| {
                        let shape = match s {
                            "3840x2160" => " (4K)",
                            "5120x2160" | "3840x1600" | "3440x1440" | "2560x1080" => " (21:9)",
                            "5120x1440" | "3840x1080" => " (32:9)",
                            _ => "",
                        };
                        let fit = match screen {
                            Some(a) if (aspect(s) - a).abs() < 0.05 => format!(", {}", t("v_res_full")),
                            Some(_) => format!(", {}", t("v_res_bars")),
                            None => String::new(),
                        };
                        (s.to_owned(), format!("{}{shape}{fit}", s.replace('x', " × ")))
                    }))
                    .collect()
            }
            "frame_rate" => ["30", "40", "60"].iter().map(|v| ((*v).to_owned(), format!("{v} FPS"))).collect(),
            "upscaler" => {
                let mut v = Vec::new();
                if self.has_nvidia {
                    for m in ["native", "ultra quality", "quality", "balanced", "performance", "ultra performance"] {
                        let key = format!("v_dlss_{}", m.replace(' ', "_"));
                        v.push((format!("dlss {m}"), self.t(&key).to_owned()));
                    }
                }
                for m in ["native", "ultra quality", "quality", "balanced", "performance", "ultra performance"] {
                    let key = format!("v_fsr_{}", m.replace(' ', "_"));
                    v.push((format!("fsr {m}"), self.t(&key).to_owned()));
                }
                v.push(("game taa".into(), t("v_game_taa")));
                v
            }
            "fsr_version" => vec![("newest".into(), t("v_newest")), ("3.1".into(), "FSR 3.1".into())],
            // Clancy 1.9: the DLSS upscaler's version; an older one is fetched when picked.
            "dlss_version" => vec![
                ("newest".into(), format!("{} ({})", t("v_newest"), deps::DLSS_VERSION)),
                (deps::DLSS_OLDER[0].0.into(), deps::DLSS_OLDER[0].0.into()),
                (deps::DLSS_OLDER[1].0.into(), format!("{} ({})", deps::DLSS_OLDER[1].0, t("v_dlss_cnn"))),
            ],
            "sharpening" => {
                let mut v = vec![("default".to_owned(), t("v_sharp_default")), ("off".to_owned(), t("v_off_f"))];
                for x in ["0.2", "0.4", "0.6", "0.8"] {
                    v.push((x.to_owned(), self.num(x)));
                }
                v.push(("1".to_owned(), format!("1 ({})", t("v_max"))));
                v
            }
            "fg_backend" => vec![("ngx".into(), t("v_fg_clancy")), ("streamline".into(), "NVIDIA Streamline".into())],
            "frame_generation" => {
                let mut v = vec![
                    ("off".to_owned(), t("v_off_f")),
                    ("fsr 2x".to_owned(), "FSR 2×".to_owned()),
                    ("mvfg 2x".to_owned(), "MVFG 2×".to_owned()),
                    ("mvfg 3x".to_owned(), "MVFG 3×".to_owned()),
                    ("mvfg 4x".to_owned(), "MVFG 4×".to_owned()),
                ];
                // On RTX 40 and 50 cards NVIDIA's own frame generation is the recommended one (it
                // runs on their hardware); Intel XeSS on every other card (1.7.2).
                let rtx = self.hw.as_ref().and_then(|h| system::rtx_series(&h.gpu)).unwrap_or(0);
                let dlss_first = self.has_nvidia && rtx >= 4;
                if self.has_nvidia {
                    // 3x and 4x: NVIDIA's multi frame generation, RTX 50 cards' own (the driver's
                    // DLSSG.MultiFrameCountMax; the layer keeps to it on any other card).
                    let most: &[&str] = if rtx >= 5 { &["2", "3", "4"] } else { &["2"] };
                    let note = if dlss_first { format!(" ({})", t("v_recommended")) } else { String::new() };
                    for &n in most {
                        v.push((format!("dlss {n}x"), format!("DLSS {n}×{note}")));
                    }
                }
                if play::has_xess(self.root.layer.as_ref()) {
                    // 3x and 4x are Intel's on its own cards only; elsewhere the library gives 2x.
                    let most: &[&str] = if self.has_intel_mfg { &["2", "3", "4"] } else { &["2"] };
                    // The recommended frame generation but on RTX 40 and 50 cards (the user, 1.7.1-1.7.2).
                    let note = if dlss_first { String::new() } else { format!(" ({})", t("v_recommended")) };
                    for &n in most {
                        v.push((format!("xess {n}x"), format!("Intel XeSS {n}×{note}")));
                    }
                }
                v
            }
            "texture_detail" => vec![("full".into(), t("v_full")), ("1 level down".into(), t("v_1down")), ("2 levels down".into(), t("v_2down"))],
            "stream_budget" => std::iter::once(("default".to_owned(), t("v_default")))
                .chain(["3977", "3500", "3000", "2800", "2500", "2200"].iter().map(|v| ((*v).to_owned(), format!("{v} MB"))))
                .collect(),
            "texture_upgrades" => std::iter::once(("default".to_owned(), t("v_upgrades_default")))
                .chain(["10", "20", "40"].iter().map(|v| ((*v).to_owned(), (*v).to_owned())))
                .collect(),
            "input" => vec![("auto".into(), t("v_auto")), ("mnk".into(), t("v_mnk")), ("pad".into(), t("v_pad"))],
            "mouse_sens" => ["0.5", "0.75", "1.0", "1.25", "1.5", "2.0"]
                .iter()
                .map(|v| ((*v).to_owned(), if *v == "1.0" { format!("{} ({})", self.num(v), t("v_sens_default")) } else { self.num(v) }))
                .collect(),
            "audio_lock" => vec![("auto".into(), t("v_auto")), ("on".into(), t("v_on")), ("off".into(), t("v_off"))],
            "pipeline_wait" => vec![("off".into(), t("v_off_f")), ("4".into(), "4 ms".into()), ("8".into(), "8 ms".into()), ("16".into(), "16 ms".into())],
            _ => Vec::new(),
        };
        pairs.into_iter().unzip()
    }

    // ---- PLAY ----

    /// PLAY from its check `from` on: 0 the game's file, 1 the memory, 2 the Agility SDK, 3
    /// a game already running, 4 NVIDIA's shader heap, 5 the start. A question stops it; its
    /// Yes goes on from the next check.
    fn play(&mut self, ctx: &egui::Context, from: u8) {
        let Some(layer) = self.root.layer.clone() else { return };
        // Clancy 1.9: a card without what the game's pipelines need, said plainly, rather than
        // the game closing at once with no word.
        if from == 0 && self.hw.as_ref().is_some_and(|h| h.unsupported) {
            let gpu = self.hw.as_ref().map_or_else(String::new, |h| h.gpu.clone());
            self.say(fmt(self.t("m_gpu_unsupported"), &[&gpu]), Kind::Error);
            return;
        }
        if from == 0 {
            match self.game_state() {
                GameExe::Ok => {}
                other => {
                    self.sheet = Sheet::Saves;
                    let msg = match other {
                        GameExe::Empty(n) => fmt(self.t("m_game_empty"), &[&paths::format_bytes(n)]),
                        GameExe::Cloud => self.t("m_game_cloud").to_owned(),
                        _ => self.t("m_folder").to_owned(),
                    };
                    self.say(msg, Kind::Warning);
                    return;
                }
            }
        }
        if from <= 1
            && self.s.on("memory_check")
            && let Some((w, block)) = system::memory_check(self.lang)
        {
            // Under 32 GB the game runs out of memory for sure: not started; Windows' page file
            // settings offered (Tools, Memory check turns the check off).
            if block {
                self.ask(w, Kind::Error, Then::VirtualMemory);
            } else {
                self.ask(w, Kind::Warning, Then::Play(2));
            }
            return;
        }
        if from <= 2 && !play::has_agility(Some(&layer)) {
            self.sheet = Sheet::Perf;
            self.ask(self.t("m_agility"), Kind::Warning, Then::Play(3));
            return;
        }
        if from <= 3 {
            let here = paths::game_processes_of(&layer.exe);
            if !here.is_empty() {
                self.ask(self.t("m_running_here"), Kind::Warning, Then::EndGame(here));
                return;
            }
            if paths::game_running() {
                self.ask(self.t("m_running"), Kind::Warning, Then::Play(4));
                return;
            }
        }
        if from <= 4 && self.nv_heap(&layer) {
            return;
        }
        // The first start of a version that translates many shaders again (`clancy.exe
        // shader-key`, the translator's version the shader cache keys on): said once.
        if from <= 5
            && let Some(key) = play::shader_key(&layer)
            && self.s.get("shaders_seen") != key.version
        {
            let notice = play::shaders_notice(self.s.get("shaders_seen"), &key);
            self.s.set("shaders_seen", &key.version);
            if notice {
                self.say_then(self.t("m_shaders"), Kind::Info, Then::Play(6));
                return;
            }
        }
        // Resizable BAR off: said once (the Status panel keeps it); the game starts all the same.
        // Only when the card's own BAR is off: on with no way to map it is no BIOS matter.
        if from <= 6
            && self.hw.as_ref().is_some_and(|h| h.rebar == Some(false) && h.bar == Some(false) && !h.bar_none)
            && self.s.get("rebar_seen").is_empty()
        {
            self.s.set("rebar_seen", "1");
            self.say_then(fmt(self.t("m_rebar"), &[self.t("rebar_tip")]), Kind::Info, Then::Play(7));
            return;
        }
        // [larp-leapfrog] The overlap written off where the fork's file does not name it, so that
        // what the Performance panel shows is what runs.
        if let Err(e) = fork::ensure_explicit(&layer.bin) {
            eprintln!("{}: {e}", fork::ENV_FILE);
        }
        self.fork_env = fork::ForkEnv::load(&layer.bin.join(fork::ENV_FILE));
        self.save_choices();
        // [medicion] A benchmark before it is archived; this one labelled if it is one.
        let logs = layer.home.join("logs");
        let _ = medicion::archive(&logs);
        let started = if self.bench_at.take().is_some_and(|t| t.elapsed().as_secs() < 300) {
            match medicion::prepare(&logs, &self.s, &paths::stamp_now(), self.s.on("lf_bench_camera"), self.root.shown_version()) {
                Ok(env) => play::start_with(&self.s, &layer, &env),
                Err(e) => Err(e.into()),
            }
        } else {
            play::start(&self.s, &layer)
        };
        match started {
            // Choices that did not reach the game are said, and the launcher stays to say it.
            Ok(unwritten) if !unwritten.is_empty() => {
                self.say(fmt(self.t("m_game_not_written"), &[&unwritten.join(", ")]), Kind::Warning);
            }
            Ok(_) => {
                if self.s.on("close_on_play") {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Err(e) => {
                self.say(fmt(self.t("m_failed"), &[&e.to_string()]), Kind::Error);
            }
        }
    }

    /// NVIDIA's shader heap for `clancy.exe`: asked about while it is under 1 GB (and once more
    /// after a crash with the card stopped, where it was declined). Once set it is read again
    /// at each start: installing or changing the NVIDIA driver drops the profile, and the heap
    /// is back at 512 MB with nothing said before the game. Never blocks the start: true when
    /// it asks, the start going on from either answer.
    fn nv_heap(&mut self, layer: &crate::paths::Layer) -> bool {
        let mut again = false;
        if self.s.get("nv_heap") == "declined"
            && let Some(crash) = services::last_crash(Some(layer))
            && services::is_gpu_crash(&crash.what)
            && self.s.get("nv_heap_crash").parse::<i64>().unwrap_or(0) < crash.when
        {
            self.s.set("nv_heap_crash", crash.when.to_string());
            again = true;
        }
        let lost = self.s.get("nv_heap") == "done";
        if (self.s.get("nv_heap") != "ask" && !lost && !again) || !self.has_nvidia {
            return false;
        }
        let Some(mb) = services::nv_heap_mb(layer) else { return false };
        if mb >= 1024 {
            self.s.set("nv_heap", "done");
            return false;
        }
        // Set before and gone now: asked as at first ("No" declines it, as there).
        self.s.set("nv_heap", "ask");
        let first = if again {
            "m_nv_heap_crash"
        } else if lost {
            "m_nv_heap_lost"
        } else {
            ""
        };
        let ask = if first.is_empty() { self.t("m_nv_heap").to_owned() } else { format!("{}\n\n{}", self.t(first), self.t("m_nv_heap")) };
        self.ask_or(ask, Kind::Info, Then::NvHeap(true), Then::NvHeap(false));
        true
    }

    // ---- background work ----

    fn start_task(&mut self, work: Work) {
        if self.task.is_some() {
            return;
        }
        let Some(layer) = self.root.layer.clone() else { return };
        let progress: Progress = Arc::new(Mutex::new(String::new()));
        let (tx, rx) = channel();
        let p = progress.clone();
        let root = self.root.clone();
        // Said after a download that never reached its server (a network or provider blocking it).
        let blocked = self.t("m_net_blocked").to_owned();
        let told = move |e: anyhow::Error| if clancy_net::unreachable(&e) { format!("{e:#}\n\n{blocked}") } else { format!("{e:#}") };
        match &work {
            Work::Deps(sets) => {
                let sets = sets.clone();
                std::thread::spawn(move || {
                    let mut lines = Vec::new();
                    for set in sets {
                        match deps::install(&layer.bin, set, &p) {
                            Ok(mut done) => lines.append(&mut done),
                            Err(e) => {
                                let _ = tx.send(Err(format!("{}{}", lines.iter().map(|l| format!("{l}
")).collect::<String>(), told(e))));
                                return;
                            }
                        }
                    }
                    let _ = tx.send(Ok(Done::Lines(lines)));
                });
            }
            Work::Update(release) => {
                let release = release.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(update::install(&root, &release, &p).map(|()| Done::Lines(Vec::new())).map_err(told));
                });
            }
            Work::MoveCache(from, to) => {
                let (from, to) = (from.clone(), to.clone());
                std::thread::spawn(move || {
                    let _ = tx.send(paths::move_cache(&from, &to, &p).map(|()| Done::Lines(Vec::new())).map_err(|e| e.to_string()));
                });
            }
            Work::OptiScaler(part, streamline) => {
                let (part, streamline) = (*part, *streamline);
                std::thread::spawn(move || {
                    let mut lines = Vec::new();
                    if streamline {
                        match deps::install(&layer.bin, deps::Set::Streamline, &p) {
                            Ok(mut done) => lines.append(&mut done),
                            Err(e) => {
                                let _ = tx.send(Err(told(e)));
                                return;
                            }
                        }
                    }
                    let result = optiscaler::install(&layer.bin, part, &p).map(|mut done| {
                        lines.append(&mut done);
                        lines
                    });
                    let _ = tx.send(result.map(Done::Lines).map_err(told));
                });
            }
            Work::Prepare(source) => {
                let (source, tests) = (source.clone(), self.s.on("update_tests"));
                std::thread::spawn(move || {
                    let r = match source {
                        Source::Zip(zip) => adopt::prepare_zip(&zip, &p).map(Done::Prepared),
                        Source::GitHub => adopt::latest_release(tests).and_then(|rel| match rel {
                            Some(rel) => adopt::prepare_release(&rel, &p).map(Done::Prepared),
                            None => Ok(Done::NoRelease),
                        }),
                    };
                    let _ = tx.send(r.map_err(|e| format!("{e:#}")));
                });
            }
            Work::Adopt(prepared) => {
                let (prepared, stamp) = (prepared.clone(), paths::stamp_now());
                std::thread::spawn(move || {
                    let r = adopt::install(&root, &prepared, &stamp, &p);
                    prepared.discard();
                    let _ = tx.send(r.map(Done::Installed).map_err(|e| format!("{e:#}")));
                });
            }
            Work::NativeKeys(on, _) => {
                let on = *on;
                let game = PathBuf::from(self.s.get("game_dir").trim());
                std::thread::spawn(move || {
                    let result = if on { nativekeys::install(&layer.bin, &game, &p) } else { nativekeys::uninstall(&layer.bin, &game) };
                    let _ = tx.send(result.map(Done::Lines).map_err(told));
                });
            }
            Work::BackToClancy => {
                let stamp = paths::stamp_now();
                std::thread::spawn(move || {
                    let _ = tx.send(adopt::restore(&root.dir, &stamp).map(Done::Restored).map_err(|e| format!("{e:#}")));
                });
            }
        }
        self.task = Some(Task { work, progress, done: rx });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        self.poll_prepare();
        self.poll19(ctx);
        if let Some(rx) = &self.hw_rx
            && let Ok(hw) = rx.try_recv()
        {
            self.hw = Some(hw);
            self.hw_rx = None;
            if self.reco_pending_first {
                self.reco_pending_first = false;
                self.s.set("reco_version", system::RECO_VERSION);
                self.recommend(true, false);
            } else if self.s.get("reco_version") != system::RECO_VERSION {
                // A launcher updated past a change of the suggestion: offered once again.
                self.s.set("reco_version", system::RECO_VERSION);
                self.recommend(false, true);
            }
        }
        if let Check::Checking(rx) = &self.check
            && let Ok(r) = rx.try_recv()
        {
            let mine = update::order_of(self.root.shown_version());
            self.check = match r {
                Ok(Some(rel)) if mine.is_some_and(|m| rel.order > m) => Check::New(rel),
                Ok(_) => Check::Latest,
                Err(e) => Check::Failed(e),
            };
        }
        let finished = self.task.as_ref().and_then(|t| t.done.try_recv().ok());
        if let Some(result) = finished {
            let task = self.task.take();
            match (task.map(|t| t.work), result) {
                (Some(Work::NativeKeys(on, quiet)), result) => match result {
                    Ok(_) if on => {
                        self.s.set("native_keys_version", nativekeys::VERSION);
                        if !quiet {
                            self.say(fmt(self.t("m_keys_done"), &[nativekeys::VERSION]), Kind::Info);
                        }
                    }
                    Ok(_) => {
                        self.s.set("native_keys_version", "");
                        self.say(self.t("m_keys_removed").to_owned(), Kind::Info);
                    }
                    Err(e) => self.say(fmt(self.t("m_keys_failed"), &[&e]), Kind::Warning),
                },
                (Some(Work::Prepare(_)), Ok(Done::NoRelease)) => self.say(self.t("m_adopt_none"), Kind::Info),
                (Some(Work::Prepare(_)), Ok(Done::Prepared(p))) => {
                    let mut ask = fmt(self.t("m_adopt_ask"), &[&p.version, &p.from, &self.root.version]);
                    if p.hash == adopt::Hash::Missing {
                        ask = format!("{}\n\n{ask}", self.t("m_adopt_nohash"));
                    }
                    let kind = if p.hash == adopt::Hash::Missing { Kind::Warning } else { Kind::Question };
                    self.ask_or(ask, kind, Then::Adopt(p.clone()), Then::Discard(p));
                }
                (Some(Work::Prepare(_)), Err(e)) => self.say(fmt(self.t("m_adopt_bad"), &[&e]), Kind::Warning),
                (Some(Work::Adopt(_)), Ok(Done::Installed(i))) => {
                    let backup = i.backup.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    self.s.set("lf_installed", format!("{}|{backup}", i.version));
                    let mut done = fmt(self.t("m_adopt_done"), &[&i.version, &format!("backups\\{backup}")]);
                    if i.blocked {
                        done = format!("{done}\n\n{}", self.t("m_adopt_blocked"));
                    }
                    self.say_then(done, Kind::Info, Then::Relaunch);
                }
                (Some(Work::Adopt(_)), Err(e)) => self.say(fmt(self.t("m_adopt_bad"), &[&e]), Kind::Warning),
                (Some(Work::BackToClancy), Ok(Done::Restored(r))) => {
                    let name = |p: &std::path::Path| p.file_name().map(|n| format!("backups\\{}", n.to_string_lossy())).unwrap_or_default();
                    self.root = Root::at(&self.root.dir);
                    self.check = Check::Dev;
                    self.installed = None;
                    self.fork_exe = None;
                    self.fork_exe_rx = Self::check_fork_exe(&self.root);
                    self.say(fmt(self.t("m_back_done"), &[&self.root.version, &name(&r.from), &name(&r.fork)]), Kind::Info);
                }
                (Some(Work::BackToClancy), Err(e)) => self.say(fmt(self.t("m_back_bad"), &[&e]), Kind::Warning),
                (Some(Work::Update(rel)), Ok(_)) => {
                    self.say_then(fmt(self.t("m_update_done"), &[&rel.version_text()]), Kind::Info, Then::Relaunch);
                }
                (Some(Work::Update(_)), Err(e)) => {
                    self.say(fmt(self.t("m_update_bad"), &[&e]), Kind::Warning);
                }
                (Some(Work::Deps(_)), Err(e)) => {
                    self.say(e, Kind::Warning);
                }
                (Some(Work::MoveCache(_, to)), Ok(_)) => {
                    self.cache_mb = None;
                    self.say(fmt(self.t("m_cache_moved"), &[&to.display().to_string()]), Kind::Info);
                }
                (Some(Work::MoveCache(..)), Err(e)) => {
                    self.cache_mb = None;
                    self.say(fmt(self.t("m_cache_move_bad"), &[&e]), Kind::Warning);
                }
                (Some(Work::OptiScaler(part, _)), result) => {
                    self.mods_view = None;
                    match (part, result) {
                        (optiscaler::Part::OptiScaler, Ok(_)) => self.say(fmt(self.t("m_os_done"), &[optiscaler::VERSION]), Kind::Info),
                        (optiscaler::Part::Unlocker, Ok(_)) => self.say(fmt(self.t("m_mfg_done"), &[optiscaler::UNLOCKER_VERSION]), Kind::Info),
                        (_, Err(e)) => self.say(fmt(self.t("m_os_failed"), &[&e]), Kind::Warning),
                    }
                }
                (Some(Work::Deps(_)), Ok(Done::Lines(lines))) => {
                    self.say(fmt(self.t("m_deps_done"), &[&lines.join("
")]), Kind::Info);
                }
                _ => {}
            }
        }
        if let Some((rx, key)) = &self.folder_rx
            && let Ok(picked) = rx.try_recv()
        {
            let key = *key;
            self.folder_rx = None;
            match (picked, key) {
                (Some(p), "cache_dir") => self.cache_folder_chosen(p),
                (Some(p), "import") => self.import_picked(&p),
                (Some(p), _) => self.s.set("game_dir", p.display().to_string().trim_end_matches('\\')),
                (None, _) => {}
            }
        }
        if let Some(rx) = &self.zip_rx
            && let Ok((zip, auto)) = rx.try_recv()
        {
            self.zip_rx = None;
            match zip {
                Some(zip) => self.start_task(Work::Prepare(Source::Zip(zip))),
                None if auto => self.say(self.t("m_adopt_nozip"), Kind::Info),
                None => {}
            }
        }
        if let Some(rx) = &self.fork_exe_rx
            && let Ok(is) = rx.try_recv()
        {
            self.fork_exe = is;
            self.fork_exe_rx = None;
        }
        if let Some(rx) = &self.vram_rx {
            // The newest read (several may wait after a pause).
            while let Ok(v) = rx.try_recv() {
                self.vram = Some(v);
            }
        }
        if let Some(rx) = &self.last_rx
            && let Ok((run, at)) = rx.try_recv()
        {
            self.last = run;
            self.last_at = at;
            self.last_rx = None;
        }
        if let Some(rx) = &self.tdr.1
            && let Ok(code) = rx.try_recv()
        {
            self.tdr = (Some(paths::tdr_delay()), None);
            match code {
                Some(0) => self.say(self.t("m_tdr_done"), Kind::Info),
                Some(_) => self.say(self.t("m_tdr_failed"), Kind::Error),
                // The Administrator question declined: nothing changed, nothing to say.
                None => {}
            }
        }
        // Windows holding the PC below its speed (battery saver, the battery, a saving plan or
        // power mode): a note on the cockpit while it lasts, read again every few seconds.
        if self.power.0.is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(5)) {
            self.power = (Some(std::time::Instant::now()), system::power_limit());
        }
        // This folder's game, looked for once a second (a process list each frame would cost).
        if let Some(layer) = &self.root.layer
            && self.running.0.is_none_or(|at| at.elapsed() >= std::time::Duration::from_secs(1))
        {
            self.running = (Some(std::time::Instant::now()), paths::game_processes_of(&layer.exe));
        }
        // [larp-leapfrog] The window rests while nothing moves: woken each second only while this
        // folder's game runs, so that "Terminar juego" turns back into PLAY when it ends.
        if !self.running.1.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
        if self.task.is_some() || matches!(self.check, Check::Checking(_)) || self.hw_rx.is_some() || self.folder_rx.is_some() || self.fork_exe_rx.is_some() || self.last_rx.is_some() || self.tdr.1.is_some() || self.zip_rx.is_some() || self.preparing.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }

    fn on_update(&mut self) {
        let Check::New(rel) = &self.check else {
            self.start_check();
            return;
        };
        let rel = rel.clone();
        let bytes = clancy_net::size(&rel.zip_url()).unwrap_or(18 << 20);
        let mb = ((bytes as f64) / f64::from(1u32 << 20)).round().max(1.0);
        let ask = fmt(self.t("m_update"), &[self.root.shown_version(), &rel.version_text(), &format!("{mb:.0}")]);
        self.ask(ask, Kind::Question, Then::Update(rel));
    }

    /// Ctrl+1/2/3 open the panels, Escape closes the one open; Enter is PLAY on the cockpit.
    fn keys(&mut self, ctx: &egui::Context) -> bool {
        let mut play = false;
        let quiet = !egui::Popup::is_any_open(ctx) && self.dialogs.is_empty();
        ctx.input(|i| {
            if i.modifiers.ctrl && !i.modifiers.alt {
                for (k, sheet) in [(egui::Key::Num1, Sheet::Saves), (egui::Key::Num2, Sheet::Perf), (egui::Key::Num3, Sheet::Settings)] {
                    if i.key_pressed(k) {
                        self.sheet = if self.sheet == sheet { Sheet::None } else { sheet };
                    }
                }
            } else if i.key_pressed(egui::Key::Escape) && quiet && self.sheet != Sheet::None {
                self.sheet = Sheet::None;
            } else if i.key_pressed(egui::Key::Enter) && !i.modifiers.any() {
                play = true;
            }
        });
        play && quiet && self.sheet == Sheet::None && self.task.is_none() && self.folder_rx.is_none()
    }
}
// ---- [larp-leapfrog] the fork's work: the last run, the saves, the switches ----

impl App {
    /// The last run's log read on a thread of its own (once at the start, then when it changed
    /// and the game is done writing it: not while a game runs).
    fn read_last_run(&mut self, ctx: &egui::Context) {
        let Some(layer) = &self.root.layer else { return };
        if self.last_rx.is_some() {
            return;
        }
        let log = layer.home.join("logs").join("play.log");
        // [medicion] A finished benchmark's log copied to logs\bench (not while a game runs).
        if paths::game_processes_of(&layer.exe).is_empty() {
            let _ = medicion::archive(&layer.home.join("logs"));
        }
        let (tx, rx) = channel();
        let wake = ctx.clone();
        std::thread::spawn(move || {
            let at = std::fs::metadata(&log).and_then(|m| m.modified()).ok();
            let _ = tx.send((lastrun::read(&log), at));
            wake.request_repaint();
        });
        self.last_rx = Some(rx);
    }

    /// When the window gets the focus back: the log read again if a game wrote it since (and has
    /// been quiet for 10 s), the fork's file again (it can be edited by hand).
    fn on_focus(&mut self, ctx: &egui::Context) {
        let Some(layer) = self.root.layer.clone() else { return };
        self.fork_env = fork::ForkEnv::load(&layer.bin.join(fork::ENV_FILE));
        let log = layer.home.join("logs").join("play.log");
        let Ok(at) = std::fs::metadata(&log).and_then(|m| m.modified()) else { return };
        let quiet = at.elapsed().is_ok_and(|e| e.as_secs() >= 10);
        if Some(at) != self.last_at && quiet && !paths::game_running() {
            self.read_last_run(ctx);
        }
    }

    /// The title's data folder (`data\<title>`), where `saves` and its backups are.
    fn title_dir(&self) -> Option<PathBuf> {
        let layer = self.root.layer.as_ref()?;
        Some(fork::title_dir(&layer.home, paths::title_id(self.s.get("game_dir")).as_deref()))
    }

    /// The saves backed up by hand into `data\<title>\saves_respaldo_<time>`.
    fn backup_now(&mut self) {
        let Some(title) = self.title_dir() else {
            self.say(self.t("m_no_layer"), Kind::Warning);
            return;
        };
        let id = title.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match fork::backup_saves(&title, &paths::stamp_now(), "") {
            Ok(Some(to)) => self.say(fmt(self.t("m_sv_done"), &[&to.display().to_string()]), Kind::Info),
            Ok(None) => self.say(fmt(self.t("m_sv_none"), &[&id]), Kind::Info),
            Err(e) => self.say(fmt(self.t("m_sv_failed"), &[&e.to_string()]), Kind::Warning),
        }
    }

    /// Asks before a backup's saves are put in place.
    fn ask_restore(&mut self, name: &str, saves: PathBuf) {
        if paths::game_running() {
            self.say(self.t("m_close_game"), Kind::Warning);
        } else {
            self.ask(fmt(self.t("m_sv_restore"), &[name]), Kind::Question, Then::Restore(saves));
        }
    }

    /// [larp-leapfrog] Whether this is a release folder of Clancy rather than of the fork: its
    /// `bin\clancy.exe` is not the fork's, or there is no `LEAPFROG_VERSION` beside the launcher.
    /// The fork can be installed over it then.
    fn needs_fork(&self) -> bool {
        self.root.packaged && (self.fork_exe == Some(false) || self.root.fork_version.is_none())
    }

    /// The fork installed over this folder can be taken back: a backup of Clancy's files is there.
    fn can_go_back(&self) -> Option<PathBuf> {
        if !self.root.packaged || (self.root.fork_version.is_none() && self.fork_exe != Some(true)) {
            return None;
        }
        adopt::clancy_backups(&self.root.dir).pop()
    }

    /// Whether the fork is being fetched, unzipped or installed, or Clancy put back.
    fn adopting(&self) -> bool {
        self.zip_rx.is_some() || self.task.as_ref().is_some_and(|t| matches!(t.work, Work::Prepare(_) | Work::Adopt(_) | Work::BackToClancy))
    }

    /// What the fork's install is doing, for the window.
    fn adopt_progress(&self) -> Option<String> {
        if self.zip_rx.is_some() {
            return Some(self.t("adopt_picking").to_owned());
        }
        let task = self.task.as_ref()?;
        let what = match task.work {
            Work::Prepare(_) => self.t("adopt_preparing"),
            Work::Adopt(_) => self.t("adopt_installing"),
            Work::BackToClancy => self.t("back_working"),
            _ => return None,
        };
        let p = task.progress.lock().map(|p| p.clone()).unwrap_or_default();
        Some(if p.is_empty() { format!("{what}…") } else { format!("{what}… {p}") })
    }

    /// "Install from a downloaded zip": Windows' dialog in Downloads, the newest
    /// `larp-leapfrog-*.zip` there filled in; where the dialog does not open, that zip.
    fn adopt_from_zip(&mut self) {
        if self.adopting() || self.task.is_some() {
            return;
        }
        let title = self.t("adopt_pick_title").to_owned();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let dir = adopt::downloads();
            let newest = dir.as_deref().and_then(adopt::newest_zip);
            let answer = match paths::pick_zip(&title, dir.as_deref(), newest.as_deref()) {
                paths::Picked::File(p) => (Some(p), false),
                paths::Picked::Cancelled => (None, false),
                paths::Picked::Failed(_) => (newest, true),
            };
            let _ = tx.send(answer);
        });
        self.zip_rx = Some(rx);
    }

    /// "Install larp-leapfrog in this folder" from GitHub: the newest release (a test build where
    /// the test channel is on or nothing else is published).
    fn adopt_from_github(&mut self) {
        if !self.adopting() && self.task.is_none() {
            self.start_task(Work::Prepare(Source::GitHub));
        }
    }

    /// "Back to Clancy", asked first.
    fn ask_back(&mut self) {
        let Some(b) = self.can_go_back() else { return };
        let name = b.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.ask(fmt(self.t("m_back_ask"), &[&format!("backups\\{name}")]), Kind::Question, Then::BackToClancy);
    }

    /// At the first start after the fork was installed over this folder: said once.
    fn offer_installed(&mut self) {
        let note = self.s.get("lf_installed").to_owned();
        if note.is_empty() {
            return;
        }
        self.s.set("lf_installed", "");
        let (version, backup) = note.split_once('|').unwrap_or((note.as_str(), ""));
        if self.root.fork_version.as_deref() != Some(version) {
            return;
        }
        self.installed = Some(version.to_owned());
        let mut text = fmt(self.t("m_adopt_welcome"), &[version, &format!("backups\\{backup}")]);
        if self.root.dir.join(adopt::CLANCY_LAUNCHER).is_file() {
            text = format!("{text}\n\n{}", self.t("m_adopt_blocked"));
        }
        self.say(text, Kind::Info);
    }

    fn restore_saves(&mut self, backup: &std::path::Path) {
        if paths::game_running() {
            self.say(self.t("m_close_game"), Kind::Warning);
            return;
        }
        let Some(title) = self.title_dir() else { return };
        match fork::restore_saves(&title, backup, &paths::stamp_now()) {
            Ok(aside) => {
                let was = aside.map_or_else(|| "-".to_owned(), |a| a.display().to_string());
                self.say(fmt(self.t("m_sv_restored"), &[&was]), Kind::Info);
            }
            Err(e) => self.say(fmt(self.t("m_sv_failed"), &[&e.to_string()]), Kind::Warning),
        }
    }

    /// A new folder for the shader cache (upstream 1.8): kept, and what the old one holds
    /// offered to move there (a cache left behind means every shader compiled again).
    fn cache_folder_chosen(&mut self, to: PathBuf) {
        let Some(layer) = self.root.layer.clone() else { return };
        let from = paths::cache_dir(&layer.home, self.s.get("cache_dir"));
        if paths::nested(&from, &to) && from != to {
            self.say(self.t("m_cache_nested"), Kind::Warning);
            return;
        }
        if to == layer.home.join("cache") {
            self.s.set("cache_dir", "");
        } else {
            self.s.set("cache_dir", to.display().to_string().trim_end_matches('\\'));
        }
        self.cache_mb = None;
        let mb = paths::folder_mb(&from);
        if from != to && mb > 0 {
            let ask = fmt(self.t("m_cache_move"), &[&mb.to_string(), &to.display().to_string()]);
            self.ask(ask, Kind::Question, Then::MoveCache(from, to));
        }
    }

    /// The fork's file written (after a switch changed).
    fn save_env(&mut self) {
        let Some(layer) = self.root.layer.clone() else {
            self.say(self.t("m_no_layer"), Kind::Warning);
            return;
        };
        let path = layer.bin.join(fork::ENV_FILE);
        if let Err(e) = self.fork_env.save(&path) {
            self.say(fmt(self.t("m_lf_write"), &[&path.display().to_string(), &e.to_string()]), Kind::Warning);
        }
    }

    /// The draws of a frame (eframe's `ui`, and the preview's).
    pub fn frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.first_frames(&ctx);
        if ctx.input(|i| i.focused) != ctx.data(|d| d.get_temp::<bool>(egui::Id::unique("lf-focused")).unwrap_or(true)) {
            let focused = ctx.input(|i| i.focused);
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique("lf-focused"), focused));
            if focused && self.frames > 3 {
                self.on_focus(&ctx);
            }
        }
        self.poll(&ctx);
        let enter = self.keys(&ctx);
        // The background: the backdrop's veil (or the solid gradient) and the pond's light.
        let screen = ctx.content_rect();
        let glass_on = win_fx::glass_active();
        glass::on(&ctx.layer_painter(egui::LayerId::background()), |cv| glass::background(cv, screen, glass_on));
        egui::Panel::top("title").exact_size(look::TITLE_H).show_separator_line(false).frame(egui::Frame::NONE).show(ui, |ui| self.title_bar(ui));
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| self.cockpit(ui));
        self.sheets(&ctx);
        resize_edges(ui);
        if enter && self.root.layer.is_some() {
            self.play(&ctx, 0);
        }
        if let Some(then) = self.show_dialog(&ctx) {
            self.run(then, &ctx);
            ctx.request_repaint();
        }
        if self.s != self.saved {
            self.save_choices();
        }
    }
}

/// The window's edges and corners resize it (it has no system frame).
/// A time taken as minutes and seconds (`3:07`), as Clancy 1.8.4's launcher says it.
fn clock(d: std::time::Duration) -> String {
    let s = d.as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

fn resize_edges(ui: &mut egui::Ui) {
    use egui::{CursorIcon, ResizeDirection as D, pos2};
    let ctx = ui.ctx().clone();
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false)) {
        return;
    }
    let r = ctx.content_rect();
    let (e, k) = (5.0, 12.0);
    let zones = [
        (egui::Rect::from_min_max(r.min, pos2(r.left() + k, r.top() + k)), D::NorthWest, CursorIcon::ResizeNwSe),
        (egui::Rect::from_min_max(pos2(r.right() - k, r.top()), pos2(r.right(), r.top() + k)), D::NorthEast, CursorIcon::ResizeNeSw),
        (egui::Rect::from_min_max(pos2(r.left(), r.bottom() - k), pos2(r.left() + k, r.bottom())), D::SouthWest, CursorIcon::ResizeNeSw),
        (egui::Rect::from_min_max(pos2(r.right() - k, r.bottom() - k), r.max), D::SouthEast, CursorIcon::ResizeNwSe),
        (egui::Rect::from_min_max(r.min, pos2(r.right(), r.top() + e)), D::North, CursorIcon::ResizeVertical),
        (egui::Rect::from_min_max(pos2(r.left(), r.bottom() - e), r.max), D::South, CursorIcon::ResizeVertical),
        (egui::Rect::from_min_max(r.min, pos2(r.left() + e, r.bottom())), D::West, CursorIcon::ResizeHorizontal),
        (egui::Rect::from_min_max(pos2(r.right() - e, r.top()), r.max), D::East, CursorIcon::ResizeHorizontal),
    ];
    for (n, (rect, dir, cursor)) in zones.into_iter().enumerate() {
        let resp = ui.interact(rect, ui.scope_id().with(("lf-resize", n)), Sense::drag());
        if resp.hovered() || resp.dragged() {
            ctx.set_cursor_icon(cursor);
        }
        if resp.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
            break;
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }

    /// See-through: the window paints its own background (over the backdrop, or opaque).
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }
}

/// The window's icon: the frog on a rounded square of the pond's ink, 32 x 32 (4 x 4 samples a
/// pixel).
pub fn window_icon() -> egui::IconData {
    let n = 32usize;
    let parts = glass::frog_parts(0.0);
    let ink = pal::SOLID_TOP.to_array();
    let mut rgba = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let (mut acc, mut cover) = ([0f32; 3], 0f32);
            for sy in 0..4 {
                for sx in 0..4 {
                    let (fx, fy) = (x as f32 + (sx as f32 + 0.5) / 4.0, y as f32 + (sy as f32 + 0.5) / 4.0);
                    // The rounded square (radius 8).
                    let (cx, cy) = (fx.clamp(8.0, 24.0), fy.clamp(8.0, 24.0));
                    if (fx - cx).powi(2) + (fy - cy).powi(2) > 64.0 {
                        continue;
                    }
                    cover += 1.0 / 16.0;
                    // The frog in the square's middle 26 pixels.
                    let p = egui::pos2((fx - 3.0) / 26.0, (fy - 3.0) / 26.0);
                    let c = glass::frog_color_at(&parts, p).map_or(ink, |c| c.to_array());
                    for i in 0..3 {
                        acc[i] += f32::from(c[i]) / 16.0;
                    }
                }
            }
            if cover <= 0.0 {
                continue;
            }
            let i = (y * n + x) * 4;
            rgba[i..i + 4].copy_from_slice(&[(acc[0] / cover) as u8, (acc[1] / cover) as u8, (acc[2] / cover) as u8, (cover * 255.0) as u8]);
        }
    }
    egui::IconData { rgba, width: n as u32, height: n as u32 }
}
