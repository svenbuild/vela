// SPDX-License-Identifier: GPL-3.0-or-later

//! The file chooser backend of xdg-desktop-portal (`org.freedesktop.impl.portal.FileChooser`).
//! Each call is one dialog: its options become a `DialogRequest` for the picker window, and the
//! user's choice goes back as `file://` URIs. The portal can close a dialog through the Request
//! object at `handle`. "Use the system dialog" hands the same call to the backend Vela replaced.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use futures_util::StreamExt;
use gtk::gio;
use tauri::{AppHandle, Manager, Url};
use tokio::sync::watch;
use vela_file_dialog_common::{
    DialogControl, DialogControlItem, DialogControlKind, DialogControlValue, DialogMode,
    DialogOutcome, DialogRequest, DialogResponse, FileTypeFilter,
};
use zbus::message::Header;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::{fdo, Connection};

use super::integration::{self, BUS_NAME, FILE_CHOOSER};
use super::IntegrationStatus;
use crate::system_integration::session_service;

const OBJECT: &str = "/org/freedesktop/portal/desktop";
const REQUEST_INTERFACE: &str = "org.freedesktop.impl.portal.Request";
const PORTAL_NAME: &str = "org.freedesktop.portal.Desktop";
/// After a restart the portal asks for the file chooser's properties as soon as it picked Vela.
const PORTAL_PICK_TIMEOUT: Duration = Duration::from_secs(10);
const PORTAL_START_TIMEOUT: Duration = Duration::from_secs(25);

const RESPONSE_PICKED: u32 = 0;
const RESPONSE_CANCELLED: u32 = 1;
const RESPONSE_ENDED: u32 = 2;

type Options = HashMap<String, OwnedValue>;
type Results = (u32, Options);
/// `(name, [(0 glob | 1 MIME type, pattern)])`
type Filter = (String, Vec<(u32, String)>);
/// `(id, label, [(item id, item label)], default)`; no items is a check box.
type Choice = (String, String, Vec<(String, String)>, String);

/// How often the portal looked at the file chooser object; it does when it starts with Vela.
static PORTAL_CONTACTS: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Method {
    OpenFile,
    SaveFile,
    SaveFiles,
}

impl Method {
    fn name(self) -> &'static str {
        match self {
            Method::OpenFile => "OpenFile",
            Method::SaveFile => "SaveFile",
            Method::SaveFiles => "SaveFiles",
        }
    }
}

struct Call {
    method: Method,
    handle: OwnedObjectPath,
    app_id: String,
    parent_window: String,
    title: String,
    options: Options,
}

/// The request for the picker plus what the answer needs from the call.
#[derive(Debug)]
struct Prepared {
    request: DialogRequest,
    filters: Vec<Filter>,
    choices: Vec<Choice>,
    save_names: Vec<String>,
}

fn option<T: TryFrom<OwnedValue>>(options: &Options, key: &str) -> Option<T> {
    options.get(key)?.try_clone().ok()?.try_into().ok()
}

/// A portal byte string (`ay`) ends with a NUL.
fn path_from_bytes(bytes: Vec<u8>) -> Option<PathBuf> {
    let bytes = bytes.strip_suffix(&[0]).unwrap_or(&bytes);
    (!bytes.is_empty() && !bytes.contains(&0)).then(|| PathBuf::from(OsStr::from_bytes(bytes)))
}

fn path_option(options: &Options, key: &str) -> Option<String> {
    option::<Vec<u8>>(options, key)
        .and_then(path_from_bytes)
        .and_then(|path| path.to_str().map(str::to_owned))
}

fn is_plain_file_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\0'])
}

/// `*.png` matches `PHOTO.PNG` too: shared-mime-info globs ignore case unless marked `cs`.
fn ignoring_case(glob: &str) -> String {
    let mut result = String::new();
    let mut in_class = false;
    for character in glob.chars() {
        match character {
            '[' if !in_class => in_class = true,
            ']' if in_class => in_class = false,
            _ => {}
        }
        let lower = character.to_lowercase().collect::<String>();
        let upper = character.to_uppercase().collect::<String>();
        if in_class || lower == upper || character == ']' {
            result.push(character);
        } else {
            result.push_str(&format!("[{lower}{upper}]"));
        }
    }
    result
}

