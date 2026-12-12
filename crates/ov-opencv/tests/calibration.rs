//! Two implementations of the same calibration mathematics, OpenCV's and
//! `openvision.calibration`'s, on the same inputs: neither gave the other
//! its numbers. Where a truth exists (simulated pictures) both are held
//! against it as well.

#![cfg(feature = "native")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use opencv::calib3d;
use opencv::core::{self, Mat, Point2d, Point3d, TermCriteria, Vector};
use opencv::prelude::*;
use ov_calib::camera::{Camera, CameraModel, Pose3d, rotation, rotation_vector};
use ov_calib::detect::{DetectOptions, detect};
use ov_calib::draw::{Exposure, simulate};
use ov_calib::intrinsics::{CameraOptions, calibrate_camera};
use ov_calib::observation::Observation;
use ov_calib::pose::planar_pose;
use ov_calib::record::{Length, Part};
use ov_calib::target::{Target, TargetKind};
use ov_core::{
    CancellationToken, ExecContext, Image, NodeError, NodeTypeId, PortId, Registry, Type, Value,
};
use ov_opencv::OpenCvExtension;

fn registry() -> Registry {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_calib::CalibrationExtension).unwrap();
    registry.load(&OpenCvExtension).unwrap();
    registry
}

fn run(node: &str, inputs: &[(&str, Value)]) -> Result<Vec<(PortId, Value)>, NodeError> {
    let registry = registry();
    let registered = registry.node(&NodeTypeId::new(node).unwrap()).unwrap();
    let mut instance = registered.factory.create().unwrap();
    let mut values: Vec<(PortId, Value)> = inputs
        .iter()
        .map(|(p, v)| (PortId::new(*p).unwrap(), v.clone()))
        .collect();
    for input in &registered.definition.inputs {
        if !values.iter().any(|(p, _)| p == &input.id)
            && let Some(default) = &input.default
        {
            values.push((
                input.id.clone(),
                registry.value_from_literal(default, &input.ty).unwrap(),
            ));
        }
    }
    let types: Vec<(PortId, Type)> = registered
        .definition
        .outputs
        .iter()
        .map(|o| (o.id.clone(), o.ty.clone()))
        .collect();
    let mut outputs = Vec::new();
    let cancel = CancellationToken::new();
    let structures = registry.structure_defaults();
    let mut ctx = ExecContext::new(&values, &mut outputs, &cancel, Path::new("."))
        .with_output_types(&types)
        .with_structures(&structures);
    instance.execute(&mut ctx)?;
    Ok(outputs)
}

fn out<T: Part>(outputs: &[(PortId, Value)], port: &str) -> T {
    let value = &outputs.iter().find(|(p, _)| p.as_str() == port).unwrap().1;
    T::from_value(value).unwrap()
}

fn find(node: &str, image: &Image, target: &Target) -> Observation {
    find_with(node, image, target, &[])
}

fn find_with(
    node: &str,
    image: &Image,
    target: &Target,
    settings: &[(&str, Value)],
) -> Observation {
    let mut inputs = vec![
        ("image", Value::Image(image.clone())),
        ("target", target.to_value()),
    ];
    inputs.extend(settings.iter().cloned());
    let o = run(node, &inputs).unwrap();
    let seen: Observation = out(&o, "observation");
    seen.check().unwrap();
    assert_eq!(out::<bool>(&o, "found"), seen.detected);
    seen
}

fn ours(image: &Image, target: &Target) -> Observation {
    detect(
        image,
        target,
        &DetectOptions::default(),
        &CancellationToken::new(),
    )
    .unwrap()
}

/// The distance of every position of `a` to the nearest of `b`: which end
/// of an unmarked board comes first is a convention.
fn apart(a: &[[f64; 2]], b: &[[f64; 2]]) -> f64 {
    let squares: f64 = a
        .iter()
        .map(|p| {
            b.iter()
                .map(|q| (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2))
                .fold(f64::MAX, f64::min)
        })
        .sum();
    (squares / a.len() as f64).sqrt()
}

