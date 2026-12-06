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
    sync::{Mutex, PoisonError},
    time::Duration,
};
use tauri::{AppHandle, Emitter};
use trash::{os_limited, TrashItem};
use windows::{
    core::PCWSTR,
    Win32::{
        Foundation::HWND,
        System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED},
        UI::Shell::{
            FOLDERID_RecycleBinFolder, IShellItem, SHCNRF_NewDelivery, SHCNRF_ShellLevel,
            SHChangeNotifyDeregister, SHChangeNotifyEntry, SHChangeNotifyRegister,
            SHCreateItemFromParsingName, SHGetKnownFolderIDList, SHCNE_CREATE, SHCNE_DELETE,
            SHCNE_MKDIR, SHCNE_RENAMEFOLDER, SHCNE_RENAMEITEM, SHCNE_RMDIR, SHCNE_UPDATEDIR,
            SHCNE_UPDATEITEM, SIGDN_FILESYSPATH,
        },
    },
};

use crate::{file_operations::rename_exclusive, utils::format_trash_error};

static MUTATION: Mutex<()> = Mutex::new(());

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
        let metadata = os_limited::metadata(&item)
            .inspect_err(|error| log::warn!("Could not read trash item metadata: {error}"))
            .ok();
        let item_count = metadata
            .as_ref()
            .and_then(|metadata| metadata.size.entries());
        entries.push(TrashEntry {
            id: id(&item),
            name: item.name.to_string_lossy().into_owned(),
            original_path: Some(item.original_path().to_string_lossy().into_owned()),
            deletion_date: (item.time_deleted != -1).then_some(item.time_deleted),
            size: metadata.and_then(|metadata| metadata.size.size()),
            item_count,
            is_dir: item_count.is_some(),
        });
    }
    entries.sort_unstable_by(|a, b| {
        b.deletion_date
            .cmp(&a.deletion_date)
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(entries)
}

fn recycle_payload_name(path: &Path) -> Option<&OsStr> {
    let name = path.file_name()?;
    let bin = path.ancestors().nth(2)?.file_name()?;
    (path.is_absolute()
        && bin.eq_ignore_ascii_case("$Recycle.Bin")
        && name
            .encode_wide()
            .take(2)
            .eq(OsStr::new("$R").encode_wide()))
    .then_some(name)
}

fn payload_path(item: &TrashItem) -> windows::core::Result<PathBuf> {
    let parsing_path = Path::new(&item.id);
    if recycle_payload_name(parsing_path).is_some() {
        return Ok(parsing_path.to_owned());
    }
    // list() has initialized COM on the calling thread.
    let id: Vec<_> = item.id.encode_wide().chain(Some(0)).collect();
    unsafe {
        let shell_item: IShellItem = SHCreateItemFromParsingName(PCWSTR(id.as_ptr()), None)?;
        let wide_path = shell_item.GetDisplayName(SIGDN_FILESYSPATH)?;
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

    let mut info_name: Vec<_> = name.encode_wide().collect();
    info_name[1] = b'I' as u16;
    let info = source.with_file_name(OsString::from_wide(&info_name));
    let mut warnings = Vec::new();
    if let Err(error) = fs::remove_file(info) {
        if error.kind() != ErrorKind::NotFound {
            warnings.push(format!("Could not remove Recycle Bin information: {error}"));
        }
    }
    Ok(warnings)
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
                    message: "This item is no longer in the trash".into(),
                },
            })
            .collect());
    }
    let selected: Vec<_> = ids.iter().filter_map(|id| by_id.get(id)).collect();
    let (remaining, failure) = purge(&selected)?;
    Ok(ids
        .into_iter()
        .map(|id| {
            if by_id.remove(&id).is_none() {
                TrashMutationResult::Error {
                    id,
                    message: "This item is no longer in the trash".into(),
                }
            } else if remaining.contains(&id) {
                TrashMutationResult::Error {
                    id,
                    message: failure.clone(),
                }
            } else {
                TrashMutationResult::done(id, Vec::new())
            }
        })
        .collect())
}

pub(super) fn empty() -> Result<(), String> {
    let _guard = MUTATION.lock().unwrap_or_else(PoisonError::into_inner);
    let items = list()?;
    let (remaining, failure) = purge(&items.iter().collect::<Vec<_>>())?;
    if remaining.is_empty() {
        Ok(())
    } else {
        Err(failure)
    }
}

fn purge(items: &[&TrashItem]) -> Result<(HashSet<String>, String), String> {
    if items.is_empty() {
        return Ok((HashSet::new(), String::new()));
    }
    let failure = os_limited::purge_all(items.iter().copied())
        .err()
        .map(format_trash_error)
        .unwrap_or_else(|| "Some items could not be removed from the Recycle Bin".into());
    let ids: HashSet<_> = items.iter().map(|item| id(item)).collect();
    let remaining = list()?
        .iter()
        .map(id)
        .filter(|id| ids.contains(id))
        .collect();
    Ok((remaining, failure))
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
    pub(crate) fn init_polling(&mut self) {
        self.previous = list().ok().map(|items| items.iter().map(id).collect());
    }

    pub(crate) fn refresh(&mut self, app: &AppHandle, from_notification: bool) {
        if let Ok(items) = list() {
            let current: HashSet<_> = items.iter().map(id).collect();
            if self
                .previous
                .as_ref()
                .map_or(from_notification, |previous| *previous != current)
            {
                let _ = app.emit(CHANGED, ());
            }
            self.previous = Some(current);
        }
    }
}

struct ShellApartment;

impl Drop for ShellApartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

pub(crate) struct RecycleBinRegistration {
    id: u32,
    _apartment: ShellApartment,
}

impl RecycleBinRegistration {
    pub(crate) fn new(window: HWND, message: u32) -> Result<Self, String> {
        let events = SHCNE_CREATE
            | SHCNE_DELETE
            | SHCNE_MKDIR
            | SHCNE_RMDIR
            | SHCNE_RENAMEITEM
            | SHCNE_RENAMEFOLDER
            | SHCNE_UPDATEDIR
            | SHCNE_UPDATEITEM;
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                .ok()
                .map_err(|error| error.to_string())?;
            let apartment = ShellApartment;
            let bin = SHGetKnownFolderIDList(&FOLDERID_RecycleBinFolder, 0, None)
                .map_err(|error| error.to_string())?;
            let id = SHChangeNotifyRegister(
                window,
                SHCNRF_ShellLevel | SHCNRF_NewDelivery,
                events.0 as i32,
                message,
                1,
                &SHChangeNotifyEntry {
                    pidl: bin,
                    fRecursive: true.into(),
                },
            );
            CoTaskMemFree(Some(bin.cast()));
            if id == 0 {
                return Err("SHChangeNotifyRegister returned zero".into());
            }
            Ok(Self {
                id,
                _apartment: apartment,
            })
        }
    }
}

impl Drop for RecycleBinRegistration {
    fn drop(&mut self) {
        unsafe { SHChangeNotifyDeregister(self.id) };
    }
}
