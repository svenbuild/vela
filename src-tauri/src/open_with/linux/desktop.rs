// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use crate::open_with::types::AssociatedProgram;
use crate::open_with::utils::load_png_as_base64;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(super) struct GioMimeInfo {
    pub(crate) default_app: Option<String>,
    pub(crate) recommended_apps: Vec<String>,
    pub(crate) registered_apps: Vec<String>,
}

pub(super) struct MimeappsEntries {
    pub(crate) default_app: Option<String>,
    pub(crate) recommended_apps: Vec<String>,
    pub(crate) other_apps: Vec<String>,
}

pub(super) struct DesktopEntry {
    name: Option<String>,
    exec: Option<String>,
    icon: Option<String>,
    is_application: bool,
    hidden: bool,
    try_exec: Option<String>,
    only_show_in: Vec<String>,
    not_show_in: Vec<String>,
}

impl DesktopEntry {
    /// Shown in "Choose another app": a visible, installed app for this desktop
    /// (`XDG_CURRENT_DESKTOP` names) that takes files as arguments.
    fn opens_files(&self, desktops: &[String]) -> bool {
        let shown_here = |names: &[String]| names.iter().any(|name| desktops.contains(name));
        self.is_application
            && !self.hidden
            && (self.only_show_in.is_empty() || shown_here(&self.only_show_in))
            && !shown_here(&self.not_show_in)
            && self.try_exec.as_deref().is_none_or(program_exists)
            && self.exec.as_deref().is_some_and(|exec| {
                ["%f", "%F", "%u", "%U"]
                    .iter()
                    .any(|code| exec.contains(code))
            })
    }
}

fn program_exists(program: &str) -> bool {
    if program.contains('/') {
        return Path::new(program).is_file();
    }
    env::var_os("PATH").is_some_and(|path| {
        env::split_paths(&path).any(|directory| directory.join(program).is_file())
    })
}

fn current_desktops() -> Vec<String> {
    env::var("XDG_CURRENT_DESKTOP")
        .map(|value| value.split(':').map(str::to_string).collect())
        .unwrap_or_default()
}

pub(super) fn get_gio_mime_info(mime_type: &str) -> Option<GioMimeInfo> {
    let output = Command::new("gio")
        .args(["mime", mime_type])
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .output()
        .map_err(|command_error| {
            log::warn!(
                "Open With Linux: gio mime failed for {}: {}",
                mime_type,
                command_error
            );
        })
        .ok()?;

    if !output.status.success() {
        log::warn!(
            "Open With Linux: gio mime exited non-zero for {}",
            mime_type
        );
        return None;
    }

    let content = String::from_utf8_lossy(&output.stdout).to_string();
    let parsed = parse_gio_mime_output(&content);
    log::info!(
        "Open With Linux: gio parsed default={} recommended={} registered={}",
        parsed.default_app.is_some(),
        parsed.recommended_apps.len(),
        parsed.registered_apps.len()
    );
    Some(parsed)
}

fn parse_gio_mime_output(content: &str) -> GioMimeInfo {
    let mut info = GioMimeInfo {
        default_app: None,
        recommended_apps: Vec::new(),
        registered_apps: Vec::new(),
    };

    enum GioSection {
        None,
        Recommended,
        Registered,
    }

    let mut current_section = GioSection::None;

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        if trimmed.starts_with("Default application for") {
            if let Some((_, value)) = trimmed.split_once(':') {
                let default_value = value.trim();
                if !default_value.is_empty()
                    && default_value.to_lowercase() != "none"
                    && default_value.to_lowercase() != "no"
                {
                    info.default_app = Some(default_value.to_string());
                }
            }
            continue;
        }

        if trimmed.starts_with("Recommended applications:") {
            current_section = GioSection::Recommended;
            let inline = trimmed
                .trim_start_matches("Recommended applications:")
                .trim();
            if !inline.is_empty() {
                for entry in parse_desktop_list(inline) {
                    info.recommended_apps.push(entry);
                }
            }
            continue;
        }

        if trimmed.starts_with("Registered applications:")
            || trimmed.starts_with("Other applications:")
        {
            current_section = GioSection::Registered;
            let inline = trimmed
                .trim_start_matches("Registered applications:")
                .trim_start_matches("Other applications:")
                .trim();
            if !inline.is_empty() {
                for entry in parse_desktop_list(inline) {
                    info.registered_apps.push(entry);
                }
            }
            continue;
        }

        let entry = trimmed.trim_end_matches(';').trim();
        if entry.is_empty() {
            continue;
        }

        match current_section {
            GioSection::Recommended => info.recommended_apps.push(entry.to_string()),
            GioSection::Registered => info.registered_apps.push(entry.to_string()),
            GioSection::None => {}
        }
    }

    info
}

