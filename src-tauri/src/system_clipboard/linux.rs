// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use gtk::{gdk, glib, Clipboard, TargetEntry, TargetFlags};
use std::sync::mpsc;

use super::types::SystemClipboardFiles;

const URI_LIST: &str = "text/uri-list";
const GNOME_FILES: &str = "x-special/gnome-copied-files";
const KDE_CUT: &str = "application/x-kde-cutselection";

fn with_clipboard<T: Send + 'static>(
    operation: impl FnOnce(Clipboard) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let (send, receive) = mpsc::channel();
    glib::idle_add_once(move || {
        let result = gdk::Display::default()
            .and_then(|display| Clipboard::default(&display))
            .ok_or_else(|| "No GTK clipboard available".to_string())
            .and_then(operation);
        let _ = send.send(result);
    });
    receive.recv().map_err(|error| error.to_string())?
}

fn encode_files(paths: &[String], is_cut: bool) -> Result<Vec<(&'static str, String)>, String> {
    let uris = paths
        .iter()
        .map(|path| glib::filename_to_uri(path, None).map_err(|error| error.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    let mut uri_list = uris.join("\r\n");
    uri_list.push_str("\r\n");
    let action = if is_cut { "cut" } else { "copy" };
    let plain_text = paths.join("\n");
    let mut formats = vec![
        (URI_LIST, uri_list),
        (GNOME_FILES, format!("{action}\n{}", uris.join("\n"))),
        ("text/plain", plain_text.clone()),
        ("UTF8_STRING", plain_text),
    ];
    if is_cut {
        formats.push((KDE_CUT, "1".to_string()));
    }
    Ok(formats)
}

fn decode_uris(data: &str) -> Vec<String> {
    data.trim_end_matches('\0')
        .lines()
        .filter(|line| !line.starts_with('#') && !line.contains('\0'))
        .filter_map(|uri| {
            let (path, host) = glib::filename_from_uri(uri).ok()?;
            if host.is_some_and(|name| !name.eq_ignore_ascii_case("localhost")) {
                return None;
            }
            path.into_os_string().into_string().ok()
        })
        .collect()
}

fn decode_gnome_files(data: &str) -> Option<SystemClipboardFiles> {
    let (action, uris) = data.split_once('\n')?;
    let operation = match action.trim_end_matches('\r') {
        "cut" => "move",
        "copy" => "copy",
        _ => return None,
    };
    let paths = decode_uris(uris);
    (!paths.is_empty()).then(|| SystemClipboardFiles {
        paths,
        operation: operation.to_string(),
    })
}

pub(super) fn set_files(paths: &[String], operation: &str) -> Result<(), String> {
    let formats = encode_files(paths, operation == "move")?;
    with_clipboard(move |clipboard| {
        let targets = formats
            .iter()
            .enumerate()
            .map(|(index, (mime, _))| TargetEntry::new(mime, TargetFlags::empty(), index as u32))
            .collect::<Vec<_>>();
        if !clipboard.set_with_data(&targets, move |_, selection, index| {
            let bytes = formats[index as usize].1.as_bytes();
            selection.set(&selection.target(), 8, bytes);
        }) {
            return Err("Failed to set GTK file clipboard".to_string());
        }
        Ok(())
    })
}

pub(super) fn clear_files() -> Result<(), String> {
    with_clipboard(|clipboard| {
        clipboard.set_text("");
        Ok(())
    })
}

pub(super) fn read_text() -> Result<String, String> {
    with_clipboard(|clipboard| {
        Ok(clipboard
            .wait_for_text()
            .map(String::from)
            .unwrap_or_default())
    })
}

pub(super) fn read_files() -> Result<SystemClipboardFiles, String> {
    with_clipboard(|clipboard| {
        let targets = clipboard.wait_for_targets().unwrap_or_default();
        Ok(decode_files(|mime| {
            let atom = gdk::Atom::intern(mime);
            targets
                .contains(&atom)
                .then(|| clipboard.wait_for_contents(&atom))
                .flatten()
                .filter(|selection| selection.length() >= 0)
                .and_then(|selection| String::from_utf8(selection.data()).ok())
        }))
    })
}

fn decode_files(read: impl Fn(&str) -> Option<String>) -> SystemClipboardFiles {
    if let Some(files) = read(GNOME_FILES).and_then(|data| decode_gnome_files(&data)) {
        return files;
    }
    let paths = read(URI_LIST).map_or_else(Vec::new, |data| decode_uris(&data));
    let is_cut = !paths.is_empty()
        && read(KDE_CUT).is_some_and(|data| data.trim_end_matches('\0').trim() == "1");
    SystemClipboardFiles {
        paths,
        operation: if is_cut { "move" } else { "copy" }.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_native_formats_with_escaped_uris_and_plain_text() {
        let paths = vec!["/tmp/space #%.txt".into(), "/tmp/Grün\n.txt".into()];
        let formats = encode_files(&paths, true).unwrap();
        let uris = "file:///tmp/space%20%23%25.txt\r\nfile:///tmp/Gr%C3%BCn%0A.txt\r\n";
        assert_eq!(formats[0], (URI_LIST, uris.to_string()));
        assert_eq!(decode_uris(uris), paths);
        let gnome = decode_gnome_files(&formats[1].1).unwrap();
        assert_eq!(gnome.operation, "move");
        assert_eq!(gnome.paths, paths);
        assert_eq!(formats[2], ("text/plain", paths.join("\n")));
        assert!(formats.contains(&(KDE_CUT, "1".to_string())));
    }

    #[test]
    fn copies_without_a_kde_cut_marker() {
        let paths = vec!["/tmp/example".into()];
        let formats = encode_files(&paths, false).unwrap();
        assert!(!formats.iter().any(|(mime, _)| *mime == KDE_CUT));
        let gnome = decode_gnome_files(&formats[1].1).unwrap();
        assert_eq!(gnome.operation, "copy");
        assert_eq!(gnome.paths, paths);
    }

    #[test]
    fn accepts_local_uris_and_ignores_non_file_or_remote_entries() {
        let payload = "cut\r\n# note\r\nfile://localhost/tmp/test\r\nhttps://example.com/\r\nfile://remote/tmp/other\r\n\0";
        let files = decode_gnome_files(payload).unwrap();
        assert_eq!(files.operation, "move");
        assert_eq!(files.paths, ["/tmp/test"]);
        assert!(decode_gnome_files("unknown\nfile:///tmp/test").is_none());
        assert!(decode_gnome_files("cut\nhttps://example.com").is_none());
    }

    #[test]
    fn recognizes_a_kde_cut_marker_with_uri_list() {
        for (marker, operation) in [("1\0", "move"), ("0", "copy")] {
            let files = decode_files(|mime| match mime {
                URI_LIST => Some("file:///tmp/example\r\n".to_string()),
                KDE_CUT => Some(marker.to_string()),
                _ => None,
            });
            assert_eq!(files.paths, ["/tmp/example"]);
            assert_eq!(files.operation, operation);
        }
    }
}
