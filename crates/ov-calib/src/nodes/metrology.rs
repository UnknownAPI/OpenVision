//! Nodes that measure on the calibrated plane, judge and summarise.
//!
//! Every measurement maps positions first and measures on the plane. A
//! feature that was not found, a position outside the calibrated region or
//! an impossible geometry gives a result without a value and with its
//! reason: such a part is neither good nor bad.

use std::f64::consts::PI;

use ov_core::{ExecContext, Image, MappingValue, NodeDefinition, NodeError, Registrar};

use super::geometry::{Circle, Ellipse, Line, Polygon, Segment};
use super::{NONE, Ports, add, get, node, put, refuse, text};
use crate::conform::{Decision, Judging, Missing, Outcome, Recorded, Repeat, Rule, conform};
use crate::measure::{
    self, AngleResult, AreaResult, Boundary, Contribution, Functional, Inputs, LengthResult,
    Measured, Measuring, PlaneEllipse, Propagation, Refusal, boundaries,
};
use crate::record::{Angle, Area, At, Length, Points, literal_list, record};

pub(super) const LENGTHS: &str = "Metrology/Lengths";
const AREAS: &str = "Metrology/Areas";
const ANGLES: &str = "Metrology/Angles";
const DECISIONS: &str = "Metrology/Decisions";

record! {
    /// One region of a mask or label map on the plane.
    RegionMeasurement = "calib.region_measurement", "Region Measurement",
        "A region of an image as it lies on the calibrated plane." {
        label: i64, "Label", "Its value in the label map; 1 for a mask.";
        pixels: i64, "Pixels", "How many pixels it has.";
        area: AreaResult, "Area", "The sum of its pixels, each as large as it is on the plane.";
        center: Option<At>, "Centre", "Its centre of gravity on the plane.";
        image_center: At, "Image Centre", "Its centre of gravity in the image.";
        equivalent_diameter: Option<Length>, "Equivalent Diameter", "Of the circle of the same area.";
        width: Option<Length>, "Width", "Its extent along the plane's x axis.";
        height: Option<Length>, "Height", "Its extent along the plane's y axis.";
        perimeter: Option<Length>, "Perimeter", "Of its outline and holes, through the middles of the pixels' sides: up to 8 % long for slanted edges.";
        orientation: Option<Angle>, "Orientation", "Of its longest extent; none for a round region.";
    }
}

pub(super) fn register(r: &mut Registrar) {
    lengths(r);
    circles(r);
    angles(r);
    areas(r);
    decisions::<Length>(r, &Names::LENGTH);
    decisions::<Area>(r, &Names::AREA);
    decisions::<Angle>(r, &Names::ANGLE);
}

// ---------------------------------------------------- what they share

/// Text for the localisation of points.
pub(super) const POINTS: &str = "The standard deviation of every coordinate in pixels, independent of the \
                      others: from repeated measurements, the fit's residuals or experience. \
                      None: unknown, and then listed as not evaluated.";

pub(super) fn common(d: NodeDefinition, measurand: &str, sigma: &str) -> NodeDefinition {
    d.takes::<MappingValue>(
        "mapping",
        "Calibration",
        "From the image to a physical plane: a calibration or a mapping with a unit.",
    )
    .takes_or::<String>(
        "measurand",
        "Measurand",
        "What is measured, for reports.",
        text(measurand),
    )
    .takes_or::<Option<f64>>("sigma", "Localisation Deviation", sigma, NONE)
    .takes_or::<Vec<Contribution>>(
        "sources",
        "Further Sources",
        "Uncertainties the image cannot show: the target, temperature, the height of the part.",
        literal_list(),
    )
    .tuned::<Propagation>(
        "propagation",
        "Propagation",
        "How uncertainties are carried to the result.",
        text("linear"),
    )
    .tuned::<f64>(
        "coverage_factor",
        "Coverage Factor",
        "Expanded = factor × standard uncertainty; 2 covers about 95 % of a normal distribution.",
        2.0,
    )
    .tuned::<i64>(
        "trials",
        "Trials",
        "Of a Monte Carlo evaluation.",
        10_000i64,
    )
    .tuned::<i64>("seed", "Seed", "Of a Monte Carlo evaluation.", 1i64)
    .tuned::<bool>(
        "extrapolate",
        "Extrapolate",
        "Accept positions outside the calibrated region; the result says so.",
        false,
    )
}

pub(super) fn outputs<Q: Recorded>(d: NodeDefinition) -> NodeDefinition {
    d.gives::<Q::Record>(
        "measurement",
        "Measurement",
        "The value with its uncertainty, calibration and status.",
    )
    .gives::<Option<Q>>("value", "Value", "None unless valid.")
    .gives::<bool>("valid", "Valid", "There is a value.")
    .gives::<Option<Q>>(
        "uncertainty",
        "Standard Uncertainty",
        "Combined, one standard deviation. None: not known.",
    )
}

/// The inputs every measurement has.
pub(super) struct Settings {
    pub(super) mapping: MappingValue,
    pub(super) measurand: String,
    pub(super) sigma: Option<f64>,
    pub(super) sources: Vec<Contribution>,
    pub(super) propagation: Propagation,
    pub(super) coverage_factor: f64,
    pub(super) trials: u32,
    pub(super) seed: u64,
    pub(super) extrapolate: bool,
}

