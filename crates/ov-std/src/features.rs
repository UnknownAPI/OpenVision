//! Local features, descriptors, matches and registration results (M6-F,
//! ADR 0040).
//!
//! The types are shared by every producer: OpenCV detectors (in
//! `ov-opencv`), Rust code and, later, learned models. A descriptor set is
//! a structure whose matrix is an immutable image (one row per feature:
//! packed bits as gray8 for binary descriptors, gray32f for float ones),
//! so it crosses extension boundaries without a shared Rust type and never
//! passes through JSON. Matching and robust estimation are implemented
//! here in Rust: deterministic, and available without OpenCV.

use ov_core::{
    EnumVariant, ExecContext, FieldDefinition, FieldId, Image, InputDefinition, ListValue, Literal,
    NodeDefinition, NodeError, NodeTypeId, OutputDefinition, Overlay, OverlayDefinition,
    PixelFormat, PortId, Registrar, RegistryError, Shape, Type, TypeDefinition, TypeId,
    UnitDefinition, UnitId, Value, VariantId, core_types, stateless,
};

use crate::geometry::POINT;
use crate::projective::{AFFINE, Affine, HOMOGRAPHY, Homography, solve};
use crate::quantities::{ANGLE, PIXEL_LENGTH};

pub const KEYPOINT: TypeId = TypeId::from_static("std.keypoint");
pub const DESCRIPTORS: TypeId = TypeId::from_static("std.descriptors");
pub const FEATURE_MATCH: TypeId = TypeId::from_static("std.feature_match");
pub const REGISTRATION: TypeId = TypeId::from_static("std.registration");
pub const ELEMENT: TypeId = TypeId::from_static("std.descriptor_element");
pub const METRIC: TypeId = TypeId::from_static("std.descriptor_metric");
pub const MODEL: TypeId = TypeId::from_static("std.registration_model");

const CATEGORY: &str = "Features";

fn invalid(code: &'static str, message: impl Into<String>) -> NodeError {
    NodeError::invalid_input(message).with_code(code)
}

fn f(id: &'static str, v: Value) -> (FieldId, Value) {
    (FieldId::from_static(id), v)
}

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a Value, NodeError> {
    value
        .as_struct()
        .and_then(|s| s.field(name))
        .ok_or_else(|| NodeError::internal(format!("a value without `{name}`")))
}

fn number(value: &Value) -> Result<f64, NodeError> {
    match value {
        Value::Float(v) => Ok(*v),
        Value::Int(v) => Ok(*v as f64),
        Value::Quantity(q) => Ok(q.magnitude()),
        _ => Err(NodeError::internal("not a number")),
    }
}

fn int(value: &Value) -> Result<i64, NodeError> {
    match value {
        Value::Int(v) => Ok(*v),
        _ => Err(NodeError::internal("not an integer")),
    }
}

fn text(value: &Value) -> Result<String, NodeError> {
    match value {
        Value::String(s) => Ok(s.to_string()),
        _ => Err(NodeError::internal("not a string")),
    }
}

fn variant(value: &Value) -> Result<String, NodeError> {
    match value {
        Value::Enum(e) => Ok(e.variant().as_str().to_owned()),
        _ => Err(NodeError::internal("not an enumeration")),
    }
}

fn items(value: &Value) -> Result<&[Value], NodeError> {
    value
        .as_list()
        .map(|l| l.items())
        .ok_or_else(|| NodeError::internal("not a list"))
}

fn list(ty: impl Into<Type>, values: Vec<Value>) -> Result<Value, NodeError> {
    Value::list(ty.into(), values).map_err(|e| NodeError::internal(e.to_string()))
}

/// A point of a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
}

fn point_of(value: &Value) -> Result<(Pt, String), NodeError> {
    Ok((
        Pt {
            x: number(field(value, "x")?)?,
            y: number(field(value, "y")?)?,
        },
        text(field(value, "frame")?)?,
    ))
}

fn point_value(p: Pt, frame: &str) -> Value {
    Value::structure(
        POINT,
        vec![
            f("x", Value::Float(p.x)),
            f("y", Value::Float(p.y)),
            f("frame", Value::String(frame.into())),
        ],
    )
}

fn invalid_list(what: &str) -> NodeError {
    NodeError::internal(format!("{what}: not a list of points"))
}

/// The points of a packed list, or of the structure field `within` of its
/// items (`position.`), without building the items.
fn positions(list: &ListValue, within: &str) -> Option<(Vec<Pt>, String)> {
    let packed = list.packed()?;
    let at = |name: &str| packed.number_index(&format!("{within}{name}"));
    let (x, y) = (at("x")?, at("y")?);
    let Value::String(frame) = packed.constant(&format!("{within}frame"))? else {
        return None;
    };
    let point = |i| {
        let row = packed.row(i);
        Pt {
            x: row[x],
            y: row[y],
        }
    };
    let frame = if packed.is_empty() { "image" } else { &**frame };
    Some(((0..packed.len()).map(point).collect(), frame.to_owned()))
}

/// The points of a list, all in one frame (`"image"` when empty).
fn points_of(value: &Value, what: &str) -> Result<(Vec<Pt>, String), NodeError> {
    let mut frame: Option<String> = None;
    let mut points = Vec::new();
    if let Some(list) = value.as_list().filter(|list| list.packed().is_some()) {
        let (points, frame) = positions(list, "").ok_or_else(|| invalid_list(what))?;
        if points.iter().any(|p| !(p.x.is_finite() && p.y.is_finite())) {
            return Err(invalid(
                "invalid-geometry",
                format!("{what}: a point is not finite"),
            ));
        }
        return Ok((points, frame));
    }
    for item in items(value)? {
        let (p, fr) = point_of(item)?;
        if !(p.x.is_finite() && p.y.is_finite()) {
            return Err(invalid(
                "invalid-geometry",
                format!("{what}: a point is not finite"),
            ));
        }
        match &frame {
            Some(first) if *first != fr => {
                return Err(invalid(
                    "frame-mismatch",
                    format!("{what}: points in frames `{first}` and `{fr}`"),
                ));
            }
            _ => frame = Some(fr),
        }
        points.push(p);
    }
    Ok((points, frame.unwrap_or_else(|| "image".into())))
}

// ---------------------------------------------------------------------
// Descriptors

/// How descriptor components are stored and compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Element {
    /// Bits packed eight per byte (gray8 rows), compared by Hamming
    /// distance.
    Binary,
    /// 32-bit floats (gray32f rows).
    Float32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metric {
    Hamming,
    L2,
    L1,
    Cosine,
}

impl Metric {
    fn of(name: &str) -> Result<Self, NodeError> {
        Ok(match name {
            "hamming" => Metric::Hamming,
            "l2" => Metric::L2,
            "l1" => Metric::L1,
            "cosine" => Metric::Cosine,
            other => return Err(NodeError::internal(format!("unknown metric `{other}`"))),
        })
    }
}

/// A descriptor set read into contiguous memory.
#[derive(Debug)]
pub struct Descriptors {
    pub algorithm: String,
    pub element: Element,
    pub metric: Metric,
    /// Bits (binary) or components (float) per descriptor.
    pub dimension: usize,
    pub count: usize,
    /// Binary rows of `row_bytes` each.
    bytes: Vec<u8>,
    row_bytes: usize,
    /// Float rows of `dimension` each.
    floats: Vec<f32>,
}

