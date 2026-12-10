//! What structured geometry values cost against packed coordinates, for the
//! compact-geometry investigation (docs/adr/0039-compact-geometry.md):
//! polygons of 100 to 100 000 vertices and lists of many small contours,
//! built, read, transformed, summarised for JSON and turned into overlays.
//!
//! ```sh
//! cargo run --release -p ov-cli --example geometry_bench
//! ```
//!
//! "values" is today's representation: a `std.polygon` whose `vertices` is
//! a `List<std.point2d>` of structure values. "packed" is the baseline a
//! compact representation would reach: one `Arc<[f64]>` of interleaved
//! coordinates and one frame name. Memory is estimated from the sizes of
//! the types and the allocations each representation makes (no allocator
//! instrumentation: `unsafe` is forbidden in the workspace). Medians of the
//! measured repetitions, after a tenth as many unmeasured ones.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ov_core::{
    CancellationToken, ExecContext, FieldId, NodeTypeId, PortId, Registry, Type, TypeId, Value,
};

const SIZES: [usize; 4] = [100, 1_000, 10_000, 100_000];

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
        format!("{:.1} µs", nanos / 1e3)
    } else {
        format!("{:.2} ms", nanos / 1e6)
    }
}

fn coords(n: usize) -> Vec<(f64, f64)> {
    (0..n)
        .map(|i| {
            let t = std::f64::consts::TAU * i as f64 / n as f64;
            (500.0 + 400.0 * t.cos(), 500.0 + 400.0 * t.sin())
        })
        .collect()
}

const POINT: TypeId = TypeId::from_static("std.point2d");
const POLYGON: TypeId = TypeId::from_static("std.polygon");

/// Today's polygon, built the way most adapters build it: one frame name
/// allocated per vertex.
fn polygon_value(points: &[(f64, f64)], frame: &str) -> Value {
    polygon_with(points, || Value::String(frame.into()))
}

/// The same values with one frame name shared by every vertex.
fn polygon_shared(points: &[(f64, f64)], frame: &str) -> Value {
    let name: Arc<str> = frame.into();
    polygon_with(points, || Value::String(name.clone()))
}

fn polygon_with(points: &[(f64, f64)], frame: impl Fn() -> Value) -> Value {
    let vertices = points
        .iter()
        .map(|&(x, y)| {
            Value::structure(
                POINT,
                vec![
                    (FieldId::from_static("x"), Value::Float(x)),
                    (FieldId::from_static("y"), Value::Float(y)),
                    (FieldId::from_static("frame"), frame()),
                ],
            )
        })
        .collect();
    Value::structure(
        POLYGON,
        vec![(
            FieldId::from_static("vertices"),
            Value::list(POINT.into(), vertices).unwrap(),
        )],
    )
}

/// The packed baseline: interleaved coordinates and one frame.
struct Packed {
    frame: Arc<str>,
    xy: Arc<[f64]>,
}

fn packed(points: &[(f64, f64)], frame: &str) -> Packed {
    Packed {
        frame: frame.into(),
        xy: points.iter().flat_map(|&(x, y)| [x, y]).collect(),
    }
}

fn read_values(polygon: &Value) -> f64 {
    let list = polygon.as_struct().unwrap().field("vertices").unwrap();
    let mut sum = 0.0;
    for v in list.as_list().unwrap().items() {
        let s = v.as_struct().unwrap();
        if let (Some(Value::Float(x)), Some(Value::Float(y))) = (s.field("x"), s.field("y")) {
            sum += x + y;
        }
    }
    sum
}