impl Settings {
    pub(super) fn read(ctx: &ExecContext<'_>) -> Result<Self, NodeError> {
        let s = Self {
            mapping: get(ctx, "mapping")?,
            measurand: get(ctx, "measurand")?,
            sigma: get(ctx, "sigma")?,
            sources: get(ctx, "sources")?,
            propagation: get(ctx, "propagation")?,
            coverage_factor: get(ctx, "coverage_factor")?,
            trials: get(ctx, "trials")?,
            seed: get::<i64>(ctx, "seed")? as u64,
            extrapolate: get(ctx, "extrapolate")?,
        };
        let wrong = |t: &str| Err(refuse("invalid-uncertainty", t));
        if s.sigma.is_some_and(|v| !(v.is_finite() && v >= 0.0)) {
            return wrong("the localisation deviation must be a number not below zero");
        }
        if !(s.coverage_factor.is_finite() && s.coverage_factor > 0.0) {
            return wrong("the coverage factor must be positive");
        }
        if s.sources
            .iter()
            .any(|c| !(c.standard.is_finite() && c.standard >= 0.0 && c.sensitivity.is_finite()))
        {
            return wrong("a standard uncertainty must be a number not below zero");
        }
        Ok(s)
    }

    pub(super) fn how<'a>(
        &'a self,
        method: &str,
        closed: bool,
        ctx: &ExecContext<'a>,
    ) -> Measuring<'a> {
        Measuring {
            mapping: &self.mapping,
            measurand: self.measurand.clone(),
            method: method.to_owned(),
            extrapolate: self.extrapolate,
            propagation: self.propagation,
            trials: self.trials,
            seed: self.seed,
            coverage_factor: self.coverage_factor,
            others: &self.sources,
            closed,
            cancel: ctx.cancellation(),
        }
    }

    /// Refuses geometry of another frame: coordinates would be read wrongly.
    pub(super) fn check_frame(&self, frame: &str) -> Result<(), NodeError> {
        let from = &self.mapping.info().from;
        if frame == from {
            return Ok(());
        }
        Err(refuse(
            "frame-mismatch",
            format!("the geometry is in frame `{frame}`, the calibration starts in `{from}`"),
        ))
    }

    pub(super) fn frames<'p>(
        &self,
        points: impl IntoIterator<Item = &'p At>,
    ) -> Result<(), NodeError> {
        points
            .into_iter()
            .try_for_each(|p| self.check_frame(&p.frame))
    }
}

pub(super) fn deliver<Q: Recorded>(
    ctx: &mut ExecContext<'_>,
    record: &Q::Record,
) -> Result<(), NodeError> {
    let b = Q::body(record);
    put(ctx, "value", &b.value)?;
    put(ctx, "valid", &b.value.is_some())?;
    put(ctx, "uncertainty", &b.uncertainty)?;
    put(ctx, "measurement", record)
}

/// Measures positions, or says which feature is missing.
fn positions<Q: Recorded>(
    ctx: &mut ExecContext<'_>,
    method: &str,
    closed: bool,
    found: Result<Vec<[f64; 2]>, &str>,
    f: &Functional<'_>,
) -> Result<(), NodeError> {
    let s = Settings::read(ctx)?;
    let how = s.how(method, closed, ctx);
    let record = match found {
        Err(what) => how.refused::<Q>(Refusal::missing(what)),
        Ok(p) => how.measure::<Q>(&Inputs::points(&p, s.sigma), &p, f)?,
    };
    deliver::<Q>(ctx, &record)
}

// ------------------------------------------------------------- lengths

