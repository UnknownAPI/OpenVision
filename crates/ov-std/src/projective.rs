//! Affine transforms and homographies between coordinate frames
//! (docs/projective.md).
//!
//! `std.transform2d` is a similarity (rotation, uniform scale,
//! translation): the pose of a fixture. Registration, rectification and
//! warps need more: shear and anisotropic scale (`std.affine2d`) and
//! perspective (`std.homography`). Both map coordinates expressed in their
//! `from` frame to coordinates expressed in their `to` frame, like
//! `std.transform2d`; a similarity converts to an affine transform and an
//! affine transform to a homography implicitly, so every node taking a
//! homography takes the others too.
//!
//! ```text
//! affine:     x' = a·x + b·y + tx          y' = c·x + d·y + ty
//! homography: x' = (h00·x + h01·y + h02)/w  y' = (h10·x + h11·y + h12)/w
//!             w  =  h20·x + h21·y + h22
//! ```
//!
//! A homography is stored normalised (`h22 = 1` when it is not close to 0,
//! otherwise unit Frobenius norm): equal transforms compare equal. Points
//! with `w ≤ 0` lie behind the projection: mapping them fails with
//! `invalid-geometry` rather than returning a mirrored position.

use ov_core::{
    ExecContext, FieldDefinition, FieldId, InputDefinition, Literal, NodeDefinition, NodeError,
    NodeTypeId, OutputDefinition, PortId, Registrar, RegistryError, Type, TypeDefinition, TypeId,
    Value, core_types, stateless,
};

use crate::frames::{TRANSFORM, Tf};
use crate::geometry::{
    P, POINT, POLYGON, as_p, check_frame_name, frame_of, number, part, point, polygon_value,
};

pub const AFFINE: TypeId = TypeId::from_static("std.affine2d");
pub const HOMOGRAPHY: TypeId = TypeId::from_static("std.homography");

const CATEGORY: &str = "Frames";

/// Below this |determinant| (relative to the scale of the coefficients) a
/// transform is degenerate: it collapses the plane onto a line or a point.
const DEGENERATE: f64 = 1e-12;

const AFFINE_FIELDS: [&str; 6] = ["a", "b", "c", "d", "tx", "ty"];
const HOMOGRAPHY_FIELDS: [&str; 9] = [
    "h00", "h01", "h02", "h10", "h11", "h12", "h20", "h21", "h22",
];

fn degenerate(what: &str) -> NodeError {
    NodeError::invalid_input(format!("{what}: the transform is degenerate"))
        .with_code("degenerate-transform")
}

// ------------------------------------------------------------------ types

fn field(id: &'static str, name: &str, ty: impl Into<Type>, description: &str) -> FieldDefinition {
    FieldDefinition::new(FieldId::from_static(id), name, ty).with_description(description)
}

fn number_field(id: &'static str, description: &str, default: f64) -> FieldDefinition {
    field(id, id, core_types::FLOAT, description).with_default(Literal::Float(default))
}

fn frames_fields() -> [FieldDefinition; 2] {
    [
        field(
            "from",
            "From",
            core_types::STRING,
            "The frame of the coordinates the transform takes.",
        ),
        field(
            "to",
            "To",
            core_types::STRING,
            "The frame of the coordinates the transform gives.",
        ),
    ]
}

fn types() -> Vec<TypeDefinition> {
    let mut affine: Vec<FieldDefinition> = frames_fields().into();
    affine.extend([
        number_field("a", "x' = a·x + b·y + tx.", 1.0),
        number_field("b", "x' = a·x + b·y + tx.", 0.0),
        number_field("c", "y' = c·x + d·y + ty.", 0.0),
        number_field("d", "y' = c·x + d·y + ty.", 1.0),
        number_field("tx", "x' = a·x + b·y + tx.", 0.0),
        number_field("ty", "y' = c·x + d·y + ty.", 0.0),
    ]);
    let mut homography: Vec<FieldDefinition> = frames_fields().into();
    for (i, id) in HOMOGRAPHY_FIELDS.iter().enumerate() {
        let row = [
            "x' = (h00·x + h01·y + h02) / w.",
            "y' = (h10·x + h11·y + h12) / w.",
            "w = h20·x + h21·y + h22.",
        ][i / 3];
        homography.push(number_field(id, row, if i % 4 == 0 { 1.0 } else { 0.0 }));
    }
    vec![
        TypeDefinition::structure(
            AFFINE,
            "Affine Transform",
            "An affine transform from frame `from` to frame `to`: x' = a·x + b·y + tx, \
             y' = c·x + d·y + ty. Keeps straight lines and parallels; allows shear and \
             different scales along x and y. A Transform (similarity) converts to it.",
            affine,
        ),
        TypeDefinition::structure(
            HOMOGRAPHY,
            "Homography",
            "A projective transform (perspective) from frame `from` to frame `to`: \
             x' = (h00·x + h01·y + h02) / w, y' = (h10·x + h11·y + h12) / w with \
             w = h20·x + h21·y + h22. Keeps straight lines, not parallels. Stored normalised \
             (h22 = 1 where possible). A Transform or an Affine Transform converts to it.",
            homography,
        ),
    ]
}

