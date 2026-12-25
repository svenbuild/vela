// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

//! The shared thumbnail cache from the freedesktop.org thumbnail spec
//! (`$XDG_CACHE_HOME/thumbnails`), so Vela, Thunar, Dolphin and Nautilus reuse each other's
//! thumbnails, and the thumbnailers other programs install (`*.thumbnailer` files) for videos,
//! PDFs and other types. Where none is installed, Vela brings its own, when their programs are
//! there: a frame of a video (ffmpegthumbnailer), page 1 of a PDF (Poppler) and page 1 of an
//! Office file (LibreOffice).

use std::collections::HashMap;
use std::fs;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

use image::DynamicImage;
use md5::{Digest, Md5};
use once_cell::sync::Lazy;

use crate::process_runner::{CapturedOutput, ProcessRunError};
use crate::thumbnailer_home::Template;
use crate::utils::{open_regular_file, unescape_mount_field};

/// Folder name and largest edge of each size, smallest first.
const SIZES: [(&str, u32); 4] = [
    ("normal", 128),
    ("large", 256),
    ("x-large", 512),
    ("xx-large", 1024),
];
const FAIL_FOLDER: &str = concat!("fail/vela-", env!("CARGO_PKG_VERSION"));
const FAILED_BEFORE: &str = "Thumbnailer failed for this file before";
const URI_KEY: &str = "Thumb::URI";
const MTIME_KEY: &str = "Thumb::MTime";
const SIZE_KEY: &str = "Thumb::Size";
const SOFTWARE_KEY: &str = "Software";
const SOFTWARE: &str = "Vela";
const THUMBNAILER_GROUP: &str = "[Thumbnailer Entry]";
const THUMBNAILER_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_RUNNING_THUMBNAILERS: usize = 2;
/// Log output kept from a thumbnailer; it is stopped when it writes more.
const MAX_THUMBNAILER_LOG_BYTES: u64 = 64 * 1024;
/// Limits for the image a thumbnailer writes.
const MAX_OUTPUT_FILE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_OUTPUT_EDGE: u32 = 4096;
const MAX_OUTPUT_DECODE_BYTES: u64 = 128 * 1024 * 1024;
const MOUNTS_REFRESH_INTERVAL: Duration = Duration::from_secs(5);

/// The shared cache folder, `None` when there is no home or cache folder.
pub fn cache_root() -> Option<PathBuf> {
    dirs::cache_dir().map(|cache| cache.join("thumbnails"))
}

/// The `file://` URI as GLib builds it, so the hash matches the other file managers.
pub fn file_uri(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    const SAFE: &[u8] = b"!$&'()*+,-./:=@_~";
    let mut uri = String::from("file://");
    for byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || SAFE.contains(byte) {
            uri.push(*byte as char);
        } else {
            uri.push_str(&format!("%{:02X}", byte));
        }
    }
    uri
}

pub fn uri_hash(uri: &str) -> String {
    Md5::digest(uri.as_bytes())
        .iter()
        .map(|byte| format!("{:02x}", byte))
        .collect()
}

/// The smallest size that is at least `max_dimension`, or the largest one.
pub fn size_for(max_dimension: u32) -> (&'static str, u32) {
    SIZES
        .iter()
        .copied()
        .find(|(_, size)| *size >= max_dimension)
        .unwrap_or(SIZES[SIZES.len() - 1])
}

/// What a thumbnail must record about its source to count as current.
pub struct Source {
    pub path: PathBuf,
    /// Where the opened file really is, read from its handle. The mount check and the
    /// thumbnailer both use this, so they see the same file.
    real_path: PathBuf,
    uri: String,
    hash: String,
    /// `None` when the file system gives no modification time; such files get no shared
    /// thumbnail, because it could never be checked.
    mtime: Option<u64>,
    size: u64,
}

impl Source {
    /// Fails when the file cannot be read, so a cached thumbnail never shows a file the user
    /// has no access to.
    pub fn new(path: &Path) -> Result<Self, String> {
        use std::os::fd::AsRawFd;
        let file = open_regular_file(path, true)
            .map_err(|error| format!("Failed to open file: {error}"))?;
        let real_path = fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))
            .map_err(|error| format!("Failed to resolve file: {error}"))?;
        let metadata = file
            .metadata()
            .map_err(|error| format!("Failed to read file metadata: {error}"))?;
        let mtime = metadata
            .modified()
            .ok()
            .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_secs());
        let uri = file_uri(path);
        Ok(Self {
            path: path.to_path_buf(),
            real_path,
            hash: uri_hash(&uri),
            uri,
            mtime,
            size: metadata.len(),
        })
    }

    fn thumbnail_path(&self, root: &Path, folder: &str) -> PathBuf {
        root.join(folder).join(format!("{}.png", self.hash))
    }

    fn is_described_by(&self, text: &HashMap<String, String>) -> bool {
        let Some(mtime) = self.mtime else {
            return false;
        };
        text.get(URI_KEY) == Some(&self.uri)
            && text.get(MTIME_KEY) == Some(&mtime.to_string())
            && text
                .get(SIZE_KEY)
                .is_none_or(|size| *size == self.size.to_string())
    }
}

/// Reads the tEXt and iTXt chunks of a PNG without decoding the image.
pub fn read_text_chunks(path: &Path) -> Result<HashMap<String, String>, String> {
    let file = fs::File::open(path).map_err(|error| error.to_string())?;
    let reader = png::Decoder::new(BufReader::new(file))
        .read_info()
        .map_err(|error| error.to_string())?;
    let info = reader.info();
    let mut text: HashMap<String, String> = info
        .uncompressed_latin1_text
        .iter()
        .map(|chunk| (chunk.keyword.clone(), chunk.text.clone()))
        .collect();
    for chunk in &info.utf8_text {
        if let Ok(value) = chunk.get_text() {
            text.insert(chunk.keyword.clone(), value);
        }
    }
    Ok(text)
}

fn is_current(thumbnail: &Path, source: &Source) -> bool {
    read_text_chunks(thumbnail).is_ok_and(|text| source.is_described_by(&text))
}

