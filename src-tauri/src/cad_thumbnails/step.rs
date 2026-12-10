// SPDX-License-Identifier: GPL-3.0-or-later

//! The edges of the solids in a STEP file (ISO 10303-21), placed by the assembly structure.
//! Lines, circles, ellipses and B-splines are drawn; surfaces are not tessellated.

use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

use super::geometry::{
    apply, arc, cross, dot, evaluate_bspline, invert, multiply, normalize, Budget, Matrix, Point,
    IDENTITY, MAX_BSPLINE_DEGREE,
};

// One unit per drawn instance, per point and per BYTES_PER_UNIT bytes parsed, plus enough
// to parse a large file a few times.
const WORK_BUDGET: usize = 4_000_000;
const BYTES_PER_UNIT: usize = 16;
const MAX_ASSEMBLY_DEPTH: usize = 32;
const MAX_NESTING: usize = 64;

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
    depth: usize,
}

impl Parser<'_> {
    fn peek(&mut self) -> Option<u8> {
        while self
            .text
            .get(self.position)
            .is_some_and(u8::is_ascii_whitespace)
        {
            self.position += 1;
        }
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
        if self.peek()? != b'(' || self.depth >= MAX_NESTING {
            return None;
        }
        self.position += 1;
        self.depth += 1;
        let mut values = Vec::new();
        loop {
            match self.peek()? {
                b')' => {
                    self.position += 1;
                    self.depth -= 1;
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
                if word.is_empty() {
                    return None;
                }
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
        (!parts.is_empty()).then_some(Entity { parts })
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

struct Step<'a> {
    text: &'a [u8],
    index: HashMap<u32, (usize, usize)>,
    budget: Budget,
}

impl Step<'_> {
    fn body(&self, id: u32) -> Option<&[u8]> {
        let &(start, end) = self.index.get(&id)?;
        self.text.get(start..end)
    }

    /// The type name read from the raw text, without parsing; empty for complex entities.
    fn kind(&self, id: u32) -> &str {
        let body = self.body(id).unwrap_or_default();
        let body = body.trim_ascii_start();
        let end = body
            .iter()
            .position(|byte| *byte == b'(' || byte.is_ascii_whitespace());
        std::str::from_utf8(&body[..end.unwrap_or(0)]).unwrap_or_default()
    }

    /// Parses one entity. Entities are parsed again each time they are needed, so every
    /// parse is paid by its length.
    fn get(&self, id: u32) -> Option<Entity> {
        let body = self.body(id)?;
        if !self.budget.spend(1 + body.len() / BYTES_PER_UNIT) {
            return None;
        }
        Parser {
            text: body,
            position: 0,
            depth: 0,
        }
        .entity()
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
            *numbers.first()?,
            *numbers.get(1)?,
            numbers.get(2).copied().unwrap_or(0.0),
        ])
    }

    fn vertex(&self, value: &Value) -> Option<Point> {
        self.triple(self.get(value.reference()?)?.args().get(1)?)
    }

    /// Origin and x, y axes of a placement or transformation operator.
    fn frame(
        &self,
        origin: &Value,
        z: Option<&Value>,
        x: Option<&Value>,
    ) -> Option<(Point, [Point; 3])> {
        let origin = self.triple(origin)?;
        let z = z
            .and_then(|axis| self.triple(axis))
            .and_then(normalize)
            .unwrap_or([0.0, 0.0, 1.0]);
        let guess = if z[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let along_z = |v: Point| normalize(std::array::from_fn(|i| v[i] - dot(v, z) * z[i]));
        let x = x
            .and_then(|axis| self.triple(axis))
            .and_then(along_z)
            .or_else(|| along_z(guess))?;
        Some((origin, [x, cross(z, x), z]))
    }

    fn placement(&self, value: &Value) -> Option<(Point, [Point; 3])> {
        let entity = self.get(value.reference()?)?;
        let args = entity.args();
        match entity.name() {
            // name, description, axis1 (x), axis2 (y), local origin, scale, axis3 (z)
            "CARTESIAN_TRANSFORMATION_OPERATOR_3D" => {
                let (origin, [x, y, z]) = self.frame(args.get(4)?, args.get(6), args.get(2))?;
                // An axis2 against z × x makes a mirroring operator.
                let mirrored = args
                    .get(3)
                    .and_then(|axis| self.triple(axis))
                    .is_some_and(|axis2| dot(axis2, y) < 0.0);
                Some((origin, [x, if mirrored { y.map(|v| -v) } else { y }, z]))
            }
            _ => self.frame(args.get(1)?, args.get(2), args.get(3)),
        }
    }

    fn placement_matrix(&self, value: &Value) -> Option<Matrix> {
        let (origin, axes) = self.placement(value)?;
        // A transformation operator may also scale (sixth argument).
        let scale = self
            .get(value.reference()?)
            .filter(|entity| entity.name() == "CARTESIAN_TRANSFORMATION_OPERATOR_3D")
            .and_then(|entity| entity.args().get(5)?.number())
            .filter(|scale| scale.is_finite() && *scale > 0.0)
            .unwrap_or(1.0);
        let [x, y, z] = axes.map(|axis| axis.map(|value| value * scale));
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
        let (origin, [x, y, _]) = self.placement(args.get(1)?)?;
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
        let (from, to) = if same_sense {
            (angle(start), angle(end))
        } else {
            (angle(end), angle(start))
        };
        Some(arc(
            origin,
            x.map(|v| v * radius_x),
            y.map(|v| v * radius_y),
            from,
            to,
        ))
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
        if degree == 0 || degree > MAX_BSPLINE_DEGREE {
            return None;
        }
        let points: Vec<Point> = points
            .list()
            .iter()
            .map(|point| self.triple(point))
            .collect::<Option<_>>()?;
        let weights: Vec<f64> = match weights {
            Some(weights) => weights.list().iter().filter_map(Value::number).collect(),
            None => vec![1.0; points.len()],
        };
        let expected = points.len().checked_add(degree)?.checked_add(1)?;
        let mut knot_vector = Vec::with_capacity(expected);
        for (count, knot) in multiplicities.list().iter().zip(knots.list()) {
            let count = count.number()?;
            // Checked before the knots are repeated, so a huge multiplicity allocates nothing.
            if !(0.0..=(expected - knot_vector.len()) as f64).contains(&count) {
                return None;
            }
            knot_vector.extend(std::iter::repeat_n(knot.number()?, count as usize));
        }
        evaluate_bspline(degree, &points, &weights, &knot_vector, &self.budget)
    }

    /// The points of one EDGE_CURVE.
    fn edge(&self, id: u32) -> Option<Vec<Point>> {
        let edge = self.get(id)?;
        let args = edge.args();
        if edge.name() == "POLY_LOOP" {
            // A face of a faceted solid: its corner points, closed.
            let corners: Vec<Point> = args
                .get(1)?
                .list()
                .iter()
                .filter_map(|point| self.triple(point))
                .collect();
            return Some(corners.iter().chain(corners.first()).copied().collect());
        }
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
            "B_SPLINE_CURVE_WITH_KNOTS" | "" => self
                .bspline(&curve)
                .map(|samples| trim(samples, start, end, same_sense)),
            _ => None,
        };
        Some(shape.unwrap_or_else(|| vec![start, end]))
    }

    /// The EDGE_CURVEs (and POLY_LOOPs of faceted solids) reachable from a solid, not looking
    /// into the face surfaces.
    fn edges_of(&self, item: u32) -> Vec<u32> {
        let mut edges = Vec::new();
        let mut seen = HashSet::new();
        let mut stack = vec![item];
        while let Some(id) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            if !self.budget.spend(1) {
                break;
            }
            match self.kind(id) {
                "EDGE_CURVE" | "POLY_LOOP" => {
                    edges.push(id);
                    continue;
                }
                "CARTESIAN_POINT" | "DIRECTION" | "VERTEX_POINT" | "AXIS2_PLACEMENT_3D" => continue,
                _ => {}
            }
            let Some(entity) = self.get(id) else { continue };
            if matches!(entity.name(), "ADVANCED_FACE" | "FACE_SURFACE") {
                collect_references(entity.args().get(1).unwrap_or(&Value::Typed), &mut stack);
            } else {
                for (_, args) in &entity.parts {
                    args.iter()
                        .for_each(|value| collect_references(value, &mut stack));
                }
            }
        }
        edges
    }
}

