// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
#[cfg(not(target_os = "linux"))]
use file_icon_provider::get_file_icon;
use file_icon_provider::{Error as FileIconError, Icon as FileIcon};
use image::codecs::png::PngEncoder;
use image::ImageEncoder;
use lru::LruCache;
use once_cell::sync::Lazy;
use std::collections::HashSet;
use std::fs;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

static ICON_DATA_URL_CACHE: Lazy<Mutex<LruCache<String, String>>> = Lazy::new(|| {
    Mutex::new(LruCache::new(
        NonZeroUsize::new(512).unwrap_or_else(|| NonZeroUsize::new(512).unwrap()),
    ))
});

/// The place of a folder's icon in the Windows icon list, by path. Like the pictures above, an
/// entry stays until newer ones push it out.
#[cfg(windows)]
static FOLDER_ICON_INDEXES: Lazy<Mutex<LruCache<PathBuf, i32>>> =
    Lazy::new(|| Mutex::new(LruCache::new(NonZeroUsize::new(512).unwrap())));

static ICON_PROBE_DIR: Lazy<Result<PathBuf, String>> = Lazy::new(|| {
    let dir = crate::app_dirs::local_data_dir_without_app()
        .ok_or_else(|| "Could not resolve local data directory".to_string())?
        .join("icon-probes");
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    Ok(dir)
});

static UNSUPPORTED_SHELL_ICON_PATHS: Lazy<Mutex<HashSet<String>>> =
    Lazy::new(|| Mutex::new(HashSet::new()));

enum PlatformIconError {
    Provider(FileIconError),
    /// The main thread did not answer in time; a later request may succeed.
    #[cfg(target_os = "linux")]
    Busy,
}

fn is_permanent_icon_failure(error: &PlatformIconError) -> bool {
    matches!(error, PlatformIconError::Provider(FileIconError::Failed))
}

fn normalize_path_for_os(path: &str) -> PathBuf {
    #[cfg(windows)]
    {
        PathBuf::from(path.replace('/', "\\"))
    }
    #[cfg(not(windows))]
    {
        PathBuf::from(path)
    }
}

fn has_unique_icon(extension: &Option<String>) -> bool {
    #[cfg(windows)]
    let unique_icon_extensions = [
        "exe", "dll", "ico", "lnk", "scr", "cpl", "msi", "appx", "msix",
    ];

    #[cfg(target_os = "linux")]
    let unique_icon_extensions = ["desktop", "appimage"];

    extension
        .as_ref()
        .map(|ext| unique_icon_extensions.contains(&ext.to_lowercase().as_str()))
        .unwrap_or(false)
}

fn file_icon_cache_key(path: &str, is_dir: bool, extension: &Option<String>, size: u16) -> String {
    if is_dir {
        return format!("dir:{}:{size}", path.to_lowercase());
    }

    let normalized_extension = extension
        .as_ref()
        .map(|ext| ext.to_lowercase())
        .unwrap_or_default();

    if has_unique_icon(extension) {
        format!("path:{}:{size}", path.to_lowercase())
    } else {
        format!("ext:{normalized_extension}:{size}")
    }
}

fn normalize_extension_for_probe(extension: &Option<String>) -> Option<String> {
    extension
        .as_ref()
        .map(|value| value.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|value| {
            !value.is_empty()
                && value.len() <= 16
                && value.chars().all(|character| {
                    character.is_ascii_alphanumeric() || character == '-' || character == '_'
                })
        })
}

fn icon_probe_path(extension: &Option<String>) -> Result<PathBuf, String> {
    let probe_dir = match ICON_PROBE_DIR.as_ref() {
        Ok(path) => path,
        Err(error) => return Err(error.clone()),
    };

    let file_name = match normalize_extension_for_probe(extension) {
        Some(extension_value) => format!("probe.{extension_value}"),
        None => "probe.txt".to_string(),
    };

    let probe_path = probe_dir.join(file_name);
    if !probe_path.exists() {
        fs::write(&probe_path, []).map_err(|error| error.to_string())?;
    }

    Ok(probe_path)
}

fn is_shell_icon_candidate_path(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed.contains("://") {
        return false;
    }

    #[cfg(windows)]
    {
        let lower = trimmed.to_ascii_lowercase();
        if trimmed.starts_with("::{") || lower.starts_with("shell:") {
            return false;
        }
    }

    true
}

