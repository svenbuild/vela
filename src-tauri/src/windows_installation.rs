// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

#[cfg(windows)]
use std::path::PathBuf;

#[cfg(windows)]
pub use vela_default_file_manager_common::{
    DEFAULT_FILE_MANAGER_DATA_DIR_NAME, DEFAULT_FILE_MANAGER_LAUNCH_TARGET_FILE_NAME,
    DEFAULT_FILE_MANAGER_REGISTRY_SNAPSHOT_FILE_NAME, FOLDER_EXPLORE_COMMAND_KEY,
    FOLDER_OPEN_COMMAND_KEY, OPEN_NEW_WINDOW_COMMAND_KEY, ROOT_REGISTRY_KEYS,
};

#[cfg(windows)]
pub const LEGACY_DEFAULT_FILE_MANAGER_DATA_DIR_NAME: &str = "Vela";

#[cfg(windows)]
pub const DEFAULT_FILE_MANAGER_LAUNCHER_FILE_NAME: &str = "vela-launcher.exe";

#[cfg(windows)]
pub fn default_file_manager_data_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|local_app_data| {
        PathBuf::from(local_app_data).join(DEFAULT_FILE_MANAGER_DATA_DIR_NAME)
    })
}

#[cfg(windows)]
pub fn legacy_default_file_manager_data_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|local_app_data| {
        PathBuf::from(local_app_data).join(LEGACY_DEFAULT_FILE_MANAGER_DATA_DIR_NAME)
    })
}

#[cfg(windows)]
pub fn deployed_launcher_path() -> Option<PathBuf> {
    default_file_manager_data_dir()
        .map(|data_dir| data_dir.join(DEFAULT_FILE_MANAGER_LAUNCHER_FILE_NAME))
}

#[cfg(windows)]
pub fn legacy_deployed_launcher_path() -> Option<PathBuf> {
    legacy_default_file_manager_data_dir()
        .map(|data_dir| data_dir.join(DEFAULT_FILE_MANAGER_LAUNCHER_FILE_NAME))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn launcher_data_directory_does_not_overlap_default_nsis_install_directory() {
        assert_ne!(
            DEFAULT_FILE_MANAGER_DATA_DIR_NAME,
            LEGACY_DEFAULT_FILE_MANAGER_DATA_DIR_NAME
        );
    }
}
