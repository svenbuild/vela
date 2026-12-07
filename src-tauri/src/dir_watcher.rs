// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use crate::utils::normalize_path;
use notify::{event::ModifyKind, Config, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use once_cell::sync::Lazy;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::sync::watch;

static ACTIVE_WATCHERS: Lazy<Mutex<HashMap<String, WatcherHandle>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));

static NEXT_WATCHER_ID: AtomicU64 = AtomicU64::new(1);

const VOLUME_CHECK_INTERVAL: Duration = Duration::from_secs(2);

enum WatcherMessage {
    Event(notify::Event),
    /// Closes (`true`) or reopens (`false`) the folder handle, so its drive can be ejected.
    Suspend(bool),
    Stop,
}

type WatchRegistration = watch::Receiver<Option<Result<(), String>>>;

struct WatcherHandle {
    id: u64,
    ref_count: usize,
    messages: Sender<WatcherMessage>,
    cancelled: Arc<AtomicBool>,
    registration: Option<WatchRegistration>,
}

fn retain_existing_watcher(watchers: &mut HashMap<String, WatcherHandle>, path: &str) -> bool {
    match watchers.get_mut(path) {
        Some(handle) => {
            handle.ref_count += 1;
            true
        }
        None => false,
    }
}

fn insert_watcher(
    watchers: &mut HashMap<String, WatcherHandle>,
    path: &str,
    messages: Sender<WatcherMessage>,
    registration: Option<WatchRegistration>,
) -> (u64, Arc<AtomicBool>) {
    let id = NEXT_WATCHER_ID.fetch_add(1, Ordering::Relaxed);
    let cancelled = Arc::new(AtomicBool::new(false));
    watchers.insert(
        path.to_string(),
        WatcherHandle {
            id,
            ref_count: 1,
            messages,
            cancelled: Arc::clone(&cancelled),
            registration,
        },
    );
    (id, cancelled)
}

fn release_watcher(watchers: &mut HashMap<String, WatcherHandle>, path: &str) -> bool {
    let Some(handle) = watchers.get_mut(path) else {
        return false;
    };

    handle.ref_count = handle.ref_count.saturating_sub(1);

    if handle.ref_count > 0 {
        return false;
    }

    handle.cancelled.store(true, Ordering::Release);
    let _ = handle.messages.send(WatcherMessage::Stop);
    watchers.remove(path);
    true
}

fn remove_finished_watcher(watchers: &mut HashMap<String, WatcherHandle>, path: &str, id: u64) {
    if watchers.get(path).map(|handle| handle.id) == Some(id) {
        watchers.remove(path);
    }
}

fn complete_watcher_registration(
    watchers: &mut HashMap<String, WatcherHandle>,
    path: &str,
    id: u64,
    result: Result<(), String>,
) -> Result<(), String> {
    if let Some(handle) = watchers.get_mut(path).filter(|handle| handle.id == id) {
        if result.is_ok() {
            handle.registration = None;
        } else {
            watchers.remove(path);
        }
        result
    } else {
        Err("Directory watch was released during registration".to_string())
    }
}

#[cfg(unix)]
fn directory_volume_id(path: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;

    std::fs::metadata(path)
        .ok()
        .filter(|metadata| metadata.is_dir())
        .map(|metadata| metadata.dev())
}

#[cfg(not(unix))]
fn directory_volume_id(path: &Path) -> Option<u64> {
    path.is_dir().then_some(0)
}

/// The watcher backends send no event when a drive is unmounted or ejected, so this notices that
/// the folder is gone or belongs to another volume.
struct VolumeMonitor {
    path: PathBuf,
    volume_id: Option<u64>,
    last_check: Instant,
}

impl VolumeMonitor {
    fn new(path: PathBuf) -> Self {
        Self {
            volume_id: directory_volume_id(&path),
            path,
            last_check: Instant::now(),
        }
    }

    fn next_check(&self) -> Instant {
        self.last_check + VOLUME_CHECK_INTERVAL
    }

    fn check_changed(&mut self) -> bool {
        let volume_id = directory_volume_id(&self.path);
        let changed = volume_id != self.volume_id;
        self.volume_id = volume_id;
        self.last_check = Instant::now();
        changed
    }

    fn is_available(&self) -> bool {
        self.volume_id.is_some()
    }
}

fn is_relevant_event(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(_)
    )
}

fn event_kind_to_string(kind: &EventKind) -> &'static str {
    match kind {
        EventKind::Create(_) => "create",
        EventKind::Remove(_) => "remove",
        EventKind::Modify(ModifyKind::Name(_)) => "rename",
        EventKind::Modify(ModifyKind::Data(_)) => "modify",
        _ => "change",
    }
}

fn dir_watcher_diag_enabled() -> bool {
    std::env::var("VELA_DIR_WATCHER_DIAG")
        .ok()
        .is_some_and(|value| value == "1")
}

