// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

//! Vela as the Open / Save dialog of other apps. On Windows the dialog DLL (file-dialog-dll)
//! runs inside the app and asks over a pipe (`server`); on Linux xdg-desktop-portal asks Vela as
//! its file chooser backend (`portal`). Each request gets a picker window here, and the user's
//! choice goes back the same way.

#[cfg(windows)]
mod integration;
#[cfg(target_os = "linux")]
#[path = "integration_linux.rs"]
mod integration;
#[cfg(target_os = "linux")]
mod portal;
#[cfg(any(windows, target_os = "linux"))]
mod remembered;
#[cfg(windows)]
mod server;
#[cfg(any(windows, target_os = "linux"))]
mod window;

use serde::Serialize;

#[cfg(windows)]
pub use vela_file_dialog_common::LAUNCH_FLAG;
/// D-Bus activation starts Vela with this when the portal asks for a dialog.
#[cfg(target_os = "linux")]
pub const LAUNCH_FLAG: &str = "--file-dialog-portal";

#[cfg(target_os = "linux")]
pub use integration::skip_unconfigured_activation;
#[cfg(target_os = "linux")]
pub use portal::claim_before_startup;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UnavailableReason {
    #[cfg(not(any(windows, target_os = "linux")))]
    UnsupportedPlatform,
    #[cfg(windows)]
    Portable,
    Isolated,
    #[cfg(windows)]
    Architecture,
    /// The portal finds no `vela.portal` (Vela is not installed from a package).
    #[cfg(target_os = "linux")]
    PortalMissing,
    /// The portal service has neither `WAYLAND_DISPLAY` nor `DISPLAY`.
    #[cfg(target_os = "linux")]
    NoDisplay,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationStatus {
    pub unavailable_reason: Option<UnavailableReason>,
    pub enabled: bool,
    /// Windows: another program already replaces the dialogs (its DLL path). Linux: Vela turned
    /// the dialogs on, but this portal configuration picks another backend now.
    pub conflicting_dialog_path: Option<String>,
    /// Linux: the portal configuration file Vela changed.
    pub config_path: Option<String>,
    /// Linux: the portal still runs with the configuration from before the last change.
    pub restart_pending: bool,
}

#[cfg(any(windows, target_os = "linux"))]
pub use sessions::*;

#[cfg(any(windows, target_os = "linux"))]
mod sessions {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Mutex;
    use std::time::Duration;

    use serde::Serialize;
    use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
    use tokio::sync::oneshot;
    use vela_file_dialog_common::{DialogMode, DialogOutcome, DialogRequest, DialogResponse};

    use super::{integration, remembered, window};

    pub const WINDOW_LABEL_PREFIX: &str = "file-dialog";
    const SESSION_EVENT: &str = "file-dialog:session";
    const SESSION_ENDED_EVENT: &str = "file-dialog:session-ended";
    /// The app's window stays disabled while its dialog waits. A cold start shows the picker in
    /// a few seconds; past this, its page is taken to have failed and the system's dialog opens.
    const PICKER_SHOW_TIMEOUT: Duration = Duration::from_secs(30);

    struct Session {
        id: u64,
        request: DialogRequest,
        start_folder: Option<String>,
        window_label: String,
        answer: Option<oneshot::Sender<DialogResponse>>,
        is_shown: bool,
        can_hand_back: bool,
    }

    #[derive(Default)]
    pub struct FileDialogState {
        sessions: Mutex<Vec<Session>>,
        next_id: AtomicU64,
    }

    #[derive(Clone, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct SessionView {
        id: u64,
        request: DialogRequest,
        start_folder: Option<String>,
        /// The system's own dialog can take over (the button for it is shown).
        can_hand_back: bool,
    }

    fn with_sessions<T>(app: &AppHandle, action: impl FnOnce(&mut Vec<Session>) -> T) -> T {
        let state = app.state::<FileDialogState>();
        let mut sessions = state
            .sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        action(&mut sessions)
    }

    pub fn is_file_dialog_window(label: &str) -> bool {
        label == WINDOW_LABEL_PREFIX || label.starts_with(&format!("{WINDOW_LABEL_PREFIX}-"))
    }

    #[cfg(windows)]
    pub fn setup(app: &AppHandle) {
        app.manage(FileDialogState::default());
        match integration::unavailable_reason() {
            None => {
                std::thread::spawn(integration::refresh_on_startup);
                super::server::start(app.clone());
            }
            Some(super::UnavailableReason::Isolated)
                if vela_file_dialog_common::e2e_pipe_name().is_some() =>
            {
                super::server::start(app.clone());
            }
            Some(_) => {}
        }
    }

    /// The portal starts Vela for a dialog and waits until it owns the name, so it is claimed
    /// before anything else.
    #[cfg(target_os = "linux")]
    pub fn setup(app: &AppHandle) {
        app.manage(FileDialogState::default());
        super::portal::setup(app);
    }

    #[cfg(target_os = "linux")]
    pub fn handle_second_instance(app: &AppHandle) {
        super::portal::handle_second_instance(app);
    }

    /// The first dialog gets the window that is kept for reuse. A second dialog at the same
    /// time (another app) gets a window of its own, closed afterwards.
    pub(super) fn open_session(
        app: &AppHandle,
        request: DialogRequest,
        can_hand_back: bool,
    ) -> Result<(u64, oneshot::Receiver<DialogResponse>), String> {
        let state = app.state::<FileDialogState>();
        let id = state.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        let start_folder = remembered::start_folder(&request);
        let (sender, receiver) = oneshot::channel();
        let window_label = with_sessions(app, |sessions| {
            let label = if sessions
                .iter()
                .any(|session| session.window_label == WINDOW_LABEL_PREFIX)
            {
                format!("{WINDOW_LABEL_PREFIX}-{id}")
            } else {
                WINDOW_LABEL_PREFIX.to_string()
            };
            sessions.push(Session {
                id,
                request,
                start_folder,
                window_label: label.clone(),
                answer: Some(sender),
                is_shown: false,
                can_hand_back,
            });
            label
        });

        match app.get_webview_window(&window_label) {
            Some(existing_window) => {
                let _ = existing_window.emit_to(window_label.as_str(), SESSION_EVENT, id);
            }
            None => {
                if let Err(error) = window::create(app, &window_label) {
                    with_sessions(app, |sessions| sessions.retain(|session| session.id != id));
                    return Err(error);
                }
            }
        }
        hand_back_if_never_shown(app.clone(), id);
        Ok((id, receiver))
    }

    fn hand_back_if_never_shown(app: AppHandle, id: u64) {
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(PICKER_SHOW_TIMEOUT).await;
            let unanswered = with_sessions(&app, |sessions| {
                let session = sessions
                    .iter_mut()
                    .find(|session| session.id == id && !session.is_shown)?;
                let filter_index = session.request.filter_index;
                session.answer.take().map(|sender| (sender, filter_index))
            });
            if let Some((sender, filter_index)) = unanswered {
                log::warn!(
                    "The file dialog picker did not show up, the system's dialog takes over"
                );
                let _ = sender.send(DialogResponse {
                    outcome: DialogOutcome::UseWindowsDialog,
                    ..DialogResponse::cancelled(filter_index)
                });
            }
        });
    }

    pub(super) fn close_session(app: &AppHandle, id: u64) {
        let Some(session) = with_sessions(app, |sessions| {
            let index = sessions.iter().position(|session| session.id == id)?;
            Some(sessions.remove(index))
        }) else {
            return;
        };
        let Some(picker_window) = app.get_webview_window(&session.window_label) else {
            return;
        };
        window::release(&picker_window);
        if session.window_label == WINDOW_LABEL_PREFIX {
            let _ = picker_window.emit_to(session.window_label.as_str(), SESSION_ENDED_EVENT, id);
        } else {
            let _ = picker_window.destroy();
        }
    }

    pub fn session_for_window(app: &AppHandle, label: &str) -> Option<SessionView> {
        with_sessions(app, |sessions| {
            sessions
                .iter()
                .find(|session| session.window_label == label)
                .map(|session| SessionView {
                    id: session.id,
                    request: session.request.clone(),
                    start_folder: session.start_folder.clone(),
                    can_hand_back: session.can_hand_back,
                })
        })
    }

    /// Counts as shown only once the window is on screen; until then the system's dialog can
    /// still take over.
    pub fn show_window(picker_window: &WebviewWindow) -> Result<(), String> {
        let app = picker_window.app_handle();
        let request = with_sessions(app, |sessions| {
            sessions
                .iter()
                .find(|session| session.window_label == picker_window.label())
                .map(|session| session.request.clone())
        })
        .ok_or_else(|| "No file dialog is waiting for this window".to_string())?;
        window::present(picker_window, &request)?;
        with_sessions(app, |sessions| {
            if let Some(session) = sessions
                .iter_mut()
                .find(|session| session.window_label == picker_window.label())
            {
                session.is_shown = true;
            }
        });
        Ok(())
    }

    /// Each dialog is answered once; later answers for it, and answers meant for an earlier
    /// dialog of the same window, are ignored.
    pub fn answer(
        picker_window: &WebviewWindow,
        session_id: u64,
        response: DialogResponse,
    ) -> Result<(), String> {
        let app = picker_window.app_handle();
        let taken = with_sessions(app, |sessions| {
            sessions
                .iter_mut()
                .find(|session| {
                    session.id == session_id && session.window_label == picker_window.label()
                })
                .and_then(|session| {
                    session
                        .answer
                        .take()
                        .map(|sender| (sender, session.request.clone()))
                })
        });
        let Some((sender, request)) = taken else {
            return Ok(());
        };

        match response.outcome {
            DialogOutcome::Picked => {
                if let Some(first_path) = response.paths.first() {
                    let folder = if request.mode == DialogMode::Folder {
                        Some(first_path.clone())
                    } else {
                        std::path::Path::new(first_path)
                            .parent()
                            .map(|parent| parent.to_string_lossy().into_owned())
                    };
                    if let Some(folder) = folder {
                        remembered::remember_folder(&request.app_executable, &folder);
                    }
                }
            }
            DialogOutcome::UseWindowsDialog | DialogOutcome::Cancelled => {}
        }
        remembered::remember_window_size(picker_window);
        let _ = sender.send(response);
        Ok(())
    }

    /// The window's own close button cancels the dialog.
    pub fn handle_close_requested(picker_window: &tauri::Window, api: &tauri::CloseRequestApi) {
        api.prevent_close();
        let app = picker_window.app_handle();
        let Some(webview_window) = app.get_webview_window(picker_window.label()) else {
            return;
        };
        let waiting_session = with_sessions(app, |sessions| {
            sessions
                .iter()
                .find(|session| session.window_label == picker_window.label())
                .map(|session| (session.id, session.request.filter_index))
        });
        match waiting_session {
            Some((session_id, filter_index)) => {
                let _ = answer(
                    &webview_window,
                    session_id,
                    DialogResponse::cancelled(filter_index),
                );
            }
            None => {
                window::release(&webview_window);
            }
        }
    }

    /// Loads the picker ahead of the first dialog, hidden, so that dialog opens at once. Only
    /// while Vela answers the dialogs: it costs a WebView of its own.
    pub fn prelaunch(app: &AppHandle) -> Result<(), String> {
        if !integration::answers_dialogs() || app.get_webview_window(WINDOW_LABEL_PREFIX).is_some()
        {
            return Ok(());
        }
        window::create(app, WINDOW_LABEL_PREFIX)
    }

    pub fn status() -> super::IntegrationStatus {
        integration::status()
    }

    #[cfg(windows)]
    pub async fn set_enabled(
        _app: &AppHandle,
        enabled: bool,
        _restart_now: bool,
    ) -> Result<super::IntegrationStatus, String> {
        integration::set_enabled(enabled)
    }

    #[cfg(target_os = "linux")]
    pub async fn set_enabled(
        app: &AppHandle,
        enabled: bool,
        restart_now: bool,
    ) -> Result<super::IntegrationStatus, String> {
        super::portal::set_enabled(app, enabled, restart_now).await
    }
}

