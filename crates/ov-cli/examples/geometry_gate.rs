//! The compact-geometry gate (docs/adr/0039-compact-geometry.md): how much
//! of real inspection runs goes into structured geometry values, by stage.
//!
//! ```sh
//! cargo run --release -p ov-cli --example geometry_gate
//! ```
//!
//! Runs the example workflows that produce the most geometry (caliper
//! candidates and profiles, edge-point collections and fits, pattern
//! models and fixture transforms, contours and blob outlines, a
//! multi-component inspection scaled up to 4096 × 3000) and reports, per
//! workload, medians over the repetitions:
//!
//! - **run**: the whole run; **nodes**: the sum of the top-level nodes'
//!   times, subgraphs included (computation and the construction of
//!   their outputs);
//! - **construction**: rebuilding every top-level output value from its
//!   parts with the public constructors (`Value::structure`, `Value::list`,
//!   …): an estimate, by reconstruction, of what building the structured
//!   outputs costs inside the nodes (a value passed on unchanged counts
//!   once);
//! - **reading**: visiting every number of every output (what a node pays
//!   to convert its inputs to its own arrays);
//! - **transforms**: the exclusive time of the `std.transform.*` nodes;
//! - **overlays**: `Registry::overlays_of` on every output that has one;
//! - **serialization**: `serde_json` of every output (bounded summaries);
//! - **retained**: bytes of the structured (non-image) outputs, estimated
//!   from type sizes and allocations (no allocator instrumentation:
//!   `unsafe` is forbidden), and the number of values.
//!
//! The ADR's trigger is construction or transformation of geometry above
//! about a tenth of the run time.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::collections::BTreeMap;
use std::mem::{size_of, size_of_val};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ov_core::{PortId, Registry, Value};
use ov_engine::{Executor, NodeReport, RunObserver, RunOptions, RunStatus, Workflow, compile};

fn registry() -> Registry {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_ext_example::ExampleExtension).unwrap();
    registry
        .load(&ov_ext_example::ExampleSpatialExtension)
        .unwrap();
    registry
}

fn show(duration: Duration) -> String {
    let nanos = duration.as_nanos() as f64;
    if nanos < 1_000_000.0 {
        format!("{:.0} µs", nanos / 1e3)
    } else {
        format!("{:.2} ms", nanos / 1e6)
    }
}

fn median(mut samples: Vec<Duration>) -> Duration {
    samples.sort();
    samples[samples.len() / 2]
}

/// Sub-values already counted: a value shared by several outputs (a blob
/// kept in a component's result) was built once.
type Seen = std::collections::HashSet<usize>;

/// The same value, built again from its parts; shared parts once.
fn rebuild(value: &Value, seen: &mut Seen) -> Value {
    if let Some(id) = identity(value)
        && !seen.insert(id)
    {
        return value.clone();
    }
    match value {
        Value::String(s) => Value::String(Arc::from(&**s)),
        // A packed list (ADR 0039) is built as its arrays.
        Value::List(list) if list.packed().is_some() => {
            let packed = list.packed().unwrap();
            let numbers = (0..packed.len())
                .flat_map(|i| packed.row(i).iter().copied())
                .collect();
            Value::packed_list(
                ov_core::PackedStructs::new(
                    packed.element().clone(),
                    packed.layout().to_vec(),
                    numbers,
                )
                .unwrap(),
            )
        }
        Value::List(list) if list.element_type().id() == Some(&ov_core::core_types::FLOAT) => {
            Value::floats(list.floats().unwrap().into_owned())
        }
        Value::List(list) => Value::list(
            list.element_type().clone(),
            list.items().iter().map(|v| rebuild(v, seen)).collect(),
        )
        .unwrap(),
        Value::Struct(s) => match s.struct_type().id() {
            Some(id) if s.struct_type().args().is_empty() => Value::structure(
                id.clone(),
                s.fields()
                    .iter()
                    .map(|(f, v)| (f.clone(), rebuild(v, seen)))
                    .collect(),
            ),
            _ => value.clone(),
        },
        Value::Optional(o) => match o.value() {
            Some(inner) => Value::some(rebuild(inner, seen)),
            None => Value::none(o.inner_type().clone()),
        },
        other => other.clone(),
    }
}

