// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::fs;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType as PngFilterType, PngEncoder};
use image::metadata::Orientation;
use image::{imageops::FilterType, DynamicImage, ImageDecoder, ImageReader, Limits};
use once_cell::sync::Lazy;
use sha2::{Digest, Sha256};

use crate::raw_image_preview::{decode_raw_image_preview, is_raw_image_path};

const IMAGE_THUMBNAIL_CACHE_DIR: &str = "image-thumbnails";
const THUMBNAIL_MAX_DIMENSION: u32 = 384;
// Callers may ask for more than the default, up to this (Quick View for files without a viewer).
const THUMBNAIL_LARGEST_DIMENSION: u32 = 1024;
const MAX_THUMBNAIL_CACHE_ITEM_COUNT: usize = 5000;
const MAX_THUMBNAIL_CACHE_SIZE_BYTES: u64 = 1024 * 1024 * 1024;
const THUMBNAIL_CACHE_LIMIT_CHECK_INTERVAL: usize = 100;
const MAX_THUMBNAIL_SOURCE_FILE_SIZE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_THUMBNAIL_SOURCE_DIMENSION: u32 = 32_768;
const MAX_THUMBNAIL_SOURCE_PIXELS: u64 = 50_000_000;
const MAX_THUMBNAIL_DECODE_ALLOCATION_BYTES: u64 = 192 * 1024 * 1024;
const MAX_ORIGINAL_IMAGE_THUMBNAIL_SOURCE_SIZE_BYTES: u64 = 512 * 1024;
const MAX_VIDEO_THUMBNAIL_CACHE_BYTES: usize = 2 * 1024 * 1024;
const IMAGE_THUMBNAIL_RESIZE_FILTER: FilterType = FilterType::Triangle;
const IMAGE_THUMBNAIL_PNG_COMPRESSION: CompressionType = CompressionType::Fast;
const IMAGE_THUMBNAIL_PNG_FILTER: PngFilterType = PngFilterType::Adaptive;
// The JPEG decoder asks for single bytes, which is much quicker from memory. Larger files are streamed.
const MAX_JPEG_SIZE_IN_MEMORY_BYTES: u64 = 32 * 1024 * 1024;
// The fast resize needs a copy with 4 bytes per pixel; larger pictures go without it.
const MAX_FAST_RESIZE_PIXELS: u64 = 9_000_000;
const RAW_IMAGE_VIEW_MAX_DIMENSION: u32 = 2560;
const RAW_IMAGE_VIEW_JPEG_QUALITY: u8 = 90;
const SHARED_PREVIEW_JPEG_QUALITY: u8 = 80;
/// Longest time for a preview on the LAN share page, then the visitor gets the original.
pub(crate) const SHARED_PREVIEW_MAX_TIME: Duration = Duration::from_secs(3);

static IMAGE_THUMBNAIL_CACHE_FILE_LOCK: Lazy<Mutex<()>> = Lazy::new(|| Mutex::new(()));
static IMAGE_THUMBNAIL_CACHE_MAINTENANCE: Lazy<Mutex<ThumbnailCacheMaintenanceState>> =
    Lazy::new(|| Mutex::new(ThumbnailCacheMaintenanceState::default()));
static TEMPORARY_THUMBNAIL_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
struct ThumbnailCacheStats {
    item_count: usize,
    size_bytes: u64,
}

#[derive(Default)]
struct ThumbnailCacheMaintenanceState {
    checked_once: bool,
    generated_since_check: usize,
}

fn normalize_thumbnail_max_dimension(max_dimension: Option<u32>) -> u32 {
    match max_dimension {
        Some(dimension) if dimension > 0 => dimension.min(THUMBNAIL_LARGEST_DIMENSION),
        _ => THUMBNAIL_MAX_DIMENSION,
    }
}

/// Page 1 of an Office file: drawn earlier, also with Office previews off, or drawn now by
/// Office. `None` when Office does not draw this file.
#[cfg(windows)]
fn office_page(
    source_path: &Path,
    page_path: &Path,
    version: (u64, u64),
    office_previews: OfficePreviews,
    online_only: bool,
) -> Result<Option<DynamicImage>, String> {
    use crate::windows_office_preview::{app_for, can_render, render_first_page};

    if app_for(source_path).is_none() {
        return Ok(None);
    }
    if let Ok(page) = image::open(page_path) {
        return Ok(Some(page));
    }
    if !office_previews.enabled || online_only || !can_render(source_path) {
        return Ok(None);
    }
    let dimension = office_page_dimension();
    // `None`: another request drew the page while this one waited.
    let page = match render_first_page(
        source_path,
        dimension,
        version,
        office_previews.first,
        page_path,
    )? {
        Some(page) => {
            if !crate::windows_office_preview::is_same_version(source_path, version) {
                return Err("The file changed".to_string());
            }
            store_cached_file(page_path, |temporary_path| {
                write_image_thumbnail(&page, temporary_path)
            })?;
            page
        }
        None => image::open(page_path)
            .map_err(|error| format!("Failed to read the Office preview: {error}"))?,
    };
    Ok(Some(page))
}

/// Preview sizes asked for Office files in this session.
#[cfg(windows)]
static OFFICE_SIZES: Lazy<Mutex<std::collections::BTreeSet<u32>>> =
    Lazy::new(|| Mutex::new(std::collections::BTreeSet::from([office_page_dimension()])));

/// The largest preview of the same Office file version that is cached in a smaller size
/// asked for in this session.
#[cfg(windows)]
fn smaller_cached(
    cache_dir: &Path,
    path: &str,
    modified_time: u64,
    size: u64,
    max_dimension: u32,
) -> Option<String> {
    let sizes: Vec<u32> = match OFFICE_SIZES.lock() {
        Ok(sizes) => sizes.range(..max_dimension).copied().collect(),
        Err(_) => return None,
    };
    sizes
        .into_iter()
        .rev()
        .map(|dimension| thumbnail_cache_path(cache_dir, path, modified_time, size, dimension))
        .find(|candidate| candidate.exists())
        .map(|candidate| candidate.to_string_lossy().to_string())
}

/// Office draws a file version once, at the largest size the thumbnail command accepts, and
/// that picture stays in the cache; smaller previews are scaled from it.
#[cfg(windows)]
fn office_page_dimension() -> u32 {
    normalize_thumbnail_max_dimension(Some(u32::MAX))
}

#[cfg(windows)]
fn office_page_path(cache_dir: &Path, path: &str, modified_time: u64, size: u64) -> PathBuf {
    thumbnail_cache_path(
        cache_dir,
        path,
        modified_time,
        size,
        office_page_dimension(),
    )
}

fn hash_to_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>()
}

fn thumbnail_cache_key(path: &str, modified_time: u64, size: u64, max_dimension: u32) -> String {
    let mut hasher = Sha256::new();
    hasher.update(path.as_bytes());
    hasher.update([0]);
    hasher.update(modified_time.to_le_bytes());
    hasher.update(size.to_le_bytes());
    hasher.update(max_dimension.to_le_bytes());
    hash_to_hex(&hasher.finalize())
}

fn video_thumbnail_cache_key(
    path: &str,
    modified_time: u64,
    size: u64,
    width: u32,
    height: u32,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"video");
    hasher.update([0]);
    hasher.update(path.as_bytes());
    hasher.update([0]);
    hasher.update(modified_time.to_le_bytes());
    hasher.update(size.to_le_bytes());
    hasher.update(width.to_le_bytes());
    hasher.update(height.to_le_bytes());
    hash_to_hex(&hasher.finalize())
}

fn thumbnail_cache_path(
    cache_dir: &Path,
    path: &str,
    modified_time: u64,
    size: u64,
    max_dimension: u32,
) -> PathBuf {
    cache_dir.join(format!(
        "{}.png",
        thumbnail_cache_key(path, modified_time, size, max_dimension)
    ))
}

fn raw_image_view_cache_path(
    cache_dir: &Path,
    path: &str,
    modified_time: u64,
    size: u64,
) -> PathBuf {
    cache_dir.join(format!(
        "{}.jpg",
        thumbnail_cache_key(path, modified_time, size, RAW_IMAGE_VIEW_MAX_DIMENSION)
    ))
}

fn video_thumbnail_cache_path(
    cache_dir: &Path,
    path: &str,
    modified_time: u64,
    size: u64,
    width: u32,
    height: u32,
) -> PathBuf {
    cache_dir.join(format!(
        "{}.jpg",
        video_thumbnail_cache_key(path, modified_time, size, width, height)
    ))
}

/// The freedesktop.org cache shared with other file managers. Linux only.
#[cfg(target_os = "linux")]
fn shared_thumbnail_root() -> Option<PathBuf> {
    crate::freedesktop_thumbnails::cache_root()
}

#[cfg(not(target_os = "linux"))]
fn shared_thumbnail_root() -> Option<PathBuf> {
    None
}

#[cfg(target_os = "linux")]
fn path_to_string(path: &Path) -> String {
    path.to_string_lossy().to_string()
}

fn thumbnail_cache_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    Ok(crate::app_dirs::app_data_dir(app)
        .map_err(|error| format!("Failed to resolve app data directory: {error}"))?
        .join(IMAGE_THUMBNAIL_CACHE_DIR))
}

fn path_is_same_or_descendant(path: &Path, parent: &Path) -> bool {
    path == parent || path.starts_with(parent)
}

fn add_thumbnail_cache_path_stats(
    path: &Path,
    stats: &mut ThumbnailCacheStats,
) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("Failed to read cache item: {error}"))?;

    stats.item_count += 1;

    if metadata.is_file() {
        stats.size_bytes = stats.size_bytes.saturating_add(metadata.len());
        return Ok(());
    }

    if metadata.is_dir() {
        for entry in fs::read_dir(path)
            .map_err(|error| format!("Failed to read thumbnail cache directory: {error}"))?
        {
            let entry =
                entry.map_err(|error| format!("Failed to read thumbnail cache item: {error}"))?;
            add_thumbnail_cache_path_stats(&entry.path(), stats)?;
        }
    }

    Ok(())
}

