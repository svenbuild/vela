// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use super::desktop::{
    desktop_id_to_program, find_desktop_file, get_gio_mime_info, get_mimeapps_entries,
    get_user_default_app, get_xdg_default_app, merge_desktop_ids, GioMimeInfo, MimeappsEntries,
};
use super::mime::get_mime_type;
use crate::open_with::types::{AssociatedProgram, GetAssociatedProgramsResult, OpenWithResult};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::process::Command;

pub fn get_associated_programs_impl(file_path: &str) -> GetAssociatedProgramsResult {
    let path = Path::new(file_path);
    if !path.exists() {
        return GetAssociatedProgramsResult {
            success: false,
            recommended_programs: vec![],
            other_programs: vec![],
            default_program: None,
            file_type: None,
            error: Some(format!("Path not found: {}", file_path)),
        };
    }

    log::info!("Open With Linux: resolving apps for {}", file_path);

    let mime_type = match get_mime_type(path) {
        Ok(value) => value,
        Err(message) => {
            log::warn!(
                "Open With Linux: failed to resolve mime type for {}: {}",
                file_path,
                message
            );
            return GetAssociatedProgramsResult {
                success: false,
                recommended_programs: vec![],
                other_programs: vec![],
                default_program: None,
                file_type: None,
                error: Some(message),
            };
        }
    };

    log::info!("Open With Linux: mime type {}", mime_type);

    let gio_info = get_gio_mime_info_or_empty(&mime_type);
    let mimeapps_entries = get_mimeapps_entries(&mime_type);
    let default_desktop_id = resolve_default_desktop_id(&mime_type, &gio_info, &mimeapps_entries);

    if let Some(default_id) = default_desktop_id.as_ref() {
        log::info!("Open With Linux: default desktop id {}", default_id);
    } else {
        log::info!("Open With Linux: default desktop id not found");
    }

    let mut default_program: Option<AssociatedProgram> = None;
    if let Some(desktop_id) = default_desktop_id.as_ref() {
        if let Some(program) = desktop_id_to_program(desktop_id, true) {
            default_program = Some(program);
        } else {
            log::warn!(
                "Open With Linux: default desktop id not resolved {}",
                desktop_id
            );
        }
    }

    let mut seen_ids: HashSet<String> = HashSet::new();
    if let Some(desktop_id) = default_desktop_id.as_ref() {
        seen_ids.insert(desktop_id.to_lowercase());
    }
    // One app can ship several desktop files for one type (Okular has one per format).
    let mut seen_names: HashSet<String> = default_program
        .iter()
        .map(|program| program.name.to_lowercase())
        .collect();

    let mut recommended_programs: Vec<AssociatedProgram> = Vec::new();
    let mut other_programs: Vec<AssociatedProgram> = Vec::new();

    let mut recommended_ids: Vec<String> = Vec::new();
    let mut other_ids: Vec<String> = Vec::new();

    merge_desktop_ids(&mut recommended_ids, &gio_info.recommended_apps);
    merge_desktop_ids(&mut recommended_ids, &mimeapps_entries.recommended_apps);

    merge_desktop_ids(&mut other_ids, &gio_info.registered_apps);
    merge_desktop_ids(&mut other_ids, &mimeapps_entries.other_apps);

    log::info!(
        "Open With Linux: candidates default={} recommended={} other={}",
        default_desktop_id.is_some(),
        recommended_ids.len(),
        other_ids.len()
    );

    for desktop_id in recommended_ids {
        if seen_ids.contains(&desktop_id.to_lowercase()) {
            continue;
        }
        if let Some(program) = desktop_id_to_program(&desktop_id, false) {
            seen_ids.insert(desktop_id.to_lowercase());
            if seen_names.insert(program.name.to_lowercase()) {
                recommended_programs.push(program);
            }
        } else {
            log::warn!(
                "Open With Linux: recommended desktop id not resolved {}",
                desktop_id
            );
        }
    }

    for desktop_id in other_ids {
        if seen_ids.contains(&desktop_id.to_lowercase()) {
            continue;
        }
        if let Some(program) = desktop_id_to_program(&desktop_id, false) {
            seen_ids.insert(desktop_id.to_lowercase());
            if seen_names.insert(program.name.to_lowercase()) {
                other_programs.push(program);
            }
        } else {
            log::warn!(
                "Open With Linux: other desktop id not resolved {}",
                desktop_id
            );
        }
    }

    log::info!(
        "Open With Linux: resolved default={} recommended={} other={}",
        default_program.is_some(),
        recommended_programs.len(),
        other_programs.len()
    );

    GetAssociatedProgramsResult {
        success: true,
        recommended_programs,
        other_programs,
        default_program,
        file_type: Some(mime_type),
        error: None,
    }
}

