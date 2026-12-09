//! The agent demonstration: a program that is not part of the server
//! drives `ov-mcp` over stdio with real MCP requests through a complete
//! inspection task and through the ways it can fail, then checks the
//! saved workflow with the `ov` command-line tool.
//!
//! Shared by `examples/agent_demo/main.rs` (run by hand or in CI) and
//! `tests/demonstration.rs`. No language model is involved: the steps are
//! fixed, which is what makes them a regression test.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rmcp::model::{CallToolRequest, CallToolRequestParams, CallToolResult, ClientRequest};
use rmcp::service::{PeerRequestOptions, RunningService};
use rmcp::transport::TokioChildProcess;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{Value, json};

/// Where the programs are and where to work.
pub struct Setup {
    pub server: PathBuf,
    /// The `ov` CLI; without it the final comparison is skipped and says so.
    pub cli: Option<PathBuf>,
    /// An empty directory; the examples are copied into it.
    pub work: PathBuf,
}

/// One request and what came back.
#[derive(serde::Serialize)]
pub struct Exchange {
    pub step: String,
    pub tool: String,
    pub arguments: Value,
    pub is_error: bool,
    /// The structured result, with long arrays shortened for reading.
    pub result: Value,
    pub images: usize,
    pub milliseconds: f64,
}

#[derive(Default, serde::Serialize)]
pub struct Transcript {
    pub exchanges: Vec<Exchange>,
    pub checks: Vec<String>,
    pub skipped: Vec<String>,
}

type Client = RunningService<RoleClient, ()>;

struct Demo {
    client: Client,
    transcript: Transcript,
    step: String,
}

fn shorten(value: &Value) -> Value {
    match value {
        Value::Array(items) if items.len() > 12 => {
            let mut kept: Vec<Value> = items.iter().take(12).map(shorten).collect();
            kept.push(json!(format!("… {} more", items.len() - 12)));
            Value::Array(kept)
        }
        Value::Array(items) => Value::Array(items.iter().map(shorten).collect()),
        Value::Object(map) => {
            Value::Object(map.iter().map(|(k, v)| (k.clone(), shorten(v))).collect())
        }
        Value::String(text) if text.len() > 2000 => {
            let head: String = text.chars().take(2000).collect();
            json!(format!("{head}… ({} bytes)", text.len()))
        }
        other => other.clone(),
    }
}

fn params(tool: &str, arguments: &Value) -> CallToolRequestParams {
    let map = match arguments {
        Value::Object(map) => map.clone(),
        _ => serde_json::Map::new(),
    };
    CallToolRequestParams::new(tool.to_owned()).with_arguments(map)
}

async fn connect(setup: &Setup, extra: &[&str]) -> Result<Client, String> {
    let mut command = tokio::process::Command::new(&setup.server);
    command.arg("--root").arg(&setup.work).args(extra);
    command.env_clear();
    command.stderr(std::process::Stdio::null());
    let transport = TokioChildProcess::new(command).map_err(|e| format!("spawn: {e}"))?;
    ().serve(transport)
        .await
        .map_err(|e| format!("initialize: {e}"))
}

macro_rules! check {
    ($demo:expr, $cond:expr, $($what:tt)+) => {{
        let what = format!($($what)+);
        if $cond {
            $demo.transcript.checks.push(format!("{}: {what}", $demo.step));
        } else {
            return Err(format!("{}: failed: {what}", $demo.step));
        }
    }};
}

impl Demo {
    fn step(&mut self, name: &str) {
        self.step = name.to_owned();
    }

    async fn call(&mut self, tool: &str, arguments: Value) -> Result<CallToolResult, String> {
        let started = Instant::now();
        let result = self
            .client
            .call_tool(params(tool, &arguments))
            .await
            .map_err(|e| format!("{}: {tool}: protocol error: {e}", self.step))?;
        self.record(tool, arguments, &result, started);
        Ok(result)
    }

