//! The settings menu as a card, in the performance panels' look: a dark translucent box with rounded corners along an edge of the picture, as tall as
//! the picture less a margin. At its top the build in Clancy's red, the menu's title and the search; its tabs as rounded tags that wrap onto the next
//! line; then the list of the tab's rows (a section's heading small and spaced, with a hairline; a row's label at the left and its value at the right,
//! a switch or the value between two arrows); under it what the row picked does, and at the foot what acts on all of it, and the keys.
//!
//! What it shows is given as a [`MenuView`] (texts and places only: the menu decides, this file paints), and each thing the mouse can click is noted
//! where it is painted ([`hit_at`]).
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use crate::panels::overlay::canvas::{Align, Canvas, Face, Type, measure};
use crate::panels::overlay::medium::{ACCENT, AMBER, LABEL, LINE, QUIET, SOFT, WHITE, ty};

/// A row's control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    /// Off or on, as a switch.
    Switch(bool),
    /// One of a list: the value between two arrows.
    Choice,
    /// Something done, or a single value: a button.
    Button,
}

/// A tag beside a row's value: a warning, a fact, or a quiet word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Warn,
    Info,
    Quiet,
}

/// A line of the list.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuRow {
    /// A section's name over its rows.
    Heading(String),
    /// A setting. `pending`: changed, taking effect at the next start; `dim`: it does nothing as the rest stand, or is fixed elsewhere.
    Setting { label: String, value: String, control: Control, pending: bool, dim: bool, tags: Vec<(String, Mark)> },
}

/// A place among the buttons under the list. The triggers ([`ActionBar::menus`], by index) open a menu; the rest acts at once, but for the arrow beside
/// the one that saves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarSpot {
    Menu(usize),
    Zip,
    /// The cross at the top.
    Close,
    Save,
    /// The arrow beside "save": its menu (restart, close the game).
    SaveMore,
}

impl BarSpot {
    /// The places of a bar with `menus` triggers, left to right: the order Left and Right move in.
    pub fn order(menus: usize) -> Vec<BarSpot> {
        (0..menus).map(BarSpot::Menu).chain([BarSpot::Zip, BarSpot::Save, BarSpot::SaveMore]).collect()
    }

    /// Whether it opens a menu rather than acting.
    pub fn opens_menu(self) -> bool {
        matches!(self, BarSpot::Menu(_) | BarSpot::SaveMore)
    }
}

/// How an entry of a bar's menu is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryLook {
    Plain,
    /// It undoes the player's choices.
    Warn,
    /// A profile: the dot marks the one playing.
    Radio(bool),
}

/// A line of a bar's menu.
#[derive(Clone, Debug, PartialEq)]
pub enum BarLine {
    /// An entry: its label, a hint at its right (may be empty) and its look.
    Entry { label: String, hint: String, look: EntryLook },
    Divider,
}

/// The menu open from the bar's place `from`.
#[derive(Clone, Debug, PartialEq)]
pub struct BarMenu {
    pub from: BarSpot,
    pub header: Option<String>,
    pub lines: Vec<BarLine>,
    /// Which of `lines` has the focus.
    pub focus: Option<usize>,
}

/// The buttons under the list: their labels, the place with the focus, the menu open.
#[derive(Clone, Debug, PartialEq)]
pub struct ActionBar {
    /// The triggers, in order ([`BarSpot::Menu`] indexes them).
    pub menus: Vec<String>,
    pub zip: String,
    pub tools: String,
    pub save: String,
    pub focus: Option<BarSpot>,
    pub open: Option<BarMenu>,
}

/// The reset question over the card: its title, its text, and the two answers, each with its key.
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub title: String,
    pub text: String,
    pub answers: [(String, String); 2],
}

/// The text box over the card: what it is for, the text typed, the keyboard's keys (five lines of ten, then a line of five two wide), the key the pad
/// is on, and how to work it.
#[derive(Clone, Debug, PartialEq)]
pub struct TextBox {
    pub title: String,
    pub text: String,
    pub keys: Vec<String>,
    pub at: usize,
    pub hint: String,
}

/// What the card shows.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuView {
    /// Its size, in percent of the usual, and the text's own scale.
    pub scale: u32,
    pub text: f32,
    /// It lies along the left edge, not the right one.
    pub left: bool,
    /// How much of the game shows through, in percent.
    pub see: u8,
    pub build: String,
    pub title: String,
    /// The switch that shows every setting: its label and whether it is on.
    pub expert: Option<(String, bool)>,
    /// The search box: the words typed (none: closed), and what it says then.
    pub search: Option<(Option<String>, String)>,
    /// The button beside it.
    pub optimize: Option<String>,
    /// What of the head or the foot has the focus.
    pub shortcut: Option<Hit>,
    pub tabs: Vec<String>,
    pub tab: usize,
    /// The tab under the mouse.
    pub hover_tab: Option<usize>,
    /// The list's first line as the menu left it, and whether the row picked may be off it (the wheel moved the page).
    pub top: Option<(usize, bool)>,
    pub rows: Vec<MenuRow>,
    /// Which of `rows` is picked (beyond them: none).
    pub picked: usize,
    /// The row picked: what it is, what it does, the values it takes (each with whether it is the current one), and notes (what comes after a tab in
    /// one is plain help).
    pub about_title: String,
    pub about: String,
    pub values: Vec<(String, bool)>,
    /// The values are said under the help: they are no choice of the row's.
    pub says_values: bool,
    /// The value the cursor is on while one is chosen from the list.
    pub choosing: Option<usize>,
    pub notes: Vec<String>,
    /// What a change did, or that a restart is wanted.
    pub note: String,
    pub bar: Option<ActionBar>,
    /// What the keys do, and their names.
    pub keys: Vec<(String, String)>,
    /// A switch's two words.
    pub on: String,
    pub off: String,
    pub question: Option<Question>,
    pub text_box: Option<TextBox>,
}

/// Where in a row the mouse is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Label,
    Tag,
    Back,
    Value,
    On,
}

