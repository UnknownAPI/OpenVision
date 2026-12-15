//! Nodes that compute, check and describe calibrations.

use ov_core::{ExecContext, Image, NodeDefinition, NodeError, Registrar};

use super::geometry::Polygon;
use super::show::{Coverage, ResidualSet, ViewSet};
use super::{NONE, Ports, add, degrees, files, get, node, put, refuse, text};
use crate::calibration::{Calibration, Quality, Setup, Status};
use crate::camera::{Camera, CameraModel, Pose3d};
use crate::detect::frame_size;
use crate::fit::{Estimate, Placement, Validation, validate};
use crate::intrinsics::{CameraOptions, calibrate_camera};
use crate::observation::Observation;
use crate::planar::{
    Handedness, KnownDistance, PlanarModel, PlanarOptions, Robust, ScaleOptions, calibrate,
    known_distances, stated_scale, target_pose,
};
use crate::record::{Angle, Grid, Length, literal_list};
use crate::solve::Stop;

const PLANE: &str = "Calibration/Plane";
const CAMERA: &str = "Calibration/Camera";
const CHECK: &str = "Calibration/Check";

pub(super) fn register(r: &mut Registrar) {
    planar(r);
    scale(r);
    camera(r);
    check(r);
}

fn identity(d: NodeDefinition, id: &str) -> NodeDefinition {
    d.takes_or::<String>(
        "id",
        "Identity",
        "Names the calibrated set-up: a station, a camera at a place.",
        text(id),
    )
    .takes_or::<i64>(
        "version",
        "Version",
        "Incremented when the set-up is calibrated again.",
        1i64,
    )
}

/// What every estimation gives.
fn results(d: NodeDefinition) -> NodeDefinition {
    d.gives::<Calibration>(
        "calibration",
        "Calibration",
        "Connect it wherever a mapping is asked for; save it as a file to keep it.",
    )
    .gives::<Quality>("quality", "Fit", "Residuals of the positions used.")
    .gives::<f64>(
        "rms",
        "RMS",
        "In pixels. Small residuals do not prove that the calibration is right elsewhere.",
    )
    .gives::<Vec<String>>("warnings", "Warnings", "What makes the result doubtful.")
    .gives::<ResidualSet>(
        "residuals",
        "Residuals",
        "Every position, observed and predicted.",
    )
}

fn give(ctx: &mut ExecContext<'_>, e: &Estimate, quality: &Quality) -> Result<(), NodeError> {
    let set = ResidualSet::of(&e.calibration, e.residuals.clone());
    put(ctx, "calibration", &e.calibration)?;
    put(ctx, "quality", quality)?;
    put(ctx, "rms", &quality.rms)?;
    put(ctx, "warnings", &quality.warnings)?;
    put(ctx, "residuals", &set)
}

fn robust(d: NodeDefinition) -> NodeDefinition {
    d.takes_or::<Option<f64>>(
        "outliers_beyond",
        "Outliers Beyond",
        "In pixels: positions further from their prediction are left out, marked as outliers in \
         the residuals, and everything is computed again. None: every position counts.",
        NONE,
    )
}

fn read_robust(ctx: &ExecContext<'_>, seed: u64) -> Result<Option<Robust>, NodeError> {
    Ok(get::<Option<f64>>(ctx, "outliers_beyond")?.map(|threshold| Robust { threshold, seed }))
}