// ------------------------------------------------------------ numbers

/// An affine transform as numbers, `[a, b, c, d, tx, ty]`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Affine {
    pub(crate) from: String,
    pub(crate) to: String,
    pub(crate) m: [f64; 6],
}

/// A homography as numbers, row-major.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Homography {
    pub(crate) from: String,
    pub(crate) to: String,
    pub(crate) h: [f64; 9],
}

fn frames_of(value: &Value) -> Result<(String, String), String> {
    let s = value.as_struct().ok_or("not a transform")?;
    let text = |name: &str| match s.field(name) {
        Some(Value::String(v)) => Ok(v.to_string()),
        _ => Err(format!("there is no `{name}` frame")),
    };
    Ok((text("from")?, text("to")?))
}

fn frames_value(from: &str, to: &str) -> Vec<(FieldId, Value)> {
    vec![
        (FieldId::from_static("from"), Value::String(from.into())),
        (FieldId::from_static("to"), Value::String(to.into())),
    ]
}

fn check_finite(values: &[f64]) -> Result<(), NodeError> {
    if values.iter().all(|v| v.is_finite()) {
        Ok(())
    } else {
        Err(NodeError::processing("the transform is not finite").with_code("invalid-transform"))
    }
}

impl Affine {
    pub(crate) fn read(value: &Value) -> Result<Self, String> {
        let (from, to) = frames_of(value)?;
        let mut m = [0.0; 6];
        for (slot, name) in m.iter_mut().zip(AFFINE_FIELDS) {
            *slot = number(value, name)?;
        }
        Ok(Affine { from, to, m })
    }

    fn input(ctx: &ExecContext<'_>, port: &str) -> Result<Self, NodeError> {
        Affine::read(ctx.input_value(port)?).map_err(NodeError::internal)
    }

    pub(crate) fn from_similarity(t: &Tf) -> Self {
        let (sin, cos) = t.theta.sin_cos();
        Affine {
            from: t.from.clone(),
            to: t.to.clone(),
            m: [
                t.scale * cos,
                -t.scale * sin,
                t.scale * sin,
                t.scale * cos,
                t.x,
                t.y,
            ],
        }
    }

    pub(crate) fn value(&self) -> Result<Value, NodeError> {
        check_finite(&self.m)?;
        let mut fields = frames_value(&self.from, &self.to);
        for (name, v) in AFFINE_FIELDS.iter().zip(self.m) {
            fields.push((FieldId::from_static(name), Value::Float(v)));
        }
        Ok(Value::structure(AFFINE, fields))
    }

    pub(crate) fn homography(&self) -> Homography {
        let [a, b, c, d, tx, ty] = self.m;
        Homography {
            from: self.from.clone(),
            to: self.to.clone(),
            h: [a, b, tx, c, d, ty, 0.0, 0.0, 1.0],
        }
    }

    fn determinant(&self) -> f64 {
        self.m[0] * self.m[3] - self.m[1] * self.m[2]
    }

    pub(crate) fn inverse(&self) -> Result<Self, NodeError> {
        let [a, b, c, d, tx, ty] = self.m;
        let det = self.determinant();
        let scale = a.abs().max(b.abs()).max(c.abs()).max(d.abs());
        if !det.is_finite() || det.abs() <= DEGENERATE * scale * scale {
            return Err(degenerate("Invert Affine Transform"));
        }
        let (ia, ib, ic, id) = (d / det, -b / det, -c / det, a / det);
        Ok(Affine {
            from: self.to.clone(),
            to: self.from.clone(),
            m: [ia, ib, ic, id, -(ia * tx + ib * ty), -(ic * tx + id * ty)],
        })
    }

    /// The similarity this transform is, within `tolerance` relative to its
    /// scale: no shear, equal scales, no reflection.
    pub(crate) fn similarity(&self, tolerance: f64) -> Option<Tf> {
        let [a, b, c, d, tx, ty] = self.m;
        let scale = (a * d - b * c).abs().sqrt();
        if !(scale.is_finite() && scale > 0.0) {
            return None;
        }
        if (a - d).abs() > tolerance * scale
            || (b + c).abs() > tolerance * scale
            || a * d - b * c <= 0.0
        {
            return None;
        }
        let theta = c.atan2(a);
        Some(Tf {
            from: self.from.clone(),
            to: self.to.clone(),
            x: tx,
            y: ty,
            theta,
            scale: a.hypot(c),
        })
    }
}

