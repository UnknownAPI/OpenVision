//! Measurements for `docs/benchmark-results.md` (Milestone 4: spatial
//! operations).
//!
//! ```sh
//! cargo run --release -p ov-cli --example m4_bench
//! ```
//!
//! Prints one Markdown table. Every figure is the median of the measured
//! repetitions, after a tenth as many unmeasured ones. Each operation runs
//! as a workflow of one node (plus what feeds it), so the figures include
//! the engine's per-node cost, measured in the first row.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ov_core::{Image, InterfaceId, PixelFormat, Registry, Value};
use ov_engine::{Executor, RunOptions, RunStatus, Workflow, compile};
use serde_json::json;

fn registry() -> Registry {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_ext_example::ExampleExtension).unwrap();
    registry
        .load(&ov_ext_example::ExampleSpatialExtension)
        .unwrap();
    registry
}

fn median(repetitions: usize, mut work: impl FnMut()) -> Duration {
    for _ in 0..(repetitions / 10).max(1) {
        work();
    }
    let mut samples: Vec<Duration> = (0..repetitions)
        .map(|_| {
            let started = Instant::now();
            work();
            started.elapsed()
        })
        .collect();
    samples.sort();
    samples[samples.len() / 2]
}

fn show(duration: Duration) -> String {
    let nanos = duration.as_nanos() as f64;
    if nanos < 1_000.0 {
        format!("{nanos:.0} ns")
    } else if nanos < 1_000_000.0 {
        format!("{:.2} µs", nanos / 1e3)
    } else {
        format!("{:.2} ms", nanos / 1e6)
    }
}

fn workflow(value: serde_json::Value) -> Workflow {
    let mut document =
        json!({"format": "openvision.workflow", "format_version": 3, "name": "bench"});
    for (key, part) in value.as_object().unwrap() {
        document[key] = part.clone();
    }
    Workflow::from_json(&document.to_string()).unwrap()
}

/// Runs a workflow `repetitions` times with `inputs` and returns the median.
fn time(
    registry: &Registry,
    workflow: &Workflow,
    inputs: &BTreeMap<InterfaceId, Value>,
    base: &Path,
    repetitions: usize,
) -> Duration {
    let compiled = compile(workflow, registry);
    let plan = compiled
        .plan
        .unwrap_or_else(|| panic!("{:?}", compiled.diagnostics));
    let mut executor = Executor::new(plan).unwrap();
    let options = RunOptions {
        base_dir: base.to_path_buf(),
        ..RunOptions::default()
    };
    median(repetitions, || {
        let report = executor.run(inputs, &options);
        assert_eq!(report.status, RunStatus::Completed, "{report:?}");
    })
}

fn image_input(image: Image) -> BTreeMap<InterfaceId, Value> {
    [(InterfaceId::new("image").unwrap(), Value::Image(image))]
        .into_iter()
        .collect()
}

fn blank(size: u32) -> Image {
    Image::from_vec(
        size,
        size,
        PixelFormat::Gray8,
        vec![255; (size * size) as usize],
    )
    .unwrap()
}

/// A bar with a block on one side, `scale` times the example's part, at
/// the centre of a square image, turned by 30°.
fn part(size: u32, scale: f64) -> Image {
    let (sin, cos) = 30f64.to_radians().sin_cos();
    let centre = f64::from(size) / 2.0;
    let mut data = vec![0u8; (size * size) as usize];
    for j in 0..size {
        for i in 0..size {
            let (dx, dy) = (f64::from(i) + 0.5 - centre, f64::from(j) + 0.5 - centre);
            let (u, v) = (
                (dx * cos + dy * sin) / scale,
                (-dx * sin + dy * cos) / scale,
            );
            let bar = u.abs() <= 20.0 && v.abs() <= 6.0;
            let block = (8.0..=20.0).contains(&u) && (6.0..=18.0).contains(&v);
            if bar || block {
                data[(j * size + i) as usize] = 255;
            }
        }
    }
    Image::from_vec(size, size, PixelFormat::Gray8, data).unwrap()
}

