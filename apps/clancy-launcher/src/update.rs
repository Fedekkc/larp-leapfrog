//! Updates: the latest release by the release page's redirect (GitHub's API only when there is
//! none: it answers 60 requests an hour per address), and the update installed over this folder.
//! [larp-leapfrog] The fork's releases (github.com/Fedekkc/larp-leapfrog, `larp-leapfrog-<v>.zip`
//! and its `.sha256`), installed only into a folder of the fork (`LEAPFROG_VERSION`) and only
//! from a zip of the fork (its `LEAPFROG_VERSION` the release's): Clancy's are never installed.

use std::path::{Path, PathBuf};

use crate::paths::{FORK_VERSION_FILE, LAUNCHER_EXE, RELEASE_API, RELEASE_DOWNLOAD, RELEASE_LATEST, RELEASES_API, REPO_URL, Root};
use crate::services::robocopy;

/// A release's version as numbers (`v1.5.6` or `1.5.6`).
pub fn version_of(text: &str) -> Option<(u32, u32, u32)> {
    let t = text.trim().trim_start_matches('v');
    let mut p = t.split('.');
    let a = p.next()?.parse().ok()?;
    let b = p.next()?.parse().ok()?;
    let c = p.next()?.parse().ok()?;
    p.next().is_none().then_some((a, b, c))
}

/// A version's place in order: its numbers, then a release (`u32::MAX`) after its test builds
/// (`-test.N`: N). `v1.7.0` and `1.7.0-test.2`; anything else is `None`.
pub fn order_of(text: &str) -> Option<(u32, u32, u32, u32)> {
    let t = text.trim().trim_start_matches('v');
    let (base, suffix) = match t.split_once('-') {
        Some((b, s)) => (b, Some(s)),
        None => (t, None),
    };
    let (a, b, c) = version_of(base)?;
    // A date-like tag (v2026.12.06, the first release's) is no version: read as one, it
    // passed every 1.x and the test channel offered it (#316).
    if a >= 100 {
        return None;
    }
    let n = match suffix {
        None => u32::MAX,
        Some(s) => s.strip_prefix("test.")?.parse().ok()?,
    };
    Some((a, b, c, n))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: (u32, u32, u32),
    pub tag: String,
    /// [`order_of`] the tag.
    pub order: (u32, u32, u32, u32),
}

impl Release {
    /// The version as its tag names it, with a test build's suffix (`1.7.0-test.1`).
    pub fn version_text(&self) -> String {
        self.tag.trim_start_matches('v').to_owned()
    }
    /// A test build (from the test channel).
    pub fn is_test(&self) -> bool {
        self.order.3 != u32::MAX
    }
    pub fn name(&self) -> String {
        format!("larp-leapfrog-{}.zip", self.version_text())
    }
    /// The release's page on GitHub, with its notes.
    pub fn notes_url(&self) -> String {
        format!("{REPO_URL}/releases/tag/{}", self.tag)
    }
    pub fn zip_url(&self) -> String {
        format!("{RELEASE_DOWNLOAD}/{}/{}", self.tag, self.name())
    }
}

pub fn release_of_tag(tag: &str) -> Option<Release> {
    let order = order_of(tag)?;
    Some(Release { version: (order.0, order.1, order.2), tag: tag.trim().to_owned(), order })
}

/// The newest release or test build (`-test.N`, published as pre-releases) of the last 30, by
/// [`order_of`]: the test channel's (`update_channel = test`).
pub fn latest_with_tests() -> anyhow::Result<Option<Release>> {
    let json = clancy_net::text(RELEASES_API)?;
    Ok(tags_in_json(&json).iter().filter_map(|t| release_of_tag(t)).max_by_key(|r| r.order))
}

/// Every `tag_name` of a JSON list of releases.
pub fn tags_in_json(json: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = json;
    while let Some(at) = rest.find("\"tag_name\"") {
        rest = &rest[at..];
        if let Some(t) = tag_in_json(rest) {
            out.push(t);
        }
        rest = &rest["\"tag_name\"".len()..];
    }
    out
}