fn get_gio_mime_info_or_empty(mime_type: &str) -> GioMimeInfo {
    get_gio_mime_info(mime_type).unwrap_or(GioMimeInfo {
        default_app: None,
        recommended_apps: vec![],
        registered_apps: vec![],
    })
}

fn resolve_default_desktop_id(
    mime_type: &str,
    gio_info: &GioMimeInfo,
    mimeapps_entries: &MimeappsEntries,
) -> Option<String> {
    gio_info
        .default_app
        .clone()
        .or_else(|| mimeapps_entries.default_app.clone())
        .or_else(|| get_xdg_default_app(mime_type))
}

fn group_paths_by_default_desktop_id(file_paths: &[String]) -> Vec<(Option<String>, Vec<String>)> {
    let mut desktop_ids_by_mime_type: HashMap<String, Option<String>> = HashMap::new();
    let mut groups: Vec<(Option<String>, Vec<String>)> = Vec::new();

    for file_path in file_paths {
        let desktop_id = get_mime_type(Path::new(file_path))
            .ok()
            .and_then(|mime_type| {
                desktop_ids_by_mime_type
                    .entry(mime_type.clone())
                    .or_insert_with(|| {
                        let gio_info = get_gio_mime_info_or_empty(&mime_type);
                        let mimeapps_entries = get_mimeapps_entries(&mime_type);
                        resolve_default_desktop_id(&mime_type, &gio_info, &mimeapps_entries)
                    })
                    .clone()
            });

        match groups
            .iter_mut()
            .find(|(group_desktop_id, _)| *group_desktop_id == desktop_id)
        {
            Some((_, group_paths)) => group_paths.push(file_path.clone()),
            None => groups.push((desktop_id, vec![file_path.clone()])),
        }
    }

    groups
}

fn open_path_with_xdg_open(file_path: &str) -> OpenWithResult {
    match Command::new("xdg-open").arg(file_path).spawn() {
        Ok(_) => OpenWithResult {
            success: true,
            error: None,
        },
        Err(spawn_error) => OpenWithResult {
            success: false,
            error: Some(format!("Failed to open file: {}", spawn_error)),
        },
    }
}

/// The desktops whose own opener `xdg-open` calls. On any other one, for example Hyprland or Sway,
/// it looks up the default app itself and starts dozens of programs for that.
const DESKTOPS_WITH_OPENER: [&str; 11] = [
    "cinnamon",
    "deepin",
    "enlightenment",
    "gnome",
    "kde",
    "lxde",
    "lxqt",
    "mate",
    "x-cinnamon",
    "x-generic",
    "xfce",
];

fn desktop_has_opener(current_desktop: &str) -> bool {
    // Without a name xdg-open finds the desktop on its own.
    current_desktop.is_empty()
        || current_desktop
            .to_lowercase()
            .split(':')
            .any(|name| DESKTOPS_WITH_OPENER.contains(&name) || name.starts_with("gnome-"))
}

/// With the portal, `xdg-open` leaves the choice and a possible question to the desktop.
fn xdg_open_uses_portal() -> bool {
    std::env::var_os("NIXOS_XDG_OPEN_USE_PORTAL").is_some_and(|value| !value.is_empty())
        || std::env::var_os("XDG_RUNTIME_DIR")
            .is_some_and(|folder| Path::new(&folder).join("flatpak-info").exists())
}

