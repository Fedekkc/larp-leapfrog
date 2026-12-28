//! Clancy's settings for the optional native NGX neural pass.
use crate::panels::f1::base::gpu::dlss::neural::{self as nr, DEFAULTS, Options};
use clancy_native_core::i18n::text;
use std::path::Path;
use std::sync::Mutex;

static CURRENT: Mutex<Options> = Mutex::new(DEFAULTS);
/// Its rows; what each is called and does is `neural.<row>.label` and `.about` of the texts.
const ROWS: [&str; 13] = ["enabled", "passes", "resolution", "preset", "style", "intensity", "tone", "color", "lights", "structure", "skin", "mask", "ui"];
pub(super) fn rows() -> impl Iterator<Item = &'static str> {
    ROWS.into_iter()
}
/// Only NVIDIA's cards have it: on another its rows would do nothing. (Not known yet: they are there.)
pub(super) fn for_this_card() -> bool {
    static NVIDIAS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    match NVIDIAS.get() {
        Some(&is) => is,
        None => crate::render::figures::card_ids().is_none_or(|(maker, ..)| *NVIDIAS.get_or_init(|| maker == 0x10de)),
    }
}
pub(super) fn label(k: &str) -> String {
    text(&format!("neural.{k}.label")).to_owned()
}
/// A value as the player reads it; the file keeps the English word.
fn told(value: String) -> String {
    match value.as_str() {
        "Off" => text("menu.choice.off").to_owned(),
        "On" => text("menu.choice.on").to_owned(),
        "Auto" => text("menu.choice.auto").to_owned(),
        _ => value,
    }
}
fn choices(k: &str) -> Vec<String> {
    match k {
        "preset" | "style" => (0..4).map(|i| i.to_string()).collect(),
        "passes" => (1..=nr::MOST_PASSES).map(|i| i.to_string()).collect(),
        "enabled" | "lights" | "mask" | "ui" => vec!["Off".into(), "On".into()],
        "resolution" => clancy_native_game::settings::SETTINGS.iter().filter(|o| o.key == RESOLUTION).flat_map(|o| o.choices).map(|c| c.text.to_owned()).collect(),
        _ => {
            let mut result = Vec::new();
            if k == "skin" {
                result.push("Auto".into())
            }
            result.extend((0..=20).map(|n| format!("{}%", n * 5)));
            result
        }
    }
}
/// Whether it is on and the size it works at are settings of this program; the rest is in `dlss5.ini`, as Clancy has it.
const ENABLED: &str = "neural_rendering";
const RESOLUTION: &str = "neural_rendering_scale";
fn setting(key: &str) -> Option<&'static str> {
    match key {
        "enabled" => Some(ENABLED),
        "resolution" => Some(RESOLUTION),
        _ => None,
    }
}
fn shown(setting: &str) -> Option<crate::settings::Shown> {
    crate::settings::shown().into_iter().find(|o| o.def.key == setting)
}
/// Which of the setting's choices counts. (The first is what it is by itself.)
fn chosen(setting: &str) -> usize {
    shown(setting).map_or(0, |o| match &o.fixed {
        Some((value, _)) => o.def.choices.iter().position(|c| c.text == value).unwrap_or(0),
        None => o.pick.unwrap_or(0),
    })
}
fn get(o: Options, k: &str) -> usize {
    let level = |v: f32| (v * 20.).round() as usize;
    match k {
        "passes" => o.passes.saturating_sub(1) as usize,
        "preset" => o.preset as usize,
        "style" => o.style as usize,
        "intensity" => level(o.intensity),
        "tone" => level(o.tone),
        "color" => level(o.color),
        "lights" => o.lights as usize,
        "structure" => level(o.structure),
        "skin" => {
            if o.skin < 0. {
                0
            } else {
                1 + level(o.skin)
            }
        }
        "mask" => o.mask as usize,
        "ui" => o.ui as usize,
        _ => 0,
    }
}
fn put(o: &mut Options, k: &str, i: usize) -> bool {
    if !rows().any(|r| r == k) || i >= choices(k).len() {
        return false;
    }
    let v = i as f32 / 20.;
    match k {
        "enabled" | "resolution" => {}
        "passes" => o.passes = i as u32 + 1,
        "preset" => o.preset = i as u32,
        "style" => o.style = i as u32,
        "intensity" => o.intensity = v,
        "tone" => o.tone = v,
        "color" => o.color = v,
        "lights" => o.lights = i == 1,
        "structure" => o.structure = v,
        "skin" => o.skin = if i == 0 { -1. } else { (i - 1) as f32 / 20. },
        "mask" => o.mask = i == 1,
        "ui" => o.ui = i == 1,
        _ => return false,
    }
    true
}

