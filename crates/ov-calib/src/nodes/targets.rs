//! Nodes that make, draw and find targets, and edit observations.

use ov_core::{Image, NodeError, Registrar};

use super::geometry::Polygon;
use super::{NONE, Ports, add, degrees, get, millimetres, node, put, refuse, text};
use crate::camera::{Camera, Matrix3, Pose3d, Vector3, rotation};
use crate::detect::{DetectOptions, detect};
use crate::draw::{Exposure, image, printable, simulate, svg};
use crate::observation::{Observation, ObservationSet};
use crate::record::{Angle, At, Length, Points};
use crate::target::{Target, TargetKind};

const TARGETS: &str = "Calibration/Targets";
const VIEWS: &str = "Calibration/Observations";

fn bad_target(e: String) -> NodeError {
    refuse("invalid-target", e)
}
fn bad_observation(e: String) -> NodeError {
    refuse("invalid-observation", e)
}

pub(super) fn register(r: &mut Registrar) {
    make(r);
    draw(r);
    observe(r);
}

fn make(r: &mut Registrar) {
    add(
        r,
        node(
            "calib.target.grid",
            "Grid Target",
            TARGETS,
            "A checkerboard, circle grid or ChArUco board with nominal dimensions, as Draw Target \
             draws it. Measured dimensions belong in a target file. For ChArUco, OpenCV boards of \
             the same size and dictionary (not the legacy pattern) are the same board.",
        )
        .takes::<String>("id", "Identity", "Names the physical target.")
        .takes_or::<TargetKind>("kind", "Kind", "What is on it.", text("checkerboard"))
        .takes_or::<i64>(
            "columns",
            "Columns",
            "Features along x; inner corners of a checkerboard, one less than its squares.",
            9i64,
        )
        .takes_or::<i64>("rows", "Rows", "Features along y.", 6i64)
        .takes_or::<Length>(
            "spacing",
            "Spacing",
            "The side of a square, or the distance between circle centres.",
            millimetres(10.0),
        )
        .takes_or::<Option<Length>>(
            "feature_size",
            "Feature Size",
            "The diameter of the circles or the side of the markers.",
            NONE,
        )
        .takes_or::<String>(
            "dictionary",
            "Dictionary",
            "For ChArUco: DICT_4X4_50 to DICT_6X6_250.",
            text(""),
        )
        .gives::<Target>("target", "Target", "The target."),
        |ctx| {
            let dictionary: String = get(ctx, "dictionary")?;
            let t = printable(
                &get::<String>(ctx, "id")?,
                get(ctx, "kind")?,
                get(ctx, "columns")?,
                get(ctx, "rows")?,
                get(ctx, "spacing")?,
                get(ctx, "feature_size")?,
                &dictionary,
            )?;
            put(ctx, "target", &t)
        },
    );
    add(
        r,
        node(
            "calib.target.points",
            "Point Target",
            TARGETS,
            "Any features whose coordinates are known: fiducials, holes of a part, marks.",
        )
        .takes::<String>("id", "Identity", "Names the physical target.")
        .takes::<Points>(
            "points",
            "Points",
            "The coordinates on the target, in frame `target`.",
        )
        .takes_or::<Vec<i64>>(
            "ids",
            "Identities",
            "One per point; empty: 0, 1, 2 …",
            ov_core::Literal::List(Vec::new()),
        )
        .takes_or::<Length>(
            "unit",
            "Unit",
            "The length of one unit of the coordinates.",
            millimetres(1.0),
        )
        .takes_or::<Option<Length>>(
            "uncertainty",
            "Uncertainty",
            "The standard uncertainty of a coordinate. None: unknown.",
            NONE,
        )
        .gives::<Target>("target", "Target", "The target."),
        |ctx| {
            let points: Points = get(ctx, "points")?;
            let mut t = Target::points(&get::<String>(ctx, "id")?, get(ctx, "unit")?, points.xy);
            t.points.frame = points.frame;
            t.feature_ids = get(ctx, "ids")?;
            t.uncertainty = get(ctx, "uncertainty")?;
            t.check().map_err(bad_target)?;
            put(ctx, "target", &t)
        },
    );
}

