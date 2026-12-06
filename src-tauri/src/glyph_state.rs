// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

//! The state of the Glyph desktop rice ($XDG_STATE_HOME/rice/glyph.json). The frontend builds
//! the palette from it, the watcher tells it when Glyph changes the file.

use notify::{Config, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde_json::Value;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

const GLYPH_STATE_CHANGED_EVENT: &str = "glyph-state-changed";
const DEBOUNCE: Duration = Duration::from_millis(100);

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
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str::<Value>(&text)
        .ok()
        .filter(Value::is_object)
}

#[tauri::command]
pub fn get_glyph_state() -> Option<Value> {
    read_state(&glyph_state_path()?)
}

/// Watches the rice directory (Glyph may replace glyph.json atomically) or, until it exists,
/// the state directory above it. Without either there is nothing to follow.
pub fn start_watcher(app: AppHandle) {
    let Some(state_path) = glyph_state_path() else {
        return;
    };
    let Some(rice_dir) = state_path.parent().map(Path::to_path_buf) else {
        return;
    };
    let watch_dir = if rice_dir.is_dir() {
        rice_dir.clone()
    } else {
        match rice_dir.parent() {
            Some(dir) if dir.is_dir() => dir.to_path_buf(),
            _ => return,
        }
    };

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
    if let Err(error) = watcher.watch(&watch_dir, RecursiveMode::NonRecursive) {
        log::error!("Failed to watch {}: {}", watch_dir.display(), error);
        return;
    }

    thread::spawn(move || run_watcher_loop(app, watcher, events, state_path, rice_dir));
}

fn run_watcher_loop(
    app: AppHandle,
    mut watcher: RecommendedWatcher,
    events: Receiver<notify::Event>,
    state_path: PathBuf,
    rice_dir: PathBuf,
) {
    let mut deadline: Option<Instant> = None;

    loop {
        let received = match deadline {
            Some(at) => events.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => events.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };

        match received {
            Ok(event) => {
                if !matches!(
                    event.kind,
                    EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
                ) {
                    continue;
                }
                // The rice directory appeared under the watched state directory.
                if event.paths.contains(&rice_dir) && rice_dir.is_dir() {
                    if let Err(error) = watcher.watch(&rice_dir, RecursiveMode::NonRecursive) {
                        log::error!("Failed to watch {}: {}", rice_dir.display(), error);
                    }
                }
                if event
                    .paths
                    .iter()
                    .any(|path| path == &state_path || path == &rice_dir)
                {
                    deadline = Some(Instant::now() + DEBOUNCE);
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                deadline = None;
                if let Err(error) = app.emit(GLYPH_STATE_CHANGED_EVENT, read_state(&state_path)) {
                    log::error!(
                        "Failed to emit {} event: {}",
                        GLYPH_STATE_CHANGED_EVENT,
                        error
                    );
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
