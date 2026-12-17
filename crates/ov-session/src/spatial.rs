//! How images relate in space, and what can be measured in them: the
//! semantics behind linked image views and the viewer's measurement tools
//! (ADR 0032), with headless tests. Frontends and agents call these; they
//! never derive a relation or a physical value themselves.
//!
//! Positions here are **pixel coordinates** of an image: pixel `(i, j)`
//! covers `[i, i + 1) × [j, j + 1)`. They map into the image's frame by
//! `ImageInfo::to_frame` and into its acquisition's pixels by `to_source`.

use ov_core::mapping::{MappingError, MappingValue};
use ov_core::{
    Affine2, BaseDimension, DEFAULT_IMAGE_FRAME, Dimension, ImageCalibration, PortId, Registry,
};
use serde::{Deserialize, Serialize};

use crate::carry::PictureSpace;
use crate::images::ImageInfo;

/// Why two images are, or are not, spatially related.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RelationKind {
    /// Both come from one acquisition (one is a crop, resize, rotation,
    /// threshold, … of the other or of a common parent): related through
    /// the acquisition's pixels, whatever frames they were placed in.
    SameAcquisition,
    /// Different acquisitions placed in the same named frame (for example
    /// each placed in a part's frame through its own fixture).
    SharedFrame,
    /// Related through a pose of the last run that places one image's
    /// frame in the other's (a pattern match, a fixture, a transform), for
    /// the acquisition it was found in: `via` names it.
    Placed,
    /// No known relation: views are not linked spatially.
    Unrelated,
}

/// A problem that keeps two images from being related, with a stable code.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RelationProblem {
    pub code: String,
    pub message: String,
}

/// How a view of one image follows a view of the other.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ViewLink {
    /// Pixels of `b` per pixel of `a` (the square root of the area ratio):
    /// the follower's zoom is the leader's divided by it, so both show the
    /// same extent of the shared space (zoom links spatial scale, not
    /// source pixels).
    pub scale: f64,
    /// How far `b` is turned relative to `a`, degrees, counter-clockwise as
    /// people see it. Views are never rotated: a turned image is shown
    /// turned.
    pub rotation_degrees: f64,
    /// The views show exactly the same region: `a_to_b` is a translation and
    /// uniform scale. Otherwise centre and scale follow, and
    /// `approximation` says what does not.
    pub exact: bool,
    pub approximation: Option<String>,
}

/// The spatial relation of image `a` to image `b`.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ImageRelation {
    pub kind: RelationKind,
    /// Pixel coordinates of `a` to pixel coordinates of `b`, when related.
    /// Exact for every point (crosshairs and cursors map through it).
    pub a_to_b: Option<Affine2>,
    pub view: Option<ViewLink>,
    pub problem: Option<RelationProblem>,
    /// For `placed`: the pose the images are related through.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub via: Option<crate::session::PlacementCandidate>,
    /// Poses of the last run between the two images' frames, when they
    /// could relate them: the usable ones (no `problem`) when they disagree
    /// (`ambiguous-placement`, a person or agent picks one), the one used,
    /// or those that do not fit (found in another acquisition).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(
        feature = "ts",
        ts(as = "Option<Vec<crate::session::PlacementCandidate>>", optional)
    )]
    pub candidates: Vec<crate::session::PlacementCandidate>,
}

pub(crate) fn unrelated(code: &str, message: String) -> ImageRelation {
    ImageRelation {
        kind: RelationKind::Unrelated,
        a_to_b: None,
        view: None,
        problem: Some(RelationProblem {
            code: code.into(),
            message,
        }),
        via: None,
        candidates: Vec::new(),
    }
}

/// The affine map of a placement (`from` → `to`), checked.
fn placement_map(p: &ov_core::Placement) -> Option<Affine2> {
    p.check().ok()?;
    let (sin, cos) = p.angle.sin_cos();
    Some(Affine2 {
        a: p.scale * cos,
        b: -p.scale * sin,
        c: p.scale * sin,
        d: p.scale * cos,
        tx: p.x,
        ty: p.y,
    })
}

/// Whether `placement` relates `a` to `b`: it places one image's frame in
/// the other's, and was found in (or applies to every acquisition of) the
/// image it maps into. `None` when it is between other frames.
pub fn placement_fits(
    a: &ImageInfo,
    b: &ImageInfo,
    placement: &ov_core::Placement,
) -> Option<Result<(), RelationProblem>> {
    let target = if placement.from == a.frame && placement.to == b.frame {
        b
    } else if placement.from == b.frame && placement.to == a.frame {
        a
    } else {
        return None;
    };
    Some(match placement.source {
        Some(source) if source != target.source => Err(RelationProblem {
            code: "stale-fixture".into(),
            message: format!(
                "the pose was found in another acquisition than the image in frame `{}`",
                target.frame
            ),
        }),
        _ => Ok(()),
    })
}