pub(crate) fn is_windows_apps_alias_path(path: &str) -> bool {
    path.replace('/', "\\")
        .to_ascii_lowercase()
        .contains("\\microsoft\\windowsapps\\")
}

fn normalize_shell_icon_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        PathBuf::from(path.to_string_lossy().replace('/', "\\"))
    }
    #[cfg(not(windows))]
    {
        path.to_path_buf()
    }
}

#[cfg(windows)]
pub(crate) fn strip_shell_icon_index(path: &str) -> String {
    if let Some(comma_index) = path.rfind(',') {
        let suffix = path[comma_index + 1..].trim();
        if !suffix.is_empty()
            && suffix
                .chars()
                .all(|character| character.is_ascii_digit() || character == '-')
        {
            return path[..comma_index].to_string();
        }
    }

    path.to_string()
}

#[cfg(windows)]
pub(crate) fn has_shell_executable_icon_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "exe" | "dll" | "lnk" | "scr" | "cpl" | "msi" | "com" | "cmd" | "bat"
            )
        })
        .unwrap_or(false)
}

fn is_usable_shell_icon_target(path: &Path) -> bool {
    if !path.is_absolute() || crate::shell_blocklist::has_blocked_shell_extension(path) {
        return false;
    }

    if !path.exists() {
        return false;
    }

    if is_windows_apps_alias_path(&path.to_string_lossy()) {
        return false;
    }

    is_shell_icon_candidate_path(&path.to_string_lossy())
}

#[cfg(windows)]
fn is_shell_parsable_path(path: &Path) -> bool {
    use windows::core::HSTRING;
    use windows::Win32::System::Com::{CoInitialize, CoUninitialize};
    use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName};

    unsafe {
        if CoInitialize(None).is_err() {
            return false;
        }

        let path_string = HSTRING::from(path.as_os_str());
        let parsable =
            SHCreateItemFromParsingName::<_, _, IShellItemImageFactory>(&path_string, None).is_ok();
        CoUninitialize();
        parsable
    }
}

#[cfg(not(windows))]
fn is_shell_parsable_path(_path: &Path) -> bool {
    true
}

fn remember_unsupported_shell_icon_path(path: &Path) -> bool {
    let path_key = path.to_string_lossy().to_ascii_lowercase();
    let Ok(mut unsupported_paths) = UNSUPPORTED_SHELL_ICON_PATHS.lock() else {
        return false;
    };

    unsupported_paths.insert(path_key)
}

fn is_remembered_unsupported_shell_icon_path(path: &Path) -> bool {
    let path_key = path.to_string_lossy().to_ascii_lowercase();
    UNSUPPORTED_SHELL_ICON_PATHS
        .lock()
        .ok()
        .is_some_and(|unsupported_paths| unsupported_paths.contains(&path_key))
}

fn absolute_existing_path(path: &Path) -> Option<PathBuf> {
    if !path.exists() {
        return None;
    }

    if path.is_absolute() {
        return dunce::canonicalize(path)
            .ok()
            .filter(|resolved_path| is_usable_shell_icon_target(resolved_path))
            .or_else(|| {
                path.is_absolute()
                    .then(|| path.to_path_buf())
                    .filter(|resolved_path| is_usable_shell_icon_target(resolved_path))
            });
    }

    std::env::current_dir()
        .ok()
        .and_then(|cwd| dunce::canonicalize(cwd.join(path)).ok())
        .filter(|resolved_path| is_usable_shell_icon_target(resolved_path))
}

fn resolve_shell_icon_path(
    path: &str,
    is_dir: bool,
    extension: &Option<String>,
) -> Option<PathBuf> {
    if !is_shell_icon_candidate_path(path) {
        return None;
    }

    let normalized_path = normalize_path_for_os(path);

    if is_dir {
        return normalized_path
            .is_dir()
            .then(|| absolute_existing_path(&normalized_path))
            .flatten();
    }

    if normalized_path.is_file() {
        return absolute_existing_path(&normalized_path);
    }

    absolute_existing_path(&icon_probe_path(extension).ok()?)
}