impl Descriptors {
    /// Reads and checks a `std.descriptors` value.
    pub fn read(value: &Value, what: &str) -> Result<Self, NodeError> {
        let bad = |message: String| invalid("invalid-descriptors", format!("{what}: {message}"));
        let algorithm = text(field(value, "algorithm")?)?;
        let element = match variant(field(value, "element")?)?.as_str() {
            "binary" => Element::Binary,
            "float32" => Element::Float32,
            other => return Err(NodeError::internal(format!("unknown element `{other}`"))),
        };
        let metric = Metric::of(&variant(field(value, "metric")?)?)?;
        let dimension = usize::try_from(int(field(value, "dimension")?)?)
            .map_err(|_| bad("the dimension is negative".into()))?;
        let count = usize::try_from(int(field(value, "count")?)?)
            .map_err(|_| bad("the count is negative".into()))?;
        match (element, metric) {
            (Element::Binary, Metric::Hamming)
            | (Element::Float32, Metric::L2 | Metric::L1 | Metric::Cosine) => {}
            _ => {
                return Err(bad(format!(
                    "{element:?} descriptors cannot be compared with {metric:?}: binary ones use \
                     Hamming, float ones L2, L1 or cosine"
                )));
            }
        }
        let matrix = match field(value, "matrix")? {
            Value::Optional(o) => o.value().cloned(),
            other => Some(other.clone()),
        };
        let mut out = Descriptors {
            algorithm,
            element,
            metric,
            dimension,
            count,
            bytes: Vec::new(),
            row_bytes: dimension.div_ceil(8),
            floats: Vec::new(),
        };
        let image = match (matrix, count) {
            (None, 0) => return Ok(out),
            (Some(Value::Image(image)), n) if n > 0 => image,
            (None, _) => return Err(bad(format!("{count} descriptors but no matrix"))),
            (Some(_), 0) => return Err(bad("a matrix but a count of 0".into())),
            (Some(_), _) => return Err(NodeError::internal("the matrix is not an image")),
        };
        if image.height() as usize != count {
            return Err(bad(format!(
                "the matrix has {} rows for {count} descriptors",
                image.height()
            )));
        }
        let width = image.width() as usize;
        match element {
            Element::Binary => {
                if image.format() != PixelFormat::Gray8 || width != out.row_bytes {
                    return Err(bad(format!(
                        "binary descriptors of {dimension} bits need a gray8 matrix {} bytes \
                         wide, not {} {width} wide",
                        out.row_bytes,
                        image.format()
                    )));
                }
                out.bytes.reserve(count * width);
                for y in 0..count {
                    out.bytes.extend_from_slice(&image.row(y)[..width]);
                }
            }
            Element::Float32 => {
                if image.format() != PixelFormat::Gray32F || width != dimension {
                    return Err(bad(format!(
                        "float descriptors of {dimension} components need a gray32f matrix \
                         {dimension} wide, not {} {width} wide",
                        image.format()
                    )));
                }
                out.floats.reserve(count * width);
                for y in 0..count {
                    for c in image.row(y)[..width * 4].chunks_exact(4) {
                        out.floats
                            .push(f32::from_le_bytes([c[0], c[1], c[2], c[3]]));
                    }
                }
                if out.floats.iter().any(|v| !v.is_finite()) {
                    return Err(bad("a component is not finite".into()));
                }
            }
        }
        Ok(out)
    }

    /// Whether `other` can be compared with these.
    pub fn compatible(&self, other: &Self) -> Result<(), NodeError> {
        if self.algorithm != other.algorithm
            || self.element != other.element
            || self.metric != other.metric
            || self.dimension != other.dimension
        {
            return Err(invalid(
                "incompatible-descriptors",
                format!(
                    "descriptors of {} ({:?}, {} wide, {:?}) cannot be matched with descriptors \
                     of {} ({:?}, {} wide, {:?}): only the same algorithm, element, dimension \
                     and metric are comparable",
                    self.algorithm,
                    self.element,
                    self.dimension,
                    self.metric,
                    other.algorithm,
                    other.element,
                    other.dimension,
                    other.metric
                ),
            ));
        }
        Ok(())
    }

    /// The distance between row `i` of these and row `j` of `other`.
    pub fn distance(&self, i: usize, other: &Self, j: usize) -> f64 {
        match self.metric {
            Metric::Hamming => {
                let n = self.row_bytes;
                let (a, b) = (
                    &self.bytes[i * n..(i + 1) * n],
                    &other.bytes[j * n..(j + 1) * n],
                );
                let mut bits = 0u32;
                let (a8, b8) = (a.chunks_exact(8), b.chunks_exact(8));
                for (x, y) in a8.remainder().iter().zip(b8.remainder()) {
                    bits += (x ^ y).count_ones();
                }
                for (x, y) in a8.zip(b8) {
                    let word = |c: &[u8]| {
                        u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]])
                    };
                    bits += (word(x) ^ word(y)).count_ones();
                }
                f64::from(bits)
            }
            metric => {
                let d = self.dimension;
                let (a, b) = (
                    &self.floats[i * d..(i + 1) * d],
                    &other.floats[j * d..(j + 1) * d],
                );
                match metric {
                    Metric::L1 => a.iter().zip(b).map(|(x, y)| f64::from((x - y).abs())).sum(),
                    Metric::Cosine => {
                        let (mut dot, mut na, mut nb) = (0.0f64, 0.0f64, 0.0f64);
                        for (x, y) in a.iter().zip(b) {
                            let (x, y) = (f64::from(*x), f64::from(*y));
                            dot += x * y;
                            na += x * x;
                            nb += y * y;
                        }
                        if na == 0.0 || nb == 0.0 {
                            1.0
                        } else {
                            1.0 - dot / (na.sqrt() * nb.sqrt())
                        }
                    }
                    _ => a
                        .iter()
                        .zip(b)
                        .map(|(x, y)| f64::from(x - y).powi(2))
                        .sum::<f64>()
                        .sqrt(),
                }
            }
        }
    }

    /// A subset of the rows, in the given order, as a value.
    fn select(&self, rows: &[usize]) -> Result<Value, NodeError> {
        let matrix = if rows.is_empty() {
            None
        } else {
            let data: Vec<u8> = match self.element {
                Element::Binary => rows
                    .iter()
                    .flat_map(|&r| {
                        self.bytes[r * self.row_bytes..(r + 1) * self.row_bytes]
                            .iter()
                            .copied()
                    })
                    .collect(),
                Element::Float32 => rows
                    .iter()
                    .flat_map(|&r| self.floats[r * self.dimension..(r + 1) * self.dimension].iter())
                    .flat_map(|v| v.to_le_bytes())
                    .collect(),
            };
            let (width, format) = match self.element {
                Element::Binary => (self.row_bytes, PixelFormat::Gray8),
                Element::Float32 => (self.dimension, PixelFormat::Gray32F),
            };
            Some(
                Image::from_vec(width as u32, rows.len() as u32, format, data)
                    .map_err(|e| NodeError::internal(e.to_string()))?,
            )
        };
        Ok(descriptors_value(
            &self.algorithm,
            self.element,
            self.metric,
            self.dimension,
            matrix,
        ))
    }
}

fn metric_name(metric: Metric) -> &'static str {
    match metric {
        Metric::Hamming => "hamming",
        Metric::L2 => "l2",
        Metric::L1 => "l1",
        Metric::Cosine => "cosine",
    }
}

/// A `std.descriptors` value. `matrix` holds one row per descriptor, or is
/// `None` for an empty set.
pub fn descriptors_value(
    algorithm: &str,
    element: Element,
    metric: Metric,
    dimension: usize,
    matrix: Option<Image>,
) -> Value {
    let count = matrix.as_ref().map_or(0, |m| m.height() as i64);
    Value::structure(
        DESCRIPTORS,
        vec![
            f("algorithm", Value::String(algorithm.into())),
            f(
                "element",
                Value::enumeration(
                    ELEMENT,
                    VariantId::from_static(match element {
                        Element::Binary => "binary",
                        Element::Float32 => "float32",
                    }),
                ),
            ),
            f(
                "metric",
                Value::enumeration(METRIC, VariantId::from_static(metric_name(metric))),
            ),
            f("dimension", Value::Int(dimension as i64)),
            f("count", Value::Int(count)),
            f(
                "matrix",
                match matrix {
                    Some(m) => Value::some(Value::Image(m)),
                    None => Value::none(core_types::IMAGE.into()),
                },
            ),
        ],
    )
}

// ---------------------------------------------------------------------
// Matching

/// One match of a query descriptor to a train descriptor.
#[derive(Clone, Debug, PartialEq)]
pub struct Match {
    pub query: usize,
    pub train: usize,
    pub rank: usize,
    pub distance: f64,
    pub ratio: f64,
}

/// Matching options.
#[derive(Clone, Debug)]
pub struct MatchOptions {
    /// Candidates kept per query descriptor (1 = nearest only).
    pub k: usize,
    /// Lowe's ratio test: keep a query only when its nearest distance is
    /// below `ratio` × the second nearest. 1 or more disables the test.
    pub ratio: f64,
    pub cross_check: bool,
    pub max_distance: Option<f64>,
}

/// Brute-force matching: exact nearest neighbours, ties to the lower
/// train index. `cancelled` is polled every 256 query descriptors.
pub fn brute_force(
    query: &Descriptors,
    train: &Descriptors,
    options: &MatchOptions,
    cancelled: impl Fn() -> bool,
) -> Result<Vec<Match>, NodeError> {
    query.compatible(train)?;
    let k = options.k.max(1);
    // For the cross-check: the best query of every train descriptor.
    let mut best_query: Vec<(f64, usize)> = vec![(f64::INFINITY, usize::MAX); train.count];
    let mut per_query: Vec<Vec<(f64, usize)>> = Vec::with_capacity(query.count);
    let keep = k.max(2);
    for q in 0..query.count {
        if q % 256 == 0 && cancelled() {
            return Err(NodeError::cancelled());
        }
        let mut nearest: Vec<(f64, usize)> = Vec::with_capacity(keep + 1);
        for (t, best) in best_query.iter_mut().enumerate() {
            let d = query.distance(q, train, t);
            if d < best.0 {
                *best = (d, q);
            }
            if nearest.len() < keep || d < nearest[nearest.len() - 1].0 {
                let at = nearest.partition_point(|(nd, _)| *nd <= d);
                nearest.insert(at, (d, t));
                nearest.truncate(keep);
            }
        }
        per_query.push(nearest);
    }
    let mut out = Vec::new();
    for (q, nearest) in per_query.into_iter().enumerate() {
        let Some(&(best, best_train)) = nearest.first() else {
            continue;
        };
        let ratio = match nearest.get(1) {
            Some(&(second, _)) if second > 0.0 => best / second,
            _ => 1.0,
        };
        if options.ratio < 1.0 && ratio >= options.ratio {
            continue;
        }
        if options.cross_check && best_query[best_train].1 != q {
            continue;
        }
        for (rank, &(distance, t)) in nearest.iter().take(k).enumerate() {
            if options.max_distance.is_some_and(|m| distance > m) {
                break;
            }
            out.push(Match {
                query: q,
                train: t,
                rank,
                distance,
                ratio: if rank == 0 { ratio } else { 1.0 },
            });
        }
    }
    Ok(out)
}

