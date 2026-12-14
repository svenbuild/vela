// SPDX-License-Identifier: GPL-3.0-or-later

//! Makes Vela the file chooser of xdg-desktop-portal. The portal reads one configuration file
//! (the first it finds) and picks the first backend of its `FileChooser` list that is installed.
//! Turning the dialogs on puts `vela` in front of that list in the user's copy of the file and
//! keeps the old value; turning them off puts the old value back. Packages install `vela.portal`
//! and the D-Bus service file; only the AppImage writes them to the user's data folder.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::{Deserialize, Serialize};

use super::{IntegrationStatus, UnavailableReason};
use crate::process_runner::run_command_captured;
use crate::system_integration::session_service::{self, read_optional, remove_optional};

pub const BACKEND: &str = "vela";
pub const BUS_NAME: &str = "org.freedesktop.impl.portal.desktop.vela";
pub const FILE_CHOOSER: &str = "org.freedesktop.impl.portal.FileChooser";
const PORTAL_SUBDIR: &str = "xdg-desktop-portal";
const PREFERRED: &str = "[preferred]";
const STATE_FILE: &str = "file-dialog-portal.json";
const PORTAL_SERVICE: &str = "xdg-desktop-portal.service";
/// Debug builds only: an e2e run restarts its private portal with this shell command and reads
/// the portal's environment from its own.
const E2E_RESTART_ENV: &str = "VELA_E2E_PORTAL_RESTART";
const PORTAL_FILE: &str = include_str!("../../../packaging/linux/vela.portal");
/// Versions before 1.20.1 look for backends in `/usr/share` only.
const USER_PORTALS_VERSION: (u32, u32, u32) = (1, 20, 1);

pub fn e2e_restart_command() -> Option<String> {
    if !cfg!(debug_assertions) {
        return None;
    }
    std::env::var(E2E_RESTART_ENV)
        .ok()
        .filter(|command| !command.is_empty())
}

pub fn data_directory() -> Option<PathBuf> {
    session_service::config_file("file-dialog").ok()
}

/// The environment the portal runs with, which decides the files it reads.
#[derive(Clone, Debug, Default)]
pub struct PortalEnvironment(HashMap<String, String>);

impl PortalEnvironment {
    #[cfg(test)]
    pub fn from_pairs<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        Self(
            pairs
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value.to_owned()))
                .collect(),
        )
    }

    fn var(&self, key: &str) -> Option<&str> {
        self.0
            .get(key)
            .map(String::as_str)
            .filter(|value| !value.is_empty())
    }

    fn home(&self) -> PathBuf {
        self.var("HOME")
            .map(PathBuf::from)
            .or_else(dirs::home_dir)
            .unwrap_or_default()
    }

    fn base_dir(&self, key: &str, fallback: &str) -> PathBuf {
        self.var(key)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| self.home().join(fallback))
    }

    fn dir_list(&self, key: &str, fallback: &str) -> Vec<PathBuf> {
        self.var(key)
            .unwrap_or(fallback)
            .split(':')
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .collect()
    }

    pub fn config_home(&self) -> PathBuf {
        self.base_dir("XDG_CONFIG_HOME", ".config")
    }

    pub fn data_home(&self) -> PathBuf {
        self.base_dir("XDG_DATA_HOME", ".local/share")
    }

    /// `XDG_CURRENT_DESKTOP` in lower case, `A:B` gives two.
    fn desktops(&self) -> Vec<String> {
        self.var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .split(':')
            .filter(|desktop| !desktop.is_empty() && !desktop.contains('/'))
            .map(str::to_ascii_lowercase)
            .collect()
    }

    fn has_display(&self) -> bool {
        self.var("WAYLAND_DISPLAY").is_some() || self.var("DISPLAY").is_some()
    }

    fn portal_dir_override(&self) -> Option<PathBuf> {
        self.var("XDG_DESKTOP_PORTAL_DIR").map(PathBuf::from)
    }

    /// The user's own folder, where Vela keeps its copy of the configuration.
    pub fn user_config_dir(&self) -> PathBuf {
        self.config_home().join(PORTAL_SUBDIR)
    }

    /// In the order the portal reads them; the first folder with a usable file wins.
    pub fn config_dirs(&self) -> Vec<PathBuf> {
        if let Some(dir) = self.portal_dir_override() {
            return vec![dir];
        }
        let mut dirs = vec![self.user_config_dir()];
        dirs.extend(
            self.dir_list("XDG_CONFIG_DIRS", "/etc/xdg")
                .into_iter()
                .map(|dir| dir.join(PORTAL_SUBDIR)),
        );
        dirs.push(Path::new("/etc").join(PORTAL_SUBDIR));
        dirs.push(self.data_home().join(PORTAL_SUBDIR));
        dirs.extend(
            self.dir_list("XDG_DATA_DIRS", "/usr/local/share:/usr/share")
                .into_iter()
                .map(|dir| dir.join(PORTAL_SUBDIR)),
        );
        dirs.push(Path::new("/usr/share").join(PORTAL_SUBDIR));
        dirs
    }

    /// Where the portal looks for `*.portal` files. NixOS sets `NIX_XDG_DESKTOP_PORTAL_DIR` (its
    /// own patch), which like `XDG_DESKTOP_PORTAL_DIR` replaces every other folder.
    pub fn portal_dirs(&self, version: Option<(u32, u32, u32)>) -> Vec<PathBuf> {
        if let Some(dir) = self
            .portal_dir_override()
            .or_else(|| self.var("NIX_XDG_DESKTOP_PORTAL_DIR").map(PathBuf::from))
        {
            return vec![dir];
        }
        let system = Path::new("/usr/share").join(PORTAL_SUBDIR).join("portals");
        if version.is_some_and(|version| version < USER_PORTALS_VERSION) {
            return vec![system];
        }
        let mut dirs = vec![self.user_portal_dir()];
        dirs.extend(
            self.dir_list("XDG_DATA_DIRS", "/usr/local/share:/usr/share")
                .into_iter()
                .map(|dir| dir.join(PORTAL_SUBDIR).join("portals")),
        );
        dirs.push(system);
        dirs
    }

    fn user_portal_dir(&self) -> PathBuf {
        self.data_home().join(PORTAL_SUBDIR).join("portals")
    }
}

