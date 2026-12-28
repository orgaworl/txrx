//! Cross-platform self-updater backed by GitHub Releases.
//!
//! Uses the OS-native `curl` binary (pre-installed on macOS, Linux, and Windows 10/11)
//! so `txrx` inherits the system TLS trust store without adding heavy HTTP crate trees.

use serde::Deserialize;
use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// GitHub repository slug queried for releases.
pub const GITHUB_REPO: &str = "orgaworl/txrx";
/// Public releases page URL for manual inspection or fallback.
pub const RELEASES_PAGE_URL: &str = "https://github.com/orgaworl/txrx/releases";

/// Parsed semantic version supporting optional prerelease suffixes (e.g. `0.2.0-beta.1`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub prerelease: Option<String>,
}

impl SemVer {
    /// Parses tags like `v0.2.0`, `0.2.0`, or `v0.2.0-beta.1`.
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim().trim_start_matches(['v', 'V']);
        let (core, pre) = match trimmed.split_once('-') {
            Some((c, p)) => (c, Some(p.to_string())),
            None => (trimmed, None),
        };
        let mut parts = core.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let patch = parts.next().unwrap_or("0").parse().ok()?;
        Some(Self {
            major,
            minor,
            patch,
            prerelease: pre.filter(|s| !s.is_empty()),
        })
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (&self.prerelease, &other.prerelease) {
                (None, None) => Ordering::Equal,
                // Stable release ranks higher than a prerelease of the same X.Y.Z
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => a.cmp(b),
            })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Discovered newer release metadata ready for in-app display or installation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub title: String,
    pub html_url: String,
    pub prerelease: bool,
    /// Direct binary URL suitable for automatic in-place replacement (portable executable).
    pub binary_download_url: Option<String>,
    pub binary_asset_name: Option<String>,
    /// Native OS installer URL (`.dmg`, `.deb`, or `-setup.exe`) as secondary/fallback option.
    pub installer_download_url: Option<String>,
}

/// Live state machine for update checking and installation.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(ReleaseInfo),
    Downloading {
        tag: String,
    },
    ReadyToRestart {
        tag: String,
        target_path: PathBuf,
    },
    Error(String),
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

/// Removes any leftover `.old` executable left behind by a previous Windows self-update.
pub fn cleanup_stale_update_files() {
    if let Ok(exe) = std::env::current_exe() {
        let old = old_backup_path(&exe);
        if old.exists() {
            let _ = fs::remove_file(old);
        }
    }
}

/// Returns the platform-specific asset matchers `(binary_predicate, installer_predicate)`.
fn platform_asset_hints() -> (&'static str, &'static str, &'static str) {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        ("macos-aarch64", ".dmg", "")
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        ("macos-x86_64", ".dmg", "")
    }
    #[cfg(target_os = "windows")]
    {
        ("windows-x86_64", "-setup.exe", ".exe")
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        ("linux-x86_64", ".deb", "")
    }
}

/// Queries GitHub Releases synchronously (intended to run on a background executor thread).
pub fn check_for_updates_blocking(current_version: &str) -> Result<Option<ReleaseInfo>, String> {
    let url = format!("https://api.github.com/repos/{GITHUB_REPO}/releases?per_page=10");
    let ua = format!("txrx/{current_version}");
    let out = Command::new(curl_bin())
        .args([
            "-fsSL",
            "--max-time",
            "12",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            &format!("User-Agent: {ua}"),
            &url,
        ])
        .output()
        .map_err(|e| format!("Failed to invoke curl: {e}"))?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let detail = stderr.trim();
        return Err(if detail.is_empty() {
            format!("Update check failed (status {})", out.status)
        } else {
            format!("Update check failed: {detail}")
        });
    }

    let body = String::from_utf8_lossy(&out.stdout);
    select_newer_release(&body, current_version)
}

