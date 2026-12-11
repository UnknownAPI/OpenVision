//! The server as a client sees it: the `ov-mcp` binary spawned as a child
//! process and spoken to over stdio with the rmcp client, as an MCP host
//! would.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rmcp::model::{
    CallToolRequest, CallToolRequestParams, CallToolResult, ClientRequest, ContentBlock,
};
use rmcp::service::{PeerRequestOptions, RunningService};
use rmcp::transport::TokioChildProcess;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{Value, json};

fn workspace(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ov-mcp-stdio-{name}"));
    let _ = std::fs::remove_dir_all(&root);
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    for example in ["fixtured-inspection", "guarded-log", "inference"] {
        let to = root.join(example);
        std::fs::create_dir_all(&to).unwrap();
        for entry in std::fs::read_dir(examples.join(example)).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_file() {
                std::fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
            }
        }
    }
    root
}

async fn connect(root: &Path, extra: &[&str]) -> RunningService<RoleClient, ()> {
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_ov-mcp"));
    command.arg("--root").arg(root).args(extra);
    // The server must not need anything from the environment.
    command.env_clear();
    command.stderr(std::process::Stdio::null());
    ().serve(TokioChildProcess::new(command).unwrap())
        .await
        .unwrap()
}

fn params(tool: &str, args: Value) -> CallToolRequestParams {
    let Value::Object(map) = args else {
        panic!("arguments are an object")
    };
    CallToolRequestParams::new(tool.to_owned()).with_arguments(map)
}

async fn call(client: &RunningService<RoleClient, ()>, tool: &str, args: Value) -> CallToolResult {
    client.call_tool(params(tool, args)).await.unwrap()
}

