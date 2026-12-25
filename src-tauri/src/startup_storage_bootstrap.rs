// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tokio::sync::OnceCell;

use crate::user_storage_files_config::user_storage_files_config;
use crate::utils::write_file_atomically;

const READY_STATUS: &str = "ready";
const MISSING_STATUS: &str = "missing";
const INVALID_STATUS: &str = "invalid";
const ERROR_STATUS: &str = "error";
const BACKUP_FILE_SUFFIX: &str = ".backup";
const DAMAGED_FILE_SUFFIX: &str = ".corrupt";
// Older builds stored the virtual locations (for example in saved tabs) under this scheme.
const LEGACY_VIRTUAL_PATH_PREFIX: &str = "\"sfm://";
const VIRTUAL_PATH_PREFIX: &str = "\"vela://";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StorageFileRecovery {
    RestoredFromBackup,
    ResetToDefaults,
}

type UserStorageFileRecoveries = [Option<StorageFileRecovery>; 3];

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupStorageFileBootstrap {
    path: String,
    status: &'static str,
    data: Option<Map<String, Value>>,
    schema_version: Option<i64>,
    error: Option<String>,
    recovery: Option<StorageFileRecovery>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupStorageBootstrapPayload {
    user_settings: StartupStorageFileBootstrap,
    workspaces: StartupStorageFileBootstrap,
    user_stats: StartupStorageFileBootstrap,
}

#[derive(Clone)]
pub struct StartupStorageBootstrapState {
    preloaded: Arc<OnceCell<StartupStorageBootstrapPayload>>,
    consumed: Arc<AtomicBool>,
    recoveries: Arc<OnceLock<UserStorageFileRecoveries>>,
}

impl Default for StartupStorageBootstrapState {
    fn default() -> Self {
        Self {
            preloaded: Arc::new(OnceCell::new()),
            consumed: Arc::new(AtomicBool::new(false)),
            recoveries: Arc::new(OnceLock::new()),
        }
    }
}

impl StartupStorageBootstrapState {
    async fn get_preloaded(&self, app_handle: tauri::AppHandle) -> StartupStorageBootstrapPayload {
        let recoveries = self.recoveries.get().copied();
        self.preloaded
            .get_or_init(|| async move {
                let mut payload = load_startup_storage_bootstrap(&app_handle);
                if let Some(recoveries) = recoveries {
                    payload.apply_recoveries(recoveries);
                }
                payload
            })
            .await
            .clone()
    }
}

fn normalize_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn build_app_user_data_dir(app_data_dir: &Path) -> std::path::PathBuf {
    app_data_dir.join(&user_storage_files_config().user_data_dir_name)
}

#[derive(Deserialize, Serialize)]
struct ProjectsFile {
    #[serde(rename = "__schemaVersion")]
    schema_version: u32,
    projects: Vec<Value>,
}

fn projects_path(app_handle: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = crate::app_dirs::app_data_dir(app_handle).map_err(|error| error.to_string())?;
    Ok(build_app_user_data_dir(&dir).join(&user_storage_files_config().file_names.projects))
}

fn read_projects(path: &Path) -> Result<Vec<Value>, String> {
    let content = match fs::read(path) {
        Ok(content) => content,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.to_string()),
    };
    let file: ProjectsFile = serde_json::from_slice(&content).map_err(|error| error.to_string())?;
    if file.schema_version != 1 {
        return Err(format!(
            "Unsupported projects schema version {}",
            file.schema_version
        ));
    }
    Ok(file.projects)
}

fn write_projects(path: &Path, expected: &[Value], projects: Vec<Value>) -> Result<(), String> {
    // Two windows can edit the same list. Check and replace it in one writer critical section.
    static WRITER: Mutex<()> = Mutex::new(());
    let _guard = WRITER.lock().map_err(|error| error.to_string())?;
    if read_projects(path)? != expected {
        return Err("The projects file changed since it was loaded".into());
    }
    let file = ProjectsFile {
        schema_version: 1,
        projects,
    };
    let content = serde_json::to_vec_pretty(&file).map_err(|error| error.to_string())?;
    write_file_atomically(path, &content)
}

