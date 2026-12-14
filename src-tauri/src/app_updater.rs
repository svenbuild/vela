// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::fs;
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(target_os = "linux")]
use std::sync::Mutex;
use std::time::Duration;

#[cfg(any(not(windows), test))]
use crate::utils::unique_path_with_index;
use futures_util::StreamExt;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tauri::Emitter;

#[cfg(windows)]
mod windows;

const GITHUB_RELEASES_API_URL: &str =
    "https://api.github.com/repos/svenbuild/vela/releases?per_page=100";
const MAX_INSTALLER_DOWNLOAD_BYTES: u64 = 512 * 1024 * 1024;
const MAX_CHECKSUMS_BYTES: u64 = 64 * 1024;
const CHECKSUMS_ASSET_NAME: &str = "SHA256SUMS";
/// Debug builds only: a fake release feed (GitHub API shaped JSON) for end to end update tests.
#[cfg(debug_assertions)]
const RELEASES_URL_OVERRIDE_ENV: &str = "VELA_DEBUG_RELEASES_URL";
const CONNECT_TIMEOUT_SECS: u64 = 5;
const UPDATE_CHECK_TIMEOUT_SECS: u64 = 10;
#[cfg(any(target_os = "windows", test))]
const WINDOWS_PORTABLE_ASSET_SUFFIX: &str = "-windows-portable.zip";
#[cfg(any(target_os = "linux", unix, test))]
const LINUX_RELEASE_ASSET_PREFIX: &str = "vela-";
#[cfg(any(target_os = "linux", unix, test))]
const LINUX_APPIMAGE_ASSET_SUFFIX: &str = "-linux.appimage";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub update_available: bool,
    pub latest_version: String,
    pub release_url: String,
    pub installer_download_url: Option<String>,
    pub installer_file_name: Option<String>,
    pub checksums_download_url: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadedUpdate {
    pub path: String,
    /// The running AppImage was replaced; a restart starts the new version.
    pub replaced_running_app: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct BinaryDownloadProgress {
    progress_event_id: String,
    downloaded: u64,
    total: Option<u64>,
}

struct GithubRelease {
    tag: String,
    url: String,
    assets: Vec<Value>,
}

fn is_semver_app_release_tag(tag: &str) -> bool {
    let cleaned = tag.trim();
    let without_v = cleaned.strip_prefix('v').unwrap_or(cleaned);
    if !without_v
        .chars()
        .next()
        .map(|ch| ch.is_ascii_digit())
        .unwrap_or(false)
    {
        return false;
    }
    let main_part = without_v.split('-').next().unwrap_or("");
    let segments: Vec<&str> = main_part.split('.').collect();
    if segments.len() != 3 {
        return false;
    }
    segments
        .iter()
        .all(|segment| !segment.is_empty() && segment.chars().all(|ch| ch.is_ascii_digit()))
}

fn parse_github_release(value: &Value) -> Option<GithubRelease> {
    if value.get("draft")?.as_bool()? {
        return None;
    }

    let tag = value.get("tag_name")?.as_str()?.trim().to_string();
    if !is_semver_app_release_tag(&tag) {
        return None;
    }

    let url = value
        .get("html_url")
        .and_then(|field| field.as_str())
        .unwrap_or_default()
        .to_string();

    let assets = value
        .get("assets")
        .and_then(|field| field.as_array())
        .cloned()
        .unwrap_or_default();

    Some(GithubRelease { tag, url, assets })
}

fn parse_github_releases(body: &str) -> Vec<GithubRelease> {
    let releases: Vec<Value> = serde_json::from_str(body).unwrap_or_default();
    releases.iter().filter_map(parse_github_release).collect()
}

fn pick_best_upgrade<PickAsset>(
    releases: Vec<GithubRelease>,
    current_version: &str,
    pick_asset: PickAsset,
) -> Option<(GithubRelease, Option<(String, String)>)>
where
    PickAsset: Fn(&[Value]) -> Option<(String, String)>,
{
    let current_version_number = parse_version_to_number(current_version);

    releases
        .into_iter()
        .filter_map(|release| {
            let release_version_number = parse_version_to_number(&release.tag);
            if release_version_number <= current_version_number {
                return None;
            }

            let installer = pick_asset(&release.assets);
            Some((release_version_number, release, installer))
        })
        .max_by_key(|(version, _, installer)| (installer.is_some(), *version))
        .map(|(_, release, installer)| (release, installer))
}

fn pre_release_label_weight(label: &str) -> u64 {
    let lower = label.to_lowercase();
    if lower.starts_with("alpha") {
        return 100;
    }
    if lower.starts_with("beta") {
        return 200;
    }
    if lower.starts_with("rc") {
        return 300;
    }
    0
}

fn parse_version_to_number(version: &str) -> u64 {
    let cleaned = version.trim_start_matches('v');
    let parts: Vec<&str> = cleaned.splitn(2, '-').collect();
    let main_parts: Vec<u64> = parts[0]
        .split('.')
        .map(|part| part.parse().unwrap_or(0))
        .collect();

    let major = main_parts.first().copied().unwrap_or(0);
    let minor = main_parts.get(1).copied().unwrap_or(0);
    let patch = main_parts.get(2).copied().unwrap_or(0);

    let base_version = major * 1_000_000 + minor * 1_000 + patch;

    if parts.len() > 1 {
        let pre_release_part = parts[1];
        let label_weight = pre_release_label_weight(pre_release_part);
        let pre_release_number: u64 = pre_release_part
            .chars()
            .filter(|character| character.is_ascii_digit())
            .collect::<String>()
            .parse()
            .unwrap_or(0);
        base_version * 100_000 + label_weight * 100 + pre_release_number
    } else {
        base_version * 100_000 + 99_999
    }
}

fn is_private_ip_address(ip_address: &std::net::IpAddr) -> bool {
    match ip_address {
        std::net::IpAddr::V4(ipv4) => {
            ipv4.is_private()
                || ipv4.is_loopback()
                || ipv4.is_link_local()
                || ipv4.is_broadcast()
                || *ipv4 == std::net::Ipv4Addr::UNSPECIFIED
                || *ipv4 == std::net::Ipv4Addr::new(169, 254, 169, 254)
        }
        std::net::IpAddr::V6(ipv6) => {
            ipv6.is_loopback()
                || ipv6.is_unspecified()
                || ipv6.is_unique_local()
                || ipv6.is_unicast_link_local()
        }
    }
}

fn releases_url_override() -> Option<reqwest::Url> {
    #[cfg(debug_assertions)]
    {
        let value = std::env::var(RELEASES_URL_OVERRIDE_ENV).ok()?;
        reqwest::Url::parse(&value).ok()
    }
    #[cfg(not(debug_assertions))]
    {
        None
    }
}

fn validate_github_release_download_url(url: &str) -> Result<reqwest::Url, String> {
    let parsed_url =
        reqwest::Url::parse(url).map_err(|error| format!("Invalid URL '{}': {}", url, error))?;
    if releases_url_override().is_some_and(|feed| feed.origin() == parsed_url.origin()) {
        return Ok(parsed_url);
    }
    if parsed_url.scheme() != "https" {
        return Err("Only HTTPS GitHub release downloads are allowed".to_string());
    }

    let host = parsed_url
        .host_str()
        .ok_or_else(|| "URL host is required".to_string())?
        .to_ascii_lowercase();

    if host == "localhost"
        || host == "metadata.google.internal"
        || host == "metadata"
        || host.ends_with(".local")
    {
        return Err("Access denied: target host is not allowed".to_string());
    }

    if let Ok(ip_address) = host.parse::<std::net::IpAddr>() {
        if is_private_ip_address(&ip_address) {
            return Err("Access denied: target host is not allowed".to_string());
        }
    }

    let allowed_github_host = host == "github.com" || host.ends_with(".github.com");
    let allowed_cdn_host =
        host == "githubusercontent.com" || host.ends_with(".githubusercontent.com");

    if !allowed_github_host && !allowed_cdn_host {
        return Err("Only GitHub release download URLs are allowed".to_string());
    }

    Ok(parsed_url)
}

#[cfg(any(target_os = "windows", test))]
fn is_windows_portable_download_name(file_name: &str) -> bool {
    file_name
        .to_ascii_lowercase()
        .ends_with(WINDOWS_PORTABLE_ASSET_SUFFIX)
}

#[cfg(any(target_os = "linux", unix, test))]
fn is_linux_appimage_download_name(file_name: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    lower.starts_with(LINUX_RELEASE_ASSET_PREFIX) && lower.ends_with(LINUX_APPIMAGE_ASSET_SUFFIX)
}

fn is_allowed_portable_download_file_name(file_name: &str) -> bool {
    #[cfg(target_os = "windows")]
    {
        is_windows_portable_download_name(file_name)
    }
    #[cfg(target_os = "linux")]
    {
        is_linux_appimage_download_name(file_name)
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = file_name;
        false
    }
}

fn sanitize_download_file_name(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
    {
        return Err("Invalid file name".to_string());
    }
    Ok(trimmed.to_string())
}

fn validate_download_file_name(name: &str, portable: bool) -> Result<String, String> {
    let safe_name = sanitize_download_file_name(name)?;
    if portable && !is_allowed_portable_download_file_name(&safe_name) {
        return Err("Invalid portable update file name".to_string());
    }
    Ok(safe_name)
}

/// The XDG Downloads folder, or `~/Downloads` when `user-dirs.dirs` does not name one.
#[cfg(any(not(windows), test))]
fn default_download_dir(
    xdg_download_dir: Option<PathBuf>,
    home_dir: Option<PathBuf>,
) -> Option<PathBuf> {
    xdg_download_dir.or_else(|| home_dir.map(|home| home.join("Downloads")))
}

#[cfg(any(not(windows), test))]
fn resolve_download_dir(
    portable_app_dir: Option<&Path>,
    default_download_dir: Option<PathBuf>,
) -> Result<PathBuf, String> {
    match portable_app_dir {
        Some(app_dir) => Ok(app_dir.to_path_buf()),
        None => {
            default_download_dir.ok_or_else(|| "Could not resolve Downloads folder".to_string())
        }
    }
}

#[cfg(any(not(windows), test))]
fn make_unique_path_in_dir(directory: &Path, file_name: &str) -> PathBuf {
    unique_path_with_index(&directory.join(file_name), 2, "download", None, Some(1000))
}

fn part_path_for_destination(dest_path: &Path) -> PathBuf {
    let mut part_name = dest_path.as_os_str().to_os_string();
    part_name.push(".part");
    PathBuf::from(part_name)
}

fn discard_partial_download(file: fs::File, path: &Path) {
    drop(file);
    fs::remove_file(path).ok();
}

async fn write_stream_to_destination<StreamType, ChunkBytes, StreamError, OnProgress>(
    mut stream: StreamType,
    dest_path: &Path,
    expected_total: Option<u64>,
    expected_sha256: &str,
    mut on_progress: OnProgress,
) -> Result<u64, String>
where
    StreamType: futures_util::Stream<Item = Result<ChunkBytes, StreamError>> + Unpin,
    ChunkBytes: AsRef<[u8]>,
    StreamError: std::fmt::Display,
    OnProgress: FnMut(u64),
{
    let part_path = part_path_for_destination(dest_path);
    let mut file = fs::File::create(&part_path)
        .map_err(|error| format!("Failed to create {}: {}", part_path.display(), error))?;
    let mut downloaded: u64 = 0;
    let mut last_emit: u64 = 0;
    let mut hasher = Sha256::new();

    while let Some(chunk_result) = stream.next().await {
        let chunk = match chunk_result {
            Ok(chunk) => chunk,
            Err(error) => {
                discard_partial_download(file, &part_path);
                return Err(format!("Failed to read download stream: {}", error));
            }
        };
        let chunk_bytes = chunk.as_ref();
        downloaded += chunk_bytes.len() as u64;

        if downloaded > MAX_INSTALLER_DOWNLOAD_BYTES {
            discard_partial_download(file, &part_path);
            return Err(format!(
                "Download exceeds size limit of {} bytes",
                MAX_INSTALLER_DOWNLOAD_BYTES
            ));
        }

        hasher.update(chunk_bytes);
        if let Err(error) = file.write_all(chunk_bytes) {
            discard_partial_download(file, &part_path);
            return Err(format!(
                "Failed to write {}: {}",
                part_path.display(),
                error
            ));
        }

        if downloaded - last_emit >= 256 * 1024 || last_emit == 0 {
            last_emit = downloaded;
            on_progress(downloaded);
        }
    }

    if let Some(total_bytes) = expected_total {
        if downloaded != total_bytes {
            discard_partial_download(file, &part_path);
            return Err(format!(
                "Incomplete download: expected {} bytes, got {} bytes",
                total_bytes, downloaded
            ));
        }
    }

    if let Err(error) = file.flush() {
        discard_partial_download(file, &part_path);
        return Err(format!(
            "Failed to flush {}: {}",
            part_path.display(),
            error
        ));
    }
    drop(file);

    if !hex_digest(&hasher.finalize()).eq_ignore_ascii_case(expected_sha256) {
        fs::remove_file(&part_path).ok();
        return Err("Checksum mismatch: the download does not match SHA256SUMS".to_string());
    }

    // On Linux the update is always an AppImage, which must be executable.
    #[cfg(unix)]
    if let Err(error) = fs::set_permissions(&part_path, fs::Permissions::from_mode(0o755)) {
        fs::remove_file(&part_path).ok();
        return Err(format!("Failed to set installer permissions: {}", error));
    }

    if let Err(error) = fs::rename(&part_path, dest_path) {
        fs::remove_file(&part_path).ok();
        return Err(format!(
            "Failed to finalize {}: {}",
            dest_path.display(),
            error
        ));
    }

    on_progress(downloaded);

    Ok(downloaded)
}

fn hex_digest(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The SHA256 of `file_name` from a `sha256sum` style list.
fn find_sha256_for_file(checksums: &str, file_name: &str) -> Option<String> {
    checksums.lines().find_map(|line| {
        let (digest, name) = line.trim().split_once(char::is_whitespace)?;
        let name = name.trim_start().trim_start_matches('*');
        let valid_digest = digest.len() == 64 && digest.chars().all(|ch| ch.is_ascii_hexdigit());
        (valid_digest && name == file_name).then(|| digest.to_ascii_lowercase())
    })
}

async fn fetch_expected_sha256(
    client: &reqwest::Client,
    checksums_url: &str,
    file_name: &str,
) -> Result<String, String> {
    let validated_url = validate_github_release_download_url(checksums_url)?;
    let response = client
        .get(validated_url)
        .header("User-Agent", "vela")
        .send()
        .await
        .map_err(|error| format!("Failed to download {}: {}", CHECKSUMS_ASSET_NAME, error))?;
    if !response.status().is_success() {
        return Err(format!(
            "{} download failed with status: {}",
            CHECKSUMS_ASSET_NAME,
            response.status()
        ));
    }
    if response.content_length().unwrap_or(0) > MAX_CHECKSUMS_BYTES {
        return Err(format!("{} is too large", CHECKSUMS_ASSET_NAME));
    }
    let body = response
        .text()
        .await
        .map_err(|error| format!("Failed to read {}: {}", CHECKSUMS_ASSET_NAME, error))?;
    find_sha256_for_file(&body, file_name)
        .ok_or_else(|| format!("{} has no entry for {}", CHECKSUMS_ASSET_NAME, file_name))
}

fn pick_checksums_asset_url(assets: &[Value]) -> Option<String> {
    assets.iter().find_map(|asset| {
        if asset.get("name")?.as_str()? != CHECKSUMS_ASSET_NAME {
            return None;
        }
        Some(asset.get("browser_download_url")?.as_str()?.to_string())
    })
}

#[cfg(target_os = "linux")]
fn is_dir_writable(directory: &Path) -> bool {
    let probe = directory.join(format!(".vela-update-probe-{}", std::process::id()));
    let writable = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .is_ok();
    if writable {
        fs::remove_file(&probe).ok();
    }
    writable
}

/// The running AppImage when its folder is writable, so the update can replace it in place.
fn running_appimage_to_replace() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        if !crate::app_dirs::running_as_appimage() {
            return None;
        }
        let appimage = PathBuf::from(tauri::Env::default().appimage?);
        is_dir_writable(appimage.parent()?).then_some(appimage)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// The downloaded AppImage that `restart_app` starts: the replaced running file, or the copy in
/// Downloads when the folder of the running AppImage is not writable.
#[cfg(target_os = "linux")]
static DOWNLOADED_APPIMAGE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Only one update download at a time: two would share the `.part` file next to the target.
static UPDATE_DOWNLOAD_RUNNING: AtomicBool = AtomicBool::new(false);

struct UpdateDownloadSlot;

impl UpdateDownloadSlot {
    fn acquire() -> Result<Self, String> {
        UPDATE_DOWNLOAD_RUNNING
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| UpdateDownloadSlot)
            .map_err(|_| "An update download is already running".to_string())
    }
}

impl Drop for UpdateDownloadSlot {
    fn drop(&mut self) {
        UPDATE_DOWNLOAD_RUNNING.store(false, Ordering::Release);
    }
}

const MAX_RELEASE_REDIRECTS: usize = 10;

fn should_follow_release_redirect(url: &str, previous_hops: usize) -> bool {
    previous_hops < MAX_RELEASE_REDIRECTS && validate_github_release_download_url(url).is_ok()
}

fn build_http_client(timeout_secs: u64) -> Result<reqwest::Client, reqwest::Error> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(CONNECT_TIMEOUT_SECS))
        .timeout(Duration::from_secs(timeout_secs))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if should_follow_release_redirect(attempt.url().as_str(), attempt.previous().len()) {
                attempt.follow()
            } else {
                attempt.error("Redirect target is not an allowed GitHub release URL")
            }
        }))
        .build()
}