/// A `std.feature_match` value.
pub fn match_value(m: &Match) -> Value {
    Value::structure(
        FEATURE_MATCH,
        vec![
            f("query_index", Value::Int(m.query as i64)),
            f("train_index", Value::Int(m.train as i64)),
            f("rank", Value::Int(m.rank as i64)),
            f("distance", Value::Float(m.distance)),
            f("ratio", Value::Float(m.ratio)),
        ],
    )
}

fn match_node(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let query = Descriptors::read(ctx.input_value("query")?, "Query")?;
    let train = Descriptors::read(ctx.input_value("train")?, "Train")?;
    let k: i64 = ctx.input("k")?;
    let ratio: f64 = ctx.input("ratio")?;
    let cross_check: bool = ctx.input("cross_check")?;
    let max_distance = match ctx.input_value("max_distance")? {
        Value::Optional(o) => o.value().map(number).transpose()?,
        other => Some(number(other)?),
    };
    let max_pairs: i64 = ctx.input("max_pairs")?;
    let pairs = (query.count as u128) * (train.count as u128);
    if pairs > max_pairs.max(0) as u128 {
        return Err(invalid(
            "too-many-comparisons",
            format!(
                "Match Features: {} × {} descriptors are {pairs} comparisons, more than Maximum \
                 Comparisons ({max_pairs}); select fewer keypoints first",
                query.count, train.count
            ),
        ));
    }
    if !(1..=16).contains(&k) {
        return Err(invalid(
            "invalid-value",
            format!("K must be 1 to 16, not {k}"),
        ));
    }
    if ratio.is_nan() || ratio <= 0.0 {
        return Err(invalid(
            "invalid-value",
            format!("Ratio must be above 0, not {ratio}"),
        ));
    }
    let options = MatchOptions {
        k: k as usize,
        ratio,
        cross_check,
        max_distance,
    };
    let matches = brute_force(&query, &train, &options, || ctx.is_cancelled())?;
    let count = matches.iter().filter(|m| m.rank == 0).count();
    ctx.set_output(
        "matches",
        list(FEATURE_MATCH, matches.iter().map(match_value).collect())?,
    )?;
    ctx.set_output("count", Value::Int(count as i64))
}

fn keypoint_position(value: &Value) -> Result<(Pt, String), NodeError> {
    point_of(field(value, "position")?)
}

fn matched_points_node(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let matches = items(ctx.input_value("matches")?)?;
    // The positions of packed keypoints, or a look at each one picked.
    let keypoints = |port: &str| -> Result<_, NodeError> {
        let value = ctx.input_value(port)?;
        let list = value
            .as_list()
            .ok_or_else(|| NodeError::internal("not a list"))?;
        Ok((list, positions(list, "position.")))
    };
    let query = keypoints("query_keypoints")?;
    let train = keypoints("train_keypoints")?;
    let only_best: bool = ctx.input("best_only")?;
    let (mut from, mut to) = (Vec::new(), Vec::new());
    for m in matches {
        if only_best && int(field(m, "rank")?)? != 0 {
            continue;
        }
        type Keypoints<'a> = (&'a ListValue, Option<(Vec<Pt>, String)>);
        let pick = |(list, positions): &Keypoints<'_>, index: i64, what: &str| {
            let at = usize::try_from(index).ok().filter(|at| *at < list.len());
            let at = at.ok_or_else(|| {
                invalid(
                    "invalid-match-index",
                    format!(
                        "Matched Points: a match refers to {what} keypoint {index}, but there \
                         are {}",
                        list.len()
                    ),
                )
            })?;
            match positions {
                Some((points, frame)) => Ok((points[at], frame.clone())),
                None => keypoint_position(&list.items()[at]),
            }
        };
        from.push(pick(&query, int(field(m, "query_index")?)?, "query")?);
        to.push(pick(&train, int(field(m, "train_index")?)?, "train")?);
    }
    let points = |all: Vec<(Pt, String)>| match all.first() {
        Some((_, frame)) if all.iter().all(|(_, other)| other == frame) => {
            let numbers = all.iter().flat_map(|(p, _)| [p.x, p.y]).collect();
            crate::geometry::packed_xy(POINT, numbers, frame)
        }
        _ => list(POINT, all.iter().map(|(p, f)| point_value(*p, f)).collect()),
    };
    ctx.set_output("query_points", points(from)?)?;
    ctx.set_output("train_points", points(to)?)
}

fn select_node(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let keypoints = items(ctx.input_value("keypoints")?)?.to_vec();
    let descriptors = match ctx.input_value("descriptors")? {
        Value::Optional(o) => o.value().cloned(),
        other => Some(other.clone()),
    };
    let max_count: i64 = ctx.input("max_count")?;
    let min_response: f64 = ctx.input("min_response")?;
    let descriptors = descriptors
        .map(|d| Descriptors::read(&d, "Select Keypoints"))
        .transpose()?;
    if let Some(d) = &descriptors
        && d.count != keypoints.len()
    {
        return Err(invalid(
            "invalid-descriptors",
            format!(
                "Select Keypoints: {} keypoints but {} descriptors; they must correspond row by row",
                keypoints.len(),
                d.count
            ),
        ));
    }
    let mut order: Vec<(f64, usize)> = keypoints
        .iter()
        .enumerate()
        .map(|(i, k)| Ok((number(field(k, "response")?)?, i)))
        .collect::<Result<_, NodeError>>()?;
    order.retain(|(r, _)| *r >= min_response);
    order.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    if max_count > 0 {
        order.truncate(max_count as usize);
    }
    let rows: Vec<usize> = order.iter().map(|(_, i)| *i).collect();
    ctx.set_output(
        "keypoints",
        list(
            KEYPOINT,
            rows.iter().map(|&i| keypoints[i].clone()).collect(),
        )?,
    )?;
    ctx.set_output(
        "descriptors",
        match descriptors {
            Some(d) => Value::some(d.select(&rows)?),
            None => Value::none(DESCRIPTORS.into()),
        },
    )?;
    ctx.set_output("count", Value::Int(rows.len() as i64))
}

fn from_matrix_node(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let matrix: Image = ctx.input("matrix")?;
    let algorithm: std::sync::Arc<str> = ctx.input("algorithm")?;
    let metric = Metric::of(ctx.input_variant("metric")?)?;
    let (element, dimension) = match matrix.format() {
        PixelFormat::Gray8 => (Element::Binary, matrix.width() as usize * 8),
        PixelFormat::Gray32F => (Element::Float32, matrix.width() as usize),
        other => {
            return Err(invalid(
                "unsupported-format",
                format!(
                    "Descriptors from Matrix takes gray8 (binary) or gray32f rows, not {other}"
                ),
            ));
        }
    };
    if algorithm.trim().is_empty() {
        return Err(invalid(
            "invalid-value",
            "Descriptors from Matrix needs an algorithm name",
        ));
    }
    let value = descriptors_value(&algorithm, element, metric, dimension, Some(matrix));
    // Reading it back checks the element and metric agree.
    Descriptors::read(&value, "Descriptors from Matrix")?;
    ctx.set_output("descriptors", value)
}

// ---------------------------------------------------------------------
// Robust estimation

/// A model of geometric relation between two point sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    Translation,
    Rigid,
    Similarity,
    Affine,
    Homography,
}

