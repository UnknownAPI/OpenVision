//! The nodes beside the standard library's, through the public registry.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::Path;

use ov_calib::CalibrationExtension;
use ov_calib::calibration::{Calibration, Status};
use ov_calib::camera::{Camera, CameraModel, Pose3d};
use ov_calib::conform::{Decision, Outcome};
use ov_calib::measure::{AreaResult, LengthResult, ResultStatus};
use ov_calib::observation::{Observation, ObservationSet};
use ov_calib::record::{Angle, Area, At, Length, Part, Points};
use ov_calib::target::{Target, TargetKind};
use ov_core::{
    CancellationToken, ExecContext, FieldId, Image, Literal, NodeError, NodeTypeId, PixelFormat,
    PortId, Registry, Type, TypeId, Value, read_resource,
};
use ov_std::StdExtension;

fn registry() -> Registry {
    let mut r = Registry::with_core().unwrap();
    r.load(&StdExtension).unwrap();
    r.load(&CalibrationExtension).unwrap();
    r
}

type Outputs = BTreeMap<String, Value>;

fn try_run(
    r: &Registry,
    id: &'static str,
    given: &[(&'static str, Value)],
) -> Result<Outputs, NodeError> {
    let node = r
        .node(&NodeTypeId::from_static(id))
        .unwrap_or_else(|| panic!("no node {id}"));
    let d = &node.definition;
    for (name, _) in given {
        assert!(d.input(name).is_some(), "{id} has no input {name}");
    }
    let inputs: Vec<(PortId, Value)> = d
        .inputs
        .iter()
        .map(|i| {
            let v = match given.iter().find(|(n, _)| *n == i.id.as_str()) {
                Some((_, v)) => r.coerce(v.clone(), &i.ty).unwrap(),
                None => {
                    let literal = i
                        .default
                        .as_ref()
                        .unwrap_or_else(|| panic!("{id}: no value for {}", i.id.as_str()));
                    r.value_from_literal(literal, &i.ty).unwrap()
                }
            };
            (i.id.clone(), v)
        })
        .collect();
    let mut out = Vec::new();
    let cancel = CancellationToken::new();
    let mut ctx = ExecContext::new(&inputs, &mut out, &cancel, Path::new("."));
    node.factory.create().unwrap().execute(&mut ctx)?;
    let out: Outputs = out
        .into_iter()
        .map(|(k, v)| (k.as_str().to_owned(), v))
        .collect();
    for o in &d.outputs {
        let v = out
            .get(o.id.as_str())
            .unwrap_or_else(|| panic!("{id} did not set {}", o.id.as_str()));
        assert_eq!(v.value_type(), o.ty, "{id}.{}", o.id.as_str());
        r.check_invariants(v).unwrap();
    }
    Ok(out)
}

fn run(r: &Registry, id: &'static str, given: &[(&'static str, Value)]) -> Outputs {
    try_run(r, id, given).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn code(r: &Registry, id: &'static str, given: &[(&'static str, Value)]) -> String {
    try_run(r, id, given)
        .expect_err("should fail")
        .code
        .unwrap_or_default()
}

fn out<T: Part>(o: &Outputs, name: &str) -> T {
    T::from_value(&o[name]).unwrap()
}

fn s(t: &str) -> Value {
    Value::from(t)
}

fn structure(ty: &'static str, fields: Vec<(&'static str, Value)>) -> Value {
    Value::structure(
        TypeId::from_static(ty),
        fields
            .into_iter()
            .map(|(k, v)| (FieldId::from_static(k), v))
            .collect(),
    )
}

fn some(v: Value) -> Value {
    Value::some(v)
}

fn enumeration(r: &Registry, ty: &'static str, id: &str) -> Value {
    r.value_from_literal(
        &Literal::String(id.into()),
        &Type::from(TypeId::from_static(ty)),
    )
    .unwrap()
}

/// A camera looking at a board: the target, the calibrated plane and the
/// true projection.
struct Scene {
    target: Target,
    camera: Camera,
    pose: Pose3d,
    calibration: Calibration,
}

impl Scene {
    fn at(&self, p: [f64; 2]) -> [f64; 2] {
        self.camera
            .project(self.pose.apply([p[0], p[1], 0.0]))
            .unwrap()
    }
    fn points(&self, p: &[[f64; 2]]) -> Value {
        Points::new("image", p.iter().map(|p| self.at(*p)).collect()).to_value()
    }
    fn point(&self, p: [f64; 2]) -> Value {
        some(At::new(self.at(p), "image").to_value())
    }
    /// A line through the images of two positions, with its middle as
    /// origin as a fit gives it.
    fn line(&self, a: [f64; 2], b: [f64; 2]) -> Value {
        let (a, b) = (self.at(a), self.at(b));
        some(structure(
            "std.line2d",
            vec![
                (
                    "origin",
                    At::new([0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])], "image").to_value(),
                ),
                (
                    "direction",
                    structure(
                        "std.vector2d",
                        vec![
                            ("x", Value::Float(b[0] - a[0])),
                            ("y", Value::Float(b[1] - a[1])),
                            ("frame", s("image")),
                        ],
                    ),
                ),
            ],
        ))
    }
}