#[tauri::command]
pub async fn file_dialog_integration_status() -> IntegrationStatus {
    #[cfg(any(windows, target_os = "linux"))]
    {
        tauri::async_runtime::spawn_blocking(status)
            .await
            .unwrap_or_default()
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    {
        IntegrationStatus {
            unavailable_reason: Some(UnavailableReason::UnsupportedPlatform),
            ..IntegrationStatus::default()
        }
    }
}

/// `restart_now` (Linux): restart the portal at once, which ends running screen shares, or leave
/// the change for the next login.
#[tauri::command]
pub async fn set_file_dialog_integration(
    app: tauri::AppHandle,
    enabled: bool,
    restart_now: Option<bool>,
) -> Result<IntegrationStatus, String> {
    #[cfg(any(windows, target_os = "linux"))]
    {
        set_enabled(&app, enabled, restart_now.unwrap_or(true)).await
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (app, enabled, restart_now);
        Err("Replacing the file dialogs is not available on this system".to_string())
    }
}

/// Async: creating a window from a synchronous command deadlocks on Windows.
#[tauri::command]
pub async fn file_dialog_prelaunch(app: tauri::AppHandle) -> Result<(), String> {
    #[cfg(any(windows, target_os = "linux"))]
    {
        prelaunch(&app)
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = app;
        Ok(())
    }
}

#[cfg(any(windows, target_os = "linux"))]
#[tauri::command]
pub fn file_dialog_get_session(window: tauri::WebviewWindow) -> Option<SessionView> {
    use tauri::Manager;
    session_for_window(window.app_handle(), window.label())
}

#[cfg(any(windows, target_os = "linux"))]
#[tauri::command]
pub fn file_dialog_show_window(window: tauri::WebviewWindow) -> Result<(), String> {
    show_window(&window)
}

#[cfg(any(windows, target_os = "linux"))]
#[tauri::command]
pub fn file_dialog_answer(
    window: tauri::WebviewWindow,
    session_id: u64,
    response: vela_file_dialog_common::DialogResponse,
) -> Result<(), String> {
    answer(&window, session_id, response)
}

#[cfg(not(any(windows, target_os = "linux")))]
#[tauri::command]
pub fn file_dialog_get_session() -> Option<()> {
    None
}

#[cfg(not(any(windows, target_os = "linux")))]
#[tauri::command]
pub fn file_dialog_show_window() -> Result<(), String> {
    Err("Replacing the file dialogs is not available on this system".to_string())
}

#[cfg(not(any(windows, target_os = "linux")))]
#[tauri::command]
pub fn file_dialog_answer() -> Result<(), String> {
    Err("Replacing the file dialogs is not available on this system".to_string())
}
