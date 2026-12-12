//! Form, direction, place and spacing on the plane, and the plane at the
//! height of a part, against shapes whose deviations are known by
//! construction.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::Path;

use ov_calib::CalibrationExtension;
use ov_calib::calibration::{Calibration, Status};
use ov_calib::camera::{Camera, CameraModel, Pose3d, Vector3, rotation};
use ov_calib::measure::{LengthResult, Measured, ResultStatus, expected_range};
use ov_calib::observation::Observation;
use ov_calib::record::{Angle, At, Length, Part, Points};
use ov_calib::solve::Random;
use ov_core::{
    CancellationToken, ExecContext, FieldId, NodeError, NodeTypeId, PortId, Registry, TypeId, Value,
};
use ov_std::StdExtension;

type Outputs = BTreeMap<String, Value>;

fn run(
    r: &Registry,
    id: &'static str,
    given: &[(&'static str, Value)],
) -> Result<Outputs, NodeError> {
    let node = r.node(&NodeTypeId::from_static(id)).unwrap();
    let d = &node.definition;
    let inputs: Vec<(PortId, Value)> = d
        .inputs
        .iter()
        .map(|i| {
            let v = match given.iter().find(|(n, _)| *n == i.id.as_str()) {
                Some((_, v)) => r.coerce(v.clone(), &i.ty).unwrap(),
                None => r
                    .value_from_literal(
                        i.default
                            .as_ref()
                            .unwrap_or_else(|| panic!("{id}: {}", i.id)),
                        &i.ty,
                    )
                    .unwrap(),
            };
            (i.id.clone(), v)
        })
        .collect();
    let mut out = Vec::new();
    let cancel = CancellationToken::new();
    let mut ctx = ExecContext::new(&inputs, &mut out, &cancel, Path::new("."));
    node.factory.create().unwrap().execute(&mut ctx)?;
    for (k, v) in &out {
        let o = d.outputs.iter().find(|o| o.id == *k).unwrap();
        assert_eq!(v.value_type(), o.ty, "{id}.{k}");
        r.check_invariants(v).unwrap();
    }
    assert_eq!(out.len(), d.outputs.len(), "{id} sets every output");
    Ok(out
        .into_iter()
        .map(|(k, v)| (k.as_str().to_owned(), v))
        .collect())
}

fn get<T: Part>(o: &Outputs, name: &str) -> T {
    T::from_value(&o[name]).unwrap()
}
fn mm(o: &Outputs, name: &str) -> f64 {
    get::<Option<Length>>(o, name).unwrap().si() * 1000.0
}
fn result(o: &Outputs, name: &str) -> f64 {
    get::<LengthResult>(o, name).value.unwrap().si() * 1000.0
}

/// A camera that sees a plane at an angle through a distorting lens, and
/// the calibration estimated from what it sees of a board there.
struct Station {
    registry: Registry,
    camera: Camera,
    pose: Pose3d,
    calibration: Calibration,
}

impl Station {
    fn new(noise: f64) -> Self {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&StdExtension).unwrap();
        registry.load(&CalibrationExtension).unwrap();
        let camera = Camera::pinhole([1280, 960], 1500.0, 1500.0, 650.0, 470.0)
            .with_distortion(CameraModel::Brown, &[-0.1, 0.03, 0.0, 0.0, 0.0]);
        let pose = Pose3d::new(
            "plane",
            "camera",
            &rotation([0.4, -0.15, 0.1]),
            &Vector3::new(-45.0, -32.0, 250.0),
            Length::mm(1.0),
        );
        let target = run(
            &registry,
            "calib.target.grid",
            &[
                ("id", Value::from("board")),
                ("columns", Value::Int(12)),
                ("rows", Value::Int(9)),
                ("spacing", Length::mm(8.0).to_value()),
            ],
        )
        .unwrap()["target"]
            .clone();
        // The board in a pose, as positions with noise.
        let mut random = Random::new(3);
        let mut view = |pose: &Pose3d, name: String| -> Observation {
            let seen = (0..108).map(|i| {
                let p = [f64::from(i % 12) * 8.0, f64::from(i / 12) * 8.0, 0.0];
                let q = camera.project(pose.apply(p)).unwrap();
                [0, 1].map(|k| q[k] + noise * random.normal())
            });
            let o = run(
                &registry,
                "calib.observation.from_points",
                &[
                    ("target", target.clone()),
                    ("points", Points::new("image", seen.collect()).to_value()),
                    ("image_width", Value::Int(1280)),
                    ("image_height", Value::Int(960)),
                    ("view", Value::from(name.as_str())),
                    ("sigma", Value::some(Value::Float(0.02))),
                ],
            );
            get(&o.unwrap(), "observation")
        };
        let views: Vec<Observation> = (0..12)
            .map(|k| {
                let a = f64::from(k) * 1.1;
                let p = Pose3d::new(
                    "target",
                    "camera",
                    &rotation([0.45 * a.cos(), 0.45 * a.sin(), 0.1 * a]),
                    &Vector3::new(-44.0 + 25.0 * a.sin(), -32.0 + 15.0 * a.cos(), 240.0),
                    Length::mm(1.0),
                );
                view(&p, format!("v{k}"))
            })
            .collect();
        let plane = view(&pose, "plane".into());
        let lens = run(
            &registry,
            "calib.camera.estimate",
            &[("views", views.to_value())],
        )
        .unwrap()["calibration"]
            .clone();
        let o = run(
            &registry,
            "calib.planar.estimate",
            &[
                ("views", vec![plane].to_value()),
                ("camera", Value::some(lens)),
            ],
        )
        .unwrap();
        let calibration: Calibration = get(&o, "calibration");
        Self {
            registry,
            camera,
            pose,
            calibration,
        }
    }

    /// Where the camera sees positions `height` above the plane.
    fn seen(&self, p: &[[f64; 2]], height: f64) -> Value {
        assert!(self.pose.r()[(2, 2)] > 0.0, "z leads away from the camera");
        let p = p.iter().map(|p| {
            self.camera
                .project(self.pose.apply([p[0], p[1], -height]))
                .unwrap()
        });
        Points::new("image", p.collect()).to_value()
    }

    fn measure(&self, id: &'static str, given: &[(&'static str, Value)]) -> Outputs {
        let mut all = vec![("mapping", self.calibration.to_value())];
        all.extend_from_slice(given);
        run(&self.registry, id, &all).unwrap_or_else(|e| panic!("{id}: {e}"))
    }

    /// A line fitted in the image to a straight edge the lens has bent, and
    /// the length of that edge there.
    fn fitted(&self, a: [f64; 2], b: [f64; 2]) -> (Value, f64) {
        let p: Vec<[f64; 2]> = (0..41)
            .map(|i| [0, 1].map(|k| a[k] + (b[k] - a[k]) * f64::from(i) / 40.0))
            .collect();
        let seen = self.seen(&p, 0.0);
        let xy = Points::from_value(&seen).unwrap().xy;
        let length = (xy[40][0] - xy[0][0]).hypot(xy[40][1] - xy[0][1]);
        let o = run(&self.registry, "std.fit.line", &[("points", seen)]).unwrap();
        (o["line"].clone(), length)
    }

    /// The image of a line, short so that the lens does not bend it.
    fn line(&self, a: [f64; 2], b: [f64; 2]) -> Value {
        let p = Points::from_value(&self.seen(&[a, b], 0.0)).unwrap().xy;
        let st = |ty, f: Vec<(&'static str, Value)>| {
            Value::structure(
                TypeId::from_static(ty),
                f.into_iter()
                    .map(|(k, v)| (FieldId::from_static(k), v))
                    .collect(),
            )
        };
        let middle = [0, 1].map(|k| 0.5 * (p[0][k] + p[1][k]));
        Value::some(st(
            "std.line2d",
            vec![
                ("origin", At::new(middle, "image").to_value()),
                (
                    "direction",
                    st(
                        "std.vector2d",
                        vec![
                            ("x", Value::Float(p[1][0] - p[0][0])),
                            ("y", Value::Float(p[1][1] - p[0][1])),
                            ("frame", Value::from("image")),
                        ],
                    ),
                ),
            ],
        ))
    }
}

