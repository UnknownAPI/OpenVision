//! Mappings between plane coordinate frames (ADR 0063).
//!
//! A similarity, an affine transform and a homography are matrices; a lens
//! is not. [`PlaneMapping`] is the contract they all meet: positions there
//! and back, the local Jacobian, the region the mapping is meant for, the
//! physical unit of the frame it leads to and the calibration it comes
//! from. A value of type [`MAPPING`] carries one, so that an extension can
//! add a model and every node that takes a mapping works with it.
//!
//! The core knows no calibration and no camera model: those are
//! implementations.

use std::any::Any;
use std::fmt;
use std::sync::Arc;

use serde::Serialize;

use crate::id::TypeId;
use crate::node::NodeError;
use crate::types::Type;
use crate::value::{CustomValue, Value};

/// The type of a [`MappingValue`]; registered by the standard library.
pub const MAPPING: TypeId = TypeId::from_static("std.mapping");

/// What a mapping can do to geometry. Ordered: each class contains the ones
/// before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MappingClass {
    /// Moves only.
    Translation,
    /// Moves and turns: keeps lengths.
    Rigid,
    /// Also scales uniformly: keeps angles and shapes.
    Similarity,
    /// Also shears and scales by axis: keeps parallels and ratios of areas.
    Affine,
    /// Also perspective: keeps straight lines only.
    Projective,
    /// Anything smooth, such as a distorting lens: lines become curves.
    Nonlinear,
}

impl MappingClass {
    pub fn as_str(self) -> &'static str {
        match self {
            MappingClass::Translation => "translation",
            MappingClass::Rigid => "rigid",
            MappingClass::Similarity => "similarity",
            MappingClass::Affine => "affine",
            MappingClass::Projective => "projective",
            MappingClass::Nonlinear => "nonlinear",
        }
    }
}

impl fmt::Display for MappingClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Why a position could not be mapped, with a stable kebab-case code
/// (docs/execution-model.md).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappingError {
    pub code: &'static str,
    pub message: String,
}

impl MappingError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
    pub fn non_finite() -> Self {
        Self::new("non-finite", "the mapped position is not finite")
    }
    pub fn outside(p: [f64; 2], frame: &str) -> Self {
        Self::new(
            "outside-calibration",
            format!(
                "({:.3}, {:.3}) in frame `{frame}` lies outside the region the calibration is \
                 valid for",
                p[0], p[1]
            ),
        )
    }
}

impl fmt::Display for MappingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for MappingError {}

impl From<MappingError> for NodeError {
    fn from(e: MappingError) -> Self {
        NodeError::processing(e.message).with_code(e.code)
    }
}

/// The calibration a mapping comes from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct MappingReference {
    pub id: String,
    pub version: u32,
    /// Of the stored resource (`sha256:…`); empty for one never saved.
    pub checksum: String,
}

impl fmt::Display for MappingReference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}@{}", self.id, self.version)
    }
}

/// What is known about a mapping besides its formula.
#[derive(Clone, Debug, PartialEq)]
pub struct MappingInfo {
    /// The frame of the positions it takes.
    pub from: String,
    /// The frame of the positions it gives.
    pub to: String,
    pub class: MappingClass,
    /// The length of one unit of `to` in metres, when `to` is a physical
    /// plane. Absent: the mapping gives no physical coordinates.
    pub metres_per_unit: Option<f64>,
    /// The unit `to` is written in (`mm`); names a unit of a length type.
    pub unit: String,
    /// The region of `from` the mapping is valid for, a simple polygon.
    /// Absent: no limit is known or the mapping is exact everywhere.
    pub domain: Option<Arc<[[f64; 2]]>>,
    /// The size of the images it was made for.
    pub image_size: Option<[u32; 2]>,
    pub reference: Option<MappingReference>,
    /// A short name of the model (`homography`, `camera + plane`).
    pub model: String,
}

impl MappingInfo {
    pub fn new(from: impl Into<String>, to: impl Into<String>, class: MappingClass) -> Self {
        Self {
            from: from.into(),
            to: to.into(),
            class,
            metres_per_unit: None,
            unit: String::new(),
            domain: None,
            image_size: None,
            reference: None,
            model: class.as_str().into(),
        }
    }

    /// Whether `p` (in `from`) is in the region the mapping is valid for.
    /// The boundary counts as inside, within 1e-9 of the region's size.
    pub fn contains(&self, p: [f64; 2]) -> bool {
        match &self.domain {
            None => p[0].is_finite() && p[1].is_finite(),
            Some(polygon) => in_polygon(polygon, p),
        }
    }
}

