// SPDX-License-Identifier: GPL-3.0-or-later

use std::{collections::BTreeSet, io, sync::Mutex};
use tauri::{AppHandle, Manager, Window};

/// Payload `true`: drives changed. `false`: events stopped, listeners poll instead.
pub(crate) const CHANGED: &str = "drives-changed";

static STATE: Mutex<Subscriptions<platform::Watch>> = Mutex::new(Subscriptions::new());

/// Windows that listen for drive changes. The watch runs while at least one listens.
struct Subscriptions<W> {
    windows: BTreeSet<String>,
    watch: Option<W>,
}

impl<W> Subscriptions<W> {
    const fn new() -> Self {
        Self {
            windows: BTreeSet::new(),
            watch: None,
        }
    }

    fn subscribe(&mut self, window: &str, start: impl FnOnce() -> io::Result<W>) -> Option<&W> {
        self.windows.insert(window.to_owned());
        if self.watch.is_none() {
            self.watch = start()
                .inspect_err(|error| log::warn!("Drive events unavailable, using polling: {error}"))
                .ok();
        }
        self.watch.as_ref()
    }

    fn unsubscribe(&mut self, window: &str) -> Option<W> {
        self.windows.remove(window);
        self.windows.is_empty().then(|| self.watch.take()).flatten()
    }
}

async fn run<T: Send + 'static>(task: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|error| error.to_string())
}

/// Starts emitting `drives-changed` and returns whether the OS reports drive changes.
#[tauri::command]
pub async fn watch_drives(app: AppHandle, window: Window) -> Result<bool, String> {
    run(move || {
        let mut state = STATE.lock().unwrap();
        // Tauri removes a closed window before its Destroyed handler calls `forget`.
        if app.get_webview_window(window.label()).is_none() {
            return false;
        }
        state
            .subscribe(window.label(), || platform::Watch::start(app))
            .is_some_and(platform::Watch::available)
    })
    .await
}

#[tauri::command]
pub async fn unwatch_drives(window: Window) -> Result<(), String> {
    run(move || forget(window.label())).await
}

pub(crate) fn forget(window: &str) {
    let watch = STATE.lock().unwrap().unsubscribe(window);
    drop(watch);
}

/// Releases the watch of a destroyed window, unless a new window took its label meanwhile.
pub(crate) fn forget_closed(app: &AppHandle, window: &str) {
    let watch = {
        let mut state = STATE.lock().unwrap();
        if app.get_webview_window(window).is_some() {
            return;
        }
        state.unsubscribe(window)
    };
    drop(watch);
}

/// Reports a drive change that the mount table does not show, such as a network mount ID.
#[cfg(target_os = "linux")]
pub(crate) fn notify() {
    if let Some(watch) = STATE.lock().unwrap().watch.as_ref() {
        watch.notify();
    }
}

/// Reports a drive change that Windows sends no event for, such as a slow drive letter read late.
#[cfg(windows)]
pub(crate) fn notify() {
    crate::windows_notifications::notify_drives();
}

