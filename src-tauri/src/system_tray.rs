// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::sync::atomic::{AtomicU64, Ordering};

use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, Runtime,
};

use crate::{archive, copy_move_job, delete_job, main_window};

/// The outside close request the page has not answered yet, 0 when none.
static PENDING_CLOSE: AtomicU64 = AtomicU64::new(0);
#[cfg(windows)]
static CLOSE_REQUESTS: AtomicU64 = AtomicU64::new(0);
#[cfg(windows)]
const CLOSE_ANSWER_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

fn build_tray_menu<R: Runtime>(
    app: &AppHandle<R>,
    shortcut_hint: Option<&str>,
) -> tauri::Result<Menu<R>> {
    let app_version = app.package_info().version.to_string();
    let app_name = app.package_info().name.to_string();
    let main_title_text = format!("{} – v{}", app_name, app_version);

    let show_text = match shortcut_hint {
        Some(hint) => format!("Open window ({})", hint),
        None => "Open window".to_string(),
    };
    let title_item = MenuItem::with_id(app, "title", &main_title_text, false, None::<&str>)?;
    let show_item = MenuItem::with_id(app, "show_main_window", &show_text, true, None::<&str>)?;
    let reload_item = MenuItem::with_id(
        app,
        "reload_main_window",
        "Reload window",
        true,
        None::<&str>,
    )?;
    let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;

    Menu::with_items(
        app,
        &[
            &title_item,
            &PredefinedMenuItem::separator(app)?,
            &show_item,
            &reload_item,
            &PredefinedMenuItem::separator(app)?,
            &quit_item,
        ],
    )
}

pub fn setup_system_tray(app: &AppHandle) -> tauri::Result<()> {
    let app_version = app.package_info().version.to_string();
    let app_name = app.package_info().name.to_string();
    let tooltip_text = format!("{} – v{}", app_name, app_version);

    let menu = build_tray_menu(app, None)?;

    let _tray = TrayIconBuilder::with_id("main")
        .tooltip(&tooltip_text)
        .icon(app.default_window_icon().unwrap().clone())
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            on_system_tray_event(tray.app_handle(), event);
        })
        .build(app)?;

    Ok(())
}

pub fn on_system_tray_event(app: &AppHandle, event: TrayIconEvent) {
    match event {
        TrayIconEvent::Click {
            button: tauri::tray::MouseButton::Left,
            button_state: tauri::tray::MouseButtonState::Up,
            ..
        } => {
            focus_main_window(app);
        }
        TrayIconEvent::Click {
            button: tauri::tray::MouseButton::Right,
            button_state: tauri::tray::MouseButtonState::Up,
            ..
        } => {
            // Right click handled by context menu
        }
        TrayIconEvent::Enter { .. } => {
            // Mouse entered tray icon area
        }
        TrayIconEvent::Leave { .. } => {
            // Mouse left tray icon area
        }
        _ => {}
    }
}

pub fn handle_menu_event(app: &AppHandle, event: tauri::menu::MenuEvent) {
    match event.id.as_ref() {
        "show_main_window" => show_main_window(app),
        "reload_main_window" => reload_main_window(app),
        "quit" => quit_app(app),
        _ => {}
    }
}

pub fn show_main_window(app: &AppHandle) {
    main_window::with_main_window(app, |window| {
        let _ = window.show();
        let _ = window.set_focus();
    });
}

pub fn focus_main_window(app: &AppHandle) {
    main_window::with_main_window(app, |window| {
        if window.is_minimized().unwrap_or(false) {
            let _ = window.unminimize();
        } else if window.is_focused().unwrap_or(false) {
            return;
        }
        let _ = window.show();
        let _ = window.set_focus();
    });
}

pub fn reload_main_window<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window(main_window::LABEL) {
        if let Err(error) = window.reload() {
            eprintln!("Failed to reload window: {:?}", error);
        }
    } else {
        eprintln!("Main window not found");
    }
}

#[tauri::command]
pub fn reload_webview(app: tauri::AppHandle) {
    reload_main_window(&app);
}

#[tauri::command]
pub fn update_tray_shortcut(app: tauri::AppHandle, shortcut: String) {
    if let Some(tray) = app.tray_by_id("main") {
        let shortcut_hint = if shortcut.is_empty() {
            None
        } else {
            Some(shortcut.as_str())
        };
        if let Ok(menu) = build_tray_menu(&app, shortcut_hint) {
            let _ = tray.set_menu(Some(menu));
        }
    }
}

pub fn quit_app<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    app.exit(0);
}

/// Asks the page to save its tabs and quit. A page that has not loaded or hangs does not answer,
/// so Vela then quits from here.
#[cfg(windows)]
pub fn request_close(app: &AppHandle, event: &str) {
    use tauri::Emitter;

    let id = CLOSE_REQUESTS.fetch_add(1, Ordering::SeqCst) + 1;
    PENDING_CLOSE.store(id, Ordering::SeqCst);
    let _ = app.emit_to(main_window::LABEL, event, ());
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(CLOSE_ANSWER_TIMEOUT);
        if PENDING_CLOSE
            .compare_exchange(id, 0, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            log::warn!("The page did not answer the close request, quitting from Rust");
            quit_or_hide(&app);
        }
    });
}

fn hide_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(main_window::LABEL) {
        let _ = window.hide();
    }
}

/// Hides instead while a copy, move, delete or archive job still writes.
fn quit_or_hide(app: &AppHandle) {
    if copy_move_job::has_running_jobs()
        || delete_job::has_running_jobs()
        || archive::jobs::has_running_jobs()
    {
        hide_main(app);
    } else {
        quit_app(app);
    }
}

#[tauri::command]
pub fn quit(app: AppHandle) {
    PENDING_CLOSE.store(0, Ordering::SeqCst);
    quit_or_hide(&app);
}

#[tauri::command]
pub fn hide_main_window(app: AppHandle) {
    PENDING_CLOSE.store(0, Ordering::SeqCst);
    hide_main(&app);
}
