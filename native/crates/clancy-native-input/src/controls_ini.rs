//! The keys a player set in Clancy (`controls.ini`), taken over the first time there is no `bindings.ini` here, and later whatever the launcher changed
//! in it since ([`changed_since`]): each of its lines that says something
//! this side has too, in its words. Its key for a screenshot has no line here and is asked for as it stands, and what has no line in `bindings.ini` at all
//! (vibration, how hard keys press the triggers, a pad's own buttons) is kept in Clancy's file ([`keep`]).
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use clancy_native_core::text::read as text_of;

use super::mnk::{key, rewrite, with_lines};

/// The first of these that is there: the file named, the one beside Clancy (whose folder has the game's program in one of its own), the one with
/// the settings.
fn file() -> Option<(PathBuf, String)> {
    let named = std::env::var_os("CLANCY_CONTROLS_INI").filter(|path| !path.is_empty()).map(PathBuf::from);
    let own = std::env::current_exe().ok();
    let beside = own.iter().flat_map(|exe| exe.ancestors().skip(1).take(3)).map(|folder| folder.join("controls.ini"));
    let settings = std::env::var_os("CLANCY_DATA_DIR").map(|data| PathBuf::from(data).join("7952987A").join("controls.ini"));
    named.into_iter().chain(beside).chain(settings).find_map(|path| text_of(&path).ok().map(|text| (path, text)))
}

fn lines(text: &str) -> HashMap<String, String> {
    let line = |line: &str| {
        let (name, value) = line.split([';', '#']).next()?.split_once('=')?;
        let (name, value) = (name.trim(), value.trim());
        (!name.is_empty() && !name.starts_with('[') && !value.is_empty()).then(|| (name.to_ascii_lowercase(), value.to_owned()))
    };
    text.trim_start_matches('\u{FEFF}').lines().filter_map(line).collect()
}

/// What Clancy's file says, by the names of its lines in small letters; nothing without the file.
pub(crate) fn all() -> HashMap<String, String> {
    file().map_or_else(HashMap::new, |(_, text)| lines(&text))
}

/// Where Clancy's file is, if there is one.
pub fn path() -> Option<PathBuf> {
    file().map(|(path, _)| path)
}

/// One line of Clancy's file, by its name in small letters.
pub fn kept(name: &str) -> Option<String> {
    all().remove(name)
}

