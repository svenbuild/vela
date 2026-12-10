// SPDX-License-Identifier: GPL-3.0-or-later

//! Page 1 of Word and Excel files and slide 1 of PowerPoint files, drawn by the Microsoft
//! Office installed on the machine, for files that store no preview picture. Each Office app
//! runs as one hidden instance on its own thread, is reused for every file and quits after a
//! minute without work. Word and Excel export page 1 to a PDF that the PDF engine of Windows
//! renders; PowerPoint exports slide 1 as a PNG.

use std::{
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError},
        Arc, Mutex, OnceLock,
    },
    thread,
    time::{Duration, Instant},
};

use image::DynamicImage;
use windows::{
    core::{Interface, BSTR, GUID, HSTRING, PCWSTR, VARIANT},
    Win32::{
        Foundation::{CloseHandle, DISP_E_PARAMNOTFOUND, HANDLE},
        System::{
            Com::{
                CLSIDFromProgID, CoCreateInstance, CoInitializeEx, CoUninitialize,
                CoWaitForMultipleHandles, IDispatch, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED,
                DISPATCH_FLAGS, DISPATCH_METHOD, DISPATCH_PROPERTYGET, DISPATCH_PROPERTYPUT,
                DISPPARAMS, EXCEPINFO,
            },
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
                TH32CS_SNAPPROCESS,
            },
            Threading::{
                CreateEventW, OpenProcess, SetEvent, TerminateProcess, INFINITE,
                PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
            },
            Variant::{VT_DISPATCH, VT_ERROR},
        },
    },
};

/// A job that runs longer is stuck (hidden dialog, broken file): Vela ends its own Office
/// instance. An instance Vela did not start is never ended; after twice the time the app is
/// given up for this session. Starting Office has its own, longer limit.
const JOB_TIMEOUT: Duration = Duration::from_secs(20);
const START_TIMEOUT: Duration = Duration::from_secs(45);
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
/// How long Office may take to exit after Quit; then Vela ends it (none of the user's files are
/// open in it). Vela's own exit waits at most `SHUTDOWN_TIMEOUT` for all Office apps.
const QUIT_TIMEOUT: Duration = Duration::from_secs(5);
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(8);
const POLL_INTERVAL: Duration = Duration::from_millis(250);
// Wrong on purpose: a protected file fails instead of asking for its password.
const PASSWORD: &str = "vela";
const LOCALE_USER_DEFAULT: u32 = 0x0400;
const DISPID_PROPERTYPUT: i32 = -3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfficeApp {
    Word,
    Excel,
    PowerPoint,
}

const APPS: [OfficeApp; 3] = [OfficeApp::Word, OfficeApp::Excel, OfficeApp::PowerPoint];

impl OfficeApp {
    fn index(self) -> usize {
        self as usize
    }

    fn prog_id(self) -> &'static str {
        match self {
            Self::Word => "Word.Application",
            Self::Excel => "Excel.Application",
            Self::PowerPoint => "PowerPoint.Application",
        }
    }

    fn executable(self) -> &'static str {
        match self {
            Self::Word => "WINWORD.EXE",
            Self::Excel => "EXCEL.EXE",
            Self::PowerPoint => "POWERPNT.EXE",
        }
    }

    /// The collection of open files, to check that none of the user's is left before quitting.
    fn files(self) -> &'static str {
        match self {
            Self::Word => "Documents",
            Self::Excel => "Workbooks",
            Self::PowerPoint => "Presentations",
        }
    }
}

/// The Office app that opens the file, by its extension.
pub fn app_for(path: &Path) -> Option<OfficeApp> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "doc" | "docx" | "docm" | "dot" | "dotx" | "dotm" | "rtf" | "odt" => Some(OfficeApp::Word),
        "xls" | "xlsx" | "xlsm" | "xlsb" | "xlt" | "xltx" | "xltm" | "ods" => {
            Some(OfficeApp::Excel)
        }
        "ppt" | "pptx" | "pptm" | "pps" | "ppsx" | "ppsm" | "pot" | "potx" | "potm" | "odp" => {
            Some(OfficeApp::PowerPoint)
        }
        _ => None,
    }
}