/// What lies under a point of the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    More,
    Optimize,
    Expert,
    Search,
    Tab(usize),
    /// A row of [`MenuView::rows`].
    Row { row: usize, part: Part },
    /// A value of the list open under the row picked.
    Choice(usize),
    /// A key named at the foot ([`MenuView::keys`]).
    Foot(usize),
    Answer(bool),
    /// A key of the text box's keyboard.
    Key(usize),
    Bar(BarSpot),
    /// A line of the bar's menu that is open.
    Entry(usize),
    /// Beside what is open over the card.
    OffMenu,
}

// The layout, in units of a picture 941 lines high, as the performance panels'.
const REF_H: f32 = 941.0;
const WIDTH: f32 = 420.0;
/// Between the card's sides and what is in it, above that and below it.
const PAD: f32 = 16.0;
const PAD_TOP: f32 = 12.0;
const PAD_BOTTOM: f32 = 10.0;
const RADIUS: f32 = 10.0;
/// The part of the picture's width the card may take at most.
const MOST_OF_WIDTH: f32 = 0.42;
/// On a low screen the letters stay readable.
const LEAST_SCALE: f32 = 0.8;
/// A line of the list.
const ROW_H: f32 = 28.0;
/// The room a row's control takes at the right.
const CONTROL_W: f32 = 176.0;
/// The room of what the row picked does.
const HELP_H: f32 = 140.0;
/// The lines the list has at least, whatever the text's size.
const LEAST_ROWS: f32 = 5.0;
/// The values of the list open under a row shown at once.
const CHOICES_SHOWN: usize = 9;
const CHOICE_H: f32 = 22.0;
const TAG_H: f32 = 20.0;
const TAG_GAP: f32 = 5.0;
const KEYS_H: f32 = 22.0;

const BRAND: Type = ty(Face::Names, 11.5, 400, 0.12, false);
const SMALL: Type = ty(Face::Ui, 11.0, 400, 0.0, false);
const TITLE: Type = ty(Face::Large, 21.0, 600, 0.0, false);
const TAB: Type = ty(Face::Names, 11.5, 400, 0.08, false);
const HEAD: Type = ty(Face::Names, 11.0, 400, 0.12, false);
const VALUE: Type = ty(Face::Ui, 13.0, 400, 0.0, false);
const SWITCH_WORD: Type = ty(Face::Ui, 11.5, 400, 0.0, false);
const HELP_HEAD: Type = ty(Face::Names, 12.5, 400, 0.08, false);
const BODY: Type = ty(Face::Ui, 12.0, 400, 0.0, false);
const NOTE: Type = ty(Face::Ui, 11.5, 400, 0.0, false);
const CAP: Type = ty(Face::Names, 10.0, 400, 0.04, false);
const CHOICE: Type = ty(Face::Ui, 12.5, 400, 0.0, false);
const QUESTION: Type = ty(Face::Large, 18.0, 600, 0.0, false);
const ANSWER: Type = ty(Face::Names, 12.0, 400, 0.06, false);

/// The ground of what lies over the card: solid, a little lighter than the card's.
const RAISED: [u8; 3] = [30, 31, 36];
const SHADOW: [u8; 3] = [0, 0, 0];

/// A rectangle `(x, y, w, h)` in units.
type Rect = (f32, f32, f32, f32);

/// The space between the card and the picture's edges.
fn margin(height: u32) -> u32 {
    (14 * height).div_ceil(941)
}

/// Pixels a unit, and the card's height in units.
fn metrics((width, height): (u32, u32), scale: f32) -> (f32, f32) {
    let mut k = (height as f32 / REF_H).max(LEAST_SCALE) * scale.clamp(0.5, 2.5);
    k = k.min(width as f32 * MOST_OF_WIDTH / WIDTH).max(0.25);
    (k, height.saturating_sub(2 * margin(height)) as f32 / k)
}

/// Where the parts of the card last painted are, in pixels of the picture.
#[derive(Clone, Debug, Default)]
struct Hits {
    output: (u32, u32),
    /// The card's upper left corner in it, and pixels a unit.
    at: (u32, u32),
    k: f32,
    /// What was painted later lies over what was before; none: nothing there, and nothing under it either.
    parts: Vec<(Rect, Option<Hit>)>,
    /// Something is open over the card, which a click beside it closes.
    over: bool,
    /// The list: its tab, first line, lines in all and lines shown.
    list: (usize, usize, usize, usize),
}

impl Hits {
    fn hit(&self, (x, y): (u32, u32)) -> Option<Hit> {
        let at = |v: u32, from: u32| (v as f32 + 0.5 - from as f32) / self.k;
        let (x, y) = (at(x, self.at.0), at(y, self.at.1));
        let on = |(l, t, w, h): Rect| x >= l && y >= t && x < l + w && y < t + h;
        match self.parts.iter().rev().find(|(rect, _)| on(*rect)) {
            Some(&(_, hit)) => hit,
            None => self.over.then_some(Hit::OffMenu),
        }
    }
}

static LAST: Mutex<Option<Hits>> = Mutex::new(None);
/// The lines of the list the card last painted shows at once.
static SHOWN: AtomicUsize = AtomicUsize::new(12);

fn last() -> std::sync::MutexGuard<'static, Option<Hits>> {
    LAST.lock().unwrap_or_else(|e| e.into_inner())
}

/// The size of the picture the menu was last painted for: what the mouse's place in the window is scaled to. None before the first painting.
pub fn painted_output() -> Option<(u32, u32)> {
    last().as_ref().map(|h| h.output)
}

/// What of the card last painted lies at `(x, y)` in the picture's pixels.
pub fn hit_at(point: (u32, u32)) -> Option<Hit> {
    last().as_ref()?.hit(point)
}

/// Forgets where the card was (it is closed): no click lands on it.
pub fn forget() {
    *last() = None;
}

/// The list as last painted: its tab, first line, lines in all and lines shown.
#[cfg(test)]
pub fn painted_list() -> Option<(usize, usize, usize, usize)> {
    last().as_ref().map(|h| h.list)
}

/// How many lines the list shows.
pub fn rows_shown() -> usize {
    SHOWN.load(Relaxed)
}