/// Starts the app that the user chose as default for the type of the file. None when there is no
/// such choice or the app cannot start this way: without a choice GLib and `xdg-open` can pick
/// different apps, and `xdg-open` decides as before.
fn open_path_with_chosen_app(file_path: &str) -> Option<OpenWithResult> {
    use gtk::gio::{self, prelude::*};

    let file = gio::File::for_path(file_path);
    let content_type = file
        .query_info(
            gio::FILE_ATTRIBUTE_STANDARD_CONTENT_TYPE,
            gio::FileQueryInfoFlags::NONE,
            gio::Cancellable::NONE,
        )
        .ok()?
        .content_type()?;
    let chosen_app = get_user_default_app(&content_type)?;
    let app = file
        .query_default_handler(gio::Cancellable::NONE)
        .ok()?
        .downcast::<gio::DesktopAppInfo>()
        .ok()?;
    // xdg-open starts terminal programs without a terminal window.
    if app.id()? != chosen_app || app.boolean("Terminal") {
        return None;
    }

    app.launch(&[file], None::<&gio::AppLaunchContext>).ok()?;
    Some(OpenWithResult {
        success: true,
        error: None,
    })
}

pub fn open_paths_with_default_apps(file_paths: &[String]) -> OpenWithResult {
    if let [file_path] = file_paths {
        let current_desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        if !xdg_open_uses_portal() && !desktop_has_opener(&current_desktop) {
            if let Some(result) = open_path_with_chosen_app(file_path) {
                return result;
            }
        }
        return open_path_with_xdg_open(file_path);
    }

    for (desktop_id, group_paths) in group_paths_by_default_desktop_id(file_paths) {
        if group_paths.len() > 1 {
            let launched_together = desktop_id
                .as_deref()
                .and_then(|desktop_id| open_with_desktop_id(desktop_id, &group_paths))
                .is_some_and(|launch_result| launch_result.success);

            if launched_together {
                continue;
            }
        }

        for file_path in &group_paths {
            let open_result = open_path_with_xdg_open(file_path);
            if !open_result.success {
                return open_result;
            }
        }
    }

    OpenWithResult {
        success: true,
        error: None,
    }
}

/// Starts the app of a desktop entry with the files and returns GLib's error when it cannot
/// start. None when no desktop entry has this ID, so the caller can treat it as a program path.
pub fn open_with_desktop_id(program_id: &str, file_paths: &[String]) -> Option<OpenWithResult> {
    use gtk::gio::{self, prelude::*};

    let desktop_id = if program_id.ends_with(".desktop") {
        program_id.to_string()
    } else {
        format!("{program_id}.desktop")
    };
    let desktop_path = find_desktop_file(&desktop_id)?;
    let Some(app) = gio::DesktopAppInfo::from_filename(&desktop_path) else {
        return Some(OpenWithResult {
            success: false,
            error: Some(format!("{desktop_id} is not a valid desktop entry")),
        });
    };
    let files: Vec<gio::File> = file_paths.iter().map(gio::File::for_path).collect();

    Some(match app.launch(&files, None::<&gio::AppLaunchContext>) {
        Ok(()) => OpenWithResult {
            success: true,
            error: None,
        },
        Err(launch_error) => OpenWithResult {
            success: false,
            error: Some(format!("{}: {}", app.name(), launch_error.message())),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_desktops_without_their_own_opener_skip_xdg_open() {
        for name in [
            "",
            "KDE",
            "GNOME",
            "ubuntu:GNOME",
            "GNOME-Flashback:GNOME",
            "XFCE",
            "X-Cinnamon",
        ] {
            assert!(desktop_has_opener(name), "{name}");
        }
        for name in ["Hyprland", "sway", "sway:wlroots", "niri"] {
            assert!(!desktop_has_opener(name), "{name}");
        }
    }
}