/// A current thumbnail with at least `max_dimension` pixels on its longer edge.
pub fn find_cached(root: &Path, source: &Source, max_dimension: u32) -> Option<PathBuf> {
    let (_, needed_size) = size_for(max_dimension);
    SIZES
        .iter()
        .filter(|(_, size)| *size >= needed_size)
        .map(|(folder, _)| source.thumbnail_path(root, folder))
        .find(|thumbnail| is_current(thumbnail, source))
}

pub fn has_failed(root: &Path, source: &Source) -> bool {
    is_current(&source.thumbnail_path(root, FAIL_FOLDER), source)
}

fn encode_png(
    image: &DynamicImage,
    source: &Source,
    path: &Path,
    compression: png::Compression,
) -> Result<(), String> {
    let mtime = source.mtime.ok_or("The file has no modification time")?;
    let rgba = image.to_rgba8();
    let file = fs::File::create(path).map_err(|error| error.to_string())?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), rgba.width(), rgba.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(compression);
    for (key, value) in [
        (URI_KEY, source.uri.clone()),
        (MTIME_KEY, mtime.to_string()),
        (SIZE_KEY, source.size.to_string()),
        (SOFTWARE_KEY, SOFTWARE.to_string()),
    ] {
        encoder
            .add_text_chunk(key.to_string(), value)
            .map_err(|error| error.to_string())?;
    }
    let mut writer = encoder.write_header().map_err(|error| error.to_string())?;
    writer
        .write_image_data(rgba.as_raw())
        .map_err(|error| error.to_string())?;
    writer.finish().map_err(|error| error.to_string())
}

/// Writes the PNG next to its final place and renames it, so readers never see half a file.
fn write_thumbnail(
    image: &DynamicImage,
    source: &Source,
    path: &Path,
    compression: png::Compression,
) -> Result<(), String> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let folder = path.parent().ok_or("Invalid thumbnail path")?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)
        .map_err(|error| format!("Failed to create thumbnail folder: {error}"))?;
    let temporary = tempfile::Builder::new()
        .prefix(".vela-")
        .suffix(".png")
        .tempfile_in(folder)
        .map_err(|error| format!("Failed to create thumbnail: {error}"))?;
    encode_png(image, source, temporary.path(), compression)?;
    fs::set_permissions(temporary.path(), fs::Permissions::from_mode(0o600))
        .map_err(|error| error.to_string())?;
    temporary
        .persist(path)
        .map_err(|error| format!("Failed to save thumbnail: {error}"))?;
    Ok(())
}

/// Saves `image` in the size folder for `max_dimension`, scaled down to fit it.
pub fn store(
    root: &Path,
    source: &Source,
    image: &DynamicImage,
    max_dimension: u32,
) -> Result<PathBuf, String> {
    store_compressed(root, source, image, max_dimension, png::Compression::Fast)
}

fn store_compressed(
    root: &Path,
    source: &Source,
    image: &DynamicImage,
    max_dimension: u32,
    compression: png::Compression,
) -> Result<PathBuf, String> {
    let (folder, size) = size_for(max_dimension);
    let image = if image.width() > size || image.height() > size {
        image.thumbnail(size, size)
    } else {
        image.clone()
    };
    let path = source.thumbnail_path(root, folder);
    write_thumbnail(&image, source, &path, compression)?;
    Ok(path)
}

/// Saves `image` in every size. Only the one for `max_dimension` has to succeed. The stronger
/// compression makes the four files less than half as large, for about 30 ms more.
fn store_all_sizes(
    root: &Path,
    source: &Source,
    image: &DynamicImage,
    max_dimension: u32,
) -> Result<PathBuf, String> {
    let store = |size| store_compressed(root, source, image, size, png::Compression::Balanced);
    let requested = store(max_dimension)?;
    for (_, size) in SIZES {
        if size != size_for(max_dimension).1 {
            if let Err(error) = store(size) {
                log::warn!("Failed to store the {size} px thumbnail: {error}");
            }
        }
    }
    Ok(requested)
}

fn record_failure(root: &Path, source: &Source) {
    let marker = DynamicImage::new_rgba8(1, 1);
    let path = source.thumbnail_path(root, FAIL_FOLDER);
    let _ = write_thumbnail(&marker, source, &path, png::Compression::Fast);
}

#[derive(Debug, PartialEq)]
pub struct Thumbnailer {
    try_exec: Option<String>,
    exec: String,
    mime_types: Vec<String>,
    built_in: Option<BuiltIn>,
}

/// LibreOffice starts slowly, the more so with a new profile for every file.
const OFFICE_TIMEOUT: Duration = Duration::from_secs(60);

const VIDEO_MIME_TYPES: &[&str] = &[
    "video/mp4",
    "video/x-m4v",
    "video/quicktime",
    "video/x-matroska",
    "video/webm",
    "video/x-msvideo",
    "video/x-ms-wmv",
    "video/mpeg",
    "video/x-flv",
    "video/3gpp",
    "video/mp2t",
    "video/ogg",
];

const OFFICE_MIME_TYPES: &[&str] = &[
    "application/msword",
    "application/rtf",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    "application/vnd.oasis.opendocument.text",
    "application/vnd.ms-excel",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    "application/vnd.oasis.opendocument.spreadsheet",
    "application/vnd.ms-powerpoint",
    "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    "application/vnd.oasis.opendocument.presentation",
];

/// A thumbnailer of Vela's own, used when no installed one handles the file type.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BuiltIn {
    /// A frame at 10 % of a video, by `ffmpegthumbnailer`.
    Video,
    /// Page 1 of a PDF, drawn by `pdftoppm` (Poppler).
    Pdf,
    /// Page 1 of a document, sheet or presentation, drawn by LibreOffice, as Microsoft Office
    /// does it on Windows. Follows the setting "Office previews".
    Office,
}