/// How `a` relates to `b` through `placement`, which places one image's
/// frame in the other's (see [`placement_fits`]). Pixels of `a` go to its
/// frame, through the placement (or its inverse) to `b`'s frame, and to
/// `b`'s pixels: exact for every point. A placement between other frames,
/// found in another acquisition or not invertible relates nothing.
pub fn relate_through(
    a: &ImageInfo,
    b: &ImageInfo,
    placement: &ov_core::Placement,
) -> ImageRelation {
    match placement_fits(a, b, placement) {
        None => {
            return unrelated(
                "placement-not-between-images",
                format!(
                    "the pose places `{}` in `{}`; the images are in `{}` and `{}`",
                    placement.from, placement.to, a.frame, b.frame
                ),
            );
        }
        Some(Err(problem)) => return unrelated(&problem.code, problem.message),
        Some(Ok(())) => {}
    }
    let Some(forward) = placement_map(placement) else {
        return unrelated(
            "invalid-placement",
            "the pose is not finite or its scale is not positive".into(),
        );
    };
    let between = if placement.from == a.frame && placement.to == b.frame {
        Some(forward)
    } else {
        forward.inverse()
    };
    let (Some(between), Some(back)) = (between, b.to_frame.inverse()) else {
        return unrelated("invalid-pixel-mapping", "not invertible".into());
    };
    let a_to_b = a.to_frame.then(&between).then(&back);
    ImageRelation {
        kind: RelationKind::Placed,
        a_to_b: Some(a_to_b),
        view: Some(view_link(&a_to_b)),
        problem: None,
        via: None,
        candidates: Vec::new(),
    }
}

/// How `a` relates to `b` in space. See ADR 0032 for the rules:
/// one acquisition → through its pixels; one named frame → through the
/// frame; the default pixel frame of different acquisitions, or different
/// frames → not related (`images-not-registered`, `no-frame-relationship`);
/// a mapping that is not invertible → `invalid-pixel-mapping`.
pub fn relate(a: &ImageInfo, b: &ImageInfo) -> ImageRelation {
    relate_pictures(&a.into(), &b.into())
}

/// [`relate`] of pictures that are not at hand, only where they are.
pub fn relate_pictures(a: &PictureSpace, b: &PictureSpace) -> ImageRelation {
    for (name, info) in [("first", a), ("second", b)] {
        if info.to_frame.inverse().is_none() || info.to_source.inverse().is_none() {
            return unrelated(
                "invalid-pixel-mapping",
                format!("the {name} image's pixel mapping is not finite or not invertible"),
            );
        }
    }
    let (kind, a_to_b) = if a.source == b.source {
        let Some(back) = b.to_source.inverse() else {
            return unrelated("invalid-pixel-mapping", "not invertible".into());
        };
        (RelationKind::SameAcquisition, a.to_source.then(&back))
    } else if a.frame == b.frame && a.frame != DEFAULT_IMAGE_FRAME {
        let Some(back) = b.to_frame.inverse() else {
            return unrelated("invalid-pixel-mapping", "not invertible".into());
        };
        (RelationKind::SharedFrame, a.to_frame.then(&back))
    } else if a.frame == b.frame {
        return unrelated(
            "images-not-registered",
            format!(
                "the images come from different acquisitions and are both in their own pixel \
                 frame `{}`: nothing says their pixels correspond. Place them in a common frame \
                 (for example through a fixture) to link them",
                a.frame
            ),
        );
    } else {
        return unrelated(
            "no-frame-relationship",
            format!(
                "the images come from different acquisitions and are in different frames (`{}`, \
                 `{}`) with no known transform between them",
                a.frame, b.frame
            ),
        );
    };
    ImageRelation {
        kind,
        a_to_b: Some(a_to_b),
        view: Some(view_link(&a_to_b)),
        problem: None,
        via: None,
        candidates: Vec::new(),
    }
}