fn encode_icon_to_png_data_url(width: u32, height: u32, pixels: Vec<u8>) -> Result<String, String> {
    if width == 0 || height == 0 {
        return Err("Invalid icon dimensions".to_string());
    }

    let expected_len = width
        .checked_mul(height)
        .and_then(|value| value.checked_mul(4))
        .ok_or_else(|| "Icon dimensions overflow".to_string())? as usize;

    if pixels.len() != expected_len {
        return Err("Unexpected icon pixel buffer length".to_string());
    }

    let mut png_bytes: Vec<u8> = Vec::new();
    let png_encoder = PngEncoder::new(&mut png_bytes);
    png_encoder
        .write_image(&pixels, width, height, image::ExtendedColorType::Rgba8)
        .map_err(|error| error.to_string())?;

    let base64_png = BASE64_STANDARD.encode(png_bytes);
    Ok(format!("data:image/png;base64,{base64_png}"))
}

#[cfg(not(target_os = "linux"))]
fn get_file_icon_for_platform(path: &Path, size: u16) -> Result<FileIcon, PlatformIconError> {
    get_file_icon(path, size).map_err(PlatformIconError::Provider)
}

/// GTK may only be used on the main thread, but icons are loaded in the blocking pool so that a
/// hanging network share cannot stop the app. The file is read here; only the icon theme lookup
/// runs on the main thread.
#[cfg(target_os = "linux")]
fn get_file_icon_for_platform(path: &Path, size: u16) -> Result<FileIcon, PlatformIconError> {
    use gtk::gio::prelude::{Cast, FileExt};

    let failed = || PlatformIconError::Provider(FileIconError::Failed);
    if !path.exists() {
        return Err(PlatformIconError::Provider(FileIconError::PathDoesNotExist));
    }
    if size == 0 {
        return Err(PlatformIconError::Provider(FileIconError::NullIconSize));
    }
    // The file's own icon names, as file managers use them ("folder-documents", "folder", ...).
    let names: Vec<String> = gtk::gio::File::for_path(path)
        .query_info(
            "standard::icon",
            gtk::gio::FileQueryInfoFlags::NONE,
            None::<&gtk::gio::Cancellable>,
        )
        .ok()
        .and_then(|info| info.icon())
        .and_then(|icon| {
            let names = icon.downcast_ref::<gtk::gio::ThemedIcon>()?.names();
            Some(names.iter().map(ToString::to_string).collect())
        })
        .ok_or_else(failed)?;

    let (sender, receiver) = std::sync::mpsc::channel();
    // Always queued on the main loop, never run on the calling thread.
    gtk::glib::idle_add_once(move || {
        let _ = sender.send(themed_icon(&names, size));
    });
    receiver
        .recv_timeout(std::time::Duration::from_secs(5))
        .map_err(|_| PlatformIconError::Busy)?
        .ok_or_else(failed)
}

/// Runs on the main thread. Returns RGBA pixels without row padding.
#[cfg(target_os = "linux")]
fn themed_icon(names: &[String], size: u16) -> Option<FileIcon> {
    use gtk::prelude::IconThemeExt;

    let theme = gtk::IconTheme::default()?;
    let pixbuf = names.iter().find_map(|name| {
        theme
            .load_icon(name, i32::from(size), gtk::IconLookupFlags::empty())
            .ok()
            .flatten()
    })?;
    let pixbuf = if pixbuf.has_alpha() {
        pixbuf
    } else {
        pixbuf.add_alpha(false, 0, 0, 0).ok()?
    };
    let width = usize::try_from(pixbuf.width()).ok()?;
    let height = usize::try_from(pixbuf.height()).ok()?;
    let stride = usize::try_from(pixbuf.rowstride()).ok()?;
    let bytes = pixbuf.read_pixel_bytes();
    let mut pixels = Vec::with_capacity(width * height * 4);
    for row in 0..height {
        let start = row * stride;
        pixels.extend_from_slice(bytes.get(start..start + width * 4)?);
    }
    Some(FileIcon {
        width: u32::try_from(width).ok()?,
        height: u32::try_from(height).ok()?,
        pixels,
    })
}

