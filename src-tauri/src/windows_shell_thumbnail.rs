// SPDX-License-Identifier: GPL-3.0-or-later

//! Thumbnails from the handlers installed in Windows, the same pictures the Explorer shows
//! (Office, Visio, CAD viewers, HEIC and others). Files without a registered handler are
//! skipped without being read.

use std::{
    collections::HashMap,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::Path,
    sync::{mpsc, Condvar, Mutex},
    thread,
    time::Duration,
};

use image::{DynamicImage, RgbaImage};
use once_cell::sync::Lazy;
use windows::{
    core::HSTRING,
    Win32::{
        Foundation::SIZE,
        Graphics::Gdi::{
            CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
            BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
        },
        System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED},
        UI::Shell::{
            IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK,
            SIIGBF_THUMBNAILONLY,
        },
    },
};
use winreg::{
    enums::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER},
    RegKey,
};

// IThumbnailProvider and the older IExtractImage.
const HANDLER_KEYS: [&str; 2] = [
    "ShellEx\\{E357FCCD-A995-4576-B01F-234630154E96}",
    "ShellEx\\{BB2E617C-0920-11D1-9A0B-00C04FC2D6C1}",
];
// A handler that hangs (slow network drive, broken add-in) must not block the thumbnail queue.
const TIMEOUT: Duration = Duration::from_secs(15);
// Workers whose handler hangs keep running; past this many, new calls wait for a free place.
const MAX_WORKERS: usize = 4;

// A handler may return more than asked for; more than this is not a thumbnail.
const MAX_PIXELS: i64 = 4096 * 4096;

static WORKERS: Mutex<usize> = Mutex::new(0);
static WORKER_FREED: Condvar = Condvar::new();

/// One running shell call. Dropping it frees the place, also when the call panics.
struct Worker;

impl Worker {
    fn start() -> Result<Self, String> {
        let workers = WORKERS.lock().unwrap_or_else(|error| error.into_inner());
        let (mut workers, wait) = WORKER_FREED
            .wait_timeout_while(workers, TIMEOUT, |workers| *workers >= MAX_WORKERS)
            .unwrap_or_else(|error| error.into_inner());
        if wait.timed_out() {
            return Err("Shell thumbnail handlers are not answering".to_string());
        }
        *workers += 1;
        Ok(Self)
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        *WORKERS.lock().unwrap_or_else(|error| error.into_inner()) -= 1;
        WORKER_FREED.notify_one();
    }
}

static HANDLER_BY_EXTENSION: Lazy<Mutex<HashMap<String, bool>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));

fn registered(extension: &str) -> bool {
    let classes = RegKey::predef(HKEY_CLASSES_ROOT);
    let dotted = format!(".{extension}");
    let mut owners = vec![dotted.clone(), format!("SystemFileAssociations\\{dotted}")];
    // The default app the user picked can differ from the one in the extension key.
    if let Ok(prog_id) = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(format!(
            "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\FileExts\\{dotted}\\UserChoice"
        ))
        .and_then(|key| key.get_value::<String, _>("ProgId"))
    {
        owners.push(prog_id);
    }
    if let Ok(key) = classes.open_subkey(&dotted) {
        if let Ok(prog_id) = key.get_value::<String, _>("") {
            owners.push(prog_id);
        }
        if let Ok(kind) = key.get_value::<String, _>("PerceivedType") {
            owners.push(format!("SystemFileAssociations\\{kind}"));
        }
    }
    owners.iter().any(|owner| {
        HANDLER_KEYS
            .iter()
            .any(|handler| classes.open_subkey(format!("{owner}\\{handler}")).is_ok())
    })
}

/// Whether Windows has a thumbnail handler for the file's extension.
pub fn has_handler(path: &Path) -> bool {
    if crate::shell_blocklist::has_blocked_shell_extension(path) {
        return false;
    }
    let Some(extension) = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
    else {
        return false;
    };
    let Ok(mut known) = HANDLER_BY_EXTENSION.lock() else {
        return false;
    };
    *known
        .entry(extension)
        .or_insert_with_key(|extension| registered(extension))
}

/// Straight RGBA from the shell's BGRA pixels, which are premultiplied when they have alpha.
fn rgba_from_bgra(mut pixels: Vec<u8>) -> Vec<u8> {
    let has_alpha = pixels.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0);
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        if !has_alpha {
            pixel[3] = 255;
        } else if pixel[3] != 0 && pixel[3] != 255 {
            let alpha = u32::from(pixel[3]);
            for channel in &mut pixel[..3] {
                *channel = (u32::from(*channel) * 255 / alpha).min(255) as u8;
            }
        }
    }
    pixels
}

