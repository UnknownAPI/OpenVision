//! Evaluates an edge-based matcher (OpenCV's generalized Hough transform,
//! Guil variant, with rotation) against the intensity matcher
//! `opencv.imgproc.find_pattern` (masked NCC, pyramid) on the bracket of
//! examples/industrial-localization, rendered under conditions where they
//! are expected to differ: nominal, uneven lighting, contrast reversal,
//! partial occlusion and clutter. Roadmap M6 row 38; results in
//! docs/pattern-matching.md. Run with OpenCV:
//!
//! ```sh
//! . native/opencv/env.sh
//! cargo run --release -p ov-opencv --features native --example geometric_eval
//! ```
//!
//! Synthetic images: the numbers compare methods on one machine; they are
//! not a claim about any application.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::path::Path;
use std::time::Instant;

use opencv::core::{Mat, Point, Vec4f, Vector};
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

/// A rendering condition.
#[derive(Clone, Copy)]
enum Condition {
    Nominal,
    /// Brightness from 0.45 to 1.25 across the image.
    Gradient,
    /// The bracket darker than its background.
    Reversed,
    /// A flat grey block over the bracket's leg and a third of the bar.
    Occluded,
    /// Bars and discs that are not brackets.
    Clutter,
}

fn scene(w: u32, h: u32, p: Pose, condition: Condition) -> Image {
    let mut data = vec![0u8; (w * h) as usize];
    for py in 0..h {
        for px in 0..w {
            let (cx, cy) = (f64::from(px) + 0.5, f64::from(py) + 0.5);
            let mut sum = 0.0;
            for (sx, sy) in [(-0.25, -0.25), (0.25, -0.25), (-0.25, 0.25), (0.25, 0.25)] {
                let (x, y) = (cx + sx, cy + sy);
                let mut v = 92.0 + 16.0 * (x / 11.0).sin() * (y / 13.0).cos();
                if matches!(condition, Condition::Clutter) {
                    if (x - 70.0).abs() <= 30.0 && (y - 60.0).abs() <= 6.0 {
                        v = 200.0;
                    }
                    if (x - 330.0).hypot(y - 240.0) <= 14.0 {
                        v = 205.0;
                    }
                    if (x - 90.0).abs() <= 6.0 && (y - 230.0).abs() <= 28.0 {
                        v = 210.0;
                    }
                }
                let (s, c) = p.angle.to_radians().sin_cos();
                let (dx, dy) = (x - p.x, y - p.y);
                let (u, w2) = (c * dx + s * dy, -s * dx + c * dy);
                if let Some(g) = bracket(u, w2) {
                    v = if matches!(condition, Condition::Reversed) {
                        if g > 100.0 { 20.0 } else { 160.0 }
                    } else {
                        g
                    };
                }
                if matches!(condition, Condition::Occluded) && u < -8.0 && w2.abs() < 40.0 {
                    v = 128.0;
                }
                if matches!(condition, Condition::Gradient) {
                    v *= 0.45 + 0.8 * x / f64::from(w);
                }
                sum += v;
            }
            data[(py * w + px) as usize] = (sum / 4.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    Image::from_vec(w, h, PixelFormat::Gray8, data).unwrap()
}

struct Setting {
    canny: (i32, i32),
    pos: i32,
    angle: i32,
}

/// The threshold settings tried for the generalized Hough transform.
const SETTINGS: [Setting; 4] = [
    Setting {
        canny: (30, 90),
        pos: 40,
        angle: 400,
    },
    Setting {
        canny: (30, 90),
        pos: 20,
        angle: 200,
    },
    Setting {
        canny: (50, 150),
        pos: 60,
        angle: 1000,
    },
    Setting {
        canny: (20, 60),
        pos: 100,
        angle: 2000,
    },
];

fn mat(image: &Image) -> Mat {
    lend(image, |m, _| Ok(m.try_clone().unwrap())).unwrap()
}

fn main() {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_calib::CalibrationExtension).unwrap();
    registry.load(&OpenCvExtension).unwrap();
    let model = train(&registry);
    let template = match field(&model, "template") {
        Value::Image(t) => t,
        _ => unreachable!(),
    };
    let truth = Pose {
        x: 241.6,
        y: 132.3,
        angle: 33.0,
    };
    println!(
        "| Condition | Method | Found | Position error | Angle error | Score / votes | Median ms |"
    );
    println!("| --- | --- | --- | --- | --- | --- | --- |");
    for (label, condition) in [
        ("nominal", Condition::Nominal),
        ("uneven lighting", Condition::Gradient),
        ("contrast reversed", Condition::Reversed),
        ("occluded (about 40 %)", Condition::Occluded),
        ("clutter", Condition::Clutter),
    ] {
        let image = scene(400, 300, truth, condition);
        // Intensity: find_pattern, -180..180 by 1 deg, default pyramid.
        let inputs = [
            ("image", Value::Image(image.clone())),
            ("model", model.clone()),
            ("min_angle", Value::Float(-180.0)),
            ("max_angle", Value::Float(180.0)),
            ("angle_step", Value::Float(1.0)),
            ("min_score", Value::Float(0.5)),
        ];
        let mut best = Value::Bool(false);
        let ms = median_ms(3, || {
            best = out(
                &run(&registry, "opencv.imgproc.find_pattern", &inputs),
                "best",
            );
        });
        match &best {
            Value::Optional(o) if o.value().is_some() => {
                let m = o.value().unwrap();
                let p = field(m, "position");
                let e = (num(&field(&p, "x")) - truth.x).hypot(num(&field(&p, "y")) - truth.y);
                let a = (num(&field(m, "angle")) - truth.angle).abs();
                println!(
                    "| {label} | NCC (find_pattern) | {} | {e:.2} px | {a:.2}° | {:.3} | {ms:.1} |",
                    if e < 2.0 && a < 2.0 {
                        "yes"
                    } else {
                        "wrong place"
                    },
                    num(&field(m, "score"))
                );
            }
            _ => println!(
                "| {label} | NCC (find_pattern) | no (score < 0.5) | — | — | — | {ms:.1} |"
            ),
        }
        // Edges: generalized Hough (Guil), template centre at the origin,
        // with each of the threshold settings of the sweep.
        let src = mat(&image);
        let tmpl = mat(&template);
        for setting in SETTINGS {
            let mut found: Vector<Vec4f> = Vector::new();
            let mut votes = Mat::default();
            let ms = median_ms(3, || {
                let mut guil = imgproc::create_generalized_hough_guil().unwrap();
                guil.set_min_angle(0.0).unwrap();
                guil.set_max_angle(360.0).unwrap();
                guil.set_angle_step(1.0).unwrap();
                guil.set_min_scale(0.95).unwrap();
                guil.set_max_scale(1.05).unwrap();
                guil.set_scale_step(0.05).unwrap();
                guil.set_scale_thresh(100).unwrap();
                guil.set_canny_low_thresh(setting.canny.0).unwrap();
                guil.set_canny_high_thresh(setting.canny.1).unwrap();
                guil.set_pos_thresh(setting.pos).unwrap();
                guil.set_angle_thresh(setting.angle).unwrap();
                guil.set_template(&tmpl, Point::new(38, 38)).unwrap();
                found = Vector::new();
                guil.detect(&src, &mut found, &mut votes).unwrap();
            });
            let name = format!(
                "Guil, Canny {}/{}, position {}, angle {}",
                setting.canny.0, setting.canny.1, setting.pos, setting.angle
            );
            if found.is_empty() {
                println!("| {label} | {name} | no | — | — | — | {ms:.1} |");
                continue;
            }
            // The strongest position vote.
            let mut best = (0usize, -1i32);
            for i in 0..found.len() {
                let v = votes
                    .at_2d::<opencv::core::Vec3i>(0, i as i32)
                    .map(|v| v[0])
                    .unwrap_or(0);
                if v > best.1 {
                    best = (i, v);
                }
            }
            let f = found.get(best.0).unwrap();
            // Pixel centre convention: OpenCV coordinates are ours − 0.5.
            let (x, y) = (f64::from(f[0]) + 0.5, f64::from(f[1]) + 0.5);
            let e = (x - truth.x).hypot(y - truth.y);
            let mut a = (f64::from(f[3]) - truth.angle).rem_euclid(360.0);
            if a > 180.0 {
                a = 360.0 - a;
            }
            println!(
                "| {label} | {name} | {} ({} candidates) | {e:.2} px | {a:.2}° | {} | {ms:.1} |",
                if e < 2.0 && a < 2.0 {
                    "yes"
                } else if e < 5.0 && a < 5.0 {
                    "roughly"
                } else {
                    "wrong place"
                },
                found.len(),
                best.1
            );
        }
    }
}
