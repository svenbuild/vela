// SPDX-License-Identifier: GPL-3.0-or-later

//! The edges of the solids in a STEP file (ISO 10303-21), placed by the assembly structure.
//! Lines, circles, ellipses and B-splines are drawn; surfaces are not tessellated.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    f64::consts::TAU,
    rc::Rc,
};

use super::render::Point;

const MAX_POINTS: usize = 2_000_000;
const MAX_ASSEMBLY_DEPTH: usize = 32;
const ARC_STEP: f64 = TAU / 48.0;

#[derive(Debug, Clone)]
enum Value {
    Ref(u32),
    Number(f64),
    Word(String),
    List(Vec<Value>),
    Typed,
}

impl Value {
    fn reference(&self) -> Option<u32> {
        match self {
            Value::Ref(id) => Some(*id),
            _ => None,
        }
    }

    fn number(&self) -> Option<f64> {
        match self {
            Value::Number(value) => Some(*value),
            _ => None,
        }
    }

    fn list(&self) -> &[Value] {
        match self {
            Value::List(items) => items,
            _ => &[],
        }
    }
}

/// One entity: a type name with its arguments, or several for a complex entity.
struct Entity {
    parts: Vec<(String, Vec<Value>)>,
}

impl Entity {
    fn name(&self) -> &str {
        match &self.parts[..] {
            [(name, _)] => name,
            _ => "",
        }
    }

    fn args(&self) -> &[Value] {
        &self.parts[0].1
    }

    fn part(&self, name: &str) -> Option<&[Value]> {
        self.parts
            .iter()
            .find(|(part, _)| part == name)
            .map(|(_, args)| &args[..])
    }
}

struct Parser<'a> {
    text: &'a [u8],
    position: usize,
}

impl Parser<'_> {
    fn skip_space(&mut self) {
        while self
            .text
            .get(self.position)
            .is_some_and(u8::is_ascii_whitespace)
        {
            self.position += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_space();
        self.text.get(self.position).copied()
    }

    fn word(&mut self) -> &str {
        let start = self.position;
        while self
            .text
            .get(self.position)
            .is_some_and(|byte| !matches!(byte, b',' | b'(' | b')') && !byte.is_ascii_whitespace())
        {
            self.position += 1;
        }
        std::str::from_utf8(&self.text[start..self.position]).unwrap_or_default()
    }

    fn arguments(&mut self) -> Option<Vec<Value>> {
        if self.peek()? != b'(' {
            return None;
        }
        self.position += 1;
        let mut values = Vec::new();
        loop {
            match self.peek()? {
                b')' => {
                    self.position += 1;
                    return Some(values);
                }
                b',' => self.position += 1,
                _ => values.push(self.value()?),
            }
        }
    }

    fn value(&mut self) -> Option<Value> {
        match self.peek()? {
            b'(' => self.arguments().map(Value::List),
            b'\'' => {
                self.position += 1;
                loop {
                    match self.text.get(self.position)? {
                        b'\'' if self.text.get(self.position + 1) == Some(&b'\'') => {
                            self.position += 2
                        }
                        b'\'' => break,
                        _ => self.position += 1,
                    }
                }
                self.position += 1;
                Some(Value::Word(String::new()))
            }
            b'#' => {
                self.position += 1;
                self.word().parse().ok().map(Value::Ref)
            }
            _ => {
                let word = self.word().to_string();
                if self.peek() == Some(b'(') {
                    // A typed value such as LENGTH_MEASURE(1.0); not needed for edges.
                    self.arguments()?;
                    return Some(Value::Typed);
                }
                Some(match word.parse::<f64>() {
                    Ok(number) => Value::Number(number),
                    Err(_) => Value::Word(word),
                })
            }
        }
    }

    fn entity(mut self) -> Option<Entity> {
        let mut parts = Vec::new();
        if self.peek()? == b'(' {
            self.position += 1;
            while self.peek()? != b')' {
                let name = self.word().to_string();
                parts.push((name, self.arguments()?));
            }
        } else {
            let name = self.word().to_string();
            parts.push((name, self.arguments()?));
        }
        Some(Entity { parts })
    }
}