impl Model {
    pub fn of(name: &str) -> Result<Self, NodeError> {
        Ok(match name {
            "translation" => Model::Translation,
            "rigid" => Model::Rigid,
            "similarity" => Model::Similarity,
            "affine" => Model::Affine,
            "homography" => Model::Homography,
            other => return Err(NodeError::internal(format!("unknown model `{other}`"))),
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Model::Translation => "translation",
            Model::Rigid => "rigid",
            Model::Similarity => "similarity",
            Model::Affine => "affine",
            Model::Homography => "homography",
        }
    }
    /// Correspondences that determine the model.
    pub fn minimal(self) -> usize {
        match self {
            Model::Translation => 1,
            Model::Rigid | Model::Similarity => 2,
            Model::Affine => 3,
            Model::Homography => 4,
        }
    }
}

/// Row-major 3 × 3 matrix mapping `from` to `to`.
pub type H = [f64; 9];

pub fn map(h: &H, p: Pt) -> Option<Pt> {
    let w = h[6] * p.x + h[7] * p.y + h[8];
    if w.is_nan() || w.abs() < 1e-12 {
        return None;
    }
    let q = Pt {
        x: (h[0] * p.x + h[1] * p.y + h[2]) / w,
        y: (h[3] * p.x + h[4] * p.y + h[5]) / w,
    };
    (q.x.is_finite() && q.y.is_finite()).then_some(q)
}

/// The least-squares model through the correspondences (at least the
/// model's minimal count), or `None` when they are degenerate.
pub fn fit(model: Model, from: &[Pt], to: &[Pt]) -> Option<H> {
    let n = from.len();
    if n < model.minimal() || n != to.len() {
        return None;
    }
    let mean = |ps: &[Pt]| {
        let (sx, sy) = ps.iter().fold((0.0, 0.0), |(x, y), p| (x + p.x, y + p.y));
        Pt {
            x: sx / ps.len() as f64,
            y: sy / ps.len() as f64,
        }
    };
    let (cf, ct) = (mean(from), mean(to));
    let h = match model {
        Model::Translation => [1.0, 0.0, ct.x - cf.x, 0.0, 1.0, ct.y - cf.y, 0.0, 0.0, 1.0],
        Model::Rigid | Model::Similarity => {
            let (mut a, mut b, mut s2) = (0.0, 0.0, 0.0);
            for (p, q) in from.iter().zip(to) {
                let (sx, sy, dx, dy) = (p.x - cf.x, p.y - cf.y, q.x - ct.x, q.y - ct.y);
                a += sx * dx + sy * dy;
                b += sx * dy - sy * dx;
                s2 += sx * sx + sy * sy;
            }
            if s2 <= 0.0 || (a == 0.0 && b == 0.0) {
                return None;
            }
            let (c, s) = if model == Model::Rigid {
                let t = b.atan2(a);
                (t.cos(), t.sin())
            } else {
                (a / s2, b / s2)
            };
            [
                c,
                -s,
                ct.x - (c * cf.x - s * cf.y),
                s,
                c,
                ct.y - (s * cf.x + c * cf.y),
                0.0,
                0.0,
                1.0,
            ]
        }
        Model::Affine => {
            // Two 3 × 3 normal systems on centred coordinates.
            let mut m = vec![0.0; 9];
            let (mut bx, mut by) = (vec![0.0; 3], vec![0.0; 3]);
            for (p, q) in from.iter().zip(to) {
                let r = [p.x - cf.x, p.y - cf.y, 1.0];
                for i in 0..3 {
                    for j in 0..3 {
                        m[i * 3 + j] += r[i] * r[j];
                    }
                    bx[i] += r[i] * (q.x - ct.x);
                    by[i] += r[i] * (q.y - ct.y);
                }
            }
            let u = solve(m.clone(), bx, 3)?;
            let v = solve(m, by, 3)?;
            let (a, b, c, d) = (u[0], u[1], v[0], v[1]);
            if (a * d - b * c).abs() < 1e-12 {
                return None;
            }
            [
                a,
                b,
                ct.x + u[2] - a * cf.x - b * cf.y,
                c,
                d,
                ct.y + v[2] - c * cf.x - d * cf.y,
                0.0,
                0.0,
                1.0,
            ]
        }
        Model::Homography => {
            // Normalised (Hartley) least squares with h22 = 1.
            let scale = |ps: &[Pt], c: Pt| {
                let d =
                    ps.iter().map(|p| (p.x - c.x).hypot(p.y - c.y)).sum::<f64>() / ps.len() as f64;
                if d > 0.0 {
                    std::f64::consts::SQRT_2 / d
                } else {
                    0.0
                }
            };
            let (sf, st) = (scale(from, cf), scale(to, ct));
            if sf == 0.0 || st == 0.0 {
                return None;
            }
            let mut m = vec![0.0; 64];
            let mut rhs = vec![0.0; 8];
            for (p, q) in from.iter().zip(to) {
                let (x, y) = ((p.x - cf.x) * sf, (p.y - cf.y) * sf);
                let (u, v) = ((q.x - ct.x) * st, (q.y - ct.y) * st);
                for (row, b) in [
                    ([x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y], u),
                    ([0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y], v),
                ] {
                    for i in 0..8 {
                        for j in 0..8 {
                            m[i * 8 + j] += row[i] * row[j];
                        }
                        rhs[i] += row[i] * b;
                    }
                }
            }
            let s = solve(m, rhs, 8)?;
            let hn = [s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7], 1.0];
            // H = T_to⁻¹ · Hn · T_from.
            let tf = [sf, 0.0, -sf * cf.x, 0.0, sf, -sf * cf.y, 0.0, 0.0, 1.0];
            let tt_inv = [1.0 / st, 0.0, ct.x, 0.0, 1.0 / st, ct.y, 0.0, 0.0, 1.0];
            let h = mul(&tt_inv, &mul(&hn, &tf));
            let det = h[0] * (h[4] * h[8] - h[5] * h[7]) - h[1] * (h[3] * h[8] - h[5] * h[6])
                + h[2] * (h[3] * h[7] - h[4] * h[6]);
            if !det.is_finite() || det.abs() < 1e-12 {
                return None;
            }
            let k = if h[8].abs() > 1e-12 { h[8] } else { 1.0 };
            h.map(|v| v / k)
        }
    };
    h.iter().all(|v| v.is_finite()).then_some(h)
}

pub fn mul(a: &H, b: &H) -> H {
    let mut out = [0.0; 9];
    for i in 0..3 {
        for j in 0..3 {
            out[i * 3 + j] = (0..3).map(|k| a[i * 3 + k] * b[k * 3 + j]).sum();
        }
    }
    out
}

/// Settings of a robust estimation.
#[derive(Clone, Debug)]
pub struct Ransac {
    pub model: Model,
    /// Largest residual of an inlier, in `to` frame units.
    pub threshold: f64,
    pub confidence: f64,
    pub max_iterations: usize,
    pub min_inliers: usize,
    pub seed: u64,
}

/// What a robust estimation found.
#[derive(Clone, Debug)]
pub struct Estimate {
    pub h: Option<H>,
    pub inliers: Vec<bool>,
    pub iterations: usize,
    /// A stable code when no acceptable model was found.
    pub failure: Option<&'static str>,
}

/// SplitMix64: a small, fixed generator, so estimates are reproducible.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn inliers_of(h: &H, from: &[Pt], to: &[Pt], threshold: f64) -> Vec<bool> {
    from.iter()
        .zip(to)
        .map(|(p, q)| map(h, *p).is_some_and(|m| (m.x - q.x).hypot(m.y - q.y) <= threshold))
        .collect()
}

/// RANSAC: minimal samples drawn with a seeded generator, the iteration
/// count adapted to the inlier ratio (never above `max_iterations`), then
/// a least-squares refit on the inliers. `cancelled` is polled every 64
/// iterations.
pub fn ransac(
    from: &[Pt],
    to: &[Pt],
    settings: &Ransac,
    cancelled: impl Fn() -> bool,
) -> Result<Estimate, NodeError> {
    let n = from.len();
    let m = settings.model.minimal();
    let need = settings.min_inliers.max(m);
    let fail = |failure, iterations| Estimate {
        h: None,
        inliers: vec![false; n],
        iterations,
        failure: Some(failure),
    };
    if n < need {
        return Ok(fail("too-few-correspondences", 0));
    }
    let mut rng = Rng(settings.seed ^ 0x6F70_656E_7669_7369);
    let mut best: Option<(usize, H, Vec<bool>)> = None;
    let mut limit = settings.max_iterations.max(1);
    let mut iterations = 0;
    let mut sample = Vec::with_capacity(m);
    while iterations < limit {
        if iterations % 64 == 0 && cancelled() {
            return Err(NodeError::cancelled());
        }
        iterations += 1;
        sample.clear();
        while sample.len() < m {
            let i = rng.below(n);
            if !sample.contains(&i) {
                sample.push(i);
            }
        }
        let sf: Vec<Pt> = sample.iter().map(|&i| from[i]).collect();
        let st: Vec<Pt> = sample.iter().map(|&i| to[i]).collect();
        let Some(h) = fit(settings.model, &sf, &st) else {
            continue;
        };
        let mask = inliers_of(&h, from, to, settings.threshold);
        let count = mask.iter().filter(|b| **b).count();
        if best.as_ref().is_none_or(|(c, _, _)| count > *c) {
            let w = count as f64 / n as f64;
            if w >= 1.0 {
                limit = iterations;
            } else if w > 0.0 {
                let k = (1.0 - settings.confidence).ln() / (1.0 - w.powi(m as i32)).ln();
                if k.is_finite() && k >= 0.0 {
                    limit = limit.min((k.ceil() as usize).max(iterations));
                }
            }
            best = Some((count, h, mask));
        }
    }
    let Some((_, mut h, mut mask)) = best else {
        return Ok(fail("degenerate", iterations));
    };
    // Refit on the inliers, keep the refit if it does not lose inliers.
    let pick = |mask: &[bool], ps: &[Pt]| -> Vec<Pt> {
        ps.iter()
            .zip(mask)
            .filter(|(_, b)| **b)
            .map(|(p, _)| *p)
            .collect()
    };
    if let Some(refit) = fit(settings.model, &pick(&mask, from), &pick(&mask, to)) {
        let refit_mask = inliers_of(&refit, from, to, settings.threshold);
        if refit_mask.iter().filter(|b| **b).count() >= mask.iter().filter(|b| **b).count() {
            h = refit;
            mask = refit_mask;
        }
    }
    let count = mask.iter().filter(|b| **b).count();
    if count < need {
        return Ok(Estimate {
            h: None,
            inliers: mask,
            iterations,
            failure: Some("too-few-inliers"),
        });
    }
    Ok(Estimate {
        h: Some(h),
        inliers: mask,
        iterations,
        failure: None,
    })
}