fn view_link(m: &Affine2) -> ViewLink {
    let rotation = (-m.rotation()).to_degrees();
    let turned = rotation.abs() > 1e-6;
    let mut notes = Vec::new();
    if m.determinant() < 0.0 {
        notes.push("the second image is mirrored: only the centre and scale follow");
    } else if turned {
        notes.push(
            "the second image is turned relative to the first: the centre and the scale \
             follow, the view is not rotated",
        );
    }
    if !m.is_similarity() && m.determinant() > 0.0 {
        notes.push(
            "the pixels are scaled differently along x and y (or sheared): the scale \
             followed is the mean one, so extents along x and y differ",
        );
    }
    ViewLink {
        scale: m.mean_scale(),
        rotation_degrees: if turned { rotation } else { 0.0 },
        exact: notes.is_empty(),
        approximation: (!notes.is_empty()).then(|| notes.join("; ")),
    }
}

// ------------------------------------------------------------ calibration

/// Whether an image's frame has a usable physical size.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CalibrationStatus {
    Calibrated,
    Uncalibrated,
    /// Present but unusable (no identity, no positive size).
    Invalid,
}

/// What the pixel-to-frame mapping keeps, which decides what can be
/// converted to physical units.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MappingKind {
    /// Pixels are unit squares of the frame.
    Translation,
    /// Uniform scale and rotation: angles and circles are kept.
    Similarity,
    /// Perpendicular axes with different scales: rectangles stay
    /// rectangles, circles become ellipses.
    Orthogonal,
    /// Any other affine map (shear): only lengths of segments and areas.
    Affine,
}

/// Which measurements of [`measure`] are given in physical units for an
/// image (all are always given in pixels).
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PhysicalSupport {
    pub distance: bool,
    pub angle: bool,
    pub circle: bool,
    pub rectangle: bool,
    pub area: bool,
    pub perimeter: bool,
}

/// A length unit a measurement can be shown in.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LengthUnit {
    pub id: String,
    pub symbol: String,
    /// Metres per unit.
    pub metres: f64,
}

/// What a viewer needs to know about an image's calibration.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CalibrationQuery {
    pub status: CalibrationStatus,
    /// The calibrated frame (the image's frame).
    pub frame: String,
    pub calibration: Option<ImageCalibration>,
    /// Why physical values are not available, with a stable code
    /// (`uncalibrated`, `invalid-calibration`).
    pub problem: Option<RelationProblem>,
    pub mapping: MappingKind,
    pub physical: PhysicalSupport,
    /// Units physical lengths can be shown in (areas use their squares).
    pub units: Vec<LengthUnit>,
    /// The calibrated mappings of the last run from the image's frame to a
    /// measurement plane: what a shape can be measured through.
    pub mappings: Vec<MappingUse>,
}

/// An output of the last run by where it is: the node with the calls that
/// lead to it (`call/0/load`), and the port.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutputRef {
    pub node: String,
    pub port: PortId,
}

/// An output of the last run that maps an image's frame to a physical
/// plane.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MappingUse {
    /// The node, with the calls that lead to it (`call/0/load`).
    pub node: String,
    pub port: PortId,
    /// The calibration it comes from, `id@version`; empty when unknown.
    pub calibration: String,
    pub model: String,
    /// The frame of the plane, and the unit its coordinates are in.
    pub to: String,
    pub unit: String,
    /// Why it does not fit the image (`incompatible-calibration`).
    pub problem: Option<RelationProblem>,
}

/// How `mapping`, an output of a run, serves the image: `None` when it
/// takes positions of another frame or gives no physical ones.
pub fn mapping_use(
    info: &ImageInfo,
    node: &str,
    port: &PortId,
    mapping: &MappingValue,
) -> Option<MappingUse> {
    let m = mapping.info();
    if m.from != info.frame || m.metres_per_unit.is_none() {
        return None;
    }
    // A crop or a resized image says where its pixels lie in the frame; an
    // image that is its whole frame must have the size that was calibrated.
    let whole = info.to_frame == Affine2::IDENTITY;
    let problem = m
        .image_size
        .filter(|size| whole && *size != [info.width, info.height])
        .map(|[w, h]| RelationProblem {
            code: "incompatible-calibration".into(),
            message: format!(
                "the calibration was made for images of {w} × {h} pixels, this one has {} × {}",
                info.width, info.height
            ),
        });
    Some(MappingUse {
        node: node.to_owned(),
        port: port.clone(),
        calibration: m
            .reference
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default(),
        model: m.model.clone(),
        to: m.to.clone(),
        unit: m.unit.clone(),
        problem,
    })
}