/// `(MIME type, glob, case-sensitive)` from every `mime/globs2` the system has.
fn mime_glob_table() -> &'static [(String, String, bool)] {
    static TABLE: OnceLock<Vec<(String, String, bool)>> = OnceLock::new();
    TABLE.get_or_init(|| {
        // The folders gio reads its MIME database from.
        let mut dirs = vec![gtk::glib::user_data_dir()];
        dirs.extend(gtk::glib::system_data_dirs());
        let mut table = Vec::new();
        for dir in dirs {
            let Ok(content) = std::fs::read_to_string(dir.join("mime/globs2")) else {
                continue;
            };
            for line in content.lines().filter(|line| !line.starts_with('#')) {
                let mut fields = line.splitn(4, ':');
                let (Some(_weight), Some(mime), Some(glob)) =
                    (fields.next(), fields.next(), fields.next())
                else {
                    continue;
                };
                let case_sensitive = fields
                    .next()
                    .is_some_and(|flags| flags.split(',').any(|flag| flag == "cs"));
                table.push((mime.to_owned(), glob.to_owned(), case_sensitive));
            }
        }
        table
    })
}

/// The globs of a MIME type, its subtypes and, for `image/*`, the whole group (as gio decides).
fn mime_globs(mime_type: &str) -> Vec<String> {
    let mut globs: Vec<String> = Vec::new();
    for (mime, glob, case_sensitive) in mime_glob_table() {
        if gio::content_type_is_a(mime, mime_type) {
            let glob = if *case_sensitive {
                glob.clone()
            } else {
                ignoring_case(glob)
            };
            if !globs.contains(&glob) {
                globs.push(glob);
            }
        }
    }
    globs
}

/// Globs stay as the app wrote them and match case-sensitively, as in GTK.
fn file_type_filter(filter: &Filter) -> FileTypeFilter {
    let patterns: Vec<String> = filter
        .1
        .iter()
        .flat_map(|(kind, pattern)| match kind {
            0 => vec![pattern.clone()],
            1 => mime_globs(pattern),
            _ => Vec::new(),
        })
        .filter(|pattern| !pattern.contains(';'))
        .collect();
    FileTypeFilter {
        name: filter.0.clone(),
        spec: patterns.join(";"),
        unix_globs: true,
    }
}

fn choice_controls(choices: &[Choice]) -> Vec<DialogControl> {
    choices
        .iter()
        .enumerate()
        .map(|(index, (_, label, items, default))| {
            let id = index as u32 + 1;
            if items.is_empty() {
                return DialogControl {
                    id,
                    kind: DialogControlKind::CheckButton,
                    label: label.clone(),
                    checked: default == "true",
                    ..DialogControl::default()
                };
            }
            DialogControl {
                id,
                kind: DialogControlKind::ComboBox,
                label: label.clone(),
                items: items
                    .iter()
                    .enumerate()
                    .map(|(item_index, (_, item_label))| DialogControlItem {
                        id: item_index as u32 + 1,
                        label: item_label.clone(),
                        ..DialogControlItem::default()
                    })
                    .collect(),
                selected_item: items
                    .iter()
                    .position(|(item_id, _)| item_id == default)
                    .map(|position| position as u32 + 1),
                ..DialogControl::default()
            }
        })
        .collect()
}

fn choice_results(choices: &[Choice], values: &[DialogControlValue]) -> Vec<(String, String)> {
    choices
        .iter()
        .enumerate()
        .map(|(index, (id, _, items, default))| {
            let value = values.iter().find(|value| value.id == index as u32 + 1);
            let selected = if items.is_empty() {
                value.map_or_else(|| default.clone(), |value| value.checked.to_string())
            } else {
                value
                    .and_then(|value| value.selected_item)
                    .and_then(|item| items.get(item.checked_sub(1)? as usize))
                    .map_or_else(|| default.clone(), |(item_id, _)| item_id.clone())
            };
            (id.clone(), selected)
        })
        .collect()
}

