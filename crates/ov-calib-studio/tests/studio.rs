//! A calibration project from images to a measurement, without any screen.
//! The images are simulated: the truth is known, and nothing here says
//! anything about a real camera.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ov_calib::CalibrationExtension;
use ov_calib::camera::{Camera, CameraModel, Pose3d};
use ov_calib::record::{Angle, At, Part};
use ov_calib::target::Target;
use ov_calib_studio::{
    About, Correction, MeasureRequest, MeasureTool, MethodChoice, MethodKind, Progress, Runner,
    Source, Studio, StudioCommand, StudioView, Task, TransformDirection, compare, measure_on,
    methods, save_png, transform,
};
use ov_core::{CancellationToken, Image, Literal, PortId, Registry, Value};
use ov_engine::Overwrite;
use ov_std::StdExtension;

fn registry() -> Arc<Registry> {
    let mut r = Registry::with_core().unwrap();
    r.load(&StdExtension).unwrap();
    r.load(&CalibrationExtension).unwrap();
    Arc::new(r)
}

/// A folder of its own for one test.
fn folder(name: &str) -> PathBuf {
    let p = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("studio-{name}"));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn none() -> CancellationToken {
    CancellationToken::new()
}

fn run(r: &Arc<Registry>, node: &str, inputs: &[(&str, Value)]) -> BTreeMap<String, Value> {
    let inputs = inputs
        .iter()
        .map(|(k, v)| (PortId::new(k).unwrap(), Source::Value(v.clone())))
        .collect();
    Runner::new(r.clone(), Path::new("."))
        .run(node, &inputs, &none())
        .unwrap()
        .into_iter()
        .map(|(k, v)| (k.as_str().to_owned(), v))
        .collect()
}

