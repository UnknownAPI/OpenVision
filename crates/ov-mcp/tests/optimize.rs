//! An agent looks for better settings over the protocol. A search needs the
//! permission for long computations, and nothing it does changes a workflow
//! or deletes a trial.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../ov-optimize/tests/common/mod.rs"]
mod common;

use std::path::Path;

use rmcp::model::CallToolRequestParams;
use rmcp::service::RunningService;
use rmcp::transport::TokioChildProcess;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{Value, json};

struct Client(RunningService<RoleClient, ()>);

impl Client {
    async fn new(root: &Path, extra: &[&str]) -> Self {
        let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_ov-mcp"));
        command.arg("--root").arg(root).args(extra);
        command.stderr(std::process::Stdio::null());
        let transport = TokioChildProcess::new(command).unwrap();
        Self(().serve(transport).await.unwrap())
    }

    async fn ask(&self, tool: &str, request: Value) -> Result<Value, String> {
        let Value::Object(args) = json!({"dataset": "plates", "request": request}) else {
            panic!("arguments are an object")
        };
        let asked = CallToolRequestParams::new(tool.to_owned()).with_arguments(args);
        let done = self.0.call_tool(asked).await.unwrap();
        let mut v = done.structured_content.expect("structured content");
        if done.is_error == Some(true) {
            return Err(v["code"].as_str().unwrap_or("?").to_owned());
        }
        Ok(v["answer"].take())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_searches_where_a_person_allowed_it_and_proposes() {
    let root = common::folder();
    drop(common::plates(&root.0));
    let workflow = common::workflow(&root.0);
    let before = std::fs::read(&workflow).unwrap();
    let create = json!({"op": "create", "definition": common::asked(&workflow)});

    let c = Client::new(&root.0, &["--profile", "read"]).await;
    let found = c.ask(
        "optimize_ask",
        json!({"op": "adjustable", "path": "finder.ovwf.json"}),
    );
    assert_eq!(found.await.unwrap()[0]["name"], "level");
    let no = c.ask("optimize_configure", create.clone()).await;
    assert_eq!(no, Err("permission-denied".into()));

    let c = Client::new(&root.0, &["--profile", "write"]).await;
    let made = c.ask("optimize_configure", create).await.unwrap();
    assert_eq!(made["record"]["by"]["agent"], true);
    let run = json!({"op": "run", "optimization": "o0001"});
    let no = c.ask("optimize_execute", run.clone()).await;
    assert_eq!(no, Err("training-not-allowed".into()));

    let c = Client::new(&root.0, &["--profile", "write", "--allow-training"]).await;
    assert_eq!(
        c.ask("optimize_ask", run.clone()).await,
        Err("wrong-tool".into())
    );
    let done = c.ask("optimize_execute", run).await.unwrap();
    assert_eq!(
        (&done["status"], &done["done"]),
        (&json!("ended"), &json!(16))
    );
    let of = |op: &str, more: Value| {
        let mut asked = more;
        asked["op"] = op.into();
        asked["optimization"] = "o0001".into();
        asked
    };
    let analysis = c
        .ask("optimize_ask", of("analyze", json!({})))
        .await
        .unwrap();
    let best = &analysis["best"][0]["trial"];
    let choice = of("select", json!({"trial": best, "reason": "no dust"}));
    let chosen = c.ask("optimize_configure", choice).await.unwrap();
    assert_eq!(chosen["selection"]["by"]["agent"], true);
    assert_eq!(chosen["patch"]["operations"].as_array().unwrap().len(), 1);
    assert_eq!(std::fs::read(&workflow).unwrap(), before);
    for tool in ["optimize_configure", "optimize_execute"] {
        let no = c.ask(tool, of("delete", json!({}))).await;
        assert_eq!(no, Err("person-required".into()));
    }
}
