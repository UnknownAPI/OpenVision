//! Find tools: calipers spread along an expected shape, one edge each, and
//! a robust fit of the edges found (`fitting`).
//!
//! - `std.find.line`: calipers across a rotated rectangle (the line runs
//!   along its width; each caliper searches across, the height).
//! - `std.find.circle`: radial calipers on a circle (or an arc of it).
//! - `std.find.ellipse`: radial calipers on an ellipse (rays from its
//!   centre).
//! - `std.find.rectangle`: calipers on the four sides of a rotated
//!   rectangle, a line fitted to each side, the rectangle from the four.
//!
//! The expected shape is in the image's frame or a fixture's; what is found
//! is in the image's frame. A caliper that finds no edge contributes no
//! point; too few points, degenerate points or too few inliers give no
//! geometry and a status (`std.fit_status`).

use std::f64::consts::PI;

use ov_core::{
    EnumVariant, ExecContext, Image, InputDefinition, Literal, NodeDefinition, NodeError,
    NodeTypeId, OutputDefinition, PortId, Registrar, RegistryError, Type, TypeDefinition, TypeId,
    Value, VariantId, core_types, stateless,
};

use crate::caliper::{PROFILE, ProbeSettings, probe, probe_inputs};
use crate::fitting::{
    ELLIPSE, Failure, Fit, Kind, Model, STATUS, fit, fit_inputs, fit_outputs, model_value,
    point_value, read_settings, set_fit_outputs,
};
use crate::fixtures::{FIXTURE, Fixture};
use crate::geometry::{CIRCLE, LINE, P, POINT, ROTATED_RECTANGLE, as_p};
use crate::pattern::{f, field, number, optional, text};
use crate::quantities::degrees_value;

pub const RADIAL: TypeId = TypeId::from_static("std.search_direction");

const CATEGORY: &str = "Find";
/// Most calipers of one tool.
const MAX_CALIPERS: i64 = 1_000;

/// One caliper to place: centre, search length, projection width and
/// search angle, in the region's frame.
struct Spec {
    center: P,
    length: f64,
    width: f64,
    theta: f64,
    /// How the samples across bend to follow the expected outline (see
    /// `caliper::Placed::bend`); 0 for a straight outline.
    bend: f64,
}

/// What a set of calipers found.
struct Found {
    points: Vec<P>,
    regions: Vec<Value>,
    /// Search direction (image frame) of each caliper.
    directions: Vec<P>,
    /// What each caliper saw (absent outside the image).
    profiles: Vec<Value>,
}

struct Common {
    image: Image,
    fixture: Option<Fixture>,
    probe: ProbeSettings,
}

impl Common {
    fn read(ctx: &ExecContext<'_>) -> Result<Common, NodeError> {
        let image: Image = ctx.input("image")?;
        let fixture = match optional(ctx.input_value("fixture")?) {
            Some(v) => Some(Fixture::read(v).map_err(NodeError::internal)?),
            None => None,
        };
        Ok(Common {
            image,
            fixture,
            probe: ProbeSettings::read(ctx)?,
        })
    }

    /// Where a point and a direction of the expected shape's frame are in
    /// the image's frame, and the scale between them (1 without a
    /// fixture).
    fn expected(&self, p: P, u: P) -> Result<(P, P, f64), NodeError> {
        match &self.fixture {
            Some(fixture) => {
                let pose = fixture.pose_for(&self.image)?;
                Ok((
                    pose.point(p),
                    pose.vector(u).scale(1.0 / pose.scale),
                    pose.scale,
                ))
            }
            None => Ok((p, u, 1.0)),
        }
    }

    fn run(&self, frame: &str, specs: &[Spec], ctx: &ExecContext<'_>) -> Result<Found, NodeError> {
        let mut found = Found {
            points: Vec::new(),
            regions: Vec::with_capacity(specs.len()),
            directions: Vec::with_capacity(specs.len()),
            profiles: Vec::with_capacity(specs.len()),
        };
        for (i, s) in specs.iter().enumerate() {
            if i % 16 == 0 && ctx.cancellation().is_cancelled() {
                return Err(NodeError::cancelled());
            }
            let p = probe(
                &self.image,
                self.fixture.as_ref(),
                frame,
                s.center,
                s.length,
                s.width,
                s.theta,
                s.bend,
                &self.probe,
            )?;
            if let Some((point, _)) = p.hit {
                found.points.push(point);
            }
            found.regions.push(p.region);
            found.directions.push(p.direction);
            found.profiles.push(match p.profile {
                Some(profile) => Value::some(profile),
                None => Value::none(PROFILE.into()),
            });
        }
        Ok(found)
    }
}

fn count_input(ctx: &ExecContext<'_>, port: &str) -> Result<usize, NodeError> {
    let n: i64 = ctx.input(port)?;
    if !(1..=MAX_CALIPERS).contains(&n) {
        return Err(NodeError::invalid_input(format!(
            "`{port}` is {n}, outside 1 to {MAX_CALIPERS}"
        ))
        .with_code("value-out-of-range"));
    }
    Ok(n as usize)
}

fn positive(ctx: &ExecContext<'_>, port: &str, allow_zero: bool) -> Result<f64, NodeError> {
    let v: f64 = ctx.input(port)?;
    if !(v.is_finite() && (v > 0.0 || (allow_zero && v == 0.0)) && v <= 1e6) {
        return Err(
            NodeError::invalid_input(format!("`{port}` is {v}, not a positive length"))
                .with_code("value-out-of-range"),
        );
    }
    Ok(v)
}

/// The angle of a rotated rectangle or ellipse, radians.
fn angle_of(value: &Value) -> Result<f64, NodeError> {
    field(value, "angle")?
        .as_quantity()
        .map(|a| a.base_value())
        .ok_or_else(|| NodeError::internal("no angle"))
}

fn inward(ctx: &ExecContext<'_>) -> Result<bool, NodeError> {
    Ok(ctx.input_variant("direction")? == "inward")
}

fn invalid_region(message: &str) -> NodeError {
    NodeError::invalid_input(message.to_owned()).with_code("invalid-region")
}

fn points_list(points: &[P], frame: &str) -> Result<Value, NodeError> {
    crate::geometry::xy_list(POINT, points, frame)
}

/// The profiles output: empty below diagnostic level Full (ADR 0045).
fn profiles_list(ctx: &ExecContext<'_>, profiles: Vec<Value>) -> Result<Value, NodeError> {
    let profiles = if ctx.diagnostics() >= ov_core::DiagnosticLevel::Full {
        profiles
    } else {
        Vec::new()
    };
    Value::list(Type::optional(PROFILE.into()), profiles)
        .map_err(|e| NodeError::internal(e.to_string()))
}

fn regions_list(regions: Vec<Value>) -> Result<Value, NodeError> {
    Value::list(ROTATED_RECTANGLE.into(), regions).map_err(|e| NodeError::internal(e.to_string()))
}

/// Fits `kind` to what the calipers found and sets the shared outputs.
/// An optional non-negative limit of a find tool, or `automatic`.
fn limit(ctx: &ExecContext<'_>, port: &str, automatic: f64) -> Result<f64, NodeError> {
    match optional(ctx.input_value(port)?) {
        None => Ok(automatic),
        Some(v) => {
            let x = number(v)?;
            if x.is_finite() && x >= 0.0 {
                Ok(x)
            } else {
                Err(
                    NodeError::invalid_input(format!("{port} must be a finite number ≥ 0"))
                        .with_code("value-out-of-range"),
                )
            }
        }
    }
}

/// The fraction of calipers that must give an inlier edge (0 to 1).
fn min_support(ctx: &ExecContext<'_>) -> Result<f64, NodeError> {
    let s: f64 = ctx.input("min_support")?;
    if (0.0..=1.0).contains(&s) {
        Ok(s)
    } else {
        Err(NodeError::invalid_input("Minimum Support must be 0 to 1")
            .with_code("value-out-of-range"))
    }
}

/// Where a line crosses the line through `e` along `n`: the signed
/// distance from `e`, or `None` when they are (nearly) parallel.
fn crossing_offset(line: &Model, e: P, n: P) -> Option<f64> {
    let Model::Line { x, y, dx, dy } = *line else {
        return None;
    };
    let nl = P { x: -dy, y: dx };
    let denom = n.dot(nl);
    if denom.abs() < 1e-9 {
        return None;
    }
    Some((P { x, y }.sub(e)).dot(nl) / denom)
}

/// Whether a line stays within `band` of the expected line through `c`
/// along `u` at the outer calipers (`reach` from `c` each way).
fn line_in_band(line: &Model, c: P, u: P, reach: f64, band: f64) -> bool {
    let n = P { x: -u.y, y: u.x };
    [-1.0, 1.0].iter().all(|s| {
        crossing_offset(line, c.add(u.scale(s * reach)), n).is_some_and(|t| t.abs() <= band)
    })
}

