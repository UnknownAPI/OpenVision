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
    for example in ["fixtured-inspection", "guarded-log"] {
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
    let outside = call(&client, "open_workflow", json!({"path": "/etc/hostname"})).await;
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
