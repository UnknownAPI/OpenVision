//! How long a preview takes after a setting was moved, measured by
//! `examples/performance/previews.mjs`.
//!
//! Reads `[{"name", "workflow", "inputs", "node", "level", "steps"}]`, where
//! a step is `{"changes": [...]}` or `{"inputs": {...}}`, and prints one line of
//! JSON per case with every latency. The first step finds nothing computed; a
//! step repeats no earlier value. The time is from the request to the answer
//! a window would be given, pictures included but not sent.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use ov_core::{InterfaceId, Literal, NodeId, Registry};
use ov_session::{EditCommand, PreviewLevel, PreviewRequest, Session};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
struct Case {
    name: String,
    workflow: String,
    #[serde(default)]
    inputs: BTreeMap<InterfaceId, Literal>,
    node: NodeId,
    level: PreviewLevel,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Step {
    #[serde(default)]
    changes: Vec<EditCommand>,
    #[serde(default)]
    inputs: BTreeMap<InterfaceId, Literal>,
}

fn registry() -> Arc<Registry> {
    let mut r = Registry::with_core().unwrap();
    r.load(&ov_std::StdExtension).unwrap();
    r.load(&ov_calib::CalibrationExtension).unwrap();
    r.load(&ov_opencv::OpenCvExtension).unwrap();
    r.load(&ov_ai::AiExtension).unwrap();
    r.load(&ov_onnx::OnnxExtension).unwrap();
    Arc::new(r)
}

fn main() {
    let file = std::env::args().nth(1).expect("a file of cases");
    let cases: Vec<Case> = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let registry = registry();
    for case in cases {
        let mut session = Session::new(Arc::clone(&registry));
        session.open(Path::new(&case.workflow)).unwrap();
        let (mut latencies, mut ran, mut reused) = (Vec::new(), Vec::new(), Vec::new());
        let mut problem = None;
        for step in &case.steps {
            let mut inputs = case.inputs.clone();
            inputs.extend(step.inputs.clone());
            let request = PreviewRequest {
                revision: session.revision(),
                level: case.level,
                node: Some(case.node.clone()),
                changes: step.changes.clone(),
                inputs,
                variables: BTreeMap::new(),
                max_side: None,
                max_ms: None,
            };
            let began = Instant::now();
            match session.preview(&request) {
                Ok(view) => {
                    latencies.push(began.elapsed().as_secs_f64() * 1e3);
                    ran.push(view.ran);
                    reused.push(view.reused);
                    let failed = view.report.as_ref().and_then(|r| {
                        let mut nodes = r.nodes.iter();
                        nodes.find_map(|n| n.error.as_ref().map(ToString::to_string))
                    });
                    problem = problem.or(failed);
                }
                Err(e) => problem = Some(e.to_string()),
            }
        }
        println!(
            "{}",
            json!({
                "name": case.name, "node": case.node, "level": case.level, "ms": latencies,
                "ran": ran, "reused": reused, "problem": problem,
            })
        );
    }
    // With a second argument it stays until its input ends, so that what it
    // held can be read from outside.
    if std::env::args().nth(2).is_some() {
        std::io::stdin().read_line(&mut String::new()).unwrap();
    }
}
