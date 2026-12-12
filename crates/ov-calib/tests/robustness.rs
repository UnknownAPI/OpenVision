//! Estimation over many cameras, and one circle measured in many places by
//! three ways. Positions are computed from a known camera and disturbed by
//! seeded noise: the truth is exact, the pictures do not exist.
//!
//! `cargo test -p ov-calib --test robustness -- --nocapture` prints the
//! tables quoted in docs/benchmark-results.md.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use ov_calib::camera::{Camera, CameraModel, Pose3d, Vector3, rotation};
use ov_calib::intrinsics::{CameraOptions, calibrate_camera};
use ov_calib::measure::{circle_of_ellipse, circle_of_points, fit_circle, fit_ellipse};
use ov_calib::observation::Observation;
use ov_calib::planar::{PlanarOptions, calibrate};
use ov_calib::record::Length;
use ov_calib::solve::Random;
use ov_calib::target::{Target, TargetKind};
use ov_core::CancellationToken;

/// A camera to be found, and how it is seen.
struct Case {
    name: &'static str,
    size: [u32; 2],
    focal: f64,
    /// The principal point's shift from the middle.
    shift: [f64; 2],
    distortion: [f64; 5],
    /// The target's distance against the one that fills the image.
    distance: f64,
    noise: f64,
    /// The share of features not found.
    missing: f64,
}

const USUAL: Case = Case {
    name: "usual",
    size: [1280, 960],
    focal: 1500.0,
    shift: [11.0, -9.0],
    distortion: [-0.21, 0.08, 0.0008, -0.0006, -0.01],
    distance: 1.0,
    noise: 0.05,
    missing: 0.0,
};

fn board() -> Target {
    Target::grid("board", TargetKind::Checkerboard, 12, 9, Length::mm(10.0)).unwrap()
}

fn pose(tilt: [f64; 2], turn: f64, at: [f64; 3]) -> Pose3d {
    let r = rotation([tilt[0], tilt[1], 0.0]) * rotation([0.0, 0.0, turn]);
    let t = Vector3::from(at) - r * Vector3::new(55.0, 40.0, 0.0);
    Pose3d::new("target", "camera", &r, &t, Length::mm(1.0))
}

fn see(camera: &Camera, pose: &Pose3d, p: [f64; 2]) -> Option<[f64; 2]> {
    let q = camera.project(pose.apply([p[0], p[1], 0.0]))?;
    let inside = (0..2).all(|k| q[k] > 0.0 && q[k] < f64::from(camera_size(camera)[k]));
    inside.then_some(q)
}

fn camera_size(c: &Camera) -> [u32; 2] {
    [
        u32::try_from(c.image_width).unwrap(),
        u32::try_from(c.image_height).unwrap(),
    ]
}

fn views(case: &Case, camera: &Camera, seed: u64) -> Vec<Observation> {
    let target = board();
    let mut random = Random::new(seed);
    let distance = case.distance * 220.0 / 1500.0 * case.focal * 1280.0 / f64::from(case.size[0]);
    let tilts = [
        [0.0, 0.0],
        [0.5, 0.0],
        [-0.5, 0.0],
        [0.0, 0.5],
        [0.0, -0.5],
        [0.4, 0.4],
        [-0.4, 0.4],
        [0.4, -0.4],
        [-0.4, -0.4],
        [0.2, 0.6],
        [0.6, -0.1],
        [-0.3, -0.6],
    ];
    // Half of what the camera sees at that distance.
    let reach = [0, 1].map(|k| 0.5 * f64::from(case.size[k]) / case.focal * distance);
    tilts
        .into_iter()
        .enumerate()
        .map(|(k, tilt)| {
            let at = [
                [-0.5, 0.0, 0.5][k % 3] * reach[0],
                [-0.45, 0.0, 0.45, 0.0][k % 4] * reach[1],
                distance,
            ];
            let p = pose(tilt, 0.1 * k as f64, at);
            let features: Vec<_> = target
                .points
                .xy
                .iter()
                .enumerate()
                .filter_map(|(i, q)| {
                    let q = see(camera, &p, *q)?;
                    let noise = [random.normal(), random.normal()];
                    let lost = random.uniform() < case.missing;
                    (!lost).then(|| {
                        (
                            i as i64,
                            [q[0] + case.noise * noise[0], q[1] + case.noise * noise[1]],
                        )
                    })
                })
                .collect();
            let mut o = Observation::found(&target, "image", case.size, &features).unwrap();
            o.view = format!("v{k}");
            o
        })
        .collect()
}

