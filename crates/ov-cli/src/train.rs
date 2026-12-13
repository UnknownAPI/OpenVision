//! `ov train`: experiments, models and the choice of samples without a
//! screen. Every command is one request to `ov_train::service`, the table
//! MCP and the desktop use as well. What has no command of its own is
//! asked with `ov train do`. Only `setup` and `serve` are the command
//! line's own: a person installs and offers things, no program does.

use std::path::{Path, PathBuf};
use std::process::{Command as Program, ExitCode, Stdio};
use std::sync::Arc;

use clap::Subcommand;
use ov_core::{CancellationToken, Registry};
use ov_data::Watch;
use ov_eval::service::{Desk, PathUse};
use ov_train::remote::Server;
use ov_train::service::{Installed, OPERATIONS, Request, TrainingDesk};
use serde_json::{Value, json};

use super::data::{Common, Progress, coded, give_as, given, query, request, run_host, text};
use super::{Failure, split_assignment};

#[derive(Subcommand)]
pub enum TrainAction {
    /// Training backends with their architectures and licences.
    Backends {
        #[command(flatten)]
        common: Common,
    },
    /// What a backend found here, or what is missing and how to install it.
    /// Exit 1 if it cannot work.
    Environment {
        backend: String,
        #[command(flatten)]
        common: Common,
    },
    /// Install what a training worker needs, into its own folder. Says what
    /// is downloaded from where, and does it with `--yes`.
    Setup {
        backend: String,
        /// One of the ways `environment` lists [default: the first].
        #[arg(long = "with", value_name = "ID")]
        with: Option<String>,
        #[arg(long)]
        yes: bool,
    },
    /// Everything an architecture can be told.
    Architecture {
        backend: String,
        architecture: String,
        #[command(flatten)]
        common: Common,
    },
    /// What can be learned from a dataset, and why something cannot.
    Tasks {
        dataset: PathBuf,
        #[arg(long)]
        version: Option<String>,
        #[command(flatten)]
        common: Common,
    },
    /// A definition to begin with, as JSON.
    Outline {
        dataset: PathBuf,
        /// `classification`, `detection`, `anomaly` …
        task: String,
        #[arg(long)]
        architecture: Option<String>,
        #[arg(long)]
        version: Option<String>,
        /// Change a value: `parameters.epochs=60`. Repeatable.
        #[arg(long = "set", short = 's', value_name = "PATH=VALUE")]
        settings: Vec<String>,
        #[command(flatten)]
        common: Common,
    },
    /// Check a definition (JSON or `@file.json`) against the data.
    Check {
        dataset: PathBuf,
        definition: String,
        /// Prepare the pictures and ask the backend, too.
        #[arg(long)]
        thorough: bool,
        #[command(flatten)]
        common: Common,
    },
    /// Write an experiment down; nothing runs yet.
    Create {
        dataset: PathBuf,
        /// A definition as JSON or `@file.json`.
        definition: String,
        #[command(flatten)]
        common: Common,
    },
    /// Train an experiment: its id, or a definition (JSON or `@file.json`)
    /// that is written down first.
    Run {
        dataset: PathBuf,
        experiment: String,
        #[command(flatten)]
        common: Common,
    },
    /// The experiments of a dataset.
    List {
        dataset: PathBuf,
        #[command(flatten)]
        common: Common,
    },
    /// One experiment: definition, state, progress, checkpoints.
    Show {
        dataset: PathBuf,
        experiment: String,
        /// Its curves instead.
        #[arg(long, conflicts_with_all = ["log", "configuration"])]
        curves: bool,
        /// The last lines of its log instead.
        #[arg(long, value_name = "LINES", conflicts_with = "configuration")]
        log: Option<u32>,
        /// The file that repeats it (`ov train repeat`) instead.
        #[arg(long)]
        configuration: bool,
        #[command(flatten)]
        common: Common,
    },
    /// Make an experiment of a configuration file.
    Repeat {
        dataset: PathBuf,
        configuration: PathBuf,
        #[command(flatten)]
        common: Common,
    },
    /// Ask whoever trains an experiment to stop.
    Cancel {
        dataset: PathBuf,
        experiment: String,
        #[command(flatten)]
        common: Common,
    },
    /// Copy an experiment with some values changed.
    Duplicate {
        dataset: PathBuf,
        experiment: String,
        /// `parameters.epochs=60`. Repeatable.
        #[arg(long = "set", short = 's', value_name = "PATH=VALUE")]
        settings: Vec<String>,
        /// Go on from its last checkpoint.
        #[arg(long)]
        resume: bool,
        #[command(flatten)]
        common: Common,
    },
    /// Write one experiment down per combination of values.
    Sweep {
        dataset: PathBuf,
        experiment: String,
        /// `parameters.learning_rate=[0.001,0.01]`. Repeatable.
        #[arg(long = "vary", required = true, value_name = "PATH=[VALUES]")]
        vary: Vec<String>,
        /// This many combinations, drawn at random.
        #[arg(long)]
        draw: Option<u32>,
        #[arg(long, default_value_t = 1)]
        seed: u64,
        #[command(flatten)]
        common: Common,
    },
    /// What differs between experiments, and what came of it.
    Compare {
        dataset: PathBuf,
        #[arg(required = true)]
        experiments: Vec<String>,
        #[command(flatten)]
        common: Common,
    },
    /// Experiments and their models as Markdown.
    Report {
        dataset: PathBuf,
        #[arg(required = true)]
        experiments: Vec<String>,
        /// The file; printed when left out.
        #[arg(long)]
        to: Option<PathBuf>,
        #[command(flatten)]
        common: Common,
    },
    /// Make a model of a checkpoint and prove it. Exit 1 if this OpenVision
    /// cannot run it or it says something else than the network.
    Export {
        dataset: PathBuf,
        experiment: String,
        /// [default: the best one]
        #[arg(long)]
        checkpoint: Option<String>,
        /// The identity of the model: `acme.connector_defects`.
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        version: Option<String>,
        #[command(flatten)]
        common: Common,
    },
    /// Make an `fp16` or `int8` variant of a model.
    Variant {
        dataset: PathBuf,
        model: String,
        variant: String,
        /// Training pictures that tell the ranges of `int8`.
        #[arg(long)]
        calibration: Option<u32>,
        #[command(flatten)]
        common: Common,
    },
    /// The models of a dataset, or one of them.
    Models {
        dataset: PathBuf,
        model: Option<String>,
        #[command(flatten)]
        common: Common,
    },
    /// Make and run a study of a model on samples.
    Evaluate {
        dataset: PathBuf,
        model: String,
        /// A condition as JSON or `@file.json`
        /// (`{"is":"partition","partition":"test"}`).
        #[arg(long = "where", value_name = "CONDITION")]
        condition: String,
        #[arg(long)]
        version: Option<String>,
        #[command(flatten)]
        common: Common,
    },
    /// Release a model, also back to one that was retired.
    Approve {
        dataset: PathBuf,
        model: String,
        #[arg(long, default_value = "")]
        note: String,
        #[command(flatten)]
        common: Common,
    },
    /// Take a model out of use.
    Retire {
        dataset: PathBuf,
        model: String,
        #[arg(long, default_value = "")]
        note: String,
        #[command(flatten)]
        common: Common,
    },
    /// Choose samples worth a review.
    Select {
        dataset: PathBuf,
        /// How many.
        budget: u32,
        /// A selector (`ov train do . '{"op":"selectors"}'` lists them):
        /// `openvision.margin` [default: at random].
        #[arg(long)]
        selector: Option<String>,
        /// The model that is asked: `m0001`.
        #[arg(long)]
        model: Option<String>,
        /// A second one, to see where they disagree.
        #[arg(long)]
        second: Option<String>,
        /// Take samples that differ from one another: `farthest` or
        /// `groups`.
        #[arg(long)]
        spread: Option<String>,
        #[arg(long = "where", value_name = "CONDITION")]
        condition: Option<String>,
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// Everything else a selection can be told, as JSON or `@file.json`.
        #[arg(long)]
        options: Option<String>,
        #[command(flatten)]
        common: Common,
    },
    /// The selections, or one with what is still to review.
    Queue {
        dataset: PathBuf,
        selection: Option<String>,
        #[command(flatten)]
        common: Common,
    },
    /// What a training on another computer would send. With `--allow` you
    /// allow it, for this data and this backend.
    Transfer {
        dataset: PathBuf,
        experiment: String,
        #[arg(long)]
        allow: bool,
        #[command(flatten)]
        common: Common,
    },
    /// Offer a backend of this computer to another OpenVision. Listens on
    /// this computer only: the other one comes through a tunnel (`ssh -L`).
    Serve {
        backend: String,
        #[arg(long, default_value = "127.0.0.1:7001")]
        address: String,
        /// A file with a token of at least 32 characters.
        #[arg(long)]
        token_file: PathBuf,
        /// Where what is sent is kept.
        #[arg(long)]
        store: PathBuf,
    },
    /// Every operation `do` knows, with an example.
    Operations {
        #[command(flatten)]
        common: Common,
    },
    /// Any operation, as JSON or `@file.json` (`{"op":"selectors"}`).
    Do {
        dataset: PathBuf,
        request: String,
        #[command(flatten)]
        common: Common,
    },
}

