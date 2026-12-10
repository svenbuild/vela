// SPDX-License-Identifier: GPL-3.0-or-later

//! The curves of an IGES file: lines (110), circular arcs (100), polylines (106) and
//! B-splines (126), each moved by its transformation matrix (124).

use std::{collections::HashMap, f64::consts::TAU};

use super::{render::Point, step::evaluate_bspline};

const MAX_TRANSFORM_CHAIN: usize = 16;

type Matrix = [[f64; 4]; 3];

const IDENTITY: Matrix = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
];

struct DirectoryEntry {
    entity_type: u32,
    transform: usize,
    form: u32,
    blanked: bool,
    parametric: bool,
}

/// Field `index` (8 columns each) of a directory line.
fn field(line: &str, index: usize) -> &str {
    line.get(index * 8..index * 8 + 8)
        .unwrap_or_default()
        .trim()
}

/// The values of one parameter record, split at `delimiter`, ending at `end`.
/// Hollerith strings ("3Habc") are kept as one value.
fn split_parameters(text: &str, delimiter: char, end: char) -> Vec<String> {
    let mut values = Vec::new();
    let mut current = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == 'H' && !current.is_empty() && current.trim().chars().all(|d| d.is_ascii_digit()) {
            let length: usize = current.trim().parse().unwrap_or(0);
            current.clear();
            for _ in 0..length {
                chars.next();
            }
            continue;
        }
        if c == delimiter || c == end {
            values.push(std::mem::take(&mut current).trim().to_string());
            if c == end {
                break;
            }
        } else {
            current.push(c);
        }
    }
    values
}

fn number(value: &str) -> Option<f64> {
    value
        .replace(['D', 'd'], "E")
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|row| {
        std::array::from_fn(|column| {
            (0..3).map(|k| a[row][k] * b[k][column]).sum::<f64>()
                + if column == 3 { a[row][3] } else { 0.0 }
        })
    })
}

fn apply(m: &Matrix, p: Point) -> Point {
    std::array::from_fn(|row| m[row][0] * p[0] + m[row][1] * p[1] + m[row][2] * p[2] + m[row][3])
}

struct Iges {
    entries: HashMap<usize, DirectoryEntry>,
    parameters: HashMap<usize, Vec<f64>>,
}

impl Iges {
    fn transform(&self, mut pointer: usize) -> Matrix {
        let mut matrix = IDENTITY;
        for _ in 0..MAX_TRANSFORM_CHAIN {
            let Some(entry) = self
                .entries
                .get(&pointer)
                .filter(|entry| entry.entity_type == 124)
            else {
                break;
            };
            let Some(values) = self
                .parameters
                .get(&pointer)
                .filter(|values| values.len() >= 12)
            else {
                break;
            };
            let this: Matrix =
                std::array::from_fn(|row| std::array::from_fn(|column| values[row * 4 + column]));
            matrix = multiply(&this, &matrix);
            pointer = entry.transform;
        }
        matrix
    }

    fn curve(&self, entry: &DirectoryEntry, values: &[f64]) -> Option<Vec<Point>> {
        let value = |index: usize| values.get(index).copied();
        match entry.entity_type {
            110 => Some(vec![
                [value(0)?, value(1)?, value(2)?],
                [value(3)?, value(4)?, value(5)?],
            ]),
            100 => {
                let (z, cx, cy) = (value(0)?, value(1)?, value(2)?);
                let start = (value(4)? - cy).atan2(value(3)? - cx);
                let mut end = (value(6)? - cy).atan2(value(5)? - cx);
                let radius = (value(3)? - cx).hypot(value(4)? - cy);
                if end <= start + 1e-9 {
                    end += TAU;
                }
                let steps = (((end - start) / (TAU / 48.0)).ceil() as usize).clamp(4, 96);
                Some(
                    (0..=steps)
                        .map(|step| {
                            let angle = start + (end - start) * step as f64 / steps as f64;
                            [cx + radius * angle.cos(), cy + radius * angle.sin(), z]
                        })
                        .collect(),
                )
            }
            106 if matches!(entry.form, 11 | 12 | 63) => {
                let count = value(1)? as usize;
                if entry.form == 12 {
                    (0..count)
                        .map(|i| Some([value(2 + i * 3)?, value(3 + i * 3)?, value(4 + i * 3)?]))
                        .collect()
                } else {
                    let z = value(2)?;
                    (0..count)
                        .map(|i| Some([value(3 + i * 2)?, value(4 + i * 2)?, z]))
                        .collect()
                }
            }
            126 => {
                let last = value(0)? as usize;
                let degree = value(1)? as usize;
                let count = last + 1;
                let knots_start = 6;
                let knot_count = last + degree + 2;
                let weights_start = knots_start + knot_count;
                let points_start = weights_start + count;
                let knots = values.get(knots_start..weights_start)?;
                let weights = values.get(weights_start..points_start)?;
                let coordinates = values.get(points_start..points_start + count * 3)?;
                let points: Vec<Point> = coordinates.as_chunks::<3>().0.to_vec();
                evaluate_bspline(degree, &points, weights, knots)
            }
            _ => None,
        }
    }
}

