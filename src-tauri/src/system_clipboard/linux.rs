// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::cell::RefCell;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use gtk::glib::translate::*;
use gtk::{gdk, glib, prelude::*, Clipboard, SelectionData, TargetEntry, TargetFlags, TargetList};

use super::types::SystemClipboardFiles;

const URI_LIST: &str = "text/uri-list";
const GNOME_FILES: &str = "x-special/gnome-copied-files";
const KDE_CUT: &str = "application/x-kde-cutselection";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(2);
static GENERATION: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static LAST_SELECTION: RefCell<Option<(String, Option<gdk::Window>)>> = const { RefCell::new(None) };
}

fn selection_owner(clipboard: &Clipboard) -> Option<gdk::Window> {
    gdk::selection_owner_get_for_display(&clipboard.display()?, &clipboard.selection()?)
}

fn remember_selection(token: &str, owner: Option<gdk::Window>) {
    LAST_SELECTION.with_borrow_mut(|selection| *selection = Some((token.to_owned(), owner)));
}

fn note_local_write(clipboard: &Clipboard) -> String {
    GENERATION.fetch_add(1, Ordering::Relaxed);
    let token = change_token();
    remember_selection(&token, selection_owner(clipboard));
    token
}

pub(super) fn change_token() -> String {
    GENERATION.load(Ordering::Relaxed).to_string()
}

pub(crate) fn watch(app: tauri::AppHandle) -> Result<(), String> {
    use tauri::Emitter;

    let clipboard = get_clipboard()?;
    // gtk-rs does not wrap this signal because its event argument is a Gdk union.
    clipboard.connect_local("owner-change", false, move |_| {
        GENERATION.fetch_add(1, Ordering::Relaxed);
        crate::clipboard_source::snapshot_clipboard_source_context();
        let _ = app.emit("system-clipboard-changed", change_token());
        None
    });
    Ok(())
}

fn get_clipboard() -> Result<Clipboard, String> {
    gdk::Display::default()
        .and_then(|display| Clipboard::default(&display))
        .ok_or_else(|| "No GTK clipboard available".to_string())
}

fn with_clipboard<T: Send + 'static, F: Future<Output = Result<T, String>> + 'static>(
    operation: impl FnOnce(Clipboard, Instant) -> F + Send + 'static,
) -> Result<T, String> {
    let (send, receive) = mpsc::channel();
    let deadline = Instant::now() + REQUEST_TIMEOUT;
    glib::idle_add_once(move || {
        if Instant::now() >= deadline {
            return;
        }

        glib::MainContext::default().spawn_local(async move {
            let result = match get_clipboard() {
                Ok(clipboard) => operation(clipboard, deadline).await,
                Err(error) => Err(error),
            };
            let _ = send.send(result);
        });
    });
    receive
        .recv_timeout(REQUEST_TIMEOUT)
        .map_err(|error| format!("GTK clipboard request: {error}"))?
}

fn encode_files(paths: &[String], is_cut: bool) -> Result<Vec<(&'static str, String)>, String> {
    let uris = paths
        .iter()
        .map(|path| glib::filename_to_uri(path, None).map_err(|error| error.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    let mut uri_list = uris.join("\r\n");
    uri_list.push_str("\r\n");
    let action = if is_cut { "cut" } else { "copy" };
    let mut formats = vec![
        (URI_LIST, uri_list),
        (GNOME_FILES, format!("{action}\n{}", uris.join("\n"))),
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
        token: None,
    })
}

fn decode_nautilus_files(data: &str) -> Option<SystemClipboardFiles> {
    let (header, contents) = data.split_once('\n')?;
    if header.trim_end_matches('\r') != "x-special/nautilus-clipboard" {
        return None;
    }
    decode_gnome_files(contents)
}

fn write_files(clipboard: &Clipboard, paths: &[String], operation: &str) -> Result<String, String> {
    let formats = encode_files(paths, operation == "move")?;
    let text = paths.join("\n");
    let entries = formats
        .iter()
        .enumerate()
        .map(|(index, (mime, _))| TargetEntry::new(mime, TargetFlags::empty(), index as u32))
        .collect::<Vec<_>>();
    let list = TargetList::new(&entries);
    let text_index = formats.len() as u32;
    list.add_text_targets(text_index);
    let targets: Vec<TargetEntry> = unsafe {
        let mut count = 0;
        let table = gtk::ffi::gtk_target_table_new_from_list(list.to_glib_none().0, &mut count);
        let entries = (0..count as usize)
            .map(|index| from_glib_none(table.add(index)))
            .collect();
        gtk::ffi::gtk_target_table_free(table, count);
        entries
    };

    if !clipboard.set_with_data(&targets, move |_, selection, index| {
        if index == text_index {
            selection.set_text(&text);
        } else {
            selection.set(&selection.target(), 8, formats[index as usize].1.as_bytes());
        }
    }) {
        return Err("Failed to set GTK file clipboard".to_string());
    }
    Ok(note_local_write(clipboard))
}

pub(super) fn set_files(paths: Vec<String>, operation: String) -> Result<String, String> {
    with_clipboard(move |clipboard, deadline| async move {
        if Instant::now() >= deadline {
            return Err("GTK clipboard write timed out".to_string());
        }
        write_files(&clipboard, &paths, &operation)
    })
}

pub(super) fn replace_files_if(
    token: String,
    paths: Vec<String>,
) -> Result<Option<String>, String> {
    with_clipboard(move |clipboard, deadline| async move {
        let matches_selection = LAST_SELECTION.with_borrow(|selection| {
            selection.as_ref().is_some_and(|(observed_token, owner)| {
                observed_token == &token && *owner == selection_owner(&clipboard)
            })
        });
        if Instant::now() >= deadline || token != change_token() || !matches_selection {
            return Ok(None);
        }

        if !paths.is_empty() {
            return write_files(&clipboard, &paths, "move").map(Some);
        }
        // GTK can only clear a selection it owns. Claim it with no data targets first.
        if !clipboard.set_with_data(&[], |_, _, _| {}) {
            return Err("Could not take ownership of the GTK clipboard".to_string());
        }
        clipboard.clear();
        Ok(Some(note_local_write(&clipboard)))
    })
}

pub(super) fn read_text() -> Result<String, String> {
    with_clipboard(|clipboard, _| async move {
        let (send, receive) = tokio::sync::oneshot::channel();
        clipboard.request_text(move |_, text| {
            let _ = send.send(text.unwrap_or_default().to_owned());
        });
        receive.await.map_err(|error| error.to_string())
    })
}

async fn request<T: 'static>(
    clipboard: &Clipboard,
    atom: &gdk::Atom,
    convert: impl FnOnce(&SelectionData) -> T + 'static,
) -> Result<T, String> {
    let (send, receive) = tokio::sync::oneshot::channel();
    clipboard.request_contents(atom, move |_, selection| {
        let _ = send.send(convert(selection));
    });
    receive.await.map_err(|error| error.to_string())
}

