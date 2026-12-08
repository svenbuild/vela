// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

//! WebKitGTK starts GStreamer on the page thread the first time a page uses video. Without
//! a current plugin registry that takes about 3 s and freezes the page; the AppImage hits
//! it on every launch, because its plugin folder moves. A short child process builds the
//! registry first, so the page only reads it.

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