fn camera() -> Camera {
    Camera::pinhole([800, 600], 900.0, 904.0, 405.0, 296.0)
        .with_distortion(CameraModel::Brown, &[-0.12, 0.04, 0.0006, -0.0004, 0.0])
}

fn pose(tilt: [f64; 3], centre: [f64; 2], distance: f64) -> Pose3d {
    let r = rotation(tilt);
    let there = r * ov_calib::camera::Vector3::new(centre[0], centre[1], 0.0);
    let t = ov_calib::camera::Vector3::new(0.0, 0.0, distance) - there;
    Pose3d::new("target", "camera", &r, &t, Length::mm(1.0))
}

fn boards() -> Vec<(&'static str, Target)> {
    let mut circles =
        Target::grid("circles", TargetKind::CircleGrid, 9, 7, Length::mm(10.0)).unwrap();
    circles.feature_size = Some(Length::mm(5.0));
    let mut asymmetric = Target::grid(
        "asymmetric",
        TargetKind::AsymmetricCircleGrid,
        4,
        11,
        Length::mm(7.0),
    )
    .unwrap();
    asymmetric.feature_size = Some(Length::mm(5.0));
    let mut charuco = Target::grid("charuco", TargetKind::Charuco, 7, 5, Length::mm(11.0)).unwrap();
    charuco.feature_size = Some(Length::mm(8.0));
    charuco.dictionary = "DICT_5X5_100".into();
    vec![
        (
            "opencv.calib3d.find_chessboard",
            Target::grid("board", TargetKind::Checkerboard, 9, 7, Length::mm(10.0)).unwrap(),
        ),
        ("opencv.calib3d.find_circles", circles),
        ("opencv.calib3d.find_circles", asymmetric),
        ("opencv.objdetect.find_charuco", charuco),
    ]
}

#[test]
fn both_detectors_find_the_same_features_where_they_are() {
    for (node, target) in boards() {
        let n = target.points.xy.len();
        let centre = [0, 1].map(|k| target.points.xy.iter().map(|p| p[k]).sum::<f64>() / n as f64);
        let pose = pose([0.25, -0.2, 0.1], centre, 140.0);
        let camera = camera();
        let exposure = Exposure {
            noise: 0.004,
            ..Exposure::default()
        };
        let image = simulate(
            &target,
            &camera,
            &pose,
            &exposure,
            &CancellationToken::new(),
        )
        .unwrap();
        let theirs = find(node, &image, &target);
        let own = ours(&image, &target);
        assert!(theirs.detected && own.detected, "{node} {}", target.id);
        assert_eq!(theirs.ids.len(), n, "{}", target.id);
        assert_eq!(own.ids.len(), n, "{}", target.id);
        // The image of a disc's centre is not the centre of its image: by
        // up to 0.1 px here, for both detectors.
        let exact: Vec<[f64; 2]> = target
            .points
            .xy
            .iter()
            .map(|p| camera.project(pose.apply([p[0], p[1], 0.0])).unwrap())
            .collect();
        let (a, b) = (
            apart(&theirs.image_points.xy, &exact),
            apart(&own.image_points.xy, &exact),
        );
        let between = apart(&theirs.image_points.xy, &own.image_points.xy);
        println!(
            "{}: OpenCV {a:.4} px, ours {b:.4} px from the truth, {between:.4} px apart",
            target.id
        );
        assert!(b < 0.12, "{}: ours {b}", target.id);
        assert!(a < 0.35, "{}: OpenCV {a}", target.id);
        if target.kind == TargetKind::Charuco {
            // Markers leave no choice of identities.
            for (id, p) in theirs.ids.iter().zip(&theirs.image_points.xy) {
                let e = exact[*id as usize];
                assert!((p[0] - e[0]).hypot(p[1] - e[1]) < 1.0, "corner {id}");
            }
        }
    }
}

