// SPDX-License-Identifier: GPL-3.0-or-later

use super::{TrashEntry, TrashMutationResult, CHANGED};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use std::{
    collections::{HashMap, HashSet},
    io::ErrorKind,
    sync::{Mutex, PoisonError},
};
use tauri::{AppHandle, Emitter};
use trash::{os_limited, TrashItem};

use crate::utils::format_trash_error;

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

fn restore(item: TrashItem) -> Result<Option<String>, String> {
    let original = item.original_path();
    match std::fs::symlink_metadata(&original) {
        Ok(_) => return Ok(Some(original.to_string_lossy().into_owned())),
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(format!("{}: {error}", original.display())),
    }
    match os_limited::restore_all([item]) {
        Ok(()) => Ok(None),
        Err(trash::Error::RestoreCollision { path, .. }) => {
            Ok(Some(path.to_string_lossy().into_owned()))
        }
        Err(error) => Err(format_trash_error(error)),
    }
}

pub(super) fn mutate(
    ids: Vec<String>,
    restoring: bool,
) -> Result<Vec<TrashMutationResult>, String> {
    let _guard = MUTATION.lock().unwrap_or_else(PoisonError::into_inner);
    let mut by_id: HashMap<_, _> = list()?.into_iter().map(|item| (id(&item), item)).collect();
    let purge_result = if restoring {
        Ok(HashSet::new())
    } else {
        let selected: Vec<_> = ids.iter().filter_map(|id| by_id.get(id)).collect();
        purge(&selected)
    };
    Ok(ids
        .into_iter()
        .map(|id| {
            let result = match by_id.remove(&id) {
                Some(item) if restoring => restore(item),
                Some(_) => purge_result
                    .as_ref()
                    .map_err(Clone::clone)
                    .and_then(|remaining| {
                        if remaining.contains(&id) {
                            Err("The item could not be removed from the Recycle Bin".into())
                        } else {
                            Ok(None)
                        }
                    }),
                None => Err("This item is no longer in the trash".into()),
            };
            match result {
                Ok(Some(path)) => TrashMutationResult::Conflict { id, path },
                Ok(None) => TrashMutationResult::Done { id },
                Err(message) => TrashMutationResult::Error { id, message },
            }
        })
        .collect())
}

pub(super) fn empty() -> Result<(), String> {
    let _guard = MUTATION.lock().unwrap_or_else(PoisonError::into_inner);
    let items = list()?;
    if purge(&items.iter().collect::<Vec<_>>())?.is_empty() {
        Ok(())
    } else {
        Err("Some items could not be removed from the Recycle Bin".into())
    }
}

fn purge(items: &[&TrashItem]) -> Result<HashSet<String>, String> {
    if items.is_empty() {
        return Ok(HashSet::new());
    }
    let ids: HashSet<_> = items.iter().map(|item| id(item)).collect();
    os_limited::purge_all(items.iter().copied()).map_err(format_trash_error)?;
    Ok(list()?
        .iter()
        .map(id)
        .filter(|id| ids.contains(id))
        .collect())
}

pub(super) fn count() -> Result<usize, String> {
    list().map(|items| items.len())
}

pub(super) fn watch(app: AppHandle) {
    use std::time::Duration;

    let mut previous = None;
    loop {
        if let Ok(items) = list() {
            let current: HashSet<_> = items.iter().map(id).collect();
            if previous
                .as_ref()
                .is_some_and(|previous| *previous != current)
            {
                let _ = app.emit(CHANGED, ());
            }
            previous = Some(current);
        }
        std::thread::sleep(Duration::from_secs(30));
    }
}
