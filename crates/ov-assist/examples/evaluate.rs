//! Runs a saved workflow on every image of a locked set, outside the
//! assistant: `evaluate WORKFLOW EXPECTED.json SET OUT.json`. For each image:
//! the status of the run, every published output as JSON (summaries; images
//! by size only) and the time. The metrics are computed by `score.mjs`.
//!
//! Build with `--features onnx` to run workflows with models; the training
//! workers installed here are loaded as the CLI loads them.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::print_stdout,
    clippy::print_stderr
)]

use std::path::Path;
use std::time::Instant;

use ov_core::{InterfaceId, Literal};
use serde_json::{Value, json};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [workflow, expected, set, out] = args.as_slice() else {
        eprintln!("evaluate WORKFLOW EXPECTED.json SET OUT.json");
        std::process::exit(2);
    };
    let expected_dir = Path::new(expected).parent().unwrap();
    let samples: Value = serde_json::from_str(&std::fs::read_to_string(expected).unwrap()).unwrap();
    let installed = ov_train::service::Installed::find();
    let registry = ov_agent::registry_with(&installed).unwrap();
    let mut session = ov_session::Session::new(registry);
    let opened = session.open(Path::new(workflow));
    let mut results = vec![];
    let began = Instant::now();
    if let Err(e) = &opened {
        let body = json!({"workflow": workflow, "error": e.to_string(), "results": []});
        std::fs::write(out, serde_json::to_string_pretty(&body).unwrap()).unwrap();
        println!("the workflow does not open: {e}");
        return;
    }
    for s in samples["samples"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["set"] == set.as_str())
    {
        let image = expected_dir.join(s["image"].as_str().unwrap());
        let mut request = ov_session::RunRequest::default();
        request.inputs.insert(
            InterfaceId::new("image_path").unwrap(),
            Literal::String(image.display().to_string()),
        );
        let start = Instant::now();
        let outcome = session
            .begin_run_with(&request)
            .and_then(|job| session.finish_run(job.execute()));
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        let row = match outcome {
            Ok(run) => {
                let outputs: serde_json::Map<String, Value> = run
                    .report
                    .outputs
                    .iter()
                    .map(|(k, v)| {
                        // Scalars, texts and small values; a large one (a map,
                        // a tensor) is kept by its size only.
                        let v = serde_json::to_value(v).unwrap_or(Value::Null);
                        let size = v.to_string().len();
                        (
                            k.to_string(),
                            if size > 4096 {
                                json!({"omitted_bytes": size})
                            } else {
                                v
                            },
                        )
                    })
                    .collect();
                json!({"status": run.report.status, "outputs": outputs, "ms": ms})
            }
            Err(e) => json!({"status": "error", "error": e.to_string(), "ms": ms}),
        };
        let mut row = row;
        row["image"] = s["image"].clone();
        results.push(row);
    }
    let body = json!({"workflow": workflow, "set": set, "seconds": began.elapsed().as_secs_f64(), "results": results});
    std::fs::write(out, serde_json::to_string_pretty(&body).unwrap()).unwrap();
    println!("{} images", body["results"].as_array().map_or(0, Vec::len));
}