fn truth(case: &Case) -> Camera {
    let middle = [0, 1].map(|k| 0.5 * f64::from(case.size[k]) + case.shift[k]);
    Camera::pinhole(
        case.size,
        case.focal,
        case.focal * 1.003,
        middle[0],
        middle[1],
    )
    .with_distortion(CameraModel::Brown, &case.distortion)
}

#[test]
fn cameras_of_every_kind_are_found_within_their_stated_uncertainty() {
    let cases = [
        USUAL,
        Case {
            name: "small image",
            size: [640, 480],
            focal: 750.0,
            ..USUAL
        },
        Case {
            name: "large image",
            size: [4096, 3000],
            focal: 4800.0,
            ..USUAL
        },
        Case {
            name: "wide angle",
            focal: 900.0,
            distortion: [-0.28, 0.1, 0.0005, 0.0005, -0.015],
            ..USUAL
        },
        Case {
            name: "long lens",
            focal: 4000.0,
            distortion: [-0.1, 0.3, 0.0005, -0.0005, 0.0],
            ..USUAL
        },
        Case {
            name: "principal point 6 % off",
            shift: [77.0, 58.0],
            ..USUAL
        },
        Case {
            name: "pincushion",
            distortion: [0.15, -0.05, 0.0, 0.0, 0.01],
            ..USUAL
        },
        Case {
            name: "tangential",
            distortion: [-0.05, 0.0, 0.004, -0.003, 0.0],
            ..USUAL
        },
        Case {
            name: "far target",
            distance: 1.8,
            ..USUAL
        },
        Case {
            name: "noise 0.5 px",
            noise: 0.5,
            ..USUAL
        },
        Case {
            name: "40 % not found",
            missing: 0.4,
            ..USUAL
        },
    ];
    println!(
        "| Camera | Noise (px) | Positions | Residual RMS (px) | fx error (px) | stated (px) | largest error / stated |"
    );
    println!("| --- | ---: | ---: | ---: | ---: | ---: | ---: |");
    for (seed, case) in cases.iter().enumerate() {
        let camera = truth(case);
        let seen = views(case, &camera, seed as u64 + 1);
        let options = CameraOptions {
            model: CameraModel::Brown,
            ..CameraOptions::default()
        };
        let e = calibrate_camera(&seen, &options, &CancellationToken::new())
            .unwrap_or_else(|e| panic!("{}: {e}", case.name));
        let c = &e.estimate.calibration;
        let found = c.camera.as_ref().unwrap().parameters();
        let covariance = c.covariance.as_ref().unwrap().matrix().unwrap();
        let ratio = found
            .iter()
            .zip(camera.parameters())
            .enumerate()
            .map(|(i, (a, b))| (a - b).abs() / covariance[(i, i)].sqrt())
            .fold(0.0, f64::max);
        let positions: usize = seen.iter().map(|o| o.ids.len()).sum();
        println!(
            "| {} | {} | {positions} | {:.3} | {:.2} | {:.2} | {ratio:.1} |",
            case.name,
            case.noise,
            c.fit.rms,
            (found[0] - case.focal).abs(),
            covariance[(0, 0)].sqrt(),
        );
        // The residual is the noise of a position (both coordinates), and
        // no parameter is further off than its uncertainty allows: nine
        // parameters in eleven cases stay below 4 with 99 %.
        let sigma = c.fit.rms / std::f64::consts::SQRT_2 / case.noise;
        assert!((0.9..1.1).contains(&sigma), "{}: {sigma}", case.name);
        assert!(ratio < 4.0, "{}: {ratio}", case.name);
    }
}