/// Parses GitHub Releases JSON and returns the newest release strictly greater than `current_version`.
pub fn select_newer_release(
    json_body: &str,
    current_version: &str,
) -> Result<Option<ReleaseInfo>, String> {
    let current = SemVer::parse(current_version)
        .ok_or_else(|| format!("Invalid current version '{current_version}'"))?;
    let releases: Vec<GhRelease> =
        serde_json::from_str(json_body).map_err(|e| format!("Invalid release JSON: {e}"))?;

    let (arch_tag, installer_suffix, bin_suffix) = platform_asset_hints();

    let mut best: Option<(SemVer, ReleaseInfo)> = None;
    for rel in releases {
        if rel.draft {
            continue;
        }
        let Some(ver) = SemVer::parse(&rel.tag_name) else {
            continue;
        };
        if ver <= current {
            continue;
        }

        let mut binary_url = None;
        let mut binary_name = None;
        let mut installer_url = None;

        for asset in &rel.assets {
            let lower = asset.name.to_ascii_lowercase();
            if !lower.contains(arch_tag) {
                continue;
            }
            if lower.ends_with(".sha256") || lower.ends_with(".sig") {
                continue;
            }
            if lower.ends_with(installer_suffix) {
                installer_url = Some(asset.browser_download_url.clone());
            } else if is_direct_binary_asset(&lower, bin_suffix) {
                binary_url = Some(asset.browser_download_url.clone());
                binary_name = Some(asset.name.clone());
            }
        }

        let info = ReleaseInfo {
            title: rel
                .name
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| format!("txrx {}", rel.tag_name)),
            tag_name: rel.tag_name,
            html_url: rel.html_url,
            prerelease: rel.prerelease,
            binary_download_url: binary_url,
            binary_asset_name: binary_name,
            installer_download_url: installer_url,
        };

        if best.as_ref().is_none_or(|(b_ver, _)| ver > *b_ver) {
            best = Some((ver, info));
        }
    }

    Ok(best.map(|(_, info)| info))
}

fn is_direct_binary_asset(lower_name: &str, bin_suffix: &str) -> bool {
    if lower_name.ends_with(".tar.gz")
        || lower_name.ends_with(".zip")
        || lower_name.ends_with(".dmg")
        || lower_name.ends_with(".deb")
        || lower_name.ends_with(".rpm")
        || lower_name.ends_with("-setup.exe")
    {
        return false;
    }
    if bin_suffix.is_empty() {
        true
    } else {
        lower_name.ends_with(bin_suffix)
    }
}

/// Downloads the release binary and atomically replaces the currently running executable.
/// Returns the updated executable path on success so the caller can offer an immediate restart.
pub fn download_and_replace_blocking(release: &ReleaseInfo) -> Result<PathBuf, String> {
    let url = release
        .binary_download_url
        .as_deref()
        .ok_or_else(|| "No direct binary asset found for this platform.".to_string())?;
    let current_exe =
        std::env::current_exe().map_err(|e| format!("Cannot resolve current executable: {e}"))?;
    let parent_dir = current_exe
        .parent()
        .ok_or_else(|| "Executable has no parent directory.".to_string())?;

    let staged_path = parent_dir.join(format!(".txrx-update-{}.tmp", std::process::id()));

    let ua = format!("txrx/{}", env!("CARGO_PKG_VERSION"));
    let out = Command::new(curl_bin())
        .args([
            "-fSL",
            "--max-time",
            "180",
            "-H",
            &format!("User-Agent: {ua}"),
            "-o",
        ])
        .arg(&staged_path)
        .arg(url)
        .output()
        .map_err(|e| format!("Failed to invoke curl for download: {e}"))?;

    if !out.status.success() {
        let _ = fs::remove_file(&staged_path);
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Download failed: {}", stderr.trim()));
    }

    if let Err(err) = verify_executable_magic(&staged_path) {
        let _ = fs::remove_file(&staged_path);
        return Err(err);
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&staged_path, fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("Failed to mark binary executable: {e}"))?;
        if let Err(err) = fs::rename(&staged_path, &current_exe) {
            let _ = fs::remove_file(&staged_path);
            return Err(format!(
                "Cannot overwrite {} (try installing manually from Releases): {err}",
                current_exe.display()
            ));
        }
    }

    #[cfg(windows)]
    {
        let backup = old_backup_path(&current_exe);
        let _ = fs::remove_file(&backup);
        if let Err(err) = fs::rename(&current_exe, &backup) {
            let _ = fs::remove_file(&staged_path);
            return Err(format!(
                "Cannot stage Windows executable replacement: {err}"
            ));
        }
        if let Err(err) = fs::rename(&staged_path, &current_exe) {
            let _ = fs::rename(&backup, &current_exe);
            let _ = fs::remove_file(&staged_path);
            return Err(format!("Cannot activate updated executable: {err}"));
        }
    }

    Ok(current_exe)
}

