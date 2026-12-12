//! How far features are from their ideal shape, direction, place and
//! spacing. Engineering indicators of what the image shows of one edge;
//! none of them is an evaluation of a geometrical tolerance after ISO 1101,
//! which has its own rules for datums, filters and reference fits.

use ov_core::{ExecContext, MappingValue, NodeDefinition, NodeError, Registrar};

use super::geometry::{Line, Transform};
use super::metrology::{LENGTHS, POINTS, Settings, common, deliver, ends, outputs, span};
use super::{NONE, Ports, add, get, node, put, refuse};
use crate::measure::{self, Functional, Inputs, LengthResult, Measured, Refusal};
use crate::record::{At, Length, Points, literal_list};

const FORM: &str = "Metrology/Form and Place";

const BIAS: &str = "Noise makes a perfect edge look worse, the more positions the worse: compare \
                    with From Noise Alone.";

pub(super) fn register(r: &mut Registrar) {
    shapes(r);
    directions(r);
    position(r);
    spacing(r);
}

fn edge(id: &'static str, name: &str, text: &str) -> NodeDefinition {
    node(id, name, FORM, &format!("{text} {BIAS}")).takes::<Points>(
        "points",
        "Edge Positions",
        "Found along the edge, in the image.",
    )
}

fn with_noise(d: NodeDefinition) -> NodeDefinition {
    outputs::<Length>(d).gives::<Option<Length>>(
        "from_noise",
        "From Noise Alone",
        "About what a perfect edge would give with this localisation deviation. A value not well \
         above it says nothing about the part. None: the deviation is not known.",
    )
}

/// Measures the width of a band around edge positions, `datum` after them.
fn band(
    ctx: &mut ExecContext<'_>,
    what: &str,
    method: &str,
    closed: bool,
    datum: Result<&[[f64; 2]], &str>,
    f: &Functional<'_>,
) -> Result<(), NodeError> {
    let s = Settings::read(ctx)?;
    let p: Points = get(ctx, "points")?;
    if !p.xy.is_empty() {
        s.check_frame(&p.frame)?;
    }
    let how = s.how(method, closed, ctx);
    let record = match datum {
        _ if p.xy.is_empty() => how.refused::<Length>(Refusal::missing(what)),
        Err(missing) => how.refused::<Length>(Refusal::missing(missing)),
        Ok(datum) => {
            let all = [&p.xy, datum].concat();
            how.measure::<Length>(&Inputs::points(&all, s.sigma), &p.xy, f)?
        }
    };
    let noise = s.sigma.and_then(|sigma| {
        record.value.as_ref()?;
        let n = p.xy.len() as f64;
        let middle = [0, 1].map(|k| p.xy.iter().map(|p| p[k]).sum::<f64>() / n);
        let j = s.mapping.0.jacobian(middle).ok()?;
        let size = (j[0][0] * j[1][1] - j[0][1] * j[1][0]).abs().sqrt();
        let info = s.mapping.info();
        Some(Length::of(
            sigma * size * measure::expected_range(p.xy.len()) * info.metres_per_unit?,
            &info.unit,
        ))
    });
    put(ctx, "from_noise", &noise)?;
    deliver::<Length>(ctx, &record)
}

fn shapes(r: &mut Registrar) {
    let d = edge(
        "calib.measure.roundness",
        "Roundness",
        "How far an edge is from round on the plane: its largest less its smallest distance from \
         the centre of the circle fitted to it.",
    );
    add(r, with_noise(common(d, "roundness", POINTS)), |ctx| {
        band(
            ctx,
            "the circle",
            "radial range about the fitted circle",
            true,
            Ok(&[]),
            &measure::roundness,
        )
    });
    let d = edge(
        "calib.measure.straightness",
        "Straightness",
        "How far an edge is from straight on the plane: the width of the strip along the line \
         fitted to it that holds all of it. The lens is taken out first.",
    );
    add(r, with_noise(common(d, "straightness", POINTS)), |ctx| {
        band(
            ctx,
            "the edge",
            "range about the fitted line",
            false,
            Ok(&[]),
            &measure::straightness,
        )
    });
}