/// The first line shown of `total` so that `at` shows, with a line under it when there is one, `shown` at once.
fn first_shown(at: usize, total: usize, shown: usize) -> usize {
    if total <= shown { 0 } else { (at + 2).saturating_sub(shown).min(total - shown) }
}

/// The list's first line: where the menu left it while the row picked is on it (neither the mouse nor the wheel moves it), else the least move that
/// shows the row picked.
pub fn list_top(top: Option<(usize, bool)>, at: Option<usize>, total: usize, shown: usize) -> usize {
    let most = total.saturating_sub(shown);
    // The bar has the focus (no row picked): the list stays where it is.
    let Some(at) = at else { return top.map_or(0, |(t, _)| t.min(most)) };
    match top {
        None => first_shown(at, total, shown),
        Some((t, free)) => {
            let t = t.min(most);
            if free || (at >= t && at < t + shown) {
                t
            } else if at <= t {
                // (Its section's heading comes with the first row.)
                if at == 1 { 0 } else { at }
            } else {
                first_shown(at, total, shown)
            }
        }
    }
}

/// Paints in units, and notes what the mouse can click there.
struct Pen<'a> {
    c: &'a mut Canvas,
    k: f32,
    parts: Vec<(Rect, Option<Hit>)>,
}

impl Pen<'_> {
    fn wide(&self, t: Type, text: &str) -> f32 {
        measure(t.at(self.k), text) / self.k
    }

    fn write(&mut self, x: f32, baseline: f32, t: Type, colour: [u8; 3], text: &str) {
        self.c.write(x * self.k, baseline * self.k, t.at(self.k), colour, 1.0, Align::Left, text);
    }

    fn rect(&mut self, (x, y, w, h): Rect, r: f32, colour: [u8; 3], alpha: f32) {
        let k = self.k;
        self.c.round_rect((x * k, y * k, w * k, h * k), r * k, colour, alpha);
    }

    fn ring(&mut self, (x, y, w, h): Rect, r: f32, colour: [u8; 3], alpha: f32) {
        let k = self.k;
        self.c.round_ring((x * k, y * k, w * k, h * k), r * k, (0.9 * k).max(1.0), colour, alpha);
    }

    fn hairline(&mut self, from: f32, to: f32, y: f32) {
        if to > from {
            let k = self.k;
            self.c.round_rect((from * k, (y * k).round(), (to - from) * k, (0.8 * k).max(1.0)), 0.0, LINE, 0.09);
        }
    }

    fn line(&mut self, points: &[(f32, f32)], colour: [u8; 3], width: f32) {
        let k = self.k;
        let points: Vec<_> = points.iter().map(|&(x, y)| (x * k, y * k)).collect();
        self.c.polyline(&points, &vec![colour; points.len() - 1], width * k, 1.0);
    }

    /// An arrow pointing left or right with its middle at `(x, y)`.
    fn aside(&mut self, x: f32, y: f32, right: bool, colour: [u8; 3]) {
        let w = if right { 2.25 } else { -2.25 };
        self.line(&[(x - w, y - 4.5), (x + w, y), (x - w, y + 4.5)], colour, 1.6);
    }

    /// One pointing up or down.
    fn upright(&mut self, x: f32, y: f32, up: bool, colour: [u8; 3]) {
        let d = if up { -1.8 } else { 1.8 };
        self.line(&[(x - 3.4, y - d), (x, y + d), (x + 3.4, y - d)], colour, 1.4);
    }

    fn hit(&mut self, rect: Rect, hit: Hit) {
        self.parts.push((rect, Some(hit)));
    }

    /// `text` cut with "…" to fit `room`.
    fn fit(&self, t: Type, text: &str, room: f32) -> String {
        if self.wide(t, text) <= room {
            return text.to_owned();
        }
        let chars: Vec<char> = text.chars().collect();
        let cut = |n: usize| chars[..n].iter().collect::<String>().trim_end().to_owned() + "\u{2026}";
        // The most characters kept with the cut fitting: `lo` fits (or is none), `hi` does not.
        let (mut lo, mut hi) = (0, chars.len());
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            if self.wide(t, &cut(mid)) <= room { lo = mid } else { hi = mid }
        }
        if lo == 0 && self.wide(t, &cut(0)) > room { String::new() } else { cut(lo) }
    }

    /// `text` in lines no wider than `room`: between words, or between the letters where there are no spaces.
    fn wrap(&self, t: Type, text: &str, room: f32) -> Vec<String> {
        let mut lines = Vec::new();
        for part in text.lines().filter(|p| !p.trim().is_empty()) {
            let wide = part.chars().any(|c| matches!(c, '\u{1100}'..='\u{11ff}' | '\u{2e80}'..='\u{9fff}' | '\u{ac00}'..='\u{d7ff}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ff60}'));
            let pieces: Vec<String> = if wide { part.chars().map(String::from).collect() } else { part.split_whitespace().map(|w| format!("{w} ")).collect() };
            let mut line = String::new();
            for piece in pieces {
                let next = format!("{line}{piece}");
                if !line.trim().is_empty() && self.wide(t, next.trim_end()) > room {
                    lines.push(line.trim_end().to_owned());
                    line = piece;
                } else {
                    line = next;
                }
            }
            lines.push(line.trim_end().to_owned());
        }
        lines
    }

    /// A rounded tag with a word in it, lit or not, and an arrow after the word if it opens something.
    fn tag(&mut self, rect: Rect, word: &str, lit: bool, hovered: bool, opens: Option<bool>) {
        let (x, y, w, _) = rect;
        self.rect(rect, 5.0, if lit { ACCENT } else { LINE }, if lit { 0.92 } else if hovered { 0.16 } else { 0.06 });
        let ink = if lit || hovered { WHITE } else { SOFT };
        self.write(x + 9.0, y + 14.0, TAB, ink, word);
        if let Some(open) = opens {
            self.upright(x + w - 11.0, y + TAG_H / 2.0, !open, ink);
        }
    }

    /// A panel over the card.
    fn raised(&mut self, (x, y, w, h): Rect) {
        self.rect((x + 1.5, y + 3.0, w, h), 7.0, SHADOW, 0.45);
        self.rect((x, y, w, h), 7.0, RAISED, 0.98);
        self.ring((x, y, w, h), 7.0, LINE, 0.16);
        self.parts.push(((x, y, w, h), None));
    }
}