impl TrainAction {
    pub fn json(&self) -> bool {
        match self {
            Self::Setup { .. } | Self::Serve { .. } => false,
            Self::Backends { common }
            | Self::Environment { common, .. }
            | Self::Architecture { common, .. }
            | Self::Tasks { common, .. }
            | Self::Outline { common, .. }
            | Self::Check { common, .. }
            | Self::Create { common, .. }
            | Self::Run { common, .. }
            | Self::List { common, .. }
            | Self::Show { common, .. }
            | Self::Repeat { common, .. }
            | Self::Cancel { common, .. }
            | Self::Duplicate { common, .. }
            | Self::Sweep { common, .. }
            | Self::Compare { common, .. }
            | Self::Report { common, .. }
            | Self::Export { common, .. }
            | Self::Variant { common, .. }
            | Self::Models { common, .. }
            | Self::Evaluate { common, .. }
            | Self::Approve { common, .. }
            | Self::Retire { common, .. }
            | Self::Select { common, .. }
            | Self::Queue { common, .. }
            | Self::Transfer { common, .. }
            | Self::Operations { common }
            | Self::Do { common, .. } => common.json,
        }
    }

    /// The request of a command that is just one, with its dataset.
    fn request(self) -> Result<(PathBuf, Value, Common), Failure> {
        let none = PathBuf::new;
        let (dataset, op, fields, common) = match self {
            Self::Backends { common } => (none(), "backends", json!({}), common),
            Self::Environment { backend, common } => {
                (none(), "environment", json!({ "backend": backend }), common)
            }
            Self::Architecture {
                backend,
                architecture,
                common,
            } => {
                let fields = json!({"backend": backend, "architecture": architecture});
                (none(), "architecture", fields, common)
            }
            Self::Tasks {
                dataset,
                version,
                common,
            } => (dataset, "tasks", json!({ "version": version }), common),
            Self::Check {
                dataset,
                definition,
                thorough,
                common,
            } => {
                let definition = unwrapped(given(&definition)?);
                let fields = json!({"definition": definition, "thorough": thorough});
                (dataset, "review", fields, common)
            }
            Self::Create {
                dataset,
                definition,
                common,
            } => {
                let fields = json!({ "definition": unwrapped(given(&definition)?) });
                (dataset, "create", fields, common)
            }
            Self::List { dataset, common } => (dataset, "experiments", json!({}), common),
            Self::Show {
                dataset,
                experiment,
                curves,
                log,
                configuration,
                common,
            } => {
                let mut fields = json!({ "experiment": experiment });
                let op = match (curves, log, configuration) {
                    (true, ..) => "curves",
                    (_, Some(lines), _) => {
                        fields["lines"] = lines.into();
                        "log"
                    }
                    (.., true) => "configuration",
                    _ => "experiment",
                };
                (dataset, op, fields, common)
            }
            Self::Repeat {
                dataset,
                configuration,
                common,
            } => {
                let file = given(&format!("@{}", text(&configuration)))?;
                let fields = json!({ "configuration": unwrapped(file) });
                (dataset, "repeat", fields, common)
            }
            Self::Cancel {
                dataset,
                experiment,
                common,
            } => {
                let fields = json!({ "experiment": experiment });
                (dataset, "cancel", fields, common)
            }
            Self::Duplicate {
                dataset,
                experiment,
                settings,
                resume,
                common,
            } => {
                let mut changes = changes(&settings)?;
                if resume {
                    let from = json!({ "experiment": experiment });
                    changes.push(json!({"path": "resume", "value": from}));
                }
                let fields = json!({"experiment": experiment, "changes": changes});
                (dataset, "duplicate", fields, common)
            }
            Self::Sweep {
                dataset,
                experiment,
                vary,
                draw,
                seed,
                common,
            } => {
                let vary: Vec<Value> = (changes(&vary)?.into_iter())
                    .map(|c| json!({"path": c["path"], "values": c["value"]}))
                    .collect();
                let fields = json!({
                    "experiment": experiment, "vary": vary, "draw": draw, "seed": seed,
                });
                (dataset, "sweep", fields, common)
            }
            Self::Compare {
                dataset,
                experiments,
                common,
            } => {
                let fields = json!({ "experiments": experiments });
                (dataset, "compare", fields, common)
            }
            Self::Report {
                dataset,
                experiments,
                to,
                common,
            } => {
                let fields = json!({"experiments": experiments, "to": to.as_deref().map(text)});
                (dataset, "report", fields, common)
            }
            Self::Export {
                dataset,
                experiment,
                checkpoint,
                model,
                version,
                common,
            } => {
                let fields = json!({
                    "experiment": experiment, "checkpoint": checkpoint, "model": model,
                    "version": version,
                });
                (dataset, "export", fields, common)
            }
            Self::Variant {
                dataset,
                model,
                variant,
                calibration,
                common,
            } => {
                let fields =
                    json!({"model": model, "variant": variant, "calibration": calibration});
                (dataset, "variant", fields, common)
            }
            Self::Models {
                dataset,
                model,
                common,
            } => {
                let op = if model.is_some() { "model" } else { "models" };
                (dataset, op, json!({ "model": model }), common)
            }
            Self::Evaluate {
                dataset,
                model,
                condition,
                version,
                common,
            } => {
                let fields = json!({
                    "model": model, "version": version, "query": query(Some(&condition))?,
                });
                (dataset, "evaluate", fields, common)
            }
            Self::Approve {
                dataset,
                model,
                note,
                common,
            } => {
                let fields = json!({"model": model, "note": note});
                (dataset, "approve", fields, common)
            }
            Self::Retire {
                dataset,
                model,
                note,
                common,
            } => {
                let fields = json!({"model": model, "note": note});
                (dataset, "retire", fields, common)
            }
            Self::Select {
                dataset,
                budget,
                selector,
                model,
                second,
                spread,
                condition,
                seed,
                options,
                common,
            } => {
                let asked = |id: Option<String>| id.map(|m| json!({"from": "model", "model": m}));
                let fields = json!({
                    "budget": budget, "by": selector, "asked": asked(model), "second": asked(second),
                    "spread": spread, "query": query(condition.as_deref())?, "seed": seed,
                });
                let more = options.as_deref().map(given).transpose()?;
                return Ok((dataset, request("select", fields, more), common));
            }
            Self::Queue {
                dataset,
                selection,
                common,
            } => {
                let op = if selection.is_some() {
                    "queue"
                } else {
                    "selections"
                };
                (dataset, op, json!({ "selection": selection }), common)
            }
            Self::Transfer {
                dataset,
                experiment,
                allow,
                common,
            } => {
                let fields = json!({"experiment": experiment, "allow": allow});
                (dataset, "transfer", fields, common)
            }
            Self::Do {
                dataset,
                request,
                common,
            } => return Ok((dataset, given(&request)?, common)),
            Self::Setup { .. }
            | Self::Serve { .. }
            | Self::Operations { .. }
            | Self::Outline { .. }
            | Self::Run { .. } => {
                return Err(Failure::new("internal", "this is not one request"));
            }
        };
        Ok((dataset, request(op, fields, None), common))
    }
}