fn class_id(app: OfficeApp) -> Option<GUID> {
    static CLASSES: [OnceLock<Option<GUID>>; 3] =
        [OnceLock::new(), OnceLock::new(), OnceLock::new()];
    *CLASSES[app.index()]
        .get_or_init(|| unsafe { CLSIDFromProgID(&HSTRING::from(app.prog_id())) }.ok())
}

/// Whether the Office app for the file is installed and has not hung in this session.
pub fn can_render(path: &Path) -> bool {
    app_for(path).is_some_and(|app| {
        !OFFICE[app.index()].broken.load(Ordering::SeqCst) && class_id(app).is_some()
    })
}

// ---- Late-bound COM ----------------------------------------------------------------------

/// An argument left out, so that Office uses its default.
fn missing() -> VARIANT {
    let mut raw: windows_core::imp::VARIANT = unsafe { std::mem::zeroed() };
    raw.Anonymous.Anonymous.vt = VT_ERROR.0;
    raw.Anonymous.Anonymous.Anonymous.scode = DISP_E_PARAMNOTFOUND.0;
    unsafe { VARIANT::from_raw(raw) }
}

fn variant_type(value: &VARIANT) -> u16 {
    unsafe { value.as_raw().Anonymous.Anonymous.vt }
}

/// A path as a string argument, also for names that are not valid Unicode. Office does not
/// parse forward slashes.
fn path_argument(path: &Path) -> VARIANT {
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .map(|unit| {
            if unit == u16::from(b'/') {
                u16::from(b'\\')
            } else {
                unit
            }
        })
        .collect();
    BSTR::from_wide(&wide)
        .map(VARIANT::from)
        .unwrap_or_default()
}

/// An Office object, called by name.
struct Object(IDispatch);

impl Object {
    fn invoke(
        &self,
        name: &str,
        flags: DISPATCH_FLAGS,
        arguments: Vec<VARIANT>,
    ) -> Result<VARIANT, String> {
        let wide_name = HSTRING::from(name);
        let names = [PCWSTR(wide_name.as_ptr())];
        let mut id = 0;
        unsafe {
            self.0
                .GetIDsOfNames(
                    &GUID::zeroed(),
                    names.as_ptr(),
                    1,
                    LOCALE_USER_DEFAULT,
                    &mut id,
                )
                .map_err(|error| format!("{name}: {error}"))?;
        }
        // IDispatch takes the arguments from last to first.
        let mut arguments: Vec<VARIANT> = arguments.into_iter().rev().collect();
        let mut put_id = DISPID_PROPERTYPUT;
        let is_put = flags == DISPATCH_PROPERTYPUT;
        let parameters = DISPPARAMS {
            rgvarg: arguments.as_mut_ptr(),
            rgdispidNamedArgs: if is_put {
                &mut put_id
            } else {
                std::ptr::null_mut()
            },
            cArgs: arguments.len() as u32,
            cNamedArgs: u32::from(is_put),
        };
        let mut result = VARIANT::new();
        let mut exception = EXCEPINFO::default();
        let call = unsafe {
            self.0.Invoke(
                id,
                &GUID::zeroed(),
                LOCALE_USER_DEFAULT,
                flags,
                &parameters,
                Some(&mut result),
                Some(&mut exception),
                None,
            )
        };
        let description = std::mem::ManuallyDrop::into_inner(exception.bstrDescription);
        drop(std::mem::ManuallyDrop::into_inner(exception.bstrSource));
        drop(std::mem::ManuallyDrop::into_inner(exception.bstrHelpFile));
        call.map_err(|error| match description.is_empty() {
            true => format!("{name}: {error}"),
            false => format!("{name}: {description}"),
        })?;
        Ok(result)
    }

    /// Calls a method or reads a property.
    fn call(&self, name: &str, arguments: Vec<VARIANT>) -> Result<VARIANT, String> {
        self.invoke(name, DISPATCH_METHOD | DISPATCH_PROPERTYGET, arguments)
    }

