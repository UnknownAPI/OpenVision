//! Measurements for `docs/benchmark-results.md` (Milestone 7: calibration
//! and physical measurement) at 640 × 480, 1920 × 1200 and 4096 × 3000.
//!
//! ```sh
//! cargo run --release -p ov-cli --example m7_bench                  # all
//! cargo run --release -p ov-cli --example m7_bench -- 4096x3000     # one size
//! ```
//!
//! Every node is run through the public registry without an engine around
//! it. `cold` is the first run in the process, the others are over the runs
//! after it. Simulated pictures: exact truth, no claim about a real camera.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

use ov_calib::camera::{Camera, CameraModel, Pose3d, Vector3, rotation};
use ov_calib::draw::{Exposure, printable, simulate};
use ov_calib::observation::Observation;
use ov_calib::record::{Length, Part, Points};
use ov_calib::target::{Target, TargetKind};
use ov_core::{
    CancellationToken, ExecContext, Image, Literal, MappingValue, NodeTypeId, PixelFormat, PortId,
    Registry, Type, TypeId, Value,
};

type Outputs = BTreeMap<String, Value>;

/// A node with its inputs, ready to be run again and again.
struct Bench<'a> {
    registry: &'a Registry,
    node: &'static str,
    inputs: Vec<(PortId, Value)>,
    types: Vec<(PortId, Type)>,
}

impl<'a> Bench<'a> {
    fn new(registry: &'a Registry, node: &'static str, given: &[(&str, Value)]) -> Self {
        let d = &registry
            .node(&NodeTypeId::from_static(node))
            .unwrap()
            .definition;
        for (name, _) in given {
            assert!(d.input(name).is_some(), "{node} has no input {name}");
        }
        let inputs = d
            .inputs
            .iter()
            .map(|i| {
                let v = match given.iter().find(|(n, _)| *n == i.id.as_str()) {
                    Some((_, v)) => registry.coerce(v.clone(), &i.ty).unwrap(),
                    None => registry
                        .value_from_literal(i.default.as_ref().unwrap(), &i.ty)
                        .unwrap(),
                };
                (i.id.clone(), v)
            })
            .collect();
        let types = d
            .outputs
            .iter()
            .map(|o| (o.id.clone(), o.ty.clone()))
            .collect();
        Self {
            registry,
            node,
            inputs,
            types,
        }
    }

    fn run(&self) -> Outputs {
        let mut out = Vec::new();
        let cancel = CancellationToken::new();
        let mut ctx = ExecContext::new(&self.inputs, &mut out, &cancel, Path::new("."))
            .with_output_types(&self.types);
        self.registry
            .node(&NodeTypeId::from_static(self.node))
            .unwrap()
            .factory
            .create()
            .unwrap()
            .execute(&mut ctx)
            .unwrap_or_else(|e| panic!("{}: {e}", self.node));
        out.into_iter()
            .map(|(k, v)| (k.as_str().to_owned(), v))
            .collect()
    }

    /// One row of the table.
    fn time(&self, what: &str, runs: usize) -> Outputs {
        let start = Instant::now();
        let outputs = self.run();
        let cold = start.elapsed().as_secs_f64() * 1e3;
        row(what, cold, runs, || {
            self.run();
        });
        outputs
    }
}

