//! Nodes between the image, the undistorted image, space and the plane.

use ov_core::{ExecContext, MappingValue, NodeDefinition, NodeError, Registrar};

use super::geometry::{PixelSize, Rectangle, Transform};
use super::{NONE, Ports, add, files, get, node, put, refuse, text};
use crate::calibration::Calibration;
use crate::camera::{Camera, CameraModel, Pose3d, Vector3};
use crate::record::{Angle, At, Length, Points, choice, record};

const VIEW: &str = "Calibration/Views";
const SPACE: &str = "Calibration/Space";

choice! {
    /// What an undistorted image shows.
    Keep = "calib.keep", "Keep", "Which part of the undistorted plane an image of it shows." {
        Same = "same", "Same Frame", "The same pixel range as the original: some is lost at the borders or empty there.";
        Valid = "valid", "Only Valid Pixels", "The largest rectangle without empty borders that the corners allow.";
        All = "all", "Every Pixel", "Everything the original shows, with empty borders.";
    }
}

record! {
    /// The pixel grid of a resampled image.
    View = "calib.view", "Image View", "The pixel grid of an image of another frame, for Resample Image." {
        frame: String, "Frame", "The frame it is in.";
        origin_x: f64, "Origin X", "Position of the left edge in that frame.";
        origin_y: f64, "Origin Y", "Position of the top edge.";
        step: f64, "Units per Pixel", "How much of the frame a pixel shows.";
        width: i64, "Width", "Pixels.";
        height: i64, "Height", "Pixels.";
    }
}
record! {
    /// A position in space.
    Point3d = "calib.point3d", "Point in Space", "A position in a right-handed frame in space." {
        x: f64, "X", "In Unit.";
        y: f64, "Y", "In Unit.";
        z: f64, "Z", "In Unit.";
        unit: Length, "Unit", "The length of one unit of the coordinates.";
        frame: String, "Frame", "The frame it is in (`camera`).";
    }
}
record! {
    /// What one image position sees.
    Ray = "calib.ray", "Ray", "Everything one image position can be the image of: a half line from a camera." {
        origin: Point3d, "Origin", "Where it starts; the camera's centre for a perspective camera.";
        dx: f64, "Direction X", "Of a direction of length one.";
        dy: f64, "Direction Y", "Of a direction of length one.";
        dz: f64, "Direction Z", "Of a direction of length one.";
    }
}

/// The largest side of a view.
const MAX_SIDE: f64 = 20_000.0;

fn view_outputs(d: NodeDefinition) -> NodeDefinition {
    d.gives::<MappingValue>("mapping", "Mapping", "For Resample Image and measurements.")
        .gives::<f64>("origin_x", "Origin X", "For Resample Image.")
        .gives::<f64>("origin_y", "Origin Y", "For Resample Image.")
        .gives::<f64>("step", "Units per Pixel", "For Resample Image.")
        .gives::<i64>("width", "Width", "For Resample Image.")
        .gives::<i64>("height", "Height", "For Resample Image.")
        .gives::<View>("view", "View", "All of it as one value.")
}

fn give(ctx: &mut ExecContext<'_>, m: &MappingValue, v: &View) -> Result<(), NodeError> {
    if !(1.0..=MAX_SIDE).contains(&(v.width as f64))
        || !(1.0..=MAX_SIDE).contains(&(v.height as f64))
    {
        return Err(refuse(
            "invalid-view",
            format!(
                "the image would have {} × {} pixels: choose a coarser step or smaller bounds",
                v.width, v.height
            ),
        ));
    }
    put(ctx, "mapping", m)?;
    put(ctx, "origin_x", &v.origin_x)?;
    put(ctx, "origin_y", &v.origin_y)?;
    put(ctx, "step", &v.step)?;
    put(ctx, "width", &v.width)?;
    put(ctx, "height", &v.height)?;
    put(ctx, "view", v)
}