/// The length units of the registered quantity types of dimension length.
pub fn length_units(registry: &Registry) -> Vec<LengthUnit> {
    let length = Dimension::base(BaseDimension::Length);
    registry
        .types()
        .filter(|t| t.dimension() == Some(&length))
        .flat_map(|t| t.units())
        .map(|u| LengthUnit {
            id: u.id.as_str().to_owned(),
            symbol: u.symbol.clone(),
            metres: u.factor,
        })
        .collect()
}

fn mapping_kind(m: &Affine2) -> MappingKind {
    if m.is_translation() {
        MappingKind::Translation
    } else if m.is_similarity() {
        MappingKind::Similarity
    } else if m.keeps_right_angles() {
        MappingKind::Orthogonal
    } else {
        MappingKind::Affine
    }
}

/// The calibration of an image as a viewer may use it.
pub fn calibration_of(info: &ImageInfo, registry: &Registry) -> CalibrationQuery {
    let mapping = mapping_kind(&info.to_frame);
    let (status, problem) = match &info.calibration {
        None => (
            CalibrationStatus::Uncalibrated,
            Some(RelationProblem {
                code: "uncalibrated".into(),
                message: format!(
                    "frame `{}` has no calibration: measurements are in pixels",
                    info.frame
                ),
            }),
        ),
        Some(c) => match c.problem() {
            Some(why) => (
                CalibrationStatus::Invalid,
                Some(RelationProblem {
                    code: "invalid-calibration".into(),
                    message: format!("{why}: measurements are in pixels"),
                }),
            ),
            None if info.to_frame.inverse().is_none() => (
                CalibrationStatus::Invalid,
                Some(RelationProblem {
                    code: "invalid-pixel-mapping".into(),
                    message: "the pixel mapping is not invertible: measurements are in pixels"
                        .into(),
                }),
            ),
            None => (CalibrationStatus::Calibrated, None),
        },
    };
    let ok = status == CalibrationStatus::Calibrated;
    let physical = PhysicalSupport {
        distance: ok,
        angle: ok,
        perimeter: ok,
        area: ok,
        circle: ok && matches!(mapping, MappingKind::Translation | MappingKind::Similarity),
        rectangle: ok && mapping != MappingKind::Affine,
    };
    CalibrationQuery {
        status,
        frame: info.frame.clone(),
        calibration: info.calibration.clone(),
        problem,
        mapping,
        physical,
        units: length_units(registry),
        mappings: Vec::new(),
    }
}

// ------------------------------------------------------------ measurements

/// A shape drawn on an image, in its pixel coordinates.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum MeasureShape {
    /// Distance and angle between two points.
    Segment {
        from: [f64; 2],
        to: [f64; 2],
    },
    Circle {
        center: [f64; 2],
        radius: f64,
    },
    /// An axis-aligned rectangle of pixels.
    Rectangle {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
    Polygon {
        points: Vec<[f64; 2]>,
    },
    /// The length along several points.
    Polyline {
        points: Vec<[f64; 2]>,
    },
    /// The angle at `vertex` between the directions to `from` and `to`.
    Angle {
        vertex: [f64; 2],
        from: [f64; 2],
        to: [f64; 2],
    },
}

impl MeasureShape {
    /// The points a person gives to draw it, and its corners if it has any:
    /// what a value of a type is created from to see whether it is this shape.
    pub(crate) fn given(&self) -> Vec<Vec<[f64; 2]>> {
        match self {
            Self::Segment { from, to } => vec![vec![*from, *to]],
            Self::Circle { center, radius } => {
                vec![vec![*center, [center[0] + radius, center[1]]]]
            }
            Self::Rectangle {
                x,
                y,
                width,
                height,
            } => {
                let (right, bottom) = (x + width, y + height);
                vec![
                    vec![[*x, *y], [right, bottom]],
                    vec![[*x, *y], [right, *y], [right, bottom], [*x, bottom]],
                ]
            }
            Self::Polygon { points } | Self::Polyline { points } => vec![points.clone()],
            Self::Angle { .. } => Vec::new(),
        }
    }