fn scene(r: &Registry) -> Scene {
    let o = run(
        r,
        "calib.target.grid",
        &[
            ("id", s("board-7")),
            ("columns", Value::Int(9)),
            ("rows", Value::Int(7)),
            ("spacing", Length::mm(8.0).to_value()),
        ],
    );
    let target: Target = out(&o, "target");
    let camera = Camera::pinhole([800, 640], 1500.0, 1500.0, 400.0, 320.0);
    let o = run(
        r,
        "calib.pose.make",
        &[
            ("turn_x", Angle(0.35).to_value()),
            ("turn_z", Angle(0.1).to_value()),
            ("centre", At::new([32.0, 24.0], "target").to_value()),
            ("z", Value::Float(230.0)),
        ],
    );
    let pose: Pose3d = out(&o, "pose");
    let o = run(
        r,
        "calib.target.simulate",
        &[
            ("target", target.to_value()),
            ("camera", camera.to_value()),
            ("pose", pose.to_value()),
            ("noise", Value::Float(0.005)),
        ],
    );
    let o = run(
        r,
        "calib.target.detect",
        &[
            ("image", o["image"].clone()),
            ("target", target.to_value()),
            ("view", s("plane.png")),
        ],
    );
    assert_eq!(
        out::<i64>(&o, "count"),
        63,
        "{}",
        out::<String>(&o, "status")
    );
    let o = run(
        r,
        "calib.planar.estimate",
        &[(
            "views",
            vec![out::<Observation>(&o, "observation")].to_value(),
        )],
    );
    assert!(out::<f64>(&o, "rms") < 0.05);
    Scene {
        target,
        camera,
        pose,
        calibration: out(&o, "calibration"),
    }
}

fn mm(o: &Outputs, name: &str) -> f64 {
    out::<Option<Length>>(o, name).unwrap().metres().unwrap() * 1000.0
}

#[test]
fn the_shapes_read_here_are_those_of_the_standard_library() {
    // The nodes read them by field: a change there must be seen here.
    let r = registry();
    for (ty, fields) in [
        ("std.point2d", vec!["x", "y", "frame"]),
        ("std.segment2d", vec!["start", "end"]),
        ("std.vector2d", vec!["x", "y", "frame"]),
        ("std.line2d", vec!["origin", "direction"]),
        ("std.circle", vec!["center", "radius"]),
        (
            "std.ellipse",
            vec!["center", "semi_major", "semi_minor", "angle"],
        ),
        ("std.polygon", vec!["vertices"]),
        ("std.rectangle", vec!["center", "width", "height"]),
        (
            "std.transform2d",
            vec!["from", "to", "x", "y", "angle", "scale"],
        ),
        (
            "std.calibration",
            vec!["frame", "pixel_size", "id", "version"],
        ),
    ] {
        let d = r.type_def(&TypeId::from_static(ty)).unwrap();
        let found: Vec<&str> = d.fields().iter().map(|f| f.id.as_str()).collect();
        assert_eq!(found, fields, "{ty}");
    }
}