/// A button under the list, laid out.
struct Button {
    rect: Rect,
    word: String,
    hit: Hit,
    opens: bool,
}

/// Tags of these widths from the left, as many lines as they take: where each is (from the top), and how high all are.
fn flow(widths: impl Iterator<Item = f32>, left: f32, right: f32) -> (Vec<Rect>, f32) {
    let (mut x, mut y) = (left, 0.0);
    let places = widths
        .map(|w| {
            if x + w > right + 0.5 && x > left {
                (x, y) = (left, y + TAG_H + TAG_GAP);
            }
            let rect = (x, y, w, TAG_H);
            x += w + TAG_GAP;
            rect
        })
        .collect();
    (places, y + TAG_H)
}

/// The card's contents for a picture `output` large, and where they are.
fn draw(v: &MenuView, output: (u32, u32)) -> (Canvas, Hits) {
    let (k, tall) = metrics(output, v.scale as f32 / 100.0 * v.text);
    let mut c = Canvas::new((WIDTH * k).ceil() as u32, (tall * k).floor().max(1.0) as u32);
    let mut pen = Pen { c: &mut c, k, parts: Vec::new() };
    let (left, right) = (PAD, WIDTH - PAD);
    let inner = right - left;

    // The build in Clancy's red, and the cross that closes the menu, or leaves the page.
    let mut y = PAD_TOP;
    let name = pen.wide(BRAND, "CLANCY");
    pen.write(left, y + 10.0, BRAND, ACCENT, "CLANCY");
    pen.write(left + name + 5.0, y + 10.0, SMALL, LABEL, &v.build);
    let close = (right - 16.0, y - 2.0, 18.0, 18.0);
    let (cx, cy) = (close.0 + 9.0, close.1 + 9.0);
    for d in [3.6, -3.6] {
        pen.line(&[(cx - 3.6, cy - d), (cx + 3.6, cy + d)], LABEL, 1.5);
    }
    pen.hit(close, if v.bar.is_some() { Hit::Bar(BarSpot::Close) } else { Hit::Foot(v.keys.len().saturating_sub(1)) });
    y += 20.0;

    // The title, and the switch for every setting.
    let mut room = inner;
    if let Some((label, on)) = &v.expert {
        let ink = if v.shortcut == Some(Hit::Expert) { WHITE } else { LABEL };
        let word = pen.fit(SWITCH_WORD, label, inner / 2.0);
        let w = pen.wide(SWITCH_WORD, &word) + 38.0;
        if v.shortcut == Some(Hit::Expert) {
            pen.rect((right - w - 7.0, y + 1.0, w + 12.0, 24.0), 6.0, ACCENT, 0.20);
        }
        pen.write(right - w, y + 17.0, SWITCH_WORD, ink, &word);
        switch(&mut pen, right, y + 13.0, *on);
        pen.hit((right - w - 7.0, y + 1.0, w + 12.0, 24.0), Hit::Expert);
        room -= w + 14.0;
    }
    let title = pen.fit(TITLE, &v.title, room);
    pen.write(left, y + 19.0, TITLE, WHITE, &title);
    y += 32.0;

    // The search, and the button beside it.
    if let Some((typed, hint)) = &v.search {
        let mut end = right;
        if let Some(word) = &v.optimize {
            let w = pen.wide(TAB, word) + 18.0;
            let rect = (right - w, y + 1.0, w, TAG_H);
            pen.tag(rect, word, v.shortcut == Some(Hit::Optimize), false, None);
            pen.hit(rect, Hit::Optimize);
            end -= w + 8.0;
        }
        let rect = (left, y, end - left, 22.0);
        pen.rect(rect, 5.0, LINE, 0.05);
        pen.ring(rect, 5.0, if typed.is_some() { ACCENT } else { LINE }, if typed.is_some() { 0.9 } else { 0.12 });
        let room = rect.2 - 16.0;
        let (text, ink) = match typed {
            // (Its end stays in sight.)
            Some(words) => {
                let mut from = words.as_str();
                while pen.wide(BODY, from) > room - 4.0 {
                    from = from.strip_prefix(|_: char| true).unwrap_or("");
                }
                (format!("{from}|"), WHITE)
            }
            None => (pen.fit(BODY, hint, room), QUIET),
        };
        pen.write(left + 8.0, y + 15.2, BODY, ink, &text);
        pen.hit(rect, Hit::Search);
        y += 31.0;
    }

    // The tabs, as tags that wrap onto the lines under.
    let names: Vec<String> = v.tabs.iter().map(|name| pen.fit(TAB, name, inner - 18.0)).collect();
    let (places, high) = flow(names.iter().map(|name| pen.wide(TAB, name) + 18.0), left, right);
    for (i, ((x, down, w, h), name)) in places.into_iter().zip(&names).enumerate() {
        let rect = (x, y + down, w, h);
        pen.tag(rect, name, i == v.tab, v.hover_tab == Some(i), None);
        pen.hit(rect, Hit::Tab(i));
    }
    y += high + 9.0;
    pen.hairline(left, right, y);
    let list_top_y = y + 8.0;

    // From the foot up: the keys, the buttons, a line over them, what the row picked does.
    let mut foot = tall - PAD_BOTTOM;
    let caps: Vec<(f32, f32)> = v.keys.iter().map(|(word, key)| (pen.wide(CAP, key) + 10.0, pen.wide(NOTE, word))).collect();
    let mut lines: Vec<Vec<usize>> = vec![Vec::new()];
    let mut x = left;
    for (i, (cap, word)) in caps.iter().enumerate() {
        let w = cap + 5.0 + word;
        if x + w > right + 0.5 && x > left {
            lines.push(Vec::new());
            x = left;
        }
        lines.last_mut().expect("a line").push(i);
        x += w + 14.0;
    }
    foot -= lines.len() as f32 * KEYS_H;
    for (n, line) in lines.iter().enumerate() {
        let mid = foot + KEYS_H * (n as f32 + 0.5);
        let mut x = left;
        for &i in line {
            let ((word, key), (cap, wide)) = (&v.keys[i], caps[i]);
            pen.ring((x, mid - 8.0, cap, 16.0), 4.0, LINE, 0.45);
            pen.write(x + 5.0, mid + 3.6, CAP, WHITE, key);
            pen.write(x + cap + 5.0, mid + 4.0, NOTE, LABEL, word);
            pen.hit((x - 3.0, mid - 10.0, cap + wide + 11.0, 20.0), Hit::Foot(i));
            x += cap + wide + 19.0;
        }
    }
    let mut buttons: Vec<Button> = Vec::new();
    if let Some(bar) = &v.bar {
        let menus = bar.menus.iter().enumerate().map(|(i, word)| (word, Hit::Bar(BarSpot::Menu(i))));
        let rest = [(&bar.zip, Hit::Bar(BarSpot::Zip)), (&bar.tools, Hit::More), (&bar.save, Hit::Bar(BarSpot::Save))];
        let nothing = String::new();
        for (word, hit) in menus.chain(rest).chain([(&nothing, Hit::Bar(BarSpot::SaveMore))]) {
            let opens = matches!(hit, Hit::Bar(spot) if spot.opens_menu());
            let word = pen.fit(TAB, word, inner / 2.0);
            let w = if word.is_empty() { 22.0 } else { pen.wide(TAB, &word) + if opens { 32.0 } else { 18.0 } };
            buttons.push(Button { rect: (0.0, 0.0, w, 0.0), word, hit, opens });
        }
        let (places, high) = flow(buttons.iter().map(|b| b.rect.2), left, right);
        foot -= high + 9.0;
        for (b, (x, down, w, h)) in buttons.iter_mut().zip(places) {
            b.rect = (x, foot + down, w, h);
            let lit = v.shortcut == Some(b.hit) || matches!(b.hit, Hit::Bar(spot) if bar.focus == Some(spot));
            pen.tag(b.rect, &b.word, lit, false, b.opens.then(|| bar.open.as_ref().is_some_and(|m| Hit::Bar(m.from) == b.hit)));
            pen.hit(b.rect, b.hit);
        }
    }
    foot -= 20.0;
    if !v.note.is_empty() {
        let note = pen.wrap(NOTE, &v.note, inner);
        let one = if note.len() > 1 { pen.fit(NOTE, &v.note.replace('\n', " "), inner) } else { v.note.clone() };
        pen.write(left, foot + 11.0, NOTE, AMBER, &one);
    }
    let help_bottom = foot - 4.0;
    // (A page of the tools says more, and has the room its list leaves.)
    let help_h = if v.says_values { HELP_H.max(help_bottom - list_top_y - ROW_H * v.rows.len() as f32 - 20.0).min(2.0 * HELP_H) } else { HELP_H };
    let help_top = (help_bottom - help_h).max(list_top_y + ROW_H * LEAST_ROWS + 12.0).min(help_bottom);
    pen.hairline(left, right, help_top - 7.0);

    // The list.
    let shown = (((help_top - 12.0 - list_top_y) / ROW_H + 0.02).floor() as usize).max(1);
    SHOWN.store(shown, Relaxed);
    let total = v.rows.len();
    let first = list_top(v.top, (v.picked < total).then_some(v.picked), total, shown);
    let mut picked_at = None;
    for (slot, (i, line)) in v.rows.iter().enumerate().skip(first).take(shown).enumerate() {
        let top = list_top_y + slot as f32 * ROW_H;
        match line {
            // (A heading is not left at the foot without its first row.)
            MenuRow::Heading(_) if slot + 1 == shown && i + 1 < total => {}
            MenuRow::Heading(title) => {
                let baseline = top + ROW_H - 6.0;
                let title = pen.fit(HEAD, title, inner - 20.0);
                let w = pen.wide(HEAD, &title);
                pen.write(left, baseline, HEAD, QUIET, &title);
                pen.hairline(left + w + 8.0, right, baseline - 3.8);
            }
            MenuRow::Setting { .. } => {
                if i == v.picked {
                    picked_at = Some(top);
                }
                row(&mut pen, v, i, top);
            }
        }
    }
    // More above or below: a thin bar at the list's right, as long as the part shown.
    if total > shown {
        let (x, view) = (right + 9.0, shown as f32 * ROW_H);
        pen.rect((x, list_top_y, 2.5, view), 1.25, LINE, 0.06);
        pen.rect((x, list_top_y + view * first as f32 / total as f32, 2.5, view * shown as f32 / total as f32), 1.25, LINE, 0.38);
    }

    help(&mut pen, v, help_top, help_bottom);

    // What is open over the card, one at most.
    let whole = (0.0, 0.0, WIDTH, tall);
    let mut over = false;
    if let Some(text_box) = &v.text_box {
        pen.parts = vec![(whole, None)];
        keyboard(&mut pen, text_box, tall);
    } else if let Some(question) = &v.question {
        pen.parts = vec![(whole, None)];
        ask(&mut pen, question, tall);
    } else if let Some((bar, menu)) = v.bar.as_ref().and_then(|bar| Some((bar, bar.open.as_ref()?))) {
        over = true;
        pen.hit(whole, Hit::OffMenu);
        // (A trigger answers still: it closes its menu, or opens its own instead.)
        for b in &buttons {
            if b.opens {
                pen.hit(b.rect, b.hit);
            }
        }
        if let Some(from) = buttons.iter().find(|b| b.hit == Hit::Bar(menu.from)) {
            entries(&mut pen, bar, menu, from.rect);
        }
    } else if let (Some(at), Some(top)) = (v.choosing, picked_at) {
        over = true;
        pen.hit(whole, Hit::OffMenu);
        choices(&mut pen, &v.values, at, top, tall);
    }

    let (k, parts) = (pen.k, pen.parts);
    let edge = (0.0, 0.0, c.w as f32, c.h as f32);
    c.round_ring(edge, RADIUS * k, (0.9 * k).max(1.0), LINE, 0.10);
    (c, Hits { output, at: (0, 0), k, parts, over, list: (v.tab, first, total, shown) })
}