fn planar(r: &mut Registrar) {
    let d = node(
        "calib.planar.estimate",
        "Calibrate Plane",
        PLANE,
        "Estimates how the image maps to the plane a calibration target lies \
        on, from one or more views of it taken without moving the camera. \
        Choose the simplest model that holds: the projective model fits any \
        tilt, the others assume a sensor parallel to the plane or far from it. \
        With a camera calibration, lens distortion is corrected first. The \
        result holds only for points in that plane: a part surface at another \
        height needs its own calibration.",
    )
    .takes::<Vec<Observation>>("views", "Views", "From Detect Target or a file.")
    .takes_or::<PlanarModel>(
        "model",
        "Model",
        "How image and plane are related.",
        text("projective"),
    );
    let d = identity(d, "plane")
        .takes_or::<Option<Calibration>>(
            "camera",
            "Camera",
            "A camera calibration for images of this size. None: the lens is taken as free of \
             distortion.",
            NONE,
        )
        .takes_or::<Option<Length>>(
            "disc_diameter",
            "Disc Diameter",
            "Of a circle target: the centres of the images of discs are then predicted as such, \
             which removes a bias under perspective.",
            NONE,
        )
        .takes_or::<String>(
            "plane",
            "Plane Frame",
            "The name of the frame of physical positions.",
            text("plane"),
        )
        .tuned::<f64>(
            "origin_x",
            "Origin X",
            "The plane's origin on the target, in the target's unit.",
            0.0,
        )
        .tuned::<f64>(
            "origin_y",
            "Origin Y",
            "The plane's origin on the target.",
            0.0,
        )
        .tuned::<Angle>(
            "angle",
            "Axis Angle",
            "The direction of the plane's x axis on the target.",
            degrees(0.0),
        )
        .tuned::<Handedness>(
            "handedness",
            "Handedness",
            "Whether the plane's axes turn the way the image's do.",
            text("auto"),
        )
        .tuned::<f64>(
            "margin",
            "Margin",
            "How far around the observed positions it is taken to hold, in pixels.",
            10.0,
        );
    add(
        r,
        results(robust(d).tuned::<i64>(
            "seed",
            "Seed",
            "Of the random choices that find outliers.",
            1i64,
        )),
        |ctx| {
            let o = PlanarOptions {
                id: get(ctx, "id")?,
                version: get(ctx, "version")?,
                model: get(ctx, "model")?,
                handedness: get(ctx, "handedness")?,
                plane: get(ctx, "plane")?,
                origin: [get(ctx, "origin_x")?, get(ctx, "origin_y")?],
                angle: get::<Angle>(ctx, "angle")?.0,
                robust: read_robust(ctx, get::<i64>(ctx, "seed")? as u64)?,
                disc: get(ctx, "disc_diameter")?,
                margin: get(ctx, "margin")?,
                camera: get(ctx, "camera")?,
            };
            let views: Vec<Observation> = get(ctx, "views")?;
            let e = calibrate(&views, &o, ctx.cancellation())?;
            give(ctx, &e, &e.calibration.fit)
        },
    );
}

/// The inputs both scale nodes have.
fn scale_inputs(d: NodeDefinition) -> NodeDefinition {
    identity(d, "scale")
        .takes::<Image>(
            "image",
            "Image",
            "An image of the set-up: its size and frame are recorded.",
        )
        .takes_or::<String>(
            "plane",
            "Plane Frame",
            "The name of the frame of physical positions.",
            text("plane"),
        )
        .takes_or::<Option<Polygon>>(
            "region",
            "Region",
            "Where the scale is taken to hold. None: the whole image.",
            NONE,
        )
        .tuned::<f64>(
            "origin_x",
            "Origin X",
            "The plane's origin in the image.",
            0.0,
        )
        .tuned::<f64>(
            "origin_y",
            "Origin Y",
            "The plane's origin in the image.",
            0.0,
        )
        .tuned::<Angle>(
            "angle",
            "Axis Angle",
            "The direction of the plane's x axis in the image, from its x axis towards its y \
             axis.",
            degrees(0.0),
        )
        .tuned::<bool>("y_up", "Y Up", "The plane's y axis points up.", false)
}