fn run_node(registry: &Registry, node: &str, inputs: &[(&str, Value)]) -> Vec<(PortId, Value)> {
    let registered = registry.node(&NodeTypeId::new(node).unwrap()).unwrap();
    let mut instance = registered.factory.create().unwrap();
    let values: Vec<(PortId, Value)> = inputs
        .iter()
        .map(|(p, v)| (PortId::new(*p).unwrap(), v.clone()))
        .collect();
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

fn transform_value(registry: &Registry) -> Value {
    let literal: ov_core::Literal = serde_json::from_str(
        r#"{"from": "image", "to": "part", "x": 3.0, "y": -2.0, "angle": {"value": 0.3, "unit": "rad"}, "scale": 1.0}"#,
    )
    .unwrap();
    registry
        .value_from_literal(&literal, &TypeId::from_static("std.transform2d").into())
        .unwrap()
}

/// Bytes a structured polygon holds per vertex, from the type sizes and
/// the allocations made for one vertex: its slot in the list, the
/// structure (reference counts and header), its three fields, and the
/// frame name (one `Arc<str>` per vertex as built above).
fn value_bytes_per_vertex(frame: &str) -> usize {
    use std::mem::size_of;
    let arc_header = 2 * size_of::<usize>();
    let slot = size_of::<Value>();
    let structure = arc_header + size_of::<Type>() + size_of::<Arc<[(FieldId, Value)]>>();
    let fields = arc_header + 3 * size_of::<(FieldId, Value)>();
    let frame_name = arc_header + frame.len();
    slot + structure + fields + frame_name
}

fn main() {
    let registry = registry();
    let transform = transform_value(&registry);
    let frame = "image";
    println!(
        "| Vertices | Build values | Build values, shared frame | Build packed | Read values | Read packed | Transform values (node) | Transform packed | JSON summary values | Overlay values | Bytes/vertex values | Bytes/vertex packed |"
    );
    println!("| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |");
    for n in SIZES {
        let points = coords(n);
        let reps = (2_000_000 / n).clamp(5, 2_000);
        let build_values = median(reps, || {
            std::hint::black_box(polygon_value(&points, frame));
        });
        let build_shared = median(reps, || {
            std::hint::black_box(polygon_shared(&points, frame));
        });
        let build_packed = median(reps, || {
            std::hint::black_box(packed(&points, frame));
        });
        let value = polygon_value(&points, frame);
        let pack = packed(&points, frame);
        let read_values = median(reps, || {
            std::hint::black_box(read_values(&value));
        });
        let read_packed = median(reps, || {
            std::hint::black_box(pack.xy.iter().sum::<f64>());
        });
        let transform_values = median(reps, || {
            std::hint::black_box(run_node(
                &registry,
                "std.transform.apply_polygon",
                &[("transform", transform.clone()), ("polygon", value.clone())],
            ));
        });
        let (s, c) = 0.3f64.sin_cos();
        let transform_packed = median(reps, || {
            let out: Arc<[f64]> = pack
                .xy
                .chunks_exact(2)
                .flat_map(|p| [c * p[0] - s * p[1] + 3.0, s * p[0] + c * p[1] - 2.0])
                .collect();
            std::hint::black_box(Packed {
                frame: pack.frame.clone(),
                xy: out,
            });
        });
        let summary = median(reps, || {
            std::hint::black_box(serde_json::to_string(&value).unwrap());
        });
        let overlay = median(reps, || {
            std::hint::black_box(registry.overlays_of(&value).unwrap());
        });
        println!(
            "| {n} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | 16 |",
            show(build_values),
            show(build_shared),
            show(build_packed),
            show(read_values),
            show(read_packed),
            show(transform_values),
            show(transform_packed),
            show(summary),
            show(overlay),
            value_bytes_per_vertex(frame),
        );
    }
    // Many small contours: 10 000 outlines of 32 vertices (a 4K mask with
    // many components), as a list of polygons.
    let outlines: Vec<Vec<(f64, f64)>> = (0..10_000)
        .map(|k| {
            coords(32)
                .into_iter()
                .map(|(x, y)| {
                    (
                        x / 40.0 + (k % 100) as f64 * 38.0,
                        y / 40.0 + (k / 100) as f64 * 21.0,
                    )
                })
                .collect()
        })
        .collect();
    let many_values = median(10, || {
        let list: Vec<Value> = outlines.iter().map(|o| polygon_value(o, frame)).collect();
        std::hint::black_box(Value::list(POLYGON.into(), list).unwrap());
    });
    let many_packed = median(10, || {
        let list: Vec<Packed> = outlines.iter().map(|o| packed(o, frame)).collect();
        std::hint::black_box(list);
    });
    let list: Vec<Value> = outlines.iter().map(|o| polygon_value(o, frame)).collect();
    let many = Value::list(POLYGON.into(), list).unwrap();
    let many_overlay = median(10, || {
        std::hint::black_box(registry.overlays_of(&many).unwrap());
    });
    println!();
    println!("| 10 000 outlines × 32 vertices | Build values | Build packed | Overlays values |");
    println!("| --- | --- | --- | --- |");
    println!(
        "| list of polygons | {} | {} | {} |",
        show(many_values),
        show(many_packed),
        show(many_overlay)
    );
}
