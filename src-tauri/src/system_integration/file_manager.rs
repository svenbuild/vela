// SPDX-License-Identifier: GPL-3.0-or-later

use super::{
    mime::{self, DIRECTORY_MIME},
    properties::strip_trailing_separators,
    VELA_DESKTOP,
};
use gtk::prelude::{GtkWindowExt, WidgetExt};
use serde::Serialize;
use std::{
    ffi::OsStr,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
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

/// Error code the settings page shows as a translated message.
pub const MIMEAPPS_SYMLINK_ERROR: &str = "mimeapps-list-is-symlink";

/// The Nix wrapper `bin/vela` of `bin/.vela-wrapped`.
fn wrapper_of(executable: &Path) -> Option<PathBuf> {
    let name = executable.file_name()?.to_str()?;
    let name = name.strip_prefix('.')?.strip_suffix("-wrapped")?;
    Some(executable.with_file_name(name))
}

/// A `vela` on PATH that leads to this executable survives package updates.
fn stable_executable(current: &Path, path_var: Option<&OsStr>) -> PathBuf {
    let targets: Vec<PathBuf> = [Some(current.to_path_buf()), wrapper_of(current)]
        .into_iter()
        .flatten()
        .filter_map(|path| path.canonicalize().ok())
        .collect();
    path_var
        .into_iter()
        .flat_map(std::env::split_paths)
        .map(|dir| dir.join(VELA_DESKTOP.1))
        .find(|candidate| {
            candidate
                .canonicalize()
                .is_ok_and(|target| targets.contains(&target))
        })
        .unwrap_or_else(|| current.to_path_buf())
}

fn service_file(executable: &Path) -> Result<String, String> {
    let executable_text = executable
        .to_str()
        .filter(|path| !path.contains(['\'', '\\', '\n']))
        .ok_or_else(|| {
            format!(
                "The path {} cannot be used in a D-Bus service file",
                executable.display()
            )
        })?;
    Ok(format!(
        "[D-BUS Service]\nName={SERVICE}\nExec='{executable_text}' {ACTIVATION_ARG}\n"
    ))
}

fn activation_file() -> Result<String, String> {
    let executable = match std::env::var_os("APPIMAGE") {
        Some(appimage) => PathBuf::from(appimage),
        None => stable_executable(
            &std::env::current_exe().map_err(|error| error.to_string())?,
            std::env::var_os("PATH").as_deref(),
        ),
    };
    service_file(&executable)
}

fn is_own_activation_file(content: &str) -> bool {
    content
        .lines()
        .any(|line| line.starts_with("Exec=") && line.ends_with(&format!(" {ACTIVATION_ARG}")))
}

fn read_optional(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(content) => Ok(Some(content)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

fn remove_optional(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

/// Lets the session bus start Vela for FileManager1 calls and returns whether the file changed.
/// Another provider's file is kept; the settings page reports it.
fn install_activation() -> Result<bool, String> {
    let path = activation_path()?;
    let content = activation_file()?;
    match read_optional(&path)? {
        Some(existing) if existing == content || !is_own_activation_file(&existing) => Ok(false),
        _ => crate::utils::write_file_atomically(&path, content.as_bytes()).map(|()| true),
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

fn mimeapps_path() -> Result<PathBuf, String> {
    dirs::config_dir()
        .map(|dir| dir.join("mimeapps.list"))
        .ok_or_else(|| "Could not locate the configuration directory".into())
}

/// Tools like home-manager link this file; writing it would replace their link.
fn ensure_mimeapps_writable(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => Err(MIMEAPPS_SYMLINK_ERROR.into()),
        _ => Ok(()),
    }
}

/// Drops Vela from the directory default and keeps the rest of the file.
/// Also tells whether Vela was the user's first choice there.
fn without_vela_default(mimeapps: &str) -> (String, bool) {
    let mut section = "";
    let mut result = String::new();
    let mut vela_first = false;
    for line in mimeapps.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            section = trimmed;
        } else if section == "[Default Applications]" {
            if let Some(handlers) = trimmed.strip_prefix(&format!("{DIRECTORY_MIME}=")) {
                let handlers: Vec<_> = handlers
                    .split(';')
                    .filter(|handler| !handler.is_empty())
                    .collect();
                vela_first |= handlers.first() == Some(&VELA_DESKTOP.0);
                let rest: Vec<_> = handlers
                    .into_iter()
                    .filter(|handler| *handler != VELA_DESKTOP.0)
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
    (result, vela_first)
}

/// Restores the saved handler only while Vela still is the default, so a newer choice stays.
fn should_restore(vela_was_default: bool, current: Option<&str>, previous: &str) -> bool {
    current != Some(previous)
        && (vela_was_default || current.is_none_or(|current| current == VELA_DESKTOP.0))
}

fn restore_previous_default(previous: Option<&str>) -> Result<(), String> {
    let path = mimeapps_path()?;
    let mut vela_was_default = false;
    if let Some(content) = read_optional(&path)? {
        let (updated, vela_first) = without_vela_default(&content);
        vela_was_default = vela_first;
        if updated != content {
            ensure_mimeapps_writable(&path)?;
            crate::utils::write_file_atomically(&path, updated.as_bytes())?;
        }
    }
    let Some(previous) = previous.filter(|previous| {
        *previous != VELA_DESKTOP.0 && crate::open_with::find_linux_desktop_file(previous).is_some()
    }) else {
        return Ok(());
    };
    let current = mime::query_default(DIRECTORY_MIME)?;
    if should_restore(vela_was_default, current.as_deref(), previous) {
        mime::set_default(previous, DIRECTORY_MIME)?;
    }
    Ok(())
}

/// Returns whether the activation file changed.
fn apply_default(enabled: bool) -> Result<bool, String> {
    let previous_path = config_file("previous-directory-handler")?;
    if enabled {
        ensure_mimeapps_writable(&mimeapps_path()?)?;
        activation_file()?;
        if !is_default()? {
            match mime::query_default(DIRECTORY_MIME)? {
                Some(previous) => {
                    crate::utils::write_file_atomically(&previous_path, previous.as_bytes())?
                }
                None => remove_optional(&previous_path)?,
            }
        }
        mime::set_default(VELA_DESKTOP.0, DIRECTORY_MIME)?;
        return install_activation();
    }
    let previous = read_optional(&previous_path)?.map(|previous| previous.trim().to_owned());
    let restored = restore_previous_default(previous.as_deref()).and_then(|()| {
        if is_default()? {
            Err(format!(
                "{} is still the default for {DIRECTORY_MIME}",
                VELA_DESKTOP.0
            ))
        } else {
            Ok(())
        }
    });
    // Clean up even when the MIME default could not be restored.
    let cleaned = remove_optional(&previous_path).and(remove_activation());
    restored.and(cleaned).map(|()| false)
}

/// Clears what Vela leaves behind while it is not the default, also the opt-in flag of older builds.
fn clean_up_when_not_default() {
    if let Err(error) = config_file("file-manager-service").and_then(|path| remove_optional(&path))
    {
        log::warn!("{error}");
    }
    if let Err(error) = remove_activation() {
        log::warn!("Could not remove the {SERVICE} activation file: {error}");
    }
}

pub fn skip_unconfigured_activation() -> bool {
    if !std::env::args().skip(1).any(|arg| arg == ACTIVATION_ARG) {
        return false;
    }
    match is_default() {
        Ok(true) => false,
        Ok(false) => {
            // Isolated test runs never touch the user's real files.
            if !crate::app_dirs::is_isolated() {
                clean_up_when_not_default();
            }
            true
        }
        Err(_) => true,
    }
}

async fn reload_bus_config(connection: &Connection) {
    // dbus-broker only sees new activation files after a reload.
    if let Ok(proxy) = fdo::DBusProxy::new(connection).await {
        let _ = proxy.reload_config().await;
    }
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
    Ok(connection)
}

async fn claim_and_reload(app: &AppHandle, connection: &mut Option<Connection>, reload: bool) {
    if connection.is_none() {
        match claim(app).await {
            Ok(claimed) => *connection = Some(claimed),
            Err(error) => log::warn!("{error}"),
        }
    }
    if let (true, Some(connection)) = (reload, connection.as_ref()) {
        reload_bus_config(connection).await;
    }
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
        let (default, changed) = tauri::async_runtime::spawn_blocking(|| match is_default() {
            // A package update can move the executable.
            Ok(true) => (
                true,
                install_activation().unwrap_or_else(|error| {
                    log::warn!("Could not update the {SERVICE} activation file: {error}");
                    false
                }),
            ),
            Ok(false) => {
                clean_up_when_not_default();
                (false, false)
            }
            Err(error) => {
                log::warn!("Could not check the default file manager: {error}");
                (false, false)
            }
        })
        .await
        .unwrap_or((false, false));
        if default {
            claim_and_reload(&app, &mut connection, changed).await;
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
    let changed = tauri::async_runtime::spawn_blocking(move || apply_default(enabled))
        .await
        .map_err(|error| error.to_string())??;
    if enabled {
        claim_and_reload(app, &mut connection, changed).await;
    } else if let Some(claimed) = connection.take() {
        if let Err(error) = claimed.release_name(SERVICE).await {
            log::warn!("Could not release {SERVICE}: {error}");
        }
    }
    tauri::async_runtime::spawn_blocking(is_default)
        .await
        .map_err(|error| error.to_string())?
}

/// Another file manager keeps "Show in folder": its activation file or its bus name.
#[tauri::command]
pub async fn file_manager_service_taken(app: AppHandle) -> bool {
    let foreign_file = tauri::async_runtime::spawn_blocking(|| {
        activation_path()
            .and_then(|path| read_optional(&path))
            .ok()
            .flatten()
            .is_some_and(|content| !is_own_activation_file(&content))
    })
    .await
    .unwrap_or(false);
    if foreign_file {
        return true;
    }
    let state = app.state::<ServiceState>();
    let connection = state.connection.lock().await.clone();
    let own_name = connection
        .as_ref()
        .and_then(|connection| connection.unique_name().cloned());
    let connection = match connection {
        Some(connection) => connection,
        None => match Connection::session().await {
            Ok(connection) => connection,
            Err(_) => return false,
        },
    };
    let Ok(proxy) = fdo::DBusProxy::new(&connection).await else {
        return false;
    };
    match proxy
        .get_name_owner(SERVICE.try_into().expect("valid D-Bus name"))
        .await
    {
        Ok(owner) => own_name.as_ref() != Some(&owner),
        Err(_) => false,
    }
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
            (
                format!("[Added Associations]\ninode/directory={vela};\n\n[Default Applications]\ninode/directory=thunar.desktop;\ntext/plain=editor.desktop\n"),
                true
            )
        );
        assert_eq!(
            without_vela_default(&format!("[Default Applications]\ninode/directory={vela}\n")),
            ("[Default Applications]\n".into(), true)
        );
        let dolphin = "[Default Applications]\ninode/directory=org.kde.dolphin.desktop;\n";
        assert_eq!(without_vela_default(dolphin), (dolphin.into(), false));
    }

    #[test]
    fn restore_keeps_a_newer_default() {
        let vela = Some(VELA_DESKTOP.0);
        assert!(should_restore(true, None, "thunar.desktop"));
        assert!(should_restore(
            true,
            Some("nautilus.desktop"),
            "thunar.desktop"
        ));
        assert!(should_restore(false, vela, "thunar.desktop"));
        assert!(should_restore(false, None, "thunar.desktop"));
        assert!(!should_restore(
            true,
            Some("thunar.desktop"),
            "thunar.desktop"
        ));
        assert!(!should_restore(
            false,
            Some("org.kde.dolphin.desktop"),
            "thunar.desktop"
        ));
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
        for path in ["/opt/it's/vela", "/opt/a\\b/vela", "/opt/a\nb/vela"] {
            assert!(service_file(Path::new(path)).is_err());
        }
    }

    #[test]
    fn activation_prefers_a_stable_path_to_the_same_executable() {
        let temp = tempfile::tempdir().unwrap();
        let store = temp.path().join("store/bin");
        let profile = temp.path().join("profile/bin");
        let other = temp.path().join("other/bin");
        for dir in [&store, &profile, &other] {
            fs::create_dir_all(dir).unwrap();
        }
        let wrapped = store.join(".vela-wrapped");
        fs::write(&wrapped, []).unwrap();
        fs::write(store.join("vela"), []).unwrap();
        fs::write(other.join("vela"), []).unwrap();
        std::os::unix::fs::symlink(store.join("vela"), profile.join("vela")).unwrap();
        let path = std::env::join_paths([&other, &profile]).unwrap();
        assert_eq!(
            stable_executable(&wrapped, Some(&path)),
            profile.join("vela")
        );
        let path = std::env::join_paths([&other]).unwrap();
        assert_eq!(stable_executable(&wrapped, Some(&path)), wrapped);
        assert_eq!(stable_executable(&wrapped, None), wrapped);
    }

    #[test]
    fn linked_mimeapps_list_is_not_written() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("managed");
        let link = temp.path().join("mimeapps.list");
        fs::write(&target, []).unwrap();
        assert!(ensure_mimeapps_writable(&link).is_ok());
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert_eq!(
            ensure_mimeapps_writable(&link),
            Err(MIMEAPPS_SYMLINK_ERROR.into())
        );
        assert!(ensure_mimeapps_writable(&target).is_ok());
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