/// A switch that ends at `right`, its middle at `mid`.
fn switch(pen: &mut Pen, right: f32, mid: f32, on: bool) {
    pen.rect((right - 30.0, mid - 8.0, 30.0, 16.0), 8.0, if on { ACCENT } else { LINE }, if on { 0.95 } else { 0.20 });
    let knob = if on { right - 8.0 } else { right - 22.0 };
    pen.rect((knob - 6.0, mid - 6.0, 12.0, 12.0), 6.0, if on { WHITE } else { SOFT }, 1.0);
}

/// Row `i` of the list with its top at `top`: its label at the left, its control at the right.
fn row(pen: &mut Pen, v: &MenuView, i: usize, top: f32) {
    let MenuRow::Setting { label, value, control, pending, dim, tags } = &v.rows[i] else { return };
    let (left, right) = (PAD, WIDTH - PAD);
    let (mid, baseline, picked) = (top + ROW_H / 2.0, top + ROW_H / 2.0 + 4.5, i == v.picked);
    let band = (left - 7.0, top + 1.0, right - left + 14.0, ROW_H - 2.0);
    if picked {
        pen.rect(band, 6.0, ACCENT, 0.20);
        pen.rect((left - 7.0, top + 6.0, 3.0, ROW_H - 12.0), 1.5, ACCENT, 1.0);
    }
    let part = |part| Hit::Row { row: i, part };
    pen.hit(band, part(Part::Label));
    if *pending {
        pen.rect((left - 1.0, mid - 2.5, 5.0, 5.0), 2.5, AMBER, 1.0);
    }
    let bright = if *dim { QUIET } else { WHITE };
    let from = match control {
        Control::Switch(on) => {
            switch(pen, right, mid, *on);
            let word = if *on { &v.on } else { &v.off };
            let w = pen.wide(SWITCH_WORD, word);
            pen.write(right - 38.0 - w, mid + 4.0, SWITCH_WORD, if *dim { QUIET } else { LABEL }, word);
            pen.hit((right - 45.0 - w, top, w + 52.0, ROW_H), part(Part::Value));
            right - 38.0 - w
        }
        Control::Choice => {
            let x0 = right - CONTROL_W;
            let arrow = if *dim { QUIET } else { LABEL };
            pen.aside(x0 + 9.0, mid, false, arrow);
            pen.aside(right - 5.0, mid, true, arrow);
            let room = CONTROL_W - 44.0;
            let shown = pen.fit(VALUE, value, room);
            let w = pen.wide(VALUE, &shown);
            pen.write(x0 + 20.0 + (room - w) / 2.0, baseline, VALUE, bright, &shown);
            pen.hit((x0 - 2.0, top, 22.0, ROW_H), part(Part::Back));
            pen.hit((x0 + 20.0, top, room, ROW_H), part(Part::Value));
            pen.hit((right - 18.0, top, 25.0, ROW_H), part(Part::On));
            x0
        }
        Control::Button if value.is_empty() => right,
        Control::Button => {
            let shown = pen.fit(VALUE, value, CONTROL_W - 12.0);
            let w = pen.wide(VALUE, &shown) + 12.0;
            let rect = (right - w, top + 4.0, w, ROW_H - 8.0);
            pen.rect(rect, 4.0, LINE, 0.07);
            pen.write(rect.0 + 6.0, baseline, VALUE, bright, &shown);
            pen.hit(rect, part(Part::Value));
            rect.0
        }
    };
    let mut end = from - 8.0;
    // (The name has a third of the row at least.)
    for (word, mark) in tags {
        let room = end - left - 9.0 - (right - left) / 3.0;
        let word = pen.fit(CAP, word, room - 10.0);
        if word.chars().count() < 3 {
            break;
        }
        let w = pen.wide(CAP, &word) + 10.0;
        let rect = (end - w, mid - 7.5, w, 15.0);
        let ink = match mark {
            Mark::Warn => AMBER,
            Mark::Info => WHITE,
            Mark::Quiet => LABEL,
        };
        pen.ring(rect, 4.0, ink, 0.45);
        pen.write(rect.0 + 5.0, mid + 3.6, CAP, ink, &word);
        pen.hit(rect, part(Part::Tag));
        end -= w + 6.0;
    }
    let ink = if *dim { QUIET } else if picked { WHITE } else { SOFT };
    let label = pen.fit(VALUE, label, end - left - 9.0);
    pen.write(left + 9.0, baseline, VALUE, ink, &label);
}

