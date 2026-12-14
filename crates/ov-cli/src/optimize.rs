//! `ov optimize`: looking for better settings of a workflow without a
//! screen. Every command is one request to `ov_optimize::service`, the
//! table MCP and the desktop use as well.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use clap::Subcommand;
use ov_core::{CancellationToken, Registry};
use ov_data::Watch;
use ov_eval::service::{Desk, PathUse};
use ov_optimize::service::{OPERATIONS, Request, ask};
use serde_json::{Value, json};

use super::Failure;
use super::data::{Common, Progress, coded, give_as, given, query, request, run_host, text};

#[derive(Subcommand)]
pub enum OptimizeAction {
    /// The searches there are, with their parameters and limits.
    Strategies {
        #[command(flatten)]
        common: Common,
    },
    /// The settings of a workflow that could be varied.
    Parameters {
        workflow: PathBuf,
        #[command(flatten)]
        common: Common,
    },
    /// The optimizations of a dataset.
    List {
        dataset: PathBuf,
        #[command(flatten)]
        common: Common,
    },
    /// Write an optimization down; nothing is tried yet.
    Create {
        dataset: PathBuf,
        /// A definition as JSON or `@file.json`.
        definition: String,
        #[command(flatten)]
        common: Common,
    },
    /// Search until the budget is used: an optimization by its id, which
    /// goes on where it stopped, or a definition (JSON or `@file.json`) that
    /// is written down first. The workflow file stays as it is. Exit 1 if no
    /// trial meets the requirements.
    Run {
        dataset: PathBuf,
        optimization: String,
        #[command(flatten)]
        common: Common,
    },
    /// Ask whoever runs an optimization to stop. It can go on later.
    Stop {
        dataset: PathBuf,
        optimization: String,
        #[command(flatten)]
        common: Common,
    },
    /// Give an optimization more trials or time.
    Extend {
        dataset: PathBuf,
        optimization: String,
        #[arg(long, default_value_t = 0)]
        trials: u32,
        #[arg(long, default_value_t = 0.0)]
        seconds: f64,
        #[command(flatten)]
        common: Common,
    },
    /// What was asked, how far it is, and what was decided.
    Show {
        dataset: PathBuf,
        optimization: String,
        #[command(flatten)]
        common: Common,
    },
    /// The trials with settings, results and reasons, or one of them with
    /// every metric.
    Trials {
        dataset: PathBuf,
        optimization: String,
        trial: Option<u32>,
        /// Only those that meet every requirement.
        #[arg(long)]
        usable: bool,
        #[arg(long, default_value_t = 0)]
        offset: u32,
        #[arg(long, default_value_t = 100)]
        limit: u32,
        #[command(flatten)]
        common: Common,
    },
    /// The trade-off between the objectives and how sure it is. Exit 1 if
    /// there is no candidate.
    Analyze {
        dataset: PathBuf,
        optimization: String,
        #[command(flatten)]
        common: Common,
    },
    /// Two trials sample by sample, with intervals of the difference.
    Compare {
        dataset: PathBuf,
        optimization: String,
        first: u32,
        second: u32,
        /// Which condition, from 0.
        #[arg(long, default_value_t = 0)]
        level: u32,
        #[command(flatten)]
        common: Common,
    },
    /// Write down that a trial was chosen and why. Gives the patch, which
    /// `ov patch` applies.
    Select {
        dataset: PathBuf,
        optimization: String,
        trial: u32,
        reason: String,
        /// Where the patch is written, for `ov patch`.
        #[arg(long, value_name = "FILE")]
        patch: Option<PathBuf>,
        #[command(flatten)]
        common: Common,
    },
    /// Evaluate a chosen trial on samples the search did not see. Exit 1 if
    /// it does not meet the requirements there.
    Evaluate {
        dataset: PathBuf,
        optimization: String,
        trial: u32,
        /// A condition as JSON or `@file.json`
        /// (`{"is":"partition","partition":"test"}`).
        #[arg(long = "where", value_name = "CONDITION")]
        condition: String,
        #[arg(long)]
        version: Option<String>,
        #[command(flatten)]
        common: Common,
    },
    /// Every operation `do` knows, with an example.
    Operations {
        #[command(flatten)]
        common: Common,
    },
    /// Any operation, as JSON or `@file.json` (`{"op":"strategies"}`).
    Do {
        dataset: PathBuf,
        request: String,
        #[command(flatten)]
        common: Common,
    },
}

impl OptimizeAction {
    fn common(&self) -> &Common {
        match self {
            Self::Strategies { common }
            | Self::Parameters { common, .. }
            | Self::List { common, .. }
            | Self::Create { common, .. }
            | Self::Run { common, .. }
            | Self::Stop { common, .. }
            | Self::Extend { common, .. }
            | Self::Show { common, .. }
            | Self::Trials { common, .. }
            | Self::Analyze { common, .. }
            | Self::Compare { common, .. }
            | Self::Select { common, .. }
            | Self::Evaluate { common, .. }
            | Self::Operations { common }
            | Self::Do { common, .. } => common,
        }
    }

    pub fn json(&self) -> bool {
        self.common().json
    }
}

struct Caller<'a> {
    desk: Desk,
    common: &'a Common,
}