fn prepare(call: &Call) -> Result<Prepared, String> {
    let options = &call.options;
    let current_filter: Option<Filter> = option(options, "current_filter");
    let mut filters: Vec<Filter> = option(options, "filters").unwrap_or_default();
    if filters.is_empty() {
        filters.extend(current_filter.clone());
    }
    let filter_index = current_filter
        .and_then(|current| filters.iter().position(|filter| *filter == current))
        .map_or(1, |position| position as u32 + 1);
    let choices: Vec<Choice> = option(options, "choices").unwrap_or_default();

    let mut request = DialogRequest {
        title: call.title.clone(),
        ok_label: option(options, "accept_label").unwrap_or_default(),
        filters: filters.iter().map(file_type_filter).collect(),
        filter_index,
        app_executable: call.app_id.clone(),
        parent_window: call.parent_window.clone(),
        controls: choice_controls(&choices),
        folder: path_option(options, "current_folder"),
        ..DialogRequest::default()
    };
    let mut save_names = Vec::new();
    match call.method {
        Method::OpenFile => {
            let directory = option::<bool>(options, "directory").unwrap_or(false);
            request.mode = if directory {
                DialogMode::Folder
            } else {
                DialogMode::Open
            };
            request.allow_multiple = option(options, "multiple").unwrap_or(false);
            request.file_must_exist = true;
        }
        Method::SaveFile => {
            request.mode = DialogMode::Save;
            request.overwrite_prompt = true;
            if let Some(current_file) = path_option(options, "current_file") {
                let path = Path::new(&current_file);
                request.file_name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if request.folder.is_none() {
                    request.folder = path
                        .parent()
                        .map(|parent| parent.to_string_lossy().into_owned());
                }
            }
            if let Some(name) = option::<String>(options, "current_name") {
                if is_plain_file_name(&name) {
                    request.file_name = name;
                } else {
                    log::warn!("The portal asked to save under a name with a path; it is ignored");
                }
            }
        }
        Method::SaveFiles => {
            request.mode = DialogMode::Folder;
            for bytes in option::<Vec<Vec<u8>>>(options, "files").unwrap_or_default() {
                let name = path_from_bytes(bytes)
                    .and_then(|path| path.to_str().map(str::to_owned))
                    .filter(|name| is_plain_file_name(name))
                    .ok_or("SaveFiles got a file name with a path")?;
                save_names.push(name);
            }
            if save_names.is_empty() {
                return Err("SaveFiles got no file names".into());
            }
        }
    }
    Ok(Prepared {
        request,
        filters,
        choices,
        save_names,
    })
}

/// Existing files and names given twice get `name (2).ext`; the order stays.
fn save_targets(folder: &Path, names: &[String]) -> Vec<PathBuf> {
    let mut targets: Vec<PathBuf> = Vec::new();
    for name in names {
        let target =
            crate::utils::unique_path_where(&folder.join(name), 2, name, None, None, |candidate| {
                candidate.exists() || targets.iter().any(|taken| taken == candidate)
            });
        targets.push(target);
    }
    targets
}

fn file_uri(path: &Path) -> Result<String, String> {
    Url::from_file_path(path)
        .map(String::from)
        .map_err(|()| format!("{} is not an absolute path", path.display()))
}

fn owned(value: Value<'_>) -> Result<OwnedValue, String> {
    OwnedValue::try_from(value).map_err(|error| error.to_string())
}

fn results(
    method: Method,
    prepared: &Prepared,
    response: &DialogResponse,
) -> Result<Options, String> {
    let paths: Vec<PathBuf> = match method {
        Method::SaveFiles => {
            let folder = response.paths.first().ok_or("No folder was picked")?;
            save_targets(Path::new(folder), &prepared.save_names)
        }
        _ => response.paths.iter().map(PathBuf::from).collect(),
    };
    let uris = paths
        .iter()
        .map(|path| file_uri(path))
        .collect::<Result<Vec<_>, _>>()?;
    let mut results = Options::new();
    results.insert("uris".into(), owned(Value::from(uris))?);
    if let Some(filter) = (response.filter_index as usize)
        .checked_sub(1)
        .and_then(|index| prepared.filters.get(index))
        .filter(|_| method != Method::SaveFiles)
    {
        results.insert("current_filter".into(), owned(Value::from(filter.clone()))?);
    }
    if !prepared.choices.is_empty() {
        let choices = choice_results(&prepared.choices, &response.controls);
        results.insert("choices".into(), owned(Value::from(choices))?);
    }
    if method == Method::OpenFile {
        // Without it the portal grants write access too; say so on purpose (as GTK does).
        results.insert("writable".into(), owned(Value::from(true))?);
    }
    Ok(results)
}