#[test]
fn every_length_is_that_of_the_plane() {
    let r = registry();
    let s1 = scene(&r);
    let c = s1.calibration.to_value();
    let near = |o: &Outputs, want: f64| {
        let v = mm(o, "value");
        assert!((v - want).abs() < 0.02, "{v} {want}");
        // What is stated covers what is wrong.
        let m: LengthResult = out(o, "measurement");
        assert_eq!(m.calibration, "plane@1");
    };
    let o = run(
        &r,
        "calib.measure.distance",
        &[
            ("mapping", c.clone()),
            ("from", s1.point([4.0, 5.0])),
            ("to", s1.point([34.0, 45.0])),
            ("sigma", some(Value::Float(0.05))),
        ],
    );
    near(&o, 50.0);
    let m: LengthResult = out(&o, "measurement");
    assert_eq!(m.budget.len(), 2, "{:?}", m.not_evaluated);
    let o = run(
        &r,
        "calib.measure.point_line",
        &[
            ("mapping", c.clone()),
            ("point", s1.point([20.0, 30.0])),
            ("line", s1.line([5.0, 10.0], [60.0, 10.0])),
        ],
    );
    near(&o, 20.0);
    let edges = |b: [f64; 2]| {
        [
            ("mapping", c.clone()),
            ("first", s1.line([10.0, 5.0], [10.0, 40.0])),
            ("second", s1.line([35.0, 5.0], b)),
        ]
    };
    near(&run(&r, "calib.measure.width", &edges([35.0, 40.0])), 25.0);
    let o = run(&r, "calib.measure.width", &edges([55.0, 40.0]));
    let m: LengthResult = out(&o, "measurement");
    assert!(m.status == ResultStatus::Invalid && m.reason.contains("direction"));
    let o = run(
        &r,
        "calib.measure.path",
        &[
            ("mapping", c.clone()),
            (
                "points",
                s1.points(&[[5.0, 5.0], [45.0, 5.0], [45.0, 35.0], [5.0, 35.0]]),
            ),
            ("closed", Value::Bool(true)),
        ],
    );
    near(&o, 140.0);
    let o = run(
        &r,
        "calib.measure.angle",
        &[
            ("mapping", c.clone()),
            ("first", s1.line([5.0, 5.0], [50.0, 5.0])),
            ("second", s1.line([50.0, 40.0], [20.0, 10.0])),
        ],
    );
    let a = out::<Option<Angle>>(&o, "value").unwrap().0.to_degrees();
    assert!((a - 45.0).abs() < 0.05, "{a}");
}

#[test]
fn a_hole_is_round_on_the_plane_and_its_centre_is_the_true_one() {
    let r = registry();
    let s1 = scene(&r);
    let circle = |cx: f64, cy: f64| -> Vec<[f64; 2]> {
        (0..36)
            .map(|i| {
                let (s, c) = (f64::from(i) * 10f64.to_radians()).sin_cos();
                [cx + 9.0 * c, cy + 9.0 * s]
            })
            .collect()
    };
    let o = run(
        &r,
        "calib.measure.circle",
        &[
            ("mapping", s1.calibration.to_value()),
            ("points", s1.points(&circle(20.0, 20.0))),
            ("sigma", some(Value::Float(0.1))),
        ],
    );
    assert!((mm(&o, "value") - 18.0).abs() < 0.02);
    assert!(mm(&o, "form_max") < 0.01);
    let c: At = out::<Option<At>>(&o, "center").unwrap();
    assert!((c.x - 20.0).hypot(c.y - 20.0) < 0.02 && c.frame == "plane");
    // Fitted in the image first: the ellipse is right, a circle is not.
    let fit = run(
        &r,
        "std.fit.ellipse",
        &[("points", s1.points(&circle(20.0, 20.0)))],
    );
    let o = run(
        &r,
        "calib.measure.disc",
        &[
            ("mapping", s1.calibration.to_value()),
            ("ellipse", fit["ellipse"].clone()),
        ],
    );
    assert!((mm(&o, "value") - 18.0).abs() < 0.02);
    let d: At = out::<Option<At>>(&o, "center").unwrap();
    assert!((d.x - 20.0).hypot(d.y - 20.0) < 0.02);
    // An oval hole, and a plate.
    let oval: Vec<[f64; 2]> = (0..60)
        .map(|i| {
            let (s, c) = (f64::from(i) * 6f64.to_radians()).sin_cos();
            let (u, v) = (14.0 * c, 8.0 * s);
            let (s, c) = 0.6f64.sin_cos();
            [32.0 + u * c - v * s, 24.0 + u * s + v * c]
        })
        .collect();
    let o = run(
        &r,
        "calib.measure.ellipse",
        &[
            ("mapping", s1.calibration.to_value()),
            ("points", s1.points(&oval)),
            ("sigma", some(Value::Float(0.1))),
        ],
    );
    let axis = |n: &str| out::<LengthResult>(&o, n).value.unwrap().metres().unwrap() * 1e3;
    assert!((axis("major") - 28.0).abs() < 0.03 && (axis("minor") - 16.0).abs() < 0.03);
    assert!((out::<Option<Angle>>(&o, "orientation").unwrap().0 - 0.6).abs() < 0.003);
    let side = |a, b| s1.line(a, b);
    let o = run(
        &r,
        "calib.measure.rectangle",
        &[
            ("mapping", s1.calibration.to_value()),
            ("left", side([10.0, 10.0], [10.0, 35.0])),
            ("right", side([50.0, 10.0], [50.0, 35.0])),
            ("top", side([12.0, 8.0], [48.0, 8.0])),
            ("bottom", side([12.0, 38.0], [48.0, 38.0])),
        ],
    );
    let side = |n: &str| out::<LengthResult>(&o, n).value.unwrap().metres().unwrap() * 1e3;
    assert!((side("width") - 40.0).abs() < 0.03 && (side("height") - 30.0).abs() < 0.03);
    let square: ov_calib::measure::AngleResult = out(&o, "squareness");
    assert!(square.value.unwrap().0 < 1e-3);
    let o = run(
        &r,
        "calib.measure.centre_distance",
        &[
            ("mapping", s1.calibration.to_value()),
            ("first", s1.points(&circle(15.0, 20.0))),
            ("second", s1.points(&circle(45.0, 20.0))),
        ],
    );
    assert!((mm(&o, "value") - 30.0).abs() < 0.02);
}