/// `systemctl show-environment` prints `KEY=value`, and `$'...'` for values with special
/// characters; those are kept as they are.
fn parse_environment(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines().filter_map(|line| line.split_once('='))
}

fn systemctl(args: &[&str]) -> Result<String, String> {
    let mut command = std::process::Command::new("systemctl");
    command.arg("--user").args(args);
    let output = run_command_captured(command, None, Duration::from_secs(10))
        .map_err(|error| error.describe("systemctl"))?;
    if output.is_success() {
        Ok(output.stdout)
    } else {
        Err(format!("systemctl: {}", output.error_text()))
    }
}

/// The user manager's environment plus the unit's own `Environment=`. Vela's own environment
/// when there is no user manager, and in e2e runs.
pub fn service_environment() -> PortalEnvironment {
    if e2e_restart_command().is_some() {
        return PortalEnvironment(std::env::vars().collect());
    }
    let Ok(manager) = systemctl(&["show-environment"]) else {
        return PortalEnvironment(std::env::vars().collect());
    };
    let mut environment: HashMap<String, String> = parse_environment(&manager)
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect();
    if let Ok(unit) = systemctl(&["show", PORTAL_SERVICE, "-p", "Environment", "--value"]) {
        for (key, value) in unit
            .split_whitespace()
            .filter_map(|pair| pair.split_once('='))
        {
            environment.insert(key.to_owned(), value.to_owned());
        }
    }
    PortalEnvironment(environment)
}

/// The `[preferred]` value of `key`, as the portal's key file parser reads it.
pub fn preferred_value(content: &str, key: &str) -> Option<String> {
    let mut in_preferred = false;
    let mut value = None;
    for line in content.lines().map(str::trim) {
        if line.starts_with('[') {
            in_preferred = line == PREFERRED;
        } else if in_preferred {
            if let Some((name, rest)) = line.split_once('=') {
                if name.trim() == key {
                    value = Some(rest.trim().to_owned());
                }
            }
        }
    }
    value
}

/// A file counts only with at least one key in `[preferred]`; else the portal looks further.
fn has_preferred_keys(content: &str) -> bool {
    let mut in_preferred = false;
    content.lines().map(str::trim).any(|line| {
        if line.starts_with('[') {
            in_preferred = line == PREFERRED;
            return false;
        }
        in_preferred && !line.starts_with('#') && line.contains('=')
    })
}

/// `content` with the `[preferred]` line of `key` set to `value` (removed for `None`); every
/// other line stays as it was.
pub fn with_preferred_value(content: &str, key: &str, value: Option<&str>) -> String {
    let mut result = String::new();
    let mut in_preferred = false;
    let mut has_section = false;
    let mut written = false;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            if in_preferred && !written {
                if let Some(value) = value {
                    result.push_str(&format!("{key}={value}\n"));
                }
                written = true;
            }
            in_preferred = trimmed == PREFERRED;
            has_section |= in_preferred;
        } else if in_preferred
            && trimmed
                .split_once('=')
                .is_some_and(|(name, _)| name.trim() == key)
        {
            if let (false, Some(value)) = (written, value) {
                result.push_str(&format!("{key}={value}\n"));
            }
            written = true;
            continue;
        }
        result.push_str(line);
        result.push('\n');
    }
    if !written {
        if let Some(value) = value {
            if !has_section {
                if !result.is_empty() && !result.ends_with("\n\n") {
                    result.push('\n');
                }
                result.push_str(PREFERRED);
                result.push('\n');
            }
            result.push_str(&format!("{key}={value}\n"));
        }
    }
    result
}

pub fn list(value: &str) -> Vec<&str> {
    value
        .split(';')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .collect()
}

