//! larp-leapfrog 3 (`docs/LEAPFROG3-RT.md`): ray tracing that costs less, or none at all. `CLANCY_FORK_RT`, off unless asked for:
//!
//! * nothing, `on`: as upstream has it.
//! * `min`: the engine's own settings for rays are at their lowest ([`field`]), and a structure of something that moves is brought up to date every
//!   other time it is asked for ([`rests`]).
//! * `off`: nothing is built for rays ([`super::light::rays`]), and no program that traces runs. Upstream's own way for that is still there
//!   (`CLANCY_NATIVE_RENDER_RAYS=0`), but there the programs trace a scene with nothing in it, and an AMD card was seen not to come back from such a
//!   trace. Here they are taken from a second pack ([`PACK`]), made of the player's game as for a card that traces no rays: in it every ray is a miss
//!   without being traced. Whatever still traces is left out ([`super::pack::Pack::without_rays`]). Where that pack cannot be made, it is `min`.
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

const ASKED: &str = "CLANCY_FORK_RT";
/// The programs that trace rays, made so that they do not, beside `render.pack`; and what they were made for.
pub const PACK: &str = "render.no-rays.pack";
const PACK_FROM: &str = "render.no-rays.pack.from";
const PACK_DAMAGED: &str = "render.no-rays.pack.damaged";
const LOG: &str = "render.no-rays.log";
/// What `setup` says a pack is for: the game's build, the kind of card, the version of its making, and its length.
const MAIN: &str = "render.pack";
const MAIN_FROM: &str = "render.pack.from";
/// The end of the kind of a card that traces no rays (`clancy_native_pack::Card`).
const WITHOUT: &str = "-without-rays";
/// Another number, and it is made again.
const VERSION: u32 = 1;
/// Who makes it, and what he is asked.
const MAKER: &str = "clancy-native.exe";
pub const MAKES: &str = "no-rays";
/// All of the game's files are looked through for some sixty programs. The game waits for it once.
const PATIENCE: Duration = Duration::from_secs(300);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Mode {
    #[default]
    On,
    Min,
    Off,
}

impl Mode {
    /// What the variable says; none: it says nothing we know.
    fn of(text: &str) -> Option<Mode> {
        match text.trim().to_ascii_lowercase().as_str() {
            "" | "1" | "on" | "true" | "yes" => Some(Mode::On),
            "min" => Some(Mode::Min),
            "0" | "off" | "false" | "no" => Some(Mode::Off),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Mode::On => "on",
            Mode::Min => "min",
            Mode::Off => "off",
        }
    }
}

static MODE: OnceLock<Mode> = OnceLock::new();

/// Settled by [`begins`]; before that, and in a process that is not for playing, as upstream has it.
fn mode() -> Mode {
    MODE.get().copied().unwrap_or_default()
}

/// Rays are off for good, and there are programs for that.
pub(super) fn off() -> bool {
    mode() == Mode::Off
}

/// What it comes to: `off` only with programs that do not trace.
fn settled(asked: Mode, programs: impl FnOnce() -> Result<(), String>) -> (Mode, Option<String>) {
    match asked {
        Mode::Off => programs().map_or_else(|why| (Mode::Min, Some(why)), |()| (Mode::Off, None)),
        other => (other, None),
    }
}

/// Settles it for this run, before anybody asks whether rays find anything. `pack`: the engine's programs; `game`: the game's folder.
pub(crate) fn begins(pack: &Path, game: &Path) {
    let text = std::env::var(ASKED).unwrap_or_default();
    let asked = Mode::of(&text).unwrap_or_else(|| {
        tracing::warn!("leapfrog3: rt: {ASKED}={text} is nothing it can be (on, min, off)");
        Mode::On
    });
    let (now, why) = settled(asked, || programs(pack, game));
    if let Some(why) = why {
        tracing::warn!("leapfrog3: rt: not off, for there are no programs without rays: {why}");
    }
    let does = match now {
        Mode::On => "as upstream has it",
        Mode::Min => "the engine's settings for rays at their lowest, moving structures updated every other time",
        Mode::Off => "nothing is built for rays and no program traces; the light is estimated",
    };
    tracing::info!("leapfrog3: rt: {} (asked: {}): {does}", now.name(), asked.name());
    let _ = MODE.set(now);
}

// ---- `min` --------------------------------------------------------------------------------------------------------------------------------

/// The engine's settings for traced shadows and for the structures: their lowest value is 0 for each.
const FIELDS: [&str; 5] = ["rt_directional_shadows", "rt_local_shadows", "rt_lod_light_shadows", "rt_dynamic_shadows", "bvh_quality"];
/// Those that say how many rays the light and the reflections get. (Not without rays: there the player's choice of the light stays.)
const FIELDS_OF_LIGHT: [&str; 2] = ["global_illumination_quality", "reflection_quality"];

