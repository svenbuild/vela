// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use crate::utils::normalize_path;
use serde::Serialize;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::sync::Semaphore;
use tokio::time::{self, error::Elapsed};

const MAX_IN_FLIGHT_PATH_EXISTS_CHECKS: usize = 4;

fn path_exists_semaphore() -> Arc<Semaphore> {
    static SEMAPHORE: OnceLock<Arc<Semaphore>> = OnceLock::new();
    SEMAPHORE
        .get_or_init(|| Arc::new(Semaphore::new(MAX_IN_FLIGHT_PATH_EXISTS_CHECKS)))
        .clone()
}

pub fn get_parent_dir(path: String) -> Option<String> {
    Path::new(&path)
        .parent()
        .and_then(|parent| parent.to_str())
        .map(normalize_path)
}

pub fn path_exists(path: String) -> bool {
    Path::new(&path).exists()
}

pub async fn path_exists_with_timeout(path: String, timeout_ms: u64) -> Option<bool> {
    probe_path(timeout_ms, move || Path::new(&path).exists())
        .await
        .ok()
        .flatten()
}

async fn probe_path<T: Send + 'static>(
    timeout_ms: u64,
    probe: impl FnOnce() -> T + Send + 'static,
) -> Result<Option<T>, Elapsed> {
    time::timeout(Duration::from_millis(timeout_ms), async move {
        let permit = path_exists_semaphore().acquire_owned().await.ok()?;
        tauri::async_runtime::spawn_blocking(move || {
            let _permit = permit;
            probe()
        })
        .await
        .ok()
    })
    .await
}

#[derive(Serialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum FavoritePathProbe {
    Resolved { is_file: bool },
    Missing,
    TimedOut,
    Unavailable,
}

fn favorite_path_type(path: &Path) -> FavoritePathProbe {
    let metadata = fs::metadata(path).or_else(|error| {
        if error.kind() == ErrorKind::NotFound {
            // A broken link still exists and can be opened in its parent folder.
            fs::symlink_metadata(path)
        } else {
            Err(error)
        }
    });
    match metadata {
        Ok(metadata) => FavoritePathProbe::Resolved {
            is_file: metadata.is_file(),
        },
        Err(error) if error.kind() == ErrorKind::NotFound => FavoritePathProbe::Missing,
        Err(_) => FavoritePathProbe::Unavailable,
    }
}

pub async fn probe_favorite_path(path: String) -> FavoritePathProbe {
    match probe_path(2500, move || favorite_path_type(Path::new(&path))).await {
        Ok(Some(result)) => result,
        Ok(None) => FavoritePathProbe::Unavailable,
        Err(_) => FavoritePathProbe::TimedOut,
    }
}