fn calibration(ctx: &ExecContext<'_>, port: &str) -> Result<Calibration, NodeError> {
    let c: Calibration = get(ctx, port)?;
    files::usable(&c)?;
    Ok(c)
}

fn camera_of(c: &Calibration) -> Result<&Camera, NodeError> {
    c.camera.as_ref().ok_or_else(|| {
        refuse(
            "no-camera-model",
            format!("{} has no camera model", c.reference()),
        )
    })
}

/// Where each side of an image lies after a mapping: for left, top, right
/// and bottom the innermost and the outermost coordinate.
fn sides(m: &MappingValue, w: f64, h: f64) -> Result<[[f64; 2]; 4], NodeError> {
    let mut out = [[f64::INFINITY, f64::NEG_INFINITY]; 4];
    for i in 0..=64 {
        let t = f64::from(i) / 64.0;
        for (k, p) in [[0.0, t * h], [t * w, 0.0], [w, t * h], [t * w, h]]
            .into_iter()
            .enumerate()
        {
            let q = m.0.map(p)?[k % 2];
            out[k] = [out[k][0].min(q), out[k][1].max(q)];
        }
    }
    Ok(out)
}

pub(super) fn register(r: &mut Registrar) {
    views(r);
    space(r);
}

fn views(r: &mut Registrar) {
    add(
        r,
        view_outputs(
            node(
                "calib.view.undistorted",
                "Undistorted View",
                VIEW,
                "What to give Resample Image to get an image without lens distortion, and the \
                 camera that image is of. To measure positions, map the positions instead: it is \
                 faster and nothing is interpolated.",
            )
            .takes::<Calibration>("calibration", "Calibration", "With a camera model.")
            .takes_or::<Keep>("keep", "Keep", "What the image shows.", text("same"))
            .takes_or::<f64>(
                "scale",
                "Scale",
                "Pixels of the result for one pixel at the principal point.",
                1.0,
            ),
        )
        .gives::<Camera>(
            "camera",
            "Camera",
            "The distortion-free camera of the result.",
        ),
        |ctx| {
            let c = calibration(ctx, "calibration")?;
            let k = camera_of(&c)?.clone();
            let m = c.undistortion()?.into_mapping();
            let scale: f64 = get(ctx, "scale")?;
            if !(scale.is_finite() && scale > 0.0) {
                return Err(refuse("invalid-view", format!("a scale of {scale}")));
            }
            let (w, h) = (c.image_width as f64, c.image_height as f64);
            let [x0, y0, x1, y1] = match get::<Keep>(ctx, "keep")? {
                Keep::Same => [0.0, 0.0, w, h],
                keep => {
                    let s = sides(&m, w, h)?;
                    let inner = keep == Keep::Valid;
                    let i = usize::from(inner);
                    [s[0][i], s[1][i], s[2][1 - i], s[3][1 - i]]
                }
            };
            if !(x1 > x0 && y1 > y0) {
                return Err(refuse(
                    "invalid-view",
                    "the distortion leaves no rectangle without empty borders",
                ));
            }
            let v = View {
                frame: m.info().to.clone(),
                origin_x: x0,
                origin_y: y0,
                step: 1.0 / scale,
                width: ((x1 - x0) * scale).round() as i64,
                height: ((y1 - y0) * scale).round() as i64,
            };
            give(ctx, &m, &v)?;
            let ideal = Camera {
                model: if k.model == CameraModel::Orthographic {
                    k.model
                } else {
                    CameraModel::Pinhole
                },
                image_width: v.width,
                image_height: v.height,
                fx: k.fx * scale,
                fy: k.fy * scale,
                cx: (k.cx - x0) * scale,
                cy: (k.cy - y0) * scale,
                distortion: Vec::new(),
            };
            put(ctx, "camera", &ideal)
        },
    );
    add(
        r,
        view_outputs(
            node(
                "calib.view.plane",
                "Plane View",
                VIEW,
                "What to give Resample Image to get the measurement plane seen straight from \
                 above, every pixel of one physical size. Finer pixels than the camera resolves \
                 add no detail, and interpolation costs a little accuracy: measuring in the \
                 original image and mapping the result is usually better.",
            )
            .takes::<Calibration>("calibration", "Calibration", "With a plane.")
            .takes_or::<Option<Length>>(
                "pixel_size",
                "Pixel Size",
                "On the plane. None: that of the finest original pixel at the corners of the \
                 valid region.",
                NONE,
            )
            .takes_or::<Option<Rectangle>>(
                "bounds",
                "Bounds",
                "What to show, in the plane's frame. None: the valid region.",
                NONE,
            ),
        )
        .gives::<Length>("pixel_size", "Pixel Size", "On the plane, as used."),
        |ctx| {
            let c = calibration(ctx, "calibration")?;
            let m = c.mapping()?.into_mapping();
            let corners = if c.domain.xy.is_empty() {
                let (w, h) = (c.image_width as f64, c.image_height as f64);
                vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]]
            } else {
                c.domain.xy.clone()
            };
            let [x0, y0, x1, y1] = match get::<Option<Rectangle>>(ctx, "bounds")? {
                Some(b) if b.center.frame != c.plane => {
                    return Err(refuse(
                        "frame-mismatch",
                        format!(
                            "the bounds are in frame `{}`, the plane is `{}`",
                            b.center.frame, c.plane
                        ),
                    ));
                }
                Some(b) => [
                    b.center.x - 0.5 * b.width,
                    b.center.y - 0.5 * b.height,
                    b.center.x + 0.5 * b.width,
                    b.center.y + 0.5 * b.height,
                ],
                None => {
                    let outline = m.map_outline(&corners, true, 1e-3, true)?;
                    let of = |k: usize, f: fn(f64, f64) -> f64, s: f64| {
                        outline.iter().map(|p| p[k]).fold(s, f)
                    };
                    [
                        of(0, f64::min, f64::INFINITY),
                        of(1, f64::min, f64::INFINITY),
                        of(0, f64::max, f64::NEG_INFINITY),
                        of(1, f64::max, f64::NEG_INFINITY),
                    ]
                }
            };
            let step = match get::<Option<Length>>(ctx, "pixel_size")? {
                Some(l) => l.in_units_of(&c.unit).map_err(NodeError::invalid_input)?,
                None => corners
                    .iter()
                    .filter_map(|p| m.0.jacobian(*p).ok())
                    .map(|j| (j[0][0] * j[1][1] - j[0][1] * j[1][0]).abs().sqrt())
                    .fold(f64::INFINITY, f64::min),
            };
            if !(step.is_finite() && step > 0.0 && x1 > x0 && y1 > y0) {
                return Err(refuse(
                    "invalid-view",
                    "bounds or pixel size without extent",
                ));
            }
            let v = View {
                frame: c.plane.clone(),
                origin_x: x0,
                origin_y: y0,
                step,
                width: ((x1 - x0) / step).ceil().min(MAX_SIDE * 10.0) as i64,
                height: ((y1 - y0) / step).ceil().min(MAX_SIDE * 10.0) as i64,
            };
            give(ctx, &m, &v)?;
            put(
                ctx,
                "pixel_size",
                &Length::new(step * c.unit.value, &c.unit.unit),
            )
        },
    );
    add(
        r,
        node(
            "calib.plane_units",
            "Plane Units",
            VIEW,
            "The size of one unit of a calibration's plane, so that every measurement of the \
             standard library gives lengths for geometry in that frame. Such results carry no \
             uncertainty; the Metrology nodes do.",
        )
        .takes::<Calibration>("calibration", "Calibration", "With a plane.")
        .gives::<PixelSize>("units", "Units", "For the measurement nodes."),
        |ctx| {
            let c = calibration(ctx, "calibration")?;
            c.mapping()?;
            put(
                ctx,
                "units",
                &PixelSize {
                    frame: c.plane.clone(),
                    pixel_size: c.unit.clone(),
                    id: c.id.clone(),
                    version: c.version,
                },
            )
        },
    );
    add(
        r,
        node(
            "calib.fixture.on_plane",
            "Pose on the Plane",
            VIEW,
            "Where a part found in an image lies on the measurement plane: its origin mapped, its \
             axis turned as the plane sees it there. The result has scale 1: regions and nominal \
             positions of the part are then in the plane's unit.",
        )
        .takes::<Option<Transform>>("pose", "Pose", "From the part to the image, as found.")
        .takes::<MappingValue>("mapping", "Mapping", "From the image to the plane.")
        .gives::<Option<Transform>>("pose", "Pose", "From the part to the plane."),
        |ctx| {
            let m: MappingValue = get(ctx, "mapping")?;
            let pose: Option<Transform> = get(ctx, "pose")?;
            let placed = pose
                .map(|t| -> Result<Transform, NodeError> {
                    if t.to != m.info().from {
                        return Err(refuse(
                            "frame-mismatch",
                            format!(
                                "the pose is in frame `{}`, the mapping starts in `{}`",
                                t.to,
                                m.info().from
                            ),
                        ));
                    }
                    let o = [t.x, t.y];
                    let q = m.map_within(o)?;
                    let j = m.0.jacobian(o)?;
                    let (s, c) = t.angle.0.sin_cos();
                    let d = [0, 1].map(|k| j[k][0] * c + j[k][1] * s);
                    Ok(Transform {
                        from: t.from,
                        to: m.info().to.clone(),
                        x: q[0],
                        y: q[1],
                        angle: Angle(d[1].atan2(d[0])),
                        scale: 1.0,
                    })
                })
                .transpose()?;
            put(ctx, "pose", &placed)
        },
    );
}

