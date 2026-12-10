// SPDX-License-Identifier: GPL-3.0-or-later

//! The model space of a text DXF file seen from the top: lines, circles, arcs, ellipses,
//! polylines, splines and block inserts.

use std::{collections::HashMap, f64::consts::TAU};

use super::geometry::{apply, arc, evaluate_bspline, multiply, Budget, Matrix, Point, IDENTITY};

const MAX_INSERT_DEPTH: usize = 8;
// One unit per drawn entity and per point.
const WORK_BUDGET: usize = 4_000_000;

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

fn closed(mut points: Vec<Point>, is_closed: bool) -> Vec<Point> {
    if is_closed {
        if let Some(&first) = points.first() {
            points.push(first);
        }
    }
    points
}

/// A light-weight polyline; a vertex with a bulge (code 42) starts an arc to the next one.
/// Stops at `max_points`, so bulges cannot expand a huge polyline beyond the budget.
fn lightweight_polyline(entity: &Entity, max_points: usize) -> Vec<Point> {
    let mut vertices: Vec<(Point, f64)> = Vec::new();
    for (code, value) in &entity.codes {
        let Ok(value) = value.trim().parse::<f64>() else {
            continue;
        };
        match code {
            10 => vertices.push(([value, 0.0, 0.0], 0.0)),
            20 => vertices
                .last_mut()
                .into_iter()
                .for_each(|vertex| vertex.0[1] = value),
            42 => vertices
                .last_mut()
                .into_iter()
                .for_each(|vertex| vertex.1 = value),
            _ => {}
        }
    }
    let is_closed = entity.flag(70) & 1 == 1;
    let segments = if is_closed {
        vertices.len()
    } else {
        vertices.len().saturating_sub(1)
    };
    let mut points: Vec<Point> = vertices
        .first()
        .map(|vertex| vec![vertex.0])
        .unwrap_or_default();
    for index in 0..segments {
        if points.len() >= max_points {
            break;
        }
        let (from, bulge) = vertices[index];
        let to = vertices[(index + 1) % vertices.len()].0;
        let chord = (to[0] - from[0]).hypot(to[1] - from[1]);
        if bulge == 0.0 || chord == 0.0 || !bulge.is_finite() {
            points.push(to);
            continue;
        }
        // The arc turns by 4 atan(bulge), counter-clockwise for a positive bulge.
        let turn = 4.0 * bulge.atan();
        let offset = chord / 2.0 / (turn / 2.0).tan();
        let center = [
            (from[0] + to[0]) / 2.0 - (to[1] - from[1]) / chord * offset,
            (from[1] + to[1]) / 2.0 + (to[0] - from[0]) / chord * offset,
            0.0,
        ];
        let radius = (from[0] - center[0]).hypot(from[1] - center[1]);
        let start = (from[1] - center[1]).atan2(from[0] - center[0]);
        let steps = ((turn.abs() / (TAU / 48.0)).ceil() as usize).clamp(2, 96);
        points.extend((1..=steps).map(|step| {
            let angle = start + turn * step as f64 / steps as f64;
            [
                center[0] + radius * angle.cos(),
                center[1] + radius * angle.sin(),
                0.0,
            ]
        }));
    }
    points
}

/// The shape of one entity in its own coordinates; INSERT and POLYLINE are handled by the caller.
fn shape(entity: &Entity, budget: &Budget) -> Option<Vec<Point>> {
    let points = match entity.kind {
        "LINE" => vec![entity.point(10)?, entity.point(11)?],
        "CIRCLE" | "ARC" => {
            let radius = entity.value(40)?;
            let (from, to) = match entity.kind {
                "ARC" => (
                    entity.value(50)?.to_radians(),
                    entity.value(51)?.to_radians(),
                ),
                _ => (0.0, TAU),
            };
            arc(
                entity.point(10)?,
                [radius, 0.0, 0.0],
                [0.0, radius, 0.0],
                from,
                to,
            )
        }
        "ELLIPSE" => {
            let major = entity.point(11)?;
            let ratio = entity.value(40)?;
            let minor = [-major[1] * ratio, major[0] * ratio, 0.0];
            let (from, to) = (
                entity.value(41).unwrap_or(0.0),
                entity.value(42).unwrap_or(TAU),
            );
            arc(entity.point(10)?, major, minor, from, to)
        }
        "LWPOLYLINE" => lightweight_polyline(entity, budget.left()),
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
            evaluate_bspline(degree, &points, &weights, &entity.values(40), budget)
                .unwrap_or(points)
        }
        _ => return None,
    };
    // Circles, arcs and light-weight polylines lie in their own plane; one seen from below
    // (extrusion direction 0, 0, -1) is mirrored left to right.
    let from_below = matches!(entity.kind, "CIRCLE" | "ARC" | "LWPOLYLINE")
        && entity.value(230).is_some_and(|z| z < 0.0);
    Some(if from_below {
        points.into_iter().map(|p| [-p[0], p[1], p[2]]).collect()
    } else {
        points
    })
}

