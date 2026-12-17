//! An agent works on a training over the protocol, as any MCP client does:
//! it looks, proposes a configuration, and trains only on a server a person
//! allowed that for. What only a person decides stays refused.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../ov-train/tests/common/mod.rs"]
mod common;

use std::path::Path;
use std::time::Duration;

use rmcp::model::CallToolRequestParams;
use rmcp::service::RunningService;
use rmcp::transport::TokioChildProcess;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{Value, json};

struct Client(RunningService<RoleClient, ()>);

impl Client {
    async fn new(root: &Path, extra: &[&str]) -> Self {
        let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_ov-mcp"));
        command.arg("--root").arg(root).args(extra).env_clear();
        command.stderr(std::process::Stdio::null());
        let transport = TokioChildProcess::new(command).unwrap();
        Self(().serve(transport).await.unwrap())
    }

    async fn tools(&self) -> Vec<String> {
        let all = self.0.list_all_tools().await.unwrap();
        all.iter().map(|t| t.name.to_string()).collect()
    }

    async fn call(&self, tool: &str, args: Value) -> Result<Value, String> {
        let Value::Object(args) = args else {
            panic!("arguments are an object")
        };
        let asked = CallToolRequestParams::new(tool.to_owned()).with_arguments(args);
        let done = self.0.call_tool(asked).await.unwrap();
        let v = done.structured_content.expect("structured content");
        if done.is_error == Some(true) {
            return Err(v["code"].as_str().unwrap_or("?").to_owned());
        }
        Ok(v)
    }

    async fn ask(&self, tool: &str, request: Value) -> Result<Value, String> {
        let args = json!({"dataset": "sides", "request": request});
        let done = self.call(tool, args).await;
        done.map(|mut v| v["answer"].take())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_proposes_and_trains_only_where_a_person_allowed_it() {
    let root = common::folder();
    drop(common::dataset(&root.0));

    // Who may only look sees one tool, and what it would take to do more.
    let c = Client::new(&root.0, &["--profile", "read"]).await;
    let tools = c.tools().await;
    assert!(tools.contains(&"train_ask".into()));
    for hidden in ["train_run", "train_configure", "train_execute"] {
        assert!(!tools.contains(&hidden.into()), "{hidden}");
    }
    let table = c.call("train_operations", json!({})).await.unwrap();
    let by = |op: &str| {
        let all = table["operations"].as_array().unwrap();
        all.iter().find(|o| o["op"] == op).unwrap()["tool"].clone()
    };
    assert_eq!(by("start"), "train_execute");
    assert_eq!(by("sweep"), "train_configure");
    assert_eq!(by("select"), "train_run");
    assert_eq!(by("approve"), "person");
    let tasks = c.ask("train_ask", json!({"op": "tasks"})).await.unwrap();
    assert!(tasks.as_array().unwrap().iter().any(|t| {
        t["task"] == "classification" && t["problem"].is_null() && t["training"] == 36
    }));
    let outline =
        json!({"op": "outline", "task": "classification", "architecture": "example.linear"});
    let mut definition = c.ask("train_ask", outline).await.unwrap();
    definition["parameters"]["epochs"] = json!(40);
    definition["picture"] = json!({"width": 10, "height": 8, "fit": "stretch"});
    let review = json!({"op": "review", "definition": definition});
    c.ask("train_ask", review).await.unwrap();
    let create = json!({"op": "create", "definition": definition});
    let refused = c.ask("train_configure", create.clone()).await;
    assert_eq!(refused.unwrap_err(), "permission-denied");
    drop(c);

    // Who may write proposes experiments, and still trains nothing.
    let c = Client::new(&root.0, &["--profile", "write"]).await;
    assert!(!c.tools().await.contains(&"train_execute".into()));
    let made = c.ask("train_configure", create).await.unwrap();
    assert_eq!(made["state"]["status"], "draft");
    assert_eq!(made["experiment"]["by"]["agent"], true);
    let start = json!({"op": "start", "experiment": "t0001"});
    let refused = c.ask("train_execute", start.clone()).await;
    assert_eq!(refused.unwrap_err(), "training-not-allowed");
    let refused = c.ask("train_configure", start.clone()).await;
    assert_eq!(refused.unwrap_err(), "training-not-allowed");
    let listed = c.ask("train_ask", json!({"op": "experiments"})).await;
    assert_eq!(listed.unwrap()[0]["status"], "draft");
    drop(c);

    let c = Client::new(&root.0, &["--profile", "write", "--allow-training"]).await;
    let info = c.call("server_info", json!({})).await.unwrap();
    let allowed = info["permissions"].as_array().unwrap();
    assert!(allowed.contains(&json!("train")), "{info}");
    c.ask("train_execute", start).await.unwrap();
    let look = json!({"op": "experiment", "experiment": "t0001"});
    let status = loop {
        let seen = c.ask("train_ask", look.clone()).await.unwrap();
        let status = seen["state"]["status"].as_str().unwrap().to_owned();
        if ["completed", "failed", "cancelled", "interrupted"].contains(&status.as_str()) {
            break status;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    let log = c
        .ask("train_ask", json!({"op": "log", "experiment": "t0001"}))
        .await;
    assert_eq!(status, "completed", "{log:?}");
    let curves = json!({"op": "curves", "experiment": "t0001"});
    let curves = c.ask("train_ask", curves).await.unwrap();
    assert_eq!(curves["training.loss"].as_array().unwrap().len(), 40);
    let export = json!({"op": "export", "experiment": "t0001"});
    let model = c.ask("train_execute", export).await.unwrap();
    assert_eq!(model["stage"], "compatible");
    // Its file as every other tool takes it: from the server root.
    let resource = model["resource"].as_str().unwrap();
    assert!(resource.starts_with("sides/"), "{model}");
    let inspected = c.call("inspect_resource", json!({"path": resource})).await;
    assert!(inspected.is_ok(), "{inspected:?}");
    let test = json!({"condition": {"is": "partition", "partition": "validation"}});
    let evaluate = json!({"op": "evaluate", "model": "m0001", "query": test});
    let evidence = c.ask("train_run", evaluate).await.unwrap();
    assert!(evidence["study"].is_string());
    let select = json!({"op": "select", "budget": 4, "by": "openvision.margin",
                        "asked": {"from": "model", "model": "m0001"}});
    let chosen = c.ask("train_run", select).await;
    assert!(chosen.is_ok(), "{chosen:?}");

    // Whatever the server may do.
    for op in [
        json!({"op": "approve", "model": "m0001"}),
        json!({"op": "delete_model", "model": "m0001"}),
        json!({"op": "delete_experiment", "experiment": "t0001"}),
        json!({"op": "transfer", "experiment": "t0001", "allow": true}),
    ] {
        let refused = c.ask("train_execute", op).await;
        assert_eq!(refused.unwrap_err(), "person-required");
    }
    // A file outside the folders of the server is not read.
    let mut outside = definition.clone();
    let file = std::env::temp_dir().join("elsewhere.onnx");
    outside["initialization"] = json!({"id": "example", "file": file});
    let create = json!({"op": "create", "definition": outside});
    let refused = c.ask("train_configure", create).await.unwrap_err();
    assert!(
        ["not-found", "path-outside-roots"].contains(&refused.as_str()),
        "{refused}"
    );
}

#[test]
fn training_is_allowed_only_to_a_server_that_may_write() {
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_ov-mcp"))
        .args(["--profile", "run", "--allow-training"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
    let said = String::from_utf8_lossy(&o.stderr);
    assert!(said.contains("--profile write"), "{said}");
}