impl BuiltIn {
    fn program(self) -> &'static str {
        match self {
            Self::Video => "ffmpegthumbnailer",
            Self::Pdf => "pdftoppm",
            Self::Office => "soffice",
        }
    }

    fn timeout(self) -> Duration {
        match self {
            Self::Video | Self::Pdf => THUMBNAILER_TIMEOUT,
            Self::Office => OFFICE_TIMEOUT,
        }
    }

    /// Name and contents of a file for the program to prepare its home folder with, for the
    /// programs that take long to do so.
    fn sample(self) -> Option<(&'static str, &'static [u8])> {
        match self {
            Self::Video => None,
            // Its font is not embedded, as in the files that make Poppler look for one.
            Self::Pdf => Some(("sample.pdf", include_bytes!("thumbnailer-sample.pdf"))),
            Self::Office => Some(("sample.txt", b"Vela\n")),
        }
    }

    fn thumbnailer(self) -> Thumbnailer {
        let mime_types: &[&str] = match self {
            Self::Video => VIDEO_MIME_TYPES,
            Self::Pdf => &["application/pdf"],
            Self::Office => OFFICE_MIME_TYPES,
        };
        Thumbnailer {
            try_exec: Some(self.program().to_string()),
            exec: String::new(),
            mime_types: mime_types.iter().map(ToString::to_string).collect(),
            built_in: Some(self),
        }
    }

    /// The arguments for `input` and the file the program writes into `folder`.
    fn args(self, input: &Path, folder: &Path, size: u32) -> (Vec<String>, PathBuf) {
        let input = input.to_string_lossy().into_owned();
        match self {
            Self::Video => {
                let output = folder.join("thumbnail.png");
                let args = vec![
                    "-i".to_string(),
                    input,
                    "-o".to_string(),
                    output.to_string_lossy().into_owned(),
                    "-s".to_string(),
                    size.to_string(),
                ];
                (args, output)
            }
            Self::Pdf => {
                let output = folder.join("thumbnail.png");
                let args = ["-png", "-f", "1", "-l", "1", "-singlefile", "-scale-to"]
                    .map(String::from)
                    .into_iter()
                    .chain([
                        size.to_string(),
                        input,
                        // pdftoppm adds ".png" itself.
                        folder.join("thumbnail").to_string_lossy().into_owned(),
                    ])
                    .collect();
                (args, output)
            }
            Self::Office => {
                // LibreOffice names its output after the input and writes page 1 for "png".
                let stem = Path::new(&input)
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let output = folder.join(format!("{stem}.png"));
                let profile = format!(
                    "-env:UserInstallation={}",
                    file_uri(&folder.join("profile"))
                );
                let folder = folder.to_string_lossy().into_owned();
                let args = [
                    "--headless",
                    "--norestore",
                    "--nolockcheck",
                    "--nologo",
                    "--nodefault",
                ]
                .map(String::from)
                .into_iter()
                .chain([profile])
                .chain(["--convert-to", "png", "--outdir"].map(String::from))
                .chain([folder, input])
                .collect();
                (args, output)
            }
        }
    }
}

/// Reads a `.thumbnailer` file (desktop entry syntax).
pub fn parse_thumbnailer(content: &str) -> Option<Thumbnailer> {
    let mut in_group = false;
    let mut values = HashMap::new();
    for line in content.lines().map(str::trim) {
        if line.starts_with('[') {
            in_group = line == THUMBNAILER_GROUP;
        } else if in_group && !line.starts_with('#') {
            if let Some((key, value)) = line.split_once('=') {
                values.insert(key.trim(), value.trim());
            }
        }
    }
    let exec = values.get("Exec").filter(|exec| !exec.is_empty())?;
    let mime_types: Vec<String> = values
        .get("MimeType")?
        .split(';')
        .map(str::trim)
        .filter(|mime_type| !mime_type.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    Some(Thumbnailer {
        try_exec: values.get("TryExec").map(|value| value.to_string()),
        exec: exec.to_string(),
        mime_types,
        built_in: None,
    })
}

/// Undoes the escapes every desktop entry string value may hold (`\s`, `\n`, `\t`, `\r`,
/// `\\`). Other backslashes stay for the quoting rules of `Exec`.
fn unescape_value(value: &str) -> String {
    let mut unescaped = String::new();
    let mut chars = value.chars();
    while let Some(character) = chars.next() {
        if character != '\\' {
            unescaped.push(character);
            continue;
        }
        match chars.next() {
            Some('s') => unescaped.push(' '),
            Some('n') => unescaped.push('\n'),
            Some('t') => unescaped.push('\t'),
            Some('r') => unescaped.push('\r'),
            Some('\\') => unescaped.push('\\'),
            Some(other) => {
                unescaped.push('\\');
                unescaped.push(other);
            }
            None => unescaped.push('\\'),
        }
    }
    unescaped
}

/// Splits an `Exec` value into arguments, with the escape and quoting rules of desktop
/// entries.
pub fn split_exec(exec: &str) -> Vec<String> {
    let exec = unescape_value(exec);
    let mut args = Vec::new();
    let mut current = String::new();
    let mut has_arg = false;
    let mut in_quotes = false;
    let mut chars = exec.chars();
    while let Some(character) = chars.next() {
        match character {
            '"' => {
                in_quotes = !in_quotes;
                has_arg = true;
            }
            '\\' if in_quotes => {
                if let Some(escaped) = chars.next() {
                    current.push(escaped);
                }
            }
            ' ' | '\t' if !in_quotes => {
                if has_arg {
                    args.push(std::mem::take(&mut current));
                    has_arg = false;
                }
            }
            _ => {
                current.push(character);
                has_arg = true;
            }
        }
    }
    if has_arg {
        args.push(current);
    }
    args
}

/// Fills in `%i` (input path), `%u` (input URI), `%o` (output path), `%s` (size) and `%%`.
pub fn expand_args(
    args: &[String],
    input: &Path,
    uri: &str,
    output: &Path,
    size: u32,
) -> Vec<String> {
    args.iter()
        .map(|arg| {
            let mut expanded = String::new();
            let mut chars = arg.chars();
            while let Some(character) = chars.next() {
                if character != '%' {
                    expanded.push(character);
                    continue;
                }
                match chars.next() {
                    Some('i') => expanded.push_str(&input.to_string_lossy()),
                    Some('u') => expanded.push_str(uri),
                    Some('o') => expanded.push_str(&output.to_string_lossy()),
                    Some('s') => expanded.push_str(&size.to_string()),
                    Some('%') => expanded.push('%'),
                    Some(other) => {
                        expanded.push('%');
                        expanded.push(other);
                    }
                    None => expanded.push('%'),
                }
            }
            expanded
        })
        .collect()
}

/// `$XDG_DATA_HOME/thumbnailers` first, then each `$XDG_DATA_DIRS` entry.
fn thumbnailer_folders() -> Vec<PathBuf> {
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| dirs::home_dir().map(|home| home.join(".local/share")));
    let data_dirs = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".to_string());
    data_home
        .into_iter()
        .chain(data_dirs.split(':').map(PathBuf::from))
        .map(|folder| folder.join("thumbnailers"))
        .collect()
}