fn directions(r: &mut Registrar) {
    let datum = |d: NodeDefinition| {
        span(d.takes::<Option<Line>>(
            "datum",
            "Datum",
            "The edge it is compared with, as a line fitted in the image.",
        ))
    };
    let d = datum(edge(
        "calib.measure.parallelism",
        "Parallelism",
        "How far an edge is from parallel to a datum edge: the width of the strip along the \
         datum that holds all of it.",
    ));
    add(r, with_noise(common(d, "parallelism", POINTS)), |ctx| {
        along(ctx, "range along the datum", false)
    });
    let d = datum(edge(
        "calib.measure.perpendicularity",
        "Perpendicularity",
        "How far an edge is from square to a datum edge: the width of the strip square to the \
         datum that holds all of it.",
    ));
    add(
        r,
        with_noise(common(d, "perpendicularity", POINTS)),
        |ctx| along(ctx, "range square to the datum", true),
    );
}

fn along(ctx: &mut ExecContext<'_>, method: &str, across: bool) -> Result<(), NodeError> {
    let line: Option<Line> = get(ctx, "datum")?;
    let length: f64 = get(ctx, "span")?;
    let two = match &line {
        Some(l) => {
            Settings::read(ctx)?.check_frame(&l.origin.frame)?;
            Some(ends(l, length)?)
        }
        None => None,
    };
    let datum = two.as_ref().map(|t| &t[..]).ok_or("the datum");
    band(ctx, "the edge", method, false, datum, &move |m, x| {
        measure::strip(m, x, across)
    })
}

fn position(r: &mut Registrar) {
    let d = node(
        "calib.measure.position",
        "Position Deviation",
        FORM,
        "How far a feature is from where the drawing puts it: the distance, and the offsets along \
         the axes the nominal position is given in. A position tolerance on a drawing is a \
         diameter, twice the distance allowed. Near 0 the uncertainty of the distance is only \
         right by Monte Carlo; that of the offsets always is.",
    )
    .takes_or::<Option<At>>(
        "point",
        "Position",
        "Where the feature was found in the image. For holes seen at an angle give Circle Edge \
         instead.",
        NONE,
    )
    .takes_or::<Points>(
        "edge",
        "Circle Edge",
        "Or positions on the edge of a circle: its centre on the plane is the feature.",
        literal_list(),
    )
    .takes::<At>(
        "nominal",
        "Nominal Position",
        "From the drawing: in the plane's frame, or in the frame of the part with its pose given.",
    )
    .takes_or::<Option<Transform>>(
        "pose",
        "Part Pose",
        "From the part to the plane (Pose on the Plane). Its own uncertainty is not evaluated.",
        NONE,
    );
    let d = outputs::<Length>(common(d, "position", POINTS))
        .gives::<LengthResult>("offset_x", "Offset X", "Found less nominal.")
        .gives::<LengthResult>("offset_y", "Offset Y", "Found less nominal.");
    add(r, d, |ctx| {
        let s = Settings::read(ctx)?;
        let point: Option<At> = get(ctx, "point")?;
        let edge: Points = get(ctx, "edge")?;
        let nominal: At = get(ctx, "nominal")?;
        let pose: Option<Transform> = get(ctx, "pose")?;
        let plane = s.mapping.info().to.clone();
        // Nominal on the plane, and the angle of its axes there.
        let placed = if nominal.frame == plane {
            Ok((nominal.xy(), 0.0))
        } else {
            match &pose {
                Some(t) if t.from == nominal.frame && t.to == plane => {
                    let (sin, cos) = t.angle.0.sin_cos();
                    let [x, y] = nominal.xy();
                    Ok((
                        [
                            t.x + t.scale * (cos * x - sin * y),
                            t.y + t.scale * (sin * x + cos * y),
                        ],
                        t.angle.0,
                    ))
                }
                Some(t) => {
                    return Err(refuse(
                        "frame-mismatch",
                        format!(
                            "the nominal position is in frame `{}`, the pose leads from `{}` to \
                             `{}`, the plane is `{plane}`",
                            nominal.frame, t.from, t.to
                        ),
                    ));
                }
                None => Err("the part"),
            }
        };
        let circle = !edge.xy.is_empty();
        let p = if circle {
            s.check_frame(&edge.frame)?;
            edge.xy
        } else {
            s.frames(&point)?;
            point.iter().map(At::xy).collect()
        };
        let found = match placed {
            Ok(_) if p.is_empty() => Err("the feature"),
            other => other,
        };
        let results = [
            (s.measurand.clone(), 0),
            (format!("{} x", s.measurand), 1),
            (format!("{} y", s.measurand), 2),
        ]
        .map(|(name, which)| -> Result<LengthResult, NodeError> {
            let mut how = s.how(
                if circle {
                    "centre of the circle fitted on the plane, against the nominal position"
                } else {
                    "against the nominal position"
                },
                circle,
                ctx,
            );
            how.measurand = name;
            let (at, turn) = match &found {
                Ok(f) => *f,
                Err(what) => return Ok(how.refused::<Length>(Refusal::missing(what))),
            };
            let (sin, cos) = turn.sin_cos();
            let f = |m: &MappingValue, x: &[f64]| {
                let c = if circle {
                    measure::circle_of_points(m, x)?.centre
                } else {
                    m.0.map([x[0], x[1]])?
                };
                let d = [c[0] - at[0], c[1] - at[1]];
                Ok(match which {
                    0 => d[0].hypot(d[1]),
                    1 => cos * d[0] + sin * d[1],
                    _ => cos * d[1] - sin * d[0],
                })
            };
            let record = how.measure::<Length>(&Inputs::points(&p, s.sigma), &p, &f)?;
            if nominal.frame == plane {
                return Ok(record);
            }
            let mut body = record.body();
            if body.value.is_some() {
                body.not_evaluated.push("the pose of the part".into());
            }
            Ok(Length::record(body))
        });
        let [distance, x, y] = results;
        put(ctx, "offset_x", &x?)?;
        put(ctx, "offset_y", &y?)?;
        deliver::<Length>(ctx, &distance?)
    });
}

