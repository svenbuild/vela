// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use super::entry_table::serialize_entries;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DirEntryLinkType {
    Symlink,
    Shortcut,
    Junction,
    Hardlink,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DirEntryLinkStatus {
    Valid,
    Broken,
    Unknown,
    Unsupported,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DirEntry {
    pub name: String,
    pub ext: Option<String>,
    pub path: String,
    pub size: u64,
    pub item_count: Option<u32>,
    pub modified_time: u64,
    pub accessed_time: u64,
    pub created_time: u64,
    pub mime: Option<String>,
    pub is_file: bool,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub is_hidden: bool,
    pub link_type: Option<DirEntryLinkType>,
    pub link_target: Option<String>,
    pub link_status: Option<DirEntryLinkStatus>,
    pub hard_link_count: Option<u64>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DirEntryLinkMetadata {
    pub path: String,
    pub link_type: Option<DirEntryLinkType>,
    pub link_target: Option<String>,
    pub link_status: Option<DirEntryLinkStatus>,
    pub hard_link_count: Option<u64>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DirEntryItemCount {
    pub path: String,
    pub item_count: u32,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct OpenedDirectoryTimes {
    pub modified_time: u64,
    pub accessed_time: u64,
    pub created_time: u64,
}

#[derive(Debug, Serialize)]
pub struct DirContents {
    pub path: String,
    #[serde(serialize_with = "serialize_entries")]
    pub entries: Vec<DirEntry>,
    pub total_count: usize,
    pub dir_count: usize,
    pub file_count: usize,
    pub opened_directory_times: OpenedDirectoryTimes,
    /// The sizes and times are the copies that Windows keeps in the folder. They can lag behind
    /// for a few files, which `get_outdated_dir_entries` returns.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub from_directory: bool,
    /// Set for a folder inside an archive.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archive: Option<ArchiveFolder>,
}

#[derive(Debug, Serialize)]
pub struct ArchiveFolder {
    /// The path of the archive.
    pub root: String,
    /// Why it cannot be changed: `rar`, `nested` or `encrypted`.
    pub read_only: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DriveInfo {
    pub name: String,
    pub path: String,
    pub mount_point: String,
    pub file_system: String,
    pub drive_type: String,
    pub total_space: u64,
    pub available_space: u64,
    pub used_space: u64,
    pub percent_used: f64,
    pub is_removable: bool,
    pub is_read_only: bool,
    pub is_mounted: bool,
    pub device_path: String,
    pub can_disconnect: Option<bool>,
    pub network_uri: Option<String>,
    /// Identifies the mount (Linux mount ID) or volume (Windows volume GUID path), so actions on
    /// a drive that changed since it was listed fail.
    pub mount_id: Option<String>,
    /// The drive can be prepared for removal (eject or power off).
    pub can_eject: bool,
}

/// Mounted drives and removable filesystems that are not mounted, from one scan.
#[derive(Debug, Serialize)]
pub struct DriveLists {
    pub mounted: Vec<DriveInfo>,
    pub unmounted: Vec<DriveInfo>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct MountableDevice {
    pub name: String,
    pub device_path: String,
    pub file_system: String,
    pub size: u64,
    pub is_removable: bool,
}
