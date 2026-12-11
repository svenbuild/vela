// SPDX-License-Identifier: GPL-3.0-or-later

//! Page 1 of Word and Excel files and slide 1 of PowerPoint files, drawn by the Microsoft
//! Office installed on the machine, for files that store no preview picture. Each Office app
//! runs as one hidden instance that Vela starts itself, on its own thread, reused for every file
//! and quit after five minutes without work. Word hands over page 1 as a metafile, which GDI
//! draws; Excel exports page 1 to a PDF that the PDF engine of Windows renders; PowerPoint
//! exports slide 1 as a PNG.
//!
//! The user's Office work is never touched: Vela uses only an Office process it started itself
//! and that holds no file of the user, and ends or quits nothing else. A watchdog thread times
//! every step that talks to Office.

use std::{
    cell::RefCell,
    collections::{BTreeSet, VecDeque},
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
        Foundation::{
            CloseHandle, BOOL, DISP_E_PARAMNOTFOUND, FILETIME, HANDLE, HWND, LPARAM, RECT,
            WAIT_OBJECT_0,
        },
        Graphics::Gdi::{
            CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteEnhMetaFile, DeleteObject,
            GetEnhMetaFileHeader, PatBlt, PlayEnhMetaFile, SelectObject, SetEnhMetaFileBits,
            BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, ENHMETAHEADER, WHITENESS,
        },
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
                CreateEventW, GetProcessId, GetProcessTimes, OpenProcess, SetEvent,
                TerminateProcess, WaitForSingleObject, INFINITE, PROCESS_QUERY_LIMITED_INFORMATION,
                PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
            },
            Variant::{VT_ARRAY, VT_DISPATCH, VT_ERROR, VT_UI1},
        },
        UI::WindowsAndMessaging::{
            EnumWindows, FindWindowW, GetClassNameW, GetWindowThreadProcessId, IsWindowVisible,
        },
    },
};
use winreg::{
    enums::{HKEY_CURRENT_USER, KEY_ALL_ACCESS, KEY_READ, KEY_SET_VALUE},
    RegKey,
};

/// A step that runs longer is stuck (hidden dialog, broken file): Vela ends its Office process.
/// A PDF export lays out the whole document first: a 2 MB requirements document took 8 to 13 s
/// on an idle laptop, so a busy one needs much more.
const JOB_TIMEOUT: Duration = Duration::from_secs(60);
const START_TIMEOUT: Duration = Duration::from_secs(45);
const IDLE_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// A caller never waits longer for a preview, also behind other files.
const WAIT_LIMIT: Duration = Duration::from_secs(3 * 60);
/// How long Office may take to exit after Quit; then Vela ends it. Vela's own exit waits at
/// most `SHUTDOWN_TIMEOUT` for all Office apps.
const QUIT_TIMEOUT: Duration = Duration::from_secs(5);
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(8);
const POLL_INTERVAL: Duration = Duration::from_millis(250);
/// After this many ended Office processes in a row the app pauses for `PAUSE`.
const MAX_ENDED_IN_A_ROW: u32 = 2;
const PAUSE: Duration = Duration::from_secs(2 * 60);
/// Larger files get no Office preview; a timeout on a file above `LARGE_FILE` does not count
/// toward giving Office up.
const MAX_FILE_SIZE: u64 = 50 * 1024 * 1024;
const LARGE_FILE: u64 = 10 * 1024 * 1024;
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

    /// The lanes of the app, each with its own thread and Office process. Word has two, so
    /// that two files draw at once; PowerPoint runs only once per user.
    fn lanes(self) -> &'static [usize] {
        match self {
            OfficeApp::Word => &[0, 3],
            OfficeApp::Excel => &[1],
            OfficeApp::PowerPoint => &[2],
        }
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

/// The Office app that draws the file, by its extension. Formats made for macros (docm, xlsm,
/// xlsb, pptm and their templates) are left out.
pub fn app_for(path: &Path) -> Option<OfficeApp> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "doc" | "docx" | "dot" | "dotx" | "rtf" | "odt" => Some(OfficeApp::Word),
        "xls" | "xlsx" | "xlt" | "xltx" | "ods" => Some(OfficeApp::Excel),
        "ppt" | "pptx" | "pps" | "ppsx" | "pot" | "potx" | "odp" => Some(OfficeApp::PowerPoint),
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
        && app.lanes().iter().any(|&lane| OFFICE[lane].is_in_service())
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

/// The bytes of a one-dimensional byte array.
fn variant_bytes(value: &VARIANT) -> Result<Vec<u8>, String> {
    if variant_type(value) != VT_ARRAY.0 | VT_UI1.0 {
        return Err("not a byte array".to_string());
    }
    unsafe {
        let array = value.as_raw().Anonymous.Anonymous.Anonymous.parray;
        if array.is_null() || (*array).cDims != 1 || (*array).pvData.is_null() {
            return Err("empty byte array".to_string());
        }
        let length = (*array).rgsabound[0].cElements as usize;
        Ok(std::slice::from_raw_parts((*array).pvData as *const u8, length).to_vec())
    }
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

fn has_exited(process: &Handle) -> bool {
    (unsafe { WaitForSingleObject(process.0, 0) }) == WAIT_OBJECT_0
}

fn is_running(id: u32) -> bool {
    open_process(id).is_some_and(|process| !has_exited(&process))
}

fn window_process(window: HWND) -> Option<u32> {
    let mut id = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut id)) };
    (id != 0).then_some(id)
}

/// Main windows of Word, Excel and PowerPoint: a document the user sees.
fn is_document_window(class: &str) -> bool {
    matches!(class, "OpusApp" | "XLMAIN" | "PPTFrameClass")
}

/// Whether the process shows a document window, read without asking the process. A dialog
/// of Vela's hidden instance is no document window.
fn shows_document(process_id: u32) -> bool {
    unsafe extern "system" fn visit(window: HWND, found: LPARAM) -> BOOL {
        let found = unsafe { &mut *(found.0 as *mut (u32, bool)) };
        let mut class = [0u16; 32];
        let length = unsafe { GetClassNameW(window, &mut class) };
        let class = String::from_utf16_lossy(&class[..length.max(0) as usize]);
        if unsafe { IsWindowVisible(window) }.as_bool()
            && window_process(window) == Some(found.0)
            && is_document_window(&class)
        {
            found.1 = true;
            return false.into();
        }
        true.into()
    }
    let mut found = (process_id, false);
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&mut found as *mut _ as isize)) };
    found.1
}

/// Ends an Office process Vela started, unless it shows a document: then the user may work
/// in it, and Vela leaves it running. A dialog of Vela's own does not keep it. Whether Vela
/// ended it.
fn end_hidden(process: &Handle) -> bool {
    if has_exited(process) {
        return false;
    }
    let id = unsafe { GetProcessId(process.0) };
    if id == 0 || shows_document(id) {
        log::warn!("Office process {id} shows a document; Vela leaves it running");
        return false;
    }
    unsafe { TerminateProcess(process.0, 1) }.is_ok()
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

/// The open files of an instance and whether it shows a window.
#[derive(Debug, PartialEq, Eq)]
struct State {
    files: i32,
    visible: bool,
    /// Every open file is one that Vela opened.
    only_velas: bool,
}

/// What to do with Vela's instance.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    /// Hidden and empty: Vela may use it.
    Keep,
    /// The user works in it, or it does not answer: Vela lets it go without touching it.
    LetGo,
    /// Hidden with only files of Vela's that did not close: Vela ends the process.
    End,
}

