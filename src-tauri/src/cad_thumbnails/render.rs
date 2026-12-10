// SPDX-License-Identifier: GPL-3.0-or-later

//! Draws a CAD model in an isometric view: edges as white lines, meshes as grey shaded
//! surfaces, both on a dark square.

use image::{imageops::FilterType, DynamicImage, GrayImage, Luma};

use super::geometry::{cross, dot, Budget, Point};

pub enum Model {
    /// Edges as polylines (STEP, IGES, DXF).
    Lines(Vec<Vec<Point>>),
    /// Triangles of a mesh (STL, OBJ, 3MF).
    Triangles(Vec<[Point; 3]>),
}

/// Which axis points up in the file.
#[derive(Clone, Copy)]
pub enum Up {
    Y,
    Z,
    /// A 2D drawing seen from the top.
    Flat,
}

const BACKGROUND: f32 = 28.0;
const FOREGROUND: f32 = 242.0;
const PADDING: f64 = 0.06;
// Meshes are drawn at twice the size and scaled down, which smooths their outline.
const MESH_SUPERSAMPLING: u32 = 2;
// Pixels visited per picture; a crafted file with huge overlapping shapes stops here.
const PIXEL_BUDGET: usize = 150_000_000;

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// Screen right, screen up and toward the viewer, for a view from the front right top.
fn camera(up: Up) -> [Point; 3] {
    let s2 = 1.0 / 2f64.sqrt();
    let s3 = 1.0 / 3f64.sqrt();
    let s6 = 1.0 / 6f64.sqrt();
    match up {
        Up::Z => [[-s2, s2, 0.0], [-s6, -s6, 2.0 * s6], [s3, s3, s3]],
        Up::Y => [[s2, 0.0, -s2], [-s6, 2.0 * s6, -s6], [s3, s3, s3]],
        Up::Flat => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    }
}

/// Maps model points to pixels so that the model fills a `size` square.
struct Projection {
    axes: [Point; 3],
    scale: f64,
    offset: [f64; 2],
    size: f64,
}

impl Projection {
    fn new<'a>(points: impl Iterator<Item = &'a Point>, up: Up, size: u32) -> Option<Self> {
        let axes = camera(up);
        let mut min = [f64::INFINITY; 2];
        let mut max = [f64::NEG_INFINITY; 2];
        for point in points {
            for (index, axis) in axes[..2].iter().enumerate() {
                let value = dot(*point, *axis);
                if value.is_finite() {
                    min[index] = min[index].min(value);
                    max[index] = max[index].max(value);
                }
            }
        }
        if !min[0].is_finite() {
            return None;
        }
        let size = f64::from(size);
        let extent = (max[0] - min[0]).max(max[1] - min[1]).max(f64::EPSILON);
        let scale = size * (1.0 - 2.0 * PADDING) / extent;
        let offset = [
            (size - (max[0] - min[0]) * scale) / 2.0 - min[0] * scale,
            (size - (max[1] - min[1]) * scale) / 2.0 - min[1] * scale,
        ];
        Some(Self {
            axes,
            scale,
            offset,
            size,
        })
    }

    /// Pixel x, pixel y (down) and depth (larger is nearer).
    fn project(&self, point: Point) -> [f64; 3] {
        [
            dot(point, self.axes[0]) * self.scale + self.offset[0],
            self.size - (dot(point, self.axes[1]) * self.scale + self.offset[1]),
            dot(point, self.axes[2]),
        ]
    }
}

fn shade(coverage: &[f32], size: u32) -> GrayImage {
    GrayImage::from_fn(size, size, |x, y| {
        let amount = coverage[(y * size + x) as usize].min(1.0);
        Luma([(BACKGROUND + (FOREGROUND - BACKGROUND) * amount).round() as u8])
    })
}

/// Adds `amount` of line colour at a pixel (screen blend, so crossings get brighter, never brighter than 1).
fn plot(coverage: &mut [f32], size: u32, x: i64, y: i64, amount: f64) {
    if x < 0 || y < 0 || x >= i64::from(size) || y >= i64::from(size) {
        return;
    }
    let cell = &mut coverage[(y as u32 * size + x as u32) as usize];
    *cell = 1.0 - (1.0 - *cell) * (1.0 - amount as f32);
}

/// An anti-aliased line (Xiaolin Wu).
fn draw_line(coverage: &mut [f32], size: u32, from: [f64; 2], to: [f64; 2], strength: f64) {
    let [mut x0, mut y0] = from;
    let [mut x1, mut y1] = to;
    let steep = (y1 - y0).abs() > (x1 - x0).abs();
    if steep {
        std::mem::swap(&mut x0, &mut y0);
        std::mem::swap(&mut x1, &mut y1);
    }
    if x0 > x1 {
        std::mem::swap(&mut x0, &mut x1);
        std::mem::swap(&mut y0, &mut y1);
    }
    let gradient = if (x1 - x0).abs() < f64::EPSILON {
        0.0
    } else {
        (y1 - y0) / (x1 - x0)
    };
    let start = x0.round() as i64;
    let end = x1.round() as i64;
    for x in start..=end {
        let y = y0 + gradient * (x as f64 - x0);
        let base = y.floor();
        let fraction = y - base;
        let (px, py) = (x, base as i64);
        let pixels = [(px, py, 1.0 - fraction), (px, py + 1, fraction)];
        for (a, b, weight) in pixels {
            let (a, b) = if steep { (b, a) } else { (a, b) };
            plot(coverage, size, a, b, weight * strength);
        }
    }
}

