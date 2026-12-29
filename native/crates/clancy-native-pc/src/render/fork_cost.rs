//! larp-leapfrog 3 (`docs/LEAPFROG3-COSTO.md`): the title's own settings at a cheaper value, for a card whose frame is the card's work.
//! `CLANCY_FORK_PERF`, off unless asked for:
//!
//! * nothing, `0`, `off`: as upstream has it.
//! * `1`: the settings of [`HELD`] with the best saving for what the picture loses: the fog's light and its ray march, the structures for rays, mirrors.
//! * `2`: those, and the rest of the table: the indirect light, shadows, reflections, particles, water, and fewer people and cars.
//!
//! Nothing is left out and no program is changed: every value is one the title has for the option itself, and it is given the way a variable of the
//! option's own would give it ([`hold`]), before the engine makes its first settings current. `settings.ini` is not written. What the player has at a
//! value as cheap or cheaper stays his. An option held here is held for the whole run: a choice in F1 counts from the start without the variable.
use std::sync::OnceLock;

use clancy_native_game::settings::{SETTINGS, Setting};

const ASKED: &str = "CLANCY_FORK_PERF";

/// An option's key, the value it is held at as `settings.ini` would have it, and the level from which on it is.
///
/// A field of the title's is held at the least of its values only, so that nothing the title has lower by itself is ever raised
/// (the table's test). What each is for and what was measured of it: `docs/LEAPFROG3-COSTO.md`.
const HELD: [(&str, &str, u8); 20] = [
    // The light of lamps in the fog (`GatherRaymarchedLocalLightsClassified*`), the dearest program of an RX 6600's frame.
    ("volumetrics_lighting_quality", "low", 1),
    ("volumetrics_raymarch_quality", "low", 1),
    ("volumetrics_raymarch_resolution_unclamped", "off", 1),
    // The structures for rays: their builds a frame, and their memory.
    ("bvh_quality", "low", 1),
    ("rt_lod_light_shadows", "off", 1),
    ("rt_dynamic_shadows", "off", 1),
    // A mirror draws the scene once more.
    ("mirror_quality", "low", 1),
    // The indirect light (`CS_ScreenProbes_*`, `CS_IrradianceCache_*`, `CS_Primary_Shade`) and the reflections (`CS_RaytracingResolve`).
    ("global_illumination_quality", "low", 2),
    ("reflection_quality", "low", 2),
    ("lighting_quality", "low", 2),
    // Shadows: the maps of the sun and of lamps, and the traced ones.
    ("directional_shadow_quality", "low", 2),
    ("local_shadow_quality", "low", 2),
    ("shadow_soft_shadows", "low", 2),
    ("shadow_grass_shadows", "low", 2),
    ("rt_directional_shadows", "low", 2),
    ("rt_local_shadows", "low", 2),
    ("particle_quality", "low", 2),
    ("water_lighting_quality", "low", 2),
    // Fewer of what is skinned, drawn into every shadow map and brought up to date in the structures for rays.
    ("crowd_density", "75%", 2),
    ("traffic_density", "75%", 2),
];

/// What the variable says: the level, or that it says nothing we know.
fn level_of(text: Option<&str>) -> Result<u8, ()> {
    match text.map(|t| t.trim().to_ascii_lowercase()).as_deref() {
        None | Some("" | "0" | "off" | "false" | "no") => Ok(0),
        Some("1" | "on" | "true" | "yes") => Ok(1),
        Some("2") => Ok(2),
        Some(_) => Err(()),
    }
}

fn setting(key: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|s| s.key == key)
}

/// What `key` is held at on this level: the value's text and its number.
fn wanted(level: u8, key: &str) -> Option<(&'static str, f64)> {
    let &(_, text, _) = HELD.iter().find(|(k, _, from)| *k == key && *from <= level && level > 0)?;
    let value = setting(key)?.choices.iter().find(|c| c.text == text)?.value;
    Some((text, value))
}

/// Whether the player's own value stays: it is as cheap as the level's, or cheaper. (Of every option in the table the lower value is the cheaper one.)
fn stays(chosen: Option<f64>, to: f64) -> bool {
    chosen.is_some_and(|own| own <= to + 1e-6)
}