#[cfg(target_os = "linux")]
mod platform {
    use super::{CHANGED, STATE};
    use crate::{
        debounce::Debounce,
        dir_reader::mount::{wait_for_mount_change, MOUNT_INFO},
    };
    use gtk::{gio, glib};
    use std::{
        fs::File,
        io,
        os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd},
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc, Mutex,
        },
        thread::JoinHandle,
        time::{Duration, Instant},
    };
    use tauri::{AppHandle, Emitter};

    const DELAY: Duration = Duration::from_millis(200);
    const MAX_DELAY: Duration = Duration::from_secs(1);

    type Subscription = (gio::DBusConnection, gio::SignalSubscriptionId);

    pub(super) struct Signals {
        wake: OwnedFd,
        stop: AtomicBool,
        subscriptions: Mutex<Vec<Subscription>>,
    }

    impl Signals {
        pub(super) fn new() -> io::Result<Self> {
            let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self {
                wake: unsafe { OwnedFd::from_raw_fd(fd) },
                stop: AtomicBool::new(false),
                subscriptions: Mutex::new(Vec::new()),
            })
        }

        pub(super) fn wake(&self) {
            let one = 1u64;
            unsafe { libc::write(self.wake.as_raw_fd(), (&one as *const u64).cast(), 8) };
        }

        pub(super) fn stop(&self) {
            let subscriptions = {
                let mut subscriptions = self.subscriptions.lock().unwrap();
                self.stop.store(true, Ordering::Release);
                std::mem::take(&mut *subscriptions)
            };
            for (bus, id) in subscriptions {
                bus.signal_unsubscribe(id);
            }
            self.wake();
        }

        fn drain(&self) {
            let mut count = 0u64;
            unsafe { libc::read(self.wake.as_raw_fd(), (&mut count as *mut u64).cast(), 8) };
        }
    }

    pub(super) struct Watch {
        signals: Arc<Signals>,
        thread: Option<JoinHandle<()>>,
    }

    impl Watch {
        pub(super) fn start(app: AppHandle) -> io::Result<Self> {
            let mounts = File::open(MOUNT_INFO)?;
            let signals = Arc::new(Signals::new()?);
            let state = signals.clone();
            let thread = std::thread::Builder::new()
                .name("drive-watcher".into())
                .spawn(move || {
                    let emit = || {
                        let _ = app.emit(CHANGED, true);
                    };
                    if let Err(error) = watch(&mounts, &state, emit) {
                        log::warn!("Drive watcher stopped, using polling: {error}");
                        fail(&app, &state);
                    }
                })?;
            // GVfs network mounts live inside one FUSE mount, so the mount table does not show them.
            watch_bus(
                &signals,
                gio::BusType::Session,
                "org.gtk.vfs.Daemon",
                "org.gtk.vfs.MountTracker",
                "/org/gtk/vfs/mounttracker",
            );
            // Plugged in but unmounted drives do not change the mount table either.
            watch_bus(
                &signals,
                gio::BusType::System,
                "org.freedesktop.UDisks2",
                "org.freedesktop.DBus.ObjectManager",
                "/org/freedesktop/UDisks2",
            );
            Ok(Self {
                signals,
                thread: Some(thread),
            })
        }

        pub(super) fn notify(&self) {
            self.signals.wake();
        }

        /// A failed watcher removes itself, so a running one always works.
        pub(super) fn available(&self) -> bool {
            true
        }
    }

    impl Drop for Watch {
        fn drop(&mut self) {
            self.signals.stop();
            if let Some(thread) = self.thread.take() {
                // A watcher that failed drops itself on its own thread.
                if thread.thread().id() != std::thread::current().id() {
                    let _ = thread.join();
                }
            }
        }
    }

    /// Stops a broken watch, if it is still the active one, and tells listeners to poll.
    fn fail(app: &AppHandle, signals: &Arc<Signals>) {
        let mut state = STATE.lock().unwrap();
        let watch = state
            .watch
            .take_if(|watch| Arc::ptr_eq(&watch.signals, signals));
        if watch.is_some() {
            // Under the lock, so a newer watch can only report after this.
            let _ = app.emit(CHANGED, false);
        }
    }

    /// Calls `changed` once per burst of mount table changes or wake-ups until stopped.
    pub(super) fn watch(
        mounts: &File,
        signals: &Signals,
        mut changed: impl FnMut(),
    ) -> io::Result<()> {
        let mut changes = Debounce::new(DELAY, MAX_DELAY);
        loop {
            let timeout = changes
                .deadline
                .map(|deadline| deadline.saturating_duration_since(Instant::now()));
            let event = wait_for_mount_change(mounts, Some(signals.wake.as_fd()), timeout)?;
            if event.woken {
                signals.drain();
                if signals.stop.load(Ordering::Acquire) {
                    return Ok(());
                }
            }
            let now = Instant::now();
            if event.mounts_changed || event.woken {
                changes.change(now);
            }
            if changes.ready(now) {
                changed();
            }
        }
    }

    /// Wakes the watcher on every signal of `interface` that `sender` sends from `path`.
    fn watch_bus(
        signals: &Arc<Signals>,
        bus_type: gio::BusType,
        sender: &'static str,
        interface: &'static str,
        path: &'static str,
    ) {
        let signals = Arc::downgrade(signals);
        glib::MainContext::default().invoke(move || {
            gio::bus_get(bus_type, gio::Cancellable::NONE, move |bus| {
                let Some(state) = signals.upgrade() else {
                    return;
                };
                let mut subscriptions = state.subscriptions.lock().unwrap();
                if state.stop.load(Ordering::Acquire) {
                    return;
                }
                let bus = match bus {
                    Ok(bus) => bus,
                    Err(error) => {
                        // Without the bus there are no events from it to miss.
                        log::info!("{sender} events unavailable: {error}");
                        return;
                    }
                };
                let wake = signals.clone();
                let id = bus.signal_subscribe(
                    Some(sender),
                    Some(interface),
                    None,
                    Some(path),
                    None,
                    gio::DBusSignalFlags::NONE,
                    move |_, _, _, _, _, _| {
                        if let Some(signals) = wake.upgrade() {
                            signals.wake();
                        }
                    },
                );
                subscriptions.push((bus, id));
                // Report changes from before the subscription existed.
                state.wake();
            });
        });
    }
}