    fn record(&mut self, tool: &str, arguments: Value, result: &CallToolResult, started: Instant) {
        self.transcript.exchanges.push(Exchange {
            step: self.step.clone(),
            tool: tool.to_owned(),
            arguments: shorten(&arguments),
            is_error: result.is_error == Some(true),
            result: shorten(result.structured_content.as_ref().unwrap_or(&Value::Null)),
            images: result
                .content
                .iter()
                .filter(|c| c.as_image().is_some())
                .count(),
            milliseconds: started.elapsed().as_secs_f64() * 1000.0,
        });
    }

    /// A call that must succeed; its structured result.
    async fn ok(&mut self, tool: &str, arguments: Value) -> Result<Value, String> {
        let result = self.call(tool, arguments).await?;
        let content = result.structured_content.clone().unwrap_or(Value::Null);
        if result.is_error == Some(true) {
            return Err(format!("{}: {tool} failed: {content}", self.step));
        }
        Ok(content)
    }

    /// A call that must fail with `code`.
    async fn fails(&mut self, tool: &str, arguments: Value, code: &str) -> Result<Value, String> {
        let result = self.call(tool, arguments).await?;
        let content = result.structured_content.clone().unwrap_or(Value::Null);
        check!(
            self,
            result.is_error == Some(true) && content["code"] == code,
            "{tool} is refused with `{code}` (got {})",
            content["code"]
        );
        Ok(content)
    }
}

/// Copies the example workflows into `work`.
pub fn prepare(work: &Path) -> Result<(), String> {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    for example in ["fixtured-inspection"] {
        let to = work.join(example);
        std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
        for entry in std::fs::read_dir(examples.join(example)).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            if entry.file_type().map_err(|e| e.to_string())?.is_file() {
                std::fs::copy(entry.path(), to.join(entry.file_name()))
                    .map_err(|e| e.to_string())?;
            }
        }
    }
    std::fs::write(work.join("slow.ovflow.json"), SLOW).map_err(|e| e.to_string())?;
    Ok(())
}

/// A loop that runs for minutes unless something stops it.
const SLOW: &str = r#"{
  "format": "openvision.workflow", "format_version": 3, "name": "Slow",
  "inputs": {}, "outputs": {"x": {"type": "core.float", "source": {"node": "again", "port": "x"}}},
  "subgraphs": {"step": {
    "inputs": {"x": {"type": "core.float"}},
    "outputs": {"x": {"type": "core.float", "source": {"node": "inc", "port": "result"}}},
    "nodes": {"inc": {"type": "std.math.add", "type_version": 1,
                      "inputs": {"a": {"input": "x"}, "b": {"const": 1.0}}}}
  }},
  "nodes": {"again": {"repeat": {"body": "step", "carry": ["x"], "max_iterations": 1000000000},
                      "inputs": {"count": {"const": 1000000000}, "x": {"const": 0.0}}}}
}"#;

const WORKFLOW: &str = "fixtured-inspection/fixtured_inspection.ovflow.json";
const SAVED: &str = "fixtured-inspection/agent_edited.ovflow.json";
const SUITE: &str = "fixtured-inspection/fixtured_inspection.ovtest.json";
const COMPARED: [&str; 6] = [
    "pass",
    "block_ok",
    "ring_ok",
    "block_area",
    "ring_area",
    "part_pixels",
];

/// The whole demonstration. Returns the transcript, or the first step that
/// did not behave as expected.
pub async fn run(setup: &Setup) -> Result<Transcript, String> {
    prepare(&setup.work)?;
    let client = connect(setup, &["--profile", "write"]).await?;
    let mut demo = Demo {
        client,
        transcript: Transcript::default(),
        step: String::new(),
    };
    let result = scenario(&mut demo, setup).await;
    let Demo {
        client,
        mut transcript,
        ..
    } = demo;
    let _ = client.cancel().await;
    result?;
    failure_cases(setup, &mut transcript).await?;
    Ok(transcript)
}

