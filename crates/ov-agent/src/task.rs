//! A bounded engineering task (ADR 0092, spec 18.1 item 7): a goal, a
//! budget of calls the server enforces, a guard against repeating a request
//! that was refused for its shape, a warning when calls stop making
//! progress, and a record of what was actually done and examined. These
//! controls are the server's, not a prompt's: they hold for every client.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::error::ToolError;

/// The most entries a task's log keeps; the counts cover everything.
const LOGGED: usize = 2000;
/// Identical refused requests allowed before the next one is not carried out.
const REPEATS: u32 = 2;
/// Calls in a row without progress before results say so.
const STALL: u32 = 8;

/// Tools that are the task's own and are always carried out.
pub const OWN: &[&str] = &["begin_task", "task_status", "end_task"];

/// Errors that are about the request's shape, not the state of things.
fn malformed(code: &str) -> bool {
    matches!(
        code,
        "invalid-arguments" | "invalid-operation" | "unknown-tool" | "wrong-tool"
    )
}

/// Calls that move an engineering task on: a change, a run, a file.
fn progresses(tool: &str) -> bool {
    matches!(
        tool,
        "edit_workflow"
            | "save_workflow"
            | "run_workflow"
            | "run_tests"
            | "run_batch"
            | "create_starter_workflow"
            | "new_workflow"
            | "new_from_template"
            | "data_run"
            | "data_change"
            | "train_execute"
            | "train_run"
            | "optimize_execute"
            | "workbench_run"
            | "workbench_write"
            | "create_resource"
            | "export_resource"
    )
}

#[derive(Debug)]
pub struct Task {
    pub id: String,
    goal: String,
    criteria: Vec<String>,
    budget: u32,
    started: std::time::Instant,
    used: u32,
    failed: u32,
    errors: BTreeMap<String, u32>,
    /// The last refused request of each shape: its key and how often.
    refused: BTreeMap<String, u32>,
    stalled: u32,
    tools: BTreeMap<String, u32>,
    /// What really happened, by kind (`images_examined`, `workflows_run`, …).
    evidence: BTreeMap<&'static str, Vec<Value>>,
    log: Vec<Value>,
}

/// The tasks of one service: at most one is open.
#[derive(Debug, Default)]
pub struct Tasks {
    pub open: Option<Task>,
    next: u32,
    ended: Vec<Value>,
}

fn key(tool: &str, args: &Value) -> String {
    format!("{tool} {args}")
}

impl Tasks {
    pub fn begin(&mut self, args: &serde_json::Map<String, Value>) -> Result<Value, ToolError> {
        if let Some(t) = &self.open {
            return Err(ToolError::new(
                "task-open",
                format!("task `{}` is open; end it with `end_task` first", t.id),
            ));
        }
        let goal = args
            .get("goal")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        if goal.is_empty() {
            return Err(ToolError::invalid_arguments("`goal` (text) is required"));
        }
        let budget = args.get("calls").and_then(Value::as_u64).unwrap_or(60);
        if !(1..=1000).contains(&budget) {
            return Err(ToolError::invalid_arguments("`calls` is 1 to 1000"));
        }
        let criteria = args
            .get("success")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        self.next += 1;
        let task = Task {
            id: format!("g{}", self.next),
            goal: goal.to_owned(),
            criteria,
            budget: budget as u32,
            started: std::time::Instant::now(),
            used: 0,
            failed: 0,
            errors: BTreeMap::new(),
            refused: BTreeMap::new(),
            stalled: 0,
            tools: BTreeMap::new(),
            evidence: BTreeMap::new(),
            log: Vec::new(),
        };
        let answer = json!({"task": task.id, "goal": task.goal, "calls": budget,
            "rules": ["every call counts, refused ones too", "a request refused for its shape is not carried out a third time unchanged: read its schema",
                      "when the calls run out only `task_status` and `end_task` are carried out", "the report counts what was done, not what is claimed"]});
        self.open = Some(task);
        Ok(answer)
    }

    /// Before a call: whether it may be carried out.
    pub fn admit(&mut self, tool: &str, args: &Value) -> Result<(), ToolError> {
        let Some(t) = &mut self.open else {
            return Ok(());
        };
        if OWN.contains(&tool) {
            return Ok(());
        }
        t.used += 1;
        *t.tools.entry(tool.to_owned()).or_default() += 1;
        if t.used > t.budget {
            return Err(ToolError::new(
                "budget-exhausted",
                format!(
                    "task `{}` has used its {} calls: report with `end_task`",
                    t.id, t.budget
                ),
            ));
        }
        if t.refused
            .get(&key(tool, args))
            .is_some_and(|n| *n >= REPEATS)
        {
            return Err(ToolError::new(
                "repeated-request",
                format!(
                    "this exact `{tool}` request was refused {REPEATS} times for its shape and is not carried out again; read the schema (`describe`, `*_operations` with `op`) and change it"
                ),
            ));
        }
        Ok(())
    }