fn draw(r: &mut Registrar) {
    add(
        r,
        node(
            "calib.target.draw",
            "Draw Target",
            TARGETS,
            "The target as an image and as an SVG drawing in millimetres. Printed at 100 % it has \
             its nominal size within what printer and paper allow: measure the print before \
             trusting it, and mount it flat.",
        )
        .takes::<Target>("target", "Target", "The target.")
        .takes_or::<f64>(
            "resolution",
            "Pixels per Millimetre",
            "Of the image; 300 dpi is 11.81.",
            10.0,
        )
        .takes_or::<Length>(
            "margin",
            "Margin",
            "White around the features; detection needs some.",
            millimetres(10.0),
        )
        .gives::<Image>("image", "Image", "Gray, 8 bits.")
        .gives::<String>("svg", "SVG", "The drawing, as text."),
        |ctx| {
            let t: Target = get(ctx, "target")?;
            let margin = get::<Length>(ctx, "margin")?
                .in_units_of(&Length::mm(1.0))
                .map_err(NodeError::invalid_input)?;
            let i = image(&t, get(ctx, "resolution")?, margin, ctx.cancellation())?;
            put(ctx, "image", &i)?;
            put(ctx, "svg", &svg(&t, margin)?)
        },
    );
    add(
        r,
        node(
            "calib.pose.make",
            "Make Pose",
            "Calibration/Camera",
            "A target's place before a camera from angles and a position: turned about its own \
             centre by Z, then Y, then X of the camera, and moved.",
        )
        .takes_or::<Angle>(
            "turn_x",
            "Turn X",
            "Tilts top and bottom away.",
            degrees(0.0),
        )
        .takes_or::<Angle>(
            "turn_y",
            "Turn Y",
            "Tilts left and right away.",
            degrees(0.0),
        )
        .takes_or::<Angle>("turn_z", "Turn Z", "Turns in the image.", degrees(0.0))
        .takes_or::<At>(
            "centre",
            "Centre",
            "The target position the turns leave in place.",
            ov_core::Literal::Map(
                [
                    ("x".to_owned(), ov_core::Literal::Float(0.0)),
                    ("y".to_owned(), ov_core::Literal::Float(0.0)),
                    ("frame".to_owned(), text("target")),
                ]
                .into(),
            ),
        )
        .takes_or::<f64>(
            "x",
            "X",
            "Where the centre is, to the right of the axis.",
            0.0,
        )
        .takes_or::<f64>("y", "Y", "Below the axis.", 0.0)
        .takes_or::<f64>("z", "Z", "Along the optical axis.", 500.0)
        .takes_or::<Length>("unit", "Unit", "Of the position.", millimetres(1.0))
        .gives::<Pose3d>("pose", "Pose", "From the target to the camera."),
        |ctx| {
            let angle = |p: &str| get::<Angle>(ctx, p).map(|a| a.0);
            let r: Matrix3 = rotation([angle("turn_x")?, 0.0, 0.0])
                * rotation([0.0, angle("turn_y")?, 0.0])
                * rotation([0.0, 0.0, angle("turn_z")?]);
            let c: At = get(ctx, "centre")?;
            let t = Vector3::new(get(ctx, "x")?, get(ctx, "y")?, get(ctx, "z")?)
                - r * Vector3::new(c.x, c.y, 0.0);
            let pose = Pose3d::new("target", "camera", &r, &t, get(ctx, "unit")?);
            pose.check().map_err(NodeError::invalid_input)?;
            put(ctx, "pose", &pose)
        },
    );
    add(
        r,
        node(
            "calib.target.simulate",
            "Simulate View",
            TARGETS,
            "What a camera sees of a target, with blur, noise and uneven light: an image whose \
             true calibration is known, to test a method. It shows nothing about a real camera.",
        )
        .takes::<Target>("target", "Target", "The target.")
        .takes::<Camera>("camera", "Camera", "Its lens distortion included.")
        .takes::<Pose3d>("pose", "Pose", "From the target to the camera.")
        .takes_or::<f64>("blur", "Blur", "Standard deviation in pixels.", 0.7)
        .takes_or::<f64>(
            "noise",
            "Noise",
            "Standard deviation as a share of the full range.",
            0.0,
        )
        .takes_or::<f64>(
            "falloff",
            "Light Falloff",
            "How much darker the right border is lit, 0 to 1.",
            0.0,
        )
        .tuned::<f64>("dark", "Dark", "Grey of the dark parts, 0 to 1.", 0.1)
        .tuned::<f64>("light", "Light", "Grey of the light parts, 0 to 1.", 0.9)
        .tuned::<i64>("seed", "Seed", "Of the noise.", 1i64)
        .gives::<Image>("image", "Image", "Gray, 8 bits."),
        |ctx| {
            let exposure = Exposure {
                dark: get(ctx, "dark")?,
                light: get(ctx, "light")?,
                falloff: get(ctx, "falloff")?,
                blur: get(ctx, "blur")?,
                noise: get(ctx, "noise")?,
                seed: get::<i64>(ctx, "seed")? as u64,
            };
            let i = simulate(
                &get::<Target>(ctx, "target")?,
                &get::<Camera>(ctx, "camera")?,
                &get::<Pose3d>(ctx, "pose")?,
                &exposure,
                ctx.cancellation(),
            )?;
            put(ctx, "image", &i)
        },
    );
}

