// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

//! WebKitGTK starts GStreamer on the page thread the first time a page uses video or audio.
//! Without a current plugin registry that freezes the page for 1 to 5 s. The AppImage is
//! mounted in a new folder on every launch, so GStreamer would take all its plugins for new ones
//! each time; a link at a fixed place keeps the registry current. Before the first video
//! thumbnail, a short child process builds the registry if it is missing or old.

#[cfg(target_os = "linux")]
use crate::app_dirs::INSTALLED_IDENTIFIER;
#[cfg(target_os = "linux")]
use std::path::{Path, PathBuf};

#[cfg(target_os = "linux")]
const WARMUP_ARG: &str = "--warm-media-registry";

/// In the child process: starts GStreamer once, which writes the registry, and returns true.
#[cfg(target_os = "linux")]
pub fn run_if_requested() -> bool {
    if std::env::args().nth(1).as_deref() != Some(WARMUP_ARG) {
        return false;
    }
    type InitCheck = unsafe extern "C" fn(
        *mut libc::c_int,
        *mut *mut *mut libc::c_char,
        *mut *mut libc::c_void,
    ) -> libc::c_int;
    // SAFETY: gst_init_check accepts null arguments and is the documented entry point.
    unsafe {
        let library = libc::dlopen(c"libgstreamer-1.0.so.0".as_ptr(), libc::RTLD_NOW);
        if !library.is_null() {
            let symbol = libc::dlsym(library, c"gst_init_check".as_ptr());
            if !symbol.is_null() {
                let init = std::mem::transmute::<*mut libc::c_void, InitCheck>(symbol);
                init(
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                );
            }
        }
    }
    true
}

/// Below the AppImage's folder; its start script points GStreamer there.
#[cfg(target_os = "linux")]
const PLUGIN_FOLDER: &str = "usr/lib/gstreamer-1.0";

/// The plugins of the running AppImage.
#[cfg(target_os = "linux")]
fn appimage_plugins() -> Option<PathBuf> {
    if !crate::app_dirs::running_as_appimage() {
        return None;
    }
    let plugins = Path::new(&std::env::var_os("APPDIR")?).join(PLUGIN_FOLDER);
    plugins.is_dir().then_some(plugins)
}

/// The user's own runtime folder. Plugins are loaded from there, so nobody else may write to it.
#[cfg(target_os = "linux")]
fn private_runtime_dir() -> Option<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let dir = dirs::runtime_dir()?;
    let metadata = dir.metadata().ok()?;
    // SAFETY: geteuid has no conditions.
    let is_private = metadata.uid() == unsafe { libc::geteuid() } && metadata.mode() & 0o077 == 0;
    // GStreamer separates folders with a colon.
    (is_private && !dir.to_string_lossy().contains(':')).then_some(dir)
}

/// Links the plugins at a fixed place in `dir`. The link belongs to the first Vela until it ends,
/// which is as long as the returned file is open; another Vela gets nothing.
#[cfg(target_os = "linux")]
fn link_plugins(dir: &Path, plugins: &Path) -> Option<(PathBuf, std::fs::File)> {
    let link = dir.join(format!("{INSTALLED_IDENTIFIER}.gstreamer"));
    let lock = std::fs::File::create(link.with_extension("gstreamer.lock")).ok()?;
    lock.try_lock().ok()?;
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(plugins, &link).ok()?;
    Some((link, lock))
}

/// Makes GStreamer look for the AppImage's plugins at a fixed place. Must run before other threads
/// start. When it is not possible, the plugins are found as the start script of the AppImage set it.
#[cfg(target_os = "linux")]
pub fn use_fixed_plugin_folder() {
    let (Some(plugins), Some(dir), Some(cache)) =
        (appimage_plugins(), private_runtime_dir(), dirs::cache_dir())
    else {
        return;
    };
    let Some((link, lock)) = link_plugins(&dir, &plugins) else {
        // Set by the Vela that started this one, for its own plugins.
        std::env::remove_var("GST_REGISTRY_1_0");
        return;
    };
    // Held until this process ends.
    std::mem::forget(lock);
    std::env::set_var("GST_PLUGIN_SYSTEM_PATH_1_0", &link);
    std::env::set_var("GST_PLUGIN_PATH_1_0", &link);
    // The common registry is written again by every program with other plugins.
    let registry = cache
        .join(INSTALLED_IDENTIFIER)
        .join("gstreamer-registry.bin");
    std::env::set_var("GST_REGISTRY_1_0", registry);
}

#[cfg(target_os = "linux")]
static WARMED: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();

/// Builds the GStreamer registry once per session before the page decodes video.
#[tauri::command]
pub async fn prepare_video_decoding() {
    #[cfg(target_os = "linux")]
    WARMED
        .get_or_init(|| async {
            let _ = tauri::async_runtime::spawn_blocking(|| {
                let Ok(exe) = std::env::current_exe() else {
                    return;
                };
                let _ = crate::process_runner::run_command_blocking(
                    &exe.to_string_lossy(),
                    &[WARMUP_ARG],
                    std::time::Duration::from_secs(30),
                );
            })
            .await;
        })
        .await;
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn the_link_belongs_to_the_first_vela_until_it_ends() {
        let temp = tempfile::tempdir().unwrap();
        let [first, second] = ["first", "second"].map(|name| temp.path().join(name));
        let (link, lock) = link_plugins(temp.path(), &first).unwrap();
        assert_eq!(std::fs::read_link(&link).unwrap(), first);

        assert!(link_plugins(temp.path(), &second).is_none());
        assert_eq!(std::fs::read_link(&link).unwrap(), first);

        drop(lock);
        let (same_link, _lock) = link_plugins(temp.path(), &second).unwrap();
        assert_eq!(same_link, link);
        assert_eq!(std::fs::read_link(&link).unwrap(), second);
    }
}