/// What the row picked does, from `top` down to `bottom`.
fn help(pen: &mut Pen, v: &MenuView, top: f32, bottom: f32) {
    let (left, inner) = (PAD, WIDTH - 2.0 * PAD);
    if v.about_title.is_empty() || top + 14.0 > bottom {
        return;
    }
    let title = pen.fit(HELP_HEAD, &v.about_title, inner);
    pen.write(left, top + 11.0, HELP_HEAD, WHITE, &title);
    // The notes first find their room: what a change needs is not cut off by a long text.
    let mut notes: Vec<([u8; 3], String)> = Vec::new();
    for note in &v.notes {
        let (warn, plain) = note.split_once('\t').unwrap_or((note, ""));
        for (part, colour) in [(warn, AMBER), (plain, LABEL)] {
            notes.extend(pen.wrap(NOTE, part, inner).into_iter().map(|line| (colour, line)));
        }
    }
    if v.says_values {
        notes.extend(v.values.iter().map(|(text, now)| (if *now { WHITE } else { LABEL }, pen.fit(NOTE, text, inner))));
    }
    let mut lines: Vec<([u8; 3], String)> = pen.wrap(BODY, &v.about, inner).into_iter().map(|line| (SOFT, line)).collect();
    let room = ((bottom - top - 19.0) / 15.2) as usize;
    let least = room.saturating_sub(notes.len()).max(room / 2);
    if lines.len() > least {
        lines.truncate(least);
        if let Some((_, last)) = lines.last_mut() {
            *last = pen.fit(BODY, &format!("{last} \u{2026}"), inner);
        }
    }
    for (n, (colour, line)) in lines.iter().chain(&notes).take(room).enumerate() {
        let t = if n < lines.len() { BODY } else { NOTE };
        pen.write(left, top + 19.0 + 15.2 * (n as f32 + 1.0) - 3.5, t, *colour, line);
    }
}