async fn read_selection(clipboard: &Clipboard) -> Result<SystemClipboardFiles, String> {
    let targets = request(
        clipboard,
        &gdk::Atom::intern("TARGETS"),
        SelectionData::targets,
    )
    .await?
    .unwrap_or_default();
    let read = |mime| {
        let atom = gdk::Atom::intern(mime);
        let available = targets.contains(&atom);
        async move {
            if !available {
                return Ok(None);
            }
            request(clipboard, &atom, |selection| {
                (selection.length() >= 0)
                    .then(|| String::from_utf8(selection.data()).ok())
                    .flatten()
            })
            .await
        }
    };

    if let Some(files) = read(GNOME_FILES)
        .await?
        .and_then(|data| decode_gnome_files(&data))
    {
        return Ok(files);
    }

    let uris = read(URI_LIST).await?;
    let marker = if uris.is_some() {
        read(KDE_CUT).await?
    } else {
        None
    };
    if marker.is_none() {
        if let Some(files) = read("text/plain")
            .await?
            .and_then(|data| decode_nautilus_files(&data))
        {
            return Ok(files);
        }
    }
    Ok(decode_uri_list(uris.as_deref(), marker.as_deref()))
}

pub(super) fn read_files() -> Result<SystemClipboardFiles, String> {
    with_clipboard(|clipboard, _| async move {
        let token = change_token();
        let initial_owner = selection_owner(&clipboard);
        let mut files = read_selection(&clipboard).await?;
        if token != change_token() || initial_owner != selection_owner(&clipboard) {
            return Err("GTK clipboard owner changed during read".to_string());
        }
        remember_selection(&token, initial_owner);
        files.token = Some(token);
        Ok(files)
    })
}

fn decode_uri_list(uris: Option<&str>, marker: Option<&str>) -> SystemClipboardFiles {
    let paths = uris.map_or_else(Vec::new, decode_uris);
    let is_cut =
        !paths.is_empty() && marker.is_some_and(|data| data.trim_end_matches('\0').trim() == "1");
    SystemClipboardFiles {
        paths,
        operation: if is_cut { "move" } else { "copy" }.to_string(),
        token: None,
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
    fn parses_legacy_nautilus_clipboard() {
        let files = decode_nautilus_files("x-special/nautilus-clipboard\ncut\nfile:///tmp/a%20b\n")
            .unwrap();
        assert_eq!(files.operation, "move");
        assert_eq!(files.paths, ["/tmp/a b"]);
        assert!(decode_nautilus_files("cut\nfile:///tmp/a").is_none());
    }

    #[test]
    fn recognizes_a_kde_cut_marker_with_uri_list() {
        for (marker, operation) in [("1\0", "move"), ("0", "copy")] {
            let files = decode_uri_list(Some("file:///tmp/example\r\n"), Some(marker));
            assert_eq!(files.paths, ["/tmp/example"]);
            assert_eq!(files.operation, operation);
        }
    }
}