fn verdict(state: Result<State, String>) -> Verdict {
    match state {
        Ok(State {
            files: 0,
            visible: false,
            ..
        }) => Verdict::Keep,
        Ok(State {
            visible: false,
            only_velas: true,
            ..
        }) => Verdict::End,
        _ => Verdict::LetGo,
    }
}

/// How Office names a file, for comparing.
fn file_key(name: &str) -> String {
    name.replace('/', "\\").to_lowercase()
}

/// An Office instance Vela started itself.
struct Instance {
    app: OfficeApp,
    application: Object,
    process: Arc<Handle>,
    /// The files Vela opened in it, as Vela named them and as Office names them.
    own_files: RefCell<Vec<String>>,
}

impl Instance {
    fn start(app: OfficeApp, shared: &Shared) -> Result<Self, String> {
        let class = class_id(app).ok_or("Office is not installed")?;
        let before = filetime(unsafe { GetSystemTimeAsFileTime() });
        // PowerPoint runs once per user: a PowerPoint that runs is the user's and stays untouched.
        let powerpoint = "POWERPNT.EXE";
        if app == OfficeApp::PowerPoint && !process_ids(powerpoint).is_empty() {
            return Err("PowerPoint is open; Vela does not use it".to_string());
        }
        // Until Vela knows the process, a hang can only be given up.
        shared.begin(START_TIMEOUT, None, true);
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
            .map(Arc::new)
            .ok_or_else(|| format!("{} is not Vela's own", app.prog_id()))?;
        let instance = Self {
            app,
            application,
            process,
            own_files: RefCell::new(Vec::new()),
        };
        // A new instance is hidden and empty; anything else is not Vela's to change.
        let instance = instance
            .check(shared)
            .ok_or_else(|| format!("{} is in use", app.prog_id()))?;
        shared.begin(START_TIMEOUT, Some(&instance.process), true);

        let alerts_off: VARIANT = match app {
            // wdAlertsNone, ppAlertsNone
            OfficeApp::Word => 0.into(),
            OfficeApp::Excel => false.into(),
            OfficeApp::PowerPoint => 1.into(),
        };
        let application = &instance.application;
        // No dialogs and no macros.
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
        // Only settings of this session: Word and Excel save their options when they quit, so
        // those stay as the user set them. Links and conversions are refused per file instead.
        if app == OfficeApp::Excel {
            let _ = application.put("EnableEvents", false.into());
        }
        Ok(instance)
    }

    /// Notes a file Vela opens, by the name Vela gives (before opening) or by the Office file
    /// object (after).
    fn own(&self, path: &Path) {
        self.own_files
            .borrow_mut()
            .push(file_key(&path.to_string_lossy()));
    }

    fn own_file(&self, file: &Object) {
        if let Ok(name) = file.get("FullName").and_then(|name| {
            BSTR::try_from(&name)
                .map(|name| name.to_string())
                .map_err(|error| error.to_string())
        }) {
            self.own_files.borrow_mut().push(file_key(&name));
        }
    }

    fn state(&self) -> Result<State, String> {
        let collection = self.application.object(self.app.files(), Vec::new())?;
        let files = i32::try_from(&collection.get("Count")?).map_err(|error| error.to_string())?;
        let own_files = self.own_files.borrow();
        let mut only_velas = true;
        for index in 1..=files {
            let name = collection
                .object("Item", vec![index.into()])?
                .get("FullName")?;
            let name = BSTR::try_from(&name).map_err(|error| error.to_string())?;
            only_velas &= own_files.contains(&file_key(&name.to_string()));
        }
        let visible = self.application.get("Visible")?;
        Ok(State {
            files,
            visible: bool::try_from(&visible).map_err(|error| error.to_string())?,
            only_velas,
        })
    }

    /// Keeps the instance if it is still Vela's alone; otherwise lets it go or ends it. While
    /// the check runs, the watchdog never ends the process: Vela does not know yet whose files
    /// it holds.
    fn check(self, shared: &Shared) -> Option<Self> {
        shared.begin_check(&self.process);
        match verdict(self.state()) {
            Verdict::Keep => {
                self.own_files.borrow_mut().clear();
                Some(self)
            }
            Verdict::LetGo => None,
            Verdict::End => {
                if end_hidden(&self.process) {
                    shared.count_end();
                }
                None
            }
        }
    }

    /// Quits Office when it is still Vela's alone.
    fn quit(self, shared: &Shared) {
        let Some(instance) = self.check(shared) else {
            return;
        };
        shared.begin(JOB_TIMEOUT, Some(&instance.process), true);
        let arguments = match instance.app {
            // wdDoNotSaveChanges
            OfficeApp::Word => vec![0.into()],
            _ => Vec::new(),
        };
        let quit = instance.application.call("Quit", arguments);
        let process = instance.process.clone();
        drop(instance);
        shared.finish();
        // Excel sometimes stays after Quit while Word quits at the same time.
        if (quit.is_err() || !pump_wait(&process, QUIT_TIMEOUT)) && end_hidden(&process) {
            shared.count_end();
        }
    }
}

/// Word has no window handle property: its main window is found by a caption only Vela uses.
/// Every `Word.Application` Vela creates is a new Word process, so the caption is set on
/// Vela's own Word; the old caption comes back at once.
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

/// Why Office must not open the file now: another version than the one asked for, too large,
/// or from the internet (Mark of the Web, zone 3 or higher).
fn refusal(path: &Path, version: (u64, u64)) -> Option<&'static str> {
    let Ok(metadata) = std::fs::metadata(path) else {
        return Some("The file is gone");
    };
    if !is_version(&metadata, version) {
        Some("The file changed")
    } else if metadata.len() > MAX_FILE_SIZE {
        Some("The file is too large for an Office preview")
    } else if is_from_the_internet(path) {
        Some("The file comes from the internet")
    } else {
        None
    }
}

fn is_version(metadata: &std::fs::Metadata, version: (u64, u64)) -> bool {
    let current = (
        crate::utils::metadata_modified_time_unix_ms(metadata),
        metadata.len(),
    );
    current == version
}

/// Whether the file is still the version asked for: a picture of another version is not
/// stored under its key.
pub fn is_same_version(path: &Path, version: (u64, u64)) -> bool {
    std::fs::metadata(path).is_ok_and(|metadata| is_version(&metadata, version))
}

// ---- Files Office disabled after an error ------------------------------------------------

/// Office notes the file it is opening under `Resiliency\StartupItems`; when it crashes or is
/// ended, the next start moves the note to `Resiliency\DisabledItems` and asks before opening
/// that file again. The values hold the path in UTF-16, lower case.
/// Office's `Resiliency` keys of every installed version for the app.
fn resiliency_keys(app: OfficeApp, access: u32) -> Vec<RegKey> {
    let name = match app {
        OfficeApp::Word => "Word",
        OfficeApp::Excel => "Excel",
        OfficeApp::PowerPoint => "PowerPoint",
    };
    let Ok(office) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Microsoft\Office")
    else {
        return Vec::new();
    };
    office
        .enum_keys()
        .flatten()
        .filter_map(|version| {
            office
                .open_subkey_with_flags(format!(r"{version}\{name}\Resiliency"), access)
                .ok()
        })
        .collect()
}