/// 72 positions around (44, 32) on a lobed hole of 12 mm radius.
fn hole(lobes: f64, amplitude: f64) -> Vec<[f64; 2]> {
    (0..72)
        .map(|i| {
            let a = f64::from(i) * 5f64.to_radians();
            let r = 12.0 + amplitude * (lobes * a).cos();
            [44.0 + r * a.cos(), 32.0 + r * a.sin()]
        })
        .collect()
}

#[test]
fn form_deviations_are_those_of_the_part() {
    let s = Station::new(0.0);
    let round =
        |p: &[[f64; 2]]| s.measure("calib.measure.roundness", &[("points", s.seen(p, 0.0))]);
    assert!(
        mm(&round(&hole(3.0, 0.0)), "value") < 1e-4,
        "round, seen as an ellipse"
    );
    // Three lobes of ±50 µm.
    assert!((mm(&round(&hole(3.0, 0.05)), "value") - 0.1).abs() < 5e-4);

    let edge = |bow: f64| -> Vec<[f64; 2]> {
        (0..41)
            .map(|i| {
                let t = f64::from(i) / 40.0;
                [10.0 + 60.0 * t, 20.0 + 5.0 * t + bow * 4.0 * t * (1.0 - t)]
            })
            .collect()
    };
    let straight =
        |p: &[[f64; 2]]| s.measure("calib.measure.straightness", &[("points", s.seen(p, 0.0))]);
    assert!(
        mm(&straight(&edge(0.0)), "value") < 1e-4,
        "the lens bends it, not the part"
    );
    let slope = (5.0f64 / 60.0).atan();
    let o = straight(&edge(0.2));
    assert!(
        (mm(&o, "value") - 0.2 * slope.cos()).abs() < 1e-3,
        "{}",
        mm(&o, "value")
    );

    // An edge 0.3 mm out of parallel over 50 mm, and the same out of square.
    let datum = s.line([40.0, 10.0], [46.0, 10.0]);
    let row = |q: &dyn Fn(f64) -> [f64; 2]| -> Value {
        s.seen(
            &(0..26).map(|i| q(f64::from(i) / 25.0)).collect::<Vec<_>>(),
            0.0,
        )
    };
    let o = s.measure(
        "calib.measure.parallelism",
        &[
            ("points", row(&|t| [15.0 + 50.0 * t, 50.0 + 0.3 * t])),
            ("datum", datum.clone()),
        ],
    );
    assert!((mm(&o, "value") - 0.3).abs() < 5e-3, "{}", mm(&o, "value"));
    let o = s.measure(
        "calib.measure.perpendicularity",
        &[
            ("points", row(&|t| [30.0 + 0.3 * t, 12.0 + 50.0 * t])),
            ("datum", datum.clone()),
        ],
    );
    assert!((mm(&o, "value") - 0.3).abs() < 5e-3, "{}", mm(&o, "value"));

    let o = s.measure(
        "calib.measure.parallelism",
        &[
            ("points", datum_points(&s)),
            (
                "datum",
                Value::none(TypeId::from_static("std.line2d").into()),
            ),
        ],
    );
    let m: LengthResult = get(&o, "measurement");
    assert_eq!(m.status, ResultStatus::Unavailable);
    assert!(m.reason.contains("the datum"));
    // Three positions are on a circle whatever the part is like.
    let m: LengthResult = get(&round(&hole(3.0, 0.05)[..3]), "measurement");
    assert_eq!(m.status, ResultStatus::Invalid);
}