/// The file the portal reads now: per folder `<desktop>-portals.conf` for each desktop, then
/// `portals.conf`.
pub fn active_config(environment: &PortalEnvironment) -> Option<PathBuf> {
    let mut names: Vec<String> = environment
        .desktops()
        .iter()
        .map(|desktop| format!("{desktop}-portals.conf"))
        .collect();
    names.push("portals.conf".to_owned());
    environment.config_dirs().into_iter().find_map(|dir| {
        names.iter().map(|name| dir.join(name)).find(|path| {
            std::fs::read_to_string(path).is_ok_and(|content| has_preferred_keys(&content))
        })
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backend {
    pub name: String,
    pub dbus_name: String,
    interfaces: Vec<String>,
    use_in: Vec<String>,
}

impl Backend {
    fn offers_file_chooser(&self) -> bool {
        self.interfaces
            .iter()
            .any(|interface| interface == FILE_CHOOSER)
    }
}

fn parse_portal_file(name: &str, content: &str) -> Option<Backend> {
    let mut in_portal = false;
    let mut backend = Backend {
        name: name.to_owned(),
        dbus_name: String::new(),
        interfaces: Vec::new(),
        use_in: Vec::new(),
    };
    for line in content.lines().map(str::trim) {
        if line.starts_with('[') {
            in_portal = line == "[portal]";
            continue;
        }
        let Some((key, value)) = line.split_once('=').filter(|_| in_portal) else {
            continue;
        };
        let entries = || list(value).into_iter().map(str::to_owned).collect();
        match key.trim() {
            "DBusName" => backend.dbus_name = value.trim().to_owned(),
            "Interfaces" => backend.interfaces = entries(),
            "UseIn" => backend.use_in = entries(),
            _ => {}
        }
    }
    (!backend.dbus_name.is_empty()).then_some(backend)
}

/// Installed backends in the portal's order: the first file of a name wins, backends meant for
/// the current desktop (`UseIn`) come first, then by name.
pub fn installed_backends(
    environment: &PortalEnvironment,
    version: Option<(u32, u32, u32)>,
) -> Vec<Backend> {
    let mut backends: Vec<Backend> = Vec::new();
    for dir in environment.portal_dirs(version) {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut files: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        files.sort();
        for path in files {
            let Some(name) = path
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.strip_suffix(".portal"))
            else {
                continue;
            };
            if backends.iter().any(|backend| backend.name == name) {
                continue;
            }
            if let Some(backend) = std::fs::read_to_string(&path)
                .ok()
                .and_then(|content| parse_portal_file(name, &content))
            {
                backends.push(backend);
            }
        }
    }
    let desktops = environment.desktops();
    let rank = |backend: &Backend| {
        desktops
            .iter()
            .position(|desktop| {
                backend
                    .use_in
                    .iter()
                    .any(|use_in| use_in.eq_ignore_ascii_case(desktop))
            })
            .unwrap_or(usize::MAX)
    };
    backends.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| a.name.cmp(&b.name)));
    backends
}