fn finish(
    ctx: &mut ExecContext<'_>,
    kind: Kind,
    found: Found,
    calipers: usize,
    orient: impl Fn(Model) -> Model,
    plausible: impl Fn(&Model) -> Option<Failure>,
) -> Result<(), NodeError> {
    let frame = ctx.input::<Image>("image")?.frame().to_owned();
    let settings = read_settings(ctx, kind)?;
    let support_needed = min_support(ctx)?;
    let weighted: Vec<(f64, f64, f64)> = found.points.iter().map(|p| (p.x, p.y, 1.0)).collect();
    let cancel = ctx.cancellation().clone();
    let result = fit(kind, &weighted, &settings, &|| cancel.is_cancelled())?.map(|fit| Fit {
        model: orient(fit.model),
        ..fit
    });
    // A fit of the points is not yet the feature: it must be plausible
    // against the expected shape (D4). A rejected fit stays visible for
    // diagnosis, never as the result.
    let support = match &result {
        Ok(fit) => fit.inlier.iter().filter(|i| **i).count() as f64 / calipers.max(1) as f64,
        Err(_) => 0.0,
    };
    let (result, rejected) = match result {
        Ok(fit) => match plausible(&fit.model) {
            Some(failure) => (Err(failure), Some(fit.model)),
            None if support < support_needed => {
                (Err(Failure::InsufficientSupport), Some(fit.model))
            }
            None => (Ok(fit), None),
        },
        Err(e) => (Err(e), None),
    };
    let ty = match kind {
        Kind::Line => LINE,
        Kind::Circle => CIRCLE,
        Kind::Ellipse => ELLIPSE,
    };
    ctx.set_output(
        "rejected",
        match rejected {
            Some(m) => Value::some(model_value(&m, &frame)),
            None => Value::none(ty.into()),
        },
    )?;
    ctx.set_output("support", Value::Float(support))?;
    let pairs: Vec<(f64, f64)> = found.points.iter().map(|p| (p.x, p.y)).collect();
    set_fit_outputs(ctx, kind, &pairs, &frame, &result)?;
    ctx.set_output("points", points_list(&found.points, &frame)?)?;
    ctx.set_output("found_count", Value::Int(found.points.len() as i64))?;
    let profiles = profiles_list(ctx, found.profiles)?;
    ctx.set_output("profiles", profiles)?;
    ctx.set_output("calipers", regions_list(found.regions)?)
}

// -------------------------------------------------------------------- line

fn find_line(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let common = Common::read(ctx)?;
    let region = ctx.input_value("region")?.clone();
    let center = field(&region, "center")?;
    let frame = text(field(center, "frame")?)?;
    let c = as_p(center)?;
    let extent = number(field(&region, "width")?)?;
    let search = number(field(&region, "height")?)?;
    let theta = angle_of(&region)?;
    if !(extent.is_finite() && search.is_finite() && extent > 0.0 && search > 0.0) {
        return Err(invalid_region(
            "Find Line needs a region with a positive width (along the line) and height (the \
             search length)",
        ));
    }
    let n = count_input(ctx, "calipers")?;
    let width = positive(ctx, "caliper_width", true)?;
    let width = if width == 0.0 {
        extent / n as f64
    } else {
        width
    };
    let u = P {
        x: theta.cos(),
        y: theta.sin(),
    };
    let flip = inward(ctx)?;
    let normal = theta + PI / 2.0 + if flip { PI } else { 0.0 };
    let specs: Vec<Spec> = (0..n)
        .map(|i| Spec {
            center: c.add(u.scale(extent * ((i as f64 + 0.5) / n as f64 - 0.5))),
            length: search,
            width,
            theta: normal,
            bend: 0.0,
        })
        .collect();
    let found = common.run(&frame, &specs, ctx)?;
    let (ce, ue, scale) = common.expected(c, u)?;
    let band = limit(ctx, "max_offset", search / 2.0)? * scale;
    let reach = extent * (0.5 - 0.5 / n as f64) * scale;
    // The line runs the region's way: a quarter turn before the search
    // direction (after it when searching the other way).
    let along = found.directions.first().map(|d| {
        if flip {
            P { x: -d.y, y: d.x }
        } else {
            P { x: d.y, y: -d.x }
        }
    });
    finish(
        ctx,
        Kind::Line,
        found,
        n,
        |m| match (m, along) {
            (Model::Line { x, y, dx, dy }, Some(a)) if dx * a.x + dy * a.y < 0.0 => Model::Line {
                x,
                y,
                dx: -dx,
                dy: -dy,
            },
            _ => m,
        },
        |m| (!line_in_band(m, ce, ue, reach, band)).then_some(Failure::OutsideSearchRegion),
    )
}

// ------------------------------------------------------- circle and ellipse

/// Where the line `q + d·u` crosses the ellipse (centre `c`, semi-axes
/// `a`, `b`, rotated by `rotation`): the `u` nearest 0.
fn crossing(c: P, a: f64, b: f64, rotation: f64, q: P, d: P) -> Option<f64> {
    let (sin, cos) = rotation.sin_cos();
    let local = |v: P| P {
        x: cos * v.x + sin * v.y,
        y: -sin * v.x + cos * v.y,
    };
    let (p, v) = (local(q.sub(c)), local(d));
    let qa = (v.x / a).powi(2) + (v.y / b).powi(2);
    let qb = 2.0 * (p.x * v.x / (a * a) + p.y * v.y / (b * b));
    let qc = (p.x / a).powi(2) + (p.y / b).powi(2) - 1.0;
    let disc = qb * qb - 4.0 * qa * qc;
    if !(qa > 0.0 && disc >= 0.0) {
        return None;
    }
    let root = disc.sqrt();
    let (u1, u2) = ((-qb - root) / (2.0 * qa), (-qb + root) / (2.0 * qa));
    Some(if u1.abs() <= u2.abs() { u1 } else { u2 })
}

/// How far along the expected outline lies at `s` across, as `bend · s²`:
/// the curvature a straight caliper of half-width `h` would see, so that
/// its samples can follow the outline instead of its chord. Measured on
/// the outline itself, so it holds for a circle, an ellipse crossed
/// obliquely and either search direction; 0 when the band is wider than
/// the outline.
fn outline_bend(ellipse: (P, f64, f64, f64), centre: P, theta: f64, h: f64) -> f64 {
    if h <= 0.0 {
        return 0.0;
    }
    let (c, a, b, rotation) = ellipse;
    let d = P {
        x: theta.cos(),
        y: theta.sin(),
    };
    let n = P { x: -d.y, y: d.x };
    let at = |s: f64| crossing(c, a, b, rotation, centre.add(n.scale(s)), d);
    match (at(-h), at(0.0), at(h)) {
        (Some(minus), Some(zero), Some(plus)) => (minus + plus - 2.0 * zero) / (2.0 * h * h),
        _ => 0.0,
    }
}

/// Radial calipers around a centre: at polar angle φ (region frame), on the
/// expected outline at distance `radius(φ)`; their samples across follow
/// the outline (`ellipse`: centre, semi-axes, rotation).
#[allow(clippy::too_many_arguments)]
fn radial(
    ctx: &ExecContext<'_>,
    c: P,
    rotation: f64,
    radius: impl Fn(f64) -> f64,
    perimeter: f64,
    ellipse: (f64, f64),
) -> Result<Vec<Spec>, NodeError> {
    let bend = ellipse.1 * ellipse.1 / ellipse.0;
    let n = count_input(ctx, "calipers")?;
    let search = positive(ctx, "search_length", false)?;
    let width = positive(ctx, "caliper_width", true)?;
    let start: f64 = ctx.input("start_angle")?;
    let sweep: f64 = ctx.input("sweep")?;
    if !(start.is_finite() && sweep.is_finite() && sweep > 0.0 && sweep <= 360.0) {
        return Err(
            NodeError::invalid_input("Sweep must be above 0 and at most 360 degrees")
                .with_code("value-out-of-range"),
        );
    }
    // By default the outline's length shared out, at most `sqrt(0.24 ρ)`
    // for the smallest radius of curvature ρ: the samples across follow the
    // expected outline (`outline_bend`), so curvature no longer moves the
    // edge, but an outline that differs from the expected one is still
    // seen across a band, and a narrow band keeps that local.
    let width = if width == 0.0 {
        (perimeter * sweep / 360.0 / n as f64)
            .min(search)
            .min((24.0 * 0.01 * bend).sqrt())
    } else {
        width
    };
    let flip = inward(ctx)?;
    Ok((0..n)
        .map(|i| {
            let phi = (start + sweep * (i as f64 + 0.5) / n as f64).to_radians();
            let a = rotation + phi;
            let r = radius(phi);
            let center = c.add(P {
                x: a.cos() * r,
                y: a.sin() * r,
            });
            let theta = if flip { a + PI } else { a };
            Spec {
                center,
                length: search,
                width,
                theta,
                bend: outline_bend(
                    (c, ellipse.0, ellipse.1, rotation),
                    center,
                    theta,
                    width / 2.0,
                ),
            }
        })
        .collect())
}

