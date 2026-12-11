// SPDX-License-Identifier: GPL-3.0-or-later

//! Triangle meshes: STL, OBJ and 3MF.

use std::{fs, path::Path};

use image::DynamicImage;

use super::{
    geometry::Point,
    package::{attribute, Package},
};

type Triangles = Vec<[Point; 3]>;

// More triangles add nothing to a small picture; this keeps memory below about 200 MB.
const MAX_TRIANGLES: usize = 3_000_000;

fn number(text: &str) -> Option<f64> {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

pub fn read_stl(path: &Path) -> Result<Triangles, String> {
    let bytes = fs::read(path).map_err(|error| format!("Failed to read STL file: {error}"))?;
    let count = bytes
        .get(80..84)
        .map(|field| u32::from_le_bytes(field.try_into().unwrap()));
    // Binary files often start with "solid" too, so the size decides.
    if let Some(count) = count.filter(|count| 84 + 50 * *count as usize == bytes.len()) {
        let float = |offset: usize| {
            f64::from(f32::from_le_bytes(
                bytes[offset..offset + 4].try_into().unwrap(),
            ))
        };
        return Ok((0..(count as usize).min(MAX_TRIANGLES))
            .map(|index| {
                let base = 84 + index * 50 + 12;
                std::array::from_fn(|corner| {
                    std::array::from_fn(|axis| float(base + corner * 12 + axis * 4))
                })
            })
            .collect());
    }

    let text = String::from_utf8_lossy(&bytes);
    let mut corners = Vec::new();
    for line in text.lines() {
        let mut words = line.split_whitespace();
        if corners.len() >= MAX_TRIANGLES * 3 {
            break;
        }
        if words.next() == Some("vertex") {
            let values: Vec<f64> = words.filter_map(number).collect();
            if values.len() == 3 {
                corners.push([values[0], values[1], values[2]]);
            }
        }
    }
    Ok(corners.as_chunks::<3>().0.to_vec())
}

pub fn read_obj(path: &Path) -> Result<Triangles, String> {
    let bytes = fs::read(path).map_err(|error| format!("Failed to read OBJ file: {error}"))?;
    let text = String::from_utf8_lossy(&bytes);
    let mut vertices: Vec<Point> = Vec::new();
    let mut triangles = Vec::new();
    for line in text.lines() {
        if triangles.len() >= MAX_TRIANGLES {
            break;
        }
        let mut words = line.split_whitespace();
        match words.next() {
            Some("v") => {
                let values: Vec<f64> = words.take(3).filter_map(number).collect();
                if values.len() == 3 {
                    vertices.push([values[0], values[1], values[2]]);
                }
            }
            Some("f") => {
                // "f 1 2 3", "f 1/1/1 ...", negative indices count back from the last vertex.
                let corners: Vec<Point> = words
                    .take(MAX_TRIANGLES + 2)
                    .filter_map(|word| word.split('/').next()?.parse::<i64>().ok())
                    .filter_map(|index| {
                        let position = if index < 0 {
                            vertices.len() as i64 + index
                        } else {
                            index - 1
                        };
                        vertices.get(usize::try_from(position).ok()?).copied()
                    })
                    .collect();
                let room = MAX_TRIANGLES.saturating_sub(triangles.len());
                for index in 1..corners.len().saturating_sub(1).min(room + 1) {
                    triangles.push([corners[0], corners[index], corners[index + 1]]);
                }
            }
            _ => {}
        }
    }
    Ok(triangles)
}

/// The meshes of a 3MF model file, each object with its own vertex list. Object transforms
/// are not applied.
fn model_triangles(xml: &str, triangles: &mut Triangles) {
    let mut vertices: Vec<Point> = Vec::new();
    for tag in xml.split('<').skip(1) {
        if triangles.len() >= MAX_TRIANGLES {
            return;
        }
        let tag = tag.split('>').next().unwrap_or_default();
        let name = tag.split_whitespace().next().unwrap_or_default();
        let name = name
            .rsplit(':')
            .next()
            .unwrap_or(name)
            .trim_end_matches('/');
        match name {
            "mesh" => vertices.clear(),
            "vertex" => {
                let values: Vec<f64> = ["x", "y", "z"]
                    .iter()
                    .filter_map(|axis| number(attribute(tag, axis)?))
                    .collect();
                if values.len() == 3 {
                    vertices.push([values[0], values[1], values[2]]);
                }
            }
            "triangle" => {
                let corners: Vec<Point> = ["v1", "v2", "v3"]
                    .iter()
                    .filter_map(|key| {
                        vertices.get(attribute(tag, key)?.trim().parse::<usize>().ok()?)
                    })
                    .copied()
                    .collect();
                if let [a, b, c] = corners[..] {
                    triangles.push([a, b, c]);
                }
            }
            _ => {}
        }
    }
}

pub enum ThreeMf {
    Picture(DynamicImage),
    Mesh(Triangles),
}

/// A 3MF file: its stored thumbnail when it has one, otherwise its meshes.
pub fn read_3mf(path: &Path, max_bytes: u64) -> Result<ThreeMf, String> {
    let mut package = Package::open(path, max_bytes)?;
    if let Some(picture) = package.thumbnail() {
        return Ok(ThreeMf::Picture(picture));
    }

    let mut triangles = Vec::new();
    for name in package.names.clone() {
        if name.to_ascii_lowercase().ends_with(".model") {
            model_triangles(
                &String::from_utf8_lossy(&package.read(&name)?),
                &mut triangles,
            );
        }
    }
    Ok(ThreeMf::Mesh(triangles))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_and_text_stl_give_the_same_triangle() {
        let temp_dir = tempfile::tempdir().unwrap();
        let mut binary = b"solid looks like text".to_vec();
        binary.resize(80, 0);
        binary.extend_from_slice(&1u32.to_le_bytes());
        for value in [
            0.0f32, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0,
        ] {
            binary.extend_from_slice(&value.to_le_bytes());
        }
        binary.extend_from_slice(&[0, 0]);
        let binary_path = temp_dir.path().join("binary.stl");
        fs::write(&binary_path, binary).unwrap();
        let text_path = temp_dir.path().join("text.stl");
        fs::write(
            &text_path,
            "solid t\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid t\n",
        )
        .unwrap();

        let expected = vec![[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]];
        assert_eq!(read_stl(&binary_path).unwrap(), expected);
        assert_eq!(read_stl(&text_path).unwrap(), expected);
    }

    #[test]
    fn obj_quads_become_two_triangles() {
        let temp_dir = tempfile::tempdir().unwrap();
        let path = temp_dir.path().join("quad.obj");
        fs::write(
            &path,
            "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nvn 0 0 1\nf 1//1 2//1 3//1 -1//1\n",
        )
        .unwrap();

        let triangles = read_obj(&path).unwrap();

        assert_eq!(triangles.len(), 2);
        assert_eq!(triangles[1][2], [0.0, 1.0, 0.0]);
    }

    #[test]
    fn three_mf_model_meshes_are_read() {
        let xml = r#"<model><resources><object id="1"><mesh><vertices>
            <vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/>
            </vertices><triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh></object></resources></model>"#;

        let mut triangles = Vec::new();
        model_triangles(xml, &mut triangles);

        assert_eq!(
            triangles,
            vec![[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]]
        );
        assert_eq!(attribute("vertex x=\u{e9}1\u{e9}", "x"), Some("1"));
    }

    #[test]
    fn one_huge_obj_face_stops_at_the_triangle_cap() {
        let temp_dir = tempfile::tempdir().unwrap();
        let path = temp_dir.path().join("fan.obj");
        let face = " 1".repeat(MAX_TRIANGLES + 10);
        fs::write(&path, format!("v 0 0 0\nf{face}\n")).unwrap();

        assert_eq!(read_obj(&path).unwrap().len(), MAX_TRIANGLES);
    }
}