fn resiliency_lists(app: OfficeApp, access: u32) -> Vec<RegKey> {
    resiliency_keys(app, access)
        .iter()
        .flat_map(|key| {
            ["StartupItems", "DisabledItems"].map(|list| key.open_subkey_with_flags(list, access))
        })
        .flatten()
        .collect()
}

/// Whether an Office note names the file: one of its zero-terminated texts is the whole path,
/// in any case.
fn names_file(value: &[u8], path: &Path) -> bool {
    let text: Vec<u16> = value
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    let path = file_key(&path.to_string_lossy());
    String::from_utf16_lossy(&text)
        .split('\0')
        .any(|stored| file_key(stored) == path)
}

/// When the key was last written, in FILETIME units.
fn written_at(key: &RegKey) -> u64 {
    key.query_info().map_or(0, |info| {
        let time = &*info.last_write_time;
        (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
    })
}

/// Whether Office disabled the file after an error: opening it would ask the user.
fn is_disabled(app: OfficeApp, path: &Path) -> bool {
    resiliency_lists(app, KEY_READ).iter().any(|list| {
        list.enum_values()
            .flatten()
            .any(|(_, value)| names_file(&value.bytes, path))
    })
}

/// Cache paths of files whose Office process ended while Vela drew them. They stay failed for
/// that version.
static ENDED: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// Vela's Office ended while it had the file open: the file stays failed for its version, and
/// the notes Office wrote about it while Vela drew it go, so that nobody is asked about it.
/// Older notes, and notes about other files, stay.
fn forget_drawing(app: OfficeApp, drawing: &Drawing) {
    lock(&ENDED).insert(drawing.done_if.clone());
    let names = |key: &RegKey| {
        key.enum_values()
            .flatten()
            .any(|(_, value)| names_file(&value.bytes, &drawing.path))
    };
    for list in resiliency_lists(app, KEY_READ | KEY_SET_VALUE) {
        if written_at(&list) < drawing.since {
            continue;
        }
        for (name, value) in list.enum_values().flatten() {
            if names_file(&value.bytes, &drawing.path) {
                let _ = list.delete_value(name);
            }
        }
    }
    // Word also keeps a recovery entry per file, offered the next time the user starts it.
    for key in resiliency_keys(app, KEY_READ) {
        let Ok(recovery) = key.open_subkey_with_flags("DocumentRecovery", KEY_ALL_ACCESS) else {
            continue;
        };
        for name in recovery.enum_keys().flatten().collect::<Vec<_>>() {
            if recovery
                .open_subkey(&name)
                .is_ok_and(|entry| written_at(&entry) >= drawing.since && names(&entry))
            {
                let _ = recovery.delete_subkey(&name);
            }
        }
    }
}

/// Previews that failed, by their cache path.
static FAILED: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// Whether starting Office for this file is worth it: Office would draw it and has not
/// failed on it.
pub fn worth_starting(path: &Path, version: (u64, u64), done_if: &Path) -> bool {
    can_render(path)
        && refusal(path, version).is_none()
        && !done_if.exists()
        && !lock(&FAILED).contains(done_if)
        && app_for(path).is_some_and(|app| !is_disabled(app, path))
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

fn open_word(instance: &Instance, path: &Path) -> Result<Object, String> {
    instance.own(path);
    let document = instance
        .application
        .object("Documents", Vec::new())?
        .object(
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
    instance.own_file(&document);
    Ok(document)
}

/// Page 1 as a metafile. Word lays out only the first pages for it, not the whole document.
fn word_page(document: &Object) -> Result<Vec<u8>, String> {
    let window = document
        .object("Windows", Vec::new())?
        .object("Item", vec![1.into()])?;
    window.object("View", Vec::new())?.put("Type", 3.into())?; // wdPrintView
    let bits = window
        .object("ActivePane", Vec::new())?
        .object("Pages", Vec::new())?
        .object("Item", vec![1.into()])?
        .get("EnhMetaFileBits")?;
    variant_bytes(&bits)
}

fn export_word_pdf(document: &Object, pdf: &Path) -> Result<(), String> {
    document
        .call(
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
        )
        .map(drop)
}

/// Page 1 of a Word file: the metafile Word hands over, or a PDF export when that fails.
fn draw_word(instance: &Instance, path: &Path, max_dimension: u32) -> Result<DynamicImage, String> {
    let document = open_word(instance, path)?;
    let picture = word_page(&document)
        .and_then(|metafile| draw_metafile(&metafile, max_dimension))
        .or_else(|error| {
            log::info!("Word page as a metafile: {error}; Vela exports a PDF");
            let pdf = temporary_file("pdf")?;
            let picture = export_word_pdf(&document, &pdf).and_then(|()| {
                crate::windows_pdf_thumbnail::render_first_page(&pdf, max_dimension)
            });
            let _ = std::fs::remove_file(&pdf);
            picture
        });
    // A document that does not close ends the process (see `Instance::check`).
    let _ = document.call("Close", vec![0.into()]);
    picture
}

/// Draws a metafile on white at twice the size and averages each 2 × 2 block, so that thin
/// lines stay.
fn draw_metafile(data: &[u8], max_dimension: u32) -> Result<DynamicImage, String> {
    let metafile = unsafe { SetEnhMetaFileBits(data) };
    if metafile.is_invalid() {
        return Err("not a metafile".to_string());
    }
    let mut header = ENHMETAHEADER::default();
    unsafe {
        GetEnhMetaFileHeader(
            metafile,
            std::mem::size_of::<ENHMETAHEADER>() as u32,
            Some(&mut header),
        )
    };
    let frame = header.rclFrame;
    let (width, height) = fit(
        f64::from(frame.right) - f64::from(frame.left),
        f64::from(frame.bottom) - f64::from(frame.top),
        max_dimension,
    );
    let (drawn_width, drawn_height) = (width * 2, height * 2);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: drawn_width as i32,
            // Negative: rows from the top.
            biHeight: -(drawn_height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0u8; drawn_width as usize * drawn_height as usize * 4];
    let drawn = unsafe {
        let context = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        let drawn = match CreateDIBSection(context, &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(bitmap) => {
                let previous = SelectObject(context, bitmap);
                let area = RECT {
                    left: 0,
                    top: 0,
                    right: drawn_width as i32,
                    bottom: drawn_height as i32,
                };
                let _ = PatBlt(context, 0, 0, area.right, area.bottom, WHITENESS);
                let drawn = PlayEnhMetaFile(context, metafile, &area).as_bool();
                if drawn {
                    std::ptr::copy_nonoverlapping(
                        bits as *const u8,
                        pixels.as_mut_ptr(),
                        pixels.len(),
                    );
                }
                SelectObject(context, previous);
                let _ = DeleteObject(bitmap);
                drawn
            }
            Err(_) => false,
        };
        let _ = DeleteDC(context);
        let _ = DeleteEnhMetaFile(metafile);
        drawn
    };
    if !drawn {
        return Err("Failed to draw the metafile".to_string());
    }
    // GDI writes blue, green, red and an unused byte.
    let row = drawn_width as usize * 4;
    let mut picture = image::RgbaImage::new(width, height);
    for (x, y, pixel) in picture.enumerate_pixels_mut() {
        let at = y as usize * 2 * row + x as usize * 8;
        let channel = |offset: usize| {
            let sum = u16::from(pixels[at + offset])
                + u16::from(pixels[at + 4 + offset])
                + u16::from(pixels[at + row + offset])
                + u16::from(pixels[at + row + 4 + offset]);
            (sum / 4) as u8
        };
        *pixel = image::Rgba([channel(2), channel(1), channel(0), 255]);
    }
    Ok(DynamicImage::ImageRgba8(picture))
}

fn export_excel(instance: &Instance, path: &Path, pdf: &Path) -> Result<(), String> {
    instance.own(path);
    let workbook = instance
        .application
        .object("Workbooks", Vec::new())?
        .object(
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
    instance.own_file(&workbook);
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
    instance: &Instance,
    path: &Path,
    png: &Path,
    max_dimension: u32,
) -> Result<(), String> {
    // msoTrue is -1: read only, untitled, and no window. The password after the name makes an
    // encrypted presentation fail instead of asking.
    instance.own(path);
    let presentation = instance
        .application
        .object("Presentations", Vec::new())?
        .object(
            "Open",
            vec![
                path_argument(path, &format!("::{PASSWORD}::")),
                (-1).into(),
                (-1).into(),
                0.into(),
            ],
        )?;
    instance.own_file(&presentation);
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

/// Draws an empty file once: this loads the code the first real preview would otherwise wait
/// for (about 2 s in Word and Excel).
fn prime(instance: &Instance) -> Result<(), String> {
    let application = &instance.application;
    match instance.app {
        OfficeApp::Word => {
            let document = application
                .object("Documents", Vec::new())?
                .object("Add", vec![missing(), missing(), missing(), false.into()])?;
            instance.own_file(&document);
            // A new hidden document has no window and so no pages; its text draws the same way.
            let drawn = document.object("Content", Vec::new()).and_then(|content| {
                content.put("Text", "Vela".into())?;
                draw_metafile(&variant_bytes(&content.get("EnhMetaFileBits")?)?, 64)
            });
            let _ = document.call("Close", vec![0.into()]);
            drawn.map(drop)
        }
        OfficeApp::Excel => {
            let pdf = temporary_file("pdf")?;
            let workbook = application
                .object("Workbooks", Vec::new())?
                .object("Add", Vec::new())?;
            instance.own_file(&workbook);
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
            let rendered =
                exported.and_then(|_| crate::windows_pdf_thumbnail::render_first_page(&pdf, 64));
            let _ = std::fs::remove_file(&pdf);
            rendered.map(drop)
        }
        // PowerPoint is quick from the first slide on.
        OfficeApp::PowerPoint => Ok(()),
    }
}

fn render(instance: &Instance, path: &Path, max_dimension: u32) -> Result<DynamicImage, String> {
    if instance.app == OfficeApp::Word {
        return draw_word(instance, path, max_dimension);
    }
    let (extension, output) = match instance.app {
        OfficeApp::PowerPoint => ("png", temporary_file("png")?),
        _ => ("pdf", temporary_file("pdf")?),
    };
    let exported = match instance.app {
        OfficeApp::Excel => export_excel(instance, path, &output),
        _ => export_slide(instance, path, &output, max_dimension),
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
        /// Modified time (Unix ms) and size of the file version asked for.
        version: (u64, u64),
        /// The cache file of this preview; when it exists, another request made it.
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

/// A step that talks to Office, timed by the watchdog.
struct Step {
    deadline: Instant,
    /// Vela's Office process; `None` while Vela does not know it yet.
    process: Option<Arc<Handle>>,
    /// Whether ending the process counts toward giving the app up.
    counts: bool,
    /// Whether the watchdog may end the process: its last check showed only Vela's files.
    may_end: bool,
}

/// The file a lane draws.
#[derive(Clone)]
struct Drawing {
    path: PathBuf,
    /// The cache file of the preview.
    done_if: PathBuf,
    /// When the job began, in FILETIME units.
    since: u64,
}

struct Shared {
    queue: Mutex<Queue>,
    current: Mutex<Option<Drawing>>,
    step: Mutex<Option<Step>>,
    ended_in_a_row: AtomicU32,
    /// After hangs the app pauses until then.
    paused_until: Mutex<Option<Instant>>,
    /// The thread is stuck in a step that ran over: the lane takes no work until it returns.
    blocked: AtomicBool,
}

impl Shared {
    const fn new() -> Self {
        Self {
            queue: Mutex::new(Queue {
                messages: VecDeque::new(),
                wake: None,
            }),
            current: Mutex::new(None),
            step: Mutex::new(None),
            ended_in_a_row: AtomicU32::new(0),
            paused_until: Mutex::new(None),
            blocked: AtomicBool::new(false),
        }
    }

    /// A step on Vela's instance right after a check that found only Vela's files.
    fn begin(&self, limit: Duration, process: Option<&Arc<Handle>>, counts: bool) {
        *lock(&self.step) = Some(Step {
            deadline: Instant::now() + limit,
            process: process.cloned(),
            counts,
            may_end: true,
        });
    }

    /// The check of which files the instance holds.
    fn begin_check(&self, process: &Arc<Handle>) {
        *lock(&self.step) = Some(Step {
            deadline: Instant::now() + JOB_TIMEOUT,
            process: Some(process.clone()),
            counts: true,
            may_end: false,
        });
    }

    /// The thread is back from its step.
    fn finish(&self) {
        *lock(&self.step) = None;
        self.blocked.store(false, Ordering::SeqCst);
    }

    /// Handles a step that ran over its time: Vela ends its process when the last check showed
    /// only Vela's files, and lets it go otherwise. The step stays locked meanwhile, so the
    /// thread cannot start another one on the same process.
    fn end_overrun(&self) {
        let mut step = lock(&self.step);
        if step
            .as_ref()
            .is_none_or(|step| step.deadline > Instant::now())
        {
            return;
        }
        let Some(overrun) = step.take() else {
            return;
        };
        self.blocked.store(true, Ordering::SeqCst);
        let ended = match &overrun.process {
            // Already gone: that counts as an end.
            Some(process) if has_exited(process) => true,
            Some(process) if overrun.may_end => end_hidden(process),
            _ => {
                log::warn!("Office does not answer; Vela lets it go");
                false
            }
        };
        if ended && overrun.counts {
            self.count_end();
        }
    }

    /// Whether the lane takes work: its thread is not stuck and it does not pause.
    fn is_in_service(&self) -> bool {
        !self.blocked.load(Ordering::SeqCst) && !self.is_paused()
    }

    /// Whether this lane draws or will draw the preview `done_if`.
    fn has(&self, done_if: &Path) -> bool {
        lock(&self.current)
            .as_ref()
            .is_some_and(|drawing| drawing.done_if == done_if)
            || lock(&self.queue).messages.iter().any(
                |message| matches!(message, Message::Render { done_if: queued, .. } if queued == done_if),
            )
    }

    /// Previews this lane draws or will draw.
    fn load(&self) -> usize {
        let queued = lock(&self.queue)
            .messages
            .iter()
            .filter(|message| matches!(message, Message::Render { .. }))
            .count();
        queued + usize::from(lock(&self.current).is_some())
    }

    fn is_paused(&self) -> bool {
        lock(&self.paused_until).is_some_and(|until| Instant::now() < until)
    }

    fn pause(&self) {
        log::warn!("Office does not answer; Vela pauses it");
        *lock(&self.paused_until) = Some(Instant::now() + PAUSE);
        self.ended_in_a_row.store(0, Ordering::SeqCst);
    }

    /// After too many ended processes in a row the app pauses.
    fn count_end(&self) {
        if self.ended_in_a_row.fetch_add(1, Ordering::SeqCst) + 1 >= MAX_ENDED_IN_A_ROW {
            self.pause();
        }
    }
}

static OFFICE: [Shared; 4] = [Shared::new(), Shared::new(), Shared::new(), Shared::new()];
/// Set when Vela exits: no Office starts any more.
static STOPPED: AtomicBool = AtomicBool::new(false);

/// Ends the Office steps that run too long, also when nobody waits for them.
fn watch() {
    loop {
        thread::sleep(POLL_INTERVAL);
        for shared in &OFFICE {
            shared.end_overrun();
        }
    }
}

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

/// Why a preview failed: `Lasting` failures come back for the same file version, the others
/// may pass later (a running PowerPoint, a changed file, a busy Office).
#[derive(Debug)]
enum Failure {
    Lasting(String),
    Now(String),
}

/// One file: checks the file and that Vela's instance is still Vela's alone, starts one when
/// needed, and renders.
fn job(
    app: OfficeApp,
    shared: &Shared,
    instance: &mut Option<Instance>,
    drawing: &Drawing,
    max_dimension: u32,
    version: (u64, u64),
) -> Result<DynamicImage, Failure> {
    let path = drawing.path.as_path();
    if lock(&ENDED).contains(&drawing.done_if) {
        return Err(Failure::Lasting("Office failed on this file".to_string()));
    }
    if let Some(refusal) = refusal(path, version) {
        return Err(Failure::Now(refusal.to_string()));
    }
    if is_disabled(app, path) {
        return Err(Failure::Now(
            "Office disabled this file after an error".to_string(),
        ));
    }
    let running = match instance.take().and_then(|running| running.check(shared)) {
        Some(running) => running,
        None => Instance::start(app, shared).map_err(Failure::Now)?,
    };
    // The file may have changed while Office started.
    if let Some(refusal) = refusal(path, version) {
        *instance = Some(running);
        return Err(Failure::Now(refusal.to_string()));
    }
    // A timeout on a large file does not count toward giving Office up.
    shared.begin(JOB_TIMEOUT, Some(&running.process), version.1 <= LARGE_FILE);
    let process = running.process.clone();
    let picture = render(&running, path, max_dimension);
    *instance = running.check(shared);
    if picture.is_ok() && instance.is_some() {
        shared.ended_in_a_row.store(0, Ordering::SeqCst);
    }
    // Office ended (by Vela or by a crash) while it had this file open.
    if instance.is_none() && pump_wait(&process, Duration::from_secs(2)) {
        forget_drawing(app, drawing);
    }
    let picture = picture.map_err(Failure::Lasting)?;
    if !is_same_version(path, version) {
        return Err(Failure::Now("The file changed".to_string()));
    }
    Ok(picture)
}

fn run(app: OfficeApp, lane: usize, wake: Arc<Handle>) {
    let shared = &OFFICE[lane];
    let _apartment = Apartment::enter();
    let mut instance: Option<Instance> = None;
    // The last preview, for requests that waited for the same one.
    let mut last: Option<(PathBuf, DynamicImage)> = None;

    loop {
        let idle = instance.as_ref().map(|_| IDLE_TIMEOUT);
        match next_message(shared, &wake, idle) {
            None => {
                if let Some(running) = instance.take() {
                    running.quit(shared);
                }
            }
            Some(Message::Render {
                path,
                max_dimension,
                version,
                done_if,
                reply,
            }) => {
                let result = if STOPPED.load(Ordering::SeqCst) {
                    Err("Vela is closing".to_string())
                } else if shared.is_paused() {
                    Err("Office does not answer".to_string())
                } else if let Some((_, page)) = last.as_ref().filter(|(key, _)| *key == done_if) {
                    Ok(Some(page.clone()))
                } else if done_if.exists() {
                    Ok(None)
                } else {
                    let drawing = Drawing {
                        path,
                        done_if,
                        since: filetime(unsafe { GetSystemTimeAsFileTime() }),
                    };
                    *lock(&shared.current) = Some(drawing.clone());
                    let drawn = job(app, shared, &mut instance, &drawing, max_dimension, version);
                    *lock(&shared.current) = None;
                    match drawn {
                        Ok(page) => {
                            last = Some((drawing.done_if, page.clone()));
                            Ok(Some(page))
                        }
                        Err(Failure::Lasting(error)) => {
                            lock(&FAILED).insert(drawing.done_if);
                            Err(error)
                        }
                        Err(Failure::Now(error)) => Err(error),
                    }
                };
                let _ = reply.send(result);
            }
            Some(Message::Start) => {
                if instance.is_none() && is_usable(app) {
                    match Instance::start(app, shared) {
                        Ok(started) => {
                            shared.begin(START_TIMEOUT, Some(&started.process), true);
                            // A waiting file loads the drawing code as well as an empty one.
                            if shared.load() == 0 {
                                if let Err(error) = prime(&started) {
                                    log::info!("Office warm-up: {error}");
                                }
                            }
                            instance = started.check(shared);
                        }
                        Err(error) => log::info!("Office warm-up: {error}"),
                    }
                }
            }
            Some(Message::Quit(done)) => {
                if let Some(running) = instance.take() {
                    running.quit(shared);
                }
                shared.finish();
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
        shared.finish();
    }
}

/// The lane for a preview: the one that already has it, else the first lane for one that
/// someone waits for, else the lane with the least work.
fn lane_for(app: OfficeApp, done_if: &Path, first: bool) -> usize {
    let lanes = app.lanes();
    if let Some(&lane) = lanes.iter().find(|&&lane| OFFICE[lane].has(done_if)) {
        return lane;
    }
    let mut usable = lanes
        .iter()
        .copied()
        .filter(|&lane| OFFICE[lane].is_in_service());
    let lane = if first {
        usable.next()
    } else {
        usable.min_by_key(|&lane| OFFICE[lane].load())
    };
    lane.unwrap_or(lanes[0])
}

/// Queues `message` for the thread of `lane`, which starts on the first message. `first` puts
/// it ahead of the queue.
fn send(app: OfficeApp, lane: usize, message: Message, first: bool) -> Result<(), String> {
    static WATCHDOG: OnceLock<()> = OnceLock::new();
    WATCHDOG.get_or_init(|| {
        let _ = thread::Builder::new()
            .name("office-watchdog".to_string())
            .spawn(watch);
    });
    let mut queue = lock(&OFFICE[lane].queue);
    let wake = match &queue.wake {
        Some(wake) => wake.clone(),
        None => {
            let wake = unsafe { CreateEventW(None, false, false, PCWSTR::null()) }
                .map(|event| Arc::new(Handle(event)))
                .map_err(|error| format!("Failed to start the Office preview: {error}"))?;
            let thread_wake = wake.clone();
            thread::Builder::new()
                .name(format!("office-{app:?}-{lane}").to_ascii_lowercase())
                .spawn(move || run(app, lane, thread_wake))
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

/// Page 1 or slide 1 of an Office file, at most `max_dimension` on its longer side, for the
/// file version `version` (modified time in Unix ms, size). `None` when `done_if` appeared
/// while the job waited (another request made the same preview). `first` puts the job ahead
/// of the files waiting for the same app.
pub fn render_first_page(
    path: &Path,
    max_dimension: u32,
    version: (u64, u64),
    first: bool,
    done_if: &Path,
) -> Result<Option<DynamicImage>, String> {
    let app = app_for(path).ok_or("Not an Office file")?;
    if !can_render(path) {
        return Err("Office previews are not available".to_string());
    }
    let lane = lane_for(app, done_if, first);
    let shared = &OFFICE[lane];
    let (reply, result) = mpsc::channel();
    send(
        app,
        lane,
        Message::Render {
            path: path.to_path_buf(),
            max_dimension,
            version,
            done_if: done_if.to_path_buf(),
            reply,
        },
        first,
    )?;
    // Jobs wait for the ones before them; the watchdog handles the step that hangs.
    let deadline = Instant::now() + WAIT_LIMIT;
    loop {
        match result.recv_timeout(POLL_INTERVAL) {
            Ok(result) => return result,
            Err(RecvTimeoutError::Disconnected) => return Err("Office preview stopped".to_string()),
            Err(RecvTimeoutError::Timeout) if !shared.is_in_service() => {
                return Err("Office does not answer".to_string())
            }
            Err(RecvTimeoutError::Timeout) if Instant::now() > deadline => {
                return Err("Office is busy".to_string())
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

/// Starts the Office app in the background, without a file: as many processes as `files`
/// will draw at once.
pub fn warm_up(app: OfficeApp, files: usize) {
    if is_usable(app) {
        for &lane in app.lanes().iter().take(files) {
            let _ = send(app, lane, Message::Start, false);
        }
    }
}

/// Quits the Office instances Vela started. Called when Vela exits.
pub fn shutdown() {
    STOPPED.store(true, Ordering::SeqCst);
    let replies: Vec<_> = APPS
        .iter()
        .flat_map(|&app| app.lanes().iter().map(move |&lane| (app, lane)))
        .filter_map(|(app, lane)| {
            let (done, reply) = mpsc::channel();
            let mut queue = lock(&OFFICE[lane].queue);
            let wake = queue.wake.clone()?;
            queue.messages.push_front(Message::Quit(done));
            let _ = unsafe { SetEvent(wake.0) };
            Some((app, lane, reply))
        })
        .collect();
    let deadline = Instant::now() + SHUTDOWN_TIMEOUT;
    for (app, lane, reply) in replies {
        let left = deadline.saturating_duration_since(Instant::now());
        if reply.recv_timeout(left).is_err() {
            // Busy with a hung step: end Vela's process when its last check showed only Vela's
            // files, and clean up after the file it had open; otherwise it stays.
            let shared = &OFFICE[lane];
            let step = lock(&shared.step).take();
            match step {
                Some(Step {
                    process: Some(process),
                    may_end: true,
                    ..
                }) if has_exited(&process) || end_hidden(&process) => {
                    if let Some(drawing) = lock(&shared.current).clone() {
                        forget_drawing(app, &drawing);
                    }
                }
                _ => log::warn!("{} did not quit; Vela leaves it running", app.prog_id()),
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
        // Made for macros.
        assert_eq!(app_for(Path::new("a.xlsm")), None);
        assert_eq!(app_for(Path::new("a.docm")), None);
        assert_eq!(app_for(Path::new("a.pptm")), None);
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

    /// A metafile of an A4 page with a black frame, as Word hands over page 1.
    #[test]
    fn a_metafile_is_drawn_on_white_in_its_shape() {
        use windows::Win32::Graphics::Gdi::{
            CloseEnhMetaFile, CreateEnhMetaFileW, GetEnhMetaFileBits, GetStockObject, Rectangle,
            NULL_BRUSH,
        };
        assert!(draw_metafile(b"not a metafile", 64).is_err());
        let data = unsafe {
            // In 0.01 mm.
            let frame = RECT {
                left: 0,
                top: 0,
                right: 21000,
                bottom: 29700,
            };
            let context = CreateEnhMetaFileW(None, None, Some(&frame), None);
            SelectObject(context, GetStockObject(NULL_BRUSH));
            let _ = Rectangle(context, 10, 10, 200, 280);
            let metafile = CloseEnhMetaFile(context);
            let mut data = vec![0u8; GetEnhMetaFileBits(metafile, None) as usize];
            GetEnhMetaFileBits(metafile, Some(&mut data));
            let _ = DeleteEnhMetaFile(metafile);
            data
        };
        let picture = draw_metafile(&data, 128).unwrap().to_rgba8();
        assert_eq!(picture.height(), 128);
        assert!((89..=91).contains(&picture.width()));
        let (width, height) = (picture.width(), picture.height());
        assert_eq!(
            picture.get_pixel(width / 2, height / 2).0,
            [255, 255, 255, 255]
        );
        assert!(picture.pixels().any(|pixel| pixel.0[0] < 200));
    }

    #[test]
    fn the_users_office_work_is_never_touched() {
        let state = |files, visible, only_velas| {
            Ok(State {
                files,
                visible,
                only_velas,
            })
        };
        assert_eq!(verdict(state(0, false, true)), Verdict::Keep);
        // A window: the user works in it, even without files.
        assert_eq!(verdict(state(0, true, true)), Verdict::LetGo);
        assert_eq!(verdict(state(2, true, true)), Verdict::LetGo);
        // A file Vela did not open: the user's.
        assert_eq!(verdict(state(2, false, false)), Verdict::LetGo);
        assert_eq!(verdict(Err("busy".to_string())), Verdict::LetGo);
        // Hidden with only Vela's files: they did not close.
        assert_eq!(verdict(state(1, false, true)), Verdict::End);
        assert_eq!(
            file_key("C:/Daten/Bericht.DOCX"),
            file_key("c:\\daten\\bericht.docx")
        );
    }

    fn hidden_process() -> Arc<Handle> {
        let id = std::process::Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap()
            .id();
        Arc::new(open_process(id).unwrap())
    }

    fn run_over(shared: &Shared) {
        lock(&shared.step).as_mut().unwrap().deadline = Instant::now();
        thread::sleep(Duration::from_millis(5));
        shared.end_overrun();
    }

    #[test]
    fn a_step_that_runs_too_long_ends_only_its_own_process() {
        let shared = Shared::new();
        let first = hidden_process();
        shared.begin(Duration::ZERO, Some(&first), true);
        thread::sleep(Duration::from_millis(5));
        // The next step replaces it before the watchdog looks: its process stays.
        let second = hidden_process();
        shared.begin(JOB_TIMEOUT, Some(&second), true);
        shared.end_overrun();
        assert!(!has_exited(&first));
        assert!(shared.is_in_service());

        // A step that runs over ends its process; the lane waits until its thread is back.
        run_over(&shared);
        assert!(pump_wait(&second, Duration::from_secs(5)));
        assert!(!has_exited(&first));
        assert!(!shared.is_in_service());
        shared.finish();
        assert!(shared.is_in_service());

        // A check that runs over ends nothing: Vela does not know whose files it holds.
        shared.begin_check(&first);
        run_over(&shared);
        assert!(!has_exited(&first));
        assert!(!shared.is_in_service());
        assert!(end_hidden(&first));
    }

    /// A lane knows the previews it draws or will draw, so that a second request for one goes
    /// to the same lane and the least busy lane gets new work.
    #[test]
    fn a_lane_knows_its_previews() {
        let lane = Shared::new();
        let (reply, _result) = mpsc::channel();
        let render = |done_if: &str| Message::Render {
            path: PathBuf::from("a.docx"),
            max_dimension: 64,
            version: (1, 1),
            done_if: PathBuf::from(done_if),
            reply: reply.clone(),
        };
        assert_eq!(lane.load(), 0);
        lane.queue
            .lock()
            .unwrap()
            .messages
            .push_back(Message::Start);
        lane.queue
            .lock()
            .unwrap()
            .messages
            .push_back(render("queued.png"));
        *lane.current.lock().unwrap() = Some(Drawing {
            path: PathBuf::from("b.docx"),
            done_if: PathBuf::from("drawing.png"),
            since: 0,
        });
        assert_eq!(lane.load(), 2);
        assert!(lane.has(Path::new("queued.png")));
        assert!(lane.has(Path::new("drawing.png")));
        assert!(!lane.has(Path::new("other.png")));
    }

    #[test]
    fn office_pauses_after_two_ended_processes_in_a_row() {
        let shared = Shared::new();
        for _ in 0..2 {
            assert!(!shared.is_paused());
            shared.begin(JOB_TIMEOUT, Some(&hidden_process()), true);
            run_over(&shared);
            shared.finish();
        }
        assert!(shared.is_paused());
        // The pause ends.
        *lock(&shared.paused_until) = Some(Instant::now());
        assert!(shared.is_in_service());
        assert_eq!(shared.ended_in_a_row.load(Ordering::SeqCst), 0);

        // A large file that times out does not count; a process that is already gone counts.
        let shared = Shared::new();
        shared.begin(JOB_TIMEOUT, Some(&hidden_process()), false);
        run_over(&shared);
        assert_eq!(shared.ended_in_a_row.load(Ordering::SeqCst), 0);
        let gone = hidden_process();
        assert!(end_hidden(&gone) && pump_wait(&gone, Duration::from_secs(5)));
        shared.begin(JOB_TIMEOUT, Some(&gone), true);
        run_over(&shared);
        assert_eq!(shared.ended_in_a_row.load(Ordering::SeqCst), 1);

        // A hang before Vela knows the process: no pause, but no work until the thread is back.
        let shared = Shared::new();
        shared.begin(JOB_TIMEOUT, None, true);
        run_over(&shared);
        assert!(!shared.is_paused());
        assert!(!shared.is_in_service());
    }

    #[test]
    fn only_a_process_that_shows_a_document_is_left_running() {
        assert!(is_document_window("OpusApp"));
        assert!(is_document_window("XLMAIN"));
        assert!(is_document_window("PPTFrameClass"));
        // Word's question after a crash is a dialog of Vela's hidden Word.
        assert!(!is_document_window("NUIDialog"));
        assert!(!is_document_window("#32770"));
        // The Explorer shows the taskbar, but no document.
        let explorer = process_ids("explorer.exe");
        assert!(!explorer.iter().any(|&id| shows_document(id)));
        let hidden = hidden_process();
        assert!(end_hidden(&hidden));
        assert!(!end_hidden(&hidden));
    }

    #[test]
    fn office_notes_about_a_file_are_found_by_its_path() {
        // As Word writes them under Resiliency\DisabledItems.
        let path = "c:\\daten\\bericht v5.0.docx";
        let text: Vec<u8> = path
            .encode_utf16()
            .chain([0])
            .flat_map(|unit| unit.to_le_bytes())
            .collect();
        let mut value = vec![2, 0, 0, 0];
        value.extend((text.len() as u32).to_le_bytes());
        value.extend([4, 0, 0, 0]);
        value.extend(&text);
        value.extend([0, 0, 0, 0]);
        assert!(names_file(&value, Path::new("C:/Daten/Bericht v5.0.docx")));
        assert!(!names_file(&value, Path::new("C:/Daten/Bericht v4.0.docx")));
        // The whole path, not a part of it.
        let note = |path: &str| -> Vec<u8> {
            path.encode_utf16()
                .chain([0])
                .chain("name".encode_utf16())
                .flat_map(|unit| unit.to_le_bytes())
                .collect()
        };
        assert!(names_file(&note("c:\\a.doc"), Path::new("C:/A.doc")));
        assert!(!names_file(&note("c:\\a.docx"), Path::new("C:/a.doc")));
        assert!(!names_file(&note("c:\\a.doc"), Path::new("C:/a.docx")));
        assert!(!names_file(
            &note("c:\\report.docx.backup.docx"),
            Path::new("C:/Report.docx")
        ));
        assert!(!names_file(
            &note("c:\\report.docx"),
            Path::new("C:/Report.docx.backup.docx")
        ));
    }

    #[test]
    fn office_skips_changed_large_and_internet_files() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("a.docx");
        std::fs::write(&path, b"x").unwrap();
        let metadata = std::fs::metadata(&path).unwrap();
        let version = (crate::utils::metadata_modified_time_unix_ms(&metadata), 1);
        assert_eq!(refusal(&path, version), None);
        assert_eq!(refusal(&path, (version.0, 2)), Some("The file changed"));
        assert_eq!(
            refusal(&directory.path().join("gone.docx"), version),
            Some("The file is gone")
        );
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        std::fs::write(&stream, "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
        let metadata = std::fs::metadata(&path).unwrap();
        let version = (crate::utils::metadata_modified_time_unix_ms(&metadata), 1);
        assert_eq!(
            refusal(&path, version),
            Some("The file comes from the internet")
        );
        let large = directory.path().join("large.docx");
        std::fs::File::create(&large)
            .unwrap()
            .set_len(MAX_FILE_SIZE + 1)
            .unwrap();
        let metadata = std::fs::metadata(&large).unwrap();
        let version = (
            crate::utils::metadata_modified_time_unix_ms(&metadata),
            metadata.len(),
        );
        assert_eq!(
            refusal(&large, version),
            Some("The file is too large for an Office preview")
        );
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
        // Never written: each file has its own, so no answer is taken from another file.
        let never = |file: &Path| PathBuf::from(format!("{}.never.png", file.display()));
        for round in ["first", "again"] {
            for file in &files {
                let started = Instant::now();
                let metadata = file.metadata().unwrap();
                let version = (
                    crate::utils::metadata_modified_time_unix_ms(&metadata),
                    metadata.len(),
                );
                let page = render_first_page(file, 384, version, false, &never(file));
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

    /// A file the user opens in Vela's hidden Word is neither closed nor ended: Vela lets the
    /// instance go. Needs Word and a .docx in `VELA_OFFICE_SAMPLES`:
    /// `cargo test --lib a_users_file_in_velas_word_stays -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn a_users_file_in_velas_word_stays() {
        let folder = PathBuf::from(std::env::var("VELA_OFFICE_SAMPLES").unwrap());
        let sample = std::fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "docx")
                    && !path.to_string_lossy().contains("protected")
            })
            .unwrap();
        let directory = tempfile::tempdir().unwrap();
        let users_file = directory.path().join("Bericht des Benutzers.docx");
        std::fs::copy(&sample, &users_file).unwrap();

        let _apartment = Apartment::enter();
        let shared = Shared::new();
        let instance = Instance::start(OfficeApp::Word, &shared).unwrap();
        render(&instance, &sample, 128).unwrap();
        let instance = instance.check(&shared).unwrap();
        let id = unsafe { GetProcessId(instance.process.0) };
        let application = Object(instance.application.0.clone());

        // The user opens a file in Vela's Word and types into it, without saving.
        let mut open = vec![path_argument(&users_file, "")];
        open.extend((0..10).map(|_| missing()));
        open.push(false.into()); // Visible: no window on the test machine
        let document = application
            .object("Documents", Vec::new())
            .unwrap()
            .object("Open", open)
            .unwrap();
        document
            .object("Content", Vec::new())
            .unwrap()
            .call("InsertAfter", vec![" Text des Benutzers".into()])
            .unwrap();

        assert!(instance.check(&shared).is_none());
        let count = application
            .object("Documents", Vec::new())
            .unwrap()
            .get("Count")
            .unwrap();
        let saved = document.get("Saved").unwrap();
        println!(
            "Word {id} running: {}, documents: {}, saved: {}",
            is_running(id),
            i32::try_from(&count).unwrap(),
            bool::try_from(&saved).unwrap()
        );
        assert!(is_running(id));
        assert_eq!(i32::try_from(&count).unwrap(), 1);
        assert!(!bool::try_from(&saved).unwrap());

        // Clean up the test's Word.
        let _ = document.call("Close", vec![0.into()]);
        let _ = application.call("Quit", vec![0.into()]);
        drop((document, application));
        let process = open_process(id).unwrap();
        assert!(pump_wait(&process, QUIT_TIMEOUT) || end_hidden(&process));
    }

    /// Office ended while it draws a file: the file stays failed for its version, the next file
    /// gets a new Office, and Office's notes about the file go, so that nobody is asked about
    /// it. `VELA_OFFICE_FILE` is a Word file that takes some time to draw,
    /// `VELA_OFFICE_SAMPLES` a folder with another .docx, `VELA_OFFICE_END_AFTER` the time in
    /// ms after which Office is ended (default 1000; about 300 ends it while it opens the file):
    /// `cargo test --lib an_ended_file_stays_failed -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn an_ended_file_stays_failed_and_leaves_no_question() {
        let file = PathBuf::from(std::env::var("VELA_OFFICE_FILE").unwrap());
        let other = std::fs::read_dir(std::env::var("VELA_OFFICE_SAMPLES").unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "docx")
                    && !path.to_string_lossy().contains("protected")
            })
            .unwrap();
        let version = |path: &Path| {
            let metadata = path.metadata().unwrap();
            (
                crate::utils::metadata_modified_time_unix_ms(&metadata),
                metadata.len(),
            )
        };
        let notes = |path: &Path| {
            let listed = resiliency_lists(OfficeApp::Word, KEY_READ)
                .iter()
                .flat_map(|list| list.enum_values().flatten().collect::<Vec<_>>())
                .filter(|(_, value)| names_file(&value.bytes, path))
                .count();
            let recovery = resiliency_keys(OfficeApp::Word, KEY_READ)
                .iter()
                .filter_map(|key| key.open_subkey("DocumentRecovery").ok())
                .flat_map(|recovery| {
                    recovery
                        .enum_keys()
                        .flatten()
                        .filter_map(|name| recovery.open_subkey(name).ok())
                        .collect::<Vec<_>>()
                })
                .filter(|entry| {
                    entry
                        .enum_values()
                        .flatten()
                        .any(|(_, value)| names_file(&value.bytes, path))
                })
                .count();
            listed + recovery
        };
        let drawing = |path: &Path, done_if: &Path| Drawing {
            path: path.to_path_buf(),
            done_if: done_if.to_path_buf(),
            since: filetime(unsafe { GetSystemTimeAsFileTime() }),
        };
        let directory = tempfile::tempdir().unwrap();
        let done_if = directory.path().join("page.png");
        let other_done_if = directory.path().join("other.png");

        let _apartment = Apartment::enter();
        let shared = Shared::new();
        let mut instance = Some(Instance::start(OfficeApp::Word, &shared).unwrap());
        let process = instance.as_ref().unwrap().process.clone();
        let end_after = std::env::var("VELA_OFFICE_END_AFTER")
            .ok()
            .and_then(|text| text.parse().ok())
            .unwrap_or(1000);
        let ender = {
            let process = process.clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(end_after));
                end_hidden(&process)
            })
        };
        let started = Instant::now();
        let page = job(
            OfficeApp::Word,
            &shared,
            &mut instance,
            &drawing(&file, &done_if),
            384,
            version(&file),
        );
        println!(
            "ended during the job: {} after {} ms: {:?}",
            ender.join().unwrap(),
            started.elapsed().as_millis(),
            page.as_ref().map(|_| ())
        );
        assert!(page.is_err() && instance.is_none());
        println!("notes about the file after the end: {}", notes(&file));

        let again = job(
            OfficeApp::Word,
            &shared,
            &mut instance,
            &drawing(&file, &done_if),
            384,
            version(&file),
        );
        println!("same version again: {:?}", again.as_ref().map(|_| ()));
        assert!(
            matches!(again, Err(Failure::Lasting(error)) if error == "Office failed on this file")
        );

        let started = Instant::now();
        let page = job(
            OfficeApp::Word,
            &shared,
            &mut instance,
            &drawing(&other, &other_done_if),
            384,
            version(&other),
        );
        println!(
            "next file with a new Word: {:?} in {} ms",
            page.as_ref().map(|page| (page.width(), page.height())),
            started.elapsed().as_millis()
        );
        assert!(page.is_ok());
        let notes_left = notes(&file);
        println!("notes about the file after the new Word started: {notes_left}");
        assert_eq!(notes_left, 0);
        instance.unwrap().quit(&shared);
    }

    /// A file Word disabled after a crash is not opened, and Vela removes Word's note about
    /// it once Vela ended Word on it. `VELA_OFFICE_FILE` must be listed under Word's
    /// `Resiliency\DisabledItems`:
    /// `cargo test --lib office_notes_about_an_ended_file_go -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn office_notes_about_an_ended_file_go() {
        let file = PathBuf::from(std::env::var("VELA_OFFICE_FILE").unwrap());
        assert!(is_disabled(OfficeApp::Word, &file));
        let metadata = file.metadata().unwrap();
        let version = (
            crate::utils::metadata_modified_time_unix_ms(&metadata),
            metadata.len(),
        );
        let shared = Shared::new();
        let done_if = file.with_extension("never.png");
        let drawing = Drawing {
            path: file.clone(),
            done_if,
            since: 0,
        };
        let refused = job(OfficeApp::Word, &shared, &mut None, &drawing, 384, version);
        assert!(
            matches!(refused, Err(Failure::Now(error)) if error == "Office disabled this file after an error")
        );
        forget_drawing(OfficeApp::Word, &drawing);
        assert!(!is_disabled(OfficeApp::Word, &file));
        let recovery_entries = resiliency_keys(OfficeApp::Word, KEY_READ)
            .iter()
            .filter_map(|key| key.open_subkey("DocumentRecovery").ok())
            .flat_map(|recovery| recovery.enum_keys().flatten().collect::<Vec<_>>())
            .count();
        assert_eq!(recovery_entries, 0);
    }
}
