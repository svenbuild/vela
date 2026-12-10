// SPDX-License-Identifier: GPL-3.0-or-later

//! Preview pictures that CAD programs store inside their files: SolidWorks and DWG.

use std::{fs, io::Read, path::Path};

use flate2::read::DeflateDecoder;
use image::DynamicImage;

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
const OLE_SIGNATURE: [u8; 8] = *b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1";
// Each section of a SolidWorks 2015+ file starts with this marker.
const SOLIDWORKS_SECTION: &[u8] = b"\x14\x00\x06\x00\x08\x00";
const SOLIDWORKS_PREVIEW: &[u8] = b"PreviewPNG";
const MAX_PREVIEW_BYTES: usize = 16 * 1024 * 1024;
// All candidate sections of one file together; the marker also appears inside other data.
const MAX_INFLATED_BYTES: usize = 64 * 1024 * 1024;

/// A stored preview picture, decoded with the same size limits as other thumbnail sources.
pub fn decode_picture(bytes: &[u8]) -> Result<DynamicImage, String> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| format!("Failed to read CAD preview: {error}"))?;
    reader.limits(crate::image_thumbnails::thumbnail_decode_limits());
    reader
        .decode()
        .map_err(|error| format!("Failed to decode CAD preview: {error}"))
}

fn u32_at(bytes: &[u8], offset: usize) -> Option<usize> {
    let field = bytes.get(offset..offset.checked_add(4)?)?;
    Some(u32::from_le_bytes(field.try_into().ok()?) as usize)
}

/// SolidWorks 2015 and later: a chain of sections, each a header with sizes, a name whose bytes
/// have their two halves swapped, and raw deflate data. The largest "PreviewPNG" is the picture.
fn solidworks_sections_preview(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut best: Option<Vec<u8>> = None;
    let mut inflate_left = MAX_INFLATED_BYTES;
    let mut start = 0;
    while let Some(found) = find(&bytes[start..], SOLIDWORKS_SECTION) {
        if inflate_left == 0 {
            break;
        }
        let section = start + found;
        start = section + 1;
        let header = section + SOLIDWORKS_SECTION.len() + 4;
        let (Some(compressed), Some(unpacked), Some(name_length)) = (
            u32_at(bytes, header + 4),
            u32_at(bytes, header + 8),
            u32_at(bytes, header + 12),
        ) else {
            continue;
        };
        let name_start = header + 16;
        let Some(name) = bytes.get(name_start..name_start.saturating_add(name_length)) else {
            continue;
        };
        if !name
            .iter()
            .map(|byte| byte.rotate_left(4))
            .eq(SOLIDWORKS_PREVIEW.iter().copied())
            || unpacked > MAX_PREVIEW_BYTES
        {
            continue;
        }
        let data_start = name_start + name_length;
        let Some(data) = bytes.get(data_start..data_start.saturating_add(compressed)) else {
            continue;
        };
        // The marker also turns up inside other data; those hits do not inflate to a PNG,
        // which the first eight bytes already show.
        let mut decoder =
            DeflateDecoder::new(data).take(MAX_PREVIEW_BYTES.min(inflate_left) as u64);
        let mut png = vec![0u8; PNG_SIGNATURE.len()];
        let is_png = decoder.read_exact(&mut png).is_ok() && png == PNG_SIGNATURE;
        let inflated = is_png && decoder.read_to_end(&mut png).is_ok();
        inflate_left = inflate_left.saturating_sub(png.len());
        if inflated
            && best
                .as_ref()
                .is_none_or(|current| png.len() > current.len())
        {
            best = Some(png);
        }
    }
    best
}

/// SolidWorks up to 2014: an OLE compound file with a "PreviewPNG" stream.
fn solidworks_ole_preview(path: &Path) -> Result<Vec<u8>, String> {
    let mut file =
        cfb::open(path).map_err(|error| format!("Failed to open SolidWorks file: {error}"))?;
    let stream_path = file
        .walk()
        .find(|entry| entry.is_stream() && entry.name() == "PreviewPNG")
        .map(|entry| entry.path().to_path_buf())
        .ok_or("SolidWorks file has no preview")?;
    let mut png = Vec::new();
    file.open_stream(stream_path)
        .map_err(|error| format!("Failed to read SolidWorks preview: {error}"))?
        .take(MAX_PREVIEW_BYTES as u64)
        .read_to_end(&mut png)
        .map_err(|error| format!("Failed to read SolidWorks preview: {error}"))?;
    Ok(png)
}