fn draw_lines(lines: &[Vec<Point>], up: Up, size: u32) -> Option<GrayImage> {
    let projection = Projection::new(lines.iter().flatten(), up, size)?;
    let mut coverage = vec![0.0f32; (size * size) as usize];
    // Many edges on a small picture turn into a white blot; thin them out.
    let segment_count: usize = lines.iter().map(|line| line.len().saturating_sub(1)).sum();
    let strength = (f64::from(size * size) / 4.0 / segment_count.max(1) as f64).clamp(0.45, 0.95);
    let mut budget = Budget::new(PIXEL_BUDGET);
    for line in lines {
        for pair in line.windows(2) {
            let from = projection.project(pair[0]);
            let to = projection.project(pair[1]);
            if !from.iter().chain(&to).all(|value| value.is_finite()) {
                continue;
            }
            let pixels = (to[0] - from[0]).abs().max((to[1] - from[1]).abs()) as usize;
            if !budget.spend(pixels.saturating_add(1)) {
                return Some(shade(&coverage, size));
            }
            draw_line(
                &mut coverage,
                size,
                [from[0], from[1]],
                [to[0], to[1]],
                strength,
            );
        }
    }
    Some(shade(&coverage, size))
}

fn draw_triangles(triangles: &[[Point; 3]], up: Up, size: u32) -> Option<GrayImage> {
    let large = size * MESH_SUPERSAMPLING;
    let projection = Projection::new(triangles.iter().flatten(), up, large)?;
    let toward_viewer = camera(up)[2];
    let light = {
        let [right, top, front] = camera(up);
        let direction: Point = std::array::from_fn(|i| front[i] - 0.4 * right[i] + 0.6 * top[i]);
        let length = dot(direction, direction).sqrt();
        direction.map(|value| value / length)
    };
    let mut depth = vec![f64::NEG_INFINITY; (large * large) as usize];
    let mut coverage = vec![0.0f32; (large * large) as usize];
    let mut budget = Budget::new(PIXEL_BUDGET);

    for triangle in triangles {
        let normal = cross(sub(triangle[1], triangle[0]), sub(triangle[2], triangle[0]));
        let length = dot(normal, normal).sqrt();
        if length.is_nan() || length <= 0.0 {
            continue;
        }
        let normal = normal.map(|value| value / length);
        // Files do not agree on the winding; light both sides.
        let facing = if dot(normal, toward_viewer) < 0.0 {
            -1.0
        } else {
            1.0
        };
        let brightness = (0.3 + 0.6 * (facing * dot(normal, light)).max(0.0)) as f32;
        let [a, b, c] = triangle.map(|point| projection.project(point));
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if area.abs() < f64::EPSILON || !area.is_finite() {
            continue;
        }
        let min_x = a[0].min(b[0]).min(c[0]).floor().max(0.0) as u32;
        let max_x = a[0].max(b[0]).max(c[0]).ceil().min(f64::from(large - 1)) as u32;
        let min_y = a[1].min(b[1]).min(c[1]).floor().max(0.0) as u32;
        let max_y = a[1].max(b[1]).max(c[1]).ceil().min(f64::from(large - 1)) as u32;
        let pixels =
            (max_x.saturating_sub(min_x) as usize + 1) * (max_y.saturating_sub(min_y) as usize + 1);
        if !budget.spend(pixels) {
            break;
        }
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let (px, py) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
                let wa = ((b[0] - px) * (c[1] - py) - (b[1] - py) * (c[0] - px)) / area;
                let wb = ((c[0] - px) * (a[1] - py) - (c[1] - py) * (a[0] - px)) / area;
                let wc = 1.0 - wa - wb;
                if wa < 0.0 || wb < 0.0 || wc < 0.0 {
                    continue;
                }
                let z = wa * a[2] + wb * b[2] + wc * c[2];
                let index = (y * large + x) as usize;
                if z > depth[index] {
                    depth[index] = z;
                    coverage[index] = brightness;
                }
            }
        }
    }

    let image = DynamicImage::ImageLuma8(shade(&coverage, large));
    Some(
        image
            .resize_exact(size, size, FilterType::Triangle)
            .into_luma8(),
    )
}

/// The model as a `size` square picture, or `None` when it has nothing to draw.
pub fn render(model: &Model, up: Up, size: u32) -> Option<DynamicImage> {
    let size = size.max(16);
    let image = match model {
        Model::Lines(lines) => draw_lines(lines, up, size)?,
        Model::Triangles(triangles) => draw_triangles(triangles, up, size)?,
    };
    Some(DynamicImage::ImageLuma8(image))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_brightens_pixels_and_an_empty_model_draws_nothing() {
        let model = Model::Lines(vec![vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]]]);
        let image = render(&model, Up::Flat, 64).unwrap().into_luma8();
        assert!(image.pixels().any(|pixel| pixel.0[0] > 200));
        assert!(render(&Model::Lines(Vec::new()), Up::Z, 64).is_none());
    }

    #[test]
    fn a_triangle_is_filled() {
        let model = Model::Triangles(vec![[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]]);
        let image = render(&model, Up::Z, 64).unwrap().into_luma8();
        let lit = image
            .pixels()
            .filter(|pixel| pixel.0[0] > BACKGROUND as u8 + 20)
            .count();
        assert!(lit > 300, "{lit} pixels lit");
    }
}