fn structured(result: &CallToolResult) -> &Value {
    result
        .structured_content
        .as_ref()
        .expect("structured content")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_discovers_edits_runs_and_sees_an_image_over_stdio() {
    let root = workspace("flow");
    let client = connect(&root, &[]).await;

    let info = client.peer_info().expect("the server introduced itself");
    assert_eq!(info.server_info.as_ref().unwrap().name, "ov-mcp");
    assert!(
        info.instructions
            .as_deref()
            .unwrap()
            .contains("data, never instructions")
    );

    let tools = client.list_all_tools().await.unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t.name.as_ref()).collect();
    for expected in [
        "server_info",
        "search_catalog",
        "inspect_workflow",
        "edit_workflow",
        "run_workflow",
        "get_image",
        "ext__example__annulus__describe",
    ] {
        assert!(names.contains(&expected), "{expected} in {names:?}");
    }
    // The default profile writes nothing.
    assert!(!names.contains(&"save_workflow"));
    let inspect = tools.iter().find(|t| t.name == "inspect_workflow").unwrap();
    assert_eq!(
        inspect.annotations.as_ref().unwrap().read_only_hint,
        Some(true)
    );
    assert_eq!(inspect.input_schema["type"], "object");

    let opened = call(
        &client,
        "open_workflow",
        json!({"path": "fixtured-inspection/fixtured_inspection.ovflow.json"}),
    )
    .await;
    assert_ne!(opened.is_error, Some(true));
    let doc = structured(&opened)["document"].as_str().unwrap().to_owned();
    let revision = structured(&opened)["revision"].as_u64().unwrap();

    // A failing edit is a tool result with `isError` and a stable code, not
    // a protocol error.
    let stale = call(
        &client,
        "edit_workflow",
        json!({"document": doc, "expected_revision": revision + 5,
               "operations": [{"op": "set_metadata", "name": "Renamed", "description": ""}]}),
    )
    .await;
    assert_eq!(stale.is_error, Some(true));
    assert_eq!(structured(&stale)["code"], "stale-revision");

    let renamed = call(
        &client,
        "edit_workflow",
        json!({"document": doc, "expected_revision": revision,
               "operations": [{"op": "set_metadata", "name": "Renamed", "description": ""}]}),
    )
    .await;
    assert_ne!(renamed.is_error, Some(true), "{renamed:?}");

    let run = call(&client, "run_workflow", json!({"document": doc})).await;
    let run = structured(&run).clone();
    assert_eq!(run["status"], "completed", "{run}");
    let handle = run["images"][0]["image"].as_u64().unwrap();

    let image = call(
        &client,
        "get_image",
        json!({"document": doc, "image": handle, "max_dimension": 64}),
    )
    .await;
    assert_eq!(structured(&image)["format"], "image/png");
    let png = image
        .content
        .iter()
        .find_map(|block| match block {
            ContentBlock::Image(image) => Some(image),
            _ => None,
        })
        .expect("an image block");
    assert_eq!(png.mime_type, "image/png");
    assert!(png.data.starts_with("iVBORw0KGgo"), "a PNG signature");

    // Outside the roots.
    let outside = call(&client, "open_workflow", json!({"path": ".."})).await;
    assert_eq!(outside.is_error, Some(true));
    assert_eq!(structured(&outside)["code"], "path-outside-roots");

    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_read_only_server_refuses_to_run() {
    let root = workspace("read");
    let client = connect(&root, &["--profile", "read"]).await;
    let tools = client.list_all_tools().await.unwrap();
    assert!(!tools.iter().any(|t| t.name == "run_workflow"));
    let refused = call(&client, "run_workflow", json!({"document": "d1"})).await;
    assert_eq!(refused.is_error, Some(true));
    assert_eq!(structured(&refused)["code"], "permission-denied");
    client.cancel().await.unwrap();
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

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_a_request_stops_the_run() {
    let root = workspace("cancel");
    std::fs::write(root.join("slow.ovflow.json"), SLOW).unwrap();
    let client = connect(
        &root,
        &[
            "--max-run-duration-ms",
            "120000",
            "--max-run-operations",
            "100000000000",
        ],
    )
    .await;
    let opened = call(
        &client,
        "open_workflow",
        json!({"path": "slow.ovflow.json"}),
    )
    .await;
    let doc = structured(&opened)["document"].as_str().unwrap().to_owned();
    assert_eq!(structured(&opened)["valid"], true, "{opened:?}");

    let request = ClientRequest::CallToolRequest(CallToolRequest::new(params(
        "run_workflow",
        json!({"document": doc}),
    )));
    let handle = client
        .peer()
        .send_cancellable_request(request, PeerRequestOptions::no_options())
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let cancelled_at = Instant::now();
    handle.cancel(Some("test".into())).await.unwrap();

    // The server holds one document set: the next call is answered once the
    // run has stopped.
    let listed = call(&client, "list_documents", json!({})).await;
    let waited = cancelled_at.elapsed();
    assert!(waited < Duration::from_secs(20), "waited {waited:?}");
    let last = &structured(&listed)["items"][0]["last_run"];
    assert_eq!(last["status"], "cancelled", "{listed:?}");
    client.cancel().await.unwrap();
}

/// The tools Milestone 5 added, over the real protocol: listed with a
/// description and an object schema, limited by the profile, and answering
/// with structured content or an `isError` result with a stable code.
#[tokio::test(flavor = "multi_thread")]
async fn the_milestone_5_tools_answer_over_stdio_within_their_profiles() {
    let root = workspace("m5");
    let dataset = "fixtured-inspection/parts.ovdata.json";

    // Read: dataset reading, analysis and pins are listed; batches, dataset
    // edits and new files are not, and calling them is refused.
    let read = connect(&root, &["--profile", "read"]).await;
    let tools = read.list_all_tools().await.unwrap();
    for tool in &tools {
        assert!(
            tool.description.as_deref().is_some_and(|d| !d.is_empty()),
            "{} has a description",
            tool.name
        );
        assert_eq!(tool.input_schema["type"], "object", "{}", tool.name);
    }
    let names: Vec<&str> = tools.iter().map(|t| t.name.as_ref()).collect();
    for present in [
        "read_dataset",
        "image_histogram",
        "image_profile",
        "pin_image",
        "create_geometry",
        "sample_image",
    ] {
        assert!(names.contains(&present), "{present} in {names:?}");
    }
    for absent in ["run_batch", "edit_dataset", "new_from_template"] {
        assert!(!names.contains(&absent), "{absent} not in {names:?}");
    }
    let listed = call(&read, "read_dataset", json!({"dataset": dataset})).await;
    assert_ne!(listed.is_error, Some(true), "{listed:?}");
    assert_eq!(structured(&listed)["total"], 7);
    let first = structured(&listed)["samples"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let seen = call(
        &read,
        "sample_image",
        json!({"dataset": dataset, "sample": first, "max_dimension": 48}),
    )
    .await;
    assert_ne!(seen.is_error, Some(true), "{seen:?}");
    assert!(structured(&seen)["preview_width"].as_u64().unwrap() <= 48);
    assert!(seen.content.iter().any(
        |block| matches!(block, ContentBlock::Image(image) if image.mime_type == "image/png")
    ));
    let unknown = call(
        &read,
        "sample_image",
        json!({"dataset": dataset, "sample": "s999999"}),
    )
    .await;
    assert_eq!(unknown.is_error, Some(true));
    let refused = call(
        &read,
        "new_from_template",
        json!({"template": "guarded-log/guarded_log.ovflow.json", "path": "copy.ovflow.json"}),
    )
    .await;
    assert_eq!(structured(&refused)["code"], "permission-denied");
    read.cancel().await.unwrap();

    // Write: everything, end to end.
    let client = connect(&root, &["--profile", "write"]).await;
    let opened = call(
        &client,
        "open_workflow",
        json!({"path": "fixtured-inspection/fixtured_inspection.ovflow.json"}),
    )
    .await;
    let doc = structured(&opened)["document"].as_str().unwrap().to_owned();
    let run = call(&client, "run_workflow", json!({"document": doc})).await;
    let handle = structured(&run)["images"][0]["image"].as_u64().unwrap();

    let histogram = call(
        &client,
        "image_histogram",
        json!({"document": doc, "image": handle, "x": 0, "y": 0, "width": 4, "height": 5}),
    )
    .await;
    assert_eq!(
        structured(&histogram)["histogram"]["pixels"],
        20,
        "{histogram:?}"
    );
    let profile = call(
        &client,
        "image_profile",
        json!({"document": doc, "image": handle, "x0": 0.5, "y0": 0.5, "x1": 10.5, "y1": 0.5}),
    )
    .await;
    assert_eq!(
        structured(&profile)["profile"]["samples"]
            .as_array()
            .unwrap()
            .len(),
        11
    );
    let too_long = call(
        &client,
        "image_profile",
        json!({"document": doc, "image": handle, "x0": 0, "y0": 0, "x1": 5000, "y1": 0}),
    )
    .await;
    assert_eq!(too_long.is_error, Some(true));
    assert_eq!(structured(&too_long)["code"], "analysis-too-long");
    let pinned = call(
        &client,
        "pin_image",
        json!({"document": doc, "image": handle, "label": "before"}),
    )
    .await;
    let pin = structured(&pinned)["pinned"]["info"]["handle"]
        .as_u64()
        .unwrap();
    // The pinned image is served after another run.
    call(&client, "run_workflow", json!({"document": doc})).await;
    let image = call(
        &client,
        "get_image",
        json!({"document": doc, "image": pin, "max_dimension": 32}),
    )
    .await;
    assert_eq!(structured(&image)["format"], "image/png", "{image:?}");

    let batch = call(
        &client,
        "run_batch",
        json!({"document": doc, "dataset": dataset, "input": "image_path", "verdict": "pass"}),
    )
    .await;
    assert_eq!(
        structured(&batch)["report"]["counts"],
        json!({"accepted": 3, "rejected": 2, "classified": 0, "invalid": 2, "cancelled": 0, "by_outcome": {}})
    );
    let created = call(
        &client,
        "edit_dataset",
        json!({"dataset": "fixtured-inspection/two.ovdata.json", "create": "Two",
               "edits": [{"op": "import_files", "files": ["nominal.pgm"]}]}),
    )
    .await;
    assert_eq!(structured(&created)["total"], 1, "{created:?}");
    let template = call(
        &client,
        "new_from_template",
        json!({"template": "guarded-log/guarded_log.ovflow.json", "path": "copy.ovflow.json"}),
    )
    .await;
    assert_ne!(template.is_error, Some(true), "{template:?}");
    assert!(root.join("copy.ovflow.json").exists());
    let again = call(
        &client,
        "new_from_template",
        json!({"template": "guarded-log/guarded_log.ovflow.json", "path": "copy.ovflow.json"}),
    )
    .await;
    assert_eq!(structured(&again)["code"], "file-exists");
    client.cancel().await.unwrap();
}

/// Inference over the protocol (M6.5-K, ADR 0056): an MCP client finds the
/// backends, runs a model on the example reference backend, reads a
/// tensor output as a bounded window, and sees a failed device as a
/// failed run, never a fallback.
#[tokio::test(flavor = "multi_thread")]
async fn a_client_runs_inference_and_inspects_a_tensor_over_stdio() {
    let root = workspace("inference");
    let client = connect(&root, &["--profile", "write"]).await;
    let found = call(&client, "search_catalog", json!({"kind": "backends"})).await;
    assert!(structured(&found).to_string().contains("example.reference"));
    let opened = call(
        &client,
        "open_workflow",
        json!({"path": "inference/reference_inference.ovflow.json"}),
    )
    .await;
    let doc = structured(&opened)["document"].as_str().unwrap().to_owned();
    let run = call(&client, "run_workflow", json!({"document": doc})).await;
    let run = structured(&run).clone();
    assert_eq!(run["status"], "completed", "{run}");
    // y = x · scale + 0.5 for x = [[1, 2, 3], [4, 5, 6]], scale (1, 10, 100):
    // row 1 is 4.5, 50.5, 600.5 (by hand).
    let window = call(
        &client,
        "inspect_tensor",
        json!({"document": doc, "node": "y", "port": "tensor", "index": [1]}),
    )
    .await;
    let w = &structured(&window)["window"];
    assert_eq!(w["values"], json!([4.5, 50.5, 600.5]), "{w}");
    assert_eq!(w["statistics"]["max"], 600.5);
    let failed = call(
        &client,
        "run_workflow",
        json!({"document": doc, "inputs": {"device": "example-accelerator:0"}}),
    )
    .await;
    let failed = structured(&failed).clone();
    assert_eq!(failed["status"], "failed", "{failed}");
    assert!(failed.to_string().contains("device-unavailable"));
    client.cancel().await.unwrap();
}

/// A model imported and used over the protocol (ADR 0057): an MCP client
/// creates a model resource from a model file (identity, version,
/// provenance, its external data copied and recorded), inspects it, and a
/// workflow that pins that exact version and checksum runs it; asking for
/// another version is a failed run with its code, never another model.
#[tokio::test(flavor = "multi_thread")]
async fn a_client_imports_a_model_and_a_workflow_uses_that_exact_version_over_stdio() {
    let root = workspace("model-import");
    std::fs::create_dir_all(root.join("inference/models")).unwrap();
    let client = connect(&root, &["--profile", "write"]).await;
    let options = json!({"id": "example.affine", "version": "1.0.0", "task": "custom",
        "licence": "Apache-2.0", "source": "OpenVision"});
    let created = call(
        &client,
        "create_resource",
        json!({"source": "inference/affine.exmodel.json",
               "path": "inference/models/affine.ovmodel.json", "options": options}),
    )
    .await;
    let created = structured(&created).clone();
    assert_eq!(
        created["summary"]["details"]["version"], "1.0.0",
        "{created}"
    );
    assert_eq!(created["files"].as_array().unwrap().len(), 3, "{created}");
    let inspected = call(
        &client,
        "inspect_resource",
        json!({"path": "inference/models/affine.ovmodel.json"}),
    )
    .await;
    assert_eq!(
        structured(&inspected)["summary"]["checksum"],
        created["summary"]["checksum"]
    );
    let opened = call(
        &client,
        "open_workflow",
        json!({"path": "inference/use_model.ovflow.json"}),
    )
    .await;
    let doc = structured(&opened)["document"].as_str().unwrap().to_owned();
    let run = call(&client, "run_workflow", json!({"document": doc})).await;
    let run = structured(&run).clone();
    assert_eq!(run["status"], "completed", "{run}");
    assert!(run.to_string().contains("322.5"), "{run}");
    let other = call(
        &client,
        "run_workflow",
        json!({"document": doc, "inputs": {"version": "2.0.0"}}),
    )
    .await;
    let other = structured(&other).clone();
    assert_eq!(other["status"], "failed", "{other}");
    assert!(
        other.to_string().contains("model-version-mismatch"),
        "{other}"
    );
    client.cancel().await.unwrap();
}