fn datum_points(s: &Station) -> Value {
    s.seen(&[[20.0, 20.0], [30.0, 20.0]], 0.0)
}

#[test]
fn edges_the_lens_bends_are_measured_where_they_are() {
    let s = Station::new(0.0);
    // The long edges of a plate of 60 × 40 mm.
    let (front, length) = s.fitted([14.0, 12.0], [74.0, 12.0]);
    let (back, _) = s.fitted([14.0, 52.0], [74.0, 52.0]);
    let width = |span: f64| {
        let o = s.measure(
            "calib.measure.width",
            &[
                ("first", front.clone()),
                ("second", back.clone()),
                ("span", Value::Float(span)),
            ],
        );
        mm(&o, "value")
    };
    let off = (width(length) - 40.0).abs();
    assert!(off < 0.003, "{off}");
    // The ends of the fitted lines are beside the edges: what was measured
    // there before is ten times further off.
    assert!((width(length * 3f64.sqrt()) - 40.0).abs() > 10.0 * off.max(0.002));
    let (side, length) = s.fitted([14.0, 12.0], [14.0, 52.0]);
    let o = s.measure(
        "calib.measure.angle",
        &[
            ("first", front),
            ("second", side),
            ("span", Value::Float(length)),
        ],
    );
    let v = get::<Option<Angle>>(&o, "value").unwrap().0.to_degrees();
    assert!((v - 90.0).abs() < 0.02, "{v}");
}