#[test]
fn missing_outside_and_foreign_geometry_are_told_apart() {
    let r = registry();
    let s1 = scene(&r);
    let c = s1.calibration.to_value();
    let status = |from: Value, extrapolate: bool| {
        let o = run(
            &r,
            "calib.measure.distance",
            &[
                ("mapping", c.clone()),
                ("from", from),
                ("to", s1.point([34.0, 45.0])),
                ("extrapolate", Value::Bool(extrapolate)),
            ],
        );
        assert_eq!(
            out::<bool>(&o, "valid"),
            out::<Option<Length>>(&o, "value").is_some()
        );
        out::<LengthResult>(&o, "measurement")
    };
    let point = || Type::from(TypeId::from_static("std.point2d"));
    assert_eq!(
        status(Value::none(point()), false).status,
        ResultStatus::Unavailable
    );
    let far = || some(At::new([5.0, 5.0], "image").to_value());
    assert_eq!(status(far(), false).status, ResultStatus::Outside);
    assert!(status(far(), true).extrapolated);
    // A position of another frame is a mistake in the workflow.
    let e = code(
        &r,
        "calib.measure.distance",
        &[
            ("mapping", c.clone()),
            ("from", some(At::new([300.0, 300.0], "part").to_value())),
            ("to", s1.point([34.0, 45.0])),
        ],
    );
    assert_eq!(e, "frame-mismatch");
}

#[test]
fn regions_have_physical_areas() {
    let r = registry();
    let s1 = scene(&r);
    let m = s1.calibration.mapping().unwrap().into_mapping();
    // Two physical rectangles, 10 × 8 mm and 20 × 1 mm, as labels.
    let inside =
        |p: [f64; 2], r: [f64; 4]| p[0] >= r[0] && p[1] >= r[1] && p[0] < r[2] && p[1] < r[3];
    let mut data = Vec::new();
    for y in 0..640 {
        for x in 0..800 {
            let q = m.0.map([f64::from(x) + 0.5, f64::from(y) + 0.5]).unwrap();
            data.push(if inside(q, [10.0, 10.0, 20.0, 18.0]) {
                3
            } else if inside(q, [30.0, 30.0, 50.0, 31.0]) {
                5
            } else {
                0u8
            });
        }
    }
    let labels = Image::from_vec(800, 640, PixelFormat::Gray8, data).unwrap();
    let o = run(
        &r,
        "calib.measure.label_areas",
        &[
            ("mapping", s1.calibration.to_value()),
            ("labels", Value::Image(labels.clone())),
            ("sigma", some(Value::Float(0.5))),
        ],
    );
    let regions: Vec<ov_calib::nodes::RegionMeasurement> = out(&o, "regions");
    assert_eq!((regions[0].label, regions[1].label), (3, 5));
    let area = |a: &AreaResult| a.value.as_ref().unwrap().square_metres * 1e6;
    assert!((area(&regions[0].area) - 80.0).abs() < 0.5);
    assert!((area(&regions[1].area) - 20.0).abs() < 0.7);
    let c = regions[0].center.clone().unwrap();
    assert!((c.x - 15.0).hypot(c.y - 14.0) < 0.03);
    assert!((regions[0].width.as_ref().unwrap().metres().unwrap() * 1e3 - 10.0).abs() < 0.4);
    let perimeter = regions[0].perimeter.as_ref().unwrap().metres().unwrap() * 1e3;
    assert!(perimeter > 35.8 && perimeter < 39.0, "{perimeter}");
    assert!(regions[1].orientation.unwrap().0.abs() < 0.01);
    // Half a pixel on a thin region matters, and is said.
    let u = |a: &AreaResult| a.uncertainty.as_ref().unwrap().square_metres * 1e6 / area(a);
    assert!(u(&regions[1].area) > 3.0 * u(&regions[0].area));
    // An empty mask is nothing found, not zero.
    let empty = Image::from_vec(800, 640, PixelFormat::Gray8, vec![0; 800 * 640]).unwrap();
    let o = run(
        &r,
        "calib.measure.mask_area",
        &[
            ("mapping", s1.calibration.to_value()),
            ("mask", Value::Image(empty)),
        ],
    );
    assert!(out::<Option<Area>>(&o, "value").is_none());
    let o = run(
        &r,
        "calib.measure.mask_area",
        &[
            ("mapping", s1.calibration.to_value()),
            ("mask", Value::Image(labels)),
        ],
    );
    let total = out::<Option<Area>>(&o, "value").unwrap().square_metres * 1e6;
    assert!((total - 100.0).abs() < 1.0, "{total}");
}

