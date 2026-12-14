// SPDX-License-Identifier: GPL-3.0-or-later

//! Session bus services Vela provides (FileManager1, the file chooser portal backend): the user
//! activation file that starts Vela when it is closed, and claiming the bus name at runtime.

use super::VELA_DESKTOP;
use std::{
    ffi::OsStr,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};
use zbus::{connection::Builder, fdo, object_server::Interface, Connection};

/// A file in Vela's own folder under `~/.config`.
pub(crate) fn config_file(name: &str) -> Result<PathBuf, String> {
    dirs::config_dir()
        .map(|dir| {
            dir.join(VELA_DESKTOP.0.trim_end_matches(".desktop"))
                .join(name)
        })
        .ok_or_else(|| "Could not locate the configuration directory".into())
}

pub(crate) fn activation_path(service: &str) -> Result<PathBuf, String> {
    dirs::data_dir()
        .map(|dir| {
            dir.join("dbus-1/services")
                .join(format!("{service}.service"))
        })
        .ok_or_else(|| "Could not locate the data directory".into())
}

/// The Nix wrapper `bin/vela` of `bin/.vela-wrapped`.
fn wrapper_of(executable: &Path) -> Option<PathBuf> {
    let name = executable.file_name()?.to_str()?;
    let name = name.strip_prefix('.')?.strip_suffix("-wrapped")?;
    Some(executable.with_file_name(name))
}

/// A `vela` on PATH that leads to this executable survives package updates.
pub(crate) fn stable_executable(current: &Path, path_var: Option<&OsStr>) -> PathBuf {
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

/// The AppImage itself, else a stable path to this executable.
pub(crate) fn launch_executable() -> Result<PathBuf, String> {
    match std::env::var_os("APPIMAGE") {
        Some(appimage) => Ok(PathBuf::from(appimage)),
        None => Ok(stable_executable(
            &std::env::current_exe().map_err(|error| error.to_string())?,
            std::env::var_os("PATH").as_deref(),
        )),
    }
}

pub(crate) fn service_file(
    executable: &Path,
    service: &str,
    argument: &str,
) -> Result<String, String> {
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
        "[D-BUS Service]\nName={service}\nExec='{executable_text}' {argument}\n"
    ))
}

pub(crate) fn activation_file(service: &str, argument: &str) -> Result<String, String> {
    service_file(&launch_executable()?, service, argument)
}

pub(crate) fn is_own_activation_file(content: &str, argument: &str) -> bool {
    content
        .lines()
        .any(|line| line.starts_with("Exec=") && line.ends_with(&format!(" {argument}")))
}

pub(crate) fn read_optional(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(content) => Ok(Some(content)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

pub(crate) fn remove_optional(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

/// Lets the session bus start Vela for calls to `service` and returns whether the file changed.
/// Another provider's file is kept.
pub(crate) fn install_activation(service: &str, argument: &str) -> Result<bool, String> {
    let path = activation_path(service)?;
    let content = activation_file(service, argument)?;
    match read_optional(&path)? {
        Some(existing) if existing == content || !is_own_activation_file(&existing, argument) => {
            Ok(false)
        }
        _ => crate::utils::write_file_atomically(&path, content.as_bytes()).map(|()| true),
    }
}

pub(crate) fn remove_activation(service: &str, argument: &str) -> Result<(), String> {
    let path = activation_path(service)?;
    match read_optional(&path)? {
        Some(existing) if is_own_activation_file(&existing, argument) => remove_optional(&path),
        _ => Ok(()),
    }
}

pub(crate) async fn reload_bus_config(connection: &Connection) {
    // dbus-broker only sees new activation files after a reload.
    if let Ok(proxy) = fdo::DBusProxy::new(connection).await {
        let _ = proxy.reload_config().await;
    }
}

/// Serves `interface` at `object` on a connection of its own and asks for `service`. The bus
/// hands the name over when the current owner exits, without replacing it.
pub(crate) async fn claim<I: Interface>(
    service: &str,
    object: &str,
    interface: I,
) -> Result<Connection, String> {
    let connection = Builder::session()
        .and_then(|builder| builder.serve_at(object, interface))
        .map_err(|error| error.to_string())?
        .build()
        .await
        .map_err(|error| error.to_string())?;
    connection
        .request_name_with_flags(service, enumflags2::BitFlags::empty())
        .await
        .map_err(|error| format!("Could not register {service}: {error}"))?;
    Ok(connection)
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn service_file_refuses_paths_it_cannot_quote() {
        for path in ["/opt/it's/vela", "/opt/a\\b/vela", "/opt/a\nb/vela"] {
            assert!(service_file(Path::new(path), "org.example.Name", "--flag").is_err());
        }
        assert_eq!(
            service_file(Path::new("/opt/my apps/vela"), "org.example.Name", "--flag").unwrap(),
            "[D-BUS Service]\nName=org.example.Name\nExec='/opt/my apps/vela' --flag\n"
        );
    }
}