/// Puts these lines into Clancy's file, where they are now or at its end; every other line stays as it is.
pub fn keep(these: &[(&str, &str)]) -> Result<PathBuf, String> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let first = || std::env::var_os("CLANCY_DATA_DIR").map(|data| (PathBuf::from(data).join("7952987A").join("controls.ini"), String::new()));
    let (path, text) = file().or_else(first).ok_or("there is no folder for controls.ini")?;
    // (Is there a file that could not be read, it is not written over.)
    if text.is_empty() && std::fs::metadata(&path).is_ok_and(|file| file.len() > 3) {
        return Err(format!("{} could not be read", path.display()));
    }
    let text = kept_in(path.is_file(), &text, these);
    super::mnk::save_atomic(&path, &text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// The first line of a file made here: it is for this side's usual layout. Without it, a file with only a hotkey would be read at the next start as
/// Clancy's file without keys, which is the Classic layout, and take the place of the player's keyboard.
const NEW_FILE: &str = "profile = clancy\n";

/// What [`keep`] writes: the lines put into `text`, or into a new file where none is `there`.
fn kept_in(there: bool, text: &str, these: &[(&str, &str)]) -> String {
    with(if there { text } else { NEW_FILE }, these)
}

fn with(text: &str, these: &[(&str, &str)]) -> String {
    these.iter().fold(text.to_owned(), |text, (name, value)| super::mnk::upsert_ini_key(&text, name, &[], value))
}

pub(crate) fn no_key(value: &str) -> bool {
    matches!(value.to_ascii_lowercase().as_str(), "none" | "unbound")
}

/// The keys of `value` that are known here, as they are written there. None: not one of them is.
pub(crate) fn keys(value: &str) -> Option<Vec<&str>> {
    if no_key(value) {
        return Some(Vec::new());
    }
    let known: Vec<_> = value.split(',').map(str::trim).filter(|name| key(name).is_some()).collect();
    (!known.is_empty()).then_some(known)
}

/// `usual` (a whole `bindings.ini`) with what Clancy's file says instead, and how many of its lines changed.
fn taken_over(clancy: &str, usual: &str) -> (String, usize) {
    let said = lines(clancy);
    let mut new = crate::layouts::rows(&said);
    let number = |name: &str| said.get(name).and_then(|value| value.parse::<f32>().ok()).filter(|n| n.is_finite() && *n >= 0.01);
    if let Some(times) = number("sensitivity").or_else(|| number("mouse_sensitivity")) {
        // (Clancy counts in times of what is usual here.)
        new.push(("AimSensitivity", format!("{:.5}", 0.0015 * times)));
    }
    let switch = |name: &str| said.get(name).map(|value| matches!(value.to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes"));
    for (line, name) in [("InvertY", "invert_y"), ("KeyboardDriving", "keyboard_driving")] {
        if let Some(on) = switch(name) {
            new.push((line, u8::from(on).to_string()));
        }
    }
    let centre = said.get("vehicle_auto_center").and_then(|value| match value.to_ascii_lowercase().as_str() {
        "auto" | "delay" | "pc" => Some("auto"),
        "0" | "off" | "false" | "no" => Some("off"),
        "1" | "on" | "true" | "yes" => Some("on"),
        _ => None,
    });
    if let Some(centre) = centre {
        new.push(("VehicleAutoCenter", centre.into()));
    }
    if let Some(scale) = number("walk_scale").filter(|n| (0.05..=1.0).contains(n)) {
        new.push(("WalkScale", scale.to_string()));
    }
    let has = |name: &str| usual.lines().find_map(|line| line.split_once(" = ").filter(|(n, _)| *n == name)).map(|(_, value)| value);
    new.retain(|(name, value)| has(name) != Some(value));
    let changed = new.len();
    (with_lines(usual, new), changed)
}

/// Everything a file like Clancy's `controls.ini` says (its own, or one a player was given), into the `bindings.ini` in use. Keys it does not name are
/// those of the layout it is for; what the file said before stays beside it.
pub fn take_over(clancy: &str) -> Result<PathBuf, String> {
    rewrite(|now| taken_over(clancy, &with_lines(now, crate::layouts::Layout::Usual.lines())).0)
}

/// Where what Clancy's file said the last time is kept, beside the `bindings.ini` at `path`.
fn seen_at(path: &Path) -> PathBuf {
    path.with_extension("seen")
}

/// Clancy's file has been taken over as it stands into the new `bindings.ini` at `path`.
pub(crate) fn seen(path: &Path) {
    if let Some((_, text)) = file()
        && let Err(e) = super::mnk::save_atomic(&seen_at(path), &text)
    {
        tracing::warn!(file = %path.display(), "mouse and keyboard: what controls.ini says cannot be kept: {e}");
    }
}

/// The lines of a whole `bindings.ini` made of Clancy's file that are others than in one made of it `before`.
fn others<'a>(new: &'a str, before: &str) -> Vec<(&'a str, String)> {
    let line = |line: &'a str| line.split_once(" = ").filter(|(name, _)| !name.starts_with('#'));
    let old: HashMap<&str, &str> = before.lines().filter_map(|l| l.split_once(" = ")).collect();
    new.lines().filter_map(line).filter(|(name, value)| old.get(name) != Some(value)).map(|(name, value)| (name, value.to_owned())).collect()
}

/// `now` (the player's `bindings.ini`) with what the launcher changed in Clancy's file, which says `clancy`: `seen` is what that said the last time.
/// Keys changed in the game's own menu stay, but where the launcher changed the same one later. Without `seen` (3.0.0 kept nothing) all of Clancy's
/// file that is not as usual counts if it was written `later` than the player's, else nothing.
fn brought_up(now: &str, clancy: &str, seen: Option<&str>, later: bool, usual: &str) -> String {
    let new = taken_over(clancy, usual).0;
    let before = match seen {
        Some(seen) => taken_over(seen, usual).0,
        None if later => usual.to_owned(),
        None => return now.to_owned(),
    };
    with_lines(now, others(&new, &before))
}

/// What the launcher changed since the last start, put into the `bindings.ini` at `path`, which says `now`; what that says then.
pub(crate) fn changed_since(path: &Path, now: String, usual: &str) -> String {
    let Some((from, clancy)) = file() else { return now };
    let last = text_of(&seen_at(path)).ok();
    if last.as_deref() == Some(clancy.as_str()) {
        return now;
    }
    let written = |path: &Path| std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let text = brought_up(&now, &clancy, last.as_deref(), written(&from) > written(path), usual);
    if text != now {
        // (What stood there under 3.0.0 stays beside it, once.)
        let kept = if last.is_none() { super::mnk::keep_old(path, usual) } else { Ok(()) };
        if let Err(e) = kept.and_then(|()| super::mnk::save_atomic(path, &text)) {
            tracing::warn!(file = %path.display(), "mouse and keyboard: the launcher's keys count, but bindings.ini cannot be written: {e}");
            return text;
        }
        tracing::info!(file = %path.display(), from = %from.display(), "mouse and keyboard: the keys changed in the launcher are taken over");
    }
    seen(path);
    text
}

/// The first `bindings.ini` of a player: `usual`, with the keys they have in Clancy.
pub(crate) fn first_bindings(usual: &str) -> String {
    let Some((path, clancy)) = file() else { return usual.to_owned() };
    let (text, changed) = taken_over(&clancy, usual);
    tracing::info!(file = %path.display(), changed, "mouse and keyboard: Clancy's keys are taken over into the new bindings.ini");
    text
}

static SCREENSHOT: std::sync::Mutex<Option<Vec<u8>>> = std::sync::Mutex::new(None);

/// The keys for a screenshot: Clancy's, F12 without a line. (Read once, and after [`screenshot_keys_changed`].)
pub fn screenshot_keys() -> Vec<u8> {
    let mut keys = SCREENSHOT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    keys.get_or_insert_with(|| screenshot_in(&file().map(|(_, text)| text).unwrap_or_default())).clone()
}

/// The line for them in Clancy's file is another.
pub fn screenshot_keys_changed() {
    *SCREENSHOT.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
}

fn screenshot_in(clancy: &str) -> Vec<u8> {
    const F12: u8 = 0x7b;
    let said = lines(clancy);
    let known = said.get("screenshot").or_else(|| said.get("screen_shot")).and_then(|value| keys(value));
    known.map_or_else(|| vec![F12], |names| names.into_iter().filter_map(key).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mnk::DEFAULT_BINDINGS_INI as USUAL;

    fn line<'a>(text: &'a str, name: &str) -> &'a str {
        text.lines().find_map(|line| line.split_once(" = ").filter(|(n, _)| *n == name)).unwrap_or_else(|| panic!("no {name}")).1
    }

    #[test]
    fn only_the_lines_that_were_changed_are_others() {
        let old = "# mine\r\njump = Space\r\nlt_strength = 60 # half\r\n";
        assert_eq!(with(old, &[("lt_strength", "55"), ("rt_strength", "80")]), "# mine\r\njump = Space\r\nlt_strength = 55\r\nrt_strength = 80\r\n");
        assert_eq!(lines(&with("", &[("vibrate_game", "0")]))["vibrate_game"], "0");
    }

    #[test]
    fn clancys_keys_stand_in_the_new_file() {
        let clancy = "\u{FEFF}; mine\n[keys]\nsprint = LShift ; run\nmelee = Mouse4\nenter_vehicle=G\nPAUSE = P\nshoot_key = X\ncover = none\nhorn = nonsense\n\
            sensitivity = 2\ninvert_y = 1\nkeyboard_driving = 0\nvehicle_auto_center = 0\nwalk = LAlt\nwalk_scale = 0.3\n";
        let (text, _) = taken_over(clancy, USUAL);
        assert_eq!(["A", "X", "Y", "Menu", "RT", "RB", "Walk"].map(|n| line(&text, n)), ["LShift, Enter", "Space, Mouse4", "G", "Esc, P, M", "Mouse1, X", "none", "LAlt"]);
        assert_eq!(["Horn", "MoveUp", "B"].map(|n| line(&text, n)), ["N", "W", "R, Backspace"], "what it does not say, or not so that it is known");
        assert_eq!(["AimSensitivity", "InvertY", "KeyboardDriving", "VehicleAutoCenter", "AutoPadLayout", "WalkScale"].map(|n| line(&text, n)), ["0.00300", "1", "0", "off", "0", "0.3"]);
        assert_eq!(text.lines().count(), USUAL.lines().count() + 1, "WalkScale has no line in the usual file");
    }

    #[test]
    fn a_hotkey_kept_where_there_was_no_file_leaves_the_keyboard_alone() {
        let new = kept_in(false, "", &[("hotkey_fps", "F7")]);
        assert_eq!(lines(&new)["hotkey_fps"], "F7");
        let mine = with_lines(USUAL, [("Headlights", "J".to_owned())]);
        assert_eq!(brought_up(&mine, &new, None, true, USUAL), mine);
        assert_eq!(taken_over(&new, USUAL), (USUAL.to_owned(), 0));
        // A file that is there gets no line it was not given.
        assert_eq!(kept_in(true, "sensitivity = 2\n", &[("hotkey_fps", "F7")]), with("sensitivity = 2\n", &[("hotkey_fps", "F7")]));
    }

    #[test]
    fn what_the_launcher_changes_later_counts_and_the_games_own_changes_stay() {
        let was = "profile = clancy\nhorn = N\n";
        let mine = with_lines(USUAL, [("Headlights", "J".to_owned())]);
        let now = brought_up(&mine, "profile = clancy\nhorn = K\n", Some(was), false, USUAL);
        assert_eq!((line(&now, "Horn"), line(&now, "Headlights")), ("K", "J"));
        // Back to the usual key is a change too, and the same file none.
        let back = brought_up(&now, was, Some("profile = clancy\nhorn = K\n"), false, USUAL);
        assert_eq!((line(&back, "Horn"), line(&back, "Headlights")), ("N", "J"));
        assert_eq!(brought_up(&now, was, Some(was), true, USUAL), now);
        // Nothing was kept (3.0.0): the launcher's file counts if it is the later one.
        assert_eq!(line(&brought_up(&mine, "profile = clancy\nhorn = K\n", None, true, USUAL), "Horn"), "K");
        assert_eq!(brought_up(&mine, "profile = clancy\nhorn = K\n", None, false, USUAL), mine);
    }

    #[test]
    fn clancys_own_layout_changes_nothing_but_what_the_player_did() {
        let (text, changed) = taken_over("profile = clancy\nlook_behind = Mouse3\nfocus = none\nsprint = SHIFT\n", USUAL);
        assert_eq!((text.as_str(), changed), (USUAL, 0));
        let (text, changed) = taken_over("profile = clancy\ncover = Mouse5\n", USUAL);
        assert_eq!((line(&text, "RB"), line(&text, "AutoPadLayout"), changed), ("Mouse5", "0", 2));
    }

    #[test]
    fn a_file_without_keys_is_the_classic_layout_as_clancy_reads_it() {
        let (text, _) = taken_over("sensitivity = 2\n", USUAL);
        assert_eq!(["Y", "Walk", "QuickThrow", "AimSensitivity"].map(|n| line(&text, n)), ["F, E", "G", "none", "0.00300"]);
    }

    #[test]
    fn the_key_for_a_screenshot_is_clancys() {
        assert_eq!(screenshot_in(""), [0x7b]);
        assert_eq!(screenshot_in("screenshot = F9, Num5"), [0x78, 0x65]);
        assert!(screenshot_in("screenshot = none").is_empty());
    }
}