async fn scenario(demo: &mut Demo, setup: &Setup) -> Result<(), String> {
    // ----- 1. start and discover --------------------------------------------
    demo.step("discover");
    let peer = demo.client.peer_info();
    check!(
        demo,
        peer.as_ref()
            .and_then(|p| p.server_info.as_ref())
            .map(|i| i.name.as_str())
            == Some("ov-mcp"),
        "the server introduces itself as ov-mcp"
    );
    let tools = demo
        .client
        .list_all_tools()
        .await
        .map_err(|e| format!("tools/list: {e}"))?;
    check!(demo, tools.len() >= 20, "{} tools are listed", tools.len());
    let info = demo.ok("server_info", json!({})).await?;
    check!(demo, info["profile"] == "write", "the profile is `write`");
    let nodes = demo
        .ok(
            "search_catalog",
            json!({"kind": "nodes", "query": "fixture locate"}),
        )
        .await?;
    check!(
        demo,
        nodes["items"][0]["id"] == "std.fixture.locate",
        "searching nodes for `fixture locate` finds std.fixture.locate first"
    );
    let region_types = demo
        .ok(
            "search_catalog",
            json!({"kind": "types", "query": "rectangle", "limit": 5}),
        )
        .await?;
    check!(
        demo,
        region_types["total"].as_u64().unwrap_or(0) >= 2,
        "rectangle types are found"
    );
    let rectangle = demo
        .ok(
            "describe",
            json!({"kind": "type", "id": "std.rotated_rectangle"}),
        )
        .await?;
    check!(
        demo,
        rectangle["item"]["definition"]["overlay"] == "editable",
        "std.rotated_rectangle is drawn and edited by handles"
    );

    // ----- 2. open and inspect -----------------------------------------------
    demo.step("inspect");
    let opened = demo.ok("open_workflow", json!({"path": WORKFLOW})).await?;
    let doc = opened["document"].as_str().unwrap_or_default().to_owned();
    check!(demo, opened["valid"] == true, "the workflow is valid");
    let interface = demo
        .ok(
            "inspect_workflow",
            json!({"document": doc, "view": "interface"}),
        )
        .await?;
    check!(
        demo,
        interface["result"]["inputs"]["image_path"].is_object(),
        "the interface has the input `image_path`"
    );
    let compact = demo
        .ok(
            "inspect_workflow",
            json!({"document": doc, "view": "compact"}),
        )
        .await?;
    check!(
        demo,
        compact["result"]["text"]
            .as_str()
            .is_some_and(|t| t.contains("block_roi")),
        "the compact view names the region variable"
    );
    let full = demo
        .ok("inspect_workflow", json!({"document": doc, "view": "full"}))
        .await?;
    let block = full["result"]["variables"]["block_roi"].clone();
    check!(
        demo,
        block["value"]["center"]["frame"] == "part",
        "the block region is defined in the part frame"
    );

    // ----- 3. run once; image, spatial metadata, overlays -------------------
    demo.step("first run");
    let run = demo
        .ok(
            "run_workflow",
            json!({"document": doc, "inputs": {"image_path": "rotated.pgm"}}),
        )
        .await?;
    check!(demo, run["status"] == "completed", "the run completes");
    let before = run["outputs"].clone();
    let input = run["images"]
        .as_array()
        .and_then(|images| images.iter().find(|i| i["node"] == "load"))
        .cloned()
        .unwrap_or(Value::Null);
    let handle = input["image"].clone();
    check!(
        demo,
        input["frame"] == "image",
        "the input image is in frame `image`"
    );
    let preview = demo
        .call(
            "get_image",
            json!({"document": doc, "image": handle, "max_dimension": 80}),
        )
        .await?;
    let mapping = preview.structured_content.clone().unwrap_or(Value::Null)["mapping"].clone();
    check!(
        demo,
        mapping["step"] == 2 && mapping["preview_width"] == 80 && mapping["source_width"] == 160,
        "a 160 × 120 image is previewed at 80 × 60 with step 2"
    );
    check!(
        demo,
        preview.content.iter().any(|c| c.as_image().is_some()),
        "the preview arrives as MCP image content"
    );
    let placements = demo
        .ok(
            "placements_for_image",
            json!({"document": doc, "image": handle, "frame": "part"}),
        )
        .await?;
    let placement = placements["candidates"][0]["placement"].clone();
    check!(
        demo,
        placements["candidates"][0]["node"] == "locate" && placement["from"] == "part",
        "the fixture of `locate` places the part frame on the image"
    );
    let drawn = demo
        .ok(
            "literal_overlays",
            json!({"document": doc, "type": block["type"], "literal": block["value"], "placement": placement}),
        )
        .await?;
    check!(
        demo,
        drawn["overlays"][0]["frame"] == "image",
        "the part-frame region is drawn in the image frame"
    );
    let centre = drawn["overlays"][0]["handles"]
        .as_array()
        .and_then(|h| h.iter().find(|h| h["id"] == "center"))
        .cloned()
        .unwrap_or(Value::Null);

    // ----- 4. change the region: drag a handle, dry run, apply ------------
    demo.step("edit");
    let (x, y) = (
        centre["x"].as_f64().unwrap_or(0.0) + 1.0,
        centre["y"].as_f64().unwrap_or(0.0),
    );
    let moved = demo
        .ok(
            "move_handle",
            json!({"document": doc, "type": block["type"], "literal": block["value"],
                   "handle": "center", "x": x, "y": y, "placement": placement}),
        )
        .await?;
    let literal = moved["literal"].clone();
    check!(
        demo,
        literal["center"]["frame"] == "part",
        "the moved region stays in the part frame"
    );
    let mut variable = block.clone();
    variable["value"] = literal.clone();
    let operations = json!([
        {"op": "set_variable", "id": "block_roi", "variable": variable},
        {"op": "set_metadata", "name": "Fixtured inspection (agent edit)",
         "description": full["result"]["description"]}
    ]);
    let revision = opened["revision"].as_u64().unwrap_or(0);
    let dry = demo
        .ok(
            "edit_workflow",
            json!({"document": doc, "operations": operations, "policy": "executable", "dry_run": true}),
        )
        .await?;
    check!(
        demo,
        dry["outcome"]["applied"] == false,
        "the dry run applies nothing"
    );
    let docs = demo.ok("list_documents", json!({})).await?;
    check!(
        demo,
        docs["items"][0]["revision"] == revision,
        "the revision is unchanged after the dry run"
    );
    let applied = demo
        .ok(
            "edit_workflow",
            json!({"document": doc, "operations": operations, "policy": "executable",
                   "expected_revision": revision, "description": "Move the block ROI by 1 px"}),
        )
        .await?;
    let revision = applied["outcome"]["revision"].as_u64().unwrap_or(0);
    check!(
        demo,
        applied["outcome"]["applied"] == true,
        "the patch is applied as one change"
    );

    // ----- 5. validate and run again ---------------------------------------
    demo.step("second run");
    let diagnostics = demo
        .ok(
            "inspect_workflow",
            json!({"document": doc, "view": "diagnostics"}),
        )
        .await?;
    check!(
        demo,
        diagnostics["result"]["valid"] == true,
        "the edited workflow is valid"
    );
    let run = demo
        .ok(
            "run_workflow",
            json!({"document": doc, "inputs": {"image_path": "rotated.pgm"}}),
        )
        .await?;
    check!(
        demo,
        run["status"] == "completed",
        "the edited workflow runs"
    );
    check!(
        demo,
        run["outputs"]["pass"]["value"] == before["pass"]["value"],
        "a 1 px move keeps the verdict"
    );
    check!(
        demo,
        run["total_duration_ns"].as_u64().is_some(),
        "the run reports its duration"
    );
    let after = run["outputs"].clone();
    let mask = demo
        .ok(
            "get_output",
            json!({"document": doc, "node": "mask", "port": "image"}),
        )
        .await?;
    check!(
        demo,
        mask["outputs"][0]["image"]["handle"].is_u64(),
        "the intermediate mask image has a handle"
    );
    let mask_preview = demo
        .ok(
            "get_image",
            json!({"document": doc, "image": mask["outputs"][0]["image"]["handle"], "max_dimension": 40}),
        )
        .await?;
    check!(
        demo,
        mask_preview["mapping"]["step"] == 4,
        "the mask is previewed with step 4"
    );
    let overlays = demo
        .ok(
            "get_output",
            json!({"document": doc, "node": "block", "port": "placed"}),
        )
        .await?;
    check!(
        demo,
        overlays["outputs"][0]["overlays"][0]["frame"] == "image",
        "the placed block region has an image-frame overlay"
    );

    // ----- 6. tests and benchmark ------------------------------------------
    demo.step("tests and benchmark");
    let suite = demo.ok("run_tests", json!({"path": SUITE})).await?;
    check!(
        demo,
        suite["passed"] == true,
        "the example suite passes ({} of {})",
        suite["cases_passed"],
        suite["cases"]
    );
    let bench = demo
        .ok(
            "benchmark_workflow",
            json!({"document": doc, "iterations": 5, "warmup": 1, "inputs": {"image_path": "rotated.pgm"}}),
        )
        .await?;
    check!(
        demo,
        bench["report"]["iterations"] == 5,
        "five measured runs"
    );

    // ----- 7. save, reopen with the CLI, compare ---------------------------
    demo.step("save and compare");
    let saved = demo
        .ok("save_workflow", json!({"document": doc, "path": SAVED}))
        .await?;
    check!(demo, saved["path"] == SAVED, "saved under the root");
    let _ = revision;
    match &setup.cli {
        Some(cli) => {
            let output = std::process::Command::new(cli)
                .arg("run")
                .arg(setup.work.join(SAVED))
                .args(["-i", "image_path=rotated.pgm", "--json"])
                .output()
                .map_err(|e| format!("ov run: {e}"))?;
            let report: Value = serde_json::from_slice(&output.stdout)
                .map_err(|e| format!("ov run printed no JSON: {e}"))?;
            check!(
                demo,
                report["status"] == "completed",
                "`ov run` completes the saved workflow"
            );
            for name in COMPARED {
                check!(
                    demo,
                    report["outputs"][name]["value"] == after[name]["value"],
                    "output `{name}`: CLI {} = MCP {}",
                    report["outputs"][name]["value"],
                    after[name]["value"]
                );
            }
        }
        None => demo
            .transcript
            .skipped
            .push("save and compare: no `ov` binary was given".into()),
    }
    Ok(())
}