/// The part of a sampled curve that an edge uses: from the sample nearest `start` to the one
/// nearest `end` in curve direction (wrapping around a closed curve), ending on the vertices.
fn trim(samples: Vec<Point>, start: Point, end: Point, same_sense: bool) -> Vec<Point> {
    let nearest = |point: Point| {
        (0..samples.len())
            .min_by(|&a, &b| {
                let distance = |i: usize| {
                    let d: Point = std::array::from_fn(|k| samples[i][k] - point[k]);
                    dot(d, d)
                };
                distance(a).total_cmp(&distance(b))
            })
            .unwrap_or(0)
    };
    let (first, last) = if same_sense {
        (start, end)
    } else {
        (end, start)
    };
    let (from, to) = (nearest(first), nearest(last));
    let mut part: Vec<Point> = if from < to {
        samples[from..=to].to_vec()
    } else if from > to {
        // A closed curve, crossing its seam.
        samples[from..]
            .iter()
            .chain(&samples[1..=to])
            .copied()
            .collect()
    } else if start == end {
        samples.clone()
    } else {
        Vec::new()
    };
    if part.len() < 2 {
        return vec![first, last];
    }
    let end_index = part.len() - 1;
    part[0] = first;
    part[end_index] = last;
    part
}

fn collect_references(value: &Value, out: &mut Vec<u32>) {
    match value {
        Value::Ref(id) => out.push(*id),
        Value::List(items) => items.iter().for_each(|item| collect_references(item, out)),
        _ => {}
    }
}