/// Validates that the downloaded payload starts with the native executable magic header
/// so an HTML error page or truncated file can never overwrite the binary.
fn verify_executable_magic(path: &Path) -> Result<(), String> {
    let meta = fs::metadata(path).map_err(|e| format!("Cannot read downloaded file: {e}"))?;
    if meta.len() < 64 * 1024 {
        return Err(format!(
            "Downloaded binary is unexpectedly small ({} bytes); aborting update.",
            meta.len()
        ));
    }
    let mut header = [0u8; 4];
    let mut f = fs::File::open(path).map_err(|e| format!("Cannot open downloaded file: {e}"))?;
    use std::io::Read;
    f.read_exact(&mut header)
        .map_err(|e| format!("Cannot read executable header: {e}"))?;

    #[cfg(target_os = "macos")]
    let valid = matches!(
        header,
        [0xCF, 0xFA, 0xED, 0xFE]
            | [0xCE, 0xFA, 0xED, 0xFE]
            | [0xCA, 0xFE, 0xBA, 0xBE]
            | [0xFE, 0xED, 0xFA, 0xCF]
    );
    #[cfg(target_os = "windows")]
    let valid = header[0] == b'M' && header[1] == b'Z';
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    let valid = header == [0x7F, b'E', b'L', b'F'];

    if !valid {
        return Err("Downloaded file is not a valid native executable; aborting update.".into());
    }
    Ok(())
}

/// Opens a URL in the user's default web browser.
pub fn open_url_in_browser(url: &str) {
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg(url).spawn();
    #[cfg(target_os = "windows")]
    let _ = Command::new("cmd").args(["/C", "start", "", url]).spawn();
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    let _ = Command::new("xdg-open").arg(url).spawn();
}

/// Launches the updated executable in a detached child process.
pub fn spawn_restarted_executable(exe_path: &Path) -> Result<(), String> {
    Command::new(exe_path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to relaunch {}: {e}", exe_path.display()))
}

fn old_backup_path(exe: &Path) -> PathBuf {
    let mut name = exe.as_os_str().to_os_string();
    name.push(".old");
    PathBuf::from(name)
}

fn curl_bin() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "curl.exe"
    }
    #[cfg(not(target_os = "windows"))]
    {
        "curl"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_and_prerelease_correctly() {
        let v010 = SemVer::parse("v0.1.0").unwrap();
        let v010_beta = SemVer::parse("0.1.0-beta.1").unwrap();
        let v020 = SemVer::parse("v0.2.0").unwrap();
        let v100 = SemVer::parse("v1.0.0").unwrap();

        assert!(v010 > v010_beta);
        assert!(v020 > v010);
        assert!(v100 > v020);
    }

    #[test]
    fn selects_newest_matching_platform_release_from_github_json() {
        let sample = r#"[
            {
                "tag_name": "v0.1.0",
                "name": "txrx v0.1.0 (Beta)",
                "html_url": "https://github.com/orgaworl/txrx/releases/tag/v0.1.0",
                "draft": false,
                "prerelease": true,
                "assets": []
            },
            {
                "tag_name": "v0.2.0",
                "name": "txrx v0.2.0",
                "html_url": "https://github.com/orgaworl/txrx/releases/tag/v0.2.0",
                "draft": false,
                "prerelease": false,
                "assets": [
                    {
                        "name": "txrx-v0.2.0-macos-aarch64",
                        "browser_download_url": "https://example.com/txrx-v0.2.0-macos-aarch64"
                    },
                    {
                        "name": "txrx-v0.2.0-macos-aarch64.dmg",
                        "browser_download_url": "https://example.com/txrx-v0.2.0-macos-aarch64.dmg"
                    },
                    {
                        "name": "txrx-v0.2.0-linux-x86_64",
                        "browser_download_url": "https://example.com/txrx-v0.2.0-linux-x86_64"
                    },
                    {
                        "name": "txrx-v0.2.0-linux-x86_64.deb",
                        "browser_download_url": "https://example.com/txrx-v0.2.0-linux-x86_64.deb"
                    },
                    {
                        "name": "txrx-v0.2.0-windows-x86_64-portable.exe",
                        "browser_download_url": "https://example.com/txrx-v0.2.0-windows-x86_64-portable.exe"
                    },
                    {
                        "name": "txrx-v0.2.0-windows-x86_64-setup.exe",
                        "browser_download_url": "https://example.com/txrx-v0.2.0-windows-x86_64-setup.exe"
                    }
                ]
            }
        ]"#;

        let found = select_newer_release(sample, "0.1.0")
            .unwrap()
            .expect("should find v0.2.0");
        assert_eq!(found.tag_name, "v0.2.0");
        assert!(found.binary_download_url.is_some());
        assert!(found.installer_download_url.is_some());

        // When already on 0.2.0, returns None
        assert!(select_newer_release(sample, "0.2.0").unwrap().is_none());
    }
}