/// Byte ranges of the entity bodies in the DATA section, by entity number.
fn index_entities(text: &[u8]) -> HashMap<u32, (usize, usize)> {
    let mut entities = HashMap::new();
    let start = text
        .windows(5)
        .position(|window| window == b"DATA;")
        .map_or(0, |found| found + 5);
    let mut position = start;
    let mut current: Option<(u32, usize)> = None;
    while position < text.len() {
        match text[position] {
            b'\'' => {
                position += 1;
                while position < text.len() {
                    if text[position] == b'\'' {
                        if text.get(position + 1) == Some(&b'\'') {
                            position += 1;
                        } else {
                            break;
                        }
                    }
                    position += 1;
                }
            }
            b'/' if text.get(position + 1) == Some(&b'*') => {
                position = text[position..]
                    .windows(2)
                    .position(|window| window == b"*/")
                    .map_or(text.len(), |end| position + end + 1);
            }
            b'#' if current.is_none() => {
                let digits_start = position + 1;
                let mut end = digits_start;
                while text.get(end).is_some_and(u8::is_ascii_digit) {
                    end += 1;
                }
                let mut equals = end;
                while text.get(equals).is_some_and(u8::is_ascii_whitespace) {
                    equals += 1;
                }
                if text.get(equals) == Some(&b'=') {
                    if let Some(id) = std::str::from_utf8(&text[digits_start..end])
                        .ok()
                        .and_then(|id| id.parse().ok())
                    {
                        current = Some((id, equals + 1));
                    }
                    position = equals;
                }
            }
            b';' => {
                if let Some((id, body)) = current.take() {
                    entities.insert(id, (body, position));
                }
            }
            _ => {}
        }
        position += 1;
    }
    entities
}

type Matrix = [[f64; 4]; 3];

const IDENTITY: Matrix = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
];

fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|row| {
        std::array::from_fn(|column| {
            (0..3).map(|k| a[row][k] * b[k][column]).sum::<f64>()
                + if column == 3 { a[row][3] } else { 0.0 }
        })
    })
}

fn invert(m: &Matrix) -> Matrix {
    let rotation: [[f64; 3]; 3] =
        std::array::from_fn(|row| std::array::from_fn(|column| m[column][row]));
    std::array::from_fn(|row| {
        let shift = -(0..3).map(|k| rotation[row][k] * m[k][3]).sum::<f64>();
        [rotation[row][0], rotation[row][1], rotation[row][2], shift]
    })
}

fn apply(m: &Matrix, p: Point) -> Point {
    std::array::from_fn(|row| m[row][0] * p[0] + m[row][1] * p[1] + m[row][2] * p[2] + m[row][3])
}

fn normalize(v: Point) -> Option<Point> {
    let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    (length > f64::EPSILON).then(|| v.map(|value| value / length))
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Origin and x, y, z axes of a placement.
struct Placement {
    origin: Point,
    axes: [Point; 3],
}

struct Step<'a> {
    text: &'a [u8],
    index: HashMap<u32, (usize, usize)>,
    cache: RefCell<HashMap<u32, Option<Rc<Entity>>>>,
}