macro_rules! dir_watcher_diag {
    ($($arg:tt)*) => {
        if dir_watcher_diag_enabled() {
            log::debug!($($arg)*);
        }
    };
}

fn with_active_watcher(
    watchers: &Mutex<HashMap<String, WatcherHandle>>,
    path: &str,
    id: u64,
    emit: impl FnOnce(),
) {
    let Ok(watchers) = watchers.lock() else {
        return;
    };

    if watchers.get(path).is_some_and(|handle| handle.id == id) {
        emit();
    }
}

fn emit_dir_change(
    app_handle: &AppHandle,
    watched_path: &str,
    watcher_id: u64,
    changed_path: String,
    kind: &str,
) {
    let payload = serde_json::json!({
        "watchedPath": watched_path,
        "changedPath": changed_path,
        "kind": kind,
    });

    with_active_watcher(&ACTIVE_WATCHERS, watched_path, watcher_id, || {
        if let Err(err) = app_handle.emit("dir-change", payload) {
            log::error!("Failed to emit dir-change event: {}", err);
        }
    });
}

fn receive_watcher_message(
    messages: &Receiver<WatcherMessage>,
    cancelled: &AtomicBool,
    deadline: Instant,
) -> Option<Result<WatcherMessage, RecvTimeoutError>> {
    let message = messages.recv_timeout(deadline.saturating_duration_since(Instant::now()));
    (!cancelled.load(Ordering::Acquire)).then_some(message)
}

fn run_watcher_loop(
    app_handle: AppHandle,
    watched_path: String,
    watcher_id: u64,
    mut watcher: RecommendedWatcher,
    mut volume_monitor: VolumeMonitor,
    messages: Receiver<WatcherMessage>,
    cancelled: Arc<AtomicBool>,
) {
    let debounce_duration = Duration::from_millis(300);
    let mut last_emit_time: Option<Instant> = None;
    let mut pending_emit_at: Option<Instant> = None;
    let mut suspended = false;
    let mut resumed = false;

    while !cancelled.load(Ordering::Acquire) {
        if resumed || Instant::now() >= volume_monitor.next_check() {
            let changed = volume_monitor.check_changed();
            if (changed || resumed) && !suspended {
                let _ = watcher.unwatch(&volume_monitor.path);

                if volume_monitor.is_available() {
                    if let Err(error) =
                        watcher.watch(&volume_monitor.path, RecursiveMode::NonRecursive)
                    {
                        log::warn!("Failed to watch {} again: {}", watched_path, error);
                    }
                }
            }
            resumed = false;

            if changed {
                emit_dir_change(&app_handle, &watched_path, watcher_id, String::new(), "change");
                last_emit_time = Some(Instant::now());
                pending_emit_at = None;
            }
        }

        let volume_deadline = volume_monitor.next_check();
        let deadline =
            pending_emit_at.map_or(volume_deadline, |emit_at| emit_at.min(volume_deadline));
        let Some(message) = receive_watcher_message(&messages, &cancelled, deadline) else {
            break;
        };
        match message {
            Ok(WatcherMessage::Event(event)) => {
                if !is_relevant_event(&event.kind) {
                    continue;
                }

                let now = Instant::now();
                let should_emit = last_emit_time
                    .is_none_or(|last_time| now.duration_since(last_time) >= debounce_duration);

                if should_emit {
                    let changed_path = event
                        .paths
                        .first()
                        .map(|path| normalize_path(&path.to_string_lossy()))
                        .unwrap_or_default();
                    emit_dir_change(
                        &app_handle,
                        &watched_path,
                        watcher_id,
                        changed_path,
                        event_kind_to_string(&event.kind),
                    );
                    last_emit_time = Some(now);
                    pending_emit_at = None;
                } else {
                    pending_emit_at = last_emit_time.map(|time| time + debounce_duration);
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if pending_emit_at.is_some_and(|emit_at| Instant::now() >= emit_at) {
                    emit_dir_change(&app_handle, &watched_path, watcher_id, String::new(), "change");
                    last_emit_time = Some(Instant::now());
                    pending_emit_at = None;
                }
            }
            Ok(WatcherMessage::Suspend(suspend)) => {
                if suspend {
                    let _ = watcher.unwatch(&volume_monitor.path);
                }
                resumed = suspended && !suspend;
                suspended = suspend;
            }
            Ok(WatcherMessage::Stop) => break,
            Err(RecvTimeoutError::Disconnected) => {
                dir_watcher_diag!(
                    "[dir-watcher-diag] watcher channel disconnected path={}",
                    watched_path,
                );
                break;
            }
        }
    }

    drop(watcher);

    if let Ok(mut watchers) = ACTIVE_WATCHERS.lock() {
        remove_finished_watcher(&mut watchers, &watched_path, watcher_id);
    }

    dir_watcher_diag!(
        "[dir-watcher-diag] watcher thread exited path={}",
        watched_path,
    );
}

fn suspend_watchers_under(watchers: &HashMap<String, WatcherHandle>, root: &str, suspend: bool) {
    let root = normalize_path(root).to_ascii_uppercase();
    for (path, handle) in watchers.iter() {
        let path = path.to_ascii_uppercase();
        if path == root || crate::utils::path_is_descendant_of(&path, &root) {
            let _ = handle.messages.send(WatcherMessage::Suspend(suspend));
        }
    }
}

/// Runs `run` while the watchers of folders under `root` keep no handle open there.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn without_watchers_under<T>(root: &str, run: impl FnOnce() -> T) -> T {
    let suspend = |suspend| {
        if let Ok(watchers) = ACTIVE_WATCHERS.lock() {
            suspend_watchers_under(&watchers, root, suspend);
        }
    };
    suspend(true);
    let result = run();
    suspend(false);
    result
}