async fn failure_cases(setup: &Setup, transcript: &mut Transcript) -> Result<(), String> {
    let client = connect(
        setup,
        &[
            "--profile",
            "run",
            "--max-run-duration-ms",
            "120000",
            "--max-run-operations",
            "100000000000",
        ],
    )
    .await?;
    let mut demo = Demo {
        client,
        transcript: std::mem::take(transcript),
        step: "failures".into(),
    };
    let outcome = failures(&mut demo).await;
    let Demo {
        client,
        transcript: done,
        ..
    } = demo;
    *transcript = done;
    let _ = client.cancel().await;
    outcome?;

    // A server started read-only refuses to run.
    let client = connect(setup, &["--profile", "read"]).await?;
    let mut demo = Demo {
        client,
        transcript: std::mem::take(transcript),
        step: "permission".into(),
    };
    let outcome = async {
        let opened = demo.ok("open_workflow", json!({"path": WORKFLOW})).await?;
        demo.fails(
            "run_workflow",
            json!({"document": opened["document"]}),
            "permission-denied",
        )
        .await?;
        // The directory above the root exists, and is outside it.
        demo.fails("open_workflow", json!({"path": ".."}), "path-outside-roots")
            .await?;
        Ok::<_, String>(())
    }
    .await;
    let Demo {
        client,
        transcript: done,
        ..
    } = demo;
    *transcript = done;
    let _ = client.cancel().await;
    outcome
}

