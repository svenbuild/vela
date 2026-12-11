// SPDX-License-Identifier: GPL-3.0-or-later

//! Zip packages: 3MF, Office Open XML (Word, Excel, PowerPoint, Visio) and OpenDocument.
//! Each can store a thumbnail picture.

use std::{fs, io::Read, path::Path};

use image::DynamicImage;

use super::embedded::decode_picture;

// Where 3MF and OpenDocument files keep their picture when no relationship names it.
const USUAL_THUMBNAILS: [&str; 2] = ["Metadata/thumbnail.png", "Thumbnails/thumbnail.png"];
// The relationship list is a few lines; a stored picture is small.
const MAX_RELATIONSHIPS_BYTES: u64 = 1024 * 1024;
const MAX_PICTURE_BYTES: u64 = 16 * 1024 * 1024;

/// The value of `name="..."` in the attribute text of one XML tag.
pub fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = tag;
    while let Some(found) = rest.find(name) {
        let before = rest[..found].chars().last();
        let after = rest[found + name.len()..].trim_start();
        rest = &rest[found + name.len()..];
        if before.is_some_and(char::is_whitespace) {
            if let Some(value) = after.strip_prefix('=') {
                let value = value.trim_start();
                let quote = value.chars().next()?;
                let value = &value[quote.len_utf8()..];
                return value.find(quote).map(|end| &value[..end]);
            }
        }
    }
    None
}

pub struct Package {
    archive: zip::ZipArchive<fs::File>,
    pub names: Vec<String>,
    // One budget for all entries, so many large entries cannot add up.
    bytes_left: u64,
}

impl Package {
    pub fn open(path: &Path, max_bytes: u64) -> Result<Self, String> {
        let file = fs::File::open(path).map_err(|error| format!("Failed to open file: {error}"))?;
        let archive = zip::ZipArchive::new(file)
            .map_err(|error| format!("Failed to read zip package: {error}"))?;
        let names = archive
            .file_names()
            .filter_map(|name| Some(name.ok()?.into_owned()))
            .collect();
        Ok(Self {
            archive,
            names,
            bytes_left: max_bytes,
        })
    }

    pub fn read(&mut self, name: &str) -> Result<Vec<u8>, String> {
        self.read_at_most(name, u64::MAX)
    }

    fn read_at_most(&mut self, name: &str, max_bytes: u64) -> Result<Vec<u8>, String> {
        let mut bytes = Vec::new();
        self.archive
            .by_name(name)
            .map_err(|error| format!("Failed to read package entry: {error}"))?
            .take(self.bytes_left.min(max_bytes))
            .read_to_end(&mut bytes)
            .map_err(|error| format!("Failed to read package entry: {error}"))?;
        self.bytes_left -= bytes.len() as u64;
        Ok(bytes)
    }

    /// The stored thumbnail: the one the package relationships name, else the usual place.
    /// Pictures the image decoder does not know (EMF, WMF) count as missing.
    pub fn thumbnail(&mut self) -> Option<DynamicImage> {
        let named = self
            .read_at_most("_rels/.rels", MAX_RELATIONSHIPS_BYTES)
            .ok()
            .and_then(|bytes| {
                String::from_utf8_lossy(&bytes)
                    .split('<')
                    .filter(|tag| {
                        attribute(tag, "Type").is_some_and(|kind| kind.ends_with("/thumbnail"))
                    })
                    .find_map(|tag| {
                        Some(
                            // Targets start at the package root: "/a", "./a" and "a" are the same.
                            attribute(tag, "Target")?
                                .trim_start_matches("./")
                                .trim_start_matches('/')
                                .to_string(),
                        )
                    })
            });
        let usual = self
            .names
            .iter()
            .find(|name| {
                USUAL_THUMBNAILS
                    .iter()
                    .any(|usual| name.eq_ignore_ascii_case(usual))
            })
            .cloned();
        [named, usual].into_iter().flatten().find_map(|name| {
            decode_picture(&self.read_at_most(&name, MAX_PICTURE_BYTES).ok()?).ok()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn png_bytes(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        image::RgbImage::new(width, height)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        bytes
    }

    fn write_package(path: &Path, entries: &[(&str, &[u8])]) {
        let mut writer = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for (name, bytes) in entries {
            writer
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(bytes).unwrap();
        }
        writer.finish().unwrap();
    }

    #[test]
    fn office_files_use_the_thumbnail_their_relationships_name() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("slides.pptx");
        let relationships = br#"<?xml version="1.0"?><Relationships><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail" Target="./docProps/thumbnail.jpeg"/></Relationships>"#;
        write_package(
            &path,
            &[
                ("_rels/.rels", relationships),
                ("docProps/thumbnail.jpeg", &png_bytes(4, 3)),
            ],
        );

        let picture = Package::open(&path, 1 << 20).unwrap().thumbnail().unwrap();
        assert_eq!((picture.width(), picture.height()), (4, 3));
    }

    #[test]
    fn opendocument_files_use_their_thumbnails_folder() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("text.odt");
        write_package(&path, &[("Thumbnails/thumbnail.png", &png_bytes(5, 7))]);

        let picture = Package::open(&path, 1 << 20).unwrap().thumbnail().unwrap();
        assert_eq!((picture.width(), picture.height()), (5, 7));
    }

    #[test]
    fn a_picture_the_decoder_does_not_know_counts_as_missing() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("letter.docx");
        let relationships = br#"<Relationships><Relationship Type=".../metadata/thumbnail" Target="docProps/thumbnail.emf"/></Relationships>"#;
        write_package(
            &path,
            &[
                ("_rels/.rels", relationships),
                ("docProps/thumbnail.emf", b"\x01\x00\x00\x00not a picture"),
            ],
        );

        assert!(Package::open(&path, 1 << 20).unwrap().thumbnail().is_none());
    }
}