/// Whether `p` lies in a simple polygon or on its boundary.
pub fn in_polygon(polygon: &[[f64; 2]], p: [f64; 2]) -> bool {
    if polygon.len() < 3 || !p.iter().all(|v| v.is_finite()) {
        return false;
    }
    let mut size = 0.0f64;
    let mut inside = false;
    let mut previous = polygon[polygon.len() - 1];
    for &q in polygon {
        size = size.max((q[0] - previous[0]).abs() + (q[1] - previous[1]).abs());
        previous = q;
    }
    let eps = 1e-9 * size;
    for &q in polygon {
        let (dx, dy) = (q[0] - previous[0], q[1] - previous[1]);
        let length2 = dx * dx + dy * dy;
        let t = if length2 > 0.0 {
            (((p[0] - previous[0]) * dx + (p[1] - previous[1]) * dy) / length2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (ex, ey) = (p[0] - previous[0] - t * dx, p[1] - previous[1] - t * dy);
        if ex * ex + ey * ey <= eps * eps {
            return true;
        }
        if (q[1] > p[1]) != (previous[1] > p[1])
            && p[0] < (previous[0] - q[0]) * (p[1] - q[1]) / (previous[1] - q[1]) + q[0]
        {
            inside = !inside;
        }
        previous = q;
    }
    inside
}

/// A mapping of positions of one plane frame to another.
///
/// `map` and `unmap` do not look at the domain: a caller that measures uses
/// [`MappingValue::map_within`]. Both must fail rather than return a
/// position that means nothing (behind a camera, past a singularity, where
/// the inversion does not converge).
pub trait PlaneMapping: Send + Sync + fmt::Debug {
    fn info(&self) -> &MappingInfo;

    /// The position in `to` of a position in `from`.
    fn map(&self, p: [f64; 2]) -> Result<[f64; 2], MappingError>;

    /// The position in `from` of a position in `to`.
    fn unmap(&self, p: [f64; 2]) -> Result<[f64; 2], MappingError>;

    /// `[[∂x'/∂x, ∂x'/∂y], [∂y'/∂x, ∂y'/∂y]]` at `p`. The default takes
    /// central differences, good to about 1e-9 relative for a smooth
    /// mapping of pixel-sized steps.
    fn jacobian(&self, p: [f64; 2]) -> Result<[[f64; 2]; 2], MappingError> {
        let h = 1e-4 * (1.0 + p[0].abs().max(p[1].abs())).sqrt();
        let (xp, xm) = (self.map([p[0] + h, p[1]])?, self.map([p[0] - h, p[1]])?);
        let (yp, ym) = (self.map([p[0], p[1] + h])?, self.map([p[0], p[1] - h])?);
        let d = 0.5 / h;
        Ok([
            [(xp[0] - xm[0]) * d, (yp[0] - ym[0]) * d],
            [(xp[1] - xm[1]) * d, (yp[1] - ym[1]) * d],
        ])
    }

    /// The homogeneous matrix (row-major, positive denominator on the side
    /// that maps) when the mapping is one; `None` for a nonlinear one. Lets
    /// a caller map conics exactly.
    fn matrix(&self) -> Option<[f64; 9]> {
        None
    }

    /// The mapping with each independent source of its own uncertainty moved
    /// by the given number of standard deviations: for sensitivities and
    /// for Monte Carlo. What is computed from several positions of one
    /// perturbed mapping gets their correlation right. `None` when the
    /// uncertainty is not known, which is not the same as none, or the
    /// number of sources is another.
    fn perturbed(&self, deviations: &[f64]) -> Option<MappingValue> {
        let _ = deviations;
        None
    }

    /// How many independent sources [`PlaneMapping::perturbed`] takes;
    /// `None`: the uncertainty is not known.
    fn sources(&self) -> Option<usize> {
        None
    }

    /// Sources of the mapping's own uncertainty that are known to exist but
    /// whose size is not, in words: `perturbed` does not contain them, and a
    /// result computed with it has to name them.
    fn not_evaluated(&self) -> Vec<String> {
        Vec::new()
    }

    /// A text that two mappings share only if they map every position the
    /// same way, with the same domain: the key of a cache of what was
    /// derived from the mapping. `None`: results are not cached.
    fn fingerprint(&self) -> Option<String> {
        None
    }
}

/// The exact bits of numbers as text, for [`PlaneMapping::fingerprint`].
pub fn bits(values: impl IntoIterator<Item = f64>) -> String {
    let mut text = String::new();
    for v in values {
        // 0.0 and −0.0 map alike.
        text.push_str(&format!("{:x}.", (v + 0.0).to_bits()));
    }
    text
}

/// A `std.mapping` value.
#[derive(Clone, Debug)]
pub struct MappingValue(pub Arc<dyn PlaneMapping>);

impl MappingValue {
    pub fn new(mapping: impl PlaneMapping + 'static) -> Self {
        Self(Arc::new(mapping))
    }
    pub fn info(&self) -> &MappingInfo {
        self.0.info()
    }
    /// Reads a value of type [`MAPPING`].
    pub fn read(value: &Value) -> Result<&MappingValue, NodeError> {
        match value {
            Value::Custom(custom) => custom.as_any().downcast_ref::<MappingValue>(),
            _ => None,
        }
        .ok_or_else(|| NodeError::internal("not a mapping value"))
    }
    pub fn into_value(self) -> Value {
        Value::Custom(Arc::new(self))
    }
    /// The mapping a value is, or the one its type converts to wherever a
    /// mapping is asked for (a calibration). `None` for everything else and
    /// for a value whose conversion is refused. A conversion that panics is
    /// contained.
    pub fn of(value: &Value, registry: &crate::Registry) -> Option<Self> {
        if let Ok(m) = Self::read(value) {
            return Some(m.clone());
        }
        let convert = registry
            .conversion(value.value_type().id()?, &MAPPING)
            .filter(|c| c.implicit)?;
        let call = std::panic::AssertUnwindSafe(|| convert.apply(value));
        let mapped = std::panic::catch_unwind(call).ok()?.ok()?;
        Self::read(&mapped).ok().cloned()
    }
    /// Maps a position inside the domain; `outside-calibration` elsewhere.
    pub fn map_within(&self, p: [f64; 2]) -> Result<[f64; 2], MappingError> {
        if self.info().contains(p) {
            self.0.map(p)
        } else {
            Err(MappingError::outside(p, &self.info().from))
        }
    }
    /// [`MappingValue::map_within`], or [`PlaneMapping::map`] when
    /// `extrapolate` allows positions outside the domain.
    pub fn map_position(&self, p: [f64; 2], extrapolate: bool) -> Result<[f64; 2], MappingError> {
        if extrapolate {
            self.0.map(p)
        } else {
            self.map_within(p)
        }
    }
    /// Maps a polyline (a polygon when `closed`). Straight edges stay
    /// straight up to a projective mapping; under a nonlinear one every
    /// edge is subdivided until the curve lies within `tolerance` (units of
    /// `to`) of its chords. A shape that leaves the domain fails whole: the
    /// domain is checked at every vertex of the result.
    pub fn map_outline(
        &self,
        points: &[[f64; 2]],
        closed: bool,
        tolerance: f64,
        extrapolate: bool,
    ) -> Result<Vec<[f64; 2]>, MappingError> {
        let mapped = points
            .iter()
            .map(|p| self.map_position(*p, extrapolate))
            .collect::<Result<Vec<_>, _>>()?;
        if self.info().class < MappingClass::Projective || points.len() < 2 {
            return Ok(mapped);
        }
        if self.info().class == MappingClass::Projective {
            if !extrapolate {
                self.check_edges(points, closed)?;
            }
            return Ok(mapped);
        }
        let edges = if closed {
            points.len()
        } else {
            points.len() - 1
        };
        let mut out = Vec::with_capacity(points.len());
        for i in 0..edges {
            let j = (i + 1) % points.len();
            out.push(mapped[i]);
            self.subdivide(
                (points[i], mapped[i]),
                (points[j], mapped[j]),
                tolerance.max(f64::MIN_POSITIVE),
                extrapolate,
                0,
                &mut out,
            )?;
        }
        if !closed {
            out.push(mapped[points.len() - 1]);
        }
        Ok(out)
    }
    /// An edge may leave a concave domain between two vertices inside it.
    fn check_edges(&self, points: &[[f64; 2]], closed: bool) -> Result<(), MappingError> {
        if self.info().domain.is_none() {
            return Ok(());
        }
        let edges = if closed {
            points.len()
        } else {
            points.len() - 1
        };
        for i in 0..edges {
            let (a, b) = (points[i], points[(i + 1) % points.len()]);
            for k in 1..8 {
                let t = f64::from(k) / 8.0;
                let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                if !self.info().contains(p) {
                    return Err(MappingError::outside(p, &self.info().from));
                }
            }
        }
        Ok(())
    }
    fn subdivide(
        &self,
        a: ([f64; 2], [f64; 2]),
        b: ([f64; 2], [f64; 2]),
        tolerance: f64,
        extrapolate: bool,
        depth: u32,
        out: &mut Vec<[f64; 2]>,
    ) -> Result<(), MappingError> {
        let at = |t: f64| {
            [
                a.0[0] + (b.0[0] - a.0[0]) * t,
                a.0[1] + (b.0[1] - a.0[1]) * t,
            ]
        };
        // Three inner positions: an inflection at the middle hides from one.
        let mut far = 0.0f64;
        let mut middle = (at(0.5), [0.0; 2]);
        for t in [0.25, 0.5, 0.75] {
            let q = self.map_position(at(t), extrapolate)?;
            if t == 0.5 {
                middle.1 = q;
            }
            far = far.max(chord_distance(q, a.1, b.1));
        }
        // 2¹⁴ pieces of one edge is far below any pixel-sized structure.
        if far <= tolerance || depth >= 14 {
            return Ok(());
        }
        self.subdivide(a, middle, tolerance, extrapolate, depth + 1, out)?;
        out.push(middle.1);
        self.subdivide(middle, b, tolerance, extrapolate, depth + 1, out)
    }
    /// The mapping read backwards. It has no physical unit and no domain of
    /// its own; a position whose image lies outside the original's domain
    /// fails.
    pub fn inverse(&self) -> MappingValue {
        MappingValue::new(Inverse::new(Arc::clone(&self.0)))
    }
    /// `self`, then `next`. `frame-mismatch` unless `next` starts where
    /// `self` ends.
    pub fn then(&self, next: &MappingValue) -> Result<MappingValue, NodeError> {
        Ok(MappingValue::new(Composed::new(
            Arc::clone(&self.0),
            Arc::clone(&next.0),
        )?))
    }
}

impl CustomValue for MappingValue {
    fn value_type(&self) -> Type {
        MAPPING.into()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn display(&self) -> String {
        let info = self.info();
        let mut text = format!("{} → {} ({})", info.from, info.to, info.model);
        if let Some(reference) = &info.reference {
            text.push_str(&format!(", calibration {reference}"));
        }
        text
    }
    fn inspect(&self) -> Vec<(String, Value)> {
        let info = self.info();
        let mut parts = vec![
            ("from".to_owned(), Value::from(info.from.as_str())),
            ("to".to_owned(), Value::from(info.to.as_str())),
            ("class".to_owned(), Value::from(info.class.as_str())),
            ("model".to_owned(), Value::from(info.model.as_str())),
            (
                "unit".to_owned(),
                Value::from(if info.metres_per_unit.is_some() {
                    info.unit.as_str()
                } else {
                    "none: not physical"
                }),
            ),
            (
                "limited to a region".to_owned(),
                Value::Bool(info.domain.is_some()),
            ),
        ];
        if let Some(reference) = &info.reference {
            parts.push(("calibration".to_owned(), Value::from(reference.to_string())));
        }
        parts
    }
}

fn chord_distance(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length2 = dx * dx + dy * dy;
    let t = if length2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

/// The domain and the numbers of a mapping as a fingerprint.
fn fingerprint(info: &MappingInfo, kind: &str, numbers: &[f64]) -> String {
    let domain = info.domain.as_deref().unwrap_or_default();
    format!(
        "{kind}:{}>{}:{}|{}",
        info.from,
        info.to,
        bits(numbers.iter().copied()),
        bits(domain.iter().flatten().copied())
    )
}

/// The product `a · b` of two 3 × 3 matrices.
pub fn multiply3(a: &[f64; 9], b: &[f64; 9]) -> [f64; 9] {
    let mut m = [0.0; 9];
    for (i, slot) in m.iter_mut().enumerate() {
        let (r, c) = (i / 3, i % 3);
        *slot = (0..3).map(|k| a[r * 3 + k] * b[k * 3 + c]).sum();
    }
    m
}

/// An ellipse: centre, semi-axes `a` ≥ `b` and the angle of `a` from the x
/// axis towards the y axis, radians in (−π/2, π/2].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Conic {
    pub center: [f64; 2],
    pub a: f64,
    pub b: f64,
    pub angle: f64,
}

impl Conic {
    /// The position at parameter `t` (radians).
    pub fn at(&self, t: f64) -> [f64; 2] {
        let (s, c) = self.angle.sin_cos();
        let (u, v) = (self.a * t.cos(), self.b * t.sin());
        [
            self.center[0] + u * c - v * s,
            self.center[1] + u * s + v * c,
        ]
    }

    /// The exact image under a homogeneous matrix. The image of the centre
    /// is not the centre of the image unless the matrix is affine.
    /// `mapping-behind-camera` when the ellipse reaches the horizon (its
    /// image is then no ellipse).
    pub fn mapped(&self, h: &[f64; 9]) -> Result<Conic, MappingError> {
        let at = project(h, self.center)?;
        // Towards the image of the centre, so that large coordinates do
        // not cancel; then the unit circle to the ellipse.
        let shift = [1.0, 0.0, -at[0], 0.0, 1.0, -at[1], 0.0, 0.0, 1.0];
        let (s, c) = self.angle.sin_cos();
        let shape = [
            self.a * c,
            -self.b * s,
            self.center[0],
            self.a * s,
            self.b * c,
            self.center[1],
            0.0,
            0.0,
            1.0,
        ];
        let g = multiply3(&multiply3(&shift, h), &shape);
        let k = g[8] * g[8] - g[6] * g[6] - g[7] * g[7];
        if !(g[8] > 0.0 && k > 1e-12 * g[8] * g[8]) {
            return Err(MappingError::new(
                "mapping-behind-camera",
                "the ellipse reaches the horizon of the projection: its image is no ellipse",
            ));
        }
        // The dual conic G · diag(1, 1, −1) · Gᵀ, over −its last element:
        // [S − ccᵀ, −c; −cᵀ, −1] for centre c and shape S.
        let dual = |i: usize, j: usize| {
            (g[3 * i] * g[3 * j] + g[3 * i + 1] * g[3 * j + 1] - g[3 * i + 2] * g[3 * j + 2]) / k
        };
        let center = [-dual(0, 2), -dual(1, 2)];
        let sxx = dual(0, 0) + center[0] * center[0];
        let sxy = dual(0, 1) + center[0] * center[1];
        let syy = dual(1, 1) + center[1] * center[1];
        let mean = (sxx + syy) / 2.0;
        let spread = ((sxx - syy) / 2.0).hypot(sxy);
        let mut angle = 0.5 * (2.0 * sxy).atan2(sxx - syy);
        if spread <= 1e-12 * mean {
            angle = 0.0;
        }
        let result = Conic {
            center: [center[0] + at[0], center[1] + at[1]],
            a: (mean + spread).max(0.0).sqrt(),
            b: (mean - spread).max(0.0).sqrt(),
            angle,
        };
        if [result.center[0], result.center[1], result.a, result.b]
            .iter()
            .all(|v| v.is_finite())
        {
            Ok(result)
        } else {
            Err(MappingError::non_finite())
        }
    }
}

/// A homogeneous 3 × 3 matrix as a mapping.
#[derive(Clone, Debug)]
pub struct MatrixMapping {
    info: MappingInfo,
    /// Row-major.
    h: [f64; 9],
    inverse: [f64; 9],
}

impl MatrixMapping {
    /// `info.class` is set from the matrix when the matrix is simpler than
    /// it says. `mapping-singular` when it has no inverse.
    pub fn new(mut info: MappingInfo, h: [f64; 9]) -> Result<Self, MappingError> {
        if !h.iter().all(|v| v.is_finite()) {
            return Err(MappingError::non_finite());
        }
        let inverse = invert3(&h)
            .ok_or_else(|| MappingError::new("mapping-singular", "the transform has no inverse"))?;
        info.class = info.class.min(class_of(&h));
        Ok(Self { info, h, inverse })
    }
}

/// The simplest class a matrix belongs to, within rounding.
pub fn class_of(h: &[f64; 9]) -> MappingClass {
    let w = h[8];
    let linear = h[0].abs().max(h[1].abs()).max(h[3].abs()).max(h[4].abs());
    if w == 0.0 || (h[6].abs() + h[7].abs()) > 1e-14 * w.abs() {
        return MappingClass::Projective;
    }
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-12 * linear;
    if !(close(h[0], h[4]) && close(h[1], -h[3])) {
        return MappingClass::Affine;
    }
    let scale = (h[0] / w).hypot(h[3] / w);
    if (scale - 1.0).abs() > 1e-12 {
        MappingClass::Similarity
    } else if !close(h[1], 0.0) || h[0] / w < 0.0 {
        MappingClass::Rigid
    } else {
        MappingClass::Translation
    }
}

/// The inverse of a 3 × 3 matrix, `None` when it is singular within
/// rounding of its rows' and columns' scales.
pub fn invert3(h: &[f64; 9]) -> Option<[f64; 9]> {
    let c = [
        h[4] * h[8] - h[5] * h[7],
        h[2] * h[7] - h[1] * h[8],
        h[1] * h[5] - h[2] * h[4],
        h[5] * h[6] - h[3] * h[8],
        h[0] * h[8] - h[2] * h[6],
        h[2] * h[3] - h[0] * h[5],
        h[3] * h[7] - h[4] * h[6],
        h[1] * h[6] - h[0] * h[7],
        h[0] * h[4] - h[1] * h[3],
    ];
    let det = h[0] * c[0] + h[1] * c[3] + h[2] * c[6];
    // Against the size the terms of the determinant have.
    let size = (h[0] * c[0]).abs() + (h[1] * c[3]).abs() + (h[2] * c[6]).abs();
    let terms = (h[0] * h[4] * h[8])
        .abs()
        .max((h[0] * h[5] * h[7]).abs())
        .max((h[1] * h[3] * h[8]).abs())
        .max((h[1] * h[5] * h[6]).abs())
        .max((h[2] * h[3] * h[7]).abs())
        .max((h[2] * h[4] * h[6]).abs())
        .max(size);
    if !det.is_finite() || det.abs() <= 1e-13 * terms {
        return None;
    }
    Some(c.map(|v| v / det))
}

/// `h` applied to a position; fails where its denominator is not positive.
fn project(h: &[f64; 9], p: [f64; 2]) -> Result<[f64; 2], MappingError> {
    let w = h[6] * p[0] + h[7] * p[1] + h[8];
    let scale = (h[6] * p[0]).abs() + (h[7] * p[1]).abs() + h[8].abs();
    if w <= 1e-12 * scale {
        return Err(MappingError::new(
            "mapping-behind-camera",
            format!(
                "({:.3}, {:.3}) lies on or beyond the horizon of the projection",
                p[0], p[1]
            ),
        ));
    }
    let q = [
        (h[0] * p[0] + h[1] * p[1] + h[2]) / w,
        (h[3] * p[0] + h[4] * p[1] + h[5]) / w,
    ];
    if q.iter().all(|v| v.is_finite()) {
        Ok(q)
    } else {
        Err(MappingError::non_finite())
    }
}

impl PlaneMapping for MatrixMapping {
    fn info(&self) -> &MappingInfo {
        &self.info
    }
    fn map(&self, p: [f64; 2]) -> Result<[f64; 2], MappingError> {
        project(&self.h, p)
    }
    fn unmap(&self, p: [f64; 2]) -> Result<[f64; 2], MappingError> {
        // The inverse's denominator is positive exactly where the forward
        // one is, when both are scaled by the same sign: check by the
        // forward map of the result.
        let h = &self.inverse;
        let w = h[6] * p[0] + h[7] * p[1] + h[8];
        if w == 0.0 {
            return Err(MappingError::new(
                "mapping-singular",
                "the position has no preimage",
            ));
        }
        let q = [
            (h[0] * p[0] + h[1] * p[1] + h[2]) / w,
            (h[3] * p[0] + h[4] * p[1] + h[5]) / w,
        ];
        project(&self.h, q)?;
        Ok(q)
    }
    fn jacobian(&self, p: [f64; 2]) -> Result<[[f64; 2]; 2], MappingError> {
        let q = project(&self.h, p)?;
        let h = &self.h;
        let w = h[6] * p[0] + h[7] * p[1] + h[8];
        Ok([
            [(h[0] - q[0] * h[6]) / w, (h[1] - q[0] * h[7]) / w],
            [(h[3] - q[1] * h[6]) / w, (h[4] - q[1] * h[7]) / w],
        ])
    }
    fn matrix(&self) -> Option<[f64; 9]> {
        Some(self.h)
    }
    fn fingerprint(&self) -> Option<String> {
        Some(fingerprint(&self.info, "matrix", &self.h))
    }
}

/// A mapping read backwards.
#[derive(Debug)]
struct Inverse {
    info: MappingInfo,
    inner: Arc<dyn PlaneMapping>,
}

impl Inverse {
    fn new(inner: Arc<dyn PlaneMapping>) -> Self {
        let i = inner.info();
        let info = MappingInfo {
            from: i.to.clone(),
            to: i.from.clone(),
            reference: i.reference.clone(),
            model: format!("inverse of {}", i.model),
            ..MappingInfo::new("", "", i.class)
        };
        Self { info, inner }
    }
}

impl PlaneMapping for Inverse {
    fn info(&self) -> &MappingInfo {
        &self.info
    }
    fn map(&self, p: [f64; 2]) -> Result<[f64; 2], MappingError> {
        let q = self.inner.unmap(p)?;
        if self.inner.info().contains(q) {
            Ok(q)
        } else {
            Err(MappingError::outside(q, &self.info.to))
        }
    }
    fn unmap(&self, p: [f64; 2]) -> Result<[f64; 2], MappingError> {
        self.inner.map(p)
    }
    fn jacobian(&self, p: [f64; 2]) -> Result<[[f64; 2]; 2], MappingError> {
        let j = self.inner.jacobian(self.inner.unmap(p)?)?;
        let det = j[0][0] * j[1][1] - j[0][1] * j[1][0];
        if det == 0.0 || !det.is_finite() {
            return Err(MappingError::new(
                "mapping-singular",
                "the mapping collapses here",
            ));
        }
        Ok([
            [j[1][1] / det, -j[0][1] / det],
            [-j[1][0] / det, j[0][0] / det],
        ])
    }
    fn matrix(&self) -> Option<[f64; 9]> {
        // The true inverse: its denominator at an image is 1 / w, positive
        // where the forward one is.
        invert3(&self.inner.matrix()?)
    }
    fn perturbed(&self, deviations: &[f64]) -> Option<MappingValue> {
        self.inner.perturbed(deviations).map(|m| m.inverse())
    }
    fn sources(&self) -> Option<usize> {
        self.inner.sources()
    }
    fn not_evaluated(&self) -> Vec<String> {
        self.inner.not_evaluated()
    }
    fn fingerprint(&self) -> Option<String> {
        Some(format!("inverse({})", self.inner.fingerprint()?))
    }
}

/// Two mappings one after the other.
#[derive(Debug)]
struct Composed {
    info: MappingInfo,
    first: Arc<dyn PlaneMapping>,
    second: Arc<dyn PlaneMapping>,
}

impl Composed {
    fn new(first: Arc<dyn PlaneMapping>, second: Arc<dyn PlaneMapping>) -> Result<Self, NodeError> {
        let (a, b) = (first.info(), second.info());
        if a.to != b.from {
            return Err(NodeError::invalid_input(format!(
                "the first mapping ends in frame `{}` but the second starts in `{}`",
                a.to, b.from
            ))
            .with_code("frame-mismatch"));
        }
        let mut info = MappingInfo::new(a.from.clone(), b.to.clone(), a.class.max(b.class));
        // The unit of the last frame: the second's, or the first's carried
        // through a rigid motion of the physical plane.
        let physical = if b.metres_per_unit.is_some() {
            Some(b)
        } else if b.class <= MappingClass::Rigid && a.metres_per_unit.is_some() {
            Some(a)
        } else {
            None
        };
        if let Some(p) = physical {
            info.metres_per_unit = p.metres_per_unit;
            info.unit = p.unit.clone();
        }
        info.domain = a.domain.clone();
        info.image_size = a.image_size;
        info.reference = a.reference.clone().or_else(|| b.reference.clone());
        info.model = format!("{}, then {}", a.model, b.model);
        Ok(Self {
            info,
            first,
            second,
        })
    }
    /// The second mapping's own domain applies to what the first gives.
    fn between(&self, q: [f64; 2]) -> Result<[f64; 2], MappingError> {
        let info = self.second.info();
        if info.contains(q) {
            Ok(q)
        } else {
            Err(MappingError::outside(q, &info.from))
        }
    }
}

impl PlaneMapping for Composed {
    fn info(&self) -> &MappingInfo {
        &self.info
    }
    fn map(&self, p: [f64; 2]) -> Result<[f64; 2], MappingError> {
        self.second.map(self.between(self.first.map(p)?)?)
    }
    fn unmap(&self, p: [f64; 2]) -> Result<[f64; 2], MappingError> {
        self.first.unmap(self.between(self.second.unmap(p)?)?)
    }
    fn jacobian(&self, p: [f64; 2]) -> Result<[[f64; 2]; 2], MappingError> {
        let a = self.first.jacobian(p)?;
        let b = self.second.jacobian(self.first.map(p)?)?;
        let mut out = [[0.0; 2]; 2];
        for (i, row) in out.iter_mut().enumerate() {
            for (j, slot) in row.iter_mut().enumerate() {
                *slot = b[i][0] * a[0][j] + b[i][1] * a[1][j];
            }
        }
        Ok(out)
    }
    fn matrix(&self) -> Option<[f64; 9]> {
        Some(multiply3(&self.second.matrix()?, &self.first.matrix()?))
    }
    fn perturbed(&self, deviations: &[f64]) -> Option<MappingValue> {
        let (n, m) = (self.first.sources()?, self.second.sources()?);
        if deviations.len() != n + m {
            return None;
        }
        self.first
            .perturbed(&deviations[..n])?
            .then(&self.second.perturbed(&deviations[n..])?)
            .ok()
    }
    fn sources(&self) -> Option<usize> {
        Some(self.first.sources()? + self.second.sources()?)
    }
    fn not_evaluated(&self) -> Vec<String> {
        let mut all = self.first.not_evaluated();
        for source in self.second.not_evaluated() {
            if !all.contains(&source) {
                all.push(source);
            }
        }
        all
    }
    fn fingerprint(&self) -> Option<String> {
        Some(format!(
            "then({},{})",
            self.first.fingerprint()?,
            self.second.fingerprint()?
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f64; 2], b: [f64; 2], eps: f64) {
        assert!(
            (a[0] - b[0]).abs() < eps && (a[1] - b[1]).abs() < eps,
            "{a:?} is not {b:?}"
        );
    }

    fn matrix(from: &str, to: &str, h: [f64; 9]) -> MappingValue {
        let info = MappingInfo::new(from, to, MappingClass::Projective);
        MappingValue::new(MatrixMapping::new(info, h).unwrap())
    }

    /// Bends x by a cubic: invertible on the whole line.
    #[derive(Debug)]
    struct Cubic(MappingInfo);
    impl PlaneMapping for Cubic {
        fn info(&self) -> &MappingInfo {
            &self.0
        }
        fn map(&self, p: [f64; 2]) -> Result<[f64; 2], MappingError> {
            Ok([p[0] + 0.01 * p[0].powi(3), 2.0 * p[1]])
        }
        fn unmap(&self, p: [f64; 2]) -> Result<[f64; 2], MappingError> {
            let mut x = p[0];
            for _ in 0..50 {
                x -= (x + 0.01 * x.powi(3) - p[0]) / (1.0 + 0.03 * x * x);
            }
            Ok([x, p[1] / 2.0])
        }
    }

    #[test]
    fn the_class_of_a_matrix_is_the_simplest_it_has() {
        let s = 0.6;
        let c = 0.8;
        for (h, class) in [
            (
                [1., 0., 5., 0., 1., 2., 0., 0., 1.],
                MappingClass::Translation,
            ),
            ([c, -s, 5., s, c, 2., 0., 0., 1.], MappingClass::Rigid),
            (
                [2. * c, -2. * s, 0., 2. * s, 2. * c, 0., 0., 0., 1.],
                MappingClass::Similarity,
            ),
            // A mirror is not a similarity here: it reverses angles.
            ([1., 0., 0., 0., -1., 0., 0., 0., 1.], MappingClass::Affine),
            ([2., 0., 0., 0., 3., 0., 0., 0., 1.], MappingClass::Affine),
            (
                [1., 0., 0., 0., 1., 0., 1e-3, 0., 1.],
                MappingClass::Projective,
            ),
        ] {
            assert_eq!(class_of(&h), class, "{h:?}");
        }
    }

    #[test]
    fn a_projective_mapping_goes_there_and_back_and_has_its_exact_jacobian() {
        let m = matrix(
            "image",
            "plane",
            [1.1, 0.2, 3., -0.1, 0.9, 4., 1e-3, 2e-3, 1.],
        );
        let p = [120.0, 80.0];
        let q = m.0.map(p).unwrap();
        close(m.0.unmap(q).unwrap(), p, 1e-10);
        // Against differences of the map itself.
        let j = m.0.jacobian(p).unwrap();
        let h = 1e-5;
        let dx = m.0.map([p[0] + h, p[1]]).unwrap();
        assert!((j[0][0] - (dx[0] - q[0]) / h).abs() < 1e-6);
        assert!((j[1][0] - (dx[1] - q[1]) / h).abs() < 1e-6);
        // The inverse's Jacobian is the inverse matrix.
        let k = m.inverse().0.jacobian(q).unwrap();
        assert!((k[0][0] * j[0][0] + k[0][1] * j[1][0] - 1.0).abs() < 1e-12);
    }

    #[test]
    fn positions_beyond_the_horizon_are_refused_not_mirrored() {
        // w = 1 − x / 100.
        let m = matrix("image", "plane", [1., 0., 0., 0., 1., 0., -0.01, 0., 1.]);
        assert!(m.0.map([99.0, 0.0]).is_ok());
        for x in [100.0, 150.0] {
            assert_eq!(m.0.map([x, 0.0]).unwrap_err().code, "mapping-behind-camera");
        }
        // x' = x / (1 − x / 100) reaches every x' > −100 from the visible
        // side; x' = −200 has only the mirrored preimage x = 200.
        assert_eq!(
            m.0.unmap([-200.0, 0.0]).unwrap_err().code,
            "mapping-behind-camera"
        );
        let singular = MatrixMapping::new(
            MappingInfo::new("a", "b", MappingClass::Projective),
            [1., 2., 3., 2., 4., 6., 0., 0., 1.],
        );
        assert_eq!(singular.unwrap_err().code, "mapping-singular");
    }

    #[test]
    fn the_domain_stops_measurements_in_both_directions() {
        let mut info = MappingInfo::new("image", "plane", MappingClass::Affine);
        info.domain = Some(Arc::from([[0., 0.], [10., 0.], [10., 10.], [0., 10.]]));
        info.metres_per_unit = Some(1e-3);
        info.unit = "mm".into();
        let m = MappingValue::new(
            MatrixMapping::new(info, [2., 0., 0., 0., 2., 0., 0., 0., 1.]).unwrap(),
        );
        close(m.map_within([10.0, 5.0]).unwrap(), [20.0, 10.0], 1e-12);
        assert_eq!(
            m.map_within([10.1, 5.0]).unwrap_err().code,
            "outside-calibration"
        );
        let back = m.inverse();
        close(back.0.map([4.0, 4.0]).unwrap(), [2.0, 2.0], 1e-12);
        assert_eq!(
            back.0.map([30.0, 4.0]).unwrap_err().code,
            "outside-calibration"
        );
        assert!(back.info().metres_per_unit.is_none());
    }

    #[test]
    fn a_composition_keeps_the_unit_only_where_it_still_holds() {
        let mut info = MappingInfo::new("image", "plane", MappingClass::Similarity);
        info.metres_per_unit = Some(1e-3);
        info.unit = "mm".into();
        let scale = [0.1, 0., 0., 0., 0.1, 0., 0., 0., 1.];
        let physical = MappingValue::new(MatrixMapping::new(info, scale).unwrap());
        let turn = matrix("plane", "part", [0., -1., 5., 1., 0., 0., 0., 0., 1.]);
        let both = physical.then(&turn).unwrap();
        close(both.0.map([100.0, 0.0]).unwrap(), [5.0, 10.0], 1e-12);
        close(both.0.unmap([5.0, 10.0]).unwrap(), [100.0, 0.0], 1e-10);
        assert_eq!(both.info().unit, "mm");
        let stretch = matrix("plane", "odd", [2., 0., 0., 0., 1., 0., 0., 0., 1.]);
        assert!(
            physical
                .then(&stretch)
                .unwrap()
                .info()
                .metres_per_unit
                .is_none()
        );
        assert_eq!(
            physical.then(&physical).unwrap_err().code.as_deref(),
            Some("frame-mismatch")
        );
    }

    #[test]
    fn the_image_of_an_ellipse_passes_through_the_images_of_its_points() {
        let h = [1.1, 0.2, 3000., -0.1, 0.9, 4000., 1e-3, 2e-3, 1.];
        let e = Conic {
            center: [50.0, 40.0],
            a: 12.0,
            b: 5.0,
            angle: 0.4,
        };
        let image = e.mapped(&h).unwrap();
        let (s, c) = image.angle.sin_cos();
        for i in 0..12 {
            let q = project(&h, e.at(f64::from(i) * 0.5)).unwrap();
            let (dx, dy) = (q[0] - image.center[0], q[1] - image.center[1]);
            let u = (dx * c + dy * s) / image.a;
            let v = (-dx * s + dy * c) / image.b;
            assert!((u * u + v * v - 1.0).abs() < 1e-9, "{u} {v}");
        }
        // Under perspective the centre moves: the known bias of circle
        // centres.
        let naive = project(&h, e.center).unwrap();
        assert!((naive[0] - image.center[0]).hypot(naive[1] - image.center[1]) > 1e-3);
        let horizon = [1., 0., 0., 0., 1., 0., -0.0175, 0., 1.];
        assert_eq!(
            e.mapped(&horizon).unwrap_err().code,
            "mapping-behind-camera"
        );
    }

    #[test]
    fn outlines_are_subdivided_to_the_tolerance_and_no_further() {
        let cubic = MappingValue::new(Cubic(MappingInfo::new("a", "b", MappingClass::Nonlinear)));
        let line = [[-5.0, -5.0], [5.0, 5.0]];
        let coarse = cubic.map_outline(&line, false, 0.1, false).unwrap();
        let fine = cubic.map_outline(&line, false, 0.001, false).unwrap();
        assert!(coarse.len() < fine.len() && fine.len() < 200);
        // Between consecutive vertices the curve stays within tolerance.
        for pair in fine.windows(2) {
            let (a, b) = (
                cubic.0.unmap(pair[0]).unwrap(),
                cubic.0.unmap(pair[1]).unwrap(),
            );
            let q = cubic
                .0
                .map([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0])
                .unwrap();
            assert!(chord_distance(q, pair[0], pair[1]) < 0.001);
        }
        let straight = matrix("a", "b", [1., 0., 0., 0., 1., 0., 1e-3, 0., 1.]);
        assert_eq!(
            straight
                .map_outline(&line, false, 0.1, false)
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn an_extension_can_add_a_nonlinear_model() {
        let cubic = MappingValue::new(Cubic(MappingInfo::new(
            "image",
            "bent",
            MappingClass::Nonlinear,
        )));
        let j = cubic.0.jacobian([3.0, 1.0]).unwrap();
        assert!((j[0][0] - 1.27).abs() < 1e-7 && (j[1][1] - 2.0).abs() < 1e-7);
        let shift = matrix("bent", "end", [1., 0., 1., 0., 1., 0., 0., 0., 1.]);
        let both = cubic.then(&shift).unwrap();
        assert_eq!(both.info().class, MappingClass::Nonlinear);
        close(
            both.0.unmap(both.0.map([2.5, -3.0]).unwrap()).unwrap(),
            [2.5, -3.0],
            1e-10,
        );
        let value = both.into_value();
        assert_eq!(MappingValue::read(&value).unwrap().info().to, "end");
        assert!(MappingValue::read(&Value::Float(1.0)).is_err());
    }
}
