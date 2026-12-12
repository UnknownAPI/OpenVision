//! Measures pattern matching (docs/pattern-matching.md): the exhaustive
//! search against the pyramid search, on the example's 400 × 300 image size
//! and on 4K (3840 × 2160), with the position and angle errors against the
//! rendered ground truth, and one direct `cv::matchTemplate` call for the
//! native cost of a single pose. Run with OpenCV:
//!
//! ```sh
//! . native/opencv/env.sh
//! cargo run --release -p ov-opencv --features native --example pattern_bench
//! ```
//!
//! Prints the median of the runs per case, in milliseconds. Synthetic
//! images: the numbers compare paths on one machine; they are not a claim
//! about any application.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::path::Path;
use std::time::Instant;

use opencv::core::Mat;
use opencv::imgproc;
use opencv::prelude::*;
use ov_core::{
    CancellationToken, ExecContext, Image, NodeTypeId, PixelFormat, PortId, Registry, Type, TypeId,
    Value,
};
use ov_opencv::OpenCvExtension;
use ov_opencv::interop::lend;

fn median_ms(runs: usize, mut work: impl FnMut()) -> f64 {
    let mut times: Vec<f64> = (0..runs)
        .map(|_| {
            let start = Instant::now();
            work();
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    times.sort_by(f64::total_cmp);
    times[runs / 2]
}

fn run(registry: &Registry, node: &str, inputs: &[(&str, Value)]) -> Vec<(PortId, Value)> {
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
    let mut ctx =
        ExecContext::new(&values, &mut outputs, &cancel, Path::new(".")).with_output_types(&types);
    instance.execute(&mut ctx).unwrap();
    outputs
}

fn out(outputs: &[(PortId, Value)], port: &str) -> Value {
    outputs
        .iter()
        .find(|(p, _)| p.as_str() == port)
        .unwrap()
        .1
        .clone()
}

fn field(value: &Value, name: &str) -> Value {
    value.as_struct().unwrap().field(name).unwrap().clone()
}

fn num(value: &Value) -> f64 {
    match value {
        Value::Float(v) => *v,
        Value::Int(v) => *v as f64,
        Value::Quantity(q) => q.magnitude(),
        other => panic!("not a number: {other:?}"),
    }
}

/// The bracket of examples/industrial-localization in its own frame.
fn bracket(u: f64, v: f64) -> Option<f64> {
    if (u - 16.0).hypot(v) <= 4.5 {
        Some(35.0)
    } else if (u.abs() <= 32.0 && v.abs() <= 7.0)
        || ((-32.0..=-20.0).contains(&u) && v > 7.0 && v <= 28.0)
    {
        Some(215.0)
    } else {
        None
    }
}

#[derive(Clone, Copy)]
struct Pose {
    x: f64,
    y: f64,
    angle: f64,
}

fn render(w: u32, h: u32, poses: &[Pose]) -> Image {
    let mut data = vec![0u8; (w * h) as usize];
    for py in 0..h {
        for px in 0..w {
            let (cx, cy) = (f64::from(px) + 0.5, f64::from(py) + 0.5);
            let mut sum = 0.0;
            for (sx, sy) in [(-0.25, -0.25), (0.25, -0.25), (-0.25, 0.25), (0.25, 0.25)] {
                let (x, y) = (cx + sx, cy + sy);
                let mut v = 92.0 + 16.0 * (x / 11.0).sin() * (y / 13.0).cos();
                for p in poses {
                    // Only near the part.
                    if (x - p.x).abs() > 50.0 || (y - p.y).abs() > 50.0 {
                        continue;
                    }
                    let (s, c) = p.angle.to_radians().sin_cos();
                    let (dx, dy) = (x - p.x, y - p.y);
                    if let Some(g) = bracket(c * dx + s * dy, -s * dx + c * dy) {
                        v = g;
                    }
                }
                sum += v;
            }
            data[(py * w + px) as usize] = (sum / 4.0).round() as u8;
        }
    }
    Image::from_vec(w, h, PixelFormat::Gray8, data).unwrap()
}

fn train(registry: &Registry) -> Value {
    let reference = render(
        260,
        220,
        &[Pose {
            x: 120.0,
            y: 100.0,
            angle: 0.0,
        }],
    );
    let literal: ov_core::Literal = ov_core::serde_json::from_value(ov_core::serde_json::json!({
        "center": {"x": 120.0, "y": 100.0, "frame": "image"}, "width": 76.0, "height": 76.0
    }))
    .unwrap();
    let region = registry
        .value_from_literal(&literal, &TypeId::from_static("std.rectangle").into())
        .unwrap();
    let o = run(
        registry,
        "std.pattern.train",
        &[
            ("image", Value::Image(reference)),
            ("region", region),
            ("name", Value::String("bracket".into())),
            ("frame", Value::String("bracket".into())),
        ],
    );
    out(&o, "model")
}

struct Case {
    name: &'static str,
    image: Image,
    truth: Vec<Pose>,
    min_angle: f64,
    max_angle: f64,
    levels: i64,
    runs: usize,
}

fn measure(registry: &Registry, model: &Value, case: &Case) {
    let inputs = [
        ("image", Value::Image(case.image.clone())),
        ("model", model.clone()),
        ("min_angle", Value::Float(case.min_angle)),
        ("max_angle", Value::Float(case.max_angle)),
        ("angle_step", Value::Float(1.0)),
        ("max_matches", Value::Int(case.truth.len() as i64)),
        ("max_poses", Value::Int(100_000)),
        ("levels", Value::Int(case.levels)),
    ];
    let mut found = Value::Bool(false);
    let ms = median_ms(case.runs, || {
        found = out(
            &run(registry, "opencv.imgproc.find_pattern", &inputs),
            "matches",
        );
    });
    let matches = found.as_list().unwrap().items().to_vec();
    let (mut worst_px, mut worst_deg) = (0.0f64, 0.0f64);
    let mut missed = 0;
    for t in &case.truth {
        let near = matches.iter().find(|m| {
            let p = field(m, "position");
            (num(&field(&p, "x")) - t.x).hypot(num(&field(&p, "y")) - t.y) < 5.0
        });
        match near {
            Some(m) => {
                let p = field(m, "position");
                worst_px =
                    worst_px.max((num(&field(&p, "x")) - t.x).hypot(num(&field(&p, "y")) - t.y));
                worst_deg = worst_deg.max((num(&field(m, "angle")) - t.angle).abs());
            }
            None => missed += 1,
        }
    }
    println!(
        "| {} | {}×{} | {}…{}° by 1° | {} | {:.1} | {}/{} | {:.3} | {:.3} |",
        case.name,
        case.image.width(),
        case.image.height(),
        case.min_angle,
        case.max_angle,
        if case.levels < 0 {
            "auto".to_owned()
        } else {
            case.levels.to_string()
        },
        ms,
        case.truth.len() - missed,
        case.truth.len(),
        worst_px,
        worst_deg,
    );
}

fn main() {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_calib::CalibrationExtension).unwrap();
    registry.load(&OpenCvExtension).unwrap();
    let model = train(&registry);

    let small_truth = vec![Pose {
        x: 241.6,
        y: 132.3,
        angle: 33.0,
    }];
    let small = render(400, 300, &small_truth);
    let big_truth = vec![
        Pose {
            x: 612.4,
            y: 402.7,
            angle: 12.0,
        },
        Pose {
            x: 1903.2,
            y: 1177.6,
            angle: -64.0,
        },
        Pose {
            x: 3150.8,
            y: 512.3,
            angle: 141.0,
        },
        Pose {
            x: 2433.5,
            y: 1820.1,
            angle: -158.0,
        },
    ];
    let start = Instant::now();
    let big = render(3840, 2160, &big_truth);
    println!(
        "rendered 4K in {:.0} ms",
        start.elapsed().as_secs_f64() * 1000.0
    );

    println!("| Case | Image | Angles | Levels | Median ms | Found | Worst px | Worst ° |");
    println!("| --- | --- | --- | --- | --- | --- | --- | --- |");
    let cases = [
        Case {
            name: "example size, exhaustive",
            image: small.clone(),
            truth: small_truth.clone(),
            min_angle: -90.0,
            max_angle: 90.0,
            levels: 0,
            runs: 3,
        },
        Case {
            name: "example size, pyramid",
            image: small.clone(),
            truth: small_truth.clone(),
            min_angle: -90.0,
            max_angle: 90.0,
            levels: -1,
            runs: 5,
        },
        Case {
            name: "example size, full turn",
            image: small,
            truth: small_truth,
            min_angle: -180.0,
            max_angle: 180.0,
            levels: -1,
            runs: 5,
        },
        Case {
            name: "4K, exhaustive, narrow",
            image: big.clone(),
            truth: vec![big_truth[0]],
            min_angle: 10.0,
            max_angle: 14.0,
            levels: 0,
            runs: 3,
        },
        Case {
            name: "4K, pyramid, narrow",
            image: big.clone(),
            truth: vec![big_truth[0]],
            min_angle: 10.0,
            max_angle: 14.0,
            levels: -1,
            runs: 3,
        },
        Case {
            name: "4K, pyramid, full turn",
            image: big.clone(),
            truth: big_truth.clone(),
            min_angle: -180.0,
            max_angle: 180.0,
            levels: -1,
            runs: 3,
        },
        Case {
            name: "4K, 3 levels, full turn",
            image: big,
            truth: big_truth,
            min_angle: -180.0,
            max_angle: 180.0,
            levels: 3,
            runs: 3,
        },
    ];
    for case in &cases {
        measure(&registry, &model, case);
    }

    // The native cost of one pose: one masked and one plain matchTemplate of
    // the 76 × 76 template over the 4K image.
    let template = match field(&model, "template") {
        Value::Image(t) => t,
        _ => unreachable!(),
    };
    let image = cases[5].image.clone();
    let to_mat = |i: &Image| lend(i, |m, _| Ok(m.try_clone().unwrap())).unwrap();
    let (src, tmpl) = (to_mat(&image), to_mat(&template));
    let mask = Mat::new_rows_cols_with_default(
        tmpl.rows(),
        tmpl.cols(),
        opencv::core::CV_8UC1,
        255.0.into(),
    )
    .unwrap();
    for (label, use_mask) in [("plain", false), ("masked", true)] {
        let ms = median_ms(3, || {
            let mut result = Mat::default();
            if use_mask {
                imgproc::match_template(&src, &tmpl, &mut result, imgproc::TM_CCOEFF_NORMED, &mask)
                    .unwrap();
            } else {
                imgproc::match_template_def(&src, &tmpl, &mut result, imgproc::TM_CCOEFF_NORMED)
                    .unwrap();
            }
        });
        println!("direct cv::matchTemplate, {label}, 4K, one pose: {ms:.1} ms");
    }
}