pub fn solidworks_preview(path: &Path) -> Result<DynamicImage, String> {
    let read_error = |error| format!("Failed to read SolidWorks file: {error}");
    let mut signature = [0u8; 8];
    let is_ole = fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut signature))
        .is_ok_and(|()| signature == OLE_SIGNATURE);
    if is_ole {
        return decode_picture(&solidworks_ole_preview(path)?);
    }
    let bytes = fs::read(path).map_err(read_error)?;
    decode_picture(&solidworks_sections_preview(&bytes).ok_or("SolidWorks file has no preview")?)
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// A BMP without its file header (as DWG stores it) with the header put back.
fn decode_dib(dib: &[u8]) -> Result<DynamicImage, String> {
    let header_size = u32_at(dib, 0).ok_or("Broken DWG preview")?;
    let bit_count = dib
        .get(14..16)
        .map(|bits| u16::from_le_bytes([bits[0], bits[1]]))
        .unwrap_or(0);
    let compression = u32_at(dib, 16).unwrap_or(0);
    let colors_used = u32_at(dib, 32).unwrap_or(0);
    let palette = match (colors_used, bit_count) {
        (0, 1..=8) => 1 << bit_count,
        (used, _) => used,
    } * 4;
    // BI_BITFIELDS keeps three colour masks after a 40-byte header.
    let masks = if compression == 3 && header_size == 40 {
        12
    } else {
        0
    };
    let pixel_offset = 14 + header_size + palette + masks;
    let mut file = Vec::with_capacity(14 + dib.len());
    file.extend_from_slice(b"BM");
    file.extend_from_slice(&((14 + dib.len()) as u32).to_le_bytes());
    file.extend_from_slice(&[0; 4]);
    file.extend_from_slice(&(pixel_offset as u32).to_le_bytes());
    file.extend_from_slice(dib);
    decode_picture(&file)
}

/// DWG (R13 and later): offset 0x0D points to an image section with a list of pictures:
/// code 2 is a BMP, 3 a WMF, 6 a PNG.
pub fn dwg_preview(path: &Path) -> Result<DynamicImage, String> {
    let bytes = fs::read(path).map_err(|error| format!("Failed to read DWG file: {error}"))?;
    if !bytes.starts_with(b"AC10") {
        return Err("Not a DWG file R13 or later".to_string());
    }
    let section = u32_at(&bytes, 0x0D).ok_or("Broken DWG file")?;
    // 16-byte sentinel, overall size, number of pictures.
    let count = *bytes.get(section + 20).ok_or("Broken DWG file")?;
    let mut bitmap = None;
    for index in 0..usize::from(count) {
        let entry = section + 21 + index * 9;
        let (Some(&code), Some(start), Some(size)) = (
            bytes.get(entry),
            u32_at(&bytes, entry + 1),
            u32_at(&bytes, entry + 5),
        ) else {
            break;
        };
        let Some(data) = bytes.get(start..start.saturating_add(size)) else {
            continue;
        };
        match code {
            6 => return decode_picture(data),
            2 => bitmap = Some(data),
            _ => {}
        }
    }
    decode_dib(bitmap.ok_or("DWG file has no preview")?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::DeflateEncoder, Compression};
    use std::io::Write;

    fn png_bytes(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        DynamicImage::new_rgb8(width, height)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        bytes
    }

    fn solidworks_section(name: &[u8], data: &[u8]) -> Vec<u8> {
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(data).unwrap();
        let compressed = encoder.finish().unwrap();
        let mut section = SOLIDWORKS_SECTION.to_vec();
        section.extend_from_slice(&[0; 8]);
        for value in [compressed.len(), data.len(), name.len()] {
            section.extend_from_slice(&(value as u32).to_le_bytes());
        }
        section.extend(name.iter().map(|byte| byte.rotate_right(4)));
        section.extend_from_slice(&compressed);
        section
    }

    #[test]
    fn solidworks_preview_is_the_largest_png_section() {
        let mut file = vec![0u8; 20];
        file.extend(solidworks_section(b"Preview", b"bitmap"));
        file.extend(solidworks_section(SOLIDWORKS_PREVIEW, &png_bytes(4, 3)));
        file.extend(solidworks_section(SOLIDWORKS_PREVIEW, &png_bytes(64, 48)));
        let temp_dir = tempfile::tempdir().unwrap();
        let path = temp_dir.path().join("part.SLDPRT");
        fs::write(&path, file).unwrap();

        let image = solidworks_preview(&path).unwrap();

        assert_eq!((image.width(), image.height()), (64, 48));
    }

    #[test]
    fn dwg_preview_reads_the_bitmap_entry() {
        let mut bmp = Vec::new();
        DynamicImage::new_rgb8(5, 4)
            .write_to(&mut std::io::Cursor::new(&mut bmp), image::ImageFormat::Bmp)
            .unwrap();
        let dib = &bmp[14..];
        let mut file = b"AC1032".to_vec();
        file.resize(0x0D, 0);
        let section = 0x40usize;
        file.extend_from_slice(&(section as u32).to_le_bytes());
        file.resize(section + 20, 0);
        file.push(1);
        let start = section + 30;
        file.push(2);
        file.extend_from_slice(&(start as u32).to_le_bytes());
        file.extend_from_slice(&(dib.len() as u32).to_le_bytes());
        file.extend_from_slice(dib);
        let temp_dir = tempfile::tempdir().unwrap();
        let path = temp_dir.path().join("plan.dwg");
        fs::write(&path, file).unwrap();

        let image = dwg_preview(&path).unwrap();

        assert_eq!((image.width(), image.height()), (5, 4));
    }
}
