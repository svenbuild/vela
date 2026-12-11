// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    cell::Cell,
    collections::HashSet,
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    sync::{
        atomic::{AtomicU8, Ordering},
        mpsc::{self, Sender},
        Arc, Condvar, Mutex, OnceLock,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use windows::{
    core::{w, Error, PCWSTR},
    Win32::{
        Foundation::{
            HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, WAIT_FAILED, WAIT_OBJECT_0, WPARAM,
        },
        System::{
            DataExchange::{AddClipboardFormatListener, RemoveClipboardFormatListener},
            LibraryLoader::GetModuleHandleW,
            Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE},
        },
        UI::{
            Shell::{SHChangeNotification_Lock, SHChangeNotification_Unlock},
            WindowsAndMessaging::{
                ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DestroyWindow,
                DispatchMessageW, MsgWaitForMultipleObjectsEx, PeekMessageW, RegisterClassW,
                RegisterWindowMessageW, UnregisterClassW, DBT_DEVICEARRIVAL,
                DBT_DEVICEREMOVECOMPLETE, MSG, MSGFLT_ALLOW, MWMO_INPUTAVAILABLE, PM_REMOVE,
                QS_ALLINPUT, WM_APP, WM_CLIPBOARDUPDATE, WM_CLOSE, WM_DEVICECHANGE, WM_QUIT,
                WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
                WS_POPUP, WS_VISIBLE,
            },
        },
    },
};

use crate::{
    clipboard_watcher::{ClipboardWatcher, POLL_INTERVAL},
    debounce::Debounce,
    drive_watcher, main_window,
    system_integration::{
        DriveEvents, RecycleBinRegistration, TrashWatcher, DRIVE_EVENTS, TRASH_POLL_INTERVAL,
    },
    trash_retry::TrashRetry,
};

const WINDOW_CLASS: PCWSTR = w!("VelaNotifications");
const WM_RECYCLE_BIN_CHANGED: u32 = WM_APP + 1;
const WM_DRIVES_CHANGED: u32 = WM_APP + 2;
const BIN_CHANGED: u8 = 1;
const DRIVES_CHANGED: u8 = 2;
const REBUILD: u8 = 4;
const SNAPSHOT_READY: u8 = 8;
const STOP_TRASH: u8 = 16;
const CLOSE_REQUESTED: u8 = 32;
const CHANGE_DELAY: Duration = Duration::from_millis(300);
const MAX_CHANGE_DELAY: Duration = Duration::from_secs(1);
const SHUTDOWN_WAIT_MS: u32 = 500;
const READY_WAIT: Duration = Duration::from_secs(2);