/// Installed thumbnailers. A file name found in an earlier folder hides later ones.
static THUMBNAILERS: Lazy<Vec<Thumbnailer>> = Lazy::new(|| {
    let mut seen_names = std::collections::HashSet::new();
    let mut thumbnailers = Vec::new();
    for folder in thumbnailer_folders() {
        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        paths.sort();
        for path in paths {
            if path
                .extension()
                .is_none_or(|extension| extension != "thumbnailer")
            {
                continue;
            }
            if !seen_names.insert(path.file_name().map(|name| name.to_os_string())) {
                continue;
            }
            let Some(thumbnailer) = fs::read_to_string(&path)
                .ok()
                .and_then(|content| parse_thumbnailer(&content))
            else {
                continue;
            };
            let program = thumbnailer
                .try_exec
                .clone()
                .or_else(|| split_exec(&thumbnailer.exec).into_iter().next());
            if program.is_some_and(|program| crate::sandbox::find_program(&program).is_some()) {
                thumbnailers.push(thumbnailer);
            }
        }
    }
    // After the installed ones, which win for the same type.
    for built_in in [BuiltIn::Video, BuiltIn::Pdf, BuiltIn::Office] {
        if crate::sandbox::find_program(built_in.program()).is_some() {
            thumbnailers.push(built_in.thumbnailer());
        }
    }
    thumbnailers
});

/// Whether an installed thumbnailer handles this type of file. Looks at the name only.
pub fn has_thumbnailer(path: &Path) -> bool {
    find_thumbnailer(path).is_some()
}

fn find_thumbnailer(path: &Path) -> Option<&'static Thumbnailer> {
    let mime_types: Vec<String> = mime_guess::from_path(path)
        .iter()
        .map(|mime| mime.essence_str().to_ascii_lowercase())
        .collect();
    THUMBNAILERS.iter().find(|thumbnailer| {
        thumbnailer
            .mime_types
            .iter()
            .any(|mime_type| mime_types.contains(mime_type))
    })
}

/// Allows at most `MAX_RUNNING_THUMBNAILERS` thumbnailer processes at a time.
struct RunningSlot;

static RUNNING_THUMBNAILERS: Lazy<(Mutex<usize>, Condvar)> =
    Lazy::new(|| (Mutex::new(0), Condvar::new()));

impl RunningSlot {
    fn acquire() -> Self {
        let (count, available) = &*RUNNING_THUMBNAILERS;
        let mut running = count.lock().unwrap_or_else(|error| error.into_inner());
        while *running >= MAX_RUNNING_THUMBNAILERS {
            running = available
                .wait(running)
                .unwrap_or_else(|error| error.into_inner());
        }
        *running += 1;
        RunningSlot
    }
}

impl Drop for RunningSlot {
    fn drop(&mut self) {
        let (count, available) = &*RUNNING_THUMBNAILERS;
        let mut running = count.lock().unwrap_or_else(|error| error.into_inner());
        *running -= 1;
        available.notify_one();
    }
}

#[derive(Debug)]
enum ThumbnailerError {
    /// The thumbnailer ran and could not make a thumbnail for this file.
    Failed(String),
    /// Something else went wrong (could not start, timeout, …); worth trying again later.
    Unavailable(String),
}

impl ThumbnailerError {
    fn message(self) -> String {
        match self {
            Self::Failed(message) | Self::Unavailable(message) => message,
        }
    }
}

/// Reads the thumbnailer's image, refusing links, FIFOs and sizes no thumbnail needs.
fn read_output_image(output: &Path) -> Result<DynamicImage, String> {
    let file = open_regular_file(output, false)
        .map_err(|error| format!("Thumbnailer output is not usable: {error}"))?;
    let length = file.metadata().map_err(|error| error.to_string())?.len();
    if length > MAX_OUTPUT_FILE_BYTES {
        return Err("Thumbnailer output is too large".to_string());
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_OUTPUT_EDGE);
    limits.max_image_height = Some(MAX_OUTPUT_EDGE);
    limits.max_alloc = Some(MAX_OUTPUT_DECODE_BYTES);
    let mut reader = image::ImageReader::new(BufReader::new(file))
        .with_guessed_format()
        .map_err(|error| error.to_string())?;
    reader.limits(limits);
    reader
        .decode()
        .map_err(|error| format!("Thumbnailer output is not a usable image: {error}"))
}

fn run_program(command: Command, timeout: Duration) -> Result<CapturedOutput, ProcessRunError> {
    crate::process_runner::run_command_captured_until(
        command,
        None,
        timeout,
        MAX_THUMBNAILER_LOG_BYTES,
        &|| false,
    )
}

/// What the program sets up at every start in its home folder, when that takes long.
fn home_template(built_in: BuiltIn) -> Option<Template> {
    built_in.sample()?;
    let program = crate::sandbox::find_program(built_in.program())?;
    let root = crate::thumbnailer_home::templates_root()?;
    let version = home_version(&program);
    Template::find(&root, built_in.program(), &version, move |home| {
        let _slot = RunningSlot::acquire();
        set_up_home(built_in, &program, home)
    })
}

