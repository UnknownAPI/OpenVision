//! `ov record`, `ov experiment`, `ov preview`, `ov compare`, `ov reuse`,
//! `ov dependencies`, `ov project`, `ov tasks` and `ov workbench`: every
//! command is one request to [`ov_workbench`], the table MCP uses as well.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use clap::Subcommand;
use ov_core::{CancellationToken, Registry};
use ov_data::Watch;
use ov_workbench::{OPERATIONS, Request, Workbench};
use serde_json::{Value, json};

use super::data::{Progress, coded, give_as, given, request, run_host, settings, text};
use super::{Failure, split_assignment};

/// Values of a run; what is no JSON is text.
#[derive(clap::Args, Default)]
pub struct Values {
    /// A value of a workflow input: `ID=VALUE`. A path for an image.
    #[arg(long = "input", short = 'i', value_name = "ID=VALUE")]
    inputs: Vec<String>,
    /// A value of a configuration variable: `ID=VALUE`.
    #[arg(long = "variable", value_name = "ID=VALUE")]
    variables: Vec<String>,
}

impl Values {
    fn given(&self) -> Result<Value, Failure> {
        Ok(json!({
            "inputs": settings(&self.inputs)?,
            "variables": settings(&self.variables)?,
        }))
    }

    fn are_given(&self) -> bool {
        !self.inputs.is_empty() || !self.variables.is_empty()
    }
}

/// Changes of a workflow.
#[derive(clap::Args)]
pub struct Changes {
    /// Sets an input port: `NODE.PORT=VALUE`, where the value is a constant.
    #[arg(long = "set", value_name = "NODE.PORT=VALUE")]
    set: Vec<String>,
    /// Edit commands as a JSON list or `@file.json`, as a patch has them.
    #[arg(long, value_name = "COMMANDS")]
    changes: Option<String>,
}

impl Changes {
    fn given(&self) -> Result<Vec<Value>, Failure> {
        let mut all = match &self.changes {
            None => Vec::new(),
            Some(commands) => match given(commands)? {
                Value::Array(all) => all,
                one => vec![one],
            },
        };
        for one in &self.set {
            let (port, value) = split_assignment(one)?;
            let Some((node, port)) = port.split_once('.') else {
                return Err(Failure::new(
                    "invalid-argument",
                    format!("`{one}` must have the form NODE.PORT=VALUE"),
                ));
            };
            let value = serde_json::from_str(value).unwrap_or_else(|_| Value::from(value));
            all.push(json!({
                "op": "set_binding", "node": node, "port": port, "binding": {"const": value},
            }));
        }
        Ok(all)
    }
}

#[derive(clap::ValueEnum, Clone, Copy)]
pub enum Keep {
    None,
    AroundFailures,
    All,
}