/// What a setting of the engine's is held at, whatever the player chose for it.
pub(crate) fn field(key: &str) -> Option<f64> {
    held(mode(), key)
}

fn held(mode: Mode, key: &str) -> Option<f64> {
    let is = match mode {
        Mode::On => false,
        Mode::Min => FIELDS.contains(&key) || FIELDS_OF_LIGHT.contains(&key),
        Mode::Off => FIELDS.contains(&key),
    };
    is.then_some(0.0)
}

static RESTED: AtomicU64 = AtomicU64::new(0);

/// Whether a structure that is there, whole and of the same make, stays as it is this time and is not brought up to date. `rested`: whether it
/// stayed so the last time; never twice in a row, however often the engine asks.
pub(super) fn rests(rested: &mut bool) -> bool {
    if mode() != Mode::Min {
        return false;
    }
    *rested = !*rested;
    RESTED.fetch_add((*rested).into(), Relaxed);
    *rested
}

/// For the line of counts of the structures.
pub(super) fn line() -> String {
    if mode() == Mode::Min { format!("; {} updates left out (leapfrog3)", RESTED.load(Relaxed)) } else { String::new() }
}

// ---- The programs that do not trace ------------------------------------------------------------------------------------------------------

/// What the main pack in `folder` is for, by its note: the kind of card.
pub fn kind(folder: &Path) -> Option<String> {
    let said = std::fs::read_to_string(folder.join(MAIN_FROM)).ok()?;
    said.split_whitespace().nth(1).map(str::to_owned)
}

/// The note beside the second pack: what the main one is for, and our own number and the length of the file.
fn note(folder: &Path) -> Option<String> {
    let main = std::fs::read_to_string(folder.join(MAIN_FROM)).ok()?;
    let bytes = std::fs::metadata(folder.join(PACK)).ok()?.len();
    Some(format!("{} | {VERSION} {bytes}", main.trim()))
}

/// Whether the second pack is there, whole, and made for the same as the main one.
pub fn fits(folder: &Path) -> bool {
    !folder.join(PACK_DAMAGED).exists() && note(folder).is_some_and(|now| std::fs::read_to_string(folder.join(PACK_FROM)).is_ok_and(|kept| kept == now))
}

/// Before the second pack is replaced: nothing says any more that it is good.
pub fn forget(folder: &Path) {
    for old in [PACK_FROM, PACK_DAMAGED] {
        let _ = std::fs::remove_file(folder.join(old));
    }
}

/// It is there under its name now.
pub fn keep(folder: &Path) -> Result<(), String> {
    let note = note(folder).ok_or("what the main pack is for is not known")?;
    std::fs::write(folder.join(PACK_FROM), note).map_err(|e| e.to_string())
}

/// Whether a program's code asks for a card that traces rays out of it.
pub fn traces(code: &[u8]) -> bool {
    super::renewed::traces(code)
}

/// Sees to it that there are programs that do not trace, for the main pack `pack`.
fn programs(pack: &Path, game: &Path) -> Result<(), String> {
    let folder = pack.parent().ok_or("the programs have no folder")?;
    if pack.file_name() != Some(MAIN.as_ref()) {
        return Err(format!("{} is not the pack that setup made", pack.display()));
    }
    let kind = kind(folder).ok_or("it is not known what card the programs are for")?;
    // (Such a card's own programs trace nothing.)
    if kind.ends_with(WITHOUT) || fits(folder) {
        return Ok(());
    }
    let maker = std::env::current_exe().ok().and_then(|own| Some(own.parent()?.join(MAKER))).filter(|m| m.is_file()).ok_or_else(|| format!("{MAKER} is not there"))?;
    tracing::info!("leapfrog3: rt: the programs without rays are made out of the game's files now (once; it can take some minutes)");
    let began = Instant::now();
    ask(&maker, game, folder, PATIENCE)?;
    if !fits(folder) {
        return Err(format!("they were made and do not fit ({LOG} has more)"));
    }
    tracing::info!("leapfrog3: rt: they were made in {:.0} s", began.elapsed().as_secs_f32());
    Ok(())
}