/// The sum of every number in the value (images excluded).
fn read(value: &Value) -> f64 {
    match value {
        Value::Float(f) => *f,
        Value::Int(i) => *i as f64,
        Value::List(list) => match list.packed() {
            Some(packed) => (0..packed.len()).flat_map(|i| packed.row(i).iter()).sum(),
            None => match list.floats() {
                Some(numbers) => numbers.iter().sum(),
                None => list.items().iter().map(read).sum(),
            },
        },
        Value::Struct(s) => s.fields().iter().map(|(_, v)| read(v)).sum(),
        Value::Optional(o) => o.value().map_or(0.0, read),
        Value::Quantity(q) => q.base_value(),
        _ => 0.0,
    }
}

/// Estimated heap bytes of the value beyond its own `Value` slot, and the
/// number of values in it; images are not counted, shared parts once.
fn retained(value: &Value, seen: &mut Seen) -> (usize, usize) {
    const ARC: usize = 2 * size_of::<usize>();
    if let Some(id) = identity(value)
        && !seen.insert(id)
    {
        return (0, 0);
    }
    match value {
        Value::String(s) => (ARC + s.len(), 1),
        // Packed: the numbers and the layout; items not built are not held.
        Value::List(list) if list.packed().is_some() => {
            let packed = list.packed().unwrap();
            let numbers = match packed.is_empty() {
                true => 0,
                false => packed.len() * size_of_val(packed.row(0)),
            };
            let layout = size_of_val(packed.layout());
            // The list, its packed storage, the numbers and the layout.
            (
                3 * ARC + size_of_val(&**list) + size_of_val(packed) + numbers + layout,
                1,
            )
        }
        // Numbers (ADR 0039), as the standard nodes make them.
        Value::List(list) if list.element_type().id() == Some(&ov_core::core_types::FLOAT) => (
            2 * ARC + size_of_val(&**list) + list.len() * size_of::<f64>(),
            1,
        ),
        Value::List(list) => {
            let mut bytes = ARC + size_of_val(&**list) + size_of_val(list.items());
            let mut count = 1;
            for item in list.items() {
                let (b, c) = retained(item, seen);
                bytes += b;
                count += c;
            }
            (bytes, count)
        }
        Value::Struct(s) => {
            let mut bytes = 2 * ARC + size_of_val(&**s) + size_of_val(s.fields());
            let mut count = 1;
            for (_, v) in s.fields() {
                let (b, c) = retained(v, seen);
                bytes += b;
                count += c;
            }
            (bytes, count)
        }
        Value::Optional(o) => {
            let (b, c) = o.value().map_or((0, 0), |v| retained(v, seen));
            (ARC + size_of_val(&**o) + b, 1 + c)
        }
        Value::Enum(e) => (ARC + size_of_val(&**e), 1),
        Value::Quantity(q) => (ARC + size_of_val(&**q), 1),
        _ => (0, 1),
    }
}

#[derive(Default)]
struct Keep {
    values: Vec<(String, PortId, Value)>,
}

/// Where a value's payload lives: a value passed on unchanged (by an
/// identity node, or collected by a loop) is the same allocation and was
/// built once.
fn identity(value: &Value) -> Option<usize> {
    match value {
        Value::List(a) => Some(Arc::as_ptr(a) as *const () as usize),
        Value::Struct(a) => Some(Arc::as_ptr(a) as *const () as usize),
        Value::Optional(a) => Some(Arc::as_ptr(a) as *const () as usize),
        _ => None,
    }
}

impl RunObserver for Keep {
    fn node_finished(&mut self, report: &NodeReport, outputs: &[(&PortId, &Value)]) {
        for (port, value) in outputs {
            if identity(value)
                .is_some_and(|id| self.values.iter().any(|(_, _, v)| identity(v) == Some(id)))
            {
                continue;
            }
            self.values.push((
                report.node_type.to_string(),
                (*port).clone(),
                (*value).clone(),
            ));
        }
    }
}

struct Workload {
    name: &'static str,
    dir: PathBuf,
    file: &'static str,
    inputs: Vec<(&'static str, &'static str)>,
    repetitions: usize,
    /// Diagnostic level of the runs (ADR 0045).
    diagnostics: ov_core::DiagnosticLevel,
}