thread_local! {
    static CLIPBOARD_CHANGED: Cell<bool> = const { Cell::new(false) };
    static FLAGS: Cell<u8> = const { Cell::new(0) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

static WORKERS: Mutex<Option<Workers>> = Mutex::new(None);

struct TrashSignals {
    wake: OwnedHandle,
    pending: AtomicU8,
}

impl TrashSignals {
    fn request(&self, flags: u8) {
        if self.pending.fetch_or(flags, Ordering::Release) == 0 {
            if let Err(error) = unsafe { SetEvent(handle(&self.wake)) } {
                log::warn!("Could not wake Recycle Bin watcher: {error}");
            }
        }
    }
}

/// Each start gets a new generation, so a late stop of an older watch changes nothing.
#[derive(Default)]
struct DriveWatch {
    generation: u64,
    watching: bool,
    ready: Option<bool>,
    /// The message loop ended, so no drive events can come any more.
    stopped: bool,
    /// Vela itself found a change, such as a slow drive letter that was read late.
    changed: bool,
}

struct Shared {
    shutdown: OwnedHandle,
    window: OnceLock<Option<usize>>,
    trash: Mutex<Option<Arc<TrashSignals>>>,
    drives: Mutex<DriveWatch>,
    drives_ready: Condvar,
    drives_wake: OwnedHandle,
}

impl Shared {
    fn request_trash(&self, flags: u8) -> bool {
        if let Some(trash) = self.trash.lock().unwrap().as_ref() {
            trash.request(flags);
            true
        } else {
            false
        }
    }
}

struct Workers {
    shared: Arc<Shared>,
    window: JoinHandle<()>,
    trash: Option<JoinHandle<()>>,
}

fn ensure_started(workers: &mut Option<Workers>, app: AppHandle) -> io::Result<&mut Workers> {
    if workers.is_none() {
        let shared = Arc::new(Shared {
            shutdown: create_event(true)?,
            window: OnceLock::new(),
            trash: Mutex::default(),
            drives: Mutex::default(),
            drives_ready: Condvar::new(),
            drives_wake: create_event(false)?,
        });
        let state = shared.clone();
        let window = thread::Builder::new()
            .name("windows-notifications".into())
            .spawn(move || run_window(&app, &state))?;
        *workers = Some(Workers {
            shared,
            window,
            trash: None,
        });
    }
    Ok(workers.as_mut().unwrap())
}

pub(crate) fn start(app: AppHandle) {
    if let Err(error) = ensure_started(&mut WORKERS.lock().unwrap(), app) {
        log::warn!("Could not start Windows notifications: {error}");
    }
}

pub(crate) fn start_trash(app: AppHandle) -> io::Result<()> {
    let mut workers = WORKERS.lock().unwrap();
    let workers = ensure_started(&mut workers, app.clone())?;
    let shared = workers.shared.clone();
    let signals = Arc::new(TrashSignals {
        wake: create_event(false)?,
        pending: AtomicU8::new(0),
    });
    {
        let mut active = shared.trash.lock().unwrap();
        *active = Some(signals.clone());
        signals.request(REBUILD);
    }
    let state = shared.clone();
    match thread::Builder::new()
        .name("windows-recycle-bin".into())
        .spawn(move || run_trash(&app, &state, &signals))
    {
        Ok(worker) => {
            workers.trash = Some(worker);
            Ok(())
        }
        Err(error) => {
            *shared.trash.lock().unwrap() = None;
            Err(error)
        }
    }
}

pub(crate) fn stop_trash() {
    if let Some(workers) = WORKERS.lock().unwrap().as_ref() {
        if let Some(signals) = workers.shared.trash.lock().unwrap().take() {
            signals.request(STOP_TRASH);
        }
    }
}

/// Emits `drives-changed` for device, media, drive letter and Shell drive events.
/// Returns the generation that `stop_drives` needs once the message thread registered them.
pub(crate) fn start_drives(app: AppHandle) -> io::Result<u64> {
    let shared = ensure_started(&mut WORKERS.lock().unwrap(), app)?
        .shared
        .clone();
    let generation = {
        let mut drives = shared.drives.lock().unwrap();
        if drives.stopped {
            return Err(io::Error::other("Windows notifications stopped"));
        }
        drives.generation += 1;
        drives.watching = true;
        drives.ready = None;
        drives.generation
    };
    if let Err(error) = wake_drives(&shared) {
        stop_drives(generation);
        return Err(error);
    }
    let (drives, _) = shared
        .drives_ready
        .wait_timeout_while(shared.drives.lock().unwrap(), READY_WAIT, |drives| {
            drives.generation == generation && drives.ready.is_none() && !drives.stopped
        })
        .unwrap();
    let ready = drives.generation == generation && drives.ready == Some(true);
    drop(drives);
    if !ready {
        stop_drives(generation);
        return Err(io::Error::other("Shell drive events are not registered"));
    }
    Ok(generation)
}

pub(crate) fn stop_drives(generation: u64) {
    if let Some(workers) = WORKERS.lock().unwrap().as_ref() {
        let mut drives = workers.shared.drives.lock().unwrap();
        if drives.generation != generation {
            return;
        }
        drives.watching = false;
        drop(drives);
        if let Err(error) = wake_drives(&workers.shared) {
            log::warn!("Could not stop drive events: {error}");
        }
    }
}

/// Whether the watch of `generation` currently receives Shell drive events.
pub(crate) fn drives_available(generation: u64) -> bool {
    WORKERS.lock().unwrap().as_ref().is_some_and(|workers| {
        let drives = workers.shared.drives.lock().unwrap();
        drives.generation == generation && drives.watching && drives.ready == Some(true)
    })
}

/// Sends `drives-changed` like an OS drive event.
pub(crate) fn notify_drives() {
    if let Some(workers) = WORKERS.lock().unwrap().as_ref() {
        workers.shared.drives.lock().unwrap().changed = true;
        if let Err(error) = wake_drives(&workers.shared) {
            log::warn!("Could not report a drive change: {error}");
        }
    }
}

fn wake_drives(shared: &Shared) -> io::Result<()> {
    unsafe { SetEvent(handle(&shared.drives_wake)) }.map_err(io::Error::other)
}

pub(crate) fn queue_trash_refresh() -> bool {
    WORKERS.lock().unwrap().as_ref().is_some_and(|workers| {
        workers
            .trash
            .as_ref()
            .is_some_and(|thread| !thread.is_finished())
            && workers.shared.request_trash(BIN_CHANGED)
    })
}

pub(crate) fn stop() {
    let Some(workers) = WORKERS.lock().unwrap().take() else {
        return;
    };
    if let Err(error) = unsafe { SetEvent(handle(&workers.shared.shutdown)) } {
        log::warn!("Could not stop Windows notifications: {error}");
        return;
    }
    let threads = [Some(workers.window), workers.trash];
    let handles: Vec<_> = threads.iter().flatten().map(handle).collect();
    if unsafe { WaitForMultipleObjects(&handles, true, SHUTDOWN_WAIT_MS) } == WAIT_OBJECT_0 {
        for thread in threads.into_iter().flatten() {
            if thread.join().is_err() {
                log::warn!("Windows notification worker stopped unexpectedly");
            }
        }
    } else {
        log::warn!("Windows notification workers did not stop before exit");
    }
}

fn handle(owned: &impl AsRawHandle) -> HANDLE {
    HANDLE(owned.as_raw_handle())
}

fn create_event(manual_reset: bool) -> io::Result<OwnedHandle> {
    let event = unsafe { CreateEventW(None, manual_reset, false, PCWSTR::null()) }
        .map_err(io::Error::other)?;
    Ok(unsafe { OwnedHandle::from_raw_handle(event.0) })
}

struct MessageWindow {
    hwnd: HWND,
    instance: HINSTANCE,
    clipboard_registered: bool,
}

impl MessageWindow {
    fn new() -> windows::core::Result<Self> {
        unsafe {
            let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
            if taskbar_created == 0 {
                log::warn!("Could not register TaskbarCreated: {}", Error::from_win32());
            }
            TASKBAR_CREATED.set(taskbar_created);
            let instance = HINSTANCE(GetModuleHandleW(PCWSTR::null())?.0);
            let class = WNDCLASSW {
                hInstance: instance,
                lpszClassName: WINDOW_CLASS,
                lpfnWndProc: Some(window_proc),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(Error::from_win32());
            }
            // Visible but empty and see-through: taskkill only closes visible windows, and the
            // main window hidden to the tray would otherwise never hear of it.
            let hwnd = match CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT,
                WINDOW_CLASS,
                PCWSTR::null(),
                WS_POPUP | WS_VISIBLE,
                0,
                0,
                0,
                0,
                None,
                None,
                instance,
                None,
            ) {
                Ok(hwnd) => hwnd,
                Err(error) => {
                    let _ = UnregisterClassW(WINDOW_CLASS, instance);
                    return Err(error);
                }
            };
            if taskbar_created != 0 {
                // Explorer can run at a lower integrity level than Vela.
                let _ = ChangeWindowMessageFilterEx(hwnd, taskbar_created, MSGFLT_ALLOW, None);
            }
            let clipboard_registered = AddClipboardFormatListener(hwnd)
                .inspect_err(|error| {
                    log::warn!("Clipboard listener unavailable, using polling: {error}")
                })
                .is_ok();
            Ok(Self {
                hwnd,
                instance,
                clipboard_registered,
            })
        }
    }
}

impl Drop for MessageWindow {
    fn drop(&mut self) {
        unsafe {
            if self.clipboard_registered {
                let _ = RemoveClipboardFormatListener(self.hwnd);
            }
            let _ = DestroyWindow(self.hwnd);
            let _ = UnregisterClassW(WINDOW_CLASS, self.instance);
        }
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let flag = match message {
        WM_CLIPBOARDUPDATE => {
            CLIPBOARD_CHANGED.set(true);
            return LRESULT(0);
        }
        WM_RECYCLE_BIN_CHANGED | WM_DRIVES_CHANGED => {
            let mut event = 0;
            let notification = SHChangeNotification_Lock(
                HANDLE(wparam.0 as *mut _),
                lparam.0 as u32,
                None,
                Some(&mut event),
            );
            if notification.is_invalid() {
                return LRESULT(0);
            }
            let _ = SHChangeNotification_Unlock(notification);
            if message == WM_RECYCLE_BIN_CHANGED {
                BIN_CHANGED
            } else if event as u32 & DRIVE_EVENTS.0 != 0 {
                DRIVES_CHANGED | BIN_CHANGED
            } else {
                DRIVES_CHANGED
            }
        }
        WM_DEVICECHANGE
            if matches!(
                wparam.0 as u32,
                DBT_DEVICEARRIVAL | DBT_DEVICEREMOVECOMPLETE
            ) =>
        {
            DRIVES_CHANGED | BIN_CHANGED
        }
        WM_CLOSE => CLOSE_REQUESTED,
        message if message != 0 && message == TASKBAR_CREATED.get() => REBUILD,
        _ => return DefWindowProcW(hwnd, message, wparam, lparam),
    };
    FLAGS.set(FLAGS.get() | flag);
    LRESULT((message == WM_DEVICECHANGE) as isize)
}

fn next_wait(
    now: Instant,
    pending: bool,
    deadlines: impl IntoIterator<Item = Option<Instant>>,
) -> u32 {
    if pending {
        return 0;
    }
    deadlines
        .into_iter()
        .flatten()
        .min()
        .map_or(INFINITE, |deadline| {
            if deadline <= now {
                return 0;
            }
            (deadline.duration_since(now).as_millis() + 1).min(u128::from(INFINITE - 1)) as u32
        })
}

fn pump(handles: &[HANDLE], wait: u32) -> bool {
    let result = unsafe {
        MsgWaitForMultipleObjectsEx(Some(handles), wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
    };
    if result == WAIT_OBJECT_0 {
        return false;
    }
    if result == WAIT_FAILED {
        log::warn!(
            "Windows notifications could not wait for messages: {}",
            Error::from_win32()
        );
        return false;
    }
    let mut message = MSG::default();
    if unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() } {
        if message.message == WM_QUIT {
            return false;
        }
        unsafe { DispatchMessageW(&message) };
    }
    true
}

fn run_window(app: &AppHandle, shared: &Shared) {
    let mut clipboard = ClipboardWatcher::new();
    let window = MessageWindow::new()
        .inspect_err(|error| {
            log::warn!("Windows notification window unavailable, using polling: {error}")
        })
        .ok();
    let _ = shared
        .window
        .set(window.as_ref().map(|window| window.hwnd.0 as usize));
    shared.request_trash(REBUILD);
    let polling = window
        .as_ref()
        .is_none_or(|window| !window.clipboard_registered);
    let mut poll_at = polling.then(|| Instant::now() + POLL_INTERVAL);
    let mut drive_generation = None;
    let mut drive_events: Option<DriveEvents> = None;
    let mut drives = Debounce::new(CHANGE_DELAY, MAX_CHANGE_DELAY);
    while pump(
        &[handle(&shared.shutdown), handle(&shared.drives_wake)],
        next_wait(
            Instant::now(),
            CLIPBOARD_CHANGED.get() || FLAGS.get() != 0,
            [poll_at, drives.deadline],
        ),
    ) {
        let mut flags = FLAGS.replace(0);
        if flags & CLOSE_REQUESTED != 0 {
            flags &= !CLOSE_REQUESTED;
            close_if_main_hidden(app);
        }
        if flags != 0 {
            shared.request_trash(flags);
        }
        let now = Instant::now();
        let (watch_drives, generation, changed) = {
            let mut state = shared.drives.lock().unwrap();
            let changed = std::mem::take(&mut state.changed);
            (state.watching, state.generation, changed)
        };
        if watch_drives && (drive_generation != Some(generation) || flags & REBUILD != 0) {
            drop(drive_events.take());
            // With the Recycle Bin watcher running, Shell drive events arrive twice; the debounce merges them.
            drive_events = window
                .as_ref()
                .ok_or_else(|| "no notification window".to_string())
                .and_then(|window| DriveEvents::new(window.hwnd, WM_DRIVES_CHANGED))
                .inspect_err(|error| log::warn!("Shell drive events unavailable: {error}"))
                .ok();
            if drive_generation == Some(generation) {
                // Explorer restarted: listeners poll until the registration works again.
                publish_drives(app, shared, generation, drive_events.is_some());
            } else {
                let mut state = shared.drives.lock().unwrap();
                if state.generation == generation {
                    state.ready = Some(drive_events.is_some());
                }
                shared.drives_ready.notify_all();
            }
            drive_generation = Some(generation);
        }
        if watch_drives {
            if flags & DRIVES_CHANGED != 0 || changed {
                drives.change(now);
            }
            if drives.ready(now) {
                publish_drives(app, shared, generation, drive_events.is_some());
            }
        } else if drive_generation.is_some() {
            drive_events = None;
            drives = Debounce::new(CHANGE_DELAY, MAX_CHANGE_DELAY);
            drive_generation = None;
        }
        if CLIPBOARD_CHANGED.replace(false) || due(poll_at, now) {
            clipboard.refresh(app);
            poll_at = polling.then(|| now + POLL_INTERVAL);
        }
    }
    shared.drives.lock().unwrap().stopped = true;
    shared.drives_ready.notify_all();
    if let Some(generation) = drive_generation {
        publish_drives(app, shared, generation, false);
    }
}

/// A visible main window gets the same close request itself and decides there.
fn close_if_main_hidden(app: &AppHandle) {
    let hidden = app
        .get_webview_window(main_window::LABEL)
        .is_some_and(|window| !window.is_visible().unwrap_or(true));
    if hidden {
        crate::system_tray::request_close(app, crate::system_tray::CloseAction::QuitOrHide);
    }
}

/// Sends `drives-changed` only for the active watch, so a newer start always reports last.
/// Also records the state for listeners that subscribe later.
fn publish_drives(app: &AppHandle, shared: &Shared, generation: u64, available: bool) {
    let mut state = shared.drives.lock().unwrap();
    if state.watching && state.generation == generation {
        state.ready = Some(available);
        let _ = app.emit(drive_watcher::CHANGED, available);
    }
}

fn due(deadline: Option<Instant>, now: Instant) -> bool {
    deadline.is_some_and(|deadline| deadline <= now)
}

type SnapshotResult = Result<HashSet<String>, String>;

fn start_snapshot(sender: &Sender<SnapshotResult>, signals: &Arc<TrashSignals>) {
    let result_sender = sender.clone();
    let state = Arc::downgrade(signals);
    // Use a fresh COM apartment so the Shell cannot keep enumerating a detached volume.
    if let Err(error) = thread::Builder::new()
        .name("windows-recycle-bin-snapshot".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(TrashWatcher::snapshot)
                .unwrap_or_else(|_| Err("Recycle Bin snapshot worker stopped unexpectedly".into()));
            if result_sender.send(result).is_ok() {
                if let Some(signals) = state.upgrade() {
                    signals.request(SNAPSHOT_READY);
                }
            }
        })
    {
        let _ = sender.send(Err(error.to_string()));
        signals.request(SNAPSHOT_READY);
    }
}

fn run_trash(app: &AppHandle, shared: &Shared, signals: &Arc<TrashSignals>) {
    let handles = [handle(&shared.shutdown), handle(&signals.wake)];
    let mut registration = None;
    let mut watcher = TrashWatcher::default();
    let mut rebuild = Debounce::new(CHANGE_DELAY, MAX_CHANGE_DELAY);
    let mut drives = Debounce::new(CHANGE_DELAY, MAX_CHANGE_DELAY);
    let mut contents = Debounce::new(CHANGE_DELAY, MAX_CHANGE_DELAY);
    let mut poll_at = None;
    let mut scan_at = None;
    let mut rebuild_retry = TrashRetry::default();
    let mut retry = TrashRetry::default();
    let mut started = false;
    let mut pending = false;
    let (sender, receiver) = mpsc::channel();
    let mut snapshot = None;

    while pump(
        &handles,
        next_wait(
            Instant::now(),
            signals.pending.load(Ordering::Acquire) != 0,
            [
                rebuild.deadline,
                drives.deadline,
                contents.deadline,
                scan_at,
                rebuild_retry.deadline,
                poll_at.filter(|_| snapshot.is_none()),
                retry.deadline.filter(|_| snapshot.is_none()),
            ],
        ),
    ) {
        let flags = signals.pending.swap(0, Ordering::AcqRel);
        if flags & STOP_TRASH != 0 {
            return;
        }
        let now = Instant::now();
        let rebuild_requested = flags & REBUILD != 0 && shared.window.get().is_some();
        if started && rebuild_requested {
            rebuild.change(now);
        }
        if flags & DRIVES_CHANGED != 0 && registration.is_some() {
            drives.change(now);
        }
        if flags & BIN_CHANGED != 0 {
            contents.change(now);
        }

        let initial = !started && rebuild_requested;
        let rebuilding = initial | rebuild.ready(now) | due(rebuild_retry.deadline, now);
        if rebuilding {
            let was_polling = started && registration.is_none();
            drop(registration.take());
            let window = shared.window.get().copied().flatten();
            if let Some(window) = window {
                match RecycleBinRegistration::new(
                    HWND(window as *mut _),
                    WM_RECYCLE_BIN_CHANGED,
                    WM_DRIVES_CHANGED,
                ) {
                    Ok(watch) => {
                        registration = Some(watch);
                        rebuild_retry.succeeded();
                    }
                    Err(error) => {
                        if rebuild_retry.deadline.is_none() {
                            log::warn!("Recycle Bin listener unavailable, using polling: {error}");
                        } else {
                            log::debug!("Recycle Bin listener still unavailable: {error}");
                        }
                        rebuild_retry.failed(Instant::now(), true, TRASH_POLL_INTERVAL);
                    }
                }
            }
            if registration.is_some() {
                poll_at = None;
                pending |= !initial;
            } else if !was_polling {
                poll_at = Some(Instant::now() + TRASH_POLL_INTERVAL);
            }
            started = true;
        }

        let scanning = due(scan_at, now);
        if drives.ready(now) | rebuilding | scanning {
            if let Some(registration) = registration.as_mut() {
                let coverage = registration.refresh_volumes();
                pending |= coverage.changed && !initial;
                if coverage.complete {
                    scan_at = None;
                } else if scanning || scan_at.is_none() {
                    scan_at = Some(Instant::now() + TRASH_POLL_INTERVAL);
                }
            } else {
                scan_at = None;
            }
        }
        if initial {
            TrashWatcher::invalidate(app);
        }

        if let Ok(result) = receiver.try_recv() {
            let required = snapshot.take().unwrap_or(false);
            match result {
                Ok(current) => {
                    watcher.publish(app, current);
                    retry.succeeded();
                }
                Err(error) => {
                    if required && retry.deadline.is_none() {
                        log::warn!("Could not refresh Recycle Bin, will retry: {error}");
                    } else {
                        log::debug!("Could not refresh Recycle Bin: {error}");
                    }
                    retry.failed(Instant::now(), required, TRASH_POLL_INTERVAL);
                }
            }
            if registration.is_none() {
                poll_at = Some(Instant::now() + TRASH_POLL_INTERVAL);
            }
        }

        let now = Instant::now();
        pending |= contents.ready(now);
        let required = due(retry.deadline, now) || (pending && retry.deadline.is_none());
        if started && snapshot.is_none() && (required || due(poll_at, now)) {
            pending = false;
            snapshot = Some(required);
            start_snapshot(&sender, signals);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_for_the_first_due_task_or_a_pending_signal() {
        let now = Instant::now();
        assert_eq!(next_wait(now, false, [None, None]), INFINITE);
        assert_eq!(next_wait(now, true, [None]), 0);
        assert_eq!(next_wait(now, false, [Some(now)]), 0);
        assert_eq!(
            next_wait(
                now,
                false,
                [Some(now + POLL_INTERVAL), Some(now + CHANGE_DELAY)]
            ),
            301
        );
    }
}