fn get_icon_data_url_uncached(path: &Path, size: u16) -> Result<String, String> {
    let shell_path = normalize_shell_icon_path(path);

    if !is_usable_shell_icon_target(&shell_path)
        || is_remembered_unsupported_shell_icon_path(&shell_path)
    {
        return Err("Unsupported shell icon path".to_string());
    }

    if !is_shell_parsable_path(&shell_path) {
        remember_unsupported_shell_icon_path(&shell_path);
        log::debug!(
            "[shell-icon] path is not shell-parsable path={}",
            shell_path.display(),
        );
        return Err("Unsupported shell icon path".to_string());
    }

    #[cfg(windows)]
    prepare_icon_list();
    let icon = match get_file_icon_for_platform(&shell_path, size) {
        Ok(icon) => icon,
        Err(PlatformIconError::Provider(FileIconError::PathDoesNotExist)) => {
            return Err("Path does not exist".to_string());
        }
        Err(PlatformIconError::Provider(FileIconError::NullIconSize)) => {
            return Err("Invalid icon size".to_string());
        }
        #[cfg(target_os = "linux")]
        Err(PlatformIconError::Busy) => {
            return Err("The icon theme did not answer in time".to_string());
        }
        Err(error @ PlatformIconError::Provider(FileIconError::Failed)) => {
            if is_permanent_icon_failure(&error) {
                remember_unsupported_shell_icon_path(&shell_path);
            }
            log::debug!(
                "[shell-icon] get_file_icon failed path={} size={}",
                shell_path.display(),
                size,
            );
            return Err("Failed to get icon".to_string());
        }
    };

    encode_icon_to_png_data_url(icon.width, icon.height, icon.pixels)
}

#[cfg(windows)]
pub(crate) fn get_path_icon_data_url(path: &Path, size: u16) -> Option<String> {
    get_icon_data_url_uncached(path, size).ok()
}

/// Windows sets up its icon list at the first question for an icon. Until that is done, it
/// answers other threads that nothing was found, so one question goes ahead of all others.
#[cfg(windows)]
fn prepare_icon_list() {
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
    use windows::Win32::System::Com::{CoInitialize, CoUninitialize};

    static PREPARED: std::sync::Once = std::sync::Once::new();
    PREPARED.call_once(|| unsafe {
        let initialized = CoInitialize(None).is_ok();
        shell_icon_index(Path::new("file"), FILE_ATTRIBUTE_NORMAL.0, true);
        if initialized {
            CoUninitialize();
        }
    });
}

/// Place of a file's icon in the Windows icon list; files that look the same share it.
/// With `by_type` only the extension counts and the disk is not read.
#[cfg(windows)]
fn shell_icon_index(path: &Path, attributes: u32, by_type: bool) -> Option<i32> {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
    use windows::Win32::UI::Shell::{
        SHGetFileInfoW, SHFILEINFOW, SHGFI_SYSICONINDEX, SHGFI_USEFILEATTRIBUTES,
    };

    let flags = if by_type {
        SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES
    } else {
        SHGFI_SYSICONINDEX
    };
    let mut info = SHFILEINFOW::default();
    let found = unsafe {
        SHGetFileInfoW(
            &HSTRING::from(path.as_os_str()),
            FILE_FLAGS_AND_ATTRIBUTES(attributes),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            flags,
        )
    };
    (found != 0).then_some(info.iIcon)
}

/// The place of the folder's icon in the Windows icon list. Asks for the shell item, as the
/// picture is drawn for it too: by path alone, Windows leaves out the icon of the user's folder.
#[cfg(windows)]
fn folder_icon_index(path: &Path) -> Option<i32> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
    use windows::Win32::System::Com::{CoInitialize, CoTaskMemFree, CoUninitialize};
    use windows::Win32::UI::Shell::{
        SHGetFileInfoW, SHParseDisplayName, SHFILEINFOW, SHGFI_PIDL, SHGFI_SYSICONINDEX,
    };

    if let Some(index) = FOLDER_ICON_INDEXES.lock().ok()?.get(path) {
        return Some(*index);
    }

    prepare_icon_list();
    let name = HSTRING::from(normalize_shell_icon_path(path).as_os_str());
    let mut item = std::ptr::null_mut();
    let mut info = SHFILEINFOW::default();
    let found = unsafe {
        let initialized = CoInitialize(None).is_ok();
        let found = SHParseDisplayName(&name, None, &mut item, 0, None).is_ok()
            && SHGetFileInfoW(
                PCWSTR(item as *const u16),
                FILE_FLAGS_AND_ATTRIBUTES(0),
                Some(&mut info),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_PIDL | SHGFI_SYSICONINDEX,
            ) != 0;
        CoTaskMemFree(Some(item as *const _));
        if initialized {
            CoUninitialize();
        }
        found
    };
    if !found {
        return None;
    }

    if let Ok(mut indexes) = FOLDER_ICON_INDEXES.lock() {
        indexes.put(path.to_path_buf(), info.iIcon);
    }
    Some(info.iIcon)
}