impl Caller<'_> {
    fn ask(&self, dataset: &Path, asked: Value) -> Result<(&'static str, Value), Failure> {
        let mut request: Request = serde_json::from_value(asked)
            .map_err(|e| Failure::new("invalid-argument", e.to_string()))?;
        for (what, path) in request.paths() {
            // Files are named from where the command is typed.
            if matches!(what, PathUse::Read) {
                if let Ok(whole) = std::path::absolute(path.as_str()) {
                    *path = text(&whole);
                }
            }
        }
        let op = request.name();
        let progress = Progress::new();
        let cancel = CancellationToken::new();
        let watch = Watch {
            cancel: &cancel,
            progress: &|done, total| progress.show(done, total),
        };
        let answer = ask(&self.desk, dataset, request, &self.common.author(), &watch);
        progress.clear();
        Ok((op, answer.map_err(coded)?))
    }

    fn give(&self, op: &str, answer: &Value) -> Result<ExitCode, Failure> {
        let yes = match op {
            "analyze" => answer["usable"].as_u64().unwrap_or(0) > 0,
            "evaluate" => {
                let gates = answer["summary"]["gates"].as_array();
                gates.is_none_or(|all| all.iter().all(|g| g["verdict"] == "pass"))
            }
            _ => true,
        };
        give_as("optimization", op, answer, self.common.json, yes)
    }
}

pub fn optimize(registry: Registry, action: OptimizeAction) -> Result<ExitCode, Failure> {
    let caller = Caller {
        desk: Desk::new(Arc::new(registry), run_host()),
        common: action.common(),
    };
    let of = |op: &str, id: &str, mut fields: Value| {
        fields["optimization"] = id.into();
        request(op, fields, None)
    };
    let (dataset, asked) = match &action {
        OptimizeAction::Operations { common } => {
            let answer = json!({ "operations": OPERATIONS });
            return give_as("optimization", "operations", &answer, common.json, true);
        }
        OptimizeAction::Strategies { .. } => {
            (PathBuf::new(), request("strategies", json!({}), None))
        }
        OptimizeAction::Parameters { workflow, .. } => {
            let fields = json!({ "path": text(workflow) });
            (PathBuf::new(), request("adjustable", fields, None))
        }
        OptimizeAction::List { dataset, .. } => {
            (dataset.clone(), request("optimizations", json!({}), None))
        }
        OptimizeAction::Create {
            dataset,
            definition,
            ..
        } => {
            let fields = json!({ "definition": given(definition)? });
            (dataset.clone(), request("create", fields, None))
        }
        OptimizeAction::Run {
            dataset,
            optimization,
            ..
        } => {
            let id = if optimization.trim_start().starts_with(['{', '@']) {
                let fields = json!({ "definition": given(optimization)? });
                let (_, made) = caller.ask(dataset, request("create", fields, None))?;
                made["record"]["id"].as_str().unwrap_or("").to_owned()
            } else {
                optimization.clone()
            };
            eprintln!("optimization {id}");
            caller.ask(dataset, of("run", &id, json!({})))?;
            (dataset.clone(), of("analyze", &id, json!({})))
        }
        OptimizeAction::Stop {
            dataset,
            optimization,
            ..
        } => (dataset.clone(), of("stop", optimization, json!({}))),
        OptimizeAction::Extend {
            dataset,
            optimization,
            trials,
            seconds,
            ..
        } => {
            let fields = json!({"trials": trials, "seconds": seconds});
            (dataset.clone(), of("extend", optimization, fields))
        }
        OptimizeAction::Show {
            dataset,
            optimization,
            ..
        } => (dataset.clone(), of("optimization", optimization, json!({}))),
        OptimizeAction::Trials {
            dataset,
            optimization,
            trial: Some(trial),
            ..
        } => {
            let fields = json!({ "trial": trial });
            (dataset.clone(), of("trial", optimization, fields))
        }
        OptimizeAction::Trials {
            dataset,
            optimization,
            usable,
            offset,
            limit,
            ..
        } => {
            let fields = json!({"usable": usable, "offset": offset, "limit": limit});
            (dataset.clone(), of("trials", optimization, fields))
        }
        OptimizeAction::Analyze {
            dataset,
            optimization,
            ..
        } => (dataset.clone(), of("analyze", optimization, json!({}))),
        OptimizeAction::Compare {
            dataset,
            optimization,
            first,
            second,
            level,
            ..
        } => {
            let fields = json!({"first": first, "second": second, "level": level});
            (dataset.clone(), of("compare_trials", optimization, fields))
        }
        OptimizeAction::Select {
            dataset,
            optimization,
            trial,
            reason,
            patch,
            ..
        } => {
            let fields = json!({"trial": trial, "reason": reason});
            let (op, answer) = caller.ask(dataset, of("select", optimization, fields))?;
            if let Some(to) = patch {
                let shown = serde_json::to_string_pretty(&answer["patch"])
                    .map_err(|e| Failure::new("internal", e.to_string()))?;
                std::fs::write(to, shown)
                    .map_err(|e| Failure::new("io", format!("{}: {e}", to.display())))?;
            }
            return caller.give(op, &answer);
        }
        OptimizeAction::Evaluate {
            dataset,
            optimization,
            trial,
            condition,
            version,
            ..
        } => {
            let fields = json!({
                "trial": trial, "query": query(Some(condition))?, "version": version,
            });
            (dataset.clone(), of("evaluate", optimization, fields))
        }
        OptimizeAction::Do {
            dataset, request, ..
        } => (dataset.clone(), given(request)?),
    };
    let (op, answer) = caller.ask(&dataset, asked)?;
    caller.give(op, &answer)
}