fn observe(r: &mut Registrar) {
    add(
        r,
        node(
            "calib.target.detect",
            "Detect Target",
            VIEWS,
            "Finds the features of a checkerboard, circle grid or ChArUco board with subpixel \
             positions and their identities. A target that is not seen, or not seen whole where \
             identities need that, gives Found = false and a status, not an error. ChArUco boards \
             may be seen in part. Positions of circles are the centres of their images, which \
             under perspective are not the images of their centres: give the estimation the \
             diameter.",
        )
        .takes::<Image>("image", "Image", "Any gray or colour image.")
        .takes::<Target>("target", "Target", "What to look for.")
        .takes_or::<String>(
            "view",
            "View",
            "Names the image in the calibration's records.",
            text(""),
        )
        .takes_or::<Option<Polygon>>("region", "Region", "Where to look. None: everywhere.", NONE)
        .tuned::<i64>(
            "full_width",
            "Full Width",
            "For a crop: the width of the whole image, as the calibration knows it. 0: as seen.",
            0i64,
        )
        .tuned::<i64>(
            "full_height",
            "Full Height",
            "For a crop: its height.",
            0i64,
        )
        .gives::<Observation>("observation", "Observation", "What was seen.")
        .gives::<bool>("found", "Found", "The target was found.")
        .gives::<String>("status", "Status", "`ok`, or why not.")
        .gives::<Points>("points", "Image Positions", "In the frame of the image.")
        .gives::<i64>("count", "Features", "How many were found."),
        |ctx| {
            let image: Image = get(ctx, "image")?;
            let region = match get::<Option<Polygon>>(ctx, "region")? {
                Some(p) if p.vertices.frame != image.frame() => {
                    return Err(refuse(
                        "frame-mismatch",
                        format!(
                            "the region is in frame `{}`, the image in `{}`",
                            p.vertices.frame,
                            image.frame()
                        ),
                    ));
                }
                Some(p) => p.vertices.xy,
                None => Vec::new(),
            };
            let mut o = detect(
                &image,
                &get::<Target>(ctx, "target")?,
                &DetectOptions { region },
                ctx.cancellation(),
            )?;
            o.view = get(ctx, "view")?;
            let (w, h): (i64, i64) = (get(ctx, "full_width")?, get(ctx, "full_height")?);
            o.image_width = o.image_width.max(w);
            o.image_height = o.image_height.max(h);
            put(ctx, "found", &o.detected)?;
            put(ctx, "status", &o.status)?;
            put(ctx, "points", &o.image_points)?;
            put(ctx, "count", &(o.ids.len() as i64))?;
            put(ctx, "observation", &o)
        },
    );
    add(
        r,
        node(
            "calib.observation.from_points",
            "Observation from Points",
            VIEWS,
            "An observation from positions found by other means: a person, a template match, fitted \
             circles. Order or identities say which feature is which.",
        )
        .takes::<Target>("target", "Target", "The target.")
        .takes::<Points>("points", "Image Positions", "In the image's frame.")
        .takes_or::<Vec<i64>>(
            "ids",
            "Identities",
            "The target's feature for each position; empty: in the target's order.",
            ov_core::Literal::List(Vec::new()),
        )
        .takes::<i64>("image_width", "Image Width", "Of the image they are in.")
        .takes::<i64>("image_height", "Image Height", "Of the image they are in.")
        .takes_or::<String>("view", "View", "Names the image.", text(""))
        .takes_or::<Option<f64>>(
            "sigma",
            "Localisation Deviation",
            "The standard deviation of a position in pixels. None: unknown.",
            NONE,
        )
        .takes_or::<Vec<f64>>(
            "weights",
            "Weights",
            "One per position; empty: equal.",
            ov_core::Literal::List(Vec::new()),
        )
        .gives::<Observation>("observation", "Observation", "The observation."),
        |ctx| {
            let t: Target = get(ctx, "target")?;
            let p: Points = get(ctx, "points")?;
            let mut ids: Vec<i64> = get(ctx, "ids")?;
            if ids.is_empty() {
                ids = (0..p.xy.len().min(t.points.xy.len()))
                    .map(|i| t.feature_id(i))
                    .collect();
            }
            if ids.len() != p.xy.len() {
                return Err(bad_observation(format!(
                    "{} positions for {} identities",
                    p.xy.len(),
                    ids.len()
                )));
            }
            let size = [
                u32::try_from(get::<i64>(ctx, "image_width")?),
                u32::try_from(get::<i64>(ctx, "image_height")?),
            ];
            let [Ok(w), Ok(h)] = size else {
                return Err(bad_observation("the image size is not one".into()));
            };
            let seen: Vec<_> = ids.into_iter().zip(p.xy).collect();
            let mut o =
                Observation::found(&t, &p.frame, [w, h], &seen).map_err(bad_observation)?;
            o.detector = "given".into();
            o.view = get(ctx, "view")?;
            o.sigma = get(ctx, "sigma")?;
            o.weights = get(ctx, "weights")?;
            o.check().map_err(bad_observation)?;
            put(ctx, "observation", &o)
        },
    );
    add(
        r,
        node(
            "calib.observation.select",
            "Select Features",
            VIEWS,
            "Leaves features or a whole view out of an estimation, with a reason, or takes them \
             back. The positions stay in the observation.",
        )
        .takes::<Observation>("observation", "Observation", "The view.")
        .takes_or::<bool>(
            "use_view",
            "Use View",
            "Whether the view takes part at all.",
            true,
        )
        .takes_or::<Vec<i64>>(
            "exclude",
            "Exclude",
            "Identities to leave out.",
            ov_core::Literal::List(Vec::new()),
        )
        .takes_or::<Vec<i64>>(
            "include",
            "Include",
            "Identities to take back.",
            ov_core::Literal::List(Vec::new()),
        )
        .takes_or::<String>("reason", "Reason", "Kept with the observation.", text(""))
        .gives::<Observation>("observation", "Observation", "With the selection."),
        |ctx| {
            let mut o: Observation = get(ctx, "observation")?;
            let reason: String = get(ctx, "reason")?;
            let exclude: Vec<i64> = get(ctx, "exclude")?;
            let include: Vec<i64> = get(ctx, "include")?;
            if !exclude.is_empty() {
                o.exclude(&exclude, &reason).map_err(bad_observation)?;
            }
            if !include.is_empty() {
                o.include(&include);
            }
            if get(ctx, "use_view")? {
                o.include(&[]);
            } else {
                o.exclude(&[], &reason).map_err(bad_observation)?;
            }
            put(ctx, "observation", &o)
        },
    );
    add(
        r,
        node(
            "calib.observation.correct",
            "Correct Feature",
            VIEWS,
            "Moves one feature to where a person sees it. What the detector had found is kept.",
        )
        .takes::<Observation>("observation", "Observation", "The view.")
        .takes::<i64>("feature", "Feature", "Its identity.")
        .takes::<At>("position", "Position", "In the image's frame.")
        .takes::<String>("reason", "Reason", "Kept with the observation.")
        .gives::<Observation>("observation", "Observation", "With the correction."),
        |ctx| {
            let mut o: Observation = get(ctx, "observation")?;
            let p: At = get(ctx, "position")?;
            if p.frame != o.image_points.frame {
                return Err(refuse(
                    "frame-mismatch",
                    format!(
                        "the position is in frame `{}`, the view in `{}`",
                        p.frame, o.image_points.frame
                    ),
                ));
            }
            o.correct(get(ctx, "feature")?, p.xy(), &get::<String>(ctx, "reason")?)
                .map_err(bad_observation)?;
            put(ctx, "observation", &o)
        },
    );
    add(
        r,
        node(
            "calib.observation.collect",
            "Collect Observations",
            VIEWS,
            "The views of one target as one value that can be saved as a file, so that a \
             calibration can be computed again without the images.",
        )
        .takes::<Target>("target", "Target", "The target every view shows.")
        .takes::<Vec<Observation>>("fitting", "Fitting Views", "To compute a calibration from.")
        .takes_or::<Vec<Observation>>(
            "validation",
            "Validation Views",
            "Kept apart to check it.",
            ov_core::Literal::List(Vec::new()),
        )
        .takes_or::<String>("name", "Name", "For people.", text(""))
        .takes_or::<Option<crate::calibration::Setup>>(
            "setup",
            "Set-up",
            "The camera and lens as they were set.",
            super::NONE,
        )
        .gives::<ObservationSet>("observations", "Observations", "The set."),
        |ctx| {
            let s = ObservationSet {
                detection: crate::observation::Recipe::none(),
                checking: crate::observation::Recipe::none(),
                estimation: crate::observation::Recipe::none(),
                name: get(ctx, "name")?,
                target: get(ctx, "target")?,
                fitting: get(ctx, "fitting")?,
                validation: get(ctx, "validation")?,
                setup: get::<Option<crate::calibration::Setup>>(ctx, "setup")?
                    .unwrap_or_else(crate::calibration::Setup::unknown),
                notes: String::new(),
            };
            s.check().map_err(bad_observation)?;
            put(ctx, "observations", &s)
        },
    );
}