pub(super) fn get_mimeapps_entries(mime_type: &str) -> MimeappsEntries {
    let mut entries = MimeappsEntries {
        default_app: None,
        recommended_apps: Vec::new(),
        other_apps: Vec::new(),
    };

    let config_home = env::var("XDG_CONFIG_HOME")
        .ok()
        .map(PathBuf::from)
        .or_else(|| {
            env::var("HOME")
                .ok()
                .map(|home| PathBuf::from(home).join(".config"))
        });

    if let Some(base) = config_home.as_ref() {
        read_mimeapps_file(&base.join("mimeapps.list"), mime_type, &mut entries);
    }

    let data_home = env::var("XDG_DATA_HOME")
        .ok()
        .map(PathBuf::from)
        .or_else(|| {
            env::var("HOME")
                .ok()
                .map(|home| PathBuf::from(home).join(".local/share"))
        });

    if let Some(base) = data_home.as_ref() {
        read_mimeapps_file(
            &base.join("applications").join("mimeapps.list"),
            mime_type,
            &mut entries,
        );
    }

    let config_dirs = env::var("XDG_CONFIG_DIRS").unwrap_or_else(|_| "/etc/xdg".to_string());
    for base in config_dirs.split(':').map(PathBuf::from) {
        read_mimeapps_file(&base.join("mimeapps.list"), mime_type, &mut entries);
    }

    let data_dirs =
        env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".to_string());
    for base in data_dirs.split(':').map(PathBuf::from) {
        read_mimeapps_file(
            &base.join("applications").join("mimeapps.list"),
            mime_type,
            &mut entries,
        );
    }

    merge_desktop_ids(&mut entries.other_apps, &get_mimeinfo_cache_apps(mime_type));

    log::info!(
        "Open With Linux: mimeapps entries default={} recommended={} other={}",
        entries.default_app.is_some(),
        entries.recommended_apps.len(),
        entries.other_apps.len()
    );

    entries
}

pub(super) fn get_xdg_default_app(mime_type: &str) -> Option<String> {
    crate::system_integration::mime::query_default(mime_type)
        .map_err(|error| {
            log::warn!("Open With Linux: could not query default for {mime_type}: {error}")
        })
        .ok()
        .flatten()
}

fn get_mimeinfo_cache_apps(mime_type: &str) -> Vec<String> {
    let mut results: Vec<String> = Vec::new();

    let data_home = env::var("XDG_DATA_HOME")
        .ok()
        .map(PathBuf::from)
        .or_else(|| {
            env::var("HOME")
                .ok()
                .map(|home| PathBuf::from(home).join(".local/share"))
        });

    if let Some(base) = data_home.as_ref() {
        let cache_path = base.join("applications").join("mimeinfo.cache");
        merge_desktop_ids(&mut results, &read_mimeinfo_cache(&cache_path, mime_type));
    }

    let data_dirs =
        env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".to_string());
    for base in data_dirs.split(':').map(PathBuf::from) {
        let cache_path = base.join("applications").join("mimeinfo.cache");
        merge_desktop_ids(&mut results, &read_mimeinfo_cache(&cache_path, mime_type));
    }

    results
}