#[test]
fn a_decision_uses_the_stated_uncertainty() {
    let r = registry();
    let s1 = scene(&r);
    let judge = |upper: f64| {
        let o = run(
            &r,
            "calib.measure.distance",
            &[
                ("mapping", s1.calibration.to_value()),
                ("from", s1.point([4.0, 5.0])),
                ("to", s1.point([34.0, 45.0])),
                ("sigma", some(Value::Float(0.3))),
            ],
        );
        let o = run(
            &r,
            "calib.conform.length",
            &[
                ("measurement", o["measurement"].clone()),
                ("nominal", some(Length::mm(50.0).to_value())),
                ("upper", some(Length::mm(upper).to_value())),
            ],
        );
        out::<Decision>(&o, "decision")
    };
    assert_eq!(judge(50.5).outcome, Outcome::Pass);
    assert_eq!(judge(50.01).outcome, Outcome::Indeterminate);
    assert_eq!(judge(49.5).outcome, Outcome::Fail);
    assert!(judge(50.01).uncertainty_used);
}

#[test]
fn a_camera_calibration_goes_to_space_and_back() {
    let r = registry();
    let s1 = scene(&r);
    let truth = Camera::pinhole([800, 640], 900.0, 905.0, 410.0, 315.0)
        .with_distortion(CameraModel::Brown, &[-0.18, 0.05, 0.001, -0.0005, 0.0]);
    let view = |name: &str, x: f64, y: f64, z: f64, tx: f64| {
        let o = run(
            &r,
            "calib.pose.make",
            &[
                ("turn_x", Angle(x).to_value()),
                ("turn_y", Angle(y).to_value()),
                ("turn_z", Angle(z).to_value()),
                ("centre", At::new([32.0, 24.0], "target").to_value()),
                ("x", Value::Float(tx)),
                ("z", Value::Float(135.0)),
            ],
        );
        let pose = o["pose"].clone();
        let o = run(
            &r,
            "calib.target.simulate",
            &[
                ("target", s1.target.to_value()),
                ("camera", truth.to_value()),
                ("pose", pose.clone()),
            ],
        );
        let o = run(
            &r,
            "calib.target.detect",
            &[
                ("image", o["image"].clone()),
                ("target", s1.target.to_value()),
                ("view", s(name)),
            ],
        );
        assert_eq!(out::<String>(&o, "status"), "ok", "{name}");
        (out::<Observation>(&o, "observation"), pose)
    };
    let views: Vec<(Observation, Value)> = [
        (0.0, 0.0, 0.0, 0.0),
        (0.5, 0.0, 0.1, 4.0),
        (-0.5, 0.1, 0.0, -4.0),
        (0.0, 0.5, -0.2, 5.0),
        (0.1, -0.5, 0.2, -5.0),
        (0.35, 0.35, 0.8, 0.0),
        (-0.35, 0.35, 1.5, 2.0),
    ]
    .iter()
    .enumerate()
    .map(|(i, v)| view(&format!("v{i}"), v.0, v.1, v.2, v.3))
    .collect();
    let seen: Vec<Observation> = views.iter().map(|v| v.0.clone()).collect();
    let o = run(&r, "calib.camera.estimate", &[("views", seen.to_value())]);
    let c: Camera = out(&o, "camera");
    assert!((c.fx - 900.0).abs() < 2.0, "{c:?}");
    assert!((c.distortion[0] + 0.18).abs() < 0.01, "{c:?}");
    let camera = o["calibration"].clone();
    // Other views judge the camera, each with its own pose.
    let (other, _) = view("check", 0.3, -0.3, 0.4, 2.0);
    let v = run(
        &r,
        "calib.calibration.validate",
        &[
            ("calibration", camera.clone()),
            ("views", vec![other.clone()].to_value()),
        ],
    );
    assert!(out::<f64>(&v, "rms") < 0.08, "{}", out::<f64>(&v, "rms"));
    let mut wrong = Calibration::from_value(&camera).unwrap();
    wrong.camera.as_mut().unwrap().distortion[0] = 0.0;
    let v = run(
        &r,
        "calib.calibration.validate",
        &[
            ("calibration", wrong.sealed().to_value()),
            ("views", vec![other].to_value()),
        ],
    );
    assert!(out::<f64>(&v, "rms") > 0.5, "{}", out::<f64>(&v, "rms"));
    assert!(!out::<bool>(&v, "accepted"));
    assert_eq!(out::<Calibration>(&v, "calibration").status, Status::Fitted);
    // It has no plane: there are no millimetres.
    assert_eq!(
        r.conversion(&Calibration::TYPE, &ov_core::MAPPING)
            .unwrap()
            .apply(&camera)
            .unwrap_err()
            .code
            .as_deref(),
        Some("no-measurement-plane")
    );
    // Pose, ray and plane agree with the truth.
    let o = run(
        &r,
        "calib.pose.estimate",
        &[("view", seen[1].to_value()), ("camera", camera.clone())],
    );
    let pose = o["pose"].clone();
    let true_pose = Pose3d::from_value(&views[1].1).unwrap();
    let t = Pose3d::from_value(&pose).unwrap().t() - true_pose.t();
    assert!(t.norm() < 0.3, "{t}");
    let p = truth.project(true_pose.apply([20.0, 12.0, 0.0])).unwrap();
    let o = run(
        &r,
        "calib.ray.from_image",
        &[
            ("camera", camera.clone()),
            ("position", At::new(p, "image").to_value()),
        ],
    );
    let o = run(
        &r,
        "calib.ray.meet_plane",
        &[("ray", o["ray"].clone()), ("pose", pose.clone())],
    );
    let q: At = out(&o, "on_plane");
    assert!((q.x - 20.0).hypot(q.y - 12.0) < 0.03, "{q:?}");
    let o = run(
        &r,
        "calib.camera.project",
        &[
            ("camera", camera.clone()),
            ("pose", pose),
            (
                "points",
                Points::new("target", vec![[20.0, 12.0]]).to_value(),
            ),
        ],
    );
    let back: Points = out(&o, "points");
    assert!((back.xy[0][0] - p[0]).hypot(back.xy[0][1] - p[1]) < 0.1);
    // A plane behind the camera is not met.
    let behind = Pose3d::new(
        "plane",
        "camera",
        &ov_calib::camera::Matrix3::identity(),
        &ov_calib::camera::Vector3::new(0.0, 0.0, -50.0),
        Length::mm(1.0),
    );
    let o = run(
        &r,
        "calib.ray.from_image",
        &[
            ("camera", camera.clone()),
            ("position", At::new(p, "image").to_value()),
        ],
    );
    assert_eq!(
        code(
            &r,
            "calib.ray.meet_plane",
            &[("ray", o["ray"].clone()), ("pose", behind.to_value())]
        ),
        "target-behind-camera"
    );
    // Undistorted: straight lines, and the stated camera.
    let o = run(
        &r,
        "calib.view.undistorted",
        &[
            ("calibration", camera.clone()),
            ("keep", enumeration(&r, "calib.keep", "valid")),
        ],
    );
    let ideal: Camera = out(&o, "camera");
    let image = run(
        &r,
        "calib.target.simulate",
        &[
            ("target", s1.target.to_value()),
            ("camera", truth.to_value()),
            ("pose", views[0].1.clone()),
        ],
    );
    let w = run(
        &r,
        "std.image.warp",
        &[
            ("image", image["image"].clone()),
            ("mapping", o["mapping"].clone()),
            ("origin_x", o["origin_x"].clone()),
            ("origin_y", o["origin_y"].clone()),
            ("step", o["step"].clone()),
            ("width", o["width"].clone()),
            ("height", o["height"].clone()),
        ],
    );
    let Value::Image(mask) = &w["mask"] else {
        panic!()
    };
    let empty = mask.data().iter().filter(|v| **v == 0).count();
    assert!(empty < 10, "{empty} empty pixels in a valid view");
    let o2 = run(
        &r,
        "calib.target.detect",
        &[
            ("image", w["image"].clone()),
            ("target", s1.target.to_value()),
        ],
    );
    let found: Observation = out(&o2, "observation");
    let flat = Pose3d::from_value(&views[0].1).unwrap();
    for (i, id) in found.ids.iter().enumerate() {
        let on_target = s1.target.position(*id).unwrap();
        let want = ideal
            .project(flat.apply([on_target[0], on_target[1], 0.0]))
            .unwrap();
        // The ideal camera's pixels start at the view's origin.
        let (ox, oy): (f64, f64) = (out(&o, "origin_x"), out(&o, "origin_y"));
        let got = found.image_points.xy[i];
        assert!(
            (got[0] - ox - want[0]).hypot(got[1] - oy - want[1]) < 0.35,
            "{id}: {got:?} {want:?}"
        );
    }
}