fn find_circle(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let common = Common::read(ctx)?;
    let region = ctx.input_value("region")?.clone();
    let center = field(&region, "center")?;
    let frame = text(field(center, "frame")?)?;
    let c = as_p(center)?;
    let r = number(field(&region, "radius")?)?;
    if !(r.is_finite() && r > 0.0) {
        return Err(invalid_region("Find Circle needs a positive radius"));
    }
    let specs = radial(ctx, c, 0.0, |_| r, 2.0 * PI * r, (r, r))?;
    let n = specs.len();
    let found = common.run(&frame, &specs, ctx)?;
    let search = positive(ctx, "search_length", false)?;
    let (ce, _, scale) = common.expected(c, P { x: 1.0, y: 0.0 })?;
    let max_center = limit(ctx, "max_center_offset", search)? * scale;
    let max_size = limit(ctx, "max_size_deviation", search / 2.0)? * scale;
    let re = r * scale;
    finish(
        ctx,
        Kind::Circle,
        found,
        n,
        |m| m,
        |m| match *m {
            Model::Circle { x, y, r } => {
                if (P { x, y }).sub(ce).norm() > max_center {
                    Some(Failure::ImplausibleCenter)
                } else if (r - re).abs() > max_size {
                    Some(Failure::ImplausibleSize)
                } else {
                    None
                }
            }
            _ => None,
        },
    )
}

fn find_ellipse(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let common = Common::read(ctx)?;
    let region = ctx.input_value("region")?.clone();
    let center = field(&region, "center")?;
    let frame = text(field(center, "frame")?)?;
    let c = as_p(center)?;
    let a = number(field(&region, "semi_major")?)?;
    let b = number(field(&region, "semi_minor")?)?;
    let rotation = angle_of(&region)?;
    if !(a.is_finite() && b > 0.0 && a >= b) {
        return Err(invalid_region(
            "Find Ellipse needs Semi-Major ≥ Semi-Minor > 0",
        ));
    }
    // Ramanujan's perimeter.
    let perimeter = PI * (3.0 * (a + b) - ((3.0 * a + b) * (a + 3.0 * b)).sqrt());
    let specs = radial(
        ctx,
        c,
        rotation,
        |phi| a * b / ((b * phi.cos()).powi(2) + (a * phi.sin()).powi(2)).sqrt(),
        perimeter,
        (a, b),
    )?;
    let n = specs.len();
    let found = common.run(&frame, &specs, ctx)?;
    let search = positive(ctx, "search_length", false)?;
    let (ce, _, scale) = common.expected(c, P { x: 1.0, y: 0.0 })?;
    let max_center = limit(ctx, "max_center_offset", search)? * scale;
    let max_size = limit(ctx, "max_size_deviation", search / 2.0)? * scale;
    let (ae, be) = (a * scale, b * scale);
    finish(
        ctx,
        Kind::Ellipse,
        found,
        n,
        |m| m,
        |m| match *m {
            Model::Ellipse { x, y, a, b, .. } => {
                if (P { x, y }).sub(ce).norm() > max_center {
                    Some(Failure::ImplausibleCenter)
                } else if (a - ae).abs() > max_size || (b - be).abs() > max_size {
                    Some(Failure::ImplausibleSize)
                } else {
                    None
                }
            }
            _ => None,
        },
    )
}

// --------------------------------------------------------------- rectangle

fn intersect(a: &Model, b: &Model) -> Option<P> {
    let (
        Model::Line {
            x: ax,
            y: ay,
            dx: adx,
            dy: ady,
        },
        Model::Line {
            x: bx,
            y: by,
            dx: bdx,
            dy: bdy,
        },
    ) = (*a, *b)
    else {
        return None;
    };
    let det = adx * bdy - ady * bdx;
    if det.abs() < 1e-12 {
        return None;
    }
    let t = ((bx - ax) * bdy - (by - ay) * bdx) / det;
    Some(P {
        x: ax + t * adx,
        y: ay + t * ady,
    })
}