fn measure(registry: &Registry, w: &Workload) {
    let text = std::fs::read_to_string(w.dir.join(w.file)).unwrap();
    let workflow = Workflow::from_json(&text).unwrap();
    let compiled = compile(&workflow, registry);
    let plan = compiled
        .plan
        .unwrap_or_else(|| panic!("{:?}", compiled.diagnostics));
    let mut executor = Executor::new(plan).unwrap();
    let options = RunOptions {
        base_dir: w.dir.clone(),
        diagnostics: w.diagnostics,
        ..RunOptions::default()
    };
    let inputs: BTreeMap<_, _> = w
        .inputs
        .iter()
        .map(|(k, v)| {
            (
                ov_core::InterfaceId::new(*k).unwrap(),
                Value::String(Arc::from(*v)),
            )
        })
        .collect();
    let (mut runs, mut nodes, mut transforms) = (Vec::new(), Vec::new(), Vec::new());
    let mut keep = Keep::default();
    for i in 0..w.repetitions + 1 {
        keep.values.clear();
        let started = Instant::now();
        let report = executor.run_observed(&inputs, &options, &mut keep);
        let elapsed = started.elapsed();
        assert_eq!(
            report.status,
            RunStatus::Completed,
            "{}: {:?}",
            w.name,
            report
                .nodes
                .iter()
                .filter_map(|n| n.error.as_ref())
                .collect::<Vec<_>>()
        );
        if i == 0 {
            continue; // warm-up: caches, file system
        }
        runs.push(elapsed);
        // Top-level nodes, inclusive of the subgraphs they ran.
        nodes.push(report.nodes.iter().map(|n| n.duration).sum());
        transforms.push(
            report
                .nodes
                .iter()
                .filter(|n| n.node_type.as_str().starts_with("std.transform."))
                .map(|n| n.exclusive_duration)
                .sum(),
        );
    }
    let values = &keep.values;
    let stage = |work: &dyn Fn()| {
        median(
            (0..w.repetitions)
                .map(|_| {
                    let started = Instant::now();
                    work();
                    started.elapsed()
                })
                .collect(),
        )
    };
    let construction = stage(&|| {
        let mut seen = Seen::new();
        for (_, _, v) in values {
            std::hint::black_box(rebuild(v, &mut seen));
        }
    });
    let reading = stage(&|| {
        for (_, _, v) in values {
            std::hint::black_box(read(v));
        }
    });
    let overlays = stage(&|| {
        for (_, _, v) in values {
            if !matches!(v, Value::Image(_)) {
                std::hint::black_box(registry.overlays_of(v).ok());
            }
        }
    });
    let serialization = stage(&|| {
        for (_, _, v) in values {
            std::hint::black_box(serde_json::to_string(v).unwrap());
        }
    });
    let (bytes, count) = values
        .iter()
        .scan(Seen::new(), |seen, (_, _, v)| Some(retained(v, seen)))
        .fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    let run = median(runs);
    let share = |d: Duration| 100.0 * d.as_secs_f64() / run.as_secs_f64();
    println!(
        "| {} | {} | {} | {} ({:.1} %) | {} ({:.1} %) | {} ({:.1} %) | {} ({:.1} %) | {} ({:.1} %) | {:.1} KiB, {} values |",
        w.name,
        show(run),
        show(median(nodes)),
        show(construction),
        share(construction),
        show(reading),
        share(reading),
        show(median(transforms.clone())),
        share(median(transforms)),
        show(overlays),
        share(overlays),
        show(serialization),
        share(serialization),
        bytes as f64 / 1024.0,
        count,
    );
    // The outputs that cost most to construct.
    let mut costly: Vec<(Duration, String)> = values
        .iter()
        .map(|(ty, port, v)| {
            let d = stage(&|| {
                std::hint::black_box(rebuild(v, &mut Seen::new()));
            });
            (d, format!("{ty}.{port}"))
        })
        .collect();
    costly.sort_by_key(|c| std::cmp::Reverse(c.0));
    let top: Vec<String> = costly
        .iter()
        .take(3)
        .map(|(d, n)| format!("{n} {}", show(*d)))
        .collect();
    eprintln!("  {}: most construction in {}", w.name, top.join(", "));
}

