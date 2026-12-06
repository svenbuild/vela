// SPDX-License-Identifier: GPL-3.0-or-later

mod drives;
mod properties;
mod trash;

#[cfg(target_os = "linux")]
mod file_manager;
#[cfg(target_os = "linux")]
pub(crate) mod mime;

pub use drives::*;
pub use properties::*;
pub use trash::*;

#[cfg(target_os = "linux")]
pub use file_manager::*;

pub fn setup(app: &tauri::AppHandle) {
    if !crate::app_dirs::is_isolated() {
        trash::watch(app.clone());
    }
    #[cfg(target_os = "linux")]
    file_manager::setup(app);
}
