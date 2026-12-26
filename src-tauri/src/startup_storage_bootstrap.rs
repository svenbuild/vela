// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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
const PENDING_RESTORE_SUFFIX: &str = ".restore-pending";
const REPLACED_FILE_SUFFIX: &str = ".replaced-";
const REPLACED_FILES_KEPT: usize = 3;
const READ_RETRY_LIMIT: Duration = Duration::from_millis(400);
const RETRY_INTERVAL: Duration = Duration::from_millis(50);
const CHANGE_ATTEMPTS: u32 = 4;
const SCHEMA_VERSION_KEY: &str = "__schemaVersion";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StorageFileRecovery {
    RestoredFromBackup,
    ResetToDefaults,
}

/// What the start found out about one file. It holds for the whole session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct StorageFileVerdict {
    recovery: Option<StorageFileRecovery>,
    has_values: bool,
    /// Saving could destroy data, so the frontend gets the status `error` and never saves it.
    is_blocked: bool,
}

impl StorageFileVerdict {
    const BLOCKED: Self = Self {
        recovery: None,
        has_values: false,
        is_blocked: true,
    };
    const RESTORED: Self = Self {
        recovery: Some(StorageFileRecovery::RestoredFromBackup),
        has_values: true,
        is_blocked: false,
    };
    const RESET: Self = Self {
        recovery: Some(StorageFileRecovery::ResetToDefaults),
        has_values: false,
        is_blocked: false,
    };

    fn kept(file: &StoredFile) -> Self {
        Self {
            recovery: None,
            has_values: matches!(file, StoredFile::Good(_)),
            is_blocked: false,
        }
    }

    /// Without a marker the next start would take the defaults of this session for good data.
    fn blocked_without(self, is_marked: bool) -> Self {
        Self {
            is_blocked: !is_marked,
            ..self
        }
    }
}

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