#[cfg(windows)]
mod platform {
    use std::io;
    use tauri::AppHandle;

    /// Owns the drive watch of the notification window until a newer start replaces it.
    pub(super) struct Watch(u64);

    impl Watch {
        pub(super) fn start(app: AppHandle) -> io::Result<Self> {
            crate::windows_notifications::start_drives(app).map(Self)
        }

        pub(super) fn available(&self) -> bool {
            crate::windows_notifications::drives_available(self.0)
        }
    }

    impl Drop for Watch {
        fn drop(&mut self) {
            crate::windows_notifications::stop_drives(self.0);
        }
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod platform {
    use std::io;
    use tauri::AppHandle;

    pub(super) struct Watch;

    impl Watch {
        pub(super) fn start(_app: AppHandle) -> io::Result<Self> {
            Err(io::ErrorKind::Unsupported.into())
        }

        pub(super) fn available(&self) -> bool {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_watch_runs_while_any_window_listens() {
        let mut subscriptions = Subscriptions::new();
        let starts = std::cell::Cell::new(0);
        let start = || {
            starts.set(starts.get() + 1);
            Ok(starts.get())
        };
        assert!(subscriptions.subscribe("main", start).is_some());
        assert!(subscriptions.subscribe("main", start).is_some());
        assert!(subscriptions.subscribe("settings", start).is_some());
        assert_eq!(starts.get(), 1);
        assert_eq!(subscriptions.unsubscribe("main"), None);
        assert_eq!(subscriptions.unsubscribe("settings"), Some(1));
        assert!(subscriptions.subscribe("main", start).is_some());
        assert_eq!(starts.get(), 2);
    }

    #[test]
    fn a_failed_start_reports_polling_and_is_retried() {
        let mut subscriptions = Subscriptions::<()>::new();
        assert!(subscriptions
            .subscribe("main", || Err(io::ErrorKind::Other.into()))
            .is_none());
        assert!(subscriptions.subscribe("main", || Ok(())).is_some());
        assert_eq!(subscriptions.unsubscribe("other"), None);
        assert_eq!(subscriptions.unsubscribe("main"), Some(()));
    }

    #[cfg(target_os = "linux")]
    mod linux {
        use super::super::platform::{watch, Signals};
        use std::{
            fs::File,
            io::{BufRead, BufReader, Write},
            process::{Command, Stdio},
            sync::{mpsc, Arc},
            time::Duration,
        };

        fn start_watch(
            mounts: File,
        ) -> (
            Arc<Signals>,
            mpsc::Receiver<()>,
            std::thread::JoinHandle<()>,
        ) {
            let signals = Arc::new(Signals::new().unwrap());
            let (sender, receiver) = mpsc::channel();
            let state = signals.clone();
            let thread = std::thread::spawn(move || {
                watch(&mounts, &state, || sender.send(()).unwrap()).unwrap();
            });
            (signals, receiver, thread)
        }

        #[test]
        fn a_wake_up_is_reported_once_and_stop_ends_the_watch() {
            let (signals, changes, thread) =
                start_watch(File::open("/proc/self/mountinfo").unwrap());
            signals.wake();
            signals.wake();
            assert!(changes.recv_timeout(Duration::from_secs(2)).is_ok());
            assert!(changes.recv_timeout(Duration::from_millis(500)).is_err());
            signals.stop();
            thread.join().unwrap();
        }

        #[test]
        fn a_mount_is_reported_without_polling() {
            let child = Command::new("unshare")
                .args([
                    "--user",
                    "--map-root-user",
                    "--mount",
                    "sh",
                    "-c",
                    "echo ready && read _ && mount -t tmpfs vela-test /tmp && read _",
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn();
            let Ok(mut child) = child else {
                eprintln!("skipped: unshare is not available");
                return;
            };
            let mut ready = String::new();
            BufReader::new(child.stdout.take().unwrap())
                .read_line(&mut ready)
                .unwrap();
            if ready.trim() != "ready" {
                eprintln!("skipped: user namespaces are not available");
                let _ = child.wait();
                return;
            }
            let mounts = File::open(format!("/proc/{}/mountinfo", child.id())).unwrap();
            let (signals, changes, thread) = start_watch(mounts);
            assert!(changes.recv_timeout(Duration::from_millis(500)).is_err());

            let mut input = child.stdin.take().unwrap();
            writeln!(input).unwrap();
            assert!(changes.recv_timeout(Duration::from_secs(2)).is_ok());
            assert!(changes.recv_timeout(Duration::from_millis(500)).is_err());

            signals.stop();
            thread.join().unwrap();
            drop(input);
            let _ = child.wait();
        }
    }
}