#[test]
fn a_missing_board_is_an_answer_and_a_wrong_kind_an_error() {
    let plain = Image::from_vec(
        320,
        240,
        ov_core::PixelFormat::Gray8,
        vec![128u8; 320 * 240],
    )
    .unwrap();
    for (node, target) in boards() {
        let seen = find(node, &plain, &target);
        assert!(!seen.detected);
        assert_eq!(seen.status, "target-not-found");
        assert_eq!(seen.image_width, 320);
    }
    let e = run(
        "opencv.calib3d.find_circles",
        &[
            ("image", Value::Image(plain)),
            ("target", boards()[0].1.to_value()),
        ],
    )
    .unwrap_err();
    assert_eq!(e.code.as_deref(), Some("unsupported-target"));
}

fn photographs() -> Vec<Image> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/calibration/opencv-left");
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "jpg"))
        .collect();
    files.sort();
    assert_eq!(files.len(), 13);
    files
        .iter()
        .map(|f| {
            let path = Value::String(f.to_str().unwrap().into());
            let o = run("std.image.load", &[("path", path)]).unwrap();
            match &o.iter().find(|(p, _)| p.as_str() == "image").unwrap().1 {
                Value::Image(i) => i.clone(),
                other => panic!("{other:?}"),
            }
        })
        .collect()
}

fn photographed() -> Target {
    Target::grid("left", TargetKind::Checkerboard, 9, 6, Length::mm(25.0)).unwrap()
}

/// OpenCV's estimate from `views` with a node, ours with the same options.
fn estimates(views: &[Observation], model: CameraModel) -> (Camera, f64, Camera, f64) {
    let o = run(
        "opencv.calib3d.calibrate_camera",
        &[
            ("views", views.to_vec().to_value()),
            ("model", model.to_value()),
        ],
    )
    .unwrap();
    assert_eq!(out::<Vec<f64>>(&o, "view_rms").len(), views.len());
    let e = calibrate_camera(
        views,
        &CameraOptions {
            model,
            ..CameraOptions::default()
        },
        &CancellationToken::new(),
    )
    .unwrap();
    let c = e.estimate.calibration;
    (
        out(&o, "camera"),
        out(&o, "rms"),
        c.camera.unwrap(),
        c.fit.rms,
    )
}

#[test]
fn both_estimations_find_the_same_camera_in_real_photographs() {
    let target = photographed();
    let mut views = Vec::new();
    // As first found, refined in a small and in a large window.
    let mut theirs = [const { Vec::new() }; 3];
    for (i, image) in photographs().iter().enumerate() {
        let mut o = ours(image, &target);
        assert!(o.detected, "photograph {i}");
        o.view = format!("v{i}");
        let d = [0, 5, 8].map(|w| {
            let s = find_with(
                "opencv.calib3d.find_chessboard",
                image,
                &target,
                &[("refine_window", Value::Int(w))],
            );
            assert!(s.detected, "photograph {i}");
            (apart(&s.image_points.xy, &o.image_points.xy), s)
        });
        println!(
            "photograph {i}: {:.3}, {:.3}, {:.3} px from ours",
            d[0].0, d[1].0, d[2].0
        );
        // The more pixels OpenCV's refinement sees, the closer it comes.
        assert!(d[0].0 > d[1].0 && d[1].0 > d[2].0, "photograph {i}");
        assert!(d[2].0 < 0.08, "photograph {i}");
        for (set, (_, s)) in theirs.iter_mut().zip(d) {
            set.push(Observation {
                view: o.view.clone(),
                ..s
            });
        }
        views.push(o);
    }
    // Positions scatter less when the same camera explains them better.
    let rms = |v: &[Observation]| estimates(v, CameraModel::Brown).1;
    let scatter = [
        rms(&theirs[0]),
        rms(&theirs[1]),
        rms(&theirs[2]),
        rms(&views),
    ];
    println!("residuals: {scatter:.4?} px, ours last");
    assert!(scatter.is_sorted_by(|a, b| a > b), "{scatter:?}");
    for model in [CameraModel::Pinhole, CameraModel::Brown] {
        let (a, rms_a, b, rms_b) = estimates(&views, model);
        println!("{model:?}\n  OpenCV {rms_a:.6} {a:?}\n  ours   {rms_b:.6} {b:?}");
        // The same minimum of the same sum of squares: what remains is
        // OpenCV's single-precision positions.
        assert!((rms_a - rms_b).abs() < 1e-5, "{rms_a} {rms_b}");
        for (x, y) in a.parameters().iter().zip(b.parameters()).take(4) {
            assert!((x - y).abs() < 0.01, "{a:?} {b:?}");
        }
        for (x, y) in a.distortion.iter().zip(&b.distortion) {
            assert!((x - y).abs() < 1e-3, "{a:?} {b:?}");
        }
    }
}

