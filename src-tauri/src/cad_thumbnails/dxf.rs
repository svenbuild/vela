// SPDX-License-Identifier: GPL-3.0-or-later

//! The model space of a text DXF file seen from the top: lines, circles, arcs, ellipses,
//! polylines, splines and block inserts.

use std::{collections::HashMap, f64::consts::TAU};

use super::{render::Point, step::evaluate_bspline};

const MAX_INSERT_DEPTH: usize = 8;
const MAX_POINTS: usize = 2_000_000;

/// One entity: its type and its group codes in file order.
struct Entity<'a> {
    kind: &'a str,
    codes: Vec<(i32, &'a str)>,
}

impl<'a> Entity<'a> {
    fn value(&self, code: i32) -> Option<f64> {
        self.codes
            .iter()
            .find(|(c, _)| *c == code)
            .and_then(|(_, value)| value.trim().parse().ok())
    }

    fn values(&self, code: i32) -> Vec<f64> {
        self.codes
            .iter()
            .filter(|(c, _)| *c == code)
            .filter_map(|(_, value)| value.trim().parse().ok())
            .collect()
    }

    fn text(&self, code: i32) -> Option<&'a str> {
        self.codes
            .iter()
            .find(|(c, _)| *c == code)
            .map(|(_, value)| value.trim())
    }

    fn point(&self, x: i32) -> Option<Point> {
        Some([self.value(x)?, self.value(x + 10)?, 0.0])
    }

    fn flag(&self, code: i32) -> i64 {
        self.value(code).unwrap_or(0.0) as i64
    }
}

/// A 2D affine transform: x' = a*x + b*y + c, y' = d*x + e*y + f.
type Transform = [f64; 6];

const IDENTITY: Transform = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0];

fn apply(t: &Transform, p: Point) -> Point {
    [
        t[0] * p[0] + t[1] * p[1] + t[2],
        t[3] * p[0] + t[4] * p[1] + t[5],
        0.0,
    ]
}

fn combine(outer: &Transform, inner: &Transform) -> Transform {
    [
        outer[0] * inner[0] + outer[1] * inner[3],
        outer[0] * inner[1] + outer[1] * inner[4],
        outer[0] * inner[2] + outer[1] * inner[5] + outer[2],
        outer[3] * inner[0] + outer[4] * inner[3],
        outer[3] * inner[1] + outer[4] * inner[4],
        outer[3] * inner[2] + outer[4] * inner[5] + outer[5],
    ]
}

fn arc(center: Point, radius_x: Point, ratio: f64, from: f64, to: f64) -> Vec<Point> {
    let to = if to <= from + 1e-9 { to + TAU } else { to };
    let steps = (((to - from) / (TAU / 48.0)).ceil() as usize).clamp(4, 96);
    let radius_y = [-radius_x[1] * ratio, radius_x[0] * ratio, 0.0];
    (0..=steps)
        .map(|step| {
            let t = from + (to - from) * step as f64 / steps as f64;
            std::array::from_fn(|i| center[i] + radius_x[i] * t.cos() + radius_y[i] * t.sin())
        })
        .collect()
}

fn closed(mut points: Vec<Point>, is_closed: bool) -> Vec<Point> {
    if is_closed {
        if let Some(&first) = points.first() {
            points.push(first);
        }
    }
    points
}

/// The shape of one entity in its own coordinates; INSERT and POLYLINE are handled by the caller.
fn shape(entity: &Entity) -> Option<Vec<Point>> {
    match entity.kind {
        "LINE" => Some(vec![entity.point(10)?, entity.point(11)?]),
        "CIRCLE" | "ARC" => {
            let radius = entity.value(40)?;
            let (from, to) = match entity.kind {
                "ARC" => (
                    entity.value(50)?.to_radians(),
                    entity.value(51)?.to_radians(),
                ),
                _ => (0.0, TAU),
            };
            Some(arc(entity.point(10)?, [radius, 0.0, 0.0], 1.0, from, to))
        }
        "ELLIPSE" => Some(arc(
            entity.point(10)?,
            entity.point(11)?,
            entity.value(40)?,
            entity.value(41).unwrap_or(0.0),
            entity.value(42).unwrap_or(TAU),
        )),
        "LWPOLYLINE" => {
            let points = entity
                .values(10)
                .into_iter()
                .zip(entity.values(20))
                .map(|(x, y)| [x, y, 0.0])
                .collect();
            Some(closed(points, entity.flag(70) & 1 == 1))
        }
        "SPLINE" => {
            let points: Vec<Point> = entity
                .values(10)
                .into_iter()
                .zip(entity.values(20))
                .map(|(x, y)| [x, y, 0.0])
                .collect();
            let mut weights = entity.values(41);
            if weights.len() != points.len() {
                weights = vec![1.0; points.len()];
            }
            let degree = entity.value(71).unwrap_or(3.0) as usize;
            evaluate_bspline(degree, &points, &weights, &entity.values(40)).or(Some(points))
        }
        _ => None,
    }
}

struct Drawing<'a> {
    blocks: HashMap<&'a str, (Point, Vec<Entity<'a>>)>,
    lines: Vec<Vec<Point>>,
    point_count: usize,
}

