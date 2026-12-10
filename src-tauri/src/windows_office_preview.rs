// SPDX-License-Identifier: GPL-3.0-or-later

//! Page 1 of Word and Excel files and slide 1 of PowerPoint files, drawn by the Microsoft
//! Office installed on the machine, for files that store no preview picture. Each Office app
//! runs as one hidden instance that Vela starts itself, on its own thread, reused for every file
//! and quit after five minutes without work. Word and Excel export page 1 to a PDF that the PDF
//! engine of Windows renders; PowerPoint exports slide 1 as a PNG.
//!
//! The user's Office work is never touched: Vela uses only an Office process it started itself
//! and that holds no file of the user, and ends or quits nothing else.

use std::{
    collections::VecDeque,
    ffi::OsString,
    io::Read,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        mpsc::{self, RecvTimeoutError, Sender},
        Arc, Mutex, OnceLock,
    },
    thread,
    time::{Duration, Instant},
};

use image::DynamicImage;
use windows::{
    core::{w, Interface, BSTR, GUID, HSTRING, PCWSTR, VARIANT},
    Win32::{
        Foundation::{CloseHandle, DISP_E_PARAMNOTFOUND, FILETIME, HANDLE, HWND, STILL_ACTIVE},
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
            SystemInformation::GetSystemTimeAsFileTime,
            Threading::{
                CreateEventW, GetExitCodeProcess, GetProcessTimes, OpenProcess, SetEvent,
                TerminateProcess, INFINITE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
                PROCESS_TERMINATE,
            },
            Variant::{VT_DISPATCH, VT_ERROR},
        },
        UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId},
    },
};

/// A job that runs longer is stuck (hidden dialog, broken file): Vela ends its Office process.
/// Starting Office has its own, longer limit.
const JOB_TIMEOUT: Duration = Duration::from_secs(20);
const START_TIMEOUT: Duration = Duration::from_secs(45);
const IDLE_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// How long Office may take to exit after Quit; then Vela ends it. Vela's own exit waits at
/// most `SHUTDOWN_TIMEOUT` for all Office apps.
const QUIT_TIMEOUT: Duration = Duration::from_secs(5);
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(8);
const POLL_INTERVAL: Duration = Duration::from_millis(250);
/// After this many ended Office processes in a row the app is not used again this session.
const MAX_ENDED_IN_A_ROW: u32 = 2;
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

    /// The collection of open files.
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

/// Whether the Office app is installed and usable in this session.
fn is_usable(app: OfficeApp) -> bool {
    !STOPPED.load(Ordering::SeqCst)
        && !OFFICE[app.index()].broken.load(Ordering::SeqCst)
        && class_id(app).is_some()
}

/// Whether the Office app for the file is installed and usable in this session.
pub fn can_render(path: &Path) -> bool {
    app_for(path).is_some_and(is_usable)
}

/// The path with backslashes, which Office and alternate data streams need. Wide characters
/// keep names that are not valid Unicode.
fn windows_path(path: &Path) -> Vec<u16> {
    path.as_os_str()
        .encode_wide()
        .map(|unit| {
            if unit == u16::from(b'/') {
                u16::from(b'\\')
            } else {
                unit
            }
        })
        .collect()
}

fn zone_id(zone_identifier: &str) -> Option<u32> {
    zone_identifier
        .lines()
        .find_map(|line| line.trim().strip_prefix("ZoneId=")?.trim().parse().ok())
}

