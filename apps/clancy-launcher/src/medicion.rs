//! [larp-leapfrog, frente medicion] Profiles for 8 GB cards and the 10-minute benchmark.
//!
//! PROFILES: three sets of the launcher's own choices (`launcher.ini` keys it already has, and
//! one `CLANCY_COPY_SLAB` in its `extra` field), applied together from the Performance panel.
//! Before the first profile is applied the choices it touches are copied to
//! `launcher-perfil-respaldo.ini` beside `launcher.ini`; Undo puts them back and removes the
//! copy. A profile changes nothing of the game's own files but what a Play writes anyway.
//! The predictions behind each are in docs/LEAD_MEDICION.md (INFERRED until the test matrix
//! there is measured).
//!
//! BENCHMARK: a Play with the choices of now, `CLANCY_INPUT_SCRIPT` (Clancy's own scripted pad,
//! `crates/clancy-hle/src/modules/gameinput/script.rs`) turning the camera slowly with the
//! right stick from 60 s after the title gets its input, and a label beside the log
//! (`logs\play.bench.json`). At the next start of the launcher (or the next Play) the log and
//! its label are copied to `logs\bench\<label>.log` / `.bench.json`, where
//! `tools\leapfrog_analisis.py logs\bench\*.log --bench` compares them.

use std::path::{Path, PathBuf};

use crate::settings::Settings;

/// The keys a profile sets (all of them known to `launcher.ini`), and `extra`'s variable.
pub const KEYS: &[&str] = &["console", "resolution", "upscaler", "frame_generation", "texture_detail", "stream_budget", "rt_omm", "quality_ultra"];
pub const SLAB: &str = "CLANCY_COPY_SLAB";

/// A profile: its id (the texts' `mz_p_<id>`), its values of [`KEYS`] in that order ("" leaves
/// the player's value as it is), and `CLANCY_COPY_SLAB` in `extra` (`Some`: set to it; `None`:
/// taken out).
pub struct Profile {
    pub id: &'static str,
    pub values: [&'static str; 8],
    pub slab: Option<&'static str>,
}

/// [2.5.0] The streaming pool is the automatic one ("default") in every profile: on Clancy 1.9.0
/// an 8 GB card's is 3000 MB (`crates/clancy-gpu/src/pager.rs` `AUTO_MEDIUM_MB`, measured upstream
/// against 2500, which refused tens of millions of hand-outs and gave worse 99th percentile
/// frames) and only the automatic one is elastic (`lower_budget`: `ELASTIC_BASE` is set for
/// `BUDGET_AUTO` alone). 2.3.0 / 2.4.0 wrote 2500 and 2800 here.
///
/// The output resolution: only Fluido changes it (to 1920x1080, said in its name, its note and the
/// list of changes shown when it is applied); Equilibrado and Calidad leave the player's.
pub const PROFILES: [Profile; 3] = [
    // Fluido: 1080p OUT (1280x720 inside, as now), XeSS 2x on fewer pixels, textures 2 down, the
    // automatic pool, and the copies of the title's buffers each in its own allocation.
    Profile { id: "fluido", values: ["series-s", "1920x1080", "fsr quality", "xess 2x", "2 levels down", "default", "on", "off"], slab: Some("0") },
    // Equilibrado: the player's output resolution, FSR performance, XeSS 2x, textures 2 down.
    Profile { id: "equilibrado", values: ["series-s", "", "fsr performance", "xess 2x", "2 levels down", "default", "on", "off"], slab: None },
    // Calidad: the player's output resolution, FSR balanced, textures 1 down.
    Profile { id: "calidad", values: ["series-s", "", "fsr balanced", "xess 2x", "1 level down", "default", "on", "off"], slab: None },
];

pub fn profile(id: &str) -> Option<&'static Profile> {
    PROFILES.iter().find(|p| p.id == id)
}