#[test]
fn a_rectified_image_shows_the_plane_at_its_scale() {
    let r = registry();
    let s1 = scene(&r);
    let image = run(
        &r,
        "calib.target.simulate",
        &[
            ("target", s1.target.to_value()),
            ("camera", s1.camera.to_value()),
            ("pose", s1.pose.to_value()),
        ],
    );
    let v = run(
        &r,
        "calib.view.plane",
        &[
            ("calibration", s1.calibration.to_value()),
            ("pixel_size", some(Length::new(100.0, "um").to_value())),
        ],
    );
    let w = run(
        &r,
        "std.image.warp",
        &[
            ("image", image["image"].clone()),
            ("mapping", v["mapping"].clone()),
            ("origin_x", v["origin_x"].clone()),
            ("origin_y", v["origin_y"].clone()),
            ("step", v["step"].clone()),
            ("width", v["width"].clone()),
            ("height", v["height"].clone()),
        ],
    );
    let Value::Image(flat) = &w["image"] else {
        panic!()
    };
    assert_eq!(flat.frame(), "plane");
    let o = run(
        &r,
        "calib.target.detect",
        &[
            ("image", w["image"].clone()),
            ("target", s1.target.to_value()),
        ],
    );
    let seen: Observation = out(&o, "observation");
    assert!(seen.detected, "{}", seen.status);
    for (i, id) in seen.ids.iter().enumerate() {
        let (a, b) = (seen.image_points.xy[i], s1.target.position(*id).unwrap());
        assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 0.03, "{id} {a:?} {b:?}");
    }
    // Ordinary measurement nodes give lengths in this frame.
    let o = run(
        &r,
        "calib.plane_units",
        &[("calibration", s1.calibration.to_value())],
    );
    let o = run(
        &r,
        "std.measure.distance",
        &[
            ("a", At::new([1.0, 1.0], "plane").to_value()),
            ("b", At::new([4.0, 5.0], "plane").to_value()),
            ("calibration", o["units"].clone()),
        ],
    );
    let l = Length::from_value(o.values().next().unwrap()).unwrap();
    assert!((l.metres().unwrap() - 0.005).abs() < 1e-12);
}

