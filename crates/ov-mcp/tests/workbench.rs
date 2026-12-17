//! An agent works on a workflow over the protocol: it looks, measures, tries
//! a change in an experiment of its own and proposes it. Taking it over is
//! refused.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use rmcp::model::CallToolRequestParams;
use rmcp::service::RunningService;
use rmcp::transport::TokioChildProcess;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{Value, json};

struct Client(RunningService<RoleClient, ()>);

impl Client {
    async fn new(root: &Path, profile: &str) -> Self {
        let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_ov-mcp"));
        command.arg("--root").arg(root).args(["--profile", profile]);
        command.stderr(std::process::Stdio::null());
        let transport = TokioChildProcess::new(command).unwrap();
        Self(().serve(transport).await.unwrap())
    }

    async fn ask(&self, tool: &str, request: Value) -> Result<Value, String> {
        let Value::Object(args) = json!({ "request": request }) else {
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

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const WORKFLOW: &str = "foreground_ratio.ovflow.json";
const FILE: &str = "agent.ovexp.json";

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_tries_a_change_and_proposes_it() {
    let root = std::env::temp_dir().join(format!("ov-mcp-workbench-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = Folder(root);
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/foreground-ratio");
    for file in [WORKFLOW, "sample.ppm"] {
        std::fs::copy(example.join(file), root.0.join(file)).unwrap();
    }
    let before = std::fs::read(root.0.join(WORKFLOW)).unwrap();
    let values = json!({"inputs": {"image_path": "sample.ppm"}});
    let profile = json!({"op": "profile", "workflow": WORKFLOW, "values": values, "warmup": 1});
    let create = json!({
        "op": "experiment_create", "workflow": WORKFLOW, "name": "higher", "to": FILE,
    });

    // Who may read looks at plans and dependencies, and runs nothing.
    let c = Client::new(&root.0, "read").await;
    let plan = json!({"op": "plan", "workflow": WORKFLOW});
    let plan = c.ask("workbench_ask", plan).await.unwrap();
    assert_eq!(plan["steps"].as_array().unwrap().len(), 7);
    let needs = json!({"op": "dependencies", "workflow": WORKFLOW, "node": "threshold"});
    let needs = c.ask("workbench_ask", needs).await.unwrap();
    assert_eq!(
        needs["outputs"],
        json!(["foreground_pixels", "pass", "ratio"])
    );
    let no = c.ask("workbench_run", profile.clone()).await;
    assert_eq!(no, Err("permission-denied".into()));
    let outside = json!({"op": "plan", "workflow": "../elsewhere.ovflow.json"});
    assert!(c.ask("workbench_ask", outside).await.is_err());

    // Who may run measures and previews, and writes nothing.
    let c = Client::new(&root.0, "run").await;
    let seen = c.ask("workbench_run", profile).await.unwrap();
    assert_eq!(seen["profile"]["status"], "completed");
    assert!(!seen["most_work"].as_array().unwrap().is_empty());
    let change = json!([{
        "op": "set_binding", "node": "threshold", "port": "threshold", "binding": {"const": 255},
    }]);
    let preview = json!({
        "op": "preview", "workflow": WORKFLOW,
        "preview": {
            "revision": 0, "level": "full", "changes": change, "inputs": values["inputs"],
        },
    });
    let preview = c.ask("workbench_run", preview).await.unwrap();
    assert_eq!(
        preview["report"]["outputs"]["foreground_pixels"]["value"], 0,
        "{preview}"
    );
    let no = c.ask("workbench_write", create.clone()).await;
    assert_eq!(no, Err("permission-denied".into()));

    // Who may write keeps experiments and recordings beside the workflow.
    let c = Client::new(&root.0, "write").await;
    c.ask("workbench_write", create).await.unwrap();
    let changed = json!({
        "op": "experiment_change", "experiment": FILE, "changes": change, "values": values,
    });
    c.ask("workbench_write", changed).await.unwrap();
    for side in ["base", "experiment"] {
        let run = json!({
            "op": "experiment_run", "experiment": FILE, "side": side, "record": side,
        });
        let ran = c.ask("workbench_write", run).await.unwrap();
        assert_eq!(ran["run"]["status"], "completed");
    }
    let both = json!({"op": "experiment_compare", "experiment": FILE, "first": 1, "second": 2});
    let both = c.ask("workbench_ask", both).await.unwrap();
    assert!(both["differing"].to_string().contains("foreground_pixels"));
    let events = json!({
        "op": "events", "recording": "experiment", "query": {"node": "threshold"},
    });
    let events = c.ask("workbench_ask", events).await.unwrap();
    assert_eq!(events["total"], 1);

    let propose = json!({"op": "experiment_promotion", "experiment": FILE});
    let proposed = c.ask("workbench_ask", propose).await.unwrap();
    assert_eq!(proposed["applied"], false);
    assert!(proposed["patch"].is_object(), "{proposed}");
    let promote = json!({
        "op": "experiment_promote", "experiment": FILE,
        "expected_content_hash": proposed["content_hash"],
    });
    let no = c.ask("workbench_write", promote).await;
    assert_eq!(no, Err("person-required".into()));
    // So is a commit: it is a statement of a person, and hooks run programs.
    let commit = json!({"op": "git_commit", "folder": ".", "message": "x", "index": "x"});
    let no = c.ask("workbench_write", commit).await;
    assert_eq!(no, Err("person-required".into()));
    // And fetching a pretrained model: a person agrees to its licence.
    let fetch =
        json!({"op": "download", "id": "squeezenet1.0-12", "folder": "pretrained", "licence": "x"});
    let no = c.ask("workbench_write", fetch).await;
    assert_eq!(no, Err("person-required".into()));
    assert!(!root.0.join("pretrained").exists());
    let outside = json!({"op": "git_status", "folder": ".."});
    assert!(c.ask("workbench_ask", outside).await.is_err());
    assert_eq!(std::fs::read(root.0.join(WORKFLOW)).unwrap(), before);
    let tasks = json!({"op": "tasks", "folder": "."});
    let tasks = c.ask("workbench_ask", tasks).await.unwrap();
    assert_eq!(tasks["tasks"], json!([]));
}
