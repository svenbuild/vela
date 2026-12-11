// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

//! Vela's log: the `logs` folder of the app data (next to `vela.exe` in the portable
//! build). It records slow and hanging calls, main-thread hangs, errors and crashes,
//! to analyse problems on other PCs. Hangs and crashes also write a minidump there.

use std::collections::{BTreeMap, HashMap};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Runtime};

// Disk: at most 2 x 4 MB per start (a normal start writes about 100 KB), the newest
// 10 log files and 5 dumps. Memory: at most 5000 lines wait for the writer.
const MAX_LOG_BYTES: u64 = 4 * 1024 * 1024;
const KEPT_LOGS: usize = 10;
const KEPT_DUMPS: usize = 5;
const MAX_QUEUED_LINES: usize = 5000;
const SLOW_MAIN_THREAD_COMMAND: Duration = Duration::from_millis(50);
const HANG_REPORT_AFTER: Duration = Duration::from_secs(2);
const HANG_REPORT_EVERY: Duration = Duration::from_secs(5);
const HANG_DUMP_AFTER: Duration = Duration::from_secs(10);
const MAX_DUMPS_PER_REASON: usize = 3;
const STUCK_CALL_DUMP_AFTER: Duration = Duration::from_secs(30);
const STATS_EVERY: Duration = Duration::from_secs(60);

static PROCESS_START: OnceLock<Instant> = OnceLock::new();
static LOG_DIR: OnceLock<PathBuf> = OnceLock::new();
static LOGGER: OnceLock<ChannelLogger> = OnceLock::new();
// Read at start: asking Windows during a hang can wait on the loader lock.
static EXE_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
static ENABLED: AtomicBool = AtomicBool::new(false);
static MAIN_THREAD_TASK: Mutex<Option<(String, Instant)>> = Mutex::new(None);
static MAIN_THREAD_STATS: Mutex<Option<HashMap<String, CommandStats>>> = Mutex::new(None);
static FRONTEND: Mutex<BTreeMap<String, FrontendState>> = Mutex::new(BTreeMap::new());
static PROBE_ACK: AtomicU64 = AtomicU64::new(0);
static HANG_DUMPS: AtomicUsize = AtomicUsize::new(0);
static STUCK_CALL_DUMPS: AtomicUsize = AtomicUsize::new(0);
static PANIC_DUMPS: AtomicUsize = AtomicUsize::new(0);
static WATCHDOG_STARTED: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct CommandStats {
    count: u64,
    total: Duration,
    max: Duration,
}

struct FrontendState {
    last_seen: Instant,
    visible: bool,
    pending: Vec<String>,
    oldest_pending: Duration,
    silent_logged: bool,
}

fn local_time(format: &str) -> String {
    let now = jiff::tz::TimeZone::system().to_datetime(jiff::Timestamp::now());
    now.strftime(format).to_string()
}

fn since_start() -> f64 {
    PROCESS_START
        .get()
        .map(|start| start.elapsed().as_secs_f64())
        .unwrap_or_default()
}

// --- Logger -----------------------------------------------------------------

enum LogMessage {
    Line(String),
    Flush(std::sync::mpsc::SyncSender<()>),
}

/// Formats on the calling thread; a writer thread does the file IO, so logging
/// never blocks the main thread even when the data folder is on a slow drive.
struct ChannelLogger {
    sender: std::sync::mpsc::SyncSender<LogMessage>,
}

impl log::Log for ChannelLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Info || metadata.target().starts_with("vela")
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let time = local_time("%Y-%m-%d %H:%M:%S%.3f");
        let thread = std::thread::current();
        let line = format!(
            "{time} +{:.3}s [{}] [{}] {}: {}\r\n",
            since_start(),
            record.level(),
            thread.name().unwrap_or("?"),
            record.target(),
            record.args()
        );
        if cfg!(debug_assertions) {
            eprint!("{line}");
        }
        // A full queue (writer stuck on a slow disk) drops the line instead of growing.
        let _ = self.sender.try_send(LogMessage::Line(line));
    }

    /// Waits up to 2 s until the writer has written everything sent before.
    fn flush(&self) {
        let (done, wait) = std::sync::mpsc::sync_channel(1);
        if self.sender.try_send(LogMessage::Flush(done)).is_ok() {
            let _ = wait.recv_timeout(Duration::from_secs(2));
        }
    }
}