pub(super) struct Row {
    pub values: Vec<String>,
    pub at: usize,
    pub help: String,
}
pub(super) fn default_index(key:&str)->usize {get(DEFAULTS,key)}
pub(super) fn row(key: &str) -> Row {
    let o = *CURRENT.lock().unwrap_or_else(|e| e.into_inner());
    Row {
        values: choices(key).into_iter().map(told).collect(),
        at: setting(key).map_or_else(|| get(o, key), chosen),
        help: text(&format!("neural.{key}.about")).to_owned(),
    }
}
fn encode(o: Options) -> String {
    rows()
        .filter(|k| setting(k).is_none())
        .map(|k| format!("{k} = {}\n", choices(k)[get(o, k)]))
        .collect()
}
fn decode(s: &str) -> Options {
    let mut o = DEFAULTS;
    for line in s.lines() {
        if let Some((k, v)) = line.split_once('=') {
            let k = k.trim();
            if let Some(i) = choices(k)
                .iter()
                .position(|item| item.eq_ignore_ascii_case(v.trim()))
            {
                put(&mut o, k, i);
            }
        }
    }
    o
}
pub(super) fn load(path: &Path) {
    let o = std::fs::read_to_string(path.with_file_name("dlss5.ini"))
        .map(|s| decode(&s))
        .unwrap_or(DEFAULTS);
    *CURRENT.lock().unwrap_or_else(|e| e.into_inner()) = o;
    nr::configure(o);
}
pub(super) fn set(path: &Path, key: &str, index: Option<usize>) -> Result<(), String> {
    if let Some(of) = setting(key) {
        return crate::settings::choose(of, index);
    }
    let mut guard = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
    let mut o = *guard;
    if !put(&mut o, key, index.unwrap_or_else(|| get(DEFAULTS, key))) {
        return Err("Invalid neural option".into());
    }
    super::save(&path.with_file_name("dlss5.ini"), &encode(o))
        .map_err(|e| format!("Cannot save DLSS 5 settings: {e}"))?;
    *guard = o;
    nr::configure(o);
    Ok(())
}
#[test]
fn every_neural_choice_round_trips() {
    for k in rows().filter(|k| setting(k).is_none()) {
        for i in 0..choices(k).len() {
            let mut o = DEFAULTS;
            assert!(put(&mut o, k, i));
            assert_eq!(decode(&encode(o)), o);
            assert_eq!(get(o, k), i);
        }
    }
    assert_eq!(
        decode("skin = nan\nintensity = 500%\npreset = 99\npasses = 0\npasses = 11"),
        DEFAULTS
    );
}
#[test]
fn the_size_it_works_at_is_a_row_of_its_card() {
    assert_eq!(rows().position(|k| k == "resolution"), Some(2));
    assert_eq!(row("resolution").values, ["100%", "75%", "50%"]);
    assert_eq!((row("resolution").at, default_index("resolution")), (0, 0));
    // (It is in `settings.ini`, and has no second row among the others.)
    assert!(!encode(DEFAULTS).contains("resolution"));
    assert!(super::base::ours::has_row(RESOLUTION));
}
#[test]
fn every_row_has_its_texts() {
    for k in rows() {
        for what in ["label", "about"] {
            assert!(clancy_native_core::i18n::lookup(&format!("neural.{k}.{what}")).is_some(), "{k}.{what}");
        }
    }
    assert!(encode(DEFAULTS).contains("mask = Off") && encode(DEFAULTS).contains("skin = Auto"));
}
