//! Privacy-preserving in-app updater backed by GitHub Releases.
//!
//! Never sends personal information or emails; uses a generic `SysCleanX/<version>`
//! User-Agent and only touches the network when explicitly requested by the user
//! (or if the user opts into the startup check, which defaults to off).

use crate::progress::Progress;
use serde::Deserialize;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_API_URL: &str = "https://api.github.com/repos/htmnsrc/SysCleanX/releases/latest";

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub version: String,
    pub tag: String,
    pub notes: String,
    pub html_url: String,
    pub installer_url: Option<String>,
    pub installer_name: Option<String>,
    pub installer_size: Option<u64>,
}

#[derive(Debug, Clone)]
pub enum UpdateStatus {
    UpToDate { current: String },
    Available(ReleaseInfo),
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

/// Parse a SemVer string like `"2.1.0"`, `"v2.1.0"`, or `"v2.1.0-beta.1"` into `(major, minor, patch)`.
pub fn parse_version(raw: &str) -> Option<(u64, u64, u64)> {
    let s = raw.trim().trim_start_matches(['v', 'V']);
    let core = s.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

/// Returns true if `latest` is strictly newer than `current` according to SemVer.
pub fn is_newer(current: &str, latest: &str) -> bool {
    match (parse_version(current), parse_version(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

fn user_agent() -> String {
    format!("SysCleanX/{CURRENT_VERSION}")
}

fn select_installer_asset(assets: &[GhAsset]) -> Option<&GhAsset> {
    assets
        .iter()
        .find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.starts_with("syscleanx-setup-") && n.ends_with(".exe")
        })
        .or_else(|| {
            assets
                .iter()
                .find(|a| a.name.to_ascii_lowercase().ends_with(".exe"))
        })
}

fn parse_release_json(body: &str, current_version: &str) -> Result<UpdateStatus, String> {
    let gh: GhRelease = serde_json::from_str(body).map_err(|e| format!("invalid GitHub response: {e}"))?;
    let clean_ver = gh.tag_name.trim().trim_start_matches(['v', 'V']).to_string();
    if !is_newer(current_version, &gh.tag_name) {
        return Ok(UpdateStatus::UpToDate {
            current: current_version.to_string(),
        });
    }
    let asset = select_installer_asset(&gh.assets);
    Ok(UpdateStatus::Available(ReleaseInfo {
        version: clean_ver,
        tag: gh.tag_name,
        notes: gh.body,
        html_url: gh.html_url,
        installer_url: asset.map(|a| a.browser_download_url.clone()),
        installer_name: asset.map(|a| a.name.clone()),
        installer_size: asset.filter(|a| a.size > 0).map(|a| a.size),
    }))
}

/// Check GitHub Releases for a newer version of SysCleanX.
pub fn check_for_update() -> Result<UpdateStatus, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout(Duration::from_secs(20))
        .user_agent(&user_agent())
        .build();
    let resp = agent
        .get(RELEASES_API_URL)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("Could not reach GitHub Releases: {e}"))?;
    let body = resp
        .into_string()
        .map_err(|e| format!("Could not read update response: {e}"))?;
    parse_release_json(&body, CURRENT_VERSION)
}

fn is_allowed_download_url(url: &str) -> bool {
    url.starts_with("https://github.com/htmnsrc/SysCleanX/")
        || url.starts_with("https://objects.githubusercontent.com/")
        || url.starts_with("https://release-assets.githubusercontent.com/")
}

/// Download the release installer to a temporary directory, updating `progress` as bytes arrive.
pub fn download_installer(info: &ReleaseInfo, progress: &Progress) -> Result<PathBuf, String> {
    let url = info
        .installer_url
        .as_deref()
        .ok_or_else(|| "This release does not include a Windows setup executable.".to_string())?;
    if !is_allowed_download_url(url) {
        return Err("Refused to download from an unexpected host.".into());
    }

    let raw_name = info
        .installer_name
        .as_deref()
        .unwrap_or("SysCleanX-Setup.exe");
    let safe_name = Path::new(raw_name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("SysCleanX-Setup.exe");

    let dir = std::env::temp_dir().join("SysCleanX-Update");
    std::fs::create_dir_all(&dir).map_err(|e| format!("could not prepare temp folder: {e}"))?;
    let final_path = dir.join(safe_name);
    let part_path = dir.join(format!("{safe_name}.part"));

    progress.set_label(format!("Downloading {safe_name}…"));

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(60))
        .user_agent(&user_agent())
        .build();
    let resp = agent
        .get(url)
        .call()
        .map_err(|e| format!("Download failed: {e}"))?;

    let content_len = resp
        .header("Content-Length")
        .and_then(|h| h.parse::<u64>().ok())
        .or(info.installer_size)
        .unwrap_or(0);
    // Track total progress in KiB steps so `progress.fraction()` maps smoothly to 0..1.
    let total_kib = content_len.div_ceil(1024) as usize;
    if total_kib > 0 {
        progress.set_total(total_kib);
    }

    let mut reader = resp.into_reader();
    let mut file = std::fs::File::create(&part_path)
        .map_err(|e| format!("could not create temporary download file: {e}"))?;

    let mut buf = [0u8; 32 * 1024];
    let mut downloaded = 0u64;
    let mut reported_kib = 0usize;

    loop {
        if progress.is_cancelled() {
            drop(file);
            let _ = std::fs::remove_file(&part_path);
            return Err("Download cancelled.".into());
        }
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Download interrupted: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])
            .map_err(|e| format!("Failed writing installer: {e}"))?;
        downloaded += n as u64;
        progress.add(0, n as u64);