#[cfg(any(target_os = "windows", test))]
fn pick_windows_release_asset(assets: &[Value], portable: bool) -> Option<(String, String)> {
    if portable {
        return pick_windows_portable_asset(assets);
    }
    pick_windows_setup_asset(assets)
}

#[cfg(any(target_os = "windows", test))]
fn pick_windows_setup_asset(assets: &[Value]) -> Option<(String, String)> {
    let mut fallback: Option<(String, String)> = None;

    for asset in assets {
        let name = asset.get("name")?.as_str()?;
        let lower = name.to_lowercase();
        if !lower.ends_with(".exe") || lower.contains("portable") {
            continue;
        }
        let url = asset.get("browser_download_url")?.as_str()?.to_string();

        if lower.contains("setup") || lower.contains("nsis") {
            return Some((url, name.to_string()));
        }

        if fallback.is_none() {
            fallback = Some((url, name.to_string()));
        }
    }

    fallback
}

#[cfg(any(target_os = "windows", test))]
fn pick_windows_portable_asset(assets: &[Value]) -> Option<(String, String)> {
    assets.iter().find_map(|asset| {
        let name = asset.get("name")?.as_str()?;
        if !is_windows_portable_download_name(name) {
            return None;
        }
        let url = asset.get("browser_download_url")?.as_str()?.to_string();
        Some((url, name.to_string()))
    })
}