/// The Request object of one dialog. Close ends Vela's picker, or the dialog of the backend the
/// call went on to.
struct PortalRequest {
    handle: OwnedObjectPath,
    connection: Connection,
    closed: watch::Sender<bool>,
    forwarded_to: Arc<Mutex<Option<String>>>,
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Request")]
impl PortalRequest {
    async fn close(&self) {
        self.closed.send_replace(true);
        let target = self
            .forwarded_to
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(target) = target {
            if let Err(error) = self
                .connection
                .call_method(
                    Some(target.as_str()),
                    &self.handle,
                    Some(REQUEST_INTERFACE),
                    "Close",
                    &(),
                )
                .await
            {
                log::warn!("Could not close the dialog of {target}: {error}");
            }
        }
    }
}

/// Ends when the portal's connection goes away (it restarted or crashed).
async fn caller_gone(connection: &Connection, sender: Option<String>) {
    let stream = async {
        let sender = sender?;
        let proxy = fdo::DBusProxy::new(connection).await.ok()?;
        let mut changes = proxy
            .receive_name_owner_changed_with_args(&[(0, sender.as_str())])
            .await
            .ok()?;
        while let Some(change) = changes.next().await {
            if change.args().is_ok_and(|args| args.new_owner().is_none()) {
                return Some(());
            }
        }
        None
    };
    if stream.await.is_none() {
        std::future::pending::<()>().await;
    }
}

fn previous_backend_name() -> Option<String> {
    let environment = integration::service_environment();
    let backends = integration::installed_backends(&environment, None);
    let content = integration::active_config(&environment)
        .and_then(|path| std::fs::read_to_string(path).ok());
    integration::previous_backend(content.as_deref(), &backends).map(|backend| backend.dbus_name)
}

async fn forward(
    connection: &Connection,
    target: String,
    call: &Call,
    forwarded_to: &Mutex<Option<String>>,
    closed: &watch::Receiver<bool>,
) -> Results {
    *forwarded_to.lock().unwrap_or_else(PoisonError::into_inner) = Some(target.clone());
    if *closed.borrow() {
        return (RESPONSE_ENDED, Options::new());
    }
    let reply = connection
        .call_method(
            Some(target.as_str()),
            OBJECT,
            Some(FILE_CHOOSER),
            call.method.name(),
            &(
                &call.handle,
                &call.app_id,
                &call.parent_window,
                &call.title,
                &call.options,
            ),
        )
        .await
        .and_then(|reply| reply.body().deserialize::<Results>());
    reply.unwrap_or_else(|error| {
        log::warn!("The dialog of {target} failed: {error}");
        (RESPONSE_ENDED, Options::new())
    })
}

async fn serve(
    app: &AppHandle,
    connection: &Connection,
    sender: Option<String>,
    call: Call,
) -> Results {
    let prepared = match prepare(&call) {
        Ok(prepared) => prepared,
        Err(error) => {
            log::warn!("Refused a portal {} call: {error}", call.method.name());
            return (RESPONSE_ENDED, Options::new());
        }
    };
    let previous = tauri::async_runtime::spawn_blocking(previous_backend_name)
        .await
        .ok()
        .flatten();
    let (closed_sender, closed) = watch::channel(false);
    let forwarded_to = Arc::new(Mutex::new(None));
    let object_server = connection.object_server();
    let request_object = PortalRequest {
        handle: call.handle.clone(),
        connection: connection.clone(),
        closed: closed_sender,
        forwarded_to: forwarded_to.clone(),
    };
    if let Err(error) = object_server.at(&call.handle, request_object).await {
        log::warn!("Could not export the portal request: {error}");
        return (RESPONSE_ENDED, Options::new());
    }

    let result = async {
        let (session_id, answer) =
            match super::open_session(app, prepared.request.clone(), previous.is_some()) {
                Ok(opened) => opened,
                Err(error) => {
                    log::warn!("Failed to open the file dialog: {error}");
                    return (RESPONSE_ENDED, Options::new());
                }
            };
        let mut closed_watch = closed.clone();
        let response = tokio::select! {
            answer = answer => answer.ok(),
            _ = closed_watch.wait_for(|closed| *closed) => None,
            () = caller_gone(connection, sender) => None,
        };
        super::close_session(app, session_id);
        let Some(response) = response else {
            return (RESPONSE_ENDED, Options::new());
        };
        match response.outcome {
            DialogOutcome::Picked => match results(call.method, &prepared, &response) {
                Ok(results) => (RESPONSE_PICKED, results),
                Err(error) => {
                    log::warn!("Could not answer the portal: {error}");
                    (RESPONSE_ENDED, Options::new())
                }
            },
            DialogOutcome::Cancelled => (RESPONSE_CANCELLED, Options::new()),
            DialogOutcome::UseWindowsDialog => match previous {
                Some(target) => forward(connection, target, &call, &forwarded_to, &closed).await,
                None => (RESPONSE_ENDED, Options::new()),
            },
        }
    }
    .await;
    let _ = object_server.remove::<PortalRequest, _>(&call.handle).await;
    result
}

/// Set in `setup`. The name can be claimed before that (`claim_before_startup`), so calls wait
/// for it.
static APP: OnceLock<AppHandle> = OnceLock::new();
/// Claimed in `run`, before the app exists.
static EARLY_CONNECTION: OnceLock<Connection> = OnceLock::new();
const APP_START_TIMEOUT: Duration = Duration::from_secs(30);

async fn app_handle() -> Option<AppHandle> {
    let waited = tokio::time::timeout(APP_START_TIMEOUT, async {
        loop {
            if let Some(app) = APP.get() {
                return app.clone();
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    });
    waited.await.ok()
}

struct FileChooser;

impl FileChooser {
    #[allow(clippy::too_many_arguments)]
    async fn handle(
        &self,
        method: Method,
        connection: &Connection,
        header: Header<'_>,
        handle: OwnedObjectPath,
        app_id: String,
        parent_window: String,
        title: String,
        options: Options,
    ) -> Results {
        let sender = header.sender().map(|sender| sender.to_string());
        let call = Call {
            method,
            handle,
            app_id,
            parent_window,
            title,
            options,
        };
        // zbus runs this on its own executor; the dialog needs Tauri's (Tokio) runtime.
        let connection = connection.clone();
        let dialog = tauri::async_runtime::spawn(async move {
            let Some(app) = app_handle().await else {
                log::warn!("Vela did not finish starting, the portal call ends");
                return (RESPONSE_ENDED, Options::new());
            };
            serve(&app, &connection, sender, call).await
        });
        dialog
            .await
            .unwrap_or_else(|_| (RESPONSE_ENDED, Options::new()))
    }
}

#[zbus::interface(name = "org.freedesktop.impl.portal.FileChooser")]
impl FileChooser {
    #[zbus(out_args("response", "results"))]
    #[allow(clippy::too_many_arguments)]
    async fn open_file(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        handle: OwnedObjectPath,
        app_id: String,
        parent_window: String,
        title: String,
        options: Options,
    ) -> Results {
        self.handle(
            Method::OpenFile,
            connection,
            header,
            handle,
            app_id,
            parent_window,
            title,
            options,
        )
        .await
    }

    #[zbus(out_args("response", "results"))]
    #[allow(clippy::too_many_arguments)]
    async fn save_file(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        handle: OwnedObjectPath,
        app_id: String,
        parent_window: String,
        title: String,
        options: Options,
    ) -> Results {
        self.handle(
            Method::SaveFile,
            connection,
            header,
            handle,
            app_id,
            parent_window,
            title,
            options,
        )
        .await
    }

    #[zbus(out_args("response", "results"))]
    #[allow(clippy::too_many_arguments)]
    async fn save_files(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        handle: OwnedObjectPath,
        app_id: String,
        parent_window: String,
        title: String,
        options: Options,
    ) -> Results {
        self.handle(
            Method::SaveFiles,
            connection,
            header,
            handle,
            app_id,
            parent_window,
            title,
            options,
        )
        .await
    }

    /// Read by the portal when it starts and picked Vela, which confirms a restart worked.
    #[zbus(property)]
    fn version(&self) -> u32 {
        PORTAL_CONTACTS.fetch_add(1, Ordering::Relaxed);
        4
    }
}

#[derive(Default)]
struct PortalService {
    connection: tokio::sync::Mutex<Option<Connection>>,
}

async fn claimed_connection(app: &AppHandle) -> Result<Connection, String> {
    let state = app.state::<PortalService>();
    let mut connection = state.connection.lock().await;
    if let Some(connection) = connection.as_ref() {
        return Ok(connection.clone());
    }
    let claimed = session_service::claim(BUS_NAME, OBJECT, FileChooser).await?;
    *connection = Some(claimed.clone());
    Ok(claimed)
}

async fn release(app: &AppHandle) {
    let state = app.state::<PortalService>();
    let connection = state.connection.lock().await.take();
    if let Some(connection) = connection {
        if let Err(error) = connection.release_name(BUS_NAME).await {
            log::warn!("Could not release {BUS_NAME}: {error}");
        }
    }
}

fn claim_in_background(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let answers = tauri::async_runtime::spawn_blocking(integration::answers_dialogs)
            .await
            .unwrap_or(false);
        if !answers {
            return;
        }
        if let Err(error) = claimed_connection(&app).await {
            log::warn!("{error}");
        }
        tauri::async_runtime::spawn_blocking(integration::refresh_on_startup);
    });
}

/// Started by the portal, which waits for the name while it starts. GTK asks the portal
/// (Inhibit) while the app starts, so the name is claimed before that, or both wait 25 s.
pub fn claim_before_startup() {
    match tauri::async_runtime::block_on(session_service::claim(BUS_NAME, OBJECT, FileChooser)) {
        Ok(connection) => {
            let _ = EARLY_CONNECTION.set(connection);
        }
        Err(error) => log::warn!("{error}"),
    }
}

pub fn setup(app: &AppHandle) {
    let _ = APP.set(app.clone());
    let state = PortalService::default();
    if let Some(connection) = EARLY_CONNECTION.get() {
        *state.connection.try_lock().expect("new state") = Some(connection.clone());
    }
    app.manage(state);
    claim_in_background(app);
}

/// The bus started a second copy for a dialog while this one was still claiming the name.
pub fn handle_second_instance(app: &AppHandle) {
    log::info!("A second Vela was started for a file dialog; this one answers it");
    claim_in_background(app);
}

async fn blocking<T: Send + 'static>(
    action: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(action)
        .await
        .map_err(|error| error.to_string())?
}