impl StartupStorageFileBootstrap {
    fn without_data(path: String, status: &'static str, error: Option<String>) -> Self {
        Self {
            path,
            status,
            data: None,
            schema_version: None,
            error,
            recovery: None,
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupStorageBootstrapPayload {
    user_settings: StartupStorageFileBootstrap,
    workspaces: StartupStorageFileBootstrap,
    user_stats: StartupStorageFileBootstrap,
    /// Without its data, which the stats load themselves later: `ready` says that there is some.
    lifetime_stats: StartupStorageFileBootstrap,
}

#[derive(Clone)]
pub struct StartupStorageBootstrapState {
    preloaded: Arc<OnceCell<StartupStorageBootstrapPayload>>,
    consumed: Arc<AtomicBool>,
    verdicts: Arc<OnceLock<[StorageFileVerdict; 4]>>,
    /// Files that failed to load once, so a later read does not allow to save them after all.
    unreadable: Arc<[AtomicBool; 4]>,
}

impl Default for StartupStorageBootstrapState {
    fn default() -> Self {
        Self {
            preloaded: Arc::new(OnceCell::new()),
            consumed: Arc::new(AtomicBool::new(false)),
            verdicts: Arc::new(OnceLock::new()),
            unreadable: Arc::default(),
        }
    }
}

impl StartupStorageBootstrapState {
    async fn get_preloaded(&self, app_handle: tauri::AppHandle) -> StartupStorageBootstrapPayload {
        self.preloaded
            .get_or_init(|| async move {
                let mut payload = self.load(&app_handle);
                if let Some(verdicts) = self.verdicts.get() {
                    for (file, verdict) in payload.files_mut().into_iter().zip(verdicts) {
                        file.recovery = verdict.recovery;
                    }
                }
                payload
            })
            .await
            .clone()
    }

    /// Every window and every reload gets the same answer whether a file may be saved.
    fn load(&self, app_handle: &tauri::AppHandle) -> StartupStorageBootstrapPayload {
        match crate::app_dirs::app_data_dir(app_handle) {
            Ok(app_data_dir) => self.load_from(&build_app_user_data_dir(&app_data_dir)),
            Err(error) => build_error_payload(format!("Failed to resolve app data dir: {}", error)),
        }
    }

    fn load_from(&self, app_user_data_dir: &Path) -> StartupStorageBootstrapPayload {
        let mut payload = load_startup_storage_bootstrap(app_user_data_dir);

        for (index, file) in payload.files_mut().into_iter().enumerate() {
            let verdict = self.verdicts.get().map(|verdicts| verdicts[index]);
            if file.status == ERROR_STATUS || verdict.is_some_and(|verdict| verdict.is_blocked) {
                self.unreadable[index].store(true, Ordering::SeqCst);
            }
            if self.unreadable[index].load(Ordering::SeqCst) {
                *file = StartupStorageFileBootstrap::without_data(
                    std::mem::take(&mut file.path),
                    ERROR_STATUS,
                    Some(
                        file.error
                            .take()
                            .unwrap_or_else(|| "Not readable at the start".into()),
                    ),
                );
            }
        }

        if self
            .verdicts
            .get()
            .is_some_and(|verdicts| verdicts[3].has_values)
            && payload.lifetime_stats.status == MISSING_STATUS
        {
            payload.lifetime_stats.status = READY_STATUS;
        }
        payload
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

fn load_storage_file(
    path: &Path,
    schema_version_key: Option<&str>,
    retry_until: Instant,
) -> StartupStorageFileBootstrap {
    let normalized_path = normalize_path(path);
    let content = match read_with_retry(path, retry_until) {
        Ok(content) => content,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return StartupStorageFileBootstrap::without_data(
                normalized_path,
                MISSING_STATUS,
                None,
            );
        }
        Err(error) => {
            return StartupStorageFileBootstrap::without_data(
                normalized_path,
                ERROR_STATUS,
                Some(error.to_string()),
            );
        }
    };

    let value: Value = match serde_json::from_slice(&content) {
        Ok(value) => value,
        Err(error) => {
            return StartupStorageFileBootstrap::without_data(
                normalized_path,
                INVALID_STATUS,
                Some(error.to_string()),
            );
        }
    };

    let data = match value {
        Value::Object(object) => object,
        _ => {
            return StartupStorageFileBootstrap::without_data(
                normalized_path,
                INVALID_STATUS,
                Some("Expected a JSON object".to_string()),
            );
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
    let file = StartupStorageFileBootstrap::without_data(String::new(), ERROR_STATUS, Some(error));

    StartupStorageBootstrapPayload {
        user_settings: file.clone(),
        workspaces: file.clone(),
        user_stats: file.clone(),
        lifetime_stats: file,
    }
}

impl StartupStorageBootstrapPayload {
    /// In the order of `user_storage_file_paths`.
    fn files_mut(&mut self) -> [&mut StartupStorageFileBootstrap; 4] {
        [
            &mut self.user_settings,
            &mut self.workspaces,
            &mut self.user_stats,
            &mut self.lifetime_stats,
        ]
    }
}

fn user_storage_file_paths(app_user_data_dir: &Path) -> [PathBuf; 4] {
    let file_names = &user_storage_files_config().file_names;

    [
        &file_names.user_settings,
        &file_names.workspaces,
        &file_names.user_stats,
        &file_names.lifetime_stats,
    ]
    .map(|file_name| app_user_data_dir.join(file_name))
}

fn load_startup_storage_bootstrap(app_user_data_dir: &Path) -> StartupStorageBootstrapPayload {
    let [user_settings_path, workspaces_path, user_stats_path, lifetime_stats_path] =
        user_storage_file_paths(app_user_data_dir);
    let retry_until = Instant::now() + READ_RETRY_LIMIT;

    StartupStorageBootstrapPayload {
        user_settings: load_storage_file(
            &user_settings_path,
            Some(SCHEMA_VERSION_KEY),
            retry_until,
        ),
        workspaces: load_storage_file(&workspaces_path, Some(SCHEMA_VERSION_KEY), retry_until),
        user_stats: load_storage_file(&user_stats_path, None, retry_until),
        lifetime_stats: StartupStorageFileBootstrap::without_data(
            normalize_path(&lifetime_stats_path),
            MISSING_STATUS,
            None,
        ),
    }
}

fn path_with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut file_name = path.file_name().unwrap_or_default().to_os_string();
    file_name.push(suffix);
    path.with_file_name(file_name)
}

enum StoredFile {
    Missing,
    /// It is there but could not be read, which says nothing about its content.
    Unreadable,
    Damaged,
    /// Nothing but the schema version.
    Empty(Vec<u8>),
    Good(Vec<u8>),
}

/// Reads again until `retry_until`, a virus scanner or a network folder can block a file briefly.
fn read_with_retry(path: &Path, retry_until: Instant) -> std::io::Result<Vec<u8>> {
    loop {
        match fs::read(path) {
            Err(error)
                if error.kind() != ErrorKind::NotFound
                    && Instant::now() < retry_until
                    && !path.is_dir() =>
            {
                std::thread::sleep(RETRY_INTERVAL)
            }
            result => return result,
        }
    }
}

fn read_stored_file(path: &Path, retry_until: Instant) -> StoredFile {
    let content = match read_with_retry(path, retry_until) {
        Ok(content) => content,
        Err(error) if error.kind() == ErrorKind::NotFound => return StoredFile::Missing,
        Err(_) if path.is_dir() => return StoredFile::Damaged,
        Err(error) => {
            log::error!(
                "Failed to read storage file '{}', so it stays as it is: {}",
                path.display(),
                error
            );
            return StoredFile::Unreadable;
        }
    };

    match serde_json::from_slice::<Map<String, Value>>(&content) {
        Ok(values) if values.keys().all(|key| key == SCHEMA_VERSION_KEY) => {
            StoredFile::Empty(content)
        }
        Ok(_) => StoredFile::Good(content),
        Err(_) => StoredFile::Damaged,
    }
}

/// A virus scanner can block a file briefly.
fn try_a_few_times(change: impl Fn() -> std::io::Result<()>) -> std::io::Result<()> {
    for _ in 1..CHANGE_ATTEMPTS {
        if change().is_ok() {
            return Ok(());
        }
        std::thread::sleep(RETRY_INTERVAL);
    }
    change()
}

/// Renames the backup, which also works on a full disk. A backup that is gone also tells a later
/// start that this restore is done, in case its marker cannot be removed.
fn restore_backup(path: &Path, backup_path: &Path) -> bool {
    let restored = try_a_few_times(|| fs::rename(backup_path, path));

    if let Err(error) = &restored {
        log::error!(
            "Failed to restore storage file '{}' from backup: {}",
            path.display(),
            error
        );
    }
    restored.is_ok()
}

fn move_file(path: &Path, target: &Path) -> bool {
    let moved = fs::rename(path, target);

    if let Err(error) = &moved {
        log::error!(
            "Failed to move storage file '{}' to '{}': {}",
            path.display(),
            target.display(),
            error
        );
    }
    moved.is_ok()
}

fn move_damaged_file_aside(path: &Path) -> bool {
    move_file(path, &path_with_suffix(path, DAMAGED_FILE_SUFFIX))
}

/// UTC, for example `2026-12-26-001530123`.
fn format_timestamp(since_epoch: Duration) -> String {
    let seconds = since_epoch.as_secs();
    let mut day = seconds / 86_400;
    let mut year = 1970;
    let is_leap_year = |year: u64| year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    while day >= 365 + u64::from(is_leap_year(year)) {
        day -= 365 + u64::from(is_leap_year(year));
        year += 1;
    }
    let february = 28 + u64::from(is_leap_year(year));
    let mut month = 1;
    for days in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30] {
        if day < days {
            break;
        }
        day -= days;
        month += 1;
    }
    format!(
        "{year}-{month:02}-{:02}-{:02}{:02}{:02}{:03}",
        day + 1,
        seconds / 3600 % 24,
        seconds / 60 % 60,
        seconds % 60,
        since_epoch.subsec_millis()
    )
}

fn replaced_file_path(path: &Path) -> PathBuf {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    path_with_suffix(
        path,
        &format!("{REPLACED_FILE_SUFFIX}{}", format_timestamp(now)),
    )
}

fn remove_oldest_replaced_files(path: &Path) {
    let prefix = path_with_suffix(path, REPLACED_FILE_SUFFIX);
    let (Some(folder), Some(prefix)) = (path.parent(), prefix.file_name()) else {
        return;
    };
    let mut replaced: Vec<PathBuf> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(&*prefix.to_string_lossy())
        })
        .map(|entry| entry.path())
        .collect();
    replaced.sort();
    for old in replaced.iter().rev().skip(REPLACED_FILES_KEPT) {
        let _ = fs::remove_file(old);
    }
}

fn mark_restore_pending(pending_path: &Path) -> bool {
    let marked = fs::write(pending_path, b"");

    if let Err(error) = &marked {
        log::error!("Failed to write '{}': {}", pending_path.display(), error);
    }
    marked.is_ok()
}

fn clear_restore_pending(pending_path: &Path) -> bool {
    let cleared = try_a_few_times(|| match fs::remove_file(pending_path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        result => result,
    });

    if let Err(error) = &cleared {
        log::error!("Failed to remove '{}': {}", pending_path.display(), error);
    }
    cleared.is_ok()
}

fn write_backup(path: &Path, backup_path: &Path, content: &[u8]) {
    if let Err(error) = write_file_atomically(backup_path, content) {
        log::warn!(
            "Failed to back up storage file '{}': {}",
            path.display(),
            error
        );
    }
}

/// The changes on the disk that tests let fail, or stop after.
struct RecoverySteps<'a> {
    mark: &'a dyn Fn(&Path) -> bool,
    clear: &'a dyn Fn(&Path) -> bool,
    restore: &'a dyn Fn(&Path, &Path) -> bool,
    after_step: &'a dyn Fn(),
}

const RECOVERY_STEPS: RecoverySteps = RecoverySteps {
    mark: &mark_restore_pending,
    clear: &clear_restore_pending,
    restore: &restore_backup,
    after_step: &|| {},
};

/// The store plugin writes files in place and replaces a file it cannot parse with defaults,
/// so a crash or a full disk mid-write loses everything. Back up each file that loads, restore one
/// that does not. While a restore is not done, a marker file says that the file next to it may be
/// made from defaults: it never replaces the backup, and the next start restores again.
fn recover_storage_file(
    path: &Path,
    retry_until: Instant,
    steps: &RecoverySteps,
) -> StorageFileVerdict {
    let backup_path = path_with_suffix(path, BACKUP_FILE_SUFFIX);
    let pending_path = path_with_suffix(path, PENDING_RESTORE_SUFFIX);
    let file = read_stored_file(path, retry_until);

    if matches!(file, StoredFile::Unreadable) {
        return StorageFileVerdict::BLOCKED;
    }

    let backup = read_stored_file(&backup_path, retry_until);
    let is_restore_pending = pending_path.exists();

    if matches!(backup, StoredFile::Unreadable) {
        if matches!(file, StoredFile::Good(_)) {
            return StorageFileVerdict::kept(&file);
        }
        let is_marked = is_restore_pending || (steps.mark)(&pending_path);
        (steps.after_step)();
        if matches!(file, StoredFile::Empty(_)) {
            return StorageFileVerdict::kept(&file).blocked_without(is_marked);
        }
        if matches!(file, StoredFile::Damaged) {
            move_damaged_file_aside(path);
            (steps.after_step)();
        }
        return StorageFileVerdict::RESET.blocked_without(is_marked);
    }

    if let StoredFile::Good(backup) = &backup {
        if is_restore_pending || !matches!(file, StoredFile::Good(_)) {
            let is_marked = is_restore_pending || (steps.mark)(&pending_path);
            (steps.after_step)();
            return restore_storage_file(path, &file, backup, is_marked, steps);
        }
    }

    // The backup holds nothing to wait for. A new one is only made without the marker, together
    // they would undo later changes.
    let may_back_up = !is_restore_pending || (steps.clear)(&pending_path);
    (steps.after_step)();

    let is_backup_damaged = matches!(backup, StoredFile::Damaged);
    if is_backup_damaged && !matches!(file, StoredFile::Good(_)) {
        move_damaged_file_aside(&backup_path);
        (steps.after_step)();
    }

    match &file {
        StoredFile::Good(content) | StoredFile::Empty(content) => {
            let is_backed_up = matches!(
                &backup,
                StoredFile::Good(backup) | StoredFile::Empty(backup) if backup == content
            );
            if may_back_up && !is_backed_up {
                write_backup(path, &backup_path, content);
                (steps.after_step)();
            }
            StorageFileVerdict::kept(&file)
        }
        StoredFile::Missing if !is_backup_damaged => StorageFileVerdict::kept(&file),
        _ => {
            if matches!(file, StoredFile::Damaged) {
                move_damaged_file_aside(path);
                (steps.after_step)();
            }
            log::warn!(
                "Storage file '{}' was damaged and had no usable backup, so it was reset",
                path.display()
            );
            StorageFileVerdict::RESET
        }
    }
}

fn restore_storage_file(
    path: &Path,
    file: &StoredFile,
    backup: &[u8],
    is_marked: bool,
    steps: &RecoverySteps,
) -> StorageFileVerdict {
    let backup_path = path_with_suffix(path, BACKUP_FILE_SUFFIX);
    // Made after a restore that failed, so the user may have worked with it.
    let newer_file = matches!(file, StoredFile::Good(_)).then(|| replaced_file_path(path));

    if let Some(newer_file) = &newer_file {
        if !move_file(path, newer_file) {
            return StorageFileVerdict::kept(file);
        }
    } else if !matches!(file, StoredFile::Missing) {
        move_damaged_file_aside(path);
    }
    (steps.after_step)();

    if (steps.restore)(path, &backup_path) {
        (steps.after_step)();
        if (steps.clear)(&path_with_suffix(path, PENDING_RESTORE_SUFFIX)) {
            (steps.after_step)();
            write_backup(path, &backup_path, backup);
            remove_oldest_replaced_files(path);
        }
        (steps.after_step)();
        log::warn!(
            "Storage file '{}' was damaged or missing and was restored from its backup",
            path.display()
        );
        return StorageFileVerdict::RESTORED;
    }

    if let Some(newer_file) = &newer_file {
        if move_file(newer_file, path) {
            (steps.after_step)();
            return StorageFileVerdict::kept(file);
        }
    }
    StorageFileVerdict::RESET.blocked_without(is_marked)
}

pub fn recover_user_storage_files(
    app_handle: &tauri::AppHandle,
    state: &StartupStorageBootstrapState,
) {
    let Ok(app_data_dir) = crate::app_dirs::app_data_dir(app_handle) else {
        return;
    };

    // Shared by all files, so the start is held up for this long at most.
    let retry_until = Instant::now() + READ_RETRY_LIMIT;
    let verdicts = user_storage_file_paths(&build_app_user_data_dir(&app_data_dir))
        .map(|path| recover_storage_file(&path, retry_until, &RECOVERY_STEPS));
    let _ = state.verdicts.set(verdicts);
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
        return Ok(state.load(&app_handle));
    }

