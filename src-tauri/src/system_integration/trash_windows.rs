// SPDX-License-Identifier: GPL-3.0-or-later

use super::{check_restore_destination, restore_batch, TrashEntry, TrashMutationResult, CHANGED};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use std::{
    collections::{HashMap, HashSet},
    ffi::{OsStr, OsString},
    fs,
    io::{self, ErrorKind},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};
use tauri::{AppHandle, Emitter};
use trash::{os_limited, TrashItem};
use windows::{
    core::{implement, HRESULT, HSTRING, PCWSTR},
    Win32::{
        Foundation::{ERROR_NOT_READY, FVE_E_LOCKED_VOLUME, HWND, STATUS_FVE_LOCKED_VOLUME},
        Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives},
        System::{
            Com::{
                CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
                COINIT_APARTMENTTHREADED,
            },
            WindowsProgramming::{DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE, DRIVE_UNKNOWN},
        },
        UI::Shell::{
            Common::ITEMIDLIST, FOLDERID_RecycleBinFolder, FileOperation, IFileOperation,
            IFileOperationProgressSink, IFileOperationProgressSink_Impl, ILCreateFromPathW,
            IShellItem, SHCNRF_InterruptLevel, SHCNRF_NewDelivery, SHCNRF_RecursiveInterrupt,
            SHCNRF_ShellLevel, SHChangeNotifyDeregister, SHChangeNotifyEntry,
            SHChangeNotifyRegister, SHCreateItemFromParsingName, SHGetKnownFolderIDList, FOF_NO_UI,
            SHCNE_CREATE, SHCNE_DELETE, SHCNE_DRIVEADD, SHCNE_DRIVEREMOVED, SHCNE_ID,
            SHCNE_MEDIAINSERTED, SHCNE_MEDIAREMOVED, SHCNE_MKDIR, SHCNE_RENAMEFOLDER,
            SHCNE_RENAMEITEM, SHCNE_RMDIR, SHCNE_UPDATEDIR, SHCNE_UPDATEITEM, SHCNRF_SOURCE,
            SIGDN_FILESYSPATH,
        },
    },
};

use crate::{file_operations::rename_exclusive, utils::format_trash_error};

static MUTATION: Mutex<()> = Mutex::new(());
const RECYCLE_BIN_DIR: &str = "$Recycle.Bin";
const ITEM_MISSING: &str = "This item is no longer in the Recycle Bin";

fn list() -> Result<Vec<TrashItem>, String> {
    os_limited::list().map_err(format_trash_error)
}

fn id(item: &TrashItem) -> String {
    let original = item.original_path();
    format!(
        "{}.{}.{}",
        URL_SAFE_NO_PAD.encode(item.id.as_encoded_bytes()),
        URL_SAFE_NO_PAD.encode(original.as_os_str().as_encoded_bytes()),
        item.time_deleted,
    )
}

