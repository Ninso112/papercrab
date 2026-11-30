//! Updates from GitHub releases, on the stable or the nightly channel.
//!
//! Stable releases are tagged `v<version>`; nightlies are prereleases tagged
//! `v<version>-nightly.<date>`, named after the version they lead up to, so a nightly comes
//! after the last release and before the next one. Only a copy put in place by
//! `linux/install.sh` (it leaves `install.sh` beside the binary) updates itself: the new
//! download's own `install.sh --update` installs it, the same way the first install did.
//! Network and archive work goes through `curl`, `sha256sum` and `tar`, like scanning
//! goes through `scanimage`.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

const RELEASES: &str = "https://api.github.com/repos/Ninso112/papercrab/releases?per_page=30";
pub const RELEASES_PAGE: &str = "https://github.com/Ninso112/papercrab/releases";
const NIGHTLY: &str = "-nightly.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    #[default]
    Stable,
    Nightly,
}

/// A release to update to: its version and the Linux download for this machine.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub url: String,
    /// `sha256:<hex>` as GitHub reports it for the download, when it does.
    pub digest: Option<String>,
}

/// This build's version. Nightlies are built with `PAPERCRAB_VERSION` set to theirs.
pub fn current_version() -> &'static str {
    option_env!("PAPERCRAB_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}

pub fn is_nightly(version: &str) -> bool {
    version.contains(NIGHTLY)
}

/// Whether version `a` is newer than `b`. A nightly comes before the release of the same
/// version (`0.2.0-nightly.20261130` < `0.2.0`), and nightlies of one version go by build.
pub fn newer(a: &str, b: &str) -> bool {
    let nums = |s: &str| {
        s.split('.')
            .map(|p| p.parse::<u64>().unwrap_or(0))
            .collect::<Vec<_>>()
    };
    let parse = |v: &str| {
        let v = v.trim_start_matches('v');
        match v.split_once(NIGHTLY) {
            Some((base, build)) => (nums(base), Some(nums(build))),
            None => (nums(v), None),
        }
    };
    let cmp = |a: &[u64], b: &[u64]| {
        (0..a.len().max(b.len()))
            .map(|i| {
                let (x, y) = (
                    a.get(i).copied().unwrap_or(0),
                    b.get(i).copied().unwrap_or(0),
                );
                x.cmp(&y)
            })
            .find(|o| o.is_ne())
            .unwrap_or(Ordering::Equal)
    };
    let (a, b) = (parse(a), parse(b));
    match cmp(&a.0, &b.0) {
        Ordering::Equal => match (a.1, b.1) {
            (Some(x), Some(y)) => cmp(&x, &y).is_gt(),
            (None, Some(_)) => true,
            _ => false,
        },
        o => o.is_gt(),
    }
}

/// The release to install over `current` from GitHub's list: the newest stable one, or on
/// the nightly channel the newest stable or nightly one. A nightly build on the stable
/// channel goes to the newest stable release even when that is older, so switching back to
/// stable works. Drafts, other prereleases and releases without a download for `arch` are
/// skipped.
pub fn pick(
    feed: &serde_json::Value,
    channel: Channel,
    current: &str,
    arch: &str,
) -> Option<Release> {
    let best = feed
        .as_array()?
        .iter()
        .filter(|r| !r["draft"].as_bool().unwrap_or(false))
        .filter_map(|r| {
            let version = r["tag_name"].as_str()?.trim_start_matches('v').to_string();
            let prerelease = r["prerelease"].as_bool().unwrap_or(false);
            if prerelease && !(channel == Channel::Nightly && is_nightly(&version)) {
                return None;
            }
            let name = format!("papercrab-{version}-linux-{arch}.tar.gz");
            let asset = r["assets"]
                .as_array()?
                .iter()
                .find(|a| a["name"].as_str() == Some(&name))?;
            Some(Release {
                url: asset["browser_download_url"].as_str()?.to_string(),
                digest: asset["digest"].as_str().map(str::to_string),
                version,
            })
        })
        .reduce(|best, r| {
            if newer(&r.version, &best.version) {
                r
            } else {
                best
            }
        })?;
    let back_to_stable =
        channel == Channel::Stable && is_nightly(current) && best.version != current;
    (newer(&best.version, current) || back_to_stable).then_some(best)
}

/// Asks GitHub for the release to update to; `None` when this one is up to date.
pub fn check(channel: Channel) -> Result<Option<Release>, String> {
    let out = Command::new("curl")
        .args([
            "-fsSL",
            "-H",
            "Accept: application/vnd.github+json",
            RELEASES,
        ])
        .output()
        .map_err(|e| format!("curl: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "{}: {}",
            crate::i18n::t("Couldn't reach GitHub", "GitHub nicht erreichbar"),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let feed: serde_json::Value =
        serde_json::from_slice(&out.stdout).map_err(|e| format!("GitHub: {e}"))?;
    Ok(pick(
        &feed,
        channel,
        current_version(),
        std::env::consts::ARCH,
    ))
}

/// Where `install.sh` put this copy (it leaves itself beside the binary), so it can update
/// itself. `None` for a copy run from a build folder or installed some other way.
pub fn install_dir() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    dir.join("install.sh").is_file().then_some(dir)
}

/// Downloads `release`, checks it against GitHub's digest and installs it with its own
/// `install.sh --update`. The running app keeps going; the new version starts next time.
pub fn install(release: &Release) -> Result<(), String> {
    let tmp = crate::scanner::scan::make_temp_dir().map_err(|e| e.to_string())?;
    let result = download_and_install(release, &tmp);
    let _ = std::fs::remove_dir_all(&tmp);
    result
}

fn download_and_install(release: &Release, tmp: &Path) -> Result<(), String> {
    let archive = tmp.join("papercrab.tar.gz");
    run(Command::new("curl")
        .args(["-fsSL", "-o"])
        .arg(&archive)
        .arg(&release.url))?;
    if let Some(expected) = release
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
    {
        let out = Command::new("sha256sum")
            .arg(&archive)
            .output()
            .map_err(|e| format!("sha256sum: {e}"))?;
        let actual = String::from_utf8_lossy(&out.stdout);
        if actual.split_whitespace().next() != Some(expected) {
            return Err(crate::i18n::t(
                "The download is damaged (checksum differs). Try again.",
                "Der Download ist beschädigt (Prüfsumme weicht ab). Bitte erneut versuchen.",
            )
            .into());
        }
    }
    run(Command::new("tar")
        .arg("-xzf")
        .arg(&archive)
        .arg("-C")
        .arg(tmp))?;
    let installer = std::fs::read_dir(tmp)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path().join("install.sh"))
        .find(|p| p.is_file())
        .ok_or("install.sh missing in the download")?;
    run(Command::new("sh").arg(installer).arg("--update"))
}

fn run(cmd: &mut Command) -> Result<(), String> {
    let name = cmd.get_program().to_string_lossy().into_owned();
    let out = cmd.output().map_err(|e| format!("{name}: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        let msg = if err.trim().is_empty() {
            String::from_utf8_lossy(&out.stdout).into_owned()
        } else {
            err.into_owned()
        };
        Err(format!("{name}: {}", msg.trim()))
    }
}

/// Starts the installed copy again and returns; the caller closes this window.
pub fn restart(dir: &Path) -> Result<(), String> {
    Command::new(dir.join("papercrab"))
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_order_nightlies_before_their_release() {
        assert!(newer("0.1.1", "0.1.0"));
        assert!(newer("0.10.0", "0.9.9"));
        assert!(newer("0.2.0", "0.2.0-nightly.20261130"));
        assert!(newer("0.2.0-nightly.20261130", "0.1.9"));
        assert!(newer("0.2.0-nightly.20261201", "0.2.0-nightly.20261130"));
        assert!(newer("0.2.0-nightly.20261130.2", "0.2.0-nightly.20261130"));
        assert!(newer("v0.2.0", "0.1.0"));
        assert!(!newer("0.2.0", "0.2.0"));
        assert!(!newer("0.2.0-nightly.20261130", "0.2.0"));
    }

    fn release(tag: &str, prerelease: bool) -> serde_json::Value {
        let v = tag.trim_start_matches('v');
        serde_json::json!({
            "tag_name": tag,
            "draft": false,
            "prerelease": prerelease,
            "assets": [{
                "name": format!("papercrab-{v}-linux-x86_64.tar.gz"),
                "browser_download_url": format!("https://example.invalid/{v}.tar.gz"),
                "digest": "sha256:00",
            }],
        })
    }

    fn feed() -> serde_json::Value {
        serde_json::json!([
            release("v0.2.0-nightly.20261201", true),
            release("v0.1.0", false),
            release("v0.2.0-rc.1", true),
            {"tag_name": "v0.9.0", "draft": true, "prerelease": false, "assets": []},
            {"tag_name": "v0.3.0", "draft": false, "prerelease": false, "assets": []},
        ])
    }

    fn picked(channel: Channel, current: &str) -> Option<String> {
        pick(&feed(), channel, current, "x86_64").map(|r| r.version)
    }

    #[test]
    fn stable_channel_takes_the_newest_stable_release() {
        assert_eq!(picked(Channel::Stable, "0.0.9").as_deref(), Some("0.1.0"));
        assert_eq!(picked(Channel::Stable, "0.1.0"), None);
    }

    #[test]
    fn nightly_channel_takes_nightlies_but_no_other_prereleases() {
        assert_eq!(
            picked(Channel::Nightly, "0.1.0").as_deref(),
            Some("0.2.0-nightly.20261201")
        );
        assert_eq!(picked(Channel::Nightly, "0.2.0-nightly.20261201"), None);
    }

    #[test]
    fn switching_back_to_stable_leaves_the_nightly() {
        assert_eq!(
            picked(Channel::Stable, "0.2.0-nightly.20261201").as_deref(),
            Some("0.1.0")
        );
    }

    #[test]
    fn releases_without_a_download_for_this_machine_are_skipped() {
        assert_eq!(pick(&feed(), Channel::Stable, "0.0.9", "aarch64"), None);
        let r = pick(&feed(), Channel::Stable, "0.0.9", "x86_64").unwrap();
        assert_eq!(r.url, "https://example.invalid/0.1.0.tar.gz");
        assert_eq!(r.digest.as_deref(), Some("sha256:00"));
    }
}
