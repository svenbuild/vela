// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    cell::Cell,
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tauri::AppHandle;
use windows::{
    core::{w, Error, PCWSTR},
    Win32::{
        Foundation::{
            HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, WAIT_FAILED, WAIT_OBJECT_0, WPARAM,
        },
        System::{
            DataExchange::{AddClipboardFormatListener, RemoveClipboardFormatListener},
            LibraryLoader::GetModuleHandleW,
            Threading::{CreateEventW, SetEvent, INFINITE},
        },
        UI::{
            Shell::{SHChangeNotification_Lock, SHChangeNotification_Unlock},
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
                MsgWaitForMultipleObjectsEx, PeekMessageW, RegisterClassW, UnregisterClassW,
                HWND_MESSAGE, MSG, MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT, WINDOW_EX_STYLE,
                WINDOW_STYLE, WM_APP, WM_CLIPBOARDUPDATE, WM_QUIT, WNDCLASSW,
            },
        },
    },
};

use crate::{
    clipboard_watcher::{ClipboardWatcher, POLL_INTERVAL},
    system_integration::{RecycleBinRegistration, TrashWatcher, TRASH_POLL_INTERVAL},
};

const WINDOW_CLASS: PCWSTR = w!("VelaNotifications");
const WM_RECYCLE_BIN_CHANGED: u32 = WM_APP + 1;
const WM_RECYCLE_DRIVES_CHANGED: u32 = WM_APP + 2;
const TRASH_DEBOUNCE: Duration = Duration::from_millis(300);

thread_local! {
    static CLIPBOARD_CHANGED: Cell<bool> = const { Cell::new(false) };
    static TRASH_CHANGED: Cell<bool> = const { Cell::new(false) };
    static DRIVES_CHANGED: Cell<bool> = const { Cell::new(false) };
}

static WORKER: Mutex<Option<Worker>> = Mutex::new(None);

struct Worker {
    shutdown: Arc<OwnedHandle>,
    thread: JoinHandle<()>,
}

pub(crate) fn start(app: AppHandle) {
    let mut worker = WORKER.lock().unwrap();
    if worker.is_none() {
        match Worker::spawn(app) {
            Ok(started) => *worker = Some(started),
            Err(error) => log::warn!("Could not start Windows notifications: {error}"),
        }
    }
}

pub(crate) fn stop() {
    if let Some(worker) = WORKER.lock().unwrap().take() {
        if let Err(error) = unsafe { SetEvent(HANDLE(worker.shutdown.as_raw_handle())) } {
            log::warn!("Could not stop Windows notifications: {error}");
            return;
        }
        if worker.thread.join().is_err() {
            log::warn!("Windows notifications thread stopped unexpectedly");
        }
    }
}

impl Worker {
    fn spawn(app: AppHandle) -> io::Result<Self> {
        let event =
            unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.map_err(io::Error::other)?;
        let shutdown = Arc::new(unsafe { OwnedHandle::from_raw_handle(event.0) });
        let shutdown_for_thread = shutdown.clone();
        let thread = thread::Builder::new()
            .name("windows-notifications".into())
            .spawn(move || run(&app, HANDLE(shutdown_for_thread.as_raw_handle())))?;
        Ok(Self { shutdown, thread })
    }
}

struct MessageWindow {
    hwnd: HWND,
    instance: HINSTANCE,
    clipboard_registered: bool,
}