    /// After a call: what it did.
    pub fn record(
        &mut self,
        tool: &str,
        args: &Value,
        outcome: Result<(&Value, usize), &ToolError>,
    ) -> Option<Value> {
        let t = self.open.as_mut()?;
        if OWN.contains(&tool) {
            return None;
        }
        let mut entry = json!({"n": t.used, "tool": tool});
        match outcome {
            Err(e) => {
                t.failed += 1;
                t.stalled += 1;
                *t.errors.entry(e.code.clone()).or_default() += 1;
                if malformed(&e.code) {
                    *t.refused.entry(key(tool, args)).or_default() += 1;
                }
                entry["error"] = json!(e.code);
            }
            Ok((answer, images)) => {
                if progresses(tool) {
                    t.stalled = 0;
                }
                if images > 0 {
                    let what = json!({"call": t.used, "tool": tool, "images": images,
                        "of": args.get("image").or_else(|| args.get("node")).or_else(|| args.get("sample")).or_else(|| args.get("samples")).cloned()});
                    t.evidence.entry("images_examined").or_default().push(what);
                    entry["images"] = json!(images);
                }
                let mut note =
                    |kind: &'static str, v: Value| t.evidence.entry(kind).or_default().push(v);
                match tool {
                    "run_workflow" => note(
                        "workflows_run",
                        json!({"call": t.used, "document": args.get("document"), "status": answer.get("status")}),
                    ),
                    "save_workflow" | "create_starter_workflow" => note(
                        "files_written",
                        json!({"call": t.used, "path": answer.get("path").or_else(|| args.get("path"))}),
                    ),
                    "edit_workflow" if args.get("dry_run") != Some(&Value::Bool(true)) => note(
                        "workflow_changes",
                        json!({"call": t.used, "document": args.get("document"), "revision": answer.get("revision")}),
                    ),
                    "data_run" | "data_change" | "train_execute" | "train_run"
                    | "optimize_execute" => {
                        let op = args.get("request").and_then(|r| r.get("op")).cloned();
                        note(
                            "operations",
                            json!({"call": t.used, "tool": tool, "op": op}),
                        );
                    }
                    _ => {}
                }
            }
        }
        if t.log.len() < LOGGED {
            t.log.push(entry);
        }
        let mut status = json!({"task": t.id, "calls_used": t.used, "calls_left": t.budget.saturating_sub(t.used)});
        if t.stalled >= STALL {
            status["no_progress"] = json!(format!(
                "{} calls without a change, run or file: state what is blocking, change the approach, or end the task",
                t.stalled
            ));
        }
        Some(status)
    }

    pub fn status(&self) -> Result<Value, ToolError> {
        let t = self
            .open
            .as_ref()
            .ok_or_else(|| ToolError::new("no-task", "no task is open; `begin_task` opens one"))?;
        Ok(self.report(t))
    }

    fn report(&self, t: &Task) -> Value {
        let examined = t.evidence.get("images_examined").map_or(0, Vec::len);
        json!({"task": t.id, "goal": t.goal, "success_criteria": t.criteria,
               "calls": {"budget": t.budget, "used": t.used.min(t.budget), "refused_over_budget": t.used.saturating_sub(t.budget), "failed": t.failed},
               "errors": t.errors, "tools": t.tools, "seconds": t.started.elapsed().as_secs(),
               "evidence": t.evidence,
               "images_examined": examined,
               "note": "evidence is what the server recorded: an image counts as examined only when its pixels were returned to the client"})
    }

    pub fn end(&mut self, args: &serde_json::Map<String, Value>) -> Result<Value, ToolError> {
        let t = self
            .open
            .take()
            .ok_or_else(|| ToolError::new("no-task", "no task is open"))?;
        let outcome = args
            .get("outcome")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !matches!(
            outcome,
            "achieved" | "partly_achieved" | "not_achieved" | "blocked"
        ) {
            let id = t.id.clone();
            self.open = Some(t);
            return Err(ToolError::invalid_arguments(format!(
                "`outcome` is achieved, partly_achieved, not_achieved or blocked (task `{id}` stays open)"
            )));
        }
        let mut report = self.report(&t);
        report["claimed_outcome"] = json!(outcome);
        report["summary"] = args.get("summary").cloned().unwrap_or(Value::Null);
        self.ended.push(json!({"task": t.id, "outcome": outcome}));
        Ok(report)
    }
}
