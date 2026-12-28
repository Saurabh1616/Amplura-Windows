//! Background update checking, SHA-256 verified downloads, helper handoff,
//! and strictly opt-in anonymous telemetry.

use super::app::folder;
use super::net;
use amplura::update::{
    arch_assets, build_telemetry_payload, format_uuid_v4, is_newer, parse_sha256sum,
    pick_latest_release, verify_sha256, ReleaseInfo, RELEASES_API_URL, TELEMETRY_ENDPOINT,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(ReleaseInfo),
    Downloading(ReleaseInfo),
    Ready {
        info: ReleaseInfo,
        exe_path: PathBuf,
        helper_path: PathBuf,
        sha256: String,
    },
    Error(String),
}

impl Default for UpdateState {
    fn default() -> Self {
        Self::Idle
    }
}

pub fn update_dir() -> PathBuf {
    folder().join("update")
}

/// Checks GitHub Releases API (including pre-releases while Amplura is pre-1.0).
pub fn check_latest() -> Result<Option<ReleaseInfo>, String> {
    let json = net::get_url_text(RELEASES_API_URL, Some("application/vnd.github+json"), 2 * 1024 * 1024)
        .ok_or_else(|| "Couldn\u{2019}t reach GitHub Releases".to_string())?;
    let (asset, helper, _) = arch_assets(std::env::consts::ARCH);
    let Some(latest) = pick_latest_release(&json, asset, helper, true) else {
        return Ok(None);
    };
    if is_newer(&latest.tag, env!("CARGO_PKG_VERSION")) {
        Ok(Some(latest))
    } else {
        Ok(None)
    }
}

/// Downloads the release executable + updater helper (if published) and verifies SHA-256 checksums.
pub fn download_and_verify(info: &ReleaseInfo) -> Result<(PathBuf, PathBuf, String), String> {
    let checksums_url = info
        .checksums_url
        .as_deref()
        .ok_or_else(|| "This release has no SHA256SUMS.txt file; please download it manually.".to_string())?;
    let sums = net::get_url_text(checksums_url, None, 256 * 1024)
        .ok_or_else(|| "Couldn\u{2019}t download SHA256SUMS.txt".to_string())?;

    let expected_exe = parse_sha256sum(&sums, &info.asset_name)
        .ok_or_else(|| format!("Checksum for {} missing in SHA256SUMS.txt", info.asset_name))?;

    let exe_bytes = net::get_url_bytes(&info.asset_url, None, 50 * 1024 * 1024)
        .ok_or_else(|| format!("Couldn\u{2019}t download {}", info.asset_name))?;
    if !verify_sha256(&exe_bytes, &expected_exe) {
        return Err("SHA-256 verification failed for downloaded update".into());
    }

    let dir = update_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Couldn\u{2019}t create update folder: {e}"))?;
    let exe_path = dir.join(&info.asset_name);
    fs::write(&exe_path, &exe_bytes).map_err(|e| format!("Couldn\u{2019}t save update: {e}"))?;

    // Prefer the release's SHA-256 verified helper executable; fall back to a sibling helper next to Amplura.exe.
    let helper_path = if let Some(helper_url) = &info.helper_url {
        let expected_helper = parse_sha256sum(&sums, &info.helper_name)
            .ok_or_else(|| format!("Checksum for {} missing in SHA256SUMS.txt", info.helper_name))?;
        let helper_bytes = net::get_url_bytes(helper_url, None, 20 * 1024 * 1024)
            .ok_or_else(|| format!("Couldn\u{2019}t download {}", info.helper_name))?;
        if !verify_sha256(&helper_bytes, &expected_helper) {
            let _ = fs::remove_file(&exe_path);
            return Err("SHA-256 verification failed for updater helper".into());
        }
        let path = dir.join(&info.helper_name);
        fs::write(&path, &helper_bytes).map_err(|e| format!("Couldn\u{2019}t save updater helper: {e}"))?;
        path
    } else {
        let beside = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join(&info.helper_name)));
        match beside {
            Some(p) if p.exists() => p,
            _ => {
                let _ = fs::remove_file(&exe_path);
                return Err("No updater helper available for this release; open GitHub to update manually.".into());
            }
        }
    };

    Ok((exe_path, helper_path, expected_exe))
}

/// Re-verifies the staged executable and launches the separate updater helper process.
pub fn spawn_helper(
    target_exe: &Path,
    staged_exe: &Path,
    helper_exe: &Path,
    expected_sha256: &str,
) -> Result<(), String> {
    let bytes = fs::read(staged_exe).map_err(|e| format!("Couldn\u{2019}t read staged update: {e}"))?;
    if !verify_sha256(&bytes, expected_sha256) {
        return Err("Staged update failed SHA-256 verification".into());
    }
    let pid = std::process::id();
    Command::new(helper_exe)
        .args(["--pid", &pid.to_string()])
        .arg("--target")
        .arg(target_exe)
        .arg("--new")
        .arg(staged_exe)
        .args(["--sha256", expected_sha256, "--relaunch"])
        .spawn()
        .map_err(|e| format!("Couldn\u{2019}t launch updater helper: {e}"))?;
    Ok(())
}

/// Generates a cryptographically random UUID v4 using Windows' `RtlGenRandom` (`SystemFunction036`).
pub fn generate_install_id() -> String {
    #[link(name = "advapi32")]
    extern "system" {
        fn SystemFunction036(buf: *mut u8, len: u32) -> u8;
    }
    let mut bytes = [0u8; 16];
    let ok = unsafe { SystemFunction036(bytes.as_mut_ptr(), bytes.len() as u32) != 0 };
    if !ok {
        // Unlikely fallback using std RandomState entropy (no personal info).
        use std::collections::hash_map::RandomState;
        use std::hash::{BuildHasher, Hasher};
        let a = RandomState::new().build_hasher().finish().to_le_bytes();
        let b = RandomState::new().build_hasher().finish().to_le_bytes();
        bytes[..8].copy_from_slice(&a);
        bytes[8..].copy_from_slice(&b);
    }
    format_uuid_v4(bytes)
}

pub fn os_label(build: u32) -> &'static str {
    if build >= 22000 {
        "win11"
    } else if build >= 10240 {
        "win10"
    } else {
        "other"
    }
}

/// Sends a strictly minimal, opt-in anonymous heartbeat if an endpoint is configured in this build.
pub fn send_telemetry(install_id: &str, build: u32) -> bool {
    let Some(endpoint) = TELEMETRY_ENDPOINT else {
        return false;
    };
    let (_, _, arch) = arch_assets(std::env::consts::ARCH);
    let body = build_telemetry_payload(install_id, env!("CARGO_PKG_VERSION"), arch, os_label(build));
    net::post_json(endpoint, &body)
}