/// Residual statistics of the inliers: (rms, max).
pub fn residuals(h: &H, from: &[Pt], to: &[Pt], inliers: &[bool]) -> (f64, f64) {
    let mut sum = 0.0;
    let mut max = 0.0f64;
    let mut n = 0usize;
    for ((p, q), keep) in from.iter().zip(to).zip(inliers) {
        if !keep {
            continue;
        }
        if let Some(m) = map(h, *p) {
            let r = (m.x - q.x).hypot(m.y - q.y);
            sum += r * r;
            max = max.max(r);
            n += 1;
        }
    }
    if n == 0 {
        (0.0, 0.0)
    } else {
        ((sum / n as f64).sqrt(), max)
    }
}

/// Everything a registration result reports.
#[derive(Clone, Debug)]
pub struct Registration {
    pub model: Model,
    pub from: String,
    pub to: String,
    /// `None` when no acceptable transform was found.
    pub h: Option<H>,
    pub failure: Option<String>,
    pub correspondences: usize,
    pub inliers: Vec<bool>,
    pub rms: f64,
    pub max: f64,
    /// Producer-specific quality; never a probability.
    pub score: f64,
    pub iterations: usize,
}

fn length(v: f64) -> Value {
    Value::quantity(
        PIXEL_LENGTH,
        v,
        &UnitDefinition::new(UnitId::from_static("px"), "px", "Pixel", 1.0),
    )
}

pub fn homography_value(from: &str, to: &str, h: H) -> Result<Value, NodeError> {
    Homography {
        from: from.into(),
        to: to.into(),
        h,
    }
    .value()
}

impl Registration {
    /// The `std.registration` value, its transform (identity between the
    /// frames when invalid) and, for models short of a homography, the
    /// affine form.
    pub fn values(&self) -> Result<(Value, Value, Value), NodeError> {
        let identity = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let h = self.h.unwrap_or(identity);
        let transform = homography_value(&self.from, &self.to, h)?;
        let affine = if self.h.is_some() && self.model != Model::Homography {
            Value::some(
                Affine {
                    from: self.from.clone(),
                    to: self.to.clone(),
                    m: [h[0], h[1], h[3], h[4], h[2], h[5]],
                }
                .value()?,
            )
        } else {
            Value::none(AFFINE.into())
        };
        let count = self.inliers.iter().filter(|b| **b).count();
        let registration = Value::structure(
            REGISTRATION,
            vec![
                f("valid", Value::Bool(self.h.is_some())),
                f(
                    "failure",
                    Value::String(self.failure.clone().unwrap_or_default().into()),
                ),
                f(
                    "model",
                    Value::enumeration(MODEL, VariantId::from_static(self.model.name())),
                ),
                f("transform", transform.clone()),
                f("correspondences", Value::Int(self.correspondences as i64)),
                f("inliers", Value::Int(count as i64)),
                f(
                    "inlier_ratio",
                    Value::Float(if self.correspondences == 0 {
                        0.0
                    } else {
                        count as f64 / self.correspondences as f64
                    }),
                ),
                f("rms_residual", length(self.rms)),
                f("max_residual", length(self.max)),
                f("score", Value::Float(self.score)),
                f("iterations", Value::Int(self.iterations as i64)),
                f(
                    "inlier_mask",
                    list(
                        core_types::BOOL,
                        self.inliers.iter().map(|b| Value::Bool(*b)).collect(),
                    )?,
                ),
            ],
        );
        Ok((registration, transform, affine))
    }
}

fn estimate_node(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let (from, from_frame) = points_of(ctx.input_value("from_points")?, "From Points")?;
    let (to, to_frame) = points_of(ctx.input_value("to_points")?, "To Points")?;
    if from.len() != to.len() {
        return Err(invalid(
            "size-mismatch",
            format!(
                "Estimate Transform: {} From Points but {} To Points; they correspond pairwise",
                from.len(),
                to.len()
            ),
        ));
    }
    let model = Model::of(ctx.input_variant("model")?)?;
    let threshold: f64 = ctx.input("threshold")?;
    let confidence: f64 = ctx.input("confidence")?;
    let max_iterations: i64 = ctx.input("max_iterations")?;
    let min_inliers: i64 = ctx.input("min_inliers")?;
    let seed: i64 = ctx.input("seed")?;
    if !(threshold > 0.0 && threshold.is_finite()) {
        return Err(invalid("invalid-value", "Threshold must be above 0"));
    }
    if !(confidence > 0.0 && confidence < 1.0) {
        return Err(invalid(
            "invalid-value",
            "Confidence must be between 0 and 1",
        ));
    }
    if !(1..=100_000).contains(&max_iterations) {
        return Err(invalid(
            "invalid-value",
            "Maximum Iterations must be 1 to 100 000",
        ));
    }
    let settings = Ransac {
        model,
        threshold,
        confidence,
        max_iterations: max_iterations as usize,
        min_inliers: min_inliers.max(0) as usize,
        seed: seed as u64,
    };
    let estimate = ransac(&from, &to, &settings, || ctx.is_cancelled())?;
    let (rms, max) = estimate
        .h
        .map(|h| residuals(&h, &from, &to, &estimate.inliers))
        .unwrap_or((0.0, 0.0));
    let count = estimate.inliers.iter().filter(|b| **b).count();
    let registration = Registration {
        model,
        from: from_frame,
        to: to_frame,
        h: estimate.h,
        failure: estimate.failure.map(str::to_owned),
        correspondences: from.len(),
        inliers: estimate.inliers,
        rms,
        max,
        score: if from.is_empty() {
            0.0
        } else {
            count as f64 / from.len() as f64
        },
        iterations: estimate.iterations,
    };
    let (value, transform, affine) = registration.values()?;
    ctx.set_output("valid", Value::Bool(registration.h.is_some()))?;
    ctx.set_output("registration", value)?;
    ctx.set_output("transform", transform)?;
    ctx.set_output("affine", affine)
}

// ---------------------------------------------------------------------
// Overlays

fn keypoint_overlay(value: &Value) -> Result<Overlay, String> {
    let (p, frame) = keypoint_position(value).map_err(|e| e.message)?;
    let size = field(value, "size")
        .and_then(number)
        .map_err(|e| e.message)?;
    let oriented = matches!(field(value, "oriented"), Ok(Value::Bool(true)));
    let r = (size / 2.0).max(1.0);
    let mut overlay = Overlay::new(frame).with_shape(Shape::Circle {
        x: p.x,
        y: p.y,
        radius: r,
    });
    if oriented {
        let angle = field(value, "angle")
            .and_then(number)
            .map_err(|e| e.message)?
            .to_radians();
        overlay = overlay.with_shape(Shape::Polyline {
            points: vec![[p.x, p.y], [p.x + r * angle.cos(), p.y + r * angle.sin()]],
            closed: false,
        });
    }
    Ok(overlay)
}

// ---------------------------------------------------------------------
// Registration

fn def(id: &'static str, name: &str, ty: impl Into<Type>, description: &str) -> FieldDefinition {
    FieldDefinition::new(FieldId::from_static(id), name, ty).with_description(description)
}

fn variant_def(id: &'static str, name: &str, description: &str) -> EnumVariant {
    EnumVariant::new(VariantId::from_static(id), name).with_description(description)
}

fn input(id: &'static str, name: &str, ty: impl Into<Type>) -> InputDefinition {
    InputDefinition::new(PortId::from_static(id), name, ty)
}