/// Lets the program set up its home folder with a sample file, and removes that file again.
fn set_up_home(built_in: BuiltIn, program: &Path, home: &Path) -> Result<(), String> {
    let (sample_name, sample) = built_in.sample().ok_or("No sample file")?;
    let sample_path = home.join(sample_name);
    fs::write(&sample_path, sample).map_err(|error| error.to_string())?;
    let (args, output) = built_in.args(&sample_path, home, SIZES[0].1);
    let mut command = crate::sandbox::command(program, &[], Some(home));
    command.args(args);
    let result = run_program(command, built_in.timeout())
        .map_err(|error| error.describe(built_in.program()))?;
    if !result.is_success() {
        return Err(result.error_text());
    }
    fs::remove_file(sample_path)
        .and_then(|()| fs::remove_file(output))
        .map_err(|error| error.to_string())
}

/// Changes with the program, the font settings and the language, which all affect what a
/// program sets up.
fn home_version(program: &Path) -> String {
    let files = [
        program,
        Path::new("/etc/fonts/fonts.conf"),
        Path::new("/etc/fonts/conf.d"),
    ]
    .map(|path| {
        let modified = fs::metadata(path).and_then(|metadata| metadata.modified());
        (path.canonicalize().ok(), modified.ok())
    });
    let language = ["LANG", "LANGUAGE", "LC_ALL", "LC_CTYPE"].map(std::env::var_os);
    uri_hash(&format!("{files:?} {language:?}"))
}

fn run_thumbnailer(
    thumbnailer: &Thumbnailer,
    source: &Source,
    size: u32,
) -> Result<DynamicImage, ThumbnailerError> {
    let mut template = thumbnailer.built_in.and_then(home_template);
    let result = run_in_new_home(thumbnailer, source, size, &mut template);
    let Some(template) = template else {
        return result;
    };
    if result.is_ok() {
        template.mark_as_working();
        return result;
    }
    if template.is_known_to_work() {
        return result;
    }
    // A damaged template must not make this file count as one that has no preview.
    let result = run_in_new_home(thumbnailer, source, size, &mut None);
    if result.is_ok() {
        template.discard();
    }
    result
}

/// Runs the program with a home folder of its own, prepared with `template`. When that fails, the
/// home folder is empty and `template` is `None` afterwards.
fn run_in_new_home(
    thumbnailer: &Thumbnailer,
    source: &Source,
    size: u32,
    template: &mut Option<Template>,
) -> Result<DynamicImage, ThumbnailerError> {
    let output_folder = crate::sandbox::private_folder(&std::env::temp_dir(), "vela-thumbnail-")
        .map_err(|error| ThumbnailerError::Unavailable(error.to_string()))?;
    let (args, output) = match thumbnailer.built_in {
        Some(built_in) => {
            let (args, output) = built_in.args(&source.real_path, output_folder.path(), size);
            let args = std::iter::once(built_in.program().to_string())
                .chain(args)
                .collect();
            (args, output)
        }
        None => {
            let output = output_folder.path().join("thumbnail.png");
            let args = expand_args(
                &split_exec(&thumbnailer.exec),
                &source.real_path,
                &file_uri(&source.real_path),
                &output,
                size,
            );
            (args, output)
        }
    };
    let (program, program_args) = args
        .split_first()
        .ok_or_else(|| ThumbnailerError::Unavailable("Thumbnailer has no command".to_string()))?;
    let program_path = crate::sandbox::find_program(program)
        .ok_or_else(|| ThumbnailerError::Unavailable(format!("{program} is not installed")))?;
    let font_cache = match template.as_ref().map(|it| it.fill(output_folder.path())) {
        Some(Ok(font_cache)) => font_cache,
        Some(Err(error)) => {
            log::warn!("Could not prepare a home folder for {program}: {error}");
            *template = None;
            None
        }
        None => None,
    };
    let mut readable = vec![source.real_path.as_path()];
    readable.extend(font_cache.as_deref());
    let mut command = crate::sandbox::command(&program_path, &readable, Some(output_folder.path()));
    command.args(program_args);

    let timeout = thumbnailer
        .built_in
        .map_or(THUMBNAILER_TIMEOUT, BuiltIn::timeout);
    let result = run_program(command, timeout).map_err(|error| match error {
        // A file Vela's own thumbnailer cannot draw in time would hold one of the two slots
        // again at every visit.
        ProcessRunError::TimedOut(_) if thumbnailer.built_in.is_some() => {
            ThumbnailerError::Failed(error.describe(program))
        }
        _ => ThumbnailerError::Unavailable(error.describe(program)),
    })?;
    if crate::sandbox::sandbox_failed(&result) {
        return Err(ThumbnailerError::Unavailable(result.error_text()));
    }
    if !result.is_success() {
        return Err(ThumbnailerError::Failed(format!(
            "{} failed: {}",
            program,
            result.error_text()
        )));
    }

    read_output_image(&output).map_err(ThumbnailerError::Failed)
}

/// A shared thumbnail for `path` from the cache, or made by an installed thumbnailer.
/// Errors when no thumbnailer handles the file or it failed before. Only a thumbnailer that
/// ran and failed is remembered as a failure; timeouts and start errors are tried again.
pub fn thumbnail_from_system(
    root: &Path,
    source: &Source,
    max_dimension: u32,
    office_previews: bool,
) -> Result<PathBuf, String> {
    if let Some(cached) = find_cached(root, source, max_dimension) {
        return Ok(cached);
    }
    let thumbnailer = find_thumbnailer(&source.path).ok_or("No thumbnailer for this file type")?;
    if thumbnailer.built_in == Some(BuiltIn::Office) && !office_previews {
        return Err("Office previews are off".to_string());
    }
    if has_failed(root, source) {
        return Err(FAILED_BEFORE.to_string());
    }
    draw_and_store(root, source, max_dimension, thumbnailer.built_in, |size| {
        run_thumbnailer(thumbnailer, source, size)
    })
}

/// Waits for a free slot, then stores what `draw` makes, unless another request has made the
/// picture meanwhile or failed.
fn draw_and_store(
    root: &Path,
    source: &Source,
    max_dimension: u32,
    built_in: Option<BuiltIn>,
    draw: impl FnOnce(u32) -> Result<DynamicImage, ThumbnailerError>,
) -> Result<PathBuf, String> {
    let _slot = RunningSlot::acquire();
    if let Some(cached) = find_cached(root, source, max_dimension) {
        return Ok(cached);
    }
    if has_failed(root, source) {
        return Err(FAILED_BEFORE.to_string());
    }
    match draw(size_for(max_dimension).1) {
        // LibreOffice draws the same picture whatever size is asked for.
        Ok(image) if built_in == Some(BuiltIn::Office) => {
            store_all_sizes(root, source, &image, max_dimension)
        }
        Ok(image) => store(root, source, &image, max_dimension),
        Err(error) => {
            if matches!(error, ThumbnailerError::Failed(_)) {
                record_failure(root, source);
            }
            Err(error.message())
        }
    }
}