async fn failures(demo: &mut Demo) -> Result<(), String> {
    let opened = demo.ok("open_workflow", json!({"path": WORKFLOW})).await?;
    let doc = opened["document"].as_str().unwrap_or_default().to_owned();
    let revision = opened["revision"].as_u64().unwrap_or(0);

    demo.step("invalid input");
    demo.fails(
        "run_workflow",
        json!({"document": doc, "inputs": {"image_path": 5}}),
        "run-input",
    )
    .await?;

    demo.step("unknown node");
    demo.fails(
        "edit_workflow",
        json!({"document": doc, "dry_run": true,
               "operations": [{"op": "add_node", "node_type": "std.no_such_node", "id": "x", "position": null}]}),
        "operation-rejected",
    )
    .await?;

    demo.step("incompatible types");
    let incompatible = demo
        .call(
            "edit_workflow",
            json!({"document": doc, "expected_revision": revision, "policy": "executable",
                   "operations": [{"op": "connect", "from_node": "load", "from_port": "image",
                                   "to_node": "mask", "to_port": "threshold"}]}),
        )
        .await?;
    let content = incompatible
        .structured_content
        .clone()
        .unwrap_or(Value::Null);
    check!(
        demo,
        incompatible.is_error == Some(true)
            && content["code"] == "not-executable"
            && content["diagnostics"][0]["code"] == "type-mismatch",
        "connecting an image to an integer is refused: not-executable, type-mismatch"
    );

    demo.step("invalid frame");
    demo.ok(
        "run_workflow",
        json!({"document": doc, "inputs": {"image_path": "rotated.pgm"}}),
    )
    .await?;
    let image_frame_rect = json!({"center": {"frame": "image", "x": 10.0, "y": 10.0},
                                  "width": 4.0, "height": 4.0, "angle": {"value": 0.0, "unit": "deg"}});
    let placement =
        json!({"from": "part", "to": "image", "x": 0.0, "y": 0.0, "angle": 0.0, "scale": 1.0});
    demo.fails(
        "literal_overlays",
        json!({"document": doc, "type": "std.rotated_rectangle", "literal": image_frame_rect,
               "placement": placement}),
        "frame-mismatch",
    )
    .await?;

    demo.step("stale revision");
    demo.fails(
        "edit_workflow",
        json!({"document": doc, "expected_revision": revision + 3,
               "operations": [{"op": "set_metadata", "name": "x", "description": ""}]}),
        "stale-revision",
    )
    .await?;

    demo.step("failed atomic patch");
    let failed = demo
        .call(
            "edit_workflow",
            json!({"document": doc, "expected_revision": revision,
            "operations": [
                {"op": "set_metadata", "name": "Half done", "description": ""},
                {"op": "remove_node", "node": "no_such_node"}
            ]}),
        )
        .await?;
    check!(
        demo,
        failed.is_error == Some(true),
        "a patch with a failing operation is refused"
    );
    let docs = demo.ok("list_documents", json!({})).await?;
    check!(
        demo,
        docs["items"][0]["revision"] == revision
            && docs["items"][0]["name"] == "Fixtured inspection",
        "and nothing of it was applied"
    );

    demo.step("unavailable image");
    demo.fails(
        "get_image",
        json!({"document": doc, "image": 999_999}),
        "stale-image",
    )
    .await?;

    demo.step("resource limit");
    let limited = demo
        .ok(
            "run_workflow",
            json!({"document": doc, "budget": {"max_operations": 2}}),
        )
        .await?;
    check!(
        demo,
        limited["status"] == "failed" && limited.to_string().contains("budget"),
        "a run over its operation budget is invalid"
    );

    demo.step("cancellation");
    let slow = demo
        .ok("open_workflow", json!({"path": "slow.ovflow.json"}))
        .await?;
    let request = ClientRequest::CallToolRequest(CallToolRequest::new(params(
        "run_workflow",
        &json!({"document": slow["document"]}),
    )));
    let started = Instant::now();
    let handle = demo
        .client
        .peer()
        .send_cancellable_request(request, PeerRequestOptions::no_options())
        .await
        .map_err(|e| format!("send: {e}"))?;
    tokio::time::sleep(Duration::from_millis(300)).await;
    handle
        .cancel(Some("the demonstration cancels".into()))
        .await
        .map_err(|e| format!("cancel: {e}"))?;
    let docs = demo.ok("list_documents", json!({})).await?;
    let last = docs["items"]
        .as_array()
        .and_then(|items| items.iter().find(|d| d["document"] == slow["document"]))
        .map(|d| d["last_run"]["status"].clone())
        .unwrap_or(Value::Null);
    check!(
        demo,
        last == "cancelled" && started.elapsed() < Duration::from_secs(30),
        "a cancelled request stops its run ({last}, after {:?})",
        started.elapsed()
    );
    Ok(())
}
