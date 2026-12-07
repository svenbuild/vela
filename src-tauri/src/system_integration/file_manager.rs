// SPDX-License-Identifier: GPL-3.0-or-later

use super::{
    mime::{self, DIRECTORY_MIME},
    properties::strip_trailing_separators,
    VELA_DESKTOP,
};
use gtk::prelude::{GtkWindowExt, WidgetExt};
use serde::Serialize;
use std::{
    fs,
    io::ErrorKind,
    path::PathBuf,
    sync::{Mutex, PoisonError},
};
use tauri::{AppHandle, Emitter, Manager, Url};
use zbus::{connection::Builder, fdo, Connection};

const SERVICE: &str = "org.freedesktop.FileManager1";
const OBJECT: &str = "/org/freedesktop/FileManager1";
const REQUEST_EVENT: &str = "file-manager-request";
const ACTIVATION_ARG: &str = "--file-manager-service";
const MAX_PENDING_REQUESTS: usize = 32;
const MAX_ITEMS_PER_REQUEST: usize = 256;

#[derive(Default)]
struct ServiceState {
    connection: tokio::sync::Mutex<Option<Connection>>,
    requests: Mutex<Vec<FileManagerRequest>>,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileManagerRequest {
    targets: Vec<FileManagerTarget>,
    properties_paths: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FileManagerTarget {
    directory_path: String,
    selection: Vec<String>,
}

#[derive(Clone, Copy)]
enum Action {
    Open,
    Select,
    Properties,
}

fn local_path(uri: &str) -> Result<PathBuf, fdo::Error> {
    let invalid_uri = || fdo::Error::InvalidArgs(format!("Expected a local file URI: {uri}"));
    if !uri.starts_with("file:/") {
        return Err(invalid_uri());
    }
    let url = Url::parse(uri).map_err(|_| invalid_uri())?;
    if url.query().is_some() || url.fragment().is_some() {
        return Err(invalid_uri());
    }
    let path = url.to_file_path().map_err(|_| invalid_uri())?;
    if path.to_str().is_none_or(|path| path.contains('\0')) {
        return Err(invalid_uri());
    }
    Ok(path)
}

pub fn decode_cli_paths(args: &mut [String]) {
    for arg in args.iter_mut().skip(1) {
        if arg.starts_with("file://") {
            if let Ok(path) = local_path(arg) {
                *arg = path
                    .into_os_string()
                    .into_string()
                    .expect("validated UTF-8 path");
            }
        }
    }
}

fn request(action: Action, uris: &[String]) -> Result<FileManagerRequest, fdo::Error> {
    if uris.len() > MAX_ITEMS_PER_REQUEST {
        return Err(fdo::Error::LimitsExceeded(
            "Too many file manager targets".into(),
        ));
    }
    let mut request = FileManagerRequest::default();
    for uri in uris {
        let path = local_path(uri)?;
        if matches!(action, Action::Properties) {
            let path = strip_trailing_separators(path.to_str().expect("validated UTF-8 path"));
            std::fs::symlink_metadata(path)
                .map_err(|error| fdo::Error::Failed(format!("{path}: {error}")))?;
            request.properties_paths.push(path.to_owned());
            continue;
        }

        let metadata = match action {
            Action::Open => std::fs::metadata(&path),
            _ => std::fs::symlink_metadata(&path),
        }
        .map_err(|error| fdo::Error::Failed(format!("{}: {error}", path.display())))?;
        if matches!(action, Action::Open) && !metadata.is_dir() {
            return Err(fdo::Error::InvalidArgs(format!(
                "{} is not a directory",
                path.display()
            )));
        }

        let path_text = path.to_string_lossy().into_owned();
        let directory = match action {
            Action::Open => &path,
            _ => path.parent().unwrap_or(&path),
        };
        let directory_path = directory.to_string_lossy();
        let index = request
            .targets
            .iter()
            .position(|target| target.directory_path == directory_path);
        let target = match index {
            Some(index) => &mut request.targets[index],
            None => {
                request.targets.push(FileManagerTarget {
                    directory_path: directory_path.into_owned(),
                    selection: Vec::new(),
                });
                request.targets.last_mut().unwrap()
            }
        };
        if !matches!(action, Action::Open)
            && directory != path
            && !target.selection.contains(&path_text)
        {
            target.selection.push(path_text.clone());
        }
    }
    Ok(request)
}

struct FileManager(AppHandle);

impl FileManager {
    async fn dispatch(
        &self,
        action: Action,
        uris: Vec<String>,
        startup_id: &str,
    ) -> fdo::Result<()> {
        let request = tauri::async_runtime::spawn_blocking(move || request(action, &uris))
            .await
            .map_err(|error| fdo::Error::Failed(error.to_string()))??;
        let app = &self.0;
        {
            let state = app.state::<ServiceState>();
            let mut requests = state
                .requests
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if requests.len() >= MAX_PENDING_REQUESTS {
                return Err(fdo::Error::LimitsExceeded(
                    "The file manager request queue is full".into(),
                ));
            }
            requests.push(request);
        }
        focus_window(app, startup_id);
        app.emit_to(crate::main_window::LABEL, REQUEST_EVENT, ())
            .map_err(|error| fdo::Error::Failed(error.to_string()))
    }
}

fn focus_window(app: &AppHandle, startup_id: &str) {
    if startup_id.is_empty() || startup_id.contains('\0') {
        crate::system_tray::focus_main_window(app);
        return;
    }
    let app = app.clone();
    let token = startup_id.to_owned();
    let _ = app.clone().run_on_main_thread(move || {
        crate::main_window::with_main_window(&app, move |window| {
            if let Ok(window) = window.gtk_window() {
                // GTK passes this token to the window's Wayland or X11 backend.
                window.realize();
                window.set_startup_id(&token);
                window.present();
            }
        });
    });
}

#[zbus::interface(name = "org.freedesktop.FileManager1")]
impl FileManager {
    async fn show_folders(&self, uris: Vec<String>, startup_id: &str) -> fdo::Result<()> {
        self.dispatch(Action::Open, uris, startup_id).await
    }

    async fn show_items(&self, uris: Vec<String>, startup_id: &str) -> fdo::Result<()> {
        self.dispatch(Action::Select, uris, startup_id).await
    }

    async fn show_item_properties(&self, uris: Vec<String>, startup_id: &str) -> fdo::Result<()> {
        self.dispatch(Action::Properties, uris, startup_id).await
    }
}

fn config_file(name: &str) -> Result<PathBuf, String> {
    dirs::config_dir()
        .map(|dir| {
            dir.join(VELA_DESKTOP.0.trim_end_matches(".desktop"))
                .join(name)
        })
        .ok_or_else(|| "Could not locate the configuration directory".into())
}

fn activation_path() -> Result<PathBuf, String> {
    dirs::data_dir()
        .map(|dir| {
            dir.join("dbus-1/services")
                .join(format!("{SERVICE}.service"))
        })
        .ok_or_else(|| "Could not locate the data directory".into())
}

fn activation_file() -> Option<String> {
    let executable = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok())?;
    let executable = executable.to_str()?;
    if executable.contains(['\'', '\\', '\n']) {
        return None;
    }
    Some(format!(
        "[D-BUS Service]\nName={SERVICE}\nExec='{executable}' {ACTIVATION_ARG}\n"
    ))
}

fn is_own_activation_file(content: &str) -> bool {
    content
        .lines()
        .any(|line| line.starts_with("Exec=") && line.ends_with(&format!(" {ACTIVATION_ARG}")))
}

fn read_optional(path: &std::path::Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(content) => Ok(Some(content)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

fn remove_optional(path: &std::path::Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

/// Lets the session bus start Vela for FileManager1 calls. Another provider's file is kept.
fn install_activation() -> Result<(), String> {
    let path = activation_path()?;
    let Some(content) = activation_file() else {
        return Ok(());
    };
    match read_optional(&path)? {
        Some(existing) if existing == content || !is_own_activation_file(&existing) => Ok(()),
        _ => crate::utils::write_file_atomically(&path, content.as_bytes()),
    }
}

fn remove_activation() -> Result<(), String> {
    let path = activation_path()?;
    match read_optional(&path)? {
        Some(existing) if is_own_activation_file(&existing) => remove_optional(&path),
        _ => Ok(()),
    }
}

fn is_default() -> Result<bool, String> {
    Ok(mime::query_default(DIRECTORY_MIME)?.as_deref() == Some(VELA_DESKTOP.0))
}

/// Drops Vela from the user's directory default when no previous handler is known.
fn without_vela_default(mimeapps: &str) -> String {
    let mut section = "";
    let mut result = String::new();
    for line in mimeapps.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            section = trimmed;
        } else if section == "[Default Applications]" {
            if let Some(handlers) = trimmed.strip_prefix(&format!("{DIRECTORY_MIME}=")) {
                let rest: Vec<_> = handlers
                    .split(';')
                    .filter(|handler| !handler.is_empty() && *handler != VELA_DESKTOP.0)
                    .collect();
                if !rest.is_empty() {
                    result.push_str(&format!("{DIRECTORY_MIME}={};\n", rest.join(";")));
                }
                continue;
            }
        }
        result.push_str(line);
        result.push('\n');
    }
    result
}

fn restore_previous_default(previous: Option<String>) -> Result<(), String> {
    if let Some(previous) = previous.filter(|previous| {
        previous != VELA_DESKTOP.0 && crate::open_with::find_linux_desktop_file(previous).is_some()
    }) {
        return mime::set_default(&previous, DIRECTORY_MIME);
    }
    let path = dirs::config_dir()
        .ok_or("Could not locate the configuration directory")?
        .join("mimeapps.list");
    if let Some(content) = read_optional(&path)? {
        crate::utils::write_file_atomically(&path, without_vela_default(&content).as_bytes())?;
    }
    Ok(())
}

fn apply_default(enabled: bool) -> Result<(), String> {
    let previous_path = config_file("previous-directory-handler")?;
    if enabled {
        if !is_default()? {
            match mime::query_default(DIRECTORY_MIME)? {
                Some(previous) => {
                    crate::utils::write_file_atomically(&previous_path, previous.as_bytes())?
                }
                None => remove_optional(&previous_path)?,
            }
        }
        mime::set_default(VELA_DESKTOP.0, DIRECTORY_MIME)?;
        if let Err(error) = install_activation() {
            log::warn!("Could not install the {SERVICE} activation file: {error}");
        }
        return Ok(());
    }
    let previous = read_optional(&previous_path)?.map(|previous| previous.trim().to_owned());
    restore_previous_default(previous)?;
    if is_default()? {
        return Err(format!(
            "{} is still the default for {DIRECTORY_MIME}",
            VELA_DESKTOP.0
        ));
    }
    remove_optional(&previous_path)?;
    remove_activation()
}

pub fn skip_unconfigured_activation() -> bool {
    std::env::args().skip(1).any(|arg| arg == ACTIVATION_ARG) && !is_default().unwrap_or(false)
}

async fn claim(app: &AppHandle) -> Result<Connection, String> {
    let connection = Builder::session()
        .and_then(|builder| builder.serve_at(OBJECT, FileManager(app.clone())))
        .map_err(|error| error.to_string())?
        .build()
        .await
        .map_err(|error| error.to_string())?;
    // Let the bus hand us the name when the current owner exits, without replacing it.
    connection
        .request_name_with_flags(SERVICE, enumflags2::BitFlags::empty())
        .await
        .map_err(|error| format!("Could not register {SERVICE}: {error}"))?;
    // dbus-broker only sees new activation files after a reload.
    if let Ok(proxy) = fdo::DBusProxy::new(&connection).await {
        let _ = proxy.reload_config().await;
    }
    Ok(connection)
}

pub(super) fn setup(app: &AppHandle) {
    app.manage(ServiceState::default());
    if crate::app_dirs::is_isolated() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<ServiceState>();
        let mut connection = state.connection.lock().await;
        let default = tauri::async_runtime::spawn_blocking(|| {
            let default = is_default().unwrap_or(false);
            // A package update can move the executable.
            if let Err(error) = default.then(install_activation).unwrap_or(Ok(())) {
                log::warn!("Could not update the {SERVICE} activation file: {error}");
            }
            default
        })
        .await
        .unwrap_or(false);
        if default {
            match claim(&app).await {
                Ok(claimed) => *connection = Some(claimed),
                Err(error) => log::warn!("{error}"),
            }
        }
    });
}

