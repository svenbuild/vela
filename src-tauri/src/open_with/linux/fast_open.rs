// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

//! Starts the app that `xdg-open` would start, without its dozens of helper programs.
//!
//! On a desktop without its own opener (Hyprland, Sway) `xdg-open` asks one program for the file
//! type, searches the lists of default apps and runs the `Exec` line. This follows the scripts of
//! xdg-utils 1.2.1 step by step. Everything they treat specially gives None, then the caller runs
//! `xdg-open` itself.

use super::desktop::{collect_desktop_files, find_in_path};
use std::env;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

#[cfg(test)]
mod tests;

pub(super) fn start_default_app(file_path: &str) -> Option<()> {
    let mut child = default_app_command(Path::new(file_path))?.spawn().ok()?;
    std::thread::spawn(move || child.wait());
    Some(())
}

fn default_app_command(path: &Path) -> Option<Command> {
    if !xdg_open_searches_the_app(|name| env::var(name).unwrap_or_default())
        || !is_plain_local_file(path)
        || gnome_session_is_running()
    {
        return None;
    }
    let desktop_id = default_app(&mime_type(path)?)?;
    let desktop_file = fs::read_to_string(desktop_file(&desktop_id)?).ok()?;
    exec_command(&desktop_file, path)
}

/// Whether `xdg-open` finds no desktop with its own opener and no portal in the environment.
fn xdg_open_searches_the_app(variable: impl Fn(&str) -> String) -> bool {
    const DESKTOPS_WITH_OPENER: [&str; 12] = [
        "cinnamon",
        "deepin",
        "enlightenment",
        "gnome",
        "kde",
        "lubuntu",
        "lxde",
        "lxqt",
        "mate",
        "x-cinnamon",
        "x-generic",
        "xfce",
    ];
    const DECIDING_VARIABLES: [&str; 7] = [
        "DE",
        "DESKTOP",
        "GNOME_DESKTOP_SESSION_ID",
        "KDE_FULL_SESSION",
        "LXQT_SESSION_CONFIG",
        "MATE_DESKTOP_SESSION_ID",
        "NIXOS_XDG_OPEN_USE_PORTAL",
    ];
    let desktops = variable("XDG_CURRENT_DESKTOP").to_lowercase();
    let session = variable("DESKTOP_SESSION").to_lowercase();
    let has_opener = |name: &str| {
        DESKTOPS_WITH_OPENER
            .iter()
            .any(|desktop| name.starts_with(desktop))
    };

    !desktops.is_empty()
        && !desktops.split(':').chain([session.as_str()]).any(has_opener)
        && DECIDING_VARIABLES
            .iter()
            .all(|name| variable(name).is_empty())
        // On X11 it also looks for traces of Xfce on the root window.
        && !variable("WAYLAND_DISPLAY").is_empty()
        // It takes itself out of this list, also for the app.
        && !variable("BROWSER").contains("xdg-open")
        && !Path::new(&variable("XDG_RUNTIME_DIR"))
            .join("flatpak-info")
            .exists()
}

