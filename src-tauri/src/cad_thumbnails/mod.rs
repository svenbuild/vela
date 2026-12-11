// SPDX-License-Identifier: GPL-3.0-or-later

//! Thumbnails of CAD files on every platform. SolidWorks, DWG and 3MF files bring their own
//! picture; STEP, IGES and DXF are drawn as edges, STL, OBJ and 3MF meshes as shaded surfaces.
//! Office and OpenDocument files show the picture stored in their zip package.

mod dxf;
mod embedded;
mod geometry;
mod iges;
mod mesh;
mod package;
mod render;
mod step;

use std::{fs, path::Path};

use image::DynamicImage;

use package::Package;
use render::{Model, Up};

const CAD_EXTENSIONS: [&str; 12] = [
    "sldprt", "sldasm", "slddrw", "dwg", "dxf", "stl", "obj", "3mf", "step", "stp", "iges", "igs",
];
// Zip packages that may store a thumbnail picture.
const DOCUMENT_EXTENSIONS: [&str; 26] = [
    "docx", "docm", "dotx", "dotm", "xlsx", "xlsm", "xltx", "xltm", "pptx", "pptm", "potx", "potm",
    "ppsx", "ppsm", "vsdx", "vsdm", "odt", "ott", "ods", "ots", "odp", "otp", "odg", "otg", "odf",
    "odc",
];

// Model files are read whole; larger ones keep their icon.
const MAX_SOURCE_BYTES: u64 = 256 * 1024 * 1024;

fn read(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|error| format!("Failed to read CAD file: {error}"))
}

fn read_text(path: &Path) -> Result<String, String> {
    read(path).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

fn draw(model: Model, up: Up, size: u32) -> Result<DynamicImage, String> {
    render::render(&model, up, size).ok_or_else(|| "CAD file has nothing to draw".to_string())
}

fn render_file(path: &Path, extension: &str, size: u32) -> Result<DynamicImage, String> {
    let length = fs::metadata(path)
        .map_err(|error| format!("Failed to read CAD file: {error}"))?
        .len();
    if length > MAX_SOURCE_BYTES {
        return Err("CAD file is too large for a thumbnail".to_string());
    }
    match extension {
        "sldprt" | "sldasm" | "slddrw" => embedded::solidworks_preview(path),
        "dwg" => embedded::dwg_preview(path),
        "dxf" => draw(
            Model::Lines(dxf::read_dxf(&read_text(path)?)),
            Up::Flat,
            size,
        ),
        "step" | "stp" => draw(Model::Lines(step::read_step(&read(path)?)), Up::Z, size),
        "iges" | "igs" => draw(
            Model::Lines(iges::read_iges(&read_text(path)?)),
            Up::Z,
            size,
        ),
        "stl" => draw(Model::Triangles(mesh::read_stl(path)?), Up::Z, size),
        "obj" => draw(Model::Triangles(mesh::read_obj(path)?), Up::Y, size),
        "3mf" => match mesh::read_3mf(path, MAX_SOURCE_BYTES)? {
            mesh::ThreeMf::Picture(picture) => Ok(picture),
            mesh::ThreeMf::Mesh(triangles) => draw(Model::Triangles(triangles), Up::Z, size),
        },
        _ => Package::open(path, MAX_SOURCE_BYTES)?
            .thumbnail()
            .ok_or_else(|| "The file stores no thumbnail".to_string()),
    }
}

fn known_extension(path: &Path) -> Option<String> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    (CAD_EXTENSIONS.contains(&extension.as_str())
        || DOCUMENT_EXTENSIONS.contains(&extension.as_str()))
    .then_some(extension)
}

pub fn is_known_path(path: &Path) -> bool {
    known_extension(path).is_some()
}

/// A thumbnail for a CAD or document file, or `None` when Vela does not know the format.
pub fn render_thumbnail(path: &Path, size: u32) -> Option<Result<DynamicImage, String>> {
    known_extension(path).map(|extension| render_file(path, &extension, size))
}