#[test]
fn noise_alone_looks_like_a_form_error_and_is_named() {
    let s = Station::new(0.0);
    let sigma = 0.1;
    let mut random = Random::new(7);
    let (mut sum, mut stated) = (0.0, 0.0);
    for _ in 0..40 {
        let mut p = Points::from_value(&s.seen(&hole(3.0, 0.0), 0.0)).unwrap();
        for v in p.xy.as_flattened_mut() {
            *v += sigma * random.normal();
        }
        let o = s.measure(
            "calib.measure.roundness",
            &[
                ("points", p.to_value()),
                ("sigma", Value::some(Value::Float(sigma))),
            ],
        );
        sum += mm(&o, "value") / 40.0;
        stated = mm(&o, "from_noise");
    }
    // About 4.8 deviations for 72 positions: none of it is the part's.
    assert!(
        (expected_range(72) - 4.8).abs() < 0.15,
        "{}",
        expected_range(72)
    );
    assert!((sum / stated - 1.0).abs() < 0.12, "{sum} {stated}");
}

#[test]
fn a_hole_is_compared_with_where_the_drawing_puts_it() {
    let s = Station::new(0.0);
    let edge = s.seen(&hole(3.0, 0.0), 0.0);
    let o = s.measure(
        "calib.measure.position",
        &[
            ("edge", edge.clone()),
            ("nominal", At::new([43.97, 32.04], "plane").to_value()),
            ("sigma", Value::some(Value::Float(0.05))),
        ],
    );
    assert!((mm(&o, "value") - 0.05).abs() < 2e-4);
    assert!((result(&o, "offset_x") - 0.03).abs() < 2e-4);
    assert!((result(&o, "offset_y") + 0.04).abs() < 2e-4);
    assert!(mm(&o, "uncertainty") > 0.0);

    // The same on a part turned by 30° with its origin at (40, 25).
    let (sin, cos) = 30f64.to_radians().sin_cos();
    let pose = |from: &str| {
        Value::some(Value::structure(
            TypeId::from_static("std.transform2d"),
            [
                ("from", Value::from(from)),
                ("to", Value::from("plane")),
                ("x", Value::Float(40.0)),
                ("y", Value::Float(25.0)),
                ("angle", Angle(30f64.to_radians()).to_value()),
                ("scale", Value::Float(1.0)),
            ]
            .map(|(k, v)| (FieldId::from_static(k), v))
            .into(),
        ))
    };
    let d = [4.0, 7.0];
    let nominal = [cos * d[0] + sin * d[1] - 0.1, cos * d[1] - sin * d[0]];
    let nominal = At::new(nominal, "part").to_value();
    let o = s.measure(
        "calib.measure.position",
        &[
            ("edge", edge.clone()),
            ("nominal", nominal.clone()),
            ("pose", pose("part")),
        ],
    );
    assert!((result(&o, "offset_x") - 0.1).abs() < 2e-4);
    assert!(result(&o, "offset_y").abs() < 2e-4);
    let m: LengthResult = get(&o, "measurement");
    assert!(m.not_evaluated.iter().any(|t| t.contains("pose")));

    // Part not found, feature not found, pose of another part.
    let o = s.measure(
        "calib.measure.position",
        &[("edge", edge.clone()), ("nominal", nominal.clone())],
    );
    assert_eq!(
        get::<LengthResult>(&o, "offset_x").status,
        ResultStatus::Unavailable
    );
    assert!(
        get::<LengthResult>(&o, "measurement")
            .reason
            .contains("the part")
    );
    let o = s.measure(
        "calib.measure.position",
        &[("nominal", nominal.clone()), ("pose", pose("part"))],
    );
    assert!(
        get::<LengthResult>(&o, "measurement")
            .reason
            .contains("the feature")
    );
    let e = run(
        &s.registry,
        "calib.measure.position",
        &[
            ("mapping", s.calibration.to_value()),
            ("edge", edge),
            ("nominal", nominal),
            ("pose", pose("other")),
        ],
    );
    assert_eq!(e.unwrap_err().code.as_deref(), Some("frame-mismatch"));
}