/// File systems whose files must not leave thumbnails in the shared cache: encrypted ones,
/// and FUSE mounts, which include gocryptfs, encfs and cryfs.
fn is_private_file_system(file_system: &str) -> bool {
    file_system == "ecryptfs" || file_system == "fuse" || file_system.starts_with("fuse.")
}

/// Mount points of private file systems, from a `/proc/self/mounts` style text.
fn private_mount_points(mounts: &str) -> Vec<PathBuf> {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};

    mounts
        .lines()
        .filter_map(|line| {
            let mut fields = line.split(' ');
            let mount_point = fields.nth(1)?;
            let file_system = fields.next()?;
            is_private_file_system(file_system).then(|| {
                PathBuf::from(OsString::from_vec(unescape_mount_field(
                    mount_point.as_bytes(),
                )))
            })
        })
        .collect()
}

/// Private mount points and when they were read; `None` when the mount table is unreadable.
type PrivateMounts = (Instant, Option<Vec<PathBuf>>);

static PRIVATE_MOUNTS: Mutex<Option<PrivateMounts>> = Mutex::new(None);

impl Source {
    /// Whether the file is on an encrypted or FUSE mount. Re-reads the mounts every few
    /// seconds. When the mounts cannot be read, it counts as private.
    pub fn is_on_private_mount(&self) -> bool {
        let Ok(mut cached) = PRIVATE_MOUNTS.lock() else {
            return true;
        };
        let is_stale = cached
            .as_ref()
            .is_none_or(|(read_at, _)| read_at.elapsed() > MOUNTS_REFRESH_INTERVAL);
        if is_stale {
            let mount_points = fs::read_to_string("/proc/self/mounts")
                .ok()
                .map(|mounts| private_mount_points(&mounts));
            *cached = Some((Instant::now(), mount_points));
        }
        match cached.as_ref() {
            Some((_, Some(mount_points))) => mount_points
                .iter()
                .any(|mount| self.real_path.starts_with(mount)),
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_thumbnailers_name_the_file_their_program_writes() {
        let folder = Path::new("/tmp/out");
        let input = Path::new("/home/user/Report 2026.docx");

        let (args, output) = BuiltIn::Pdf.args(Path::new("/a/b.pdf"), folder, 256);
        assert_eq!(output, folder.join("thumbnail.png"));
        assert_eq!(args.last().map(String::as_str), Some("/tmp/out/thumbnail"));
        assert!(args.windows(2).any(|pair| pair == ["-scale-to", "256"]));

        let (args, output) = BuiltIn::Office.args(input, folder, 256);
        assert_eq!(output, folder.join("Report 2026.png"));
        assert_eq!(
            args.last().map(String::as_str),
            Some("/home/user/Report 2026.docx")
        );
        assert!(args.contains(&"-env:UserInstallation=file:///tmp/out/profile".to_string()));

        let (args, output) = BuiltIn::Video.args(Path::new("/a/b.mp4"), folder, 128);
        assert_eq!(output, folder.join("thumbnail.png"));
        assert_eq!(
            args,
            [
                "-i",
                "/a/b.mp4",
                "-o",
                "/tmp/out/thumbnail.png",
                "-s",
                "128"
            ]
        );
    }

    #[test]
    fn office_thumbnailer_runs_libreoffice_for_office_types() {
        let office = BuiltIn::Office.thumbnailer();
        assert!(office
            .mime_types
            .contains(&"application/msword".to_string()));
        assert_eq!(office.try_exec.as_deref(), Some("soffice"));
    }

    #[test]
    fn uri_is_escaped_like_glib_and_hashed_with_md5() {
        let uri = file_uri(Path::new("/home/user/My Photos/a#1[x]+ü.png"));
        assert_eq!(uri, "file:///home/user/My%20Photos/a%231%5Bx%5D+%C3%BC.png");
        // md5("file:///home/jens/photos/me.png") from the spec.
        assert_eq!(
            uri_hash("file:///home/jens/photos/me.png"),
            "c6ee772d9e49320e97ec29a7eb5b1697"
        );
    }

    #[test]
    fn size_folders_are_chosen_by_longer_edge() {
        assert_eq!(size_for(100), ("normal", 128));
        assert_eq!(size_for(256), ("large", 256));
        assert_eq!(size_for(384), ("x-large", 512));
        assert_eq!(size_for(5000), ("xx-large", 1024));
    }

    #[test]
    fn stored_thumbnail_has_text_chunks_and_goes_stale_when_file_changes() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("thumbnails");
        let file = temp.path().join("photo.jpg");
        fs::write(&file, b"source").unwrap();
        let source = Source::new(&file).unwrap();

        let image = DynamicImage::new_rgba8(900, 300);
        let path = store(&root, &source, &image, 384).unwrap();
        assert_eq!(
            path,
            root.join("x-large").join(format!("{}.png", source.hash))
        );
        assert_eq!(image::image_dimensions(&path).unwrap(), (512, 171));

        let text = read_text_chunks(&path).unwrap();
        assert_eq!(text[URI_KEY], file_uri(&file));
        assert_eq!(text[MTIME_KEY], source.mtime.unwrap().to_string());
        assert_eq!(text[SIZE_KEY], "6");
        assert_eq!(text[SOFTWARE_KEY], SOFTWARE);

        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );

        assert_eq!(find_cached(&root, &source, 384), Some(path.clone()));
        assert_eq!(find_cached(&root, &source, 100), Some(path.clone()));
        assert_eq!(find_cached(&root, &source, 600), None);

        let mut changed = Source::new(&file).unwrap();
        changed.mtime = changed.mtime.map(|mtime| mtime + 1);
        assert_eq!(find_cached(&root, &changed, 384), None);

        let mut resized = Source::new(&file).unwrap();
        resized.size += 1;
        assert_eq!(find_cached(&root, &resized, 384), None);

        let mut no_mtime = Source::new(&file).unwrap();
        no_mtime.mtime = None;
        assert_eq!(find_cached(&root, &no_mtime, 384), None);
        assert!(store(&root, &no_mtime, &image, 384).is_err());
    }

