// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

//! The state of the Glyph desktop rice ($XDG_STATE_HOME/rice/glyph.json). The frontend builds
//! the palette from it, the watcher tells it when Glyph changes the file.

use notify::{Config, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde_json::Value;
use std::ffi::OsString;
use std::fs::File;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::RecvTimeoutError;
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

const GLYPH_STATE_CHANGED_EVENT: &str = "glyph-state-changed";
const DEBOUNCE: Duration = Duration::from_millis(100);
const MAX_STATE_BYTES: u64 = 1024 * 1024;

/// Same rule as Glyph's Theme.riceState: $XDG_STATE_HOME, else $HOME/.local/state.
fn state_home(xdg_state_home: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    match xdg_state_home.filter(|dir| !dir.is_empty()) {
        Some(dir) => Some(PathBuf::from(dir)),
        None => home
            .filter(|dir| !dir.is_empty())
            .map(|dir| PathBuf::from(dir).join(".local").join("state")),
    }
}

fn glyph_state_path() -> Option<PathBuf> {
    // Glyph only exists on Linux.
    if cfg!(windows) {
        return None;
    }
    state_home(std::env::var_os("XDG_STATE_HOME"), std::env::var_os("HOME"))
        .map(|dir| dir.join("rice").join("glyph.json"))
}

fn read_state(path: &Path) -> Option<Value> {
    // Only a regular file (after following a symlink) below the size limit, never a FIFO or device.
    let metadata = std::fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_STATE_BYTES {
        return None;
    }
    let mut text = String::new();
    File::open(path)
        .ok()?
        .take(MAX_STATE_BYTES + 1)
        .read_to_string(&mut text)
        .ok()?;
    if text.len() as u64 > MAX_STATE_BYTES {
        return None;
    }
    serde_json::from_str::<Value>(&text)
        .ok()
        .filter(Value::is_object)
}

#[tauri::command]
pub fn get_glyph_state() -> Option<Value> {
    read_state(&glyph_state_path()?)
}

/// The file glyph.json points to when it is a symlink.
fn symlink_target(state_path: &Path) -> Option<PathBuf> {
    if !std::fs::symlink_metadata(state_path)
        .ok()?
        .file_type()
        .is_symlink()
    {
        return None;
    }
    std::fs::canonicalize(state_path).ok().or_else(|| {
        // The target is missing: resolve "../" by hand so a relative link (as made by GNU stow)
        // still gives the paths that watch events report.
        let target = state_path
            .parent()?
            .join(std::fs::read_link(state_path).ok()?);
        let mut resolved = PathBuf::new();
        for component in target.components() {
            match component {
                Component::ParentDir => {
                    resolved.pop();
                }
                Component::CurDir => {}
                other => resolved.push(other),
            }
        }
        Some(resolved)
    })
}

/// Adds the folder of `file` when it exists and the nearest existing folder above it, which sees
/// that folder being created, deleted or renamed.
fn push_watch_dirs(dirs: &mut Vec<PathBuf>, file: &Path) {
    let Some(dir) = file.parent() else {
        return;
    };
    let above = dir.ancestors().skip(1).find(|dir| dir.is_dir());
    for dir in [above, Some(dir).filter(|dir| dir.is_dir())]
        .into_iter()
        .flatten()
    {
        if !dirs.iter().any(|watched| watched == dir) {
            dirs.push(dir.to_path_buf());
        }
    }
}

/// The folders to watch for glyph.json and, when it is a symlink, for its target.
fn watch_dirs(state_path: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    push_watch_dirs(&mut dirs, state_path);
    if let Some(target) = symlink_target(state_path) {
        push_watch_dirs(&mut dirs, &target);
    }
    dirs
}

/// An event concerns glyph.json, its symlink target or a folder on the way to one of them.
fn is_relevant(path: &Path, state_path: &Path) -> bool {
    state_path.starts_with(path)
        || symlink_target(state_path).is_some_and(|target| target.starts_with(path))
}

/// Watches the folders again from scratch. That also renews a watch whose folder was deleted and
/// created again, and follows a new symlink target.
fn sync_watches(watcher: &mut RecommendedWatcher, watched: &mut Vec<PathBuf>, state_path: &Path) {
    for dir in watched.drain(..) {
        let _ = watcher.unwatch(&dir);
    }
    for dir in watch_dirs(state_path) {
        match watcher.watch(&dir, RecursiveMode::NonRecursive) {
            Ok(()) => watched.push(dir),
            Err(error) => log::error!("Failed to watch {}: {}", dir.display(), error),
        }
    }
}

pub fn start_watcher(app: AppHandle) {
    let Some(state_path) = glyph_state_path() else {
        return;
    };
    watch_state(state_path, move |state| {
        if let Err(error) = app.emit(GLYPH_STATE_CHANGED_EVENT, state) {
            log::error!(
                "Failed to emit {} event: {}",
                GLYPH_STATE_CHANGED_EVENT,
                error
            );
        }
    });
}

/// Calls `on_change` with the new state (debounced) whenever glyph.json may have changed.
fn watch_state(state_path: PathBuf, on_change: impl Fn(Option<Value>) + Send + 'static) {
    let (sender, events) = std::sync::mpsc::channel();
    let watcher = RecommendedWatcher::new(
        move |result: Result<notify::Event, notify::Error>| {
            if let Ok(event) = result {
                let _ = sender.send(event);
            }
        },
        Config::default(),
    );
    let mut watcher = match watcher {
        Ok(watcher) => watcher,
        Err(error) => {
            log::error!("Failed to create the Glyph state watcher: {}", error);
            return;
        }
    };
    let mut watched = Vec::new();
    sync_watches(&mut watcher, &mut watched, &state_path);
    if watched.is_empty() {
        return;
    }

    thread::spawn(move || {
        let mut deadline: Option<Instant> = None;

        loop {
            let received = match deadline {
                Some(at) => events.recv_timeout(at.saturating_duration_since(Instant::now())),
                None => events.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };

            match received {
                Ok(event) => {
                    if matches!(
                        event.kind,
                        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
                    ) && event
                        .paths
                        .iter()
                        .any(|path| is_relevant(path, &state_path))
                    {
                        sync_watches(&mut watcher, &mut watched, &state_path);
                        deadline = Some(Instant::now() + DEBOUNCE);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    deadline = None;
                    on_change(read_state(&state_path));
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::Receiver;

    #[test]
    fn state_home_prefers_xdg_state_home() {
        assert_eq!(
            state_home(Some("/xdg/state".into()), Some("/home/user".into())),
            Some(PathBuf::from("/xdg/state"))
        );
    }

    #[test]
    fn state_home_falls_back_to_home_when_xdg_state_home_is_empty_or_unset() {
        let expected = Some(PathBuf::from("/home/user/.local/state"));
        assert_eq!(
            state_home(Some("".into()), Some("/home/user".into())),
            expected
        );
        assert_eq!(state_home(None, Some("/home/user".into())), expected);
    }

    #[test]
    fn state_home_is_none_without_any_directory() {
        assert_eq!(state_home(None, None), None);
        assert_eq!(state_home(Some("".into()), Some("".into())), None);
    }

    #[test]
    fn read_state_parses_a_json_object() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("glyph.json");
        std::fs::write(
            &path,
            r#"{ "light": true, "paint": "scheme", "scheme": "latte" }"#,
        )
        .unwrap();

        let state = read_state(&path).unwrap();
        assert_eq!(state["light"], Value::Bool(true));
        assert_eq!(state["scheme"], Value::from("latte"));
    }

    #[test]
    fn read_state_is_none_for_a_missing_invalid_or_non_object_file() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("glyph.json");
        assert_eq!(read_state(&path), None);

        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(read_state(&path), None);

        std::fs::write(&path, "[1, 2]").unwrap();
        assert_eq!(read_state(&path), None);
    }

    #[test]
    fn read_state_skips_files_over_the_size_limit_and_folders() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("glyph.json");
        let padding = " ".repeat(MAX_STATE_BYTES as usize);
        std::fs::write(&path, format!("{{}}{}", padding)).unwrap();
        assert_eq!(read_state(&path), None);
        assert_eq!(read_state(temp.path()), None);
    }

    #[cfg(unix)]
    fn wait_for_state(states: &Receiver<Option<Value>>, expected: Option<Value>) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match states.recv_timeout(left) {
                Ok(state) if state == expected => return true,
                Ok(_) => continue,
                Err(_) => return false,
            }
        }
        false
    }

    /// Writes the state until the watcher reports it, so the test does not depend on
    /// how fast the watcher picks up a recreated folder.
    #[cfg(unix)]
    fn write_until_seen(states: &Receiver<Option<Value>>, path: &Path, scheme: &str) -> bool {
        let expected = Some(serde_json::json!({ "scheme": scheme }));
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            std::fs::write(path, format!(r#"{{ "scheme": "{}" }}"#, scheme)).unwrap();
            if let Ok(state) = states.recv_timeout(Duration::from_millis(200)) {
                if state == expected {
                    return true;
                }
            }
        }
        false
    }

    #[cfg(unix)]
    fn start_test_watcher(state_path: PathBuf) -> Receiver<Option<Value>> {
        let (sender, states) = std::sync::mpsc::channel();
        watch_state(state_path, move |state| {
            let _ = sender.send(state);
        });
        states
    }

    #[cfg(unix)]
    #[test]
    fn watcher_follows_a_missing_and_a_recreated_rice_folder() {
        let temp = tempfile::tempdir().unwrap();
        let rice_dir = temp.path().join("state").join("rice");
        let state_path = rice_dir.join("glyph.json");
        let states = start_test_watcher(state_path.clone());

        std::fs::create_dir_all(&rice_dir).unwrap();
        std::fs::write(&state_path, r#"{ "scheme": "nord" }"#).unwrap();
        assert!(wait_for_state(
            &states,
            Some(serde_json::json!({ "scheme": "nord" }))
        ));

        std::fs::remove_dir_all(&rice_dir).unwrap();
        assert!(wait_for_state(&states, None));

        std::fs::create_dir(&rice_dir).unwrap();
        assert!(write_until_seen(&states, &state_path, "latte"));

        std::fs::write(&state_path, r#"{ "scheme": "mocha" }"#).unwrap();
        assert!(wait_for_state(
            &states,
            Some(serde_json::json!({ "scheme": "mocha" }))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn watcher_follows_the_target_of_a_symlink() {
        let temp = tempfile::tempdir().unwrap();
        let rice_dir = temp.path().join("state").join("rice");
        let target_dir = temp.path().join("dotfiles");
        std::fs::create_dir_all(&rice_dir).unwrap();
        std::fs::create_dir_all(&target_dir).unwrap();
        let target = target_dir.join("glyph.json");
        std::fs::write(&target, r#"{ "scheme": "nord" }"#).unwrap();
        let state_path = rice_dir.join("glyph.json");
        std::os::unix::fs::symlink(&target, &state_path).unwrap();
        let states = start_test_watcher(state_path.clone());

        std::fs::write(&target, r#"{ "scheme": "latte" }"#).unwrap();
        assert!(wait_for_state(
            &states,
            Some(serde_json::json!({ "scheme": "latte" }))
        ));
        assert_eq!(
            read_state(&state_path),
            Some(serde_json::json!({ "scheme": "latte" }))
        );
    }

    #[cfg(unix)]
    #[test]
    fn watcher_follows_a_replaced_symlink_target_folder() {
        let temp = tempfile::tempdir().unwrap();
        let rice_dir = temp.path().join("state").join("rice");
        let target_dir = temp.path().join("dotfiles");
        std::fs::create_dir_all(&rice_dir).unwrap();
        std::fs::create_dir_all(&target_dir).unwrap();
        std::fs::write(target_dir.join("glyph.json"), r#"{ "scheme": "nord" }"#).unwrap();
        let state_path = rice_dir.join("glyph.json");
        std::os::unix::fs::symlink("../../dotfiles/glyph.json", &state_path).unwrap();
        let states = start_test_watcher(state_path.clone());

        std::fs::rename(&target_dir, temp.path().join("dotfiles.old")).unwrap();
        assert!(wait_for_state(&states, None));

        std::fs::create_dir(&target_dir).unwrap();
        assert!(write_until_seen(
            &states,
            &target_dir.join("glyph.json"),
            "latte"
        ));

        std::fs::write(target_dir.join("glyph.json"), r#"{ "scheme": "mocha" }"#).unwrap();
        assert!(wait_for_state(
            &states,
            Some(serde_json::json!({ "scheme": "mocha" }))
        ));
    }
}