impl Drawing<'_> {
    fn add(&mut self, points: Vec<Point>, transform: &Transform) {
        if points.len() >= 2 && self.point_count < MAX_POINTS {
            self.point_count += points.len();
            self.lines.push(
                points
                    .into_iter()
                    .map(|point| apply(transform, point))
                    .collect(),
            );
        }
    }

    fn draw(&mut self, entities: &[Entity], transform: &Transform, depth: usize) {
        let mut polyline: Option<(Vec<Point>, bool)> = None;
        for entity in entities {
            if entity.flag(67) == 1 {
                continue; // paper space
            }
            match entity.kind {
                "POLYLINE" => polyline = Some((Vec::new(), entity.flag(70) & 1 == 1)),
                "VERTEX" => {
                    if let (Some((points, _)), Some(point)) = (polyline.as_mut(), entity.point(10))
                    {
                        points.push(point);
                    }
                }
                "SEQEND" => {
                    if let Some((points, is_closed)) = polyline.take() {
                        self.add(closed(points, is_closed), transform);
                    }
                }
                "INSERT" if depth < MAX_INSERT_DEPTH => self.insert(entity, transform, depth),
                _ => {
                    if let Some(points) = shape(entity) {
                        self.add(points, transform);
                    }
                }
            }
        }
    }

    fn insert(&mut self, entity: &Entity, transform: &Transform, depth: usize) {
        let Some(name) = entity.text(2) else { return };
        let Some((key, (base, block))) = self.blocks.remove_entry(name) else {
            return;
        };
        let position = entity.point(10).unwrap_or_default();
        let (scale_x, scale_y) = (
            entity.value(41).unwrap_or(1.0),
            entity.value(42).unwrap_or(1.0),
        );
        let (sin, cos) = entity.value(50).unwrap_or(0.0).to_radians().sin_cos();
        let local = [
            cos * scale_x,
            -sin * scale_y,
            position[0] - (cos * scale_x * base[0] - sin * scale_y * base[1]),
            sin * scale_x,
            cos * scale_y,
            position[1] - (sin * scale_x * base[0] + cos * scale_y * base[1]),
        ];
        // The block is taken out while it draws, so a block that inserts itself stops.
        self.draw(&block, &combine(transform, &local), depth + 1);
        self.blocks.insert(key, (base, block));
    }
}

pub fn read_dxf(text: &str) -> Vec<Vec<Point>> {
    let mut lines = text.lines();
    let mut entities: Vec<Entity> = Vec::new();
    while let (Some(code), Some(value)) = (lines.next(), lines.next()) {
        let Ok(code) = code.trim().parse::<i32>() else {
            break;
        };
        if code == 0 {
            entities.push(Entity {
                kind: value.trim(),
                codes: Vec::new(),
            });
        } else if let Some(entity) = entities.last_mut() {
            entity.codes.push((code, value));
        }
    }

    let mut blocks = HashMap::new();
    let mut model = Vec::new();
    let mut section = "";
    let mut block: Option<(&str, Point, Vec<Entity>)> = None;
    for entity in entities {
        match entity.kind {
            "SECTION" => section = entity.text(2).unwrap_or_default(),
            "ENDSEC" => section = "",
            "BLOCK" if section == "BLOCKS" => {
                block = Some((
                    entity.text(2).unwrap_or_default(),
                    entity.point(10).unwrap_or_default(),
                    Vec::new(),
                ));
            }
            "ENDBLK" => {
                if let Some((name, base, block_entities)) = block.take() {
                    blocks.insert(name, (base, block_entities));
                }
            }
            _ if section == "BLOCKS" => {
                if let Some((_, _, block_entities)) = block.as_mut() {
                    block_entities.push(entity);
                }
            }
            _ if section == "ENTITIES" => model.push(entity),
            _ => {}
        }
    }

    let mut drawing = Drawing {
        blocks,
        lines: Vec::new(),
        point_count: 0,
    };
    drawing.draw(&model, &IDENTITY, 0);
    drawing.lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dxf(pairs: &[(i32, &str)]) -> String {
        pairs
            .iter()
            .map(|(code, value)| format!("{code}\n{value}\n"))
            .collect()
    }

    #[test]
    fn lines_and_block_inserts_are_drawn() {
        let text = dxf(&[
            (0, "SECTION"),
            (2, "BLOCKS"),
            (0, "BLOCK"),
            (2, "B"),
            (10, "1"),
            (20, "0"),
            (0, "LINE"),
            (10, "1"),
            (20, "0"),
            (11, "2"),
            (21, "0"),
            (0, "ENDBLK"),
            (0, "ENDSEC"),
            (0, "SECTION"),
            (2, "ENTITIES"),
            (0, "LINE"),
            (10, "0"),
            (20, "0"),
            (11, "0"),
            (21, "5"),
            (0, "INSERT"),
            (2, "B"),
            (10, "10"),
            (20, "10"),
            (50, "90"),
            (0, "INSERT"),
            (2, "B"),
            (10, "0"),
            (20, "0"),
            (0, "ENDSEC"),
            (0, "EOF"),
        ]);

        let lines = read_dxf(&text);

        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], vec![[0.0, 0.0, 0.0], [0.0, 5.0, 0.0]]);
        let rotated = &lines[1];
        assert!((rotated[0][0] - 10.0).abs() < 1e-9 && (rotated[0][1] - 10.0).abs() < 1e-9);
        assert!((rotated[1][0] - 10.0).abs() < 1e-9 && (rotated[1][1] - 11.0).abs() < 1e-9);
    }
}
