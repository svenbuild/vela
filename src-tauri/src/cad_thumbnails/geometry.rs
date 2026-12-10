// SPDX-License-Identifier: GPL-3.0-or-later

//! Points, placements, curve sampling and a work budget shared by the CAD readers.

use std::{cell::Cell, f64::consts::TAU};

pub type Point = [f64; 3];

/// A rotation (first three columns) and a translation (last column).
pub type Matrix = [[f64; 4]; 3];

pub const IDENTITY: Matrix = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
];

// Degrees above this are not used by CAD programs and make de Boor's algorithm slow.
pub const MAX_BSPLINE_DEGREE: usize = 25;
const MAX_BSPLINE_SAMPLES: usize = 200;

pub fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn normalize(v: Point) -> Option<Point> {
    let length = dot(v, v).sqrt();
    (length > f64::EPSILON).then(|| v.map(|value| value / length))
}

pub fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|row| {
        std::array::from_fn(|column| {
            (0..3).map(|k| a[row][k] * b[k][column]).sum::<f64>()
                + if column == 3 { a[row][3] } else { 0.0 }
        })
    })
}

/// The inverse of a matrix whose rotation part is orthonormal.
pub fn invert(m: &Matrix) -> Matrix {
    std::array::from_fn(|row| {
        let shift = -(0..3).map(|k| m[k][row] * m[k][3]).sum::<f64>();
        [m[0][row], m[1][row], m[2][row], shift]
    })
}

pub fn apply(m: &Matrix, p: Point) -> Point {
    std::array::from_fn(|row| m[row][0] * p[0] + m[row][1] * p[1] + m[row][2] * p[2] + m[row][3])
}

/// Points along an ellipse from angle `from` counter-clockwise to `to`; a full turn when they meet.
pub fn arc(center: Point, radius_x: Point, radius_y: Point, from: f64, to: f64) -> Vec<Point> {
    let to = if to <= from + 1e-9 { to + TAU } else { to };
    let steps = (((to - from) / (TAU / 48.0)).ceil() as usize).clamp(4, 96);
    (0..=steps)
        .map(|step| {
            let t = from + (to - from) * step as f64 / steps as f64;
            std::array::from_fn(|i| center[i] + radius_x[i] * t.cos() + radius_y[i] * t.sin())
        })
        .collect()
}

/// Samples a (rational) B-spline curve with de Boor's algorithm, paid from `budget`.
pub fn evaluate_bspline(
    degree: usize,
    points: &[Point],
    weights: &[f64],
    knots: &[f64],
    budget: &Budget,
) -> Option<Vec<Point>> {
    evaluate_bspline_between(degree, points, weights, knots, None, budget)
}

/// Like `evaluate_bspline`, limited to the parameters `range` when given (kept inside the knots).
pub fn evaluate_bspline_between(
    degree: usize,
    points: &[Point],
    weights: &[f64],
    knots: &[f64],
    range: Option<(f64, f64)>,
    budget: &Budget,
) -> Option<Vec<Point>> {
    if degree == 0
        || degree > MAX_BSPLINE_DEGREE
        || points.len() <= degree
        || weights.len() != points.len()
        || knots.len() != points.len() + degree + 1
    {
        return None;
    }
    let last = points.len() - 1;
    let (mut first_knot, mut last_knot) = (knots[degree], knots[last + 1]);
    if let Some((from, to)) =
        range.filter(|(from, to)| from.is_finite() && to.is_finite() && from < to)
    {
        (first_knot, last_knot) = (from.max(first_knot), to.min(last_knot));
    }
    let samples = (points.len() * 4).clamp(8, MAX_BSPLINE_SAMPLES);
    // About one unit per point drawn for a cubic curve; higher degrees cost more.
    if !budget.spend(samples * (degree + 1) * (degree + 1) / 16) {
        return None;
    }
    let point_at = |u: f64| -> Point {
        // Binary search; knots that are not sorted give a wrong shape, never a bad index.
        let span = (degree + knots[degree + 1..=last].partition_point(|&knot| knot <= u)).min(last);
        let mut d: Vec<[f64; 4]> = (span - degree..=span)
            .map(|j| {
                let w = weights[j];
                [points[j][0] * w, points[j][1] * w, points[j][2] * w, w]
            })
            .collect();
        for r in 1..=degree {
            for j in (r..=degree).rev() {
                let i = j + span - degree;
                let denominator = knots[i + degree + 1 - r] - knots[i];
                let alpha = if denominator == 0.0 {
                    0.0
                } else {
                    (u - knots[i]) / denominator
                };
                d[j] = std::array::from_fn(|k| (1.0 - alpha) * d[j - 1][k] + alpha * d[j][k]);
            }
        }
        let w = if d[degree][3] == 0.0 {
            1.0
        } else {
            d[degree][3]
        };
        [d[degree][0] / w, d[degree][1] / w, d[degree][2] / w]
    };
    Some(
        (0..=samples)
            .map(|step| {
                point_at(first_knot + (last_knot - first_knot) * step as f64 / samples as f64)
            })
            .collect(),
    )
}

/// Limits the work for one thumbnail, so a crafted file cannot run for long. Shared by
/// reference, so every step of a reader takes from the same budget.
pub struct Budget(Cell<usize>);

impl Budget {
    pub fn new(units: usize) -> Self {
        Self(Cell::new(units))
    }

    pub fn left(&self) -> usize {
        self.0.get()
    }

    /// Takes `units` from the budget; false once it is used up.
    pub fn spend(&self, units: usize) -> bool {
        let left = self.0.get().checked_sub(units);
        self.0.set(left.unwrap_or(0));
        left.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rational_bspline_quarter_circle_stays_on_the_circle() {
        let w = std::f64::consts::FRAC_1_SQRT_2;
        let points = [[1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
        let samples = evaluate_bspline(
            2,
            &points,
            &[1.0, w, 1.0],
            &[0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            &Budget::new(1000),
        )
        .unwrap();

        for point in samples {
            assert!(((point[0] * point[0] + point[1] * point[1]).sqrt() - 1.0).abs() < 1e-9);
        }
    }

    #[test]
    fn inverting_a_placement_undoes_it() {
        let s = std::f64::consts::FRAC_1_SQRT_2;
        let m: Matrix = [[s, -s, 0.0, 3.0], [s, s, 0.0, -2.0], [0.0, 0.0, 1.0, 5.0]];
        let back = apply(&invert(&m), apply(&m, [1.0, 2.0, 3.0]));

        assert!(back
            .iter()
            .zip([1.0, 2.0, 3.0])
            .all(|(a, b)| (a - b).abs() < 1e-9));
    }
}