pub fn is_linux_default_file_manager() -> Result<bool, String> {
    is_default()
}

pub async fn set_linux_default_file_manager(
    app: &AppHandle,
    enabled: bool,
) -> Result<bool, String> {
    let state = app.state::<ServiceState>();
    let mut connection = state.connection.lock().await;
    tauri::async_runtime::spawn_blocking(move || apply_default(enabled))
        .await
        .map_err(|error| error.to_string())??;
    if enabled && connection.is_none() {
        match claim(app).await {
            Ok(claimed) => *connection = Some(claimed),
            Err(error) => log::warn!("{error}"),
        }
    } else if !enabled {
        if let Some(claimed) = connection.take() {
            if let Err(error) = claimed.release_name(SERVICE).await {
                log::warn!("Could not release {SERVICE}: {error}");
            }
        }
    }
    tauri::async_runtime::spawn_blocking(is_default)
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub fn take_file_manager_requests(window: tauri::WebviewWindow) -> Vec<FileManagerRequest> {
    if window.label() != crate::main_window::LABEL {
        return Vec::new();
    }
    let state = window.state::<ServiceState>();
    let mut requests = state
        .requests
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    std::mem::take(&mut *requests)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn show_items_selects_files_and_directories_in_their_parent() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("one #.txt");
        let folder = temp.path().join("folder");
        std::fs::write(&file, []).unwrap();
        std::fs::create_dir(&folder).unwrap();
        let uris = [&file, &folder].map(|path| Url::from_file_path(path).unwrap().into());
        let request = super::request(Action::Select, &uris).unwrap();
        assert_eq!(request.targets.len(), 1);
        assert_eq!(
            request.targets[0].directory_path,
            temp.path().to_str().unwrap()
        );
        assert_eq!(
            request.targets[0].selection,
            [file.to_str().unwrap(), folder.to_str().unwrap()]
        );
        assert!(super::request(Action::Open, &uris[..1]).is_err());
        assert_eq!(
            super::request(Action::Open, &uris[1..]).unwrap().targets[0].directory_path,
            folder.to_str().unwrap()
        );
    }

    #[test]
    fn show_properties_keeps_links_and_skips_navigation_targets() {
        let temp = tempfile::tempdir().unwrap();
        let link = temp.path().join("link");
        std::os::unix::fs::symlink("missing", &link).unwrap();
        let uri = Url::from_file_path(&link).unwrap().to_string();
        let request = super::request(Action::Properties, &[format!("{uri}/"), uri]).unwrap();
        assert_eq!(request.properties_paths, [link.to_str().unwrap(); 2]);
        assert!(request.targets.is_empty());
    }

    #[test]
    fn desktop_launch_arguments_accept_paths_and_file_urls() {
        let mut args =
            ["vela", "file:///tmp/data%20folder", "/etc", "file:relative"].map(str::to_string);
        decode_cli_paths(&mut args);
        assert_eq!(args, ["vela", "/tmp/data folder", "/etc", "file:relative"]);
    }

    #[test]
    fn reset_drops_only_the_vela_directory_default() {
        let vela = VELA_DESKTOP.0;
        let mimeapps = format!(
            "[Added Associations]\ninode/directory={vela};\n\n[Default Applications]\ninode/directory={vela};thunar.desktop;\ntext/plain=editor.desktop\n"
        );
        assert_eq!(
            without_vela_default(&mimeapps),
            format!("[Added Associations]\ninode/directory={vela};\n\n[Default Applications]\ninode/directory=thunar.desktop;\ntext/plain=editor.desktop\n")
        );
        assert_eq!(
            without_vela_default(&format!("[Default Applications]\ninode/directory={vela}\n")),
            "[Default Applications]\n"
        );
    }

    #[test]
    fn activation_file_is_recognised_as_vela() {
        assert!(is_own_activation_file(&activation_file().unwrap()));
        assert!(is_own_activation_file(include_str!(
            "../../../packaging/linux/org.freedesktop.FileManager1.service"
        )));
        assert!(!is_own_activation_file(
            "[D-BUS Service]\nName=org.freedesktop.FileManager1\nExec=/usr/bin/nautilus --gapplication-service\n"
        ));
    }

    #[test]
    fn only_accepts_local_file_uris() {
        assert_eq!(
            local_path("file://localhost/tmp/with%20space").unwrap(),
            PathBuf::from("/tmp/with space")
        );
        assert!(local_path("file://somehost/tmp/sample").is_err());
        assert!(local_path("https://example.org/hosts").is_err());
        assert!(local_path("file:///tmp/a%00b").is_err());
    }
}