impl Step<'_> {
    fn get(&self, id: u32) -> Option<Rc<Entity>> {
        if let Some(entity) = self.cache.borrow().get(&id) {
            return entity.clone();
        }
        let entity = self.index.get(&id).and_then(|&(start, end)| {
            Parser {
                text: &self.text[start..end],
                position: 0,
            }
            .entity()
            .map(Rc::new)
        });
        self.cache.borrow_mut().insert(id, entity.clone());
        entity
    }

    /// The three numbers of a CARTESIAN_POINT or DIRECTION.
    fn triple(&self, value: &Value) -> Option<Point> {
        let entity = self.get(value.reference()?)?;
        let numbers: Vec<f64> = entity
            .args()
            .get(1)?
            .list()
            .iter()
            .filter_map(Value::number)
            .collect();
        Some([
            numbers.first().copied()?,
            numbers.get(1).copied()?,
            numbers.get(2).copied().unwrap_or(0.0),
        ])
    }

    fn vertex(&self, value: &Value) -> Option<Point> {
        self.triple(self.get(value.reference()?)?.args().get(1)?)
    }

    fn placement(&self, value: &Value) -> Option<Placement> {
        let entity = self.get(value.reference()?)?;
        let args = entity.args();
        let origin = self.triple(args.get(1)?)?;
        let z = args
            .get(2)
            .and_then(|axis| self.triple(axis))
            .and_then(normalize)
            .unwrap_or([0.0, 0.0, 1.0]);
        let guess = if z[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let reference = args
            .get(3)
            .and_then(|axis| self.triple(axis))
            .unwrap_or(guess);
        let along = dot(reference, z);
        let x = normalize(std::array::from_fn(|i| reference[i] - along * z[i]))
            .or_else(|| normalize(std::array::from_fn(|i| guess[i] - dot(guess, z) * z[i])))?;
        Some(Placement {
            origin,
            axes: [x, cross(z, x), z],
        })
    }

    fn placement_matrix(&self, value: &Value) -> Option<Matrix> {
        let Placement {
            origin,
            axes: [x, y, z],
        } = self.placement(value)?;
        Some(std::array::from_fn(|row| {
            [x[row], y[row], z[row], origin[row]]
        }))
    }

    fn arc(
        &self,
        curve: &Entity,
        start: Point,
        end: Point,
        same_sense: bool,
    ) -> Option<Vec<Point>> {
        let args = curve.args();
        let Placement {
            origin,
            axes: [x, y, _],
        } = self.placement(args.get(1)?)?;
        let radius_x = args.get(2)?.number()?;
        let radius_y = if curve.name() == "ELLIPSE" {
            args.get(3)?.number()?
        } else {
            radius_x
        };
        let angle = |point: Point| {
            let offset: Point = std::array::from_fn(|i| point[i] - origin[i]);
            (dot(offset, y) / radius_y).atan2(dot(offset, x) / radius_x)
        };
        let (mut from, mut to) = (angle(start), angle(end));
        if !same_sense {
            std::mem::swap(&mut from, &mut to);
        }
        if to <= from + 1e-9 {
            to += TAU;
        }
        let steps = (((to - from) / ARC_STEP).ceil() as usize).clamp(4, 96);
        Some(
            (0..=steps)
                .map(|step| {
                    let t = from + (to - from) * step as f64 / steps as f64;
                    std::array::from_fn(|i| {
                        origin[i] + radius_x * t.cos() * x[i] + radius_y * t.sin() * y[i]
                    })
                })
                .collect(),
        )
    }

    fn bspline(&self, curve: &Entity) -> Option<Vec<Point>> {
        let (degree, points, multiplicities, knots, weights) = match curve.part("B_SPLINE_CURVE") {
            Some(base) => {
                let knotted = curve.part("B_SPLINE_CURVE_WITH_KNOTS")?;
                let weights = curve
                    .part("RATIONAL_B_SPLINE_CURVE")
                    .and_then(|args| args.first());
                (
                    base.first()?,
                    base.get(1)?,
                    knotted.first()?,
                    knotted.get(1)?,
                    weights,
                )
            }
            None => {
                let args = curve.args();
                (args.get(1)?, args.get(2)?, args.get(6)?, args.get(7)?, None)
            }
        };
        let degree = degree.number()? as usize;
        let points: Vec<Point> = points
            .list()
            .iter()
            .map(|point| self.triple(point))
            .collect::<Option<_>>()?;
        let weights: Vec<f64> = match weights {
            Some(weights) => weights.list().iter().filter_map(Value::number).collect(),
            None => vec![1.0; points.len()],
        };
        let mut knot_vector = Vec::new();
        for (count, knot) in multiplicities.list().iter().zip(knots.list()) {
            knot_vector.extend(std::iter::repeat_n(
                knot.number()?,
                count.number()? as usize,
            ));
        }
        evaluate_bspline(degree, &points, &weights, &knot_vector)
    }

    /// The points of one EDGE_CURVE.
    fn edge(&self, id: u32) -> Option<Vec<Point>> {
        let edge = self.get(id)?;
        let args = edge.args();
        let start = self.vertex(args.get(1)?)?;
        let end = self.vertex(args.get(2)?)?;
        let same_sense = !matches!(args.get(4), Some(Value::Word(word)) if word == ".F.");
        let mut curve = self.get(args.get(3)?.reference()?)?;
        // A curve on a surface, or a trimmed piece: use the 3D curve underneath.
        for _ in 0..4 {
            match curve.name() {
                "SURFACE_CURVE" | "SEAM_CURVE" | "TRIMMED_CURVE" => {
                    curve = self.get(curve.args().get(1)?.reference()?)?;
                }
                _ => break,
            }
        }
        let shape = match curve.name() {
            "CIRCLE" | "ELLIPSE" => self.arc(&curve, start, end, same_sense),
            "B_SPLINE_CURVE_WITH_KNOTS" | "" => self.bspline(&curve),
            _ => None,
        };
        Some(shape.unwrap_or_else(|| vec![start, end]))
    }

    /// The EDGE_CURVEs reachable from a solid, not looking into the face surfaces.
    fn edges_of(&self, item: u32) -> Vec<u32> {
        let mut edges = Vec::new();
        let mut seen = HashSet::new();
        let mut stack = vec![item];
        while let Some(id) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            let Some(entity) = self.get(id) else { continue };
            match entity.name() {
                "EDGE_CURVE" => edges.push(id),
                "CARTESIAN_POINT" | "DIRECTION" | "VERTEX_POINT" | "AXIS2_PLACEMENT_3D" => {}
                "ADVANCED_FACE" | "FACE_SURFACE" => {
                    collect_references(entity.args().get(1).unwrap_or(&Value::Typed), &mut stack);
                }
                _ => {
                    for (_, args) in &entity.parts {
                        args.iter()
                            .for_each(|value| collect_references(value, &mut stack));
                    }
                }
            }
        }
        edges
    }
}

