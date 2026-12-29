//! larp-leapfrog 3 (`docs/LEAPFROG3-PREVENCION.md`): one switch for all of the fork's, `CLANCY_FORK_PROFILE`.
//!
//! `8gb` gives every `CLANCY_FORK_*` switch in [`RECOMMENDED`] the value recommended for a card with little memory, `off` turns the fork off, and
//! without it (`auto`) AMD's cards under 10 GB have `8gb` and all others `off`. What the player sets by its own name counts before the profile, and
//! `CLANCY_FORK=0` or `=1` before both. The log says once which values are in use.
use std::sync::OnceLock;

use super::fork_room::{AMD, SMALL_CARD};

/// The switches and what the profile gives them. (Those a module reads by itself have the same value there by default: a new one of the fork's belongs
/// here too, so that the log's line has it.)
const RECOMMENDED: [(&str, &str); 10] = [
    ("CLANCY_FORK_TRACK", "1"),
    ("CLANCY_FORK_SQUEEZE", "1"),
    ("CLANCY_FORK_RELEASE", "1"),
    ("CLANCY_FORK_MARGIN_MB", "300"),
    ("CLANCY_FORK_SQUEEZE_MB", "448"),
    ("CLANCY_FORK_BENCH", "1"),
    ("CLANCY_FORK_SPARE", "0"),
    ("CLANCY_FORK_RESERVE_MB", "192"),
    ("CLANCY_FORK_RETURN", "1"),
    ("CLANCY_FORK_STREAM", "1"),
];

pub(super) fn is_no(v: &str) -> bool {
    matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no")
}

fn is_yes(v: &str) -> bool {
    matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes")
}

/// Which values the fork's switches have on this card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Profile {
    on: bool,
    /// Why, for the log.
    why: &'static str,
}

impl Profile {
    pub(super) fn of(get: impl Fn(&str) -> Option<String>, vendor: u32, dedicated: u64) -> Profile {
        let small = vendor == AMD && dedicated > 0 && dedicated < SMALL_CARD;
        let (on, why) = match (get("CLANCY_FORK"), get("CLANCY_FORK_PROFILE")) {
            (Some(v), _) if is_no(&v) => (false, "CLANCY_FORK"),
            (Some(v), _) if is_yes(&v) => (true, "CLANCY_FORK"),
            (_, Some(v)) if is_no(&v) => (false, "CLANCY_FORK_PROFILE"),
            (_, Some(v)) if is_yes(&v) || v.trim().eq_ignore_ascii_case("8gb") => (true, "CLANCY_FORK_PROFILE"),
            _ => (small, "auto"),
        };
        Profile { on, why }
    }

    /// The value of a switch: the player's, else the profile's.
    pub(super) fn value(&self, get: impl Fn(&str) -> Option<String>, name: &str) -> Option<String> {
        if name == "CLANCY_FORK" {
            return Some(if self.on { "1" } else { "0" }.into());
        }
        let own = get(name).filter(|v| !v.trim().is_empty());
        own.or_else(|| RECOMMENDED.iter().find(|(n, _)| self.on && *n == name).map(|(_, v)| (*v).into()))
    }

    pub(super) fn line(&self, get: impl Fn(&str) -> Option<String>) -> String {
        if !self.on {
            return format!("profile off ({}): the fork's switches do nothing (CLANCY_FORK_PROFILE=8gb turns them on)", self.why);
        }
        let short = |name: &str| name.trim_start_matches("CLANCY_FORK_").to_ascii_lowercase();
        let all: Vec<String> = RECOMMENDED
            .iter()
            .map(|(name, usual)| {
                let v = self.value(&get, name).unwrap_or_default();
                let v = v.trim();
                format!("{}={v}{}", short(name), if v == *usual { "" } else { " (the player's)" })
            })
            .collect();
        format!("profile 8gb ({}): {}", self.why, all.join(", "))
    }
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

static PROFILE: OnceLock<Profile> = OnceLock::new();

/// The renderer has its card: which profile it gets, said once.
pub(super) fn begin(vendor: u32, dedicated: u64) -> Profile {
    let profile = Profile::of(env, vendor, dedicated);
    // (Not kept in tests: other modules' tests in the same process go by upstream's values.)
    if !cfg!(test) && PROFILE.set(profile).is_ok() {
        tracing::info!("leapfrog3: {}", profile.line(env));
    }
    profile
}

/// The value of one of the fork's switches; nothing while there is no card or the fork is off.
pub(super) fn var(name: &str) -> Option<String> {
    PROFILE.get().filter(|p| p.on).and_then(|p| p.value(env, name))
}

#[cfg(test)]
mod tests {
    use super::super::fork_room::Settings;
    use super::*;

    const GIB: u64 = 1 << 30;

    fn set<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| pairs.iter().find(|(k, _)| *k == name).map(|(_, v)| (*v).to_owned())
    }

    #[test]
    fn small_amd_cards_have_it_by_themselves_and_the_player_decides() {
        let on = |pairs: &[(&str, &str)], vendor, gib| Profile::of(set(pairs), vendor, gib * GIB).on;
        assert!(on(&[], AMD, 8));
        assert!(!on(&[], AMD, 12) && !on(&[], 0x10DE, 8) && !on(&[], AMD, 0));
        assert!(on(&[("CLANCY_FORK_PROFILE", "8GB")], 0x10DE, 8));
        assert!(!on(&[("CLANCY_FORK_PROFILE", "off")], AMD, 8));
        assert!(on(&[("CLANCY_FORK_PROFILE", "auto")], AMD, 8), "as without it");
        assert!(!on(&[("CLANCY_FORK", "0"), ("CLANCY_FORK_PROFILE", "8gb")], AMD, 8), "the main switch counts first");
        assert!(on(&[("CLANCY_FORK", "1"), ("CLANCY_FORK_PROFILE", "off")], AMD, 16));
    }

    #[test]
    fn a_switch_of_the_players_counts_before_the_profile() {
        let get = set(&[("CLANCY_FORK_MARGIN_MB", "200"), ("CLANCY_FORK_STREAM", " ")]);
        let p = Profile::of(&get, AMD, 8 * GIB);
        assert_eq!(p.value(&get, "CLANCY_FORK_MARGIN_MB").as_deref(), Some("200"));
        assert_eq!(p.value(&get, "CLANCY_FORK_STREAM").as_deref(), Some("1"), "an empty one is none");
        assert_eq!(p.value(&get, "CLANCY_FORK_NOBODY"), None);
        let line = p.line(&get);
        assert!(line.starts_with("profile 8gb (auto): track=1, ") && line.contains("margin_mb=200 (the player's)") && line.contains("stream=1"), "{line}");
        let off = Profile::of(set(&[]), 0x10DE, 8 * GIB);
        assert_eq!((off.value(set(&[]), "CLANCY_FORK_STREAM"), off.value(set(&[]), "CLANCY_FORK").as_deref()), (None, Some("0")));
        assert!(off.line(set(&[])).starts_with("profile off (auto)"));
    }

    #[test]
    fn the_first_stage_has_the_same_values_with_the_profile_as_by_itself() {
        let none = set(&[]);
        let p = Profile::of(&none, AMD, 8 * GIB);
        assert_eq!(Settings::from_env(|name| p.value(&none, name), AMD, 8 * GIB), Settings::from_env(&none, AMD, 8 * GIB));
        let p = Profile::of(set(&[("CLANCY_FORK_PROFILE", "off")]), AMD, 8 * GIB);
        assert_eq!(Settings::from_env(|name| p.value(&none, name), AMD, 8 * GIB), Settings::OFF);
    }
}
