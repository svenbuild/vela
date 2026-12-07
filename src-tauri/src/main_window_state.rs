// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use crate::app_dirs::{self, AppDir};
use tauri::window::Color;
use tauri::{LogicalSize, Manager, PhysicalPosition, PhysicalSize, Runtime, WebviewWindow};
use tauri_plugin_window_state::{StateFlags, WindowExt};

const FALLBACK_WINDOW_WIDTH: f64 = 1280.0;
const FALLBACK_WINDOW_HEIGHT: f64 = 720.0;
const STARTUP_BACKGROUND_FILE: &str = "startup-background.txt";

pub fn state_flags() -> StateFlags {
    StateFlags::all() & !StateFlags::VISIBLE
}

pub fn restore_main_window_state<R: Runtime>(window: &WebviewWindow<R>) {
    let flags = state_flags();
    let frame_flags = StateFlags::DECORATIONS | StateFlags::POSITION | StateFlags::SIZE;

    if let Err(error) = window.restore_state(flags & frame_flags) {
        eprintln!("Failed to restore main window frame: {error}");
    }

    if let Err(error) = fit_restored_frame_to_work_area(window) {
        eprintln!("Failed to fit main window into the work area: {error}");
    }

    if let Err(error) = window.restore_state(flags & !frame_flags) {
        eprintln!("Failed to restore main window state: {error}");
    }
}

/// `#rrggbb` as an opaque colour.
fn parse_background_color(text: &str) -> Option<Color> {
    let hex = text.trim().strip_prefix('#')?;

    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }

    let channel = |start: usize| u8::from_str_radix(&hex[start..start + 2], 16).ok();
    Some(Color(channel(0)?, channel(2)?, channel(4)?, 255))
}

/// The main window is created in the page colour of the last run instead of the black of
/// tauri.conf.json. Only used on Windows: WebKitGTK showed a white window for the first frames
/// with it. See `apply_startup_webview_background` for the part the user sees.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn apply_startup_background(context: &mut tauri::Context) {
    let Some(color) = app_dirs::config_dir_without_app()
        .and_then(|folder| std::fs::read_to_string(folder.join(STARTUP_BACKGROUND_FILE)).ok())
        .and_then(|text| parse_background_color(&text))
    else {
        return;
    };

    for window in &mut context.config_mut().app.windows {
        if window.label == "main" {
            window.background_color = Some(color);
        }
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn main_window_background(config: &tauri::Config) -> Option<Color> {
    config
        .app
        .windows
        .iter()
        .find(|window| window.label == "main")
        .and_then(|window| window.background_color)
}

/// Windows draws the native colour of a transparent window with alpha 0: the desktop shows
/// through it, completely with black. The WebView2 background is opaque, and the page keeps
/// its splash transparent until the theme is applied, so the start colour goes there too, before
/// the window is shown. The page clears it again when transparency is on.
#[cfg(windows)]
pub fn apply_startup_webview_background<R: Runtime>(window: &WebviewWindow<R>) {
    if let Some(color) = main_window_background(&window.app_handle().config()) {
        if let Err(error) = window.set_background_color(Some(color)) {
            log::warn!("Failed to set the startup background: {error}");
        }
    }
}

/// The page asks for its colour to be remembered for the next start; an unchanged colour is not
/// written again. An empty colour forgets it (transparency is on).
#[tauri::command]
pub fn set_startup_background(app: tauri::AppHandle, color: String) -> Result<(), String> {
    let folder = app_dirs::resolve(&app, AppDir::Config).map_err(|error| error.to_string())?;
    save_startup_background(&folder, &color)
}

fn save_startup_background(folder: &std::path::Path, color: &str) -> Result<(), String> {
    let file = folder.join(STARTUP_BACKGROUND_FILE);

    if color.is_empty() {
        return match std::fs::remove_file(&file) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.to_string()),
            _ => Ok(()),
        };
    }

    if parse_background_color(color).is_none() {
        return Err(format!("Invalid background colour: {color}"));
    }

    if std::fs::read_to_string(&file).is_ok_and(|saved| saved.trim() == color) {
        return Ok(());
    }

    std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    std::fs::write(&file, color).map_err(|error| error.to_string())
}