#[tauri::command]
pub async fn load_projects(app_handle: tauri::AppHandle) -> Result<Vec<Value>, String> {
    read_projects(&projects_path(&app_handle)?)
}

#[tauri::command]
pub async fn save_projects(
    app_handle: tauri::AppHandle,
    expected: Vec<Value>,
    projects: Vec<Value>,
) -> Result<(), String> {
    #[cfg(windows)]
    let _write = crate::app_updater::ActiveWrite::start();
    write_projects(&projects_path(&app_handle)?, &expected, projects)
}

pub fn migrate_legacy_user_storage_filenames(app_handle: &tauri::AppHandle) {
    let Ok(app_data_dir) = crate::app_dirs::app_data_dir(app_handle) else {
        return;
    };

    migrate_legacy_user_storage_files_in_user_data_dir(&build_app_user_data_dir(&app_data_dir));
}

fn migrate_legacy_user_storage_files_in_user_data_dir(app_user_data_dir: &Path) {
    let config = user_storage_files_config();
    let legacy_pairs = [(
        config.legacy_file_names.workspaces.as_str(),
        config.file_names.workspaces.as_str(),
    )];

    for (legacy_name, new_name) in legacy_pairs {
        let legacy_path = app_user_data_dir.join(legacy_name);
        let new_path = app_user_data_dir.join(new_name);

        if new_path.exists() && legacy_path.exists() {
            log::warn!(
                "Both legacy and new storage files exist: '{}' and '{}'. Using '{}'.",
                legacy_path.display(),
                new_path.display(),
                new_path.display(),
            );
            continue;
        }

        if legacy_path.exists() {
            if let Err(rename_error) = fs::rename(&legacy_path, &new_path) {
                log::error!(
                    "Failed to rename legacy storage file '{}' to '{}': {}",
                    legacy_path.display(),
                    new_path.display(),
                    rename_error,
                );
            }
        }
    }
}

/// Runs after `recover_user_storage_files`, so a file restored from its backup is migrated too.
pub fn migrate_legacy_virtual_paths(app_handle: &tauri::AppHandle) {
    let Ok(app_data_dir) = crate::app_dirs::app_data_dir(app_handle) else {
        return;
    };

    for path in user_storage_file_paths(&build_app_user_data_dir(&app_data_dir)) {
        migrate_legacy_virtual_paths_in_file(&path);
    }
}

fn migrate_legacy_virtual_paths_in_file(path: &Path) {
    let Ok(content) = fs::read_to_string(path) else {
        return;
    };

    if !content.contains(LEGACY_VIRTUAL_PATH_PREFIX) {
        return;
    }

    let migrated = content.replace(LEGACY_VIRTUAL_PATH_PREFIX, VIRTUAL_PATH_PREFIX);

    if let Err(error) = write_file_atomically(path, migrated.as_bytes()) {
        log::error!(
            "Failed to migrate virtual paths in '{}': {}",
            path.display(),
            error
        );
    }
}

fn load_storage_file(path: &Path, schema_version_key: Option<&str>) -> StartupStorageFileBootstrap {
    let normalized_path = normalize_path(path);
    let content = match fs::read_to_string(path) {
        Ok(content) => content,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return StartupStorageFileBootstrap {
                path: normalized_path,
                status: MISSING_STATUS,
                data: None,
                schema_version: None,
                error: None,
                recovery: None,
            };
        }
        Err(error) => {
            return StartupStorageFileBootstrap {
                path: normalized_path,
                status: ERROR_STATUS,
                data: None,
                schema_version: None,
                error: Some(error.to_string()),
                recovery: None,
            };
        }
    };

    let value: Value = match serde_json::from_str(&content) {
        Ok(value) => value,
        Err(error) => {
            return StartupStorageFileBootstrap {
                path: normalized_path,
                status: INVALID_STATUS,
                data: None,
                schema_version: None,
                error: Some(error.to_string()),
                recovery: None,
            };
        }
    };

    let data = match value {
        Value::Object(object) => object,
        _ => {
            return StartupStorageFileBootstrap {
                path: normalized_path,
                status: INVALID_STATUS,
                data: None,
                schema_version: None,
                error: Some("Expected a JSON object".to_string()),
                recovery: None,
            };
        }
    };

    let schema_version = schema_version_key
        .and_then(|key| data.get(key))
        .and_then(Value::as_i64);

    StartupStorageFileBootstrap {
        path: normalized_path,
        status: READY_STATUS,
        data: Some(data),
        schema_version,
        error: None,
        recovery: None,
    }
}