impl MessageWindow {
    fn new() -> windows::core::Result<Self> {
        unsafe {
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
            let hwnd = match CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                WINDOW_CLASS,
                PCWSTR::null(),
                WINDOW_STYLE::default(),
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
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
    match message {
        WM_CLIPBOARDUPDATE => CLIPBOARD_CHANGED.set(true),
        WM_RECYCLE_BIN_CHANGED | WM_RECYCLE_DRIVES_CHANGED => {
            let notification =
                SHChangeNotification_Lock(HANDLE(wparam.0 as *mut _), lparam.0 as u32, None, None);
            if !notification.is_invalid() {
                let _ = SHChangeNotification_Unlock(notification);
                if message == WM_RECYCLE_BIN_CHANGED {
                    TRASH_CHANGED.set(true);
                } else {
                    DRIVES_CHANGED.set(true);
                }
            }
        }
        _ => return DefWindowProcW(hwnd, message, wparam, lparam),
    }
    LRESULT(0)
}

fn run(app: &AppHandle, shutdown: HANDLE) {
    let mut clipboard = ClipboardWatcher::new();
    let window = MessageWindow::new()
        .inspect_err(|error| {
            log::warn!("Windows notification window unavailable, using polling: {error}")
        })
        .ok();
    let watch_trash = !crate::app_dirs::is_isolated();
    let mut recycle_bin = window.as_ref().filter(|_| watch_trash).and_then(|window| {
        RecycleBinRegistration::new(
            window.hwnd,
            WM_RECYCLE_BIN_CHANGED,
            WM_RECYCLE_DRIVES_CHANGED,
        )
        .inspect_err(|error| log::warn!("Recycle Bin listener unavailable, using polling: {error}"))
        .ok()
    });

    let mut trash = TrashWatcher::default();
    let poll_trash = watch_trash && recycle_bin.is_none();
    if poll_trash {
        trash.init_polling();
    }
    let now = Instant::now();
    let mut clipboard_schedule = Schedule::new(
        now,
        window
            .as_ref()
            .is_none_or(|window| !window.clipboard_registered)
            .then_some(POLL_INTERVAL),
    );
    let mut trash_schedule = Schedule::new(now, poll_trash.then_some(TRASH_POLL_INTERVAL));

    loop {
        let wait = if CLIPBOARD_CHANGED.get() || TRASH_CHANGED.get() || DRIVES_CHANGED.get() {
            0
        } else {
            [clipboard_schedule.due, trash_schedule.due]
                .into_iter()
                .flatten()
                .min()
                .map_or(INFINITE, |due| {
                    (due.saturating_duration_since(Instant::now()).as_millis() as u32) + 1
                })
        };
        let result = unsafe {
            MsgWaitForMultipleObjectsEx(Some(&[shutdown]), wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
        };
        if result == WAIT_OBJECT_0 {
            return;
        }
        if result == WAIT_FAILED {
            log::warn!(
                "Windows notifications could not wait for messages: {}",
                Error::from_win32()
            );
            return;
        }

        let mut message = MSG::default();
        if unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() } {
            if message.message == WM_QUIT {
                return;
            }
            unsafe { DispatchMessageW(&message) };
        }

        let mut trash_changed = TRASH_CHANGED.replace(false);
        if DRIVES_CHANGED.replace(false) {
            if let Some(watcher) = recycle_bin.as_mut() {
                match watcher.refresh_volumes() {
                    Ok(changed) => trash_changed |= changed,
                    Err(error) => {
                        log::warn!(
                            "Could not update Recycle Bin listeners, using polling: {error}"
                        );
                        recycle_bin = None;
                        trash.refresh(app, true);
                        trash_schedule = Schedule::new(Instant::now(), Some(TRASH_POLL_INTERVAL));
                    }
                }
            }
        }
        if trash_changed && recycle_bin.is_some() {
            trash_schedule.due = Some(Instant::now() + TRASH_DEBOUNCE);
        }
        if CLIPBOARD_CHANGED.replace(false) || clipboard_schedule.take_due(Instant::now()) {
            clipboard.refresh(app);
        }
        if trash_schedule.take_due(Instant::now()) {
            trash.refresh(app, recycle_bin.is_some());
        }
    }
}

struct Schedule {
    due: Option<Instant>,
    interval: Option<Duration>,
}

impl Schedule {
    fn new(now: Instant, interval: Option<Duration>) -> Self {
        Self {
            due: interval.map(|interval| now + interval),
            interval,
        }
    }

    fn take_due(&mut self, now: Instant) -> bool {
        if self.due.is_some_and(|due| due <= now) {
            self.due = self.interval.map(|interval| now + interval);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_burst_moves_the_deadline_and_fires_once() {
        let now = Instant::now();
        let mut schedule = Schedule::new(now, None);
        assert!(!schedule.take_due(now));

        schedule.due = Some(now + TRASH_DEBOUNCE);
        let last_notification = now + Duration::from_millis(100);
        schedule.due = Some(last_notification + TRASH_DEBOUNCE);
        assert!(!schedule.take_due(now + TRASH_DEBOUNCE));
        assert!(schedule.take_due(last_notification + TRASH_DEBOUNCE));
        assert!(!schedule.take_due(last_notification + TRASH_POLL_INTERVAL));
    }

    #[test]
    fn polling_repeats_at_the_fallback_interval() {
        let now = Instant::now();
        let mut schedule = Schedule::new(now, POLL_INTERVAL.into());
        assert!(!schedule.take_due(now));
        assert!(schedule.take_due(now + POLL_INTERVAL));
        assert!(!schedule.take_due(now + POLL_INTERVAL));
        assert!(schedule.take_due(now + POLL_INTERVAL * 2));
    }
}