#[cfg(target_os = "windows")]
fn pick_release_installer_asset(assets: &[Value], portable: bool) -> Option<(String, String)> {
    pick_windows_release_asset(assets, portable)
}

#[cfg(target_os = "linux")]
fn pick_release_installer_asset(assets: &[Value], _portable: bool) -> Option<(String, String)> {
    pick_linux_appimage_asset(assets)
}

#[cfg(any(target_os = "linux", test))]
fn pick_linux_appimage_asset(assets: &[Value]) -> Option<(String, String)> {
    for asset in assets {
        let name = asset.get("name")?.as_str()?;
        if !is_linux_appimage_download_name(name) {
            continue;
        }
        let url = asset.get("browser_download_url")?.as_str()?.to_string();
        return Some((url, name.to_string()));
    }
    None
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
fn pick_release_installer_asset(_assets: &[Value], _portable: bool) -> Option<(String, String)> {
    None
}

fn is_managed_by_external_package_manager() -> bool {
    #[cfg(target_os = "linux")]
    {
        !crate::app_dirs::running_as_appimage()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

#[tauri::command]
pub fn app_updates_managed_externally() -> bool {
    is_managed_by_external_package_manager()
}

#[tauri::command]
pub async fn check_for_updates(current_version: String) -> Result<UpdateCheckResult, String> {
    let client = build_http_client(UPDATE_CHECK_TIMEOUT_SECS)
        .map_err(|error| format!("Failed to create HTTP client: {}", error))?;

    let response = client
        .get(
            releases_url_override()
                .map(String::from)
                .unwrap_or_else(|| GITHUB_RELEASES_API_URL.to_string()),
        )
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "vela")
        .send()
        .await
        .map_err(|error| format!("Failed to fetch releases feed: {}", error))?;

    if !response.status().is_success() {
        return Err(format!("GitHub returned status {}", response.status()));
    }

    let body = response
        .text()
        .await
        .map_err(|error| format!("Failed to read response body: {}", error))?;

    let releases = parse_github_releases(&body);

    let portable = crate::app_dirs::is_portable();
    let managed_externally = is_managed_by_external_package_manager();
    let Some((release, installer)) = pick_best_upgrade(releases, &current_version, |assets| {
        if managed_externally {
            None
        } else {
            pick_release_installer_asset(assets, portable)
        }
    }) else {
        return Ok(UpdateCheckResult {
            update_available: false,
            latest_version: current_version,
            release_url: String::new(),
            installer_download_url: None,
            installer_file_name: None,
            checksums_download_url: None,
        });
    };

    let latest_version = release.tag.trim_start_matches('v').to_string();
    let (installer_download_url, installer_file_name) = installer.unzip();
    let checksums_download_url = pick_checksums_asset_url(&release.assets);

    Ok(UpdateCheckResult {
        update_available: true,
        latest_version,
        release_url: release.url,
        installer_download_url,
        installer_file_name,
        checksums_download_url,
    })
}

#[tauri::command]
pub async fn download_release_installer(
    app_handle: tauri::AppHandle,
    download_url: String,
    file_name: String,
    checksums_url: Option<String>,
    progress_event_id: Option<String>,
) -> Result<DownloadedUpdate, String> {
    if is_managed_by_external_package_manager() {
        return Err("Installer download is not available for this distribution.".to_string());
    }

    let _download_slot = UpdateDownloadSlot::acquire()?;
    let validated_url = validate_github_release_download_url(&download_url)?;
    let checksums_url =
        checksums_url.ok_or_else(|| format!("The release has no {} file", CHECKSUMS_ASSET_NAME))?;
    let running_appimage = running_appimage_to_replace();
    let replaced_running_app = running_appimage.is_some();
    // An AppImage whose folder is not writable falls back to Downloads, even when portable.
    let portable_app_dir = crate::app_dirs::portable_mode()
        .filter(|_| !cfg!(target_os = "linux"))
        .map(|mode| mode.app_dir.as_path());
    let safe_file_name = validate_download_file_name(&file_name, portable_app_dir.is_some())?;

    #[cfg(windows)]
    let folder = {
        windows::validate_release(
            &app_handle.package_info().version,
            portable_app_dir.is_some(),
            &safe_file_name,
            &download_url,
            &checksums_url,
        )?;
        windows::staging_folder(&app_handle)?
    };
    #[cfg(windows)]
    let dest_path = folder.path().join(&safe_file_name);
    #[cfg(not(windows))]
    let dest_path = match running_appimage {
        Some(appimage) => appimage,
        None => {
            let download_dir = resolve_download_dir(
                portable_app_dir,
                default_download_dir(dirs::download_dir(), dirs::home_dir()),
            )?;
            if !download_dir.exists() {
                fs::create_dir_all(&download_dir).map_err(|error| {
                    format!(
                        "Failed to create download folder {}: {}",
                        download_dir.display(),
                        error
                    )
                })?;
            }
            make_unique_path_in_dir(&download_dir, &safe_file_name)
        }
    };

    let client = build_http_client(900)
        .map_err(|error| format!("Failed to create HTTP client: {}", error))?;
    let expected_sha256 = fetch_expected_sha256(&client, &checksums_url, &safe_file_name).await?;

    let response = client
        .get(validated_url)
        .header("User-Agent", "vela")
        .send()
        .await
        .map_err(|error| format!("Failed to download installer: {}", error))?;

    if !response.status().is_success() {
        return Err(format!(
            "Download failed with status: {}",
            response.status()
        ));
    }

    let total = response.content_length();
    if total.unwrap_or(0) > MAX_INSTALLER_DOWNLOAD_BYTES {
        return Err(format!(
            "Download exceeds size limit of {} bytes",
            MAX_INSTALLER_DOWNLOAD_BYTES
        ));
    }

    if let Some(ref progress_id) = progress_event_id {
        let payload = BinaryDownloadProgress {
            progress_event_id: progress_id.clone(),
            downloaded: 0,
            total,
        };
        let _ = app_handle.emit("binary-download-progress", payload);
    }

    let on_progress = |downloaded| {
        if let Some(ref progress_id) = progress_event_id {
            let payload = BinaryDownloadProgress {
                progress_event_id: progress_id.clone(),
                downloaded,
                total,
            };
            let _ = app_handle.emit("binary-download-progress", payload);
        }
    };
    write_stream_to_destination(
        response.bytes_stream(),
        &dest_path,
        total,
        &expected_sha256,
        on_progress,
    )
    .await?;

    #[cfg(windows)]
    windows::prepare(folder, &dest_path, expected_sha256)?;
    #[cfg(target_os = "linux")]
    if let Ok(mut downloaded_appimage) = DOWNLOADED_APPIMAGE.lock() {
        *downloaded_appimage = Some(dest_path.clone());
    }

    Ok(DownloadedUpdate {
        path: dest_path.to_string_lossy().to_string(),
        replaced_running_app,
    })
}

#[cfg(windows)]
pub(crate) use windows::ActiveWrite;

#[cfg(windows)]
#[tauri::command]
pub fn set_quick_view_edits(pending: bool) {
    windows::QUICK_VIEW_EDITS.store(pending, Ordering::Release);
}

#[cfg(windows)]
#[tauri::command]
pub fn windows_update_blocker() -> Option<&'static str> {
    windows::restart_blocker()
}

#[cfg(windows)]
#[tauri::command]
pub fn discard_pending_update() {
    windows::discard_pending();
}

/// The page saves its tabs and stats before each attempt. A file job may have
/// started in the meantime, or another window may have unsaved edits.
#[cfg(windows)]
#[tauri::command]
pub fn install_windows_update(
    app_handle: tauri::AppHandle,
    failure: String,
) -> Result<&'static str, String> {
    windows::install(&app_handle, failure)
}