fn write_log_lines(path: PathBuf, receiver: std::sync::mpsc::Receiver<LogMessage>) {
    let mut file = open_log(&path);
    let mut written = 0u64;
    for message in receiver {
        match message {
            LogMessage::Line(line) => {
                if written > MAX_LOG_BYTES {
                    // Keep one older part; a hang loop must not fill the disk.
                    file = None;
                    let _ = std::fs::rename(&path, path.with_extension("old.log"));
                    file = open_log(&path).or(file);
                    written = 0;
                }
                if let Some(file) = file.as_mut() {
                    let _ = file.write_all(line.as_bytes());
                    written += line.len() as u64;
                }
            }
            LogMessage::Flush(done) => {
                let _ = done.send(());
            }
        }
    }
}

fn open_log(path: &Path) -> Option<File> {
    OpenOptions::new().create(true).append(true).open(path).ok()
}

/// One log per process; only the newest ones are kept.
fn remove_old_logs(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            name.starts_with("vela-") && (name.ends_with(".log") || name.ends_with(".dmp"))
        })
        .collect();
    // Names start with the start time, so they sort by age.
    files.sort();
    let logs = files
        .iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "log"))
        .count();
    let dumps = files.len() - logs;
    let mut remove_logs = logs.saturating_sub(KEPT_LOGS);
    let mut remove_dumps = dumps.saturating_sub(KEPT_DUMPS);
    for path in files {
        let is_log = path.extension().is_some_and(|ext| ext == "log");
        let remove = if is_log {
            &mut remove_logs
        } else {
            &mut remove_dumps
        };
        // A log written in the last 10 minutes may belong to a Vela that still runs
        // (a second launch only hands over to it): keep it.
        let recent = std::fs::metadata(&path)
            .and_then(|meta| meta.modified())
            .is_ok_and(|modified| {
                modified.elapsed().unwrap_or_default() < Duration::from_secs(600)
            });
        if *remove > 0 && !(is_log && recent) {
            *remove -= 1;
            let _ = std::fs::remove_file(path);
        }
    }
}

fn log_dir() -> PathBuf {
    LOG_DIR
        .get()
        .cloned()
        .unwrap_or_else(|| std::env::temp_dir().join("vela-logs"))
}

/// Call right after `apply_portable_mode`, before the app is built.
pub fn early_start() {
    let _ = PROCESS_START.set(Instant::now());
    if !log_enabled_in_settings() {
        return;
    }
    ENABLED.store(true, Ordering::SeqCst);
    let dir = crate::app_dirs::log_dir_override()
        .or_else(|| crate::app_dirs::local_data_dir_without_app().map(|dir| dir.join("logs")))
        .unwrap_or_else(|| std::env::temp_dir().join("vela-logs"));
    let _ = std::fs::create_dir_all(&dir);
    let _ = LOG_DIR.set(dir.clone());

    remove_old_logs(&dir);
    let path = dir.join(format!(
        "vela-{}-pid{}.log",
        local_time("%Y%m%d-%H%M%S"),
        std::process::id()
    ));
    let (sender, receiver) = std::sync::mpsc::sync_channel(MAX_QUEUED_LINES);
    let writer_path = path.clone();
    let _ = std::thread::Builder::new()
        .name("diagnostics-log-writer".into())
        .spawn(move || write_log_lines(writer_path, receiver));
    let logger = LOGGER.get_or_init(|| ChannelLogger { sender });
    if log::set_logger(logger).is_ok() {
        log::set_max_level(log::LevelFilter::Debug);
    }

    install_panic_hook();
    let _ = EXE_PATH.set(std::env::current_exe().ok());

    log::info!(
        "==== Vela {} started (pid {}) ====",
        env!("CARGO_PKG_VERSION"),
        std::process::id()
    );
    log::info!("log file: {}", path.display());
    log::info!("command line: {:?}", std::env::args().collect::<Vec<_>>());
    #[cfg(windows)]
    log::info!(
        "exe module base: {:#x} (for resolving addresses in backtraces)",
        exe_module_base()
    );
}

/// Settings > General > Performance > Diagnostics log, on unless switched off.
fn log_enabled_in_settings() -> bool {
    let Some(path) = crate::app_dirs::data_dir_without_app()
        .map(|dir| dir.join("user-data").join("user-settings.json"))
    else {
        return true;
    };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|settings| settings.get("performance.diagnosticsLog")?.as_bool())
        .unwrap_or(true)
}

fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let backtrace = std::backtrace::Backtrace::force_capture();
        let thread = std::thread::current();
        log::error!(
            "PANIC in thread {}: {info}\nbacktrace:\n{backtrace}",
            thread.name().unwrap_or("?")
        );
        #[cfg(windows)]
        write_minidump("panic", &PANIC_DUMPS, None);
        log::logger().flush();
        previous(info);
    }));
}

// --- Main thread watchdog ---------------------------------------------------

/// Marks work that runs on the main thread, so a hang report can name it.
pub fn main_thread_task_started(name: &str) {
    if let Ok(mut task) = MAIN_THREAD_TASK.lock() {
        *task = Some((name.to_owned(), Instant::now()));
    }
}

pub fn main_thread_task_finished() -> Option<(String, Duration)> {
    let (name, started) = MAIN_THREAD_TASK.lock().ok()?.take()?;
    Some((name, started.elapsed()))
}

/// Times every IPC command where the main thread dispatches it. Sync commands
/// run completely inside this call, so their full time blocks the main thread.
pub fn track_commands<R: Runtime>(
    handler: impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static,
) -> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static {
    move |invoke| {
        if !ENABLED.load(Ordering::Relaxed) {
            return handler(invoke);
        }
        let command = invoke.message.command().to_owned();
        // LAN share options carry a password; the log batches are logged anyway.
        // LAN share and archive calls can carry a password.
        let args = if ["lan_share", "archive", "password", "diagnostics_log"]
            .iter()
            .any(|word| command.contains(word))
        {
            String::new()
        } else {
            describe_payload(invoke.message.payload())
        };
        main_thread_task_started(&format!("command {command} {args}"));
        let handled = handler(invoke);
        if let Some((_, elapsed)) = main_thread_task_finished() {
            if elapsed >= SLOW_MAIN_THREAD_COMMAND {
                log::warn!(
                    "main thread busy {} ms in command {command} {args}",
                    elapsed.as_millis()
                );
            }
            if let Ok(mut stats) = MAIN_THREAD_STATS.lock() {
                let entry = stats
                    .get_or_insert_with(HashMap::new)
                    .entry(command)
                    .or_default();
                entry.count += 1;
                entry.total += elapsed;
                entry.max = entry.max.max(elapsed);
            }
        }
        handled
    }
}

fn describe_payload(payload: &tauri::ipc::InvokeBody) -> String {
    match payload {
        tauri::ipc::InvokeBody::Json(value) => {
            // Stops serializing after 400 bytes, so big payloads (file bytes) stay cheap.
            let mut text = LimitedText(Vec::new());
            let _ = serde_json::to_writer(&mut text, value);
            let mut text = String::from_utf8_lossy(&text.0).into_owned();
            if text.len() >= ARGS_LIMIT {
                text.push_str("...");
            }
            text
        }
        tauri::ipc::InvokeBody::Raw(bytes) => format!("<{} raw bytes>", bytes.len()),
    }
}

const ARGS_LIMIT: usize = 400;

struct LimitedText(Vec<u8>);

impl Write for LimitedText {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let room = ARGS_LIMIT.saturating_sub(self.0.len());
        if room == 0 {
            return Err(std::io::ErrorKind::WriteZero.into());
        }
        let taken = bytes.len().min(room);
        self.0.extend_from_slice(&bytes[..taken]);
        Ok(taken)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn truncate(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}... ({} bytes)", &text[..end], text.len())
}

/// Logs the setup hook and starts the watchdog before it runs.
pub fn track_setup<R: Runtime, S>(
    setup: S,
) -> impl FnOnce(&mut tauri::App<R>) -> Result<(), Box<dyn std::error::Error>> + Send + 'static
where
    S: FnOnce(&mut tauri::App<R>) -> Result<(), Box<dyn std::error::Error>> + Send + 'static,
{
    move |app| {
        start(app.handle());
        main_thread_task_started("setup hook");
        let result = setup(app);
        if let Some((_, elapsed)) = main_thread_task_finished() {
            log::info!(
                "setup hook finished in {} ms: {:?}",
                elapsed.as_millis(),
                result.as_ref().err().map(|e| e.to_string())
            );
        }
        result
    }
}