#[test]
fn a_missed_hole_is_no_double_pitch() {
    let s = Station::new(0.0);
    let mut row: Vec<[f64; 2]> = (0..6).map(|i| [10.0 + 12.0 * f64::from(i), 30.0]).collect();
    row[3][0] += 0.2;
    let of = |p: &[[f64; 2]], closed: bool| {
        s.measure(
            "calib.measure.spacing",
            &[
                ("points", s.seen(p, 0.0)),
                ("expected", Value::Int(6)),
                ("closed", Value::Bool(closed)),
            ],
        )
    };
    let o = of(&row, false);
    assert_eq!(get::<Vec<LengthResult>>(&o, "measurements").len(), 5);
    assert!((mm(&o, "largest") - 12.2).abs() < 1e-3);
    assert!((mm(&o, "smallest") - 11.8).abs() < 1e-3);
    assert!((mm(&o, "mean") - 12.0).abs() < 1e-3);
    assert!((mm(&of(&row, true), "largest") - 60.0).abs() < 1e-3);
    row.remove(2);
    let o = of(&row, false);
    assert!(!get::<bool>(&o, "valid") && get::<Option<Length>>(&o, "largest").is_none());
    assert!(get::<String>(&o, "reason").contains("5 positions were found, 6"));
    row.insert(2, [-100.0, 30.0]);
    let o = of(&row, false);
    assert!(get::<String>(&o, "reason").starts_with("outside-calibration"));
}

#[test]
fn a_thick_part_is_measured_on_its_top() {
    let s = Station::new(0.02);
    let top = 6.0;
    let hole = s.seen(&hole(3.0, 0.0), top);
    let of = |c: &Calibration| {
        let o = run(
            &s.registry,
            "calib.measure.circle",
            &[
                ("mapping", c.to_value()),
                ("points", hole.clone()),
                ("sigma", Value::some(Value::Float(0.05))),
            ],
        )
        .unwrap();
        (mm(&o, "value"), mm(&o, "uncertainty"))
    };
    // On the table's plane the hole of 24 mm is 0.6 mm too large, and the
    // stated uncertainty knows nothing of it.
    let (wrong, u) = of(&s.calibration);
    assert!(wrong > 24.4 && u < 0.02, "{wrong} {u}");
    let raise = |u: f64| {
        run(
            &s.registry,
            "calib.calibration.at_height",
            &[
                ("calibration", s.calibration.to_value()),
                ("height", Length::mm(top).to_value()),
                ("uncertainty", Length::mm(u).to_value()),
            ],
        )
        .map(|o| get::<Calibration>(&o, "calibration"))
    };
    let exact = raise(0.0).unwrap();
    let (right, small) = of(&exact);
    assert!((right - 24.0).abs() < 1e-3, "{right}");
    let rough = raise(0.5).unwrap();
    let (same, large) = of(&rough);
    assert!((same - right).abs() < 1e-9);
    // 0.5 mm of some 270 mm: 0.2 % of 24 mm.
    assert!(
        (0.03..0.07).contains(&large) && small < 0.02,
        "{large} {small}"
    );
    assert_eq!(rough.id, format!("{}.up_6mm", s.calibration.id));
    assert_ne!(rough.checksum, s.calibration.checksum);
    assert!(rough.status == Status::Fitted && rough.validation.is_none());
}