/// `extra`'s value of `name` (`CLANCY_X=1;CLANCY_Y=2`), if there.
pub fn extra_get(extra: &str, name: &str) -> Option<String> {
    extra.split(';').filter_map(|p| p.split_once('=')).find(|(k, _)| k.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_owned())
}

/// `extra` with `name` set to `value` (or taken out with `None`), the rest as it was.
pub fn extra_set(extra: &str, name: &str, value: Option<&str>) -> String {
    let mut parts: Vec<String> = extra
        .split(';')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .filter(|p| !p.split_once('=').is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(name)))
        .map(str::to_owned)
        .collect();
    if let Some(v) = value {
        parts.push(format!("{name}={v}"));
    }
    parts.join(";")
}

/// The profile the choices of now are, if one.
pub fn current(s: &Settings) -> Option<&'static str> {
    PROFILES
        .iter()
        .find(|p| KEYS.iter().zip(p.values.iter()).all(|(k, v)| v.is_empty() || s.get(k) == *v) && extra_get(s.get("extra"), SLAB).as_deref() == p.slab)
        .map(|p| p.id)
}

/// The backup's file beside `launcher.ini`.
pub fn backup_path(ini: &Path) -> PathBuf {
    ini.with_file_name("launcher-perfil-respaldo.ini")
}

/// Applies profile `id` to `s`; the choices before it are copied to `backup` first unless a
/// backup is already there (so Undo goes back to before the first profile). The keys it changed,
/// with the value before and after.
pub fn apply(s: &mut Settings, id: &str, backup: &Path) -> std::io::Result<Vec<(&'static str, String, String)>> {
    let Some(p) = profile(id) else { return Ok(Vec::new()) };
    if !backup.exists() {
        let mut text = String::from("; larp-leapfrog: the launcher's choices before the first profile (Undo puts them back)\r\n");
        for k in KEYS.iter().chain(std::iter::once(&"extra")) {
            text.push_str(&format!("{k} = {}\r\n", s.get(k)));
        }
        std::fs::write(backup, text)?;
    }
    let mut changed = Vec::new();
    for (k, v) in KEYS.iter().zip(p.values.iter()) {
        if !v.is_empty() && s.get(k) != *v {
            changed.push((*k, s.get(k).to_owned(), (*v).to_owned()));
            s.set(k, *v);
        }
    }
    let extra = extra_set(s.get("extra"), SLAB, p.slab);
    if extra != s.get("extra") {
        changed.push(("extra", s.get("extra").to_owned(), extra.clone()));
        s.set("extra", extra);
    }
    Ok(changed)
}

/// Puts back the choices `backup` keeps and removes it; false when there is none.
pub fn undo(s: &mut Settings, backup: &Path) -> std::io::Result<bool> {
    let Ok(text) = std::fs::read_to_string(backup) else { return Ok(false) };
    let kept = Settings::parse(&text);
    for k in KEYS.iter().chain(std::iter::once(&"extra")) {
        if text.lines().any(|l| l.split_once('=').is_some_and(|(key, _)| key.trim() == *k)) {
            s.set(k, kept.get(k));
        }
    }
    std::fs::remove_file(backup)?;
    Ok(true)
}

// ---- the benchmark ----

/// The label's file beside the log of the run it labels.
pub const LABEL: &str = "play.bench.json";

/// The scripted pad of a benchmark: the camera turned slowly by the right stick from 60 s after
/// the title gets its input to 13 minutes after (the load and the 10 minutes), then handed back.
/// No button is pressed. `turn` false: no script (stand still by hand).
pub fn script(turn: bool) -> Option<String> {
    turn.then(|| {
        "# larp-leapfrog: 10-minute benchmark (docs/LEAD_MEDICION.md). The camera turns slowly by the\r\n\
         # right stick of pad slot 0 from 60 s after the title gets its input; 0 0 hands it back.\r\n\
         h60 stick r 0.35 0\r\n\
         h780 stick r 0 0\r\n"
            .to_owned()
    })
}