fn lengths(r: &mut Registrar) {
    let d = node(
        "calib.measure.distance",
        "Distance",
        LENGTHS,
        "The physical distance of two positions. Centres of circles seen under perspective are \
         not exactly the centres of their images: use Centre Distance for holes.",
    )
    .takes::<Option<At>>("from", "From", "The first position.")
    .takes::<Option<At>>("to", "To", "The second position.");
    add(r, outputs::<Length>(common(d, "distance", POINTS)), |ctx| {
        let (a, b): (Option<At>, Option<At>) = (get(ctx, "from")?, get(ctx, "to")?);
        Settings::read(ctx)?.frames(a.iter().chain(&b))?;
        let found = match (a, b) {
            (Some(a), Some(b)) => Ok(vec![a.xy(), b.xy()]),
            (None, _) => Err("the first position"),
            _ => Err("the second position"),
        };
        positions::<Length>(ctx, "point to point", false, found, &measure::distance)
    });

    let d = node(
        "calib.measure.point_line",
        "Distance to Line",
        LENGTHS,
        "The physical distance of a position from a line, square to it on the plane.",
    )
    .takes::<Option<At>>("point", "Point", "The position.")
    .takes::<Option<Line>>("line", "Line", "The line, unbounded.");
    let d = span(d);
    add(r, outputs::<Length>(common(d, "distance", LINES)), |ctx| {
        let p: Option<At> = get(ctx, "point")?;
        let l: Option<Line> = get(ctx, "line")?;
        let s = Settings::read(ctx)?;
        s.frames(p.iter().chain(l.iter().map(|l| &l.origin)))?;
        let found = match (p, l) {
            (Some(p), Some(l)) => {
                let [a, b] = ends(&l, get(ctx, "span")?)?;
                Ok(vec![p.xy(), a, b])
            }
            (None, _) => Err("the position"),
            _ => Err("the line"),
        };
        positions::<Length>(ctx, "point to line", false, found, &measure::point_line)
    });

    let d = node(
        "calib.measure.width",
        "Width",
        LENGTHS,
        "Measures the physical distance between two nearly parallel edges: a \
        width, a gap or a spacing. It is the mean of the distances from the \
        middle of each edge to the other edge.",
    )
    .takes::<Option<Line>>("first", "First Edge", "From Find Line, for example.")
    .takes::<Option<Line>>("second", "Second Edge", "The other edge.");
    let d = span(d).takes_or::<Angle>(
        "parallel_within",
        "Parallel Within",
        "Edges that differ more in direction on the plane have no one distance: the result is \
         then invalid.",
        super::degrees(5.0),
    );
    add(r, outputs::<Length>(common(d, "width", LINES)), |ctx| {
        let (a, b): (Option<Line>, Option<Line>) = (get(ctx, "first")?, get(ctx, "second")?);
        let s = Settings::read(ctx)?;
        s.frames(a.iter().chain(&b).map(|l| &l.origin))?;
        let span: f64 = get(ctx, "span")?;
        let most = get::<Angle>(ctx, "parallel_within")?.0;
        let found = match (a, b) {
            (Some(a), Some(b)) => Ok([ends(&a, span)?, ends(&b, span)?].concat()),
            (None, _) => Err("the first edge"),
            _ => Err("the second edge"),
        };
        let f = move |m: &MappingValue, x: &[f64]| {
            let angle = measure::angle(m, x)?;
            let off = angle.min(PI - angle);
            if off > most {
                return Err(Refusal::geometry(format!(
                    "the edges differ by {:.2}° in direction",
                    off.to_degrees()
                )));
            }
            measure::gap(m, x)
        };
        positions::<Length>(ctx, "edge to edge", false, found, &f)
    });

    let d = node(
        "calib.measure.segment",
        "Segment Length",
        LENGTHS,
        "The physical length of a segment between its end points.",
    )
    .takes::<Option<Segment>>("segment", "Segment", "The segment.");
    add(r, outputs::<Length>(common(d, "length", POINTS)), |ctx| {
        let s: Option<Segment> = get(ctx, "segment")?;
        Settings::read(ctx)?.frames(s.iter().flat_map(|s| [&s.start, &s.end]))?;
        let found = s
            .map(|s| vec![s.start.xy(), s.end.xy()])
            .ok_or("the segment");
        positions::<Length>(ctx, "end to end", false, found, &measure::distance)
    });

    let d = node(
        "calib.measure.path",
        "Path Length",
        LENGTHS,
        "The physical length of a line through positions in order: a contour, a seam, a \
         perimeter. A contour along pixel edges is longer than the shape it follows; smooth or \
         fit it first when that matters.",
    )
    .takes::<Points>("points", "Points", "In order.")
    .takes_or::<bool>("closed", "Closed", "Back to the first one.", false);
    add(r, outputs::<Length>(common(d, "length", POINTS)), |ctx| {
        let p: Points = get(ctx, "points")?;
        let closed: bool = get(ctx, "closed")?;
        if !p.xy.is_empty() {
            Settings::read(ctx)?.check_frame(&p.frame)?;
        }
        let found = if p.xy.is_empty() {
            Err("the path")
        } else {
            Ok(p.xy)
        };
        let f = move |m: &MappingValue, x: &[f64]| measure::path(m, x, closed);
        positions::<Length>(ctx, "along the path", closed, found, &f)
    });
}

pub(super) const LINES: &str = "The standard deviation in pixels of where each line runs towards either end of its Edge \
                     Length, and of a point's coordinates. For a line fitted to n positions about \
                     1.4 · RMS / √n. None: unknown.";

pub(super) fn span(d: NodeDefinition) -> NodeDefinition {
    d.takes_or::<f64>(
        "span",
        "Edge Length",
        "How long the edge is that each line was fitted to, in pixels, centred at the line's \
         point. The uncertainty depends on it and, where the lens bends edges, the value.",
        100.0,
    )
}

/// Two positions on the edge a line was fitted to. A lens bends a straight
/// edge into nearly a parabola, and the line fitted to it meets that at
/// 1/√3 of its half length on either side: there, and not at its ends, the
/// line is where the edge is. How well the line is known at these two
/// places is also independent, as everything here assumes.
pub(super) fn ends(l: &Line, span: f64) -> Result<[[f64; 2]; 2], NodeError> {
    let n = l.direction.x.hypot(l.direction.y);
    if !(n > 0.0 && n.is_finite() && span > 0.0 && span.is_finite()) {
        return Err(refuse(
            "degenerate-geometry",
            "a line needs a direction and a length",
        ));
    }
    let (dx, dy) = (
        l.direction.x / n * span / 12f64.sqrt(),
        l.direction.y / n * span / 12f64.sqrt(),
    );
    Ok([
        [l.origin.x - dx, l.origin.y - dy],
        [l.origin.x + dx, l.origin.y + dy],
    ])
}