/// Removes the oldest items of a full cache, down to 80 % of both limits.
fn enforce_thumbnail_cache_limits(cache_dir: &Path) -> Result<(), String> {
    let mut total = ThumbnailCacheStats::default();
    let mut items = Vec::new();

    for entry in fs::read_dir(cache_dir)
        .map_err(|error| format!("Failed to read thumbnail cache directory: {error}"))?
        .flatten()
    {
        let path = entry.path();
        let mut stats = ThumbnailCacheStats::default();
        let modified = fs::symlink_metadata(&path).and_then(|metadata| metadata.modified());
        // Another thread can remove or rename an item meanwhile.
        if let (Ok(modified), Ok(())) =
            (modified, add_thumbnail_cache_path_stats(&path, &mut stats))
        {
            total.item_count += stats.item_count;
            total.size_bytes += stats.size_bytes;
            items.push((modified, path, stats));
        }
    }

    if total.item_count < MAX_THUMBNAIL_CACHE_ITEM_COUNT
        && total.size_bytes <= MAX_THUMBNAIL_CACHE_SIZE_BYTES
    {
        return Ok(());
    }

    items.sort_by_key(|(modified, ..)| *modified);
    for (_, path, stats) in items {
        if total.item_count <= MAX_THUMBNAIL_CACHE_ITEM_COUNT / 5 * 4
            && total.size_bytes <= MAX_THUMBNAIL_CACHE_SIZE_BYTES / 5 * 4
        {
            break;
        }
        match crate::utils::remove_dir_or_file(&path) {
            Ok(()) => {
                total.item_count -= stats.item_count;
                total.size_bytes -= stats.size_bytes;
            }
            Err(error) => log::warn!("Failed to remove an old thumbnail: {error}"),
        }
    }

    Ok(())
}

fn should_enforce_thumbnail_cache_limits() -> Result<bool, String> {
    let mut state = IMAGE_THUMBNAIL_CACHE_MAINTENANCE
        .lock()
        .map_err(|error| format!("Failed to lock thumbnail cache maintenance: {error}"))?;

    if !state.checked_once {
        state.checked_once = true;
        state.generated_since_check = 0;
        return Ok(true);
    }

    if state.generated_since_check >= THUMBNAIL_CACHE_LIMIT_CHECK_INTERVAL {
        state.generated_since_check = 0;
        return Ok(true);
    }

    Ok(false)
}

fn record_generated_thumbnail() -> Result<(), String> {
    let mut state = IMAGE_THUMBNAIL_CACHE_MAINTENANCE
        .lock()
        .map_err(|error| format!("Failed to lock thumbnail cache maintenance: {error}"))?;

    state.generated_since_check += 1;

    Ok(())
}

fn temporary_thumbnail_path(thumbnail_path: &Path) -> PathBuf {
    let temporary_id = TEMPORARY_THUMBNAIL_COUNTER.fetch_add(1, Ordering::Relaxed);
    thumbnail_path.with_extension(format!("tmp-{temporary_id}"))
}

pub(crate) fn thumbnail_decode_limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_THUMBNAIL_SOURCE_DIMENSION);
    limits.max_image_height = Some(MAX_THUMBNAIL_SOURCE_DIMENSION);
    limits.max_alloc = Some(MAX_THUMBNAIL_DECODE_ALLOCATION_BYTES);
    limits
}

fn validate_image_thumbnail_source(
    source_size: u64,
    width: u32,
    height: u32,
) -> Result<(), String> {
    if source_size > MAX_THUMBNAIL_SOURCE_FILE_SIZE_BYTES {
        return Err("Image is too large to thumbnail".to_string());
    }

    validate_image_thumbnail_dimensions(width, height)
}

fn validate_image_thumbnail_dimensions(width: u32, height: u32) -> Result<(), String> {
    let pixel_count = u64::from(width).saturating_mul(u64::from(height));

    if width == 0 || height == 0 || pixel_count > MAX_THUMBNAIL_SOURCE_PIXELS {
        return Err("Image dimensions are too large to thumbnail".to_string());
    }

    Ok(())
}

fn is_browser_renderable_image_path(source_path: &Path) -> bool {
    let Some(extension) = source_path
        .extension()
        .and_then(|extension| extension.to_str())
    else {
        return false;
    };

    matches!(
        extension.to_ascii_lowercase().as_str(),
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "ico"
    )
}

fn is_gif_path(source_path: &Path) -> bool {
    source_path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("gif"))
}

fn should_use_original_image_thumbnail(
    source_path: &Path,
    source_size: u64,
    width: u32,
    height: u32,
    max_dimension: u32,
) -> bool {
    if is_gif_path(source_path) {
        return false;
    }

    source_size <= MAX_ORIGINAL_IMAGE_THUMBNAIL_SOURCE_SIZE_BYTES
        && width <= max_dimension
        && height <= max_dimension
        && is_browser_renderable_image_path(source_path)
}

/// Reads the size of a JPEG that can be decoded small. The others need the full decoder.
fn scalable_jpeg_dimensions(
    decoder: &mut jpeg_decoder::Decoder<impl Read>,
) -> Result<(u32, u32), String> {
    decoder
        .read_info()
        .map_err(|error| format!("Failed to read JPEG header: {error}"))?;
    let info = decoder.info().ok_or("JPEG without a header")?;
    if info.coding_process == jpeg_decoder::CodingProcess::Lossless
        || info.pixel_format == jpeg_decoder::PixelFormat::CMYK32
    {
        return Err("Unsupported kind of JPEG".to_string());
    }

    let (width, height) = (u32::from(info.width), u32::from(info.height));
    thumbnail_decode_limits()
        .check_dimensions(width, height)
        .map_err(|error| error.to_string())?;
    validate_image_thumbnail_dimensions(width, height)?;
    Ok((width, height))
}

/// From the header only: the image crate loads the whole photo for it.
fn jpeg_dimensions(source_path: &Path) -> Option<(u32, u32)> {
    if image::ImageFormat::from_path(source_path).ok()? != image::ImageFormat::Jpeg {
        return None;
    }

    let file = File::open(source_path).ok()?;
    scalable_jpeg_dimensions(&mut jpeg_decoder::Decoder::new(BufReader::new(file))).ok()
}

fn image_dimensions(source_path: &Path) -> Result<(u32, u32), String> {
    if let Some(dimensions) = jpeg_dimensions(source_path) {
        return Ok(dimensions);
    }

    let mut reader = ImageReader::open(source_path)
        .map_err(|error| format!("Failed to open image thumbnail source: {error}"))?
        .with_guessed_format()
        .map_err(|error| format!("Failed to detect image thumbnail format: {error}"))?;
    reader.limits(thumbnail_decode_limits());

    reader
        .into_dimensions()
        .map_err(|error| format!("Failed to read image thumbnail dimensions: {error}"))
}

/// Decodes a JPEG at the smallest of 1/8, 1/4, 1/2 or full size that still covers
/// `max_dimension`, which skips most of the work for photos.
fn decode_scaled_jpeg(source_path: &Path, max_dimension: u32) -> Result<DynamicImage, String> {
    let file = File::open(source_path)
        .map_err(|error| format!("Failed to open JPEG thumbnail source: {error}"))?;
    let size = file
        .metadata()
        .map_err(|error| format!("Failed to read JPEG thumbnail source: {error}"))?
        .len();

    if size > MAX_JPEG_SIZE_IN_MEMORY_BYTES {
        return decode_scaled_jpeg_from(BufReader::new(file), max_dimension);
    }

    let mut content = Vec::with_capacity(size as usize);
    file.take(MAX_JPEG_SIZE_IN_MEMORY_BYTES)
        .read_to_end(&mut content)
        .map_err(|error| format!("Failed to read JPEG thumbnail source: {error}"))?;
    decode_scaled_jpeg_from(content.as_slice(), max_dimension)
}

fn decode_scaled_jpeg_from(source: impl Read, max_dimension: u32) -> Result<DynamicImage, String> {
    let mut decoder = jpeg_decoder::Decoder::new(source);
    scalable_jpeg_dimensions(&mut decoder)?;
    decoder.set_max_decoding_buffer_size(MAX_THUMBNAIL_DECODE_ALLOCATION_BYTES as usize);
    let edge = max_dimension.min(u32::from(u16::MAX)) as u16;
    let (width, height) = decoder
        .scale(edge, edge)
        .map_err(|error| format!("Failed to read JPEG thumbnail source: {error}"))?;
    let pixels = decoder
        .decode()
        .map_err(|error| format!("Failed to decode JPEG thumbnail source: {error}"))?;
    let (width, height) = (u32::from(width), u32::from(height));
    let mut image = match decoder.info().map(|info| info.pixel_format) {
        Some(jpeg_decoder::PixelFormat::RGB24) => {
            image::RgbImage::from_raw(width, height, pixels).map(DynamicImage::ImageRgb8)
        }
        Some(jpeg_decoder::PixelFormat::L8) => {
            image::GrayImage::from_raw(width, height, pixels).map(DynamicImage::ImageLuma8)
        }
        _ => None,
    }
    .ok_or("Unsupported JPEG pixel format")?;

    if let Some(orientation) = decoder.exif_data().and_then(Orientation::from_exif_chunk) {
        image.apply_orientation(orientation);
    }

    Ok(image)
}