fn collect_references(value: &Value, out: &mut Vec<u32>) {
    match value {
        Value::Ref(id) => out.push(*id),
        Value::List(items) => items.iter().for_each(|item| collect_references(item, out)),
        _ => {}
    }
}

/// Samples a (rational) B-spline curve with de Boor's algorithm.
pub(super) fn evaluate_bspline(
    degree: usize,
    points: &[Point],
    weights: &[f64],
    knots: &[f64],
) -> Option<Vec<Point>> {
    if degree == 0
        || points.len() <= degree
        || weights.len() != points.len()
        || knots.len() != points.len() + degree + 1
    {
        return None;
    }
    let last = points.len() - 1;
    let (first_knot, last_knot) = (knots[degree], knots[last + 1]);
    let samples = (points.len() * 4).clamp(8, 200);
    let point_at = |u: f64| -> Point {
        let span = (degree..=last)
            .rev()
            .find(|&span| knots[span] <= u)
            .unwrap_or(degree);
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

const SOLIDS: [&str; 4] = [
    "MANIFOLD_SOLID_BREP",
    "BREP_WITH_VOIDS",
    "SHELL_BASED_SURFACE_MODEL",
    "FACETED_BREP",
];

struct Drawing<'a, 'b> {
    step: &'b Step<'a>,
    representations: HashMap<u32, Vec<Value>>,
    children: HashMap<u32, Vec<(u32, Matrix)>>,
    edge_cache: HashMap<u32, Option<Rc<Vec<Point>>>>,
    lines: Vec<Vec<Point>>,
    point_count: usize,
}

impl Drawing<'_, '_> {
    fn draw(&mut self, representation: u32, matrix: &Matrix, depth: usize) {
        if depth > MAX_ASSEMBLY_DEPTH || self.point_count > MAX_POINTS {
            return;
        }
        let items = self
            .representations
            .get(&representation)
            .cloned()
            .unwrap_or_default();
        for item in items.iter().filter_map(Value::reference) {
            let Some(entity) = self.step.get(item) else {
                continue;
            };
            if SOLIDS.contains(&entity.name()) {
                for edge in self.step.edges_of(item) {
                    let step = self.step;
                    let points = self
                        .edge_cache
                        .entry(edge)
                        .or_insert_with(|| step.edge(edge).map(Rc::new));
                    if let Some(points) = points.clone() {
                        self.point_count += points.len();
                        self.lines
                            .push(points.iter().map(|point| apply(matrix, *point)).collect());
                    }
                }
            } else if entity.name() == "MAPPED_ITEM" {
                // An instance of another representation, moved from the map origin to the target.
                let args = entity.args();
                let placed = (|| {
                    let map = self.step.get(args.get(1)?.reference()?)?;
                    let origin = self.step.placement_matrix(map.args().first()?)?;
                    let target = self.step.placement_matrix(args.get(2)?)?;
                    Some((
                        map.args().get(1)?.reference()?,
                        multiply(&target, &invert(&origin)),
                    ))
                })();
                if let Some((mapped, transform)) = placed {
                    self.draw(mapped, &multiply(matrix, &transform), depth + 1);
                }
            }
        }
        for (child, transform) in self
            .children
            .get(&representation)
            .cloned()
            .unwrap_or_default()
        {
            self.draw(child, &multiply(matrix, &transform), depth + 1);
        }
    }
}

/// The edges of all solids, in model coordinates.
pub fn read_step(text: &[u8]) -> Vec<Vec<Point>> {
    let step = Step {
        text,
        index: index_entities(text),
        cache: RefCell::new(HashMap::new()),
    };
    let mut representations = HashMap::new();
    let mut children: HashMap<u32, Vec<(u32, Matrix)>> = HashMap::new();

    for &id in step.index.keys() {
        let Some(entity) = step.get(id) else { continue };
        let name = entity.name();
        if name.ends_with("SHAPE_REPRESENTATION") {
            if let Some(items) = entity.args().get(1) {
                representations.insert(id, items.list().to_vec());
            }
        } else if name == "SHAPE_REPRESENTATION_RELATIONSHIP" {
            let args = entity.args();
            if let (Some(parent), Some(child)) = (
                args.get(2).and_then(Value::reference),
                args.get(3).and_then(Value::reference),
            ) {
                children.entry(parent).or_default().push((child, IDENTITY));
            }
        } else if let Some(relation) = entity.part("REPRESENTATION_RELATIONSHIP") {
            let (Some(child), Some(parent)) = (
                relation.get(2).and_then(Value::reference),
                relation.get(3).and_then(Value::reference),
            ) else {
                continue;
            };
            let transform = entity
                .part("REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION")
                .and_then(|args| step.get(args.first()?.reference()?))
                .filter(|transform| transform.name() == "ITEM_DEFINED_TRANSFORMATION")
                .and_then(|transform| {
                    let from = step.placement_matrix(transform.args().get(2)?)?;
                    let to = step.placement_matrix(transform.args().get(3)?)?;
                    Some(multiply(&to, &invert(&from)))
                })
                .unwrap_or(IDENTITY);
            children.entry(parent).or_default().push((child, transform));
        }
    }

    // Only representations no other one uses are drawn directly; the rest through their parents.
    let used: HashSet<u32> = children
        .values()
        .flatten()
        .map(|(child, _)| *child)
        .collect();
    let mut roots: Vec<u32> = representations
        .keys()
        .copied()
        .filter(|id| !used.contains(id))
        .collect();
    roots.sort_unstable();
    let mut drawing = Drawing {
        step: &step,
        representations,
        children,
        edge_cache: HashMap::new(),
        lines: Vec::new(),
        point_count: 0,
    };
    for root in roots {
        drawing.draw(root, &IDENTITY, 0);
    }
    drawing.lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A unit square face with one straight and one circular edge, placed twice by an assembly.
    const ASSEMBLY: &str = "ISO-10303-21;\nHEADER;\nFILE_NAME('a;b','',(''),(''),'','','');\nENDSEC;\nDATA;
#1=CARTESIAN_POINT('',(0.,0.,0.));
#2=CARTESIAN_POINT('',(1.,0.,0.));
#3=VERTEX_POINT('',#1);
#4=VERTEX_POINT('',#2);
#5=DIRECTION('',(1.,0.,0.));
#6=VECTOR('',#5,1.);
#7=LINE('',#1,#6);
#8=EDGE_CURVE('',#3,#4,#7,.T.);
#9=ORIENTED_EDGE('',*,*,#8,.T.);
#10=EDGE_LOOP('',(#9));
#11=FACE_OUTER_BOUND('',#10,.T.);
#12=ADVANCED_FACE('',(#11),#30,.T.);
#13=CLOSED_SHELL('',(#12));
#14=MANIFOLD_SOLID_BREP('part /* not a comment */',#13);
#15=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#14),#99);
#16=SHAPE_REPRESENTATION('',(#20),#99);
#17=SHAPE_REPRESENTATION('',(#20,#21),#99);
#18=SHAPE_REPRESENTATION_RELATIONSHIP('','',#16,#15);
#20=AXIS2_PLACEMENT_3D('',#1,$,$);
#21=AXIS2_PLACEMENT_3D('',#22,$,$);
#22=CARTESIAN_POINT('',(0.,0.,5.));
#23=ITEM_DEFINED_TRANSFORMATION('','',#20,#21);
#24=(REPRESENTATION_RELATIONSHIP('','',#16,#17)REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#23)SHAPE_REPRESENTATION_RELATIONSHIP());
/* comment with #99=x; inside */
#30=PLANE('',#20);
ENDSEC;\nEND-ISO-10303-21;\n";

    #[test]
    fn assembly_transforms_move_the_part() {
        let lines = read_step(ASSEMBLY.as_bytes());

        assert_eq!(lines, vec![vec![[0.0, 0.0, 5.0], [1.0, 0.0, 5.0]]]);
    }

    #[test]
    fn a_full_circle_edge_closes() {
        let text = "DATA;
#1=CARTESIAN_POINT('',(2.,0.,0.));
#2=VERTEX_POINT('',#1);
#3=CARTESIAN_POINT('',(0.,0.,0.));
#4=AXIS2_PLACEMENT_3D('',#3,$,$);
#5=CIRCLE('',#4,2.);
#6=EDGE_CURVE('',#2,#2,#5,.T.);
#7=MANIFOLD_SOLID_BREP('',#6);
#8=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#7),#9);
ENDSEC;";

        let lines = read_step(text.as_bytes());

        let circle = &lines[0];
        assert!(circle.len() > 8);
        let top = circle.iter().map(|point| point[1]).fold(f64::MIN, f64::max);
        assert!((top - 2.0).abs() < 0.01);
        assert!((circle[0][0] - circle[circle.len() - 1][0]).abs() < 1e-9);
    }

    #[test]
    fn a_rational_bspline_quarter_circle_stays_on_the_circle() {
        let w = std::f64::consts::FRAC_1_SQRT_2;
        let points = [[1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
        let samples =
            evaluate_bspline(2, &points, &[1.0, w, 1.0], &[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]).unwrap();

        for point in samples {
            assert!(((point[0] * point[0] + point[1] * point[1]).sqrt() - 1.0).abs() < 1e-9);
        }
    }
}