/// A value as the file would have it.
fn text_of(key: &str, value: f64) -> String {
    let named = setting(key).and_then(|s| s.choices.iter().find(|c| (c.value - value).abs() < 1e-4));
    named.map_or_else(|| format!("{}", (value * 1000.0).round() / 1000.0), |c| c.text.to_owned())
}

/// Holds what the level holds. `opts`: each option's key, what the player has for it (by its variable or the file; none: nothing), and where the
/// value of its variable goes. Which are held and what it says of that; none: the level holds nothing.
fn held<'a>(level: u8, opts: impl Iterator<Item = (&'static str, Option<f64>, &'a mut Option<f64>)>) -> Option<(Vec<&'static str>, String)> {
    if level == 0 {
        return None;
    }
    let (mut keys, mut now, mut own) = (Vec::new(), Vec::new(), Vec::new());
    let mut opts: Vec<_> = opts.collect();
    // (In the table's order, which is that of the levels.)
    for &(key, ..) in &HELD {
        let Some((text, to)) = wanted(level, key) else { continue };
        let Some(of) = opts.iter_mut().find(|o| o.0 == key) else { continue };
        let chosen = of.1;
        match chosen.filter(|_| stays(chosen, to)) {
            Some(theirs) => own.push(format!("{key}={}", text_of(key, theirs))),
            None => {
                *of.2 = Some(to);
                keys.push(key);
                now.push(format!("{key}={text}"));
            }
        }
    }
    let own = if own.is_empty() { String::new() } else { format!("; the player's own, as cheap or cheaper: {}", own.join(", ")) };
    Some((keys, format!("level {level} ({ASKED}={level}): held for this run: {}{own}; settings.ini is not written", now.join(", "))))
}

/// The options were read: those of the level asked for are held, and the log says at what.
pub(crate) fn hold<'a>(opts: impl Iterator<Item = (&'static str, Option<f64>, &'a mut Option<f64>)>) {
    let said = std::env::var(ASKED).ok();
    let level = level_of(said.as_deref()).unwrap_or_else(|()| {
        tracing::warn!("leapfrog3: perf: {ASKED}={} is nothing it can be (0, 1, 2): nothing is held", said.as_deref().unwrap_or_default());
        0
    });
    if let Some((keys, line)) = held(level, opts) {
        tracing::info!("leapfrog3: perf: {line}");
        // (Not kept in tests: other modules' tests in the same process go by upstream's values.)
        if !cfg!(test) {
            let _ = HOLDS.set(keys);
        }
    }
}

/// The options held in this run.
static HOLDS: OnceLock<Vec<&'static str>> = OnceLock::new();

/// The variable that holds `key` in this run, for whoever is to say why a choice of the player's does not count; none: nothing here does.
pub(crate) fn holds(key: &str) -> Option<&'static str> {
    HOLDS.get().is_some_and(|keys| keys.contains(&key)).then_some(ASKED)
}

#[cfg(test)]
mod tests {
    use clancy_native_game::settings::Target;

    use super::*;