fn board() -> MethodChoice {
    MethodChoice {
        node: "calib.target.grid".into(),
        inputs: [
            ("id", Literal::String("board-7".into())),
            ("columns", Literal::Int(9)),
            ("rows", Literal::Int(7)),
            (
                "spacing",
                serde_json::from_str(r#"{"value": 8.0, "unit": "mm"}"#).unwrap(),
            ),
        ]
        .map(|(k, v)| (k.to_owned(), v))
        .into(),
        files: BTreeMap::new(),
    }
}

/// The picture of a board turned by `turn` and moved by `x` millimetres.
fn picture(
    r: &Arc<Registry>,
    target: &Target,
    camera: &Camera,
    turn: [f64; 3],
    x: f64,
    z: f64,
    seed: i64,
) -> (Image, Pose3d) {
    let o = run(
        r,
        "calib.pose.make",
        &[
            ("turn_x", Angle(turn[0]).to_value()),
            ("turn_y", Angle(turn[1]).to_value()),
            ("turn_z", Angle(turn[2]).to_value()),
            ("centre", At::new([32.0, 24.0], "target").to_value()),
            ("x", Value::Float(x)),
            ("z", Value::Float(z)),
        ],
    );
    let pose = Pose3d::from_value(&o["pose"]).unwrap();
    let o = run(
        r,
        "calib.target.simulate",
        &[
            ("target", target.to_value()),
            ("camera", camera.to_value()),
            ("pose", pose.to_value()),
            ("noise", Value::Float(0.005)),
            ("seed", Value::Int(seed)),
        ],
    );
    let Value::Image(i) = &o["image"] else {
        panic!("no image")
    };
    (i.clone(), pose)
}

fn apply(s: &mut Studio, c: StudioCommand) -> StudioView {
    s.apply(&c, s.revision()).unwrap()
}

fn task(s: &mut Studio, t: Task) -> StudioView {
    let (v, problems) = s.run(t, &none()).unwrap();
    assert_eq!(problems, []);
    v
}

#[test]
fn methods_are_found_by_what_they_take_and_give() {
    let all = methods(&registry());
    let of = |k| {
        all.iter()
            .filter(|m| m.kind == k)
            .map(|m| m.node.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        of(MethodKind::Target),
        ["calib.target.grid", "calib.target.points"]
    );
    assert_eq!(of(MethodKind::Detector), ["calib.target.detect"]);
    assert_eq!(
        of(MethodKind::Estimator),
        ["calib.camera.estimate", "calib.planar.estimate"]
    );
    assert_eq!(of(MethodKind::Validator), ["calib.calibration.validate"]);
    // What the project supplies is no setting.
    let d = all.iter().find(|m| m.kind == MethodKind::Detector).unwrap();
    assert!(
        d.inputs
            .iter()
            .all(|i| !["image", "target", "view"].contains(&i.definition.id.as_str()))
    );
    let p = all
        .iter()
        .find(|m| m.node == "calib.planar.estimate")
        .unwrap();
    assert!(p.inputs.iter().any(|i| i.file.is_some()), "{p:?}");
}

#[test]
fn a_plane_is_calibrated_checked_saved_and_measured_on() {
    let r = registry();
    let dir = folder("plane");
    let mut s = Studio::new(r.clone());
    // Without a target there is nothing to look for.
    let e = s
        .run(
            Task::AddViews {
                images: vec![dir.join("a.png")],
                validation: false,
            },
            &none(),
        )
        .unwrap_err();
    assert_eq!(e.code, "no-target");
    let v = apply(&mut s, StudioCommand::MakeTarget { method: board() });
    assert_eq!(v.target.as_ref().unwrap().features, 63);
    let target = s.target().unwrap().clone();
    let camera = Camera::pinhole([800, 640], 1500.0, 1500.0, 400.0, 320.0);
    let (image, pose) = picture(&r, &target, &camera, [0.35, 0.0, 0.1], 0.0, 230.0, 1);
    save_png(&image, &dir.join("a.png")).unwrap();
    assert_eq!(
        save_png(&image, &dir.join("a.png")).unwrap_err().code,
        "resource-exists"
    );
    let (again, _) = picture(&r, &target, &camera, [0.35, 0.0, 0.1], 0.0, 230.0, 2);
    save_png(&again, &dir.join("b.png")).unwrap();

    let v = task(
        &mut s,
        Task::AddViews {
            images: vec![dir.join("a.png")],
            validation: false,
        },
    );
    assert_eq!(v.views[0].features.len(), 63);
    assert_eq!(v.views[0].name, "a");
    // The same photograph does not check itself.
    let v = task(
        &mut s,
        Task::AddViews {
            images: vec![dir.join("a.png")],
            validation: true,
        },
    );
    assert_eq!(v.views[1].duplicate_of.as_deref(), Some("a"));
    assert_eq!(
        s.run(Task::Estimate, &none()).unwrap_err().code,
        "validation-not-independent"
    );
    apply(
        &mut s,
        StudioCommand::RemoveViews {
            views: vec!["a (2)".into()],
        },
    );
    task(
        &mut s,
        Task::AddViews {
            images: vec![dir.join("b.png")],
            validation: true,
        },
    );
    let v = task(&mut s, Task::Estimate);
    let fit = v.fit.as_ref().unwrap();
    assert!(fit.rms < 0.05 && !fit.stale, "{fit:?}");
    assert!(fit.validation_rms.unwrap() < 0.05, "{fit:?}");
    assert_eq!(fit.unit, "mm");
    assert!(v.views.iter().all(|v| v.rms.is_some()));

    // A distance on the plane, with the truth from the simulated camera.
    let at = |p: [f64; 2]| camera.project(pose.apply([p[0], p[1], 0.0])).unwrap();
    let c = s.calibration().unwrap().clone();
    let mut q = MeasureRequest {
        tool: MeasureTool::Distance,
        points: vec![at([3.0, 4.0]), at([43.0, 34.0])],
        sigma: Some(0.1),
        extrapolate: false,
        lower: Some(49.9),
        upper: Some(50.1),
        rule: None,
    };
    let m = measure_on(&c, &q, &none()).unwrap();
    assert!((m.value.unwrap() - 50.0).abs() < 0.01, "{m:?}");
    assert_eq!(
        (m.unit.as_str(), m.outcome.as_deref()),
        ("mm", Some("pass"))
    );
    assert!(m.uncertainty.unwrap() > 0.0 && !m.budget.is_empty());
    // Nothing is known of the positions: no uncertainty is made up.
    q.sigma = None;
    let m = measure_on(&c, &q, &none()).unwrap();
    assert!(
        m.not_evaluated.iter().any(|t| t.contains("localisation")),
        "{m:?}"
    );
    q.tool = MeasureTool::Area;
    q.points = [[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]]
        .map(at)
        .to_vec();
    (q.lower, q.upper) = (None, None);
    let m = measure_on(&c, &q, &none()).unwrap();
    assert!((m.value.unwrap() - 1200.0).abs() < 0.5, "{m:?}");
    assert_eq!(m.unit, "mm²");
    q.points.truncate(2);
    assert_eq!(
        measure_on(&c, &q, &none()).unwrap_err().code,
        "measure-too-few-points"
    );

    let p = transform(
        &c,
        &[at([16.0, 8.0]), [1.0, 1.0]],
        TransformDirection::ImageToPlane,
        false,
    )
    .unwrap();
    let to = p[0].to.unwrap();
    assert!((to[0] - 16.0).hypot(to[1] - 8.0) < 0.01, "{to:?}");
    assert!(p[1].to.is_none() && p[1].problem.is_some(), "{p:?}");

    // What there is to see.
    let ids: Vec<_> = s.layers("b").unwrap().into_iter().map(|l| l.id).collect();
    for id in ["features", "expected", "residuals", "grid", "coverage"] {
        assert!(ids.iter().any(|i| i == id), "{id} of {ids:?}");
    }
    assert!(s.plots().len() >= 3);
    let flat = s.corrected("a", Correction::Plane, &none()).unwrap();
    assert!(flat.width() > 100);

    // A change makes the calibration out of date, and it is not saved.
    apply(
        &mut s,
        StudioCommand::ExcludeFeatures {
            view: "a".into(),
            features: vec![3],
            reason: "smeared".into(),
        },
    );
    assert!(s.view().fit.unwrap().stale);
    let to = dir.join("plane.ovcalib.json");
    let about = About {
        name: "Bench 1".into(),
        author: "a test".into(),
        created: "2026-12-12".into(),
        ..About::default()
    };
    assert_eq!(
        s.save_calibration(&to, &about, Overwrite::Refuse)
            .unwrap_err()
            .code,
        "calibration-out-of-date"
    );
    let v = task(&mut s, Task::Estimate);
    assert_eq!(v.fit.unwrap().excluded, 1);
    // A height needs its uncertainty, and a plane without a camera has none.
    for (height, uncertainty, why) in [
        ("5 mm", "", "incomplete-height"),
        ("", "0.1 mm", "incomplete-height"),
        ("5 px", "0.1 mm", "invalid-argument"),
        ("5 mm", "0.1 mm", "no-camera-model"),
    ] {
        let a = About {
            height: height.into(),
            height_uncertainty: uncertainty.into(),
            ..about.clone()
        };
        let e = s.save_calibration(&to, &a, Overwrite::Refuse).unwrap_err();
        assert_eq!(e.code, why);
        assert!(!to.exists());
    }
    let saved = s.save_calibration(&to, &about, Overwrite::Refuse).unwrap();
    let (value, info) = ov_engine::import_resource(&r, &to).unwrap();
    assert_eq!(
        info.summary.checksum.as_deref(),
        Some(saved.checksum.as_str())
    );
    let read = ov_calib::calibration::Calibration::from_value(&value).unwrap();
    let d = compare(&c, &read);
    assert!(d.plane_max.unwrap() < 0.01 && d.positions > 50, "{d:?}");

    // The project comes back from its file and computes the same.
    let file = dir.join("bench.ovobservations.json");
    let v = s.save(&file, Overwrite::Refuse).unwrap();
    assert!(!v.modified && !v.fit.unwrap().stale);
    assert_eq!(v.views[0].image, "a.png");
    let mut o = Studio::open(r.clone(), &file).unwrap();
    let before = o.view();
    assert_eq!(before.views[0].excluded, [3]);
    assert_eq!(before.views[0].reason, "smeared");
    task(&mut o, Task::Estimate);
    assert_eq!(
        o.calibration().unwrap().homography,
        s.calibration().unwrap().homography
    );
    // So does the ordinary workflow it can be turned into.
    let w = o
        .recalibration_workflow("bench.ovobservations.json")
        .unwrap();
    let w = ov_engine::Workflow::from_json(&w.to_json().unwrap()).unwrap();
    let out = Runner::new(r.clone(), &dir)
        .execute(&w, &BTreeMap::new(), &none())
        .unwrap();
    let again =
        ov_calib::calibration::Calibration::from_value(&out[&PortId::new("calibration").unwrap()])
            .unwrap();
    assert_eq!(again.homography, read.homography);
}

#[test]
fn a_person_corrects_what_was_found_and_can_take_it_back() {
    let r = registry();
    let dir = folder("edit");
    let mut s = Studio::new(r.clone());
    apply(&mut s, StudioCommand::MakeTarget { method: board() });
    let target = s.target().unwrap().clone();
    let camera = Camera::pinhole([800, 640], 1500.0, 1500.0, 400.0, 320.0);
    let (image, _) = picture(&r, &target, &camera, [0.2, 0.1, 0.0], 0.0, 230.0, 1);
    save_png(&image, &dir.join("a.png")).unwrap();
    task(
        &mut s,
        Task::AddViews {
            images: vec![dir.join("a.png")],
            validation: false,
        },
    );
    let found = s.view().views[0].positions[5];
    let v = apply(
        &mut s,
        StudioCommand::PlaceFeature {
            view: "a".into(),
            feature: 5,
            at: [found[0] + 1.5, found[1]],
            reason: "glare".into(),
        },
    );
    assert_eq!(v.views[0].corrected, [5]);
    let v = apply(
        &mut s,
        StudioCommand::RestoreFeature {
            view: "a".into(),
            feature: 5,
        },
    );
    assert_eq!(v.views[0].positions[5], found);
    let v = s.undo().unwrap();
    assert_eq!(v.views[0].corrected, [5]);
    let v = s.redo().unwrap();
    assert!(v.views[0].corrected.is_empty() && v.can_undo);
    // A command made for another state changes nothing.
    let e = s
        .apply(
            &StudioCommand::SetRole {
                views: vec!["a".into()],
                validation: true,
            },
            0,
        )
        .unwrap_err();
    assert_eq!(e.code, "stale-revision");
    // Nor does a task whose project changed while it ran, or a cancelled
    // one.
    let done = s
        .prepare(Task::Detect { views: vec![] })
        .run(&none(), &Progress::default())
        .unwrap();
    apply(
        &mut s,
        StudioCommand::Describe {
            name: "x".into(),
            notes: String::new(),
        },
    );
    assert_eq!(s.commit(done).unwrap_err().code, "stale-revision");
    let cancel = none();
    cancel.cancel();
    let before = s.view();
    assert_eq!(
        s.run(Task::Detect { views: vec![] }, &cancel)
            .unwrap_err()
            .code,
        "cancelled"
    );
    assert_eq!(s.view(), before);
    // Refused settings change nothing either.
    for (node, input, code) in [
        ("calib.target.grid", None, "unknown-method"),
        ("calib.target.detect", Some("image"), "unknown-parameter"),
        ("calib.target.detect", Some("nothing"), "unknown-parameter"),
        (
            "calib.target.detect",
            Some("full_width"),
            "invalid-parameter",
        ),
    ] {
        let method = MethodChoice {
            node: node.into(),
            inputs: input
                .map(|i| (i.to_owned(), Literal::String("x".into())))
                .into_iter()
                .collect(),
            files: BTreeMap::new(),
        };
        let e = s
            .apply(&StudioCommand::SetDetector { method }, s.revision())
            .unwrap_err();
        assert_eq!(e.code, code, "{node} {input:?}");
    }
    assert_eq!(s.view(), before);
    // Another target: the views stay, what was found of the old one goes.
    let mut other = board();
    other.inputs.insert("columns".into(), Literal::Int(8));
    let v = apply(&mut s, StudioCommand::MakeTarget { method: other });
    assert_eq!(v.views[0].status, "not-searched");
    assert!(v.views[0].features.is_empty());
}

#[test]
fn a_camera_is_calibrated_from_many_views() {
    let r = registry();
    let dir = folder("camera");
    let mut s = Studio::new(r.clone());
    apply(&mut s, StudioCommand::MakeTarget { method: board() });
    let target = s.target().unwrap().clone();
    let truth = Camera::pinhole([800, 640], 900.0, 905.0, 410.0, 315.0)
        .with_distortion(CameraModel::Brown, &[-0.18, 0.05, 0.001, -0.0005, 0.0]);
    let views = [
        [0.0, 0.0, 0.0, 0.0],
        [0.5, 0.0, 0.1, 4.0],
        [-0.5, 0.1, 0.0, -4.0],
        [0.0, 0.5, -0.2, 5.0],
        [0.1, -0.5, 0.2, -5.0],
        [0.35, 0.35, 0.8, 0.0],
        [0.3, -0.3, 0.4, 2.0],
    ];
    let mut files = Vec::new();
    for (i, v) in views.iter().enumerate() {
        let (image, _) = picture(
            &r,
            &target,
            &truth,
            [v[0], v[1], v[2]],
            v[3],
            135.0,
            i as i64,
        );
        let f = dir.join(format!("v{i}.png"));
        save_png(&image, &f).unwrap();
        files.push(f);
    }
    let check = files.pop().unwrap();
    apply(
        &mut s,
        StudioCommand::SetEstimator {
            method: MethodChoice {
                node: "calib.camera.estimate".into(),
                ..MethodChoice::default()
            },
        },
    );
    task(
        &mut s,
        Task::AddViews {
            images: files,
            validation: false,
        },
    );
    task(
        &mut s,
        Task::AddViews {
            images: vec![check],
            validation: true,
        },
    );
    let v = task(&mut s, Task::Estimate);
    let fit = v.fit.unwrap();
    assert!(fit.has_camera && !fit.has_plane);
    assert!(fit.validation_rms.unwrap() < 0.1, "{fit:?}");
    let c = s.calibration().unwrap().camera.clone().unwrap();
    assert!((c.fx - 900.0).abs() < 3.0, "{c:?}");
    let ids: Vec<_> = s.layers("v1").unwrap().into_iter().map(|l| l.id).collect();
    for id in ["axes", "distortion", "residuals"] {
        assert!(ids.iter().any(|i| i == id), "{id} of {ids:?}");
    }
    let flat = s.corrected("v1", Correction::Undistorted, &none()).unwrap();
    assert!(flat.width() > 800, "a barrel image grows");
    // A camera alone has no millimetres.
    let q = MeasureRequest {
        tool: MeasureTool::Distance,
        points: vec![[1.0, 1.0], [5.0, 5.0]],
        sigma: None,
        extrapolate: false,
        lower: None,
        upper: None,
        rule: None,
    };
    assert_eq!(
        measure_on(s.calibration().unwrap(), &q, &none())
            .unwrap_err()
            .code,
        "no-measurement-plane"
    );

    // The same lens over a table with a part 6 mm thick on it.
    let lens = dir.join("lens.ovcalib.json");
    let exact = About::default();
    s.save_calibration(&lens, &exact, Overwrite::Refuse)
        .unwrap();
    let (image, pose) = picture(&r, &target, &truth, [0.3, 0.1, 0.0], 0.0, 135.0, 9);
    let table = dir.join("table.png");
    save_png(&image, &table).unwrap();
    let mut s = Studio::new(r.clone());
    apply(&mut s, StudioCommand::MakeTarget { method: board() });
    apply(
        &mut s,
        StudioCommand::SetEstimator {
            method: MethodChoice {
                node: "calib.planar.estimate".into(),
                files: [("camera".to_owned(), lens)].into(),
                ..MethodChoice::default()
            },
        },
    );
    task(
        &mut s,
        Task::AddViews {
            images: vec![table],
            validation: false,
        },
    );
    task(&mut s, Task::Estimate);
    let file = dir.join("top.ovcalib.json");
    let about = About {
        height: "6 mm".into(),
        height_uncertainty: "0.1 mm".into(),
        ..About::default()
    };
    let saved = s
        .save_calibration(&file, &about, Overwrite::Refuse)
        .unwrap();
    assert_eq!(saved.reference, "plane.up_6mm@1");
    assert_eq!(
        s.calibration().unwrap().id,
        "plane",
        "the project keeps its own"
    );
    let top = ov_calib_studio::read_calibration(&r, &file).unwrap();
    let mut q = q;
    q.points = [[8.0, 8.0], [48.0, 8.0]]
        .map(|p| truth.project(pose.apply([p[0], p[1], -6.0])).unwrap())
        .to_vec();
    q.extrapolate = true;
    let on_top = measure_on(&top, &q, &none()).unwrap().value.unwrap();
    let on_table = measure_on(s.calibration().unwrap(), &q, &none()).unwrap();
    assert!((on_top - 40.0).abs() < 0.05, "{on_top}");
    assert!(on_table.value.unwrap() > 41.5, "{on_table:?}");
}
