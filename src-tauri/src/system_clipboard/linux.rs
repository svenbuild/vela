// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::cell::RefCell;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use futures_util::future::{select, Either};
use gdkx11::X11Display;
use gtk::glib::translate::*;
use gtk::{gdk, glib, prelude::*, Clipboard, SelectionData, TargetEntry, TargetFlags, TargetList};
use x11::xlib;

use super::types::SystemClipboardFiles;
use crate::utils::local_path_from_uri;

const URI_LIST: &str = "text/uri-list";
const GNOME_FILES: &str = "x-special/gnome-copied-files";
const KDE_CUT: &str = "application/x-kde-cutselection";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(2);
static GENERATION: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static LOCAL_SELECTION: RefCell<Option<LocalSelection>> = const { RefCell::new(None) };
}

#[derive(Clone, PartialEq, Eq)]
enum SelectionOwner {
    X11(xlib::Window),
    Other(Option<gdk::Window>),
}

impl SelectionOwner {
    fn is_known(&self) -> bool {
        match self {
            Self::X11(owner) => *owner != 0,
            Self::Other(owner) => owner.is_some(),
        }
    }
}

#[derive(PartialEq, Eq)]
struct SelectionVersion {
    generation: u64,
    owner: SelectionOwner,
}

#[derive(Clone)]
struct LocalSelection {
    id: u64,
    owner: SelectionOwner,
    paths: Vec<String>,
    operation: String,
}

fn selection_version(clipboard: &Clipboard) -> SelectionVersion {
    let display = clipboard.display().expect("GTK clipboard display");
    let selection = clipboard.selection().expect("GTK clipboard selection");
    let owner = if let Some(x11) = display.downcast_ref::<X11Display>() {
        let atom = gdkx11::functions::x11_atom_to_xatom_for_display(x11, &selection);
        // GDK's X11 lookup only returns windows it already knows.
        SelectionOwner::X11(unsafe {
            let display = gdkx11::ffi::gdk_x11_display_get_xdisplay(x11.to_glib_none().0);
            xlib::XGetSelectionOwner(display, atom)
        })
    } else {
        SelectionOwner::Other(gdk::selection_owner_get_for_display(&display, &selection))
    };
    SelectionVersion {
        generation: GENERATION.load(Ordering::Relaxed),
        owner,
    }
}

fn sync_wayland(clipboard: &Clipboard) {
    if let Some(display) = clipboard
        .display()
        .filter(|display| display.type_().name() == "GdkWaylandDisplay")
    {
        display.sync();
    }
}

fn local_selection_token(generation: u64, local_id: u64) -> String {
    // Focus notifications can change the generation without replacing Vela's offer.
    format!("{generation}:{local_id}")
}

fn note_local_write(clipboard: &Clipboard, paths: &[String], operation: &str) -> String {
    GENERATION.fetch_add(1, Ordering::Relaxed);
    let version = selection_version(clipboard);
    let id = version.generation;
    LOCAL_SELECTION.with_borrow_mut(|selection| {
        *selection = Some(LocalSelection {
            id,
            owner: version.owner,
            paths: paths.to_vec(),
            operation: operation.to_string(),
        });
    });
    local_selection_token(id, id)
}

#[derive(Debug, PartialEq, Eq)]
enum Cleanup {
    Skip,
    Replace,
    VerifyCut,
}

fn cleanup_action(
    token: &str,
    local: &LocalSelection,
    version: &SelectionVersion,
    is_wayland: bool,
) -> Cleanup {
    let Some((generation, id)) = token.split_once(':') else {
        return Cleanup::Skip;
    };
    if id.parse() != Ok(local.id) || !local.owner.is_known() || local.owner != version.owner {
        return Cleanup::Skip;
    }
    if generation.parse() == Ok(version.generation) {
        Cleanup::Replace
    } else if is_wayland && local.operation == "move" {
        Cleanup::VerifyCut
    } else {
        Cleanup::Skip
    }
}

fn matches_local_files(local: &LocalSelection, files: &SystemClipboardFiles) -> bool {
    local.operation == files.operation && local.paths == files.paths
}

struct X11ServerGrab(X11Display);

impl X11ServerGrab {
    fn acquire(clipboard: &Clipboard) -> Option<Self> {
        let display = clipboard.display()?.downcast::<X11Display>().ok()?;
        display.grab();
        Some(Self(display))
    }
}