fn read_mimeinfo_cache(file_path: &Path, mime_type: &str) -> Vec<String> {
    if !file_path.exists() {
        return Vec::new();
    }

    let content = match fs::read_to_string(file_path) {
        Ok(value) => value,
        Err(_) => return Vec::new(),
    };

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        let (key, value) = match trimmed.split_once('=') {
            Some(pair) => pair,
            None => continue,
        };

        if key.trim() != mime_type {
            continue;
        }

        return parse_desktop_list(value);
    }

    Vec::new()
}

fn read_mimeapps_file(file_path: &Path, mime_type: &str, entries: &mut MimeappsEntries) {
    if !file_path.exists() {
        return;
    }

    let content = match fs::read_to_string(file_path) {
        Ok(value) => value,
        Err(_) => return,
    };

    let mut section_name: Option<String> = None;

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section_name = Some(trimmed.trim_matches(['[', ']'].as_ref()).to_string());
            continue;
        }

        if !trimmed.contains('=') {
            continue;
        }

        let (key, value) = match trimmed.split_once('=') {
            Some(pair) => pair,
            None => continue,
        };

        if key.trim() != mime_type {
            continue;
        }

        let desktop_ids = parse_desktop_list(value);

        match section_name.as_deref() {
            Some("Default Applications") => {
                if entries.default_app.is_none() {
                    entries.default_app = desktop_ids.first().cloned();
                }
            }
            Some("Recommended Applications") => {
                merge_desktop_ids(&mut entries.recommended_apps, &desktop_ids);
            }
            Some("Added Associations") => {
                merge_desktop_ids(&mut entries.other_apps, &desktop_ids);
            }
            _ => {}
        }
    }
}

fn parse_desktop_list(value: &str) -> Vec<String> {
    value
        .split(';')
        .filter_map(|entry| {
            let trimmed = entry.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        })
        .collect()
}

pub(super) fn merge_desktop_ids(target: &mut Vec<String>, incoming: &[String]) {
    let mut seen_ids: HashSet<String> = target.iter().map(|item| item.to_lowercase()).collect();
    for desktop_id in incoming {
        if seen_ids.insert(desktop_id.to_lowercase()) {
            target.push(desktop_id.to_string());
        }
    }
}

pub(super) fn desktop_id_to_program(
    desktop_id: &str,
    is_default: bool,
) -> Option<AssociatedProgram> {
    let desktop_file_path = find_desktop_file(desktop_id);
    if desktop_file_path.is_none() {
        log::warn!("Open With Linux: desktop file not found {}", desktop_id);
    }
    let entry = desktop_file_path
        .as_ref()
        .and_then(|path| read_desktop_entry(path));
    Some(build_program(
        desktop_id,
        desktop_file_path.as_ref(),
        entry.as_ref(),
        is_default,
    ))
}

fn build_program(
    desktop_id: &str,
    desktop_file_path: Option<&PathBuf>,
    entry: Option<&DesktopEntry>,
    is_default: bool,
) -> AssociatedProgram {
    let name = entry
        .and_then(|value| value.name.clone())
        .unwrap_or_else(|| desktop_id.trim_end_matches(".desktop").to_string());

    // No GTK fallback: this runs off the main thread, and GTK would only give
    // the generic icon of an executable.
    let icon = entry
        .and_then(|value| value.icon.as_ref())
        .and_then(|value| resolve_icon_path(value, desktop_file_path));

    AssociatedProgram {
        name,
        path: desktop_id.to_string(),
        icon,
        is_default,
    }
}

/// All installed apps that can open files, sorted by name. The first desktop
/// file with an ID wins, so a user entry with `Hidden` or `NoDisplay` hides a
/// system one.
pub(crate) fn installed_apps() -> Vec<AssociatedProgram> {
    let desktops = current_desktops();
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut programs: Vec<AssociatedProgram> = Vec::new();

    for directory in application_dirs() {
        let mut files = Vec::new();
        collect_desktop_files(&directory, "", 0, &mut files);
        for (desktop_id, path) in files {
            if !seen_ids.insert(desktop_id.clone()) {
                continue;
            }
            if let Some(entry) =
                read_desktop_entry(&path).filter(|entry| entry.opens_files(&desktops))
            {
                programs.push(build_program(&desktop_id, Some(&path), Some(&entry), false));
            }
        }
    }

    programs.sort_by_cached_key(|program| program.name.to_lowercase());
    programs
}