fn start<R: Runtime>(app: &AppHandle<R>) {
    if !ENABLED.load(Ordering::SeqCst) {
        return;
    }
    log::info!("setup started");
    if WATCHDOG_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let watched = app.clone();
    let _ = std::thread::Builder::new()
        .name("diagnostics-watchdog".into())
        .spawn(move || watchdog(watched));
    // Drive and folder queries can be slow: never on the main thread.
    let app = app.clone();
    let _ = std::thread::Builder::new()
        .name("diagnostics-system-info".into())
        .spawn(move || log_system_info(&app));
}

fn watchdog<R: Runtime>(app: AppHandle<R>) {
    let mut sequence: u64 = 0;
    let mut probe_sent: Option<Instant> = None;
    let mut hang_logged_at: Option<Instant> = None;
    let mut hang_dumped = false;
    let mut stuck_call_dumped = false;
    let mut last_stats = Instant::now();

    loop {
        std::thread::sleep(Duration::from_millis(250));

        match probe_sent {
            None => {
                sequence += 1;
                let answer = sequence;
                probe_sent = Some(Instant::now());
                let _ = app.run_on_main_thread(move || PROBE_ACK.store(answer, Ordering::SeqCst));
            }
            Some(sent) if PROBE_ACK.load(Ordering::SeqCst) == sequence => {
                if hang_logged_at.is_some() {
                    log::warn!(
                        "MAIN THREAD RECOVERED after {:.1} s",
                        sent.elapsed().as_secs_f64()
                    );
                }
                probe_sent = None;
                hang_logged_at = None;
                hang_dumped = false;
            }
            Some(sent) => {
                let blocked = sent.elapsed();
                let due = match hang_logged_at {
                    None => blocked >= HANG_REPORT_AFTER,
                    Some(at) => at.elapsed() >= HANG_REPORT_EVERY,
                };
                if due {
                    hang_logged_at = Some(Instant::now());
                    log::warn!(
                        "MAIN THREAD BLOCKED for {:.1} s; running on it: {}; frontend calls still waiting: {}",
                        blocked.as_secs_f64(),
                        current_main_thread_task(),
                        frontend_pending()
                    );
                }
                // A slow first start (WebView2 loading) is no hang worth a dump.
                if blocked >= HANG_DUMP_AFTER && !hang_dumped && since_start() > 30.0 {
                    hang_dumped = true;
                    #[cfg(windows)]
                    write_minidump("hang", &HANG_DUMPS, None);
                }
            }
        }

        // While the main thread hangs, the page logs cannot arrive either.
        let main_thread_waiting =
            probe_sent.is_some_and(|sent| sent.elapsed() >= Duration::from_secs(1));
        if !main_thread_waiting {
            check_frontend();
            // A call that waits this long with a free main thread is stuck in a
            // background thread (e.g. a network share): the dump shows where.
            let stuck = oldest_frontend_call() >= STUCK_CALL_DUMP_AFTER;
            if stuck && !stuck_call_dumped {
                log::warn!("CALL STUCK for 30 s; waiting: {}", frontend_pending());
                #[cfg(windows)]
                write_minidump("stuck-call", &STUCK_CALL_DUMPS, None);
            }
            stuck_call_dumped = stuck;
        }

        if last_stats.elapsed() >= STATS_EVERY {
            last_stats = Instant::now();
            log_main_thread_stats();
            log_process_stats();
        }
    }
}

fn current_main_thread_task() -> String {
    match MAIN_THREAD_TASK.lock().ok().and_then(|task| task.clone()) {
        Some((name, started)) => format!("{name} (since {:.1} s)", started.elapsed().as_secs_f64()),
        None => "no tracked command (event loop, window or WebView work)".into(),
    }
}

fn oldest_frontend_call() -> Duration {
    FRONTEND
        .lock()
        .ok()
        .and_then(|pages| pages.values().map(|page| page.oldest_pending).max())
        .unwrap_or_default()
}

fn frontend_pending() -> String {
    let Ok(pages) = FRONTEND.lock() else {
        return "unknown".into();
    };
    let calls: Vec<String> = pages
        .iter()
        .flat_map(|(label, page)| {
            page.pending
                .iter()
                .map(move |call| format!("{label}: {call}"))
        })
        .collect();
    if calls.is_empty() {
        "none".into()
    } else {
        calls.join(" | ")
    }
}

