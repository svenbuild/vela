// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use winreg::{enums::HKEY_CURRENT_USER, types::ToRegValue, RegKey};

use crate::windows_installation;
pub use vela_default_file_manager_common::snapshot_registry_roots;
use vela_default_file_manager_common::{
    registry_roots_are_valid, snapshot_is_valid, snapshot_value,
    DefaultFileManagerRegistrySnapshot, RegistryKeySnapshot, RegistryValueSnapshot,
};

const LEGACY_SNAPSHOT_FILE_NAME: &str = "default-file-manager-registry-backup.json";

fn snapshot_file_path() -> Result<PathBuf, String> {
    windows_installation::default_file_manager_data_dir()
        .map(|data_dir| {
            data_dir.join(windows_installation::DEFAULT_FILE_MANAGER_REGISTRY_SNAPSHOT_FILE_NAME)
        })
        .ok_or_else(|| {
            "Failed to resolve LOCALAPPDATA for the default file manager registry snapshot"
                .to_string()
        })
}

fn legacy_snapshot_file_path(app_handle: &tauri::AppHandle) -> Result<PathBuf, String> {
    crate::app_dirs::app_data_dir(app_handle)
        .map(|app_data_dir| app_data_dir.join(LEGACY_SNAPSHOT_FILE_NAME))
        .map_err(|error| format!("Failed to resolve app data directory: {error}"))
}

fn read_snapshot_at_path(
    path: &Path,
) -> Result<Option<DefaultFileManagerRegistrySnapshot>, String> {
    if !path.exists() {
        return Ok(None);
    }

    let data = fs::read_to_string(path).map_err(|error| {
        format!(
            "Failed to read registry snapshot \"{}\": {error}",
            path.display()
        )
    })?;
    let snapshot =
        serde_json::from_str::<DefaultFileManagerRegistrySnapshot>(&data).map_err(|error| {
            format!(
                "Failed to parse registry snapshot \"{}\": {error}",
                path.display()
            )
        })?;

    if !snapshot_is_valid(&snapshot, &windows_installation::ROOT_REGISTRY_KEYS) {
        return Err(format!(
            "Registry snapshot \"{}\" is invalid",
            path.display()
        ));
    }

    Ok(Some(snapshot))
}

pub fn read_snapshot(
    app_handle: &tauri::AppHandle,
) -> Result<Option<DefaultFileManagerRegistrySnapshot>, String> {
    let current_path = snapshot_file_path()?;
    let current_snapshot = read_snapshot_at_path(&current_path);

    match current_snapshot {
        Ok(Some(snapshot)) => return Ok(Some(snapshot)),
        Ok(None) => {}
        Err(current_error) => {
            if let Some(snapshot) = read_snapshot_at_path(&legacy_snapshot_file_path(app_handle)?)?
            {
                return Ok(Some(snapshot));
            }

            return Err(current_error);
        }
    }

    read_snapshot_at_path(&legacy_snapshot_file_path(app_handle)?)
}

pub fn write_snapshot(snapshot: &DefaultFileManagerRegistrySnapshot) -> Result<(), String> {
    if !snapshot_is_valid(snapshot, &windows_installation::ROOT_REGISTRY_KEYS) {
        return Err("Refusing to write an invalid registry snapshot".to_string());
    }

    let path = snapshot_file_path()?;
    let data = serde_json::to_string_pretty(snapshot)
        .map_err(|error| format!("Failed to serialize registry snapshot: {error}"))?;

    crate::utils::write_file_atomically(&path, data.as_bytes())
        .map_err(|error| format!("Failed to write registry snapshot: {error}"))
}

fn remove_file_if_exists(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("Failed to remove \"{}\": {error}", path.display())),
    }
}

pub fn remove_snapshot(app_handle: &tauri::AppHandle) -> Result<(), String> {
    remove_file_if_exists(&snapshot_file_path()?)?;
    remove_file_if_exists(&legacy_snapshot_file_path(app_handle)?)
}

pub fn remove_legacy_snapshot(app_handle: &tauri::AppHandle) -> Result<(), String> {
    remove_file_if_exists(&legacy_snapshot_file_path(app_handle)?)
}

pub fn current_unix_time_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

pub fn read_string_value(path: &str, name: &str) -> Result<Option<String>, String> {
    let current_user = RegKey::predef(HKEY_CURRENT_USER);
    let key = match current_user.open_subkey(path) {
        Ok(key) => key,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Failed to open registry key \"{path}\": {error}")),
    };

    match key.get_value::<String, _>(name) {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!(
            "Failed to read value \"{name}\" from registry key \"{path}\": {error}"
        )),
    }
}

pub fn snapshot_string_value(name: &str, data: &str) -> RegistryValueSnapshot {
    snapshot_value(name.to_string(), data.to_reg_value())
}

pub fn key_snapshot(
    path: String,
    existed: bool,
    values: Vec<RegistryValueSnapshot>,
    subkeys: Vec<RegistryKeySnapshot>,
) -> RegistryKeySnapshot {
    RegistryKeySnapshot {
        path,
        existed,
        values,
        subkeys,
    }
}

pub fn restore_registry_roots(snapshots: &[RegistryKeySnapshot]) -> Result<(), String> {
    if !registry_roots_are_valid(snapshots, &windows_installation::ROOT_REGISTRY_KEYS) {
        return Err("Refusing to restore invalid registry snapshot roots".to_string());
    }

    vela_default_file_manager_common::restore_registry_roots(snapshots)
}

pub fn write_shell_command(command_key: &str, command_value: &str) -> Result<(), String> {
    let current_user = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = current_user
        .create_subkey(command_key)
        .map_err(|error| format!("Failed to create registry key \"{command_key}\": {error}"))?;

    key.set_value("", &command_value).map_err(|error| {
        format!("Failed to write default value for registry key \"{command_key}\": {error}")
    })?;
    key.set_value("DelegateExecute", &"").map_err(|error| {
        format!("Failed to write DelegateExecute for registry key \"{command_key}\": {error}")
    })?;

    Ok(())
}