// ------------------------------------------------------------- circles

fn circles(r: &mut Registrar) {
    let d = node(
        "calib.measure.circle",
        "Circle Diameter",
        LENGTHS,
        "Measures the diameter of a circle on the calibrated plane from edge \
        positions found in the image. The positions are mapped to the plane \
        first and the circle is fitted there, so perspective and lens \
        distortion do not bias it. Deviation of the part from roundness \
        appears in the form error.",
    )
    .takes::<Points>(
        "points",
        "Edge Positions",
        "At least three, better many, all around.",
    )
    .takes_or::<Option<Length>>(
        "reject_beyond",
        "Reject Beyond",
        "A largest distance of a position from the circle that makes the result invalid. None: \
         any.",
        NONE,
    );
    add(
        r,
        outputs::<Length>(common(d, "diameter", POINTS))
            .gives::<Option<At>>("center", "Centre", "On the plane.")
            .gives::<Option<Length>>(
                "form_rms",
                "Form Error",
                "The root mean square distance of the positions from the circle.",
            )
            .gives::<Option<Length>>(
                "form_max",
                "Largest Form Error",
                "The largest distance of a position from the circle.",
            ),
        |ctx| {
            let p: Points = get(ctx, "points")?;
            let s = Settings::read(ctx)?;
            if !p.xy.is_empty() {
                s.check_frame(&p.frame)?;
            }
            let info = s.mapping.info();
            let metres = info.metres_per_unit.unwrap_or(f64::NAN);
            let most = match get::<Option<Length>>(ctx, "reject_beyond")? {
                Some(l) => l.metres().map_err(NodeError::invalid_input)? / metres,
                None => f64::INFINITY,
            };
            let how = s.how("circle fitted on the plane", true, ctx);
            let inputs = Inputs::points(&p.xy, s.sigma);
            let record = if p.xy.is_empty() {
                how.refused::<Length>(Refusal::missing("the circle"))
            } else {
                how.measure::<Length>(&inputs, &p.xy, &|m, x| {
                    let c = measure::circle_of_points(m, x)?;
                    if c.max > most {
                        return Err(Refusal::geometry(
                            "a position lies further from the circle than is accepted",
                        ));
                    }
                    Ok(2.0 * c.radius)
                })?
            };
            let circle = Length::body(&record)
                .value
                .and_then(|_| measure::circle_of_points(&s.mapping, &inputs.values).ok());
            let length = |v: f64| Length::of(v * metres, &info.unit);
            put(ctx, "center", &circle.map(|c| At::new(c.centre, &info.to)))?;
            put(ctx, "form_rms", &circle.map(|c| length(c.rms)))?;
            put(ctx, "form_max", &circle.map(|c| length(c.max)))?;
            deliver::<Length>(ctx, &record)
        },
    );

    let d = node(
        "calib.measure.ellipse",
        "Ellipse Axes",
        LENGTHS,
        "Both axes of an ellipse on the plane through edge positions found in the image, mapped \
         first and fitted there: a slot end, an oval hole, how far a hole is from round.",
    )
    .takes::<Points>(
        "points",
        "Edge Positions",
        "At least five, better many, all around.",
    );
    let d = common(d, "axis", POINTS)
        .gives::<LengthResult>(
            "major",
            "Major Axis",
            "Its full length with its uncertainty.",
        )
        .gives::<LengthResult>(
            "minor",
            "Minor Axis",
            "Its full length with its uncertainty.",
        )
        .gives::<bool>("valid", "Valid", "There is an ellipse.")
        .gives::<Option<At>>("center", "Centre", "On the plane.")
        .gives::<Option<Angle>>(
            "orientation",
            "Orientation",
            "Of the major axis on the plane. Means little for a nearly round one.",
        )
        .gives::<Option<Length>>(
            "form_rms",
            "Form Error",
            "The root mean square distance of the positions from the ellipse.",
        );
    add(r, d, |ctx| {
        let p: Points = get(ctx, "points")?;
        let s = Settings::read(ctx)?;
        if !p.xy.is_empty() {
            s.check_frame(&p.frame)?;
        }
        let inputs = Inputs::points(&p.xy, s.sigma);
        let axis = |name: &str, pick: fn(&PlaneEllipse) -> f64| {
            let mut how = s.how("ellipse fitted on the plane", true, ctx);
            how.measurand = format!("{name} {}", s.measurand);
            if p.xy.is_empty() {
                return Ok(how.refused::<Length>(Refusal::missing("the ellipse")));
            }
            how.measure::<Length>(&inputs, &p.xy, &|m, x| {
                Ok(2.0 * pick(&measure::ellipse_of_points(m, x)?))
            })
        };
        let major = axis("major", |e| e.semi_major)?;
        let minor = axis("minor", |e| e.semi_minor)?;
        let info = s.mapping.info();
        let found = Length::body(&major)
            .value
            .and_then(|_| measure::ellipse_of_points(&s.mapping, &inputs.values).ok());
        let metres = info.metres_per_unit.unwrap_or(f64::NAN);
        put(ctx, "valid", &found.is_some())?;
        put(ctx, "center", &found.map(|e| At::new(e.centre, &info.to)))?;
        put(ctx, "orientation", &found.map(|e| Angle(e.angle)))?;
        put(
            ctx,
            "form_rms",
            &found.map(|e| Length::of(e.rms * metres, &info.unit)),
        )?;
        put(ctx, "major", &major)?;
        put(ctx, "minor", &minor)
    });

    let d = node(
        "calib.measure.rectangle",
        "Rectangle Sides",
        LENGTHS,
        "Width and height of a rectangular part on the plane from its four edges, and how far \
         its corners are from square. Each side is the mean of the distances of one edge's \
         middle from the opposite edge.",
    )
    .takes::<Option<Line>>("left", "Left Edge", "Opposite the right one.")
    .takes::<Option<Line>>("right", "Right Edge", "Opposite the left one.")
    .takes::<Option<Line>>("top", "Top Edge", "Opposite the bottom one.")
    .takes::<Option<Line>>("bottom", "Bottom Edge", "Opposite the top one.");
    let d = common(span(d), "side", LINES)
        .gives::<LengthResult>("width", "Width", "Between the left and right edges.")
        .gives::<LengthResult>("height", "Height", "Between the top and bottom edges.")
        .gives::<AngleResult>(
            "squareness",
            "Squareness",
            "The largest deviation of a corner from 90°.",
        )
        .gives::<bool>("valid", "Valid", "All of them have a value.");
    add(r, d, |ctx| {
        let s = Settings::read(ctx)?;
        let span: f64 = get(ctx, "span")?;
        let mut found = Vec::new();
        let mut missing = None;
        for side in ["left", "right", "top", "bottom"] {
            match get::<Option<Line>>(ctx, side)? {
                Some(l) => {
                    s.check_frame(&l.origin.frame)?;
                    found.extend(ends(&l, span)?);
                }
                None => missing = missing.or(Some(side)),
            }
        }
        let mut how = s.how("edge to edge", false, ctx);
        let (width, height, square);
        if let Some(side) = missing {
            let why = || Refusal::missing(&format!("the {side} edge"));
            how.measurand = format!("width {}", s.measurand);
            width = how.refused::<Length>(why());
            how.measurand = format!("height {}", s.measurand);
            height = how.refused::<Length>(why());
            how.measurand = "squareness".into();
            square = how.refused::<Angle>(why());
        } else {
            let side = |how: &Measuring<'_>, p: &[[f64; 2]]| {
                how.measure::<Length>(&Inputs::points(p, s.sigma), p, &measure::gap)
            };
            how.measurand = format!("width {}", s.measurand);
            width = side(&how, &found[..4])?;
            how.measurand = format!("height {}", s.measurand);
            height = side(&how, &found[4..])?;
            how.measurand = "squareness".into();
            square = how.measure::<Angle>(&Inputs::points(&found, s.sigma), &found, &|m, x| {
                let mut worst = 0.0f64;
                for a in [0, 4] {
                    for b in [8, 12] {
                        let pair = [&x[a..a + 4], &x[b..b + 4]].concat();
                        worst = worst.max((measure::angle(m, &pair)? - PI / 2.0).abs());
                    }
                }
                Ok(worst)
            })?;
        }
        let valid = Length::body(&width).value.is_some()
            && Length::body(&height).value.is_some()
            && Angle::body(&square).value.is_some();
        put(ctx, "valid", &valid)?;
        put(ctx, "width", &width)?;
        put(ctx, "height", &height)?;
        put(ctx, "squareness", &square)
    });

    let d = node(
        "calib.measure.disc",
        "Diameter of a Fitted Shape",
        LENGTHS,
        "The diameter of the circle on the plane whose image is a fitted circle or ellipse. Use \
         it when only the fit is at hand; Circle Diameter from the edge positions avoids fitting \
         the wrong shape under perspective.",
    )
    .takes_or::<Option<Circle>>("circle", "Circle", "Fitted in the image.", NONE)
    .takes_or::<Option<Ellipse>>("ellipse", "Ellipse", "Fitted in the image.", NONE);
    let sigma = "The standard deviation in pixels of the fitted centre and half axes. None: \
                 unknown.";
    add(
        r,
        outputs::<Length>(common(d, "diameter", sigma)).gives::<Option<At>>(
            "center",
            "Centre",
            "On the plane: the true centre, not the image of the ellipse's centre.",
        ),
        |ctx| {
            let s = Settings::read(ctx)?;
            let shape = match (
                get::<Option<Circle>>(ctx, "circle")?,
                get::<Option<Ellipse>>(ctx, "ellipse")?,
            ) {
                (Some(_), Some(_)) => {
                    return Err(NodeError::invalid_input(
                        "give a circle or an ellipse, not both",
                    ));
                }
                (Some(c), None) => Some((c.center, c.radius, c.radius, 0.0)),
                (None, Some(e)) => Some((e.center, e.semi_major, e.semi_minor, e.angle.0)),
                (None, None) => None,
            };
            s.frames(shape.iter().map(|s| &s.0))?;
            let how = s.how("circle of the mapped outline", true, ctx);
            let mut center = None;
            let record = match shape {
                None => how.refused::<Length>(Refusal::missing("the circle")),
                Some((c, a, b, angle)) => {
                    // The turn of the axes as an arc of the major one, so
                    // that every input is a length in pixels.
                    let x = vec![c.x, c.y, a, b, angle * a];
                    let params = move |x: &[f64]| [x[0], x[1], x[2], x[3], x[4] / a];
                    let f = |m: &MappingValue, x: &[f64]| {
                        Ok(2.0 * measure::circle_of_ellipse(m, &params(x))?.radius)
                    };
                    let outline = measure::ellipse_outline(&params(&x), 64);
                    let inputs = Inputs {
                        values: x,
                        sigma: s.sigma,
                    };
                    let record = how.measure::<Length>(&inputs, &outline, &f)?;
                    if Length::body(&record).value.is_some() {
                        center = measure::circle_of_ellipse(&s.mapping, &params(&inputs.values))
                            .ok()
                            .map(|c| At::new(c.centre, &s.mapping.info().to));
                    }
                    record
                }
            };
            put(ctx, "center", &center)?;
            deliver::<Length>(ctx, &record)
        },
    );

    let d = node(
        "calib.measure.centre_distance",
        "Centre Distance",
        LENGTHS,
        "The physical distance of the centres of two circles, each fitted on the plane through \
         its edge positions: the pitch of two holes.",
    )
    .takes::<Points>("first", "First Circle", "Edge positions in the image.")
    .takes::<Points>("second", "Second Circle", "Edge positions in the image.");
    add(
        r,
        outputs::<Length>(common(d, "centre distance", POINTS)),
        |ctx| {
            let (a, b): (Points, Points) = (get(ctx, "first")?, get(ctx, "second")?);
            let s = Settings::read(ctx)?;
            for p in [&a, &b].into_iter().filter(|p| !p.xy.is_empty()) {
                s.check_frame(&p.frame)?;
            }
            let n = a.xy.len();
            let found = match (a.xy.is_empty(), b.xy.is_empty()) {
                (true, _) => Err("the first circle"),
                (_, true) => Err("the second circle"),
                _ => Ok([a.xy, b.xy].concat()),
            };
            let f = move |m: &MappingValue, x: &[f64]| {
                let (a, b) = x.split_at(2 * n);
                let (a, b) = (
                    measure::circle_of_points(m, a)?.centre,
                    measure::circle_of_points(m, b)?.centre,
                );
                Ok((a[0] - b[0]).hypot(a[1] - b[1]))
            };
            positions::<Length>(ctx, "centre to centre", false, found, &f)
        },
    );
}