    fn get(&self, name: &str) -> Result<VARIANT, String> {
        self.call(name, Vec::new())
    }

    fn put(&self, name: &str, value: VARIANT) -> Result<(), String> {
        self.invoke(name, DISPATCH_PROPERTYPUT, vec![value])
            .map(drop)
    }

    fn object(&self, name: &str, arguments: Vec<VARIANT>) -> Result<Object, String> {
        let value = self.call(name, arguments)?;
        if variant_type(&value) != VT_DISPATCH.0 {
            return Err(format!("{name}: not an object"));
        }
        let pointer = unsafe { value.as_raw().Anonymous.Anonymous.Anonymous.pdispVal };
        unsafe { IDispatch::from_raw_borrowed(&pointer) }
            .cloned()
            .map(Object)
            .ok_or_else(|| format!("{name}: empty object"))
    }
}

// ---- The Office instance -----------------------------------------------------------------

/// A process or event handle, closed when dropped.
struct Handle(HANDLE);

// The handle is a kernel object, usable from any thread.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn process_ids(executable: &str) -> Vec<u32> {
    let mut ids = Vec::new();
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return ids;
    };
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut found = unsafe { Process32FirstW(snapshot, &mut entry) }.is_ok();
    while found {
        let length = entry
            .szExeFile
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(0);
        if String::from_utf16_lossy(&entry.szExeFile[..length]).eq_ignore_ascii_case(executable) {
            ids.push(entry.th32ProcessID);
        }
        found = unsafe { Process32NextW(snapshot, &mut entry) }.is_ok();
    }
    let _ = unsafe { CloseHandle(snapshot) };
    ids
}

struct Instance {
    app: OfficeApp,
    application: Object,
    /// Vela started this process; otherwise Office handed out one the user runs.
    started: bool,
}

impl Instance {
    fn start(app: OfficeApp, shared: &Shared) -> Result<Self, String> {
        let class = class_id(app).ok_or("Office is not installed")?;
        let before = process_ids(app.executable());
        let dispatch: IDispatch = unsafe { CoCreateInstance(&class, None, CLSCTX_LOCAL_SERVER) }
            .map_err(|error| format!("Failed to start {}: {error}", app.prog_id()))?;
        let new: Vec<u32> = process_ids(app.executable())
            .into_iter()
            .filter(|id| !before.contains(id))
            .collect();
        let process = match new[..] {
            [id] => unsafe { OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, id) }
                .ok()
                .map(Handle),
            _ => None,
        };
        let instance = Self {
            app,
            application: Object(dispatch),
            started: process.is_some(),
        };
        *lock(&shared.process) = process;
        if !instance.started {
            return Ok(instance);
        }

        let application = &instance.application;
        let set = job_settings(app)
            .into_iter()
            .try_for_each(|(name, value)| application.put(name, value));
        if let Err(error) = set {
            instance.quit(shared);
            return Err(error);
        }
        // PowerPoint cannot be hidden; it stays without a window.
        if app != OfficeApp::PowerPoint {
            let _ = application.put("Visible", false.into());
            let _ = application.put("ScreenUpdating", false.into());
        }
        if app == OfficeApp::Excel {
            let _ = application.put("EnableEvents", false.into());
            let _ = application.put("AskToUpdateLinks", false.into());
        }
        Ok(instance)
    }

    /// Runs `job`. In an Office the user runs, Vela's settings apply only during the job.
    fn run<T>(&self, job: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        if self.started {
            return job();
        }
        let mut previous = Vec::new();
        for (name, value) in job_settings(self.app) {
            let Ok(old) = self.application.get(name) else {
                break;
            };
            if self.application.put(name, value).is_err() {
                break;
            }
            previous.push((name, old));
        }
        let result = match previous.len() {
            2 => job(),
            _ => Err("Failed to set up Office".to_string()),
        };
        for (name, old) in previous {
            let _ = self.application.put(name, old);
        }
        result
    }

    fn is_alive(&self) -> bool {
        self.application.get("Name").is_ok()
    }

    /// Quits Office if Vela started it and no file of the user is open in it.
    fn quit(self, shared: &Shared) {
        let open_files = self
            .application
            .object(self.app.files(), Vec::new())
            .and_then(|files| files.get("Count"))
            .and_then(|count| i32::try_from(&count).map_err(|error| error.to_string()));
        let quit = match (self.started, open_files) {
            (true, Ok(0)) => self.application.call(
                "Quit",
                match self.app {
                    // wdDoNotSaveChanges
                    OfficeApp::Word => vec![0.into()],
                    _ => Vec::new(),
                },
            ),
            _ => Err("Office stays open".to_string()),
        };
        drop(self);
        // Taken only now, so that a hung Quit can still be ended.
        // Excel sometimes stays after Quit while Word quits at the same time.
        if let (Ok(_), Some(process)) = (quit, lock(&shared.process).take()) {
            if !pump_wait(&process, QUIT_TIMEOUT) {
                let _ = unsafe { TerminateProcess(process.0, 1) };
            }
        }
        lock(&shared.process).take();
    }
}

