//! An engineering task as the server keeps it (ADR 0092, spec 18.1 item 7):
//! an objective, a plan the agent may revise, completion conditions judged
//! from the project's real state, the artifacts and evaluations made, the
//! blockers met, and budgets. Each result carries where the task stands
//! and what the state suggests next; reading without progress is noticed,
//! summarized and redirected, and calls are kept back for building, running
//! and evaluating. These controls are the server's, not a prompt's: they
//! hold for every client. Nothing here decides or carries out anything on
//! the agent's behalf; suggestions are only suggestions.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use crate::error::ToolError;

/// The most entries a task's log keeps; the counts cover everything.
const LOGGED: usize = 2000;
/// Identical refused requests allowed before the next one is not carried out.
const REPEATS: u32 = 2;
/// Calls in a row without progress before results say so.
const STALL: u32 = 8;
/// The least share of a limit of money, tokens or time kept for building
/// while conditions are open.
const KEPT_SHARE: f64 = 0.35;
/// Readings a release of the reserve allows before it holds again.
const RELEASED_READINGS: u32 = 4;
/// Releases a task may grant itself; a further one needs progress (a
/// change, run or evaluation) since the last.
const MAX_RELEASES: u32 = 2;

/// Tools that are the task's own and are always carried out.
pub const OWN: &[&str] = &["begin_task", "task_status", "end_task", "revise_plan"];

/// Errors that are about the request's shape, not the state of things.
fn malformed(code: &str) -> bool {
    matches!(
        code,
        "invalid-arguments" | "invalid-operation" | "unknown-tool" | "wrong-tool"
    )
}

/// Calls that move an engineering task on: a change, a run, a file.
pub fn progresses(tool: &str) -> bool {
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

/// What kind of reading a call is; `None` for a call that acts.
fn reading(tool: &str, args: &Value) -> Option<&'static str> {
    if progresses(tool) || OWN.contains(&tool) {
        return None;
    }
    Some(match tool {
        "search_catalog" | "catalog_summary" => "search",
        "describe" if args.get("kind").and_then(Value::as_str) == Some("edit_command") => "schema",
        "describe" => "describe",
        t if t.ends_with("_operations") => "schema",
        _ => "inspect",
    })
}