/// Files with the Mark of the Web from the internet or an untrusted zone (zone 3 or higher).
/// Office does not open them for a preview.
fn is_from_the_internet(path: &Path) -> bool {
    let mut stream = windows_path(path);
    stream.extend(":Zone.Identifier".encode_utf16());
    let Ok(file) = std::fs::File::open(PathBuf::from(OsString::from_wide(&stream))) else {
        return false;
    };
    let mut text = String::new();
    let _ = file.take(4096).read_to_string(&mut text);
    zone_id(&text).is_some_and(|zone| zone >= 3)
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

/// A path as a string argument, with `suffix` appended.
fn path_argument(path: &Path, suffix: &str) -> VARIANT {
    let mut wide = windows_path(path);
    wide.extend(suffix.encode_utf16());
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

// ---- Processes ---------------------------------------------------------------------------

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

fn filetime(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

fn open_process(id: u32) -> Option<Handle> {
    let access = PROCESS_TERMINATE | PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION;
    unsafe { OpenProcess(access, false, id) }.ok().map(Handle)
}

/// When the process started, in FILETIME units.
fn started_at(process: &Handle) -> Option<u64> {
    let (mut created, mut exited, mut kernel, mut user) = Default::default();
    unsafe { GetProcessTimes(process.0, &mut created, &mut exited, &mut kernel, &mut user) }
        .ok()
        .map(|()| filetime(created))
}

fn is_running(id: u32) -> bool {
    let Some(process) = open_process(id) else {
        return false;
    };
    let mut code = 0;
    unsafe { GetExitCodeProcess(process.0, &mut code) }.is_ok() && code == STILL_ACTIVE.0 as u32
}

fn window_process(window: HWND) -> Option<u32> {
    let mut id = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut id)) };
    (id != 0).then_some(id)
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

// ---- Vela's Office instance --------------------------------------------------------------

/// What to do with Vela's instance, from its open files and whether it shows a window.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    /// Hidden and empty: Vela may use it.
    Keep,
    /// The user works in it, or it does not answer: Vela lets it go without touching it.
    LetGo,
    /// Hidden with a file of Vela's that did not close: Vela ends the process.
    End,
}

fn verdict(state: Result<(i32, bool), String>) -> Verdict {
    match state {
        Ok((0, false)) => Verdict::Keep,
        Ok((_, false)) => Verdict::End,
        _ => Verdict::LetGo,
    }
}

/// An Office instance Vela started itself.
struct Instance {
    app: OfficeApp,
    application: Object,
}