    /// Whether an overlay draws exactly this shape and nothing else. Corners
    /// may be told in the other direction or from another one on.
    pub(crate) fn is_drawn_by(&self, overlay: &ov_core::Overlay) -> bool {
        use ov_core::Shape;
        let near = |a: f64, b: f64| (a - b).abs() <= 1e-6 * (1.0 + a.abs().max(b.abs()));
        let at = |a: &[f64; 2], b: &[f64; 2]| near(a[0], b[0]) && near(a[1], b[1]);
        let [shape] = overlay.shapes.as_slice() else {
            return false;
        };
        match (self, shape) {
            (Self::Circle { center, radius }, Shape::Circle { x, y, radius: r }) => {
                at(center, &[*x, *y]) && near(*radius, *r)
            }
            (Self::Circle { .. }, _) => false,
            (_, Shape::Polyline { points, closed }) => {
                let is_closed = matches!(self, Self::Rectangle { .. } | Self::Polygon { .. });
                if *closed != is_closed {
                    return false;
                }
                let Some(mine) = self.given().pop() else {
                    return false;
                };
                let n = mine.len();
                let turns = if *closed { n } else { 1 };
                let back: Vec<_> = mine.iter().rev().copied().collect();
                n == points.len()
                    && [mine, back].iter().any(|way| {
                        (0..turns).any(|by| (0..n).all(|i| at(&way[(i + by) % n], &points[i])))
                    })
            }
            _ => false,
        }
    }
}

/// A value that is a shape drawn on an image.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShapeValue {
    #[serde(rename = "type")]
    pub ty: ov_core::TypeId,
    pub value: ov_core::Literal,
}

/// One measured value.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MeasuredValue {
    /// `length`, `angle`, `radius`, `diameter`, `circumference`, `width`,
    /// `height`, `area`, `perimeter`. The `angle` of a segment is its
    /// direction, that of an angle the one between its arms.
    pub name: String,
    /// In pixels (`px`, `px²`) or degrees.
    pub pixels: f64,
    /// In the requested physical unit (or its square), when supported.
    pub physical: Option<f64>,
    /// The symbol of `physical` (`mm`, `mm²`, `°`).
    pub unit: Option<String>,
}

/// The result of [`measure`].
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Measurement {
    pub values: Vec<MeasuredValue>,
    /// Why some or all values have no physical form, if any.
    pub limitation: Option<String>,
    /// Identity of the calibration used, `id@version`.
    pub calibration: Option<String>,
}

/// Why a measurement could not be made.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum MeasureError {
    #[error("the shape has non-finite coordinates or a negative size")]
    InvalidShape,
    #[error("the shape has too few points")]
    TooFewPoints,
    #[error("`{0}` is not a length unit")]
    UnknownUnit(String),
}

impl MeasureError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidShape => "measure-invalid-shape",
            Self::TooFewPoints => "measure-too-few-points",
            Self::UnknownUnit(_) => "measure-unknown-unit",
        }
    }
}

fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    (b.0 - a.0).hypot(b.1 - a.1)
}

/// Shoelace area, unsigned.
fn polygon_area(points: &[(f64, f64)]) -> f64 {
    let n = points.len();
    let twice: f64 = (0..n)
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % n]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum();
    twice.abs() / 2.0
}

fn perimeter(points: &[(f64, f64)]) -> f64 {
    let n = points.len();
    (0..n).map(|i| dist(points[i], points[(i + 1) % n])).sum()
}

fn path_length(points: &[[f64; 2]]) -> f64 {
    points
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum()
}

/// The angle between two arms in degrees, 0 to 180; `None` for an arm of
/// no length.
fn angle_between(vertex: [f64; 2], a: [f64; 2], b: [f64; 2]) -> Option<f64> {
    let u = [a[0] - vertex[0], a[1] - vertex[1]];
    let v = [b[0] - vertex[0], b[1] - vertex[1]];
    if u == [0.0; 2] || v == [0.0; 2] {
        return None;
    }
    let (dot, cross) = (u[0] * v[0] + u[1] * v[1], u[0] * v[1] - u[1] * v[0]);
    Some(cross.abs().atan2(dot).to_degrees())
}

/// The angle of a direction in degrees, counter-clockwise as people see it
/// (y pointing down), in (−180, 180].
fn screen_angle(dx: f64, dy: f64) -> f64 {
    let a = (-dy).atan2(dx).to_degrees();
    if a <= -180.0 { 180.0 } else { a }
}

