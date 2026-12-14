// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::sync::{
    atomic::{AtomicU64, Ordering},
    Mutex,
};

use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, Runtime,
};

use crate::{archive, copy_move_job, delete_job, main_window};

/// What a close request does once the page has saved, or did not answer in time.
/// Ordered by strength: a pending stronger action is never replaced by a weaker one.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum CloseAction {
    /// A close request from outside: hides instead while a file job still writes.
    QuitOrHide,
    Exit,
    Restart,
}

/// The close request the page has not answered yet, 0 when none.
static PENDING_CLOSE: AtomicU64 = AtomicU64::new(0);
static PENDING_ACTION: Mutex<CloseAction> = Mutex::new(CloseAction::QuitOrHide);
static CLOSE_REQUESTS: AtomicU64 = AtomicU64::new(0);
const CLOSE_ANSWER_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(8);

/// "Vela – v1.0.0". Not the product name, which is `vela-file-manager` on Linux.
fn app_title<R: Runtime>(app: &AppHandle<R>) -> String {
    format!("{} – v{}", crate::APP_NAME, app.package_info().version)
}

fn build_tray_menu<R: Runtime>(
    app: &AppHandle<R>,
    shortcut_hint: Option<&str>,
) -> tauri::Result<Menu<R>> {
    let main_title_text = app_title(app);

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
    let tooltip_text = app_title(app);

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
        "quit" => request_close(app, CloseAction::Exit),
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

/// Asks the page to save its tabs and stats, then runs `action`. A page that has not loaded or
/// hangs does not answer, so Vela then runs it from here.
pub fn request_close(app: &AppHandle, action: CloseAction) {
    use tauri::Emitter;

    if app.get_webview_window(main_window::LABEL).is_none() {
        run_close_action(app, action);
        return;
    }
    let id = CLOSE_REQUESTS.fetch_add(1, Ordering::SeqCst) + 1;
    let action = {
        let mut pending = PENDING_ACTION.lock().unwrap();
        if PENDING_CLOSE.swap(id, Ordering::SeqCst) == 0 || action > *pending {
            *pending = action;
        }
        *pending
    };
    let _ = app.emit_to(
        main_window::LABEL,
        crate::MAIN_WINDOW_CLOSE_REQUESTED_EVENT,
        serde_json::json!({ "canHide": action == CloseAction::QuitOrHide }),
    );
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(CLOSE_ANSWER_TIMEOUT);
        if PENDING_CLOSE
            .compare_exchange(id, 0, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            log::warn!("The page did not answer the close request, closing from Rust");
            run_close_action(&app, action);
        }
    });
}

fn run_close_action(app: &AppHandle, action: CloseAction) {
    match action {
        CloseAction::QuitOrHide => quit_or_hide(app),
        CloseAction::Exit => quit_app(app),
        CloseAction::Restart => app.restart(),
    }
}

fn hide_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(main_window::LABEL) {
        let _ = window.hide();
    }
}

pub(crate) fn has_running_file_jobs() -> bool {
    copy_move_job::has_running_jobs()
        || delete_job::has_running_jobs()
        || archive::jobs::has_running_jobs()
}

/// Hides instead while a copy, move, delete or archive job still writes.
fn quit_or_hide(app: &AppHandle) {
    if has_running_file_jobs() {
        hide_main(app);
    } else {
        quit_app(app);
    }
}

/// The page saved after a close request and runs its action.
#[tauri::command]
pub fn quit(app: AppHandle) {
    if PENDING_CLOSE.swap(0, Ordering::SeqCst) == 0 {
        return;
    }
    let action = *PENDING_ACTION.lock().unwrap();
    run_close_action(&app, action);
}

#[tauri::command]
pub fn hide_main_window(app: AppHandle) {
    // A quit or restart that came in meanwhile wins; the page answers it with `quit`.
    if *PENDING_ACTION.lock().unwrap() != CloseAction::QuitOrHide {
        return;
    }
    PENDING_CLOSE.store(0, Ordering::SeqCst);
    hide_main(&app);
}