impl Drop for X11ServerGrab {
    fn drop(&mut self) {
        self.0.ungrab();
    }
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
                Ok(clipboard) => {
                    let timeout =
                        glib::timeout_future(deadline.saturating_duration_since(Instant::now()));
                    match select(Box::pin(operation(clipboard, deadline)), timeout).await {
                        Either::Left((result, _)) => result,
                        Either::Right(_) => Err("GTK clipboard request timed out".to_string()),
                    }
                }
                Err(error) => Err(error),
            };
            let _ = send.send(result);
        });
    });
    receive
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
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
        .filter_map(local_path_from_uri)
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

struct FileOffer {
    formats: Vec<(&'static str, String)>,
    text: String,
}

impl FileOffer {
    fn new(paths: &[String], operation: &str) -> Result<Self, String> {
        Ok(Self {
            formats: encode_files(paths, operation == "move")?,
            text: paths.join("\n"),
        })
    }
}

fn write_files(
    clipboard: &Clipboard,
    paths: &[String],
    operation: &str,
    offer: FileOffer,
) -> Result<String, String> {
    let FileOffer { formats, text } = offer;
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
    Ok(note_local_write(clipboard, paths, operation))
}

pub(super) fn set_files(paths: Vec<String>, operation: String) -> Result<String, String> {
    let offer = FileOffer::new(&paths, &operation)?;
    with_clipboard(move |clipboard, deadline| async move {
        let _grab = X11ServerGrab::acquire(&clipboard);
        check_deadline(deadline)?;
        write_files(&clipboard, &paths, &operation, offer)
    })
}

pub(super) fn replace_files_if(
    token: String,
    paths: Vec<String>,
    operation: String,
) -> Result<Option<String>, String> {
    let offer = (!paths.is_empty())
        .then(|| FileOffer::new(&paths, &operation))
        .transpose()?;
    with_clipboard(move |clipboard, deadline| async move {
        let is_wayland = clipboard
            .display()
            .is_some_and(|display| display.type_().name() == "GdkWaylandDisplay");

        // Keep the X11 owner check and write on the same connection under one grab.
        let _grab = X11ServerGrab::acquire(&clipboard);
        if is_wayland {
            sync_wayland(&clipboard);
            // Dispatch ownership notifications queued by the round trip before checking.
            glib::timeout_future_with_priority(glib::Priority::DEFAULT_IDLE, Duration::ZERO).await;
        }

        let Some(local) = LOCAL_SELECTION.with_borrow(Clone::clone) else {
            return Ok(None);
        };
        let version = selection_version(&clipboard);
        let verified = match cleanup_action(&token, &local, &version, is_wayland) {
            Cleanup::Skip => return Ok(None),
            Cleanup::Replace => version,
            Cleanup::VerifyCut => {
                let (current, files) = read_current_selection(&clipboard, deadline).await?;
                if current.owner != local.owner || !matches_local_files(&local, &files) {
                    return Ok(None);
                }
                current
            }
        };

        if verified != selection_version(&clipboard)
            || !LOCAL_SELECTION.with_borrow(|selection| {
                selection
                    .as_ref()
                    .is_some_and(|selection| selection.id == local.id)
            })
        {
            return Ok(None);
        }
        check_deadline(deadline)?;
        if let Some(offer) = offer {
            return write_files(&clipboard, &paths, &operation, offer).map(Some);
        }
        clipboard.clear();
        LOCAL_SELECTION.with_borrow_mut(|selection| *selection = None);
        GENERATION.fetch_add(1, Ordering::Relaxed);
        Ok(Some(change_token()))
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
    deadline: Instant,
    convert: impl FnOnce(&SelectionData) -> T + 'static,
) -> Result<T, String> {
    check_deadline(deadline)?;
    let (send, receive) = tokio::sync::oneshot::channel();
    clipboard.request_contents(atom, move |_, selection| {
        if !send.is_closed() {
            let _ = send.send(convert(selection));
        }
    });
    receive.await.map_err(|error| error.to_string())
}

fn check_deadline(deadline: Instant) -> Result<(), String> {
    if Instant::now() >= deadline {
        return Err("GTK clipboard request timed out".to_string());
    }
    Ok(())
}

async fn read_selection(
    clipboard: &Clipboard,
    deadline: Instant,
) -> Result<SystemClipboardFiles, String> {
    let targets = request(
        clipboard,
        &gdk::Atom::intern("TARGETS"),
        deadline,
        SelectionData::targets,
    )
    .await?
    .ok_or_else(|| "Failed to read GTK clipboard targets".to_string())?;
    let read = |mime| {
        let atom = gdk::Atom::intern(mime);
        let available = targets.contains(&atom);
        async move {
            if !available {
                return Ok(None);
            }
            request(clipboard, &atom, deadline, |selection| {
                (selection.length() >= 0)
                    .then(|| String::from_utf8(selection.data()).ok())
                    .flatten()
            })
            .await?
            .map(Some)
            .ok_or_else(|| format!("Failed to read GTK clipboard target {mime}"))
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

async fn read_current_selection(
    clipboard: &Clipboard,
    deadline: Instant,
) -> Result<(SelectionVersion, SystemClipboardFiles), String> {
    for _ in 0..2 {
        check_deadline(deadline)?;
        let (send, changed) = tokio::sync::oneshot::channel();
        let send = RefCell::new(Some(send));
        let handler = clipboard.connect_local("owner-change", false, move |_| {
            if let Some(send) = send.take() {
                let _ = send.send(());
            }
            None
        });
        let _handler = OwnerChangeHandler(clipboard, Some(handler));

        let read = async {
            sync_wayland(clipboard);
            let version = selection_version(clipboard);
            let files = if version.owner == SelectionOwner::X11(0) {
                Ok(decode_uri_list(None, None))
            } else {
                read_selection(clipboard, deadline).await
            };
            sync_wayland(clipboard);
            // Let GTK dispatch owner notices queued by the Wayland round trip.
            glib::timeout_future_with_priority(glib::Priority::DEFAULT_IDLE, Duration::ZERO).await;
            (version, files)
        };
        if let Either::Left(((version, files), _)) = select(Box::pin(read), changed).await {
            if version == selection_version(clipboard) {
                check_deadline(deadline)?;
                return files.map(|files| (version, files));
            }
        }
    }
    Err("GTK clipboard owner changed during read".to_string())
}

struct OwnerChangeHandler<'a>(&'a Clipboard, Option<glib::SignalHandlerId>);

impl Drop for OwnerChangeHandler<'_> {
    fn drop(&mut self) {
        if let Some(handler) = self.1.take() {
            self.0.disconnect(handler);
        }
    }
}

pub(super) fn read_files() -> Result<SystemClipboardFiles, String> {
    with_clipboard(|clipboard, deadline| async move {
        let (version, mut files) = read_current_selection(&clipboard, deadline).await?;
        files.token = Some(LOCAL_SELECTION.with_borrow(|selection| {
            selection
                .as_ref()
                .filter(|local| {
                    local.owner == version.owner
                        && local.owner.is_known()
                        && matches_local_files(local, &files)
                })
                .map_or_else(
                    || version.generation.to_string(),
                    |local| local_selection_token(version.generation, local.id),
                )
        }));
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

    fn local_cut() -> LocalSelection {
        LocalSelection {
            id: 7,
            owner: SelectionOwner::X11(10),
            paths: vec!["/tmp/cut".into()],
            operation: "move".into(),
        }
    }

    #[test]
    fn x11_cleanup_requires_the_same_owner_and_write() {
        let local = local_cut();
        let mut current = SelectionVersion {
            generation: 8,
            owner: local.owner.clone(),
        };
        assert_eq!(
            cleanup_action("8:7", &local, &current, false),
            Cleanup::Replace
        );
        assert_eq!(
            cleanup_action("7:7", &local, &current, false),
            Cleanup::Skip
        );
        assert_eq!(
            cleanup_action("8:6", &local, &current, false),
            Cleanup::Skip
        );
        assert_eq!(cleanup_action("8", &local, &current, false), Cleanup::Skip);
        current.owner = SelectionOwner::X11(11);
        assert_eq!(
            cleanup_action("8:7", &local, &current, false),
            Cleanup::Skip
        );
    }

    #[test]
    fn wayland_focus_changes_require_the_same_owner_and_cut_contents() {
        let mut local = local_cut();
        let mut current = SelectionVersion {
            generation: 8,
            owner: local.owner.clone(),
        };
        assert_eq!(
            cleanup_action("7:7", &local, &current, true),
            Cleanup::VerifyCut
        );

        let mut files = decode_gnome_files("cut\nfile:///tmp/cut").unwrap();
        assert!(matches_local_files(&local, &files));
        files.operation = "copy".into();
        assert!(!matches_local_files(&local, &files));
        files = decode_gnome_files("cut\nfile:///tmp/other").unwrap();
        assert!(!matches_local_files(&local, &files));

        current.owner = SelectionOwner::Other(None);
        assert_eq!(cleanup_action("7:7", &local, &current, true), Cleanup::Skip);
        local.owner = current.owner.clone();
        assert_eq!(cleanup_action("7:7", &local, &current, true), Cleanup::Skip);
    }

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