// -------------------------------------------------------------- angles

fn angles(r: &mut Registrar) {
    let d = node(
        "calib.measure.angle",
        "Angle",
        ANGLES,
        "The angle between two lines on the plane, 0° to 90°, or between their directions, 0° to \
         180°. Seen under perspective, angles in the image are different ones.",
    )
    .takes::<Option<Line>>("first", "First Line", "The first line.")
    .takes::<Option<Line>>("second", "Second Line", "The second line.")
    .takes_or::<bool>(
        "directed",
        "Directed",
        "Between the directions rather than the lines.",
        false,
    );
    add(
        r,
        outputs::<Angle>(common(span(d), "angle", LINES)),
        |ctx| {
            let (a, b): (Option<Line>, Option<Line>) = (get(ctx, "first")?, get(ctx, "second")?);
            let s = Settings::read(ctx)?;
            s.frames(a.iter().chain(&b).map(|l| &l.origin))?;
            let directed: bool = get(ctx, "directed")?;
            let span: f64 = get(ctx, "span")?;
            let found = match (a, b) {
                (Some(a), Some(b)) => Ok([ends(&a, span)?, ends(&b, span)?].concat()),
                (None, _) => Err("the first line"),
                _ => Err("the second line"),
            };
            let f = move |m: &MappingValue, x: &[f64]| {
                let a = measure::angle(m, x)?;
                Ok(if directed { a } else { a.min(PI - a) })
            };
            positions::<Angle>(ctx, "direction to direction", false, found, &f)
        },
    );
}