#[test]
fn a_circle_measures_the_same_wherever_it_lies() {
    let cancel = CancellationToken::new();
    let case = Case {
        noise: 0.0,
        ..USUAL
    };
    let camera = truth(&case);
    let lens = calibrate_camera(
        &views(&case, &camera, 1),
        &CameraOptions::default(),
        &cancel,
    )
    .unwrap()
    .estimate
    .calibration;
    // A target far larger than the image, so that every corner is calibrated.
    let wide = Target::grid("wide", TargetKind::Checkerboard, 41, 31, Length::mm(10.0)).unwrap();
    const NOISE: f64 = 0.05;
    const N: usize = 60;
    let mut random = Random::new(7);
    println!(
        "| Tilt | Circle | Largest error, mapped positions (µm) | image ellipse mapped (µm) | image circle scaled (µm) | stated u (µm) |"
    );
    println!("| --- | --- | ---: | ---: | ---: | ---: |");
    let mut worst_naive: f64 = 0.0;
    for (tilt, name) in [
        ([0.0, 0.0], "0°"),
        ([0.35, 0.0], "20°"),
        ([0.0, 0.7], "40°"),
        ([-0.5, 0.5], "41° diagonal"),
    ] {
        let r = rotation([tilt[0], tilt[1], 0.0]) * rotation([0.0, 0.0, 0.2]);
        let t = Vector3::new(0.0, 0.0, 250.0) - r * Vector3::new(200.0, 150.0, 0.0);
        let p = Pose3d::new("target", "camera", &r, &t, Length::mm(1.0));
        let features: Vec<_> = wide
            .points
            .xy
            .iter()
            .enumerate()
            .filter_map(|(i, q)| Some((i as i64, see(&camera, &p, *q)?)))
            .collect();
        let seen = Observation::found(&wide, "image", case.size, &features).unwrap();
        let options = PlanarOptions {
            camera: Some(lens.clone()),
            ..PlanarOptions::default()
        };
        let plane = calibrate(&[seen], &options, &cancel).unwrap().calibration;
        let mapping = plane.mapping().unwrap().into_mapping();
        for diameter in [8.0, 30.0] {
            let mut errors = [0.0_f64; 3];
            let mut places = 0;
            // The middle and near the corners and sides of the image.
            for at in [
                [0.5, 0.5],
                [0.15, 0.17],
                [0.85, 0.17],
                [0.15, 0.83],
                [0.85, 0.83],
                [0.5, 0.17],
                [0.15, 0.5],
            ] {
                let image = [at[0] * 1280.0, at[1] * 960.0];
                let Ok(c) = mapping.map_within(image) else {
                    continue;
                };
                let outline: Option<Vec<[f64; 2]>> = (0..N)
                    .map(|i| {
                        let (s, k) = (std::f64::consts::TAU * i as f64 / N as f64).sin_cos();
                        let q = [c[0] + 0.5 * diameter * k, c[1] + 0.5 * diameter * s];
                        // The plane's axes are the target's.
                        let q = see(&camera, &p, q)?;
                        Some([
                            q[0] + NOISE * random.normal(),
                            q[1] + NOISE * random.normal(),
                        ])
                    })
                    .collect();
                let Some(outline) = outline else { continue };
                places += 1;
                let flat: Vec<f64> = outline.iter().flatten().copied().collect();
                let off = |d: f64| (d - diameter).abs() * 1e3;
                // Every position mapped, the circle fitted on the plane.
                let a = circle_of_points(&mapping, &flat).unwrap();
                // An ellipse fitted in the image, its outline mapped.
                let e = fit_ellipse(&outline).unwrap();
                let b = circle_of_ellipse(
                    &mapping,
                    &[
                        e.centre[0],
                        e.centre[1],
                        e.semi_major,
                        e.semi_minor,
                        e.angle,
                    ],
                )
                .unwrap();
                // A circle fitted in the image, with the scale at its centre:
                // what one would do with a pixel size.
                let n = fit_circle(&outline).unwrap();
                let j = mapping.0.jacobian(n.centre).unwrap();
                let scale = (j[0][0] * j[1][1] - j[0][1] * j[1][0]).abs().sqrt();
                let found = [2.0 * a.radius, 2.0 * b.radius, 2.0 * n.radius * scale];
                for (worst, d) in errors.iter_mut().zip(found) {
                    *worst = worst.max(off(d));
                }
            }
            assert!(places >= 4, "{name} {diameter}: {places}");
            // One pixel at the middle of the plane; a diameter from N
            // positions around it: u = 2 σ / √N.
            let j = mapping.0.jacobian([640.0, 480.0]).unwrap();
            let pixel = (j[0][0] * j[1][1] - j[0][1] * j[1][0]).abs().sqrt() * 1e3;
            let u = 2.0 * NOISE * pixel / (N as f64).sqrt();
            println!(
                "| {name} | {diameter} mm, {places} places | {:.2} | {:.2} | {:.1} | {u:.2} |",
                errors[0], errors[1], errors[2]
            );
            // The far side of a tilted plane has larger pixels.
            assert!(errors[0] < 8.0 * u, "{name} {diameter}: {errors:?} {u}");
            worst_naive = worst_naive.max(errors[2]);
        }
    }
    // What the calibration is for.
    assert!(worst_naive > 100.0, "{worst_naive}");
}