pub(super) fn list_entries() -> Result<Vec<TrashEntry>, String> {
    let mut entries = Vec::new();
    for item in list()? {
        let metadata = payload_path(&item)
            .map_err(io::Error::other)
            .and_then(fs::symlink_metadata)
            .inspect_err(|error| log::warn!("Could not read trash item metadata: {error}"))
            .ok();
        let is_dir = metadata.as_ref().is_some_and(fs::Metadata::is_dir);
        entries.push(TrashEntry {
            id: id(&item),
            name: item.name.to_string_lossy().into_owned(),
            original_path: Some(item.original_path().to_string_lossy().into_owned()),
            deletion_date: (item.time_deleted != -1).then_some(item.time_deleted),
            size: metadata.filter(|_| !is_dir).map(|metadata| metadata.len()),
            is_dir,
        });
    }
    entries.sort_unstable_by(|a, b| {
        b.deletion_date
            .cmp(&a.deletion_date)
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(entries)
}

/// Id and original path of the entries with one of these original names. Unlike
/// `list_entries`, it reads no sizes.
pub(super) fn entries_named(names: &[&OsStr]) -> Result<Vec<(String, PathBuf)>, String> {
    let names: HashSet<OsString> = names.iter().map(|name| name.to_ascii_lowercase()).collect();
    Ok(list()?
        .into_iter()
        .filter(|item| names.contains(&item.name.to_ascii_lowercase()))
        .map(|item| (id(&item), item.original_path()))
        .collect())
}

fn recycle_payload_name(path: &Path) -> Option<&OsStr> {
    let name = path.file_name()?;
    let bin = path.ancestors().nth(2)?.file_name()?;
    (path.is_absolute()
        && bin.eq_ignore_ascii_case(RECYCLE_BIN_DIR)
        && name
            .encode_wide()
            .take(2)
            .eq(OsStr::new("$R").encode_wide()))
    .then_some(name)
}

fn shell_item(item: &TrashItem) -> windows::core::Result<IShellItem> {
    // list() has initialized COM on the calling thread.
    let id: Vec<_> = item.id.encode_wide().chain(Some(0)).collect();
    unsafe { SHCreateItemFromParsingName(PCWSTR(id.as_ptr()), None) }
}

fn payload_path(item: &TrashItem) -> windows::core::Result<PathBuf> {
    let parsing_path = Path::new(&item.id);
    if recycle_payload_name(parsing_path).is_some() {
        return Ok(parsing_path.to_owned());
    }
    let item = shell_item(item)?;
    unsafe {
        let wide_path = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = PathBuf::from(OsString::from_wide(wide_path.as_wide()));
        CoTaskMemFree(Some(wide_path.0.cast()));
        Ok(path)
    }
}

fn restore_payload(item: &TrashItem, original: &Path) -> io::Result<Vec<String>> {
    check_restore_destination(original)?;
    let source = payload_path(item).map_err(io::Error::other)?;
    let name = recycle_payload_name(&source)
        .ok_or_else(|| io::Error::other("Could not locate the Recycle Bin payload"))?;
    if let Some(parent) = original.parent() {
        fs::create_dir_all(parent)?;
    }
    // The native rename uses MoveFileExW without MOVEFILE_REPLACE_EXISTING.
    rename_exclusive(&source, original)?;
    Ok(remove_recycle_info(&source, name))
}

/// Removes the `$I` file that Windows keeps next to the `$R` payload `name`.
fn remove_recycle_info(payload: &Path, name: &OsStr) -> Vec<String> {
    let mut info_name: Vec<_> = name.encode_wide().collect();
    info_name[1] = b'I' as u16;
    let info = payload.with_file_name(OsString::from_wide(&info_name));
    match fs::remove_file(info) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            vec![format!("Could not remove Recycle Bin information: {error}")]
        }
        _ => Vec::new(),
    }
}

fn restore(id: String, item: TrashItem) -> TrashMutationResult {
    let original = item.original_path();
    match restore_payload(&item, &original) {
        Ok(warnings) => TrashMutationResult::done(id, warnings),
        Err(error)
            if error.kind() == ErrorKind::AlreadyExists
                || (error.kind() == ErrorKind::PermissionDenied
                    && fs::symlink_metadata(&original).is_ok()) =>
        {
            TrashMutationResult::Conflict {
                id,
                path: original.to_string_lossy().into_owned(),
            }
        }
        Err(error) => TrashMutationResult::Error {
            id,
            message: format!("{}: {error}", original.display()),
        },
    }
}

pub(crate) fn restore_paths(paths: Vec<String>) -> Result<Vec<TrashMutationResult>, String> {
    let _guard = MUTATION.lock().unwrap_or_else(PoisonError::into_inner);
    let items = crate::delete_job::select_trashed_items(list()?, &paths, |item| {
        Some((item.original_path(), item.time_deleted))
    })?;
    restore_batch(paths, items, restore)
}

pub(super) fn mutate(
    ids: Vec<String>,
    restoring: bool,
) -> Result<Vec<TrashMutationResult>, String> {
    let _guard = MUTATION.lock().unwrap_or_else(PoisonError::into_inner);
    let mut by_id: HashMap<_, _> = list()?.into_iter().map(|item| (id(&item), item)).collect();
    if restoring {
        return Ok(ids
            .into_iter()
            .map(|id| match by_id.remove(&id) {
                Some(item) => restore(id, item),
                None => TrashMutationResult::Error {
                    id,
                    message: ITEM_MISSING.into(),
                },
            })
            .collect());
    }
    purge(ids, by_id)
}

#[implement(IFileOperationProgressSink)]
struct DeleteOutcome(Arc<Mutex<Option<HRESULT>>>);

