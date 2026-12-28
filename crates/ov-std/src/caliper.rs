//! Calipers: edges along a line, measured across a band.
//!
//! A caliper is an oriented rectangle (`std.rotated_rectangle`): its width
//! axis is the search direction, its height the projection width. The
//! image is sampled bilinearly on a grid of the rectangle (Sample Step
//! along, Projection Step across); each position's samples are averaged
//! (the projection), the profile smoothed by a Gaussian (Smoothing, σ in
//! pixels) and differentiated by central differences (gray levels per
//! pixel). Edges are local extrema of the gradient of at least Minimum
//! Contrast, of the asked transition, located to a fraction of a sample by
//! a parabola through the extremum and its neighbours.
//!
//! Positive gradient = dark to light in the search direction. Distances are
//! measured from the start of the rectangle (its edge at −width / 2), in
//! pixels of the image. A region given in a fixture's frame is placed
//! through the fixture.

use ov_core::{
    Affine2, EnumVariant, ExecContext, FieldDefinition, FieldId, Image, InputDefinition, Literal,
    MarkerState, NodeDefinition, NodeError, NodeTypeId, OutputDefinition, Overlay,
    OverlayDefinition, PixelFormat, Plot, PlotAxis, PlotDefinition, PlotLevel, PlotMarker,
    PlotPlacement, PlotSeries, PlotSide, PortId, Registrar, RegistryError, Shape, Type,
    TypeDefinition, TypeId, Value, VariantId, core_types, stateless,
};

use crate::fixtures::{FIXTURE, Fixture};
use crate::geometry::{P, POINT, ROTATED_RECTANGLE, as_p};
use crate::measure::{CALIBRATION, Calibration, pixel_unit};
use crate::pattern::{f, field, number, optional, text};
use crate::quantities::{ANGLE, PIXEL_LENGTH, degrees_value};

pub const EDGE: TypeId = TypeId::from_static("std.caliper_edge");
pub const PAIR: TypeId = TypeId::from_static("std.edge_pair");
pub const PROFILE: TypeId = TypeId::from_static("std.caliper_profile");
pub const TRANSITION: TypeId = TypeId::from_static("std.edge_transition");
pub const SELECTION: TypeId = TypeId::from_static("std.edge_selection");
pub const PAIR_SELECTION: TypeId = TypeId::from_static("std.pair_selection");
pub const BORDER: TypeId = TypeId::from_static("std.caliper_border");
pub const STATUS: TypeId = TypeId::from_static("std.caliper_status");
pub const SUBPIXEL: TypeId = TypeId::from_static("std.subpixel_method");
pub const CANDIDATE_STATUS: TypeId = TypeId::from_static("std.candidate_status");

const CATEGORY: &str = "Calipers";
/// Most samples along one caliper, and in total.
const MAX_SAMPLES: usize = 100_000;
const MAX_GRID: usize = 4_000_000;

// ---------------------------------------------------------------- geometry

/// The caliper in pixel coordinates of the image (continuous: pixel i
/// covers [i, i + 1)).
#[derive(Clone, Copy, Debug)]
struct Placed {
    /// The start of the search line (centre of the rectangle's start edge).
    start: P,
    /// Unit search direction.
    along: P,
    /// Unit direction across (a quarter turn after `along`).
    across: P,
    length: f64,
    width: f64,
    /// How the samples bend along (pixels per pixel²) to follow a curved
    /// outline (a find tool's expected circle or ellipse) instead of its
    /// chord. 0 for a straight caliper. See [`Placed::sample`].
    bend: f64,
}

/// The spread across of what one sample sees, in pixels²: the pixel's own
/// area (a unit box, variance 1/12) and bilinear interpolation (a tent,
/// variance 1/6). Across a curved outline it moves the edge a sample sees
/// by `bend` times this, like a band of that width would.
const SAMPLE_SPREAD: f64 = 1.0 / 12.0 + 1.0 / 6.0;

impl Placed {
    /// A point of the caliper: `t` along from the start, `s` across.
    fn at(&self, t: f64, s: f64) -> P {
        self.start
            .add(self.along.scale(t))
            .add(self.across.scale(s))
    }

    /// Where the sample for `(t, s)` is read. On a bent caliper it lies
    /// `bend · (s² + SAMPLE_SPREAD)` further along: an outline of that
    /// curvature then crosses every sample at the same `t` as it crosses
    /// the centre line, so the edge found at `t` is the outline's position
    /// at [`Placed::at`]`(t, 0)`, not one moved inward by the band's
    /// width or by the samples' own spread.
    fn sample(&self, t: f64, s: f64) -> P {
        self.at(t + self.bend * (s * s + SAMPLE_SPREAD), s)
    }
}

/// The rectangle placed in the image's pixels: through the fixture when
/// given, then through the image's pixel mapping (a similarity).
fn place(
    region: &Value,
    fixture: Option<&Fixture>,
    image: &Image,
) -> Result<(Placed, Affine2), NodeError> {
    let center = field(region, "center")?;
    let frame = text(field(center, "frame")?)?;
    let c = as_p(center)?;
    let length = number(field(region, "width")?)?;
    let width = number(field(region, "height")?)?;
    let theta = field(region, "angle")?
        .as_quantity()
        .map(|a| a.base_value())
        .ok_or_else(|| NodeError::internal("the rectangle has no angle"))?;
    if !(length.is_finite() && width.is_finite() && length > 0.0 && width >= 0.0) {
        return Err(NodeError::invalid_input(
            "the caliper needs a positive length (width) and a non-negative projection width \
             (height)",
        )
        .with_code("invalid-region"));
    }
    place_parts(&frame, c, length, width, theta, 0.0, fixture, image)
}

/// A caliper of the given geometry in `frame`, placed in the image's pixels;
/// `bend` in `frame` units (see [`Placed::bend`]).
#[allow(clippy::too_many_arguments)]
fn place_parts(
    frame: &str,
    c: P,
    length: f64,
    width: f64,
    theta: f64,
    bend: f64,
    fixture: Option<&Fixture>,
    image: &Image,
) -> Result<(Placed, Affine2), NodeError> {
    let (sin, cos) = theta.sin_cos();
    let (mut c, mut u, mut scale) = (c, P { x: cos, y: sin }, 1.0);
    match fixture {
        Some(fixture) => {
            let pose = fixture.pose_for(image)?;
            c = pose.point(c);
            u = pose.vector(u).scale(1.0 / pose.scale);
            scale = pose.scale;
        }
        None if frame == image.frame() => {}
        None => {
            return Err(NodeError::invalid_input(format!(
                "the caliper is in frame `{frame}` but the image is in `{}`; give the fixture \
                 that places it",
                image.frame()
            ))
            .with_code("frame-mismatch"));
        }
    }
    let to_frame = image.spatial().to_frame;
    let back = to_frame.inverse().ok_or_else(|| {
        NodeError::invalid_input("the image's pixel mapping is degenerate")
            .with_code("pixel-mapping-unsupported")
    })?;
    // Frame → pixels: only similarities keep a rectangle a rectangle.
    let similarity = (back.a - back.d).abs() < 1e-9 && (back.b + back.c).abs() < 1e-9;
    if !similarity {
        return Err(NodeError::invalid_input(
            "the image's pixels are not squares of its frame; calipers need a similarity",
        )
        .with_code("pixel-mapping-unsupported"));
    }
    let k = (back.a * back.d - back.b * back.c).abs().sqrt();
    let (cx, cy) = back.apply(c.x, c.y);
    let along = P {
        x: back.a * u.x + back.b * u.y,
        y: back.c * u.x + back.d * u.y,
    }
    .scale(1.0 / k);
    let across = P {
        x: -along.y,
        y: along.x,
    };
    let (length, width) = (length * scale * k, width * scale * k);
    let start = P { x: cx, y: cy }.sub(along.scale(length / 2.0));
    Ok((
        Placed {
            start,
            along,
            across,
            length,
            width,
            bend: bend / (scale * k),
        },
        to_frame,
    ))
}

// ----------------------------------------------------------------- profile

struct Profile {
    step: f64,
    /// Values on the caliper's centre line (not averaged across).
    center: Vec<Option<f64>>,
    /// Projected values (`None`: no sample inside the image).
    raw: Vec<Option<f64>>,
    smoothed: Vec<Option<f64>>,
    /// Gray levels per pixel; `None` where a neighbour is missing.
    gradient: Vec<Option<f64>>,
    /// Samples outside the image (clipped).
    outside: usize,
}

/// Bilinear value at continuous pixel coordinates, `None` outside the
/// pixel centres' hull.
fn bilinear(image: &Image, p: P) -> Option<f64> {
    let (x, y) = (p.x - 0.5, p.y - 0.5);
    let (w, h) = (image.width() as usize, image.height() as usize);
    if x < -1e-9 || y < -1e-9 || x > (w - 1) as f64 + 1e-9 || y > (h - 1) as f64 + 1e-9 {
        return None;
    }
    let (x0, y0) = (
        (x.floor().max(0.0) as usize).min(w.saturating_sub(2)),
        (y.floor().max(0.0) as usize).min(h.saturating_sub(2)),
    );
    let (fx, fy) = (x - x0 as f64, y - y0 as f64);
    let at = |xx: usize, yy: usize| f64::from(image.row(yy.min(h - 1))[xx.min(w - 1)]);
    let top = at(x0, y0) * (1.0 - fx) + at(x0 + 1, y0) * fx;
    let bottom = at(x0, y0 + 1) * (1.0 - fx) + at(x0 + 1, y0 + 1) * fx;
    Some(top * (1.0 - fy) + bottom * fy)
}