fn find_rectangle(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let common = Common::read(ctx)?;
    let region = ctx.input_value("region")?.clone();
    let center = field(&region, "center")?;
    let frame = text(field(center, "frame")?)?;
    let c = as_p(center)?;
    let w = number(field(&region, "width")?)?;
    let h = number(field(&region, "height")?)?;
    let theta = angle_of(&region)?;
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
        return Err(invalid_region(
            "Find Rectangle needs a positive width and height",
        ));
    }
    let n = count_input(ctx, "calipers")?;
    let search = positive(ctx, "search_length", false)?;
    let width = positive(ctx, "caliper_width", true)?;
    let flip = inward(ctx)?;
    let settings = read_settings(ctx, Kind::Line)?;
    let band_limit = limit(ctx, "max_offset", search / 2.0)?;
    let image_frame = common.image.frame().to_owned();
    let u = P {
        x: theta.cos(),
        y: theta.sin(),
    };
    let v = P { x: -u.y, y: u.x };
    // Sides: (midpoint, direction along the side, its length, outward
    // normal angle) — below (−v), right (+u), above (+v), left (−u).
    let sides = [
        (c.sub(v.scale(h / 2.0)), u, w, theta - PI / 2.0),
        (c.add(u.scale(w / 2.0)), v, h, theta),
        (c.add(v.scale(h / 2.0)), u, w, theta + PI / 2.0),
        (c.sub(u.scale(w / 2.0)), v, h, theta + PI),
    ];
    let mut models: Vec<Option<Model>> = Vec::new();
    let mut statuses = Vec::new();
    let mut failure: Option<Failure> = None;
    let (mut points, mut regions, mut residuals, mut inlier) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut profiles = Vec::new();
    let mut u_image = None;
    let cancel = ctx.cancellation().clone();
    for (k, (mid, along, length, normal)) in sides.iter().enumerate() {
        let cw = if width == 0.0 {
            length / n as f64
        } else {
            width
        };
        let specs: Vec<Spec> = (0..n)
            .map(|i| Spec {
                center: mid.add(along.scale(length * ((i as f64 + 0.5) / n as f64 - 0.5))),
                length: search,
                width: cw,
                theta: normal + if flip { PI } else { 0.0 },
                bend: 0.0,
            })
            .collect();
        let found = common.run(&frame, &specs, ctx)?;
        if k == 1 {
            u_image = found
                .directions
                .first()
                .map(|d| if flip { d.scale(-1.0) } else { *d });
        }
        let weighted: Vec<(f64, f64, f64)> = found.points.iter().map(|p| (p.x, p.y, 1.0)).collect();
        let (side_mid, side_along, scale) = common.expected(*mid, *along)?;
        let side_reach = length * (0.5 - 0.5 / n as f64) * scale;
        let side_band = band_limit * scale;
        let fitted =
            fit(Kind::Line, &weighted, &settings, &|| cancel.is_cancelled())?.and_then(|side| {
                if line_in_band(&side.model, side_mid, side_along, side_reach, side_band) {
                    Ok(side)
                } else {
                    Err(Failure::OutsideSearchRegion)
                }
            });
        match fitted {
            Ok(side) => {
                statuses.push("fitted");
                models.push(Some(side.model));
                residuals.extend(side.residuals);
                inlier.extend(side.inlier);
            }
            Err(e) => {
                statuses.push(e.id());
                failure.get_or_insert(e);
                models.push(None);
                residuals.extend(std::iter::repeat_n(f64::NAN, found.points.len()));
                inlier.extend(std::iter::repeat_n(false, found.points.len()));
            }
        }
        points.extend(found.points);
        regions.extend(found.regions);
        profiles.extend(found.profiles);
    }
    let lines: Vec<Model> = models.iter().flatten().copied().collect();
    let corners: Vec<P> = if lines.len() == 4 {
        (0..4)
            .filter_map(|i| intersect(&lines[i], &lines[(i + 1) % 4]))
            .collect()
    } else {
        Vec::new()
    };
    let rectangle = match (failure, u_image) {
        (None, Some(ui)) if lines.len() == 4 && corners.len() == 4 => {
            // The angle: the four directions on doubled angles (sides 1 and
            // 3 turned back a quarter).
            let (mut s, mut co) = (0.0, 0.0);
            for (i, m) in lines.iter().enumerate() {
                if let Model::Line { dx, dy, .. } = *m {
                    let a = dy.atan2(dx) - if i % 2 == 1 { PI / 2.0 } else { 0.0 };
                    s += (2.0 * a).sin();
                    co += (2.0 * a).cos();
                }
            }
            let psi = s.atan2(co) / 2.0;
            let mut ru = P {
                x: psi.cos(),
                y: psi.sin(),
            };
            if ru.dot(ui) < 0.0 {
                ru = ru.scale(-1.0);
            }
            let rv = P { x: -ru.y, y: ru.x };
            let offset = |m: &Model, axis: P| match *m {
                Model::Line { x, y, .. } => P { x, y }.dot(axis),
                _ => 0.0,
            };
            let (oa, oc) = (offset(&lines[0], rv), offset(&lines[2], rv));
            let (ob, od) = (offset(&lines[1], ru), offset(&lines[3], ru));
            let center = ru.scale((ob + od) / 2.0).add(rv.scale((oa + oc) / 2.0));
            Some(Value::structure(
                ROTATED_RECTANGLE,
                vec![
                    f("center", point_value(center.x, center.y, &image_frame)),
                    f("width", Value::Float((ob - od).abs())),
                    f("height", Value::Float((oc - oa).abs())),
                    f("angle", degrees_value(ru.y.atan2(ru.x))),
                ],
            ))
        }
        _ => None,
    };
    let valid = rectangle.is_some();
    let state = match (valid, failure) {
        (true, _) => "fitted",
        (false, Some(e)) => e.id(),
        (false, None) => "degenerate",
    };
    let pick = |want: bool| -> Vec<P> {
        points
            .iter()
            .zip(&inlier)
            .filter(|(_, i)| **i == want)
            .map(|(p, _)| *p)
            .collect()
    };
    let kept: Vec<f64> = residuals
        .iter()
        .zip(&inlier)
        .filter(|(_, i)| **i)
        .map(|(r, _)| *r)
        .collect();
    let floats = |v: Vec<f64>| {
        Value::list(
            core_types::FLOAT.into(),
            v.into_iter().map(Value::Float).collect(),
        )
        .map_err(|e| NodeError::internal(e.to_string()))
    };
    let enums = |v: Vec<&'static str>| {
        Value::list(
            STATUS.into(),
            v.into_iter()
                .map(|s| Value::enumeration(STATUS, VariantId::from_static(s)))
                .collect(),
        )
        .map_err(|e| NodeError::internal(e.to_string()))
    };
    let side_lines = Value::list(
        LINE.into(),
        lines.iter().map(|m| model_value(m, &image_frame)).collect(),
    )
    .map_err(|e| NodeError::internal(e.to_string()))?;
    ctx.set_output(
        "rectangle",
        match rectangle {
            Some(r) => Value::some(r),
            None => Value::none(ROTATED_RECTANGLE.into()),
        },
    )?;
    ctx.set_output("sides", side_lines)?;
    ctx.set_output("side_status", enums(statuses)?)?;
    ctx.set_output(
        "corners",
        points_list(if valid { &corners } else { &[] }, &image_frame)?,
    )?;
    ctx.set_output("valid", Value::Bool(valid))?;
    ctx.set_output(
        "status",
        Value::enumeration(STATUS, VariantId::from_static(state)),
    )?;
    ctx.set_output("inliers", points_list(&pick(true), &image_frame)?)?;
    ctx.set_output("outliers", points_list(&pick(false), &image_frame)?)?;
    ctx.set_output("residuals", floats(residuals.clone())?)?;
    ctx.set_output("inlier_count", Value::Int(kept.len() as i64))?;
    let rms = (!kept.is_empty())
        .then(|| (kept.iter().map(|r| r * r).sum::<f64>() / kept.len() as f64).sqrt());
    let max = (!kept.is_empty()).then(|| kept.iter().fold(0.0f64, |m, r| m.max(r.abs())));
    let opt = |v: Option<f64>| match v {
        Some(x) if valid => Value::some(Value::Float(x)),
        _ => Value::none(core_types::FLOAT.into()),
    };
    ctx.set_output("rms", opt(rms))?;
    ctx.set_output("max_residual", opt(max))?;
    ctx.set_output("points", points_list(&points, &image_frame)?)?;
    ctx.set_output("found_count", Value::Int(points.len() as i64))?;
    let profiles = profiles_list(ctx, profiles)?;
    ctx.set_output("profiles", profiles)?;
    ctx.set_output("calipers", regions_list(regions)?)
}

// ------------------------------------------------------------ registration

fn input(id: &'static str, name: &str, ty: impl Into<Type>) -> InputDefinition {
    InputDefinition::new(PortId::from_static(id), name, ty)
}

fn output(id: &'static str, name: &str, ty: impl Into<Type>) -> OutputDefinition {
    OutputDefinition::new(PortId::from_static(id), name, ty)
}

fn head(
    id: &'static str,
    name: &str,
    description: String,
    region: TypeId,
    what: &str,
) -> NodeDefinition {
    NodeDefinition::new(NodeTypeId::from_static(id), name)
        .with_description(description)
        .with_category(CATEGORY)
        .with_input(input("image", "Image", core_types::IMAGE))
        .with_input(input("region", "Expected", region).with_description(what))
        .with_input(
            input("fixture", "Fixture", Type::optional(FIXTURE.into()))
                .with_default(Literal::Null)
                .with_description("Places an expected shape given in the fixture's frame."),
        )
}

fn calipers(definition: NodeDefinition, count: i64, search: Option<f64>) -> NodeDefinition {
    let definition = definition.with_input(
        input("calipers", "Calipers", core_types::INT)
            .with_default(Literal::Int(count))
            .with_description("How many calipers (per side for a rectangle), 1 to 1000."),
    );
    let definition = match search {
        Some(length) => definition.with_input(
            input("search_length", "Search Length", core_types::FLOAT)
                .with_default(Literal::Float(length))
                .with_description(
                    "Length of each caliper, across the expected outline, centred on it.",
                ),
        ),
        None => definition,
    };
    definition
        .with_input(
            input("caliper_width", "Caliper Width", core_types::FLOAT)
                .with_default(Literal::Float(0.0))
                .with_description(
                    "Projection width of each caliper; 0: the outline's length shared out.",
                )
                .advanced(),
        )
        .with_input(
            input("direction", "Search Direction", RADIAL)
                .with_default(Literal::String("outward".into()))
                .with_description(
                    "Outward: from inside the shape (for a line: towards the region's +y side).",
                ),
        )
}

fn arc(definition: NodeDefinition) -> NodeDefinition {
    definition
        .with_input(
            input("start_angle", "Start Angle", core_types::FLOAT)
                .with_default(Literal::Float(0.0))
                .with_description("Where the calipers begin, degrees from the shape's x axis.")
                .advanced(),
        )
        .with_input(
            input("sweep", "Sweep", core_types::FLOAT)
                .with_default(Literal::Float(360.0))
                .with_description("How far round the calipers go, degrees (0 to 360).")
                .advanced(),
        )
}

fn rejected_outputs(definition: NodeDefinition, ty: TypeId) -> NodeDefinition {
    definition
        .with_output(
            output("rejected", "Rejected Fit", Type::optional(ty.into())).with_description(
                "For diagnosis only: a fit of the points found implausible against the \
                 expected shape (Status says why). Never a result; absent otherwise.",
            ),
        )
        .with_output(output("support", "Support", core_types::FLOAT).with_description(
            "Inlier edges ÷ calipers of the fit (before the plausibility checks); 0 without a fit.",
        ))
}

fn tail(definition: NodeDefinition) -> NodeDefinition {
    definition
        .with_output(output("points", "Edge Points", Type::list(POINT.into())))
        .with_output(output("found_count", "Edges Found", core_types::INT))
        .with_output(output(
            "calipers",
            "Calipers",
            Type::list(ROTATED_RECTANGLE.into()),
        ))
        .with_output(
            output(
                "profiles",
                "Profiles",
                Type::list(Type::optional(PROFILE.into())),
            )
            .with_description(
                "One per caliper (absent outside the image); empty below diagnostic level Full.",
            )
            .diagnostic(ov_core::DiagnosticLevel::Full),
        )
}