/// Measures `shape` on the image described by `info`, in pixels and, where
/// the calibration and the pixel mapping allow it, in `unit` (by default
/// the calibration's own unit). Nothing physical is ever estimated: a value
/// the mapping does not keep (a circle under different x and y scales) is
/// given in pixels only, and `limitation` says why.
pub fn measure(
    info: &ImageInfo,
    registry: &Registry,
    shape: &MeasureShape,
    unit: Option<&str>,
) -> Result<Measurement, MeasureError> {
    let query = calibration_of(info, registry);
    let unit = match (&query.calibration, unit) {
        (_, Some(id)) => Some(
            query
                .units
                .iter()
                .find(|u| u.id == id)
                .cloned()
                .ok_or_else(|| MeasureError::UnknownUnit(id.into()))?,
        ),
        (Some(c), None) => query.units.iter().find(|u| u.id == c.unit).cloned(),
        (None, None) => None,
    };
    let metres = query
        .calibration
        .as_ref()
        .filter(|_| query.status == CalibrationStatus::Calibrated)
        .map(|c| c.metres_per_unit);
    // Frame units → requested unit.
    let factor = match (metres, &unit) {
        (Some(m), Some(u)) => Some(m / u.metres),
        _ => None,
    };
    let symbol = unit.as_ref().map(|u| u.symbol.clone());
    let square = symbol.as_ref().map(|s| format!("{s}²"));
    let f = &info.to_frame;
    let mut limitation: Option<String> = query.problem.as_ref().map(|p| p.message.clone());
    let mut values = Vec::new();
    let mut push = |name: &str, pixels: f64, physical: Option<f64>, unit: Option<String>| {
        values.push(MeasuredValue {
            name: name.into(),
            pixels,
            physical: physical.filter(|v| v.is_finite()),
            unit: physical.and(unit),
        });
    };
    let finite = |v: &[f64]| v.iter().all(|x| x.is_finite());
    match shape {
        MeasureShape::Segment { from, to } => {
            if !finite(&[from[0], from[1], to[0], to[1]]) {
                return Err(MeasureError::InvalidShape);
            }
            let (a, b) = ((from[0], from[1]), (to[0], to[1]));
            let (fa, fb) = (f.apply(a.0, a.1), f.apply(b.0, b.1));
            push(
                "length",
                dist(a, b),
                factor.map(|k| dist(fa, fb) * k),
                symbol.clone(),
            );
            // The direction in the frame is the physical one.
            let frame_angle = metres.map(|_| screen_angle(fb.0 - fa.0, fb.1 - fa.1));
            push(
                "angle",
                screen_angle(b.0 - a.0, b.1 - a.1),
                frame_angle,
                Some("°".into()),
            );
        }
        MeasureShape::Circle { center, radius } => {
            if !finite(&[center[0], center[1], *radius]) || *radius < 0.0 {
                return Err(MeasureError::InvalidShape);
            }
            let k = factor
                .filter(|_| query.physical.circle)
                .map(|k| k * f.mean_scale());
            if factor.is_some() && k.is_none() {
                limitation = Some(
                    "the pixels are scaled differently along x and y: a circle of pixels is an \
                     ellipse in the calibrated frame, so its radius is given in pixels only"
                        .into(),
                );
            }
            let r = *radius;
            push("radius", r, k.map(|k| r * k), symbol.clone());
            push("diameter", 2.0 * r, k.map(|k| 2.0 * r * k), symbol.clone());
            push(
                "circumference",
                std::f64::consts::TAU * r,
                k.map(|k| std::f64::consts::TAU * r * k),
                symbol.clone(),
            );
            push(
                "area",
                std::f64::consts::PI * r * r,
                factor.map(|k| std::f64::consts::PI * r * r * f.determinant().abs() * k * k),
                square.clone(),
            );
        }
        MeasureShape::Rectangle {
            x,
            y,
            width,
            height,
        } => {
            if !finite(&[*x, *y, *width, *height]) || *width < 0.0 || *height < 0.0 {
                return Err(MeasureError::InvalidShape);
            }
            let ok = query.physical.rectangle;
            let along_x = f.apply_vector(*width, 0.0);
            let along_y = f.apply_vector(0.0, *height);
            if factor.is_some() && !ok {
                limitation = Some(
                    "the pixel axes are sheared in the calibrated frame: a rectangle of pixels \
                     is a parallelogram there, so width and height are given in pixels only"
                        .into(),
                );
            }
            let k = factor.filter(|_| ok);
            push(
                "width",
                *width,
                k.map(|k| along_x.0.hypot(along_x.1) * k),
                symbol.clone(),
            );
            push(
                "height",
                *height,
                k.map(|k| along_y.0.hypot(along_y.1) * k),
                symbol.clone(),
            );
            let area = width * height;
            push(
                "area",
                area,
                factor.map(|k| area * f.determinant().abs() * k * k),
                square.clone(),
            );
        }
        MeasureShape::Polyline { points } => {
            if points.len() < 2 {
                return Err(MeasureError::TooFewPoints);
            }
            if !points.iter().all(|p| finite(p)) {
                return Err(MeasureError::InvalidShape);
            }
            let fr: Vec<[f64; 2]> = points.iter().map(|p| f.apply(p[0], p[1]).into()).collect();
            push(
                "length",
                path_length(points),
                factor.map(|k| path_length(&fr) * k),
                symbol.clone(),
            );
        }
        MeasureShape::Angle { vertex, from, to } => {
            if ![vertex, from, to].iter().all(|p| finite(*p)) {
                return Err(MeasureError::InvalidShape);
            }
            let at = |p: &[f64; 2]| f.apply(p[0], p[1]).into();
            let pixels = angle_between(*vertex, *from, *to).ok_or(MeasureError::InvalidShape)?;
            let physical = metres.and_then(|_| angle_between(at(vertex), at(from), at(to)));
            push("angle", pixels, physical, Some("°".into()));
        }
        MeasureShape::Polygon { points } => {
            if points.len() < 3 {
                return Err(MeasureError::TooFewPoints);
            }
            if !points.iter().all(|p| finite(p)) {
                return Err(MeasureError::InvalidShape);
            }
            let px: Vec<(f64, f64)> = points.iter().map(|p| (p[0], p[1])).collect();
            let fr: Vec<(f64, f64)> = px.iter().map(|p| f.apply(p.0, p.1)).collect();
            push(
                "area",
                polygon_area(&px),
                factor.map(|k| polygon_area(&fr) * k * k),
                square.clone(),
            );
            push(
                "perimeter",
                perimeter(&px),
                factor.map(|k| perimeter(&fr) * k),
                symbol.clone(),
            );
        }
    }
    Ok(Measurement {
        values,
        limitation,
        calibration: query
            .calibration
            .filter(|_| query.status == CalibrationStatus::Calibrated)
            .map(|c| format!("{}@{}", c.id, c.version)),
    })
}