fn row(what: &str, cold: f64, runs: usize, mut work: impl FnMut()) {
    let mut t: Vec<f64> = (0..runs)
        .map(|_| {
            let start = Instant::now();
            work();
            start.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    t.sort_by(f64::total_cmp);
    let mean = t.iter().sum::<f64>() / runs as f64;
    let sd = (t.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (runs - 1) as f64).sqrt();
    // Nearest rank, as `ov bench`.
    let p95 = t[((0.95 * runs as f64).ceil() as usize).clamp(1, runs) - 1];
    let s = |x: f64| {
        if x < 0.1 {
            format!("{x:.4}")
        } else if x < 10.0 {
            format!("{x:.2}")
        } else {
            format!("{x:.1}")
        }
    };
    println!(
        "| {what} | {} | {} | {} | {} | {runs} |",
        s(cold),
        s(t[runs / 2]),
        s(p95),
        s(sd)
    );
}

fn pose(turn: [f64; 3], shift: [f64; 2]) -> Pose3d {
    let r = rotation([turn[0], 0.0, 0.0])
        * rotation([0.0, turn[1], 0.0])
        * rotation([0.0, 0.0, turn[2]]);
    let t = Vector3::new(shift[0], shift[1], 150.0) - r * Vector3::new(32.0, 24.0, 0.0);
    Pose3d::new("target", "camera", &r, &t, Length::mm(1.0))
}

fn mm(registry: &Registry, value: f64) -> Value {
    registry
        .value_from_literal(
            &Literal::Map(
                [
                    ("value".to_owned(), Literal::Float(value)),
                    ("unit".to_owned(), Literal::String("mm".into())),
                ]
                .into(),
            ),
            &TypeId::from_static("std.length").into(),
        )
        .unwrap()
}

fn observations(items: Vec<Value>) -> Value {
    Value::list(TypeId::from_static("calib.observation").into(), items).unwrap()
}

/// Root mean square and largest error of the board's rows (64 mm) and
/// columns (48 mm), given where its corners are on the plane.
fn span_errors(board: &Target, ids: &[i64], at: &[[f64; 2]]) -> (f64, f64) {
    let place: BTreeMap<i64, [f64; 2]> = ids.iter().copied().zip(at.iter().copied()).collect();
    let mut errors = Vec::new();
    for (i, p) in ids.iter().map(|i| (*i, board.position(*i).unwrap())) {
        for (j, q) in ids.iter().map(|i| (*i, board.position(*i).unwrap())) {
            let span = (q[0] - p[0], q[1] - p[1]);
            if span != (64.0, 0.0) && span != (0.0, 48.0) {
                continue;
            }
            let (a, b) = (place[&i], place[&j]);
            errors.push((a[0] - b[0]).hypot(a[1] - b[1]) - span.0 - span.1);
        }
    }
    let rms = (errors.iter().map(|e| e * e).sum::<f64>() / errors.len() as f64).sqrt();
    let max = errors.iter().fold(0.0_f64, |m, e| m.max(e.abs()));
    (rms, max)
}

fn size(registry: &Registry, width: u32, height: u32) {
    let (w, h) = (f64::from(width), f64::from(height));
    let cancel = CancellationToken::new();
    let board = printable(
        "bench",
        TargetKind::Checkerboard,
        9,
        7,
        Length::mm(8.0),
        None,
        "",
    )
    .unwrap();
    let f = 1.125 * w;
    let truth = Camera::pinhole([width, height], f, 1.005 * f, 0.5125 * w, 0.49 * h)
        .with_distortion(CameraModel::Brown, &[-0.18, 0.05, 0.001, -0.0005, 0.0]);
    let shoot = |p: &Pose3d, seed: u64| -> Image {
        let e = Exposure {
            noise: 0.005,
            seed,
            ..Exposure::default()
        };
        simulate(&board, &truth, p, &e, &cancel).unwrap()
    };
    let runs = if width > 4000 { 15 } else { 40 };

    println!("\n### {width} × {height}\n");
    println!("| Operation | Cold (ms) | Median (ms) | p95 (ms) | Std dev (ms) | Runs |");
    println!("| --- | ---: | ---: | ---: | ---: | ---: |");

    let plane = pose([0.3, 0.1, 0.05], [0.0, 0.0]);
    let image = Value::Image(shoot(&plane, 1));
    let target = board.to_value();
    let detect = |image: &Value, view: &str| {
        Bench::new(
            registry,
            "calib.target.detect",
            &[
                ("image", image.clone()),
                ("target", target.clone()),
                ("view", Value::String(view.into())),
            ],
        )
    };
    let seen =
        detect(&image, "plane").time("detect a 9 × 7 checkerboard", runs)["observation"].clone();
    // The other targets, at the same place.
    for (what, kind, feature, dictionary) in [
        (
            "detect a 9 × 7 circle grid",
            TargetKind::CircleGrid,
            4.0,
            "",
        ),
        (
            "detect a 9 × 7 ChArUco board",
            TargetKind::Charuco,
            6.0,
            "DICT_4X4_100",
        ),
    ] {
        let other = printable(
            "other",
            kind,
            9,
            7,
            Length::mm(8.0),
            Some(Length::mm(feature)),
            dictionary,
        )
        .unwrap();
        let exposure = Exposure {
            noise: 0.005,
            ..Exposure::default()
        };
        let picture = simulate(&other, &truth, &plane, &exposure, &cancel).unwrap();
        let found = Bench::new(
            registry,
            "calib.target.detect",
            &[
                ("image", Value::Image(picture)),
                ("target", other.to_value()),
            ],
        )
        .time(what, runs);
        assert!(matches!(found["found"], Value::Bool(true)), "{what}");
    }
    let views: Vec<Value> = [
        ([0.5, 0.0, 0.1], [8.0, 0.0]),
        ([-0.5, 0.1, 0.0], [-8.0, 0.0]),
        ([0.0, 0.5, -0.2], [0.0, 6.0]),
        ([0.1, -0.5, 0.2], [0.0, -6.0]),
        ([0.35, 0.35, 0.8], [0.0, 0.0]),
        ([-0.35, 0.35, 1.5], [4.0, 0.0]),
        ([0.2, 0.0, 0.1], [14.0, 8.0]),
        ([0.0, 0.2, -0.1], [-14.0, -8.0]),
        ([-0.2, -0.2, 3.1], [12.0, -8.0]),
    ]
    .iter()
    .enumerate()
    .map(|(i, (turn, shift))| {
        let picture = Value::Image(shoot(&pose(*turn, *shift), i as u64 + 2));
        detect(&picture, &format!("v{i}")).run()["observation"].clone()
    })
    .chain([seen.clone()])
    .collect();
    let camera = Bench::new(
        registry,
        "calib.camera.estimate",
        &[("views", observations(views))],
    )
    .time("estimate the camera from 10 views", runs)["calibration"]
        .clone();
    Bench::new(
        registry,
        "calib.pose.estimate",
        &[("view", seen.clone()), ("camera", camera.clone())],
    )
    .time("pose of the board from that camera", runs);
    let plane_calibration = Bench::new(
        registry,
        "calib.planar.estimate",
        &[
            ("views", observations(vec![seen])),
            ("camera", Value::some(camera.clone())),
            // So that the moved board below lies in the valid region.
            ("margin", Value::Float(0.15 * w)),
        ],
    )
    .time("estimate the plane with that camera", runs)["calibration"]
        .clone();
    let mapping = MappingValue::of(&plane_calibration, registry).unwrap();

    // Positions and measurements: independent of the image's size.
    let middle = [0.5 * w, 0.5 * h];
    let spread: Vec<[f64; 2]> = (0..1000)
        .map(|i| {
            let a = f64::from(i) * 2.399_963;
            let r = 0.15 * h * (f64::from(i) / 1000.0).sqrt();
            [middle[0] + r * a.cos(), middle[1] + r * a.sin()]
        })
        .collect();
    let to_points = |p: &[[f64; 2]]| Points::new("image", p.to_vec()).to_value();
    Bench::new(
        registry,
        "std.mapping.map_points",
        &[
            ("mapping", plane_calibration.clone()),
            ("points", to_points(&spread)),
        ],
    )
    .time("map 1 000 positions to the plane", 200);
    let sigma = Value::some(Value::Float(0.05));
    let circle = |propagation: &str, trials: i64| {
        let outline: Vec<[f64; 2]> = (0..64)
            .map(|i| {
                let a = f64::from(i) * std::f64::consts::TAU / 64.0;
                [middle[0] + 0.1 * h * a.cos(), middle[1] + 0.1 * h * a.sin()]
            })
            .collect();
        let ty = TypeId::from_static("calib.propagation").into();
        Bench::new(
            registry,
            "calib.measure.circle",
            &[
                ("mapping", plane_calibration.clone()),
                ("points", to_points(&outline)),
                ("sigma", sigma.clone()),
                (
                    "propagation",
                    registry
                        .value_from_literal(&Literal::String(propagation.into()), &ty)
                        .unwrap(),
                ),
                ("trials", Value::Int(trials)),
            ],
        )
    };
    circle("none", 1).time("diameter from 64 positions, no uncertainty", 200);
    circle("linear", 1).time("the same, linear propagation", 200);
    circle("monte_carlo", 10_000).time("the same, Monte Carlo, 10 000 trials", 10);

    // Areas: a disc of a fifth of the image's height, and 100 small ones.
    let disc = |discs: &[([f64; 2], f64)]| -> Image {
        let mut data = vec![0u8; width as usize * height as usize];
        for ([cx, cy], r) in discs {
            for y in (cy - r) as usize..(cy + r) as usize {
                for x in (cx - r) as usize..(cx + r) as usize {
                    if (x as f64 + 0.5 - cx).hypot(y as f64 + 0.5 - cy) <= *r {
                        data[y * width as usize + x] = 255;
                    }
                }
            }
        }
        Image::from_vec(width, height, PixelFormat::Gray8, data).unwrap()
    };
    let one = disc(&[(middle, 0.2 * h)]);
    Bench::new(
        registry,
        "calib.measure.mask_area",
        &[
            ("mask", Value::Image(one)),
            ("mapping", plane_calibration.clone()),
            ("sigma", sigma.clone()),
        ],
    )
    .time("area of a mask (a disc of 0.4 × the height)", runs);

    // The corrected image.
    let view = Bench::new(
        registry,
        "calib.view.plane",
        &[
            ("calibration", plane_calibration.clone()),
            (
                "pixel_size",
                // About one pixel of the plane for one of the image.
                Value::some(mm(registry, 150.0 / f)),
            ),
        ],
    )
    .run();
    let grid: Vec<(&str, Value)> = ["mapping", "width", "height", "origin_x", "origin_y", "step"]
        .map(|k| (k, view[k].clone()))
        .into();
    let mut table = grid.clone();
    table.push(("like", image.clone()));
    let table = Bench::new(registry, "std.image.remap_table", &table)
        .time("compute a rectification table", runs)["table"]
        .clone();
    let remap = [("image", image.clone()), ("table", table)];
    let rectified = Bench::new(registry, "std.image.remap", &remap)
        .time("rectify with the table", runs)["image"]
        .clone();
    let mut warp = grid.clone();
    warp.push(("image", image.clone()));
    Bench::new(registry, "std.image.warp", &warp).time("both in one step", runs);
    // A twentieth of the area, around the middle.
    let mut part = grid.clone();
    for (k, v) in &mut part {
        let number = |v: &Value| match v {
            Value::Int(n) => *n as f64,
            Value::Float(x) => *x,
            other => panic!("{other:?}"),
        };
        let (side, start) = match *k {
            "width" | "origin_x" => ("width", "origin_x"),
            "height" | "origin_y" => ("height", "origin_y"),
            _ => continue,
        };
        let (all, step) = (number(&view[side]), number(&view["step"]));
        let some = (all / 20f64.sqrt()).round();
        *v = if *k == side {
            Value::Int(some as i64)
        } else {
            Value::Float(number(&view[start]) + step * ((all - some) / 2.0).round())
        };
    }
    part.push(("image", image.clone()));
    Bench::new(registry, "std.image.warp", &part).time("rectify a twentieth of it", runs);
    let flat = Bench::new(
        registry,
        "calib.view.undistorted",
        &[("calibration", camera.clone())],
    )
    .run();
    let mut undistort: Vec<(&str, Value)> =
        ["mapping", "width", "height", "origin_x", "origin_y", "step"]
            .map(|k| (k, flat[k].clone()))
            .into();
    undistort.push(("image", image.clone()));
    Bench::new(registry, "std.image.warp", &undistort).time("undistort the image", runs);
    Bench::new(
        registry,
        "std.mapping.map_points",
        &[
            ("mapping", flat["mapping"].clone()),
            ("points", to_points(&spread)),
        ],
    )
    .time("undistort 1 000 positions", 200);
    let Value::Image(r) = &rectified else {
        panic!("no image")
    };
    println!(
        "\nThe rectified image has {} × {} pixels.",
        r.width(),
        r.height()
    );

    // Positions found in the raw image and mapped, against positions found in
    // the rectified image; on a board moved over the plane, whose rows are
    // 64 mm and columns 48 mm long whatever its place.
    let other = {
        let r = plane.r() * rotation([0.0, 0.0, 0.12]);
        let t = plane.r() * Vector3::new(4.0, -3.0, 0.0) + plane.t();
        Pose3d::new("target", "camera", &r, &t, Length::mm(1.0))
    };
    let picture = Value::Image(shoot(&other, 99));
    let raw = detect(&picture, "other");
    let direct = || {
        let o = Observation::from_value(&raw.run()["observation"]).unwrap();
        let at: Vec<[f64; 2]> = o
            .image_points
            .xy
            .iter()
            .map(|p| mapping.map_position(*p, true).unwrap())
            .collect();
        (o.ids, at)
    };
    let mut warp = grid;
    warp.push(("image", picture.clone()));
    let warp = Bench::new(registry, "std.image.warp", &warp);
    let resampled = || {
        let flat = warp.run()["image"].clone();
        let Value::Image(i) = &flat else {
            panic!("no image")
        };
        let spatial = i.spatial().clone();
        let o = Observation::from_value(&detect(&flat, "flat").run()["observation"]).unwrap();
        // Positions come in pixels of the image; its frame is the plane.
        let frame = &spatial.frame;
        let at: Vec<[f64; 2]> = if **frame == *mapping.info().to {
            o.image_points.xy.clone()
        } else {
            panic!("the rectified image is in frame {frame}, not on the plane")
        };
        (o.ids, at)
    };
    println!(
        "\n| From picture to corners on the plane | Median (ms) | RMS error of 64 and 48 mm spans (µm) | Largest (µm) | Corners |"
    );
    println!("| --- | ---: | ---: | ---: | ---: |");
    for (name, work) in [
        (
            "detect in the raw image, map the positions",
            &direct as &dyn Fn() -> (Vec<i64>, Vec<[f64; 2]>),
        ),
        ("rectify the image, detect there", &resampled),
    ] {
        let (ids, at) = work();
        let mut t: Vec<f64> = (0..runs)
            .map(|_| {
                let start = Instant::now();
                work();
                start.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        t.sort_by(f64::total_cmp);
        let (rms, max) = span_errors(&board, &ids, &at);
        println!(
            "| {name} | {:.1} | {:.2} | {:.2} | {} |",
            t[runs / 2],
            rms * 1e3,
            max * 1e3,
            ids.len()
        );
    }
}

fn main() {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_calib::CalibrationExtension).unwrap();
    let chosen = std::env::args().nth(1);
    for (w, h) in [(640, 480), (1920, 1200), (4096, 3000)] {
        if chosen.as_ref().is_none_or(|c| *c == format!("{w}x{h}")) {
            size(&registry, w, h);
        }
    }
}