/// The plausibility inputs and outputs of a line, circle or ellipse tool
/// (D4): a fit must also be near the expected shape.
///
/// The automatic limits follow from the search: the edges found lie
/// within half the search length of the expected outline, so a radius or
/// axis differing by more cannot be the feature the region describes; the
/// centre may move further (a real part sits off its nominal position, an
/// edge seen on a partial arc), up to the whole search length.
fn plausibility(definition: NodeDefinition, round: bool, automatic: &str) -> NodeDefinition {
    let optional_limit = |id: &'static str, name: &str, what: String| {
        input(id, name, Type::optional(core_types::FLOAT.into()))
            .with_default(Literal::Null)
            .with_description(what)
    };
    let definition = if round {
        definition
            .with_input(optional_limit(
                "max_center_offset",
                "Maximum Centre Offset",
                "How far the found centre may be from the expected one (frame of the \
                     expected shape); none: the search length. Farther is \
                     `implausible_center`."
                    .to_string(),
            ))
            .with_input(optional_limit(
                "max_size_deviation",
                "Maximum Size Deviation",
                format!(
                    "How much the radius (each semi-axis) may differ from the expected one; \
                     none: {}. More is `implausible_size`.",
                    automatic.to_lowercase()
                ),
            ))
    } else {
        definition.with_input(optional_limit(
            "max_offset",
            "Maximum Offset",
            format!(
                "How far the found line may be from the expected one at the outer calipers; \
                 none: {}. Farther is `outside_search_region`.",
                automatic.to_lowercase()
            ),
        ))
    };
    definition.with_input(
        input("min_support", "Minimum Support", core_types::FLOAT)
            .with_default(Literal::Float(0.0))
            .with_description(
                "Fraction of calipers (0 to 1) that must give an inlier edge; less is \
                 `insufficient_support`.",
            ),
    )
}

const SHARED: &str = "Each caliper reports one edge (Transition, Selection, Minimum Contrast); \
    the edges are fitted by Least Squares, RANSAC (seeded) or Huber. Outputs the geometry (absent \
    unless the fit is valid), the status, inliers, outliers, signed residuals, RMS and maximum \
    residual, every edge point and the calipers placed (image frame). Codes: `invalid-region`, \
    `frame-mismatch`, `pixel-mapping-unsupported`, `unsupported-format`, `value-out-of-range`.";

