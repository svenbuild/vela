// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use serde::Deserialize;
#[cfg(any(windows, all(target_os = "linux", not(feature = "cef"))))]
use serde::Serialize;
use std::path::Path;

#[cfg(all(target_os = "linux", not(feature = "cef")))]
pub(crate) mod gtk;

#[cfg(any(windows, all(target_os = "linux", not(feature = "cef"))))]
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum DropOperation {
    Copy,
    Move,
    Link,
}

#[cfg(unix)]
fn path_volume(path: &Path, follow_link: bool) -> Option<String> {
    use std::os::unix::fs::MetadataExt;

    let metadata = if follow_link {
        path.metadata()
    } else {
        path.symlink_metadata()
    }
    .ok()?;
    Some(metadata.dev().to_string())
}

#[cfg(windows)]
fn path_volume(path: &Path, follow_link: bool) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::MAX_PATH;
    use windows::Win32::Storage::FileSystem::{
        GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
    };

    // Resolve ancestors, but keep a selected symlink or junction on its own volume.
    let resolved = if follow_link {
        path.canonicalize().ok()?
    } else {
        path.parent()?.canonicalize().ok()?
    };
    let wide_path = resolved
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let mut root = vec![0; wide_path.len() + 1];
    let mut volume = [0; MAX_PATH as usize];
    unsafe {
        GetVolumePathNameW(PCWSTR(wide_path.as_ptr()), &mut root).ok()?;
        if GetVolumeNameForVolumeMountPointW(PCWSTR(root.as_ptr()), &mut volume).is_ok() {
            return Some(
                String::from_utf16_lossy(&volume)
                    .trim_end_matches('\0')
                    .to_ascii_lowercase(),
            );
        }
    }
    Some(
        String::from_utf16_lossy(&root)
            .trim_end_matches('\0')
            .to_lowercase(),
    )
}

#[tauri::command]
pub(crate) async fn get_file_drag_volumes(
    paths: Vec<String>,
    follow_link: bool,
) -> Vec<Option<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        paths
            .iter()
            .map(|path| path_volume(Path::new(path), follow_link))
            .collect()
    })
    .await
    .unwrap_or_default()
}

#[cfg(any(windows, all(target_os = "linux", not(feature = "cef"))))]
#[derive(Clone, Copy, Serialize)]
pub(crate) struct DragPosition {
    pub(crate) x: f64,
    pub(crate) y: f64,
}

#[cfg(any(windows, all(target_os = "linux", not(feature = "cef"))))]
#[derive(Clone, Serialize)]
pub(crate) struct DragPayload {
    pub(crate) position: DragPosition,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) paths: Option<Vec<String>>,
    pub(crate) operation: Option<DropOperation>,
    #[serde(rename = "moveTargetPath", skip_serializing_if = "Option::is_none")]
    pub(crate) move_target_path: Option<String>,
    #[serde(rename = "dragId")]
    pub(crate) drag_id: u32,
    #[cfg(target_os = "linux")]
    #[serde(rename = "gtkWidgetCoordinates")]
    pub(crate) gtk_widget_coordinates: bool,
}

#[derive(Deserialize)]
pub(crate) struct DropRegion {
    path: String,
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

#[derive(Default)]
struct NativeDragTarget {
    id: u32,
    same_volume: Option<DropRegion>,
}

static NATIVE_TARGET: std::sync::Mutex<NativeDragTarget> =
    std::sync::Mutex::new(NativeDragTarget {
        id: 0,
        same_volume: None,
    });

#[cfg(any(windows, all(target_os = "linux", not(feature = "cef"))))]
pub(crate) fn reset_target() {
    let mut target = NATIVE_TARGET.lock().unwrap();
    target.id = target.id.wrapping_add(1);
    target.same_volume = None;
}

#[cfg(any(windows, all(target_os = "linux", not(feature = "cef"))))]
pub(crate) fn native_drag_id() -> u32 {
    NATIVE_TARGET.lock().unwrap().id
}

#[cfg(any(windows, all(target_os = "linux", not(feature = "cef"))))]
pub(crate) fn same_volume_target(position: DragPosition) -> Option<String> {
    NATIVE_TARGET
        .lock()
        .unwrap()
        .same_volume
        .as_ref()
        .filter(|rect| {
            position.x >= rect.left
                && position.x < rect.right
                && position.y >= rect.top
                && position.y < rect.bottom
        })
        .map(|rect| rect.path.clone())
}

#[tauri::command]
pub(crate) fn set_native_file_drop_target(drag_id: u32, same_volume: Option<DropRegion>) {
    {
        let mut target = NATIVE_TARGET.lock().unwrap();
        if target.id != drag_id {
            return;
        }
        target.same_volume = same_volume;
    }
    #[cfg(all(target_os = "linux", not(feature = "cef")))]
    ::gtk::glib::idle_add_once(move || gtk::refresh_target(drag_id));
}
