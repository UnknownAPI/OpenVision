//! Robust fitting of lines, circles and ellipses to points.
//!
//! Methods:
//! - `least_squares`: weighted; lines by total least squares
//!   (perpendicular distances), circles algebraically (Kåsa) then
//!   geometrically (Gauss–Newton on the distances), ellipses by the
//!   numerically stable direct fit of Halíř and Flusser (algebraic).
//! - `ransac`: seeded random minimal samples (2, 3, 5 points), the model
//!   with most points within Inlier Distance (fewest squared residuals on
//!   ties), refitted by least squares on its inliers, inliers recounted.
//! - `huber`: least squares reweighted (Huber, scale Inlier Distance) until
//!   it settles.
//!
//! Residuals are signed geometric distances: from the line (left of its
//! direction positive), from the circle and from the ellipse (outside
//! positive). A fit is never reported for too few points, degenerate
//! points (collinear for a circle, a conic that is no ellipse) or too few
//! inliers: the geometry is then absent and Status says why.

// Small dense matrices (3 × 3) read best with indices.
#![allow(clippy::needless_range_loop)]

use std::f64::consts::{FRAC_PI_2, PI};

use ov_core::mapping::Conic;
use ov_core::{
    EnumVariant, ExecContext, FieldDefinition, FieldId, Gesture, HandleRole, InputDefinition,
    Literal, NodeDefinition, NodeError, NodeTypeId, OutputDefinition, Overlay, OverlayDefinition,
    PortId, Registrar, RegistryError, Shape, Type, TypeDefinition, TypeId, Value, VariantId,
    core_types, stateless,
};

use crate::geometry::{CIRCLE, LINE, POINT, VECTOR};
use crate::pattern::{f, field, number, optional, text};
use crate::quantities::{ANGLE, degrees_value};

pub const ELLIPSE: TypeId = TypeId::from_static("std.ellipse");
pub const METHOD: TypeId = TypeId::from_static("std.fit_method");
pub const STATUS: TypeId = TypeId::from_static("std.fit_status");

const CATEGORY: &str = "Fitting";
/// Most points a fit accepts.
const MAX_POINTS: usize = 1_000_000;

// ----------------------------------------------------------------- models

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Line,
    Circle,
    Ellipse,
}