const SOLIDS: [&str; 4] = [
    "MANIFOLD_SOLID_BREP",
    "BREP_WITH_VOIDS",
    "SHELL_BASED_SURFACE_MODEL",
    "FACETED_BREP",
];

struct Drawing<'a, 'b> {
    step: &'b Step<'a>,
    representations: HashMap<u32, Vec<u32>>,
    children: HashMap<u32, Vec<(u32, Matrix)>>,
    solid_edges: HashMap<u32, Rc<Vec<u32>>>,
    edge_points: HashMap<u32, Option<Rc<Vec<Point>>>>,
    lines: Vec<Vec<Point>>,
}

impl Drawing<'_, '_> {
    fn draw_solid(&mut self, solid: u32, matrix: &Matrix) {
        let step = self.step;
        let edges = self
            .solid_edges
            .entry(solid)
            .or_insert_with(|| Rc::new(step.edges_of(solid)))
            .clone();
        for &edge in edges.iter() {
            if !step.budget.spend(1) {
                return;
            }
            let points = self
                .edge_points
                .entry(edge)
                .or_insert_with(|| step.edge(edge).map(Rc::new))
                .clone();
            if let Some(points) = points {
                if !step.budget.spend(points.len()) {
                    return;
                }
                self.lines
                    .push(points.iter().map(|point| apply(matrix, *point)).collect());
            }
        }
    }