/// Each page sends its log every 2 s. A visible page that stays silent means
/// its renderer (WebView2) is stuck, even when the main thread is fine.
fn check_frontend() {
    let Ok(mut pages) = FRONTEND.lock() else {
        return;
    };
    for (label, page) in pages.iter_mut() {
        let silent = page.last_seen.elapsed();
        let is_silent = page.visible && silent >= Duration::from_secs(15);
        if is_silent && !page.silent_logged {
            log::warn!(
                "PAGE {label} SILENT for {:.0} s (WebView renderer may hang); its waiting calls: {}",
                silent.as_secs_f64(),
                page.pending.join(" | ")
            );
        }
        page.silent_logged = is_silent;
    }
}

fn log_main_thread_stats() {
    let Some(stats) = MAIN_THREAD_STATS
        .lock()
        .ok()
        .and_then(|mut stats| stats.take())
    else {
        return;
    };
    let mut rows: Vec<_> = stats.into_iter().collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.1.total));
    let summary: Vec<String> = rows
        .iter()
        .take(15)
        .map(|(name, stats)| {
            format!(
                "{name} x{} total {} ms max {} ms",
                stats.count,
                stats.total.as_millis(),
                stats.max.as_millis()
            )
        })
        .collect();
    log::info!(
        "main thread command dispatch, last 60 s: {}",
        summary.join("; ")
    );
}

fn log_process_stats() {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    let mut system = System::new();
    let pid = Pid::from_u32(std::process::id());
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing().with_memory(),
    );
    system.refresh_memory();
    let memory = system
        .process(pid)
        .map(|process| process.memory() / 1024 / 1024)
        .unwrap_or_default();
    #[cfg(windows)]
    let handles = {
        let mut count = 0u32;
        unsafe {
            let _ = windows::Win32::System::Threading::GetProcessHandleCount(
                windows::Win32::System::Threading::GetCurrentProcess(),
                &mut count,
            );
        }
        count
    };
    #[cfg(not(windows))]
    let handles = 0;
    log::info!(
        "process: {memory} MB memory, {handles} handles; system free memory {} MB of {} MB",
        system.available_memory() / 1024 / 1024,
        system.total_memory() / 1024 / 1024
    );
}

// --- Frontend log -----------------------------------------------------------

#[derive(serde::Deserialize)]
pub struct FrontendEntry {
    level: String,
    message: String,
}

/// Receives a page's log every 2 s, also as a heartbeat.
#[tauri::command]
pub async fn diagnostics_log<R: Runtime>(
    webview: tauri::Webview<R>,
    entries: Vec<FrontendEntry>,
    visible: bool,
    pending: Vec<String>,
    oldest_pending_ms: u64,
) -> Result<(), String> {
    if !ENABLED.load(Ordering::Relaxed) {
        return Ok(());
    }
    let label = webview.label().to_owned();
    for entry in entries {
        let level = match entry.level.as_str() {
            "error" => log::Level::Error,
            "warn" => log::Level::Warn,
            _ => log::Level::Info,
        };
        log::log!(target: "vela::frontend", level, "[{label}] {}", entry.message);
    }
    if let Ok(mut pages) = FRONTEND.lock() {
        let page = pages.entry(label).or_insert_with(|| FrontendState {
            last_seen: Instant::now(),
            visible,
            pending: Vec::new(),
            oldest_pending: Duration::ZERO,
            silent_logged: false,
        });
        if page.silent_logged {
            log::warn!("page {} is answering again", webview.label());
            page.silent_logged = false;
        }
        page.last_seen = Instant::now();
        page.visible = visible;
        page.pending = pending;
        page.oldest_pending = Duration::from_millis(oldest_pending_ms);
    }
    Ok(())
}

// --- App events ---------------------------------------------------------------

pub fn page_load(label: &str, event: tauri::webview::PageLoadEvent, url: &str) {
    log::info!("page load {event:?} in {label}: {url}");
}

pub fn window_event(label: &str, event: &tauri::WindowEvent) {
    match event {
        tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) => {}
        tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Over { .. }) => {}
        tauri::WindowEvent::DragDrop(_) => log::info!("window {label}: drag and drop"),
        tauri::WindowEvent::Destroyed => {
            log::info!("window {label}: destroyed");
            if let Ok(mut pages) = FRONTEND.lock() {
                pages.remove(label);
            }
        }
        other => log::info!("window {label}: {other:?}"),
    }
}