impl Homography {
    pub(crate) fn read(value: &Value) -> Result<Self, String> {
        let (from, to) = frames_of(value)?;
        let mut h = [0.0; 9];
        for (slot, name) in h.iter_mut().zip(HOMOGRAPHY_FIELDS) {
            *slot = number(value, name)?;
        }
        Ok(Homography { from, to, h })
    }

    fn input(ctx: &ExecContext<'_>, port: &str) -> Result<Self, NodeError> {
        Homography::read(ctx.input_value(port)?).map_err(NodeError::internal)
    }

    /// Scaled so that `h22 = 1`, or to unit norm when `h22` is about 0.
    pub(crate) fn normalized(mut self) -> Result<Self, NodeError> {
        check_finite(&self.h)?;
        let norm = self.h.iter().map(|v| v * v).sum::<f64>().sqrt();
        if norm == 0.0 {
            return Err(degenerate("Homography"));
        }
        let divisor = if self.h[8].abs() > 1e-12 * norm {
            self.h[8]
        } else {
            norm
        };
        for v in &mut self.h {
            *v /= divisor;
        }
        Ok(self)
    }

    pub(crate) fn value(&self) -> Result<Value, NodeError> {
        let normalized = self.clone().normalized()?;
        let mut fields = frames_value(&normalized.from, &normalized.to);
        for (name, v) in HOMOGRAPHY_FIELDS.iter().zip(normalized.h) {
            fields.push((FieldId::from_static(name), Value::Float(v)));
        }
        Ok(Value::structure(HOMOGRAPHY, fields))
    }

    fn determinant(&self) -> f64 {
        let h = &self.h;
        h[0] * (h[4] * h[8] - h[5] * h[7]) - h[1] * (h[3] * h[8] - h[5] * h[6])
            + h[2] * (h[3] * h[7] - h[4] * h[6])
    }

    pub(crate) fn inverse(&self) -> Result<Self, NodeError> {
        let h = &self.h;
        let det = self.determinant();
        let scale = h.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        if !det.is_finite() || det.abs() <= DEGENERATE * scale.powi(3) {
            return Err(degenerate("Invert Homography"));
        }
        // The adjugate, divided by the determinant.
        let inv = [
            h[4] * h[8] - h[5] * h[7],
            h[2] * h[7] - h[1] * h[8],
            h[1] * h[5] - h[2] * h[4],
            h[5] * h[6] - h[3] * h[8],
            h[0] * h[8] - h[2] * h[6],
            h[2] * h[3] - h[0] * h[5],
            h[3] * h[7] - h[4] * h[6],
            h[1] * h[6] - h[0] * h[7],
            h[0] * h[4] - h[1] * h[3],
        ]
        .map(|v| v / det);
        Homography {
            from: self.to.clone(),
            to: self.from.clone(),
            h: inv,
        }
        .normalized()
    }

    /// `self` followed by `then`.
    pub(crate) fn then(&self, then: &Homography) -> Result<Self, NodeError> {
        if self.to != then.from {
            return Err(NodeError::invalid_input(format!(
                "the first transform ends in frame `{}` but the second starts in `{}`",
                self.to, then.from
            ))
            .with_code("frame-mismatch"));
        }
        let (a, b) = (&then.h, &self.h);
        let mut h = [0.0; 9];
        for r in 0..3 {
            for c in 0..3 {
                h[r * 3 + c] = (0..3).map(|k| a[r * 3 + k] * b[k * 3 + c]).sum();
            }
        }
        Homography {
            from: self.from.clone(),
            to: then.to.clone(),
            h,
        }
        .normalized()
    }

    /// Maps a position; `None` behind the projection (`w ≤ 0`) or at
    /// infinity.
    pub(crate) fn map(&self, p: P) -> Option<P> {
        let h = &self.h;
        let w = h[6] * p.x + h[7] * p.y + h[8];
        if w.is_nan() || w <= 1e-12 {
            return None;
        }
        let x = (h[0] * p.x + h[1] * p.y + h[2]) / w;
        let y = (h[3] * p.x + h[4] * p.y + h[5]) / w;
        (x.is_finite() && y.is_finite()).then_some(P { x, y })
    }
}

// ------------------------------------------------------- linear algebra