impl Instance {
    fn start(app: OfficeApp, shared: &Shared) -> Result<Self, String> {
        let class = class_id(app).ok_or("Office is not installed")?;
        // PowerPoint runs once per user: a PowerPoint that runs is the user's and stays untouched.
        let powerpoint = "POWERPNT.EXE";
        if app == OfficeApp::PowerPoint && !process_ids(powerpoint).is_empty() {
            return Err("PowerPoint is open; Vela does not use it".to_string());
        }
        let before = filetime(unsafe { GetSystemTimeAsFileTime() });
        let dispatch: IDispatch = unsafe { CoCreateInstance(&class, None, CLSCTX_LOCAL_SERVER) }
            .map_err(|error| format!("Failed to start {}: {error}", app.prog_id()))?;
        let application = Object(dispatch);

        let id = match app {
            OfficeApp::Excel => application
                .get("Hwnd")
                .and_then(|hwnd| i32::try_from(&hwnd).map_err(|error| error.to_string()))
                .ok()
                .and_then(|hwnd| window_process(HWND(hwnd as isize as *mut _))),
            OfficeApp::Word => word_process(&application),
            OfficeApp::PowerPoint => match process_ids(powerpoint)[..] {
                [id] => Some(id),
                _ => None,
            },
        };
        // Started after Vela asked for it, so it is Vela's.
        let process = id
            .and_then(open_process)
            .filter(|process| started_at(process).is_some_and(|started| started >= before))
            .ok_or_else(|| format!("{} is not Vela's own", app.prog_id()))?;
        *lock(&shared.process) = Some(process);
        let instance = Self { app, application };

        let alerts_off: VARIANT = match app {
            // wdAlertsNone, ppAlertsNone
            OfficeApp::Word => 0.into(),
            OfficeApp::Excel => false.into(),
            OfficeApp::PowerPoint => 1.into(),
        };
        let application = &instance.application;
        // No dialogs, and no macros: msoAutomationSecurityForceDisable also turns off
        // Excel 4.0 macros.
        let required = application
            .put("DisplayAlerts", alerts_off)
            .and_then(|()| application.put("AutomationSecurity", 3.into()));
        if let Err(error) = required {
            instance.quit(shared);
            return Err(error);
        }
        // msoFeatureInstallNone: no install prompts.
        let _ = application.put("FeatureInstall", 0.into());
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

    /// Open files and whether the app shows a window.
    fn state(&self) -> Result<(i32, bool), String> {
        let count = self
            .application
            .object(self.app.files(), Vec::new())?
            .get("Count")?;
        let visible = self.application.get("Visible")?;
        Ok((
            i32::try_from(&count).map_err(|error| error.to_string())?,
            bool::try_from(&visible).map_err(|error| error.to_string())?,
        ))
    }

    /// Keeps the instance if it is still Vela's alone; otherwise lets it go or ends it.
    fn check(self, shared: &Shared) -> Option<Self> {
        match verdict(self.state()) {
            Verdict::Keep => Some(self),
            Verdict::LetGo => {
                lock(&shared.process).take();
                None
            }
            Verdict::End => {
                shared.end_process();
                None
            }
        }
    }

    /// Quits Office when it is still Vela's alone.
    fn quit(self, shared: &Shared) {
        let Some(instance) = self.check(shared) else {
            return;
        };
        let arguments = match instance.app {
            // wdDoNotSaveChanges
            OfficeApp::Word => vec![0.into()],
            _ => Vec::new(),
        };
        let quit = instance.application.call("Quit", arguments);
        drop(instance);
        // Taken only now, so that a hung Quit can still be ended. Excel sometimes stays after
        // Quit while Word quits at the same time.
        let process = lock(&shared.process).take();
        if let Some(process) = process {
            if quit.is_err() || !pump_wait(&process, QUIT_TIMEOUT) {
                let _ = unsafe { TerminateProcess(process.0, 1) };
            }
        }
    }
}

/// Word has no window handle property: its main window is found by a caption only Vela uses.
fn word_process(application: &Object) -> Option<u32> {
    static STARTS: AtomicU64 = AtomicU64::new(0);
    let caption = format!(
        "vela-office-preview-{}-{}",
        std::process::id(),
        STARTS.fetch_add(1, Ordering::Relaxed)
    );
    let old = application.get("Caption").ok()?;
    application.put("Caption", caption.as_str().into()).ok()?;
    let id = unsafe { FindWindowW(w!("OpusApp"), &HSTRING::from(caption)) }
        .ok()
        .and_then(window_process);
    let _ = application.put("Caption", old);
    id
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

// ---- Rendering ---------------------------------------------------------------------------

fn temporary_directory() -> PathBuf {
    std::env::temp_dir().join(format!("vela-office-previews-{}", std::process::id()))
}

/// Removes the folders of earlier Vela runs that did not get to clean up.
fn remove_stale_directories() {
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let stale = name
            .to_str()
            .and_then(|name| name.strip_prefix("vela-office-previews-"))
            .and_then(|id| id.parse::<u32>().ok())
            .is_some_and(|id| id != std::process::id() && !is_running(id));
        if stale {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

fn temporary_file(extension: &str) -> Result<PathBuf, String> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    static CLEANED: OnceLock<()> = OnceLock::new();
    CLEANED.get_or_init(remove_stale_directories);
    let directory = temporary_directory();
    std::fs::create_dir_all(&directory)
        .map_err(|error| format!("Failed to create the Office preview folder: {error}"))?;
    Ok(directory.join(format!(
        "{}.{extension}",
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )))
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
            path_argument(path, ""),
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
            path_argument(pdf, ""),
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
    // A document that does not close ends the process (see `Instance::check`).
    let _ = document.call("Close", vec![0.into()]);
    exported.map(drop)
}

fn export_excel(application: &Object, path: &Path, pdf: &Path) -> Result<(), String> {
    let workbook = application.object("Workbooks", Vec::new())?.object(
        "Open",
        vec![
            path_argument(path, ""),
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
                    path_argument(pdf, ""),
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
    // msoTrue is -1: read only, untitled, and no window. The password after the name makes an
    // encrypted presentation fail instead of asking.
    let presentation = application.object("Presentations", Vec::new())?.object(
        "Open",
        vec![
            path_argument(path, &format!("::{PASSWORD}::")),
            (-1).into(),
            (-1).into(),
            0.into(),
        ],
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
                    path_argument(png, ""),
                    "PNG".into(),
                    width.into(),
                    height.into(),
                ],
            )
    })();
    let _ = presentation.call("Close", Vec::new());
    exported.map(drop)
}

/// Exports an empty file once and renders it: this loads the PDF export, which the first
/// real preview would otherwise wait for (about 2 s in Word).
fn prime(instance: &Instance) -> Result<(), String> {
    let application = &instance.application;
    let pdf = temporary_file("pdf")?;
    let exported = match instance.app {
        OfficeApp::Word => {
            let document = application
                .object("Documents", Vec::new())?
                .object("Add", vec![missing(), missing(), missing(), false.into()])?;
            let exported = document.call(
                "ExportAsFixedFormat",
                vec![path_argument(&pdf, ""), 17.into()],
            );
            let _ = document.call("Close", vec![0.into()]);
            exported
        }
        OfficeApp::Excel => {
            let workbook = application
                .object("Workbooks", Vec::new())?
                .object("Add", Vec::new())?;
            // An empty sheet has nothing to export.
            let exported = workbook
                .object("ActiveSheet", Vec::new())
                .and_then(|sheet| {
                    sheet
                        .object("Range", vec!["A1".into()])?
                        .put("Value2", 1.into())?;
                    sheet.call(
                        "ExportAsFixedFormat",
                        vec![0.into(), path_argument(&pdf, "")],
                    )
                });
            let _ = workbook.call("Close", vec![false.into()]);
            exported
        }
        // PowerPoint is quick from the first slide on.
        OfficeApp::PowerPoint => return Ok(()),
    };
    let rendered = exported.and_then(|_| crate::windows_pdf_thumbnail::render_first_page(&pdf, 64));
    let _ = std::fs::remove_file(&pdf);
    rendered.map(drop)
}

fn render(instance: &Instance, path: &Path, max_dimension: u32) -> Result<DynamicImage, String> {
    let (extension, output) = match instance.app {
        OfficeApp::PowerPoint => ("png", temporary_file("png")?),
        _ => ("pdf", temporary_file("pdf")?),
    };
    let application = &instance.application;
    let exported = match instance.app {
        OfficeApp::Word => export_word(application, path, &output),
        OfficeApp::Excel => export_excel(application, path, &output),
        OfficeApp::PowerPoint => export_slide(application, path, &output, max_dimension),
    };
    let picture = exported.and_then(|()| match extension {
        "pdf" => crate::windows_pdf_thumbnail::render_first_page(&output, max_dimension),
        _ => image::open(&output).map_err(|error| format!("Slide picture: {error}")),
    });
    let _ = std::fs::remove_file(&output);
    picture
}

// ---- One thread per Office app -----------------------------------------------------------

type Reply = Sender<Result<Option<DynamicImage>, String>>;

enum Message {
    Render {
        path: PathBuf,
        max_dimension: u32,
        /// When this file exists, another request already made the preview.
        done_if: PathBuf,
        reply: Reply,
    },
    /// Start Office without a file, so that the first preview does not wait for it.
    Start,
    Quit(Sender<()>),
}

/// Jobs for an Office thread. The event wakes the thread, which waits in the COM modal loop so
/// that window messages sent to it keep flowing (Excel waits for them when it quits, other apps
/// when they broadcast).
struct Queue {
    messages: VecDeque<Message>,
    wake: Option<Arc<Handle>>,
}

struct Shared {
    queue: Mutex<Queue>,
    /// When the step that runs now started, and how long it may take.
    busy: Mutex<Option<(Instant, Duration)>>,
    /// The Office process Vela started, while Vela uses it.
    process: Mutex<Option<Handle>>,
    ended_in_a_row: AtomicU32,
    broken: AtomicBool,
}

impl Shared {
    const fn new() -> Self {
        Self {
            queue: Mutex::new(Queue {
                messages: VecDeque::new(),
                wake: None,
            }),
            busy: Mutex::new(None),
            process: Mutex::new(None),
            ended_in_a_row: AtomicU32::new(0),
            broken: AtomicBool::new(false),
        }
    }

    fn set_busy(&self, limit: Option<Duration>) {
        *lock(&self.busy) = limit.map(|limit| (Instant::now(), limit));
    }

    /// Ends Vela's Office process. The app is not used again after too many in a row.
    fn end_process(&self) {
        if let Some(process) = lock(&self.process).take() {
            let _ = unsafe { TerminateProcess(process.0, 1) };
            if self.ended_in_a_row.fetch_add(1, Ordering::SeqCst) + 1 >= MAX_ENDED_IN_A_ROW {
                self.broken.store(true, Ordering::SeqCst);
            }
        }
    }
}

static OFFICE: [Shared; 3] = [Shared::new(), Shared::new(), Shared::new()];
/// Set when Vela exits: no Office starts any more.
static STOPPED: AtomicBool = AtomicBool::new(false);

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

/// Waits until `handle` is signaled, at most `timeout`, keeping window messages flowing.
fn pump_wait(handle: &Handle, timeout: Duration) -> bool {
    let milliseconds = u32::try_from(timeout.as_millis()).unwrap_or(INFINITE - 1);
    unsafe { CoWaitForMultipleHandles(0, milliseconds, &[handle.0]) }.is_ok()
}

/// The next message, or `None` once `timeout` has passed without one.
fn next_message(shared: &Shared, wake: &Handle, timeout: Option<Duration>) -> Option<Message> {
    let deadline = timeout.map(|timeout| Instant::now() + timeout);
    loop {
        if let Some(message) = lock(&shared.queue).messages.pop_front() {
            return Some(message);
        }
        let left = match deadline {
            None => Duration::from_millis(u64::from(INFINITE - 1)),
            Some(deadline) => deadline.saturating_duration_since(Instant::now()),
        };
        if left.is_zero() {
            return None;
        }
        let _ = pump_wait(wake, left);
    }
}

/// One file: checks that Vela's instance is still Vela's alone, starts one when needed, and
/// renders.
fn job(
    app: OfficeApp,
    shared: &Shared,
    instance: &mut Option<Instance>,
    path: &Path,
    max_dimension: u32,
) -> Result<DynamicImage, String> {
    let running = match instance.take().and_then(|running| running.check(shared)) {
        Some(running) => running,
        None => {
            shared.set_busy(Some(START_TIMEOUT));
            Instance::start(app, shared)?
        }
    };
    shared.set_busy(Some(JOB_TIMEOUT));
    let picture = render(&running, path, max_dimension);
    *instance = running.check(shared);
    if picture.is_ok() && instance.is_some() {
        shared.ended_in_a_row.store(0, Ordering::SeqCst);
    }
    picture
}

fn run(app: OfficeApp, wake: Arc<Handle>) {
    let shared = &OFFICE[app.index()];
    let _apartment = Apartment::enter();
    let mut instance: Option<Instance> = None;

    loop {
        let idle = instance.as_ref().map(|_| IDLE_TIMEOUT);
        match next_message(shared, &wake, idle) {
            None => {
                if let Some(running) = instance.take() {
                    shared.set_busy(Some(JOB_TIMEOUT));
                    running.quit(shared);
                    shared.set_busy(None);
                }
            }
            Some(Message::Render {
                path,
                max_dimension,
                done_if,
                reply,
            }) => {
                let result = if STOPPED.load(Ordering::SeqCst) {
                    Err("Vela is closing".to_string())
                } else if done_if.exists() {
                    Ok(None)
                } else {
                    let result = job(app, shared, &mut instance, &path, max_dimension);
                    shared.set_busy(None);
                    result.map(Some)
                };
                let _ = reply.send(result);
            }
            Some(Message::Start) => {
                if instance.is_none() && !STOPPED.load(Ordering::SeqCst) {
                    shared.set_busy(Some(START_TIMEOUT));
                    match Instance::start(app, shared) {
                        Ok(started) => {
                            if let Err(error) = prime(&started) {
                                log::info!("Office warm-up: {error}");
                            }
                            instance = started.check(shared);
                        }
                        Err(error) => log::info!("Office warm-up: {error}"),
                    }
                    shared.set_busy(None);
                }
            }
            Some(Message::Quit(done)) => {
                if let Some(running) = instance.take() {
                    running.quit(shared);
                }
                let _ = done.send(());
                // Vela exits: what is still queued fails, and the thread ends.
                let rest = {
                    let mut queue = lock(&shared.queue);
                    queue.wake = None;
                    std::mem::take(&mut queue.messages)
                };
                for message in rest {
                    match message {
                        Message::Render { reply, .. } => {
                            let _ = reply.send(Err("Vela is closing".to_string()));
                        }
                        Message::Quit(done) => {
                            let _ = done.send(());
                        }
                        Message::Start => {}
                    }
                }
                return;
            }
        }
    }
}

/// Queues `message` for the thread of `app`, which starts on the first message. `first` puts
/// it ahead of the queue.
fn send(app: OfficeApp, message: Message, first: bool) -> Result<(), String> {
    let mut queue = lock(&OFFICE[app.index()].queue);
    let wake = match &queue.wake {
        Some(wake) => wake.clone(),
        None => {
            let wake = unsafe { CreateEventW(None, false, false, PCWSTR::null()) }
                .map(|event| Arc::new(Handle(event)))
                .map_err(|error| format!("Failed to start the Office preview: {error}"))?;
            let thread_wake = wake.clone();
            thread::Builder::new()
                .name(format!("office-{app:?}").to_ascii_lowercase())
                .spawn(move || run(app, thread_wake))
                .map_err(|error| format!("Failed to start the Office preview: {error}"))?;
            queue.wake = Some(wake.clone());
            wake
        }
    };
    if first {
        queue.messages.push_front(message);
    } else {
        queue.messages.push_back(message);
    }
    let _ = unsafe { SetEvent(wake.0) };
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
enum Waiting {
    Wait,
    /// End the Office process Vela started.
    Kill,
    /// Office hangs and there is no process of Vela's to end.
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

/// Page 1 or slide 1 of an Office file, at most `max_dimension` on its longer side. `None`
/// when `done_if` appeared while the job waited (another request made the same preview).
/// `first` puts the job ahead of the files waiting for the same app.
pub fn render_first_page(
    path: &Path,
    max_dimension: u32,
    first: bool,
    done_if: &Path,
) -> Result<Option<DynamicImage>, String> {
    let app = app_for(path).ok_or("Not an Office file")?;
    if !can_render(path) {
        return Err("Office previews are not available".to_string());
    }
    if is_from_the_internet(path) {
        return Err("The file comes from the internet".to_string());
    }
    let shared = &OFFICE[app.index()];
    let (reply, result) = mpsc::channel();
    send(
        app,
        Message::Render {
            path: path.to_path_buf(),
            max_dimension,
            done_if: done_if.to_path_buf(),
            reply,
        },
        first,
    )?;

    // Jobs wait for the ones before them; only the step that runs is timed.
    loop {
        match result.recv_timeout(POLL_INTERVAL) {
            Ok(result) => return result,
            Err(RecvTimeoutError::Disconnected) => return Err("Office preview stopped".to_string()),
            Err(RecvTimeoutError::Timeout) => {}
        }
        let busy = lock(&shared.busy).map(|(since, limit)| (since.elapsed(), limit));
        let can_kill = lock(&shared.process).is_some();
        match waiting(busy, can_kill) {
            Waiting::Wait => {}
            Waiting::Kill => {
                log::warn!("Office preview of {} hung; ending Office", path.display());
                shared.end_process();
            }
            Waiting::GiveUp => {
                shared.broken.store(true, Ordering::SeqCst);
                return Err("Office does not answer".to_string());
            }
        }
    }
}

/// Starts the Office app in the background, without a file.
pub fn warm_up(app: OfficeApp) {
    if is_usable(app) {
        let _ = send(app, Message::Start, false);
    }
}

/// Quits the Office instances Vela started. Called when Vela exits.
pub fn shutdown() {
    STOPPED.store(true, Ordering::SeqCst);
    let replies: Vec<_> = APPS
        .iter()
        .filter_map(|&app| {
            let (done, reply) = mpsc::channel();
            let mut queue = lock(&OFFICE[app.index()].queue);
            let wake = queue.wake.clone()?;
            queue.messages.push_front(Message::Quit(done));
            let _ = unsafe { SetEvent(wake.0) };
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
        let value = path_argument(Path::new("C:/a b/ä.pptx"), "::vela::");
        assert_eq!(
            BSTR::try_from(&value).unwrap().to_string(),
            "C:\\a b\\ä.pptx::vela::"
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
        // No process of Vela's to end: wait longer, then stop asking Office.
        assert_eq!(waiting(Some((long, JOB_TIMEOUT)), false), Waiting::Wait);
        assert_eq!(
            waiting(Some((JOB_TIMEOUT * 3, JOB_TIMEOUT)), false),
            Waiting::GiveUp
        );
    }

    #[test]
    fn the_users_office_work_is_never_touched() {
        assert_eq!(verdict(Ok((0, false))), Verdict::Keep);
        // A window: the user works in it, even without files.
        assert_eq!(verdict(Ok((0, true))), Verdict::LetGo);
        assert_eq!(verdict(Ok((2, true))), Verdict::LetGo);
        assert_eq!(verdict(Err("busy".to_string())), Verdict::LetGo);
        // Hidden with a file: Vela's own file that did not close.
        assert_eq!(verdict(Ok((1, false))), Verdict::End);
    }

    #[test]
    fn office_is_given_up_after_two_ended_processes_in_a_row() {
        let shared = Shared::new();
        let mut process = || {
            let id = std::process::Command::new("ping")
                .args(["-n", "30", "127.0.0.1"])
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap()
                .id();
            *lock(&shared.process) = open_process(id);
        };
        process();
        shared.end_process();
        assert!(!shared.broken.load(Ordering::SeqCst));
        process();
        shared.end_process();
        assert!(shared.broken.load(Ordering::SeqCst));
    }

    #[test]
    fn internet_files_are_found_by_their_zone() {
        assert_eq!(zone_id("[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=x"), Some(3));
        assert_eq!(zone_id("[ZoneTransfer]\nZoneId=1"), Some(1));
        assert_eq!(zone_id("nothing"), None);

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("download.docx");
        std::fs::write(&path, b"x").unwrap();
        assert!(!is_from_the_internet(&path));
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        std::fs::write(&stream, "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
        let forward = path.to_string_lossy().replace('\\', "/");
        assert!(is_from_the_internet(Path::new(&forward)));
        std::fs::write(&stream, "[ZoneTransfer]\r\nZoneId=1\r\n").unwrap();
        assert!(!is_from_the_internet(&path));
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

    /// Renders the Office files in the folder `VELA_OFFICE_SAMPLES` with the installed Office.
    /// Files whose name contains "protected", or a text listed in `VELA_OFFICE_MUST_FAIL`
    /// (comma separated), must fail. Run on its own, because it ends with `shutdown`:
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
        let must_fail = std::env::var("VELA_OFFICE_MUST_FAIL").unwrap_or_default();
        let must_fail: Vec<&str> = must_fail
            .split(',')
            .filter(|text| !text.is_empty())
            .chain(["protected"])
            .collect();
        let never = Path::new("C:/vela-office-preview-never-exists.png");
        for round in ["first", "again"] {
            for file in &files {
                let started = Instant::now();
                let page = render_first_page(file, 384, false, never);
                let name = file.file_name().unwrap().to_string_lossy();
                println!(
                    "{round} {name}: {:?} in {} ms",
                    page.as_ref()
                        .map(|page| page.as_ref().map(|page| (page.width(), page.height()))),
                    started.elapsed().as_millis()
                );
                if must_fail.iter().any(|text| name.contains(text)) {
                    assert!(page.is_err());
                    continue;
                }
                let page = page.unwrap().unwrap();
                assert_eq!(page.width().max(page.height()), 384);
            }
        }
        let started = Instant::now();
        shutdown();
        println!("shutdown in {} ms", started.elapsed().as_millis());
    }
}