/// Starts the app again and quits, after the page saved its tabs and stats. An AppImage starts the downloaded update (the replaced file or
/// the copy in Downloads) while that file exists, else itself.
#[tauri::command]
pub fn restart_app(app_handle: tauri::AppHandle) -> Result<(), String> {
    static RESTART_REQUESTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if RESTART_REQUESTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    if let Some(appimage) = DOWNLOADED_APPIMAGE
        .lock()
        .ok()
        .and_then(|downloaded| downloaded.clone())
        .filter(|downloaded| downloaded.is_file())
        .map(std::ffi::OsString::from)
        .or_else(|| tauri::Env::default().appimage)
    {
        // Through a shell that exits at once, so the new copy does not have this process as its
        // parent: launchers like appimage-run (bwrap --die-with-parent) would kill it with us.
        // The new copy waits until this process is gone (at most 10 s), otherwise the
        // single-instance check would hand the launch back to us and both would close.
        std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(
                "( i=0; while kill -0 \"$1\" 2>/dev/null && [ $i -lt 100 ]; do sleep 0.1; \
                 i=$((i+1)); done; shift; exec \"$0\" \"$@\" ) &",
            )
            .arg(appimage)
            .arg(std::process::id().to_string())
            .args(std::env::args_os().skip(1))
            .status()
            .map_err(|error| format!("Failed to start the updated app: {}", error))?;
        crate::system_tray::request_close(&app_handle, crate::system_tray::CloseAction::Exit);
        return Ok(());
    }
    crate::system_tray::request_close(&app_handle, crate::system_tray::CloseAction::Restart);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;

    #[test]
    fn release_redirects_follow_github_hosts_only() {
        assert!(should_follow_release_redirect(
            "https://release-assets.githubusercontent.com/github-production-release-asset/1/setup.exe",
            1
        ));
        assert!(!should_follow_release_redirect(
            "https://example.com/setup.exe",
            1
        ));
        assert!(!should_follow_release_redirect(
            "http://objects.githubusercontent.com/setup.exe",
            1
        ));
        assert!(!should_follow_release_redirect(
            "https://objects.githubusercontent.com/setup.exe",
            MAX_RELEASE_REDIRECTS
        ));
    }

    #[test]
    fn semver_filter_rejects_non_app_tags() {
        assert!(!is_semver_app_release_tag("api-v1.3.0"));
        assert!(is_semver_app_release_tag("v2.0.0-beta.2"));
        assert!(is_semver_app_release_tag("v1.0.0"));
    }

    fn installed_windows_asset(assets: &[Value]) -> Option<(String, String)> {
        pick_windows_release_asset(assets, false)
    }

    fn portable_windows_asset(assets: &[Value]) -> Option<(String, String)> {
        pick_windows_release_asset(assets, true)
    }

    #[test]
    fn pick_best_upgrade_returns_release_without_matching_installer() {
        let upgrade = pick_best_upgrade(
            vec![GithubRelease {
                tag: "v2.1.1".to_string(),
                url: "https://example.com/v2.1.1".to_string(),
                assets: vec![serde_json::json!({
                    "name": "Vela-2.1.1-windows.msixbundle",
                    "browser_download_url": "https://example.com/store.msixbundle"
                })],
            }],
            "2.1.0",
            installed_windows_asset,
        );
        assert!(upgrade.expect("expected release notice").1.is_none());
    }

    #[test]
    fn pick_best_upgrade_picks_highest_with_setup_exe() {
        let upgrade = pick_best_upgrade(
            vec![
                GithubRelease {
                    tag: "v2.0.0-beta.1".to_string(),
                    url: "https://example.com/beta1".to_string(),
                    assets: vec![serde_json::json!({
                        "name": "Vela-2.0.0-beta.1-windows-setup.exe",
                        "browser_download_url": "https://example.com/beta1.exe"
                    })],
                },
                GithubRelease {
                    tag: "v2.0.0-beta.2".to_string(),
                    url: "https://example.com/beta2".to_string(),
                    assets: vec![serde_json::json!({
                        "name": "Vela-2.0.0-beta.2-windows-setup.exe",
                        "browser_download_url": "https://example.com/beta2.exe"
                    })],
                },
            ],
            "2.0.0-alpha.6",
            installed_windows_asset,
        )
        .expect("expected upgrade");
        assert_eq!(upgrade.0.tag, "v2.0.0-beta.2");
        let (url, name) = upgrade.1.expect("expected installer");
        assert_eq!(url, "https://example.com/beta2.exe");
        assert_eq!(name, "Vela-2.0.0-beta.2-windows-setup.exe");
    }

    fn release_with_setup_and_portable_assets() -> GithubRelease {
        GithubRelease {
            tag: "v2.3.0".to_string(),
            url: "https://example.com/v2.3.0".to_string(),
            assets: vec![
                serde_json::json!({
                    "name": "Vela-2.3.0-windows-portable.zip",
                    "browser_download_url": "https://example.com/portable.zip"
                }),
                serde_json::json!({
                    "name": "Vela-2.3.0-windows-setup.exe",
                    "browser_download_url": "https://example.com/setup.exe"
                }),
            ],
        }
    }

    #[test]
    fn portable_copy_is_offered_the_portable_zip() {
        let upgrade = pick_best_upgrade(
            vec![release_with_setup_and_portable_assets()],
            "2.2.0",
            portable_windows_asset,
        )
        .expect("expected upgrade");
        let (url, name) = upgrade.1.expect("expected installer");
        assert_eq!(url, "https://example.com/portable.zip");
        assert_eq!(name, "Vela-2.3.0-windows-portable.zip");
    }

    #[test]
    fn installed_copy_is_offered_the_setup_exe() {
        let upgrade = pick_best_upgrade(
            vec![release_with_setup_and_portable_assets()],
            "2.2.0",
            installed_windows_asset,
        )
        .expect("expected upgrade");
        assert_eq!(
            upgrade.1.expect("expected installer").0,
            "https://example.com/setup.exe"
        );
    }

    #[test]
    fn installed_copy_never_falls_back_to_a_portable_exe() {
        let upgrade = pick_best_upgrade(
            vec![GithubRelease {
                tag: "v2.3.0".to_string(),
                url: "https://example.com/v2.3.0".to_string(),
                assets: vec![serde_json::json!({
                    "name": "Vela-2.3.0-windows-portable.exe",
                    "browser_download_url": "https://example.com/portable.exe"
                })],
            }],
            "2.2.0",
            installed_windows_asset,
        );
        assert!(upgrade.expect("expected release notice").1.is_none());
    }

    #[test]
    fn portable_copy_gets_release_without_a_portable_zip() {
        let upgrade = pick_best_upgrade(
            vec![GithubRelease {
                tag: "v2.3.0".to_string(),
                url: "https://example.com/v2.3.0".to_string(),
                assets: vec![
                    serde_json::json!({
                        "name": "Vela-2.3.0-windows-setup.exe",
                        "browser_download_url": "https://example.com/setup.exe"
                    }),
                    serde_json::json!({
                        "name": "Vela-2.3.0-windows-portable-unsigned.zip",
                        "browser_download_url": "https://example.com/portable-unsigned.zip"
                    }),
                    serde_json::json!({
                        "name": "portable-symbols.zip",
                        "browser_download_url": "https://example.com/portable-symbols.zip"
                    }),
                ],
            }],
            "2.2.0",
            portable_windows_asset,
        );
        assert!(upgrade.expect("expected release notice").1.is_none());
    }

    #[test]
    fn validate_github_release_download_url_accepts_github_and_usercontent_https() {
        let github_release = "https://github.com/svenbuild/vela/releases/download/v2.0.0/setup.exe";
        assert!(validate_github_release_download_url(github_release).is_ok());

        let usercontent = "https://objects.githubusercontent.com/github-production-release-asset/123/asset?name=setup.exe";
        assert!(validate_github_release_download_url(usercontent).is_ok());
    }

    #[test]
    fn validate_github_release_download_url_rejects_non_https() {
        let http_url = "http://github.com/owner/repo/releases/download/v1/a.exe";
        assert!(validate_github_release_download_url(http_url).is_err());
    }

    #[test]
    fn validate_github_release_download_url_rejects_non_github_hosts() {
        assert!(validate_github_release_download_url("https://example.com/evil.exe").is_err());
        assert!(
            validate_github_release_download_url("https://evilgithubusercontent.com/evil.exe")
                .is_err()
        );
        assert!(validate_github_release_download_url("https://evilgithub.com/evil.exe").is_err());
    }

    #[test]
    fn validate_github_release_download_url_rejects_localhost_and_private_ips() {
        assert!(validate_github_release_download_url("https://localhost/foo").is_err());
        assert!(validate_github_release_download_url("https://127.0.0.1/foo").is_err());
        assert!(validate_github_release_download_url("https://192.168.1.1/foo").is_err());
    }

    #[test]
    fn sanitize_download_file_name_accepts_simple_names() {
        assert_eq!(
            sanitize_download_file_name("Vela-Setup.exe").unwrap(),
            "Vela-Setup.exe"
        );
    }

    #[test]
    fn sanitize_download_file_name_rejects_path_traversal_and_separators() {
        assert!(sanitize_download_file_name("").is_err());
        assert!(sanitize_download_file_name("a/b").is_err());
        assert!(sanitize_download_file_name(r"a\b").is_err());
        assert!(sanitize_download_file_name("..").is_err());
        assert!(sanitize_download_file_name("x..y").is_err());
    }

    #[test]
    fn portable_download_file_name_requires_platform_portable_suffix() {
        assert!(is_windows_portable_download_name(
            "Vela-2.3.0-windows-portable.zip"
        ));
        assert!(!is_windows_portable_download_name(
            "Vela-2.3.0-windows-portable-unsigned.zip"
        ));
        assert!(!is_windows_portable_download_name(
            "Vela-2.3.0-windows-setup.exe"
        ));

        assert!(is_linux_appimage_download_name("Vela-0.2.0-linux.AppImage"));
        assert!(is_linux_appimage_download_name(
            "Vela-0.2.0-beta.1-linux.AppImage"
        ));
        assert!(!is_linux_appimage_download_name("Vela-0.2.0-linux.deb"));
        assert!(!is_linux_appimage_download_name("notes-linux.AppImage"));

        assert!(validate_download_file_name("Vela-Setup.exe", false).is_ok());
        assert!(validate_download_file_name("notes.txt", true).is_err());
        #[cfg(target_os = "windows")]
        assert!(validate_download_file_name("Vela-2.3.0-windows-portable.zip", true).is_ok());
        #[cfg(target_os = "linux")]
        assert!(validate_download_file_name("Vela-0.2.0-linux.AppImage", true).is_ok());
    }

    #[test]
    fn resolve_download_dir_prefers_portable_app_dir() {
        let portable_dir = Path::new("/portable/Vela");
        let downloads_dir = PathBuf::from("/home/user/Downloads");

        assert_eq!(
            resolve_download_dir(Some(portable_dir), Some(downloads_dir.clone())).unwrap(),
            portable_dir
        );
        assert_eq!(
            resolve_download_dir(None, Some(downloads_dir.clone())).unwrap(),
            downloads_dir
        );
        assert!(resolve_download_dir(None, None).is_err());
    }

    #[test]
    fn default_download_dir_falls_back_to_home_downloads() {
        let xdg = PathBuf::from("/home/user/Downloads-xdg");
        let home = PathBuf::from("/home/user");

        assert_eq!(
            default_download_dir(Some(xdg.clone()), Some(home.clone())),
            Some(xdg)
        );
        assert_eq!(
            default_download_dir(None, Some(home)),
            Some(PathBuf::from("/home/user/Downloads"))
        );
        assert_eq!(default_download_dir(None, None), None);
    }

    const HELLO_WORLD_SHA256: &str =
        "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9";

    #[tokio::test]
    async fn write_stream_to_destination_rejects_checksum_mismatch() {
        let temp = tempfile::tempdir().expect("temp dir");
        let dest_path = temp.path().join("Vela-2.3.0-linux.AppImage");
        fs::write(&dest_path, b"old app").expect("write old app");
        let stream = futures_util::stream::iter(vec![Ok::<&[u8], &str>(b"hello world!")]);

        let result =
            write_stream_to_destination(stream, &dest_path, None, HELLO_WORLD_SHA256, |_| {}).await;

        assert!(result.is_err());
        assert!(!part_path_for_destination(&dest_path).exists());
        assert_eq!(fs::read(&dest_path).expect("old app kept"), b"old app");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn write_stream_to_destination_replaces_file_in_place_as_executable() {
        let temp = tempfile::tempdir().expect("temp dir");
        let dest_path = temp.path().join("Vela.AppImage");
        fs::write(&dest_path, b"old app").expect("write old app");
        let stream = futures_util::stream::iter(vec![Ok::<&[u8], &str>(b"hello world")]);

        write_stream_to_destination(stream, &dest_path, Some(11), HELLO_WORLD_SHA256, |_| {})
            .await
            .expect("replace in place");

        assert_eq!(fs::read(&dest_path).expect("read new app"), b"hello world");
        let mode = fs::metadata(&dest_path)
            .expect("metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o755);
    }

    #[test]
    fn find_sha256_for_file_reads_sha256sum_output() {
        let sums = format!(
            "{}  Vela-1.0.0-linux.AppImage\n{} *Vela-1.0.0-windows-setup.exe\n",
            "A".repeat(64),
            "b".repeat(64)
        );
        assert_eq!(
            find_sha256_for_file(&sums, "Vela-1.0.0-linux.AppImage"),
            Some("a".repeat(64))
        );
        assert_eq!(
            find_sha256_for_file(&sums, "Vela-1.0.0-windows-setup.exe"),
            Some("b".repeat(64))
        );
        assert_eq!(find_sha256_for_file(&sums, "Vela-1.0.0-linux.deb"), None);
        assert_eq!(
            find_sha256_for_file("xyz  Vela.AppImage", "Vela.AppImage"),
            None
        );
    }

    #[test]
    fn only_one_update_download_runs_at_a_time() {
        let slot = UpdateDownloadSlot::acquire().expect("first download");
        assert!(UpdateDownloadSlot::acquire().is_err());
        drop(slot);
        assert!(UpdateDownloadSlot::acquire().is_ok());
    }

    #[test]
    fn checksums_asset_url_is_picked_by_exact_name() {
        let assets = vec![
            serde_json::json!({"name": "SHA256SUMS.sig", "browser_download_url": "https://github.com/a"}),
            serde_json::json!({"name": "SHA256SUMS", "browser_download_url": "https://github.com/b"}),
        ];
        assert_eq!(
            pick_checksums_asset_url(&assets),
            Some("https://github.com/b".to_string())
        );
    }

    #[tokio::test]
    async fn write_stream_to_destination_renames_part_file_on_complete_download() {
        let temp = tempfile::tempdir().expect("temp dir");
        let dest_path = temp.path().join("Vela-2.3.0-windows-portable.zip");
        let part_path = part_path_for_destination(&dest_path);
        let stream = futures_util::stream::iter(vec![
            Ok::<&[u8], &str>(b"hello "),
            Ok::<&[u8], &str>(b"world"),
        ]);

        let mut last_progress = 0;
        let written = write_stream_to_destination(
            stream,
            &dest_path,
            Some(11),
            HELLO_WORLD_SHA256,
            |downloaded| {
                last_progress = downloaded;
            },
        )
        .await
        .expect("complete download");

        assert_eq!(written, 11);
        assert_eq!(last_progress, 11);
        assert!(!part_path.exists());
        assert_eq!(
            fs::read(&dest_path).expect("read final file"),
            b"hello world"
        );
    }

    #[tokio::test]
    async fn write_stream_to_destination_removes_part_file_when_download_is_truncated() {
        let temp = tempfile::tempdir().expect("temp dir");
        let dest_path = temp.path().join("Vela-2.3.0-windows-portable.zip");
        let part_path = part_path_for_destination(&dest_path);
        let stream = futures_util::stream::iter(vec![Ok::<&[u8], &str>(b"part")]);

        let result =
            write_stream_to_destination(stream, &dest_path, Some(10), HELLO_WORLD_SHA256, |_| {})
                .await;

        assert!(result.is_err());
        assert!(!part_path.exists());
        assert!(!dest_path.exists());
    }

    #[tokio::test]
    async fn write_stream_to_destination_removes_part_file_on_stream_error() {
        let temp = tempfile::tempdir().expect("temp dir");
        let dest_path = temp.path().join("Vela-2.3.0-windows-portable.zip");
        let part_path = part_path_for_destination(&dest_path);
        let stream = futures_util::stream::iter(vec![
            Ok::<&[u8], &str>(b"part"),
            Err::<&[u8], &str>("connection reset"),
        ]);

        let result =
            write_stream_to_destination(stream, &dest_path, Some(10), HELLO_WORLD_SHA256, |_| {})
                .await;

        assert!(result.is_err());
        assert!(!part_path.exists());
        assert!(!dest_path.exists());
    }

    #[test]
    fn make_unique_path_in_dir_returns_original_when_free() {
        let temp = tempfile::tempdir().expect("temp dir");
        let path = make_unique_path_in_dir(temp.path(), "installer.exe");
        assert_eq!(path, temp.path().join("installer.exe"));
        assert!(!path.exists());
    }

    #[test]
    fn make_unique_path_in_dir_increments_until_free() {
        let temp = tempfile::tempdir().expect("temp dir");
        for index in 1..=3 {
            let name = if index == 1 {
                "a.txt".to_string()
            } else {
                format!("a ({}).txt", index)
            };
            File::create(temp.path().join(&name))
                .expect("create file")
                .write_all(b"x")
                .expect("write");
        }
        let unique = make_unique_path_in_dir(temp.path(), "a.txt");
        assert_eq!(unique, temp.path().join("a (4).txt"));
    }
}