#[tauri::command]
pub async fn watch_directory(app: AppHandle, path: String) -> Result<(), String> {
    let normalized_path = normalize_path(&path);
    let watch_path = PathBuf::from(&path);

    let (messages, receiver) = std::sync::mpsc::channel();
    let (complete, registration) = watch::channel(None);
    let mut pending = None;
    let reservation = {
        let mut watchers = ACTIVE_WATCHERS.lock().map_err(|err| err.to_string())?;
        if retain_existing_watcher(&mut watchers, &normalized_path) {
            pending = watchers[&normalized_path].registration.clone();
            None
        } else {
            Some(insert_watcher(
                &mut watchers,
                &normalized_path,
                messages.clone(),
                Some(registration),
            ))
        }
    };

    let Some((watcher_id, cancelled)) = reservation else {
        if let Some(mut pending) = pending {
            let result = pending
                .wait_for(Option::is_some)
                .await
                .map_err(|err| err.to_string())?;
            if let Some(result) = result.as_ref() {
                return result.clone();
            }
        }
        return Ok(());
    };

    let worker_path = normalized_path.clone();
    let joined = tauri::async_runtime::spawn_blocking(move || {
        let result = (|| {
            if !watch_path.exists() {
                return Err(format!("Path does not exist: {}", path));
            }
            if !watch_path.is_dir() {
                return Err(format!("Path is not a directory: {}", path));
            }

            let mut watcher = RecommendedWatcher::new(
                move |result: Result<notify::Event, notify::Error>| {
                    if let Ok(event) = result {
                        let _ = messages.send(WatcherMessage::Event(event));
                    }
                },
                Config::default().with_poll_interval(Duration::from_secs(1)),
            )
            .map_err(|err| format!("Failed to create watcher for {}: {}", path, err))?;
            watcher
                .watch(&watch_path, RecursiveMode::NonRecursive)
                .map_err(|err| format!("Failed to watch {}: {}", path, err))?;
            let volume_monitor = VolumeMonitor::new(watch_path);

            let still_wanted = ACTIVE_WATCHERS.lock().map_err(|err| err.to_string())?
                .get(&worker_path).is_some_and(|handle| handle.id == watcher_id);
            if !still_wanted {
                return Err("Directory watch was released during registration".to_string());
            }

            let watched_path = worker_path.clone();
            thread::Builder::new().spawn(move || {
                run_watcher_loop(
                    app,
                    watched_path,
                    watcher_id,
                    watcher,
                    volume_monitor,
                    receiver,
                    cancelled,
                );
            }).map_err(|err| format!("Failed to start watcher for {}: {}", path, err))?;
            Ok(())
        })();

        let result = {
            let mut watchers = ACTIVE_WATCHERS.lock().map_err(|err| err.to_string())?;
            complete_watcher_registration(&mut watchers, &worker_path, watcher_id, result)
        };
        complete.send_replace(Some(result.clone()));
        result
    }).await;

    joined.unwrap_or_else(|err| {
        if let Ok(mut watchers) = ACTIVE_WATCHERS.lock() {
            remove_finished_watcher(&mut watchers, &normalized_path, watcher_id);
        }
        Err(err.to_string())
    })
}

#[tauri::command]
pub async fn unwatch_directory(path: String) -> Result<(), String> {
    let normalized_path = normalize_path(&path);
    let mut watchers = ACTIVE_WATCHERS.lock().map_err(|err| err.to_string())?;
    let stopped = release_watcher(&mut watchers, &normalized_path);

    dir_watcher_diag!(
        "[dir-watcher-diag] unwatch_directory path={} stopped={}",
        normalized_path,
        stopped,
    );

    Ok(())
}