/// How far a drawn circle or rectangle may be from one on the plane, as a
/// fraction of its size, for its diameter or sides to be given.
pub const SHAPE_TOLERANCE: f64 = 1e-3;

/// Measures `shape` on the plane `mapping` leads to: the pixel values of
/// [`measure`] with physical values from the mapped shape. A shape that
/// leaves the calibrated region has no physical value, and `limitation`
/// says so. Perspective and lens distortion turn a drawn circle or
/// rectangle into another shape on the plane: its diameter or sides are
/// given while it stays one within [`SHAPE_TOLERANCE`], its area always.
pub fn measure_through(
    info: &ImageInfo,
    registry: &Registry,
    shape: &MeasureShape,
    unit: Option<&str>,
    mapping: &MappingValue,
) -> Result<Measurement, MeasureError> {
    let bare = ImageInfo {
        calibration: None,
        ..info.clone()
    };
    let mut out = measure(&bare, registry, shape, unit)?;
    let m = mapping.info();
    out.calibration = m.reference.as_ref().map(ToString::to_string);
    let units = length_units(registry);
    let wanted = unit.unwrap_or(&m.unit);
    let (Some(metres), Some(u)) = (m.metres_per_unit, units.iter().find(|u| u.id == wanted)) else {
        out.limitation = Some("the calibration gives no physical unit".into());
        return Ok(out);
    };
    let k = metres / u.metres;
    let in_frame = |p: [f64; 2]| <[f64; 2]>::from(info.to_frame.apply(p[0], p[1]));
    // Far below what can be seen: 1e-4 of a pixel.
    let tolerance = {
        let c = in_frame([0.5 * f64::from(info.width), 0.5 * f64::from(info.height)]);
        let scale = mapping.0.jacobian(c).map_or(1.0, |j| {
            (j[0][0] * j[1][1] - j[0][1] * j[1][0]).abs().sqrt()
        });
        1e-4 * scale
    };
    let outline = |points: &[[f64; 2]], closed: bool| {
        let frame: Vec<[f64; 2]> = points.iter().copied().map(in_frame).collect();
        mapping.map_outline(&frame, closed, tolerance, false)
    };
    /// Physical values by name, and what limits them.
    type Mapped = Result<(Vec<(&'static str, f64)>, Option<String>), MappingError>;
    let physical: Mapped = match shape {
        MeasureShape::Segment { from, to } => outline(&[*from, *to], false).map(|q| {
            let (a, b) = (q[0], q[q.len() - 1]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            (
                vec![
                    ("length", dx.hypot(dy) * k),
                    ("angle", screen_angle(dx, dy)),
                ],
                None,
            )
        }),
        MeasureShape::Polyline { points } => points
            .iter()
            .map(|p| mapping.map_within(in_frame(*p)))
            .collect::<Result<Vec<_>, _>>()
            .map(|q| (vec![("length", path_length(&q) * k)], None)),
        MeasureShape::Angle { vertex, from, to } => [*vertex, *from, *to]
            .into_iter()
            .map(|p| mapping.map_within(in_frame(p)))
            .collect::<Result<Vec<_>, _>>()
            .map(|q| {
                let angle = angle_between(q[0], q[1], q[2]);
                (angle.map(|a| ("angle", a)).into_iter().collect(), None)
            }),
        MeasureShape::Polygon { points } => outline(points, true).map(|q| {
            let q: Vec<(f64, f64)> = q.into_iter().map(Into::into).collect();
            (
                vec![
                    ("area", polygon_area(&q) * k * k),
                    ("perimeter", perimeter(&q) * k),
                ],
                None,
            )
        }),
        MeasureShape::Circle { center, radius } => {
            const SIDES: u32 = 720;
            let around: Vec<[f64; 2]> = (0..SIDES)
                .map(|i| {
                    let (s, c) =
                        (std::f64::consts::TAU * f64::from(i) / f64::from(SIDES)).sin_cos();
                    [center[0] + radius * c, center[1] + radius * s]
                })
                .collect();
            outline(&around, true).map(|q| {
                let q: Vec<(f64, f64)> = q.into_iter().map(Into::into).collect();
                let n = q.len() as f64;
                let c = q.iter().fold((0.0, 0.0), |s, p| (s.0 + p.0 / n, s.1 + p.1 / n));
                let (near, far) = q.iter().fold((f64::INFINITY, 0.0f64), |(lo, hi), p| {
                    let d = dist(c, *p);
                    (lo.min(d), hi.max(d))
                });
                // What a polygon of so many sides misses of the circle.
                let t = std::f64::consts::TAU / f64::from(SIDES);
                let area = polygon_area(&q) * t / t.sin() * k * k;
                let mut values = vec![("area", area)];
                if far - near <= SHAPE_TOLERANCE * far {
                    let r = (area / std::f64::consts::PI).sqrt();
                    values.extend([
                        ("radius", r),
                        ("diameter", 2.0 * r),
                        ("circumference", std::f64::consts::TAU * r),
                    ]);
                    (values, None)
                } else {
                    (values, Some("the drawn circle is not a circle on the calibrated plane: its diameter is given in pixels only (a circle fitted in the workflow, or the rectified image, gives it)".to_owned()))
                }
            })
        }
        MeasureShape::Rectangle {
            x,
            y,
            width,
            height,
        } => {
            let corners = [
                [*x, *y],
                [x + width, *y],
                [x + width, y + height],
                [*x, y + height],
            ];
            outline(&corners, true).and_then(|q| {
                let q: Vec<(f64, f64)> = q.into_iter().map(Into::into).collect();
                let c = corners
                    .into_iter()
                    .map(|p| mapping.map_within(in_frame(p)).map(<(f64, f64)>::from))
                    .collect::<Result<Vec<_>, _>>()?;
                let side = |i: usize| dist(c[i], c[(i + 1) % 4]);
                let size = dist(c[0], c[2]).max(dist(c[1], c[3]));
                let square = [side(0) - side(2), side(1) - side(3), dist(c[0], c[2]) - dist(c[1], c[3])]
                    .iter()
                    .all(|d| d.abs() <= SHAPE_TOLERANCE * size);
                let mut values = vec![("area", polygon_area(&q) * k * k)];
                if square {
                    values.extend([
                        ("width", 0.5 * (side(0) + side(2)) * k),
                        ("height", 0.5 * (side(1) + side(3)) * k),
                    ]);
                    Ok((values, None))
                } else {
                    Ok((values, Some("the drawn rectangle is not one on the calibrated plane: its sides are given in pixels only".to_owned())))
                }
            })
        }
    };
    match physical {
        Err(e) => out.limitation = Some(format!("{e}: pixels only")),
        Ok((values, limitation)) => {
            out.limitation = limitation;
            for v in &mut out.values {
                v.physical = values
                    .iter()
                    .find(|(name, _)| *name == v.name)
                    .map(|(_, value)| *value)
                    .filter(|value| value.is_finite());
                v.unit = v.physical.map(|_| match v.name.as_str() {
                    "angle" => "°".to_owned(),
                    "area" => format!("{}²", u.symbol),
                    _ => u.symbol.clone(),
                });
            }
        }
    }
    Ok(out)
}
