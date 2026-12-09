//! How region operations scale with the number of vertices, for
//! `docs/benchmark-results.md` (M4 closure: regions of 4, 256, 1 024 and
//! 10 000 vertices).
//!
//! ```sh
//! cargo run --release -p ov-cli --example region_bench
//! ```
//!
//! Prints one Markdown table. Every figure is the median of the measured
//! repetitions, after a tenth as many unmeasured ones. The polygon is a
//! regular one of radius 400 around (500, 500). Workflow rows include the
//! engine's cost per node (`m4_bench`, first row); the rows marked "direct"
//! call the registry or `Placement` without a workflow.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ov_core::{Image, InterfaceId, Literal, PixelFormat, Placement, Registry, Type, TypeId, Value};
use ov_engine::{Executor, RunOptions, RunStatus, Workflow, compile};
use serde_json::json;

const SIZES: [usize; 4] = [4, 256, 1024, 10_000];

fn registry() -> Registry {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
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

fn per_vertex(duration: Duration, vertices: usize) -> String {
    format!("{:.1} ns", duration.as_nanos() as f64 / vertices as f64)
}

/// A regular polygon of `n` vertices in `frame`.
fn polygon(n: usize, frame: &str) -> serde_json::Value {
    let vertices: Vec<_> = (0..n)
        .map(|i| {
            let t = std::f64::consts::TAU * i as f64 / n as f64;
            json!({"x": 500.0 + 400.0 * t.cos(), "y": 500.0 + 400.0 * t.sin(), "frame": frame})
        })
        .collect();
    json!({"vertices": vertices})
}

fn workflow(value: serde_json::Value) -> Workflow {
    let mut document =
        json!({"format": "openvision.workflow", "format_version": 3, "name": "bench"});
    for (key, part) in value.as_object().unwrap() {
        document[key] = part.clone();
    }
    Workflow::from_json(&document.to_string()).unwrap()
}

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

fn repetitions(n: usize) -> usize {
    (200_000 / n).clamp(50, 20_000)
}

fn main() {
    let registry = registry();
    let here = PathBuf::from(".");
    let image = Image::from_vec(1000, 1000, PixelFormat::Gray8, vec![255; 1_000_000]).unwrap();
    let inputs: BTreeMap<InterfaceId, Value> =
        [(InterfaceId::new("image").unwrap(), Value::Image(image))]
            .into_iter()
            .collect();
    let pose = json!({"from": "part", "to": "image", "x": 10, "y": 20,
                      "angle": {"value": 30, "unit": "deg"}});
    let polygon_type = Type::from(TypeId::from_static("std.polygon"));
    let region_type = Type::from(TypeId::from_static("std.region"));

    println!("| Vertices | Measure | Median | Per vertex |");
    println!("| ---: | --- | ---: | ---: |");
    for n in SIZES {
        let row = |measure: &str, duration: Duration| {
            println!(
                "| {n} | {measure} | {} | {} |",
                show(duration),
                per_vertex(duration, n)
            );
        };
        let reps = repetitions(n);

        // Direct: the value as the engine holds it, built from the literal
        // of a workflow file, and how it is drawn and placed for editing.
        let literal: Literal = serde_json::from_value(polygon(n, "part")).unwrap();
        row(
            "polygon literal → value (direct, `value_from_literal`)",
            median(reps, || {
                registry
                    .value_from_literal(&literal, &polygon_type)
                    .unwrap();
            }),
        );
        let value = registry
            .value_from_literal(&literal, &polygon_type)
            .unwrap();
        row(
            "polygon value → literal (direct, `literal_from_value`)",
            median(reps, || {
                registry.literal_from_value(&value).unwrap();
            }),
        );
        let region_literal: Literal = serde_json::from_value(json!({
            "frame": "part", "contours": [polygon(n, "part")]
        }))
        .unwrap();
        let region = registry
            .value_from_literal(&region_literal, &region_type)
            .unwrap();
        row(
            "region overlay (direct, `overlays_of`)",
            median(reps, || {
                registry.overlays_of(&region).unwrap();
            }),
        );
        let overlays = registry.overlays_of(&region).unwrap();
        let placement = Placement {
            from: "part".into(),
            to: "image".into(),
            x: 10.0,
            y: 20.0,
            angle: 0.5,
            scale: 1.0,
            source: None,
        };
        row(
            "region overlay through a placement (direct, `Placement::place`)",
            median(reps, || {
                placement.place(&overlays[0]).unwrap();
            }),
        );

        // Workflows: reading a region, placing it through a fixture
        // (reading, mapping, building the result), rasterising it.
        let properties = workflow(json!({
            "inputs": {}, "outputs": {},
            "variables": {"roi": {"type": "std.polygon", "scope": "configuration",
                                  "value": polygon(n, "part")}},
            "nodes": {"n": {"type": "std.roi.properties", "type_version": 1,
                            "inputs": {"roi": {"variable": "roi"}}}}
        }));
        row(
            "`std.roi.properties` (polygon converted to a region, read, area)",
            time(&registry, &properties, &BTreeMap::new(), &here, reps),
        );
        let place = workflow(json!({
            "inputs": {"image": {"type": "core.image"}}, "outputs": {},
            "variables": {
                "roi": {"type": "std.polygon", "scope": "configuration", "value": polygon(n, "part")},
                "fixture": {"type": "std.fixture", "scope": "constant", "value": {"pose": pose}}
            },
            "nodes": {"n": {"type": "std.roi.place", "type_version": 1,
                            "inputs": {"roi": {"variable": "roi"}, "fixture": {"variable": "fixture"},
                                       "image": {"input": "image"}}}}
        }));
        row(
            "`std.roi.place` through a static fixture",
            time(&registry, &place, &inputs, &here, reps),
        );
        let statistics = workflow(json!({
            "inputs": {"image": {"type": "core.image"}}, "outputs": {},
            "variables": {"roi": {"type": "std.polygon", "scope": "configuration",
                                  "value": polygon(n, "image")}},
            "nodes": {"n": {"type": "std.roi.statistics", "type_version": 1,
                            "inputs": {"image": {"input": "image"}, "roi": {"variable": "roi"}}}}
        }));
        row(
            "`std.roi.statistics` on 1000×1000 (rasterising ≈ 0.5 Mpx)",
            time(
                &registry,
                &statistics,
                &inputs,
                &here,
                (reps / 20).clamp(20, 200),
            ),
        );
    }
}