fn build_error_payload(error: String) -> StartupStorageBootstrapPayload {
    let empty_path = String::new();
    let file_error = Some(error);

    StartupStorageBootstrapPayload {
        user_settings: StartupStorageFileBootstrap {
            path: empty_path.clone(),
            status: ERROR_STATUS,
            data: None,
            schema_version: None,
            error: file_error.clone(),
            recovery: None,
        },
        workspaces: StartupStorageFileBootstrap {
            path: empty_path.clone(),
            status: ERROR_STATUS,
            data: None,
            schema_version: None,
            error: file_error.clone(),
            recovery: None,
        },
        user_stats: StartupStorageFileBootstrap {
            path: empty_path,
            status: ERROR_STATUS,
            data: None,
            schema_version: None,
            error: file_error,
            recovery: None,
        },
    }
}

impl StartupStorageBootstrapPayload {
    fn apply_recoveries(&mut self, recoveries: UserStorageFileRecoveries) {
        let [user_settings, workspaces, user_stats] = recoveries;
        self.user_settings.recovery = user_settings;
        self.workspaces.recovery = workspaces;
        self.user_stats.recovery = user_stats;
    }
}

fn user_storage_file_paths(app_user_data_dir: &Path) -> [PathBuf; 3] {
    let file_names = &user_storage_files_config().file_names;

    [
        &file_names.user_settings,
        &file_names.workspaces,
        &file_names.user_stats,
    ]
    .map(|file_name| app_user_data_dir.join(file_name))
}

fn load_startup_storage_bootstrap(app_handle: &tauri::AppHandle) -> StartupStorageBootstrapPayload {
    let app_data_dir = match crate::app_dirs::app_data_dir(app_handle) {
        Ok(path) => path,
        Err(error) => {
            return build_error_payload(format!("Failed to resolve app data dir: {}", error));
        }
    };

    let [user_settings_path, workspaces_path, user_stats_path] =
        user_storage_file_paths(&build_app_user_data_dir(&app_data_dir));

    StartupStorageBootstrapPayload {
        user_settings: load_storage_file(&user_settings_path, Some("__schemaVersion")),
        workspaces: load_storage_file(&workspaces_path, Some("__schemaVersion")),
        user_stats: load_storage_file(&user_stats_path, None),
    }
}

fn path_with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut file_name = path.file_name().unwrap_or_default().to_os_string();
    file_name.push(suffix);
    path.with_file_name(file_name)
}

fn is_valid_storage_content(content: &[u8]) -> bool {
    matches!(
        serde_json::from_slice::<Value>(content),
        Ok(Value::Object(_))
    )
}

fn restore_storage_file_from_backup(path: &Path, backup_path: &Path) -> bool {
    let Ok(backup_content) = fs::read(backup_path) else {
        return false;
    };

    if !is_valid_storage_content(&backup_content) {
        return false;
    }

    match write_file_atomically(path, &backup_content) {
        Ok(()) => true,
        Err(error) => {
            log::error!(
                "Failed to restore storage file '{}' from backup: {}",
                path.display(),
                error
            );
            false
        }
    }
}