/// No dialogs and no macros for the files Vela opens.
fn job_settings(app: OfficeApp) -> [(&'static str, VARIANT); 2] {
    let alerts_off = match app {
        // wdAlertsNone, ppAlertsNone
        OfficeApp::Word => 0.into(),
        OfficeApp::Excel => false.into(),
        OfficeApp::PowerPoint => 1.into(),
    };
    // msoAutomationSecurityForceDisable
    [
        ("DisplayAlerts", alerts_off),
        ("AutomationSecurity", 3.into()),
    ]
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

// ---- Rendering ---------------------------------------------------------------------------

fn temporary_file(extension: &str) -> Result<PathBuf, String> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let directory = temporary_directory();
    std::fs::create_dir_all(&directory)
        .map_err(|error| format!("Failed to create the Office preview folder: {error}"))?;
    Ok(directory.join(format!(
        "{}.{extension}",
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )))
}

fn temporary_directory() -> PathBuf {
    std::env::temp_dir().join(format!("vela-office-previews-{}", std::process::id()))
}

/// The size of a slide of `width` × `height` that fits in `max_dimension`, at least 1 × 1.
fn fit(width: f64, height: f64, max_dimension: u32) -> (u32, u32) {
    let longest = width.max(height);
    if !longest.is_finite() || longest <= 0.0 {
        return (max_dimension, max_dimension);
    }
    let scale = f64::from(max_dimension) / longest;
    let side = |length: f64| ((length * scale).round() as u32).clamp(1, max_dimension);
    (side(width), side(height))
}

fn export_word(application: &Object, path: &Path, pdf: &Path) -> Result<(), String> {
    let document = application.object("Documents", Vec::new())?.object(
        "Open",
        vec![
            path_argument(path),
            false.into(), // ConfirmConversions
            true.into(),  // ReadOnly
            false.into(), // AddToRecentFiles
            PASSWORD.into(),
            missing(),    // PasswordTemplate
            false.into(), // Revert
            PASSWORD.into(),
            missing(),    // WritePasswordTemplate
            missing(),    // Format
            missing(),    // Encoding
            false.into(), // Visible
            false.into(), // OpenAndRepair
            missing(),    // DocumentDirection
            true.into(),  // NoEncodingDialog
        ],
    )?;
    let exported = document.call(
        "ExportAsFixedFormat",
        vec![
            path_argument(pdf),
            17.into(),    // wdExportFormatPDF
            false.into(), // OpenAfterExport
            1.into(),     // wdExportOptimizeForOnScreen
            3.into(),     // wdExportFromTo
            1.into(),
            1.into(),
            0.into(),     // wdExportDocumentContent
            false.into(), // IncludeDocProps
            true.into(),  // KeepIRM
            0.into(),     // wdExportCreateNoBookmarks
            false.into(), // DocStructureTags
        ],
    );
    let _ = document.call("Close", vec![0.into()]);
    exported.map(drop)
}

fn export_excel(application: &Object, path: &Path, pdf: &Path) -> Result<(), String> {
    let workbook = application.object("Workbooks", Vec::new())?.object(
        "Open",
        vec![
            path_argument(path),
            0.into(),    // UpdateLinks
            true.into(), // ReadOnly
            missing(),   // Format
            PASSWORD.into(),
            PASSWORD.into(), // WriteResPassword
            true.into(),     // IgnoreReadOnlyRecommended
            missing(),       // Origin
            missing(),       // Delimiter
            false.into(),    // Editable
            false.into(),    // Notify
            missing(),       // Converter
            false.into(),    // AddToMru
        ],
    )?;
    let exported = workbook
        .object("ActiveSheet", Vec::new())
        .and_then(|sheet| {
            sheet.call(
                "ExportAsFixedFormat",
                vec![
                    0.into(), // xlTypePDF
                    path_argument(pdf),
                    1.into(),     // xlQualityMinimum
                    false.into(), // IncludeDocProperties
                    false.into(), // IgnorePrintAreas
                    1.into(),
                    1.into(),
                    false.into(), // OpenAfterPublish
                ],
            )
        });
    let _ = workbook.call("Close", vec![false.into()]);
    exported.map(drop)
}

fn export_slide(
    application: &Object,
    path: &Path,
    png: &Path,
    max_dimension: u32,
) -> Result<(), String> {
    // msoTrue is -1: read only, untitled, and no window.
    let presentation = application.object("Presentations", Vec::new())?.object(
        "Open",
        vec![path_argument(path), (-1).into(), (-1).into(), 0.into()],
    )?;
    let exported = (|| {
        let setup = presentation.object("PageSetup", Vec::new())?;
        let length = |name| {
            setup
                .get(name)
                .and_then(|value| f64::try_from(&value).map_err(|error| error.to_string()))
        };
        let (width, height) = fit(length("SlideWidth")?, length("SlideHeight")?, max_dimension);
        presentation
            .object("Slides", Vec::new())?
            .object("Item", vec![1.into()])?
            .call(
                "Export",
                vec![
                    path_argument(png),
                    "PNG".into(),
                    width.into(),
                    height.into(),
                ],
            )
    })();
    let _ = presentation.call("Close", Vec::new());
    exported.map(drop)
}

fn render(instance: &Instance, path: &Path, max_dimension: u32) -> Result<DynamicImage, String> {
    let (extension, output) = match instance.app {
        OfficeApp::PowerPoint => ("png", temporary_file("png")?),
        _ => ("pdf", temporary_file("pdf")?),
    };
    let application = &instance.application;
    let exported = instance.run(|| match instance.app {
        OfficeApp::Word => export_word(application, path, &output),
        OfficeApp::Excel => export_excel(application, path, &output),
        OfficeApp::PowerPoint => export_slide(application, path, &output, max_dimension),
    });
    let picture = exported.and_then(|()| match extension {
        "pdf" => crate::windows_pdf_thumbnail::render_first_page(&output, max_dimension),
        _ => image::open(&output).map_err(|error| format!("Slide picture: {error}")),
    });
    let _ = std::fs::remove_file(&output);
    picture
}

// ---- One thread per Office app -----------------------------------------------------------

enum Message {
    Render {
        path: PathBuf,
        max_dimension: u32,
        reply: Sender<Result<DynamicImage, String>>,
    },
    Quit(Sender<()>),
}

/// Where jobs go to an Office thread. The event wakes the thread, which waits in the COM
/// modal loop so that window messages sent to it keep flowing (Excel waits for them when it
/// quits, other apps when they broadcast).
struct Mailbox {
    sender: Sender<Message>,
    wake: Arc<Handle>,
}

impl Mailbox {
    fn send(&self, message: Message) -> Result<(), String> {
        self.sender
            .send(message)
            .map_err(|_| "Office preview stopped".to_string())?;
        let _ = unsafe { SetEvent(self.wake.0) };
        Ok(())
    }
}

/// Waits until `handle` is signaled, at most `timeout`, keeping window messages flowing.
fn pump_wait(handle: &Handle, timeout: Duration) -> bool {
    let milliseconds = u32::try_from(timeout.as_millis()).unwrap_or(INFINITE - 1);
    unsafe { CoWaitForMultipleHandles(0, milliseconds, &[handle.0]) }.is_ok()
}

fn next_message(
    receiver: &Receiver<Message>,
    wake: &Handle,
    timeout: Option<Duration>,
) -> Result<Message, RecvTimeoutError> {
    let deadline = timeout.map(|timeout| Instant::now() + timeout);
    loop {
        match receiver.try_recv() {
            Ok(message) => return Ok(message),
            Err(TryRecvError::Disconnected) => return Err(RecvTimeoutError::Disconnected),
            Err(TryRecvError::Empty) => {}
        }
        match deadline {
            None => {
                let _ = unsafe { CoWaitForMultipleHandles(0, INFINITE, &[wake.0]) };
            }
            Some(deadline) => {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(RecvTimeoutError::Timeout);
                }
                let _ = pump_wait(wake, left);
            }
        }
    }
}