async fn check_activatable(connection: &Connection) -> Result<(), String> {
    session_service::reload_bus_config(connection).await;
    let proxy = fdo::DBusProxy::new(connection)
        .await
        .map_err(|error| error.to_string())?;
    let names = proxy
        .list_activatable_names()
        .await
        .map_err(|error| error.to_string())?;
    if names.iter().any(|name| name.as_str() == BUS_NAME) {
        Ok(())
    } else {
        Err(format!(
            "The session bus can't start Vela for dialogs: the service file of {BUS_NAME} is missing"
        ))
    }
}

/// Restarts the portal, starts it if it did not run, and with `verify` waits until it picked
/// Vela.
async fn restart_portal(connection: &Connection, verify: bool) -> Result<(), String> {
    let contacts = PORTAL_CONTACTS.load(Ordering::Relaxed);
    blocking(integration::restart_portal).await?;
    tokio::time::timeout(
        PORTAL_START_TIMEOUT,
        connection.call_method(
            Some(PORTAL_NAME),
            OBJECT,
            Some("org.freedesktop.DBus.Peer"),
            "Ping",
            &(),
        ),
    )
    .await
    .map_err(|_| "The portal did not start again in time".to_string())?
    .map_err(|error| format!("The portal did not start again: {error}"))?;
    if !verify {
        return Ok(());
    }
    let picked = async {
        while PORTAL_CONTACTS.load(Ordering::Relaxed) == contacts {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    tokio::time::timeout(PORTAL_PICK_TIMEOUT, picked)
        .await
        .map_err(|_| "The portal did not pick Vela after the restart".to_string())
}

async fn enable(app: &AppHandle, restart_now: bool) -> Result<(), String> {
    let environment = blocking(|| Ok(integration::service_environment())).await?;
    let checked = environment.clone();
    let backends = blocking(move || integration::prepare_backend(&checked)).await?;
    let connection = claimed_connection(app).await?;
    check_activatable(&connection).await?;
    let changed = environment.clone();
    blocking(move || integration::enable(&changed, &backends)).await?;
    if !restart_now {
        return blocking(|| integration::mark_restart_pending(true)).await;
    }
    if let Err(error) = restart_portal(&connection, true).await {
        let rolled_back = environment.clone();
        let restored = blocking(move || integration::disable(&rolled_back)).await;
        let restarted = restart_portal(&connection, false).await;
        let _ = blocking(|| integration::mark_restart_pending(false)).await;
        return Err(match restored.and(restarted) {
            Ok(()) => format!("{error}. The previous file dialog is back."),
            Err(rollback) => {
                format!("{error}. Restoring the previous dialog failed too: {rollback}")
            }
        });
    }
    blocking(|| integration::mark_restart_pending(false)).await
}

/// Until the portal restarts it still asks Vela, so the name stays claimed until then.
async fn disable(app: &AppHandle, restart_now: bool) -> Result<(), String> {
    blocking(|| integration::disable(&integration::service_environment())).await?;
    if !restart_now {
        return blocking(|| integration::mark_restart_pending(true)).await;
    }
    let connection = match claimed_connection(app).await {
        Ok(connection) => connection,
        Err(_) => Connection::session()
            .await
            .map_err(|error| error.to_string())?,
    };
    restart_portal(&connection, false).await?;
    blocking(|| integration::mark_restart_pending(false)).await?;
    release(app).await;
    Ok(())
}

pub async fn set_enabled(
    app: &AppHandle,
    enabled: bool,
    restart_now: bool,
) -> Result<IntegrationStatus, String> {
    if enabled {
        enable(app, restart_now).await?;
    } else {
        disable(app, restart_now).await?;
    }
    blocking(|| Ok(integration::status())).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value<'a>(value: impl Into<Value<'a>>) -> OwnedValue {
        OwnedValue::try_from(value.into()).unwrap()
    }

    fn bytes(path: &str) -> Vec<u8> {
        let mut bytes = path.as_bytes().to_vec();
        bytes.push(0);
        bytes
    }

    fn call(method: Method, options: Vec<(&str, OwnedValue)>) -> Call {
        Call {
            method,
            handle: OwnedObjectPath::try_from("/org/freedesktop/portal/desktop/request/1_2/t")
                .unwrap(),
            app_id: "org.example.App".into(),
            parent_window: "x11:3a00004".into(),
            title: "Open image".into(),
            options: options
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value))
                .collect(),
        }
    }

    fn png_filter() -> Filter {
        ("PNG".into(), vec![(0, "*.[pP][nN][gG]".into())])
    }

    #[test]
    fn open_options_become_the_picker_request() {
        let filters = vec![png_filter(), ("Text".into(), vec![(0, "*.txt".into())])];
        let choices: Vec<Choice> = vec![
            (
                "encoding".into(),
                "Encoding".into(),
                vec![
                    ("utf8".into(), "UTF-8".into()),
                    ("latin1".into(), "Latin-1".into()),
                ],
                "latin1".into(),
            ),
            ("reencode".into(), "Re-encode".into(), vec![], "true".into()),
        ];
        let prepared = prepare(&call(
            Method::OpenFile,
            vec![
                ("accept_label", value("_Load")),
                ("multiple", value(true)),
                ("filters", value(filters.clone())),
                ("current_filter", value(filters[1].clone())),
                ("choices", value(choices)),
                ("current_folder", value(bytes("/tmp/Bilder Ä"))),
                ("unknown_option", value(7u32)),
            ],
        ))
        .unwrap();
        let request = &prepared.request;
        assert_eq!(request.mode, DialogMode::Open);
        assert!(request.allow_multiple && request.file_must_exist);
        assert_eq!(request.ok_label, "_Load");
        assert_eq!(request.title, "Open image");
        assert_eq!(request.app_executable, "org.example.App");
        assert_eq!(request.parent_window, "x11:3a00004");
        assert_eq!(request.folder.as_deref(), Some("/tmp/Bilder Ä"));
        assert_eq!(request.filter_index, 2);
        assert_eq!(request.filters[0].spec, "*.[pP][nN][gG]");
        assert!(request.filters[0].unix_globs);
        assert_eq!(request.controls[0].kind, DialogControlKind::ComboBox);
        assert_eq!(request.controls[0].selected_item, Some(2));
        assert_eq!(request.controls[1].kind, DialogControlKind::CheckButton);
        assert!(request.controls[1].checked);

        let folders = prepare(&call(
            Method::OpenFile,
            vec![("directory", value(true)), ("multiple", value(true))],
        ))
        .unwrap();
        assert_eq!(folders.request.mode, DialogMode::Folder);
        assert!(folders.request.allow_multiple);
    }

    #[test]
    fn a_current_filter_without_filters_is_the_only_filter() {
        let prepared = prepare(&call(
            Method::OpenFile,
            vec![("current_filter", value(png_filter()))],
        ))
        .unwrap();
        assert_eq!(prepared.filters, vec![png_filter()]);
        assert_eq!(prepared.request.filter_index, 1);
    }

    #[test]
    fn save_names_must_be_plain_file_names() {
        let prepared = prepare(&call(
            Method::SaveFile,
            vec![
                ("current_file", value(bytes("/home/a/Doku ö/report.odt"))),
                ("current_name", value("new.odt")),
            ],
        ))
        .unwrap();
        assert_eq!(prepared.request.mode, DialogMode::Save);
        assert!(prepared.request.overwrite_prompt);
        assert_eq!(prepared.request.folder.as_deref(), Some("/home/a/Doku ö"));
        assert_eq!(prepared.request.file_name, "new.odt");

        let ignored = prepare(&call(
            Method::SaveFile,
            vec![("current_name", value("../escape.txt"))],
        ))
        .unwrap();
        assert_eq!(ignored.request.file_name, "");

        let files = vec![bytes("a.txt"), bytes("b.txt")];
        let prepared = prepare(&call(Method::SaveFiles, vec![("files", value(files))])).unwrap();
        assert_eq!(prepared.request.mode, DialogMode::Folder);
        assert_eq!(prepared.save_names, ["a.txt", "b.txt"]);
        for bad in ["sub/a.txt", "..", ""] {
            assert!(prepare(&call(
                Method::SaveFiles,
                vec![("files", value(vec![bytes(bad)]))]
            ))
            .is_err());
        }
    }

    #[test]
    fn save_files_keep_their_order_and_avoid_existing_and_repeated_names() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("a.txt"), []).unwrap();
        let names = ["a.txt", "b.txt", "b.txt", "c"].map(String::from);
        let targets = save_targets(temp.path(), &names);
        let names: Vec<String> = targets
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["a (2).txt", "b.txt", "b (2).txt", "c"]);
    }

    #[test]
    fn answers_carry_uris_the_exact_filter_and_choices() {
        let filters = vec![png_filter(), ("Text".into(), vec![(0, "*.txt".into())])];
        let choices: Vec<Choice> = vec![
            (
                "encoding".into(),
                "Encoding".into(),
                vec![
                    ("utf8".into(), "UTF-8".into()),
                    ("latin1".into(), "Latin-1".into()),
                ],
                "utf8".into(),
            ),
            (
                "reencode".into(),
                "Re-encode".into(),
                vec![],
                "false".into(),
            ),
        ];
        let prepared = prepare(&call(
            Method::OpenFile,
            vec![
                ("filters", value(filters.clone())),
                ("choices", value(choices)),
            ],
        ))
        .unwrap();
        let response = DialogResponse {
            outcome: DialogOutcome::Picked,
            paths: vec!["/tmp/Grüne Ordner/a b#.txt".into()],
            filter_index: 2,
            controls: vec![
                DialogControlValue {
                    id: 1,
                    selected_item: Some(2),
                    ..DialogControlValue::default()
                },
                DialogControlValue {
                    id: 2,
                    checked: true,
                    ..DialogControlValue::default()
                },
            ],
        };
        let results = results(Method::OpenFile, &prepared, &response).unwrap();
        let uris: Vec<String> = option(&results, "uris").unwrap();
        assert_eq!(uris, ["file:///tmp/Gr%C3%BCne%20Ordner/a%20b%23.txt"]);
        assert_eq!(
            Url::parse(&uris[0]).unwrap().to_file_path().unwrap(),
            PathBuf::from("/tmp/Grüne Ordner/a b#.txt")
        );
        let current_filter: Filter = option(&results, "current_filter").unwrap();
        assert_eq!(current_filter, filters[1]);
        let picked: Vec<(String, String)> = option(&results, "choices").unwrap();
        assert_eq!(
            picked,
            [
                ("encoding".into(), "latin1".into()),
                ("reencode".into(), "true".into())
            ]
        );
        assert_eq!(option::<bool>(&results, "writable"), Some(true));
    }

    #[test]
    fn mime_globs_ignore_case_and_cover_subtypes() {
        assert_eq!(ignoring_case("*.png"), "*.[pP][nN][gG]");
        assert_eq!(ignoring_case("*.[1-9]x"), "*.[1-9][xX]");
        assert_eq!(ignoring_case("README"), "[rR][eE][aA][dD][mM][eE]");
        // Test shells may have no shared-mime-info.
        if !mime_glob_table()
            .iter()
            .any(|(mime, ..)| mime == "image/png")
        {
            return;
        }
        let images = mime_globs("image/*");
        assert!(images.contains(&"*.[pP][nN][gG]".to_string()));
        assert!(images.contains(&"*.[jJ][pP][gG]".to_string()));
        assert!(!images.iter().any(|glob| glob.contains("[tT][xX][tT]")));
        // C sources are plain text too, as in GTK's MIME filters.
        assert!(
            mime_globs("text/plain").contains(&"*.[cC]".to_string())
                || mime_globs("text/plain").contains(&"*.c".to_string())
        );
    }
}