pub fn run_event(event: &tauri::RunEvent) {
    match event {
        tauri::RunEvent::Exit => {
            log::info!("==== exit ====");
            log::logger().flush();
        }
        tauri::RunEvent::ExitRequested { code, .. } => log::info!("exit requested (code {code:?})"),
        tauri::RunEvent::Ready => log::info!("event loop ready"),
        _ => {}
    }
}

// --- System info --------------------------------------------------------------

fn log_system_info<R: Runtime>(app: &AppHandle<R>) {
    use sysinfo::System;
    log::info!(
        "os: {} (kernel {}), {} logical cpus, {} MB memory",
        System::long_os_version().unwrap_or_default(),
        System::kernel_version().unwrap_or_default(),
        std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or_default(),
        {
            let mut system = System::new();
            system.refresh_memory();
            system.total_memory() / 1024 / 1024
        }
    );
    log::info!(
        "webview2 version: {}",
        tauri::webview_version().unwrap_or_else(|error| format!("unknown ({error})"))
    );
    if let Ok(exe) = std::env::current_exe() {
        log::info!("exe: {}", exe.display());
    }
    log::info!(
        "current dir: {}",
        std::env::current_dir()
            .map(|dir| dir.display().to_string())
            .unwrap_or_default()
    );
    for dir in [
        crate::app_dirs::AppDir::Data,
        crate::app_dirs::AppDir::Config,
        crate::app_dirs::AppDir::Cache,
    ] {
        if let Ok(path) = crate::app_dirs::resolve(app, dir) {
            log::info!("app dir {dir:?}: {}", path.display());
        }
    }
    #[cfg(windows)]
    log_drives();
    if let Some(mode) = crate::app_dirs::portable_mode() {
        log_data_folder(&mode.root);
    }
    log_settings(app);
}

fn log_data_folder(root: &Path) {
    let mut lines = Vec::new();
    list_folder(root, root, 0, &mut lines);
    log::info!("data folder {}:\n{}", root.display(), lines.join("\n"));
}

fn list_folder(root: &Path, dir: &Path, depth: usize, lines: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .display()
            .to_string();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            // The WebView data and the caches hold thousands of files: only count them.
            if depth >= 1 || relative.starts_with("EBWebView") {
                let (files, bytes) = folder_size(&path);
                lines.push(format!(
                    "  {relative}\\  {files} files, {} KB",
                    bytes / 1024
                ));
            } else {
                lines.push(format!("  {relative}\\"));
                list_folder(root, &path, depth + 1, lines);
            }
        } else {
            lines.push(format!("  {relative}  {} KB", meta.len() / 1024));
        }
    }
}

fn folder_size(dir: &Path) -> (u64, u64) {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.metadata().ok())
        .filter(|meta| meta.is_file())
        .fold((0, 0), |(files, bytes), meta| {
            (files + 1, bytes + meta.len())
        })
}

fn log_settings<R: Runtime>(app: &AppHandle<R>) {
    let Ok(data_dir) = crate::app_dirs::app_data_dir(app) else {
        return;
    };
    let user_data = data_dir.join("user-data");
    let path = if user_data.is_dir() {
        user_data.join("user-settings.json")
    } else {
        data_dir.join("user-settings.json")
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => log::info!("{}:\n{}", path.display(), truncate(&text, 60_000)),
        Err(error) => log::info!("{}: not readable ({error})", path.display()),
    }
}

#[cfg(windows)]
fn log_drives() {
    use windows::core::PCWSTR;
    use windows::Win32::NetworkManagement::WNet::WNetGetConnectionW;
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};

    let mask = unsafe { GetLogicalDrives() };
    let mut lines = Vec::new();
    for index in 0..26u32 {
        if mask & (1 << index) == 0 {
            continue;
        }
        let letter = char::from(b'A' + index as u8);
        let root: Vec<u16> = format!("{letter}:\\").encode_utf16().chain([0]).collect();
        let kind = match unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } {
            2 => "removable",
            3 => "fixed",
            4 => "network",
            5 => "cd-rom",
            6 => "ram disk",
            1 => "no root",
            _ => "unknown",
        };
        let mut line = format!("  {letter}: {kind}");
        if kind == "network" {
            let local: Vec<u16> = format!("{letter}:").encode_utf16().chain([0]).collect();
            let mut buffer = vec![0u16; 1024];
            let mut length = buffer.len() as u32;
            let result = unsafe {
                WNetGetConnectionW(
                    PCWSTR(local.as_ptr()),
                    windows::core::PWSTR(buffer.as_mut_ptr()),
                    &mut length,
                )
            };
            let remote = String::from_utf16_lossy(&buffer)
                .trim_end_matches('\0')
                .to_owned();
            line.push_str(&format!(" -> {remote} (status {})", result.0));
        }
        lines.push(line);
    }
    log::info!("drives:\n{}", lines.join("\n"));
}