#[test]
fn a_camera_that_moved_is_told_by_marks_that_did_not() {
    let s = Station::new(0.02);
    let frame = &s.calibration.frame;
    let corners = [[4.0, 4.0], [84.0, 4.0], [84.0, 60.0], [4.0, 60.0]];
    // What a camera in some pose sees of the marks, as positions found.
    let seen = |camera: &Camera, pose: &Pose3d| -> Vec<Option<At>> {
        let at = |p: [f64; 2]| camera.project(pose.apply([p[0], p[1], 0.0])).unwrap();
        corners
            .iter()
            .map(|p| Some(At::new(at(*p), frame)))
            .collect()
    };
    // The places, by this calibration on the day it was made.
    let mapping = s.calibration.mapping().unwrap();
    let places: Vec<At> = seen(&s.camera, &s.pose)
        .iter()
        .map(|m| {
            let p = ov_core::PlaneMapping::map(&mapping, m.as_ref().unwrap().xy()).unwrap();
            At::new(p, &s.calibration.plane)
        })
        .collect();
    let check = |marks: &[Option<At>], places: &[At]| {
        run(
            &s.registry,
            "calib.calibration.check_marks",
            &[
                ("calibration", s.calibration.to_value()),
                ("marks", marks.to_vec().to_value()),
                ("places", places.to_vec().to_value()),
                ("limit", Length::mm(0.05).to_value()),
            ],
        )
    };
    let state = |o: &Outputs| (get::<bool>(o, "unmoved"), get::<bool>(o, "moved"));
    let same = seen(&s.camera, &s.pose);
    let o = check(&same, &places).unwrap();
    assert_eq!(state(&o), (true, false));
    assert!(mm(&o, "largest") < 1e-9);
    assert_eq!(get::<String>(&o, "reason"), "");

    // The plane lies 0.3 mm further along its own x: seen as that shift.
    let mut pose = s.pose.clone();
    pose.translation = s.pose.apply([0.3, 0.0, 0.0]).to_vec();
    let o = check(&seen(&s.camera, &pose), &places).unwrap();
    assert_eq!(state(&o), (false, true));
    assert!((mm(&o, "shift_x") - 0.3).abs() < 0.003, "{o:?}");
    assert!(mm(&o, "shift_y").abs() < 0.003);
    assert!(get::<String>(&o, "reason").starts_with("calibration-moved"));

    // A lens turned to another focus shows everything 1 % larger.
    let mut lens = s.camera.clone();
    (lens.fx, lens.fy) = (lens.fx * 1.01, lens.fy * 1.01);
    let o = check(&seen(&lens, &s.pose), &places).unwrap();
    assert_eq!(state(&o), (false, true));
    let scale = get::<Option<f64>>(&o, "scale").unwrap();
    assert!((scale - 1.01).abs() < 0.002, "{scale}");
    assert!(get::<Option<Angle>>(&o, "turn").unwrap().0.abs() < 0.002);

    // A hidden mark: nothing is known. A hidden and a moved one: moved.
    let mut hidden = same.clone();
    hidden[2] = None;
    let o = check(&hidden, &places).unwrap();
    assert_eq!(state(&o), (false, false));
    assert_eq!(
        get::<String>(&o, "reason"),
        "feature-missing: mark 3 was not found"
    );
    let mut both = seen(&lens, &s.pose);
    both[2] = None;
    assert_eq!(state(&check(&both, &places).unwrap()), (false, true));
    let o = check(&[None, None, None, None], &places).unwrap();
    assert_eq!(state(&o), (false, false));
    assert_eq!(get::<Option<Length>>(&o, "largest"), None);

    for (marks, places, code) in [
        (&same[..3], places.clone(), "marks-mismatch"),
        (
            &same[..],
            vec![At::new([0.0, 0.0], "table"); 4],
            "frame-mismatch",
        ),
    ] {
        let e = check(marks, &places).unwrap_err();
        assert_eq!(e.code.as_deref(), Some(code), "{e:?}");
    }
}