fn bitmap_pixels(bitmap: HBITMAP) -> Result<RgbaImage, String> {
    unsafe {
        let mut header = BITMAP::default();
        let read = GetObjectW(
            bitmap,
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut header as *mut BITMAP as *mut _),
        );
        let (width, height) = (header.bmWidth, header.bmHeight.abs());
        if read == 0 || width <= 0 || height <= 0 {
            return Err("Shell thumbnail has no pixels".to_string());
        }
        if i64::from(width) * i64::from(height) > MAX_PIXELS {
            return Err("Shell thumbnail is too large".to_string());
        }

        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // Negative: rows from the top.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; width as usize * height as usize * 4];
        let context = CreateCompatibleDC(None);
        let lines = GetDIBits(
            context,
            bitmap,
            0,
            height as u32,
            Some(pixels.as_mut_ptr() as *mut _),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(context);
        if lines != height {
            return Err("Failed to read the shell thumbnail".to_string());
        }
        RgbaImage::from_raw(width as u32, height as u32, rgba_from_bgra(pixels))
            .ok_or_else(|| "Shell thumbnail has the wrong size".to_string())
    }
}

fn extract(path: &Path, max_dimension: u32) -> Result<DynamicImage, String> {
    unsafe {
        let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let result = (|| {
            let factory: IShellItemImageFactory =
                SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None)
                    .map_err(|error| format!("Shell item: {error}"))?;
            let side = max_dimension as i32;
            let bitmap = factory
                .GetImage(
                    SIZE { cx: side, cy: side },
                    SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK,
                )
                .map_err(|error| format!("Shell thumbnail: {error}"))?;
            let pixels = bitmap_pixels(bitmap);
            let _ = DeleteObject(bitmap);
            pixels.map(DynamicImage::ImageRgba8)
        })();
        if initialized {
            CoUninitialize();
        }
        result
    }
}

/// The thumbnail Windows has for the file, at least `max_dimension` on its longer side when the
/// handler can give that.
pub fn thumbnail(path: &Path, max_dimension: u32) -> Result<DynamicImage, String> {
    let worker = Worker::start()?;
    let (sender, receiver) = mpsc::channel();
    // The shell does not parse forward slashes. Wide characters keep names that are not
    // valid Unicode.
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
    let path = std::path::PathBuf::from(std::ffi::OsString::from_wide(&wide));
    thread::Builder::new()
        .name("shell-thumbnail".to_string())
        .spawn(move || {
            let _worker = worker;
            let _ = sender.send(extract(&path, max_dimension));
        })
        .map_err(|error| format!("Failed to start the shell thumbnail: {error}"))?;
    receiver
        .recv_timeout(TIMEOUT)
        .map_err(|_| "Shell thumbnail timed out".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn premultiplied_pixels_become_straight_rgba() {
        // Blue 200 at half alpha, and a pixel without alpha next to it.
        let pixels = rgba_from_bgra(vec![100, 0, 0, 128, 0, 0, 0, 0]);
        assert_eq!(&pixels[..4], &[0, 0, 199, 128]);
        assert_eq!(&pixels[4..], &[0, 0, 0, 0]);
    }

    #[test]
    fn pixels_without_any_alpha_are_opaque() {
        assert_eq!(rgba_from_bgra(vec![1, 2, 3, 0]), vec![3, 2, 1, 255]);
    }

    #[test]
    fn plain_text_has_no_thumbnail_handler() {
        assert!(!has_handler(Path::new("notes.vela-test-no-handler")));
        assert!(!has_handler(Path::new("no-extension")));
    }

    #[test]
    fn the_shell_draws_a_png() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("red.png");
        image::RgbImage::from_pixel(64, 32, image::Rgb([255, 0, 0]))
            .save(&path)
            .unwrap();

        // Vela passes paths with forward slashes. Windows Server images on CI may have no
        // thumbnail service; then there is nothing to check.
        let forward = path.to_string_lossy().replace('\\', "/");
        let Ok(picture) = thumbnail(Path::new(&forward), 64) else {
            return;
        };
        let pixel = picture
            .to_rgba8()
            .get_pixel(picture.width() / 2, picture.height() / 2)
            .0;
        assert_eq!(pixel, [255, 0, 0, 255]);
    }
}