// --------------------------------------------------------------- areas

const REGIONS: &str = "How far the whole boundary may lie outwards or inwards, as a standard \
                       deviation in pixels: a threshold or a model moves all of it together. \
                       None: unknown.";

fn areas(r: &mut Registrar) {
    let d = node(
        "calib.measure.polygon_area",
        "Polygon Area",
        AREAS,
        "The physical area inside a polygon. Its straight image edges are followed as the curves \
         they are on the plane.",
    )
    .takes::<Option<Polygon>>("polygon", "Polygon", "Edges must not cross.");
    add(r, outputs::<Area>(common(d, "area", POINTS)), |ctx| {
        let p: Option<Polygon> = get(ctx, "polygon")?;
        let s = Settings::read(ctx)?;
        if let Some(p) = &p {
            s.check_frame(&p.vertices.frame)?;
        }
        let found = p.map(|p| p.vertices.xy).ok_or("the polygon");
        positions::<Area>(
            ctx,
            "inside the polygon",
            true,
            found,
            &measure::polygon_area,
        )
    });

    let d = node(
        "calib.measure.mask_area",
        "Mask Area",
        AREAS,
        "The physical area of all pixels above zero of a mask, each as large as it is on the \
         plane. An empty mask gives a result without a value. A mask of lower resolution than \
         the photograph has the accuracy of its own cells.",
    )
    .takes::<Image>("mask", "Mask", "In the frame the calibration starts in.");
    add(
        r,
        outputs::<Area>(common(d, "area", REGIONS)).gives::<Option<RegionMeasurement>>(
            "region",
            "Region",
            "With centre and extent.",
        ),
        |ctx| {
            let mask: Image = get(ctx, "mask")?;
            let s = Settings::read(ctx)?;
            s.check_frame(mask.frame())?;
            let all = boundaries(&mask, true)?;
            let (record, region) = match all.get(&1) {
                None => {
                    let how = s.how(REGION_METHOD, false, ctx);
                    (how.refused::<Area>(Refusal::missing("the region")), None)
                }
                Some(b) => {
                    let m = region(&s, 1, b, ctx)?;
                    (m.area.clone(), Some(m))
                }
            };
            put(ctx, "region", &region)?;
            deliver::<Area>(ctx, &record)
        },
    );

    let d = node(
        "calib.measure.label_areas",
        "Label Areas",
        AREAS,
        "The physical area, centre and extent of every region of a label map, with its label, \
         for Connected Components or an instance segmentation. A region that reaches out of the \
         calibrated region has no area and says why.",
    )
    .takes::<Image>("labels", "Labels", "A label map; 0 is background.");
    add(
        r,
        common(d, "area", REGIONS)
            .gives::<Vec<RegionMeasurement>>("regions", "Regions", "By label.")
            .gives::<i64>("count", "Count", "How many regions there are.")
            .gives::<i64>("invalid", "Without Area", "How many could not be measured.")
            .gives::<Option<Area>>("total", "Total", "Of those with an area. None without any."),
        |ctx| {
            let labels: Image = get(ctx, "labels")?;
            let s = Settings::read(ctx)?;
            s.check_frame(labels.frame())?;
            let mut regions = Vec::new();
            for (label, b) in &boundaries(&labels, false)? {
                if ctx.is_cancelled() {
                    return Err(NodeError::cancelled());
                }
                regions.push(region(&s, *label, b, ctx)?);
            }
            let areas: Vec<&Area> = regions
                .iter()
                .filter_map(|r| r.area.value.as_ref())
                .collect();
            let total = areas.first().map(|first| Area {
                square_metres: areas.iter().map(|a| a.square_metres).sum(),
                unit: first.unit.clone(),
            });
            put(ctx, "count", &(regions.len() as i64))?;
            put(ctx, "invalid", &((regions.len() - areas.len()) as i64))?;
            put(ctx, "total", &total)?;
            put(ctx, "regions", &regions)
        },
    );
}