impl Kind {
    pub(crate) fn minimum(self) -> usize {
        match self {
            Kind::Line => 2,
            Kind::Circle => 3,
            Kind::Ellipse => 5,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Model {
    /// Through (x, y) with unit direction (dx, dy).
    Line {
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
    },
    Circle {
        x: f64,
        y: f64,
        r: f64,
    },
    /// Semi-axes a ≥ b > 0, `angle` of the a axis (radians).
    Ellipse {
        x: f64,
        y: f64,
        a: f64,
        b: f64,
        angle: f64,
    },
}

impl Model {
    /// The signed geometric distance of (px, py).
    pub(crate) fn residual(&self, px: f64, py: f64) -> f64 {
        match *self {
            Model::Line { x, y, dx, dy } => (px - x) * -dy + (py - y) * dx,
            Model::Circle { x, y, r } => (px - x).hypot(py - y) - r,
            Model::Ellipse { x, y, a, b, angle } => {
                let (s, c) = angle.sin_cos();
                let (u, v) = ((px - x) * c + (py - y) * s, -(px - x) * s + (py - y) * c);
                let d = ellipse_distance(a, b, u.abs(), v.abs());
                if (u / a).powi(2) + (v / b).powi(2) < 1.0 {
                    -d
                } else {
                    d
                }
            }
        }
    }
}

/// Distance from (u, v), u, v ≥ 0, to the ellipse with semi-axes a ≥ b
/// (Eberly's robust bisection).
fn ellipse_distance(a: f64, b: f64, u: f64, v: f64) -> f64 {
    if v > 0.0 {
        if u > 0.0 {
            let (z0, z1) = (u / a, v / b);
            let g = z0 * z0 + z1 * z1 - 1.0;
            if g == 0.0 {
                return 0.0;
            }
            let r0 = (a / b).powi(2);
            // Root of F(s) = (r0 z0 / (s + r0))² + (z1 / (s + 1))² − 1.
            let (n0, n1) = (r0 * z0, z1);
            let mut s0 = z1 - 1.0;
            let mut s1 = if g < 0.0 { 0.0 } else { n0.hypot(n1) - 1.0 };
            let mut s = 0.0;
            for _ in 0..200 {
                s = (s0 + s1) / 2.0;
                if s == s0 || s == s1 {
                    break;
                }
                let ratio0 = n0 / (s + r0);
                let ratio1 = n1 / (s + 1.0);
                let g = ratio0 * ratio0 + ratio1 * ratio1 - 1.0;
                if g > 0.0 {
                    s0 = s;
                } else if g < 0.0 {
                    s1 = s;
                } else {
                    break;
                }
            }
            let x = r0 * u / (s + r0);
            let y = v / (s + 1.0);
            (x - u).hypot(y - v)
        } else {
            (v - b).abs()
        }
    } else {
        let numer = a * u;
        let denom = a * a - b * b;
        if numer < denom {
            let xde = numer / denom;
            let x = a * xde;
            let y = b * (1.0 - xde * xde).max(0.0).sqrt();
            (x - u).hypot(y)
        } else {
            (u - a).abs()
        }
    }
}

/// Why a fit has no geometry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    TooFewPoints,
    Degenerate,
    TooFewInliers,
    /// A find tool's fit whose centre is too far from the expected one.
    ImplausibleCenter,
    /// A find tool's fit whose radius or axes differ too much from the
    /// expected ones.
    ImplausibleSize,
    /// A find tool's line that leaves its search band.
    OutsideSearchRegion,
    /// Too few calipers gave an inlier edge.
    InsufficientSupport,
}

impl Failure {
    pub(crate) fn id(self) -> &'static str {
        match self {
            Failure::TooFewPoints => "too_few_points",
            Failure::Degenerate => "degenerate",
            Failure::TooFewInliers => "too_few_inliers",
            Failure::ImplausibleCenter => "implausible_center",
            Failure::ImplausibleSize => "implausible_size",
            Failure::OutsideSearchRegion => "outside_search_region",
            Failure::InsufficientSupport => "insufficient_support",
        }
    }
}

/// (x, y, weight)
type Pt = (f64, f64, f64);

/// `a > b`, false for NaN: `!above(…)` rejects a NaN as well.
fn above(a: f64, b: f64) -> bool {
    a > b
}

/// The weighted centroid, and the points' extent (RMS distance from it).
fn centroid(points: &[Pt]) -> (f64, f64, f64) {
    let w: f64 = points.iter().map(|p| p.2).sum();
    let (cx, cy) = points
        .iter()
        .fold((0.0, 0.0), |(x, y), p| (x + p.2 * p.0, y + p.2 * p.1));
    let (cx, cy) = (cx / w, cy / w);
    let spread = (points
        .iter()
        .map(|p| p.2 * ((p.0 - cx).powi(2) + (p.1 - cy).powi(2)))
        .sum::<f64>()
        / w)
        .sqrt();
    (cx, cy, spread)
}

/// The weighted covariance's eigen decomposition: (larger, smaller
/// eigenvalue, unit eigenvector of the larger).
fn principal(points: &[Pt], cx: f64, cy: f64) -> (f64, f64, f64, f64) {
    let w: f64 = points.iter().map(|p| p.2).sum();
    let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
    for p in points {
        let (dx, dy) = (p.0 - cx, p.1 - cy);
        sxx += p.2 * dx * dx;
        sxy += p.2 * dx * dy;
        syy += p.2 * dy * dy;
    }
    let (sxx, sxy, syy) = (sxx / w, sxy / w, syy / w);
    let mean = (sxx + syy) / 2.0;
    let root = (((sxx - syy) / 2.0).powi(2) + sxy * sxy).sqrt();
    let angle = 0.5 * (2.0 * sxy).atan2(sxx - syy);
    (mean + root, mean - root, angle.cos(), angle.sin())
}

fn fit_line(points: &[Pt]) -> Result<Model, Failure> {
    let (cx, cy, spread) = centroid(points);
    if !above(spread, 1e-12) {
        return Err(Failure::Degenerate);
    }
    let (_, _, dx, dy) = principal(points, cx, cy);
    Ok(Model::Line {
        x: cx,
        y: cy,
        dx,
        dy,
    })
}

fn fit_circle(points: &[Pt]) -> Result<Model, Failure> {
    let (cx, cy, spread) = centroid(points);
    let (big, small, _, _) = principal(points, cx, cy);
    if !above(spread, 1e-12) || small <= 1e-12 * big {
        return Err(Failure::Degenerate);
    }
    // Kåsa on centred, scaled coordinates: x² + y² + D x + E y + F = 0.
    let k = 1.0 / spread;
    let mut ata = [[0.0f64; 3]; 3];
    let mut atb = [0.0f64; 3];
    for p in points {
        let (x, y) = ((p.0 - cx) * k, (p.1 - cy) * k);
        let row = [x, y, 1.0];
        let rhs = -(x * x + y * y);
        for i in 0..3 {
            for j in 0..3 {
                ata[i][j] += p.2 * row[i] * row[j];
            }
            atb[i] += p.2 * row[i] * rhs;
        }
    }
    let [d, e, ff] = solve3(&ata, &atb).ok_or(Failure::Degenerate)?;
    let (mut x, mut y) = (-d / 2.0, -e / 2.0);
    let r2 = x * x + y * y - ff;
    if !above(r2, 0.0) {
        return Err(Failure::Degenerate);
    }
    let mut r = r2.sqrt();
    // Geometric refinement (Gauss–Newton on the distances).
    for _ in 0..50 {
        let mut jtj = [[0.0f64; 3]; 3];
        let mut jtr = [0.0f64; 3];
        for p in points {
            let (px, py) = ((p.0 - cx) * k, (p.1 - cy) * k);
            let d = (px - x).hypot(py - y);
            if d < 1e-12 {
                continue;
            }
            let res = d - r;
            let j = [-(px - x) / d, -(py - y) / d, -1.0];
            for a in 0..3 {
                for b in 0..3 {
                    jtj[a][b] += p.2 * j[a] * j[b];
                }
                jtr[a] -= p.2 * j[a] * res;
            }
        }
        let Some(step) = solve3(&jtj, &jtr) else {
            break;
        };
        x += step[0];
        y += step[1];
        r += step[2];
        if step.iter().map(|s| s.abs()).fold(0.0, f64::max) < 1e-12 {
            break;
        }
    }
    let r = r.abs() / k;
    if !(r.is_finite() && r < 1e6 * spread) {
        return Err(Failure::Degenerate);
    }
    Ok(Model::Circle {
        x: cx + x / k,
        y: cy + y / k,
        r,
    })
}

fn fit_ellipse(points: &[Pt]) -> Result<Model, Failure> {
    let (cx, cy, spread) = centroid(points);
    if !above(spread, 1e-12) {
        return Err(Failure::Degenerate);
    }
    let k = 1.0 / spread;
    // Halíř–Flusser: D1 = [x², xy, y²], D2 = [x, y, 1].
    let (mut s1, mut s2, mut s3) = ([[0.0f64; 3]; 3], [[0.0f64; 3]; 3], [[0.0f64; 3]; 3]);
    for p in points {
        let (x, y) = ((p.0 - cx) * k, (p.1 - cy) * k);
        let d1 = [x * x, x * y, y * y];
        let d2 = [x, y, 1.0];
        for i in 0..3 {
            for j in 0..3 {
                s1[i][j] += p.2 * d1[i] * d1[j];
                s2[i][j] += p.2 * d1[i] * d2[j];
                s3[i][j] += p.2 * d2[i] * d2[j];
            }
        }
    }
    let s3inv = invert3(&s3).ok_or(Failure::Degenerate)?;
    // T = −S3⁻¹ S2ᵀ
    let mut t = [[0.0f64; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            t[i][j] = -(0..3).map(|m| s3inv[i][m] * s2[j][m]).sum::<f64>();
        }
    }
    // M = S1 + S2 T, then C1⁻¹ M.
    let mut m = s1;
    for i in 0..3 {
        for j in 0..3 {
            m[i][j] += (0..3).map(|q| s2[i][q] * t[q][j]).sum::<f64>();
        }
    }
    let m = [
        [m[2][0] / 2.0, m[2][1] / 2.0, m[2][2] / 2.0],
        [-m[1][0], -m[1][1], -m[1][2]],
        [m[0][0] / 2.0, m[0][1] / 2.0, m[0][2] / 2.0],
    ];
    let mut best: Option<[f64; 3]> = None;
    for lambda in real_eigenvalues(&m) {
        let Some(v) = eigenvector(&m, lambda) else {
            continue;
        };
        if 4.0 * v[0] * v[2] - v[1] * v[1] > 0.0 {
            best = Some(v);
            break;
        }
    }
    let a1 = best.ok_or(Failure::Degenerate)?;
    let a2: Vec<f64> = (0..3)
        .map(|i| (0..3).map(|j| t[i][j] * a1[j]).sum())
        .collect();
    let (a, b, c, d, e, ff) = (a1[0], a1[1], a1[2], a2[0], a2[1], a2[2]);
    // Centre, then axes, in the scaled frame.
    let det = 4.0 * a * c - b * b;
    if !above(det.abs(), 1e-15) {
        return Err(Failure::Degenerate);
    }
    let x0 = (b * e - 2.0 * c * d) / det;
    let y0 = (b * d - 2.0 * a * e) / det;
    let f0 = a * x0 * x0 + b * x0 * y0 + c * y0 * y0 + d * x0 + e * y0 + ff;
    let mean = (a + c) / 2.0;
    let root = (((a - c) / 2.0).powi(2) + (b / 2.0).powi(2)).sqrt();
    let (l1, l2) = (mean + root, mean - root);
    let angle1 = 0.5 * b.atan2(a - c);
    // Semi-axis along the eigenvector of λ: sqrt(−f0 / λ).
    let (ra, rb) = (-f0 / l1, -f0 / l2);
    if !(ra > 0.0 && rb > 0.0) {
        return Err(Failure::Degenerate);
    }
    let (ra, rb) = (ra.sqrt() / k, rb.sqrt() / k);
    // λ1's eigenvector is at angle1; the major axis has the smaller λ.
    let (major, minor, angle) = if ra >= rb {
        (ra, rb, angle1)
    } else {
        (rb, ra, angle1 + PI / 2.0)
    };
    if !(major.is_finite() && major < 1e6 * spread) {
        return Err(Failure::Degenerate);
    }
    let angle = (angle + PI / 2.0).rem_euclid(PI) - PI / 2.0;
    Ok(Model::Ellipse {
        x: cx + x0 / k,
        y: cy + y0 / k,
        a: major,
        b: minor,
        angle,
    })
}

fn det3(m: &[[f64; 3]; 3]) -> f64 {
    m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
}

fn invert3(m: &[[f64; 3]; 3]) -> Option<[[f64; 3]; 3]> {
    let det = det3(m);
    let scale = m.iter().flatten().map(|v| v.abs()).fold(0.0, f64::max);
    if !above(det.abs(), 1e-14 * scale.powi(3)) {
        return None;
    }
    let mut inv = [[0.0f64; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            let (r0, r1) = ((j + 1) % 3, (j + 2) % 3);
            let (c0, c1) = ((i + 1) % 3, (i + 2) % 3);
            inv[i][j] = (m[r0][c0] * m[r1][c1] - m[r0][c1] * m[r1][c0]) / det;
        }
    }
    Some(inv)
}

fn solve3(a: &[[f64; 3]; 3], b: &[f64; 3]) -> Option<[f64; 3]> {
    let inv = invert3(a)?;
    let mut x = [0.0f64; 3];
    for i in 0..3 {
        x[i] = (0..3).map(|j| inv[i][j] * b[j]).sum();
    }
    Some(x)
}

/// The real roots of the characteristic polynomial of a 3 × 3 matrix.
fn real_eigenvalues(m: &[[f64; 3]; 3]) -> Vec<f64> {
    let tr = m[0][0] + m[1][1] + m[2][2];
    let c1 = m[0][0] * m[1][1] - m[0][1] * m[1][0] + m[0][0] * m[2][2] - m[0][2] * m[2][0]
        + m[1][1] * m[2][2]
        - m[1][2] * m[2][1];
    let det = det3(m);
    // λ³ − tr λ² + c1 λ − det = 0; depressed: λ = t + tr / 3.
    let p = c1 - tr * tr / 3.0;
    let q = -2.0 * tr.powi(3) / 27.0 + tr * c1 / 3.0 - det;
    let shift = tr / 3.0;
    let disc = (q / 2.0).powi(2) + (p / 3.0).powi(3);
    if disc > 0.0 {
        let s = disc.sqrt();
        vec![(-q / 2.0 + s).cbrt() + (-q / 2.0 - s).cbrt() + shift]
    } else {
        let r = (-(p / 3.0).powi(3)).sqrt().max(f64::MIN_POSITIVE);
        let phi = (-q / (2.0 * r)).clamp(-1.0, 1.0).acos();
        let m = 2.0 * (-p / 3.0).max(0.0).sqrt();
        (0..3)
            .map(|k| m * ((phi + 2.0 * PI * f64::from(k)) / 3.0).cos() + shift)
            .collect()
    }
}

/// A null vector of m − λI: the largest cross product of two of its rows.
fn eigenvector(m: &[[f64; 3]; 3], lambda: f64) -> Option<[f64; 3]> {
    let mut r = *m;
    for (i, row) in r.iter_mut().enumerate() {
        row[i] -= lambda;
    }
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let norm = |v: [f64; 3]| v.iter().map(|x| x * x).sum::<f64>().sqrt();
    let best = [cross(r[0], r[1]), cross(r[0], r[2]), cross(r[1], r[2])]
        .into_iter()
        .max_by(|a, b| norm(*a).total_cmp(&norm(*b)))?;
    let n = norm(best);
    (n > 1e-300).then_some([best[0] / n, best[1] / n, best[2] / n])
}

pub(crate) fn least_squares(kind: Kind, points: &[Pt]) -> Result<Model, Failure> {
    if points.len() < kind.minimum() {
        return Err(Failure::TooFewPoints);
    }
    match kind {
        Kind::Line => fit_line(points),
        Kind::Circle => fit_circle(points),
        Kind::Ellipse => fit_ellipse(points),
    }
}

// ------------------------------------------------------------------ robust

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Method {
    LeastSquares,
    Ransac,
    Huber,
}

impl Method {
    pub(crate) fn read(variant: &str) -> Method {
        match variant {
            "least_squares" => Method::LeastSquares,
            "huber" => Method::Huber,
            _ => Method::Ransac,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Settings {
    pub(crate) method: Method,
    /// Largest |residual| of an inlier.
    pub(crate) distance: f64,
    pub(crate) iterations: usize,
    pub(crate) seed: u64,
    /// Fewest inliers a fit needs (at least the kind's minimum).
    pub(crate) min_inliers: usize,
}

pub(crate) struct Fit {
    pub(crate) model: Model,
    pub(crate) inlier: Vec<bool>,
    pub(crate) residuals: Vec<f64>,
}

/// SplitMix64: a small seeded generator, the same on every platform.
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

fn classify(model: &Model, points: &[Pt], distance: f64) -> (Vec<f64>, Vec<bool>) {
    let residuals: Vec<f64> = points.iter().map(|p| model.residual(p.0, p.1)).collect();
    let inlier = residuals.iter().map(|r| r.abs() <= distance).collect();
    (residuals, inlier)
}

pub(crate) fn fit(
    kind: Kind,
    points: &[Pt],
    set: &Settings,
    cancelled: &dyn Fn() -> bool,
) -> Result<Result<Fit, Failure>, NodeError> {
    let minimum = kind.minimum().max(set.min_inliers);
    if points.len() < kind.minimum() || points.len() < minimum {
        return Ok(Err(Failure::TooFewPoints));
    }
    let model = match set.method {
        Method::LeastSquares => match least_squares(kind, points) {
            Ok(m) => m,
            Err(e) => return Ok(Err(e)),
        },
        Method::Huber => {
            let mut model = match least_squares(kind, points) {
                Ok(m) => m,
                Err(e) => return Ok(Err(e)),
            };
            for _ in 0..30 {
                let weighted: Vec<Pt> = points
                    .iter()
                    .map(|p| {
                        let r = model.residual(p.0, p.1).abs();
                        let w = if r <= set.distance {
                            1.0
                        } else {
                            set.distance / r
                        };
                        (p.0, p.1, p.2 * w)
                    })
                    .collect();
                let Ok(next) = least_squares(kind, &weighted) else {
                    break;
                };
                model = next;
            }
            model
        }
        Method::Ransac => {
            let n = points.len();
            let k = kind.minimum();
            let mut rng = Rng(set.seed);
            let mut best: Option<(usize, f64, Model)> = None;
            for iteration in 0..set.iterations {
                if iteration % 64 == 0 && cancelled() {
                    return Err(NodeError::cancelled());
                }
                let mut sample: Vec<usize> = Vec::with_capacity(k);
                while sample.len() < k {
                    let i = rng.below(n);
                    if !sample.contains(&i) {
                        sample.push(i);
                    }
                }
                let chosen: Vec<Pt> = sample
                    .iter()
                    .map(|&i| (points[i].0, points[i].1, 1.0))
                    .collect();
                let Ok(candidate) = least_squares(kind, &chosen) else {
                    continue;
                };
                let (mut count, mut cost) = (0usize, 0.0);
                for p in points {
                    let r = candidate.residual(p.0, p.1).abs();
                    if r <= set.distance {
                        count += 1;
                        cost += r * r;
                    }
                }
                let better = match &best {
                    None => true,
                    Some((c, s, _)) => count > *c || (count == *c && cost < *s),
                };
                if better {
                    best = Some((count, cost, candidate));
                    if count == n {
                        break;
                    }
                }
            }
            let Some((_, _, mut model)) = best else {
                return Ok(Err(Failure::Degenerate));
            };
            // Refit on the inliers, twice.
            for _ in 0..3 {
                let (_, inlier) = classify(&model, points, set.distance);
                let kept: Vec<Pt> = points
                    .iter()
                    .zip(&inlier)
                    .filter(|(_, i)| **i)
                    .map(|(p, _)| *p)
                    .collect();
                match least_squares(kind, &kept) {
                    Ok(m) => model = m,
                    Err(_) => break,
                }
            }
            model
        }
    };
    let (residuals, inlier) = classify(&model, points, set.distance);
    let count = inlier.iter().filter(|i| **i).count();
    if count < minimum {
        return Ok(Err(Failure::TooFewInliers));
    }
    Ok(Ok(Fit {
        model,
        inlier,
        residuals,
    }))
}

// ------------------------------------------------------------------ values

pub(crate) fn point_value(x: f64, y: f64, frame: &str) -> Value {
    Value::structure(
        POINT,
        vec![
            f("x", Value::Float(x)),
            f("y", Value::Float(y)),
            f("frame", Value::String(frame.into())),
        ],
    )
}

pub(crate) fn model_value(model: &Model, frame: &str) -> Value {
    match *model {
        Model::Line { x, y, dx, dy } => Value::structure(
            LINE,
            vec![
                f("origin", point_value(x, y, frame)),
                f(
                    "direction",
                    Value::structure(
                        VECTOR,
                        vec![
                            f("x", Value::Float(dx)),
                            f("y", Value::Float(dy)),
                            f("frame", Value::String(frame.into())),
                        ],
                    ),
                ),
            ],
        ),
        Model::Circle { x, y, r } => Value::structure(
            CIRCLE,
            vec![
                f("center", point_value(x, y, frame)),
                f("radius", Value::Float(r)),
            ],
        ),
        Model::Ellipse { x, y, a, b, angle } => Value::structure(
            ELLIPSE,
            vec![
                f("center", point_value(x, y, frame)),
                f("semi_major", Value::Float(a)),
                f("semi_minor", Value::Float(b)),
                f("angle", degrees_value(angle)),
            ],
        ),
    }
}

fn status(id: &'static str) -> Value {
    Value::enumeration(STATUS, VariantId::from_static(id))
}

pub(crate) fn read_points(value: &Value) -> Result<(Vec<(f64, f64)>, String), NodeError> {
    let list = value
        .as_list()
        .ok_or_else(|| NodeError::internal("the points are not a list"))?;
    if list.len() > MAX_POINTS {
        return Err(NodeError::invalid_input(format!(
            "{} points, more than {MAX_POINTS}",
            list.len()
        ))
        .with_code("too-many-points"));
    }
    // Packed points (ADR 0039): one frame, the numbers as they are.
    if let Some(packed) = list.packed()
        && let (Some(ix), Some(iy), Some(Value::String(frame))) = (
            packed.number_index("x"),
            packed.number_index("y"),
            packed.constant("frame"),
        )
    {
        let mut out = Vec::with_capacity(packed.len());
        for i in 0..packed.len() {
            let row = packed.row(i);
            let (x, y) = (row[ix], row[iy]);
            if !(x.is_finite() && y.is_finite()) {
                return Err(NodeError::invalid_input("a point is not finite")
                    .with_code("value-out-of-range"));
            }
            out.push((x, y));
        }
        let frame = if out.is_empty() {
            crate::geometry::DEFAULT_FRAME.to_owned()
        } else {
            frame.to_string()
        };
        return Ok((out, frame));
    }
    let items = list.items();
    if items.len() > MAX_POINTS {
        return Err(NodeError::invalid_input(format!(
            "{} points, more than {MAX_POINTS}",
            items.len()
        ))
        .with_code("too-many-points"));
    }
    let mut frame: Option<String> = None;
    let mut out = Vec::with_capacity(items.len());
    for p in items {
        let name = text(field(p, "frame")?)?;
        match &frame {
            None => frame = Some(name),
            Some(f) if *f != name => {
                return Err(NodeError::invalid_input(format!(
                    "the points are in frames `{f}` and `{name}`"
                ))
                .with_code("frame-mismatch"));
            }
            Some(_) => {}
        }
        let (x, y) = (number(field(p, "x")?)?, number(field(p, "y")?)?);
        if !(x.is_finite() && y.is_finite()) {
            return Err(
                NodeError::invalid_input("a point is not finite").with_code("value-out-of-range")
            );
        }
        out.push((x, y));
    }
    Ok((
        out,
        frame.unwrap_or_else(|| crate::geometry::DEFAULT_FRAME.to_owned()),
    ))
}

pub(crate) fn read_settings(ctx: &ExecContext<'_>, kind: Kind) -> Result<Settings, NodeError> {
    let distance: f64 = ctx.input("inlier_distance")?;
    let iterations: i64 = ctx.input("max_iterations")?;
    let seed: i64 = ctx.input("seed")?;
    let min_inliers: i64 = ctx.input("min_inliers")?;
    if !(distance.is_finite() && distance > 0.0)
        || !(1..=1_000_000).contains(&iterations)
        || min_inliers < 0
    {
        return Err(NodeError::invalid_input(
            "Inlier Distance must be positive, Maximum Iterations 1 to 10⁶, Minimum Inliers \
             not negative",
        )
        .with_code("value-out-of-range"));
    }
    Ok(Settings {
        method: Method::read(ctx.input_variant("method")?),
        distance,
        iterations: iterations as usize,
        seed: seed as u64,
        min_inliers: (min_inliers as usize).max(kind.minimum()),
    })
}

/// Sets the outputs every fit has, for a fit or its failure.
pub(crate) fn set_fit_outputs(
    ctx: &mut ExecContext<'_>,
    kind: Kind,
    points: &[(f64, f64)],
    frame: &str,
    result: &Result<Fit, Failure>,
) -> Result<(), NodeError> {
    let ty: TypeId = match kind {
        Kind::Line => LINE,
        Kind::Circle => CIRCLE,
        Kind::Ellipse => ELLIPSE,
    };
    let list_points = |pick: Option<bool>, fit: Option<&Fit>| -> Result<Value, NodeError> {
        let items = points
            .iter()
            .enumerate()
            .filter(|(i, _)| match (pick, fit) {
                (Some(want), Some(fit)) => fit.inlier[*i] == want,
                (Some(true), None) => false,
                _ => true,
            })
            .flat_map(|(_, p)| [p.0, p.1])
            .collect();
        crate::geometry::packed_xy(POINT, items, frame)
    };
    let floats = |v: Vec<f64>| -> Result<Value, NodeError> { Ok(Value::floats(v)) };
    match result {
        Ok(fit) => {
            let inliers: Vec<f64> = fit
                .residuals
                .iter()
                .zip(&fit.inlier)
                .filter(|(_, i)| **i)
                .map(|(r, _)| *r)
                .collect();
            let rms = (inliers.iter().map(|r| r * r).sum::<f64>() / inliers.len() as f64).sqrt();
            let max = inliers.iter().fold(0.0f64, |m, r| m.max(r.abs()));
            ctx.set_output(kind_port(kind), Value::some(model_value(&fit.model, frame)))?;
            ctx.set_output("valid", Value::Bool(true))?;
            ctx.set_output("status", status("fitted"))?;
            ctx.set_output("inliers", list_points(Some(true), Some(fit))?)?;
            ctx.set_output("outliers", list_points(Some(false), Some(fit))?)?;
            ctx.set_output("residuals", floats(fit.residuals.clone())?)?;
            ctx.set_output("inlier_count", Value::Int(inliers.len() as i64))?;
            ctx.set_output("rms", Value::some(Value::Float(rms)))?;
            ctx.set_output("max_residual", Value::some(Value::Float(max)))
        }
        Err(failure) => {
            ctx.set_output(kind_port(kind), Value::none(ty.into()))?;
            ctx.set_output("valid", Value::Bool(false))?;
            ctx.set_output("status", status(failure.id()))?;
            ctx.set_output("inliers", list_points(Some(true), None)?)?;
            ctx.set_output("outliers", list_points(None, None)?)?;
            ctx.set_output("residuals", floats(Vec::new())?)?;
            ctx.set_output("inlier_count", Value::Int(0))?;
            ctx.set_output("rms", Value::none(core_types::FLOAT.into()))?;
            ctx.set_output("max_residual", Value::none(core_types::FLOAT.into()))
        }
    }
}

fn kind_port(kind: Kind) -> &'static str {
    match kind {
        Kind::Line => "line",
        Kind::Circle => "circle",
        Kind::Ellipse => "ellipse",
    }
}

fn fit_node(kind: Kind) -> impl Fn(&mut ExecContext<'_>) -> Result<(), NodeError> {
    move |ctx| {
        let (points, frame) = read_points(ctx.input_value("points")?)?;
        let settings = read_settings(ctx, kind)?;
        let weights: Vec<f64> = match optional(ctx.input_value("weights")?) {
            None => vec![1.0; points.len()],
            Some(list) => {
                let items = list
                    .as_list()
                    .ok_or_else(|| NodeError::internal("weights that are not a list"))?
                    .items();
                if items.len() != points.len() {
                    return Err(NodeError::invalid_input(format!(
                        "{} weights for {} points",
                        items.len(),
                        points.len()
                    ))
                    .with_code("weights-mismatch"));
                }
                let w = items.iter().map(number).collect::<Result<Vec<_>, _>>()?;
                if w.iter().any(|w| !(w.is_finite() && *w >= 0.0)) {
                    return Err(
                        NodeError::invalid_input("a weight is negative or not finite")
                            .with_code("value-out-of-range"),
                    );
                }
                w
            }
        };
        let pts: Vec<Pt> = points
            .iter()
            .zip(&weights)
            .filter(|(_, w)| **w > 0.0)
            .map(|(p, w)| (p.0, p.1, *w))
            .collect();
        let cancel = ctx.cancellation().clone();
        let result = fit(kind, &pts, &settings, &|| cancel.is_cancelled())?;
        // Residuals and inliers for every given point (weight 0 included).
        let result = result.map(|f| {
            let (residuals, inlier) = classify(
                &f.model,
                &points.iter().map(|p| (p.0, p.1, 1.0)).collect::<Vec<_>>(),
                settings.distance,
            );
            Fit {
                model: f.model,
                inlier,
                residuals,
            }
        });
        set_fit_outputs(ctx, kind, &points, &frame, &result)
    }
}

// ---------------------------------------------------------------- overlays

pub(crate) fn ellipse_points(x: f64, y: f64, a: f64, b: f64, angle: f64) -> Vec<[f64; 2]> {
    let (s, c) = angle.sin_cos();
    (0..72)
        .map(|i| {
            let t = 2.0 * PI * f64::from(i) / 72.0;
            let (u, v) = (a * t.cos(), b * t.sin());
            [x + u * c - v * s, y + u * s + v * c]
        })
        .collect()
}

fn ellipse_overlay(value: &Value) -> Result<Overlay, String> {
    let e = |r: Result<f64, NodeError>| r.map_err(|e| e.message);
    let center = field(value, "center").map_err(|e| e.message)?;
    let frame = text(field(center, "frame").map_err(|e| e.message)?).map_err(|e| e.message)?;
    let x = e(number(field(center, "x").map_err(|e| e.message)?))?;
    let y = e(number(field(center, "y").map_err(|e| e.message)?))?;
    let a = e(number(field(value, "semi_major").map_err(|e| e.message)?))?;
    let b = e(number(field(value, "semi_minor").map_err(|e| e.message)?))?;
    let angle = field(value, "angle")
        .map_err(|e| e.message)?
        .as_quantity()
        .map(|q| q.base_value())
        .ok_or("no angle")?;
    let (sin, cos) = angle.sin_cos();
    Ok(Overlay::new(frame)
        .with_shape(Shape::Polyline {
            points: ellipse_points(x, y, a, b, angle),
            closed: true,
        })
        .with_shape(Shape::Point { x, y })
        .with_handle("center", "Centre", x, y)
        .with_role(HandleRole::Move)
        .with_handle("major", "Major axis", x + a * cos, y + a * sin)
        .with_role(HandleRole::Rotate)
        .with_handle("minor", "Minor axis", x - b * sin, y + b * cos)
        .with_role(HandleRole::Resize))
}

/// The ellipse with a handle moved. The longer axis is always the major
/// one: pulling the minor axis past it exchanges them.
fn move_ellipse(value: &Value, handle: &str, x: f64, y: f64) -> Result<Value, String> {
    let part = |v: &Value, name: &str| field(v, name).cloned().map_err(|e| e.message);
    let real = |v: &Value, name: &str| number(&part(v, name)?).map_err(|e| e.message);
    let center = part(value, "center")?;
    let frame = text(&part(&center, "frame")?)
        .map_err(|e| e.message)?
        .to_string();
    let mut e = Conic {
        center: [real(&center, "x")?, real(&center, "y")?],
        a: real(value, "semi_major")?,
        b: real(value, "semi_minor")?,
        angle: part(value, "angle")?
            .as_quantity()
            .map(|q| q.base_value())
            .ok_or("no angle")?,
    };
    let (dx, dy) = (x - e.center[0], y - e.center[1]);
    match handle {
        "center" => e.center = [x, y],
        "major" => (e.a, e.angle) = (dx.hypot(dy), dy.atan2(dx)),
        "minor" => e.b = (-dx * e.angle.sin() + dy * e.angle.cos()).abs(),
        other => return Err(format!("there is no handle `{other}`")),
    }
    if e.b > e.a {
        (e.a, e.b, e.angle) = (e.b, e.a, e.angle + FRAC_PI_2);
    }
    crate::annotate::ellipse_value(&e, &frame)
}

fn check_ellipse(value: &Value) -> Result<(), String> {
    let a = number(field(value, "semi_major").map_err(|e| e.message)?).map_err(|e| e.message)?;
    let b = number(field(value, "semi_minor").map_err(|e| e.message)?).map_err(|e| e.message)?;
    if !(b > 0.0 && a >= b && a.is_finite()) {
        return Err("the semi-axes must satisfy Semi-Major ≥ Semi-Minor > 0".into());
    }
    Ok(())
}

// ------------------------------------------------------------ registration

fn def(id: &'static str, name: &str, ty: impl Into<Type>, description: &str) -> FieldDefinition {
    FieldDefinition::new(FieldId::from_static(id), name, ty).with_description(description)
}

fn input(id: &'static str, name: &str, ty: impl Into<Type>) -> InputDefinition {
    InputDefinition::new(PortId::from_static(id), name, ty)
}

fn output(id: &'static str, name: &str, ty: impl Into<Type>) -> OutputDefinition {
    OutputDefinition::new(PortId::from_static(id), name, ty)
}

fn variant(id: &'static str, name: &str, description: &str) -> EnumVariant {
    EnumVariant::new(VariantId::from_static(id), name).with_description(description)
}

/// The fit's own inputs (method, inlier distance, iterations, seed,
/// minimum inliers), shared with the find tools.
pub(crate) fn fit_inputs(definition: NodeDefinition, distance: f64) -> NodeDefinition {
    let ransac = PortId::from_static("method");
    definition
        .with_input(
            input("method", "Method", METHOD).with_default(Literal::String("ransac".into())),
        )
        .with_input(
            input("inlier_distance", "Inlier Distance", core_types::FLOAT)
                .with_default(Literal::Float(distance))
                .with_description(
                    "Largest distance of an inlier from the fit, units of the points' frame.",
                ),
        )
        .with_input(
            input("min_inliers", "Minimum Inliers", core_types::INT)
                .with_default(Literal::Int(0))
                .with_description("Fewest inliers for a valid fit (at least 2, 3 or 5)."),
        )
        .with_input(
            input("max_iterations", "Maximum Iterations", core_types::INT)
                .with_default(Literal::Int(500))
                .with_description("RANSAC samples drawn.")
                .applies_when(ransac.clone(), vec![Literal::String("ransac".into())])
                .advanced(),
        )
        .with_input(
            input("seed", "Seed", core_types::INT)
                .with_default(Literal::Int(1))
                .with_description("RANSAC's random seed: the same seed, the same fit.")
                .applies_when(ransac, vec![Literal::String("ransac".into())])
                .advanced(),
        )
}

/// The outputs every fit has, after the geometry's own.
pub(crate) fn fit_outputs(definition: NodeDefinition) -> NodeDefinition {
    definition
        .with_output(output("valid", "Valid", core_types::BOOL))
        .with_output(output("status", "Status", STATUS))
        .with_output(output("inliers", "Inliers", Type::list(POINT.into())))
        .with_output(output("outliers", "Outliers", Type::list(POINT.into())))
        .with_output(output(
            "residuals",
            "Residuals",
            Type::list(core_types::FLOAT.into()),
        ))
        .with_output(output("inlier_count", "Inlier Count", core_types::INT))
        .with_output(output(
            "rms",
            "RMS",
            Type::optional(core_types::FLOAT.into()),
        ))
        .with_output(output(
            "max_residual",
            "Maximum Residual",
            Type::optional(core_types::FLOAT.into()),
        ))
}

pub fn register(r: &mut Registrar) -> Result<(), RegistryError> {
    r.register_type(TypeDefinition::structure(
        ELLIPSE,
        "Ellipse",
        "An ellipse: its centre, semi-major and semi-minor axes and the angle of the major \
         axis.",
        vec![
            def("center", "Center", POINT, "The centre."),
            def(
                "semi_major",
                "Semi-Major",
                core_types::FLOAT,
                "Half the major axis.",
            ),
            def(
                "semi_minor",
                "Semi-Minor",
                core_types::FLOAT,
                "Half the minor axis.",
            ),
            def(
                "angle",
                "Angle",
                ANGLE,
                "Of the major axis, from the frame's x axis.",
            ),
        ],
    ));
    r.register_invariant(ELLIPSE, "Semi-Major ≥ Semi-Minor > 0.", check_ellipse);
    r.register_overlay(
        OverlayDefinition::new(ELLIPSE, ellipse_overlay)
            .with_handles(move_ellipse)
            .with_mapping(crate::annotate::map_shape)
            // Corner to corner of the box around an upright ellipse.
            .with_creation(Gesture::Drag, |frame, points| {
                let [[x0, y0], [x1, y1]] = points else {
                    return Err("an ellipse is dragged from corner to corner".into());
                };
                let (u, v) = ((x1 - x0).abs() / 2.0, (y1 - y0).abs() / 2.0);
                let conic = Conic {
                    center: [(x0 + x1) / 2.0, (y0 + y1) / 2.0],
                    a: u.max(v),
                    b: u.min(v),
                    angle: if v > u { FRAC_PI_2 } else { 0.0 },
                };
                crate::annotate::ellipse_value(&conic, frame)
            }),
    );
    r.register_type(TypeDefinition::enumeration(
        METHOD,
        "Fit Method",
        "How a geometric fit treats points that do not belong.",
        vec![
            variant(
                "least_squares",
                "Least Squares",
                "Every point, by its weight (geometric distances for lines and circles, \
                 algebraic for ellipses).",
            ),
            variant(
                "ransac",
                "RANSAC",
                "Seeded random minimal samples; the model with most inliers, refitted by \
                 least squares on them.",
            ),
            variant(
                "huber",
                "Huber",
                "Least squares, points beyond Inlier Distance down-weighted (Huber), \
                 repeated until it settles.",
            ),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        STATUS,
        "Fit Status",
        "Whether a fit gave geometry, and why not. The geometry is absent unless `fitted`.",
        vec![
            variant("fitted", "Fitted", "Valid geometry."),
            variant(
                "too_few_points",
                "Too Few Points",
                "Fewer points than the shape needs (2, 3, 5) or than Minimum Inliers.",
            ),
            variant(
                "degenerate",
                "Degenerate",
                "The points do not determine the shape (coincident; collinear for a circle; \
                 no ellipse through them).",
            ),
            variant(
                "too_few_inliers",
                "Too Few Inliers",
                "Fewer points than Minimum Inliers lie within Inlier Distance.",
            ),
            variant(
                "implausible_center",
                "Implausible Centre",
                "Find tools: the fitted centre is farther from the expected one than Maximum \
                 Centre Offset. A good fit of the points is not a plausible feature.",
            ),
            variant(
                "implausible_size",
                "Implausible Size",
                "Find tools: the fitted radius or an axis differs from the expected one by more \
                 than Maximum Size Deviation.",
            ),
            variant(
                "outside_search_region",
                "Outside Search Region",
                "Find tools: the fitted line leaves its search band (farther than Maximum \
                 Offset from the expected line at an outer caliper).",
            ),
            variant(
                "insufficient_support",
                "Insufficient Support",
                "Find tools: fewer calipers than Minimum Support (a fraction) gave an inlier edge.",
            ),
        ],
    ));
    for (kind, id, name, ty, what) in [
        (
            Kind::Line,
            "std.fit.line",
            "Fit Line",
            LINE,
            "a line, minimizing perpendicular distances (total least squares),",
        ),
        (
            Kind::Circle,
            "std.fit.circle",
            "Fit Circle",
            CIRCLE,
            "a circle, minimizing geometric distances,",
        ),
        (
            Kind::Ellipse,
            "std.fit.ellipse",
            "Fit Ellipse",
            ELLIPSE,
            "an ellipse (direct fit after Halíř and Flusser, geometric residuals),",
        ),
    ] {
        let node = NodeDefinition::new(NodeTypeId::from_static(id), name)
            .with_description(format!(
                "Fits {what} to points of one frame by least squares, RANSAC (seeded) or \
                 Huber, with optional weights. Returns the inliers (within Inlier Distance) and \
                 outliers, the signed residual of every point, and the RMS and maximum residual \
                 of the inliers. Too few or degenerate points (for a circle, points on one line) \
                 give no result, and Status says why. Codes: `frame-mismatch`, \
                 `weights-mismatch`, `too-many-points`, `value-out-of-range`."
            ))
            .with_category(CATEGORY)
            .with_input(input("points", "Points", Type::list(POINT.into())))
            .with_input(
                input(
                    "weights",
                    "Weights",
                    Type::optional(Type::list(core_types::FLOAT.into())),
                )
                .with_default(Literal::Null)
                .with_description("One non-negative weight per point; 0 leaves a point out.")
                .advanced(),
            );
        let node = fit_inputs(node, 1.0).with_output(output(
            kind_port(kind),
            name.trim_start_matches("Fit "),
            Type::optional(ty.into()),
        ));
        r.register_node(fit_outputs(node), stateless(fit_node(kind)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pts(v: &[(f64, f64)]) -> Vec<Pt> {
        v.iter().map(|p| (p.0, p.1, 1.0)).collect()
    }

    struct Noise(u64);
    impl Noise {
        fn next(&mut self) -> f64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((self.0 >> 11) as f64) / ((1u64 << 53) as f64) - 0.5
        }
    }

    fn settings(method: Method) -> Settings {
        Settings {
            method,
            distance: 0.5,
            iterations: 500,
            seed: 7,
            min_inliers: 0,
        }
    }

    fn never() -> bool {
        false
    }

    #[test]
    fn a_line_through_noisy_points_with_outliers() {
        let mut noise = Noise(3);
        let mut p: Vec<(f64, f64)> = (0..40)
            .map(|i| {
                let t = f64::from(i);
                (10.0 + t * 0.8, 20.0 + t * 0.6 + 0.1 * noise.next())
            })
            .collect();
        p.extend([(15.0, 60.0), (30.0, 5.0), (40.0, 70.0)]);
        let fit = fit(Kind::Line, &pts(&p), &settings(Method::Ransac), &never)
            .unwrap()
            .unwrap();
        let Model::Line { dx, dy, .. } = fit.model else {
            panic!()
        };
        assert!((dy.atan2(dx).to_degrees().rem_euclid(180.0) - 36.87).abs() < 0.2);
        assert_eq!(fit.inlier.iter().filter(|i| !**i).count(), 3);
        // Plain least squares is pulled by the outliers.
        let ls = fit_line(&pts(&p)).unwrap();
        let Model::Line { dx: lx, dy: ly, .. } = ls else {
            panic!()
        };
        assert!((ly.atan2(lx).to_degrees().rem_euclid(180.0) - 36.87).abs() > 0.3);
    }

    #[test]
    fn a_circle_from_an_arc_and_an_ellipse_from_points() {
        let mut noise = Noise(5);
        let arc: Vec<(f64, f64)> = (0..30)
            .map(|i| {
                let t = (20.0 + 3.0 * f64::from(i)).to_radians();
                (
                    50.3 + 30.0 * t.cos() + 0.05 * noise.next(),
                    40.7 + 30.0 * t.sin() + 0.05 * noise.next(),
                )
            })
            .collect();
        let Model::Circle { x, y, r } = fit_circle(&pts(&arc)).unwrap() else {
            panic!()
        };
        assert!(
            (x - 50.3).abs() < 0.1 && (y - 40.7).abs() < 0.1 && (r - 30.0).abs() < 0.1,
            "{x} {y} {r}"
        );
        let (s, c) = 25f64.to_radians().sin_cos();
        let ring: Vec<(f64, f64)> = (0..50)
            .map(|i| {
                let t = 2.0 * PI * f64::from(i) / 50.0;
                let (u, v) = (40.0 * t.cos(), 18.0 * t.sin());
                (100.0 + u * c - v * s, 80.0 + u * s + v * c)
            })
            .collect();
        let Model::Ellipse { x, y, a, b, angle } = fit_ellipse(&pts(&ring)).unwrap() else {
            panic!()
        };
        assert!(
            (x - 100.0).abs() < 1e-6 && (y - 80.0).abs() < 1e-6,
            "{x} {y}"
        );
        assert!(
            (a - 40.0).abs() < 1e-6 && (b - 18.0).abs() < 1e-6,
            "{a} {b}"
        );
        assert!(
            (angle.to_degrees() - 25.0).abs() < 1e-4,
            "{}",
            angle.to_degrees()
        );
        // Residuals are geometric distances: a point 2 outside the end of
        // the major axis.
        let model = Model::Ellipse {
            x: 0.0,
            y: 0.0,
            a: 40.0,
            b: 18.0,
            angle: 0.0,
        };
        assert!((model.residual(42.0, 0.0) - 2.0).abs() < 1e-9);
        assert!((model.residual(0.0, 15.0) + 3.0).abs() < 1e-9);
        // Checked by dense sampling of the ellipse: 7.35585.
        assert!((model.residual(30.0, 20.0) - 7.35585).abs() < 1e-4);
    }

    #[test]
    fn too_few_degenerate_or_unsupported_points_give_no_geometry() {
        let s = settings(Method::LeastSquares);
        assert_eq!(
            fit(Kind::Line, &pts(&[(1.0, 1.0)]), &s, &never)
                .unwrap()
                .err(),
            Some(Failure::TooFewPoints)
        );
        assert_eq!(
            fit(Kind::Line, &pts(&[(1.0, 1.0), (1.0, 1.0)]), &s, &never)
                .unwrap()
                .err(),
            Some(Failure::Degenerate)
        );
        let collinear = pts(&[(0.0, 0.0), (1.0, 1.0), (2.0, 2.0), (3.0, 3.0)]);
        assert_eq!(
            fit(Kind::Circle, &collinear, &s, &never).unwrap().err(),
            Some(Failure::Degenerate)
        );
        let five = pts(&[(0.0, 0.0), (1.0, 1.0), (2.0, 2.0), (3.0, 3.0), (4.0, 4.0)]);
        assert_eq!(
            fit(Kind::Ellipse, &five, &s, &never).unwrap().err(),
            Some(Failure::Degenerate)
        );
        // Enough points, but too few agree.
        let scattered = pts(&[
            (0.0, 0.0),
            (10.0, 3.0),
            (2.0, 9.0),
            (7.0, -4.0),
            (-5.0, 6.0),
        ]);
        let strict = Settings {
            min_inliers: 5,
            distance: 0.1,
            ..settings(Method::Ransac)
        };
        assert_eq!(
            fit(Kind::Line, &scattered, &strict, &never).unwrap().err(),
            Some(Failure::TooFewInliers)
        );
    }

    #[test]
    fn ransac_is_deterministic_with_its_seed() {
        let mut noise = Noise(9);
        let p: Vec<(f64, f64)> = (0..60)
            .map(|i| {
                let t = f64::from(i);
                if i % 3 == 0 {
                    (noise.next() * 100.0, noise.next() * 100.0)
                } else {
                    (t, 2.0 * t + 0.2 * noise.next())
                }
            })
            .collect();
        let run = |seed| {
            let s = Settings {
                seed,
                ..settings(Method::Ransac)
            };
            match fit(Kind::Line, &pts(&p), &s, &never)
                .unwrap()
                .unwrap()
                .model
            {
                Model::Line { x, y, dx, dy } => (x, y, dx, dy),
                _ => panic!(),
            }
        };
        assert_eq!(run(4), run(4));
        let (_, _, dx, dy) = run(11);
        assert!((dy / dx - 2.0).abs() < 0.01);
    }

    #[test]
    fn huber_resists_a_few_outliers() {
        let mut p: Vec<(f64, f64)> = (0..30).map(|i| (f64::from(i), 5.0)).collect();
        p.push((15.0, 25.0));
        let fit = fit(Kind::Line, &pts(&p), &settings(Method::Huber), &never)
            .unwrap()
            .unwrap();
        assert!(fit.model.residual(15.0, 5.0).abs() < 0.05);
        assert!(!fit.inlier[30]);
    }

    #[test]
    fn fit_nodes_report_geometry_points_and_residuals() {
        use crate::test_support::run_node;
        let list = |v: &[(f64, f64)]| {
            Value::list(
                POINT.into(),
                v.iter().map(|p| point_value(p.0, p.1, "image")).collect(),
            )
            .unwrap()
        };
        let mut p: Vec<(f64, f64)> = (0..12)
            .map(|i| {
                let t = 2.0 * PI * f64::from(i) / 12.0;
                (20.0 + 10.0 * t.cos(), 30.0 + 10.0 * t.sin())
            })
            .collect();
        p.push((50.0, 50.0));
        let o = run_node("std.fit.circle", &[("points", list(&p))]).unwrap();
        let get = |name: &str| {
            o.iter()
                .find(|(k, _)| k.as_str() == name)
                .unwrap()
                .1
                .clone()
        };
        let circle = optional(&get("circle")).unwrap().clone();
        assert!((number(field(&circle, "radius").unwrap()).unwrap() - 10.0).abs() < 1e-6);
        assert_eq!(get("outliers").as_list().unwrap().items().len(), 1);
        assert_eq!(get("residuals").as_list().unwrap().items().len(), 13);
        assert!(matches!(get("valid"), Value::Bool(true)));
        let two = run_node("std.fit.circle", &[("points", list(&p[..2]))]).unwrap();
        let get2 = |name: &str| {
            two.iter()
                .find(|(k, _)| k.as_str() == name)
                .unwrap()
                .1
                .clone()
        };
        assert!(optional(&get2("circle")).is_none());
        assert_eq!(
            get2("status").as_enum().unwrap().variant().as_str(),
            "too_few_points"
        );
        let mixed = Value::list(
            POINT.into(),
            vec![
                point_value(0.0, 0.0, "image"),
                point_value(1.0, 1.0, "part"),
            ],
        )
        .unwrap();
        let error = run_node("std.fit.line", &[("points", mixed)]).unwrap_err();
        assert_eq!(error.code.as_deref(), Some("frame-mismatch"));
    }
}