struct Shared {
    mailbox: Mutex<Option<Mailbox>>,
    /// When the step that runs now started, and how long it may take.
    busy: Mutex<Option<(Instant, Duration)>>,
    /// The Office process Vela started, while it runs.
    process: Mutex<Option<Handle>>,
    broken: AtomicBool,
}

impl Shared {
    const fn new() -> Self {
        Self {
            mailbox: Mutex::new(None),
            busy: Mutex::new(None),
            process: Mutex::new(None),
            broken: AtomicBool::new(false),
        }
    }

    fn set_busy(&self, limit: Option<Duration>) {
        *lock(&self.busy) = limit.map(|limit| (Instant::now(), limit));
    }
}

static OFFICE: [Shared; 3] = [Shared::new(), Shared::new(), Shared::new()];

struct Apartment;

impl Apartment {
    fn enter() -> Option<Self> {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
            .is_ok()
            .then_some(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn run(app: OfficeApp, receiver: Receiver<Message>, wake: Arc<Handle>) {
    let shared = &OFFICE[app.index()];
    let _apartment = Apartment::enter();
    let mut instance: Option<Instance> = None;

    loop {
        let idle = instance.as_ref().map(|_| IDLE_TIMEOUT);
        let message = next_message(&receiver, &wake, idle);
        match message {
            Ok(Message::Render {
                path,
                max_dimension,
                reply,
            }) => {
                let running = match instance.take() {
                    Some(running) => Ok(running),
                    None => {
                        shared.set_busy(Some(START_TIMEOUT));
                        Instance::start(app, shared)
                    }
                };
                shared.set_busy(Some(JOB_TIMEOUT));
                let result = running.and_then(|running| {
                    let picture = render(&running, &path, max_dimension);
                    // A failed file leaves Office running; a killed or crashed Office does not.
                    if picture.is_ok() || running.is_alive() {
                        instance = Some(running);
                    } else {
                        lock(&shared.process).take();
                    }
                    picture
                });
                shared.set_busy(None);
                let _ = reply.send(result);
            }
            Ok(Message::Quit(done)) => {
                if let Some(running) = instance.take() {
                    running.quit(shared);
                }
                let _ = done.send(());
            }
            Err(RecvTimeoutError::Timeout) => {
                if let Some(running) = instance.take() {
                    running.quit(shared);
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

/// Sends `message` to the thread of `app`, which starts on the first message.
fn send(app: OfficeApp, message: Message) -> Result<(), String> {
    let mut slot = lock(&OFFICE[app.index()].mailbox);
    if slot.is_none() {
        let wake = unsafe { CreateEventW(None, false, false, PCWSTR::null()) }
            .map(|event| Arc::new(Handle(event)))
            .map_err(|error| format!("Failed to start the Office preview: {error}"))?;
        let (sender, receiver) = mpsc::channel();
        let thread_wake = wake.clone();
        thread::Builder::new()
            .name(format!("office-{app:?}").to_ascii_lowercase())
            .spawn(move || run(app, receiver, thread_wake))
            .map_err(|error| format!("Failed to start the Office preview: {error}"))?;
        *slot = Some(Mailbox { sender, wake });
    }
    slot.as_ref()
        .map_or(Ok(()), |mailbox| mailbox.send(message))
}

#[derive(Debug, PartialEq, Eq)]
enum Waiting {
    Wait,
    /// End the Office process Vela started.
    Kill,
    /// Office hangs and is not Vela's to end.
    GiveUp,
}

/// What to do while a step has run for `busy` = (time, limit).
fn waiting(busy: Option<(Duration, Duration)>, can_kill: bool) -> Waiting {
    match busy {
        Some((time, limit)) if time > limit && can_kill => Waiting::Kill,
        Some((time, limit)) if time > limit * 2 => Waiting::GiveUp,
        _ => Waiting::Wait,
    }
}

/// Page 1 or slide 1 of an Office file, at most `max_dimension` on its longer side.
pub fn render_first_page(path: &Path, max_dimension: u32) -> Result<DynamicImage, String> {
    let app = app_for(path).ok_or("Not an Office file")?;
    let shared = &OFFICE[app.index()];
    if shared.broken.load(Ordering::SeqCst) {
        return Err("Office does not answer".to_string());
    }
    let (reply, result) = mpsc::channel();
    send(
        app,
        Message::Render {
            path: path.to_path_buf(),
            max_dimension,
            reply,
        },
    )?;

    // Jobs wait for the ones before them; only the job that runs is timed.
    loop {
        match result.recv_timeout(POLL_INTERVAL) {
            Ok(result) => return result,
            Err(RecvTimeoutError::Disconnected) => return Err("Office preview stopped".to_string()),
            Err(RecvTimeoutError::Timeout) => {}
        }
        let busy = lock(&shared.busy).map(|(since, limit)| (since.elapsed(), limit));
        let mut process = lock(&shared.process);
        match waiting(busy, process.is_some()) {
            Waiting::Wait => {}
            Waiting::Kill => {
                if let Some(process) = process.take() {
                    log::warn!(
                        "Office preview of {} hung; ending {}",
                        path.display(),
                        app.executable()
                    );
                    let _ = unsafe { TerminateProcess(process.0, 1) };
                }
            }
            Waiting::GiveUp => {
                shared.broken.store(true, Ordering::SeqCst);
                return Err("Office does not answer".to_string());
            }
        }
    }
}

/// Quits the Office instances Vela started. Called when Vela exits.
pub fn shutdown() {
    let replies: Vec<_> = APPS
        .iter()
        .filter_map(|app| {
            let mailbox = lock(&OFFICE[app.index()].mailbox).take()?;
            let (done, reply) = mpsc::channel();
            mailbox.send(Message::Quit(done)).ok()?;
            Some((app, reply))
        })
        .collect();
    let deadline = Instant::now() + SHUTDOWN_TIMEOUT;
    for (app, reply) in replies {
        let left = deadline.saturating_duration_since(Instant::now());
        if reply.recv_timeout(left).is_err() {
            // Busy with a hung file: end the instance Vela started.
            if let Some(process) = lock(&OFFICE[app.index()].process).take() {
                let _ = unsafe { TerminateProcess(process.0, 1) };
            }
        }
    }
    let _ = std::fs::remove_dir_all(temporary_directory());
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::CLSCTX_INPROC_SERVER;

    #[test]
    fn office_files_go_to_their_app() {
        assert_eq!(
            app_for(Path::new("C:/a/Bericht.DOCX")),
            Some(OfficeApp::Word)
        );
        assert_eq!(app_for(Path::new("a.rtf")), Some(OfficeApp::Word));
        assert_eq!(app_for(Path::new("a.xls")), Some(OfficeApp::Excel));
        assert_eq!(app_for(Path::new("a.ppsx")), Some(OfficeApp::PowerPoint));
        assert_eq!(app_for(Path::new("a.csv")), None);
        assert_eq!(app_for(Path::new("a.pdf")), None);
        assert_eq!(app_for(Path::new("docx")), None);
    }

    #[test]
    fn a_left_out_argument_is_param_not_found() {
        let value = missing();
        assert_eq!(variant_type(&value), VT_ERROR.0);
        assert_eq!(
            unsafe { value.as_raw().Anonymous.Anonymous.Anonymous.scode },
            DISP_E_PARAMNOTFOUND.0
        );
    }

    #[test]
    fn paths_get_backslashes() {
        let value = path_argument(Path::new("C:/a b/ä.docx"));
        assert_eq!(
            BSTR::try_from(&value).unwrap().to_string(),
            "C:\\a b\\ä.docx"
        );
    }

    #[test]
    fn slides_fit_the_size() {
        assert_eq!(fit(960.0, 540.0, 384), (384, 216));
        assert_eq!(fit(0.0, 0.0, 384), (384, 384));
    }

    #[test]
    fn a_hung_job_is_ended_or_given_up() {
        let long = JOB_TIMEOUT + Duration::from_secs(1);
        assert_eq!(waiting(None, true), Waiting::Wait);
        assert_eq!(
            waiting(Some((Duration::from_secs(1), JOB_TIMEOUT)), true),
            Waiting::Wait
        );
        assert_eq!(waiting(Some((long, JOB_TIMEOUT)), true), Waiting::Kill);
        // Starting Office may take longer than a job.
        assert_eq!(waiting(Some((long, START_TIMEOUT)), true), Waiting::Wait);
        // Not Vela's Office: wait longer, then stop asking it.
        assert_eq!(waiting(Some((long, JOB_TIMEOUT)), false), Waiting::Wait);
        assert_eq!(
            waiting(Some((JOB_TIMEOUT * 3, JOB_TIMEOUT)), false),
            Waiting::GiveUp
        );
    }

    /// The dispatch helper against a COM object that every Windows has.
    #[test]
    fn calls_methods_and_properties_by_name() {
        let _apartment = Apartment::enter();
        let Ok(class) = (unsafe { CLSIDFromProgID(&HSTRING::from("Scripting.Dictionary")) }) else {
            return;
        };
        let dictionary =
            Object(unsafe { CoCreateInstance(&class, None, CLSCTX_INPROC_SERVER) }.unwrap());
        dictionary.call("Add", vec!["a".into(), 7.into()]).unwrap();
        dictionary
            .call("Add", vec!["b".into(), "x".into()])
            .unwrap();
        dictionary.put("Item", 9.into()).unwrap_err();
        assert_eq!(i32::try_from(&dictionary.get("Count").unwrap()).unwrap(), 2);
        assert_eq!(
            i32::try_from(&dictionary.call("Item", vec!["a".into()]).unwrap()).unwrap(),
            7
        );
        assert!(!bool::try_from(&dictionary.call("Exists", vec!["c".into()]).unwrap()).unwrap());
        assert!(dictionary.call("Add", vec!["a".into(), 1.into()]).is_err());
        assert!(dictionary.call("NoSuchMethod", Vec::new()).is_err());
        assert!(dictionary.object("Count", Vec::new()).is_err());
    }

    /// Renders the Office files in the folder `VELA_OFFICE_SAMPLES` with the installed Office:
    /// `cargo test --lib office_samples -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn office_samples() {
        let folder = std::env::var("VELA_OFFICE_SAMPLES").expect("VELA_OFFICE_SAMPLES");
        let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| app_for(path).is_some())
            .collect();
        files.sort();
        for round in ["first", "again"] {
            for file in &files {
                let started = Instant::now();
                let page = render_first_page(file, 384);
                println!(
                    "{round} {}: {:?} in {} ms",
                    file.file_name().unwrap().to_string_lossy(),
                    page.as_ref().map(|page| (page.width(), page.height())),
                    started.elapsed().as_millis()
                );
                let page = page.unwrap();
                assert_eq!(page.width().max(page.height()), 384);
                if round == "first" {
                    let out = std::env::temp_dir().join(format!(
                        "vela-office-sample-{}.png",
                        file.file_stem().unwrap().to_string_lossy()
                    ));
                    page.save(&out).unwrap();
                    println!("  saved {}", out.display());
                }
            }
        }
        let started = Instant::now();
        shutdown();
        println!("shutdown in {} ms", started.elapsed().as_millis());
    }
}