/// The values of the row picked in a list open under it, the cursor on `at`; over the row where it has no room under it.
fn choices(pen: &mut Pen, values: &[(String, bool)], at: usize, row_top: f32, tall: f32) {
    let n = values.len();
    if n == 0 {
        return;
    }
    let shown = n.min(CHOICES_SHOWN);
    let first = at.saturating_sub(shown / 2).min(n - shown);
    let right = WIDTH - PAD + 4.0;
    // (As wide as its longest value needs.)
    let widest = values.iter().map(|(text, _)| pen.wide(CHOICE, text)).fold(0.0, f32::max);
    let w = (widest + 42.0).clamp(CONTROL_W + 30.0, right - PAD);
    let h = shown as f32 * CHOICE_H + 8.0;
    let x = right - w;
    let below = row_top + ROW_H + 2.0;
    let y = if below + h <= tall - PAD_BOTTOM { below } else { (row_top - h - 2.0).max(PAD_TOP) };
    pen.raised((x, y, w, h));
    for (slot, (j, (text, now))) in values.iter().enumerate().skip(first).take(shown).enumerate() {
        let top = y + 4.0 + slot as f32 * CHOICE_H;
        let item = (x + 4.0, top, w - 8.0, CHOICE_H);
        if j == at {
            pen.rect(item, 5.0, ACCENT, 0.32);
        }
        if *now {
            pen.rect((x + 11.0, top + CHOICE_H / 2.0 - 2.5, 5.0, 5.0), 2.5, ACCENT, 1.0);
        }
        let text = pen.fit(CHOICE, text, w - 38.0);
        pen.write(x + 22.0, top + 15.5, CHOICE, if j == at { WHITE } else { SOFT }, &text);
        pen.hit(item, Hit::Choice(j));
    }
    if first > 0 {
        pen.upright(x + w - 12.0, y + 9.0, true, LABEL);
    }
    if first + shown < n {
        pen.upright(x + w - 12.0, y + h - 9.0, false, LABEL);
    }
}

/// The menu a button opened, over it.
fn entries(pen: &mut Pen, bar: &ActionBar, menu: &BarMenu, from: Rect) {
    const LINE_H: f32 = 26.0;
    const GAP_H: f32 = 9.0;
    debug_assert!(bar.open.is_some());
    let high = |line: &BarLine| if *line == BarLine::Divider { GAP_H } else { LINE_H };
    let header = if menu.header.is_some() { 22.0 } else { 0.0 };
    let mut w: f32 = menu.header.as_ref().map_or(0.0, |text| pen.wide(HEAD, text) + 24.0);
    for line in &menu.lines {
        if let BarLine::Entry { label, hint, .. } = line {
            let hint = if hint.is_empty() { 0.0 } else { pen.wide(NOTE, hint) + 18.0 };
            w = w.max(pen.wide(CHOICE, label) + hint + 40.0);
        }
    }
    let w = w.clamp(190.0, WIDTH - 2.0 * PAD);
    let h = header + menu.lines.iter().map(high).sum::<f32>() + 8.0;
    let x = from.0.min(WIDTH - PAD - w);
    let mut y = (from.1 - h - 5.0).max(PAD_TOP);
    pen.raised((x, y, w, h));
    y += 4.0;
    if let Some(text) = &menu.header {
        pen.write(x + 12.0, y + 15.0, HEAD, QUIET, text);
        y += header;
    }
    for (i, line) in menu.lines.iter().enumerate() {
        match line {
            BarLine::Divider => pen.hairline(x + 10.0, x + w - 10.0, y + GAP_H / 2.0),
            BarLine::Entry { label, hint, look } => {
                let item = (x + 4.0, y, w - 8.0, LINE_H);
                let lit = menu.focus == Some(i);
                if lit {
                    pen.rect(item, 5.0, ACCENT, 0.32);
                }
                if *look == EntryLook::Radio(true) {
                    pen.rect((x + 11.0, y + LINE_H / 2.0 - 2.5, 5.0, 5.0), 2.5, ACCENT, 1.0);
                }
                let ink = if *look == EntryLook::Warn { AMBER } else if lit { WHITE } else { SOFT };
                let side = pen.wide(NOTE, hint);
                let label = pen.fit(CHOICE, label, w - 34.0 - if hint.is_empty() { 0.0 } else { side + 12.0 });
                pen.write(x + 22.0, y + 17.5, CHOICE, ink, &label);
                pen.write(x + w - 12.0 - side, y + 17.5, NOTE, QUIET, hint);
                pen.hit(item, Hit::Entry(i));
            }
        }
        y += high(line);
    }
}

/// The question over the whole card: what is under it is dimmed and takes no click.
fn ask(pen: &mut Pen, question: &Question, tall: f32) {
    const ANSWER_H: f32 = 28.0;
    pen.rect((0.0, 0.0, WIDTH, tall), RADIUS, SHADOW, 0.6);
    let (left, right) = (PAD + 6.0, WIDTH - PAD - 6.0);
    let inner = right - left - 24.0;
    let title = pen.wrap(QUESTION, &question.title, inner);
    let text = pen.wrap(BODY, &question.text, inner);
    let h = 52.0 + title.len() as f32 * 24.0 + text.len() as f32 * 16.0 + 2.0 * (ANSWER_H + 6.0);
    let mut y = ((tall - h) / 2.0).max(PAD_TOP);
    pen.raised((left, y, right - left, h));
    y += 16.0;
    for line in &title {
        y += 24.0;
        pen.write(left + 12.0, y - 4.0, QUESTION, WHITE, line);
    }
    y += 6.0;
    for line in &text {
        y += 16.0;
        pen.write(left + 12.0, y - 4.0, BODY, SOFT, line);
    }
    y += 16.0;
    for ((word, key), yes) in question.answers.iter().zip([true, false]) {
        let b = (left + 12.0, y, inner, ANSWER_H);
        pen.rect(b, 6.0, if yes { ACCENT } else { LINE }, if yes { 0.85 } else { 0.08 });
        let cap = pen.wide(CAP, key) + 10.0;
        let word = pen.fit(ANSWER, word, b.2 - cap - 30.0);
        pen.write(b.0 + 12.0, y + 18.5, ANSWER, WHITE, &word);
        let cap = (b.0 + b.2 - cap - 8.0, y + 6.0, cap, 16.0);
        pen.ring(cap, 4.0, WHITE, 0.55);
        pen.write(cap.0 + 5.0, y + 17.6, CAP, WHITE, key);
        pen.hit(b, Hit::Answer(yes));
        y += ANSWER_H + 6.0;
    }
}