    /// As the options come: nothing chosen for any but these.
    fn run(level: u8, chosen: &[(&'static str, f64)]) -> (Vec<(&'static str, Option<f64>)>, Option<String>) {
        let mut variables: Vec<(&'static str, Option<f64>, Option<f64>)> =
            SETTINGS.iter().map(|s| (s.key, chosen.iter().find(|(k, _)| *k == s.key).map(|(_, v)| *v), None)).collect();
        let line = held(level, variables.iter_mut().map(|(key, chosen, variable)| (*key, *chosen, variable)));
        (variables.into_iter().filter(|v| v.2.is_some()).map(|(key, _, variable)| (key, variable)).collect(), line.map(|(keys, line)| format!("{} {line}", keys.len())))
    }

    #[test]
    fn it_is_off_unless_asked_for() {
        assert_eq!([None, Some(""), Some("0"), Some(" off "), Some("no")].map(level_of), [Ok(0); 5]);
        assert_eq!([Some("1"), Some(" ON "), Some("2")].map(level_of), [Ok(1), Ok(1), Ok(2)]);
        assert_eq!([Some("3"), Some("max"), Some("-1")].map(level_of), [Err(()); 3]);
        assert_eq!(run(0, &[]), (Vec::new(), None));
        assert_eq!(holds("bvh_quality"), None, "no test settles it");
        assert!(HELD.iter().all(|(key, ..)| wanted(0, key).is_none()));
    }

    #[test]
    fn every_row_is_an_option_of_the_titles_at_a_value_it_has() {
        for (i, &(key, text, from)) in HELD.iter().enumerate() {
            let of = setting(key).unwrap_or_else(|| panic!("{key} is no option"));
            let value = of.choices.iter().find(|c| c.text == text).unwrap_or_else(|| panic!("{key} cannot be {text}")).value;
            assert!((1..=2).contains(&from), "{key}");
            assert!(HELD[..i].iter().all(|(other, ..)| *other != key), "{key} is there twice");
            // In the order of the levels, so that the log's line has them so.
            assert!(HELD[..i].iter().all(|(.., before)| *before <= from), "{key}");
            match of.target {
                // (Never above what the title has by itself, whatever that is.)
                Target::Field { .. } => assert!(of.choices.iter().all(|c| c.value >= value), "{key}: {text} is not the least it can be"),
                Target::CrowdDensity | Target::TrafficDensity => assert!(value < 1.0 && value >= 0.5, "{key}"),
                other => panic!("{key}: {other:?} is not for a level"),
            }
            assert_eq!(wanted(from, key), Some((text, value)));
            assert_eq!(wanted(2, key), Some((text, value)), "the higher level has the lower one's");
        }
        assert_eq!(wanted(2, "taa"), None);
        assert_eq!(wanted(2, "object_detail_distance"), None, "nothing appears in sight because of a level");
    }

    #[test]
    fn the_levels_hold_what_the_table_says() {
        let count = |level| HELD.iter().filter(|(.., from)| *from <= level).count();
        assert_eq!((count(1), count(2)), (7, 20));
        let (first, line) = run(1, &[]);
        assert_eq!(first.len(), 7);
        assert!(first.contains(&("volumetrics_lighting_quality", Some(0.0))) && first.contains(&("bvh_quality", Some(0.0))));
        assert!(!first.iter().any(|(key, _)| *key == "global_illumination_quality"));
        let line = line.unwrap();
        assert!(line.starts_with("7 level 1 (CLANCY_FORK_PERF=1): held for this run: volumetrics_lighting_quality=low, volumetrics_raymarch_quality=low, "), "{line}");
        assert!(line.ends_with("mirror_quality=low; settings.ini is not written"), "{line}");
        let (second, line) = run(2, &[]);
        assert_eq!(second.len(), 20);
        assert!(first.iter().all(|held| second.contains(held)));
        assert!(second.contains(&("global_illumination_quality", Some(0.0))) && second.contains(&("crowd_density", Some(0.75))));
        assert!(line.unwrap().contains("traffic_density=75%"));
    }

    #[test]
    fn what_the_player_has_dearer_is_held_and_what_he_has_cheaper_stays() {
        // High and ultra come down; low is already there; half the people stay half.
        let chosen = [("volumetrics_lighting_quality", 3.0), ("global_illumination_quality", 2.0), ("reflection_quality", 0.0), ("crowd_density", 0.5), ("traffic_density", 1.25)];
        let (held, line) = run(2, &chosen);
        let of = |key: &str| held.iter().find(|(k, _)| *k == key).map(|(_, v)| v.unwrap());
        assert_eq!((of("volumetrics_lighting_quality"), of("global_illumination_quality"), of("traffic_density")), (Some(0.0), Some(0.0), Some(0.75)));
        assert_eq!((of("reflection_quality"), of("crowd_density")), (None, None));
        assert_eq!(held.len(), 18);
        let line = line.unwrap();
        assert!(line.contains("; the player's own, as cheap or cheaper: ") && line.contains("reflection_quality=low") && line.contains("crowd_density=50%"), "{line}");
        // The first level does not know the options of the second.
        assert_eq!(run(1, &chosen).0.len(), 7);
        assert_eq!((text_of("crowd_density", 0.5), text_of("crowd_density", 0.33), text_of("nobody", 2.0)), ("50%".to_owned(), "0.33".to_owned(), "2".to_owned()));
    }
}