const MAX_APPLICATION_DIR_DEPTH: usize = 4;

/// Desktop files below an applications folder with their IDs: a file in a
/// subfolder gets the folder names in front, `kde4/foo.desktop` is `kde4-foo.desktop`.
fn collect_desktop_files(
    directory: &Path,
    prefix: &str,
    depth: usize,
    files: &mut Vec<(String, PathBuf)>,
) {
    let Ok(dir_entries) = fs::read_dir(directory) else {
        return;
    };
    for dir_entry in dir_entries.flatten() {
        let name = dir_entry.file_name().to_string_lossy().into_owned();
        let path = dir_entry.path();
        if path.is_dir() {
            if depth < MAX_APPLICATION_DIR_DEPTH {
                collect_desktop_files(&path, &format!("{prefix}{name}-"), depth + 1, files);
            }
        } else if name.ends_with(".desktop") {
            files.push((format!("{prefix}{name}"), path));
        }
    }
}

fn read_desktop_entry(file_path: &Path) -> Option<DesktopEntry> {
    let content = fs::read_to_string(file_path).ok()?;
    let mut in_desktop_entry = false;
    let mut name: Option<String> = None;
    let mut exec: Option<String> = None;
    let mut icon: Option<String> = None;
    let mut is_application = false;
    let mut hidden = false;
    let mut try_exec: Option<String> = None;
    let mut only_show_in: Vec<String> = Vec::new();
    let mut not_show_in: Vec<String> = Vec::new();

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_desktop_entry = trimmed == "[Desktop Entry]";
            continue;
        }

        if !in_desktop_entry || trimmed.starts_with('#') {
            continue;
        }

        if let Some((key, value)) = trimmed.split_once('=') {
            match key {
                "Name" => name = Some(value.trim().to_string()),
                "Exec" => exec = Some(value.trim().to_string()),
                "Icon" => icon = Some(value.trim().to_string()),
                "Type" => is_application = value.trim() == "Application",
                "NoDisplay" | "Hidden" => hidden |= value.trim() == "true",
                "TryExec" => try_exec = Some(value.trim().to_string()),
                "OnlyShowIn" => only_show_in = parse_desktop_list(value),
                "NotShowIn" => not_show_in = parse_desktop_list(value),
                _ => {}
            }
        }
    }

    Some(DesktopEntry {
        name,
        exec,
        icon,
        is_application,
        hidden,
        try_exec,
        only_show_in,
        not_show_in,
    })
}

const MAX_SVG_ICON_BYTES: u64 = 256 * 1024;

fn load_icon_file(path: &Path) -> Option<String> {
    if path.extension().is_some_and(|extension| extension == "svg") {
        if fs::metadata(path).ok()?.len() > MAX_SVG_ICON_BYTES {
            return None;
        }
        let data = fs::read(path).ok()?;
        return Some(format!(
            "data:image/svg+xml;base64,{}",
            BASE64_STANDARD.encode(data)
        ));
    }
    load_png_as_base64(path)
}

/// Finds a PNG or SVG app icon by absolute path, next to the desktop file, in
/// the hicolor theme or in pixmaps.
fn resolve_icon_path(icon_value: &str, desktop_file: Option<&PathBuf>) -> Option<String> {
    let icon_path = Path::new(icon_value);
    if icon_path.is_absolute() {
        return load_icon_file(icon_path);
    }

    let icon_name = icon_value.trim_end_matches(".png").trim_end_matches(".svg");
    let file_names = [format!("{icon_name}.png"), format!("{icon_name}.svg")];
    let mut candidates: Vec<PathBuf> = Vec::new();

    if let Some(parent) = desktop_file.and_then(|path| path.parent()) {
        candidates.extend(file_names.iter().map(|name| parent.join(name)));
    }

    let sizes = [
        "32x32", "48x48", "24x24", "16x16", "64x64", "128x128", "scalable",
    ];
    for base in get_icon_dirs() {
        for size in sizes {
            let apps = base.join("icons/hicolor").join(size).join("apps");
            candidates.extend(file_names.iter().map(|name| apps.join(name)));
        }
        candidates.extend(
            file_names
                .iter()
                .map(|name| base.join("pixmaps").join(name)),
        );
    }

    candidates
        .iter()
        .filter(|candidate| candidate.is_file())
        .find_map(|candidate| load_icon_file(candidate))
}