fn gaussian(values: &[Option<f64>], sigma: f64) -> Vec<Option<f64>> {
    if sigma <= 0.0 {
        return values.to_vec();
    }
    let radius = (3.0 * sigma).ceil() as isize;
    let weights: Vec<f64> = (-radius..=radius)
        .map(|i| (-(i as f64).powi(2) / (2.0 * sigma * sigma)).exp())
        .collect();
    (0..values.len())
        .map(|i| {
            values[i]?;
            let (mut sum, mut total) = (0.0, 0.0);
            for (k, w) in weights.iter().enumerate() {
                let j = i as isize + k as isize - radius;
                if j < 0 || j as usize >= values.len() {
                    continue;
                }
                if let Some(v) = values[j as usize] {
                    sum += w * v;
                    total += w;
                }
            }
            (total > 0.0).then_some(sum / total)
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Border {
    Clip,
    RequireInside,
}

fn profile(
    image: &Image,
    placed: &Placed,
    step: f64,
    projection_step: f64,
    smoothing: f64,
    border: Border,
) -> Result<Profile, NodeError> {
    let n = (placed.length / step).floor() as usize + 1;
    let m = if placed.width <= 0.0 {
        1
    } else {
        (placed.width / projection_step).floor() as usize + 1
    };
    if n > MAX_SAMPLES || n * m > MAX_GRID {
        return Err(NodeError::invalid_input(format!(
            "the caliper needs {n} × {m} samples, more than {MAX_GRID}; use larger steps"
        ))
        .with_code("too-many-samples"));
    }
    let offsets: Vec<f64> = (0..m)
        .map(|j| {
            if m == 1 {
                0.0
            } else {
                -placed.width / 2.0 + placed.width * j as f64 / (m - 1) as f64
            }
        })
        .collect();
    let mut outside = 0;
    let mut raw = Vec::with_capacity(n);
    let mut center = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f64 * step;
        center.push(bilinear(image, placed.sample(t, 0.0)));
        let (mut sum, mut count) = (0.0, 0usize);
        for &s in &offsets {
            match bilinear(image, placed.sample(t, s)) {
                Some(v) => {
                    sum += v;
                    count += 1;
                }
                None => outside += 1,
            }
        }
        raw.push((count > 0).then_some(sum / count as f64));
    }
    if outside > 0 && border == Border::RequireInside {
        return Err(NodeError::invalid_input(format!(
            "{outside} of the caliper's {} samples are outside the {}×{} image",
            n * m,
            image.width(),
            image.height()
        ))
        .with_code("roi-outside-image"));
    }
    if raw.iter().all(Option::is_none) {
        return Err(
            NodeError::invalid_input("the caliper lies entirely outside the image")
                .with_code("roi-outside-image"),
        );
    }
    let smoothed = gaussian(&raw, smoothing / step);
    let gradient = (0..n)
        .map(|i| {
            if i == 0 || i + 1 >= n {
                return None;
            }
            Some((smoothed[i + 1]? - smoothed[i - 1]?) / (2.0 * step))
        })
        .collect();
    Ok(Profile {
        step,
        center,
        raw,
        smoothed,
        gradient,
        outside,
    })
}

// ------------------------------------------------------------------- edges

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Transition {
    DarkToLight,
    LightToDark,
    Either,
}

impl Transition {
    fn read(variant: &str) -> Transition {
        match variant {
            "dark_to_light" => Transition::DarkToLight,
            "light_to_dark" => Transition::LightToDark,
            _ => Transition::Either,
        }
    }

    fn accepts(self, gradient: f64) -> bool {
        match self {
            Transition::DarkToLight => gradient > 0.0,
            Transition::LightToDark => gradient < 0.0,
            Transition::Either => gradient != 0.0,
        }
    }
}

/// An edge on the profile: distance from the start (pixels) and the
/// gradient there (signed, gray levels per pixel).
#[derive(Clone, Copy, Debug)]
struct Edge {
    distance: f64,
    contrast: f64,
}

/// Every local extremum of the gradient of at least `min_contrast`, with
/// either sign, in order along the caliper.
fn candidates(profile: &Profile, min_contrast: f64, method: Subpixel) -> Vec<Edge> {
    let g = &profile.gradient;
    let mut edges = Vec::new();
    for i in 1..g.len().saturating_sub(1) {
        let (Some(a), Some(b), Some(c)) = (g[i - 1], g[i], g[i + 1]) else {
            continue;
        };
        if b.abs() < min_contrast {
            continue;
        }
        // A plateau counts once (at its first sample).
        let peak = if b > 0.0 {
            b > a && b >= c
        } else {
            b < a && b <= c
        };
        if !peak {
            continue;
        }
        let delta = locate(g, i, method);
        edges.push(Edge {
            distance: (i as f64 + delta) * profile.step,
            contrast: b,
        });
    }
    edges
}

/// How an edge is placed between samples.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Subpixel {
    /// A parabola through the gradient's extremum and its neighbours.
    Parabola,
    /// A parabola through the logarithm of the gradient (exact for a
    /// Gaussian-shaped gradient, i.e. a blurred step).
    Gaussian,
    /// The centroid of the gradient over the extremum's lobe.
    Centroid,
}

impl Subpixel {
    fn read(variant: &str) -> Subpixel {
        match variant {
            "parabola" => Subpixel::Parabola,
            "gaussian" => Subpixel::Gaussian,
            _ => Subpixel::Centroid,
        }
    }
}

/// The offset (in samples, within ±0.5 for the parabolas) of the edge from
/// sample `i`, a gradient extremum with both neighbours present.
fn locate(g: &[Option<f64>], i: usize, method: Subpixel) -> f64 {
    let at = |k: usize| g[k].map_or(0.0, f64::abs);
    let (a, b, c) = (at(i - 1), at(i), at(i + 1));
    let parabola = |a: f64, b: f64, c: f64| {
        let d = a - 2.0 * b + c;
        if d < 0.0 {
            (0.5 * (a - c) / d).clamp(-0.5, 0.5)
        } else {
            0.0
        }
    };
    match method {
        Subpixel::Parabola => parabola(a, b, c),
        Subpixel::Gaussian if a > 0.0 && c > 0.0 && b > 0.0 => parabola(a.ln(), b.ln(), c.ln()),
        Subpixel::Gaussian => parabola(a, b, c),
        Subpixel::Centroid => {
            // The lobe: samples of the same sign, falling away from the
            // extremum, above a tenth of it.
            let sign = g[i].map_or(0.0, f64::signum);
            let value = |k: usize| g[k].map_or(0.0, |v| (v * sign).max(0.0));
            let floor = 0.1 * b;
            let (mut sum, mut moment) = (b - floor, 0.0);
            let mut k = i;
            while k > 0 && value(k - 1) > floor && value(k - 1) <= value(k) {
                k -= 1;
                let w = value(k) - floor;
                sum += w;
                moment += w * (k as f64 - i as f64);
            }
            let mut k = i;
            while k + 1 < g.len() && value(k + 1) > floor && value(k + 1) <= value(k) {
                k += 1;
                let w = value(k) - floor;
                sum += w;
                moment += w * (k as f64 - i as f64);
            }
            if sum > 0.0 { moment / sum } else { 0.0 }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Selection {
    First,
    Last,
    Strongest,
    Closest,
    All,
}

impl Selection {
    fn read(variant: &str) -> Selection {
        match variant {
            "first" => Selection::First,
            "last" => Selection::Last,
            "closest" => Selection::Closest,
            "all" => Selection::All,
            _ => Selection::Strongest,
        }
    }
}

fn select(edges: &[Edge], selection: Selection, expected: f64, limit: usize) -> Vec<Edge> {
    let pick = |e: Option<&Edge>| e.copied().into_iter().collect::<Vec<_>>();
    match selection {
        Selection::First => pick(edges.first()),
        Selection::Last => pick(edges.last()),
        Selection::Strongest => pick(
            edges
                .iter()
                .max_by(|a, b| a.contrast.abs().total_cmp(&b.contrast.abs())),
        ),
        Selection::Closest => pick(edges.iter().min_by(|a, b| {
            (a.distance - expected)
                .abs()
                .total_cmp(&(b.distance - expected).abs())
        })),
        Selection::All => edges.iter().take(limit).copied().collect(),
    }
}

// ------------------------------------------------------------------ values

struct Context {
    placed: Placed,
    to_frame: Affine2,
    frame: String,
}

impl Context {
    fn point(&self, distance: f64) -> Value {
        let p = self.placed.at(distance, 0.0);
        let (x, y) = self.to_frame.apply(p.x, p.y);
        point_value(x, y, &self.frame)
    }

    /// The search direction in the image's frame, radians.
    fn direction(&self) -> f64 {
        let d = self.placed.along;
        let (x, y) = (
            self.to_frame.a * d.x + self.to_frame.b * d.y,
            self.to_frame.c * d.x + self.to_frame.d * d.y,
        );
        y.atan2(x)
    }

    fn edge(&self, e: &Edge) -> Value {
        Value::structure(
            EDGE,
            vec![
                f("position", self.point(e.distance)),
                f("distance", Value::Float(e.distance)),
                f("contrast", Value::Float(e.contrast)),
                f(
                    "transition",
                    Value::enumeration(
                        TRANSITION,
                        VariantId::from_static(if e.contrast > 0.0 {
                            "dark_to_light"
                        } else {
                            "light_to_dark"
                        }),
                    ),
                ),
                f("direction", degrees_value(self.direction())),
                f("half_width", Value::Float(self.placed.width / 2.0)),
            ],
        )
    }

    fn profile(&self, p: &Profile, judged: &Judged) -> Result<Value, NodeError> {
        let floats =
            |v: &[Option<f64>]| Value::floats(v.iter().map(|x| x.unwrap_or(f64::NAN)).collect());
        Ok(Value::structure(
            PROFILE,
            vec![
                f("start", self.point(0.0)),
                f("end", self.point(self.placed.length)),
                f("length", Value::Float(self.placed.length)),
                f("half_width", Value::Float(self.placed.width / 2.0)),
                f("step", Value::Float(p.step)),
                f("center", floats(&p.center)),
                f("projected", floats(&p.raw)),
                f("smoothed", floats(&p.smoothed)),
                f("gradient", floats(&p.gradient)),
                f("outside", Value::Int(p.outside as i64)),
                f("min_contrast", Value::Float(judged.min_contrast)),
                f(
                    "expected",
                    match judged.expected {
                        Some(e) => Value::some(Value::Float(e)),
                        None => Value::none(core_types::FLOAT.into()),
                    },
                ),
                f(
                    "candidates",
                    Value::list(
                        EDGE.into(),
                        judged.candidates.iter().map(|e| self.edge(e)).collect(),
                    )
                    .map_err(|e| NodeError::internal(e.to_string()))?,
                ),
                f(
                    "candidate_status",
                    Value::list(
                        CANDIDATE_STATUS.into(),
                        judged
                            .statuses
                            .iter()
                            .map(|s| {
                                Value::enumeration(CANDIDATE_STATUS, VariantId::from_static(s))
                            })
                            .collect(),
                    )
                    .map_err(|e| NodeError::internal(e.to_string()))?,
                ),
            ],
        ))
    }
}

/// How a caliper judged its candidates, for its profile.
struct Judged {
    min_contrast: f64,
    /// Where an edge was expected (distance from the start).
    expected: Option<f64>,
    candidates: Vec<Edge>,
    /// One per candidate: `selected`, `not_selected`, `wrong_transition`,
    /// `unpaired`.
    statuses: Vec<&'static str>,
}

impl Judged {
    /// Candidates of one search: of the wrong transition, chosen, or not.
    fn edges(
        min_contrast: f64,
        expected: Option<f64>,
        all: &[Edge],
        transition: Transition,
        chosen: &[Edge],
    ) -> Judged {
        let statuses = all
            .iter()
            .map(|e| {
                if !transition.accepts(e.contrast) {
                    "wrong_transition"
                } else if chosen.iter().any(|c| c.distance == e.distance) {
                    "selected"
                } else {
                    "not_selected"
                }
            })
            .collect();
        Judged {
            min_contrast,
            expected,
            candidates: all.to_vec(),
            statuses,
        }
    }
}

fn point_value(x: f64, y: f64, frame: &str) -> Value {
    Value::structure(
        POINT,
        vec![
            f("x", Value::Float(x)),
            f("y", Value::Float(y)),
            f("frame", Value::String(frame.into())),
        ],
    )
}

fn status(id: &'static str) -> Value {
    Value::enumeration(STATUS, VariantId::from_static(id))
}

fn float_input(ctx: &ExecContext<'_>, port: &str, min: f64, max: f64) -> Result<f64, NodeError> {
    let v: f64 = ctx.input(port)?;
    if !(min..=max).contains(&v) {
        return Err(
            NodeError::invalid_input(format!("`{port}` is {v}, outside {min} to {max}"))
                .with_code("value-out-of-range"),
        );
    }
    Ok(v)
}

/// What every caliper node reads first: the image, the placed region and
/// the profile.
fn measure(ctx: &ExecContext<'_>) -> Result<(Context, Profile), NodeError> {
    let image: Image = ctx.input("image")?;
    if image.format() != PixelFormat::Gray8 {
        return Err(NodeError::invalid_input(format!(
            "the image is {:?}; calipers read gray8",
            image.format()
        ))
        .with_code("unsupported-format"));
    }
    let fixture = match optional(ctx.input_value("fixture")?) {
        Some(v) => Some(Fixture::read(v).map_err(NodeError::internal)?),
        None => None,
    };
    let (placed, to_frame) = place(ctx.input_value("region")?, fixture.as_ref(), &image)?;
    let step = float_input(ctx, "sample_step", 0.05, 100.0)?;
    let projection_step = float_input(ctx, "projection_step", 0.05, 100.0)?;
    let smoothing = float_input(ctx, "smoothing", 0.0, 100.0)?;
    let border = match ctx.input_variant("border")? {
        "require_inside" => Border::RequireInside,
        _ => Border::Clip,
    };
    let profile = profile(&image, &placed, step, projection_step, smoothing, border)?;
    Ok((
        Context {
            placed,
            to_frame,
            frame: image.frame().to_owned(),
        },
        profile,
    ))
}

fn find_edges(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let (context, profile) = measure(ctx)?;
    let min_contrast = float_input(ctx, "min_contrast", 0.0, 1e6)?;
    let subpixel = Subpixel::read(ctx.input_variant("subpixel")?);
    let transition = Transition::read(ctx.input_variant("transition")?);
    let selection = Selection::read(ctx.input_variant("selection")?);
    let expected: f64 = ctx.input("expected")?;
    let limit: i64 = ctx.input("max_edges")?;
    if !(1..=10_000).contains(&limit) {
        return Err(
            NodeError::invalid_input("Maximum Edges is outside 1 to 10000")
                .with_code("value-out-of-range"),
        );
    }
    let all = candidates(&profile, min_contrast, subpixel);
    let fitting: Vec<Edge> = all
        .iter()
        .copied()
        .filter(|e| transition.accepts(e.contrast))
        .collect();
    let chosen = select(&fitting, selection, expected, limit as usize);
    let state = if !chosen.is_empty() {
        "found"
    } else if !all.is_empty() {
        "wrong_transition"
    } else {
        "no_edge"
    };
    let edges: Vec<Value> = chosen.iter().map(|e| context.edge(e)).collect();
    let candidates: Vec<Value> = all.iter().map(|e| context.edge(e)).collect();
    let first = match edges.first() {
        Some(e) => Value::some(e.clone()),
        None => Value::none(EDGE.into()),
    };
    let list =
        |v: Vec<Value>| Value::list(EDGE.into(), v).map_err(|e| NodeError::internal(e.to_string()));
    ctx.set_output("count", Value::Int(edges.len() as i64))?;
    ctx.set_output("found", Value::Bool(!edges.is_empty()))?;
    ctx.set_output("edge", first)?;
    ctx.set_output("edges", list(edges)?)?;
    ctx.set_output("candidates", list(candidates)?)?;
    ctx.set_output("status", status(state))?;
    let judged = Judged::edges(
        min_contrast,
        (selection == Selection::Closest).then_some(expected),
        &all,
        transition,
        &chosen,
    );
    ctx.set_output("profile", context.profile(&profile, &judged)?)
}

// ------------------------------------------------------------------- pairs

#[derive(Clone, Copy)]
struct Pair {
    first: Edge,
    second: Edge,
}

impl Pair {
    fn width(&self) -> f64 {
        self.second.distance - self.first.distance
    }

    /// The weaker of the two edges.
    fn strength(&self) -> f64 {
        self.first.contrast.abs().min(self.second.contrast.abs())
    }
}

/// What makes two edges a pair.
#[derive(Clone, Copy)]
struct PairRule {
    first: Transition,
    second: Transition,
    min_width: f64,
    max_width: f64,
    nominal: f64,
}

/// Every pair within the width range, the one `selection` picks, and the
/// caliper status (`found`, or why not).
fn choose_pair(
    all: &[Edge],
    rule: &PairRule,
    selection: &str,
) -> (Vec<Pair>, Option<Pair>, &'static str) {
    let firsts: Vec<Edge> = all
        .iter()
        .copied()
        .filter(|e| rule.first.accepts(e.contrast))
        .collect();
    let seconds: Vec<Edge> = all
        .iter()
        .copied()
        .filter(|e| rule.second.accepts(e.contrast))
        .collect();
    let mut pairs = Vec::new();
    for a in &firsts {
        for b in &seconds {
            let pair = Pair {
                first: *a,
                second: *b,
            };
            let w = pair.width();
            // Never a zero width: the second edge lies after the first.
            if w > 0.0 && w >= rule.min_width && w <= rule.max_width {
                pairs.push(pair);
            }
        }
    }
    let nominal = rule.nominal;
    let chosen = match selection {
        "closest" => pairs.iter().min_by(|a, b| {
            (a.width() - nominal)
                .abs()
                .total_cmp(&(b.width() - nominal).abs())
        }),
        "first" => pairs.iter().min_by(|a, b| {
            a.first
                .distance
                .total_cmp(&b.first.distance)
                .then(a.width().total_cmp(&b.width()))
        }),
        "last" => pairs.iter().max_by(|a, b| {
            a.second
                .distance
                .total_cmp(&b.second.distance)
                .then(b.width().total_cmp(&a.width()))
        }),
        "widest" => pairs.iter().max_by(|a, b| a.width().total_cmp(&b.width())),
        "narrowest" => pairs.iter().min_by(|a, b| a.width().total_cmp(&b.width())),
        _ => pairs
            .iter()
            .max_by(|a, b| a.strength().total_cmp(&b.strength())),
    }
    .copied();
    let state = match &chosen {
        Some(_) => "found",
        None if firsts.is_empty() && seconds.is_empty() && all.is_empty() => "no_edge",
        None if firsts.is_empty() => "missing_first",
        None if seconds.is_empty() => "missing_second",
        None => "no_pair_in_range",
    };
    (pairs, chosen, state)
}

fn find_pair(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let (context, profile) = measure(ctx)?;
    let min_contrast = float_input(ctx, "min_contrast", 0.0, 1e6)?;
    let subpixel = Subpixel::read(ctx.input_variant("subpixel")?);
    let first_kind = Transition::read(ctx.input_variant("first")?);
    let second_kind = Transition::read(ctx.input_variant("second")?);
    let min_width = float_input(ctx, "min_width", 0.0, 1e6)?;
    let max_width = float_input(ctx, "max_width", 0.0, 1e6)?;
    let nominal: f64 = ctx.input("nominal")?;
    if max_width < min_width {
        return Err(
            NodeError::invalid_input("Maximum Width is below Minimum Width")
                .with_code("invalid-range"),
        );
    }
    let selection = ctx.input_variant("selection")?.to_owned();
    let all = candidates(&profile, min_contrast, subpixel);
    let (pairs, chosen, state) = choose_pair(
        &all,
        &PairRule {
            first: first_kind,
            second: second_kind,
            min_width,
            max_width,
            nominal,
        },
        &selection,
    );
    let px = pixel_unit(&PIXEL_LENGTH, "px")?;
    let calibration = match optional(ctx.input_value("calibration")?) {
        Some(v) => {
            let c = Calibration::read(v).map_err(NodeError::internal)?;
            c.check(&context.frame)?;
            Some(c)
        }
        None => None,
    };
    let (pair_value, width, length) = match chosen {
        Some(p) => {
            // The width in the image's frame (pixels of the frame).
            let scale = (context.to_frame.a * context.to_frame.d
                - context.to_frame.b * context.to_frame.c)
                .abs()
                .sqrt();
            let w = p.width() * scale;
            let value = Value::structure(
                PAIR,
                vec![
                    f("first", context.edge(&p.first)),
                    f("second", context.edge(&p.second)),
                    f("width", Value::quantity(PIXEL_LENGTH, w, &px)),
                    f(
                        "center",
                        context.point((p.first.distance + p.second.distance) / 2.0),
                    ),
                ],
            );
            (
                Value::some(value),
                Value::some(Value::quantity(PIXEL_LENGTH, w, &px)),
                match &calibration {
                    Some(c) => Value::some(c.length(w)),
                    None => Value::none(crate::quantities::LENGTH.into()),
                },
            )
        }
        None => (
            Value::none(PAIR.into()),
            Value::none(PIXEL_LENGTH.into()),
            Value::none(crate::quantities::LENGTH.into()),
        ),
    };
    ctx.set_output("found", Value::Bool(chosen.is_some()))?;
    ctx.set_output("pair", pair_value)?;
    ctx.set_output("width", width)?;
    ctx.set_output("length", length)?;
    ctx.set_output("pairs", Value::Int(pairs.len() as i64))?;
    ctx.set_output("status", status(state))?;
    ctx.set_output(
        "candidates",
        Value::list(EDGE.into(), all.iter().map(|e| context.edge(e)).collect())
            .map_err(|e| NodeError::internal(e.to_string()))?,
    )?;
    let statuses = all
        .iter()
        .map(|e| {
            let kinds = first_kind.accepts(e.contrast) || second_kind.accepts(e.contrast);
            let same = |a: &Edge| a.distance == e.distance;
            if !kinds {
                "wrong_transition"
            } else if chosen.is_some_and(|p| same(&p.first) || same(&p.second)) {
                "selected"
            } else if pairs.iter().any(|p| same(&p.first) || same(&p.second)) {
                "not_selected"
            } else {
                "unpaired"
            }
        })
        .collect();
    let judged = Judged {
        min_contrast,
        expected: None,
        candidates: all.clone(),
        statuses,
    };
    ctx.set_output("profile", context.profile(&profile, &judged)?)
}

// ---------------------------------------------------------------- overlays

fn read_point(value: &Value) -> Result<(f64, f64, String), String> {
    let x = number(field(value, "x").map_err(|e| e.message)?).map_err(|e| e.message)?;
    let y = number(field(value, "y").map_err(|e| e.message)?).map_err(|e| e.message)?;
    let frame = text(field(value, "frame").map_err(|e| e.message)?).map_err(|e| e.message)?;
    Ok((x, y, frame))
}

/// A tick across the caliper at the edge.
fn edge_shapes(value: &Value) -> Result<(String, Vec<Shape>), String> {
    let (x, y, frame) = read_point(field(value, "position").map_err(|e| e.message)?)?;
    let direction = field(value, "direction")
        .map_err(|e| e.message)?
        .as_quantity()
        .map(|q| q.base_value())
        .ok_or("no direction")?;
    let half = number(field(value, "half_width").map_err(|e| e.message)?)
        .map_err(|e| e.message)?
        .max(2.0);
    let (sin, cos) = direction.sin_cos();
    let (ax, ay) = (-sin * half, cos * half);
    Ok((
        frame,
        vec![
            Shape::Polyline {
                points: vec![[x - ax, y - ay], [x + ax, y + ay]],
                closed: false,
            },
            Shape::Point { x, y },
        ],
    ))
}

fn edge_overlay(value: &Value) -> Result<Overlay, String> {
    let (frame, shapes) = edge_shapes(value)?;
    Ok(shapes
        .into_iter()
        .fold(Overlay::new(frame), |o, s| o.with_shape(s)))
}

fn pair_overlay(value: &Value) -> Result<Overlay, String> {
    let (frame, a) = edge_shapes(field(value, "first").map_err(|e| e.message)?)?;
    let (_, b) = edge_shapes(field(value, "second").map_err(|e| e.message)?)?;
    let first = read_point(
        field(field(value, "first").map_err(|e| e.message)?, "position").map_err(|e| e.message)?,
    )?;
    let second = read_point(
        field(field(value, "second").map_err(|e| e.message)?, "position").map_err(|e| e.message)?,
    )?;
    let mut overlay = a
        .into_iter()
        .chain(b)
        .fold(Overlay::new(frame), |o, s| o.with_shape(s));
    overlay = overlay.with_shape(Shape::Polyline {
        points: vec![[first.0, first.1], [second.0, second.1]],
        closed: false,
    });
    Ok(overlay)
}

/// The search line with an arrow head.
fn profile_overlay(value: &Value) -> Result<Overlay, String> {
    let (x0, y0, frame) = read_point(field(value, "start").map_err(|e| e.message)?)?;
    let (x1, y1, _) = read_point(field(value, "end").map_err(|e| e.message)?)?;
    let (dx, dy) = (x1 - x0, y1 - y0);
    let length = dx.hypot(dy).max(1e-9);
    let (ux, uy) = (dx / length, dy / length);
    let head = (length * 0.1).clamp(2.0, 8.0);
    Ok(Overlay::new(frame)
        .with_shape(Shape::Polyline {
            points: vec![[x0, y0], [x1, y1]],
            closed: false,
        })
        .with_shape(Shape::Polyline {
            points: vec![
                [x1 - head * (ux - 0.5 * uy), y1 - head * (uy + 0.5 * ux)],
                [x1, y1],
                [x1 - head * (ux + 0.5 * uy), y1 - head * (uy - 0.5 * ux)],
            ],
            closed: false,
        }))
}

/// The profile as a plot (ADR 0043): gray values on the left axis, the
/// gradient on the right with the contrast threshold either side of zero,
/// every candidate as a marker (selected ones accepted, the others
/// rejected with why) and the expected position; its x axis lies along
/// the caliper in the image.
fn profile_plot(value: &Value) -> Result<Plot, String> {
    let e = |r: Result<f64, NodeError>| r.map_err(|e| e.message);
    let get = |name: &str| field(value, name).map_err(|e| e.message);
    let step = e(number(get("step")?))?;
    let length = e(number(get("length")?))?;
    let half = e(number(get("half_width")?))?;
    let min_contrast = e(number(get("min_contrast")?))?;
    let floats = |name: &str| -> Result<Vec<Option<f64>>, String> {
        let list = get(name)?.as_list().and_then(|list| list.floats());
        let numbers = list.ok_or_else(|| format!("`{name}` is not a list of numbers"))?;
        Ok((numbers.iter().map(|x| x.is_finite().then_some(*x))).collect())
    };
    let projected = floats("projected")?;
    let x: Vec<f64> = (0..projected.len()).map(|i| i as f64 * step).collect();
    let mut plot = Plot::new(
        "Caliper profile",
        PlotAxis::new("Distance along the caliper", Some("px")),
        PlotAxis::new("Gray value", None),
    );
    plot.y2_axis = Some(PlotAxis::new("Gradient", Some("gray/px")));
    plot.series = vec![
        PlotSeries::new("center", "Centre line", x.clone(), floats("center")?).hidden(),
        PlotSeries::new("projected", "Projected (mean across)", x.clone(), projected),
        PlotSeries::new("smoothed", "Smoothed", x.clone(), floats("smoothed")?),
        PlotSeries::new("gradient", "Gradient", x, floats("gradient")?).on(PlotSide::Right),
    ];
    plot.levels = vec![
        PlotLevel {
            value: min_contrast,
            side: PlotSide::Right,
            label: "+ minimum contrast".into(),
        },
        PlotLevel {
            value: -min_contrast,
            side: PlotSide::Right,
            label: "− minimum contrast".into(),
        },
    ];
    let candidates = get("candidates")?
        .as_list()
        .ok_or("the candidates are not a list")?
        .items();
    let statuses = get("candidate_status")?
        .as_list()
        .ok_or("the candidate statuses are not a list")?
        .items();
    let selected = statuses
        .iter()
        .filter(|s| {
            s.as_enum()
                .is_some_and(|v| v.variant().as_str() == "selected")
        })
        .count();
    for (i, (edge, status)) in candidates.iter().zip(statuses).enumerate() {
        let distance = e(number(field(edge, "distance").map_err(|e| e.message)?))?;
        let contrast = e(number(field(edge, "contrast").map_err(|e| e.message)?))?;
        let status = status
            .as_enum()
            .map(|v| v.variant().as_str().to_owned())
            .unwrap_or_default();
        let (state, detail) = match status.as_str() {
            "selected" => (MarkerState::Accepted, None),
            "wrong_transition" => (MarkerState::Rejected, Some("wrong transition")),
            "unpaired" => (
                MarkerState::Rejected,
                Some("in no pair of a width in range"),
            ),
            _ => (
                MarkerState::Rejected,
                Some("not selected: another edge was chosen"),
            ),
        };
        let way = if contrast > 0.0 {
            "dark→light"
        } else {
            "light→dark"
        };
        plot.markers.push(PlotMarker {
            x: distance,
            y: Some(contrast),
            side: PlotSide::Right,
            label: format!("edge {i} ({way}, {contrast:.1})"),
            state,
            detail: detail.map(str::to_owned),
            group: (state == MarkerState::Accepted && selected == 2).then(|| "pair".to_owned()),
        });
    }
    if let Some(expected) = optional(get("expected")?) {
        plot.markers.push(PlotMarker {
            x: e(number(expected))?,
            y: None,
            side: PlotSide::Left,
            label: "expected".into(),
            state: MarkerState::Expected,
            detail: None,
            group: None,
        });
    }
    let (x0, y0, frame) = read_point(get("start")?)?;
    let (x1, y1, _) = read_point(get("end")?)?;
    // Pixels of the caliper to units of the frame.
    let scale = if length > 0.0 {
        (x1 - x0).hypot(y1 - y0) / length
    } else {
        1.0
    };
    plot.along = Some(PlotPlacement {
        frame,
        from: [x0, y0],
        to: [x1, y1],
        x_from: 0.0,
        x_to: length,
        half_width: half * scale,
    });
    Ok(plot)
}

// ------------------------------------------------------------ registration

fn def(id: &'static str, name: &str, ty: impl Into<Type>, description: &str) -> FieldDefinition {
    FieldDefinition::new(FieldId::from_static(id), name, ty).with_description(description)
}

fn input(id: &'static str, name: &str, ty: impl Into<Type>) -> InputDefinition {
    InputDefinition::new(PortId::from_static(id), name, ty)
}

fn float_in(id: &'static str, name: &str, default: f64) -> InputDefinition {
    input(id, name, core_types::FLOAT).with_default(Literal::Float(default))
}

fn output(id: &'static str, name: &str, ty: impl Into<Type>) -> OutputDefinition {
    OutputDefinition::new(PortId::from_static(id), name, ty)
}

fn variant(id: &'static str, name: &str, description: &str) -> EnumVariant {
    EnumVariant::new(VariantId::from_static(id), name).with_description(description)
}

fn enum_in(id: &'static str, name: &str, ty: TypeId, default: &str) -> InputDefinition {
    input(id, name, ty).with_default(Literal::String(default.into()))
}

/// Inputs shared by every caliper node.
fn caliper_inputs(definition: NodeDefinition) -> NodeDefinition {
    definition
        .with_input(input("image", "Image", core_types::IMAGE))
        .with_input(
            input("region", "Caliper", ROTATED_RECTANGLE).with_description(
                "Width: the search length, along the rectangle's angle; height: the projection \
             width across it. In the image's frame or the fixture's.",
            ),
        )
        .with_input(
            input("fixture", "Fixture", Type::optional(FIXTURE.into()))
                .with_default(Literal::Null)
                .with_description("Places a caliper given in the fixture's frame."),
        )
        .with_input(
            float_in("min_contrast", "Minimum Contrast", 10.0)
                .with_description("Least gradient of an edge, gray levels per pixel."),
        )
        .with_input(
            float_in("smoothing", "Smoothing", 1.0)
                .with_description("Gaussian σ along the profile, pixels; 0: none."),
        )
        .with_input(
            float_in("sample_step", "Sample Step", 0.5)
                .with_description("Pixels between samples along the caliper.")
                .advanced(),
        )
        .with_input(
            float_in("projection_step", "Projection Step", 1.0)
                .with_description("Pixels between the samples averaged across the caliper.")
                .advanced(),
        )
        .with_input(enum_in("border", "Border", BORDER, "clip").advanced())
        .with_input(enum_in("subpixel", "Subpixel", SUBPIXEL, "centroid").advanced())
}

fn register_types(r: &mut Registrar) {
    r.register_type(TypeDefinition::enumeration(
        TRANSITION,
        "Edge Transition",
        "Which way the gray value changes at an edge, in the caliper's search direction.",
        vec![
            variant("dark_to_light", "Dark to Light", "The value rises."),
            variant("light_to_dark", "Light to Dark", "The value falls."),
            variant("either", "Either", "Either way."),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        SELECTION,
        "Edge Selection",
        "Which of the edges that qualify a caliper reports.",
        vec![
            variant("first", "First", "The one nearest the caliper's start."),
            variant("last", "Last", "The one nearest its end."),
            variant(
                "strongest",
                "Strongest",
                "The one of largest contrast (the last of equals).",
            ),
            variant(
                "closest",
                "Closest to Expected",
                "The one nearest Expected Distance from the start.",
            ),
            variant(
                "all",
                "All",
                "All, in order along the caliper, at most Maximum Edges.",
            ),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        PAIR_SELECTION,
        "Pair Selection",
        "Which of the edge pairs within the width range is reported.",
        vec![
            variant(
                "strongest",
                "Strongest",
                "The pair whose weaker edge is strongest.",
            ),
            variant(
                "closest",
                "Closest to Nominal",
                "The pair whose width is nearest Nominal Width.",
            ),
            variant(
                "first",
                "First",
                "The pair starting nearest the caliper's start.",
            ),
            variant("last", "Last", "The pair ending nearest its end."),
            variant("widest", "Widest", "The widest pair."),
            variant("narrowest", "Narrowest", "The narrowest pair."),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        SUBPIXEL,
        "Subpixel Method",
        "How an edge is placed between the samples of a caliper's gradient.",
        vec![
            variant(
                "centroid",
                "Centroid",
                "The centroid of the gradient over the extremum's lobe (above a tenth of it); \
                 the most accurate on blurred steps (docs/calipers.md).",
            ),
            variant(
                "gaussian",
                "Gaussian",
                "A parabola through the logarithm of the gradient at the extremum and its \
                 neighbours (exact for a Gaussian-blurred step).",
            ),
            variant(
                "parabola",
                "Parabola",
                "A parabola through the gradient at the extremum and its neighbours.",
            ),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        BORDER,
        "Caliper Border",
        "What a caliper does with samples outside the image.",
        vec![
            variant(
                "clip",
                "Clip",
                "Leaves them out (counted in the profile's Outside).",
            ),
            variant(
                "require_inside",
                "Require Inside",
                "Fails with `roi-outside-image`.",
            ),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        STATUS,
        "Caliper Status",
        "Why a caliper found what it found. A failed run (bad input, a caliper outside the \
         image with Require Inside) is an invalid result, not a status.",
        vec![
            variant("found", "Found", "An edge (or pair) was found."),
            variant("no_edge", "No Edge", "Nothing reaches Minimum Contrast."),
            variant(
                "wrong_transition",
                "Wrong Transition",
                "Edges reach the contrast, none with the asked transition.",
            ),
            variant(
                "missing_first",
                "Missing First",
                "No edge of the first transition.",
            ),
            variant(
                "missing_second",
                "Missing Second",
                "No edge of the second transition.",
            ),
            variant(
                "no_pair_in_range",
                "No Pair in Range",
                "Both kinds exist, but no pair has a width in the range.",
            ),
        ],
    ));
    r.register_type(TypeDefinition::structure(
        EDGE,
        "Caliper Edge",
        "An edge found by a caliper: where, how far along it, its contrast (signed gradient, \
         gray levels per pixel: positive dark to light) and transition. Drawn as a tick across \
         the caliper.",
        vec![
            def("position", "Position", POINT, "In the image's frame."),
            def(
                "distance",
                "Distance",
                core_types::FLOAT,
                "From the caliper's start along it, image pixels.",
            ),
            def(
                "contrast",
                "Contrast",
                core_types::FLOAT,
                "Gradient at the edge, gray levels per pixel (signed).",
            ),
            def("transition", "Transition", TRANSITION, "Which way it goes."),
            def(
                "direction",
                "Direction",
                ANGLE,
                "The caliper's search direction in the image's frame.",
            ),
            def(
                "half_width",
                "Half Width",
                core_types::FLOAT,
                "Half the projection width, for drawing.",
            ),
        ],
    ));
    r.register_type(TypeDefinition::structure(
        PAIR,
        "Edge Pair",
        "Two edges of a caliper and the width between them (never zero: the second lies \
         after the first).",
        vec![
            def(
                "first",
                "First",
                EDGE,
                "The edge nearer the caliper's start.",
            ),
            def("second", "Second", EDGE, "The other."),
            def(
                "width",
                "Width",
                PIXEL_LENGTH,
                "Between them, in the image's frame.",
            ),
            def("center", "Center", POINT, "Halfway between them."),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        CANDIDATE_STATUS,
        "Candidate Status",
        "What a caliper did with an edge candidate.",
        vec![
            variant(
                "selected",
                "Selected",
                "Reported (alone, or as an edge of the pair).",
            ),
            variant(
                "not_selected",
                "Not Selected",
                "Of the asked transition, but the selection chose another.",
            ),
            variant(
                "wrong_transition",
                "Wrong Transition",
                "The gray value changes the other way.",
            ),
            variant(
                "unpaired",
                "Unpaired",
                "In no pair whose width lies in the range.",
            ),
        ],
    ));
    r.register_type(TypeDefinition::structure(
        PROFILE,
        "Caliper Profile",
        "What a caliper saw and how it judged it: values along the search line (on its centre \
         line, projected across it, smoothed) and their gradient, one per sample from Start \
         to End (NaN where no sample was inside the image), the contrast threshold, where an \
         edge was expected, and every candidate edge with its status. Shown as a plot \
         (ADR 0043).",
        vec![
            def("start", "Start", POINT, "The first sample, image frame."),
            def("end", "End", POINT, "The end of the search line."),
            def(
                "length",
                "Length",
                core_types::FLOAT,
                "Of the search line, pixels.",
            ),
            def(
                "half_width",
                "Half Width",
                core_types::FLOAT,
                "Half the projection width, pixels.",
            ),
            def("step", "Step", core_types::FLOAT, "Pixels between samples."),
            def(
                "center",
                "Centre Line",
                Type::list(core_types::FLOAT.into()),
                "Gray values on the caliper's centre line (not averaged).",
            ),
            def(
                "projected",
                "Projected",
                Type::list(core_types::FLOAT.into()),
                "Gray values averaged across the caliper.",
            ),
            def(
                "smoothed",
                "Smoothed",
                Type::list(core_types::FLOAT.into()),
                "The projected values after the Gaussian.",
            ),
            def(
                "gradient",
                "Gradient",
                Type::list(core_types::FLOAT.into()),
                "Of the smoothed values, gray levels per pixel; positive dark to light.",
            ),
            def(
                "outside",
                "Outside",
                core_types::INT,
                "Samples that fell outside the image.",
            ),
            def(
                "min_contrast",
                "Minimum Contrast",
                core_types::FLOAT,
                "The gradient an edge had to reach.",
            ),
            def(
                "expected",
                "Expected",
                Type::optional(core_types::FLOAT.into()),
                "Where an edge was expected (distance from the start), when the selection used it.",
            ),
            def(
                "candidates",
                "Candidates",
                Type::list(EDGE.into()),
                "Every edge that reached the contrast, in order along the caliper.",
            ),
            def(
                "candidate_status",
                "Candidate Status",
                Type::list(CANDIDATE_STATUS.into()),
                "One per candidate: what the caliper did with it.",
            ),
        ],
    ));
    r.register_plot(PlotDefinition::new(PROFILE, profile_plot));
    r.register_overlay(OverlayDefinition::new(EDGE, edge_overlay));
    r.register_overlay(OverlayDefinition::new(PAIR, pair_overlay));
    r.register_overlay(OverlayDefinition::new(PROFILE, profile_overlay));
}

pub fn register(r: &mut Registrar) -> Result<(), RegistryError> {
    register_types(r);
    r.register_node(
        caliper_inputs(
            NodeDefinition::new(NodeTypeId::from_static("std.caliper.find_edges"), "Caliper")
                .with_description(
                    "Locates edges along a search line with subpixel precision. \
                    Gray values are sampled across the caliper (the projection \
                    width) and averaged into one profile along it, which is \
                    smoothed and differentiated; extrema of the gradient that \
                    reach Minimum Contrast and have the requested Transition \
                    are edges, their position interpolated between samples by \
                    the Subpixel method. Selection returns the first, last or \
                    strongest edge, the one closest to Expected Distance, or \
                    all of them. Without an edge, Status says why (`no_edge`, \
                    `wrong_transition`); Candidates lists every extremum of \
                    either transition, and Profile holds the averaged gray \
                    values for inspection. Codes: `frame-mismatch`, \
                    `roi-outside-image` (Border set to Require Inside, or the \
                    caliper entirely outside), `too-many-samples`, \
                    `pixel-mapping-unsupported`, `unsupported-format`, \
                    `value-out-of-range`.",
                )
                .with_category(CATEGORY),
        )
        .with_input(enum_in("transition", "Transition", TRANSITION, "either"))
        .with_input(enum_in("selection", "Selection", SELECTION, "strongest"))
        .with_input(
            float_in("expected", "Expected Distance", 0.0)
                .with_description("From the start, pixels (Selection Closest)."),
        )
        .with_input(
            input("max_edges", "Maximum Edges", core_types::INT)
                .with_default(Literal::Int(16))
                .with_description("Selection All.")
                .advanced(),
        )
        .with_output(output("edge", "Edge", Type::optional(EDGE.into())))
        .with_output(output("edges", "Edges", Type::list(EDGE.into())))
        .with_output(output("found", "Found", core_types::BOOL))
        .with_output(output("count", "Count", core_types::INT))
        .with_output(output("status", "Status", STATUS))
        .with_output(output("candidates", "Candidates", Type::list(EDGE.into())))
        .with_output(output("profile", "Profile", PROFILE)),
        stateless(find_edges),
    );
    r.register_node(
        caliper_inputs(
            NodeDefinition::new(
                NodeTypeId::from_static("std.caliper.find_pair"),
                "Edge Pair",
            )
            .with_description(
                "Measures the distance between two opposite edges with one \
                caliper: the width of a part, a gap, a bead or a slot. Each \
                edge of the First transition is paired with every later edge \
                of the Second; pairs with a width from Minimum to Maximum \
                Width qualify, and Selection returns one. Width, and Length \
                when the image's frame is calibrated, are absent when no pair \
                qualifies, never zero; Status says why (`missing_first`, \
                `missing_second`, `no_pair_in_range`, `no_edge`). The limits are \
                in image pixels; Width is in units of the image's frame. Codes: \
                `invalid-range` and those of Caliper.",
            )
            .with_category(CATEGORY),
        )
        .with_input(enum_in("first", "First", TRANSITION, "dark_to_light"))
        .with_input(enum_in("second", "Second", TRANSITION, "light_to_dark"))
        .with_input(
            float_in("min_width", "Minimum Width", 0.0)
                .with_description("Image pixels, along the caliper."),
        )
        .with_input(
            float_in("max_width", "Maximum Width", 1e6)
                .with_description("Image pixels, along the caliper."),
        )
        .with_input(
            float_in("nominal", "Nominal Width", 0.0)
                .with_description("Image pixels, along the caliper (Selection Closest)."),
        )
        .with_input(enum_in(
            "selection",
            "Selection",
            PAIR_SELECTION,
            "strongest",
        ))
        .with_input(
            input(
                "calibration",
                "Calibration",
                Type::optional(CALIBRATION.into()),
            )
            .with_default(Literal::Null)
            .with_description("Of the image's frame: gives Length."),
        )
        .with_output(output("pair", "Pair", Type::optional(PAIR.into())))
        .with_output(output(
            "width",
            "Width",
            Type::optional(PIXEL_LENGTH.into()),
        ))
        .with_output(output(
            "length",
            "Length",
            Type::optional(crate::quantities::LENGTH.into()),
        ))
        .with_output(output("found", "Found", core_types::BOOL))
        .with_output(output("pairs", "Pairs", core_types::INT))
        .with_output(output("status", "Status", STATUS))
        .with_output(output("candidates", "Candidates", Type::list(EDGE.into())))
        .with_output(output("profile", "Profile", PROFILE)),
        stateless(find_pair),
    );
    Ok(())
}

// ------------------------------------------------------------------ probes

/// How the calipers of a find tool look for their edge.
#[derive(Clone, Copy)]
pub(crate) struct ProbeSettings {
    min_contrast: f64,
    smoothing: f64,
    step: f64,
    projection_step: f64,
    subpixel: Subpixel,
    transition: Transition,
    selection: Selection,
    /// Build each caliper's profile (diagnostic level Full, ADR 0045).
    profiles: bool,
}

impl ProbeSettings {
    /// Reads the inputs `probe_inputs` declares.
    pub(crate) fn read(ctx: &ExecContext<'_>) -> Result<ProbeSettings, NodeError> {
        let selection = Selection::read(ctx.input_variant("selection")?);
        if selection == Selection::All {
            return Err(NodeError::invalid_input(
                "a find tool takes one edge per caliper: Selection cannot be `all`",
            )
            .with_code("value-out-of-range"));
        }
        Ok(ProbeSettings {
            min_contrast: float_input(ctx, "min_contrast", 0.0, 1e6)?,
            smoothing: float_input(ctx, "smoothing", 0.0, 100.0)?,
            step: float_input(ctx, "sample_step", 0.05, 100.0)?,
            projection_step: float_input(ctx, "projection_step", 0.05, 100.0)?,
            subpixel: Subpixel::read(ctx.input_variant("subpixel")?),
            transition: Transition::read(ctx.input_variant("transition")?),
            selection,
            profiles: ctx.diagnostics() >= ov_core::DiagnosticLevel::Full,
        })
    }
}

/// What a find tool's caliper found.
pub(crate) struct Probe {
    /// The edge in the image's frame, and its signed contrast.
    pub(crate) hit: Option<(P, f64)>,
    /// The caliper as a `std.rotated_rectangle` in the image's frame.
    pub(crate) region: Value,
    /// Its search direction in the image's frame (unit).
    pub(crate) direction: P,
    /// What it saw (`std.caliper_profile`); `None` when it lies outside
    /// the image, or when the run asks for no profiles.
    pub(crate) profile: Option<Value>,
}

/// One caliper (centre, search length, projection width, search angle, in
/// `frame`), placed through the fixture when given. Samples outside the
/// image are left out; a caliper entirely outside finds nothing.
#[allow(clippy::too_many_arguments)]
pub(crate) fn probe(
    image: &Image,
    fixture: Option<&Fixture>,
    frame: &str,
    center: P,
    length: f64,
    width: f64,
    theta: f64,
    bend: f64,
    set: &ProbeSettings,
) -> Result<Probe, NodeError> {
    if image.format() != PixelFormat::Gray8 {
        return Err(NodeError::invalid_input(format!(
            "the image is {:?}; calipers read gray8",
            image.format()
        ))
        .with_code("unsupported-format"));
    }
    let (placed, to_frame) =
        place_parts(frame, center, length, width, theta, bend, fixture, image)?;
    let context = Context {
        placed,
        to_frame,
        frame: image.frame().to_owned(),
    };
    let s = (to_frame.a * to_frame.d - to_frame.b * to_frame.c)
        .abs()
        .sqrt();
    let direction = context.direction();
    let middle = placed.at(placed.length / 2.0, 0.0);
    let (mx, my) = to_frame.apply(middle.x, middle.y);
    let region = Value::structure(
        ROTATED_RECTANGLE,
        vec![
            f("center", point_value(mx, my, image.frame())),
            f("width", Value::Float(placed.length * s)),
            f("height", Value::Float(placed.width * s)),
            f("angle", degrees_value(direction)),
        ],
    );
    let direction = P {
        x: direction.cos(),
        y: direction.sin(),
    };
    let profile = match profile(
        image,
        &placed,
        set.step,
        set.projection_step,
        set.smoothing,
        Border::Clip,
    ) {
        Ok(p) => p,
        Err(e) if e.code.as_deref() == Some("roi-outside-image") => {
            return Ok(Probe {
                hit: None,
                region,
                direction,
                profile: None,
            });
        }
        Err(e) => return Err(e),
    };
    let all = candidates(&profile, set.min_contrast, set.subpixel);
    let edges: Vec<Edge> = all
        .iter()
        .copied()
        .filter(|e| set.transition.accepts(e.contrast))
        .collect();
    let chosen = select(&edges, set.selection, placed.length / 2.0, 1);
    let judged = Judged::edges(
        set.min_contrast,
        Some(placed.length / 2.0),
        &all,
        set.transition,
        &chosen,
    );
    // The profile is diagnostic: the edge does not depend on it.
    let profile = if set.profiles {
        Some(context.profile(&profile, &judged)?)
    } else {
        None
    };
    let hit = chosen.first().map(|e| {
        let p = placed.at(e.distance, 0.0);
        let (x, y) = to_frame.apply(p.x, p.y);
        (P { x, y }, e.contrast)
    });
    Ok(Probe {
        hit,
        region,
        direction,
        profile,
    })
}

/// How the calipers of a width tool (gaps, beads) look for their pair.
#[derive(Clone)]
pub(crate) struct PairSettings {
    min_contrast: f64,
    smoothing: f64,
    step: f64,
    projection_step: f64,
    subpixel: Subpixel,
    rule: PairRule,
    selection: String,
}

impl PairSettings {
    /// Reads the inputs `pair_probe_inputs` declares. Widths are in the
    /// image's frame units; the rule compares in caliper pixels, so they
    /// are converted per caliper.
    pub(crate) fn read(ctx: &ExecContext<'_>) -> Result<PairSettings, NodeError> {
        let min_width = float_input(ctx, "min_width", 0.0, 1e6)?;
        let max_width = float_input(ctx, "max_width", 0.0, 1e6)?;
        if max_width < min_width {
            return Err(
                NodeError::invalid_input("Maximum Width is below Minimum Width")
                    .with_code("invalid-range"),
            );
        }
        Ok(PairSettings {
            min_contrast: float_input(ctx, "min_contrast", 0.0, 1e6)?,
            smoothing: float_input(ctx, "smoothing", 0.0, 100.0)?,
            step: float_input(ctx, "sample_step", 0.05, 100.0)?,
            projection_step: float_input(ctx, "projection_step", 0.05, 100.0)?,
            subpixel: Subpixel::read(ctx.input_variant("subpixel")?),
            rule: PairRule {
                first: Transition::read(ctx.input_variant("first")?),
                second: Transition::read(ctx.input_variant("second")?),
                min_width,
                max_width,
                nominal: ctx.input("nominal")?,
            },
            selection: ctx.input_variant("selection")?.to_owned(),
        })
    }
}

/// What a width tool's caliper found: the pair in the image's frame.
pub(crate) struct PairProbe {
    /// First and second edge, and the width in the image's frame units.
    pub(crate) pair: Option<(P, P, f64)>,
    /// `found`, or why not (`std.caliper_status`).
    pub(crate) state: &'static str,
    /// The caliper as a `std.rotated_rectangle` in the image's frame.
    pub(crate) region: Value,
}

/// One caliper looking for a pair; like [`probe`]. A caliper outside the
/// image finds nothing (`no_edge`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn probe_pair(
    image: &Image,
    fixture: Option<&Fixture>,
    frame: &str,
    center: P,
    length: f64,
    width: f64,
    theta: f64,
    set: &PairSettings,
) -> Result<PairProbe, NodeError> {
    if image.format() != PixelFormat::Gray8 {
        return Err(NodeError::invalid_input(format!(
            "the image is {:?}; calipers read gray8",
            image.format()
        ))
        .with_code("unsupported-format"));
    }
    let (placed, to_frame) = place_parts(frame, center, length, width, theta, 0.0, fixture, image)?;
    let context = Context {
        placed,
        to_frame,
        frame: image.frame().to_owned(),
    };
    let s = (to_frame.a * to_frame.d - to_frame.b * to_frame.c)
        .abs()
        .sqrt();
    let middle = placed.at(placed.length / 2.0, 0.0);
    let (mx, my) = to_frame.apply(middle.x, middle.y);
    let region = Value::structure(
        ROTATED_RECTANGLE,
        vec![
            f("center", point_value(mx, my, image.frame())),
            f("width", Value::Float(placed.length * s)),
            f("height", Value::Float(placed.width * s)),
            f("angle", degrees_value(context.direction())),
        ],
    );
    let profile = match profile(
        image,
        &placed,
        set.step,
        set.projection_step,
        set.smoothing,
        Border::Clip,
    ) {
        Ok(p) => p,
        Err(e) if e.code.as_deref() == Some("roi-outside-image") => {
            return Ok(PairProbe {
                pair: None,
                state: "no_edge",
                region,
            });
        }
        Err(e) => return Err(e),
    };
    let all = candidates(&profile, set.min_contrast, set.subpixel);
    let rule = PairRule {
        min_width: set.rule.min_width / s,
        max_width: set.rule.max_width / s,
        nominal: set.rule.nominal / s,
        ..set.rule
    };
    let (_, chosen, state) = choose_pair(&all, &rule, &set.selection);
    let pair = chosen.map(|p| {
        let at = |d: f64| {
            let q = placed.at(d, 0.0);
            let (x, y) = to_frame.apply(q.x, q.y);
            P { x, y }
        };
        (at(p.first.distance), at(p.second.distance), p.width() * s)
    });
    Ok(PairProbe {
        pair,
        state,
        region,
    })
}

/// The inputs of a width tool's calipers (after its path and fixture).
pub(crate) fn pair_probe_inputs(definition: NodeDefinition) -> NodeDefinition {
    definition
        .with_input(
            float_in("min_contrast", "Minimum Contrast", 10.0)
                .with_description("Least gradient of an edge, gray levels per pixel."),
        )
        .with_input(
            enum_in("first", "First Edge", TRANSITION, "either")
                .with_description("The transition of the first edge along the search."),
        )
        .with_input(
            enum_in("second", "Second Edge", TRANSITION, "either")
                .with_description("The transition of the second edge."),
        )
        .with_input(
            float_in("min_width", "Minimum Width", 0.0).with_description(
                "Pairs narrower than this (frame units) are not candidates — not a tolerance.",
            ),
        )
        .with_input(
            float_in("max_width", "Maximum Width", 1e6)
                .with_description("Pairs wider than this are not candidates."),
        )
        .with_input(
            enum_in("selection", "Pair Selection", PAIR_SELECTION, "strongest")
                .with_description("Which pair each caliper reports (closest uses Nominal)."),
        )
        .with_input(
            float_in("nominal", "Nominal", 0.0)
                .with_description("The expected width, for selection Closest.")
                .advanced(),
        )
        .with_input(
            float_in("smoothing", "Smoothing", 1.0)
                .with_description("Gaussian σ along each caliper, pixels; 0: none.")
                .advanced(),
        )
        .with_input(
            float_in("sample_step", "Sample Step", 0.5)
                .with_description("Pixels between samples along a caliper.")
                .advanced(),
        )
        .with_input(
            float_in("projection_step", "Projection Step", 1.0)
                .with_description("Pixels between the samples averaged across a caliper.")
                .advanced(),
        )
        .with_input(enum_in("subpixel", "Subpixel", SUBPIXEL, "centroid").advanced())
}

/// The inputs of a find tool's calipers (after its region and fixture).
pub(crate) fn probe_inputs(definition: NodeDefinition) -> NodeDefinition {
    definition
        .with_input(
            float_in("min_contrast", "Minimum Contrast", 10.0)
                .with_description("Least gradient of an edge, gray levels per pixel."),
        )
        .with_input(enum_in("transition", "Transition", TRANSITION, "either"))
        .with_input(
            enum_in("selection", "Selection", SELECTION, "strongest").with_description(
                "Which edge each caliper reports: first, last, strongest, or closest to the \
                 expected shape (the caliper's middle). `all` acts as First.",
            ),
        )
        .with_input(
            float_in("smoothing", "Smoothing", 1.0)
                .with_description("Gaussian σ along each caliper, pixels; 0: none.")
                .advanced(),
        )
        .with_input(
            float_in("sample_step", "Sample Step", 0.5)
                .with_description("Pixels between samples along a caliper.")
                .advanced(),
        )
        .with_input(
            float_in("projection_step", "Projection Step", 1.0)
                .with_description("Pixels between the samples averaged across a caliper.")
                .advanced(),
        )
        .with_input(enum_in("subpixel", "Subpixel", SUBPIXEL, "centroid").advanced())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frames::TRANSFORM;
    use crate::test_support::run_node;
    use ov_core::PortId;

    use crate::test_support::render;

    fn rect(cx: f64, cy: f64, length: f64, width: f64, degrees: f64, frame: &str) -> Value {
        Value::structure(
            ROTATED_RECTANGLE,
            vec![
                f("center", point_value(cx, cy, frame)),
                f("width", Value::Float(length)),
                f("height", Value::Float(width)),
                f("angle", degrees_value(degrees.to_radians())),
            ],
        )
    }

    fn variant(ty: TypeId, id: &'static str) -> Value {
        Value::enumeration(ty, VariantId::from_static(id))
    }

    fn out<'a>(o: &'a [(PortId, Value)], port: &str) -> &'a Value {
        &o.iter().find(|(p, _)| p.as_str() == port).unwrap().1
    }

    fn state(o: &[(PortId, Value)]) -> String {
        out(o, "status")
            .as_enum()
            .unwrap()
            .variant()
            .as_str()
            .to_owned()
    }

    fn xy(edge: &Value) -> (f64, f64) {
        let p = field(edge, "position").unwrap();
        (
            number(field(p, "x").unwrap()).unwrap(),
            number(field(p, "y").unwrap()).unwrap(),
        )
    }

    fn edges(o: &[(PortId, Value)]) -> Vec<(f64, f64)> {
        out(o, "edges")
            .as_list()
            .unwrap()
            .items()
            .iter()
            .map(xy)
            .collect()
    }

    fn caliper(
        image: &Image,
        region: Value,
        extra: &[(&'static str, Value)],
    ) -> Vec<(PortId, Value)> {
        let mut inputs = vec![("image", Value::Image(image.clone())), ("region", region)];
        inputs.extend(extra.iter().cloned());
        run_node("std.caliper.find_edges", &inputs).unwrap()
    }

    #[test]
    fn a_step_edge_is_found_to_a_small_fraction_of_a_pixel() {
        for e in [40.0, 40.25, 40.5, 40.73, 41.1] {
            let image = render(80, 40, 30.0, 200.0, |x, _| x >= e);
            let o = caliper(&image, rect(40.0, 20.0, 40.0, 10.0, 0.0, "image"), &[]);
            assert_eq!(state(&o), "found");
            let (x, y) = edges(&o)[0];
            assert!((x - e).abs() < 0.025, "{x} for {e}");
            assert!((y - 20.0).abs() < 1e-9);
            let edge = &out(&o, "edges").as_list().unwrap().items()[0];
            assert_eq!(
                field(edge, "transition")
                    .unwrap()
                    .as_enum()
                    .unwrap()
                    .variant()
                    .as_str(),
                "dark_to_light"
            );
            // The gradient of a 170-level step, blurred by σ 1 px.
            let contrast = number(field(edge, "contrast").unwrap()).unwrap();
            assert!(contrast > 40.0 && contrast < 80.0, "{contrast}");
        }
    }

    #[test]
    #[ignore = "exploration: prints the error of each subpixel method"]
    fn subpixel_methods_compared() {
        for method in ["parabola", "gaussian", "centroid"] {
            for sigma in [0.0, 0.5, 1.0, 2.0] {
                for step in [0.25, 0.5, 1.0] {
                    let mut worst = 0.0f64;
                    let mut bias = 0.0;
                    let n = 40;
                    for k in 0..n {
                        let e = 40.0 + k as f64 / n as f64;
                        let image = render(80, 20, 30.0, 200.0, |x, _| x >= e);
                        let o = caliper(
                            &image,
                            rect(40.3, 10.0, 40.0, 6.0, 0.0, "image"),
                            &[
                                ("subpixel", variant(SUBPIXEL, method)),
                                ("smoothing", Value::Float(sigma)),
                                ("sample_step", Value::Float(step)),
                            ],
                        );
                        let d = edges(&o)[0].0 - e;
                        worst = worst.max(d.abs());
                        bias += d / n as f64;
                    }
                    println!("{method} σ {sigma} step {step}: worst {worst:.4} bias {bias:.4}");
                }
            }
        }
    }

    #[test]
    fn a_turned_caliper_finds_a_turned_edge() {
        // An edge through (50, 40) whose normal is at 37°.
        let (s, c) = 37f64.to_radians().sin_cos();
        let image = render(100, 80, 200.0, 40.0, |x, y| {
            (x - 50.0) * c + (y - 40.0) * s >= 0.0
        });
        let o = caliper(&image, rect(48.0, 38.5, 30.0, 8.0, 37.0, "image"), &[]);
        let (x, y) = edges(&o)[0];
        let distance = (x - 50.0) * c + (y - 40.0) * s;
        assert!(distance.abs() < 0.05, "{distance}");
        let edge = &out(&o, "edges").as_list().unwrap().items()[0];
        assert_eq!(
            field(edge, "transition")
                .unwrap()
                .as_enum()
                .unwrap()
                .variant()
                .as_str(),
            "light_to_dark"
        );
    }

    #[test]
    fn transitions_and_selection_choose_among_edges() {
        // Edges at 20 (up), 35 (down, stronger) and 50 (up).
        let image = render(80, 30, 40.0, 0.0, |_, _| false);
        let mut data = image.data().to_vec();
        for y in 0..30 {
            for x in 0..80usize {
                data[y * 80 + x] = match x {
                    0..20 => 40,
                    20..35 => 200,
                    35..50 => 20,
                    _ => 120,
                };
            }
        }
        let image = Image::from_vec(80, 30, PixelFormat::Gray8, data).unwrap();
        let region = || rect(40.0, 15.0, 70.0, 6.0, 0.0, "image");
        let x_of = |o: &[(PortId, Value)]| edges(o).iter().map(|p| p.0).collect::<Vec<_>>();
        let near = |v: &[f64], want: &[f64]| {
            v.len() == want.len() && v.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.1)
        };
        let all = caliper(
            &image,
            region(),
            &[("selection", variant(SELECTION, "all"))],
        );
        assert!(near(&x_of(&all), &[20.0, 35.0, 50.0]), "{:?}", x_of(&all));
        let rising = caliper(
            &image,
            region(),
            &[
                ("selection", variant(SELECTION, "all")),
                ("transition", variant(TRANSITION, "dark_to_light")),
            ],
        );
        assert!(near(&x_of(&rising), &[20.0, 50.0]));
        for (selection, want) in [("first", 20.0), ("last", 50.0), ("strongest", 35.0)] {
            let o = caliper(
                &image,
                region(),
                &[("selection", variant(SELECTION, selection))],
            );
            assert!(near(&x_of(&o), &[want]), "{selection}: {:?}", x_of(&o));
        }
        // Expected distance 18 from the start at x = 5 (x = 23): of the rising
        // edges, the one at 20.
        let closest = caliper(
            &image,
            region(),
            &[
                ("selection", variant(SELECTION, "closest")),
                ("expected", Value::Float(18.0)),
                ("transition", variant(TRANSITION, "dark_to_light")),
            ],
        );
        assert!(near(&x_of(&closest), &[20.0]), "{:?}", x_of(&closest));
        // Only a rise asked for where the only edge falls.
        let falling = render(60, 20, 200.0, 30.0, |x, _| x >= 30.0);
        let o = caliper(
            &falling,
            rect(30.0, 10.0, 40.0, 4.0, 0.0, "image"),
            &[("transition", variant(TRANSITION, "dark_to_light"))],
        );
        assert_eq!(state(&o), "wrong_transition");
        assert!(optional(out(&o, "edge")).is_none());
        let flat = render(60, 20, 90.0, 90.0, |_, _| true);
        assert_eq!(
            state(&caliper(
                &flat,
                rect(30.0, 10.0, 40.0, 4.0, 0.0, "image"),
                &[]
            )),
            "no_edge"
        );
    }

    #[test]
    fn the_profile_is_what_the_caliper_saw() {
        let image = render(60, 20, 50.0, 150.0, |x, _| x >= 30.0);
        let o = caliper(
            &image,
            rect(30.0, 10.0, 20.0, 4.0, 0.0, "image"),
            &[
                ("sample_step", Value::Float(1.0)),
                ("smoothing", Value::Float(0.0)),
            ],
        );
        let profile = out(&o, "profile");
        let raw: Vec<f64> = field(profile, "projected")
            .unwrap()
            .as_list()
            .unwrap()
            .items()
            .iter()
            .map(|v| number(v).unwrap())
            .collect();
        // 21 samples from x = 20 to 40 (pixel centres at .5: bilinear).
        assert_eq!(raw.len(), 21);
        assert!((raw[0] - 50.0).abs() < 1e-9 && (raw[20] - 150.0).abs() < 1e-9);
        assert!(
            (raw[10] - 100.0).abs() < 1e-9,
            "x = 30 lies between two pixel centres"
        );
        let gradient = field(profile, "gradient")
            .unwrap()
            .as_list()
            .unwrap()
            .items();
        assert!(
            number(&gradient[0]).unwrap().is_nan(),
            "no neighbour before the first sample"
        );
        assert_eq!(number(field(profile, "outside").unwrap()).unwrap(), 0.0);
    }

    /// The plot of a profile shows the caliper's own numbers: its series
    /// are the profile's lists, its markers the candidates with what the
    /// caliper did with each, its levels the threshold, and its x axis
    /// lies on the caliper.
    #[test]
    fn the_plot_of_a_profile_is_what_the_caliper_computed() {
        // A bright bar from x = 20 to 30: a rising edge, then a falling one.
        let image = render(60, 20, 40.0, 200.0, |x, _| (20.0..30.0).contains(&x));
        let o = caliper(
            &image,
            rect(30.0, 10.0, 40.0, 6.0, 0.0, "image"),
            &[
                ("transition", variant(TRANSITION, "light_to_dark")),
                ("selection", variant(SELECTION, "closest")),
                ("expected", Value::Float(18.0)),
            ],
        );
        let profile = out(&o, "profile");
        let registry = crate::test_support::registry();
        let entries = registry.plot_entries(profile);
        assert_eq!(entries.len(), 1);
        let plot = registry.plot_of(profile, 0).unwrap();
        let list = |name: &str| -> Vec<Option<f64>> {
            field(profile, name)
                .unwrap()
                .as_list()
                .unwrap()
                .items()
                .iter()
                .map(|v| Some(number(v).unwrap()).filter(|x| x.is_finite()))
                .collect()
        };
        let series = |id: &str| plot.series.iter().find(|s| s.id == id).unwrap();
        assert_eq!(series("projected").y, list("projected"));
        assert_eq!(series("gradient").y, list("gradient"));
        assert_eq!(series("center").y, list("center"));
        assert!(series("center").hidden && !series("smoothed").hidden);
        assert_eq!(series("gradient").side, PlotSide::Right);
        assert_eq!(
            plot.levels.iter().map(|l| l.value).collect::<Vec<_>>(),
            vec![10.0, -10.0]
        );
        // Two candidates: the rising edge has the wrong transition, the
        // falling one is selected; and the expected position.
        let accepted: Vec<&PlotMarker> = plot
            .markers
            .iter()
            .filter(|m| m.state == MarkerState::Accepted)
            .collect();
        let rejected: Vec<&PlotMarker> = plot
            .markers
            .iter()
            .filter(|m| m.state == MarkerState::Rejected)
            .collect();
        assert_eq!(
            (accepted.len(), rejected.len()),
            (1, 1),
            "{:?}",
            plot.markers
        );
        let edge = optional(out(&o, "edge")).unwrap();
        assert_eq!(
            accepted[0].x,
            number(field(edge, "distance").unwrap()).unwrap()
        );
        assert_eq!(rejected[0].detail.as_deref(), Some("wrong transition"));
        assert!((accepted[0].x - 20.0).abs() < 0.05 && (rejected[0].x - 10.0).abs() < 0.05);
        assert!(
            plot.markers
                .iter()
                .any(|m| m.state == MarkerState::Expected && m.x == 18.0)
        );
        // The x axis on the image: distance 20 is the falling edge at x = 30.
        let along = plot.along.unwrap();
        let at = along.at(accepted[0].x);
        assert!(
            (at[0] - 30.0).abs() < 0.05 && (at[1] - 10.0).abs() < 1e-9,
            "{at:?}"
        );
        assert!((along.half_width - 3.0).abs() < 1e-9);
    }

    #[test]
    fn samples_outside_the_image_are_clipped_or_refused() {
        let image = render(40, 20, 30.0, 200.0, |x, _| x >= 20.0);
        let region = || rect(10.0, 10.0, 40.0, 4.0, 0.0, "image");
        let o = caliper(&image, region(), &[]);
        assert_eq!(state(&o), "found");
        assert!((edges(&o)[0].0 - 20.0).abs() < 0.05);
        let outside = number(field(out(&o, "profile"), "outside").unwrap()).unwrap();
        assert!(outside > 0.0);
        let error = run_node(
            "std.caliper.find_edges",
            &[
                ("image", Value::Image(image)),
                ("region", region()),
                ("border", variant(BORDER, "require_inside")),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("roi-outside-image"));
    }

    fn fixture(image: &Image, x: f64, y: f64, degrees: f64) -> Value {
        let pose = Value::structure(
            TRANSFORM,
            vec![
                f("from", Value::String("part".into())),
                f("to", Value::String("image".into())),
                f("x", Value::Float(x)),
                f("y", Value::Float(y)),
                f("angle", degrees_value(degrees.to_radians())),
                f("scale", Value::Float(1.0)),
            ],
        );
        run_node(
            "std.fixture.found_in",
            &[("pose", pose), ("image", Value::Image(image.clone()))],
        )
        .unwrap()
        .remove(0)
        .1
    }

    #[test]
    fn a_caliper_in_a_fixture_s_frame_follows_the_part() {
        // A part whose own x axis is turned 30°: an edge at u = 12 of it.
        let (s, c) = 30f64.to_radians().sin_cos();
        let (px, py) = (60.0, 45.0);
        let image = render(120, 90, 40.0, 210.0, |x, y| {
            let u = (x - px) * c + (y - py) * s;
            u >= 12.0
        });
        let fixture = fixture(&image, px, py, 30.0);
        let o = caliper(
            &image,
            rect(10.0, 0.0, 20.0, 6.0, 0.0, "part"),
            &[("fixture", Value::some(fixture))],
        );
        let (x, y) = edges(&o)[0];
        let u = (x - px) * c + (y - py) * s;
        let v = -(x - px) * s + (y - py) * c;
        assert!((u - 12.0).abs() < 0.05 && v.abs() < 1e-6, "({u}, {v})");
        // Without the fixture the frames differ.
        let error = run_node(
            "std.caliper.find_edges",
            &[
                ("image", Value::Image(image)),
                ("region", rect(10.0, 0.0, 20.0, 6.0, 0.0, "part")),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("frame-mismatch"));
    }

    fn pair(image: &Image, extra: &[(&'static str, Value)]) -> Vec<(PortId, Value)> {
        let mut inputs = vec![
            ("image", Value::Image(image.clone())),
            ("region", rect(50.0, 15.0, 80.0, 8.0, 0.0, "image")),
        ];
        inputs.extend(extra.iter().cloned());
        run_node("std.caliper.find_pair", &inputs).unwrap()
    }

    fn width(o: &[(PortId, Value)]) -> Option<f64> {
        optional(out(o, "width")).map(|w| w.as_quantity().unwrap().magnitude())
    }

    #[test]
    fn an_edge_pair_measures_a_width_and_never_a_zero_one() {
        // A bright bar from 30.4 to 51.1 (20.7 wide) and one from 62 to 70.
        let image = render(100, 30, 40.0, 200.0, |x, _| {
            (30.4..51.1).contains(&x) || (62.0..70.0).contains(&x)
        });
        let strongest = pair(&image, &[]);
        assert_eq!(state(&strongest), "found");
        let both = number(out(&strongest, "pairs")).unwrap();
        assert!(both >= 3.0, "{both}: (30,51), (30,70), (62,70)");
        let nominal = pair(
            &image,
            &[
                ("selection", variant(PAIR_SELECTION, "closest")),
                ("nominal", Value::Float(20.0)),
            ],
        );
        assert!(
            (width(&nominal).unwrap() - 20.7).abs() < 0.06,
            "{:?}",
            width(&nominal)
        );
        let narrow = pair(
            &image,
            &[("selection", variant(PAIR_SELECTION, "narrowest"))],
        );
        assert!((width(&narrow).unwrap() - 8.0).abs() < 0.06);
        // A range nothing fits: no width at all, not 0.
        let none = pair(
            &image,
            &[
                ("min_width", Value::Float(25.0)),
                ("max_width", Value::Float(30.0)),
            ],
        );
        assert_eq!(state(&none), "no_pair_in_range");
        assert!(width(&none).is_none() && !matches!(out(&none, "found"), Value::Bool(true)));
        // A dark gap is light-to-dark then dark-to-light: in this image the
        // background between the bars (51.1 to 62).
        let gap = pair(
            &image,
            &[
                ("first", variant(TRANSITION, "light_to_dark")),
                ("second", variant(TRANSITION, "dark_to_light")),
            ],
        );
        assert!(
            (width(&gap).unwrap() - 10.9).abs() < 0.06,
            "{:?}",
            width(&gap)
        );
        // A single edge: the second kind is missing.
        let step = render(100, 30, 40.0, 200.0, |x, _| x >= 50.0);
        assert_eq!(state(&pair(&step, &[])), "missing_second");
    }

    #[test]
    fn a_calibrated_pair_gives_a_length() {
        let image = render(100, 30, 40.0, 200.0, |x, _| (30.0..50.0).contains(&x));
        let calibration: ov_core::Literal =
            ov_core::serde_json::from_str(r#"{"pixel_size": {"value": 0.05, "unit": "mm"}}"#)
                .unwrap();
        let mut registry = ov_core::Registry::with_core().unwrap();
        registry.load(&crate::StdExtension).unwrap();
        let calibration = registry
            .value_from_literal(&calibration, &CALIBRATION.into())
            .unwrap();
        let o = pair(&image, &[("calibration", Value::some(calibration))]);
        let length = optional(out(&o, "length")).unwrap().as_quantity().unwrap();
        assert!(
            (length.base_value() - 0.001).abs() < 5e-6,
            "{}",
            length.base_value()
        );
        // A calibration of another frame gives no length: the run fails.
        let other: ov_core::Literal = ov_core::serde_json::from_str(
            r#"{"frame": "stage", "pixel_size": {"value": 0.05, "unit": "mm"}}"#,
        )
        .unwrap();
        let other = registry
            .value_from_literal(&other, &CALIBRATION.into())
            .unwrap();
        let error = run_node(
            "std.caliper.find_pair",
            &[
                ("image", Value::Image(image.clone())),
                ("region", rect(50.0, 15.0, 80.0, 8.0, 0.0, "image")),
                ("calibration", Value::some(other)),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("calibration-mismatch"));
        // Without a calibration: a width in pixels, no length.
        let o = pair(&image, &[]);
        assert!(width(&o).is_some() && optional(out(&o, "length")).is_none());
    }
}