/// The latest release (`Ok(None)`: none the launcher can read).
pub fn latest() -> anyhow::Result<Option<Release>> {
    match clancy_net::location(RELEASE_LATEST) {
        Ok(to) => {
            let tag = to.trim_end_matches('/').rsplit('/').next().unwrap_or_default().to_owned();
            if let Some(r) = release_of_tag(&tag) {
                return Ok(Some(r));
            }
        }
        Err(e) => {
            // No redirect (GitHub changed the page?): the API, once.
            let json = clancy_net::text(RELEASE_API).map_err(|_| e)?;
            return Ok(tag_in_json(&json).and_then(|t| release_of_tag(&t)));
        }
    }
    let json = clancy_net::text(RELEASE_API)?;
    Ok(tag_in_json(&json).and_then(|t| release_of_tag(&t)))
}

/// The `tag_name` of a release's JSON.
fn tag_in_json(json: &str) -> Option<String> {
    let at = json.find("\"tag_name\"")? + "\"tag_name\"".len();
    let rest = json[at..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    Some(rest[..rest.find('"')?].to_owned())
}

/// What the installation is doing, for the window.
pub type Progress = std::sync::Arc<std::sync::Mutex<String>>;

/// Downloads, checks and installs `release` over the launcher's folder; `Ok(())` when done. The
/// running launcher is renamed (`Clancy Launcher.exe.old`, deleted at the next start) so that
/// the release's can take its place.
pub fn install(root: &Root, release: &Release, progress: &Progress) -> anyhow::Result<()> {
    use anyhow::bail;
    if !root.updatable() {
        bail!("not a larp-leapfrog release folder (no {FORK_VERSION_FILE} beside the launcher)");
    }
    if crate::paths::game_running() {
        bail!("{}", "close the game first");
    }
    let say = |s: String| {
        if let Ok(mut p) = progress.lock() {
            *p = s;
        }
    };
    let work = std::env::temp_dir().join(format!("clancy-update-{}", release.version_text()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work)?;
    let result = (|| -> anyhow::Result<()> {
        let zip = work.join(release.name());
        clancy_net::download(&release.zip_url(), &zip, |done, total| {
            say(match total {
                Some(t) if t > 0 => format!("{} / {} MB", done >> 20, t >> 20),
                _ => format!("{} MB", done >> 20),
            });
        })?;
        let sum = clancy_net::text(&format!("{}.sha256", release.zip_url()))?;
        check_hash(&zip, &sum)?;
        say("unzip".into());
        let x = work.join("x");
        clancy_net::unzip(&zip, &x, &[])?;
        release_in(&x, &release.version_text())?;
        say("copy".into());
        copy_over(&root.dir, &x)
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

/// The SHA-256 a `.sha256` file gives (its first word, upper case), if it is one.
pub fn hash_in(sum: &str) -> Option<String> {
    let want = sum.trim_start_matches('\u{feff}').split_whitespace().next()?.to_ascii_uppercase();
    (want.len() == 64 && want.bytes().all(|b| b.is_ascii_hexdigit())).then_some(want)
}

/// `zip`'s SHA-256 checked against a `.sha256` file's text.
pub fn check_hash(zip: &Path, sum: &str) -> anyhow::Result<()> {
    let got = clancy_net::sha256_file(zip)?;
    match hash_in(sum) {
        Some(want) if want == got => Ok(()),
        want => anyhow::bail!("SHA-256 {got}, expected {}", want.unwrap_or_default()),
    }
}

/// The first line of a version file (`LEAPFROG_VERSION`, `VERSION`), trimmed.
pub fn first_line(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok().and_then(|t| t.lines().next().map(|l| l.trim().trim_start_matches('\u{feff}').trim().to_owned())).filter(|v| !v.is_empty())
}

/// An unzipped release `x` checked: `bin\clancy.exe` and a `LEAPFROG_VERSION` that is `want`
/// (the release's tag, or the zip's own `VERSION` for a zip without a tag); its version.
pub fn release_in(x: &Path, want: &str) -> anyhow::Result<String> {
    use anyhow::bail;
    let version = first_line(&x.join(FORK_VERSION_FILE));
    let Some(version) = version.filter(|_| x.join("bin").join("clancy.exe").is_file()) else {
        bail!("the zip is not a larp-leapfrog release folder (bin\\clancy.exe and {FORK_VERSION_FILE})");
    };
    if order_of(&version).is_none() || version != want.trim() {
        bail!("the zip's {FORK_VERSION_FILE} ({version}) is not {}", want.trim());
    }
    Ok(version)
}

/// An unzipped release `x` copied over the folder `dir`: its replacement shaders mirrored, the
/// running launcher renamed out of the way of the release's, the rest added and replaced (data,
/// cache, logs, the ini files and the downloaded DLLs are not in the zip and stay).
pub fn copy_over(dir: &Path, x: &Path) -> anyhow::Result<()> {
    use anyhow::{Context, bail};
    // The replacement shaders as the release has them (a shader dropped there must go).
    let code = robocopy(&x.join("bin").join("shader-replace"), &dir.join("bin").join("shader-replace"), &["/MIR"]);
    if code >= 8 {
        bail!("robocopy {code} (shader-replace)");
    }
    // This launcher out of the way of the release's (a running executable can be renamed,
    // not written over).
    let me = std::env::current_exe().context("the launcher's own path")?;
    let target = dir.join(LAUNCHER_EXE);
    if x.join(LAUNCHER_EXE).is_file() && same_file(&me, &target) {
        let old = old_path(&target);
        let _ = std::fs::remove_file(&old);
        std::fs::rename(&target, &old).context("renaming the running launcher")?;
    }
    let shaders = x.join("bin").join("shader-replace");
    let code = robocopy(x, dir, &["/E", "/XD", &shaders.display().to_string()]);
    if code >= 8 {
        bail!("robocopy {code}");
    }
    Ok(())
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

pub fn old_path(exe: &Path) -> PathBuf {
    let mut s = exe.as_os_str().to_owned();
    s.push(".old");
    PathBuf::from(s)
}

/// At the start: what an update left (the previous launcher renamed). [larp-leapfrog] Only
/// that: the old PowerShell launcher's files are Clancy's to tidy, not this launcher's.
pub fn tidy(root: &Root) {
    let me = root.dir.join(LAUNCHER_EXE);
    let _ = std::fs::remove_file(old_path(&me));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_and_tags() {
        assert_eq!(order_of("v1.7.0"), Some((1, 7, 0, u32::MAX)));
        assert_eq!(order_of("v1.7.0-test.2"), Some((1, 7, 0, 2)));
        assert!(order_of("v1.7.0-test.2") < order_of("1.7.0"));
        assert!(order_of("v1.7.0-test.1") > order_of("1.6.5"));
        assert_eq!(order_of("v1.7.0-linux.1"), None);
        assert_eq!(order_of("v2026.12.06"), None);
        let r = release_of_tag("v1.7.0-test.1").unwrap();
        assert_eq!((r.version_text().as_str(), r.name().as_str(), r.is_test()), ("1.7.0-test.1", "larp-leapfrog-1.7.0-test.1.zip", true));
        let json = r#"[{"tag_name": "v1.7.0-test.1","prerelease":true},{"tag_name":"v1.6.5"},{"tag_name":"v1.7.0-linux.1"}]"#;
        assert_eq!(tags_in_json(json), ["v1.7.0-test.1", "v1.6.5", "v1.7.0-linux.1"]);
        assert_eq!(version_of("v1.5.6"), Some((1, 5, 6)));
        assert_eq!(version_of("1.10.0"), Some((1, 10, 0)));
        assert_eq!(version_of("v2026.12.06.1"), None);
        assert!(version_of("v1.5.6").unwrap() > version_of("1.5.5").unwrap());
        let r = release_of_tag("v1.5.6").unwrap();
        assert_eq!(r.zip_url(), "https://github.com/Fedekkc/larp-leapfrog/releases/download/v1.5.6/larp-leapfrog-1.5.6.zip");
        assert_eq!(tag_in_json(r#"{"url":"x","tag_name": "v1.5.6","name":"y"}"#).as_deref(), Some("v1.5.6"));
    }
}