fn output(id: &'static str, name: &str, ty: impl Into<Type>) -> OutputDefinition {
    OutputDefinition::new(PortId::from_static(id), name, ty)
}

pub fn register(r: &mut Registrar) -> Result<(), RegistryError> {
    r.register_type(TypeDefinition::enumeration(
        ELEMENT,
        "Descriptor Element",
        "How the components of a descriptor are stored.",
        vec![
            variant_def(
                "binary",
                "Binary",
                "Bits packed eight per byte (ORB, BRISK, AKAZE).",
            ),
            variant_def(
                "float32",
                "Float32",
                "32-bit floats (SIFT, model embeddings).",
            ),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        METRIC,
        "Descriptor Metric",
        "How two descriptors are compared: a distance, 0 for identical ones.",
        vec![
            variant_def(
                "hamming",
                "Hamming",
                "Differing bits; binary descriptors only.",
            ),
            variant_def("l2", "L2", "Euclidean distance; float descriptors."),
            variant_def(
                "l1",
                "L1",
                "Sum of absolute differences; float descriptors.",
            ),
            variant_def(
                "cosine",
                "Cosine",
                "1 − cosine similarity; float descriptors such as embeddings.",
            ),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        MODEL,
        "Registration Model",
        "The kind of transform a registration estimates.",
        vec![
            variant_def("translation", "Translation", "A shift (1 correspondence)."),
            variant_def("rigid", "Rigid", "Rotation and shift (2 correspondences)."),
            variant_def(
                "similarity",
                "Similarity",
                "Rotation, uniform scale and shift (2 correspondences).",
            ),
            variant_def("affine", "Affine", "Any affine map (3 correspondences)."),
            variant_def(
                "homography",
                "Homography",
                "A projective map (4 correspondences).",
            ),
        ],
    ));
    let keypoint = TypeDefinition::structure(
        KEYPOINT,
        "Keypoint",
        "A local feature found by a detector: where it is, its scale and orientation, and how \
         strong the detector's response was. Coordinates are in the frame of the image it was \
         found in. Response values are comparable only within one detector and setting.",
        vec![
            def("position", "Position", POINT, "The feature's centre."),
            def(
                "size",
                "Size",
                PIXEL_LENGTH,
                "Diameter of the neighbourhood the descriptor describes, in frame units.",
            ),
            def(
                "angle",
                "Angle",
                ANGLE,
                "Orientation from the frame's x axis toward its y axis; 0 when not Oriented.",
            ),
            def(
                "oriented",
                "Oriented",
                core_types::BOOL,
                "Whether the detector estimated an orientation.",
            ),
            def(
                "response",
                "Response",
                core_types::FLOAT,
                "Detector response (strength).",
            ),
            def(
                "octave",
                "Octave",
                core_types::INT,
                "Pyramid level it was found at (0 = full size).",
            ),
        ],
    );
    r.register_type(keypoint.clone());
    r.register_struct_nodes(&keypoint, CATEGORY)?;
    r.register_overlay(OverlayDefinition::new(KEYPOINT, keypoint_overlay));
    let descriptors = TypeDefinition::structure(
        DESCRIPTORS,
        "Descriptors",
        "One descriptor per keypoint, row by row, with what is needed to compare them: the \
         algorithm that made them, how components are stored and the metric. Only descriptors \
         of the same algorithm, element, dimension and metric can be matched. The matrix is an \
         immutable image shared, never copied, between nodes (gray8 rows of packed bits, or \
         gray32f rows); none when there are no descriptors. It lives as long as a value holds \
         it.",
        vec![
            def(
                "algorithm",
                "Algorithm",
                core_types::STRING,
                "What made them, e.g. `opencv.orb`; a model id for embeddings.",
            ),
            def(
                "element",
                "Element",
                ELEMENT,
                "Binary or 32-bit float components.",
            ),
            def("metric", "Metric", METRIC, "How two of them are compared."),
            def(
                "dimension",
                "Dimension",
                core_types::INT,
                "Bits (binary) or components (float) per descriptor.",
            ),
            def(
                "count",
                "Count",
                core_types::INT,
                "Number of descriptors (matrix rows).",
            ),
            def(
                "matrix",
                "Matrix",
                Type::optional(core_types::IMAGE.into()),
                "The rows; none when Count is 0.",
            ),
        ],
    );
    r.register_type(descriptors.clone());
    r.register_struct_nodes(&descriptors, CATEGORY)?;
    let feature_match = TypeDefinition::structure(
        FEATURE_MATCH,
        "Feature Match",
        "A query descriptor's candidate in the train set. Distance is in the descriptors' \
         metric; Ratio is the nearest distance over the second nearest (1 when there is no \
         second). Neither is a probability.",
        vec![
            def(
                "query_index",
                "Query Index",
                core_types::INT,
                "Row in the query descriptors.",
            ),
            def(
                "train_index",
                "Train Index",
                core_types::INT,
                "Row in the train descriptors.",
            ),
            def(
                "rank",
                "Rank",
                core_types::INT,
                "0 for the nearest candidate, 1 for the next.",
            ),
            def(
                "distance",
                "Distance",
                core_types::FLOAT,
                "In the descriptors' metric.",
            ),
            def(
                "ratio",
                "Ratio",
                core_types::FLOAT,
                "Nearest over second nearest (rank 0).",
            ),
        ],
    );
    r.register_type(feature_match.clone());
    r.register_struct_nodes(&feature_match, CATEGORY)?;
    let registration = TypeDefinition::structure(
        REGISTRATION,
        "Registration",
        "How one frame maps onto another, as estimated from data: whether an acceptable \
         transform was found (Valid; otherwise Failure says why and Transform is the \
         identity), the transform, and the evidence: correspondences, inliers, residuals of the \
         inliers in the target frame, iterations used and a producer-specific Score (inlier \
         ratio, correlation peak or coefficient). Nothing here is a calibrated probability.",
        vec![
            def(
                "valid",
                "Valid",
                core_types::BOOL,
                "Whether an acceptable transform was found.",
            ),
            def(
                "failure",
                "Failure",
                core_types::STRING,
                "Empty when valid; else too-few-correspondences, too-few-inliers, degenerate, \
                 not-converged or low-score.",
            ),
            def("model", "Model", MODEL, "The kind of transform estimated."),
            def(
                "transform",
                "Transform",
                HOMOGRAPHY,
                "From the source frame to the target frame.",
            ),
            def(
                "correspondences",
                "Correspondences",
                core_types::INT,
                "Pairs considered.",
            ),
            def(
                "inliers",
                "Inliers",
                core_types::INT,
                "Pairs within the threshold.",
            ),
            def(
                "inlier_ratio",
                "Inlier Ratio",
                core_types::FLOAT,
                "Inliers / correspondences.",
            ),
            def(
                "rms_residual",
                "RMS Residual",
                PIXEL_LENGTH,
                "Root mean square distance of mapped inliers to their targets.",
            ),
            def(
                "max_residual",
                "Max Residual",
                PIXEL_LENGTH,
                "Largest inlier residual.",
            ),
            def(
                "score",
                "Score",
                core_types::FLOAT,
                "Producer-specific quality, not a probability.",
            ),
            def(
                "iterations",
                "Iterations",
                core_types::INT,
                "Iterations the estimator used.",
            ),
            def(
                "inlier_mask",
                "Inlier Mask",
                Type::list(core_types::BOOL.into()),
                "Per correspondence, whether it is an inlier (empty for dense methods).",
            ),
        ],
    );
    r.register_type(registration.clone());
    r.register_struct_nodes(&registration, CATEGORY)?;

    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.features.match"),
            "Match Features",
        )
        .with_description(
            "Exact brute-force matching of Query descriptors against Train descriptors in \
                 their metric (Hamming for binary, L2, L1 or cosine for float). Keeps up to K \
                 nearest candidates per query (ties to the lower train index); Ratio below 1 \
                 applies Lowe's test (a query is kept only when its nearest distance is below \
                 Ratio × the second nearest); Cross Check keeps a query only when it is also \
                 its nearest train descriptor's nearest query; Maximum Distance drops far \
                 candidates. Descriptors of a different algorithm, element, dimension or metric \
                 are refused (`incompatible-descriptors`). The work (Query × Train comparisons) \
                 is bounded by Maximum Comparisons (`too-many-comparisons`). Deterministic.",
        )
        .with_category(CATEGORY)
        .with_input(input("query", "Query", DESCRIPTORS))
        .with_input(input("train", "Train", DESCRIPTORS))
        .with_input(
            input("k", "K", core_types::INT)
                .with_default(Literal::Int(1))
                .with_range(Some(1.0), Some(16.0)),
        )
        .with_input(
            input("ratio", "Ratio", core_types::FLOAT)
                .with_default(Literal::Float(0.8))
                .with_description("Lowe's ratio; 1 or more turns the test off."),
        )
        .with_input(
            input("cross_check", "Cross Check", core_types::BOOL)
                .with_default(Literal::Bool(false)),
        )
        .with_input(
            input(
                "max_distance",
                "Maximum Distance",
                Type::optional(core_types::FLOAT.into()),
            )
            .with_default(Literal::Null),
        )
        .with_input(
            input("max_pairs", "Maximum Comparisons", core_types::INT)
                .with_default(Literal::Int(100_000_000))
                .advanced(),
        )
        .with_output(output(
            "matches",
            "Matches",
            Type::list(FEATURE_MATCH.into()),
        ))
        .with_output(
            output("count", "Count", core_types::INT)
                .with_description("Query descriptors with a match."),
        ),
        stateless(match_node),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.features.matched_points"),
            "Matched Points",
        )
        .with_description(
            "The positions of matched keypoints as two lists that correspond pairwise, for \
                 Estimate Transform: Query Points from the query keypoints, Train Points from \
                 the train keypoints. Best Only skips candidates of rank above 0. A match \
                 index outside its keypoint list fails with `invalid-match-index`.",
        )
        .with_category(CATEGORY)
        .with_input(input(
            "matches",
            "Matches",
            Type::list(FEATURE_MATCH.into()),
        ))
        .with_input(input(
            "query_keypoints",
            "Query Keypoints",
            Type::list(KEYPOINT.into()),
        ))
        .with_input(input(
            "train_keypoints",
            "Train Keypoints",
            Type::list(KEYPOINT.into()),
        ))
        .with_input(
            input("best_only", "Best Only", core_types::BOOL).with_default(Literal::Bool(true)),
        )
        .with_output(output(
            "query_points",
            "Query Points",
            Type::list(POINT.into()),
        ))
        .with_output(output(
            "train_points",
            "Train Points",
            Type::list(POINT.into()),
        )),
        stateless(matched_points_node),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.features.select"),
            "Select Keypoints",
        )
        .with_description(
            "The strongest keypoints (by Response, ties in their original order), at most \
                 Maximum Count (0 for all) and at least Minimum Response, strongest first, with \
                 the matching rows of Descriptors when given.",
        )
        .with_category(CATEGORY)
        .with_input(input("keypoints", "Keypoints", Type::list(KEYPOINT.into())))
        .with_input(
            input(
                "descriptors",
                "Descriptors",
                Type::optional(DESCRIPTORS.into()),
            )
            .with_default(Literal::Null),
        )
        .with_input(
            input("max_count", "Maximum Count", core_types::INT).with_default(Literal::Int(0)),
        )
        .with_input(
            input("min_response", "Minimum Response", core_types::FLOAT)
                .with_default(Literal::Float(f64::MIN)),
        )
        .with_output(output(
            "keypoints",
            "Keypoints",
            Type::list(KEYPOINT.into()),
        ))
        .with_output(output(
            "descriptors",
            "Descriptors",
            Type::optional(DESCRIPTORS.into()),
        ))
        .with_output(output("count", "Count", core_types::INT)),
        stateless(select_node),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.descriptors.from_matrix"),
            "Descriptors from Matrix",
        )
        .with_description(
            "Descriptors made elsewhere (a model's embeddings, a file): one per row of Matrix, \
             gray8 rows as packed bits (binary, Hamming) or gray32f rows as floats (L2, L1 or \
             cosine), named by Algorithm so that only like descriptors are matched.",
        )
        .with_category(CATEGORY)
        .with_input(input("matrix", "Matrix", core_types::IMAGE))
        .with_input(input("algorithm", "Algorithm", core_types::STRING))
        .with_input(input("metric", "Metric", METRIC).with_default(Literal::String("l2".into())))
        .with_output(output("descriptors", "Descriptors", DESCRIPTORS)),
        stateless(from_matrix_node),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.features.estimate_transform"),
            "Estimate Transform",
        )
        .with_description(
            "Estimates the transform that maps From Points onto To Points from \
            corresponding pairs (for example from Matched Points), robust to \
            wrong pairs (RANSAC): translation, rigid, similarity, affine or \
            homography. Samples are drawn with a generator seeded by Random \
            Seed, so the result is reproducible; the number of iterations \
            adapts to the share of inliers for the requested Confidence and \
            never exceeds Maximum Iterations. The model is then refitted by \
            least squares on the inliers; the refit is kept unless it loses \
            inliers. A pair is an inlier when it maps \
            within Threshold of its target, in the units of the To Points' \
            frame. Finding no acceptable model (fewer than Minimum Inliers, or \
            only degenerate samples) is a result, not an error: Valid is false \
            and the registration's Failure says why.",
        )
        .with_category(CATEGORY)
        .with_input(input(
            "from_points",
            "From Points",
            Type::list(POINT.into()),
        ))
        .with_input(input("to_points", "To Points", Type::list(POINT.into())))
        .with_input(
            input("model", "Model", MODEL).with_default(Literal::String("similarity".into())),
        )
        .with_input(
            input("threshold", "Threshold", core_types::FLOAT).with_default(Literal::Float(3.0)),
        )
        .with_input(
            input("min_inliers", "Minimum Inliers", core_types::INT)
                .with_default(Literal::Int(6))
                .with_description("At least the model's minimal sample."),
        )
        .with_input(
            input("confidence", "Confidence", core_types::FLOAT)
                .with_default(Literal::Float(0.995))
                .advanced(),
        )
        .with_input(
            input("max_iterations", "Maximum Iterations", core_types::INT)
                .with_default(Literal::Int(2000))
                .with_range(Some(1.0), Some(100_000.0))
                .advanced(),
        )
        .with_input(
            input("seed", "Random Seed", core_types::INT)
                .with_default(Literal::Int(0))
                .advanced(),
        )
        .with_output(output("valid", "Valid", core_types::BOOL))
        .with_output(output("registration", "Registration", REGISTRATION))
        .with_output(output("transform", "Transform", HOMOGRAPHY))
        .with_output(output("affine", "Affine", Type::optional(AFFINE.into()))),
        stateless(estimate_node),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::run_node;

    fn get(out: &[(PortId, Value)], port: &str) -> Value {
        out.iter()
            .find(|(p, _)| p.as_str() == port)
            .unwrap()
            .1
            .clone()
    }

    fn binary(rows: &[[u8; 4]]) -> Value {
        let data = rows.iter().flatten().copied().collect();
        let matrix = Image::from_vec(4, rows.len() as u32, PixelFormat::Gray8, data).unwrap();
        descriptors_value(
            "test.bits",
            Element::Binary,
            Metric::Hamming,
            32,
            Some(matrix),
        )
    }

    fn floats(rows: &[[f32; 2]], algorithm: &str) -> Value {
        let data = rows
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let matrix = Image::from_vec(2, rows.len() as u32, PixelFormat::Gray32F, data).unwrap();
        descriptors_value(algorithm, Element::Float32, Metric::L2, 2, Some(matrix))
    }

    #[test]
    fn hamming_matching_finds_nearest_and_applies_ratio_and_cross_check() {
        let train = binary(&[[0, 0, 0, 0], [0xFF, 0, 0, 0], [0xFF, 0xFF, 0, 0]]);
        // Query 0 is train 0 with 1 bit flipped; query 1 lies between 1 and 2.
        let query = binary(&[[1, 0, 0, 0], [0xFF, 0x0F, 0, 0]]);
        let out = run_node(
            "std.features.match",
            &[
                ("query", query.clone()),
                ("train", train.clone()),
                ("ratio", Value::Float(1.0)),
            ],
        )
        .unwrap();
        let matches = get(&out, "matches");
        let m = items(&matches).unwrap();
        assert_eq!(m.len(), 2);
        assert_eq!(int(field(&m[0], "train_index").unwrap()).unwrap(), 0);
        assert_eq!(number(field(&m[0], "distance").unwrap()).unwrap(), 1.0);
        // Query 1: 4 bits from train 1 and from train 2: a tie, to the lower
        // index, with ratio 1, so the ratio test drops it.
        assert_eq!(int(field(&m[1], "train_index").unwrap()).unwrap(), 1);
        assert_eq!(number(field(&m[1], "ratio").unwrap()).unwrap(), 1.0);
        let out = run_node(
            "std.features.match",
            &[("query", query.clone()), ("train", train.clone())],
        )
        .unwrap();
        assert_eq!(
            format!("{:?}", get(&out, "count")),
            format!("{:?}", Value::Int(1))
        );
        // K = 2 gives two ranked candidates per kept query.
        let out = run_node(
            "std.features.match",
            &[
                ("query", query),
                ("train", train),
                ("k", Value::Int(2)),
                ("ratio", Value::Float(1.0)),
            ],
        )
        .unwrap();
        let ranks: Vec<i64> = items(&get(&out, "matches"))
            .unwrap()
            .iter()
            .map(|m| int(field(m, "rank").unwrap()).unwrap())
            .collect();
        assert_eq!(ranks, [0, 1, 0, 1]);
        // Cross check: train 0 is nearest to both queries below; only query 0 is
        // its nearest.
        let out = run_node(
            "std.features.match",
            &[
                ("query", floats(&[[0.0, 0.0], [0.5, 0.0]], "t")),
                ("train", floats(&[[0.1, 0.0], [5.0, 5.0]], "t")),
                ("cross_check", Value::Bool(true)),
                ("ratio", Value::Float(1.0)),
            ],
        )
        .unwrap();
        let m = items(&get(&out, "matches")).unwrap().to_vec();
        assert_eq!(m.len(), 1);
        assert_eq!(int(field(&m[0], "query_index").unwrap()).unwrap(), 0);
        assert!((number(field(&m[0], "distance").unwrap()).unwrap() - 0.1).abs() < 1e-6);
    }

    #[test]
    fn unlike_descriptors_are_never_compared() {
        let error = run_node(
            "std.features.match",
            &[
                ("query", binary(&[[0; 4]])),
                ("train", floats(&[[0.0, 0.0]], "test.bits")),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("incompatible-descriptors"));
        let error = run_node(
            "std.features.match",
            &[
                ("query", floats(&[[0.0, 0.0]], "a")),
                ("train", floats(&[[0.0, 0.0]], "b")),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("incompatible-descriptors"));
        let error = run_node(
            "std.features.match",
            &[
                ("query", binary(&[[0; 4], [1; 4]])),
                ("train", binary(&[[0; 4], [1; 4]])),
                ("max_pairs", Value::Int(3)),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("too-many-comparisons"));
        // A binary matrix declared with L2 is refused when read.
        let bad = descriptors_value(
            "x",
            Element::Binary,
            Metric::L2,
            32,
            Some(Image::from_vec(4, 1, PixelFormat::Gray8, vec![0; 4]).unwrap()),
        );
        let error = Descriptors::read(&bad, "test").unwrap_err();
        assert_eq!(error.code.as_deref(), Some("invalid-descriptors"));
    }

    fn pts(ps: &[(f64, f64)], frame: &str) -> Value {
        list(
            POINT,
            ps.iter()
                .map(|&(x, y)| point_value(Pt { x, y }, frame))
                .collect(),
        )
        .unwrap()
    }

    /// Ground-truth correspondences under a known similarity, with outliers.
    type Pairs = Vec<(f64, f64)>;

    fn scene() -> (Pairs, Pairs, H) {
        let (s, t) = (1.2f64, 0.4f64);
        let h = [
            s * t.cos(),
            -s * t.sin(),
            30.0,
            s * t.sin(),
            s * t.cos(),
            -12.0,
            0.0,
            0.0,
            1.0,
        ];
        let mut from = Vec::new();
        let mut to = Vec::new();
        for i in 0..40 {
            let p = Pt {
                x: f64::from((i * 37) % 200),
                y: f64::from((i * 53) % 150),
            };
            let q = map(&h, p).unwrap();
            // Small deterministic noise; every fifth pair an outlier.
            let n = f64::from((i * 7) % 5) * 0.1 - 0.2;
            let q = if i % 5 == 4 {
                Pt {
                    x: q.x + 40.0,
                    y: q.y - 25.0,
                }
            } else {
                Pt {
                    x: q.x + n,
                    y: q.y - n,
                }
            };
            from.push((p.x, p.y));
            to.push((q.x, q.y));
        }
        (from, to, h)
    }

    #[test]
    fn ransac_recovers_a_similarity_despite_outliers_and_is_reproducible() {
        let (from, to, truth) = scene();
        let run = |model: &'static str| {
            run_node(
                "std.features.estimate_transform",
                &[
                    ("from_points", pts(&from, "model")),
                    ("to_points", pts(&to, "image")),
                    (
                        "model",
                        Value::enumeration(MODEL, VariantId::from_static(model)),
                    ),
                    ("threshold", Value::Float(1.0)),
                ],
            )
            .unwrap()
        };
        for model in ["similarity", "affine", "homography"] {
            let out = run(model);
            assert_eq!(
                format!("{:?}", get(&out, "valid")),
                format!("{:?}", Value::Bool(true)),
                "{model}"
            );
            let reg = get(&out, "registration");
            assert_eq!(int(field(&reg, "inliers").unwrap()).unwrap(), 32, "{model}");
            let rms = number(field(&reg, "rms_residual").unwrap()).unwrap();
            assert!(rms < 0.3, "{model}: rms {rms}");
            let t = get(&out, "transform");
            assert_eq!(text(field(&t, "from").unwrap()).unwrap(), "model");
            assert_eq!(text(field(&t, "to").unwrap()).unwrap(), "image");
            let h: Vec<f64> = [
                "h00", "h01", "h02", "h10", "h11", "h12", "h20", "h21", "h22",
            ]
            .iter()
            .map(|n| number(field(&t, n).unwrap()).unwrap())
            .collect();
            // The estimate maps a far corner within 0.5 of the truth.
            let corner = Pt { x: 200.0, y: 150.0 };
            let (a, b) = (
                map(&h.try_into().unwrap(), corner).unwrap(),
                map(&truth, corner).unwrap(),
            );
            assert!(
                (a.x - b.x).hypot(a.y - b.y) < 0.5,
                "{model}: {a:?} vs {b:?}"
            );
            // Same inputs, same result.
            assert_eq!(
                format!("{:?}", get(&run(model), "registration")),
                format!("{:?}", reg.clone()),
                "{model}"
            );
        }
        assert!(
            matches!(get(&run("similarity"), "affine"), Value::Optional(o) if o.value().is_some())
        );
        assert!(
            matches!(get(&run("homography"), "affine"), Value::Optional(o) if o.value().is_none())
        );
    }

    #[test]
    fn too_few_or_inconsistent_correspondences_are_reported() {
        let out = run_node(
            "std.features.estimate_transform",
            &[
                ("from_points", pts(&[(0.0, 0.0)], "a")),
                ("to_points", pts(&[(1.0, 1.0)], "b")),
            ],
        )
        .unwrap();
        assert_eq!(
            format!("{:?}", get(&out, "valid")),
            format!("{:?}", Value::Bool(false))
        );
        let reg = get(&out, "registration");
        assert_eq!(
            text(field(&reg, "failure").unwrap()).unwrap(),
            "too-few-correspondences"
        );
        // Random pairs: no consistent model with 6 inliers.
        let from: Vec<(f64, f64)> = (0..20)
            .map(|i| (f64::from(i * 13 % 97), f64::from(i * 29 % 89)))
            .collect();
        let to: Vec<(f64, f64)> = (0..20)
            .map(|i| (f64::from(i * 71 % 83), f64::from(i * 17 % 61)))
            .collect();
        let out = run_node(
            "std.features.estimate_transform",
            &[
                ("from_points", pts(&from, "a")),
                ("to_points", pts(&to, "b")),
                ("threshold", Value::Float(0.5)),
            ],
        )
        .unwrap();
        assert_eq!(
            format!("{:?}", get(&out, "valid")),
            format!("{:?}", Value::Bool(false))
        );
        let error = run_node(
            "std.features.estimate_transform",
            &[
                ("from_points", pts(&[(0.0, 0.0)], "a")),
                ("to_points", pts(&[], "b")),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("size-mismatch"));
    }

    #[test]
    fn selection_keeps_descriptor_rows_with_their_keypoints() {
        let kp = |x: f64, response: f64| {
            Value::structure(
                KEYPOINT,
                vec![
                    f("position", point_value(Pt { x, y: 0.0 }, "image")),
                    f("size", length(4.0)),
                    f("angle", Value::Float(0.0)),
                    f("oriented", Value::Bool(false)),
                    f("response", Value::Float(response)),
                    f("octave", Value::Int(0)),
                ],
            )
        };
        let keypoints = list(KEYPOINT, vec![kp(0.0, 1.0), kp(1.0, 3.0), kp(2.0, 2.0)]).unwrap();
        let descriptors = binary(&[[0; 4], [1; 4], [2; 4]]);
        let out = run_node(
            "std.features.select",
            &[
                ("keypoints", keypoints),
                ("descriptors", Value::some(descriptors)),
                ("max_count", Value::Int(2)),
            ],
        )
        .unwrap();
        let xs: Vec<f64> = items(&get(&out, "keypoints"))
            .unwrap()
            .iter()
            .map(|k| keypoint_position(k).unwrap().0.x)
            .collect();
        assert_eq!(xs, [1.0, 2.0]);
        let Value::Optional(d) = get(&out, "descriptors") else {
            panic!()
        };
        let d = Descriptors::read(d.value().unwrap(), "t").unwrap();
        assert_eq!(d.count, 2);
        assert_eq!(&d.bytes[..4], &[1; 4]);
        assert_eq!(&d.bytes[4..], &[2; 4]);
    }
}