fn decode_image_thumbnail_source(
    source_path: &Path,
    max_dimension: u32,
) -> Result<image::DynamicImage, String> {
    // Other JPEGs (CMYK, 12 bit, arithmetic coding) fall through to the full decoder.
    if image::ImageFormat::from_path(source_path).ok() == Some(image::ImageFormat::Jpeg) {
        match decode_scaled_jpeg(source_path, max_dimension) {
            Ok(image) => return Ok(image),
            Err(error) => log::debug!("{error}, decoding at full size"),
        }
    }

    let mut reader = ImageReader::open(source_path)
        .map_err(|error| format!("Failed to open image thumbnail source: {error}"))?
        .with_guessed_format()
        .map_err(|error| format!("Failed to detect image thumbnail format: {error}"))?;
    reader.limits(thumbnail_decode_limits());

    let mut decoder = reader
        .into_decoder()
        .map_err(|error| format!("Failed to read image thumbnail source: {error}"))?;
    // This decoder can read another size than the JPEG header check.
    let (width, height) = decoder.dimensions();
    validate_image_thumbnail_dimensions(width, height)?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder)
        .map_err(|error| format!("Failed to decode image thumbnail source: {error}"))?;
    image.apply_orientation(orientation);

    Ok(image)
}

fn write_image_thumbnail(
    thumbnail: &image::DynamicImage,
    thumbnail_path: &Path,
) -> Result<(), String> {
    let file = File::create(thumbnail_path)
        .map_err(|error| format!("Failed to create image thumbnail: {error}"))?;
    encode_png(thumbnail, BufWriter::new(file))
}

fn encode_png(image: &DynamicImage, writer: impl Write) -> Result<(), String> {
    let encoder = PngEncoder::new_with_quality(
        writer,
        IMAGE_THUMBNAIL_PNG_COMPRESSION,
        IMAGE_THUMBNAIL_PNG_FILTER,
    );

    image
        .write_with_encoder(encoder)
        .map_err(|error| format!("Failed to write image thumbnail: {error}"))
}

fn encode_jpeg(image: &DynamicImage, writer: impl Write, quality: u8) -> Result<(), String> {
    DynamicImage::ImageRgb8(image.to_rgb8())
        .write_with_encoder(JpegEncoder::new_with_quality(writer, quality))
        .map_err(|error| format!("Failed to write JPEG: {error}"))
}

/// Ends the reading at a set time: a small JPEG can hold thousands of scans, which would keep
/// the decoder busy for hours.
struct ReadUntil<R> {
    source: R,
    deadline: Instant,
}

impl<R: Read> Read for ReadUntil<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if Instant::now() >= self.deadline {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        self.source.read(buffer)
    }
}

/// A small copy of a JPEG or PNG for the LAN share page, in the same format. None when the
/// original has to do: small files, other formats and rare kinds of JPEG, a wrong extension,
/// files that reading would download. Only Vela's own decoders read the file and nothing is written to the disk.
pub(crate) fn shared_picture_preview(
    source_path: &Path,
    max_dimension: u32,
) -> Result<Option<Vec<u8>>, String> {
    let format = match image::ImageFormat::from_path(source_path) {
        Ok(format @ (image::ImageFormat::Jpeg | image::ImageFormat::Png)) => format,
        _ => return Ok(None),
    };
    let metadata = fs::metadata(source_path)
        .map_err(|error| format!("Failed to read image metadata: {error}"))?;
    // Before anything is read: some decoders load the whole file for the header.
    if metadata.len() > MAX_THUMBNAIL_SOURCE_FILE_SIZE_BYTES {
        return Ok(None);
    }
    #[cfg(windows)]
    if is_online_only(&metadata) {
        return Ok(None);
    }
    if crate::dir_reader::path_is_on_fylvo_drive(&source_path.to_string_lossy()) {
        return Ok(None);
    }
    let mut reader = ImageReader::open(source_path)
        .and_then(ImageReader::with_guessed_format)
        .map_err(|error| format!("Failed to detect image format: {error}"))?;
    if reader.format() != Some(format) {
        return Ok(None);
    }

    let is_jpeg = format == image::ImageFormat::Jpeg;
    let dimensions = if is_jpeg {
        jpeg_dimensions(source_path)
    } else {
        reader.limits(thumbnail_decode_limits());
        let decoder = reader
            .into_decoder()
            .map_err(|error| format!("Failed to read image header: {error}"))?;
        // 16 bit colours take twice the memory for the same number of pixels.
        (decoder.total_bytes() <= MAX_THUMBNAIL_DECODE_ALLOCATION_BYTES)
            .then(|| decoder.dimensions())
    };
    let Some((width, height)) = dimensions else {
        return Ok(None);
    };
    validate_image_thumbnail_source(metadata.len(), width, height)?;
    if should_use_original_image_thumbnail(
        source_path,
        metadata.len(),
        width,
        height,
        max_dimension,
    ) {
        return Ok(None);
    }

    let image = if is_jpeg {
        let source = File::open(source_path)
            .map_err(|error| format!("Failed to open JPEG thumbnail source: {error}"))?;
        // Large reads for network drives, small steps to look at the time: a scan can be 10 bytes.
        let source = ReadUntil {
            source: BufReader::with_capacity(256 * 1024, source),
            deadline: Instant::now() + SHARED_PREVIEW_MAX_TIME,
        };
        decode_scaled_jpeg_from(BufReader::with_capacity(64, source), max_dimension)?
    } else {
        decode_image_thumbnail_source(source_path, max_dimension)?
    };
    let image = fit_within(image, max_dimension);
    let mut content = Vec::new();
    match format {
        image::ImageFormat::Png => encode_png(&image, std::io::Cursor::new(&mut content))?,
        _ => encode_jpeg(&image, &mut content, SHARED_PREVIEW_JPEG_QUALITY)?,
    }
    Ok(((content.len() as u64) < metadata.len()).then_some(content))
}

fn validate_video_thumbnail_size(width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 {
        return Err("Video thumbnail dimensions are invalid".to_string());
    }

    if width > THUMBNAIL_MAX_DIMENSION || height > THUMBNAIL_MAX_DIMENSION {
        return Err("Video thumbnail dimensions are too large".to_string());
    }

    Ok(())
}

fn decode_video_thumbnail_data_url(thumbnail_data_url: &str) -> Result<Vec<u8>, String> {
    let (metadata, encoded_thumbnail) = thumbnail_data_url
        .split_once(',')
        .ok_or_else(|| "Video thumbnail data URL is invalid".to_string())?;

    if metadata != "data:image/jpeg;base64" {
        return Err("Video thumbnail format is unsupported".to_string());
    }

    let thumbnail = BASE64_STANDARD
        .decode(encoded_thumbnail)
        .map_err(|error| format!("Failed to decode video thumbnail: {error}"))?;

    if thumbnail.is_empty() {
        return Err("Video thumbnail is empty".to_string());
    }

    if thumbnail.len() > MAX_VIDEO_THUMBNAIL_CACHE_BYTES {
        return Err("Video thumbnail is too large".to_string());
    }

    Ok(thumbnail)
}