const REGION_METHOD: &str = "sum of the mapped pixels";

fn region(
    s: &Settings,
    label: i64,
    b: &Boundary,
    ctx: &ExecContext<'_>,
) -> Result<RegionMeasurement, NodeError> {
    let info = s.mapping.info();
    let corners = b.corners();
    let how = s.how(REGION_METHOD, false, ctx);
    // A boundary of pixel sides is 4/π longer than a smooth one on average.
    let perimeter = b.sides() as f64 * PI / 4.0;
    let inputs = Inputs {
        values: vec![0.0],
        sigma: s.sigma,
    };
    let mut area = how.measure::<Area>(&inputs, &corners, &|m, x| {
        let a = b.on_plane(m)?.area;
        Ok(a + x[0] * perimeter * a / b.pixels as f64)
    })?;
    let on_plane = match area.value {
        Some(_) => b.on_plane(&s.mapping).ok(),
        None => None,
    };
    let metres = info.metres_per_unit.unwrap_or(f64::NAN);
    let length = |v: f64| Length::of(v * metres, &info.unit);
    let image_center = b.centre();
    // For display: where it is; its outline is the mask itself.
    area.positions = Points::new(info.from.clone(), vec![image_center]);
    Ok(RegionMeasurement {
        label,
        pixels: b.pixels as i64,
        area,
        center: on_plane.map(|p| At::new(p.centre, &info.to)),
        image_center: At::new(image_center, &info.from),
        equivalent_diameter: on_plane.map(|p| length(2.0 * (p.area / PI).sqrt())),
        width: on_plane.map(|p| length(p.high[0] - p.low[0])),
        height: on_plane.map(|p| length(p.high[1] - p.low[1])),
        perimeter: on_plane
            .and_then(|_| b.perimeter(&s.mapping).ok())
            .map(length),
        orientation: on_plane.and_then(|p| p.orientation()).map(Angle),
    })
}

// ----------------------------------------------------------- decisions

/// The identifiers of the nodes of one quantity.
struct Names {
    conform: &'static str,
    repeat: &'static str,
    quantity: &'static str,
}

impl Names {
    const LENGTH: Names = Names {
        conform: "calib.conform.length",
        repeat: "calib.repeatability.length",
        quantity: "Length",
    };
    const AREA: Names = Names {
        conform: "calib.conform.area",
        repeat: "calib.repeatability.area",
        quantity: "Area",
    };
    const ANGLE: Names = Names {
        conform: "calib.conform.angle",
        repeat: "calib.repeatability.angle",
        quantity: "Angle",
    };
}