/// `PATH=VALUE` pairs as changes of a definition; a value that is no JSON
/// is text.
fn changes(all: &[String]) -> Result<Vec<Value>, Failure> {
    let one = |text: &String| {
        let (path, value) = split_assignment(text)?;
        let value: Value = serde_json::from_str(value).unwrap_or_else(|_| value.into());
        Ok(json!({"path": path, "value": value}))
    };
    all.iter().map(one).collect()
}

/// A document `--json` printed, as what it is about.
fn unwrapped(mut document: Value) -> Value {
    if let Some(fields) = document.as_object_mut() {
        fields.remove("schema");
        fields.remove("schema_version");
    }
    document
}

/// Sets a value of a definition that is not written down yet.
fn set(definition: &mut Value, path: &str, value: &Value) -> Result<(), Failure> {
    let pointer = format!("/{}", path.replace('.', "/"));
    let (parent, last) = pointer.rsplit_once('/').unwrap_or(("", &pointer));
    let fields = definition.pointer_mut(parent);
    let Some(fields) = fields.and_then(Value::as_object_mut) else {
        return Err(Failure::new(
            "invalid-argument",
            format!("a definition has no `{path}`"),
        ));
    };
    fields.insert(last.to_owned(), value.clone());
    Ok(())
}

/// What every command needs to ask.
struct Caller {
    desk: Desk,
    training: TrainingDesk,
    common: Common,
}