fn read_scale(ctx: &ExecContext<'_>, unit: Length) -> Result<ScaleOptions, NodeError> {
    let image: Image = get(ctx, "image")?;
    let region: Option<Polygon> = get(ctx, "region")?;
    if let Some(p) = region
        .as_ref()
        .filter(|p| p.vertices.frame != image.frame())
    {
        return Err(refuse(
            "frame-mismatch",
            format!(
                "the region is in frame `{}`, the image in `{}`",
                p.vertices.frame,
                image.frame()
            ),
        ));
    }
    Ok(ScaleOptions {
        id: get(ctx, "id")?,
        version: get(ctx, "version")?,
        separate: false,
        size: frame_size(&image, [image.width(), image.height()]),
        frame: image.frame().to_owned(),
        plane: get(ctx, "plane")?,
        unit: Length::new(1.0, &unit.unit),
        origin: [get(ctx, "origin_x")?, get(ctx, "origin_y")?],
        angle: get::<Angle>(ctx, "angle")?.0,
        y_up: get(ctx, "y_up")?,
        region: region.map(|p| p.vertices.xy).unwrap_or_default(),
        sigma: None,
    })
}

fn scale(r: &mut Registrar) {
    let d = node(
        "calib.scale.known_distances",
        "Scale from Known Distances",
        PLANE,
        "One scale, or one per axis, from distances somebody knows: marks on a ruler, a part of \
         certified size. Two distances are the least that can contradict each other; neither says \
         anything about tilt or distortion. This is not a camera calibration.",
    )
    .takes::<Vec<KnownDistance>>("distances", "Distances", "Positions and lengths.")
    .takes_or::<bool>(
        "separate_axes",
        "Separate Axes",
        "A scale along each plane axis: for a sensor with pixels that are not square.",
        false,
    )
    .takes_or::<Option<f64>>(
        "sigma",
        "Localisation Deviation",
        "The standard deviation of one coordinate of a marked position in pixels. None: from the \
         residuals, when there are enough.",
        NONE,
    );
    add(r, results(scale_inputs(d)), |ctx| {
        let distances: Vec<KnownDistance> = get(ctx, "distances")?;
        let unit = distances
            .first()
            .map_or_else(|| Length::mm(1.0), |d| d.length.clone());
        let mut o = read_scale(ctx, unit)?;
        o.separate = get(ctx, "separate_axes")?;
        o.sigma = get(ctx, "sigma")?;
        let e = known_distances(&o, &distances, ctx.cancellation())?;
        give(ctx, &e, &e.calibration.fit)
    });
    let d = node(
        "calib.scale.stated",
        "Stated Scale",
        PLANE,
        "A calibration from a scale somebody states: an optics data sheet, a setting. Nothing was \
         measured, and the result says so.",
    )
    .takes::<Length>("pixel_width", "Pixel Width", "On the plane.")
    .takes_or::<Option<Length>>(
        "pixel_height",
        "Pixel Height",
        "On the plane. None: the same.",
        NONE,
    )
    .takes_or::<Option<f64>>(
        "relative_uncertainty",
        "Relative Uncertainty",
        "The standard uncertainty of the scale as a share of it (0.01 is 1 %). None: unknown.",
        NONE,
    );
    add(
        r,
        scale_inputs(d).gives::<Calibration>(
            "calibration",
            "Calibration",
            "Connect it as a mapping.",
        ),
        |ctx| {
            let w: Length = get(ctx, "pixel_width")?;
            let h: Option<Length> = get(ctx, "pixel_height")?;
            let o = read_scale(ctx, w.clone())?;
            let c = stated_scale(
                &o,
                [&w, h.as_ref().unwrap_or(&w)],
                get(ctx, "relative_uncertainty")?,
            )?;
            put(ctx, "calibration", &c)
        },
    );
}