#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for DeleteOutcome_Impl {
    fn PostDeleteItem(
        &self,
        _: u32,
        _: Option<&IShellItem>,
        status: HRESULT,
        _: Option<&IShellItem>,
    ) -> windows::core::Result<()> {
        *self.0.lock().unwrap() = Some(status);
        Ok(())
    }

    fn StartOperations(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreRenameItem(
        &self,
        _: u32,
        _: Option<&IShellItem>,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostRenameItem(
        &self,
        _: u32,
        _: Option<&IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Option<&IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreMoveItem(
        &self,
        _: u32,
        _: Option<&IShellItem>,
        _: Option<&IShellItem>,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostMoveItem(
        &self,
        _: u32,
        _: Option<&IShellItem>,
        _: Option<&IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Option<&IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreCopyItem(
        &self,
        _: u32,
        _: Option<&IShellItem>,
        _: Option<&IShellItem>,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _: u32,
        _: Option<&IShellItem>,
        _: Option<&IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Option<&IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreDeleteItem(&self, _: u32, _: Option<&IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Option<&IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        _: u32,
        _: Option<&IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Option<&IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

fn queue_purge(
    operation: &IFileOperation,
    item: TrashItem,
) -> Result<(Arc<Mutex<Option<HRESULT>>>, PathBuf), String> {
    let path = payload_path(&item).map_err(|error| error.to_string())?;
    if recycle_payload_name(&path).is_none() {
        return Err(ITEM_MISSING.into());
    }
    fs::symlink_metadata(&path).map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            ITEM_MISSING.into()
        } else {
            error.to_string()
        }
    })?;
    let item = shell_item(&item).map_err(|error| error.to_string())?;
    let status = Arc::new(Mutex::new(None));
    let sink: IFileOperationProgressSink = DeleteOutcome(Arc::clone(&status)).into();
    unsafe { operation.DeleteItem(&item, &sink) }.map_err(|error| error.to_string())?;
    Ok((status, path))
}

// Deleting the `$R` payload leaves its `$I` file behind, which the Shell then hides.
fn purged(id: String, payload: &Path) -> TrashMutationResult {
    let warnings = recycle_payload_name(payload)
        .map(|name| remove_recycle_info(payload, name))
        .unwrap_or_default();
    TrashMutationResult::done(id, warnings)
}

fn purge(
    ids: Vec<String>,
    mut by_id: HashMap<String, TrashItem>,
) -> Result<Vec<TrashMutationResult>, String> {
    let operation: IFileOperation = unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL) }
        .map_err(|error| error.to_string())?;
    unsafe { operation.SetOperationFlags(FOF_NO_UI) }.map_err(|error| error.to_string())?;
    let queued: Vec<_> = ids
        .into_iter()
        .map(|id| {
            let status = by_id
                .remove(&id)
                .ok_or_else(|| ITEM_MISSING.to_owned())
                .and_then(|item| queue_purge(&operation, item));
            (id, status)
        })
        .collect();

    let batch_error = if queued.iter().any(|(_, status)| status.is_ok()) {
        unsafe { operation.PerformOperations() }.err()
    } else {
        None
    };
    Ok(queued
        .into_iter()
        .map(|(id, status)| {
            let message = match status {
                Ok((status, path)) => match *status.lock().unwrap() {
                    // The Shell reports other success codes than S_OK for Recycle Bin items.
                    Some(code) if code.is_ok() => return purged(id, &path),
                    Some(code) => windows::core::Error::from_hresult(code).to_string(),
                    // Without a per-item report, a finished batch whose payload is gone deleted it.
                    None if batch_error.is_none() && fs::symlink_metadata(&path).is_err() => {
                        return purged(id, &path)
                    }
                    None => batch_error
                        .as_ref()
                        .map(ToString::to_string)
                        .unwrap_or_else(|| "The Recycle Bin item was not deleted".into()),
                },
                Err(message) => message,
            };
            TrashMutationResult::Error { id, message }
        })
        .collect())
}

pub(super) fn count() -> Result<usize, String> {
    list().map(|items| items.len())
}

pub(crate) const TRASH_POLL_INTERVAL: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(crate) struct TrashWatcher {
    previous: Option<HashSet<String>>,
}

impl TrashWatcher {
    pub(crate) fn invalidate(app: &AppHandle) {
        let _ = app.emit(CHANGED, ());
    }

    fn observe(&mut self, current: HashSet<String>) -> bool {
        let changed = self.previous.as_ref() != Some(&current);
        self.previous = Some(current);
        changed
    }

    pub(crate) fn snapshot() -> Result<HashSet<String>, String> {
        list().map(|items| items.iter().map(id).collect())
    }

    pub(crate) fn publish(&mut self, app: &AppHandle, current: HashSet<String>) {
        if self.observe(current) {
            Self::invalidate(app);
        }
    }
}

struct ShellApartment;

impl ShellApartment {
    fn new() -> Result<Self, String> {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok() }
            .map_err(|error| error.to_string())?;
        Ok(Self)
    }
}

impl Drop for ShellApartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

struct ShellRegistration(u32);

impl ShellRegistration {
    fn new(
        window: HWND,
        message: u32,
        pidl: *mut ITEMIDLIST,
        recursive: bool,
        sources: SHCNRF_SOURCE,
        events: SHCNE_ID,
    ) -> Result<Self, String> {
        unsafe {
            let id = SHChangeNotifyRegister(
                window,
                sources | SHCNRF_NewDelivery,
                events.0 as i32,
                message,
                1,
                &SHChangeNotifyEntry {
                    pidl,
                    fRecursive: recursive.into(),
                },
            );
            CoTaskMemFree(Some(pidl.cast()));
            if id == 0 {
                return Err("SHChangeNotifyRegister returned zero".into());
            }
            Ok(Self(id))
        }
    }
}

impl Drop for ShellRegistration {
    fn drop(&mut self) {
        unsafe {
            let _ = SHChangeNotifyDeregister(self.0);
        };
    }
}

const BIN_EVENTS: SHCNE_ID = SHCNE_ID(
    SHCNE_CREATE.0
        | SHCNE_DELETE.0
        | SHCNE_MKDIR.0
        | SHCNE_RMDIR.0
        | SHCNE_RENAMEITEM.0
        | SHCNE_RENAMEFOLDER.0
        | SHCNE_UPDATEDIR.0
        | SHCNE_UPDATEITEM.0,
);
pub(crate) const DRIVE_EVENTS: SHCNE_ID = SHCNE_ID(
    SHCNE_DRIVEADD.0 | SHCNE_DRIVEREMOVED.0 | SHCNE_MEDIAINSERTED.0 | SHCNE_MEDIAREMOVED.0,
);

fn watch_drive_events(window: HWND, message: u32) -> Result<ShellRegistration, String> {
    ShellRegistration::new(
        window,
        message,
        std::ptr::null_mut(),
        true,
        SHCNRF_ShellLevel,
        DRIVE_EVENTS,
    )
}

/// Shell drive events (drive letters, media, mapped network drives) posted to `window`.
pub(crate) struct DriveEvents {
    _shell: ShellRegistration,
    _apartment: ShellApartment,
}

impl DriveEvents {
    pub(crate) fn new(window: HWND, message: u32) -> Result<Self, String> {
        let apartment = ShellApartment::new()?;
        Ok(Self {
            _shell: watch_drive_events(window, message)?,
            _apartment: apartment,
        })
    }
}

struct VolumeRegistration {
    has_bin: bool,
    stale: bool,
    _registration: ShellRegistration,
}

pub(crate) struct VolumeCoverage {
    pub(crate) changed: bool,
    pub(crate) complete: bool,
}

pub(crate) struct RecycleBinRegistration {
    window: HWND,
    message: u32,
    drives_message: u32,
    _shell: ShellRegistration,
    drive_events: Option<ShellRegistration>,
    volumes: HashMap<PathBuf, VolumeRegistration>,
    _apartment: ShellApartment,
}

impl RecycleBinRegistration {
    pub(crate) fn new(window: HWND, message: u32, drives_message: u32) -> Result<Self, String> {
        let apartment = ShellApartment::new()?;
        let bin = unsafe { SHGetKnownFolderIDList(&FOLDERID_RecycleBinFolder, 0, None) }
            .map_err(|error| error.to_string())?;
        let shell =
            ShellRegistration::new(window, message, bin, true, SHCNRF_ShellLevel, BIN_EVENTS)?;
        Ok(Self {
            window,
            message,
            drives_message,
            _shell: shell,
            drive_events: None,
            volumes: HashMap::new(),
            _apartment: apartment,
        })
    }

    pub(crate) fn refresh_volumes(&mut self) -> VolumeCoverage {
        let missing_drive_events = self.drive_events.is_none();
        if missing_drive_events {
            self.drive_events = watch_drive_events(self.window, self.drives_message)
                .inspect_err(|error| log::debug!("Could not register Shell drive events: {error}"))
                .ok();
        }
        let mut complete = self.drive_events.is_some();
        let mut changed = missing_drive_events && complete;
        let mask = unsafe { GetLogicalDrives() };
        if mask == 0 {
            log::debug!(
                "Could not list Recycle Bin drives: {}",
                io::Error::last_os_error()
            );
            return VolumeCoverage {
                changed,
                complete: false,
            };
        }
        let mut roots = HashSet::new();
        for offset in 0..26 {
            if mask & (1 << offset) == 0 {
                continue;
            }
            let root = format!("{}:\\", char::from(b'A' + offset));
            let drive_type = unsafe { GetDriveTypeW(&HSTRING::from(&root)) };
            let root = PathBuf::from(root);
            if !matches!(
                drive_type,
                DRIVE_FIXED | DRIVE_REMOVABLE | DRIVE_RAMDISK | DRIVE_UNKNOWN
            ) {
                continue;
            }
            let bin = root.join(RECYCLE_BIN_DIR);
            let has_bin = match bin.try_exists() {
                Ok(has_bin) => has_bin,
                Err(error) => {
                    log::debug!("Skipping Recycle Bin {}: {error}", bin.display());
                    let unavailable = error.raw_os_error().is_some_and(|code| {
                        code == ERROR_NOT_READY.0 as i32
                            || code == FVE_E_LOCKED_VOLUME.0
                            || code == STATUS_FVE_LOCKED_VOLUME.0
                    }) || (error.kind() == ErrorKind::PermissionDenied
                        && root
                            .try_exists()
                            .is_err_and(|error| error.kind() == ErrorKind::PermissionDenied));
                    if unavailable {
                        continue;
                    }
                    if let Some(volume) = self.volumes.get_mut(&root) {
                        volume.stale = true;
                    }
                    roots.insert(root);
                    complete = false;
                    continue;
                }
            };
            roots.insert(root.clone());
            match self.volumes.get(&root) {
                Some(volume) if volume.stale => {
                    self.volumes.remove(&root);
                    changed = true;
                }
                Some(volume) if volume.has_bin == has_bin => continue,
                _ => {}
            }
            let registration = match self.watch_volume_path(&root, &bin, has_bin) {
                Ok(registration) => registration,
                Err(error) => {
                    log::debug!("Skipping Recycle Bin for {}: {error}", root.display());
                    complete = false;
                    continue;
                }
            };
            self.volumes.insert(
                root,
                VolumeRegistration {
                    has_bin,
                    stale: false,
                    _registration: registration,
                },
            );
            changed = true;
        }
        let previous_count = self.volumes.len();
        self.volumes.retain(|root, _| roots.contains(root));
        VolumeCoverage {
            changed: changed || self.volumes.len() != previous_count,
            complete,
        }
    }

    fn watch_volume_path(
        &self,
        root: &Path,
        bin: &Path,
        has_bin: bool,
    ) -> Result<ShellRegistration, String> {
        // Explorer can post changes only to the physical bin. Watch the drive root until that bin exists.
        let (path, message, sources, events) = if has_bin {
            (
                bin,
                self.message,
                SHCNRF_ShellLevel | SHCNRF_InterruptLevel | SHCNRF_RecursiveInterrupt,
                BIN_EVENTS,
            )
        } else {
            (
                root,
                self.drives_message,
                SHCNRF_ShellLevel | SHCNRF_InterruptLevel,
                SHCNE_MKDIR | SHCNE_RENAMEFOLDER | SHCNE_UPDATEDIR,
            )
        };
        let pidl = unsafe { ILCreateFromPathW(&HSTRING::from(path.as_os_str())) };
        if pidl.is_null() {
            return Err(format!("Could not resolve {}", path.display()));
        }
        ShellRegistration::new(self.window, message, pidl, has_bin, sources, events)
            .map_err(|error| format!("{}: {error}", path.display()))
    }
}

#[cfg(test)]
mod watcher_tests {
    use super::*;

    #[test]
    fn overlapping_notifications_emit_only_when_the_snapshot_changes() {
        let mut watcher = TrashWatcher::default();
        let entry = HashSet::from(["file".to_owned()]);
        assert!(watcher.observe(HashSet::new()));
        assert!(watcher.observe(entry.clone()));
        assert!(!watcher.observe(entry));
        assert!(watcher.observe(HashSet::new()));
    }
}