/// The file whose icon an app or the file itself brings along; `None` when Windows would only
/// show a general icon, so Vela's own icon says more.
#[cfg(windows)]
fn custom_icon_path(path: &str, extension: &Option<String>) -> Option<PathBuf> {
    use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
    use windows::Win32::System::Com::{CoInitialize, CoUninitialize};

    let extension_name = normalize_extension_for_probe(extension)?;
    let type_path = PathBuf::from(format!("file.{extension_name}"));
    if crate::shell_blocklist::has_blocked_shell_extension(&type_path) {
        return None;
    }

    let has_unique_icon = has_unique_icon(extension);
    let icon_path = if has_unique_icon {
        is_shell_icon_candidate_path(path)
            .then(|| absolute_existing_path(&normalize_path_for_os(path)))
            .flatten()?
    } else {
        icon_probe_path(extension).ok()?
    };

    prepare_icon_list();
    let initialized = unsafe { CoInitialize(None) }.is_ok();
    let by_type = |name: &Path, attributes: u32| shell_icon_index(name, attributes, true);
    let normal = FILE_ATTRIBUTE_NORMAL.0;
    let unknown_type = by_type(Path::new("file.vela-unknown-type"), normal);
    // Without the icon of unknown files there is nothing to compare with.
    let can_compare = unknown_type.is_some();
    let is_custom = if has_unique_icon {
        let icon = shell_icon_index(&icon_path, 0, false);
        icon.is_some()
            && icon != unknown_type
            && icon != by_type(&type_path, normal)
            // A shortcut to a folder would bring the Windows folder between Vela's folders.
            && icon != by_type(Path::new("folder"), FILE_ATTRIBUTE_DIRECTORY.0)
    } else {
        let icon = by_type(&type_path, normal);
        icon.is_some() && icon != unknown_type
    };
    if initialized {
        unsafe { CoUninitialize() };
    }

    (can_compare && is_custom).then_some(icon_path)
}

#[cfg(not(windows))]
fn custom_icon_path(_path: &str, _extension: &Option<String>) -> Option<PathBuf> {
    None
}

/// The default value of a key under HKEY_CLASSES_ROOT.
#[cfg(windows)]
fn class_default_value(key: &str) -> Option<String> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CLASSES_ROOT, RRF_RT_REG_SZ};

    let mut buffer = [0u16; 1024];
    let mut byte_count = std::mem::size_of_val(&buffer) as u32;
    unsafe {
        RegGetValueW(
            HKEY_CLASSES_ROOT,
            &HSTRING::from(key),
            PCWSTR::null(),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut byte_count),
        )
    }
    .ok()
    .ok()?;
    let length = buffer.iter().position(|unit| *unit == 0)?;
    let value = String::from_utf16_lossy(&buffer[..length]);
    (!value.trim().is_empty()).then(|| value.trim().to_string())
}

/// The icon an app registered for the type. Windows shows a blank page while several apps are
/// entered for a type and none is chosen yet; the registration still names the icon.
#[cfg(windows)]
fn registered_icon(extension: &Option<String>, size: Option<u16>) -> Option<String> {
    let extension = normalize_extension_for_probe(extension)?;
    let app_type = class_default_value(&format!(".{extension}"))?;
    let location = class_default_value(&format!(r"{app_type}\DefaultIcon"))?.replace('"', "");
    let file = PathBuf::from(strip_shell_icon_index(&location));
    if !is_usable_shell_icon_target(&file) {
        return None;
    }

    // The first icon of a program or icon file is its own icon, which Windows gives in every size.
    let is_first_icon = location
        .rsplit_once(',')
        .is_none_or(|(_, index)| index.trim() == "0");
    let file_extension = file.extension()?.to_string_lossy().to_ascii_lowercase();
    if is_first_icon && matches!(file_extension.as_str(), "exe" | "ico") {
        return system_icon(
            file.to_string_lossy().into_owned(),
            false,
            Some(file_extension),
            size,
        )
        .ok()
        .flatten();
    }
    crate::open_with::icon_location_to_data_uri(&location)
}

#[cfg(not(windows))]
fn registered_icon(_extension: &Option<String>, _size: Option<u16>) -> Option<String> {
    None
}

