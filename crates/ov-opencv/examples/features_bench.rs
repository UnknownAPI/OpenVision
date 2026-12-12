//! Measures feature detection and matching (docs/features.md) at 640 × 480,
//! 1920 × 1200 and 4096 × 3000: each detector on a textured synthetic
//! image, then exact matching of its strongest 2 000 descriptors against those
//! of the same image turned by 10°. Run with OpenCV:
//!
//! ```sh
//! . native/opencv/env.sh
//! cargo run --release -p ov-opencv --features native --example features_bench
//! ```
//!
//! Prints the median of five runs per case in milliseconds and the number
//! of keypoints. Synthetic images on one machine: the numbers compare
//! detectors and sizes; they are not a claim about any application.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::path::Path;
use std::time::Instant;

use ov_core::{
    CancellationToken, ExecContext, Image, Literal, NodeTypeId, PixelFormat, PortId, Registry,
    Type, TypeId, Value,
};
use ov_opencv::OpenCvExtension;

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

/// Blocks of pseudo-random gray levels with soft noise: corners and blobs
/// at every scale, deterministic.
fn texture(width: u32, height: u32) -> Image {
    let mut state = 0x2545_f491_u32;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };
    let cell = 24;
    let (cw, ch) = (width.div_ceil(cell), height.div_ceil(cell));
    let levels: Vec<u8> = (0..cw * ch).map(|_| (next() % 200 + 28) as u8).collect();
    let data = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .map(|(x, y)| {
            let base = levels[((y / cell) * cw + x / cell) as usize];
            base.saturating_add((next() % 9) as u8)
        })
        .collect();
    Image::from_vec(width, height, PixelFormat::Gray8, data).unwrap()
}

fn count(value: &Value) -> usize {
    match value {
        Value::List(l) => l.items().len(),
        other => panic!("{other:?}"),
    }
}

fn main() {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_calib::CalibrationExtension).unwrap();
    registry.load(&OpenCvExtension).unwrap();
    let detectors = [
        ("ORB", "opencv.features2d.orb", true),
        ("SIFT", "opencv.features2d.sift", true),
        ("AKAZE", "opencv.features2d.akaze", true),
        ("BRISK", "opencv.features2d.brisk", true),
        ("FAST", "opencv.features2d.fast", false),
        ("Corners", "opencv.features2d.corners", false),
    ];
    let angle = registry
        .value_from_literal(
            &Literal::Map(
                [
                    ("value".to_owned(), Literal::Float(10.0)),
                    ("unit".to_owned(), Literal::String("deg".into())),
                ]
                .into(),
            ),
            &TypeId::from_static("std.angle").into(),
        )
        .unwrap();
    println!("| Image | Detector | Keypoints | Detect (ms) | Match 2 000 against turned (ms) |");
    println!("| --- | --- | ---: | ---: | ---: |");
    for (width, height) in [(640, 480), (1920, 1200), (4096, 3000)] {
        let image = Value::Image(texture(width, height));
        let turned = out(
            &run(
                &registry,
                "std.image.rotate",
                &[("image", image.clone()), ("angle", angle.clone())],
            ),
            "image",
        );
        for (name, id, descriptors) in detectors {
            let mut found = Vec::new();
            let detect = median_ms(5, || {
                found = run(&registry, id, &[("image", image.clone())])
            });
            let keypoints = count(&out(&found, "keypoints"));
            let matching = if descriptors {
                // The strongest 2 000 of each, as a workflow selects them
                // before matching (std.features.select).
                let strongest = |outputs: &[(PortId, Value)]| {
                    let selected = run(
                        &registry,
                        "std.features.select",
                        &[
                            ("keypoints", out(outputs, "keypoints")),
                            ("descriptors", Value::some(out(outputs, "descriptors"))),
                            ("max_count", Value::Int(2000)),
                        ],
                    );
                    match out(&selected, "descriptors") {
                        Value::Optional(o) => o.value().cloned().unwrap(),
                        other => other,
                    }
                };
                let other = run(&registry, id, &[("image", turned.clone())]);
                let query = strongest(&found);
                let train = strongest(&other);
                format!(
                    "{:.1}",
                    median_ms(5, || {
                        run(
                            &registry,
                            "std.features.match",
                            &[("query", query.clone()), ("train", train.clone())],
                        );
                    })
                )
            } else {
                "—".to_owned()
            };
            println!("| {width} × {height} | {name} | {keypoints} | {detect:.1} | {matching} |");
        }
    }
}