/// `xdg-open` takes this name on the session bus as a sign for GNOME.
fn gnome_session_is_running() -> bool {
    use gtk::gio::{self, prelude::*};

    gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
        .and_then(|bus| {
            bus.call_sync(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "NameHasOwner",
                Some(&("org.gnome.SessionManager",).to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                1000,
                gio::Cancellable::NONE,
            )
        })
        .ok()
        .and_then(|reply| reply.child_value(0).get())
        .unwrap_or(true)
}

/// A readable file without links in its path, on a mount that answers. Goes from the root down, so
/// that no link leads to a dead mount.
fn is_plain_local_file(path: &Path) -> bool {
    let Some(text) = path.to_str() else {
        return false;
    };
    let is_normal = path.is_absolute()
        && path.components().collect::<PathBuf>().as_os_str() == path.as_os_str()
        && !path.components().any(|part| part == Component::ParentDir)
        // The scripts pass names through echo and grep.
        && !text.contains(|character: char| character == '\\' || character.is_control());
    if !is_normal || crate::dir_reader::path_may_hang(text) {
        return false;
    }

    let mut parts: Vec<&Path> = path.ancestors().collect();
    parts.reverse();
    parts
        .iter()
        .all(|part| fs::symlink_metadata(part).is_ok_and(|metadata| !metadata.is_symlink()))
        && path.is_file()
        && fs::File::open(path).is_ok()
}

/// The answer of the program that `xdg-mime query filetype` asks: `mimetype` from Perl if there is
/// one, or else `file`.
fn mime_type(path: &Path) -> Option<String> {
    let xdg_open = fs::read_to_string(find_in_path("xdg-open")?).ok()?;
    let (before, _) = xdg_open.split_once(" query default \"$filetype\"")?;
    let xdg_mime = fs::read_to_string(find_in_path(before.rsplit("$(").next()?)?).ok()?;
    if !xdg_open.contains("\"xdg-open 1.2.1\"") || !xdg_mime.contains("\"xdg-mime 1.2.1\"") {
        return None;
    }

    let (before, _) = xdg_mime.split_once(" --brief --dereference --mime-type \"$1\" 2>")?;
    let file_program = before.rsplit(char::is_whitespace).next()?;
    // NixOS sets the search path for `mimetype` in the script.
    let exports: String = xdg_mime
        .lines()
        .filter(|line| line.starts_with("export "))
        .flat_map(|line| [line, "\n"])
        .collect();
    let script = format!(
        "{exports}command -v mimetype >/dev/null && exec mimetype --brief --dereference \"$1\"\n\
         exec {file_program} --brief --dereference --mime-type \"$1\""
    );
    let output = Command::new("sh")
        .args(["-c", &script, "sh"])
        .arg(path)
        .output()
        .ok()?;
    let answer = String::from_utf8(output.stdout).ok()?;
    let mime_type = answer.trim_end();
    let is_mime_type =
        mime_type.contains('/') && !mime_type.starts_with('-') && is_made_of(mime_type, "/.-+_");
    is_mime_type.then(|| mime_type.to_string())
}

fn is_made_of(text: &str, more_characters: &str) -> bool {
    text.chars()
        .all(|character| character.is_ascii_alphanumeric() || more_characters.contains(character))
}

fn directories(home_variable: &str, home_folder: &str, variable: &str, or: &str) -> Vec<PathBuf> {
    let value = |name: &str| env::var(name).ok().filter(|value| !value.is_empty());
    let home = value(home_variable)
        .unwrap_or_else(|| format!("{}/{home_folder}", value("HOME").unwrap_or_default()));
    let others = value(variable).unwrap_or_else(|| or.to_string());
    home.split(':')
        .chain(others.split(':'))
        .filter(|folder| !folder.is_empty())
        .map(PathBuf::from)
        .collect()
}

fn application_folders() -> Vec<PathBuf> {
    directories(
        "XDG_DATA_HOME",
        ".local/share",
        "XDG_DATA_DIRS",
        "/usr/local/share:/usr/share",
    )
    .iter()
    .map(|folder| folder.join("applications"))
    .collect()
}

/// What `xdg-mime query default` prints: the first list with an entry for exactly this type
/// decides, first the choices of the user and the system, then what the apps say they open.
fn default_app(mime_type: &str) -> Option<String> {
    let key = format!("{mime_type}=");
    let desktops = env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let config_folders = directories("XDG_CONFIG_HOME", ".config", "XDG_CONFIG_DIRS", "/etc/xdg");
    let application_folders = application_folders();

    for folder in config_folders.iter().chain(&application_folders) {
        let own_lists = desktops
            .split(':')
            .filter(|desktop| !desktop.is_empty())
            .map(|desktop| format!("{}-mimeapps.list", desktop.to_ascii_lowercase()));
        for list in own_lists.chain(["mimeapps.list".to_string()]) {
            let Ok(bytes) = fs::read(folder.join(list)) else {
                continue;
            };
            let apps = chosen_apps(&String::from_utf8_lossy(&bytes), &key);
            if !apps.is_empty() {
                return first_app(&apps);
            }
        }
    }

    let menu_prefix = env::var("XDG_MENU_PREFIX").unwrap_or_default();
    for folder in &application_folders {
        for prefix in [menu_prefix.as_str(), ""] {
            for list in ["defaults.list", "mimeinfo.cache"] {
                let Ok(bytes) = fs::read(folder.join(format!("{prefix}{list}"))) else {
                    continue;
                };
                let content = String::from_utf8_lossy(&bytes);
                if let Some(line) = content.lines().find(|line| grep_finds(line, &key)) {
                    return first_app(line.strip_prefix(&key)?);
                }
            }
        }
    }
    None
}

/// The script searches the type as a pattern anywhere in the line, so another type can match.
fn grep_finds(line: &str, key: &str) -> bool {
    line.as_bytes().windows(key.len()).any(|part| {
        part.iter()
            .zip(key.bytes())
            .all(|(byte, key_byte)| key_byte == b'.' || *byte == key_byte)
    })
}

fn chosen_apps(list: &str, key: &str) -> String {
    let mut in_defaults = false;
    for line in list.split('\n') {
        if line.starts_with('[') {
            in_defaults = line.starts_with("[Default Applications]");
        } else if let (true, Some(apps)) = (in_defaults, line.strip_prefix(key)) {
            return apps.to_string();
        }
    }
    String::new()
}

/// `xdg-mime` skips apps that are not installed; then [`desktop_file`] or the start fails.
fn first_app(apps: &str) -> Option<String> {
    let app = apps.split(';').next()?;
    (app.ends_with(".desktop") && is_made_of(app, "._-+")).then(|| app.to_string())
}

/// The file of the app directly in the first applications folder that has it. The two scripts
/// search subfolders in different ways, so a file there that could be the app as well gives None.
fn desktop_file(desktop_id: &str) -> Option<PathBuf> {
    for folder in application_folders() {
        let mut files = Vec::new();
        collect_desktop_files(&folder, "", 0, &mut files);
        let in_subfolder = files.iter().any(|(_, path)| {
            path.parent() != Some(&folder)
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_none_or(|name| desktop_id.ends_with(name))
        });
        if in_subfolder {
            return None;
        }
        if files.iter().any(|(file_id, _)| file_id == desktop_id) {
            return Some(folder.join(desktop_id));
        }
    }
    None
}

/// The `Exec` line as `xdg-open` runs it: split at spaces, `%f`, `%F`, `%u` and `%U` become the
/// path. None for quotes, other codes and everything else a shell could change.
fn exec_command(desktop_file: &str, path: &Path) -> Option<Command> {
    let mut in_entry = false;
    let mut exec_lines = Vec::new();
    // The shell does not read a last line without a line break.
    for line in desktop_file.rsplit_once('\n')?.0.split('\n') {
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
        } else if line.starts_with("Exec") {
            exec_lines.push(line.strip_prefix("Exec=").filter(|_| in_entry));
        }
    }
    if exec_lines.iter().flatten().count() != 1 {
        return None;
    }
    // xdg-mime checks the program of the first line, whatever section it is in.
    let exec = (*exec_lines.first()?)?;
    if !is_made_of(exec, " \t%+,-./:=@_") {
        return None;
    }

    let mut words = exec.split([' ', '\t']).filter(|word| !word.is_empty());
    let program = words.next()?;
    if program.starts_with('-') || program.contains(['=', '%']) {
        return None;
    }
    let mut command = Command::new(program);
    let mut has_path = false;
    for word in words {
        if ["%f", "%F", "%u", "%U"].contains(&word) {
            command.arg(path);
            has_path = true;
        } else if word.contains('%') {
            return None;
        } else {
            command.arg(word);
        }
    }
    has_path.then_some(command)
}