fn matrix(c: &Camera) -> Mat {
    // OpenCV's principal point.
    Mat::from_slice_2d(&[
        [c.fx, 0.0, c.cx - 0.5],
        [0.0, c.fy, c.cy - 0.5],
        [0.0, 0.0, 1.0],
    ])
    .unwrap()
}

fn models() -> Vec<Camera> {
    vec![
        Camera::pinhole([800, 600], 900.0, 904.0, 405.0, 296.0),
        camera(),
        camera().with_distortion(
            CameraModel::Rational,
            &[0.6, 0.05, 2e-4, 1e-4, 0.0, 0.95, 0.15, 0.01],
        ),
        camera().with_distortion(CameraModel::Fisheye, &[-0.02, 0.005, -0.002, 0.0004]),
    ]
}

#[test]
fn projection_and_undistortion_agree_for_every_model() {
    let pose = pose([0.3, -0.2, 0.4], [30.0, 20.0], 120.0);
    let plane: Vec<[f64; 2]> = (0..=12)
        .flat_map(|i| (0..=8).map(move |j| [f64::from(i) * 5.0, f64::from(j) * 5.0]))
        .collect();
    let object: Vector<Point3d> = plane
        .iter()
        .map(|p| Point3d::new(p[0], p[1], 0.0))
        .collect();
    let (rv, t) = (rotation_vector(&pose.r()), pose.t());
    let rv = Mat::from_slice(&rv).unwrap().try_clone().unwrap();
    let tv = [t[0], t[1], t[2]];
    let tv = Mat::from_slice(&tv).unwrap().try_clone().unwrap();
    for c in models() {
        let k = matrix(&c);
        let d = if c.distortion.is_empty() {
            Mat::default()
        } else {
            Mat::from_slice(&c.distortion).unwrap().try_clone().unwrap()
        };
        let fisheye = c.model == CameraModel::Fisheye;
        let mut seen: Vector<Point2d> = Vector::new();
        if fisheye {
            calib3d::fisheye_project_points_vec_def(&object, &mut seen, &rv, &tv, &k, &d).unwrap();
        } else {
            calib3d::project_points_def(&object, &rv, &tv, &k, &d, &mut seen).unwrap();
        }
        let mut worst = [0.0f64; 2];
        let mut back: Vector<Point2d> = Vector::new();
        let stop = TermCriteria::new(core::TermCriteria_COUNT, 100, 0.0).unwrap();
        if fisheye {
            calib3d::fisheye_undistort_points(
                &seen,
                &mut back,
                &k,
                &d,
                &core::no_array(),
                &core::no_array(),
                stop,
            )
            .unwrap();
        } else {
            calib3d::undistort_points_iter(
                &seen,
                &mut back,
                &k,
                &d,
                &core::no_array(),
                &core::no_array(),
                stop,
            )
            .unwrap();
        }
        for ((p, q), b) in plane.iter().zip(seen.iter()).zip(back.iter()) {
            let own = c.project(pose.apply([p[0], p[1], 0.0])).unwrap();
            worst[0] = worst[0].max((own[0] - q.x - 0.5).hypot(own[1] - q.y - 0.5));
            let ideal = c.undistort(c.normalise(own)).unwrap();
            worst[1] = worst[1].max((ideal[0] - b.x).hypot(ideal[1] - b.y));
        }
        println!(
            "{:?}: projections {:.1e} px, undistorted directions {:.1e} apart",
            c.model, worst[0], worst[1]
        );
        assert!(worst[0] < 1e-9, "{:?}: {worst:?}", c.model);
        assert!(worst[1] < 1e-8, "{:?}: {worst:?}", c.model);
    }
}