// --- Minidumps (Windows) -------------------------------------------------------

#[cfg(windows)]
fn exe_module_base() -> usize {
    unsafe {
        windows::Win32::System::LibraryLoader::GetModuleHandleW(None)
            .map(|module| module.0 as usize)
            .unwrap_or_default()
    }
}

/// Command line flag of the helper process that writes a dump of a hanging Vela.
pub const WRITE_DUMP_FLAG: &str = "--write-minidump";

/// Writes the dump from a second Vela process: a shell extension that hangs while
/// it holds the Windows loader lock also stops a dump written from inside Vela.
#[cfg(windows)]
fn write_minidump(
    reason: &str,
    written: &AtomicUsize,
    exception: Option<*const windows::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS>,
) {
    use windows::Win32::System::Threading::GetCurrentThreadId;

    if written.fetch_add(1, Ordering::SeqCst) >= MAX_DUMPS_PER_REASON {
        return;
    }
    let time = local_time("%Y%m%d-%H%M%S");
    let path = log_dir().join(format!("vela-{time}-{reason}.dmp"));
    let Some(Some(exe)) = EXE_PATH.get() else {
        return;
    };
    let thread_id = unsafe { GetCurrentThreadId() };
    let child = std::process::Command::new(exe)
        .arg(WRITE_DUMP_FLAG)
        .arg(std::process::id().to_string())
        .arg(thread_id.to_string())
        .arg((exception.map(|pointers| pointers as usize).unwrap_or(0)).to_string())
        .arg(&path)
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(error) => {
            log::error!("minidump helper did not start: {error}");
            return;
        }
    };
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(60) {
        if let Ok(Some(status)) = child.try_wait() {
            match status.success() {
                true => log::warn!("minidump written: {}", path.display()),
                false => log::error!("minidump helper failed ({status})"),
            }
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    log::error!("minidump helper still running after 60 s");
}

/// Entry of the helper process: `--write-minidump <pid> <thread id> <exception pointers> <path>`.
#[cfg(windows)]
pub fn run_dump_helper(args: &[String]) -> i32 {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Diagnostics::Debug::{
        MiniDumpWithHandleData, MiniDumpWithThreadInfo, MiniDumpWithUnloadedModules,
        MiniDumpWriteDump, MINIDUMP_EXCEPTION_INFORMATION,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_DUP_HANDLE, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ,
    };

    let [pid, thread_id, pointers, path] = args else {
        return 2;
    };
    let (Ok(pid), Ok(thread_id), Ok(pointers)) = (
        pid.parse::<u32>(),
        thread_id.parse::<u32>(),
        pointers.parse::<usize>(),
    ) else {
        return 2;
    };
    let Ok(file) = File::create(path) else {
        return 3;
    };
    let exception_info = (pointers != 0).then(|| MINIDUMP_EXCEPTION_INFORMATION {
        ThreadId: thread_id,
        ExceptionPointers: pointers as *mut _,
        // The pointers belong to the dumped process.
        ClientPointers: true.into(),
    });
    unsafe {
        let Ok(process) = OpenProcess(
            PROCESS_QUERY_INFORMATION | PROCESS_VM_READ | PROCESS_DUP_HANDLE,
            false,
            pid,
        ) else {
            return 4;
        };
        let result = MiniDumpWriteDump(
            process,
            pid,
            HANDLE(file.as_raw_handle()),
            MiniDumpWithThreadInfo | MiniDumpWithUnloadedModules | MiniDumpWithHandleData,
            exception_info.as_ref().map(|info| info as *const _),
            None,
            None,
        );
        let _ = CloseHandle(process);
        if result.is_ok() {
            0
        } else {
            5
        }
    }
}