/// What a reading was about, briefly, for the summary of what is known.
fn about(tool: &str, args: &Value) -> String {
    let s = |k: &str| args.get(k).and_then(Value::as_str).map(str::to_owned);
    let request = args.get("request");
    let op = request
        .and_then(|r| r.get("op"))
        .or_else(|| args.get("op"))
        .and_then(Value::as_str);
    let ids = args.get("ids").and_then(Value::as_array).map(|a| {
        a.iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    });
    let what = [
        s("id"),
        ids,
        s("query"),
        op.map(str::to_owned),
        request
            .and_then(|r| r.get("study"))
            .and_then(Value::as_str)
            .map(str::to_owned),
        s("path"),
        s("document"),
        s("topic"),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ");
    if what.is_empty() {
        tool.to_owned()
    } else {
        format!("{tool} {what}")
    }
}

fn key(tool: &str, args: &Value) -> String {
    format!("{tool} {args}")
}

/// Paths compare without their separators' kind or the root before them.
pub fn same_path(a: &str, b: &str) -> bool {
    let a = a.replace('\\', "/");
    let b = b.replace('\\', "/");
    let (a, b) = (a.trim_start_matches("./"), b.trim_start_matches("./"));
    a == b || a.ends_with(&format!("/{b}")) || b.ends_with(&format!("/{a}"))
}

/// What exists in the project, as its services report it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Survey {
    /// Datasets by root-relative folder.
    pub datasets: Vec<String>,
    /// The partitions the datasets have.
    pub partitions: BTreeSet<String>,
    /// Workflow files by root-relative path, with when they last changed.
    pub workflows: BTreeMap<String, u128>,
    /// Studies by `dataset/id`.
    pub studies: BTreeMap<String, Study>,
    /// Models by `dataset/id`.
    pub models: BTreeMap<String, Model>,
    /// Training experiments by `dataset/id`, with their status.
    pub experiments: BTreeMap<String, String>,
    /// Optimizations by `dataset/id`, with their status.
    pub optimizations: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Study {
    pub dataset: String,
    pub id: String,
    pub status: String,
    pub partitions: Vec<String>,
    /// The workflow it ran, root-relative when known.
    pub subject: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub dataset: String,
    pub id: String,
    /// The model resource, root-relative.
    pub resource: Option<String>,
    pub verified: bool,
}

/// A completion condition that the project's state can show.
#[derive(Debug, Clone, PartialEq)]
struct Condition {
    kind: &'static str,
    path: Option<String>,
    partition: Option<String>,
}

pub const KINDS: &[(&str, &str)] = &[
    (
        "workflow_saved",
        "a workflow file was written in this task (`path` to name it)",
    ),
    (
        "workflow_executed",
        "a workflow written in this task ran after its last change (`path`)",
    ),
    (
        "evaluated",
        "a study made in this task completed (`partition`, `path` of the workflow)",
    ),
    ("model_trained", "a model was trained in this task"),
    ("model_verified", "a model was verified in this task"),
    ("optimization_run", "an optimization was made in this task"),
];

impl Condition {
    fn parse(v: &Value) -> Result<Self, ToolError> {
        let (kind, o) = match v {
            Value::String(k) => (k.as_str(), None),
            Value::Object(o) => (
                o.get("kind").and_then(Value::as_str).unwrap_or_default(),
                Some(o),
            ),
            _ => ("", None),
        };
        let Some((kind, _)) = KINDS.iter().find(|(k, _)| *k == kind) else {
            return Err(ToolError::invalid_arguments(format!(
                "a condition of `done_when` is one of {}; found {v}",
                KINDS
                    .iter()
                    .map(|(k, _)| format!("`{k}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
        };
        let text = |k: &str| {
            o.and_then(|o| o.get(k))
                .and_then(Value::as_str)
                .map(str::to_owned)
        };
        Ok(Self {
            kind,
            path: text("path"),
            partition: text("partition"),
        })
    }

    fn describe(&self) -> Value {
        let mut v = json!({"kind": self.kind});
        if let Some(p) = &self.path {
            v["path"] = json!(p);
        }
        if let Some(p) = &self.partition {
            v["partition"] = json!(p);
        }
        v
    }
}

#[derive(Debug)]
pub struct Task {
    pub id: String,
    goal: String,
    criteria: Vec<String>,
    conditions: Vec<Condition>,
    plan: Vec<Value>,
    revisions: Vec<Value>,
    declared_blockers: Vec<String>,
    budget: u32,
    seconds: Option<u64>,
    tokens: Option<u64>,
    usd: Option<f64>,
    reported: Value,
    reserve: u32,
    /// Readings the reserve still lets through after a release.
    reserve_released: u32,
    /// How often it was released.
    releases: u32,
    /// The state's version at the last release.
    released_at: Option<u32>,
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
    before: Survey,
    now: Survey,
    /// Workflow paths written in this task, with the call of the last write.
    writes: BTreeMap<String, u32>,
    /// Workflow paths run in this task: the call of the last run and
    /// whether it completed.
    runs: BTreeMap<String, (u32, bool)>,
    /// Changes and runs of documents not saved anywhere yet.
    unsaved: u32,
    /// Grows with every change of the engineering state.
    version: u32,
    /// Readings: the call that made each and the state it saw.
    reads: BTreeMap<String, (u32, u32)>,
    read_kinds: BTreeMap<&'static str, u32>,
    /// Readings since the last change.
    streak: u32,
    known: BTreeMap<&'static str, BTreeSet<String>>,
    /// Errors that are about the state of things, by code, with the latest message.
    blockers: BTreeMap<String, String>,
}

/// The tasks of one service: at most one is open.
#[derive(Debug, Default)]
pub struct Tasks {
    pub open: Option<Task>,
    next: u32,
    ended: Vec<Value>,
}

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn plan_of(v: Option<&Value>) -> Result<Option<Vec<Value>>, ToolError> {
    let Some(v) = v else { return Ok(None) };
    let items = v
        .as_array()
        .ok_or_else(|| ToolError::invalid_arguments("`plan` is a list of steps"))?;
    let mut plan = Vec::new();
    for item in items {
        let (step, status) = match item {
            Value::String(s) => (s.clone(), "open".to_owned()),
            Value::Object(o) => (
                o.get("step")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                o.get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("open")
                    .to_owned(),
            ),
            _ => (String::new(), String::new()),
        };
        if step.trim().is_empty() || !matches!(status.as_str(), "open" | "done" | "dropped") {
            return Err(ToolError::invalid_arguments(
                "a step of `plan` is text, or {\"step\": text, \"status\": \"open\" | \"done\" | \"dropped\"}",
            ));
        }
        plan.push(json!({"step": step, "status": status}));
    }
    Ok(Some(plan))
}

fn conditions_of(v: Option<&Value>) -> Result<Option<Vec<Condition>>, ToolError> {
    let Some(v) = v else { return Ok(None) };
    let items = v
        .as_array()
        .ok_or_else(|| ToolError::invalid_arguments("`done_when` is a list of conditions"))?;
    items
        .iter()
        .map(Condition::parse)
        .collect::<Result<_, _>>()
        .map(Some)
}

/// A condition names a partition the project has, or none.
fn known_partitions(conditions: &[Condition], survey: &Survey) -> Result<(), ToolError> {
    for c in conditions {
        if let Some(p) = &c.partition
            && !survey.partitions.is_empty()
            && !survey.partitions.contains(p)
        {
            return Err(ToolError::invalid_arguments(format!(
                "no dataset here has a partition `{p}`; there are: {}",
                survey
                    .partitions
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
        }
    }
    Ok(())
}

impl Tasks {
    pub fn begin(
        &mut self,
        args: &serde_json::Map<String, Value>,
        survey: Survey,
    ) -> Result<Value, ToolError> {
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
        let budget = budget as u32;
        let limits = args.get("limits");
        let limit = |k: &str| limits.and_then(|l| l.get(k));
        let reserve = match args.get("reserve").and_then(Value::as_u64) {
            Some(r) if r as u32 >= budget => {
                return Err(ToolError::invalid_arguments(
                    "`reserve` is fewer calls than `calls`",
                ));
            }
            Some(r) => r as u32,
            None => (budget / 4).clamp(budget.min(4), 12),
        };
        self.next += 1;
        let conditions = conditions_of(args.get("done_when"))?.unwrap_or_default();
        known_partitions(&conditions, &survey)?;
        let task = Task {
            id: format!("g{}", self.next),
            goal: goal.to_owned(),
            criteria: strings(args.get("success")),
            conditions,
            plan: plan_of(args.get("plan"))?.unwrap_or_default(),
            revisions: Vec::new(),
            declared_blockers: Vec::new(),
            budget,
            seconds: limit("seconds").and_then(Value::as_u64),
            tokens: limit("tokens").and_then(Value::as_u64),
            usd: limit("usd").and_then(Value::as_f64),
            reported: Value::Null,
            reserve,
            reserve_released: 0,
            releases: 0,
            released_at: None,
            started: std::time::Instant::now(),
            used: 0,
            failed: 0,
            errors: BTreeMap::new(),
            refused: BTreeMap::new(),
            stalled: 0,
            tools: BTreeMap::new(),
            evidence: BTreeMap::new(),
            log: Vec::new(),
            before: survey.clone(),
            now: survey,
            writes: BTreeMap::new(),
            runs: BTreeMap::new(),
            unsaved: 0,
            version: 0,
            reads: BTreeMap::new(),
            read_kinds: BTreeMap::new(),
            streak: 0,
            known: BTreeMap::new(),
            blockers: BTreeMap::new(),
        };
        let answer = json!({"task": task.id, "goal": task.goal, "calls": budget, "reserve": reserve,
            "done_when": task.conditions.iter().map(Condition::describe).collect::<Vec<_>>(),
            "project": task.inventory(),
            "next": task.next_steps(),
            "rules": ["every call counts, refused ones too; results carry `task_status`",
                      "completion is judged from the project's state, not from what is claimed",
                      format!("the last {reserve} calls are kept for changes, runs and evaluations while conditions are open; `revise_plan` with a reason releases them"),
                      "a request refused for its shape is not carried out a third time unchanged: read its schema",
                      "`revise_plan` changes the plan, the conditions or the blockers when the evidence calls for another way"]});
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
        if let Some(over) = t.over_limit() {
            return Err(ToolError::new(
                "budget-exhausted",
                format!("task `{}` is over its {over}: report with `end_task`", t.id),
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
        let left = t.budget.saturating_sub(t.used - 1);
        let kept = if left <= t.reserve {
            Some(format!("the last {left} calls are"))
        } else {
            t.kept_back()
        };
        if let Some(kept) = kept
            && reading(tool, args).is_some()
            && t.outstanding()
        {
            if t.reserve_released > 0 {
                t.reserve_released -= 1;
                return Ok(());
            }
            // Kept back, not spent: the refusal does not use a call.
            t.used -= 1;
            return Err(ToolError::new(
                "reserved-for-building",
                format!(
                    "{kept} kept for changes, runs and evaluations while the task's conditions are open; read less and build: `task_status` shows what is known and what is next, and `revise_plan` with a reason lets a few more readings through"
                ),
            )
            .with_details(json!({"next": t.next_steps(), "known": t.known_brief()})));
        }
        Ok(())
    }

    /// The project's state after a call that may have changed it.
    pub fn observe(&mut self, survey: Survey) {
        if let Some(t) = &mut self.open
            && t.now != survey
        {
            t.now = survey;
            t.version += 1;
        }
    }

    /// After a call: what it did. `subject` is the workflow file it acted
    /// on, root-relative, when there is one.
    pub fn record(
        &mut self,
        tool: &str,
        args: &Value,
        outcome: Result<(&Value, usize), &ToolError>,
        subject: Option<String>,
    ) -> Option<Value> {
        let t = self.open.as_mut()?;
        if OWN.contains(&tool) {
            return None;
        }
        let mut entry = json!({"n": t.used, "tool": tool});
        let mut repeat = None;
        let mut prior = None;
        match outcome {
            Err(e) => {
                t.failed += 1;
                t.stalled += 1;
                *t.errors.entry(e.code.clone()).or_default() += 1;
                if malformed(&e.code) {
                    *t.refused.entry(key(tool, args)).or_default() += 1;
                } else if !matches!(
                    e.code.as_str(),
                    "budget-exhausted"
                        | "repeated-request"
                        | "reserved-for-building"
                        | "answer-too-large"
                        | "not-found"
                ) {
                    t.blockers
                        .insert(e.code.clone(), format!("{tool}: {}", e.message));
                }
                entry["error"] = json!(e.code);
            }
            Ok((answer, images)) => {
                if progresses(tool) {
                    t.stalled = 0;
                    t.streak = 0;
                    t.version += 1;
                } else if let Some(kind) = reading(tool, args) {
                    t.streak += 1;
                    *t.read_kinds.entry(kind).or_default() += 1;
                    t.known.entry(kind).or_default().insert(about(tool, args));
                    let k = key(tool, args);
                    if let Some((call, seen)) = t.reads.get(&k)
                        && *seen == t.version
                    {
                        repeat = Some(*call);
                    }
                    t.reads.insert(k, (t.used, t.version));
                    prior = t.prior_evidence(args);
                }
                if images > 0 {
                    let what = json!({"call": t.used, "tool": tool, "images": images,
                        "of": args.get("image").or_else(|| args.get("node")).or_else(|| args.get("sample")).or_else(|| args.get("samples")).cloned()});
                    t.evidence.entry("images_examined").or_default().push(what);
                    entry["images"] = json!(images);
                }
                t.note(tool, args, answer, subject);
            }
        }
        if t.log.len() < LOGGED {
            t.log.push(entry);
        }
        Some(t.brief(repeat, prior))
    }

    pub fn status(&mut self, args: &serde_json::Map<String, Value>) -> Result<Value, ToolError> {
        let t = self
            .open
            .as_mut()
            .ok_or_else(|| ToolError::new("no-task", "no task is open; `begin_task` opens one"))?;
        if let Some(usage) = args.get("usage") {
            t.reported = usage.clone();
        }
        Ok(t.report())
    }

    pub fn revise(&mut self, args: &serde_json::Map<String, Value>) -> Result<Value, ToolError> {
        let t = self
            .open
            .as_mut()
            .ok_or_else(|| ToolError::new("no-task", "no task is open; `begin_task` opens one"))?;
        let reason = args
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned();
        if reason.is_empty() {
            return Err(ToolError::invalid_arguments(
                "`reason` (text) is required: what in the evidence calls for the change",
            ));
        }
        let plan = plan_of(args.get("plan"))?;
        let conditions = conditions_of(args.get("done_when"))?;
        let mut changed = Vec::new();
        if let Some(plan) = plan {
            t.plan = plan;
            changed.push("plan");
        }
        if let Some(c) = conditions {
            known_partitions(&c, &t.now)?;
            t.conditions = c;
            changed.push("done_when");
        }
        if let Some(b) = args.get("blockers") {
            t.declared_blockers = strings(Some(b));
            changed.push("blockers");
        }
        if args.get("release_reserve") == Some(&Value::Bool(true)) {
            // Exploration the task grants itself is bounded: a second
            // release needs progress since the first, and there are at most
            // a few.
            if t.releases >= MAX_RELEASES {
                return Err(ToolError::new(
                    "release-limit",
                    format!(
                        "the reserve was released {} times already; build, run or evaluate with what is known, or end the task with its blockers",
                        t.releases
                    ),
                ));
            }
            if t.released_at == Some(t.version) {
                return Err(ToolError::new(
                    "release-limit",
                    "nothing changed, ran or was evaluated since the last release: make progress with what is known before reading more",
                ));
            }
            t.reserve_released = RELEASED_READINGS;
            t.releases += 1;
            t.released_at = Some(t.version);
            changed.push("reserve released for a few readings");
        }
        if changed.is_empty() {
            return Err(ToolError::invalid_arguments(
                "nothing to revise: give `plan`, `done_when`, `blockers` or `release_reserve`",
            ));
        }
        t.revisions
            .push(json!({"call": t.used, "changed": changed, "reason": reason}));
        Ok(t.report())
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
        let mut report = t.report();
        let met = t.conditions.iter().filter(|c| t.met(c).0).count();
        let all = t.conditions.len();
        report["claimed_outcome"] = json!(outcome);
        report["summary"] = args.get("summary").cloned().unwrap_or(Value::Null);
        report["verified"] = if all == 0 {
            json!("no conditions were given, so the server cannot judge the outcome")
        } else {
            json!({"conditions_met": met, "of": all,
                   "outcome_supported": match outcome { "achieved" => met == all, "partly_achieved" => met > 0, _ => true }})
        };
        self.ended.push(json!({"task": t.id, "outcome": outcome}));
        Ok(report)
    }
}

impl Task {
    /// Which limit of money, tokens or time is down to the share kept for
    /// building, if one is.
    fn kept_back(&self) -> Option<String> {
        let share = (f64::from(self.reserve) / f64::from(self.budget.max(1))).max(KEPT_SHARE);
        let low = |used: f64, limit: f64| limit > 0.0 && used >= limit * (1.0 - share);
        if let Some(s) = self.seconds
            && low(self.started.elapsed().as_secs_f64(), s as f64)
        {
            return Some(format!("the last {:.0} % of the time is", share * 100.0));
        }
        if let (Some(limit), Some(used)) =
            (self.usd, self.reported.get("usd").and_then(Value::as_f64))
            && low(used, limit)
        {
            return Some(format!(
                "the last {:.0} % of the spending limit is",
                share * 100.0
            ));
        }
        if let (Some(limit), Some(used)) = (
            self.tokens,
            self.reported.get("tokens").and_then(Value::as_u64),
        ) && low(used as f64, limit as f64)
        {
            return Some(format!(
                "the last {:.0} % of the token limit is",
                share * 100.0
            ));
        }
        None
    }

    fn over_limit(&self) -> Option<String> {
        if self
            .seconds
            .is_some_and(|s| self.started.elapsed().as_secs() >= s)
        {
            return Some("time limit".into());
        }
        let tokens = self.reported.get("tokens").and_then(Value::as_u64);
        if let (Some(limit), Some(used)) = (self.tokens, tokens)
            && used >= limit
        {
            return Some("token limit".into());
        }
        let usd = self.reported.get("usd").and_then(Value::as_f64);
        if let (Some(limit), Some(used)) = (self.usd, usd)
            && used >= limit
        {
            return Some("spending limit".into());
        }
        None
    }

    /// Workflows written in this task, newest write last.
    fn candidates(&self) -> Vec<String> {
        let mut paths: Vec<(u32, String)> =
            self.writes.iter().map(|(p, n)| (*n, p.clone())).collect();
        for (p, when) in &self.now.workflows {
            let changed = self.before.workflows.get(p) != Some(when);
            if changed && !self.writes.keys().any(|w| same_path(w, p)) {
                paths.push((0, p.clone()));
            }
        }
        paths.sort();
        paths.into_iter().map(|(_, p)| p).collect()
    }

    fn ran_after_change(&self, path: &str) -> bool {
        let written = self
            .writes
            .iter()
            .find(|(p, _)| same_path(p, path))
            .map_or(0, |(_, n)| *n);
        self.runs
            .iter()
            .any(|(p, (n, ok))| same_path(p, path) && *ok && *n > written)
    }

    fn new_studies(&self) -> Vec<&Study> {
        self.now
            .studies
            .iter()
            .filter(|(k, _)| !self.before.studies.contains_key(*k))
            .map(|(_, s)| s)
            .collect()
    }

    fn met(&self, c: &Condition) -> (bool, Value) {
        let path_ok = |p: &str| c.path.as_deref().is_none_or(|want| same_path(want, p));
        match c.kind {
            "workflow_saved" => {
                let hit: Vec<String> = self
                    .candidates()
                    .into_iter()
                    .filter(|p| path_ok(p) && self.now.workflows.keys().any(|w| same_path(w, p)))
                    .collect();
                (!hit.is_empty(), json!(hit))
            }
            "workflow_executed" => {
                let hit: Vec<String> = self
                    .candidates()
                    .into_iter()
                    .filter(|p| path_ok(p) && self.ran_after_change(p))
                    .collect();
                (!hit.is_empty(), json!(hit))
            }
            "evaluated" => {
                let hit: Vec<String> = self
                    .new_studies()
                    .into_iter()
                    .filter(|s| s.status == "completed")
                    .filter(|s| {
                        c.partition
                            .as_deref()
                            .is_none_or(|p| s.partitions.iter().any(|q| q == p))
                    })
                    .filter(|s| {
                        c.path.as_deref().is_none_or(|want| {
                            s.subject.as_deref().is_some_and(|p| same_path(want, p))
                        })
                    })
                    .map(|s| s.id.clone())
                    .collect();
                (!hit.is_empty(), json!(hit))
            }
            "model_trained" => {
                let hit: Vec<&String> = self
                    .now
                    .models
                    .keys()
                    .filter(|k| !self.before.models.contains_key(*k))
                    .collect();
                (!hit.is_empty(), json!(hit))
            }
            "model_verified" => {
                let hit: Vec<&String> = self
                    .now
                    .models
                    .iter()
                    .filter(|(k, m)| {
                        m.verified && !self.before.models.get(*k).is_some_and(|b| b.verified)
                    })
                    .map(|(k, _)| k)
                    .collect();
                (!hit.is_empty(), json!(hit))
            }
            _ => {
                let hit: Vec<&String> = self
                    .now
                    .optimizations
                    .keys()
                    .filter(|k| !self.before.optimizations.contains_key(*k))
                    .collect();
                (!hit.is_empty(), json!(hit))
            }
        }
    }

    /// Whether work remains that calls for building rather than reading.
    fn outstanding(&self) -> bool {
        if self.conditions.is_empty() {
            self.version == 0
        } else {
            self.conditions.iter().any(|c| !self.met(c).0)
        }
    }

    fn dataset(&self) -> String {
        self.now
            .datasets
            .first()
            .cloned()
            .unwrap_or_else(|| "<dataset folder>".into())
    }

    /// What the state suggests next: general rules over artifacts, never a
    /// decision. At most three.
    fn next_steps(&self) -> Vec<Value> {
        let mut steps: Vec<Value> = Vec::new();
        let dataset = self.dataset();
        let candidates = self.candidates();
        let open = |kind: &str| {
            self.conditions
                .iter()
                .any(|c| c.kind == kind && !self.met(c).0)
        };
        if candidates.is_empty() && !open("model_trained") && !open("optimization_run") {
            if let Some(m) = self
                .now
                .models
                .values()
                .filter(|m| m.resource.is_some())
                .max_by(|a, b| a.id.cmp(&b.id))
            {
                steps.push(json!({"tool": "create_starter_workflow",
                    "why": format!("model {} exists and no workflow was made in this task: this makes an inspection from it in one call, the image as its input; its decision stays open until you give a threshold with its source", m.id),
                    "arguments": {"resource": m.resource, "path": "workflows/<name>.ovflow.json"}}));
            }
            let wanted = self
                .conditions
                .iter()
                .find(|c| c.kind == "workflow_saved" && !self.met(c).0)
                .and_then(|c| c.path.clone());
            steps.push(json!({"tool": "new_workflow",
                "why": format!("or build the inspection yourself: `new_workflow`, then one `edit_workflow` with every operation, then `save_workflow`{}; `guidance` with `topic: building` gives a complete measure-and-decide transaction to adapt, so that only nodes you add beyond it need `describe`",
                    wanted.map(|p| format!(" to `{p}`")).unwrap_or_default())}));
        }
        if let Some(path) = candidates.iter().rev().find(|p| !self.ran_after_change(p)) {
            steps.push(json!({"tool": "data_run",
                "why": format!("`{path}` changed in this task and has not run since: run it on a few samples (locked partitions are never run)"),
                "arguments": {"dataset": dataset, "request": {"op": "run_samples", "workflow": {"path": path}, "request": {"limit": 5}}}}));
        }
        let studied = |p: &str| {
            self.new_studies()
                .iter()
                .any(|s| s.subject.as_deref().is_some_and(|q| same_path(p, q)))
        };
        if let Some(path) = candidates
            .iter()
            .rev()
            .find(|p| self.ran_after_change(p) && !studied(p))
        {
            steps.push(json!({"tool": "data_change",
                "why": format!("`{path}` runs but has no evaluation made in this task: a study on the validation partition gives the engine's numbers (`data_operations` with `op: create_study` gives its schema)"),
                "arguments": {"dataset": dataset, "request": {"op": "create_study"}}}));
        }
        if let Some(s) = self
            .new_studies()
            .into_iter()
            .filter(|s| s.status == "completed")
            .max_by(|a, b| a.id.cmp(&b.id))
        {
            steps.push(json!({"tool": "data_ask",
                "why": format!("study {} is complete: look at the samples it got wrong before changing the inspection, then compare a changed candidate by a new study", s.id),
                "arguments": {"dataset": s.dataset, "request": {"op": "results", "study": s.id}}}));
        }
        if open("model_trained") {
            steps.push(json!({"tool": "train_execute", "why": "a model is to be trained: `train_ask` with `op: review` checks a definition, then create and start it (`train_operations` for the schemas)"}));
        }
        if open("optimization_run") {
            steps.push(json!({"tool": "optimize_execute", "why": "an optimization is to be made: `optimize_ask` with `op: adjustable` lists what can be searched, then create and run it on development data (`optimize_operations` for the schemas)"}));
        }
        if open("model_verified") {
            steps.push(json!({"tool": "train_execute", "why": "a model is to be verified: export it and verify it with OpenVision's runtime (`train_operations` with `op: verify`)"}));
        }
        steps.truncate(3);
        steps
    }

    fn prior_evidence(&self, args: &Value) -> Option<String> {
        let study = args
            .get("request")
            .and_then(|r| r.get("study"))
            .and_then(Value::as_str)?;
        let earlier = self.before.studies.values().any(|s| s.id == study);
        let wanted = self
            .conditions
            .iter()
            .any(|c| c.kind == "evaluated" && !self.met(c).0);
        (earlier && wanted).then(|| {
            format!("study {study} was made before this task: it is earlier evidence, not the evaluation this task asks for")
        })
    }

    fn known_brief(&self) -> Value {
        let mut known = serde_json::Map::new();
        for (kind, items) in &self.known {
            let shown: Vec<&String> = items.iter().take(15).collect();
            known.insert(
                (*kind).into(),
                json!({"count": items.len(), "items": shown}),
            );
        }
        Value::Object(known)
    }

    fn conditions_brief(&self) -> Value {
        let met = self.conditions.iter().filter(|c| self.met(c).0).count();
        json!(format!("{met} of {} met", self.conditions.len()))
    }

    /// What every result carries while the task is open.
    fn brief(&self, repeat: Option<u32>, prior: Option<String>) -> Value {
        let left = self.budget.saturating_sub(self.used);
        let mut status = json!({"task": self.id, "calls_used": self.used, "calls_left": left});
        if !self.conditions.is_empty() {
            status["done_when"] = self.conditions_brief();
        }
        if self.outstanding() {
            status["reserve"] = json!(self.reserve);
        }
        if let Some(call) = repeat {
            status["repeat_of"] = json!(format!(
                "the same request as call {call}, with nothing changed since: its answer is the same"
            ));
        }
        if let Some(p) = prior {
            status["prior_evidence"] = json!(p);
        }
        let threshold = (self.budget / 6).max(6);
        if self.streak >= threshold && (self.streak - threshold).is_multiple_of(3) {
            status["redirect"] = json!({
                "reads_since_progress": self.streak,
                "message": format!("{} readings since the last change, run or evaluation; what they found is summarized here. Use the {} calls left (the last {} kept for building) on the outstanding work, or `revise_plan` with a reason if the evidence calls for another way", self.streak, left, self.reserve),
                "known": self.known_brief(),
                "outstanding": self.conditions.iter().filter(|c| !self.met(c).0).map(Condition::describe).collect::<Vec<_>>(),
            });
        } else if self.stalled >= STALL {
            status["no_progress"] = json!(format!(
                "{} failed calls without a change, run or file: state what is blocking (`revise_plan` with `blockers`), change the approach, or end the task",
                self.stalled
            ));
        }
        status["phase"] = json!(self.phase());
        if let Some(first) = self.next_steps().into_iter().next() {
            status["next"] = first;
        }
        status
    }

    /// Where the work stands, from the project rather than the plan:
    /// exploration until a candidate exists, then construction until it
    /// runs, execution until it is evaluated, improvement after, complete
    /// when every condition is met. A task may move back (a new candidate).
    fn phase(&self) -> &'static str {
        if !self.conditions.is_empty() && !self.outstanding() {
            return "complete";
        }
        let candidates = self.candidates();
        let Some(newest) = candidates.last() else {
            return "exploration";
        };
        if !self.ran_after_change(newest) {
            return "construction";
        }
        let studied = self
            .new_studies()
            .iter()
            .any(|s| s.subject.as_deref().is_some_and(|q| same_path(newest, q)));
        if studied { "improvement" } else { "execution" }
    }

    fn inventory(&self) -> Value {
        json!({"datasets": self.now.datasets,
               "workflows": self.now.workflows.keys().collect::<Vec<_>>(),
               "models": self.now.models.values().map(|m| json!({"id": m.id, "resource": m.resource, "verified": m.verified})).collect::<Vec<_>>(),
               "studies": self.now.studies.values().map(|s| json!({"id": s.id, "status": s.status, "of": s.subject})).collect::<Vec<_>>(),
               "experiments": self.now.experiments,
               "optimizations": self.now.optimizations})
    }

    fn report(&self) -> Value {
        let examined = self.evidence.get("images_examined").map_or(0, Vec::len);
        let conditions: Vec<Value> = self
            .conditions
            .iter()
            .map(|c| {
                let (met, by) = self.met(c);
                let mut v = c.describe();
                v["met"] = json!(met);
                v["by"] = by;
                v
            })
            .collect();
        let candidates: Vec<Value> = self
            .candidates()
            .into_iter()
            .map(|p| {
                let studies: Vec<&String> = self
                    .new_studies()
                    .into_iter()
                    .filter(|s| s.subject.as_deref().is_some_and(|q| same_path(&p, q)))
                    .map(|s| &s.id)
                    .collect();
                json!({"workflow": p, "ran_since_last_change": self.ran_after_change(&p), "studies": studies})
            })
            .collect();
        let new = |before: &BTreeMap<String, String>, now: &BTreeMap<String, String>| {
            now.iter()
                .filter(|(k, v)| before.get(*k) != Some(*v))
                .map(|(k, v)| json!({"id": k, "status": v}))
                .collect::<Vec<_>>()
        };
        let mut blockers: Vec<Value> = self
            .blockers
            .iter()
            .map(|(code, message)| json!({"code": code, "seen": message}))
            .collect();
        blockers.extend(
            self.declared_blockers
                .iter()
                .map(|b| json!({"declared": b})),
        );
        let outstanding: Vec<Value> = self
            .conditions
            .iter()
            .filter(|c| !self.met(c).0)
            .map(Condition::describe)
            .chain(
                self.plan
                    .iter()
                    .filter(|s| s["status"] == "open")
                    .map(|s| s["step"].clone()),
            )
            .collect();
        json!({"task": self.id, "goal": self.goal,
               "plan": self.plan, "revisions": self.revisions,
               "done_when": conditions, "stated_criteria": self.criteria,
               "outstanding": outstanding,
               "artifacts": {
                   "workflows": candidates,
                   "runs": self.runs.iter().map(|(p, (n, ok))| json!({"workflow": p, "call": n, "completed": ok})).collect::<Vec<_>>(),
                   "unsaved_changes_and_runs": self.unsaved,
                   "studies": self.new_studies().into_iter().map(|s| json!({"id": s.id, "status": s.status, "partitions": s.partitions, "workflow": s.subject})).collect::<Vec<_>>(),
                   "models": self.now.models.iter().filter(|(k, m)| self.before.models.get(*k) != Some(*m)).map(|(k, m)| json!({"id": k, "resource": m.resource, "verified": m.verified})).collect::<Vec<_>>(),
                   "experiments": new(&self.before.experiments, &self.now.experiments),
                   "optimizations": new(&self.before.optimizations, &self.now.optimizations),
               },
               "blockers": blockers,
               "budgets": {"calls": {"budget": self.budget, "used": self.used.min(self.budget), "left": self.budget.saturating_sub(self.used), "refused_over_budget": self.used.saturating_sub(self.budget), "reserve": self.reserve, "reserve_releases": self.releases},
                           "seconds": {"used": self.started.elapsed().as_secs(), "limit": self.seconds},
                           "tokens": {"limit": self.tokens, "reported": self.reported.get("tokens")},
                           "usd": {"limit": self.usd, "reported": self.reported.get("usd")}},
               "calls": {"failed": self.failed, "errors": self.errors, "tools": self.tools, "readings": self.read_kinds, "recent": self.log.iter().rev().take(10).rev().collect::<Vec<_>>()},
               "known": self.known_brief(),
               "next": self.next_steps(),
               "evidence": self.evidence,
               "images_examined": examined,
               "note": "artifacts and conditions come from the project's state and the server's records, not from claims; an image counts as examined only when its pixels were returned to the client"})
    }

    fn note(&mut self, tool: &str, args: &Value, answer: &Value, subject: Option<String>) {
        let call = self.used;
        let mut note =
            |kind: &'static str, v: Value| self.evidence.entry(kind).or_default().push(v);
        match tool {
            "run_workflow" => note(
                "workflows_run",
                json!({"call": call, "document": args.get("document"), "workflow": subject, "status": answer.get("status")}),
            ),
            "save_workflow" | "create_starter_workflow" => {
                note("files_written", json!({"call": call, "path": subject}))
            }
            "edit_workflow" if args.get("dry_run") != Some(&Value::Bool(true)) => note(
                "workflow_changes",
                json!({"call": call, "document": args.get("document"), "revision": answer.get("revision")}),
            ),
            "data_run" | "data_change" | "train_execute" | "train_run" | "optimize_execute" => {
                let op = args.get("request").and_then(|r| r.get("op")).cloned();
                note("operations", json!({"call": call, "tool": tool, "op": op}));
            }
            _ => {}
        }
        match tool {
            "save_workflow" | "create_starter_workflow" => {
                if let Some(p) = subject {
                    self.writes.insert(p, call);
                }
            }
            "edit_workflow" if args.get("dry_run") != Some(&Value::Bool(true)) => match subject {
                Some(p) => {
                    self.writes.insert(p, call);
                }
                None => self.unsaved += 1,
            },
            "run_workflow" | "run_batch" => {
                let ok = answer
                    .get("status")
                    .and_then(Value::as_str)
                    .is_none_or(|s| matches!(s, "completed" | "ok" | "valid" | "succeeded"));
                match subject {
                    Some(p) => {
                        self.runs.insert(p, (call, ok));
                    }
                    None => self.unsaved += 1,
                }
            }
            "data_run"
                if args
                    .get("request")
                    .and_then(|r| r.get("op"))
                    .and_then(Value::as_str)
                    == Some("run_samples") =>
            {
                let completed = answer
                    .pointer("/answer/completed")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                if let Some(p) = subject {
                    self.runs.insert(p, (call, completed > 0));
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: Value) -> serde_json::Map<String, Value> {
        v.as_object().cloned().unwrap_or_default()
    }

    fn survey() -> Survey {
        let mut s = Survey {
            datasets: vec!["dataset".into()],
            ..Survey::default()
        };
        s.models.insert(
            "dataset/m0001".into(),
            Model {
                dataset: "dataset".into(),
                id: "m0001".into(),
                resource: Some("dataset/experiments/models/m0001/m.ovmodel.json".into()),
                verified: true,
            },
        );
        s.studies.insert(
            "dataset/e0001".into(),
            Study {
                dataset: "dataset".into(),
                id: "e0001".into(),
                status: "completed".into(),
                partitions: vec!["validation".into()],
                subject: Some("dataset/experiments/models/m0001/try.ovwf.json".into()),
            },
        );
        s
    }

    fn ok(tasks: &mut Tasks, tool: &str, a: Value, answer: Value, subject: Option<&str>) -> Value {
        tasks.admit(tool, &a).unwrap();
        tasks
            .record(tool, &a, Ok((&answer, 0)), subject.map(str::to_owned))
            .unwrap()
    }

    #[test]
    fn completion_comes_from_the_state_and_the_next_step_follows_it() {
        let mut tasks = Tasks::default();
        let begun = tasks
            .begin(
                &args(json!({"goal": "an evaluated inspection", "calls": 40,
                    "done_when": [{"kind": "workflow_saved", "path": "workflows/final.ovflow.json"},
                                  "workflow_executed", {"kind": "evaluated", "partition": "validation"}]})),
                survey(),
            )
            .unwrap();
        // A model and no workflow: the model-to-inspection operation first.
        assert_eq!(begun["next"][0]["tool"], "create_starter_workflow");

        // An earlier study is earlier evidence, not this task's evaluation.
        let s = ok(
            &mut tasks,
            "data_ask",
            json!({"dataset": "dataset", "request": {"op": "results", "study": "e0001"}}),
            json!({}),
            None,
        );
        assert!(
            s["prior_evidence"]
                .as_str()
                .unwrap()
                .contains("before this task"),
            "{s}"
        );

        let s = ok(
            &mut tasks,
            "create_starter_workflow",
            json!({}),
            json!({}),
            Some("workflows/final.ovflow.json"),
        );
        let mut changed = survey();
        changed
            .workflows
            .insert("workflows/final.ovflow.json".into(), 1);
        tasks.observe(changed.clone());
        assert_eq!(s["next"]["tool"], "data_run", "{s}");

        let s = ok(
            &mut tasks,
            "data_run",
            json!({"request": {"op": "run_samples", "workflow": {"path": "workflows/final.ovflow.json"}}}),
            json!({"answer": {"completed": 5}}),
            Some("workflows/final.ovflow.json"),
        );
        assert_eq!(s["done_when"], "2 of 3 met");
        assert_eq!(s["next"]["tool"], "data_change", "{s}");

        changed.studies.insert(
            "dataset/e0002".into(),
            Study {
                dataset: "dataset".into(),
                id: "e0002".into(),
                status: "completed".into(),
                partitions: vec!["validation".into()],
                subject: Some("workflows/final.ovflow.json".into()),
            },
        );
        tasks.observe(changed);
        let report = tasks.end(&args(json!({"outcome": "achieved"}))).unwrap();
        assert_eq!(report["verified"]["conditions_met"], 3, "{report}");
        assert_eq!(report["verified"]["outcome_supported"], true);
    }

    #[test]
    fn a_condition_names_a_partition_the_project_has() {
        let mut s = survey();
        s.partitions = ["train", "validation", "test"].map(String::from).into();
        let mut tasks = Tasks::default();
        let e = tasks
            .begin(
                &args(
                    json!({"goal": "g", "done_when": [{"kind": "evaluated", "partition": "val"}]}),
                ),
                s.clone(),
            )
            .unwrap_err();
        assert!(
            e.message.contains("there are: test, train, validation"),
            "{}",
            e.message
        );
        tasks.begin(&args(json!({"goal": "g"})), s).unwrap();
        assert!(
            tasks
                .revise(&args(
                    json!({"reason": "r", "done_when": [{"kind": "evaluated", "partition": "val"}]})
                ))
                .is_err()
        );
    }

    #[test]
    fn a_claim_beyond_the_state_is_not_supported() {
        let mut tasks = Tasks::default();
        tasks
            .begin(
                &args(json!({"goal": "g", "done_when": ["evaluated"]})),
                survey(),
            )
            .unwrap();
        let report = tasks.end(&args(json!({"outcome": "achieved"}))).unwrap();
        assert_eq!(report["verified"]["outcome_supported"], false, "{report}");
    }

    #[test]
    fn reading_without_progress_is_summarized_and_the_reserve_is_kept() {
        let mut tasks = Tasks::default();
        tasks
            .begin(
                &args(
                    json!({"goal": "g", "calls": 24, "reserve": 9, "done_when": ["workflow_saved"]}),
                ),
                survey(),
            )
            .unwrap();
        let mut redirected = false;
        let mut repeated = false;
        for i in 0..15 {
            let a = json!({"kind": "node", "id": format!("n{}", i % 4)});
            let s = ok(&mut tasks, "describe", a, json!({}), None);
            redirected |= s.get("redirect").is_some();
            repeated |= s.get("repeat_of").is_some();
        }
        assert!(redirected && repeated);
        // 15 used, 9 left, all reserved: reading is refused without using a call.
        let e = tasks
            .admit("search_catalog", &json!({"kind": "nodes"}))
            .unwrap_err();
        assert_eq!(e.code, "reserved-for-building");
        assert!(tasks.admit("new_workflow", &json!({})).is_ok());
        // A reason releases it for a few readings, then it holds again.
        tasks
            .revise(&args(
                json!({"reason": "the node's ports must be known first", "release_reserve": true}),
            ))
            .unwrap();
        for _ in 0..RELEASED_READINGS {
            assert!(
                tasks
                    .admit("search_catalog", &json!({"kind": "nodes"}))
                    .is_ok()
            );
        }
        let e = tasks
            .admit("search_catalog", &json!({"kind": "nodes"}))
            .unwrap_err();
        assert_eq!(e.code, "reserved-for-building");
        // A second release without progress since the first is refused.
        let e = tasks
            .revise(&args(
                json!({"reason": "more ports", "release_reserve": true}),
            ))
            .unwrap_err();
        assert_eq!(e.code, "release-limit");
    }

    #[test]
    fn a_plan_is_revised_only_with_a_reason_and_limits_are_kept() {
        let mut tasks = Tasks::default();
        tasks
            .begin(
                &args(json!({"goal": "g", "plan": ["classical first"], "limits": {"usd": 1.0}})),
                Survey::default(),
            )
            .unwrap();
        assert!(tasks.revise(&args(json!({"plan": ["learned"]}))).is_err());
        let r = tasks
            .revise(&args(json!({"plan": [{"step": "classical first", "status": "dropped"}, "learned"], "reason": "contrast too low"})))
            .unwrap();
        assert_eq!(r["revisions"][0]["reason"], "contrast too low");
        tasks
            .status(&args(json!({"usage": {"usd": 1.2, "tokens": 10}})))
            .unwrap();
        let e = tasks.admit("describe", &json!({})).unwrap_err();
        assert!(e.message.contains("spending limit"), "{}", e.message);
    }

    #[test]
    fn the_share_of_money_kept_for_building_holds_readings_back() {
        let mut tasks = Tasks::default();
        tasks
            .begin(
                &args(json!({"goal": "g", "calls": 100, "limits": {"usd": 1.0}, "done_when": ["workflow_saved"]})),
                Survey::default(),
            )
            .unwrap();
        tasks.status(&args(json!({"usage": {"usd": 0.5}}))).unwrap();
        assert!(tasks.admit("search_catalog", &json!({})).is_ok());
        tasks.status(&args(json!({"usage": {"usd": 0.7}}))).unwrap();
        let e = tasks.admit("search_catalog", &json!({})).unwrap_err();
        assert_eq!(e.code, "reserved-for-building");
        assert!(e.message.contains("spending limit"), "{}", e.message);
        // Building goes on.
        assert!(tasks.admit("edit_workflow", &json!({})).is_ok());
    }
}