struct Drawing<'a> {
    blocks: HashMap<&'a str, (Point, Vec<Entity<'a>>)>,
    lines: Vec<Vec<Point>>,
    budget: Budget,
}

impl Drawing<'_> {
    fn add(&mut self, points: Vec<Point>, transform: &Matrix) {
        if points.len() >= 2 && self.budget.spend(points.len()) {
            self.lines.push(
                points
                    .into_iter()
                    .map(|point| apply(transform, point))
                    .collect(),
            );
        }
    }

    fn draw(&mut self, entities: &[Entity], transform: &Matrix, depth: usize) {
        let mut polyline: Option<(Vec<Point>, bool)> = None;
        for entity in entities {
            // Reading an entity scans all its codes, so each code costs one unit.
            if !self.budget.spend(1 + entity.codes.len()) {
                return;
            }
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
                    if let Some(points) = shape(entity, &self.budget) {
                        self.add(points, transform);
                    }
                }
            }
        }
    }

    fn insert(&mut self, entity: &Entity, transform: &Matrix, depth: usize) {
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
        let local: Matrix = [
            [
                cos * scale_x,
                -sin * scale_y,
                0.0,
                position[0] - (cos * scale_x * base[0] - sin * scale_y * base[1]),
            ],
            [
                sin * scale_x,
                cos * scale_y,
                0.0,
                position[1] - (sin * scale_x * base[0] + cos * scale_y * base[1]),
            ],
            [0.0, 0.0, 1.0, 0.0],
        ];
        // The block is taken out while it draws, so a block that inserts itself stops.
        self.draw(&block, &multiply(transform, &local), depth + 1);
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
        budget: Budget::new(WORK_BUDGET),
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

    #[test]
    fn a_bulge_draws_a_half_circle() {
        let text = dxf(&[
            (0, "SECTION"),
            (2, "ENTITIES"),
            (0, "LWPOLYLINE"),
            (90, "2"),
            (70, "0"),
            (10, "0"),
            (20, "0"),
            (42, "1"),
            (10, "2"),
            (20, "0"),
            (0, "ENDSEC"),
            (0, "EOF"),
        ]);

        let line = &read_dxf(&text)[0];

        let lowest = line.iter().map(|point| point[1]).fold(f64::MAX, f64::min);
        assert!(
            (lowest + 1.0).abs() < 1e-6,
            "a positive bulge from left to right goes below"
        );
        assert!((line[line.len() - 1][0] - 2.0).abs() < 1e-9);
    }

    #[test]
    fn many_nested_inserts_stop_at_the_budget() {
        let mut pairs = vec![(0, "SECTION"), (2, "BLOCKS")];
        let names: Vec<String> = (0..8).map(|level| format!("B{level}")).collect();
        for level in 0..7 {
            pairs.extend([(0, "BLOCK"), (2, names[level].as_str())]);
            for _ in 0..60 {
                pairs.extend([(0, "INSERT"), (2, names[level + 1].as_str())]);
            }
            pairs.push((0, "ENDBLK"));
        }
        pairs.extend([
            (0, "BLOCK"),
            (2, "B7"),
            (0, "LINE"),
            (10, "0"),
            (20, "0"),
            (11, "1"),
            (21, "0"),
            (0, "ENDBLK"),
        ]);
        pairs.extend([
            (0, "ENDSEC"),
            (0, "SECTION"),
            (2, "ENTITIES"),
            (0, "INSERT"),
            (2, "B0"),
            (0, "ENDSEC"),
        ]);

        let started = std::time::Instant::now();
        let lines = read_dxf(&dxf(&pairs));

        assert!(!lines.is_empty());
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
    }
}