/// Looks in the own cache, then in the shared cache, then asks the thumbnailers.
fn get_cached_video_thumbnail_file(
    cache_dir: PathBuf,
    shared_root: Option<PathBuf>,
    path: String,
    modified_time: u64,
    size: u64,
    width: u32,
    height: u32,
) -> Result<Option<String>, String> {
    validate_video_thumbnail_size(width, height)?;

    let thumbnail_path =
        video_thumbnail_cache_path(&cache_dir, &path, modified_time, size, width, height);

    if thumbnail_path.exists() {
        return Ok(Some(thumbnail_path.to_string_lossy().to_string()));
    }

    // Not for files on encrypted or FUSE mounts.
    #[cfg(target_os = "linux")]
    if let Some(root) = &shared_root {
        let source = crate::freedesktop_thumbnails::Source::new(Path::new(&path))?;
        let max_dimension = width.max(height);
        let thumbnail = (!source.is_on_private_mount())
            .then(|| {
                crate::freedesktop_thumbnails::thumbnail_from_system(
                    root,
                    &source,
                    max_dimension,
                    false,
                )
            })
            .and_then(Result::ok);
        if let Some(thumbnail) = thumbnail {
            return Ok(Some(path_to_string(&thumbnail)));
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = shared_root;

    Ok(None)
}

fn cache_video_thumbnail_file(
    cache_dir: PathBuf,
    path: String,
    modified_time: u64,
    size: u64,
    width: u32,
    height: u32,
    thumbnail_data_url: String,
) -> Result<String, String> {
    validate_video_thumbnail_size(width, height)?;

    let source_metadata = fs::metadata(Path::new(&path))
        .map_err(|error| format!("Failed to read video metadata: {error}"))?;

    if !source_metadata.is_file() {
        return Err("Video thumbnail source is not a file".to_string());
    }

    fs::create_dir_all(&cache_dir)
        .map_err(|error| format!("Failed to create thumbnail cache directory: {error}"))?;

    let thumbnail_path =
        video_thumbnail_cache_path(&cache_dir, &path, modified_time, size, width, height);

    if let Some(cached_path) = find_cached_file(&cache_dir, &thumbnail_path)? {
        return Ok(cached_path);
    }

    let thumbnail = decode_video_thumbnail_data_url(&thumbnail_data_url)?;

    store_cached_file(&thumbnail_path, |temporary_path| {
        fs::write(temporary_path, &thumbnail)
            .map_err(|error| format!("Failed to write video thumbnail: {error}"))
    })
}

fn find_cached_file(cache_dir: &Path, cached_path: &Path) -> Result<Option<String>, String> {
    let _cache_file_lock = IMAGE_THUMBNAIL_CACHE_FILE_LOCK
        .lock()
        .map_err(|error| format!("Failed to lock thumbnail cache files: {error}"))?;

    if should_enforce_thumbnail_cache_limits()? {
        enforce_thumbnail_cache_limits(cache_dir)?;
    }

    Ok(cached_path
        .exists()
        .then(|| cached_path.to_string_lossy().to_string()))
}

fn store_cached_file(
    cached_path: &Path,
    write: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<String, String> {
    let temporary_path = temporary_thumbnail_path(cached_path);

    if let Err(error) = write(&temporary_path) {
        let _ = fs::remove_file(&temporary_path);
        return Err(error);
    }

    let _cache_file_lock = IMAGE_THUMBNAIL_CACHE_FILE_LOCK
        .lock()
        .map_err(|error| format!("Failed to lock thumbnail cache files: {error}"))?;

    if cached_path.exists() {
        let _ = fs::remove_file(&temporary_path);
        return Ok(cached_path.to_string_lossy().to_string());
    }

    if let Err(error) = fs::rename(&temporary_path, cached_path) {
        let _ = fs::remove_file(&temporary_path);
        return Err(format!("Failed to finalize cached thumbnail: {error}"));
    }

    record_generated_thumbnail()?;

    Ok(cached_path.to_string_lossy().to_string())
}

fn fit_within(image: DynamicImage, max_dimension: u32) -> DynamicImage {
    if image.width() <= max_dimension && image.height() <= max_dimension {
        return image;
    }

    let fast = matches!(
        image,
        DynamicImage::ImageRgb8(_) | DynamicImage::ImageRgba8(_)
    ) && u64::from(image.width()) * u64::from(image.height()) <= MAX_FAST_RESIZE_PIXELS;

    fast.then(|| shrink_rgba8(&image, max_dimension))
        .flatten()
        .unwrap_or_else(|| {
            image.resize(max_dimension, max_dimension, IMAGE_THUMBNAIL_RESIZE_FILTER)
        })
}

/// The same filter as `IMAGE_THUMBNAIL_RESIZE_FILTER`, about 20 times faster.
fn shrink_rgba8(image: &DynamicImage, max_dimension: u32) -> Option<DynamicImage> {
    use fast_image_resize::{images, FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};

    let (width, height) = fitted_dimensions(image.width(), image.height(), max_dimension);
    let mut resized = images::Image::new(width, height, PixelType::U8x4);
    let converted;
    let pixels = match image {
        DynamicImage::ImageRgba8(image) => image.as_raw(),
        _ => {
            converted = image.to_rgba8();
            converted.as_raw()
        }
    };
    let source =
        images::ImageRef::new(image.width(), image.height(), pixels, PixelType::U8x4).ok()?;
    let options = ResizeOptions::new()
        .resize_alg(ResizeAlg::Convolution(FilterType::Bilinear))
        .use_alpha(false);
    Resizer::new()
        .resize(&source, &mut resized, &options)
        .ok()?;
    let resized = DynamicImage::ImageRgba8(image::RgbaImage::from_raw(
        width,
        height,
        resized.into_vec(),
    )?);

    Some(match image {
        DynamicImage::ImageRgb8(_) => DynamicImage::ImageRgb8(resized.into_rgb8()),
        _ => resized,
    })
}

/// As `DynamicImage::resize` rounds them.
fn fitted_dimensions(width: u32, height: u32, max_dimension: u32) -> (u32, u32) {
    let ratio = f64::from(max_dimension) / f64::from(width.max(height));
    let fit = |edge: u32| ((f64::from(edge) * ratio).round() as u32).max(1);
    (fit(width), fit(height))
}

#[cfg(target_os = "linux")]
fn system_has_thumbnailer(source_path: &Path) -> bool {
    crate::freedesktop_thumbnails::has_thumbnailer(source_path)
}

#[cfg(windows)]
fn is_online_only(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN,
    };

    let online_only = FILE_ATTRIBUTE_OFFLINE.0
        | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0
        | FILE_ATTRIBUTE_RECALL_ON_OPEN.0;
    metadata.file_attributes() & online_only != 0
}

#[cfg(windows)]
fn is_pdf_path(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
}

#[cfg(windows)]
fn system_has_thumbnailer(source_path: &Path) -> bool {
    // Office files pass even with Office previews off, so that cached previews still show.
    is_pdf_path(source_path)
        || crate::windows_shell_thumbnail::has_handler(source_path)
        || crate::windows_office_preview::app_for(source_path).is_some()
}

/// Page 1 of a PDF, rendered by Windows. Linux asks the system thumbnailers instead.
#[cfg(windows)]
fn render_pdf_thumbnail(path: &Path, max_dimension: u32) -> Option<Result<DynamicImage, String>> {
    is_pdf_path(path).then(|| crate::windows_pdf_thumbnail::render_first_page(path, max_dimension))
}

#[cfg(not(windows))]
fn render_pdf_thumbnail(_path: &Path, _max_dimension: u32) -> Option<Result<DynamicImage, String>> {
    None
}

fn decode_oriented_raw_image(
    source_path: &Path,
    max_dimension: u32,
) -> Result<DynamicImage, String> {
    let preview = decode_raw_image_preview(
        source_path,
        max_dimension,
        &thumbnail_decode_limits(),
        MAX_THUMBNAIL_SOURCE_PIXELS,
    )?;
    let mut image = fit_within(preview.image, max_dimension);
    image.apply_orientation(preview.orientation);

    Ok(image)
}

fn write_raw_image_view(image: &DynamicImage, view_path: &Path) -> Result<(), String> {
    let file = File::create(view_path)
        .map_err(|error| format!("Failed to create RAW image view: {error}"))?;
    encode_jpeg(image, BufWriter::new(file), RAW_IMAGE_VIEW_JPEG_QUALITY)
}

fn generate_raw_image_view_file(cache_dir: PathBuf, path: String) -> Result<String, String> {
    let source_path = Path::new(&path);

    if !is_raw_image_path(source_path) {
        return Err("RAW image view source is not a RAW image".to_string());
    }

    let source_metadata = fs::metadata(source_path)
        .map_err(|error| format!("Failed to read RAW image metadata: {error}"))?;

    if !source_metadata.is_file() {
        return Err("RAW image view source is not a file".to_string());
    }

    let modified_time = source_metadata
        .modified()
        .ok()
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |duration| duration.as_millis() as u64);

    fs::create_dir_all(&cache_dir)
        .map_err(|error| format!("Failed to create thumbnail cache directory: {error}"))?;

    let view_path =
        raw_image_view_cache_path(&cache_dir, &path, modified_time, source_metadata.len());

    if let Some(cached_path) = find_cached_file(&cache_dir, &view_path)? {
        return Ok(cached_path);
    }

    let image = decode_oriented_raw_image(source_path, RAW_IMAGE_VIEW_MAX_DIMENSION)?;

    store_cached_file(&view_path, |temporary_path| {
        write_raw_image_view(&image, temporary_path)
    })
}

/// What Office (Windows) or LibreOffice (Linux) may do for a thumbnail request.
#[derive(Clone, Copy, Default)]
pub struct OfficePreviews {
    /// The setting "Office previews".
    pub enabled: bool,
    /// The details pane waits for this preview: it goes ahead of the other Office files.
    pub first: bool,
}

fn generate_image_thumbnail_file(
    cache_dir: PathBuf,
    shared_root: Option<PathBuf>,
    path: String,
    modified_time: u64,
    size: u64,
    max_dimension: u32,
    office_previews: OfficePreviews,
) -> Result<Option<String>, String> {
    let source_path = Path::new(&path);

    // Other files only get a thumbnail from an installed thumbnailer; skip the rest unread.
    #[cfg(any(target_os = "linux", windows))]
    if image::ImageFormat::from_path(source_path).is_err()
        && !is_raw_image_path(source_path)
        && !crate::cad_thumbnails::is_known_path(source_path)
        && !system_has_thumbnailer(source_path)
    {
        return Ok(None);
    }

    let source_metadata = fs::metadata(source_path)
        .map_err(|error| format!("Failed to read image metadata: {error}"))?;

    if !source_metadata.is_file() {
        return Err("Thumbnail source is not a file".to_string());
    }

    fs::create_dir_all(&cache_dir)
        .map_err(|error| format!("Failed to create thumbnail cache directory: {error}"))?;

    let canonical_source_path = source_path
        .canonicalize()
        .map_err(|error| format!("Failed to resolve image thumbnail source: {error}"))?;
    let canonical_cache_dir = cache_dir
        .canonicalize()
        .map_err(|error| format!("Failed to resolve thumbnail cache directory: {error}"))?;

    if path_is_same_or_descendant(&canonical_source_path, &canonical_cache_dir) {
        return Ok(Some(canonical_source_path.to_string_lossy().to_string()));
    }

    // On Linux thumbnails go to the shared cache, in its size steps (128, 256, 512, 1024),
    // except for files on encrypted or FUSE mounts.
    #[cfg(target_os = "linux")]
    let shared = match shared_root {
        Some(root) => {
            let canonical_root = root.canonicalize().unwrap_or_else(|_| root.clone());
            if path_is_same_or_descendant(&canonical_source_path, &canonical_root) {
                return Ok(Some(path_to_string(&canonical_source_path)));
            }
            let source = crate::freedesktop_thumbnails::Source::new(source_path)?;
            if source.is_on_private_mount() {
                None
            } else if let Some(cached) =
                crate::freedesktop_thumbnails::find_cached(&root, &source, max_dimension)
            {
                return Ok(Some(path_to_string(&cached)));
            } else {
                Some((root, source))
            }
        }
        None => None,
    };
    #[cfg(target_os = "linux")]
    let decode_dimension = match shared {
        Some(_) => crate::freedesktop_thumbnails::size_for(max_dimension).1,
        None => max_dimension,
    };
    #[cfg(not(target_os = "linux"))]
    let decode_dimension = {
        let _ = shared_root;
        max_dimension
    };

    let thumbnail_path =
        thumbnail_cache_path(&cache_dir, &path, modified_time, size, max_dimension);
    #[cfg(windows)]
    if crate::windows_office_preview::app_for(source_path).is_some() {
        if let Ok(mut sizes) = OFFICE_SIZES.lock() {
            sizes.insert(max_dimension);
        }
    }

    if let Some(cached_path) = find_cached_file(&cache_dir, &thumbnail_path)? {
        return Ok(Some(cached_path));
    }

    // OneDrive and other cloud files that are online only: reading them here would download
    // the whole file, while the shell gives the provider's thumbnail.
    #[cfg(windows)]
    let online_only = is_online_only(&source_metadata);
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = office_previews;

    // Videos, PDFs, CAD files Vela cannot draw and other files: an installed thumbnailer
    // may know them, or one of Vela's own (PDF with Poppler, Office files with LibreOffice).
    let from_system = |error: String| -> Result<String, String> {
        #[cfg(target_os = "linux")]
        if let Some((root, source)) = &shared {
            return crate::freedesktop_thumbnails::thumbnail_from_system(
                root,
                source,
                max_dimension,
                office_previews.enabled,
            )
            .map(|thumbnail| path_to_string(&thumbnail))
            .map_err(|_| error);
        }
        #[cfg(windows)]
        {
            let store = |picture: DynamicImage| {
                store_cached_file(&thumbnail_path, |temporary_path| {
                    write_image_thumbnail(&fit_within(picture, decode_dimension), temporary_path)
                })
            };
            // The Office handler only shows a stored picture; without one it fails slowly.
            let office_package_without_picture = !online_only
                && crate::windows_office_preview::app_for(source_path).is_some()
                && stored_picture(source_path) == Some(false);
            if !office_package_without_picture
                && crate::windows_shell_thumbnail::has_handler(source_path)
            {
                if let Ok(picture) =
                    crate::windows_shell_thumbnail::thumbnail(source_path, decode_dimension)
                {
                    return store(picture);
                }
            }
            // Word and Excel save no picture by default: the installed Office draws page 1.
            let page_path = office_page_path(&cache_dir, &path, modified_time, size);
            let version = (modified_time, size);
            match office_page(
                source_path,
                &page_path,
                version,
                office_previews,
                online_only,
            ) {
                Ok(Some(_)) if page_path == thumbnail_path => {
                    return Ok(page_path.to_string_lossy().to_string())
                }
                Ok(Some(page)) => return store(page),
                Ok(None) => {}
                Err(office_error) => log::info!("Office preview: {office_error}"),
            }
            // A large Office preview that failed: the largest smaller one of the same version.
            if crate::windows_office_preview::app_for(source_path).is_some() {
                if let Some(smaller) =
                    smaller_cached(&cache_dir, &path, modified_time, size, max_dimension)
                {
                    return Ok(smaller);
                }
            }
        }
        Err(error)
    };

    #[cfg(windows)]
    if online_only {
        return from_system("The file is online only".to_string()).map(Some);
    }

    let thumbnail = if is_raw_image_path(source_path) {
        decode_oriented_raw_image(source_path, decode_dimension)?
    } else if let Some(page) = render_pdf_thumbnail(source_path, decode_dimension) {
        page?
    } else if let Some(model) =
        crate::cad_thumbnails::render_thumbnail(source_path, decode_dimension)
    {
        match model {
            Ok(model) => fit_within(model, decode_dimension),
            Err(error) => return from_system(error).map(Some),
        }
    } else if image::ImageFormat::from_path(source_path).is_err() {
        // Not an image Vela decodes: straight to the system, without opening the file here.
        return from_system("Not an image".to_string()).map(Some);
    } else {
        let (source_width, source_height) = match image_dimensions(source_path) {
            Ok(dimensions) => dimensions,
            Err(error) => return from_system(error).map(Some),
        };
        validate_image_thumbnail_source(source_metadata.len(), source_width, source_height)?;

        if should_use_original_image_thumbnail(
            source_path,
            source_metadata.len(),
            source_width,
            source_height,
            max_dimension,
        ) {
            return Ok(Some(canonical_source_path.to_string_lossy().to_string()));
        }

        fit_within(
            decode_image_thumbnail_source(source_path, decode_dimension)?,
            decode_dimension,
        )
    };

    #[cfg(target_os = "linux")]
    if let Some((root, source)) = &shared {
        match crate::freedesktop_thumbnails::store(root, source, &thumbnail, max_dimension) {
            Ok(shared_path) => return Ok(Some(path_to_string(&shared_path))),
            Err(error) => log::warn!("Failed to write shared thumbnail: {error}"),
        }
    }

    store_cached_file(&thumbnail_path, |temporary_path| {
        write_image_thumbnail(&thumbnail, temporary_path)
    })
    .map(Some)
}

#[tauri::command]
pub async fn generate_raw_image_view(
    app: tauri::AppHandle,
    path: String,
) -> Result<String, String> {
    let cache_dir = thumbnail_cache_dir(&app)?;

    tauri::async_runtime::spawn_blocking(move || generate_raw_image_view_file(cache_dir, path))
        .await
        .map_err(|error| format!("Failed to generate RAW image view: {error}"))?
}

#[tauri::command]
pub async fn generate_image_thumbnail(
    app: tauri::AppHandle,
    path: String,
    modified_time: u64,
    size: u64,
    max_dimension: Option<u32>,
    office_previews: Option<bool>,
    first: Option<bool>,
    on_demand_files: Option<bool>,
) -> Result<Option<String>, String> {
    let cache_dir = thumbnail_cache_dir(&app)?;
    let max_dimension = normalize_thumbnail_max_dimension(max_dimension);

    tauri::async_runtime::spawn_blocking(move || {
        // Reading a file of a Fylvo drive downloads it: only when the user asked for it (Quick View).
        if !on_demand_files.unwrap_or(false) && crate::dir_reader::path_is_on_fylvo_drive(&path) {
            return Ok(None);
        }
        generate_image_thumbnail_file(
            cache_dir,
            shared_thumbnail_root(),
            path,
            modified_time,
            size,
            max_dimension,
            OfficePreviews {
                enabled: office_previews.unwrap_or(false),
                first: first.unwrap_or(false),
            },
        )
    })
    .await
    .map_err(|error| format!("Failed to generate image thumbnail: {error}"))?
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficeFile {
    path: String,
    modified_time: u64,
    size: u64,
}

/// Starts Office in the background when a folder lists Office files that only Office can
/// draw, so that their first preview does not wait for Office to start. Windows only.
#[tauri::command]
pub async fn warm_up_office_previews(
    app: tauri::AppHandle,
    files: Vec<OfficeFile>,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        let cache_dir = thumbnail_cache_dir(&app)?;
        tauri::async_runtime::spawn_blocking(move || warm_up_office(&cache_dir, &files))
            .await
            .map_err(|error| format!("Failed to start Office: {error}"))?;
    }
    #[cfg(not(windows))]
    let _ = (app, files);
    Ok(())
}

#[cfg(windows)]
fn warm_up_office(cache_dir: &Path, files: &[OfficeFile]) {
    use crate::windows_office_preview::{app_for, warm_up, worth_starting};

    // Files only Office can draw, at most two per app: Word draws two at once.
    let mut waiting = Vec::new();
    for file in files {
        let path = Path::new(&file.path);
        let Some(office) =
            app_for(path).filter(|office| waiting.iter().filter(|&w| w == office).count() < 2)
        else {
            continue;
        };
        let page_path = office_page_path(cache_dir, &file.path, file.modified_time, file.size);
        let version = (file.modified_time, file.size);
        let local = fs::metadata(path).is_ok_and(|metadata| !is_online_only(&metadata));
        if local && worth_starting(path, version, &page_path) && stored_picture(path) != Some(true)
        {
            waiting.push(office);
        }
    }
    let mut started = Vec::new();
    for &office in &waiting {
        if !started.contains(&office) {
            warm_up(office, waiting.iter().filter(|&&w| w == office).count());
            started.push(office);
        }
    }
}

/// Whether an Office Open XML or OpenDocument file carries its own preview picture, which the
/// shell shows without Office. `None` for other files.
#[cfg(windows)]
fn stored_picture(path: &Path) -> Option<bool> {
    let archive = zip::ZipArchive::new(File::open(path).ok()?).ok()?;
    let found = archive
        .file_names()
        .flatten()
        .any(|name| name.starts_with("docProps/thumbnail") || name.starts_with("Thumbnails/"));
    Some(found)
}

#[tauri::command]
pub async fn get_cached_video_thumbnail(
    app: tauri::AppHandle,
    path: String,
    modified_time: u64,
    size: u64,
    width: u32,
    height: u32,
) -> Result<Option<String>, String> {
    let cache_dir = thumbnail_cache_dir(&app)?;

    tauri::async_runtime::spawn_blocking(move || {
        get_cached_video_thumbnail_file(
            cache_dir,
            shared_thumbnail_root(),
            path,
            modified_time,
            size,
            width,
            height,
        )
    })
    .await
    .map_err(|error| format!("Failed to get cached video thumbnail: {error}"))?
}

#[tauri::command]
pub async fn cache_video_thumbnail(
    app: tauri::AppHandle,
    path: String,
    modified_time: u64,
    size: u64,
    width: u32,
    height: u32,
    thumbnail_data_url: String,
) -> Result<String, String> {
    let cache_dir = thumbnail_cache_dir(&app)?;

    tauri::async_runtime::spawn_blocking(move || {
        cache_video_thumbnail_file(
            cache_dir,
            path,
            modified_time,
            size,
            width,
            height,
            thumbnail_data_url,
        )
    })
    .await
    .map_err(|error| format!("Failed to cache video thumbnail: {error}"))?
}

#[cfg(test)]
mod tests {
    use super::{
        decode_image_thumbnail_source, decode_scaled_jpeg, decode_scaled_jpeg_from,
        enforce_thumbnail_cache_limits, fit_within, generate_image_thumbnail_file,
        image_dimensions, jpeg_dimensions, normalize_thumbnail_max_dimension,
        path_is_same_or_descendant, shared_picture_preview, thumbnail_cache_key,
        validate_image_thumbnail_source, ReadUntil, IMAGE_THUMBNAIL_RESIZE_FILTER,
        MAX_ORIGINAL_IMAGE_THUMBNAIL_SOURCE_SIZE_BYTES, MAX_THUMBNAIL_CACHE_ITEM_COUNT,
        MAX_THUMBNAIL_CACHE_SIZE_BYTES, MAX_THUMBNAIL_SOURCE_DIMENSION,
        MAX_THUMBNAIL_SOURCE_FILE_SIZE_BYTES, MAX_THUMBNAIL_SOURCE_PIXELS, SHARED_PREVIEW_MAX_TIME,
        THUMBNAIL_LARGEST_DIMENSION, THUMBNAIL_MAX_DIMENSION,
    };
    use super::{generate_raw_image_view_file, OfficePreviews};
    #[cfg(windows)]
    use super::{office_page_path, thumbnail_cache_path, warm_up_office, OfficeFile, OFFICE_SIZES};
    use crate::raw_image_preview::test_files::{dng_with_jpeg_preview, write_source};
    use image::DynamicImage;
    use std::fs;
    use std::fs::File;
    use std::io::BufReader;
    use std::path::Path;
    use std::time::{Duration, Instant, UNIX_EPOCH};

    /// The thumbnail of `source_path`, with the cache in `temp_dir`.
    fn generate(temp_dir: &Path, source_path: &Path) -> String {
        generate_image_thumbnail_file(
            temp_dir.join("cache"),
            None,
            source_path.to_string_lossy().to_string(),
            100,
            source_path.metadata().unwrap().len(),
            THUMBNAIL_MAX_DIMENSION,
            OfficePreviews::default(),
        )
        .unwrap()
        .expect("thumbnail path")
    }

    fn assert_cached_png(temp_dir: &Path, source_path: &Path) {
        let result = generate(temp_dir, source_path);

        assert_ne!(
            result,
            source_path.canonicalize().unwrap().to_string_lossy()
        );
        assert!(result.ends_with(".png"));
        assert_eq!(fs::read_dir(temp_dir.join("cache")).unwrap().count(), 1);
    }

    #[test]
    fn small_raw_preview_is_oriented_but_not_upscaled() {
        let temp_dir = tempfile::tempdir().unwrap();
        let source_path = write_source(
            temp_dir.path(),
            "photo.dng",
            &dng_with_jpeg_preview(160, 120, 8),
        );

        let result = generate(temp_dir.path(), &source_path);

        assert_eq!(image::image_dimensions(&result).unwrap(), (120, 160));
    }

    #[cfg(windows)]
    #[test]
    fn files_without_a_thumbnailer_are_skipped_unread() {
        let temp_dir = tempfile::tempdir().unwrap();
        let missing_path = temp_dir.path().join("missing.velanothumbnail");

        // The file does not exist: an error about reading it would mean it was opened.
        let thumbnail = generate_image_thumbnail_file(
            temp_dir.path().join("cache"),
            None,
            missing_path.to_string_lossy().to_string(),
            100,
            10,
            THUMBNAIL_MAX_DIMENSION,
            OfficePreviews::default(),
        )
        .unwrap();

        assert_eq!(thumbnail, None);
    }

    #[test]
    fn raw_image_view_is_an_oriented_jpeg() {
        let temp_dir = tempfile::tempdir().unwrap();
        let source_path = write_source(
            temp_dir.path(),
            "photo.cr2",
            &dng_with_jpeg_preview(800, 600, 6),
        );

        let result = generate_raw_image_view_file(
            temp_dir.path().join("cache"),
            source_path.to_string_lossy().to_string(),
        )
        .unwrap();

        let reader = image::ImageReader::open(&result)
            .unwrap()
            .with_guessed_format()
            .unwrap();
        assert_eq!(reader.format(), Some(image::ImageFormat::Jpeg));
        assert_eq!(reader.into_dimensions().unwrap(), (600, 800));
    }

    /// A JPEG with an Exif orientation tag (6 = turned 90 degrees clockwise), or none.
    fn write_test_jpeg(path: &Path, width: u32, height: u32, orientation: Option<u8>) {
        use image::ImageEncoder;
        let image = image::RgbImage::from_pixel(width, height, image::Rgb([200, 80, 40]));
        let mut encoder =
            image::codecs::jpeg::JpegEncoder::new_with_quality(File::create(path).unwrap(), 90);
        if let Some(orientation) = orientation {
            let mut exif = vec![0x49, 0x49, 42, 0, 8, 0, 0, 0, 1, 0];
            exif.extend_from_slice(&[0x12, 0x01, 3, 0, 1, 0, 0, 0, orientation, 0, 0, 0]);
            exif.extend_from_slice(&[0, 0, 0, 0]);
            encoder.set_exif_metadata(exif).unwrap();
        }
        encoder
            .write_image(&image, width, height, image::ExtendedColorType::Rgb8)
            .unwrap();
    }

    fn jpeg_thumbnail(temp_dir: &Path, orientation: Option<u8>) -> (u32, u32, image::Rgb<u8>) {
        let source_path = temp_dir.join("photo.jpg");
        write_test_jpeg(&source_path, 2400, 1200, orientation);

        let result = generate_image_thumbnail_file(
            temp_dir.join("cache"),
            None,
            source_path.to_string_lossy().to_string(),
            100,
            source_path.metadata().unwrap().len(),
            256,
            OfficePreviews::default(),
        )
        .unwrap()
        .expect("thumbnail path");
        let thumbnail = image::open(&result).unwrap().to_rgb8();

        (
            thumbnail.width(),
            thumbnail.height(),
            *thumbnail.get_pixel(thumbnail.width() / 2, thumbnail.height() / 2),
        )
    }

    #[test]
    fn large_jpeg_is_decoded_small_and_fits_the_size() {
        let temp_dir = tempfile::tempdir().unwrap();

        let (width, height, center) = jpeg_thumbnail(temp_dir.path(), None);

        assert_eq!((width, height), (256, 128));
        assert!(center.0[0].abs_diff(200) < 8 && center.0[1].abs_diff(80) < 8);
    }

    #[test]
    fn jpeg_dimensions_need_only_the_header() {
        let temp_dir = tempfile::tempdir().unwrap();
        let path = temp_dir.path().join("photo.jpg");
        write_test_jpeg(&path, 640, 320, Some(6));
        let content = fs::read(&path).unwrap();
        fs::write(&path, &content[..content.len() / 2]).unwrap();
        assert_eq!(jpeg_dimensions(&path), Some((640, 320)));

        let png_path = temp_dir.path().join("really-a-png.jpg");
        write_test_png(&png_path, 30, 20);
        assert_eq!(jpeg_dimensions(&png_path), None);
        assert_eq!(image_dimensions(&png_path), Ok((30, 20)));

        // Wider than the limit, with few pixels.
        let wide_path = temp_dir.path().join("wide.jpg");
        write_test_jpeg(&wide_path, MAX_THUMBNAIL_SOURCE_DIMENSION + 1, 8, None);
        assert!(image_dimensions(&wide_path).is_err());
    }

    #[test]
    fn a_small_lossless_header_does_not_hide_a_huge_jpeg() {
        let temp_dir = tempfile::tempdir().unwrap();
        let path = temp_dir.path().join("photo.jpg");
        write_test_jpeg(&path, 64, 64, None);
        let content = fs::read(&path).unwrap();
        let header = content
            .windows(2)
            .position(|marker| marker == [0xff, 0xc0])
            .unwrap();
        let header_end = header + 2 + usize::from(content[header + 3]);
        // Marker, length, precision, height, width, number of components, 3 bytes for each.
        let mut lossless = content[header..header_end].to_vec();
        lossless[1] = 0xc3;
        for component in 0..3 {
            lossless[12 + component * 3] = 0;
        }
        let mut huge = content[header..].to_vec();
        huge[5..9].copy_from_slice(&[0x4e, 0x20, 0x4e, 0x20]);
        fs::write(&path, [&content[..header], &lossless, &huge].concat()).unwrap();

        assert_eq!(jpeg_dimensions(&path), None);
        assert_eq!(image_dimensions(&path), Ok((20_000, 20_000)));
        let error = decode_image_thumbnail_source(&path, 256).unwrap_err();
        assert!(error.contains("too large"), "{error}");

        // The decoder for small copies checks the size of the picture itself, too.
        fs::write(&path, [&content[..header], &huge].concat()).unwrap();
        let error = decode_scaled_jpeg(&path, 256).unwrap_err();
        assert!(error.contains("too large"), "{error}");
        fs::write(&path, [&content[..header], &lossless].concat()).unwrap();
        let error = decode_scaled_jpeg(&path, 256).unwrap_err();
        assert!(error.contains("Unsupported"), "{error}");
    }

    #[test]
    fn pictures_shrink_like_the_image_crate() {
        for (width, height) in [(500, 375), (375, 500), (1000, 563), (900, 3), (257, 256)] {
            let picture =
                DynamicImage::ImageRgba8(image::RgbaImage::from_fn(width, height, |x, y| {
                    image::Rgba([x * 7, y * 5, x + y, x * 3].map(|value| (value % 256) as u8))
                }));

            for picture in [DynamicImage::ImageRgb8(picture.to_rgb8()), picture] {
                let expected = picture.resize(256, 256, IMAGE_THUMBNAIL_RESIZE_FILTER);
                let result = fit_within(picture, 256);

                assert_eq!(result.color(), expected.color());
                assert_eq!(result.width(), expected.width());
                assert_eq!(result.height(), expected.height());
                assert!(result
                    .as_bytes()
                    .iter()
                    .zip(expected.as_bytes())
                    .all(|(result, expected)| result.abs_diff(*expected) <= 2));
            }
        }
    }

    #[test]
    fn jpeg_thumbnail_follows_the_exif_orientation() {
        let temp_dir = tempfile::tempdir().unwrap();

        assert_eq!(jpeg_thumbnail(temp_dir.path(), Some(6)).0, 128);
    }

    #[test]
    fn shared_previews_are_small_copies_in_the_same_format() {
        let temp_dir = tempfile::tempdir().unwrap();
        let photo = temp_dir.path().join("photo.jpg");
        write_test_jpeg(&photo, 2400, 1200, Some(6));
        let preview = shared_picture_preview(&photo, 320).unwrap().unwrap();
        assert_eq!(
            image::guess_format(&preview).unwrap(),
            image::ImageFormat::Jpeg
        );
        let picture = image::load_from_memory(&preview).unwrap();
        assert_eq!((picture.width(), picture.height()), (160, 320));

        let transparent = temp_dir.path().join("logo.png");
        image::RgbaImage::from_fn(900, 600, |x, y| {
            image::Rgba([
                (x * 7) as u8,
                (y * 5) as u8,
                9,
                if x < 450 { 0 } else { 255 },
            ])
        })
        .save(&transparent)
        .unwrap();
        let preview = shared_picture_preview(&transparent, 320).unwrap().unwrap();
        assert_eq!(
            image::guess_format(&preview).unwrap(),
            image::ImageFormat::Png
        );
        let picture = image::load_from_memory(&preview).unwrap().to_rgba8();
        assert_eq!((picture.width(), picture.height()), (320, 213));
        assert_eq!(picture.get_pixel(10, 100).0[3], 0);
        assert_eq!(picture.get_pixel(300, 100).0[3], 255);
        assert_eq!(fs::read_dir(temp_dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn shared_previews_leave_other_pictures_alone() {
        let temp_dir = tempfile::tempdir().unwrap();
        let path = |name: &str| temp_dir.path().join(name);
        write_test_animated_gif(&path("a.gif"), 600, 600, 2);
        write_test_animated_gif(&path("gif.png"), 600, 600, 2);
        write_test_bmp(&path("bmp.jpg"), 600, 600);
        write_test_bmp(&path("a.bmp"), 600, 600);
        write_test_jpeg(&path("small.jpg"), 300, 200, None);
        for name in ["a.webp", "a.avif", "a.svg", "a.txt"] {
            write_test_jpeg(&path("photo.jpg"), 900, 600, None);
            fs::rename(path("photo.jpg"), path(name)).unwrap();
        }
        for entry in fs::read_dir(temp_dir.path()).unwrap() {
            let entry = entry.unwrap().path();
            assert_eq!(shared_picture_preview(&entry, 320), Ok(None), "{entry:?}");
        }

        fs::write(path("broken.jpg"), [0xff, 0xd8, 0xff, 0xe0, 0, 1]).unwrap();
        // 20000 x 20000 pixels in the header, no picture behind it.
        write_test_jpeg(&path("huge.jpg"), 64, 64, None);
        let mut content = fs::read(path("huge.jpg")).unwrap();
        let header = content
            .windows(2)
            .position(|marker| marker == [0xff, 0xc0])
            .unwrap();
        content[header + 5..header + 9].copy_from_slice(&[0x4e, 0x20, 0x4e, 0x20]);
        fs::write(path("huge.jpg"), content).unwrap();
        // Too large to be read at all.
        write_test_png(&path("long.png"), 900, 600);
        let long = File::options().write(true).open(path("long.png")).unwrap();
        long.set_len(MAX_THUMBNAIL_SOURCE_FILE_SIZE_BYTES + 1)
            .unwrap();
        // 49 million pixels are fine, but not with 8 bytes each.
        let deep = File::create(path("deep.png")).unwrap();
        let mut encoder = png::Encoder::new(deep, 7000, 7000);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Sixteen);
        let mut writer = encoder.write_header().unwrap();
        writer.write_chunk(png::chunk::IDAT, &[]).unwrap();
        drop(writer);
        for name in ["broken.jpg", "huge.jpg", "long.png", "deep.png"] {
            assert_eq!(shared_picture_preview(&path(name), 320), Ok(None), "{name}");
        }
    }

    #[test]
    fn a_shared_preview_ends_at_its_time_limit() {
        let temp_dir = tempfile::tempdir().unwrap();
        let photo = temp_dir.path().join("photo.jpg");
        write_test_jpeg(&photo, 2400, 1200, None);
        let decode = |deadline| {
            let source = File::open(&photo).unwrap();
            decode_scaled_jpeg_from(BufReader::new(ReadUntil { source, deadline }), 320)
        };
        assert!(decode(Instant::now() + SHARED_PREVIEW_MAX_TIME).is_ok());
        assert!(decode(Instant::now()).is_err());
    }

    #[test]
    fn a_photo_is_decoded_small() {
        let temp_dir = tempfile::tempdir().unwrap();
        let path = temp_dir.path().join("photo.jpg");
        write_test_jpeg(&path, 2400, 1200, Some(6));

        let image = decode_scaled_jpeg(&path, 256).unwrap();

        assert_eq!((image.width(), image.height()), (150, 300));
    }

    fn write_test_png(path: &Path, width: u32, height: u32) {
        let image = image::RgbaImage::from_pixel(width, height, image::Rgba([32, 64, 96, 255]));
        image
            .save_with_format(path, image::ImageFormat::Png)
            .unwrap();
    }

    fn write_test_bmp(path: &Path, width: u32, height: u32) {
        let image = image::RgbaImage::from_pixel(width, height, image::Rgba([32, 64, 96, 255]));
        image
            .save_with_format(path, image::ImageFormat::Bmp)
            .unwrap();
    }

    fn write_test_tiff(path: &Path, width: u32, height: u32) {
        let image = image::RgbaImage::from_pixel(width, height, image::Rgba([32, 64, 96, 255]));
        image
            .save_with_format(path, image::ImageFormat::Tiff)
            .unwrap();
    }

    fn write_test_animated_gif(path: &Path, width: u32, height: u32, frame_count: u16) {
        use image::codecs::gif::{GifEncoder, Repeat};
        use image::ExtendedColorType;
        use std::io::BufWriter;

        let file = File::create(path).unwrap();
        let mut encoder = GifEncoder::new(BufWriter::new(file));
        encoder.set_repeat(Repeat::Infinite).unwrap();

        for frame_index in 0..frame_count {
            let red = frame_index.saturating_mul(40).min(255) as u8;
            let pixel_count = (width as usize) * (height as usize);
            let mut pixels = Vec::with_capacity(pixel_count * 3);

            for _ in 0..pixel_count {
                pixels.extend_from_slice(&[red, 0, 0]);
            }

            encoder
                .encode(&pixels, width, height, ExtendedColorType::Rgb8)
                .unwrap();
        }
    }

    #[test]
    fn thumbnail_cache_key_changes_when_metadata_changes() {
        let first_key = thumbnail_cache_key("C:/photos/image.jpg", 100, 200, 384);
        let second_key = thumbnail_cache_key("C:/photos/image.jpg", 101, 200, 384);
        let third_key = thumbnail_cache_key("C:/photos/image.jpg", 100, 201, 384);

        assert_ne!(first_key, second_key);
        assert_ne!(first_key, third_key);
    }

    #[test]
    fn thumbnail_dimension_is_clamped_to_backend_cap() {
        assert_eq!(
            normalize_thumbnail_max_dimension(None),
            THUMBNAIL_MAX_DIMENSION
        );
        assert_eq!(normalize_thumbnail_max_dimension(Some(1)), 1);
        assert_eq!(
            normalize_thumbnail_max_dimension(Some(0)),
            THUMBNAIL_MAX_DIMENSION
        );
        assert_eq!(normalize_thumbnail_max_dimension(Some(1024)), 1024);
        assert_eq!(
            normalize_thumbnail_max_dimension(Some(10_000)),
            THUMBNAIL_LARGEST_DIMENSION
        );
    }

    #[test]
    fn thumbnail_cache_descendant_paths_are_detected() {
        assert!(path_is_same_or_descendant(
            Path::new("/tmp/vela/image-thumbnails/thumb.png"),
            Path::new("/tmp/vela/image-thumbnails")
        ));
        assert!(path_is_same_or_descendant(
            Path::new("/tmp/vela/image-thumbnails"),
            Path::new("/tmp/vela/image-thumbnails")
        ));
        assert!(!path_is_same_or_descendant(
            Path::new("/tmp/vela/photo.png"),
            Path::new("/tmp/vela/image-thumbnails")
        ));
    }

    #[test]
    fn thumbnail_cache_images_return_source_path() {
        let temp_dir = tempfile::tempdir().unwrap();
        let thumbnail_path = temp_dir.path().join("thumb.png");
        fs::write(&thumbnail_path, b"not decoded").unwrap();

        let result = generate_image_thumbnail_file(
            temp_dir.path().to_path_buf(),
            None,
            thumbnail_path.to_string_lossy().to_string(),
            100,
            11,
            384,
            OfficePreviews::default(),
        )
        .unwrap()
        .expect("thumbnail path");

        assert_eq!(
            result,
            thumbnail_path.canonicalize().unwrap().to_string_lossy()
        );
    }

    #[test]
    fn small_thumbnail_sources_return_source_path() {
        let temp_dir = tempfile::tempdir().unwrap();
        let source_path = temp_dir.path().join("source.png");
        let cache_dir = temp_dir.path().join("cache");
        write_test_png(&source_path, 128, 128);

        let result = generate(temp_dir.path(), &source_path);

        assert_eq!(
            result,
            source_path.canonicalize().unwrap().to_string_lossy()
        );
        assert_eq!(fs::read_dir(&cache_dir).unwrap().count(), 0);
    }

    #[test]
    fn small_tiff_sources_generate_cached_png() {
        let temp_dir = tempfile::tempdir().unwrap();
        let source_path = temp_dir.path().join("source.tiff");
        write_test_tiff(&source_path, 128, 128);

        assert_cached_png(temp_dir.path(), &source_path);
    }

    #[test]
    fn small_dimension_large_sources_generate_cached_png() {
        let temp_dir = tempfile::tempdir().unwrap();
        let source_path = temp_dir.path().join("source.bmp");
        write_test_bmp(&source_path, 384, 384);
        assert!(
            source_path.metadata().unwrap().len() > MAX_ORIGINAL_IMAGE_THUMBNAIL_SOURCE_SIZE_BYTES
        );

        assert_cached_png(temp_dir.path(), &source_path);
    }

    #[test]
    fn a_png_named_gif_still_decodes() {
        let temp_dir = tempfile::tempdir().unwrap();
        let source_path = temp_dir.path().join("photo.gif");
        image::RgbaImage::from_pixel(40, 30, image::Rgba([1, 2, 3, 255]))
            .save_with_format(&source_path, image::ImageFormat::Png)
            .unwrap();

        let image = decode_image_thumbnail_source(&source_path, 20).unwrap();

        assert_eq!((image.width(), image.height()), (40, 30));
    }

    #[test]
    fn small_gif_sources_generate_cached_png() {
        let temp_dir = tempfile::tempdir().unwrap();
        let source_path = temp_dir.path().join("source.gif");
        write_test_animated_gif(&source_path, 128, 128, 4);
        assert!(
            source_path.metadata().unwrap().len() <= MAX_ORIGINAL_IMAGE_THUMBNAIL_SOURCE_SIZE_BYTES
        );

        assert_cached_png(temp_dir.path(), &source_path);
    }

    #[test]
    fn thumbnail_source_size_is_limited() {
        let result =
            validate_image_thumbnail_source(MAX_THUMBNAIL_SOURCE_FILE_SIZE_BYTES + 1, 100, 100);

        assert!(result.is_err());
    }

    #[test]
    fn thumbnail_source_dimensions_are_limited() {
        let oversized_height = (MAX_THUMBNAIL_SOURCE_PIXELS / 100) + 1;
        let result = validate_image_thumbnail_source(1024, 100, oversized_height as u32);

        assert!(result.is_err());
    }

    fn write_cached(cache_dir: &Path, name: &str, size: u64, second: u64) {
        let file = File::create(cache_dir.join(name)).unwrap();
        file.set_len(size).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_secs(second))
            .unwrap();
    }

    #[test]
    fn a_full_thumbnail_cache_loses_only_its_oldest_items() {
        let temp_dir = tempfile::tempdir().unwrap();
        let cache_dir = temp_dir.path();
        let limit = MAX_THUMBNAIL_CACHE_ITEM_COUNT;

        for index in 1..limit {
            write_cached(cache_dir, &format!("{index}.png"), 5, index as u64);
        }
        enforce_thumbnail_cache_limits(cache_dir).unwrap();
        assert_eq!(fs::read_dir(cache_dir).unwrap().count(), limit - 1);

        write_cached(cache_dir, "0.png", 5, 0);
        enforce_thumbnail_cache_limits(cache_dir).unwrap();
        let removed = limit / 5;
        for index in 0..limit {
            let exists = cache_dir.join(format!("{index}.png")).exists();
            assert_eq!(exists, index >= removed, "{index}");
        }
    }

    #[test]
    fn a_too_large_thumbnail_cache_loses_only_its_oldest_items() {
        let temp_dir = tempfile::tempdir().unwrap();
        let part = MAX_THUMBNAIL_CACHE_SIZE_BYTES / 4;
        for index in 0..5 {
            write_cached(temp_dir.path(), &format!("{index}.png"), part, index);
        }

        enforce_thumbnail_cache_limits(temp_dir.path()).unwrap();

        let left: Vec<_> = (0..5)
            .filter(|index| temp_dir.path().join(format!("{index}.png")).exists())
            .collect();
        assert_eq!(left, [2, 3, 4]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_thumbnails_are_shared_with_other_file_managers() {
        let temp_dir = tempfile::tempdir().unwrap();
        let shared_root = temp_dir.path().join("thumbnails");
        let source_path = temp_dir.path().join("large.png");
        write_test_png(&source_path, 1200, 600);
        let generate = |path: &Path| {
            generate_image_thumbnail_file(
                temp_dir.path().join("cache"),
                Some(shared_root.clone()),
                path.to_string_lossy().to_string(),
                100,
                path.metadata().unwrap().len(),
                384,
                OfficePreviews::default(),
            )
        };

        let result = generate(&source_path).unwrap().expect("thumbnail path");
        let source = crate::freedesktop_thumbnails::Source::new(&source_path).unwrap();
        let expected = crate::freedesktop_thumbnails::find_cached(&shared_root, &source, 384);
        assert_eq!(Some(Path::new(&result).to_path_buf()), expected);
        assert!(result.contains("/x-large/"));
        assert_eq!(image::image_dimensions(&result).unwrap(), (512, 256));
        assert_eq!(
            generate(&source_path).unwrap().expect("thumbnail path"),
            result
        );

        // A thumbnail inside the shared cache is shown as it is.
        assert_eq!(
            generate(Path::new(&result))
                .unwrap()
                .expect("thumbnail path"),
            result
        );

        let text_path = temp_dir.path().join("notes.unknown-type");
        fs::write(&text_path, b"plain text").unwrap();
        assert_eq!(generate(&text_path).unwrap(), None);
    }

    /// Office previews switched off: a page Office drew earlier still serves new sizes.
    #[cfg(windows)]
    #[test]
    fn a_drawn_office_page_serves_new_sizes_with_office_previews_off() {
        let temp_dir = tempfile::tempdir().unwrap();
        let cache_dir = temp_dir.path().join("cache");
        fs::create_dir_all(&cache_dir).unwrap();
        let source = temp_dir.path().join("Bericht.docx");
        fs::write(&source, b"not a document").unwrap();
        let path = source.to_string_lossy().to_string();
        let page = office_page_path(&cache_dir, &path, 1, 14);
        image::RgbImage::new(271, THUMBNAIL_MAX_DIMENSION)
            .save(&page)
            .unwrap();

        let thumbnail = generate_image_thumbnail_file(
            cache_dir,
            None,
            path,
            1,
            14,
            128,
            OfficePreviews::default(),
        )
        .unwrap()
        .expect("thumbnail path");

        assert_ne!(Path::new(&thumbnail), page);
        let (width, height) = image::image_dimensions(&thumbnail).unwrap();
        assert_eq!(width.max(height), 128);
    }

    /// A large preview that fails shows the largest smaller one of the same file version.
    #[cfg(windows)]
    #[test]
    fn a_failed_large_preview_falls_back_to_a_smaller_one() {
        let temp_dir = tempfile::tempdir().unwrap();
        let cache_dir = temp_dir.path().join("cache");
        fs::create_dir_all(&cache_dir).unwrap();
        let source = temp_dir.path().join("Bericht.docx");
        fs::write(&source, b"not a document").unwrap();
        let path = source.to_string_lossy().to_string();
        // Sizes the frontend asked for earlier in this session.
        OFFICE_SIZES.lock().unwrap().extend([32, 96, 200]);
        let small = thumbnail_cache_path(&cache_dir, &path, 1, 14, 96);
        image::RgbImage::new(74, 96).save(&small).unwrap();
        image::RgbImage::new(10, 10)
            .save(thumbnail_cache_path(&cache_dir, &path, 1, 14, 32))
            .unwrap();
        // Another version of the file does not count.
        image::RgbImage::new(10, 10)
            .save(thumbnail_cache_path(&cache_dir, &path, 2, 14, 200))
            .unwrap();

        let thumbnail =
            generate_image_thumbnail_file(cache_dir, None, path, 1, 14, 256, Default::default())
                .unwrap()
                .expect("thumbnail path");

        assert_eq!(Path::new(&thumbnail), small);
    }

    /// Times Office previews through the cache: a first Word file, a second one, the first
    /// again in other sizes and from the cache. `VELA_OFFICE_TIMING` is a folder with
    /// `first.docx` and `second.docx`; with `VELA_OFFICE_WARM_UP` set, Word starts in the
    /// background 10 s before. Run on its own, because it ends with `shutdown`:
    /// `cargo test --lib office_preview_timings -- --ignored --nocapture`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn office_preview_timings() {
        let folder = std::path::PathBuf::from(std::env::var("VELA_OFFICE_TIMING").unwrap());
        let cache = tempfile::tempdir().unwrap();
        let file = |name: &str| {
            let path = folder.join(name);
            let metadata = path.metadata().unwrap();
            OfficeFile {
                size: metadata.len(),
                path: path.to_string_lossy().to_string(),
                modified_time: crate::utils::metadata_modified_time_unix_ms(&metadata),
            }
        };
        if std::env::var_os("VELA_OFFICE_WARM_UP").is_some() {
            warm_up_office(cache.path(), &[file("first.docx")]);
            std::thread::sleep(std::time::Duration::from_secs(10));
        }
        for (name, size) in [
            ("first.docx", THUMBNAIL_MAX_DIMENSION),
            ("second.docx", THUMBNAIL_MAX_DIMENSION),
            ("first.docx", 128),
            ("first.docx", 256),
            ("first.docx", THUMBNAIL_MAX_DIMENSION),
        ] {
            let file = file(name);
            let started = std::time::Instant::now();
            let thumbnail = generate_image_thumbnail_file(
                cache.path().to_path_buf(),
                None,
                file.path,
                file.modified_time,
                file.size,
                size,
                OfficePreviews {
                    enabled: true,
                    first: false,
                },
            );
            println!("{name} {size}: {} ms", started.elapsed().as_millis());
            assert!(thumbnail.is_ok(), "{thumbnail:?}");
        }
        crate::windows_office_preview::shutdown();
    }
}