impl Caller {
    fn new(registry: Registry, installed: Installed, common: Common) -> Self {
        Self {
            desk: Desk::new(Arc::new(registry), run_host()),
            training: TrainingDesk::new(installed),
            common,
        }
    }

    fn ask(&self, dataset: &Path, request: Value) -> Result<(&'static str, Value), Failure> {
        let mut request: Request = serde_json::from_value(request)
            .map_err(|e| Failure::new("invalid-argument", e.to_string()))?;
        for (what, path) in request.paths() {
            // Files are named from where the command is typed.
            if matches!(what, PathUse::Read) && Path::new(path.as_str()).is_file() {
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
        let by = self.common.author();
        let answer = (self.training).ask(&self.desk, dataset, request, &by, &watch);
        progress.clear();
        Ok((op, answer.map_err(coded)?))
    }

    fn give(&self, op: &str, answer: &Value) -> Result<ExitCode, Failure> {
        if let ("report", false, Some(text)) = (op, self.common.json, answer.as_str()) {
            print!("{text}");
            return Ok(ExitCode::SUCCESS);
        }
        let yes = match op {
            "environment" => !answer["environment"].is_null(),
            "export" | "variant" | "verify" => answer["stage"] != "exported",
            _ => true,
        };
        give_as("training", op, answer, self.common.json, yes)
    }
}

pub fn train(
    registry: Registry,
    installed: Installed,
    action: TrainAction,
) -> Result<ExitCode, Failure> {
    match action {
        TrainAction::Setup { backend, with, yes } => {
            setup(&installed, &backend, with.as_deref(), yes)
        }
        TrainAction::Serve {
            backend,
            address,
            token_file,
            store,
        } => serve(&registry, &backend, &address, &token_file, &store),
        TrainAction::Operations { common } => {
            let answer = json!({ "operations": OPERATIONS });
            give_as("training", "operations", &answer, common.json, true)
        }
        TrainAction::Outline {
            dataset,
            task,
            architecture,
            version,
            settings,
            common,
        } => {
            let fields = json!({"task": task, "architecture": architecture, "version": version});
            let caller = Caller::new(registry, installed, common);
            let (op, mut answer) = caller.ask(&dataset, request("outline", fields, None))?;
            for c in changes(&settings)? {
                set(&mut answer, c["path"].as_str().unwrap_or(""), &c["value"])?;
            }
            if caller.common.json {
                return caller.give(op, &answer);
            }
            // It is meant to become a file.
            let shown = serde_json::to_string_pretty(&answer)
                .map_err(|e| Failure::new("internal", e.to_string()))?;
            println!("{shown}");
            Ok(ExitCode::SUCCESS)
        }
        TrainAction::Run {
            dataset,
            experiment,
            common,
        } => {
            let caller = Caller::new(registry, installed, common);
            let id = if experiment.trim_start().starts_with(['{', '@']) {
                let fields = json!({ "definition": unwrapped(given(&experiment)?) });
                let (_, made) = caller.ask(&dataset, request("create", fields, None))?;
                made["experiment"]["id"].as_str().unwrap_or("").to_owned()
            } else {
                experiment
            };
            eprintln!("experiment {id}");
            let of = |op: &str| request(op, json!({ "experiment": id }), None);
            caller.ask(&dataset, of("run"))?;
            let (op, answer) = caller.ask(&dataset, of("experiment"))?;
            caller.give(op, &answer)
        }
        other => {
            let (dataset, asked, common) = other.request()?;
            let caller = Caller::new(registry, installed, common);
            let (op, answer) = caller.ask(&dataset, asked)?;
            caller.give(op, &answer)
        }
    }
}

/// Runs the command a worker's manifest names, after it was shown.
fn setup(
    installed: &Installed,
    backend: &str,
    with: Option<&str>,
    yes: bool,
) -> Result<ExitCode, Failure> {
    let mut workers = installed.workers.iter();
    let Some(worker) = workers.find(|w| w.manifest().id == backend) else {
        return Err(Failure::new(
            "unknown-training-backend",
            format!("there is no training worker `{backend}` to install something for"),
        ));
    };
    let ways = &worker.manifest().setup;
    let way = match with {
        Some(id) => ways.iter().find(|s| s.id == id),
        None => ways.first(),
    };
    let Some(way) = way else {
        let known: Vec<&str> = ways.iter().map(|s| s.id.as_str()).collect();
        return Err(Failure::new(
            "invalid-argument",
            format!("it can be installed with: {}", known.join(", ")),
        ));
    };
    let folder = worker.folder();
    let sources = way.sources.join(", ");
    eprintln!("{}: {}", worker.manifest().name, way.title);
    eprintln!("  in         {}", folder.display());
    eprintln!("  runs       {}", way.command.join(" "));
    eprintln!("  needs      {}", way.needs);
    eprintln!("  downloads  about {} MB from {sources}", way.download_mb);
    eprintln!("  takes      about {} MB of the disk", way.disk_mb);
    if !yes {
        eprintln!("Nothing was installed. Say `--yes` to do it.");
        return Ok(ExitCode::from(1));
    }
    let Some((program, arguments)) = way.command.split_first() else {
        return Err(Failure::new("internal", "the worker names no command"));
    };
    let status = Program::new(program)
        .args(arguments)
        .current_dir(folder)
        .stdin(Stdio::null())
        .status()
        .map_err(|e| Failure::new("setup-failed", format!("`{program}` does not start: {e}")))?;
    if !status.success() {
        return Err(Failure::new(
            "setup-failed",
            format!("`{}` ended with {status}", way.command.join(" ")),
        ));
    }
    Ok(ExitCode::SUCCESS)
}

fn serve(
    registry: &Registry,
    backend: &str,
    address: &str,
    token_file: &Path,
    store: &Path,
) -> Result<ExitCode, Failure> {
    let backends = registry.training_backends();
    let backend = backends.get(backend).map_err(coded)?.clone();
    if backend.describe().remote {
        return Err(Failure::new(
            "invalid-argument",
            "a backend of another computer is not offered again",
        ));
    }
    let server = Server::new(address, token_file, backend, store).map_err(coded)?;
    eprintln!("listening on {}", server.address().map_err(coded)?);
    // Until somebody ends the program.
    let told = |what: &str| eprintln!("{what}");
    server.run(&|| false, &told).map_err(coded)?;
    Ok(ExitCode::SUCCESS)
}