/// Solves `A x = b` (n×n, row-major) by Gaussian elimination with partial
/// pivoting. `None` when `A` is singular relative to its scale.
pub(crate) fn solve(mut a: Vec<f64>, mut b: Vec<f64>, n: usize) -> Option<Vec<f64>> {
    let scale = a.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    if scale == 0.0 {
        return None;
    }
    for col in 0..n {
        let pivot =
            (col..n).max_by(|&i, &j| a[i * n + col].abs().total_cmp(&a[j * n + col].abs()))?;
        if a[pivot * n + col].abs() <= 1e-12 * scale {
            return None;
        }
        if pivot != col {
            for k in 0..n {
                a.swap(pivot * n + k, col * n + k);
            }
            b.swap(pivot, col);
        }
        for row in col + 1..n {
            let factor = a[row * n + col] / a[col * n + col];
            for k in col..n {
                a[row * n + k] -= factor * a[col * n + k];
            }
            b[row] -= factor * b[col];
        }
    }
    let mut x = vec![0.0; n];
    for row in (0..n).rev() {
        let s: f64 = (row + 1..n).map(|k| a[row * n + k] * x[k]).sum();
        x[row] = (b[row] - s) / a[row * n + row];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

/// The homography taking the four `source` points exactly to the four
/// `target` points (h22 = 1). Points are first shifted and scaled to unit
/// spread for conditioning.
pub(crate) fn homography_from_points(source: &[P; 4], target: &[P; 4]) -> Option<[f64; 9]> {
    let norm = |ps: &[P; 4]| {
        let cx = ps.iter().map(|p| p.x).sum::<f64>() / 4.0;
        let cy = ps.iter().map(|p| p.y).sum::<f64>() / 4.0;
        let spread = ps.iter().map(|p| (p.x - cx).hypot(p.y - cy)).sum::<f64>() / 4.0;
        (spread > 0.0).then(|| {
            let s = std::f64::consts::SQRT_2 / spread;
            [s, 0.0, -s * cx, 0.0, s, -s * cy, 0.0, 0.0, 1.0]
        })
    };
    let ts = norm(source)?;
    let tt = norm(target)?;
    let apply = |t: &[f64; 9], p: &P| P {
        x: t[0] * p.x + t[2],
        y: t[4] * p.y + t[5],
    };
    let mut a = Vec::with_capacity(64);
    let mut b = Vec::with_capacity(8);
    for (s, d) in source.iter().zip(target) {
        let (s, d) = (apply(&ts, s), apply(&tt, d));
        a.extend([s.x, s.y, 1.0, 0.0, 0.0, 0.0, -d.x * s.x, -d.x * s.y]);
        b.push(d.x);
        a.extend([0.0, 0.0, 0.0, s.x, s.y, 1.0, -d.y * s.x, -d.y * s.y]);
        b.push(d.y);
    }
    let x = solve(a, b, 8)?;
    let hn = [x[0], x[1], x[2], x[3], x[4], x[5], x[6], x[7], 1.0];
    // H = Tt⁻¹ · Hn · Ts.
    let tt_inv = [
        1.0 / tt[0],
        0.0,
        -tt[2] / tt[0],
        0.0,
        1.0 / tt[4],
        -tt[5] / tt[4],
        0.0,
        0.0,
        1.0,
    ];
    let mul = |a: &[f64; 9], b: &[f64; 9]| {
        let mut m = [0.0; 9];
        for r in 0..3 {
            for c in 0..3 {
                m[r * 3 + c] = (0..3).map(|k| a[r * 3 + k] * b[k * 3 + c]).sum();
            }
        }
        m
    };
    let h = mul(&mul(&tt_inv, &hn), &ts);
    h.iter().all(|v| v.is_finite()).then_some(h)
}

/// The affine transform taking three `source` points exactly to three
/// `target` points; `None` when the source points are collinear.
pub(crate) fn affine_from_points(source: &[P; 3], target: &[P; 3]) -> Option<[f64; 6]> {
    let mut a = Vec::with_capacity(36);
    let mut b = Vec::with_capacity(6);
    for (s, d) in source.iter().zip(target) {
        a.extend([s.x, s.y, 0.0, 0.0, 1.0, 0.0]);
        b.push(d.x);
        a.extend([0.0, 0.0, s.x, s.y, 0.0, 1.0]);
        b.push(d.y);
    }
    let x = solve(a, b, 6)?;
    // Collinear sources give a near-singular system that the pivot test
    // may still accept: check the source triangle's area too.
    let area = (source[1].x - source[0].x) * (source[2].y - source[0].y)
        - (source[2].x - source[0].x) * (source[1].y - source[0].y);
    let extent = source
        .iter()
        .flat_map(|p| [p.x.abs(), p.y.abs()])
        .fold(1.0f64, f64::max);
    if area.abs() <= 1e-12 * extent * extent {
        return None;
    }
    Some([x[0], x[1], x[2], x[3], x[4], x[5]])
}

// ---------------------------------------------------------------- nodes

fn node(id: &'static str, name: &str, description: &str) -> NodeDefinition {
    NodeDefinition::new(NodeTypeId::from_static(id), name)
        .with_description(description)
        .with_category(CATEGORY)
}

fn input(id: &'static str, name: &str, ty: impl Into<Type>) -> InputDefinition {
    InputDefinition::new(PortId::from_static(id), name, ty)
}

fn output(id: &'static str, name: &str, ty: impl Into<Type>) -> OutputDefinition {
    OutputDefinition::new(PortId::from_static(id), name, ty)
}

/// A polygon's vertices and their one frame.
fn polygon_points(value: &Value, what: &str) -> Result<(Vec<P>, String), NodeError> {
    let vertices = part(value, "vertices")?
        .as_list()
        .ok_or_else(|| NodeError::internal("not a polygon"))?;
    let frame = frame_of(value)
        .unwrap_or(crate::geometry::DEFAULT_FRAME)
        .to_owned();
    let mut points = Vec::with_capacity(vertices.len());
    for vertex in vertices.items() {
        if frame_of(vertex) != Some(frame.as_str()) {
            return Err(NodeError::invalid_input(format!(
                "{what} has vertices in more than one frame"
            ))
            .with_code("frame-mismatch"));
        }
        points.push(as_p(vertex)?);
    }
    Ok((points, frame))
}

fn wrong_frame(what: &str, frame: &str, expected: &str) -> NodeError {
    NodeError::invalid_input(format!(
        "{what} is in frame `{frame}` but the homography maps from `{expected}`"
    ))
    .with_code("frame-mismatch")
}

fn behind(what: &str) -> NodeError {
    NodeError::processing(format!(
        "{what} lies behind the projection (w ≤ 0): it has no image under the homography"
    ))
    .with_code("invalid-geometry")
}

fn register_nodes(r: &mut Registrar) {
    r.register_node(
        node(
            "std.affine2d.from_transform",
            "Affine from Transform",
            "The affine transform of a similarity Transform (the same mapping, more general \
             type). Usually not needed: a Transform converts implicitly.",
        )
        .with_input(input("transform", "Transform", TRANSFORM))
        .with_output(output("affine", "Affine", AFFINE)),
        stateless(|ctx| {
            let t = Tf::input(ctx, "transform")?;
            ctx.set_output("affine", Affine::from_similarity(&t).value()?)
        }),
    );
    r.register_node(
        node(
            "std.affine2d.to_transform",
            "Affine to Transform",
            "The similarity Transform (rotation, uniform scale, translation) an affine \
             transform is, for a fixture or a pose. Fails with `not-a-similarity` when it \
             shears, scales x and y differently or mirrors by more than Tolerance (relative to \
             its scale).",
        )
        .with_input(input("affine", "Affine", AFFINE))
        .with_input(
            input("tolerance", "Tolerance", core_types::FLOAT)
                .with_default(Literal::Float(1e-6))
                .with_description(
                    "Largest shear or scale difference accepted, relative to the scale.",
                ),
        )
        .with_output(output("transform", "Transform", TRANSFORM)),
        stateless(|ctx| {
            let a = Affine::input(ctx, "affine")?;
            let tolerance: f64 = ctx.input("tolerance")?;
            if !(tolerance.is_finite() && tolerance >= 0.0) {
                return Err(NodeError::invalid_input(
                    "the tolerance must be a non-negative number",
                )
                .with_code("value-out-of-range"));
            }
            let t = a.similarity(tolerance).ok_or_else(|| {
                NodeError::processing(
                    "the affine transform shears, scales x and y differently or mirrors: it is \
                     not a similarity",
                )
                .with_code("not-a-similarity")
            })?;
            ctx.set_output("transform", t.value()?)
        }),
    );
    r.register_node(
        node(
            "std.affine2d.invert",
            "Invert Affine Transform",
            "The affine transform in the opposite direction, from `to` back to `from`. Fails \
             with `degenerate-transform` when it collapses the plane.",
        )
        .with_input(input("affine", "Affine", AFFINE))
        .with_output(output("inverse", "Inverse", AFFINE)),
        stateless(|ctx| {
            let inverse = Affine::input(ctx, "affine")?.inverse()?;
            ctx.set_output("inverse", inverse.value()?)
        }),
    );
    r.register_node(
        node(
            "std.affine2d.from_points",
            "Affine from Three Points",
            "The affine transform that takes the three vertices of Source exactly to the three \
             vertices of Target, in order: from the frame of Source to the frame of Target. \
             Fails with `degenerate-transform` when the source points are collinear.",
        )
        .with_input(input("source", "Source", POLYGON))
        .with_input(input("target", "Target", POLYGON))
        .with_output(output("affine", "Affine", AFFINE)),
        stateless(|ctx| {
            let (source, from) = polygon_points(ctx.input_value("source")?, "Source")?;
            let (target, to) = polygon_points(ctx.input_value("target")?, "Target")?;
            let (Ok(s), Ok(t)) = (<[P; 3]>::try_from(source), <[P; 3]>::try_from(target)) else {
                return Err(NodeError::invalid_input(
                    "Source and Target need exactly three vertices each",
                )
                .with_code("too-few-points"));
            };
            let m =
                affine_from_points(&s, &t).ok_or_else(|| degenerate("Affine from Three Points"))?;
            ctx.set_output("affine", Affine { from, to, m }.value()?)
        }),
    );
    r.register_node(
        node(
            "std.homography.from_points",
            "Homography from Four Points",
            "The homography that takes the four vertices of Source exactly to the four \
             vertices of Target, in order (OpenCV's getPerspectiveTransform, in Rust): from \
             the frame of Source to the frame of Target. Rectifying a quadrilateral: Source \
             its corners, Target a rectangle. Fails with `degenerate-transform` when three \
             points are collinear.",
        )
        .with_input(input("source", "Source", POLYGON))
        .with_input(input("target", "Target", POLYGON))
        .with_output(output("homography", "Homography", HOMOGRAPHY)),
        stateless(|ctx| {
            let (source, from) = polygon_points(ctx.input_value("source")?, "Source")?;
            let (target, to) = polygon_points(ctx.input_value("target")?, "Target")?;
            let (Ok(s), Ok(t)) = (<[P; 4]>::try_from(source), <[P; 4]>::try_from(target)) else {
                return Err(NodeError::invalid_input(
                    "Source and Target need exactly four vertices each",
                )
                .with_code("too-few-points"));
            };
            for quad in [&s, &t] {
                for i in 0..4 {
                    let (a, b, c) = (quad[i], quad[(i + 1) % 4], quad[(i + 2) % 4]);
                    let area = b.sub(a).cross(c.sub(a));
                    let extent = b.sub(a).norm().max(c.sub(a).norm());
                    if area.abs() <= 1e-9 * extent * extent {
                        return Err(degenerate("Homography from Four Points"));
                    }
                }
            }
            let h = homography_from_points(&s, &t)
                .ok_or_else(|| degenerate("Homography from Four Points"))?;
            ctx.set_output("homography", Homography { from, to, h }.value()?)
        }),
    );
    r.register_node(
        node(
            "std.homography.invert",
            "Invert Homography",
            "The homography in the opposite direction, from `to` back to `from`. Affine \
             transforms and Transforms convert implicitly. Fails with `degenerate-transform` \
             when it is singular.",
        )
        .with_input(input("homography", "Homography", HOMOGRAPHY))
        .with_output(output("inverse", "Inverse", HOMOGRAPHY)),
        stateless(|ctx| {
            let inverse = Homography::input(ctx, "homography")?.inverse()?;
            ctx.set_output("inverse", inverse.value()?)
        }),
    );
    r.register_node(
        node(
            "std.homography.compose",
            "Compose Homographies",
            "First, then Second: from the `from` frame of First to the `to` frame of Second. \
             Fails with `frame-mismatch` unless First ends where Second starts.",
        )
        .with_input(input("first", "First", HOMOGRAPHY))
        .with_input(input("second", "Second", HOMOGRAPHY))
        .with_output(output("homography", "Homography", HOMOGRAPHY)),
        stateless(|ctx| {
            let composed =
                Homography::input(ctx, "first")?.then(&Homography::input(ctx, "second")?)?;
            ctx.set_output("homography", composed.value()?)
        }),
    );
    r.register_node(
        node(
            "std.homography.map_point",
            "Map Point by Homography",
            "The point's position in the `to` frame. The point must be in the `from` frame \
             (`frame-mismatch`); a point behind the projection fails with \
             `invalid-geometry`. Affine transforms and Transforms convert implicitly.",
        )
        .with_input(input("homography", "Homography", HOMOGRAPHY))
        .with_input(input("point", "Point", POINT))
        .with_output(output("point", "Point", POINT)),
        stateless(|ctx| {
            let h = Homography::input(ctx, "homography")?;
            let value = ctx.input_value("point")?;
            let frame = frame_of(value).unwrap_or_default();
            if frame != h.from {
                return Err(wrong_frame("the point", frame, &h.from));
            }
            let mapped = h.map(as_p(value)?).ok_or_else(|| behind("the point"))?;
            ctx.set_output("point", point(mapped, &h.to)?)
        }),
    );
    r.register_node(
        node(
            "std.homography.map_polygon",
            "Map Polygon by Homography",
            "The polygon with every vertex mapped into the `to` frame (straight edges stay \
             straight under a homography). Fails like Map Point by Homography.",
        )
        .with_input(input("homography", "Homography", HOMOGRAPHY))
        .with_input(input("polygon", "Polygon", POLYGON))
        .with_output(output("polygon", "Polygon", POLYGON)),
        stateless(|ctx| {
            let h = Homography::input(ctx, "homography")?;
            let (points, frame) = polygon_points(ctx.input_value("polygon")?, "the polygon")?;
            if !points.is_empty() && frame != h.from {
                return Err(wrong_frame("the polygon", &frame, &h.from));
            }
            let mapped = points
                .into_iter()
                .map(|p| h.map(p).ok_or_else(|| behind("a vertex")))
                .collect::<Result<Vec<_>, _>>()?;
            ctx.set_output("polygon", polygon_value(&mapped, &h.to)?)
        }),
    );
}

fn check(value: &Value, fields: &[&str]) -> Result<(), String> {
    let (from, to) = frames_of(value)?;
    check_frame_name(&from)?;
    check_frame_name(&to)?;
    for name in fields {
        if !number(value, name)?.is_finite() {
            return Err(format!("`{name}` is not a finite number"));
        }
    }
    Ok(())
}

pub fn register(r: &mut Registrar) -> Result<(), RegistryError> {
    let definitions = types();
    for definition in &definitions {
        r.register_type(definition.clone());
    }
    r.register_invariant(
        AFFINE,
        "The frames are valid frame names and the coefficients finite numbers.",
        |value| check(value, &AFFINE_FIELDS),
    );
    r.register_invariant(
        HOMOGRAPHY,
        "The frames are valid frame names and the coefficients finite numbers, not all 0.",
        |value| {
            check(value, &HOMOGRAPHY_FIELDS)?;
            let h = Homography::read(value)?;
            if h.h.iter().all(|v| *v == 0.0) {
                return Err("every coefficient is 0".into());
            }
            Ok(())
        },
    );
    for definition in &definitions {
        r.register_struct_nodes(definition, CATEGORY)?;
    }
    let similarity_to_affine = |value: &Value| {
        let t = Tf::read(value).map_err(NodeError::internal)?;
        Affine::from_similarity(&t).value()
    };
    r.register_conversion(TRANSFORM, AFFINE, true, similarity_to_affine);
    r.register_conversion(AFFINE, HOMOGRAPHY, true, |value: &Value| {
        Affine::read(value)
            .map_err(NodeError::internal)?
            .homography()
            .value()
    });
    r.register_conversion(TRANSFORM, HOMOGRAPHY, true, |value: &Value| {
        let t = Tf::read(value).map_err(NodeError::internal)?;
        Affine::from_similarity(&t).homography().value()
    });
    register_nodes(r);
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::test_support::{output, run_node};

    fn poly(points: &[(f64, f64)], frame: &str) -> Value {
        let ps: Vec<P> = points.iter().map(|&(x, y)| P { x, y }).collect();
        polygon_value(&ps, frame).unwrap()
    }

    fn close(a: f64, b: f64, eps: f64) -> bool {
        (a - b).abs() <= eps
    }

    #[test]
    fn four_points_give_the_exact_homography_and_it_maps_them_back() {
        let source = [(10.0, 20.0), (110.0, 25.0), (120.0, 90.0), (5.0, 80.0)];
        let target = [(0.0, 0.0), (200.0, 0.0), (200.0, 100.0), (0.0, 100.0)];
        let out = run_node(
            "std.homography.from_points",
            &[
                ("source", poly(&source, "image")),
                ("target", poly(&target, "rectified")),
            ],
        )
        .unwrap();
        let h = output(&out, "homography");
        let read = Homography::read(&h).unwrap();
        assert_eq!(
            (read.from.as_str(), read.to.as_str()),
            ("image", "rectified")
        );
        assert!(close(read.h[8], 1.0, 1e-12), "normalised");
        for (s, t) in source.iter().zip(target) {
            let m = read.map(P { x: s.0, y: s.1 }).unwrap();
            assert!(
                close(m.x, t.0, 1e-9) && close(m.y, t.1, 1e-9),
                "{m:?} vs {t:?}"
            );
        }
        // Inverse then compose is the identity.
        let inv = read.inverse().unwrap();
        let id = read.then(&inv).unwrap();
        for (i, v) in id.h.iter().enumerate() {
            let expected = if i % 4 == 0 { 1.0 } else { 0.0 };
            assert!(close(*v, expected, 1e-9), "{:?}", id.h);
        }
        // The polygon node maps every vertex.
        let out = run_node(
            "std.homography.map_polygon",
            &[("homography", h), ("polygon", poly(&source, "image"))],
        )
        .unwrap();
        let (mapped, frame) = polygon_points(&output(&out, "polygon"), "p").unwrap();
        assert_eq!(frame, "rectified");
        assert!(close(mapped[2].x, 200.0, 1e-9) && close(mapped[2].y, 100.0, 1e-9));
    }

    #[test]
    fn collinear_points_are_degenerate_not_a_transform() {
        let source = [(0.0, 0.0), (10.0, 0.0), (20.0, 0.0), (0.0, 10.0)];
        let target = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
        let error = run_node(
            "std.homography.from_points",
            &[
                ("source", poly(&source, "a")),
                ("target", poly(&target, "b")),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("degenerate-transform"));
        let error = run_node(
            "std.affine2d.from_points",
            &[
                ("source", poly(&[(0.0, 0.0), (1.0, 1.0), (2.0, 2.0)], "a")),
                ("target", poly(&[(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)], "b")),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("degenerate-transform"));
    }

    #[test]
    fn an_affine_from_three_points_is_a_similarity_only_when_it_is_one() {
        // A rotation by 30° with scale 2 and a translation.
        let (s, c) = (30f64.to_radians().sin(), 30f64.to_radians().cos());
        let map = |x: f64, y: f64| (2.0 * (c * x - s * y) + 5.0, 2.0 * (s * x + c * y) - 3.0);
        let src = [(0.0, 0.0), (10.0, 0.0), (0.0, 10.0)];
        let dst: Vec<(f64, f64)> = src.iter().map(|&(x, y)| map(x, y)).collect();
        let out = run_node(
            "std.affine2d.from_points",
            &[
                ("source", poly(&src, "part")),
                ("target", poly(&dst, "image")),
            ],
        )
        .unwrap();
        let affine = output(&out, "affine");
        let out = run_node("std.affine2d.to_transform", &[("affine", affine)]).unwrap();
        let t = Tf::read(&output(&out, "transform")).unwrap();
        assert!(close(t.scale, 2.0, 1e-9) && close(t.theta.to_degrees(), 30.0, 1e-9));
        assert!(close(t.x, 5.0, 1e-9) && close(t.y, -3.0, 1e-9));
        // A shear is refused.
        let sheared = Affine {
            from: "a".into(),
            to: "b".into(),
            m: [1.0, 0.3, 0.0, 1.0, 0.0, 0.0],
        };
        let error = run_node(
            "std.affine2d.to_transform",
            &[("affine", sheared.value().unwrap())],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("not-a-similarity"));
    }

    #[test]
    fn similarity_affine_and_homography_agree_on_every_point() {
        let t = Tf {
            from: "part".into(),
            to: "image".into(),
            x: 12.0,
            y: -4.0,
            theta: 0.7,
            scale: 1.5,
        };
        let a = Affine::from_similarity(&t);
        let h = a.homography();
        for p in [
            P { x: 0.0, y: 0.0 },
            P { x: 3.0, y: -8.0 },
            P { x: 100.0, y: 7.5 },
        ] {
            let expected = t.point(p);
            let m = h.map(p).unwrap();
            assert!(close(m.x, expected.x, 1e-9) && close(m.y, expected.y, 1e-9));
        }
        let back = a.inverse().unwrap().homography();
        let round = back.map(h.map(P { x: 3.0, y: 4.0 }).unwrap()).unwrap();
        assert!(close(round.x, 3.0, 1e-9) && close(round.y, 4.0, 1e-9));
    }

    #[test]
    fn a_point_in_another_frame_or_behind_the_projection_is_refused() {
        let h = Homography {
            from: "image".into(),
            to: "plane".into(),
            h: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.01, 0.0, 1.0],
        }
        .value()
        .unwrap();
        let error = run_node(
            "std.homography.map_point",
            &[
                ("homography", h.clone()),
                ("point", point(P { x: 1.0, y: 1.0 }, "other").unwrap()),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("frame-mismatch"));
        // w = 0.01·x + 1 ≤ 0 for x ≤ −100.
        let error = run_node(
            "std.homography.map_point",
            &[
                ("homography", h),
                ("point", point(P { x: -150.0, y: 0.0 }, "image").unwrap()),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("invalid-geometry"));
    }
}