    #[test]
    fn unreadable_files_get_no_cached_thumbnail() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("private.jpg");
        fs::write(&file, b"source").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
        // root can read anything, so there is nothing to check there.
        if fs::File::open(&file).is_err() {
            assert!(Source::new(&file).is_err());
        }
    }

    #[test]
    fn private_mounts_are_found() {
        let mounts = "\
/dev/nvme0n1p2 / ext4 rw,relatime 0 0
gocryptfs /home/user/Vault\\040Docs fuse.gocryptfs rw,nosuid 0 0
/home/user/.Private /home/user/Private ecryptfs rw 0 0
encfs /mnt/a\\134b\\011\\303\\274\\9 fuse rw 0 0
tmpfs /tmp tmpfs rw 0 0
";
        assert_eq!(
            private_mount_points(mounts),
            [
                PathBuf::from("/home/user/Vault Docs"),
                PathBuf::from("/home/user/Private"),
                PathBuf::from("/mnt/a\\b\tü\\9")
            ]
        );
    }

    #[test]
    fn only_real_thumbnailer_failures_are_remembered() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("thumbnails");
        let file = temp.path().join("movie.mkv");
        fs::write(&file, b"x").unwrap();
        let source = Source::new(&file).unwrap();

        let missing = Thumbnailer {
            try_exec: None,
            exec: "vela-no-such-thumbnailer %i %o".to_string(),
            mime_types: Vec::new(),
            built_in: None,
        };
        assert!(matches!(
            run_thumbnailer(&missing, &source, 128),
            Err(ThumbnailerError::Unavailable(_))
        ));
        let failing = Thumbnailer {
            try_exec: None,
            exec: "false %i %o".to_string(),
            mime_types: Vec::new(),
            built_in: None,
        };
        assert!(matches!(
            run_thumbnailer(&failing, &source, 128),
            Err(ThumbnailerError::Failed(_))
        ));
        let not_an_image = Thumbnailer {
            try_exec: None,
            exec: "cp %i %o".to_string(),
            mime_types: Vec::new(),
            built_in: None,
        };
        assert!(matches!(
            run_thumbnailer(&not_an_image, &source, 128),
            Err(ThumbnailerError::Failed(_))
        ));
        assert!(!has_failed(&root, &source));
    }

    #[test]
    fn failures_are_remembered_per_file_version() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("movie.mkv");
        fs::write(&file, b"x").unwrap();
        let source = Source::new(&file).unwrap();
        assert!(!has_failed(temp.path(), &source));
        record_failure(temp.path(), &source);
        assert!(has_failed(temp.path(), &source));
        assert!(temp.path().join(FAIL_FOLDER).is_dir());
    }

    #[test]
    fn thumbnailer_files_are_parsed() {
        let content = "\
# comment
[Desktop Entry]
Exec=wrong
[Thumbnailer Entry]
TryExec=ffmpegthumbnailer
Exec=ffmpegthumbnailer -i %i -o %o -s %s -f
MimeType=video/mp4;Video/X-Matroska;;
";
        assert_eq!(
            parse_thumbnailer(content),
            Some(Thumbnailer {
                try_exec: Some("ffmpegthumbnailer".to_string()),
                exec: "ffmpegthumbnailer -i %i -o %o -s %s -f".to_string(),
                mime_types: vec!["video/mp4".to_string(), "video/x-matroska".to_string()],
                built_in: None,
            })
        );
        assert_eq!(
            parse_thumbnailer("[Thumbnailer Entry]\nMimeType=a/b;"),
            None
        );
        assert_eq!(parse_thumbnailer("[Other]\nExec=x\nMimeType=a/b;"), None);
    }

    #[test]
    fn exec_values_are_unescaped_like_desktop_entries() {
        assert_eq!(
            split_exec(r#"thumb\s--flag "a\\\\b" c\\d"#),
            ["thumb", "--flag", "a\\b", "c\\d"]
        );
    }

    #[test]
    fn exec_placeholders_are_expanded_per_argument() {
        let args = split_exec(r#"thumb --size=%s "%i" -o %o --uri %u "a \"b\"" 100%%"#);
        assert_eq!(
            args,
            [
                "thumb",
                "--size=%s",
                "%i",
                "-o",
                "%o",
                "--uri",
                "%u",
                "a \"b\"",
                "100%%"
            ]
        );
        let expanded = expand_args(
            &args,
            Path::new("/v/my movie.mkv"),
            "file:///v/my%20movie.mkv",
            Path::new("/tmp/out.png"),
            512,
        );
        assert_eq!(
            expanded,
            [
                "thumb",
                "--size=512",
                "/v/my movie.mkv",
                "-o",
                "/tmp/out.png",
                "--uri",
                "file:///v/my%20movie.mkv",
                "a \"b\"",
                "100%"
            ]
        );
    }

    #[test]
    fn a_prepared_home_does_not_change_the_picture() {
        let temp = tempfile::tempdir().unwrap();
        let rtf: &[u8] = br"{\rtf1{\fonttbl{\f0 Helvetica;}}\f0\fs48 Report 2026\par Page 1}";
        for (built_in, name, contents) in [
            (BuiltIn::Pdf, "a.pdf", BuiltIn::Pdf.sample().unwrap().1),
            (BuiltIn::Office, "a.rtf", rtf),
        ] {
            let Some(program) = crate::sandbox::find_program(built_in.program()) else {
                eprintln!("Skipped {name}: {} is not installed", built_in.program());
                continue;
            };
            let file = temp.path().join(name);
            fs::write(&file, contents).unwrap();
            let source = Source::new(&file).unwrap();
            let thumbnailer = built_in.thumbnailer();
            let expected = run_in_new_home(&thumbnailer, &source, 128, &mut None).unwrap();

            let root = temp.path().join("homes");
            let template = crate::thumbnailer_home::tests::new_template(&root, name, |home| {
                set_up_home(built_in, &program, home)
            });
            let home = tempfile::tempdir().unwrap();
            template.fill(home.path()).unwrap();
            let has_profile = home.path().join("profile/user").is_dir();
            assert_eq!(has_profile, built_in == BuiltIn::Office);
            let mut template = Some(template);
            let picture = run_in_new_home(&thumbnailer, &source, 128, &mut template).unwrap();
            assert_eq!(picture, expected, "{name}");
            assert!(template.is_some());
        }
    }

    #[test]
    fn thumbnailer_is_run_with_its_placeholders_filled_in() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("frame one.png");
        DynamicImage::new_rgba8(40, 20).save(&file).unwrap();
        let source = Source::new(&file).unwrap();

        let copying = Thumbnailer {
            try_exec: None,
            exec: "cp %i %o".to_string(),
            mime_types: Vec::new(),
            built_in: None,
        };
        let image = run_thumbnailer(&copying, &source, 256).unwrap();
        assert_eq!((image.width(), image.height()), (40, 20));

        let failing = Thumbnailer {
            try_exec: None,
            exec: "false %i %o".to_string(),
            mime_types: Vec::new(),
            built_in: None,
        };
        assert!(run_thumbnailer(&failing, &source, 256).is_err());
    }

    /// A cache folder, a file and the picture drawn for it.
    fn office_fixture() -> (tempfile::TempDir, PathBuf, PathBuf, DynamicImage) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("thumbnails");
        let file = temp.path().join("Report.docx");
        fs::write(&file, b"source").unwrap();
        (temp, root, file, DynamicImage::new_rgba8(850, 1100))
    }

    fn stored_folders(root: &Path, source: &Source) -> Vec<&'static str> {
        SIZES
            .iter()
            .map(|(folder, _)| *folder)
            .filter(|folder| is_current(&source.thumbnail_path(root, folder), source))
            .collect()
    }

    #[test]
    fn one_office_picture_serves_every_size_until_the_file_changes() {
        let (_temp, root, file, image) = office_fixture();
        let mut runs = 0;
        let mut request = |source: &Source, size| {
            draw_and_store(&root, source, size, Some(BuiltIn::Office), |_| {
                runs += 1;
                Ok(image.clone())
            })
            .unwrap()
        };
        let source = Source::new(&file).unwrap();
        for (folder, size) in [SIZES[1], SIZES[0], SIZES[2], SIZES[3]] {
            let path = request(&source, size);
            assert_eq!(path, source.thumbnail_path(&root, folder));
            let (width, height) = image::image_dimensions(&path).unwrap();
            assert_eq!(width.max(height), size);
            let text = read_text_chunks(&path).unwrap();
            assert_eq!(text[URI_KEY], file_uri(&file));
            assert_eq!(text[MTIME_KEY], source.mtime.unwrap().to_string());
            assert_eq!(text[SIZE_KEY], "6");
        }

        fs::write(&file, b"changed source").unwrap();
        let changed = Source::new(&file).unwrap();
        request(&changed, 128);
        request(&changed, 1024);
        assert_eq!(runs, 2);
        assert_eq!(stored_folders(&root, &changed).len(), SIZES.len());
    }

    #[test]
    fn other_thumbnailers_store_the_requested_size_only() {
        let (_temp, root, file, image) = office_fixture();
        let source = Source::new(&file).unwrap();
        for built_in in [Some(BuiltIn::Pdf), Some(BuiltIn::Video), None] {
            draw_and_store(&root, &source, 256, built_in, |_| Ok(image.clone())).unwrap();
            assert_eq!(stored_folders(&root, &source), ["large"]);
            fs::remove_dir_all(&root).unwrap();
        }
    }

    #[test]
    fn a_failed_extra_size_keeps_the_requested_picture() {
        let (_temp, root, file, image) = office_fixture();
        let source = Source::new(&file).unwrap();
        fs::create_dir(&root).unwrap();
        fs::write(root.join("normal"), b"not a folder").unwrap();
        let request = |size| {
            let office = Some(BuiltIn::Office);
            draw_and_store(&root, &source, size, office, |_| Ok(image.clone()))
        };
        assert_eq!(
            request(256),
            Ok(source.thumbnail_path(&root, "large")),
            "the other sizes may fail"
        );
        assert_eq!(
            stored_folders(&root, &source),
            ["large", "x-large", "xx-large"]
        );
        fs::remove_dir_all(root.join("large")).unwrap();
        fs::write(root.join("large"), b"not a folder").unwrap();
        fs::remove_dir_all(root.join("x-large")).unwrap();
        fs::remove_dir_all(root.join("xx-large")).unwrap();
        assert!(request(256).is_err());
    }

    #[test]
    fn a_request_that_waited_does_not_repeat_a_failure() {
        let (_temp, root, file, _image) = office_fixture();
        let source = Source::new(&file).unwrap();
        let request = || {
            draw_and_store(&root, &source, 256, Some(BuiltIn::Office), |_| {
                Err(ThumbnailerError::Failed("broken".to_string()))
            })
        };
        assert_ne!(request(), Err(FAILED_BEFORE.to_string()));
        assert_eq!(request(), Err(FAILED_BEFORE.to_string()));
    }

    #[test]
    fn a_request_that_waited_uses_the_picture_made_meanwhile() {
        let (_temp, root, file, image) = office_fixture();
        let source = Source::new(&file).unwrap();
        let runs = std::sync::atomic::AtomicUsize::new(0);
        // Leaves one slot, so the second request waits for the first one.
        let _slot = RunningSlot::acquire();
        std::thread::scope(|scope| {
            for size in [128, 1024] {
                let (root, source, image, runs) = (&root, &source, &image, &runs);
                scope.spawn(move || {
                    draw_and_store(root, source, size, Some(BuiltIn::Office), |_| {
                        runs.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(100));
                        Ok(image.clone())
                    })
                    .unwrap()
                });
            }
        });
        assert_eq!(runs.into_inner(), 1);
    }
}
