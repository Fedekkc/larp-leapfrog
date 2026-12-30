//! larp-leapfrog 3 (`docs/LEAPFROG3.md`): one switch for all of the fork's, `CLANCY_FORK_PROFILE`.
//!
//! `8gb` gives every `CLANCY_FORK_*` switch in [`RECOMMENDED`] the value recommended for a card with little memory, `off` turns the fork off, and
//! without it (`auto`) AMD's cards under 10 GB have `8gb` and all others `off`. What the player sets by its own name counts before the profile, and
//! `CLANCY_FORK=0` or `=1` before both. The log says once which values are in use.
use std::sync::OnceLock;

const AMD: u32 = 0x1002;
/// AMD's cards with less than this have the profile by themselves.
const SMALL_CARD: u64 = 10 << 30;

/// The switches and what the profile gives them. (Those a module reads by itself have the same value there by default: a new one of the fork's belongs
/// here too, so that the log's line has it.) An empty value: not set. From [`ALONE`] on they are read whatever the profile, and are here for that line.
///
/// On unasked are only what asks Windows to leave a few textures where they are, and what measures ([`ON_UNASKED`]). Since upstream 3.1.10 and 3.1.11 the
/// fork has nothing of its own that moves memory: what brought it back, chose which textures go or shared what builds work in is gone.
const RECOMMENDED: [(&str, &str); 10] = [
    ("CLANCY_FORK_TRACK", "0"),
    ("CLANCY_FORK_MARGIN_MB", "300"),
    ("CLANCY_FORK_OWNER", "1"),
    // ([`ALONE`].)
    ("CLANCY_FORK_WATCH", "1"),
    ("CLANCY_FORK_PRESENT", "1"),
    ("CLANCY_FORK_PERF", "0"),
    ("CLANCY_FORK_PASS_TIMES", "0"),
    ("CLANCY_FORK_RT", ""),
    ("CLANCY_FORK_FINAL_BLUR", "0"),
    ("CLANCY_FORK_XESS_RESUME", "0"),
];
/// What the profile turns on unasked, and with which value. Nothing else.
#[cfg(test)]
const ON_UNASKED: [(&str, &str); 3] = [("CLANCY_FORK_OWNER", "1"), ("CLANCY_FORK_WATCH", "1"), ("CLANCY_FORK_PRESENT", "1")];
/// The first of [`RECOMMENDED`] that does not go by `CLANCY_FORK` and the profile.
const ALONE: usize = 3;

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
        own.or_else(|| RECOMMENDED.iter().find(|(n, v)| self.on && *n == name && !v.is_empty()).map(|(_, v)| (*v).into()))
    }

    pub(super) fn line(&self, get: impl Fn(&str) -> Option<String>) -> String {
        let said = |some: &[(&str, &str)]| {
            let one = |(name, usual): &(&str, &str)| {
                let own = get(name).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty() && v != usual);
                let short = name.trim_start_matches("CLANCY_FORK_").to_ascii_lowercase();
                match own {
                    Some(v) => format!("{short}={v} (the player's)"),
                    None if usual.is_empty() => format!("{short}=(not set)"),
                    None => format!("{short}={usual}"),
                }
            };
            some.iter().map(one).collect::<Vec<_>>().join(", ")
        };
        let (memory, alone) = RECOMMENDED.split_at(ALONE);
        if self.on {
            format!("profile 8gb ({}): {}; whatever the profile: {}", self.why, said(memory), said(alone))
        } else {
            format!("profile off ({}): the fork's switches for memory do nothing (CLANCY_FORK_PROFILE=8gb turns them on); whatever the profile: {}", self.why, said(alone))
        }
    }
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

static PROFILE: OnceLock<Profile> = OnceLock::new();

/// The renderer has its card: which profile it gets, said once.
pub(super) fn begin(vendor: u32, dedicated: u64) {
    let profile = Profile::of(env, vendor, dedicated);
    // (Not kept in tests: other modules' tests in the same process go by upstream's values.)
    if !cfg!(test) && PROFILE.set(profile).is_ok() {
        tracing::info!("leapfrog3: card {vendor:#06x} with {} MiB: {}", dedicated >> 20, profile.line(env));
    }
}

/// The fork is on on this card. (Never in tests, nor before there is a card.)
pub(super) fn active() -> bool {
    PROFILE.get().is_some_and(|p| p.on)
}

/// The value of one of the fork's switches; nothing while there is no card or the fork is off.
pub(super) fn var(name: &str) -> Option<String> {
    PROFILE.get().filter(|p| p.on).and_then(|p| p.value(env, name))
}

#[cfg(test)]
mod tests {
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
        let get = set(&[("CLANCY_FORK_MARGIN_MB", "200"), ("CLANCY_FORK_TRACK", " ")]);
        let p = Profile::of(&get, AMD, 8 * GIB);
        assert_eq!(p.value(&get, "CLANCY_FORK_MARGIN_MB").as_deref(), Some("200"));
        assert_eq!(p.value(&get, "CLANCY_FORK_TRACK").as_deref(), Some("0"), "an empty one is none");
        assert_eq!(p.value(&get, "CLANCY_FORK_NOBODY"), None);
        let line = p.line(&get);
        assert_eq!(
            line,
            "profile 8gb (auto): track=0, margin_mb=200 (the player's), owner=1; whatever the profile: watch=1, present=1, perf=0, pass_times=0, rt=(not set), final_blur=0, xess_resume=0"
        );
        assert_eq!(p.value(&get, "CLANCY_FORK_RT"), None, "no value of the profile's");
        let line = Profile::of(set(&[("CLANCY_FORK", "0")]), AMD, 8 * GIB).line(set(&[("CLANCY_FORK_RT", "min")]));
        assert!(line.contains("rt=min (the player's)") && !line.contains("track="), "{line}");
        assert_eq!((RECOMMENDED[ALONE - 1].0, RECOMMENDED[ALONE].0), ("CLANCY_FORK_OWNER", "CLANCY_FORK_WATCH"));
        let off = Profile::of(set(&[]), 0x10DE, 8 * GIB);
        assert_eq!((off.value(set(&[]), "CLANCY_FORK_OWNER"), off.value(set(&[]), "CLANCY_FORK").as_deref()), (None, Some("0")));
        assert!(off.line(set(&[])).starts_with("profile off (auto)"));
    }

    /// Unasked, nothing that moves memory or changes who has it. Whoever adds a switch says here what it is.
    #[test]
    fn unasked_the_profile_moves_nothing_and_measures() {
        // (A size, which says nothing by itself.)
        let on = |(name, v): &&(&str, &str)| *name != "CLANCY_FORK_MARGIN_MB" && !v.is_empty() && !is_no(v);
        assert_eq!(RECOMMENDED.iter().filter(on).copied().collect::<Vec<_>>(), ON_UNASKED);
        let p = Profile::of(set(&[]), AMD, 8 * GIB);
        for gone in ["SQUEEZE", "RELEASE", "ROOM_NET", "RECLAIM", "BENCH", "BENCH_SHARED", "COLD", "RESERVE_MB", "RETURN", "STREAM", "SPARE", "TEST_PRESSURE_MB", "GLASS_PREPASS"] {
            assert_eq!(p.value(set(&[]), &format!("CLANCY_FORK_{gone}")), None, "{gone}");
        }
        assert_eq!(p.value(set(&[("CLANCY_FORK_TRACK", "1")]), "CLANCY_FORK_TRACK").as_deref(), Some("1"));
    }
}