fn camera(r: &mut Registrar) {
    let d = node(
        "calib.camera.estimate",
        "Calibrate Camera",
        CAMERA,
        "Estimates the focal lengths, principal point and lens distortion of a \
        camera from several views of a flat target, each tilted differently \
        and together reaching the image borders, with focus and aperture \
        fixed. Judge the result by the warnings, the coverage and the standard \
        deviations, not by the RMS reprojection error alone, and check it with \
        views not used for the estimation.",
    )
    .takes::<Vec<Observation>>("views", "Views", "At least three; ten or more are usual.")
    .takes_or::<CameraModel>(
        "model",
        "Model",
        "How the lens is described. More coefficients need more and better views.",
        text("radial_tangential"),
    );
    let d = robust(identity(d, "camera"))
        .takes_or::<Option<Length>>(
            "disc_diameter",
            "Disc Diameter",
            "Of a circle target; see Calibrate Plane.",
            NONE,
        )
        .takes_or::<Vec<String>>(
            "fixed",
            "Fixed Parameters",
            "Names of parameters that keep their starting value: cx, cy, k3, p1 …",
            literal_list(),
        )
        .tuned::<bool>(
            "fixed_aspect",
            "Fixed Aspect",
            "Keep the ratio of the focal lengths of Start; without one the pixels are taken to be square.",
            false,
        )
        .tuned::<Option<Camera>>(
            "start",
            "Start",
            "Where to start, and the values of fixed parameters. None: found from the views.",
            NONE,
        )
        .tuned::<i64>("iterations", "Iterations", "At most.", 100i64);
    add(
        r,
        results(d)
            .gives::<Camera>("camera", "Camera", "The camera model.")
            .gives::<ViewSet>("views", "View Quality", "What each view contributed.")
            .gives::<Coverage>(
                "coverage",
                "Coverage",
                "How much of the image the positions cover.",
            ),
        |ctx| {
            let views: Vec<Observation> = get(ctx, "views")?;
            let o = CameraOptions {
                id: get(ctx, "id")?,
                version: get(ctx, "version")?,
                model: get(ctx, "model")?,
                fixed: get(ctx, "fixed")?,
                fixed_aspect: get(ctx, "fixed_aspect")?,
                start: get(ctx, "start")?,
                disc: get(ctx, "disc_diameter")?,
                robust: read_robust(ctx, 0)?,
                stop: Stop {
                    iterations: u32::try_from(get::<i64>(ctx, "iterations")?.clamp(1, 10_000))
                        .unwrap_or(100),
                    ..Stop::default()
                },
            };
            let e = calibrate_camera(&views, &o, ctx.cancellation())?;
            give(ctx, &e.estimate, &e.estimate.calibration.fit)?;
            if let Some(c) = &e.estimate.calibration.camera {
                put(ctx, "camera", c)?;
            }
            put(ctx, "views", &ViewSet { items: e.views })?;
            let seen: Vec<[f64; 2]> = e
                .estimate
                .residuals
                .iter()
                .filter(|r| r.used)
                .map(|r| r.observed.xy())
                .collect();
            put(
                ctx,
                "coverage",
                &Coverage::of(&e.estimate.calibration, &seen),
            )
        },
    );
    add(
        r,
        node(
            "calib.observation.coverage",
            "View Coverage",
            "Calibration/Observations",
            "Where in the image the features of some views lie, before calibrating: empty cells \
             are where distortion will be a guess.",
        )
        .takes::<Vec<Observation>>("views", "Views", "Of one camera.")
        .gives::<Coverage>("coverage", "Coverage", "Counts by cell."),
        |ctx| {
            let views: Vec<Observation> = get(ctx, "views")?;
            let common = crate::fit::common(&views)?;
            let seen: Vec<[f64; 2]> = views
                .iter()
                .flat_map(Observation::used)
                .map(|c| c.image)
                .collect();
            put(
                ctx,
                "coverage",
                &Coverage::in_image(&common.frame, common.size, &seen),
            )
        },
    );
    add(
        r,
        node(
            "calib.pose.estimate",
            "Find Target Pose",
            CAMERA,
            "Where a target is before a calibrated camera, from one view. A flat target has two \
             poses that look nearly the same when it is small or far away: the second one is \
             given when it fits less than twice as badly.",
        )
        .takes::<Observation>("view", "View", "What was seen of the target.")
        .takes::<Calibration>("camera", "Camera", "A camera calibration.")
        .takes_or::<Option<Length>>(
            "disc_diameter",
            "Disc Diameter",
            "Of a circle target; see Calibrate Plane.",
            NONE,
        )
        .gives::<Pose3d>("pose", "Pose", "From the target to the camera.")
        .gives::<f64>(
            "rms",
            "RMS",
            "Distance to the predicted positions, in pixels.",
        )
        .gives::<Angle>(
            "tilt",
            "Tilt",
            "Between the target's normal and the optical axis.",
        )
        .gives::<Length>(
            "distance",
            "Distance",
            "From the camera to the target's origin.",
        )
        .gives::<Option<Pose3d>>(
            "alternative",
            "Alternative",
            "The other pose, when the view does not rule it out.",
        )
        .gives::<Option<f64>>(
            "alternative_rms",
            "Alternative RMS",
            "How well that one fits.",
        )
        .gives::<Option<Grid>>(
            "covariance",
            "Covariance",
            "Of a small turn about the camera's axes (radians) and of the translation, 6 × 6, \
             from the residuals. The camera's own uncertainty is not in it.",
        ),
        |ctx| {
            let view: Observation = get(ctx, "view")?;
            let camera: Calibration = get(ctx, "camera")?;
            files::usable(&camera)?;
            let disc: Option<Length> = get(ctx, "disc_diameter")?;
            let fits = target_pose(&view, &camera, disc.as_ref(), ctx.cancellation())?;
            let Some(best) = fits.first() else {
                return Err(NodeError::internal("no pose"));
            };
            let unit = view.unit.clone();
            let pose = best.pose("target", "camera", unit.clone());
            let n = 2 * view.used().len();
            let variance =
                (n > 6).then(|| best.rms.powi(2) * view.used().len() as f64 / (n - 6) as f64);
            let other = fits.get(1).filter(|o| o.rms < 2.0 * best.rms.max(1e-3));
            put(ctx, "rms", &best.rms)?;
            put(ctx, "tilt", &Angle(pose.tilt()))?;
            put(
                ctx,
                "distance",
                &Length::new(best.t.norm() * unit.value, &unit.unit),
            )?;
            put(
                ctx,
                "alternative",
                &other.map(|o| o.pose("target", "camera", unit.clone())),
            )?;
            put(ctx, "alternative_rms", &other.map(|o| o.rms))?;
            put(
                ctx,
                "covariance",
                &variance.map(|v| Grid::from_matrix(&best.covariance(v))),
            )?;
            put(ctx, "pose", &pose)
        },
    );
}

