//! What is computed again after each of a series of changes, measured by
//! `examples/performance/incremental.mjs`.
//!
//! Reads `{"workflow", "inputs", "steps": [{"name", "inputs", "copy": [from,
//! to]}]}`. Every step changes inputs for good, or replaces a file, and runs the
//! workflow twice: with the results of the steps before at hand, and afresh. It
//! prints one line of JSON per step: both times, what was used again and why
//! the rest was not, and whether every output is the same.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use ov_core::{InterfaceId, Literal, Registry, content_key};
use ov_engine::{Cache, ExecutionReport, Executor, RunOptions, Workflow, compile};
use serde::Deserialize;
use serde_json::{Value as Json, json};

#[derive(Deserialize)]
struct Case {
    workflow: PathBuf,
    #[serde(default)]
    inputs: BTreeMap<InterfaceId, Literal>,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Step {
    name: String,
    #[serde(default)]
    inputs: BTreeMap<InterfaceId, Literal>,
    #[serde(default)]
    copy: Vec<(PathBuf, PathBuf)>,
}

fn registry() -> Registry {
    let mut r = Registry::with_core().unwrap();
    r.load(&ov_std::StdExtension).unwrap();
    r.load(&ov_calib::CalibrationExtension).unwrap();
    r.load(&ov_opencv::OpenCvExtension).unwrap();
    r.load(&ov_ai::AiExtension).unwrap();
    r.load(&ov_onnx::OnnxExtension).unwrap();
    r
}

fn run(
    registry: &Registry,
    workflow: &Workflow,
    base_dir: &Path,
    given: &BTreeMap<InterfaceId, Literal>,
    cache: Option<Arc<Cache>>,
) -> (f64, ExecutionReport) {
    let inputs = (given.iter())
        .map(|(id, literal)| {
            let ty = &workflow.inputs[id].ty;
            (
                id.clone(),
                registry.value_from_literal(literal, ty).unwrap(),
            )
        })
        .collect();
    let plan = Arc::new(compile(workflow, registry).plan.expect("it compiles"));
    let mut executor = Executor::new(plan).unwrap();
    let options = RunOptions {
        base_dir: base_dir.to_owned(),
        cache,
        ..RunOptions::default()
    };
    let began = Instant::now();
    let report = executor.run(&inputs, &options);
    (began.elapsed().as_secs_f64() * 1e3, report)
}

/// Outputs by their content; text for what has no key.
fn outputs(report: &ExecutionReport) -> BTreeMap<String, (String, Json)> {
    (report.outputs.iter())
        .map(|(id, output)| {
            let key = output.value.as_ref().and_then(content_key);
            let text = match (&key, &output.value) {
                (Some(key), _) => key.to_string(),
                (None, Some(value)) => value.to_string(),
                (None, None) => format!("{:?}", output.validity),
            };
            (id.to_string(), (text, json!(output.value)))
        })
        .collect()
}

fn main() {
    let file = std::env::args().nth(1).expect("a file with the steps");
    let case: Case = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let registry = registry();
    let workflow = Workflow::from_json(&std::fs::read_to_string(&case.workflow).unwrap()).unwrap();
    let base_dir = case.workflow.parent().unwrap();
    let cache = Arc::new(Cache::new(1 << 30));
    let mut given = case.inputs;
    // So that the first step is not the one that loads the runtimes.
    run(&registry, &workflow, base_dir, &given, None);
    for step in case.steps {
        given.extend(step.inputs);
        for (from, to) in &step.copy {
            std::fs::copy(from, to).unwrap();
            // As if it had been replaced a while ago: a file changed in this
            // moment is read again until it has been quiet for two seconds.
            let then = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
            let handle = std::fs::File::options().write(true).open(to).unwrap();
            handle.set_modified(then).unwrap();
        }
        let before = cache.statistics();
        let (ms, report) = run(
            &registry,
            &workflow,
            base_dir,
            &given,
            Some(Arc::clone(&cache)),
        );
        let after = cache.statistics();
        let (fresh_ms, fresh) = run(&registry, &workflow, base_dir, &given, None);
        let (now, then) = (outputs(&report), outputs(&fresh));
        let differing: Vec<&String> = (now.iter())
            .filter(|(id, (text, _))| then.get(*id).map(|(other, _)| other) != Some(text))
            .map(|(id, _)| id)
            .collect();
        let nodes: BTreeMap<String, Json> = (report.nodes.iter())
            .map(|n| (n.node.to_string(), json!(n.cache)))
            .collect();
        let small: BTreeMap<&String, &Json> = (now.iter())
            .filter(|(_, (_, value))| value.to_string().len() < 200)
            .map(|(id, (_, value))| (id, value))
            .collect();
        println!(
            "{}",
            json!({
                "name": step.name, "ms": ms, "fresh_ms": fresh_ms, "differing": differing,
                "reused_at_any_depth": after.reused - before.reused, "nodes": nodes,
                "outputs": small,
                "failed": (report.nodes.iter()).find_map(|n| n.error.as_ref().map(ToString::to_string)),
            })
        );
    }
}