/// The `FileChooser` value without Vela, else the `default` value, else the backend the portal
/// falls back to without a configuration.
fn previous_entries(content: Option<&str>, backends: &[Backend]) -> Vec<String> {
    let configured = |key: &str| {
        content
            .and_then(|content| preferred_value(content, key))
            .map(|value| {
                list(&value)
                    .into_iter()
                    .filter(|entry| *entry != BACKEND)
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .filter(|entries| !entries.is_empty())
    };
    configured(FILE_CHOOSER)
        .or_else(|| configured("default"))
        .unwrap_or_else(|| {
            fallback_backend(backends)
                .map(|backend| vec![backend.name.clone()])
                .unwrap_or_default()
        })
}

/// Without a configured backend the portal takes one meant for the desktop (`UseIn`), else gtk.
fn fallback_backend(backends: &[Backend]) -> Option<&Backend> {
    backends
        .iter()
        .filter(|backend| backend.name != BACKEND && backend.offers_file_chooser())
        .find(|backend| !backend.use_in.is_empty())
        .or_else(|| {
            backends
                .iter()
                .find(|backend| backend.name == "gtk" && backend.offers_file_chooser())
        })
}

/// The backend that would answer without Vela: the first installed entry of the previous list
/// that offers the file chooser, never Vela. `*` stands for any backend.
pub fn previous_backend(content: Option<&str>, backends: &[Backend]) -> Option<Backend> {
    let candidates = |entry: &str| -> Vec<&Backend> {
        backends
            .iter()
            .filter(|backend| {
                backend.name != BACKEND
                    && backend.offers_file_chooser()
                    && (entry == "*" || backend.name == entry)
            })
            .collect()
    };
    previous_entries(content, backends)
        .iter()
        .find_map(|entry| candidates(entry).first().copied())
        .or_else(|| fallback_backend(backends))
        .cloned()
}

/// The new `FileChooser` value: Vela first, the previous backends after it, so the portal still
/// finds one when Vela is uninstalled.
pub fn enabled_value(content: Option<&str>, backends: &[Backend]) -> String {
    let previous = previous_entries(content, backends);
    if previous.is_empty() {
        return format!("{BACKEND};*");
    }
    format!("{BACKEND};{}", previous.join(";"))
}

fn names_vela_first(content: &str) -> bool {
    preferred_value(content, FILE_CHOOSER)
        .is_some_and(|value| list(&value).first() == Some(&BACKEND))
}

/// What Vela changed, to put it back.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Backup {
    pub path: PathBuf,
    /// The `FileChooser` value before; `None` when the file had no such line.
    pub previous_value: Option<String>,
    /// Vela created the file as a copy of this content; it is removed again while it still
    /// matches after the old value is back.
    pub created_from: Option<String>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
struct PortalState {
    backup: Option<Backup>,
    /// The portal process that still runs with the configuration from before the last change.
    stale_portal_pid: Option<u32>,
    /// The AppImage wrote `vela.portal` to the user's data folder.
    user_portal_file: Option<PathBuf>,
}

fn state_path() -> Result<PathBuf, String> {
    session_service::config_file(STATE_FILE)
}

fn read_state() -> PortalState {
    state_path()
        .ok()
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn write_state(state: &PortalState) -> Result<(), String> {
    let path = state_path()?;
    if state.backup.is_none()
        && state.stale_portal_pid.is_none()
        && state.user_portal_file.is_none()
    {
        return remove_optional(&path);
    }
    let bytes = serde_json::to_vec_pretty(state).map_err(|error| error.to_string())?;
    crate::utils::write_file_atomically(&path, &bytes)
}

fn is_symlink(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink())
}

/// Puts Vela first in the active configuration, in the user's copy of it. Nothing changes when
/// that copy is a link (home-manager) or another file of that name is in the way.
pub fn apply_enabled(
    environment: &PortalEnvironment,
    backends: &[Backend],
) -> Result<Backup, String> {
    let active = active_config(environment);
    let user_dir = environment.user_config_dir();
    let target = match &active {
        Some(path) => user_dir.join(path.file_name().unwrap_or_default()),
        None => user_dir.join("portals.conf"),
    };
    if is_symlink(&target) {
        return Err(format!(
            "{} is a link managed by another tool. Add {FILE_CHOOSER}={BACKEND};... to its [preferred] section there.",
            target.display()
        ));
    }
    let source = match &active {
        Some(path) => Some(std::fs::read_to_string(path).map_err(|error| error.to_string())?),
        None => None,
    };
    let created = active.as_deref() != Some(target.as_path());
    if created && target.exists() {
        return Err(format!(
            "{} exists, but the portal does not read it. Check that file first.",
            target.display()
        ));
    }
    let content = source.clone().unwrap_or_default();
    let backup = Backup {
        path: target.clone(),
        previous_value: preferred_value(&content, FILE_CHOOSER),
        created_from: created.then(|| content.clone()),
    };
    let value = enabled_value(source.as_deref(), backends);
    crate::utils::write_file_atomically(
        &target,
        with_preferred_value(&content, FILE_CHOOSER, Some(&value)).as_bytes(),
    )?;
    Ok(backup)
}

/// Puts the old value back while the file still names Vela first; a newer choice stays. A file
/// Vela created goes again when nothing else in it changed.
pub fn apply_disabled(
    backup: Option<&Backup>,
    environment: &PortalEnvironment,
) -> Result<(), String> {
    let path = match backup {
        Some(backup) => backup.path.clone(),
        None => match active_config(environment) {
            Some(path) => path,
            None => return Ok(()),
        },
    };
    if is_symlink(&path) {
        return Ok(());
    }
    let Some(content) = read_optional(&path)? else {
        return Ok(());
    };
    if !names_vela_first(&content) {
        return Ok(());
    }
    let restored = match backup {
        Some(backup) => {
            with_preferred_value(&content, FILE_CHOOSER, backup.previous_value.as_deref())
        }
        None => {
            let value = preferred_value(&content, FILE_CHOOSER).unwrap_or_default();
            let rest: Vec<&str> = list(&value)
                .into_iter()
                .filter(|entry| *entry != BACKEND)
                .collect();
            let rest = rest.join(";");
            with_preferred_value(
                &content,
                FILE_CHOOSER,
                (!rest.is_empty()).then_some(rest.as_str()),
            )
        }
    };
    if backup.and_then(|backup| backup.created_from.as_deref()) == Some(restored.as_str()) {
        return remove_optional(&path);
    }
    crate::utils::write_file_atomically(&path, restored.as_bytes())
}

fn parse_version(text: &str) -> Option<(u32, u32, u32)> {
    let version = text.split_whitespace().last()?;
    let mut parts = version.split('.').map(|part| part.parse::<u32>().ok());
    Some((
        parts.next()??,
        parts.next()??,
        parts.next().flatten().unwrap_or(0),
    ))
}

/// From the service's `ExecStart`; `None` when it cannot be read.
fn portal_version() -> Option<(u32, u32, u32)> {
    let exec = systemctl(&["show", PORTAL_SERVICE, "-p", "ExecStart", "--value"]).ok()?;
    let binary = exec
        .split("path=")
        .nth(1)?
        .split([' ', ';'])
        .next()?
        .to_owned();
    let mut command = std::process::Command::new(binary);
    command.arg("--version");
    let output = run_command_captured(command, None, Duration::from_secs(5)).ok()?;
    parse_version(&output.stdout)
}

fn is_appimage() -> bool {
    std::env::var_os("APPIMAGE").is_some()
}

/// Only the AppImage writes `vela.portal` to the user's folder, and only where the portal reads
/// that folder (1.20.1 and later, not with the NixOS patch).
fn user_portal_file(environment: &PortalEnvironment) -> Option<PathBuf> {
    if !is_appimage() {
        return None;
    }
    let version = if e2e_restart_command().is_some() {
        None
    } else {
        portal_version()
    };
    let dir = environment.user_portal_dir();
    environment
        .portal_dirs(version)
        .contains(&dir)
        .then(|| dir.join(format!("{BACKEND}.portal")))
}

fn vela_backend_installed(backends: &[Backend]) -> bool {
    backends
        .iter()
        .any(|backend| backend.name == BACKEND && backend.offers_file_chooser())
}

fn unavailable_reason_for(environment: &PortalEnvironment) -> Option<UnavailableReason> {
    if crate::app_dirs::is_isolated() && e2e_restart_command().is_none() {
        return Some(UnavailableReason::Isolated);
    }
    if !environment.has_display() {
        return Some(UnavailableReason::NoDisplay);
    }
    if !vela_backend_installed(&installed_backends(environment, None))
        && user_portal_file(environment).is_none()
    {
        return Some(UnavailableReason::PortalMissing);
    }
    None
}

pub fn is_enabled_in(environment: &PortalEnvironment) -> bool {
    active_config(environment)
        .and_then(|path| std::fs::read_to_string(path).ok())
        .is_some_and(|content| names_vela_first(&content))
}

pub fn is_enabled() -> bool {
    is_enabled_in(&service_environment())
}

/// Whether this instance answers dialogs: while enabled, or in an e2e run.
/// Also while the running portal still has the configuration from before a change: after
/// "turn off at next login" it keeps asking Vela until it restarts.
pub fn answers_dialogs() -> bool {
    e2e_restart_command().is_some()
        || (!crate::app_dirs::is_isolated() && (is_enabled() || restart_pending(&read_state())))
}

fn restart_pending(state: &PortalState) -> bool {
    state
        .stale_portal_pid
        .is_some_and(|pid| portal_pid() == Some(pid))
}

/// The portal starts Vela with the launch flag. While Vela is not its file chooser, that start
/// ends at once and the portal falls back.
pub fn skip_unconfigured_activation() -> bool {
    std::env::args()
        .skip(1)
        .any(|arg| arg == super::LAUNCH_FLAG)
        && !answers_dialogs()
}

/// The process that owns the portal's bus name, `None` while it does not run.
fn portal_pid() -> Option<u32> {
    let connection = zbus::blocking::Connection::session().ok()?;
    let proxy = zbus::blocking::fdo::DBusProxy::new(&connection).ok()?;
    let name = zbus::names::BusName::try_from("org.freedesktop.portal.Desktop").ok()?;
    proxy.get_connection_unix_process_id(name).ok()
}

pub fn status() -> IntegrationStatus {
    let environment = service_environment();
    let state = read_state();
    let enabled = is_enabled_in(&environment);
    let conflicting_dialog_path = state.backup.as_ref().filter(|_| !enabled).map(|backup| {
        active_config(&environment)
            .unwrap_or_else(|| backup.path.clone())
            .display()
            .to_string()
    });
    IntegrationStatus {
        unavailable_reason: unavailable_reason_for(&environment),
        enabled,
        conflicting_dialog_path,
        config_path: state
            .backup
            .as_ref()
            .map(|backup| backup.path.display().to_string()),
        restart_pending: restart_pending(&state),
    }
}

/// The checks before anything changes: the portal finds `vela.portal` (the AppImage writes it
/// first) and the bus can start Vela. Returns the backends the portal sees.
pub fn prepare_backend(environment: &PortalEnvironment) -> Result<Vec<Backend>, String> {
    if let Some(reason) = unavailable_reason_for(environment) {
        return Err(match reason {
            UnavailableReason::NoDisplay => "The portal service has no WAYLAND_DISPLAY or DISPLAY in its environment, so it could not show Vela's dialog. Import it with `systemctl --user import-environment WAYLAND_DISPLAY DISPLAY`.".to_owned(),
            UnavailableReason::PortalMissing => "The portal does not find vela.portal. Install Vela from a package (deb, rpm, or on NixOS add it to xdg.portal.extraPortals).".to_owned(),
            other => format!("Vela can't replace the file dialogs here ({other:?})"),
        });
    }
    let backends = installed_backends(environment, None);
    if vela_backend_installed(&backends) {
        return Ok(backends);
    }
    let path = user_portal_file(environment).ok_or("The portal does not find vela.portal")?;
    crate::utils::write_file_atomically(&path, PORTAL_FILE.as_bytes())?;
    session_service::install_activation(BUS_NAME, super::LAUNCH_FLAG)?;
    let mut state = read_state();
    state.user_portal_file = Some(path);
    write_state(&state)?;
    Ok(installed_backends(environment, None))
}

/// Writes the configuration and keeps the backup. A backup from an earlier time stays while
/// Vela is still first in that file.
pub fn enable(environment: &PortalEnvironment, backends: &[Backend]) -> Result<(), String> {
    let mut state = read_state();
    if is_enabled_in(environment) && state.backup.is_some() {
        return Ok(());
    }
    let backup = apply_enabled(environment, backends)?;
    state.backup = Some(backup);
    write_state(&state)
}

/// Puts back what `enable` and the AppImage changed.
pub fn disable(environment: &PortalEnvironment) -> Result<(), String> {
    let mut state = read_state();
    apply_disabled(state.backup.as_ref(), environment)?;
    state.backup = None;
    if let Some(path) = state.user_portal_file.take() {
        if read_optional(&path)?.as_deref() == Some(PORTAL_FILE) {
            remove_optional(&path)?;
        }
        session_service::remove_activation(BUS_NAME, super::LAUNCH_FLAG)?;
    }
    write_state(&state)
}

/// After "at next login": the running portal keeps the old configuration until it restarts.
pub fn mark_restart_pending(pending: bool) -> Result<(), String> {
    let mut state = read_state();
    state.stale_portal_pid = if pending { portal_pid() } else { None };
    write_state(&state)
}

/// Restarts the portal service (in e2e runs the private portal), which ends screen shares.
pub fn restart_portal() -> Result<(), String> {
    match e2e_restart_command() {
        Some(command) => {
            let mut process = std::process::Command::new("sh");
            process.arg("-c").arg(command);
            let output = run_command_captured(process, None, Duration::from_secs(20))
                .map_err(|error| error.describe("portal restart"))?;
            if output.is_success() {
                Ok(())
            } else {
                Err(format!(
                    "The portal restart failed: {}",
                    output.error_text()
                ))
            }
        }
        None => systemctl(&["try-restart", PORTAL_SERVICE]).map(|_| ()),
    }
}

/// While enabled and the AppImage moved, the activation file follows it.
pub fn refresh_on_startup() {
    let state = read_state();
    if state.user_portal_file.is_none() || !is_appimage() {
        return;
    }
    if let Err(error) = session_service::install_activation(BUS_NAME, super::LAUNCH_FLAG) {
        log::warn!("Could not update the {BUS_NAME} activation file: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn backend(name: &str, file_chooser: bool, use_in: &[&str]) -> Backend {
        Backend {
            name: name.to_owned(),
            dbus_name: format!("org.freedesktop.impl.portal.desktop.{name}"),
            interfaces: if file_chooser {
                vec![FILE_CHOOSER.to_owned()]
            } else {
                vec!["org.freedesktop.impl.portal.Screenshot".to_owned()]
            },
            use_in: use_in.iter().map(|desktop| desktop.to_string()).collect(),
        }
    }

    fn environment(root: &Path, desktop: &str) -> PortalEnvironment {
        let home = root.join("home");
        let config_dirs = format!(
            "{}:{}",
            root.join("etc/xdg").display(),
            root.join("etc2").display()
        );
        let data_dirs = format!(
            "{}:{}",
            root.join("share1").display(),
            root.join("share2").display()
        );
        PortalEnvironment::from_pairs([
            ("HOME", home.to_str().unwrap()),
            ("XDG_CURRENT_DESKTOP", desktop),
            ("XDG_CONFIG_DIRS", config_dirs.as_str()),
            ("XDG_DATA_DIRS", data_dirs.as_str()),
            ("WAYLAND_DISPLAY", "wayland-1"),
        ])
    }

    fn write(path: &Path, content: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    #[test]
    fn the_first_folder_with_a_usable_file_wins_and_desktops_come_before_portals_conf() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let env = environment(root, "Hyprland:GNOME");
        assert_eq!(active_config(&env), None);

        let shared = root.join("share2/xdg-desktop-portal/hyprland-portals.conf");
        write(&shared, "[preferred]\ndefault=hyprland;gtk\n");
        assert_eq!(active_config(&env), Some(shared.clone()));

        // A folder earlier in the order wins even with a less specific name.
        let etc = root.join("etc2/xdg-desktop-portal/portals.conf");
        write(&etc, "[preferred]\ndefault=gtk\n");
        assert_eq!(active_config(&env), Some(etc.clone()));
        // Inside one folder the second desktop comes before portals.conf.
        let gnome = root.join("etc2/xdg-desktop-portal/gnome-portals.conf");
        write(&gnome, "[preferred]\ndefault=gnome\n");
        assert_eq!(active_config(&env), Some(gnome));

        // A file without [preferred] keys does not count.
        let user = root.join("home/.config/xdg-desktop-portal/hyprland-portals.conf");
        write(&user, "# empty\n[preferred]\n");
        assert_eq!(active_config(&env).unwrap().parent(), etc.parent());
        write(&user, "[preferred]\ndefault=gtk\n");
        assert_eq!(active_config(&env), Some(user));
    }

    #[test]
    fn a_linked_user_file_counts_and_is_never_replaced() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let env = environment(root, "Hyprland");
        let managed = root.join("store/hyprland-portals.conf");
        write(&managed, "[preferred]\ndefault=hyprland;gtk\n");
        let link = root.join("home/.config/xdg-desktop-portal/hyprland-portals.conf");
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&managed, &link).unwrap();
        assert_eq!(active_config(&env), Some(link.clone()));
        let backends = [backend("gtk", true, &[])];
        assert!(apply_enabled(&env, &backends).unwrap_err().contains("link"));
        assert_eq!(
            std::fs::read_to_string(&managed).unwrap(),
            "[preferred]\ndefault=hyprland;gtk\n"
        );
    }

    #[test]
    fn the_portal_dir_overrides_replace_every_other_folder() {
        let env = PortalEnvironment::from_pairs([
            ("HOME", "/home/a"),
            ("XDG_DESKTOP_PORTAL_DIR", "/tmp/portal"),
        ]);
        assert_eq!(env.config_dirs(), [PathBuf::from("/tmp/portal")]);
        assert_eq!(env.portal_dirs(None), [PathBuf::from("/tmp/portal")]);

        let nix = PortalEnvironment::from_pairs([
            ("HOME", "/home/a"),
            (
                "NIX_XDG_DESKTOP_PORTAL_DIR",
                "/run/current-system/sw/share/xdg-desktop-portal/portals",
            ),
        ]);
        // The NixOS patch only moves the backends, not the configuration.
        assert_eq!(
            nix.config_dirs()[0],
            PathBuf::from("/home/a/.config/xdg-desktop-portal")
        );
        assert_eq!(nix.portal_dirs(None).len(), 1);

        let plain = PortalEnvironment::from_pairs([("HOME", "/home/a")]);
        assert_eq!(
            plain.portal_dirs(None)[0],
            PathBuf::from("/home/a/.local/share/xdg-desktop-portal/portals")
        );
        assert_eq!(
            plain.portal_dirs(Some((1, 18, 4))),
            [PathBuf::from("/usr/share/xdg-desktop-portal/portals")]
        );
        assert_eq!(plain.portal_dirs(Some((1, 20, 1))).len(), 4);
    }

    #[test]
    fn preferred_value_is_set_and_removed_without_touching_other_lines() {
        let content = "# keep\n[preferred]\ndefault=hyprland;gtk\norg.freedesktop.impl.portal.FileChooser = kde\n\n[other]\nx=1\n";
        assert_eq!(
            preferred_value(content, FILE_CHOOSER).as_deref(),
            Some("kde")
        );
        let enabled = with_preferred_value(content, FILE_CHOOSER, Some("vela;kde"));
        assert_eq!(
            enabled,
            "# keep\n[preferred]\ndefault=hyprland;gtk\norg.freedesktop.impl.portal.FileChooser=vela;kde\n\n[other]\nx=1\n"
        );
        let added = with_preferred_value(
            "[preferred]\ndefault=gtk\n[other]\nx=1\n",
            FILE_CHOOSER,
            Some("vela;gtk"),
        );
        assert_eq!(
            added,
            "[preferred]\ndefault=gtk\norg.freedesktop.impl.portal.FileChooser=vela;gtk\n[other]\nx=1\n"
        );
        assert_eq!(
            with_preferred_value(&added, FILE_CHOOSER, None),
            "[preferred]\ndefault=gtk\n[other]\nx=1\n"
        );
        assert_eq!(
            with_preferred_value("", FILE_CHOOSER, Some("vela;*")),
            "[preferred]\norg.freedesktop.impl.portal.FileChooser=vela;*\n"
        );
        assert_eq!(
            with_preferred_value("[other]\nx=1\n", FILE_CHOOSER, Some("vela")),
            "[other]\nx=1\n\n[preferred]\norg.freedesktop.impl.portal.FileChooser=vela\n"
        );
    }

    #[test]
    fn the_new_value_keeps_the_previous_backends_behind_vela() {
        let backends = [
            backend("gnome", true, &["gnome"]),
            backend("gtk", true, &[]),
            backend("hyprland", false, &["hyprland"]),
            backend(BACKEND, true, &[]),
        ];
        let with_value =
            "[preferred]\ndefault=hyprland;gtk\norg.freedesktop.impl.portal.FileChooser=kde;gtk\n";
        assert_eq!(enabled_value(Some(with_value), &backends), "vela;kde;gtk");
        assert_eq!(
            enabled_value(Some("[preferred]\ndefault=hyprland;gtk\n"), &backends),
            "vela;hyprland;gtk"
        );
        // Running it twice does not add Vela twice.
        assert_eq!(
            enabled_value(
                Some("[preferred]\norg.freedesktop.impl.portal.FileChooser=vela;gtk\n"),
                &backends
            ),
            "vela;gtk"
        );
        assert_eq!(enabled_value(None, &backends), "vela;gnome");
        assert_eq!(
            enabled_value(None, &[backend(BACKEND, true, &[])]),
            "vela;*"
        );
    }

    #[test]
    fn the_previous_backend_skips_vela_missing_and_unfit_entries() {
        let backends = [
            backend("gtk", true, &[]),
            backend("hyprland", false, &["hyprland"]),
            backend("kde", true, &["kde"]),
            backend(BACKEND, true, &[]),
        ];
        let previous =
            |content: &str| previous_backend(Some(content), &backends).map(|backend| backend.name);
        assert_eq!(
            previous(
                "[preferred]\norg.freedesktop.impl.portal.FileChooser=vela;gnome;hyprland;gtk\n"
            )
            .as_deref(),
            Some("gtk")
        );
        assert_eq!(
            previous("[preferred]\ndefault=hyprland;kde\n").as_deref(),
            Some("kde")
        );
        assert_eq!(
            previous("[preferred]\norg.freedesktop.impl.portal.FileChooser=vela;*\n").as_deref(),
            Some("gtk")
        );
        assert_eq!(previous_backend(None, &backends).unwrap().name, "kde");
        assert_eq!(previous_backend(None, &[backend(BACKEND, true, &[])]), None);
        assert_eq!(
            previous_backend(
                Some("[preferred]\norg.freedesktop.impl.portal.FileChooser=vela\n"),
                &[backend(BACKEND, true, &[])]
            ),
            None
        );
    }

    #[test]
    fn installed_backends_follow_the_portal_order() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let env = environment(root, "KDE");
        let portal = |name: &str, use_in: &str| {
            format!("[portal]\nDBusName=org.freedesktop.impl.portal.desktop.{name}\nInterfaces={FILE_CHOOSER};\nUseIn={use_in}\n")
        };
        write(
            &root.join("share1/xdg-desktop-portal/portals/gtk.portal"),
            &portal("gtk", "gnome"),
        );
        write(
            &root.join("share2/xdg-desktop-portal/portals/gtk.portal"),
            "[portal]\nDBusName=org.example.Other\nInterfaces=x\n",
        );
        write(
            &root.join("share2/xdg-desktop-portal/portals/kde.portal"),
            &portal("kde", "KDE"),
        );
        write(
            &root.join("home/.local/share/xdg-desktop-portal/portals/vela.portal"),
            PORTAL_FILE,
        );
        let backends = installed_backends(&env, None);
        let names: Vec<&str> = backends
            .iter()
            .map(|backend| backend.name.as_str())
            .collect();
        assert_eq!(names, ["kde", "gtk", "vela"]);
        assert_eq!(
            backends[1].dbus_name,
            "org.freedesktop.impl.portal.desktop.gtk"
        );
        assert_eq!(backends[2].dbus_name, BUS_NAME);
        assert!(vela_backend_installed(&backends));
        assert!(!vela_backend_installed(&installed_backends(
            &env,
            Some((1, 18, 0))
        )));
    }

    #[test]
    fn enabling_copies_the_active_file_and_disabling_removes_the_unchanged_copy() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let env = environment(root, "Hyprland");
        let system = root.join("share2/xdg-desktop-portal/hyprland-portals.conf");
        let original = "[preferred]\ndefault=hyprland;gtk\n";
        write(&system, original);
        let backends = [backend("gtk", true, &[]), backend(BACKEND, true, &[])];

        let backup = apply_enabled(&env, &backends).unwrap();
        let user = root.join("home/.config/xdg-desktop-portal/hyprland-portals.conf");
        assert_eq!(backup.path, user);
        assert_eq!(backup.previous_value, None);
        assert_eq!(backup.created_from.as_deref(), Some(original));
        assert_eq!(active_config(&env), Some(user.clone()));
        assert!(is_enabled_in(&env));
        assert_eq!(
            std::fs::read_to_string(&user).unwrap(),
            "[preferred]\ndefault=hyprland;gtk\norg.freedesktop.impl.portal.FileChooser=vela;hyprland;gtk\n"
        );
        assert_eq!(std::fs::read_to_string(&system).unwrap(), original);

        apply_disabled(Some(&backup), &env).unwrap();
        assert!(!user.exists());
        assert!(!is_enabled_in(&env));
    }

    #[test]
    fn disabling_keeps_other_changes_and_a_newer_choice() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let env = environment(root, "Hyprland");
        let user = root.join("home/.config/xdg-desktop-portal/hyprland-portals.conf");
        write(
            &user,
            "[preferred]\ndefault=hyprland;gtk\norg.freedesktop.impl.portal.FileChooser=kde\n",
        );
        let backends = [backend("kde", true, &[]), backend(BACKEND, true, &[])];

        let backup = apply_enabled(&env, &backends).unwrap();
        assert_eq!(backup.previous_value.as_deref(), Some("kde"));
        assert_eq!(backup.created_from, None);
        // The user changed something else in the meantime: it stays, the old value comes back.
        let content = std::fs::read_to_string(&user).unwrap();
        std::fs::write(
            &user,
            content.replace("default=hyprland;gtk", "default=gtk"),
        )
        .unwrap();
        apply_disabled(Some(&backup), &env).unwrap();
        assert_eq!(
            std::fs::read_to_string(&user).unwrap(),
            "[preferred]\ndefault=gtk\norg.freedesktop.impl.portal.FileChooser=kde\n"
        );

        // Someone else picked another backend: Vela leaves it alone.
        let backup = apply_enabled(&env, &backends).unwrap();
        std::fs::write(
            &user,
            "[preferred]\norg.freedesktop.impl.portal.FileChooser=gtk\n",
        )
        .unwrap();
        apply_disabled(Some(&backup), &env).unwrap();
        assert_eq!(
            std::fs::read_to_string(&user).unwrap(),
            "[preferred]\norg.freedesktop.impl.portal.FileChooser=gtk\n"
        );

        // A copy Vela made that the user changed afterwards stays, without Vela.
        let created = root.join("home/.config/xdg-desktop-portal/portals.conf");
        std::fs::remove_file(&user).unwrap();
        let backup = apply_enabled(&env, &backends).unwrap();
        assert_eq!(backup.path, created);
        let content = std::fs::read_to_string(&created).unwrap();
        std::fs::write(
            &created,
            format!("{content}org.freedesktop.impl.portal.Screenshot=gnome\n"),
        )
        .unwrap();
        apply_disabled(Some(&backup), &env).unwrap();
        assert_eq!(
            std::fs::read_to_string(&created).unwrap(),
            "[preferred]\norg.freedesktop.impl.portal.Screenshot=gnome\n"
        );

        // Without a backup only Vela leaves the list.
        std::fs::write(
            &created,
            "[preferred]\norg.freedesktop.impl.portal.FileChooser=vela;gtk\n",
        )
        .unwrap();
        apply_disabled(None, &env).unwrap();
        assert_eq!(
            std::fs::read_to_string(&created).unwrap(),
            "[preferred]\norg.freedesktop.impl.portal.FileChooser=gtk\n"
        );
    }

    #[test]
    fn a_user_file_the_portal_does_not_read_stops_enabling() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let env = environment(root, "Hyprland");
        write(
            &root.join("share1/xdg-desktop-portal/hyprland-portals.conf"),
            "[preferred]\ndefault=gtk\n",
        );
        let user = root.join("home/.config/xdg-desktop-portal/hyprland-portals.conf");
        write(&user, "# nothing yet\n");
        assert!(apply_enabled(&env, &[]).is_err());
        assert_eq!(std::fs::read_to_string(&user).unwrap(), "# nothing yet\n");
    }

    #[test]
    fn environment_and_version_text_are_read() {
        let pairs: Vec<_> =
            parse_environment("HOME=/home/a\nXDG_CURRENT_DESKTOP=Hyprland:GNOME\nODD=$'a=b'\n")
                .collect();
        assert_eq!(pairs[1], ("XDG_CURRENT_DESKTOP", "Hyprland:GNOME"));
        assert_eq!(pairs[2], ("ODD", "$'a=b'"));
        let env = PortalEnvironment::from_pairs(pairs);
        assert_eq!(env.desktops(), ["hyprland", "gnome"]);
        assert!(!env.has_display());
        assert_eq!(
            parse_version("xdg-desktop-portal 1.20.4\n"),
            Some((1, 20, 4))
        );
        assert_eq!(parse_version("xdg-desktop-portal 1.18\n"), Some((1, 18, 0)));
        assert_eq!(parse_version(""), None);
    }

    #[test]
    fn the_packaged_portal_file_names_the_bus_name() {
        let backend = parse_portal_file(BACKEND, PORTAL_FILE).unwrap();
        assert_eq!(backend.dbus_name, BUS_NAME);
        assert!(backend.offers_file_chooser());
        assert!(backend.use_in.is_empty());
    }
}