/// The store plugin writes files in place and replaces a file it cannot parse with defaults,
/// so a crash mid-write loses everything. Back up each file that loads, restore one that does not.
fn recover_storage_file(path: &Path) -> Option<StorageFileRecovery> {
    let content = match fs::read(path) {
        Ok(content) => content,
        Err(error) => {
            if error.kind() != ErrorKind::NotFound {
                log::warn!(
                    "Failed to read storage file '{}': {}",
                    path.display(),
                    error
                );
            }
            return None;
        }
    };
    let backup_path = path_with_suffix(path, BACKUP_FILE_SUFFIX);

    if is_valid_storage_content(&content) {
        if let Err(error) = write_file_atomically(&backup_path, &content) {
            log::warn!(
                "Failed to back up storage file '{}': {}",
                path.display(),
                error
            );
        }
        return None;
    }

    if let Err(error) = fs::rename(path, path_with_suffix(path, DAMAGED_FILE_SUFFIX)) {
        log::error!(
            "Failed to move damaged storage file '{}' aside: {}",
            path.display(),
            error
        );
        return Some(StorageFileRecovery::ResetToDefaults);
    }

    if restore_storage_file_from_backup(path, &backup_path) {
        log::warn!(
            "Storage file '{}' was damaged and was restored from its backup",
            path.display()
        );
        Some(StorageFileRecovery::RestoredFromBackup)
    } else {
        log::warn!(
            "Storage file '{}' was damaged and had no usable backup, so it was reset",
            path.display()
        );
        Some(StorageFileRecovery::ResetToDefaults)
    }
}

pub fn recover_user_storage_files(
    app_handle: &tauri::AppHandle,
    state: &StartupStorageBootstrapState,
) {
    let Ok(app_data_dir) = crate::app_dirs::app_data_dir(app_handle) else {
        return;
    };

    let recoveries = user_storage_file_paths(&build_app_user_data_dir(&app_data_dir))
        .map(|path| recover_storage_file(&path));
    let _ = state.recoveries.set(recoveries);
}

pub fn start_preload(app_handle: tauri::AppHandle, state: StartupStorageBootstrapState) {
    tauri::async_runtime::spawn(async move {
        let _ = state.get_preloaded(app_handle).await;
    });
}

#[tauri::command]
pub async fn get_startup_storage_bootstrap(
    app_handle: tauri::AppHandle,
    state: tauri::State<'_, StartupStorageBootstrapState>,
) -> Result<StartupStorageBootstrapPayload, String> {
    let was_consumed = state.consumed.swap(true, Ordering::SeqCst);

    if was_consumed {
        return Ok(load_startup_storage_bootstrap(&app_handle));
    }

    Ok(state.inner().clone().get_preloaded(app_handle).await)
}

#[cfg(test)]
mod tests {
    use super::{
        build_error_payload, load_storage_file, migrate_legacy_user_storage_files_in_user_data_dir,
        migrate_legacy_virtual_paths_in_file, normalize_path, read_projects, recover_storage_file,
        write_projects, StartupStorageFileBootstrap, StorageFileRecovery, MISSING_STATUS,
        READY_STATUS,
    };
    use crate::user_storage_files_config::user_storage_files_config;
    use serde_json::Value;
    use std::fs;

    #[test]
    fn projects_missing_file_loads_empty_and_saves_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("user-data/projects.json");
        assert!(read_projects(&path).unwrap().is_empty());
        assert!(!path.exists());