    fn draw(&mut self, representation: u32, matrix: &Matrix, depth: usize) {
        // Every visit pays for the items and children it walks, drawn or not, before copying them.
        let count = self
            .representations
            .get(&representation)
            .map_or(0, Vec::len)
            + self.children.get(&representation).map_or(0, Vec::len);
        if depth > MAX_ASSEMBLY_DEPTH || !self.step.budget.spend(1 + count) {
            return;
        }
        let items = self
            .representations
            .get(&representation)
            .cloned()
            .unwrap_or_default();
        let children = self
            .children
            .get(&representation)
            .cloned()
            .unwrap_or_default();
        for item in items {
            let kind = self.step.kind(item);
            if SOLIDS.contains(&kind) {
                self.draw_solid(item, matrix);
            } else if kind == "MAPPED_ITEM" {
                // An instance of another representation, moved from the map origin to the target.
                let placed = (|| {
                    let entity = self.step.get(item)?;
                    let map = self.step.get(entity.args().get(1)?.reference()?)?;
                    let origin = self.step.placement_matrix(map.args().first()?)?;
                    let target = self.step.placement_matrix(entity.args().get(2)?)?;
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
        for (child, transform) in children {
            self.draw(child, &multiply(matrix, &transform), depth + 1);
        }
    }
}

/// The edges of all solids, in model coordinates.
pub fn read_step(text: &[u8]) -> Vec<Vec<Point>> {
    let step = Step {
        text,
        index: index_entities(text),
        budget: Budget::new(WORK_BUDGET + 4 * text.len() / BYTES_PER_UNIT),
    };
    let mut representations = HashMap::new();
    let mut children: HashMap<u32, Vec<(u32, Matrix)>> = HashMap::new();
    let mut used = HashSet::new();

    for &id in step.index.keys() {
        let kind = step.kind(id);
        let relevant = kind.is_empty()
            || kind.ends_with("SHAPE_REPRESENTATION")
            || matches!(
                kind,
                "SHAPE_REPRESENTATION_RELATIONSHIP" | "REPRESENTATION_MAP"
            );
        let Some(entity) = relevant.then(|| step.get(id)).flatten() else {
            continue;
        };
        let args = entity.args();
        let reference = |index: usize| args.get(index).and_then(Value::reference);
        if kind.ends_with("SHAPE_REPRESENTATION") {
            let items = args.get(1).map(Value::list).unwrap_or_default();
            representations.insert(id, items.iter().filter_map(Value::reference).collect());
        } else if kind == "REPRESENTATION_MAP" {
            // Drawn through its MAPPED_ITEMs only.
            used.extend(reference(1));
        } else if kind == "SHAPE_REPRESENTATION_RELATIONSHIP" {
            if let (Some(parent), Some(child)) = (reference(2), reference(3)) {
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
    used.extend(children.values().flatten().map(|(child, _)| *child));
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
        solid_edges: HashMap::new(),
        edge_points: HashMap::new(),
        lines: Vec::new(),
    };
    for root in roots {
        drawing.draw(root, &IDENTITY, 0);
    }
    drawing.lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A straight edge, placed by an assembly 5 units up.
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
    fn a_mapped_item_draws_its_representation_only_where_it_is_placed() {
        let text = ASSEMBLY.replace(
            "#30=PLANE",
            "#40=REPRESENTATION_MAP(#20,#15);\n#41=MAPPED_ITEM('',#40,#21);\n#42=SHAPE_REPRESENTATION('',(#41),#99);\n#30=PLANE",
        );

        let lines = read_step(text.as_bytes());

        // Once through the assembly and once through the mapped item, both 5 units up.
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().all(|line| line[0] == [0.0, 0.0, 5.0]));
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
    fn broken_files_stop_quickly() {
        let nested = format!(
            "DATA;\n#1=SHAPE_REPRESENTATION('',{}0{},#2);\n#3=();\nENDSEC;",
            "(".repeat(200_000),
            ")".repeat(200_000)
        );
        assert!(read_step(nested.as_bytes()).is_empty());

        let huge_knots = "DATA;
#1=CARTESIAN_POINT('',(0.,0.,0.));
#2=VERTEX_POINT('',#1);
#3=B_SPLINE_CURVE_WITH_KNOTS('',1,(#1,#1),.UNSPECIFIED.,.F.,.F.,(2000000000000,2),(0.,1.),.UNSPECIFIED.);
#4=EDGE_CURVE('',#2,#2,#3,.T.);
#5=MANIFOLD_SOLID_BREP('',#4);
#6=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#5),#9);
ENDSEC;";
        assert_eq!(read_step(huge_knots.as_bytes()).len(), 1);
        let huge_degree = huge_knots.replace("('',1,(#1,#1)", "('',100000000000000000,(#1,#1)");
        assert_eq!(read_step(huge_degree.as_bytes()).len(), 1);

        // 40 levels, each using the next one twice: 2^40 visits without a budget.
        let mut fan_out = String::from("DATA;\n");
        for level in 0..40 {
            let (parent, child) = (100 + level, 101 + level);
            fan_out += &format!("#{parent}=SHAPE_REPRESENTATION('',(),#9);\n");
            for copy in 0..2 {
                fan_out += &format!(
                    "#{}=SHAPE_REPRESENTATION_RELATIONSHIP('','',#{parent},#{child});\n",
                    1000 + level * 2 + copy
                );
            }
        }
        fan_out += "ENDSEC;";
        assert!(read_step(fan_out.as_bytes()).is_empty());
    }

    #[test]
    fn shared_curves_and_shells_stop_at_the_budget() {
        // Many edges share one large curve, many solids share one large shell.
        let points = "#1,".repeat(200_000);
        let mut text = format!(
            "DATA;\n#1=CARTESIAN_POINT('',(0.,0.,0.));\n#2=VERTEX_POINT('',#1);\n#3=B_SPLINE_CURVE_WITH_KNOTS('',1,({points}#1),.UNSPECIFIED.,.F.,.F.,(2,2),(0.,1.),.UNSPECIFIED.);\n"
        );
        let edges: Vec<String> = (0..2000).map(|i| format!("#{}", 10 + i)).collect();
        for edge in &edges {
            text += &format!("{edge}=EDGE_CURVE('',#2,#2,#3,.T.);\n");
        }
        text += &format!("#5=CLOSED_SHELL('',({}));\n", edges.join(","));
        let solids: Vec<String> = (0..2000).map(|i| format!("#{}", 5000 + i)).collect();
        for solid in &solids {
            text += &format!("{solid}=MANIFOLD_SOLID_BREP('',#5);\n");
        }
        text += &format!(
            "#6=ADVANCED_BREP_SHAPE_REPRESENTATION('',({}),#9);\nENDSEC;",
            solids.join(",")
        );

        let started = std::time::Instant::now();
        read_step(text.as_bytes());

        assert!(started.elapsed() < std::time::Duration::from_secs(20));
    }

    #[test]
    fn an_edge_uses_only_its_part_of_a_bspline() {
        let samples: Vec<Point> = (0..=10).map(|i| [f64::from(i), 0.0, 0.0]).collect();

        assert_eq!(
            trim(samples.clone(), [2.0, 0.0, 0.0], [5.0, 0.0, 0.0], true).len(),
            4
        );
        let reversed = trim(samples, [5.0, 0.0, 0.0], [2.0, 0.0, 0.0], false);
        assert_eq!(
            (reversed[0], reversed[3]),
            ([2.0, 0.0, 0.0], [5.0, 0.0, 0.0])
        );
    }

    #[test]
    fn faceted_solids_draw_their_polygons() {
        let text = "DATA;
#1=CARTESIAN_POINT('',(0.,0.,0.));
#2=CARTESIAN_POINT('',(1.,0.,0.));
#3=CARTESIAN_POINT('',(0.,1.,0.));
#4=POLY_LOOP('',(#1,#2,#3));
#5=FACE_OUTER_BOUND('',#4,.T.);
#6=FACE('',(#5));
#7=CLOSED_SHELL('',(#6));
#8=FACETED_BREP('',#7);
#9=FACETED_BREP_SHAPE_REPRESENTATION('',(#8),#99);
ENDSEC;";

        let lines = read_step(text.as_bytes());

        assert_eq!(
            lines,
            vec![vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0]
            ]]
        );
    }
}
