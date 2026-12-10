//! M6-H benchmark: the industrial-inspection demonstration by stage, cold
//! and warm, at one image size per process (so that the operating system's
//! peak working set of the process belongs to that size).
//!
//! ```sh
//! cargo run --release -p ov-cli --example inspection_bench -- 640x480 [off|full]
//! cargo run --release -p ov-cli --example inspection_bench -- 1920x1200
//! cargo run --release -p ov-cli --example inspection_bench -- 4096x3000
//! ```
//!
//! The part image (`nominal.pgm`, 640 × 480) is placed at the centre of a
//! canvas of the asked size filled with the background's gray, so the part
//! keeps its size in pixels and every tool that works on the whole image
//! (loading, pattern search, the surface mask, code reading) sees the larger
//! image. The pattern model is trained on the 640 × 480 reference in every
//! case. *Cold* is the first run of a new executor (training included);
//! *warm* the median of the following runs, *slowest* the slowest of them.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ov_core::{Registry, Value};
use ov_engine::{ExecutionReport, Executor, RunOptions, RunStatus, Workflow, compile};

const STAGES: [(&str, &[&str]); 7] = [
    ("load", &["load", "load_reference"]),
    ("localization", &["train", "find", "pose", "fixture"]),
    (
        "measurement",
        &["hole", "top", "bottom", "distance", "slot", "bead"],
    ),
    ("presence", &["screws"]),
    ("surface", &["care", "surface"]),
    (
        "codes",
        &["code_placed", "code_bounds", "code_image", "codes"],
    ),
    ("logic", &[]),
];

fn registry() -> Registry {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_codes::CodesExtension).unwrap();
    registry
}

fn read_pgm(path: &Path) -> (usize, usize, Vec<u8>) {
    let bytes = std::fs::read(path).unwrap();
    let header = std::str::from_utf8(&bytes[..15]).unwrap();
    assert!(header.starts_with("P5\n640 480\n255\n"));
    (640, 480, bytes[15..].to_vec())
}

fn stage_of(node: &str) -> &'static str {
    STAGES
        .iter()
        .find(|(_, nodes)| nodes.contains(&node))
        .map_or("logic", |(name, _)| name)
}

fn stages(report: &ExecutionReport) -> BTreeMap<&'static str, Duration> {
    let mut by = BTreeMap::new();
    for node in &report.nodes {
        *by.entry(stage_of(node.node.as_str())).or_default() += node.duration;
    }
    by
}

fn ms(d: Duration) -> String {
    format!("{:.1}", d.as_secs_f64() * 1000.0)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let size = args.get(1).map_or("640x480", String::as_str);
    let level = match args.get(2).map(String::as_str) {
        Some("off") => ov_core::DiagnosticLevel::Off,
        _ => ov_core::DiagnosticLevel::Full,
    };
    let (w, h) = size.split_once('x').unwrap();
    let (w, h): (usize, usize) = (w.parse().unwrap(), h.parse().unwrap());

    let example =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/industrial-inspection");
    let dir = std::env::temp_dir().join(format!("ov-inspection-bench-{w}x{h}"));
    std::fs::create_dir_all(&dir).unwrap();
    for file in ["industrial_inspection.ovflow.json", "reference.pgm"] {
        std::fs::copy(example.join(file), dir.join(file)).unwrap();
    }
    let (pw, ph, part) = read_pgm(&example.join("nominal.pgm"));
    assert!(w >= pw && h >= ph);
    let mut canvas = vec![35u8; w * h];
    let (ox, oy) = ((w - pw) / 2, (h - ph) / 2);
    for y in 0..ph {
        canvas[(oy + y) * w + ox..(oy + y) * w + ox + pw]
            .copy_from_slice(&part[y * pw..(y + 1) * pw]);
    }
    let mut file = format!("P5\n{w} {h}\n255\n").into_bytes();
    file.extend_from_slice(&canvas);
    std::fs::write(dir.join("part.pgm"), file).unwrap();

    let registry = registry();
    let text = std::fs::read_to_string(dir.join("industrial_inspection.ovflow.json")).unwrap();
    let workflow = Workflow::from_json(&text).unwrap();
    let options = RunOptions {
        base_dir: dir.clone(),
        diagnostics: level,
        ..RunOptions::default()
    };
    let inputs: BTreeMap<_, _> = [(
        ov_core::InterfaceId::new("image_path").unwrap(),
        Value::String(Arc::from("part.pgm")),
    )]
    .into();

    let started = Instant::now();
    let plan = compile(&workflow, &registry).plan.unwrap();
    let mut executor = Executor::new(plan).unwrap();
    let compiled = started.elapsed();
    let check = |report: &ExecutionReport| {
        assert_eq!(report.status, RunStatus::Completed);
        let outcome = report.outputs[&ov_core::InterfaceId::new("outcome").unwrap()]
            .value
            .clone();
        assert!(
            matches!(&outcome, Some(Value::String(s)) if &**s == "good"),
            "{outcome:?}"
        );
    };
    let started = Instant::now();
    let cold = executor.run(&inputs, &options);
    let cold_total = started.elapsed();
    check(&cold);
    let repetitions = if w * h > 4_000_000 { 9 } else { 15 };
    let mut totals = Vec::new();
    let mut per_stage: BTreeMap<&str, Vec<Duration>> = BTreeMap::new();
    for _ in 0..repetitions {
        let started = Instant::now();
        let report = executor.run(&inputs, &options);
        totals.push(started.elapsed());
        check(&report);
        for (stage, d) in stages(&report) {
            per_stage.entry(stage).or_default().push(d);
        }
    }
    let median = |v: &mut Vec<Duration>| {
        v.sort();
        v[v.len() / 2]
    };
    let cold_stages = stages(&cold);
    println!(
        "{w} x {h}, diagnostics {}, compile {} ms, {repetitions} warm runs",
        level.as_str(),
        ms(compiled)
    );
    println!("| Stage | Cold (ms) | Warm median (ms) | Warm slowest (ms) |");
    println!("| --- | ---: | ---: | ---: |");
    for (stage, _) in STAGES {
        let mut runs = per_stage.get(stage).cloned().unwrap_or_default();
        let warm = if runs.is_empty() {
            Duration::ZERO
        } else {
            median(&mut runs)
        };
        let slowest = runs.iter().max().copied().unwrap_or_default();
        let cold = cold_stages.get(stage).copied().unwrap_or_default();
        println!(
            "| {stage} | {} | {} | {} |",
            ms(cold),
            ms(warm),
            ms(slowest)
        );
    }
    let slowest = totals.iter().max().copied().unwrap_or_default();
    println!(
        "| **run** | **{}** | **{}** | **{}** |",
        ms(cold_total),
        ms(median(&mut totals)),
        ms(slowest)
    );
    // The nodes that cost most in the last warm run.
    let last = executor.run(&inputs, &options);
    let mut nodes: Vec<_> = last
        .nodes
        .iter()
        .map(|n| (n.duration, n.node.as_str()))
        .collect();
    nodes.sort_by_key(|n| std::cmp::Reverse(n.0));
    let top: Vec<String> = nodes
        .iter()
        .take(6)
        .map(|(d, n)| format!("{n} {}", ms(*d)))
        .collect();
    println!("costliest nodes (ms): {}", top.join(", "));
    let _ = std::fs::remove_dir_all(&dir);
}