        let cur_kib = (downloaded / 1024) as usize;
        while reported_kib < cur_kib {
            progress.step();
            reported_kib += 1;
        }
        if content_len > 0 {
            progress.set_label(format!(
                "Downloading {safe_name}… {} / {}",
                crate::format_bytes(downloaded),
                crate::format_bytes(content_len)
            ));
        } else {
            progress.set_label(format!(
                "Downloading {safe_name}… {}",
                crate::format_bytes(downloaded)
            ));
        }
    }

    file.flush().map_err(|e| format!("Failed flushing installer: {e}"))?;
    drop(file);

    if final_path.exists() {
        let _ = std::fs::remove_file(&final_path);
    }
    std::fs::rename(&part_path, &final_path)
        .map_err(|e| format!("Could not finalize downloaded installer: {e}"))?;
    Ok(final_path)
}

/// Launch the downloaded Windows installer so it can upgrade SysCleanX in place.
pub fn launch_installer(path: &Path) -> Result<(), String> {
    if !cfg!(windows) {
        return Err("Installer can only be launched on Windows.".into());
    }
    if !path.exists() {
        return Err("Downloaded installer was not found.".into());
    }
    std::process::Command::new(path)
        .spawn()
        .map_err(|e| format!("Could not launch installer: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_parsing_and_comparison() {
        assert_eq!(parse_version("2.0.1"), Some((2, 0, 1)));
        assert_eq!(parse_version("v2.1.0"), Some((2, 1, 0)));
        assert_eq!(parse_version("V2.10.3-rc1"), Some((2, 10, 3)));
        assert_eq!(parse_version("2.1"), Some((2, 1, 0)));
        assert_eq!(parse_version("invalid"), None);
        assert_eq!(parse_version("1.2.3.4"), None);

        assert!(is_newer("2.0.1", "v2.1.0"));
        assert!(is_newer("2.1.0", "2.1.1"));
        assert!(is_newer("2.9.9", "2.10.0"));
        assert!(!is_newer("2.1.0", "v2.1.0"));
        assert!(!is_newer("2.1.0", "2.0.1"));
    }

    #[test]
    fn release_json_selects_setup_installer() {
        let sample = r#"{
            "tag_name": "v2.2.0",
            "body": "Bug fixes and improvements",
            "html_url": "https://github.com/htmnsrc/SysCleanX/releases/tag/v2.2.0",
            "assets": [
                { "name": "SysCleanX.exe", "browser_download_url": "https://github.com/htmnsrc/SysCleanX/releases/download/v2.2.0/SysCleanX.exe", "size": 6500000 },
                { "name": "SysCleanX-Setup-2.2.0.exe", "browser_download_url": "https://github.com/htmnsrc/SysCleanX/releases/download/v2.2.0/SysCleanX-Setup-2.2.0.exe", "size": 2700000 }
            ]
        }"#;
        let status = parse_release_json(sample, "2.1.0").unwrap();
        match status {
            UpdateStatus::Available(info) => {
                assert_eq!(info.version, "2.2.0");
                assert_eq!(info.installer_name.as_deref(), Some("SysCleanX-Setup-2.2.0.exe"));
                assert_eq!(info.installer_size, Some(2700000));
                assert!(is_allowed_download_url(info.installer_url.as_deref().unwrap()));
            }
            UpdateStatus::UpToDate { .. } => panic!("expected update available"),
        }

        let same = parse_release_json(sample, "2.2.0").unwrap();
        assert!(matches!(same, UpdateStatus::UpToDate { .. }));
    }

    #[test]
    fn download_url_allowlist_blocks_untrusted_hosts() {
        assert!(is_allowed_download_url("https://github.com/htmnsrc/SysCleanX/releases/download/v2.1.0/SysCleanX-Setup-2.1.0.exe"));
        assert!(is_allowed_download_url("https://objects.githubusercontent.com/some-path"));
        assert!(!is_allowed_download_url("http://github.com/htmnsrc/SysCleanX/a.exe"));
        assert!(!is_allowed_download_url("https://evil.example.com/setup.exe"));
    }
}
