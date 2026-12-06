// SPDX-License-Identifier: GPL-3.0-or-later

mod drives;
mod properties;
mod trash;

#[cfg(target_os = "linux")]
mod file_manager;
#[cfg(target_os = "linux")]
mod linux_fs;
#[cfg(target_os = "linux")]
pub(crate) mod mime;

#[cfg(target_os = "linux")]
const VELA_DESKTOP: (&str, &str) = ("io.github.svenbuild.Vela.desktop", "vela");

pub use drives::*;
pub use properties::*;
pub use trash::*;

#[cfg(target_os = "linux")]
pub use file_manager::*;

pub fn setup(app: &tauri::AppHandle) {
    #[cfg(not(windows))]
    if !crate::app_dirs::is_isolated() {
        trash::watch(app.clone());
    }
    #[cfg(windows)]
    let _ = app;
    #[cfg(target_os = "linux")]
    file_manager::setup(app);
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn linux_packaging_uses_the_desktop_identity() {
    use std::path::Path;
    let (desktop_id, binary) = VELA_DESKTOP;
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../packaging/linux");
    let desktop = std::fs::read_to_string(directory.join(desktop_id)).unwrap();
    let service = include_str!("../../../packaging/linux/org.freedesktop.FileManager1.service");
    assert!(desktop
        .lines()
        .any(|line| line == format!("Exec={binary} %U")));
    assert!(service
        .lines()
        .any(|line| line == format!("Exec=/usr/bin/{binary} --file-manager-service")));
}