fn spacing(r: &mut Registrar) {
    let d = node(
        "calib.measure.spacing",
        "Spacing",
        LENGTHS,
        "The physical distances between neighbours of a row of features: the pitch of holes, pins \
         or teeth, each with its uncertainty.",
    )
    .takes::<Points>("points", "Positions", "In order along the row.")
    .takes_or::<bool>(
        "closed",
        "Closed",
        "Also from the last back to the first: a bolt circle.",
        false,
    )
    .takes_or::<i64>(
        "expected",
        "Expected Positions",
        "With another number nothing is measured: a missed hole would look like a double pitch. \
         0: any.",
        0i64,
    );
    let d = common(d, "spacing", POINTS)
        .gives::<Vec<LengthResult>>("measurements", "Measurements", "One for each neighbour.")
        .gives::<Option<Length>>("smallest", "Smallest", "None unless valid.")
        .gives::<Option<Length>>("largest", "Largest", "None unless valid.")
        .gives::<Option<Length>>("mean", "Mean", "None unless valid.")
        .gives::<bool>("valid", "Valid", "Every distance has a value.")
        .gives::<String>("reason", "Reason", "Why not; empty when valid.");
    add(r, d, |ctx| {
        let s = Settings::read(ctx)?;
        let p: Points = get(ctx, "points")?;
        let closed: bool = get(ctx, "closed")?;
        let expected: i64 = get(ctx, "expected")?;
        if !p.xy.is_empty() {
            s.check_frame(&p.frame)?;
        }
        let n = p.xy.len();
        let mut reason = String::new();
        let mut out = Vec::new();
        if expected != 0 && i64::try_from(n) != Ok(expected) {
            reason = format!("feature-missing: {n} positions were found, {expected} are expected");
        } else if n < 2 || (closed && n < 3) {
            reason = format!("feature-missing: {n} positions have no spacing");
        } else {
            for i in 0..if closed { n } else { n - 1 } {
                let mut how = s.how("point to point", false, ctx);
                how.measurand = format!("{} {}", s.measurand, i + 1);
                let two = [p.xy[i], p.xy[(i + 1) % n]];
                let record = how.measure::<Length>(
                    &Inputs::points(&two, s.sigma),
                    &two,
                    &measure::distance,
                )?;
                if reason.is_empty() {
                    reason = if record.value.is_none() {
                        record.reason.clone()
                    } else {
                        String::new()
                    };
                }
                out.push(record);
            }
        }
        let values: Vec<f64> = out
            .iter()
            .filter_map(|r| Some(r.value.as_ref()?.si()))
            .collect();
        let unit = &s.mapping.info().unit;
        let give = |v: f64| reason.is_empty().then(|| Length::of(v, unit));
        put(
            ctx,
            "smallest",
            &give(values.iter().copied().fold(f64::MAX, f64::min)),
        )?;
        put(
            ctx,
            "largest",
            &give(values.iter().copied().fold(f64::MIN, f64::max)),
        )?;
        put(
            ctx,
            "mean",
            &give(values.iter().sum::<f64>() / values.len().max(1) as f64),
        )?;
        put(ctx, "valid", &reason.is_empty())?;
        put(ctx, "reason", &reason)?;
        put(ctx, "measurements", &out)
    });
}