#[tauri::command]
pub fn get_watched_directories() -> Result<Vec<String>, String> {
    let watchers = ACTIVE_WATCHERS.lock().map_err(|err| err.to_string())?;
    Ok(watchers
        .iter()
        .filter(|(_, handle)| handle.registration.is_none())
        .map(|(path, _)| path.clone())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_watchers_on_the_ejected_drive_are_suspended() {
        let mut watchers = HashMap::new();
        let mut receivers = Vec::new();
        for path in ["D:/", "d:/photos", "E:/", "/data"] {
            let (send, receive) = std::sync::mpsc::channel();
            insert_watcher(&mut watchers, path, send, None);
            receivers.push(receive);
        }

        suspend_watchers_under(&watchers, "D:/", true);

        let suspended: Vec<bool> = receivers
            .iter()
            .map(|receive| matches!(receive.try_recv(), Ok(WatcherMessage::Suspend(true))))
            .collect();
        assert_eq!(suspended, [true, true, false, false]);
    }

    #[test]
    fn a_shared_watcher_keeps_running_until_every_viewer_releases_it() {
        let mut watchers = HashMap::new();
        let (send, receive) = std::sync::mpsc::channel();
        insert_watcher(&mut watchers, "/folder", send, None);
        assert!(retain_existing_watcher(&mut watchers, "/folder"));

        assert!(!release_watcher(&mut watchers, "/folder"));
        assert!(receive.try_recv().is_err());
        assert!(watchers.contains_key("/folder"));

        assert!(release_watcher(&mut watchers, "/folder"));
        assert!(matches!(receive.try_recv(), Ok(WatcherMessage::Stop)));
        assert!(!watchers.contains_key("/folder"));
    }

    #[test]
    fn a_stopping_watcher_does_not_remove_its_replacement() {
        let mut watchers = HashMap::new();
        let (send, _receive) = std::sync::mpsc::channel();
        let (old_id, _) = insert_watcher(&mut watchers, "/folder", send.clone(), None);
        release_watcher(&mut watchers, "/folder");
        let (new_id, _) = insert_watcher(&mut watchers, "/folder", send, None);

        remove_finished_watcher(&mut watchers, "/folder", old_id);

        assert_eq!(
            watchers.get("/folder").map(|handle| handle.id),
            Some(new_id)
        );

        let watchers = Mutex::new(watchers);
        let mut emitted = false;
        with_active_watcher(&watchers, "/folder", old_id, || emitted = true);
        assert!(!emitted);
        with_active_watcher(&watchers, "/folder", new_id, || emitted = true);
        assert!(emitted);
    }

    #[test]
    fn stopping_a_watcher_skips_events_queued_before_stop() {
        let mut watchers = HashMap::new();
        let (send, receive) = std::sync::mpsc::channel();
        let event = notify::Event::new(EventKind::Create(notify::event::CreateKind::File));
        send.send(WatcherMessage::Event(event)).unwrap();
        let (_, cancelled) = insert_watcher(&mut watchers, "/folder", send, None);

        assert!(release_watcher(&mut watchers, "/folder"));
        assert!(receive_watcher_message(&receive, &cancelled, Instant::now()).is_none());
        assert!(matches!(receive.try_recv(), Ok(WatcherMessage::Stop)));
    }

    #[test]
    fn late_registration_cannot_replace_a_newer_watch() {
        let mut watchers = HashMap::new();
        let (messages, _events) = std::sync::mpsc::channel();
        let (_old_complete, old_registration) = watch::channel(None);
        let (old_id, _) = insert_watcher(&mut watchers, "/folder", messages.clone(), Some(old_registration));
        assert!(release_watcher(&mut watchers, "/folder"));
        let (_new_complete, new_registration) = watch::channel(None);
        let (new_id, _) = insert_watcher(&mut watchers, "/folder", messages, Some(new_registration));

        assert!(complete_watcher_registration(&mut watchers, "/folder", old_id, Ok(())).is_err());
        assert_eq!(watchers["/folder"].id, new_id);
        assert!(watchers["/folder"].registration.is_some());
        assert!(complete_watcher_registration(&mut watchers, "/folder", new_id, Ok(())).is_ok());
        assert!(watchers["/folder"].registration.is_none());
    }

    #[test]
    fn volume_monitor_notices_a_folder_that_disappears_and_returns() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("drive");
        std::fs::create_dir(&folder).unwrap();
        let mut monitor = VolumeMonitor::new(folder.clone());
        assert!(!monitor.check_changed());

        std::fs::remove_dir(&folder).unwrap();
        assert!(monitor.check_changed());
        assert!(!monitor.is_available());
        assert!(!monitor.check_changed());

        std::fs::create_dir(&folder).unwrap();
        assert!(monitor.check_changed());
        assert!(monitor.is_available());
    }

    #[test]
    fn releasing_an_unknown_path_does_nothing() {
        let mut watchers = HashMap::new();
        assert!(!release_watcher(&mut watchers, "/missing"));
    }
}