fn fit_restored_frame_to_work_area<R: Runtime>(window: &WebviewWindow<R>) -> tauri::Result<()> {
    let monitor = match window.current_monitor()? {
        Some(monitor) => monitor,
        None => match window.primary_monitor()? {
            Some(monitor) => monitor,
            None => return Ok(()),
        },
    };
    let work_area = monitor.work_area();
    let inner_size = window.inner_size()?;

    if !frame_exceeds_work_area(inner_size, work_area.size) {
        return Ok(());
    }

    let configured_size: PhysicalSize<u32> =
        configured_window_size(window).to_physical(monitor.scale_factor());

    window.set_size(PhysicalSize::new(
        configured_size.width.min(work_area.size.width),
        configured_size.height.min(work_area.size.height),
    ))?;

    let outer_size = window.outer_size()?;

    window.set_position(PhysicalPosition::new(
        centered_offset(work_area.position.x, work_area.size.width, outer_size.width),
        centered_offset(
            work_area.position.y,
            work_area.size.height,
            outer_size.height,
        ),
    ))?;

    Ok(())
}

fn frame_exceeds_work_area(
    inner_size: PhysicalSize<u32>,
    work_area_size: PhysicalSize<u32>,
) -> bool {
    inner_size.width > work_area_size.width || inner_size.height > work_area_size.height
}

fn centered_offset(work_area_start: i32, work_area_length: u32, window_length: u32) -> i32 {
    work_area_start + (i64::from(work_area_length) - i64::from(window_length)).max(0) as i32 / 2
}

fn configured_window_size<R: Runtime>(window: &WebviewWindow<R>) -> LogicalSize<f64> {
    window
        .config()
        .app
        .windows
        .iter()
        .find(|window_config| window_config.label == window.label())
        .map(|window_config| LogicalSize::new(window_config.width, window_config.height))
        .unwrap_or(LogicalSize::new(
            FALLBACK_WINDOW_WIDTH,
            FALLBACK_WINDOW_HEIGHT,
        ))
}

#[cfg(test)]
mod tests {
    use super::{
        centered_offset, frame_exceeds_work_area, main_window_background, parse_background_color,
        save_startup_background, STARTUP_BACKGROUND_FILE,
    };
    use tauri::window::Color;
    use tauri::PhysicalSize;

    #[test]
    fn background_color_needs_a_full_hex_code() {
        assert_eq!(
            parse_background_color("#EFF1F5\n"),
            Some(Color(239, 241, 245, 255))
        );
        assert_eq!(parse_background_color("#000000"), Some(Color(0, 0, 0, 255)));
        assert_eq!(parse_background_color("EFF1F5"), None);
        assert_eq!(parse_background_color("#EFF"), None);
        assert_eq!(parse_background_color("#EFF1F5FF"), None);
        assert_eq!(parse_background_color("#GGGGGG"), None);
        assert_eq!(parse_background_color("#+12345"), None);
        assert_eq!(parse_background_color(""), None);
    }

    #[test]
    fn startup_webview_background_is_the_main_window_colour() {
        let mut config = tauri::Config::default();
        assert_eq!(main_window_background(&config), None);

        for (label, color) in [
            ("quick-view", Color(1, 2, 3, 255)),
            ("main", Color(0, 0, 0, 255)),
        ] {
            config.app.windows.push(tauri::utils::config::WindowConfig {
                label: label.into(),
                background_color: Some(color),
                ..Default::default()
            });
        }
        assert_eq!(main_window_background(&config), Some(Color(0, 0, 0, 255)));
    }

    #[test]
    fn frame_that_fits_the_work_area_is_kept() {
        assert!(!frame_exceeds_work_area(
            PhysicalSize::new(1280, 720),
            PhysicalSize::new(3440, 1354),
        ));
        assert!(!frame_exceeds_work_area(
            PhysicalSize::new(3440, 1354),
            PhysicalSize::new(3440, 1354),
        ));
    }

    #[test]
    fn fullscreen_sized_frame_exceeds_the_work_area() {
        assert!(frame_exceeds_work_area(
            PhysicalSize::new(3440, 1440),
            PhysicalSize::new(3440, 1354),
        ));
        assert!(frame_exceeds_work_area(
            PhysicalSize::new(3441, 1000),
            PhysicalSize::new(3440, 1354),
        ));
    }

    #[test]
    fn window_is_centered_inside_the_work_area() {
        assert_eq!(centered_offset(38, 1354, 736), 347);
        assert_eq!(centered_offset(-1920, 1920, 1296), -1608);
        assert_eq!(centered_offset(0, 800, 1000), 0);
    }

    #[test]
    fn startup_background_is_saved_and_forgotten() {
        let folder =
            std::env::temp_dir().join(format!("vela-startup-background-{}", std::process::id()));
        let file = folder.join(STARTUP_BACKGROUND_FILE);

        save_startup_background(&folder, "#eff1f5").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "#eff1f5");
        assert!(save_startup_background(&folder, "red").is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "#eff1f5");

        save_startup_background(&folder, "").unwrap();
        assert!(!file.exists());
        save_startup_background(&folder, "").unwrap();

        std::fs::remove_dir_all(&folder).unwrap();
    }
}