        let projects = vec![serde_json::json!({"id": "first"})];
        write_projects(&path, &[], projects.clone()).unwrap();
        assert_eq!(read_projects(&path).unwrap(), projects);
        assert!(write_projects(&path, &[], vec![]).is_err());
        assert_eq!(read_projects(&path).unwrap(), projects);
        write_projects(&path, &projects, vec![]).unwrap();
        assert!(read_projects(&path).unwrap().is_empty());
    }

    #[test]
    fn projects_rejects_invalid_files_and_preserves_original_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("projects.json");
        for invalid in [
            "",
            "{",
            "[]",
            r#"{"__schemaVersion":1}"#,
            r#"{"__schemaVersion":1,"projects":null}"#,
            r#"{"__schemaVersion":2,"projects":[]}"#,
        ] {
            fs::write(&path, invalid).unwrap();
            assert!(read_projects(&path).is_err());
            assert!(write_projects(&path, &[], vec![]).is_err());
            assert_eq!(fs::read(&path).unwrap(), invalid.as_bytes());
        }
        assert!(read_projects(dir.path()).is_err());
        assert!(write_projects(dir.path(), &[], vec![]).is_err());
    }

    #[test]
    fn files_that_cannot_be_loaded_carry_only_path_status_and_error() {
        let dir = tempfile::tempdir().unwrap();
        let expected = |path: &str, status: &str, error: Value| {
            serde_json::json!({
                "path": path,
                "status": status,
                "data": null,
                "schemaVersion": null,
                "error": error,
                "recovery": null,
            })
        };
        fs::write(dir.path().join("broken"), "{").unwrap();
        fs::write(dir.path().join("list"), r#"[{"__schemaVersion":1}]"#).unwrap();
        fs::create_dir(dir.path().join("folder")).unwrap();
        let folder_error = fs::read_to_string(dir.path().join("folder")).unwrap_err();
        for (name, status, error) in [
            ("gone", "missing", Value::Null),
            ("folder", "error", folder_error.to_string().into()),
            (
                "broken",
                "invalid",
                "EOF while parsing an object at line 1 column 1".into(),
            ),
            ("list", "invalid", "Expected a JSON object".into()),
        ] {
            let path = dir.path().join(name);
            let file = load_storage_file(&path, Some("__schemaVersion"));
            assert_eq!(
                serde_json::to_value(file).unwrap(),
                expected(&normalize_path(&path), status, error)
            );
        }

        let failed = expected("", "error", "no folder".into());
        assert_eq!(
            serde_json::to_value(build_error_payload("no folder".to_string())).unwrap(),
            serde_json::json!({"userSettings": failed, "workspaces": failed, "userStats": failed})
        );
    }

    #[test]
    fn returns_ready_status_and_schema_version_for_valid_storage_file() {
        let temp_dir = tempfile::tempdir().unwrap();
        let file_path = temp_dir
            .path()
            .join(&user_storage_files_config().file_names.user_settings);
        fs::write(
            &file_path,
            r#"{"__schemaVersion":7,"theme":"dark","nested":{"enabled":true}}"#,
        )
        .unwrap();

        let file = load_storage_file(&file_path, Some("__schemaVersion"));

        assert_eq!(file.status, READY_STATUS);
        assert_eq!(file.schema_version, Some(7));
        assert_eq!(
            file.data
                .as_ref()
                .and_then(|data| data.get("theme"))
                .and_then(Value::as_str),
            Some("dark")
        );
    }

    #[test]
    fn returns_invalid_status_for_invalid_json() {
        let temp_dir = tempfile::tempdir().unwrap();
        let file_path = temp_dir.path().join("invalid.json");
        fs::write(&file_path, "{invalid").unwrap();

        let file = load_storage_file(&file_path, None);

        assert_invalid_file(file);
    }

    #[test]
    fn backs_up_storage_file_that_loads() {
        let temp_dir = tempfile::tempdir().unwrap();
        let file_path = temp_dir.path().join("user-settings.json");
        fs::write(&file_path, r#"{"theme":"dark"}"#).unwrap();

        assert_eq!(recover_storage_file(&file_path), None);
        assert_eq!(
            fs::read_to_string(temp_dir.path().join("user-settings.json.backup")).unwrap(),
            r#"{"theme":"dark"}"#
        );
    }

    #[test]
    fn restores_truncated_storage_file_from_backup() {
        let temp_dir = tempfile::tempdir().unwrap();
        let file_path = temp_dir.path().join("user-settings.json");
        fs::write(&file_path, r#"{"theme":"da"#).unwrap();
        fs::write(
            temp_dir.path().join("user-settings.json.backup"),
            r#"{"theme":"dark"}"#,
        )
        .unwrap();

        assert_eq!(
            recover_storage_file(&file_path),
            Some(StorageFileRecovery::RestoredFromBackup)
        );
        assert_eq!(
            fs::read_to_string(&file_path).unwrap(),
            r#"{"theme":"dark"}"#
        );
        assert_eq!(
            fs::read_to_string(temp_dir.path().join("user-settings.json.corrupt")).unwrap(),
            r#"{"theme":"da"#
        );
        assert_eq!(load_storage_file(&file_path, None).status, READY_STATUS);
    }

    #[test]
    fn resets_empty_storage_file_without_backup_and_keeps_damaged_copy() {
        let temp_dir = tempfile::tempdir().unwrap();
        let file_path = temp_dir.path().join("workspaces.json");
        fs::write(&file_path, "").unwrap();

        assert_eq!(
            recover_storage_file(&file_path),
            Some(StorageFileRecovery::ResetToDefaults)
        );
        assert!(!file_path.exists());
        assert!(temp_dir.path().join("workspaces.json.corrupt").exists());
        assert_eq!(load_storage_file(&file_path, None).status, MISSING_STATUS);
    }

    #[test]
    fn does_not_restore_from_damaged_backup() {
        let temp_dir = tempfile::tempdir().unwrap();
        let file_path = temp_dir.path().join("workspaces.json");
        fs::write(&file_path, "[1,").unwrap();
        fs::write(temp_dir.path().join("workspaces.json.backup"), "[]").unwrap();

        assert_eq!(
            recover_storage_file(&file_path),
            Some(StorageFileRecovery::ResetToDefaults)
        );
        assert!(!file_path.exists());
    }

    fn assert_invalid_file(file: StartupStorageFileBootstrap) {
        assert_eq!(file.status, "invalid");
        assert!(file.data.is_none());
        assert!(file.error.is_some());
    }

    #[test]
    fn renames_legacy_workspace_file_when_new_name_absent() {
        let temp_dir = tempfile::tempdir().unwrap();
        let config = user_storage_files_config();
        fs::write(
            temp_dir.path().join(&config.legacy_file_names.workspaces),
            r#"{"__schemaVersion":1}"#,
        )
        .unwrap();

        migrate_legacy_user_storage_files_in_user_data_dir(temp_dir.path());

        assert!(temp_dir.path().join(&config.file_names.workspaces).exists());
        assert!(!temp_dir
            .path()
            .join(&config.legacy_file_names.workspaces)
            .exists());
    }

    #[test]
    fn skips_rename_when_target_user_storage_file_already_exists() {
        let temp_dir = tempfile::tempdir().unwrap();
        let config = user_storage_files_config();
        fs::write(
            temp_dir.path().join(&config.legacy_file_names.workspaces),
            r#"{"__schemaVersion":1}"#,
        )
        .unwrap();
        fs::write(
            temp_dir.path().join(&config.file_names.workspaces),
            r#"{"__schemaVersion":2}"#,
        )
        .unwrap();

        migrate_legacy_user_storage_files_in_user_data_dir(temp_dir.path());

        assert_eq!(
            fs::read_to_string(temp_dir.path().join(&config.file_names.workspaces)).unwrap(),
            r#"{"__schemaVersion":2}"#
        );
        assert!(temp_dir
            .path()
            .join(&config.legacy_file_names.workspaces)
            .exists());
    }

    #[test]
    fn migrates_legacy_virtual_paths_in_storage_file() {
        let temp_dir = tempfile::tempdir().unwrap();
        let workspaces_path = temp_dir.path().join("workspaces.json");
        fs::write(
            &workspaces_path,
            r#"{"tabs":[{"path":"sfm://locations"},{"path":"/home/sfm://x"}],"sfm://network":1}"#,
        )
        .unwrap();

        migrate_legacy_virtual_paths_in_file(&workspaces_path);

        assert_eq!(
            fs::read_to_string(&workspaces_path).unwrap(),
            r#"{"tabs":[{"path":"vela://locations"},{"path":"/home/sfm://x"}],"vela://network":1}"#
        );
    }
}