/// A string as JSON.
fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The label of a benchmark started at `stamp` (`20261214-153000`) with the choices `s`.
pub fn label_name(s: &Settings, stamp: &str) -> String {
    format!("{stamp}_{}", current(s).unwrap_or("personalizado"))
}

/// The label's text: its name, the profile, the console, whether the camera turned, the choices.
pub fn label_text(s: &Settings, stamp: &str, turn: bool, version: &str) -> String {
    let mut choices: Vec<String> = KEYS.iter().chain(["frame_rate", "extra"].iter()).map(|k| format!("{}: {}", json_str(k), json_str(s.get(k)))).collect();
    choices.sort();
    format!(
        "{{\"etiqueta\": {}, \"perfil\": {}, \"consola\": {}, \"camara_girando\": {turn}, \"lanzado\": {}, \"launcher\": {}, \"ajustes\": {{{}}}}}\n",
        json_str(&label_name(s, stamp)),
        json_str(current(s).unwrap_or("personalizado")),
        json_str(s.get("console")),
        json_str(stamp),
        json_str(version),
        choices.join(", ")
    )
}

/// The environment a benchmark adds to a Play: the script, written to `logs\bench\script.txt`.
pub fn prepare(logs: &Path, s: &Settings, stamp: &str, turn: bool, version: &str) -> std::io::Result<Vec<(String, String)>> {
    let dir = logs.join("bench");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(logs.join(LABEL), label_text(s, stamp, turn, version))?;
    let mut env = Vec::new();
    if let Some(text) = script(turn) {
        let path = dir.join("script.txt");
        std::fs::write(&path, text)?;
        env.push(("CLANCY_INPUT_SCRIPT".to_owned(), path.display().to_string()));
    }
    Ok(env)
}