/// The text box and its keyboard over the whole card.
fn keyboard(pen: &mut Pen, text_box: &TextBox, tall: f32) {
    const KEY: f32 = 30.0;
    const GAP: f32 = 4.0;
    pen.rect((0.0, 0.0, WIDTH, tall), RADIUS, SHADOW, 0.6);
    let (left, right) = (PAD, WIDTH - PAD);
    let inner = right - left - 24.0;
    let hint = pen.wrap(NOTE, &text_box.hint, inner);
    let h = 100.0 + 6.0 * (KEY + GAP) + hint.len() as f32 * 15.0;
    let mut y = ((tall - h) / 2.0).max(PAD_TOP);
    pen.raised((left, y, right - left, h));
    let x0 = left + 12.0;
    let title = pen.fit(QUESTION, &text_box.title, inner);
    pen.write(x0, y + 30.0, QUESTION, WHITE, &title);
    y += 42.0;
    let field = (x0, y, inner, 28.0);
    pen.rect(field, 5.0, LINE, 0.06);
    pen.ring(field, 5.0, ACCENT, 0.9);
    let mut text = text_box.text.as_str();
    while pen.wide(VALUE, text) > inner - 24.0 {
        text = text.strip_prefix(|_: char| true).unwrap_or("");
    }
    pen.write(x0 + 9.0, y + 18.5, VALUE, WHITE, &format!("{text}|"));
    y += 38.0;
    let step = (inner + GAP) / 10.0;
    for (i, key) in text_box.keys.iter().enumerate() {
        let (line, col, wide) = if i < 50 { (i / 10, i % 10, 1.0) } else { (5, (i - 50) * 2, 2.0) };
        let rect = (x0 + col as f32 * step, y + line as f32 * (KEY + GAP), step * wide - GAP, KEY);
        let lit = i == text_box.at;
        pen.rect(rect, 5.0, if lit { ACCENT } else { LINE }, if lit { 0.92 } else { 0.07 });
        let word = pen.fit(CHOICE, key, rect.2 - 6.0);
        let w = pen.wide(CHOICE, &word);
        pen.write(rect.0 + (rect.2 - w) / 2.0, rect.1 + 19.5, CHOICE, if lit { WHITE } else { SOFT }, &word);
        pen.hit(rect, Hit::Key(i));
    }
    y += 6.0 * (KEY + GAP) + 6.0;
    for line in &hint {
        y += 15.0;
        pen.write(x0, y - 3.0, NOTE, LABEL, line);
    }
}

/// The menu for a picture of this size, on its ground. Where its parts are is kept for clicks ([`hit_at`]).
pub(crate) fn paint(v: &MenuView, output: (u32, u32)) -> crate::panels::Pane {
    let (mut card, mut hits) = draw(v, output);
    let (w, h) = (card.w, card.h);
    // As solid as the menu's see-through leaves it.
    let strength = (1.0 - 0.75 * f32::from(v.see.min(100)) / 100.0).clamp(0.25, 1.0);
    crate::panels::overlay::under(&mut card, strength, RADIUS * hits.k);
    let edge = margin(output.1);
    let free = (output.0.saturating_sub(w), output.1.saturating_sub(h));
    hits.at = (if v.left { edge.min(free.0) } else { free.0.saturating_sub(edge) }, edge.min(free.1));
    let at = [hits.at.0, hits.at.1];
    *last() = Some(hits);
    crate::panels::Pane { at, size: [w, h], texels: card.texels() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_keeps_the_row_picked_in_sight_and_stays_where_the_wheel_puts_it() {
        assert_eq!(list_top(None, Some(1), 40, 10), 0);
        assert_eq!(list_top(Some((0, false)), Some(9), 40, 10), 0);
        assert_eq!(list_top(Some((0, false)), Some(10), 40, 10), 2);
        assert_eq!(list_top(Some((0, false)), Some(39), 40, 10), 30);
        assert_eq!(list_top(Some((30, false)), Some(12), 40, 10), 12);
        // Back to the first row: its heading shows with it.
        assert_eq!(list_top(Some((5, false)), Some(1), 40, 10), 0);
        assert_eq!(list_top(Some((20, true)), Some(1), 40, 10), 20);
        assert_eq!(list_top(Some((99, true)), Some(1), 40, 10), 30);
        assert_eq!(list_top(Some((7, false)), None, 40, 10), 7);
        assert_eq!(list_top(Some((7, true)), Some(3), 5, 10), 0);
    }

    #[test]
    fn what_was_painted_last_takes_the_click() {
        let tab = ((0.0, 0.0, 10.0, 10.0), Some(Hit::Tab(1)));
        let mut hits = Hits { output: (100, 100), at: (50, 20), k: 2.0, parts: vec![tab], over: false, list: (0, 0, 0, 0) };
        assert_eq!((hits.hit((50, 20)), hits.hit((69, 39)), hits.hit((70, 39)), hits.hit((49, 20))), (Some(Hit::Tab(1)), Some(Hit::Tab(1)), None, None));
        hits.over = true;
        assert_eq!(hits.hit((49, 20)), Some(Hit::OffMenu));
        hits.parts.push(((0.0, 0.0, 5.0, 5.0), None));
        assert_eq!((hits.hit((51, 21)), hits.hit((65, 35))), (None, Some(Hit::Tab(1))));
    }
}