    Ok(state.inner().clone().get_preloaded(app_handle).await)
}

#[cfg(test)]
mod tests {
    use super::{
        build_error_payload, format_timestamp, load_storage_file, normalize_path, path_with_suffix,
        read_projects, recover_storage_file, restore_backup, user_storage_file_paths,
        write_projects, RecoverySteps, StartupStorageBootstrapState, StartupStorageFileBootstrap,
        StorageFileRecovery, StorageFileVerdict, ERROR_STATUS, MISSING_STATUS, READY_STATUS,
        RECOVERY_STEPS,
    };
    use crate::user_storage_files_config::user_storage_files_config;
    #[cfg(target_os = "linux")]
    use crate::utils::write_file_atomically;
    use serde_json::Value;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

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
            let file = load_storage_file(&path, Some("__schemaVersion"), Instant::now());
            assert_eq!(
                serde_json::to_value(file).unwrap(),
                expected(&normalize_path(&path), status, error)
            );
        }

        let failed = expected("", "error", "no folder".into());
        assert_eq!(
            serde_json::to_value(build_error_payload("no folder".to_string())).unwrap(),
            serde_json::json!({
                "userSettings": failed,
                "workspaces": failed,
                "userStats": failed,
                "lifetimeStats": failed,
            })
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

        let file = load_storage_file(&file_path, Some("__schemaVersion"), Instant::now());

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

        let file = load_storage_file(&file_path, None, Instant::now());

        assert_invalid_file(file);
    }

    #[test]
    fn backs_up_storage_file_that_loads() {
        let temp_dir = tempfile::tempdir().unwrap();
        let file_path = temp_dir.path().join("user-settings.json");
        fs::write(&file_path, r#"{"theme":"dark"}"#).unwrap();

        assert_eq!(recover(&file_path), None);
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
            recover(&file_path),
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
        assert_eq!(
            load_storage_file(&file_path, None, Instant::now()).status,
            READY_STATUS
        );
    }

    #[test]
    fn resets_empty_storage_file_without_backup_and_keeps_damaged_copy() {
        let temp_dir = tempfile::tempdir().unwrap();
        let file_path = temp_dir.path().join("workspaces.json");
        fs::write(&file_path, "").unwrap();

        assert_eq!(
            recover(&file_path),
            Some(StorageFileRecovery::ResetToDefaults)
        );
        assert!(!file_path.exists());
        assert!(temp_dir.path().join("workspaces.json.corrupt").exists());
        assert_eq!(
            load_storage_file(&file_path, None, Instant::now()).status,
            MISSING_STATUS
        );
    }

    const GOOD: &str = r#"{"favorites":[1]}"#;
    const OLDER: &str = r#"{"favorites":[2]}"#;

    /// Creates the file and its backup, `None` for a missing one, and starts once.
    fn recover_files(
        file: Option<&str>,
        backup: Option<&str>,
    ) -> (tempfile::TempDir, PathBuf, Option<StorageFileRecovery>) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("user-stats.json");
        for (suffix, content) in [("", file), (".backup", backup)] {
            if let Some(content) = content {
                fs::write(path_with_suffix(&path, suffix), content).unwrap();
            }
        }
        let recovery = recover(&path);
        (dir, path, recovery)
    }

    fn recover(path: &Path) -> Option<StorageFileRecovery> {
        recover_storage_file(path, Instant::now(), &RECOVERY_STEPS).recovery
    }

    fn read_with_suffix(path: &Path, suffix: &str) -> Option<String> {
        fs::read_to_string(path_with_suffix(path, suffix)).ok()
    }

    #[test]
    fn recovers_every_state_of_a_file_and_its_backup() {
        use StorageFileRecovery::{ResetToDefaults, RestoredFromBackup};
        let good = Some(GOOD);
        let older = Some(OLDER);

        for damaged in ["", r#"{"favorites":[1"#, "[]", "null", "\0\0\0"] {
            let cut = Some(damaged);
            // file, backup -> recovery, file, backup, file kept aside, backup kept aside
            for (file, backup, recovery, new_file, new_backup, kept, kept_backup) in [
                (good, None, None, good, good, None, None),
                (good, older, None, good, good, None, None),
                (good, cut, None, good, good, None, None),
                (
                    cut,
                    older,
                    Some(RestoredFromBackup),
                    older,
                    older,
                    cut,
                    None,
                ),
                (cut, None, Some(ResetToDefaults), None, None, cut, None),
                (cut, cut, Some(ResetToDefaults), None, None, cut, cut),
                (None, None, None, None, None, None, None),
                (
                    None,
                    older,
                    Some(RestoredFromBackup),
                    older,
                    older,
                    None,
                    None,
                ),
                (None, cut, Some(ResetToDefaults), None, None, None, cut),
                (Some("{}"), None, None, Some("{}"), Some("{}"), None, None),
                (
                    Some("{}"),
                    Some("{}"),
                    None,
                    Some("{}"),
                    Some("{}"),
                    None,
                    None,
                ),
                (
                    Some("{}"),
                    older,
                    Some(RestoredFromBackup),
                    older,
                    older,
                    Some("{}"),
                    None,
                ),
                (None, Some("{}"), None, None, Some("{}"), None, None),
            ] {
                let (_dir, path, actual_recovery) = recover_files(file, backup);
                let state = format!("file {file:?}, backup {backup:?}");
                assert_eq!(actual_recovery, recovery, "{state}");
                for (suffix, content) in [
                    ("", new_file),
                    (".backup", new_backup),
                    (".corrupt", kept),
                    (".backup.corrupt", kept_backup),
                    (".restore-pending", None),
                ] {
                    assert_eq!(
                        read_with_suffix(&path, suffix).as_deref(),
                        content,
                        "{state} {suffix}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_folder_in_place_of_the_file_is_moved_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("user-stats.json");
        fs::create_dir(&path).unwrap();
        fs::write(path_with_suffix(&path, ".backup"), GOOD).unwrap();

        assert_eq!(
            recover(&path),
            Some(StorageFileRecovery::RestoredFromBackup)
        );
        assert_eq!(read_with_suffix(&path, "").as_deref(), Some(GOOD));
        assert!(path_with_suffix(&path, ".corrupt").is_dir());
    }

    #[test]
    fn an_unchanged_backup_is_not_written_again() {
        let (_dir, path, _) = recover_files(Some(GOOD), Some(GOOD));
        let backup_path = path_with_suffix(&path, ".backup");
        let modified = fs::metadata(&backup_path).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));

        assert_eq!(recover(&path), None);
        assert_eq!(
            fs::metadata(&backup_path).unwrap().modified().unwrap(),
            modified
        );
    }

    #[test]
    fn a_file_with_only_the_schema_version_has_no_values() {
        let only_version = r#"{"__schemaVersion":37}"#;
        let (_dir, path, recovery) = recover_files(Some(only_version), Some(GOOD));
        assert_eq!(recovery, Some(StorageFileRecovery::RestoredFromBackup));
        assert_eq!(read_with_suffix(&path, "").as_deref(), Some(GOOD));

        let (_dir, path, recovery) = recover_files(Some(GOOD), Some(only_version));
        assert_eq!(recovery, None);
        assert_eq!(read_with_suffix(&path, ".backup").as_deref(), Some(GOOD));

        // A new profile without changes.
        let (_dir, path, recovery) = recover_files(Some(only_version), None);
        assert_eq!(recovery, None);
        assert_eq!(read_with_suffix(&path, "").as_deref(), Some(only_version));
    }

    fn replaced_files(path: &Path) -> Vec<String> {
        let mut files: Vec<_> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|file| file.to_string_lossy().contains(".json.replaced-"))
            .collect();
        files.sort();
        files
            .iter()
            .map(|file| fs::read_to_string(file).unwrap())
            .collect()
    }

    /// A link to itself fails to read with an error other than "not found", also for root.
    #[cfg(unix)]
    fn create_state(path: &Path, state: &str, good: &str) {
        match state {
            "good" => fs::write(path, good).unwrap(),
            "damaged" => fs::write(path, "{").unwrap(),
            "unreadable" => std::os::unix::fs::symlink(path, path).unwrap(),
            _ => assert_eq!(state, "missing"),
        }
    }

    #[cfg(unix)]
    fn describe(path: &Path) -> &'static str {
        if fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_symlink()) {
            return "unreadable";
        }
        match fs::read_to_string(path).ok().as_deref() {
            Some(GOOD) => "new",
            Some(OLDER) => "old",
            Some("{") => "damaged",
            Some(other) => panic!("unexpected content {other}"),
            None => "missing",
        }
    }

    #[cfg(unix)]
    #[test]
    fn every_state_of_file_and_backup_with_and_without_a_marker() {
        // file, backup, marker -> recovery, file, backup, marker, replaced files
        // "new" is the content of a good file, "old" the one of a good backup.
        for (file, backup, marker, recovery, new_file, new_backup, new_marker, replaced) in [
            ("good", "good", false, "none", "new", "new", false, 0),
            ("good", "damaged", false, "none", "new", "new", false, 0),
            (
                "good",
                "unreadable",
                false,
                "none",
                "new",
                "unreadable",
                false,
                0,
            ),
            ("good", "missing", false, "none", "new", "new", false, 0),
            ("good", "good", true, "restored", "old", "old", false, 1),
            ("good", "damaged", true, "none", "new", "new", false, 0),
            (
                "good",
                "unreadable",
                true,
                "none",
                "new",
                "unreadable",
                true,
                0,
            ),
            ("good", "missing", true, "none", "new", "new", false, 0),
            ("damaged", "good", false, "restored", "old", "old", false, 0),
            (
                "damaged", "damaged", false, "reset", "missing", "missing", false, 0,
            ),
            (
                "damaged",
                "unreadable",
                false,
                "reset",
                "missing",
                "unreadable",
                true,
                0,
            ),
            (
                "damaged", "missing", false, "reset", "missing", "missing", false, 0,
            ),
            ("damaged", "good", true, "restored", "old", "old", false, 0),
            (
                "damaged", "damaged", true, "reset", "missing", "missing", false, 0,
            ),
            (
                "damaged",
                "unreadable",
                true,
                "reset",
                "missing",
                "unreadable",
                true,
                0,
            ),
            (
                "damaged", "missing", true, "reset", "missing", "missing", false, 0,
            ),
            (
                "unreadable",
                "good",
                false,
                "none",
                "unreadable",
                "old",
                false,
                0,
            ),
            (
                "unreadable",
                "damaged",
                false,
                "none",
                "unreadable",
                "damaged",
                false,
                0,
            ),
            (
                "unreadable",
                "unreadable",
                false,
                "none",
                "unreadable",
                "unreadable",
                false,
                0,
            ),
            (
                "unreadable",
                "missing",
                false,
                "none",
                "unreadable",
                "missing",
                false,
                0,
            ),
            (
                "unreadable",
                "good",
                true,
                "none",
                "unreadable",
                "old",
                true,
                0,
            ),
            (
                "unreadable",
                "damaged",
                true,
                "none",
                "unreadable",
                "damaged",
                true,
                0,
            ),
            (
                "unreadable",
                "unreadable",
                true,
                "none",
                "unreadable",
                "unreadable",
                true,
                0,
            ),
            (
                "unreadable",
                "missing",
                true,
                "none",
                "unreadable",
                "missing",
                true,
                0,
            ),
            ("missing", "good", false, "restored", "old", "old", false, 0),
            (
                "missing", "damaged", false, "reset", "missing", "missing", false, 0,
            ),
            (
                "missing",
                "unreadable",
                false,
                "reset",
                "missing",
                "unreadable",
                true,
                0,
            ),
            (
                "missing", "missing", false, "none", "missing", "missing", false, 0,
            ),
            ("missing", "good", true, "restored", "old", "old", false, 0),
            (
                "missing", "damaged", true, "reset", "missing", "missing", false, 0,
            ),
            (
                "missing",
                "unreadable",
                true,
                "reset",
                "missing",
                "unreadable",
                true,
                0,
            ),
            (
                "missing", "missing", true, "none", "missing", "missing", false, 0,
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("user-stats.json");
            let backup_path = path_with_suffix(&path, ".backup");
            let marker_path = path_with_suffix(&path, ".restore-pending");
            create_state(&path, file, GOOD);
            create_state(&backup_path, backup, OLDER);
            if marker {
                fs::write(&marker_path, "").unwrap();
            }

            let actual_recovery = match recover(&path) {
                None => "none",
                Some(StorageFileRecovery::RestoredFromBackup) => "restored",
                Some(StorageFileRecovery::ResetToDefaults) => "reset",
            };
            assert_eq!(
                (
                    actual_recovery,
                    describe(&path),
                    describe(&backup_path),
                    marker_path.exists(),
                    replaced_files(&path).len()
                ),
                (recovery, new_file, new_backup, new_marker, replaced),
                "file {file}, backup {backup}, marker {marker}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_can_be_read_again_soon_is_not_given_up() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("user-stats.json");
        create_state(&path, "unreadable", GOOD);
        let blocked_path = path.clone();
        let unblock = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            fs::write(blocked_path.with_extension("tmp"), GOOD).unwrap();
            fs::rename(blocked_path.with_extension("tmp"), &blocked_path).unwrap();
        });

        assert_eq!(
            recover_storage_file(
                &path,
                Instant::now() + Duration::from_secs(10),
                &RECOVERY_STEPS
            )
            .recovery,
            None
        );
        unblock.join().unwrap();
        assert_eq!(read_with_suffix(&path, ".backup").as_deref(), Some(GOOD));
    }

    #[derive(Clone, Copy, Debug, Default)]
    struct Faults {
        mark: bool,
        clear: bool,
        restore: bool,
        stop_after: Option<u32>,
    }

    /// One start with faults, `None` when it was stopped.
    fn start_with(path: &Path, faults: Faults) -> Option<StorageFileVerdict> {
        let step = std::cell::Cell::new(0);
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            recover_storage_file(
                path,
                Instant::now(),
                &RecoverySteps {
                    mark: &|marker| !faults.mark && (RECOVERY_STEPS.mark)(marker),
                    clear: &|marker| !faults.clear && (RECOVERY_STEPS.clear)(marker),
                    restore: &|path, backup| !faults.restore && restore_backup(path, backup),
                    after_step: &|| {
                        step.set(step.get() + 1);
                        assert!(Some(step.get()) != faults.stop_after, "simulated stop");
                    },
                },
            )
        }))
        .ok()
    }

    fn read_history(path: &Path) -> Option<Vec<u64>> {
        let content: Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
        serde_json::from_value(content.get("history")?.clone()).ok()
    }

    /// The first good file has the history 0. Every session adds its number to what it loaded,
    /// or to nothing when it began with defaults.
    #[test]
    fn no_sequence_of_faults_and_stops_loses_good_data() {
        let mut faults = vec![Faults::default()];
        for (mark, clear, restore) in [
            (true, false, false),
            (false, true, false),
            (false, false, true),
            (true, true, false),
            (true, false, true),
            (false, true, true),
            (true, true, true),
        ] {
            faults.push(Faults {
                mark,
                clear,
                restore,
                stop_after: None,
            });
        }
        faults.extend((1..=5).map(|step| Faults {
            stop_after: Some(step),
            ..Faults::default()
        }));
        let last_faults = [Faults::default(), faults[2]];

        for (file, marker) in [
            (Some("{"), false),
            (Some("{}"), false),
            (None, false),
            (Some("{"), true),
            (Some(r#"{"history":[9]}"#), true),
        ] {
            for first in &faults {
                for second in &faults {
                    for third in &last_faults {
                        let dir = tempfile::tempdir().unwrap();
                        let path = dir.path().join("user-stats.json");
                        let backup_path = path_with_suffix(&path, ".backup");
                        if let Some(file) = file {
                            fs::write(&path, file).unwrap();
                        }
                        fs::write(&backup_path, r#"{"history":[0]}"#).unwrap();
                        if marker {
                            fs::write(path_with_suffix(&path, ".restore-pending"), "").unwrap();
                        }
                        let mut newest = read_history(&path);

                        for (session, faults) in (1..).zip([first, second, third]) {
                            let state = format!(
                                "{file:?}, marker {marker}, {first:?}, {second:?}, {third:?}, start {session}"
                            );
                            let verdict = start_with(&path, *faults);
                            let histories: Vec<_> = fs::read_dir(dir.path())
                                .unwrap()
                                .map(|entry| entry.unwrap().path())
                                .filter(|file| !file.to_string_lossy().contains(".corrupt"))
                                .map(|file| (file.clone(), read_history(&file)))
                                .collect();
                            assert!(
                                histories.iter().any(|(_, history)| history
                                    .as_ref()
                                    .is_some_and(|h| h[0] == 0)),
                                "the good data is gone: {state} {histories:?}"
                            );
                            if newest.is_some() {
                                assert!(
                                    histories.iter().any(|(file, history)| *file != backup_path
                                        && *history == newest),
                                    "the newest work is gone: {state} {histories:?}"
                                );
                            }

                            let Some(verdict) = verdict else { continue };
                            assert_eq!(
                                verdict.has_values,
                                read_history(&path).is_some(),
                                "{state}"
                            );
                            if verdict.is_blocked {
                                assert_eq!(read_history(&backup_path), Some(vec![0]), "{state}");
                                continue;
                            }
                            let mut history = read_history(&path).unwrap_or_default();
                            history.push(session);
                            fs::write(&path, serde_json::json!({"history": history}).to_string())
                                .unwrap();
                            newest = Some(history);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_stop_after_any_step_of_a_restore_is_repaired_by_the_next_start() {
        for (file, marker) in [
            (Some("{"), false),
            (Some("{}"), false),
            (None, false),
            (Some("{"), true),
            (None, true),
            (Some(GOOD), true),
        ] {
            for stop_after in 1..=6 {
                let dir = tempfile::tempdir().unwrap();
                let path = dir.path().join("user-stats.json");
                let marker_path = path_with_suffix(&path, ".restore-pending");
                if let Some(file) = file {
                    fs::write(&path, file).unwrap();
                }
                fs::write(path_with_suffix(&path, ".backup"), OLDER).unwrap();
                if marker {
                    fs::write(&marker_path, "").unwrap();
                }
                let state = format!("{file:?}, marker {marker}, step {stop_after}");

                let verdict = start_with(
                    &path,
                    Faults {
                        stop_after: Some(stop_after),
                        ..Faults::default()
                    },
                );
                assert_eq!(verdict.is_some(), stop_after == 6, "five steps: {state}");
                assert!(
                    marker_path.exists() || read_with_suffix(&path, "").as_deref() == Some(OLDER),
                    "{state}"
                );

                recover(&path);
                assert_eq!(
                    read_with_suffix(&path, "").as_deref(),
                    Some(OLDER),
                    "{state}"
                );
                assert_eq!(
                    read_with_suffix(&path, ".backup").as_deref(),
                    Some(OLDER),
                    "{state}"
                );
                assert!(!marker_path.exists(), "{state}");
                if file == Some(GOOD) {
                    assert_eq!(replaced_files(&path), [GOOD], "{state}");
                }
            }
        }
    }

    #[test]
    fn a_marker_that_stays_after_the_restore_undoes_nothing_later() {
        let (_dir, path, _) = recover_files(None, None);
        let stuck = Faults {
            clear: true,
            ..Faults::default()
        };
        fs::write(&path, "{").unwrap();
        fs::write(path_with_suffix(&path, ".backup"), OLDER).unwrap();
        for old in 1..=5 {
            fs::write(path_with_suffix(&path, &format!(".replaced-{old}")), GOOD).unwrap();
        }

        assert_eq!(start_with(&path, stuck), Some(StorageFileVerdict::RESTORED));
        assert_eq!(replaced_files(&path).len(), 5);
        for _ in 0..2 {
            fs::write(&path, GOOD).unwrap();
            assert_eq!(start_with(&path, stuck).unwrap().recovery, None);
            assert_eq!(read_with_suffix(&path, "").as_deref(), Some(GOOD));
            assert_eq!(read_with_suffix(&path, ".backup"), None);
        }

        assert_eq!(recover(&path), None);
        assert_eq!(read_with_suffix(&path, "").as_deref(), Some(GOOD));
        assert_eq!(read_with_suffix(&path, ".backup").as_deref(), Some(GOOD));
    }

    #[test]
    fn a_file_is_blocked_when_neither_the_restore_nor_the_marker_works() {
        let faults = Faults {
            mark: true,
            restore: true,
            ..Faults::default()
        };
        for file in [Some("{"), Some("{}"), None] {
            let (_dir, path, _) = recover_files(None, None);
            if let Some(file) = file {
                fs::write(&path, file).unwrap();
            }
            fs::write(path_with_suffix(&path, ".backup"), OLDER).unwrap();
            assert!(start_with(&path, faults).unwrap().is_blocked);
            assert_eq!(read_with_suffix(&path, ".backup").as_deref(), Some(OLDER));
            assert_eq!(
                recover(&path),
                Some(StorageFileRecovery::RestoredFromBackup)
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_backup_without_a_marker_blocks_the_file() {
        for (file, is_blocked) in [("good", false), ("damaged", true), ("missing", true)] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("user-stats.json");
            create_state(&path, file, GOOD);
            create_state(&path_with_suffix(&path, ".backup"), "unreadable", OLDER);
            let faults = Faults {
                mark: true,
                ..Faults::default()
            };
            assert_eq!(
                start_with(&path, faults).unwrap().is_blocked,
                is_blocked,
                "{file}"
            );
            // With the marker the session may save.
            assert!(!start_with(&path, Faults::default()).unwrap().is_blocked);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_could_not_be_read_once_stays_blocked_for_the_session() {
        let dir = tempfile::tempdir().unwrap();
        let [settings, tabs, stats, lifetime] = user_storage_file_paths(dir.path());
        for path in [&settings, &tabs, &stats, &lifetime] {
            fs::write(path, GOOD).unwrap();
        }
        let block = |path: &Path| {
            fs::rename(path, path.with_extension("away")).unwrap();
            create_state(path, "unreadable", GOOD);
        };
        let unblock = |path: &Path| fs::rename(path.with_extension("away"), path).unwrap();
        let state = StartupStorageBootstrapState::default();

        block(&settings);
        block(&lifetime);
        let verdicts = user_storage_file_paths(dir.path())
            .map(|path| recover_storage_file(&path, Instant::now(), &RECOVERY_STEPS));
        state.verdicts.set(verdicts).unwrap();
        unblock(&settings);
        unblock(&lifetime);
        let statuses = || {
            let mut payload = state.load_from(dir.path());
            payload
                .files_mut()
                .map(|file| (file.status, file.data.is_some()))
        };
        let error = (ERROR_STATUS, false);
        let ready = (READY_STATUS, true);
        assert_eq!(statuses(), [error, ready, ready, error]);

        // Also when only the later read fails.
        block(&stats);
        assert_eq!(statuses(), [error, ready, error, error]);
        unblock(&stats);
        assert_eq!(statuses(), [error, ready, error, error]);
    }

    #[test]
    fn the_status_of_the_lifetime_stats_comes_from_the_start() {
        for (content, status) in [
            (Some(GOOD), READY_STATUS),
            (Some("{}"), MISSING_STATUS),
            (None, MISSING_STATUS),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let paths = user_storage_file_paths(dir.path());
            if let Some(content) = content {
                fs::write(&paths[3], content).unwrap();
            }
            let state = StartupStorageBootstrapState::default();
            state
                .verdicts
                .set(paths.map(|path| recover_storage_file(&path, Instant::now(), &RECOVERY_STEPS)))
                .unwrap();
            assert_eq!(state.load_from(dir.path()).lifetime_stats.status, status);
        }
    }

    #[cfg(unix)]
    #[test]
    fn loading_waits_for_a_file_that_is_blocked_briefly() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("user-stats.json");
        create_state(&path, "unreadable", GOOD);
        let blocked_path = path.clone();
        let unblock = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            fs::write(blocked_path.with_extension("tmp"), GOOD).unwrap();
            fs::rename(blocked_path.with_extension("tmp"), &blocked_path).unwrap();
        });
        let file = load_storage_file(&path, None, Instant::now() + Duration::from_secs(10));
        unblock.join().unwrap();
        assert_eq!(file.status, READY_STATUS);
    }

    #[test]
    fn work_after_a_failed_restore_is_kept_when_the_next_start_restores() {
        let (_dir, path, _) = recover_files(None, None);
        fs::write(&path, "{").unwrap();
        fs::write(path_with_suffix(&path, ".backup"), OLDER).unwrap();
        let fail = || {
            let faults = Faults {
                restore: true,
                ..Faults::default()
            };
            start_with(&path, faults).unwrap().recovery
        };

        assert_eq!(fail(), Some(StorageFileRecovery::ResetToDefaults));
        assert_eq!(read_with_suffix(&path, "").as_deref(), None);
        // The user goes on with a file made from defaults, which stays when it fails again.
        fs::write(&path, GOOD).unwrap();
        assert_eq!(fail(), None);
        assert_eq!(read_with_suffix(&path, "").as_deref(), Some(GOOD));
        assert_eq!(read_with_suffix(&path, ".backup").as_deref(), Some(OLDER));

        assert_eq!(
            recover(&path),
            Some(StorageFileRecovery::RestoredFromBackup)
        );
        assert_eq!(read_with_suffix(&path, "").as_deref(), Some(OLDER));
        assert_eq!(replaced_files(&path), [GOOD]);

        // Later damage does not touch it.
        fs::write(&path, "{").unwrap();
        recover(&path);
        assert_eq!(replaced_files(&path), [GOOD]);
        assert_eq!(recover(&path), None);
    }

    #[test]
    fn only_the_newest_replaced_files_are_kept() {
        let (_dir, path, _) = recover_files(None, Some(OLDER));
        for work in 1..=5 {
            fs::write(&path, format!(r#"{{"work":{work}}}"#)).unwrap();
            fs::write(path_with_suffix(&path, ".restore-pending"), "").unwrap();
            recover(&path);
            std::thread::sleep(Duration::from_millis(3));
        }
        assert_eq!(
            replaced_files(&path),
            [r#"{"work":3}"#, r#"{"work":4}"#, r#"{"work":5}"#]
        );
    }

    #[test]
    fn formats_a_timestamp() {
        for (seconds, expected) in [
            (0, "1970-01-01-000000000"),
            (951_782_400, "2000-02-29-000000000"),
            (1_798_243_199, "2026-12-25-235959000"),
            (1_830_297_600, "2028-01-01-000000000"),
        ] {
            assert_eq!(format_timestamp(Duration::from_secs(seconds)), expected);
        }
    }

    #[test]
    fn a_blocked_name_for_the_damaged_file_does_not_stop_the_restore() {
        let (_dir, path, _) = recover_files(None, None);
        fs::write(&path, "{").unwrap();
        fs::write(path_with_suffix(&path, ".backup"), GOOD).unwrap();
        fs::create_dir_all(path_with_suffix(&path, ".corrupt").join("full")).unwrap();

        assert_eq!(
            recover(&path),
            Some(StorageFileRecovery::RestoredFromBackup)
        );
        assert_eq!(read_with_suffix(&path, "").as_deref(), Some(GOOD));
    }

    /// The name leaves room for the backup but not for a temporary file, so the copy fails like on a
    /// full disk.
    #[cfg(target_os = "linux")]
    #[test]
    fn without_room_for_a_copy_the_backup_takes_the_place_of_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("n".repeat(247));
        fs::write(&path, "{").unwrap();
        fs::write(path_with_suffix(&path, ".backup"), GOOD).unwrap();
        assert!(write_file_atomically(&path, b"{}").is_err());

        assert_eq!(
            recover(&path),
            Some(StorageFileRecovery::RestoredFromBackup)
        );
        assert_eq!(read_with_suffix(&path, "").as_deref(), Some(GOOD));
        assert_eq!(read_with_suffix(&path, ".corrupt").as_deref(), Some("{"));
        assert!(!path_with_suffix(&path, ".backup").exists());
    }

    #[test]
    fn covers_the_lifetime_stats() {
        let paths = user_storage_file_paths(Path::new("user-data"));
        assert!(paths.contains(&Path::new("user-data").join("lifetime-stats.json")));
    }

    fn assert_invalid_file(file: StartupStorageFileBootstrap) {
        assert_eq!(file.status, "invalid");
        assert!(file.data.is_none());
        assert!(file.error.is_some());
    }
}