#[derive(Subcommand)]
pub enum RecordAction {
    /// Run a workflow, effects included, and keep what happened in a new
    /// folder. Exit 1 if the inspection is invalid.
    Run {
        workflow: PathBuf,
        /// A new folder.
        folder: PathBuf,
        #[command(flatten)]
        values: Values,
        /// Which values are kept.
        #[arg(long, value_enum, default_value = "all")]
        keep: Keep,
        /// Keep only values of these nodes.
        #[arg(long, value_name = "NODE")]
        node: Vec<String>,
        /// Keep pixels too, not only what images are.
        #[arg(long)]
        images: bool,
        /// What kept values may take together.
        #[arg(long, value_name = "MIB")]
        max_mib: Option<u64>,
        #[arg(long)]
        json: bool,
    },
    /// What a recorded run was. Executes nothing.
    Show {
        folder: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Find events of a recorded run.
    Events {
        folder: PathBuf,
        #[arg(long)]
        node: Option<String>,
        /// Only this event and what happened inside it: `each[2]`.
        #[arg(long, value_name = "PATH")]
        inside: Option<String>,
        /// `failed`, `ok`, `skipped`, `completed` or `cancelled`.
        #[arg(long)]
        status: Option<String>,
        #[arg(long)]
        iteration: Option<u64>,
        /// Go on after this event (`next` of the page before).
        #[arg(long, value_name = "EVENT")]
        after: Option<usize>,
        #[arg(long, default_value_t = 200)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    /// One event with what was around it and its values: by its path, its
    /// number, or the first failure. Executes nothing.
    At {
        folder: PathBuf,
        event: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Run it again with the recorded values, without effects. Exit 1 if
    /// values came out differently.
    Again {
        folder: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Where two recorded runs made different values. Exit 1 if they did.
    Compare {
        first: PathBuf,
        second: PathBuf,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
pub enum ExperimentAction {
    /// Begin an experiment: a copy of the workflow in a file of its own.
    Create {
        workflow: PathBuf,
        /// The new file (`….ovexp.json`).
        experiment: PathBuf,
        #[arg(long)]
        name: String,
        #[arg(long)]
        json: bool,
    },
    /// What it changed, its values and its runs.
    Show {
        experiment: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Change the copy, or the values its runs have.
    Change {
        experiment: PathBuf,
        #[command(flatten)]
        changes: Changes,
        #[command(flatten)]
        values: Values,
        #[arg(long)]
        json: bool,
    },
    /// Run the copy without effects, or with `--base` the workflow as it
    /// was when the experiment began. Exit 1 if the inspection is invalid.
    Run {
        experiment: PathBuf,
        #[arg(long)]
        base: bool,
        /// Keep the recording in this new folder.
        #[arg(long, value_name = "DIR")]
        record: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// The outputs of two of its runs side by side.
    Compare {
        experiment: PathBuf,
        first: u32,
        second: u32,
        #[arg(long)]
        json: bool,
    },
    /// What could be taken over into the workflow as it is now. Changes
    /// nothing. Exit 1 if it cannot be.
    Promotion {
        experiment: PathBuf,
        /// Only this change, by its place in the list; repeatable.
        #[arg(long, value_name = "N")]
        change: Vec<usize>,
        #[arg(long)]
        json: bool,
    },
    /// Take changes over into the workflow file: all or none, and only if
    /// the file is as it was looked at with `promotion`.
    Promote {
        experiment: PathBuf,
        #[arg(long, value_name = "N")]
        change: Vec<usize>,
        /// `content_hash` of `promotion`.
        #[arg(long, value_name = "HASH")]
        expect_hash: String,
        #[arg(long)]
        json: bool,
    },
}

#[derive(clap::ValueEnum, Clone, Copy)]
pub enum Level {
    /// Only what the node draws.
    Visual,
    /// On smaller images; not a measurement.
    Approximate,
    /// The node and what it needs.
    Exact,
    /// And what uses its result.
    Downstream,
    /// Everything but effects.
    Full,
}

#[derive(clap::Args)]
pub struct PreviewArgs {
    workflow: PathBuf,
    /// The node being tried.
    #[arg(long)]
    node: Option<String>,
    #[arg(long, value_enum, default_value = "exact")]
    level: Level,
    #[command(flatten)]
    changes: Changes,
    #[command(flatten)]
    values: Values,
    /// The longer side of the picture for `approximate`.
    #[arg(long, value_name = "PIXELS")]
    max_side: Option<u32>,
    #[arg(long, value_name = "MS")]
    max_ms: Option<u64>,
    /// With `--level downstream`: end at this node; nothing behind it runs.
    /// Repeatable.
    #[arg(long, value_name = "NODE")]
    up_to: Vec<String>,
    /// Say of every node output whether it is what the workflow gives without
    /// the changes. Runs the workflow as it is first, without effects.
    #[arg(long)]
    compare: bool,
    /// Write the first image of the node to this new PNG file.
    #[arg(long, value_name = "FILE")]
    to: Option<PathBuf>,
    #[arg(long)]
    pub json: bool,
}

#[derive(Subcommand)]
pub enum ProjectAction {
    /// The files that mean something here.
    Find {
        folder: PathBuf,
        /// In a path, a name or what a file refers to.
        #[arg(default_value = "")]
        text: String,
        /// `workflow`, `resource`, `dataset`, `test`, `evidence`, `image`
        /// or `other`.
        #[arg(long)]
        category: Option<String>,
        /// Only files with problems. Exit 1 if there are some.
        #[arg(long)]
        problems: bool,
        #[arg(long, default_value_t = 0)]
        offset: usize,
        #[arg(long, default_value_t = 100)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    /// Gives a file another name or folder and changes the workflows, tests
    /// and datasets that name it. Exit 1 if that is not possible.
    Rename {
        folder: PathBuf,
        /// From the folder, with `/`.
        path: String,
        to: String,
        /// Only say what would change.
        #[arg(long)]
        preview: bool,
        #[arg(long)]
        json: bool,
    },
    /// What names a file, and what a change of it may concern.
    Usage {
        folder: PathBuf,
        /// From the folder, with `/`.
        path: String,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
pub enum TasksAction {
    /// The tasks of a dataset or project, of every program, newest first.
    List {
        folder: PathBuf,
        #[arg(long)]
        status: Option<String>,
        #[arg(long)]
        json: bool,
    },
    Show {
        folder: PathBuf,
        task: String,
        #[arg(long)]
        json: bool,
    },
    /// Ask a task to stop.
    Cancel {
        folder: PathBuf,
        task: String,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
pub enum WorkbenchAction {
    /// Every operation with an example.
    Operations {
        #[arg(long)]
        json: bool,
    },
    /// Carry out a request, as JSON or `@file.json`.
    Do {
        request: String,
        #[arg(long)]
        json: bool,
    },
}

impl RecordAction {
    pub fn json(&self) -> bool {
        match self {
            Self::Run { json, .. }
            | Self::Show { json, .. }
            | Self::Events { json, .. }
            | Self::At { json, .. }
            | Self::Again { json, .. }
            | Self::Compare { json, .. } => *json,
        }
    }

    pub fn request(&self) -> Result<Value, Failure> {
        let (op, fields) = match self {
            Self::Run {
                workflow,
                folder,
                values,
                keep,
                node,
                images,
                max_mib,
                ..
            } => {
                let mut policy = json!({
                    "values": match keep {
                        Keep::None => "none",
                        Keep::AroundFailures => "around_failures",
                        Keep::All => "all",
                    },
                    "nodes": node, "images": images,
                });
                if let Some(mib) = max_mib {
                    policy["max_bytes"] = mib.saturating_mul(1 << 20).into();
                }
                let fields = json!({
                    "workflow": text(workflow), "to": text(folder), "values": values.given()?,
                    "policy": policy,
                });
                ("record", fields)
            }
            Self::Show { folder, .. } => ("recording", json!({ "recording": text(folder) })),
            Self::Events {
                folder,
                node,
                inside,
                status,
                iteration,
                after,
                limit,
                ..
            } => {
                let query = json!({
                    "node": node, "inside": inside, "status": status, "iteration": iteration,
                    "after": after, "limit": limit,
                });
                (
                    "events",
                    json!({ "recording": text(folder), "query": query }),
                )
            }
            Self::At { folder, event, .. } => (
                "moment",
                json!({ "recording": text(folder), "at": event.as_deref() }),
            ),
            Self::Again { folder, .. } => ("repeat", json!({ "recording": text(folder) })),
            Self::Compare { first, second, .. } => (
                "compare_recordings",
                json!({ "first": text(first), "second": text(second) }),
            ),
        };
        Ok(request(op, fields, None))
    }
}

impl ExperimentAction {
    pub fn json(&self) -> bool {
        match self {
            Self::Create { json, .. }
            | Self::Show { json, .. }
            | Self::Change { json, .. }
            | Self::Run { json, .. }
            | Self::Compare { json, .. }
            | Self::Promotion { json, .. }
            | Self::Promote { json, .. } => *json,
        }
    }

    pub fn request(&self) -> Result<Value, Failure> {
        let some = |change: &[usize]| (!change.is_empty()).then(|| change.to_vec());
        let (op, fields) = match self {
            Self::Create {
                workflow,
                experiment,
                name,
                ..
            } => (
                "experiment_create",
                json!({ "workflow": text(workflow), "to": text(experiment), "name": name }),
            ),
            Self::Show { experiment, .. } => {
                ("experiment", json!({ "experiment": text(experiment) }))
            }
            Self::Change {
                experiment,
                changes,
                values,
                ..
            } => {
                let values = if values.are_given() {
                    values.given()?
                } else {
                    Value::Null
                };
                let fields = json!({
                    "experiment": text(experiment), "changes": changes.given()?, "values": values,
                });
                ("experiment_change", fields)
            }
            Self::Run {
                experiment,
                base,
                record,
                ..
            } => {
                let fields = json!({
                    "experiment": text(experiment),
                    "side": if *base { "base" } else { "experiment" },
                    "record": record.as_deref().map(text),
                });
                ("experiment_run", fields)
            }
            Self::Compare {
                experiment,
                first,
                second,
                ..
            } => (
                "experiment_compare",
                json!({ "experiment": text(experiment), "first": first, "second": second }),
            ),
            Self::Promotion {
                experiment, change, ..
            } => (
                "experiment_promotion",
                json!({ "experiment": text(experiment), "changes": some(change) }),
            ),
            Self::Promote {
                experiment,
                change,
                expect_hash,
                ..
            } => {
                let fields = json!({
                    "experiment": text(experiment), "changes": some(change),
                    "expected_content_hash": expect_hash,
                });
                ("experiment_promote", fields)
            }
        };
        Ok(request(op, fields, None))
    }
}

impl PreviewArgs {
    pub fn request(&self) -> Result<Value, Failure> {
        let level = match self.level {
            Level::Visual => "visual",
            Level::Approximate => "approximate",
            Level::Exact => "exact",
            Level::Downstream => "downstream",
            Level::Full => "full",
        };
        let mut preview = self.values.given()?;
        preview["revision"] = 0.into();
        preview["level"] = level.into();
        preview["node"] = self.node.clone().into();
        preview["changes"] = self.changes.given()?.into();
        preview["max_side"] = self.max_side.into();
        preview["max_ms"] = self.max_ms.into();
        preview["up_to"] = self.up_to.clone().into();
        preview["compare"] = self.compare.into();
        let fields = json!({
            "workflow": text(&self.workflow), "preview": preview,
            "to": self.to.as_deref().map(text),
        });
        Ok(request("preview", fields, None))
    }
}

impl ProjectAction {
    pub fn json(&self) -> bool {
        match self {
            Self::Find { json, .. } | Self::Usage { json, .. } | Self::Rename { json, .. } => *json,
        }
    }

    pub fn request(&self) -> Value {
        match self {
            Self::Find {
                folder,
                text: wanted,
                category,
                problems,
                offset,
                limit,
                ..
            } => {
                let query = json!({
                    "text": wanted, "category": category, "problems": problems,
                    "offset": offset, "limit": limit,
                });
                let fields = json!({ "folder": text(folder), "query": query });
                request("project", fields, None)
            }
            Self::Rename {
                folder,
                path,
                to,
                preview,
                ..
            } => {
                let fields = json!({
                    "folder": text(folder), "path": path, "to": to, "preview": preview,
                });
                request("project_rename", fields, None)
            }
            Self::Usage { folder, path, .. } => {
                let fields = json!({ "folder": text(folder), "path": path });
                request("usage", fields, None)
            }
        }
    }
}

/// Reading and preparing commits; what changes branches or files is git's own.
#[derive(Subcommand)]
pub enum GitAction {
    /// The branch, what is changed, staged and in conflict.
    Status {
        folder: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Commits, the newest first; of one file, also under earlier names.
    Log {
        folder: PathBuf,
        /// In the folder, with `/`.
        path: Option<String>,
        #[arg(long, default_value_t = 0)]
        offset: u32,
        #[arg(long, default_value_t = 30)]
        limit: u32,
        #[arg(long)]
        json: bool,
    },
    /// What one commit changed in the folder.
    Show {
        folder: PathBuf,
        commit: String,
        #[arg(long)]
        json: bool,
    },
    /// The branches; none is changed.
    Branches {
        folder: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// What differs in one file: by meaning where it is understood.
    Compare {
        folder: PathBuf,
        path: String,
        /// A commit, `head` or `index`.
        #[arg(long, default_value = "head")]
        from: String,
        /// Also `working`: the file as it is.
        #[arg(long, default_value = "working")]
        to: String,
        #[arg(long)]
        json: bool,
    },
    /// Takes a file as a commit has it into a temporary folder.
    Take {
        folder: PathBuf,
        path: String,
        version: String,
        #[arg(long)]
        json: bool,
    },
    /// Takes files as they are into the next commit.
    Stage {
        folder: PathBuf,
        #[arg(required = true)]
        paths: Vec<String>,
        #[arg(long)]
        json: bool,
    },
    /// Leaves files out of the next commit; they stay as they are.
    Unstage {
        folder: PathBuf,
        #[arg(required = true)]
        paths: Vec<String>,
        #[arg(long)]
        json: bool,
    },
    /// A commit message from what is staged; nothing is committed.
    Propose {
        folder: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Commits what is staged; hooks run and may refuse.
    Commit {
        folder: PathBuf,
        #[arg(long, short)]
        message: String,
        /// `index` as `status` or `propose` gave it: refused when something
        /// else is staged by now.
        #[arg(long)]
        index: String,
        #[arg(long)]
        json: bool,
    },
    /// What both sides of a merge changed in a workflow.
    Conflict {
        folder: PathBuf,
        path: String,
        #[arg(long)]
        json: bool,
    },
    /// Writes the workflow with every conflict as decided; nothing is staged.
    Resolve {
        folder: PathBuf,
        path: String,
        /// `ID=ours` or `ID=theirs`, with the ids `conflict` gives.
        #[arg(long = "decide", value_name = "ID=SIDE")]
        decide: Vec<String>,
        #[arg(long)]
        json: bool,
    },
}

impl GitAction {
    pub fn json(&self) -> bool {
        match self {
            Self::Status { json, .. }
            | Self::Log { json, .. }
            | Self::Show { json, .. }
            | Self::Branches { json, .. }
            | Self::Compare { json, .. }
            | Self::Take { json, .. }
            | Self::Stage { json, .. }
            | Self::Unstage { json, .. }
            | Self::Propose { json, .. }
            | Self::Commit { json, .. }
            | Self::Conflict { json, .. }
            | Self::Resolve { json, .. } => *json,
        }
    }

    pub fn request(&self) -> Result<Value, Failure> {
        let (op, folder, rest) = match self {
            Self::Status { folder, .. } => ("git_status", folder, json!({})),
            Self::Log {
                folder,
                path,
                offset,
                limit,
                ..
            } => {
                let rest = json!({ "path": path, "offset": offset, "limit": limit });
                ("git_history", folder, rest)
            }
            Self::Show { folder, commit, .. } => ("git_files", folder, json!({ "commit": commit })),
            Self::Branches { folder, .. } => ("git_branches", folder, json!({})),
            Self::Compare {
                folder,
                path,
                from,
                to,
                ..
            } => (
                "git_compare",
                folder,
                json!({ "path": path, "from": from, "to": to }),
            ),
            Self::Take {
                folder,
                path,
                version,
                ..
            } => (
                "git_version",
                folder,
                json!({ "path": path, "version": version }),
            ),
            Self::Stage { folder, paths, .. } => ("git_stage", folder, json!({ "paths": paths })),
            Self::Unstage { folder, paths, .. } => {
                ("git_unstage", folder, json!({ "paths": paths }))
            }
            Self::Propose { folder, .. } => ("git_propose", folder, json!({})),
            Self::Commit {
                folder,
                message,
                index,
                ..
            } => (
                "git_commit",
                folder,
                json!({ "message": message, "index": index }),
            ),
            Self::Conflict { folder, path, .. } => {
                ("git_conflict", folder, json!({ "path": path }))
            }
            Self::Resolve {
                folder,
                path,
                decide,
                ..
            } => {
                let mut decided = serde_json::Map::new();
                for one in decide {
                    // An id may have a `=` in it, a side has none.
                    let Some((id, side)) = one.rsplit_once('=') else {
                        let told = format!("`{one}` is not ID=ours or ID=theirs");
                        return Err(Failure::new("invalid-argument", told));
                    };
                    decided.insert(id.to_owned(), json!(side));
                }
                (
                    "git_resolve",
                    folder,
                    json!({ "path": path, "decided": decided }),
                )
            }
        };
        let mut asked = request(op, rest, None);
        asked["folder"] = json!(text(folder));
        Ok(asked)
    }
}

impl TasksAction {
    pub fn json(&self) -> bool {
        match self {
            Self::List { json, .. } | Self::Show { json, .. } | Self::Cancel { json, .. } => *json,
        }
    }

    pub fn request(&self) -> Value {
        let one = |op, folder, task: &str| {
            request(op, json!({ "folder": text(folder), "task": task }), None)
        };
        match self {
            Self::List { folder, status, .. } => {
                let fields = json!({ "folder": text(folder), "status": status });
                request("tasks", fields, None)
            }
            Self::Show { folder, task, .. } => one("task", folder, task),
            Self::Cancel { folder, task, .. } => one("task_cancel", folder, task),
        }
    }
}

impl WorkbenchAction {
    pub fn json(&self) -> bool {
        match self {
            Self::Operations { json } | Self::Do { json, .. } => *json,
        }
    }
}

/// Whether what was asked came out well (exit code 0 or 1).
fn is_yes(request: &Request, answer: &Value) -> bool {
    let completed = |status: &Value| status == "completed";
    let none = |value: &Value| value.as_array().is_none_or(Vec::is_empty);
    match request {
        Request::Record { .. } => completed(&answer["status"]),
        Request::Profile { .. } => completed(&answer["profile"]["status"]),
        Request::Preview { .. } => completed(&answer["report"]["status"]),
        Request::ExperimentRun { .. } => completed(&answer["run"]["status"]),
        Request::Repeat { .. } | Request::CompareRecordings { .. } => none(answer),
        Request::CompareWorkflows { .. } => none(&answer["changes"]),
        // Outputs of the workflow decide; nodes explain.
        Request::CompareResults { .. } => none(&answer["differing"]),
        Request::CompareResources { .. } => none(&answer["differences"]),
        Request::ExperimentPromotion { .. } => answer["problem"].is_null(),
        Request::Project { query, .. } if query.problems => answer["total"] == 0,
        Request::Learn { .. } => answer["total"] != 0,
        Request::ProjectRename { .. } => answer["refused"] == json!([]),
        _ => true,
    }
}

pub fn workbench(registry: Registry, action: &WorkbenchAction) -> Result<ExitCode, Failure> {
    match action {
        WorkbenchAction::Operations { json } => {
            let answer = json!({ "operations": OPERATIONS });
            give_as("workbench", "operations", &answer, *json, true)
        }
        WorkbenchAction::Do { request, json } => carry_out(registry, given(request)?, *json),
    }
}

/// Carries a request out and prints its answer.
pub fn carry_out(registry: Registry, asked: Value, json: bool) -> Result<ExitCode, Failure> {
    let request: Request = serde_json::from_value(asked)
        .map_err(|e| Failure::new("invalid-argument", e.to_string()))?;
    let op = request.name();
    let bench = Workbench::new(Arc::new(registry)).with_resources(run_host().resources);
    let progress = Progress::new();
    let cancel = CancellationToken::new();
    let watch = Watch {
        cancel: &cancel,
        progress: &|done, total| progress.show(done, total),
    };
    let answer = bench.ask(request.clone(), &watch);
    progress.clear();
    let answer = answer.map_err(coded)?;
    give_as("workbench", op, &answer, json, is_yes(&request, &answer))
}

pub fn learn(
    registry: Registry,
    words: &[String],
    copy: Option<PathBuf>,
    json: bool,
) -> Result<ExitCode, Failure> {
    let wanted = words.join(" ");
    let one = wanted.starts_with("node:") || wanted.starts_with("code:");
    let asked = if let Some(folder) = copy {
        json!({"op": "learn_copy", "id": wanted, "folder": text(&folder)})
    } else if one || registry.learning_entry(&wanted).is_some() {
        json!({"op": "learn_about", "id": wanted})
    } else {
        json!({"op": "learn", "text": wanted})
    };
    carry_out(registry, asked, json)
}

pub fn compare(
    registry: Registry,
    before: &Path,
    after: &Path,
    results: Option<&Values>,
    json: bool,
) -> Result<ExitCode, Failure> {
    let mut fields = json!({ "before": text(before), "after": text(after) });
    if let Some(values) = results {
        fields["values"] = values.given()?;
        return carry_out(registry, request("compare_results", fields, None), json);
    }
    let workflow = [before, after]
        .iter()
        .any(|p| text(p).ends_with(".ovflow.json"));
    let op = if workflow {
        "compare_workflows"
    } else {
        "compare_resources"
    };
    carry_out(registry, request(op, fields, None), json)
}

pub fn reuse(
    registry: Registry,
    workflow: &Path,
    values: &Values,
    json: bool,
) -> Result<ExitCode, Failure> {
    let fields = json!({ "workflow": text(workflow), "values": values.given()? });
    carry_out(registry, request("reuse", fields, None), json)
}

pub fn dependencies(
    registry: Registry,
    workflow: &Path,
    node: &str,
    function: Option<&str>,
    json: bool,
) -> Result<ExitCode, Failure> {
    let fields = json!({ "workflow": text(workflow), "node": node, "function": function });
    carry_out(registry, request("dependencies", fields, None), json)
}