fn get_icon_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();

    if let Ok(data_home) = env::var("XDG_DATA_HOME") {
        dirs.push(PathBuf::from(data_home));
    } else if let Ok(home) = env::var("HOME") {
        dirs.push(PathBuf::from(home).join(".local/share"));
    }

    if let Ok(data_dirs) = env::var("XDG_DATA_DIRS") {
        for entry in data_dirs.split(':') {
            dirs.push(PathBuf::from(entry));
        }
    } else {
        dirs.push(PathBuf::from("/usr/local/share"));
        dirs.push(PathBuf::from("/usr/share"));
    }

    dirs
}

fn application_dirs() -> Vec<PathBuf> {
    let mut search_dirs: Vec<PathBuf> = Vec::new();

    if let Ok(data_home) = env::var("XDG_DATA_HOME") {
        search_dirs.push(PathBuf::from(data_home).join("applications"));
    } else if let Ok(home) = env::var("HOME") {
        search_dirs.push(PathBuf::from(home).join(".local/share/applications"));
    }

    if let Ok(data_dirs) = env::var("XDG_DATA_DIRS") {
        for entry in data_dirs.split(':') {
            search_dirs.push(PathBuf::from(entry).join("applications"));
        }
    } else {
        search_dirs.push(PathBuf::from("/usr/local/share/applications"));
        search_dirs.push(PathBuf::from("/usr/share/applications"));
    }

    if let Ok(home) = env::var("HOME") {
        search_dirs
            .push(PathBuf::from(home).join(".local/share/flatpak/exports/share/applications"));
    }
    search_dirs.push(PathBuf::from("/var/lib/flatpak/exports/share/applications"));

    search_dirs
}

pub(crate) fn find_desktop_file(desktop_id: &str) -> Option<PathBuf> {
    let target_name = if desktop_id.ends_with(".desktop") {
        desktop_id.to_string()
    } else {
        format!("{}.desktop", desktop_id)
    };

    application_dirs()
        .into_iter()
        .find_map(|base| find_in_application_dir(&base, &target_name, 0))
}