pub fn read_iges(text: &str) -> Vec<Vec<Point>> {
    let mut global = String::new();
    let mut directory = Vec::new();
    let mut parameter_lines: Vec<(usize, &str)> = Vec::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        let Some(section) = line.get(72..73) else {
            continue;
        };
        let data = line.get(..72).unwrap_or_default();
        match section {
            "G" => global.push_str(data),
            "D" => directory.push(data),
            "P" => {
                let back_pointer = field(line, 8).parse().unwrap_or(0);
                parameter_lines.push((back_pointer, line.get(..64).unwrap_or_default()));
            }
            _ => {}
        }
    }

    // The global section may declare other delimiters: "1H," and "1H;" by default.
    let mut delimiter = ',';
    let mut end = ';';
    if let Some(rest) = global.strip_prefix("1H") {
        let mut chars = rest.chars();
        delimiter = chars.next().unwrap_or(',');
        let rest: String = chars.collect();
        if let Some(record) = rest
            .strip_prefix(delimiter)
            .and_then(|rest| rest.strip_prefix("1H"))
        {
            end = record.chars().next().unwrap_or(';');
        }
    }

    let mut entries = HashMap::new();
    for (pair, lines) in directory.as_chunks::<2>().0.iter().enumerate() {
        let status = format!("{:0>8}", field(lines[0], 8));
        entries.insert(
            pair * 2 + 1,
            DirectoryEntry {
                entity_type: field(lines[0], 0).parse().unwrap_or(0),
                transform: field(lines[0], 6).parse().unwrap_or(0),
                form: field(lines[1], 4).parse().unwrap_or(0),
                blanked: &status[0..2] == "01",
                parametric: &status[4..6] == "05",
            },
        );
    }

    let mut records: HashMap<usize, String> = HashMap::new();
    for (back_pointer, data) in parameter_lines {
        records.entry(back_pointer).or_default().push_str(data);
    }
    let parameters = records
        .into_iter()
        .map(|(entry, record)| {
            // The first value is the entity type.
            let values = split_parameters(&record, delimiter, end)
                .iter()
                .skip(1)
                .map(|value| number(value).unwrap_or(0.0))
                .collect();
            (entry, values)
        })
        .collect();

    let iges = Iges {
        entries,
        parameters,
    };
    let mut lines = Vec::new();
    let mut numbers: Vec<&usize> = iges.entries.keys().collect();
    numbers.sort_unstable();
    for number in numbers {
        let entry = &iges.entries[number];
        if entry.blanked || entry.parametric {
            continue;
        }
        let Some(points) = iges
            .parameters
            .get(number)
            .and_then(|values| iges.curve(entry, values))
        else {
            continue;
        };
        let matrix = iges.transform(entry.transform);
        lines.push(
            points
                .into_iter()
                .map(|point| apply(&matrix, point))
                .collect(),
        );
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(data: &str, section: char, sequence: usize) -> String {
        format!("{data:<72}{section}{sequence:>7}\n")
    }

    fn directory(entity_type: u32, parameters: usize, transform: usize, sequence: usize) -> String {
        let first = format!(
            "{entity_type:>8}{parameters:>8}{:>8}{:>8}{:>8}{:>8}{transform:>8}{:>8}{:>8}",
            0, 0, 0, 0, 0, "00000000"
        );
        let second = format!("{entity_type:>8}{:>8}{:>8}{:>8}{:>8}", 0, 0, 0, 0);
        record(&first, 'D', sequence) + &record(&second, 'D', sequence + 1)
    }

    #[test]
    fn a_line_is_moved_by_its_transform() {
        let mut file = record("", 'S', 1);
        file += &record("1H,,1H;,4HTEST;", 'G', 1);
        file += &directory(124, 1, 0, 1);
        file += &directory(110, 2, 1, 3);
        file += &record(
            &format!(
                "{:<64}{:>8}",
                "124,1.,0.,0.,10.,0.,1.,0.,0.,0.,0.,1.,0.;", 1
            ),
            'P',
            1,
        );
        file += &record(&format!("{:<64}{:>8}", "110,0.,0.,0.,", 3), 'P', 2);
        file += &record(&format!("{:<64}{:>8}", "1.D0,0.,0.;", 3), 'P', 3);

        let lines = read_iges(&file);

        assert_eq!(lines, vec![vec![[10.0, 0.0, 0.0], [11.0, 0.0, 0.0]]]);
    }

    #[test]
    fn hollerith_strings_stay_one_value() {
        assert_eq!(split_parameters("3Ha,b,1.;", ',', ';'), vec!["", "1."]);
    }
}