fn ask(maker: &Path, game: &Path, folder: &Path, patience: Duration) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::fs::File::create(folder.join(LOG)).map_err(|e| format!("{LOG}: {e}"))?;
    let errors = out.try_clone().map_err(|e| format!("{LOG}: {e}"))?;
    let mut other = Command::new(maker);
    other.arg(MAKES).arg(game).arg(folder).stdin(Stdio::null()).stdout(out).stderr(errors).creation_flags(CREATE_NO_WINDOW);
    let mut other = other.spawn().map_err(|e| format!("starting {}: {e}", maker.display()))?;
    let since = Instant::now();
    loop {
        match other.try_wait().map_err(|e| e.to_string())? {
            Some(ended) if ended.success() => return Ok(()),
            Some(ended) => return Err(format!("they could not be made ({ended}; {LOG} has more)")),
            None if since.elapsed() >= patience => {
                let _ = other.kill();
                let _ = other.wait();
                return Err(format!("they were not made within {} s", patience.as_secs()));
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_as_upstream_has_it_unless_asked_for() {
        assert_eq!(["", " on ", "1", "min", "MIN", "off", "0", "no"].map(Mode::of), [Mode::On, Mode::On, Mode::On, Mode::Min, Mode::Min, Mode::Off, Mode::Off, Mode::Off].map(Some));
        assert_eq!(Mode::of("less"), None);
        // (No test settles it.)
        assert_eq!((mode(), off(), field("bvh_quality"), line()), (Mode::On, false, None, String::new()));
        let mut rested = false;
        assert!(!rests(&mut rested) && !rested);
    }

    #[test]
    fn it_is_off_only_with_programs_that_do_not_trace() {
        assert_eq!(settled(Mode::Off, || Ok(())), (Mode::Off, None));
        assert_eq!(settled(Mode::Off, || Err("none".into())), (Mode::Min, Some("none".into())));
        for other in [Mode::On, Mode::Min] {
            assert_eq!(settled(other, || panic!("nobody needs them")), (other, None));
        }
    }

    #[test]
    fn the_settings_of_rays_are_held_at_their_lowest() {
        use clancy_native_game::settings::{SETTINGS, Target};
        for key in FIELDS.iter().chain(&FIELDS_OF_LIGHT) {
            let of = SETTINGS.iter().find(|s| s.key == *key).unwrap_or_else(|| panic!("{key} is a setting"));
            assert!(matches!(of.target, Target::Field { .. }) && of.choices.iter().any(|c| c.value == 0.0) && of.choices.iter().all(|c| c.value >= 0.0), "{key}");
            assert_eq!((held(Mode::On, key), held(Mode::Min, key)), (None, Some(0.0)));
        }
        assert_eq!(["rt_dynamic_shadows", "reflection_quality", "taa"].map(|key| held(Mode::Off, key)), [Some(0.0), None, None]);
        assert_eq!(held(Mode::Min, "taa"), None);
    }

    #[test]
    fn a_pack_without_rays_fits_the_one_it_was_made_beside() {
        let at = std::env::temp_dir().join(format!("clancy fork rt {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&at);
        std::fs::create_dir_all(&at).unwrap();
        let write = |name: &str, text: &str| std::fs::write(at.join(name), text).unwrap();
        assert!(!fits(&at) && kind(&at).is_none() && keep(&at).is_err());
        write(MAIN_FROM, "b99f amd-64-rdna2 5 800\n");
        assert_eq!(kind(&at).as_deref(), Some("amd-64-rdna2"));
        assert!(!fits(&at), "it is not there");
        write(PACK, "programs");
        assert!(!fits(&at), "nobody said that it is whole");
        keep(&at).unwrap();
        assert!(fits(&at));
        // It came to harm, it is another file, or the main one is another.
        write(PACK_DAMAGED, "");
        assert!(!fits(&at));
        forget(&at);
        keep(&at).unwrap();
        write(PACK, "cut");
        assert!(!fits(&at));
        write(PACK, "programs");
        assert!(fits(&at));
        write(MAIN_FROM, "b99f amd-64-rdna2 6 800\n");
        assert!(!fits(&at));
        // A card that traces nothing needs none; without a maker, or with a pack from elsewhere, there are none.
        assert!(programs(&at.join(MAIN), &at).is_err() && programs(&at.join("other.pack"), &at).is_err());
        write(MAIN_FROM, "b99f amd-64-rdna2-without-rays 5 800\n");
        assert_eq!(programs(&at.join(MAIN), &at), Ok(()));
        let _ = std::fs::remove_dir_all(&at);
    }

    #[test]
    fn whoever_makes_them_has_to_come_to_an_end() {
        let at = std::env::temp_dir().join(format!("clancy fork rt made {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&at);
        std::fs::create_dir_all(&at).unwrap();
        let maker = |name: &str, text: &str| {
            std::fs::write(at.join(name), text).unwrap();
            at.join(name)
        };
        let long = Duration::from_secs(60);
        assert_eq!(ask(&maker("makes.cmd", "@echo %1\r\n@exit /b 0\r\n"), &at, &at, long), Ok(()));
        assert!(std::fs::read_to_string(at.join(LOG)).unwrap().contains(MAKES));
        assert!(ask(&maker("fails.cmd", "@exit /b 1\r\n"), &at, &at, long).unwrap_err().contains("could not be made"));
        assert!(ask(&maker("slow.cmd", "@ping -n 20 127.0.0.1 >nul\r\n"), &at, &at, Duration::from_millis(300)).unwrap_err().contains("within"));
        let _ = std::fs::remove_dir_all(&at);
    }
}