/// Runs off the main thread: the shell calls can hang on an unresponsive network share, and a
/// blocked main thread stops every other command.
#[tauri::command]
pub async fn get_system_icon(
    path: String,
    is_dir: bool,
    extension: Option<String>,
    size: Option<u16>,
    only_custom: Option<bool>,
) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if !only_custom.unwrap_or(false) {
            return system_icon(path, is_dir, extension, size);
        }
        let Some(icon_path) = custom_icon_path(&path, &extension) else {
            return Ok(registered_icon(&extension, size));
        };
        system_icon(
            icon_path.to_string_lossy().into_owned(),
            false,
            extension,
            size,
        )
    })
    .await
    .map_err(|join_error| format!("Failed to load system icon: {join_error}"))?
}

pub(crate) fn system_icon(
    path: String,
    is_dir: bool,
    extension: Option<String>,
    size: Option<u16>,
) -> Result<Option<String>, String> {
    let icon_size = size.unwrap_or(32).clamp(8, 256);
    let cached_icon = |cache_key: &str| {
        let mut cache = ICON_DATA_URL_CACHE.lock().ok()?;
        cache.get(cache_key).cloned()
    };
    #[allow(unused_mut)]
    let mut cache_key = file_icon_cache_key(&path, is_dir, &extension, icon_size);

    if let Some(icon) = cached_icon(&cache_key) {
        return Ok(Some(icon));
    }

    let Some(icon_path) = resolve_shell_icon_path(&path, is_dir, &extension) else {
        return Ok(None);
    };

    // Nearly all folders look the same, so they share one picture instead of drawing each.
    #[cfg(windows)]
    if is_dir {
        if let Some(index) = folder_icon_index(&icon_path) {
            cache_key = format!("folder-icon:{index}:{icon_size}");
            if let Some(icon) = cached_icon(&cache_key) {
                return Ok(Some(icon));
            }
        }
    }

    let data_url_result = get_icon_data_url_uncached(&icon_path, icon_size);

    match data_url_result {
        Ok(data_url) => {
            if let Ok(mut cache) = ICON_DATA_URL_CACHE.lock() {
                cache.put(cache_key, data_url.clone());
            }
            Ok(Some(data_url))
        }
        Err(_) => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_provider_failures_are_permanent() {
        assert!(is_permanent_icon_failure(&PlatformIconError::Provider(
            FileIconError::Failed
        )));
        assert!(!is_permanent_icon_failure(&PlatformIconError::Provider(
            FileIconError::PathDoesNotExist
        )));
    }

    #[cfg(windows)]
    #[test]
    fn folders_that_share_a_picture_get_the_one_windows_draws_for_them() {
        let temp_dir = tempfile::tempdir().unwrap();
        let mut folders: Vec<PathBuf> = (0..3)
            .map(|index| temp_dir.path().join(format!("folder {index}")))
            .collect();
        for folder in &folders {
            fs::create_dir(folder).unwrap();
        }
        // Folders with an icon of their own, as far as this PC has them
        let special = [
            dirs::home_dir(),
            dirs::desktop_dir(),
            dirs::document_dir(),
            dirs::download_dir(),
            dirs::picture_dir(),
            dirs::audio_dir(),
            dirs::video_dir(),
        ];
        let system = ["C:\\Windows", "C:\\Windows\\Fonts", "C:\\Users", "C:\\"].map(PathBuf::from);
        folders.extend(special.into_iter().flatten().chain(system));
        folders.retain(|folder| folder.is_dir());

        for folder in folders {
            for size in [18, 48] {
                let path = folder.to_string_lossy().into_owned();
                let shared = system_icon(path, true, None, Some(size)).unwrap();
                let own = get_icon_data_url_uncached(&folder, size).ok();
                assert!(shared == own, "{} at {size}", folder.display());
            }
        }
    }

    #[test]
    fn normalize_extension_for_probe_rejects_invalid_values() {
        assert_eq!(
            normalize_extension_for_probe(&Some("../evil".to_string())),
            None
        );
        assert_eq!(
            normalize_extension_for_probe(&Some("pdf".to_string())),
            Some("pdf".to_string())
        );
    }

    #[test]
    fn resolve_shell_icon_path_rejects_virtual_paths() {
        assert!(resolve_shell_icon_path("vela://locations", true, &None).is_none());
    }

    #[test]
    fn resolve_shell_icon_path_rejects_shell_namespace_paths() {
        assert!(
            resolve_shell_icon_path("::{20D04FE0-3EA5-1069-A2D8-08002B30309D}", true, &None)
                .is_none()
        );
        assert!(resolve_shell_icon_path("shell:MyComputerFolder", true, &None).is_none());
    }

    #[test]
    fn icon_probe_path_is_absolute() {
        let probe_path = icon_probe_path(&Some("txt".to_string())).unwrap();
        assert!(probe_path.is_absolute());
        assert!(probe_path.exists());
    }

    #[test]
    fn windows_apps_alias_paths_are_rejected() {
        assert!(is_windows_apps_alias_path(
            r"C:\Users\example\AppData\Local\Microsoft\WindowsApps\wt.exe"
        ));
        assert!(!is_windows_apps_alias_path(
            r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"
        ));
    }

    #[test]
    #[cfg(windows)]
    fn windows_apps_alias_does_not_call_shell_icon_provider() {
        let windows_apps_wt = dirs::data_local_dir()
            .map(|dir| dir.join("Microsoft").join("WindowsApps").join("wt.exe"));

        let Some(path) = windows_apps_wt.filter(|candidate| candidate.exists()) else {
            return;
        };

        assert!(get_path_icon_data_url(&path, 32).is_none());
    }

    #[test]
    #[cfg(windows)]
    fn extension_probe_resolves_shell_icon() {
        for extension in ["txt", "pdf", "exe"] {
            let probe_path = icon_probe_path(&Some(extension.to_string())).unwrap();
            assert!(
                get_icon_data_url_uncached(&probe_path, 32).is_ok(),
                "shell icon lookup failed for extension {extension}"
            );
        }
    }

    #[test]
    #[cfg(windows)]
    fn only_icons_an_app_or_file_brings_along_are_custom() {
        let custom = |path: &str, extension: &str| {
            custom_icon_path(path, &Some(extension.to_string())).is_some()
        };
        // Types with an icon registered in Windows; the file itself is not needed
        assert!(custom(r"C:/missing/notes.txt", "txt"));
        assert!(custom(r"C:/missing/setup.reg", "reg"));
        assert!(custom(r"C:/Windows/regedit.exe", "exe"));
        assert!(!custom(r"C:/data/file.velanotype", "velanotype"));
        assert!(!custom(r"C:/missing/tool.exe", "exe"));
        assert!(!custom(r"C:/data/part.sldstd", "sldstd"));
    }

    /// Runs in a process of its own: Windows sets up its icon list once per process.
    #[test]
    #[cfg(windows)]
    fn the_first_questions_for_icons_can_come_from_several_threads() {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "system_icons::tests::ask_for_icons_from_several_threads",
            ])
            .arg("--ignored")
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && text.contains("1 passed"),
            "{text}"
        );
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "started by the test above"]
    fn ask_for_icons_from_several_threads() {
        let start = std::sync::Barrier::new(8);
        let is_found = || {
            start.wait();
            custom_icon_path(r"C:/missing/notes.txt", &Some("txt".to_string())).is_some()
        };
        let found: Vec<bool> = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..8).map(|_| scope.spawn(is_found)).collect();
            threads
                .into_iter()
                .map(|thread| thread.join().unwrap())
                .collect()
        });
        assert_eq!(found, [true; 8]);
    }

    #[test]
    #[cfg(windows)]
    fn registered_icon_locations_have_their_variables_filled_in() {
        // Windows keeps this value as "%SystemRoot%\\System32\\shell32.dll,0"
        let location = class_default_value(r"Unknown\DefaultIcon").unwrap();
        assert!(!location.contains('%'), "{location}");
        assert!(Path::new(&strip_shell_icon_index(&location)).is_absolute());
    }

    #[test]
    #[cfg(windows)]
    fn strip_shell_icon_index_removes_numeric_suffix() {
        assert_eq!(
            strip_shell_icon_index(r"C:\Windows\System32\cmd.exe,0"),
            r"C:\Windows\System32\cmd.exe"
        );
    }

    #[test]
    #[cfg(windows)]
    fn forward_slash_paths_are_normalized_for_shell_lookup() {
        let forward_slash_path = PathBuf::from(r"C:/Windows/System32/cmd.exe");
        assert!(get_path_icon_data_url(&forward_slash_path, 32).is_some());
    }
}