pub fn register(r: &mut Registrar) -> Result<(), RegistryError> {
    r.register_type(TypeDefinition::enumeration(
        RADIAL,
        "Search Direction",
        "Which way a find tool's calipers search across the expected outline.",
        vec![
            EnumVariant::new(VariantId::from_static("outward"), "Outward")
                .with_description("From inside the shape out (a line: towards its +y side)."),
            EnumVariant::new(VariantId::from_static("inward"), "Inward")
                .with_description("From outside the shape in."),
        ],
    ));
    let line = head(
        "std.find.line",
        "Find Line",
        format!(
            "Finds a straight edge: calipers spread along the Expected rectangle's width, each \
             searching across it (its height). {SHARED}"
        ),
        ROTATED_RECTANGLE,
        "The line runs along its width; its height is the search length.",
    );
    let line = plausibility(calipers(line, 10, None), false, "Half the region's height");
    let line = rejected_outputs(
        fit_outputs(fit_inputs(probe_inputs(line), 1.0).with_output(output(
            "line",
            "Line",
            Type::optional(LINE.into()),
        ))),
        LINE,
    );
    r.register_node(tail(line), stateless(find_line));

    let circle = head(
        "std.find.circle",
        "Find Circle",
        format!(
            "Finds a circular edge: radial calipers on the Expected circle (or an arc of it). \
             {SHARED}"
        ),
        CIRCLE,
        "The expected circle; calipers sit on it.",
    );
    let circle = plausibility(
        arc(calipers(circle, 24, Some(20.0))),
        true,
        "Half the search length",
    );
    let circle = rejected_outputs(
        fit_outputs(fit_inputs(probe_inputs(circle), 1.0).with_output(output(
            "circle",
            "Circle",
            Type::optional(CIRCLE.into()),
        ))),
        CIRCLE,
    );
    r.register_node(tail(circle), stateless(find_circle));

    let ellipse = head(
        "std.find.ellipse",
        "Find Ellipse",
        format!(
            "Finds an elliptical edge: calipers on rays from the Expected ellipse's centre, \
             each centred on the ellipse. {SHARED}"
        ),
        ELLIPSE,
        "The expected ellipse; calipers sit on it.",
    );
    let ellipse = plausibility(
        arc(calipers(ellipse, 36, Some(20.0))),
        true,
        "Half the search length",
    );
    let ellipse = rejected_outputs(
        fit_outputs(fit_inputs(probe_inputs(ellipse), 1.0).with_output(output(
            "ellipse",
            "Ellipse",
            Type::optional(ELLIPSE.into()),
        ))),
        ELLIPSE,
    );
    r.register_node(tail(ellipse), stateless(find_ellipse));

    let rectangle = head(
        "std.find.rectangle",
        "Find Rectangle",
        format!(
            "Finds a rectangular outline: calipers on each side of the Expected rectangle, a \
             robust line per side, the rectangle (centre, width, height, angle: the sides' mean \
             direction) and the corners where the side lines meet. No rectangle unless all four \
             sides fit; Side Status says which failed. {SHARED}"
        ),
        ROTATED_RECTANGLE,
        "The expected rectangle; calipers sit on its sides.",
    );
    let rectangle = calipers(rectangle, 6, Some(20.0)).with_input(
        input(
            "max_offset",
            "Maximum Offset",
            Type::optional(core_types::FLOAT.into()),
        )
        .with_default(Literal::Null)
        .with_description(
            "How far a side line may be from the expected side at its outer calipers \
                 (frame of the expected rectangle); none: half the search length. A side \
                 outside is `outside_search_region`.",
        ),
    );
    let rectangle = fit_outputs(
        fit_inputs(probe_inputs(rectangle), 1.0)
            .with_output(output(
                "rectangle",
                "Rectangle",
                Type::optional(ROTATED_RECTANGLE.into()),
            ))
            .with_output(output("sides", "Sides", Type::list(LINE.into())))
            .with_output(output(
                "side_status",
                "Side Status",
                Type::list(STATUS.into()),
            ))
            .with_output(output("corners", "Corners", Type::list(POINT.into()))),
    );
    r.register_node(tail(rectangle), stateless(find_rectangle));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{render, run_node};
    use ov_core::PortId;

    type Outputs = Vec<(PortId, Value)>;

    fn out<'a>(o: &'a Outputs, port: &str) -> &'a Value {
        &o.iter().find(|(p, _)| p.as_str() == port).unwrap().1
    }

    fn num(v: &Value, name: &str) -> f64 {
        number(field(v, name).unwrap()).unwrap()
    }

    fn state(o: &Outputs) -> String {
        out(o, "status")
            .as_enum()
            .unwrap()
            .variant()
            .as_str()
            .to_owned()
    }

    fn rect(cx: f64, cy: f64, w: f64, h: f64, degrees: f64) -> Value {
        Value::structure(
            ROTATED_RECTANGLE,
            vec![
                f("center", point_value(cx, cy, "image")),
                f("width", Value::Float(w)),
                f("height", Value::Float(h)),
                f("angle", degrees_value(degrees.to_radians())),
            ],
        )
    }

    fn run(
        id: &'static str,
        image: &Image,
        region: Value,
        extra: &[(&'static str, Value)],
    ) -> Outputs {
        let mut inputs = vec![("image", Value::Image(image.clone())), ("region", region)];
        inputs.extend(extra.iter().cloned());
        run_node(id, &inputs).unwrap()
    }

    #[test]
    fn a_line_is_found_despite_a_spot_of_clutter() {
        // Bright below the line y = 40 + 0.2 (x − 50), dark above; under
        // one caliper a notch moves the edge down 5 px.
        let slope = 0.2f64;
        let image = render(120, 90, 40.0, 200.0, |x, y| {
            let notch = if (25.0..32.0).contains(&x) { 5.0 } else { 0.0 };
            y > 40.0 + slope * (x - 50.0) + notch
        });
        let o = run(
            "std.find.line",
            &image,
            rect(60.0, 40.0, 90.0, 24.0, slope.atan().to_degrees()),
            &[],
        );
        assert_eq!(state(&o), "fitted");
        let line = optional(out(&o, "line")).unwrap().clone();
        let d = field(&line, "direction").unwrap();
        let angle = num(d, "y").atan2(num(d, "x"));
        assert!(
            (angle - slope.atan()).abs() < 0.2f64.to_radians(),
            "{}",
            angle.to_degrees()
        );
        // Through the true line, and pointing the region's way.
        let origin = field(&line, "origin").unwrap();
        let (x, y) = (num(origin, "x"), num(origin, "y"));
        let off = (y - 40.0 - slope * (x - 50.0)) / (1.0 + slope * slope).sqrt();
        assert!(off.abs() < 0.05, "{off}");
        assert!(num(d, "x") > 0.0);
        assert_eq!(out(&o, "calipers").as_list().unwrap().items().len(), 10);
        assert!(!out(&o, "outliers").as_list().unwrap().items().is_empty());
    }

    #[test]
    fn a_circle_and_an_ellipse_are_found() {
        let image = render(160, 140, 30.0, 210.0, |x, y| {
            (x - 70.4).powi(2) + (y - 66.7).powi(2) < 35.0f64.powi(2)
        });
        let circle = Value::structure(
            CIRCLE,
            vec![
                f("center", point_value(73.0, 64.0, "image")),
                f("radius", Value::Float(32.0)),
            ],
        );
        let o = run("std.find.circle", &image, circle, &[]);
        assert_eq!(state(&o), "fitted");
        let c = optional(out(&o, "circle")).unwrap().clone();
        let center = field(&c, "center").unwrap();
        assert!(
            (num(center, "x") - 70.4).abs() < 0.05,
            "{}",
            num(center, "x")
        );
        assert!((num(center, "y") - 66.7).abs() < 0.05);
        assert!(
            (num(&c, "radius") - 35.0).abs() < 0.05,
            "{}",
            num(&c, "radius")
        );

        let (s, co) = 20f64.to_radians().sin_cos();
        let image = render(180, 140, 30.0, 210.0, |x, y| {
            let (dx, dy) = (x - 90.0, y - 70.0);
            let (u, v) = (dx * co + dy * s, -dx * s + dy * co);
            (u / 50.0).powi(2) + (v / 30.0).powi(2) < 1.0
        });
        let ellipse = Value::structure(
            ELLIPSE,
            vec![
                f("center", point_value(91.0, 69.0, "image")),
                f("semi_major", Value::Float(47.0)),
                f("semi_minor", Value::Float(31.0)),
                f("angle", degrees_value(17f64.to_radians())),
            ],
        );
        let o = run("std.find.ellipse", &image, ellipse, &[]);
        assert_eq!(state(&o), "fitted");
        let e = optional(out(&o, "ellipse")).unwrap().clone();
        assert!(
            (num(&e, "semi_major") - 50.0).abs() < 0.1,
            "{}",
            num(&e, "semi_major")
        );
        assert!(
            (num(&e, "semi_minor") - 30.0).abs() < 0.1,
            "{}",
            num(&e, "semi_minor")
        );
        let angle = field(&e, "angle")
            .unwrap()
            .as_quantity()
            .unwrap()
            .base_value();
        assert!(
            (angle.to_degrees() - 20.0).abs() < 0.3,
            "{}",
            angle.to_degrees()
        );
    }

    /// The bend is measured on the expected outline: a circle searched
    /// outward curves back by s² / (2r), inward the other way; an ellipse
    /// at the end of its major axis by b² / a curvature radius.
    #[test]
    fn the_bend_follows_the_expected_outline() {
        let c = P { x: 10.0, y: -4.0 };
        let on = P {
            x: 10.0 + 25.0,
            y: -4.0,
        };
        let outward = outline_bend((c, 25.0, 25.0, 0.0), on, 0.0, 2.0);
        let inward = outline_bend((c, 25.0, 25.0, 0.0), on, PI, 2.0);
        assert!((outward + 1.0 / 50.0).abs() < 1e-4, "{outward}");
        assert!((inward - 1.0 / 50.0).abs() < 1e-4, "{inward}");
        // Semi-axes 40 and 20: at (a, 0) the radius of curvature is b²/a = 10.
        let tip = outline_bend((c, 40.0, 20.0, 0.0), P { x: 50.0, y: -4.0 }, 0.0, 1.0);
        assert!((tip + 1.0 / 20.0).abs() < 1e-3, "{tip}");
        // Wider than the outline: no bend rather than a wrong one.
        assert_eq!(
            outline_bend((c, 2.0, 2.0, 0.0), P { x: 12.0, y: -4.0 }, 0.0, 5.0),
            0.0
        );
        assert_eq!(outline_bend((c, 25.0, 25.0, 0.0), on, 0.0, 0.0), 0.0);
    }

    /// A straight caliper across a curved outline sees the edge moved
    /// towards the outline's inside (by the mean of s² / 2r over its
    /// samples and their own spread); the calipers follow the expected
    /// outline instead (docs/fitting.md, "Diameter bias"). With straight
    /// calipers this hole of radius 12 came out 0.077 px small at the
    /// default width.
    #[test]
    fn wide_calipers_on_a_small_hole_measure_its_diameter() {
        let (cx, cy, r) = (40.37, 38.81, 12.0);
        let image = render(80, 80, 210.0, 40.0, |x, y| (x - cx).hypot(y - cy) < r);
        for width in [0.0, 6.0] {
            let circle = Value::structure(
                CIRCLE,
                vec![
                    f("center", point_value(40.0, 39.0, "image")),
                    f("radius", Value::Float(12.5)),
                ],
            );
            let o = run(
                "std.find.circle",
                &image,
                circle,
                &[
                    ("caliper_width", Value::Float(width)),
                    ("search_length", Value::Float(8.0)),
                ],
            );
            assert_eq!(state(&o), "fitted");
            let c = optional(out(&o, "circle")).unwrap().clone();
            let error = 2.0 * (num(&c, "radius") - r);
            assert!(error.abs() < 0.03, "width {width}: diameter off by {error}");
        }
    }

    #[test]
    fn a_rectangle_is_found_with_its_corners() {
        let (s, co) = 8f64.to_radians().sin_cos();
        let image = render(200, 160, 220.0, 40.0, |x, y| {
            let (dx, dy) = (x - 101.3, y - 79.6);
            let (u, v) = (dx * co + dy * s, -dx * s + dy * co);
            u.abs() < 60.0 && v.abs() < 35.0
        });
        let o = run(
            "std.find.rectangle",
            &image,
            rect(100.0, 80.0, 116.0, 72.0, 6.0),
            &[],
        );
        assert_eq!(state(&o), "fitted");
        let r = optional(out(&o, "rectangle")).unwrap().clone();
        let center = field(&r, "center").unwrap();
        assert!((num(center, "x") - 101.3).abs() < 0.05 && (num(center, "y") - 79.6).abs() < 0.05);
        assert!(
            (num(&r, "width") - 120.0).abs() < 0.1,
            "{}",
            num(&r, "width")
        );
        assert!(
            (num(&r, "height") - 70.0).abs() < 0.1,
            "{}",
            num(&r, "height")
        );
        let angle = field(&r, "angle")
            .unwrap()
            .as_quantity()
            .unwrap()
            .base_value();
        assert!((angle.to_degrees() - 8.0).abs() < 0.1);
        assert_eq!(out(&o, "corners").as_list().unwrap().items().len(), 4);
        assert_eq!(out(&o, "calipers").as_list().unwrap().items().len(), 24);
    }

    #[test]
    fn nothing_to_find_gives_no_geometry_and_a_status() {
        let blank = render(100, 100, 90.0, 90.0, |_, _| false);
        let o = run(
            "std.find.line",
            &blank,
            rect(50.0, 50.0, 60.0, 20.0, 0.0),
            &[],
        );
        assert!(optional(out(&o, "line")).is_none());
        assert_eq!(state(&o), "too_few_points");
        assert!(matches!(out(&o, "found_count"), Value::Int(0)));
        // A rectangle with one side missing: the image ends there.
        let image = render(100, 100, 40.0, 200.0, |x, y| {
            x > 20.0 && (20.0..80.0).contains(&y)
        });
        let o = run(
            "std.find.rectangle",
            &image,
            rect(60.0, 50.0, 80.0, 60.0, 0.0),
            &[],
        );
        assert!(optional(out(&o, "rectangle")).is_none());
        let sides: Vec<String> = out(&o, "side_status")
            .as_list()
            .unwrap()
            .items()
            .iter()
            .map(|v| v.as_enum().unwrap().variant().as_str().to_owned())
            .collect();
        assert_eq!(sides[1], "too_few_points", "{sides:?}");
        assert_eq!(sides[0], "fitted");
        // Selection `all` is refused.
        let error = run_node(
            "std.find.line",
            &[
                ("image", Value::Image(blank)),
                ("region", rect(50.0, 50.0, 60.0, 20.0, 0.0)),
                (
                    "selection",
                    Value::enumeration(crate::caliper::SELECTION, VariantId::from_static("all")),
                ),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("value-out-of-range"));
    }

    // ------------------------------------------- failure and frame cases

    fn circle_region(cx: f64, cy: f64, r: f64, frame: &str) -> Value {
        Value::structure(
            CIRCLE,
            vec![
                f("center", point_value(cx, cy, frame)),
                f("radius", Value::Float(r)),
            ],
        )
    }

    fn hole(w: u32, h: u32, cx: f64, cy: f64, r: f64) -> Image {
        // Dark inside, bright around it.
        render(w, h, 40.0, 210.0, move |x, y| (x - cx).hypot(y - cy) >= r)
    }

    fn found_circle(o: &Outputs) -> Option<(f64, f64, f64)> {
        optional(out(o, "circle")).map(|c| {
            let center = field(c, "center").unwrap();
            (num(center, "x"), num(center, "y"), num(c, "radius"))
        })
    }

    fn valid(o: &Outputs) -> bool {
        matches!(out(o, "valid"), Value::Bool(true))
    }

    fn fixture(image: &Image, x: f64, y: f64, degrees: f64) -> Value {
        let pose = Value::structure(
            crate::frames::TRANSFORM,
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

    /// Placed through a fixture, the expected circle is in the part's frame
    /// and the result in the image's: the hole is found where the part put
    /// it. Without the fixture the frames differ and the node says so.
    #[test]
    fn a_find_tool_follows_a_fixture_and_refuses_a_foreign_frame() {
        let (px, py, turn) = (70.0, 60.0, 30f64);
        let (s, c) = turn.to_radians().sin_cos();
        // The hole at (25, 0) of the part.
        let (hx, hy) = (px + 25.0 * c, py + 25.0 * s);
        let image = hole(140, 120, hx, hy, 11.0);
        let fixture = fixture(&image, px, py, turn);
        let o = run(
            "std.find.circle",
            &image,
            circle_region(25.5, 0.4, 11.6, "part"),
            &[("fixture", Value::some(fixture))],
        );
        let (x, y, r) = found_circle(&o).unwrap();
        assert!((x - hx).abs() < 0.03 && (y - hy).abs() < 0.03, "({x}, {y})");
        assert!((r - 11.0).abs() < 0.03, "{r}");
        let center = field(optional(out(&o, "circle")).unwrap(), "center").unwrap();
        assert_eq!(text(field(center, "frame").unwrap()).unwrap(), "image");
        let error = run_node(
            "std.find.circle",
            &[
                ("image", Value::Image(image)),
                ("region", circle_region(25.5, 0.4, 11.6, "part")),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("frame-mismatch"));
    }

    /// Geometry is in the image's frame, in its units: an image whose pixels
    /// are 0.5 units of its frame gives a circle half as large in numbers.
    /// A frame mapping that is not a similarity is refused, not measured.
    #[test]
    fn results_are_in_the_image_frame_and_shear_is_refused() {
        let image = hole(100, 100, 50.3, 49.6, 15.0);
        let half = image.with_spatial(ov_core::ImageSpatial {
            to_frame: ov_core::Affine2 {
                a: 0.5,
                b: 0.0,
                c: 0.0,
                d: 0.5,
                tx: 10.0,
                ty: -4.0,
            },
            ..image.spatial().clone()
        });
        let o = run(
            "std.find.circle",
            &half,
            circle_region(35.0, 20.9, 7.8, "image"),
            &[],
        );
        let (x, y, r) = found_circle(&o).unwrap();
        assert!((x - (10.0 + 50.3 / 2.0)).abs() < 0.02 && (y - (-4.0 + 49.6 / 2.0)).abs() < 0.02);
        assert!((r - 7.5).abs() < 0.02, "{r}");
        let sheared = image.with_spatial(ov_core::ImageSpatial {
            to_frame: ov_core::Affine2 {
                a: 1.0,
                b: 0.3,
                c: 0.0,
                d: 1.0,
                tx: 0.0,
                ty: 0.0,
            },
            ..image.spatial().clone()
        });
        let error = run_node(
            "std.find.circle",
            &[
                ("image", Value::Image(sheared)),
                ("region", circle_region(50.0, 50.0, 15.0, "image")),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("pixel-mapping-unsupported"));
    }

    /// Polarity decides which edges count: a dark hole searched outward is
    /// dark to light; asking for light to dark finds nothing — no circle,
    /// not valid, no radius of 0 — and says why.
    #[test]
    fn the_wrong_polarity_finds_nothing_and_says_so() {
        let image = hole(80, 80, 40.2, 39.7, 14.0);
        let wrong = run(
            "std.find.circle",
            &image,
            circle_region(40.0, 40.0, 14.5, "image"),
            &[(
                "transition",
                Value::enumeration(
                    crate::caliper::TRANSITION,
                    VariantId::from_static("light_to_dark"),
                ),
            )],
        );
        assert!(found_circle(&wrong).is_none() && !valid(&wrong));
        assert_eq!(state(&wrong), "too_few_points");
        assert!(matches!(out(&wrong, "found_count"), Value::Int(0)));
        assert!(optional(out(&wrong, "rms")).is_none());
        let right = run(
            "std.find.circle",
            &image,
            circle_region(40.0, 40.0, 14.5, "image"),
            &[(
                "transition",
                Value::enumeration(
                    crate::caliper::TRANSITION,
                    VariantId::from_static("dark_to_light"),
                ),
            )],
        );
        assert!(valid(&right) && (found_circle(&right).unwrap().2 - 14.0).abs() < 0.03);
    }

    /// Two concentric edges (a ring): `first` along the outward search
    /// finds the inner one, `last` the outer one.
    #[test]
    fn selection_chooses_among_concentric_edges() {
        let image = render(100, 100, 40.0, 210.0, |x, y| {
            let d = (x - 50.4).hypot(y - 49.8);
            (12.0..20.0).contains(&d)
        });
        let pick = |selection: &'static str| {
            let o = run(
                "std.find.circle",
                &image,
                circle_region(50.0, 50.0, 16.0, "image"),
                &[
                    ("search_length", Value::Float(16.0)),
                    (
                        "selection",
                        Value::enumeration(
                            crate::caliper::SELECTION,
                            VariantId::from_static(selection),
                        ),
                    ),
                ],
            );
            found_circle(&o).unwrap().2
        };
        assert!((pick("first") - 12.0).abs() < 0.05);
        assert!((pick("last") - 20.0).abs() < 0.05);
    }

    /// Too few calipers for a circle give no circle: a status, not a
    /// fitted shape and not a radius of 0. (Collinear points are refused by
    /// the fit itself: `fitting::tests`.)
    #[test]
    fn insufficient_or_degenerate_edge_points_give_no_circle() {
        let image = hole(80, 80, 40.0, 40.0, 14.0);
        let two = run(
            "std.find.circle",
            &image,
            circle_region(40.0, 40.0, 14.0, "image"),
            &[("calipers", Value::Int(2))],
        );
        assert!(found_circle(&two).is_none() && !valid(&two));
        assert_eq!(state(&two), "too_few_points");
        assert!(matches!(out(&two, "found_count"), Value::Int(2)));
    }

    /// A hole half outside the image: the calipers outside find nothing
    /// (their profiles are absent), the visible arc still gives the circle.
    #[test]
    fn a_partly_visible_circle_is_found_from_its_visible_arc() {
        let image = hole(60, 80, 52.0, 40.0, 14.0);
        let o = run(
            "std.find.circle",
            &image,
            circle_region(52.0, 40.0, 14.0, "image"),
            &[("search_length", Value::Float(8.0))],
        );
        let (x, y, r) = found_circle(&o).unwrap();
        assert!((x - 52.0).abs() < 0.1 && (y - 40.0).abs() < 0.1 && (r - 14.0).abs() < 0.1);
        let Value::Int(count) = out(&o, "found_count") else {
            unreachable!()
        };
        assert!((10..32).contains(count), "{count}");
        let absent = out(&o, "profiles")
            .as_list()
            .unwrap()
            .items()
            .iter()
            .filter(|p| optional(p).is_none())
            .count();
        assert!(absent > 0);
    }

    /// The same inputs give the same outputs, bit for bit (RANSAC is
    /// seeded), on a noisy image with an outlier.
    #[test]
    fn find_tools_are_deterministic() {
        let mut state = 12345u64;
        let image = render(120, 100, 40.0, 210.0, |x, y| {
            let notch = (60.0..66.0).contains(&x) && y < 45.0;
            (30.0..70.0).contains(&y) && (20.0..100.0).contains(&x) && !notch
        });
        let noisy: Vec<u8> = image
            .data()
            .iter()
            .map(|&v| {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                (f64::from(v) + ((state >> 33) % 9) as f64 - 4.0).clamp(0.0, 255.0) as u8
            })
            .collect();
        let image = Image::from_vec(120, 100, ov_core::PixelFormat::Gray8, noisy).unwrap();
        let once = || {
            run(
                "std.find.rectangle",
                &image,
                rect(60.0, 50.0, 80.0, 40.0, 0.0),
                &[],
            )
        };
        let (a, b) = (once(), once());
        assert_eq!(a.len(), b.len());
        for ((pa, va), (pb, vb)) in a.iter().zip(&b) {
            assert_eq!(pa, pb);
            assert_eq!(format!("{va:?}"), format!("{vb:?}"), "{pa}");
        }
        assert!(optional(out(&a, "rectangle")).is_some());
    }

    /// Diagnostic levels (ADR 0045): the profiles are filled only at Full;
    /// every other output is the same at every level.
    #[test]
    fn diagnostic_levels_change_only_the_profiles() {
        let image = hole(80, 80, 40.2, 39.7, 14.0);
        let at = |level| {
            crate::test_support::run_node_at(
                level,
                "std.find.circle",
                &[
                    ("image", Value::Image(image.clone())),
                    ("region", circle_region(40.0, 40.0, 14.5, "image")),
                ],
            )
            .unwrap()
        };
        let full = at(ov_core::DiagnosticLevel::Full);
        for level in [
            ov_core::DiagnosticLevel::Off,
            ov_core::DiagnosticLevel::Summary,
        ] {
            let lower = at(level);
            assert_eq!(full.len(), lower.len());
            for ((port, a), (_, b)) in full.iter().zip(&lower) {
                if port.as_str() == "profiles" {
                    assert_eq!(a.as_list().unwrap().len(), 24);
                    assert_eq!(b.as_list().unwrap().len(), 0, "{level:?}");
                } else {
                    assert_eq!(format!("{a:?}"), format!("{b:?}"), "{port} at {level:?}");
                }
            }
        }
    }

    // ------------------------------------------------- plausibility (D4)

    fn circle_at(x: f64, y: f64, r: f64) -> Value {
        Value::structure(
            CIRCLE,
            vec![
                f("center", point_value(x, y, "image")),
                f("radius", Value::Float(r)),
            ],
        )
    }

    /// A straight edge through the search ring: the calipers on one side
    /// find nearly collinear points, and the best circle through them is
    /// huge with its centre far away. That fit is good (small residuals)
    /// and implausible: no circle, status `implausible_center`, the fit
    /// kept apart as `rejected` (the showcase's transducer spacing of
    /// 11 991 px).
    #[test]
    fn a_straight_edge_is_not_a_circle() {
        // Bright left of x = 62, dark right; the expected circle centred
        // at (50, 50) with radius 12 meets it only on its right side.
        let image = render(100, 100, 220.0, 30.0, |x, _| x < 62.0);
        let o = run(
            "std.find.circle",
            &image,
            circle_at(50.0, 50.0, 12.0),
            &[
                ("sweep", Value::Float(120.0)),
                ("start_angle", Value::Float(-60.0)),
            ],
        );
        let status = state(&o);
        assert!(
            status == "implausible_center" || status == "degenerate",
            "{status}"
        );
        assert!(optional(out(&o, "circle")).is_none());
        assert!(matches!(out(&o, "valid"), Value::Bool(false)));
        if status == "implausible_center" {
            let rejected = optional(out(&o, "rejected")).unwrap();
            let centre = field(rejected, "center").unwrap();
            assert!(
                (num(centre, "x") - 50.0).abs() > 10.0,
                "far from the expected centre"
            );
        }
    }

    /// A disc displaced within the search band is found where it is; a
    /// displacement beyond an explicit limit is `implausible_center`, a
    /// radius beyond one `implausible_size`, and the fit stays available
    /// as `rejected`.
    #[test]
    fn a_displaced_circle_is_valid_within_its_limits() {
        let (cx, cy, r) = (54.0, 47.0, 20.0);
        let image = render(100, 100, 210.0, 40.0, |x, y| (x - cx).hypot(y - cy) < r);
        let expected = || circle_at(50.0, 50.0, 22.0);
        let o = run("std.find.circle", &image, expected(), &[]);
        assert_eq!(state(&o), "fitted");
        let c = optional(out(&o, "circle")).unwrap().clone();
        let centre = field(&c, "center").unwrap();
        assert!((num(centre, "x") - cx).abs() < 0.1 && (num(centre, "y") - cy).abs() < 0.1);
        assert!((num(&c, "radius") - r).abs() < 0.1);
        assert!(optional(out(&o, "rejected")).is_none());
        assert!(number(out(&o, "support")).unwrap() > 0.9);
        // The centre is 5 px away: a limit of 3 rejects it.
        let o = run(
            "std.find.circle",
            &image,
            expected(),
            &[("max_center_offset", Value::some(Value::Float(3.0)))],
        );
        assert_eq!(state(&o), "implausible_center");
        assert!(optional(out(&o, "circle")).is_none());
        assert!(optional(out(&o, "rejected")).is_some());
        // The radius is 2 px off: a limit of 1 rejects it.
        let o = run(
            "std.find.circle",
            &image,
            expected(),
            &[("max_size_deviation", Value::some(Value::Float(1.0)))],
        );
        assert_eq!(state(&o), "implausible_size");
        // A limit that is not a number ≥ 0 is refused.
        let err = run_node(
            "std.find.circle",
            &[
                ("image", Value::Image(image.clone())),
                ("region", expected()),
                ("max_size_deviation", Value::some(Value::Float(-1.0))),
            ],
        )
        .unwrap_err();
        assert_eq!(err.code.as_deref(), Some("value-out-of-range"));
    }

    /// A valid partial observation: a quarter arc is found and plausible;
    /// Minimum Support counts the calipers that gave an inlier edge.
    #[test]
    fn a_partial_arc_is_plausible_and_support_is_counted() {
        let (cx, cy, r) = (50.0, 50.0, 25.0);
        // Only the upper right quadrant of the disc's rim has contrast.
        let image = render(100, 100, 210.0, 40.0, |x, y| {
            (x - cx).hypot(y - cy) < r || x < cx || y > cy
        });
        let o = run(
            "std.find.circle",
            &image,
            circle_at(cx, cy, r),
            &[("min_support", Value::Float(0.5))],
        );
        // About a quarter of the 24 calipers see the rim.
        assert_eq!(state(&o), "insufficient_support");
        let support = number(out(&o, "support")).unwrap();
        assert!((0.15..0.4).contains(&support), "{support}");
        let o = run("std.find.circle", &image, circle_at(cx, cy, r), &[]);
        assert_eq!(state(&o), "fitted");
        let c = optional(out(&o, "circle")).unwrap().clone();
        assert!((num(&c, "radius") - r).abs() < 0.2, "{}", num(&c, "radius"));
    }

    /// A line found across its band instead of along it (the wrong edge,
    /// steeper than the band allows) is `outside_search_region`; the same
    /// edge within the band is fitted.
    #[test]
    fn a_line_that_leaves_its_band_is_rejected() {
        // An edge at 30° through (60, 40); the expected line is horizontal
        // with a band of ±12, so at ±40 px along it the edge is ±23 px off.
        let slope = 30f64.to_radians().tan();
        let image = render(120, 90, 40.0, 200.0, |x, y| y > 40.0 + slope * (x - 60.0));
        let o = run(
            "std.find.line",
            &image,
            rect(60.0, 40.0, 90.0, 24.0, 0.0),
            &[],
        );
        let status = state(&o);
        assert_eq!(status, "outside_search_region");
        assert!(optional(out(&o, "line")).is_none());
        assert!(optional(out(&o, "rejected")).is_some());
        // Expected at the right angle, it is found.
        let o = run(
            "std.find.line",
            &image,
            rect(60.0, 40.0, 90.0, 24.0, 30.0),
            &[],
        );
        assert_eq!(state(&o), "fitted");
    }

    /// A rectangle whose expected side is far from the edge its calipers
    /// find on a slant is not published; Side Status says which side.
    #[test]
    fn a_rectangle_with_an_implausible_side_is_not_valid() {
        // A 40 × 30 bright rectangle at (60, 45), but its right side cut
        // on a slant from x = 70 (top) to x = 90 (bottom).
        let image = render(130, 100, 30.0, 220.0, |x, y| {
            let right = 70.0 + (y - 30.0) * 20.0 / 30.0;
            (40.0..right).contains(&x) && (30.0..60.0).contains(&y)
        });
        let o = run(
            "std.find.rectangle",
            &image,
            rect(60.0, 45.0, 40.0, 30.0, 0.0),
            &[
                ("search_length", Value::Float(30.0)),
                ("max_offset", Value::some(Value::Float(4.0))),
            ],
        );
        assert!(matches!(out(&o, "valid"), Value::Bool(false)));
        let sides: Vec<String> = out(&o, "side_status")
            .as_list()
            .unwrap()
            .items()
            .iter()
            .map(|s| s.as_enum().unwrap().variant().as_str().to_owned())
            .collect();
        assert_eq!(sides[1], "outside_search_region", "{sides:?}");
        assert_eq!(sides[0], "fitted");
    }
}