fn decisions<Q: Recorded + 'static>(r: &mut Registrar, names: &Names) {
    add(
        r,
        node(
            names.conform,
            &format!("{} Conformance", names.quantity),
            DECISIONS,
            "Decides whether a measurement conforms to its limits, by a stated \
            decision rule. An indeterminate result is not a rejected part, and \
            an invalid measurement is neither: the workflow decides what \
            happens to both. The rules follow the idea of guard bands; using \
            one does not claim compliance with a standard.",
        )
        .takes::<Q::Record>("measurement", "Measurement", "What was measured.")
        .takes_or::<Option<Q>>("lower", "Lower Limit", "None: no lower limit.", NONE)
        .takes_or::<Option<Q>>("upper", "Upper Limit", "None: no upper limit.", NONE)
        .takes_or::<Option<Q>>(
            "nominal",
            "Nominal",
            "Only for the deviation that is reported.",
            NONE,
        )
        .takes_or::<Rule>(
            "rule",
            "Rule",
            "What happens near a limit.",
            text("uncertainty_interval"),
        )
        .takes_or::<f64>(
            "guard_factor",
            "Guard Factor",
            "The width of the guard band in expanded uncertainties.",
            1.0,
        )
        .takes_or::<Missing>(
            "without_uncertainty",
            "Without Uncertainty",
            "What a rule that needs an uncertainty answers without one.",
            text("indeterminate"),
        )
        .takes_or::<bool>(
            "require_complete",
            "Require Complete Uncertainty",
            "Indeterminate while anything is listed as Not Evaluated. Otherwise the decision is \
             made with the uncertainty that is known and names what is missing.",
            false,
        )
        .tuned::<bool>(
            "boundary_inclusive",
            "Limits Belong",
            "A value exactly at a limit conforms.",
            true,
        )
        .gives::<Decision>("decision", "Decision", "The answer and why.")
        .gives::<Outcome>(
            "outcome",
            "Outcome",
            "Pass, fail, indeterminate or invalid.",
        )
        .gives::<bool>(
            "pass",
            "Pass",
            "Shown to conform. False is not the same as fail: look at the outcome.",
        )
        .gives::<Option<Q>>(
            "margin",
            "Margin",
            "How far the value is inside the nearer limit; negative outside.",
        )
        .gives::<Option<Q>>("deviation", "Deviation", "Value less nominal."),
        |ctx| {
            let record: Q::Record = get(ctx, "measurement")?;
            let body = Q::body(&record);
            let lower: Option<Q> = get(ctx, "lower")?;
            let upper: Option<Q> = get(ctx, "upper")?;
            let nominal: Option<Q> = get(ctx, "nominal")?;
            let unit = [&body.value, &nominal, &lower, &upper]
                .into_iter()
                .flatten()
                .map(Q::unit)
                .next()
                .unwrap_or_default();
            let how = Judging {
                rule: get(ctx, "rule")?,
                inclusive: get(ctx, "boundary_inclusive")?,
                guard_factor: get(ctx, "guard_factor")?,
                missing: get(ctx, "without_uncertainty")?,
                complete: get(ctx, "require_complete")?,
            };
            let (decision, margin) = conform(&body, lower.as_ref(), upper.as_ref(), &how, &unit)
                .map_err(|(code, e)| refuse(code, e))?;
            let deviation = match (&body.value, &nominal) {
                (Some(v), Some(n)) => Some(Q::of(v.si() - n.si(), &unit)),
                _ => None,
            };
            put(ctx, "outcome", &decision.outcome)?;
            put(ctx, "pass", &(decision.outcome == Outcome::Pass))?;
            put(ctx, "margin", &margin.map(|m| Q::of(m, &unit)))?;
            put(ctx, "deviation", &deviation)?;
            put(ctx, "decision", &decision)
        },
    );
    add(
        r,
        node(
            names.repeat,
            &format!("{} Repeatability", names.quantity),
            DECISIONS,
            "Mean, spread and, with a reference value, bias of repeated measurements. What was \
             repeated decides what the spread means: the same image shows a deterministic \
             computation, new images of the same part its repeatability. This is not a gauge \
             study.",
        )
        .takes::<Vec<Q::Record>>("measurements", "Measurements", "Of one quantity.")
        .takes_or::<Repeat>(
            "condition",
            "Condition",
            "What was repeated.",
            text("same_part"),
        )
        .takes_or::<Option<Q>>(
            "reference",
            "Reference",
            "The value of an independent instrument or certificate.",
            NONE,
        )
        .takes_or::<String>(
            "reference_source",
            "Reference Source",
            "Which instrument or certificate, with its uncertainty.",
            text(""),
        )
        .gives::<Q::Repeated>("summary", "Summary", "Of the valid measurements."),
        |ctx| {
            let records: Vec<Q::Record> = get(ctx, "measurements")?;
            let reference: Option<Q> = get(ctx, "reference")?;
            let unit = records
                .iter()
                .filter_map(|r| Q::body(r).value)
                .map(|v| v.unit())
                .next()
                .unwrap_or_default();
            let s = Q::repeated(
                &records,
                get(ctx, "condition")?,
                reference.as_ref(),
                &get::<String>(ctx, "reference_source")?,
                &unit,
            )
            .map_err(|e| refuse("too-few-observations", e))?;
            put(ctx, "summary", &s)
        },
    );
}
