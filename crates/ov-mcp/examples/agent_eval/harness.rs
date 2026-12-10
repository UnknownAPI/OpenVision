//! The agent evaluation harness: reproducible tasks in `evaluation/tasks`,
//! solved by an agent through the MCP server and scored on what the agent
//! produced, never on how it got there.
//!
//! A task is a directory with `task.json` (instruction, start files,
//! profile, allowed tools, limits, where the result goes) and an
//! acceptance test suite. The harness copies the start files into a fresh
//! directory, starts `ov-mcp` there with the task's profile, hands the
//! agent a recording client that enforces the allowed tools and the call
//! limit, and afterwards runs the acceptance suite with the engine on the
//! saved result. See `docs/agent-evaluation.md`.
//!
//! Agents here are scripted (`solve`): fixed tool sequences that need no
//! model. A language-model agent is another implementation of the same
//! loop, scored the same way; tokens and cost are recorded as `null` until
//! one is.

use std::path::{Path, PathBuf};
use std::time::Instant;

use rmcp::model::CallToolRequestParams;
use rmcp::service::RunningService;
use rmcp::transport::TokioChildProcess;
use rmcp::{RoleClient, ServiceExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const TASK_FORMAT: &str = "openvision.agent-task";
pub const SCORE_SCHEMA: &str = "openvision.agent-evaluation";

#[derive(Debug, Clone, Deserialize)]
pub struct Copy {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Start {
    pub copy: Vec<Copy>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Limits {
    pub max_tool_calls: usize,
    pub max_seconds: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Task {
    pub format: String,
    pub format_version: u32,
    pub id: String,
    pub title: String,
    /// The instruction an agent receives.
    pub prompt: String,
    pub start: Start,
    pub profile: String,
    /// `null`: every tool the profile allows.
    pub allowed_tools: Option<Vec<String>>,
    pub limits: Limits,
    /// Where the agent saves its workflow, relative to the work directory.
    pub result: String,
    /// The acceptance test suite, in the task directory.
    pub acceptance: String,
    #[serde(skip)]
    pub dir: PathBuf,
}

/// Every task under `tasks_dir`, in name order.
pub fn load_tasks(tasks_dir: &Path) -> Result<Vec<Task>, String> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(tasks_dir)
        .map_err(|e| format!("{}: {e}", tasks_dir.display()))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.join("task.json").is_file())
        .collect();
    dirs.sort();
    dirs.into_iter()
        .map(|dir| {
            let text = std::fs::read_to_string(dir.join("task.json"))
                .map_err(|e| format!("{}: {e}", dir.display()))?;
            let mut task: Task =
                serde_json::from_str(&text).map_err(|e| format!("{}: {e}", dir.display()))?;
            if task.format != TASK_FORMAT || task.format_version != 1 {
                return Err(format!("{}: not an agent task of version 1", dir.display()));
            }
            task.dir = dir;
            Ok(task)
        })
        .collect()
}

/// One tool call as the harness saw it.
#[derive(Debug, Clone, Serialize)]
pub struct CallRecord {
    pub tool: String,
    pub ok: bool,
    /// The error code, for failed calls.
    pub code: Option<String>,
}

/// The client an agent gets: MCP calls, recorded and limited.
pub struct Agent {
    client: RunningService<RoleClient, ()>,
    allowed: Option<Vec<String>>,
    max_calls: usize,
    pub calls: Vec<CallRecord>,
    pub refused: usize,
}

impl Agent {
    /// Calls a tool. `Err` holds the error document (with `code`), also for
    /// calls the harness refused (`code` `not-allowed-by-task` or
    /// `call-limit`), which never reach the server.
    pub async fn call(&mut self, tool: &str, arguments: Value) -> Result<Value, Value> {
        if self.calls.len() >= self.max_calls {
            self.refused += 1;
            return Err(
                json!({"code": "call-limit", "message": "the task's tool-call limit is reached"}),
            );
        }
        if self
            .allowed
            .as_ref()
            .is_some_and(|allowed| !allowed.iter().any(|a| a == tool))
        {
            self.refused += 1;
            return Err(
                json!({"code": "not-allowed-by-task", "message": format!("`{tool}` is not allowed in this task")}),
            );
        }
        let map = match arguments {
            Value::Object(map) => map,
            _ => serde_json::Map::new(),
        };
        let outcome = self
            .client
            .call_tool(CallToolRequestParams::new(tool.to_owned()).with_arguments(map))
            .await;
        let (ok, content) = match outcome {
            Ok(result) => (
                result.is_error != Some(true),
                result.structured_content.unwrap_or(Value::Null),
            ),
            Err(error) => (
                false,
                json!({"code": "protocol", "message": error.to_string()}),
            ),
        };
        self.calls.push(CallRecord {
            tool: tool.to_owned(),
            ok,
            code: (!ok).then(|| content["code"].as_str().unwrap_or("").to_owned()),
        });
        if ok { Ok(content) } else { Err(content) }
    }
}

#[derive(Debug, Serialize)]
pub struct Acceptance {
    pub passed: bool,
    pub cases_passed: usize,
    pub cases: usize,
    /// Names of the cases that failed.
    pub failed: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Score {
    pub task: String,
    pub agent: String,
    /// The acceptance suite passed on the saved result, within the limits.
    pub success: bool,
    /// Why it did not succeed, when it did not.
    pub failure: Option<String>,
    pub acceptance: Option<Acceptance>,
    pub tool_calls: usize,
    pub tool_errors: usize,
    /// Failed calls after which the same tool later succeeded.
    pub recovered_errors: usize,
    /// Calls the harness refused (tool not allowed, limit reached).
    pub refused_calls: usize,
    pub seconds: f64,
    pub within_time: bool,
    /// Not measured for scripted agents.
    pub tokens: Option<u64>,
    pub cost: Option<f64>,
    pub calls: Vec<CallRecord>,
}

fn recovered(calls: &[CallRecord]) -> usize {
    calls
        .iter()
        .enumerate()
        .filter(|(i, call)| {
            !call.ok
                && calls[i + 1..]
                    .iter()
                    .any(|later| later.ok && later.tool == call.tool)
        })
        .count()
}

/// Runs one task with the agent `agent` and scores the result.
pub async fn evaluate(
    task: &Task,
    repository: &Path,
    server: &Path,
    work: &Path,
    agent: &str,
) -> Result<Score, String> {
    let _ = std::fs::remove_dir_all(work);
    std::fs::create_dir_all(work).map_err(|e| format!("{}: {e}", work.display()))?;
    for copy in &task.start.copy {
        let to = work.join(&copy.to);
        std::fs::copy(repository.join(&copy.from), &to)
            .map_err(|e| format!("{}: {e}", copy.from))?;
    }
    let acceptance = work.join(&task.acceptance);
    std::fs::copy(task.dir.join(&task.acceptance), &acceptance)
        .map_err(|e| format!("{}: {e}", task.acceptance))?;

    let mut command = tokio::process::Command::new(server);
    command
        .arg("--root")
        .arg(work)
        .args(["--profile", &task.profile]);
    command.env_clear();
    command.stderr(std::process::Stdio::null());
    let client =
        ().serve(TokioChildProcess::new(command).map_err(|e| format!("spawn: {e}"))?)
            .await
            .map_err(|e| format!("initialize: {e}"))?;
    let mut session = Agent {
        client,
        allowed: task.allowed_tools.clone(),
        max_calls: task.limits.max_tool_calls,
        calls: Vec::new(),
        refused: 0,
    };
    let started = Instant::now();
    let solved = tokio::time::timeout(
        std::time::Duration::from_secs(task.limits.max_seconds),
        solve(agent, &mut session, task),
    )
    .await;
    let seconds = started.elapsed().as_secs_f64();
    let Agent {
        client,
        calls,
        refused,
        ..
    } = session;
    let _ = client.cancel().await;

    let mut failure = match solved {
        Err(_) => Some(format!(
            "the agent did not finish within {} s",
            task.limits.max_seconds
        )),
        Ok(Err(message)) => Some(format!("the agent gave up: {message}")),
        Ok(Ok(())) => None,
    };
    // Scored on the file the agent saved, with the engine alone.
    let acceptance = if work.join(&task.result).is_file() {
        let registry = ov_mcp::registry().map_err(|e| e.to_string())?;
        match ov_engine::run_suite(&acceptance, &registry) {
            Ok(report) => Some(Acceptance {
                passed: report.passed(),
                cases_passed: report.cases.iter().filter(|c| c.passed).count(),
                cases: report.cases.len(),
                failed: report
                    .cases
                    .iter()
                    .filter(|c| !c.passed)
                    .map(|c| c.name.clone())
                    .collect(),
            }),
            Err(error) => {
                failure.get_or_insert(format!("the acceptance suite could not run: {error}"));
                None
            }
        }
    } else {
        failure.get_or_insert(format!("no result at `{}`", task.result));
        None
    };
    if failure.is_none() && !acceptance.as_ref().is_some_and(|a| a.passed) {
        failure = Some("the acceptance suite failed".into());
    }
    Ok(Score {
        task: task.id.clone(),
        agent: agent.to_owned(),
        success: failure.is_none(),
        failure,
        acceptance,
        tool_calls: calls.len(),
        tool_errors: calls.iter().filter(|c| !c.ok).count(),
        recovered_errors: recovered(&calls),
        refused_calls: refused,
        seconds,
        within_time: seconds <= task.limits.max_seconds as f64,
        tokens: None,
        cost: None,
        calls,
    })
}

// ----- scripted agents ------------------------------------------------------

fn text(value: &Value) -> String {
    value.to_string()
}

/// The scripted agents: `scripted` solves each known task with a fixed
/// sequence of tool calls that reads what it needs from the server;
/// `idle` opens the start workflow and saves it unchanged (a baseline that
/// must fail every task that asks for a change).
pub async fn solve(agent: &str, a: &mut Agent, task: &Task) -> Result<(), String> {
    let start = task
        .start
        .copy
        .iter()
        .find(|c| c.to.ends_with(".ovflow.json"))
        .map(|c| c.to.clone())
        .ok_or("the task has no start workflow")?;
    let opened = a
        .call("open_workflow", json!({"path": start}))
        .await
        .map_err(|e| text(&e))?;
    let doc = opened["document"].clone();
    match (agent, task.id.as_str()) {
        ("idle", _) => {}
        ("scripted", "publish-bright-pixels") => publish_bright_pixels(a, &doc).await?,
        ("scripted", "repair-type-error") => repair_type_error(a, &doc).await?,
        ("scripted", "shrink-block-roi") => shrink_block_roi(a, &doc).await?,
        (agent, id) => return Err(format!("agent `{agent}` cannot do task `{id}`")),
    }
    a.call(
        "save_workflow",
        json!({"document": doc, "path": task.result}),
    )
    .await
    .map_err(|e| text(&e))?;
    Ok(())
}

async fn revision(a: &mut Agent, doc: &Value) -> Result<u64, String> {
    let listed = a
        .call("list_documents", json!({}))
        .await
        .map_err(|e| text(&e))?;
    listed["items"]
        .as_array()
        .and_then(|items| items.iter().find(|d| d["document"] == *doc))
        .and_then(|d| d["revision"].as_u64())
        .ok_or_else(|| "the document is not listed".into())
}

/// Applies `operations` after a dry run that must leave a runnable
/// workflow.
async fn patch(a: &mut Agent, doc: &Value, operations: Value) -> Result<(), String> {
    a.call(
        "edit_workflow",
        json!({"document": doc, "operations": operations, "policy": "executable", "dry_run": true}),
    )
    .await
    .map_err(|e| text(&e))?;
    let expected = revision(a, doc).await?;
    a.call(
        "edit_workflow",
        json!({"document": doc, "operations": operations, "policy": "executable",
               "expected_revision": expected}),
    )
    .await
    .map_err(|e| text(&e))?;
    Ok(())
}

async fn publish_bright_pixels(a: &mut Agent, doc: &Value) -> Result<(), String> {
    let found = a
        .call(
            "search_catalog",
            // Numbers, not images: with OpenCV there is an image Subtract too.
            json!({"kind": "nodes", "query": "subtract", "category": "Math"}),
        )
        .await
        .map_err(|e| text(&e))?;
    let subtract = found["items"][0]["id"].clone();
    // The dark pixels are published as `foreground_pixels`; the node that
    // counts them also reports the total.
    let interface = a
        .call(
            "inspect_workflow",
            json!({"document": doc, "view": "interface"}),
        )
        .await
        .map_err(|e| text(&e))?;
    let dark = interface["result"]["outputs"]["foreground_pixels"]["source"].clone();
    if !dark["node"].is_string() {
        return Err(format!("no source of `foreground_pixels` in {interface}"));
    }
    patch(
        a,
        doc,
        json!([
            {"op": "add_node", "node_type": subtract, "id": null, "position": null, "ref": "bright"},
            {"op": "connect", "from_node": dark["node"], "from_port": "total",
             "to_node": {"$ref": "bright"}, "to_port": "a"},
            {"op": "connect", "from_node": dark["node"], "from_port": dark["port"],
             "to_node": {"$ref": "bright"}, "to_port": "b"},
            {"op": "set_workflow_output", "id": "bright_pixels",
             "output": {"type": "core.float", "source": {"node": {"$ref": "bright"}, "port": "result"}}}
        ]),
    )
    .await
}

async fn repair_type_error(a: &mut Agent, doc: &Value) -> Result<(), String> {
    let diagnostics = a
        .call(
            "inspect_workflow",
            json!({"document": doc, "view": "diagnostics"}),
        )
        .await
        .map_err(|e| text(&e))?;
    let mismatch = diagnostics["result"]["diagnostics"]
        .as_array()
        .and_then(|d| d.iter().find(|d| d["code"] == "type-mismatch"))
        .cloned()
        .ok_or("no type mismatch among the diagnostics")?;
    let (node, port) = (
        mismatch["location"]["node"].clone(),
        mismatch["location"]["port"].clone(),
    );
    // The divisor should be the count of all pixels: the node that
    // counts the dark ones also reports the total.
    let full = a
        .call("inspect_workflow", json!({"document": doc, "view": "full"}))
        .await
        .map_err(|e| text(&e))?;
    let dividend =
        full["result"]["nodes"][node.as_str().unwrap_or("")]["inputs"]["a"]["binding"]["connection"].clone();
    let counter = dividend["node"].clone();
    let counter_type = full["result"]["nodes"][counter.as_str().unwrap_or("")]["kind"].clone();
    let described = a
        .call("describe", json!({"kind": "node", "id": counter_type}))
        .await
        .map_err(|e| text(&e))?;
    let total = described["item"]["definition"]["outputs"]
        .as_array()
        .and_then(|outputs| outputs.iter().find(|o| o["id"] == "total"))
        .map(|o| o["id"].clone())
        .ok_or("the counting node has no `total` output")?;
    patch(
        a,
        doc,
        json!([{"op": "connect", "from_node": counter, "from_port": total,
                "to_node": node, "to_port": port}]),
    )
    .await
}

async fn shrink_block_roi(a: &mut Agent, doc: &Value) -> Result<(), String> {
    let full = a
        .call("inspect_workflow", json!({"document": doc, "view": "full"}))
        .await
        .map_err(|e| text(&e))?;
    let mut variable = full["result"]["variables"]["block_roi"].clone();
    if !variable.is_object() {
        return Err("no variable `block_roi`".into());
    }
    variable["value"]["width"] = json!(8.0);
    variable["value"]["height"] = json!(8.0);
    patch(
        a,
        doc,
        json!([{"op": "set_variable", "id": "block_roi", "variable": variable}]),
    )
    .await
}