/// `node(image, roi = variable roi)` with a region variable of `ty`.
fn region_workflow(node: &str, ty: &str, value: serde_json::Value) -> Workflow {
    workflow(json!({
        "inputs": {"image": {"type": "core.image"}},
        "variables": {"roi": {"type": ty, "scope": "configuration", "value": value}},
        "outputs": {},
        "nodes": {"n": {"type": node, "type_version": 1,
                        "inputs": {"image": {"input": "image"}, "roi": {"variable": "roi"}}}}
    }))
}

fn main() {
    let registry = registry();
    let here = PathBuf::from(".");
    let mut rows: Vec<(String, String, String)> = Vec::new();
    let mut row = |measure: &str, duration: Duration, note: String| {
        rows.push((measure.to_owned(), show(duration), note));
    };

    // The engine's cost of one node, for reading the others.
    let identity = workflow(json!({
        "inputs": {"image": {"type": "core.image"}}, "outputs": {},
        "nodes": {"n": {"type": "std.image.count_nonzero", "type_version": 1,
                        "inputs": {"image": {"input": "image"}}}}
    }));
    let tiny = image_input(blank(1));
    row(
        "One node on a 1×1 image (`count_nonzero`): engine cost per node",
        time(&registry, &identity, &tiny, &here, 20_000),
        String::new(),
    );

    // Rasterization: every region covers about half of a 1000×1000 image.
    let big = image_input(blank(1000));
    let pixels_1000 = 1_000_000u64;
    let count = time(&registry, &identity, &big, &here, 200);
    row(
        "`count_nonzero` over 1000×1000 (reading every pixel, for comparison)",
        count,
        format!(
            "{:.2} ns per pixel",
            count.as_nanos() as f64 / pixels_1000 as f64
        ),
    );
    let shapes = [
        (
            "rectangle 800×600",
            "std.rectangle",
            json!({"center": {"x": 500, "y": 500}, "width": 800, "height": 600}),
            480_000u64,
        ),
        (
            "rotated rectangle 800×600 at 30°",
            "std.rotated_rectangle",
            json!({"center": {"x": 500, "y": 500}, "width": 800, "height": 600,
                   "angle": {"value": 30, "unit": "deg"}}),
            480_000,
        ),
        (
            "circle r = 400 (256 vertices)",
            "std.circle",
            json!({"center": {"x": 500, "y": 500}, "radius": 400}),
            502_655,
        ),
        (
            "annulus r = 200–400 (extension, two contours)",
            "example.annulus",
            json!({"center": {"x": 500, "y": 500}, "inner_radius": 200, "outer_radius": 400}),
            376_991,
        ),
    ];
    for (name, ty, value, area) in &shapes {
        for node in ["std.roi.statistics", "std.roi.mask"] {
            let flow = region_workflow(node, ty, value.clone());
            let duration = time(&registry, &flow, &big, &here, 200);
            row(
                &format!("`{node}`, {name}, on 1000×1000"),
                duration,
                format!(
                    "{:.2} ns per pixel inside",
                    duration.as_nanos() as f64 / *area as f64
                ),
            );
        }
    }

    // Localization.
    let locate = workflow(json!({
        "inputs": {"image": {"type": "core.image"}}, "outputs": {},
        "nodes": {"n": {"type": "std.fixture.locate", "type_version": 1,
                        "inputs": {"mask": {"input": "image"}}}}
    }));
    for (size, scale) in [(160u32, 1.0), (1000, 10.0)] {
        let image = part(size, scale);
        let foreground = image.data().iter().filter(|&&p| p != 0).count();
        let duration = time(&registry, &locate, &image_input(image), &here, 500);
        row(
            &format!("`std.fixture.locate` on {size}×{size}"),
            duration,
            format!(
                "{foreground} foreground pixels; {:.2} ns per image pixel",
                duration.as_nanos() as f64 / f64::from(size * size)
            ),
        );
    }

    // Transforms and placing regions through a fixture.
    let pose = json!({"from": "part", "to": "image", "x": 500, "y": 500,
                      "angle": {"value": 30, "unit": "deg"}});
    let back = json!({"from": "image", "to": "camera", "x": -5, "y": 3,
                      "angle": {"value": -2, "unit": "deg"}, "scale": 1.01});
    let transforms = workflow(json!({
        "inputs": {}, "outputs": {},
        "variables": {
            "pose": {"type": "std.transform2d", "scope": "constant", "value": pose},
            "camera": {"type": "std.transform2d", "scope": "constant", "value": back},
            "point": {"type": "std.point2d", "scope": "constant", "value": {"frame": "part", "x": 3, "y": 4}}
        },
        "nodes": {
            "apply": {"type": "std.transform.apply_point", "type_version": 1,
                      "inputs": {"transform": {"variable": "pose"}, "point": {"variable": "point"}}}
        }
    }));
    let none = BTreeMap::new();
    row(
        "`std.transform.apply_point` (one node)",
        time(&registry, &transforms, &none, &here, 20_000),
        String::new(),
    );
    let composed = {
        let mut value = serde_json::to_value(&transforms).unwrap();
        value["nodes"] = json!({
            "compose": {"type": "std.transform.compose", "type_version": 1,
                        "inputs": {"first": {"variable": "pose"}, "second": {"variable": "camera"}}}
        });
        Workflow::from_json(&value.to_string()).unwrap()
    };
    row(
        "`std.transform.compose` (one node)",
        time(&registry, &composed, &none, &here, 20_000),
        String::new(),
    );
    let inverted = {
        let mut value = serde_json::to_value(&transforms).unwrap();
        value["nodes"] = json!({
            "invert": {"type": "std.transform.invert", "type_version": 1,
                       "inputs": {"transform": {"variable": "pose"}}}
        });
        Workflow::from_json(&value.to_string()).unwrap()
    };
    row(
        "`std.transform.invert` (one node)",
        time(&registry, &inverted, &none, &here, 20_000),
        String::new(),
    );
    let place = workflow(json!({
        "inputs": {"image": {"type": "core.image"}}, "outputs": {},
        "variables": {
            "roi": {"type": "std.circle", "scope": "configuration",
                    "value": {"center": {"frame": "part", "x": 0, "y": 0}, "radius": 100}},
            "fixture": {"type": "std.fixture", "scope": "constant", "value": {"pose": pose}}
        },
        "nodes": {"n": {"type": "std.roi.place", "type_version": 1,
                        "inputs": {"roi": {"variable": "roi"}, "fixture": {"variable": "fixture"},
                                   "image": {"input": "image"}}}}
    }));
    row(
        "`std.roi.place`, circle of 256 vertices through a static fixture",
        time(&registry, &place, &big, &here, 5_000),
        "includes the conversion of the circle to a region".to_owned(),
    );
    let square = {
        let mut value = serde_json::to_value(&place).unwrap();
        value["variables"]["roi"] = json!({"type": "std.rectangle", "scope": "configuration",
            "value": {"center": {"frame": "part", "x": 0, "y": 0}, "width": 10, "height": 10}});
        Workflow::from_json(&value.to_string()).unwrap()
    };
    row(
        "`std.roi.place`, rectangle (4 vertices) through a static fixture",
        time(&registry, &square, &big, &here, 5_000),
        "includes the conversion of the rectangle to a region".to_owned(),
    );

    // The demonstration, as `ov run` executes it (the image is read from
    // the file in every run).
    let example = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("examples")
        .join("fixtured-inspection");
    let flow = Workflow::from_json(
        &std::fs::read_to_string(example.join("fixtured_inspection.ovflow.json")).unwrap(),
    )
    .unwrap();
    for name in ["nominal", "rotated"] {
        let inputs = [(
            InterfaceId::new("image_path").unwrap(),
            Value::from(format!("{name}.pgm")),
        )]
        .into_iter()
        .collect();
        row(
            &format!("`fixtured-inspection` run, `{name}.pgm` (160×120)"),
            time(&registry, &flow, &inputs, &example, 2_000),
            "load (file read), threshold, locate, two calls of 4 nodes, logic".to_owned(),
        );
    }

    println!("| Measure | Median | Note |");
    println!("| --- | ---: | --- |");
    for (measure, median, note) in rows {
        println!("| {measure} | {median} | {note} |");
    }
}