fn in_frame(p: &At, frame: &str) -> Result<[f64; 2], NodeError> {
    if p.frame != frame {
        return Err(refuse(
            "frame-mismatch",
            format!("the position is in frame `{}`, not `{frame}`", p.frame),
        ));
    }
    Ok(p.xy())
}

fn space(r: &mut Registrar) {
    add(
        r,
        node(
            "calib.ray.from_image",
            "Image Position to Ray",
            SPACE,
            "The half line in the camera's frame an image position sees. Where on it something \
             lies, one image cannot tell.",
        )
        .takes::<Calibration>("camera", "Camera", "With a camera model.")
        .takes::<At>("position", "Position", "In the calibration's image frame.")
        .takes_or::<Length>("unit", "Unit", "Of the result.", super::millimetres(1.0))
        .gives::<Ray>("ray", "Ray", "In frame `camera`.")
        .gives::<At>(
            "undistorted",
            "Undistorted",
            "The position in the image of a camera without distortion.",
        ),
        |ctx| {
            let c = calibration(ctx, "camera")?;
            let k = camera_of(&c)?;
            let p = in_frame(&get::<At>(ctx, "position")?, &c.frame)?;
            let q = k.undistort(k.normalise(p))?;
            let (o, d) = if k.model == CameraModel::Orthographic {
                ([q[0], q[1], 0.0], Vector3::new(0.0, 0.0, 1.0))
            } else {
                ([0.0; 3], Vector3::new(q[0], q[1], 1.0).normalize())
            };
            put(
                ctx,
                "ray",
                &Ray {
                    origin: Point3d {
                        x: o[0],
                        y: o[1],
                        z: o[2],
                        unit: get(ctx, "unit")?,
                        frame: "camera".into(),
                    },
                    dx: d[0],
                    dy: d[1],
                    dz: d[2],
                },
            )?;
            put(
                ctx,
                "undistorted",
                &At::new(k.pixel(q), &c.undistorted_frame()),
            )
        },
    );
    add(
        r,
        node(
            "calib.ray.meet_plane",
            "Ray Meets Plane",
            SPACE,
            "Where a ray meets the plane z = 0 of a posed frame, such as a target or a conveyor. \
             Fails for a ray along the plane (parallel-ray) and for a plane behind the camera \
             (target-behind-camera).",
        )
        .takes::<Ray>("ray", "Ray", "From Image Position to Ray.")
        .takes::<Pose3d>("pose", "Plane", "From the plane's frame to the ray's.")
        .gives::<Point3d>("point", "Point", "In the ray's frame.")
        .gives::<At>(
            "on_plane",
            "On the Plane",
            "In the plane's frame, in the pose's unit.",
        ),
        |ctx| {
            let ray: Ray = get(ctx, "ray")?;
            let pose: Pose3d = get(ctx, "pose")?;
            if pose.to != ray.origin.frame {
                return Err(refuse(
                    "frame-mismatch",
                    format!(
                        "the plane is placed in frame `{}`, the ray is in `{}`",
                        pose.to, ray.origin.frame
                    ),
                ));
            }
            // Everything in the pose's unit.
            let k = ray
                .origin
                .unit
                .in_units_of(&pose.unit)
                .map_err(NodeError::invalid_input)?;
            let o = Vector3::new(ray.origin.x, ray.origin.y, ray.origin.z) * k;
            let d = Vector3::new(ray.dx, ray.dy, ray.dz);
            let (r, t) = (pose.r(), pose.t());
            let normal = r.column(2).into_owned();
            let across = normal.dot(&d);
            // Within 0.01° of the plane a pixel covers thousands of its size.
            if across.abs() < 1.7e-4 * d.norm() || d.norm() < 1e-12 {
                return Err(refuse(
                    "parallel-ray",
                    "the ray runs along the plane and meets it nowhere near",
                ));
            }
            let s = normal.dot(&(t - o)) / across;
            if s <= 0.0 {
                return Err(refuse(
                    "target-behind-camera",
                    "the ray meets the plane behind the camera",
                ));
            }
            let p = o + d * s;
            let q = r.transpose() * (p - t);
            put(ctx, "on_plane", &At::new([q[0], q[1]], &pose.from))?;
            put(
                ctx,
                "point",
                &Point3d {
                    x: p[0],
                    y: p[1],
                    z: p[2],
                    unit: pose.unit,
                    frame: pose.to,
                },
            )
        },
    );
    add(
        r,
        node(
            "calib.camera.project",
            "Project to Image",
            SPACE,
            "Where positions of a plane posed before a camera appear in its image, distortion \
             included: nominal geometry over a photograph. Fails for a position behind the \
             camera.",
        )
        .takes::<Calibration>("camera", "Camera", "With a camera model.")
        .takes::<Pose3d>("pose", "Pose", "From the plane's frame to the camera.")
        .takes::<Points>(
            "points",
            "Points",
            "On the plane, in the pose's unit, in the frame it starts in.",
        )
        .gives::<Points>("points", "Points", "In the image's frame."),
        |ctx| {
            let c = calibration(ctx, "camera")?;
            let k = camera_of(&c)?;
            let pose: Pose3d = get(ctx, "pose")?;
            let points: Points = get(ctx, "points")?;
            if !points.xy.is_empty() && points.frame != pose.from {
                return Err(refuse(
                    "frame-mismatch",
                    format!(
                        "the points are in frame `{}`, the pose starts in `{}`",
                        points.frame, pose.from
                    ),
                ));
            }
            let out = points
                .xy
                .iter()
                .map(|p| {
                    k.project(pose.apply([p[0], p[1], 0.0])).ok_or_else(|| {
                        refuse(
                            "target-behind-camera",
                            format!("({}, {}) lies behind the camera", p[0], p[1]),
                        )
                    })
                })
                .collect::<Result<_, _>>()?;
            put(ctx, "points", &Points::new(c.frame.clone(), out))
        },
    );
}