#[test]
fn files_are_read_back_whole_and_refused_when_changed() {
    let r = registry();
    let s1 = scene(&r);
    let dir = std::env::temp_dir().join(format!("ov-calib-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let write = |v: &Value, ty: TypeId, stem: &str| {
        let f = r.resource_format(&ty).unwrap();
        let files = f.codec.encode(v, stem).unwrap();
        let path = dir.join(&files[0].name);
        std::fs::write(&path, &files[0].bytes).unwrap();
        path
    };
    let t = write(&s1.target.to_value(), Target::TYPE, "board");
    let o = run(
        &r,
        "calib.target.load",
        &[("path", s(&t.to_string_lossy()))],
    );
    assert_eq!(out::<Target>(&o, "target"), s1.target);

    let set = ObservationSet {
        name: "views".into(),
        target: s1.target.clone(),
        fitting: vec![],
        validation: vec![],
        detection: ov_calib::observation::Recipe::none(),
        checking: ov_calib::observation::Recipe::none(),
        estimation: ov_calib::observation::Recipe::none(),
        setup: ov_calib::calibration::Setup::unknown(),
        notes: String::new(),
    };
    write(&set.to_value(), ObservationSet::TYPE, "views");

    let c = write(&s1.calibration.to_value(), Calibration::TYPE, "plane");
    let path = || s(&c.to_string_lossy());
    let sum = s1.calibration.checksum.clone();
    let o = run(
        &r,
        "calib.calibration.load",
        &[("path", path()), ("checksum", s(&sum)), ("version", s("1"))],
    );
    assert_eq!(out::<Calibration>(&o, "calibration"), s1.calibration);
    assert_eq!(
        code(
            &r,
            "calib.calibration.load",
            &[("path", path()), ("version", s("2"))]
        ),
        "resource-pin-mismatch"
    );
    let f = r.resource_format(&Calibration::TYPE).unwrap();
    let summary = f.codec.summarize(&s1.calibration.to_value());
    assert_eq!(summary.checksum.as_deref(), Some(sum.as_str()));
    assert_eq!(summary.details["status"], "fitted");

    // Withdrawn: the same version and checksum, and it stops the workflow.
    let o = run(
        &r,
        "calib.calibration.set_status",
        &[
            ("calibration", s1.calibration.to_value()),
            ("status", enumeration(&r, "calib.status", "invalidated")),
            ("note", s("the camera was moved")),
        ],
    );
    let gone: Calibration = out(&o, "calibration");
    assert_eq!((gone.status, &gone.checksum), (Status::Invalidated, &sum));
    write(&gone.to_value(), Calibration::TYPE, "plane");
    assert_eq!(
        code(
            &r,
            "calib.calibration.load",
            &[("path", path()), ("checksum", s(&sum))]
        ),
        "calibration-invalidated"
    );
    // Edited by hand.
    let text = std::fs::read_to_string(&c).unwrap();
    std::fs::write(
        &c,
        text.replacen("\"image_width\": 800", "\"image_width\": 801", 1),
    )
    .unwrap();
    assert_eq!(
        read_resource(f, &c).unwrap_err().code,
        "calibration-changed"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn what_is_drawn_lies_in_the_image() {
    let r = registry();
    let s1 = scene(&r);
    let o = run(
        &r,
        "calib.measure.distance",
        &[
            ("mapping", s1.calibration.to_value()),
            ("from", s1.point([4.0, 5.0])),
            ("to", s1.point([34.0, 45.0])),
            ("sigma", some(Value::Float(0.1))),
        ],
    );
    let drawn = r.overlays_of(&o["measurement"]).unwrap();
    assert_eq!(drawn[0].frame, "image");
    assert_eq!(drawn[0].shapes.len(), 2);
    let plot = r.plot_of(&o["measurement"], 0).unwrap();
    assert_eq!(plot.series.len(), 2);
    let grid = &r.overlays_of(&s1.calibration.to_value()).unwrap()[0];
    assert!(grid.shapes.len() > 10);
}

#[test]
fn views_are_edited_without_losing_what_was_seen() {
    let r = registry();
    let o = run(
        &r,
        "calib.target.points",
        &[
            ("id", s("plate")),
            (
                "points",
                Points::new(
                    "target",
                    vec![
                        [0.0, 0.0],
                        [50.0, 0.0],
                        [50.0, 30.0],
                        [0.0, 30.0],
                        [20.0, 10.0],
                    ],
                )
                .to_value(),
            ),
        ],
    );
    let target = o["target"].clone();
    let h = |p: [f64; 2]| [100.0 + 8.0 * p[0], 80.0 + 8.0 * p[1]];
    let t = Target::from_value(&target).unwrap();
    assert_eq!(t.kind, TargetKind::Points);
    let mut seen: Vec<[f64; 2]> = t.points.xy.iter().map(|p| h(*p)).collect();
    seen[2][0] += 30.0;
    let o = run(
        &r,
        "calib.observation.from_points",
        &[
            ("target", target),
            ("points", Points::new("image", seen).to_value()),
            ("image_width", Value::Int(640)),
            ("image_height", Value::Int(480)),
            ("view", s("by hand")),
        ],
    );
    let o = run(
        &r,
        "calib.observation.correct",
        &[
            ("observation", o["observation"].clone()),
            ("feature", Value::Int(2)),
            ("position", At::new(h([50.0, 30.0]), "image").to_value()),
            ("reason", s("the edge of a screw")),
        ],
    );
    let o = run(
        &r,
        "calib.observation.select",
        &[
            ("observation", o["observation"].clone()),
            ("exclude", vec![4i64].to_value()),
            ("reason", s("damaged")),
        ],
    );
    let v: Observation = out(&o, "observation");
    assert_eq!((v.used().len(), v.ids.len()), (4, 5));
    assert!((v.original_points.xy[0][0] - h([50.0, 30.0])[0] - 30.0).abs() < 1e-9);
    assert!(v.reason.contains("screw") && v.reason.contains("damaged"));
    let o = run(
        &r,
        "calib.planar.estimate",
        &[
            ("views", vec![v].to_value()),
            ("model", enumeration(&r, "calib.planar_model", "similarity")),
        ],
    );
    assert!(out::<f64>(&o, "rms") < 1e-9);
    let o = run(
        &r,
        "calib.fixture.on_plane",
        &[
            ("mapping", o["calibration"].clone()),
            (
                "pose",
                some(structure(
                    "std.transform2d",
                    vec![
                        ("from", s("part")),
                        ("to", s("image")),
                        ("x", Value::Float(180.0)),
                        ("y", Value::Float(160.0)),
                        ("angle", Angle(0.3).to_value()),
                        ("scale", Value::Float(1.0)),
                    ],
                )),
            ),
        ],
    );
    let v = o["pose"].as_optional().unwrap().value().unwrap().clone();
    let Some(Value::Float(x)) = v.as_struct().unwrap().field("x").cloned() else {
        panic!()
    };
    assert!((x - 10.0).abs() < 1e-9);
}