/// The file of a desktop ID below one applications folder. `kde4-foo.desktop`
/// can be `kde4/foo.desktop`; folder names can hold dashes too, so only folders
/// whose name starts the ID are searched.
fn find_in_application_dir(directory: &Path, desktop_id: &str, depth: usize) -> Option<PathBuf> {
    let direct = directory.join(desktop_id);
    if direct.is_file() {
        return Some(direct);
    }
    if depth >= MAX_APPLICATION_DIR_DEPTH || !desktop_id.contains('-') {
        return None;
    }
    fs::read_dir(directory)
        .ok()?
        .flatten()
        .find_map(|dir_entry| {
            let name = dir_entry.file_name();
            let rest = desktop_id.strip_prefix(name.to_str()?)?.strip_prefix('-')?;
            let path = dir_entry.path();
            path.is_dir()
                .then(|| find_in_application_dir(&path, rest, depth + 1))
                .flatten()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs in a process of its own: the folders come from the environment.
    #[test]
    fn base_folders_follow_the_xdg_variables() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_str().unwrap();
        for base in ["home/.local/share", "own", "one", "two"] {
            let applications = temp.path().join(base).join("applications");
            fs::create_dir_all(&applications).unwrap();
            let id = base.replace(['/', '.'], "");
            fs::write(
                applications.join("mimeapps.list"),
                format!("[Default Applications]\ntext/x-test={id}-default.desktop\n"),
            )
            .unwrap();
            fs::write(
                applications.join("mimeinfo.cache"),
                format!("[MIME Cache]\ntext/x-test={id}.desktop\n"),
            )
            .unwrap();
        }
        let run = |data_home: Option<&str>, data_dirs: Option<&str>| {
            let mut command = Command::new(env::current_exe().unwrap());
            command
                .args(["--exact", "--ignored", "--nocapture"])
                .arg("open_with::linux::desktop::tests::print_base_folders")
                .env("HOME", format!("{root}/home"))
                .env("XDG_CONFIG_HOME", format!("{root}/config"))
                .env("XDG_CONFIG_DIRS", format!("{root}/etc"));
            for (name, value) in [("XDG_DATA_HOME", data_home), ("XDG_DATA_DIRS", data_dirs)] {
                match value {
                    Some(value) => command.env(name, value.replace('~', root)),
                    None => command.env_remove(name),
                };
            }
            let output = String::from_utf8(command.output().unwrap().stdout).unwrap();
            let lines = output.lines().filter_map(|line| line.split_once("=> "));
            lines
                .map(|(_, folders)| folders.replace(root, "~"))
                .collect::<Vec<_>>()
        };

        assert_eq!(
            run(None, Some("~/one:~/two/")),
            [
                "~/home/.local/share ~/one ~/two/",
                "~/home/.local/share/applications ~/one/applications ~/two/applications \
                 ~/home/.local/share/flatpak/exports/share/applications \
                 /var/lib/flatpak/exports/share/applications",
                "homelocalshare-default.desktop",
                "homelocalshare.desktop one.desktop two.desktop",
            ]
        );
        assert_eq!(
            run(Some("~/own"), Some("~/two:~/one")),
            [
                "~/own ~/two ~/one",
                "~/own/applications ~/two/applications ~/one/applications \
                 ~/home/.local/share/flatpak/exports/share/applications \
                 /var/lib/flatpak/exports/share/applications",
                "own-default.desktop",
                "own.desktop two.desktop one.desktop",
            ]
        );
        assert_eq!(
            run(Some("~/own"), None)[..3],
            [
                "~/own /usr/local/share /usr/share",
                "~/own/applications /usr/local/share/applications /usr/share/applications \
                 ~/home/.local/share/flatpak/exports/share/applications \
                 /var/lib/flatpak/exports/share/applications",
                "own-default.desktop",
            ]
        );
    }

    #[test]
    #[ignore = "started by the test above"]
    fn print_base_folders() {
        let list = |folders: Vec<PathBuf>| {
            let folders: Vec<_> = folders.iter().map(|path| path.to_str().unwrap()).collect();
            folders.join(" ")
        };
        let entries = get_mimeapps_entries("text/x-test");
        println!("\n=> {}", list(get_icon_dirs()));
        println!("=> {}", list(application_dirs()));
        println!("=> {}", entries.default_app.unwrap());
        println!("=> {}", entries.other_apps.join(" "));
    }

    #[test]
    fn reads_only_the_main_desktop_entry_section() {
        let temp = tempfile::tempdir().unwrap();
        let desktop_file = temp.path().join("viewer.desktop");
        fs::write(&desktop_file, "[Desktop Entry]\nName=Viewer\nName[de]=Betrachter\nExec=\"/opt/file viewer\" %U\nIcon=viewer\n[Desktop Action New]\nName=Other\nExec=ignored\n").unwrap();
        let entry = read_desktop_entry(&desktop_file).unwrap();
        assert_eq!(entry.name.as_deref(), Some("Viewer"));
        assert_eq!(entry.icon.as_deref(), Some("viewer"));
        assert_eq!(entry.exec.as_deref(), Some("\"/opt/file viewer\" %U"));
    }

    #[test]
    fn finds_svg_icons_next_to_the_desktop_file() {
        let temp = tempfile::tempdir().unwrap();
        let desktop_file = temp.path().join("viewer.desktop");
        fs::write(temp.path().join("viewer.svg"), "<svg/>").unwrap();
        assert_eq!(
            resolve_icon_path("viewer", Some(&desktop_file)).as_deref(),
            Some("data:image/svg+xml;base64,PHN2Zy8+")
        );
        assert_eq!(resolve_icon_path("missing", Some(&desktop_file)), None);
    }

    #[test]
    fn only_visible_apps_that_take_files_are_listed() {
        let temp = tempfile::tempdir().unwrap();
        let cases = [
            ("[Desktop Entry]\nType=Application\nExec=viewer %U\n", true),
            ("[Desktop Entry]\nType=Application\nExec=viewer\n", false),
            (
                "[Desktop Entry]\nType=Application\nExec=viewer %f\nNoDisplay=true\n",
                false,
            ),
            (
                "[Desktop Entry]\nType=Application\nExec=viewer %F\nHidden=true\n",
                false,
            ),
            ("[Desktop Entry]\nType=Link\nExec=viewer %u\n", false),
            (
                "[Desktop Entry]\nType=Application\nExec=viewer %u\nTryExec=/nonexistent/viewer\n",
                false,
            ),
            (
                "[Desktop Entry]\nType=Application\nExec=viewer %u\nOnlyShowIn=GNOME;\n",
                false,
            ),
            (
                "[Desktop Entry]\nType=Application\nExec=viewer %u\nOnlyShowIn=KDE;\n",
                true,
            ),
            (
                "[Desktop Entry]\nType=Application\nExec=viewer %u\nNotShowIn=KDE;\n",
                false,
            ),
        ];
        let desktops = vec!["KDE".to_string()];
        for (content, expected) in cases {
            let file = temp.path().join("app.desktop");
            fs::write(&file, content).unwrap();
            assert_eq!(
                read_desktop_entry(&file).unwrap().opens_files(&desktops),
                expected,
                "{content}"
            );
        }
    }

    #[test]
    fn desktop_ids_of_files_in_subfolders_get_the_folder_names() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join("wine/Programs")).unwrap();
        fs::create_dir_all(temp.path().join("vendor-tools")).unwrap();
        fs::write(temp.path().join("top.desktop"), "").unwrap();
        fs::write(temp.path().join("wine/Programs/Notepad.desktop"), "").unwrap();
        fs::write(temp.path().join("vendor-tools/viewer.desktop"), "").unwrap();
        let mut files = Vec::new();
        collect_desktop_files(temp.path(), "", 0, &mut files);
        let mut ids: Vec<String> = files.iter().map(|(id, _)| id.clone()).collect();
        ids.sort();
        assert_eq!(
            ids,
            [
                "top.desktop",
                "vendor-tools-viewer.desktop",
                "wine-Programs-Notepad.desktop"
            ]
        );
        for (id, path) in &files {
            assert_eq!(
                find_in_application_dir(temp.path(), id, 0).as_ref(),
                Some(path)
            );
        }
        assert_eq!(
            find_in_application_dir(temp.path(), "vendor-other.desktop", 0),
            None
        );
    }

    #[test]
    fn reads_mimeapps_sections_and_keeps_the_first_default() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("mimeapps.list");
        fs::write(&file, "[Default Applications]\nimage/png=other.desktop;\ntext/plain=first.desktop;second.desktop;\ntext/plain=ignored.desktop;\n[Added Associations]\ntext/plain=extra.desktop;extra.desktop;\n[Removed Associations]\ntext/plain=removed.desktop;\n").unwrap();
        let mut entries = MimeappsEntries {
            default_app: None,
            recommended_apps: Vec::new(),
            other_apps: Vec::new(),
        };
        read_mimeapps_file(&file, "text/plain", &mut entries);
        assert_eq!(entries.default_app.as_deref(), Some("first.desktop"));
        assert_eq!(entries.other_apps, vec!["extra.desktop"]);
    }

    #[test]
    fn parse_gio_mime_output_reads_default_recommended_and_registered() {
        let content = r"Default application for text/plain: code.desktop

Recommended applications: rec1.desktop; rec2.desktop;

Registered applications: reg1.desktop;
";
        let parsed = parse_gio_mime_output(content);
        assert_eq!(parsed.default_app.as_deref(), Some("code.desktop"));
        assert_eq!(
            parsed.recommended_apps,
            vec!["rec1.desktop", "rec2.desktop"]
        );
        assert_eq!(parsed.registered_apps, vec!["reg1.desktop"]);
    }
}