#[test]
fn both_find_the_same_pose() {
    let target = photographed();
    let c = Camera::pinhole([640, 480], 533.2, 533.4, 341.9, 235.5)
        .with_distortion(CameraModel::Brown, &[-0.28, 0.09, 0.0011, -0.0003, -0.01]);
    let k = matrix(&c);
    let d = Mat::from_slice(&c.distortion).unwrap().try_clone().unwrap();
    for image in &photographs() {
        let seen = ours(image, &target).used();
        let own = &planar_pose(&c, &seen, 0.0, &CancellationToken::new()).unwrap()[0];
        let object: Vector<Point3d> = seen
            .iter()
            .map(|s| Point3d::new(s.target[0], s.target[1], 0.0))
            .collect();
        let at: Vector<Point2d> = seen
            .iter()
            .map(|s| Point2d::new(s.image[0] - 0.5, s.image[1] - 0.5))
            .collect();
        let (mut r, mut t) = (Mat::default(), Mat::default());
        assert!(
            calib3d::solve_pnp(
                &object,
                &at,
                &k,
                &d,
                &mut r,
                &mut t,
                false,
                calib3d::SOLVEPNP_ITERATIVE
            )
            .unwrap()
        );
        calib3d::solve_pnp_refine_lm(
            &object,
            &at,
            &k,
            &d,
            &mut r,
            &mut t,
            TermCriteria::new(
                core::TermCriteria_COUNT | core::TermCriteria_EPS,
                100,
                1e-14,
            )
            .unwrap(),
        )
        .unwrap();
        let theirs = rotation([0, 1, 2].map(|i| *r.at::<f64>(i).unwrap()));
        let turn = rotation_vector(&(theirs * own.r.transpose()));
        let turn = turn.iter().map(|v| v * v).sum::<f64>().sqrt();
        let shift = (0..3)
            .map(|i| (t.at::<f64>(i).unwrap() - own.t[i as usize]).powi(2))
            .sum::<f64>()
            .sqrt();
        assert!(turn < 1e-5, "{turn} rad apart");
        assert!(shift < 1e-2, "{shift} mm apart");
    }
}

#[test]
fn views_that_cannot_be_used_are_refused_before_opencv() {
    let target = photographed();
    let one = ours(&photographs()[0], &target);
    let calibrate = |views: Vec<Observation>, model: CameraModel| {
        run(
            "opencv.calib3d.calibrate_camera",
            &[("views", views.to_value()), ("model", model.to_value())],
        )
        .unwrap_err()
        .code
        .unwrap()
        .to_string()
    };
    let m = CameraModel::Brown;
    assert_eq!(calibrate(vec![], m), "too-few-views");
    assert_eq!(calibrate(vec![one.clone()], m), "too-few-views");
    let left_out = Observation {
        included: false,
        ..one.clone()
    };
    assert_eq!(calibrate(vec![one.clone(), left_out], m), "too-few-views");
    let larger = Observation {
        image_width: 1000,
        ..one.clone()
    };
    assert_eq!(
        calibrate(vec![one.clone(), larger], m),
        "incompatible-observations"
    );
    let bare = Observation {
        excluded_ids: (0..52).collect(),
        ..one.clone()
    };
    assert_eq!(
        calibrate(vec![bare, one.clone()], m),
        "too-few-observations"
    );
    assert_eq!(
        calibrate(vec![one.clone(), one], CameraModel::Orthographic),
        "unsupported-camera-model"
    );
}