fn check(r: &mut Registrar) {
    add(
        r,
        node(
            "calib.calibration.validate",
            "Validate Calibration",
            CHECK,
            "Compares a calibration with views that were not used to compute it and records the \
             result in it. Refuses views it was computed from. It shows how well the calibration \
             predicts this target, not how well the target is known. For a camera without a \
             plane the pose of the target is found from each view, and the rest judges the lens \
             model.",
        )
        .takes::<Calibration>("calibration", "Calibration", "Of a plane or a camera.")
        .takes::<Vec<Observation>>("views", "Validation Views", "Never used for fitting.")
        .takes_or::<Placement>(
            "placement",
            "Target Placement",
            "Whether the target was moved on the plane since the calibration.",
            text("fixed"),
        )
        .takes_or::<Option<Length>>(
            "disc_diameter",
            "Disc Diameter",
            "Of a circle target; see Calibrate Plane.",
            NONE,
        )
        .takes_or::<f64>(
            "max_rms",
            "Largest RMS",
            "In pixels: with a larger error the calibration does not become validated.",
            0.5,
        )
        .gives::<Calibration>(
            "calibration",
            "Calibration",
            "With the validation recorded; its status is validated, or fitted if the error is \
             too large.",
        )
        .gives::<bool>("accepted", "Accepted", "The error is within the limit.")
        .gives::<Quality>("quality", "Validation", "Residuals of these views.")
        .gives::<f64>("rms", "RMS", "In pixels.")
        .gives::<Option<Length>>("plane_rms", "RMS on the Plane", "As a physical distance.")
        .gives::<Option<Length>>("plane_max", "Maximum on the Plane", "The largest distance.")
        .gives::<ResidualSet>("residuals", "Residuals", "Every position."),
        |ctx| {
            let c: Calibration = get(ctx, "calibration")?;
            files::usable(&c)?;
            let views: Vec<Observation> = get(ctx, "views")?;
            let how = Validation {
                placement: get(ctx, "placement")?,
                disc: get(ctx, "disc_diameter")?,
                max_rms: get(ctx, "max_rms")?,
            };
            if how.max_rms.is_nan() || how.max_rms <= 0.0 {
                return Err(NodeError::invalid_input(
                    "the largest RMS is not above zero",
                ));
            }
            let e = validate(&c, &views, &how, ctx.cancellation())?;
            let Some(q) = e.calibration.validation.clone() else {
                return Err(NodeError::internal("no validation"));
            };
            put(ctx, "accepted", &(q.rms <= how.max_rms))?;
            put(ctx, "rms", &q.rms)?;
            put(ctx, "plane_rms", &q.plane_rms)?;
            put(ctx, "plane_max", &q.plane_max)?;
            put(
                ctx,
                "residuals",
                &ResidualSet::of(&e.calibration, e.residuals.clone()),
            )?;
            put(ctx, "quality", &q)?;
            put(ctx, "calibration", &e.calibration)
        },
    );
    add(
        r,
        node(
            "calib.calibration.check_image",
            "Check Image",
            CHECK,
            "Whether an image can be one a calibration was made for: its frame and full size. A \
             crop keeps the frame of its source and is accepted. A moved camera or a changed \
             focus cannot be seen this way.",
        )
        .takes::<Calibration>("calibration", "Calibration", "The calibration.")
        .takes::<Image>("image", "Image", "The image.")
        .gives::<bool>("compatible", "Compatible", "Nothing speaks against it.")
        .gives::<String>("reason", "Reason", "What does, or empty."),
        |ctx| {
            let c: Calibration = get(ctx, "calibration")?;
            let i: Image = get(ctx, "image")?;
            let reason = mismatch(&c, &i).unwrap_or_default();
            put(ctx, "compatible", &reason.is_empty())?;
            put(ctx, "reason", &reason)
        },
    );
    add(
        r,
        node(
            "calib.calibration.describe",
            "Describe Calibration",
            "Calibration/Files",
            "Adds what no estimation can know before a calibration is saved: who made it, when, \
             and how the camera was set. Text left empty keeps what is there.",
        )
        .takes::<Calibration>("calibration", "Calibration", "The calibration.")
        .takes_or::<String>("name", "Name", "For people.", text(""))
        .takes_or::<String>("author", "Author", "Who is responsible.", text(""))
        .takes_or::<String>("created", "Created", "The date, 2026-12-31.", text(""))
        .takes_or::<String>("notes", "Notes", "Anything else.", text(""))
        .takes_or::<Option<Setup>>("setup", "Set-up", "Camera and lens as set.", NONE)
        .takes_or::<Option<Length>>(
            "target_uncertainty",
            "Target Uncertainty",
            "The standard uncertainty of the target's positions. None: as it is.",
            NONE,
        )
        .gives::<Calibration>("calibration", "Calibration", "With a new checksum."),
        |ctx| {
            let mut c: Calibration = get(ctx, "calibration")?;
            let set = |port: &str, to: &mut String| -> Result<(), NodeError> {
                let t: String = get(ctx, port)?;
                if !t.is_empty() {
                    *to = t;
                }
                Ok(())
            };
            set("name", &mut c.name)?;
            set("author", &mut c.author)?;
            set("created", &mut c.created)?;
            set("notes", &mut c.notes)?;
            if let Some(s) = get::<Option<Setup>>(ctx, "setup")? {
                c.setup = s;
            }
            if let Some(u) = get::<Option<Length>>(ctx, "target_uncertainty")? {
                c.target_uncertainty = Some(u);
            }
            put(ctx, "calibration", &c.sealed())
        },
    );
    add(
        r,
        node(
            "calib.calibration.at_height",
            "Plane at Part Height",
            PLANE,
            "The calibration for a plane parallel to its own: the target lay on the table, the \
             surface to measure is the top of a part. Takes a plane estimated with a camera, \
             whose focal length says how the picture changes with the height. The result is a \
             calibration of its own that nobody validated yet.",
        )
        .takes::<Calibration>(
            "calibration",
            "Calibration",
            "Of the plane the target lay in.",
        )
        .takes::<Length>(
            "height",
            "Height",
            "How much nearer to the camera the measured surface is; negative: further away.",
        )
        .takes::<Length>(
            "uncertainty",
            "Height Uncertainty",
            "The standard uncertainty of the height: it makes every length uncertain. 0 only if \
             the height is exact.",
        )
        .gives::<Calibration>("calibration", "Calibration", "For the measured surface."),
        |ctx| {
            let c: Calibration = get(ctx, "calibration")?;
            super::files::usable(&c)?;
            let (h, u): (Length, Length) = (get(ctx, "height")?, get(ctx, "uncertainty")?);
            put(ctx, "calibration", &c.at_height(&h, &u)?)
        },
    );
    add(
        r,
        node(
            "calib.calibration.set_status",
            "Set Calibration Status",
            "Calibration/Files",
            "Approves, invalidates or marks a calibration, with a note saying who and why. The \
             version and the checksum stay: workflows that name it see the new status, and an \
             invalidated one stops them.",
        )
        .takes::<Calibration>("calibration", "Calibration", "The calibration.")
        .takes::<Status>("status", "Status", "The new status.")
        .takes::<String>("note", "Note", "Who, when and why.")
        .gives::<Calibration>("calibration", "Calibration", "With the status."),
        |ctx| {
            let mut c: Calibration = get(ctx, "calibration")?;
            c.status = get(ctx, "status")?;
            c.status_note = get(ctx, "note")?;
            if c.status == Status::Validated && c.validation.is_none() {
                return Err(refuse(
                    "not-validated",
                    format!("{} was never compared with other views", c.reference()),
                ));
            }
            if c.status_note.trim().is_empty() {
                return Err(refuse(
                    "invalid-calibration",
                    "say who sets the status and why",
                ));
            }
            put(ctx, "calibration", &c)
        },
    );
}

/// Why an image is not one a calibration was made for.
pub(crate) fn mismatch(c: &Calibration, image: &Image) -> Option<String> {
    if image.frame() != c.frame {
        return Some(format!(
            "frame-mismatch: the image is in frame `{}`, the calibration in `{}`",
            image.frame(),
            c.frame
        ));
    }
    let size = frame_size(image, [image.width(), image.height()]);
    let whole = image.spatial().to_frame == ov_core::Affine2::IDENTITY;
    // A crop or a resized image shows a part of the calibrated one.
    let fits = if whole {
        size == c.size()
    } else {
        size[0] <= c.size()[0] && size[1] <= c.size()[1]
    };
    (!fits).then(|| {
        format!(
            "incompatible-calibration: the image shows {} × {} pixels, the calibration is for \
             {} × {}: another camera, binning or crop",
            size[0], size[1], c.image_width, c.image_height
        )
    })
}