/// A 4096 × 3000 gray image of `nx` × `ny` bright 60 × 30 bars on dark,
/// written as PGM.
fn many_bars(path: &Path, nx: u32, ny: u32) {
    let (w, h) = (4096u32, 3000u32);
    let mut data = vec![20u8; (w * h) as usize];
    for j in 0..ny {
        for i in 0..nx {
            let (x0, y0) = (40 + i * 4000 / nx, 40 + j * 2900 / ny);
            for y in y0..y0 + 30 {
                for x in x0..x0 + 60 {
                    data[(y * w + x) as usize] = 230;
                }
            }
        }
    }
    let mut file = format!("P5\n{w} {h}\n255\n").into_bytes();
    file.extend_from_slice(&data);
    std::fs::write(path, file).unwrap();
}

fn main() {
    let registry = registry();
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let scaled = std::env::temp_dir().join(format!("ov-geometry-gate-{}", std::process::id()));
    std::fs::create_dir_all(&scaled).unwrap();
    // The example's loop is bounded to 64 parts; this copy allows 1024.
    let text =
        std::fs::read_to_string(examples.join("multi-component/multi_component.ovflow.json"))
            .unwrap()
            .replace("\"max_iterations\": 64", "\"max_iterations\": 1024");
    std::fs::write(scaled.join("multi_component.ovflow.json"), text).unwrap();
    many_bars(&scaled.join("many.pgm"), 40, 25);
    let workloads = vec![
        Workload {
            name: "precision measurement (calipers, 64 profiles, fits)",
            dir: examples.join("precision-measurement"),
            file: "precision_measurement.ovflow.json",
            inputs: vec![("image_path", "burr.pgm")],
            repetitions: 30,
            diagnostics: ov_core::DiagnosticLevel::Full,
        },
        Workload {
            name: "precision measurement, diagnostics off (no profiles)",
            dir: examples.join("precision-measurement"),
            file: "precision_measurement.ovflow.json",
            inputs: vec![("image_path", "burr.pgm")],
            repetitions: 30,
            diagnostics: ov_core::DiagnosticLevel::Off,
        },
        Workload {
            name: "edge localization (pattern model, fixture transforms)",
            dir: examples.join("industrial-localization"),
            file: "edge_localization.ovflow.json",
            inputs: vec![("image_path", "rotated.pgm")],
            repetitions: 10,
            diagnostics: ov_core::DiagnosticLevel::Full,
        },
        Workload {
            name: "pattern training (model)",
            dir: examples.join("industrial-localization"),
            file: "train_bracket.ovflow.json",
            inputs: vec![],
            repetitions: 10,
            diagnostics: ov_core::DiagnosticLevel::Full,
        },
        Workload {
            name: "fixtured inspection (repeated transforms)",
            dir: examples.join("fixtured-inspection"),
            file: "fixtured_inspection.ovflow.json",
            inputs: vec![("image_path", "rotated.pgm")],
            repetitions: 30,
            diagnostics: ov_core::DiagnosticLevel::Full,
        },
        Workload {
            name: "multi-component (contours, blobs)",
            dir: examples.join("multi-component"),
            file: "multi_component.ovflow.json",
            inputs: vec![("image_path", "defects.pgm")],
            repetitions: 30,
            diagnostics: ov_core::DiagnosticLevel::Full,
        },
        Workload {
            name: "multi-component, 4096 × 3000, 1000 parts",
            dir: scaled.clone(),
            file: "multi_component.ovflow.json",
            inputs: vec![("image_path", "many.pgm")],
            repetitions: 5,
            diagnostics: ov_core::DiagnosticLevel::Full,
        },
    ];
    println!(
        "| Workload | Run | Nodes | Construction | Reading | Transforms | Overlays | Serialization | Retained |"
    );
    println!("| --- | --- | --- | --- | --- | --- | --- | --- | --- |");
    for w in &workloads {
        measure(&registry, w);
    }
    let _ = std::fs::remove_dir_all(&scaled);
}