/// A finished benchmark's log and label copied to `logs\bench\<label>.log` / `.bench.json`, and
/// the label taken from beside `play.log` (a later Play is no benchmark). A label whose run
/// wrote no log (the game did not start) is only taken away. The copy's path, if one was made.
pub fn archive(logs: &Path) -> Option<PathBuf> {
    let label = logs.join(LABEL);
    let text = std::fs::read_to_string(&label).ok()?;
    let name = text
        .split("\"etiqueta\": \"")
        .nth(1)
        .and_then(|r| r.split('"').next())
        .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
        .unwrap_or("bench")
        .to_owned();
    let log = logs.join("play.log");
    let ran = match (std::fs::metadata(&log).and_then(|m| m.modified()), std::fs::metadata(&label).and_then(|m| m.modified())) {
        (Ok(l), Ok(b)) => l >= b && std::fs::metadata(&log).is_ok_and(|m| m.len() > 0),
        _ => false,
    };
    let dir = logs.join("bench");
    let mut out = None;
    if ran && std::fs::create_dir_all(&dir).is_ok() {
        let to = dir.join(format!("{name}.log"));
        if std::fs::copy(&log, &to).is_ok() && std::fs::write(dir.join(format!("{name}.bench.json")), &text).is_ok() {
            out = Some(to);
        }
    }
    if out.is_some() || !ran {
        let _ = std::fs::remove_file(&label);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lf-medicion-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn extra_keeps_the_other_variables() {
        assert_eq!(extra_set("CLANCY_D3D12_DRED=1", SLAB, Some("0")), "CLANCY_D3D12_DRED=1;CLANCY_COPY_SLAB=0");
        assert_eq!(extra_set("CLANCY_COPY_SLAB=0; CLANCY_D3D12_DRED=1", SLAB, None), "CLANCY_D3D12_DRED=1");
        assert_eq!(extra_get("a=1;clancy_copy_slab = 0", SLAB).as_deref(), Some("0"));
        assert_eq!(extra_set("", SLAB, None), "");
    }

    #[test]
    fn a_profile_is_applied_backed_up_once_and_undone() {
        let d = scratch("profile");
        let backup = backup_path(&d.join("launcher.ini"));
        let mut s = Settings::default();
        s.set("extra", "CLANCY_D3D12_DRED=1");
        s.set("upscaler", "fsr performance");
        s.set("frame_rate", "40");
        let before = s.clone();
        assert_eq!(current(&s), None);
        let changed = apply(&mut s, "fluido", &backup).unwrap();
        assert!(changed.iter().any(|(k, _, v)| *k == "resolution" && v == "1920x1080"));
        assert_eq!(current(&s), Some("fluido"));
        assert_eq!(s.get("extra"), "CLANCY_D3D12_DRED=1;CLANCY_COPY_SLAB=0");
        assert_eq!(s.get("frame_rate"), "40", "a key no profile names stays");
        // A second profile keeps the first backup: Undo goes back to before any.
        apply(&mut s, "calidad", &backup).unwrap();
        assert_eq!(current(&s), Some("calidad"));
        assert_eq!(s.get("extra"), "CLANCY_D3D12_DRED=1");
        assert_eq!(s.get("resolution"), "1920x1080", "Calidad leaves the output resolution as it is");
        assert!(undo(&mut s, &backup).unwrap());
        assert_eq!(s, before);
        assert!(!backup.exists());
        assert!(!undo(&mut s, &backup).unwrap());
    }

    #[test]
    fn no_profile_names_a_stream_budget_and_only_fluido_the_resolution() {
        let at = |k: &str| KEYS.iter().position(|x| *x == k).unwrap();
        for p in &PROFILES {
            assert_eq!(p.values[at("stream_budget")], "default", "{}: the automatic (elastic) pool", p.id);
            assert_eq!(p.values[at("resolution")].is_empty(), p.id != "fluido", "{}", p.id);
        }
        let mut s = Settings::default();
        s.set("resolution", "3840x2160");
        s.set("stream_budget", "2500");
        let d = scratch("keep-res");
        apply(&mut s, "equilibrado", &backup_path(&d.join("launcher.ini"))).unwrap();
        assert_eq!(s.get("resolution"), "3840x2160");
        assert_eq!(s.get("stream_budget"), "default");
        assert_eq!(current(&s), Some("equilibrado"));
    }

    #[test]
    fn every_profile_is_told_apart() {
        for p in &PROFILES {
            let mut s = Settings::default();
            let d = scratch(p.id);
            apply(&mut s, p.id, &backup_path(&d.join("launcher.ini"))).unwrap();
            assert_eq!(current(&s), Some(p.id));
        }
    }

    #[test]
    fn a_benchmark_is_labelled_and_its_log_archived_once() {
        let d = scratch("bench");
        let mut s = Settings::default();
        apply(&mut s, "equilibrado", &d.join("b.ini")).unwrap();
        let env = prepare(&d, &s, "20261214-153000", true, "2.2.0").unwrap();
        assert_eq!(env[0].0, "CLANCY_INPUT_SCRIPT");
        let script = std::fs::read_to_string(&env[0].1).unwrap();
        assert!(script.contains("h60 stick r 0.35 0") && script.contains("h780 stick r 0 0"));
        let label = std::fs::read_to_string(d.join(LABEL)).unwrap();
        assert!(label.contains("\"etiqueta\": \"20261214-153000_equilibrado\""), "{label}");
        assert!(label.contains("\"texture_detail\": \"2 levels down\""));
        // The game wrote its log after the label.
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(d.join("play.log"), "x\n").unwrap();
        let to = archive(&d).unwrap();
        assert!(to.ends_with("bench/20261214-153000_equilibrado.log"));
        assert!(d.join("bench/20261214-153000_equilibrado.bench.json").is_file());
        assert!(!d.join(LABEL).exists());
        assert!(archive(&d).is_none());
        // No script when the camera stands still.
        assert!(prepare(&d, &s, "20261214-160000", false, "2.2.0").unwrap().is_empty());
    }
}
