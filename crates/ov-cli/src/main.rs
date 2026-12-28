//! `ov` — the OpenVision headless command-line interface.
//!
//! Exit codes: 0 success; 1 the command was carried out and the answer is
//! no (the run did not complete, a test failed, a patch was refused); 2 the
//! command could not be carried out (bad arguments, unreadable or invalid
//! files, validation errors).
//!
//! With `--json`, stdout carries exactly one JSON document with `schema`
//! and `schema_version`, also when the command fails; everything meant for
//! people goes to stderr. See `docs/machine-interface.md`.

mod calibration;
mod data;
mod optimize;
mod performance;
mod train;
mod workbench;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use clap::{Parser, Subcommand};
use ov_core::{
    Diagnostic, InterfaceId, Literal, Registry, SubgraphId, Type, Value, VariableId, core_types,
};
use ov_engine::{
    Budget, ExecutionReport, Executor, NodeReport, NodeStatus, RunOptions, RunStatus, Validity,
    VariableScope, Workflow, compile, describe_diagnostic, run_suite,
};
use ov_train::service::Installed;
use serde::Serialize;

#[derive(Parser)]
#[command(name = "ov", version, about = "OpenVision headless workflow tools")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List loaded extensions, types, node definitions and expression functions.
    Nodes {
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// List the inference backends with their availability, formats and
    /// devices (ADR 0047). Runs nothing. With `--check`: whether a model
    /// (a model file or `*.ovmodel.json`) can run on a device, without
    /// running it — read and verified, a session prepared on exactly that
    /// device (exit 0 yes, 1 no with its code, 2 not answerable).
    Backends {
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// A model file or model resource to check.
        #[arg(long, value_name = "MODEL")]
        check: Option<PathBuf>,
        /// The device to check it on (`ov backends` lists them).
        #[arg(long, default_value = "cpu", requires = "check")]
        device: String,
        /// The backend; empty: the first available one that reads the model.
        #[arg(long, default_value = "", requires = "check")]
        backend: String,
    },
    /// Call an agent tool of an extension (`ov nodes --json` lists them):
    /// a pure operation from JSON arguments to a JSON result, the same as
    /// MCP calls it. Prints the result as JSON.
    Tool {
        /// The tool's id (`openvision.ai.model_function`).
        id: String,
        /// The arguments: JSON text, or `@file.json`.
        #[arg(long, default_value = "{}")]
        args: String,
    },
    /// List the registered types.
    Types {
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// List the functions and the syntax of expressions.
    Functions {
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Calibrate a camera or a measurement plane and measure with it: find
    /// targets, compute, validate, inspect, transform, measure and compare
    /// (docs/calibration.md).
    Calibration {
        #[command(subcommand)]
        action: calibration::CalibrationAction,
    },
    /// Datasets with versions: import, annotate, check, divide, propose,
    /// export (docs/dataset-studio.md).
    Data {
        #[command(subcommand)]
        action: data::DataAction,
    },
    /// Evaluation studies of a dataset: run, look at, compare, thresholds,
    /// measurement systems, reports (docs/evaluation.md).
    Eval {
        #[command(subcommand)]
        action: data::EvalAction,
    },
    /// Look for better settings of a workflow: typed parameters, limits,
    /// several objectives; the workflow itself is never changed
    /// (docs/optimization.md).
    Optimize {
        #[command(subcommand)]
        action: optimize::OptimizeAction,
    },
    /// Train models on a dataset, prove, evaluate and release them, and
    /// choose samples worth a review (docs/training.md).
    Train {
        #[command(subcommand)]
        action: train::TrainAction,
    },
    /// Keep what happened in a run and look at it later without running
    /// anything (docs/recordings.md).
    Record {
        #[command(subcommand)]
        action: workbench::RecordAction,
    },
    /// Try changes in a copy of a workflow and take over what proved good
    /// (docs/experiments.md).
    Experiment {
        #[command(subcommand)]
        action: workbench::ExperimentAction,
    },
    /// Show what changes would do without making them. Exit 1 if the run
    /// failed (docs/experiments.md).
    Preview(workbench::PreviewArgs),
    /// What is different between two workflows by what they mean, and what
    /// that may reach; or between two resource files of one format. Exit 1
    /// if they differ in more than the canvas. With `--results` both
    /// workflows run with the same values, without effects, and their node
    /// outputs are compared: exit 1 if an output of the workflow differs.
    Compare {
        before: PathBuf,
        after: PathBuf,
        #[arg(long)]
        results: bool,
        #[command(flatten)]
        values: workbench::Values,
        #[arg(long)]
        json: bool,
    },
    /// Run a workflow twice with the same values and say which results were
    /// used again, and why the others were not (docs/performance.md).
    Reuse {
        workflow: PathBuf,
        #[command(flatten)]
        values: workbench::Values,
        #[arg(long)]
        json: bool,
    },
    /// What a node waits for and what waits for it.
    Dependencies {
        workflow: PathBuf,
        node: String,
        /// In this function of the workflow.
        #[arg(long)]
        function: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// The files of a project and what uses what (docs/projects.md).
    Project {
        #[command(subcommand)]
        action: workbench::ProjectAction,
    },
    /// What git knows of a folder, files compared by what they mean
    /// (docs/version-control.md).
    Git {
        #[command(subcommand)]
        action: workbench::GitAction,
    },
    /// Work that takes long, of every program that uses a dataset or
    /// project (docs/tasks.md).
    Tasks {
        #[command(subcommand)]
        action: workbench::TasksAction,
    },
    /// What explains something: guides, concepts, nodes and their parameters,
    /// codes of errors, examples, tutorials (docs/learning.md).
    Learn {
        /// Words to look for; or one entry: its id, `node:` and a node type,
        /// `code:` and the code of a diagnostic.
        words: Vec<String>,
        /// Write the files of the entry, an example or tutorial, here.
        #[arg(long, value_name = "DIR")]
        copy: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Every operation of the commands above, as requests.
    Workbench {
        #[command(subcommand)]
        action: workbench::WorkbenchAction,
    },
    /// Describe a workflow: interface, nodes with resolved types, order,
    /// diagnostics, content hash.
    Inspect {
        workflow: PathBuf,
        /// Print the structured description as JSON.
        #[arg(long, conflicts_with = "compact")]
        json: bool,
        /// Print only the compact text projection.
        #[arg(long)]
        compact: bool,
        /// With `--json`: list at most this many nodes per graph.
        #[arg(long, value_name = "N")]
        max_nodes: Option<usize>,
    },
    /// Apply a patch (`openvision.patch`) to a workflow file as one
    /// transaction. The layout file is not touched.
    Patch {
        workflow: PathBuf,
        patch: PathBuf,
        /// Evaluate the patch and report what it would do; write nothing.
        #[arg(long)]
        dry_run: bool,
        /// Refuse unless the workflow has this content hash (as printed by
        /// `ov inspect`). Overrides `expected_content_hash` of the patch.
        #[arg(long, value_name = "HASH")]
        expect_hash: Option<String>,
        /// Write the result here instead of replacing the workflow file.
        #[arg(long, value_name = "FILE")]
        output: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Validate a workflow and print its diagnostics.
    Validate {
        workflow: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Report a workflow file's format version; with `--write`, rewrite it in
    /// the current format, keeping the original as `<file>.v<N>.bak`.
    Migrate {
        workflow: PathBuf,
        /// Rewrite the file. Without this nothing on disk changes.
        #[arg(long)]
        write: bool,
    },
    /// Execute a workflow once and print its published outputs and timings.
    Run {
        workflow: PathBuf,
        #[command(flatten)]
        run: RunArgs,
        /// Report the run as a flat list of events with parents and paths
        /// (`openvision.trace`) instead of the nested report.
        #[arg(long)]
        events: bool,
        /// Write an image the workflow publishes as a new PNG file.
        /// Repeatable.
        #[arg(long, value_name = "OUTPUT=FILE")]
        save: Vec<String>,
        #[arg(long)]
        json: bool,
    },
    /// Run a workflow test suite (`*.ovtest.json`).
    Test {
        suite: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Create a dataset manifest (`*.ovdata.json`) or add image files to
    /// one. Images are referenced, not copied.
    Dataset {
        dataset: PathBuf,
        /// Add the image files directly in this folder. Repeatable.
        #[arg(long = "import", value_name = "FOLDER")]
        import: Vec<PathBuf>,
        /// Name of a new dataset [default: the file name].
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Run a workflow once per dataset sample and report accepted, rejected
    /// and invalid samples (`openvision.batch`). Exit code 1 when a sample
    /// is invalid or disagrees with its expected classification.
    Batch {
        workflow: PathBuf,
        dataset: PathBuf,
        /// The `core.string` workflow input that receives each sample's path.
        #[arg(long, value_name = "ID")]
        input: String,
        /// The `core.bool` output that accepts (true) or rejects (false) a
        /// part [default: the only `core.bool` output].
        #[arg(long, value_name = "ID")]
        verdict: Option<String>,
        /// A `core.string` output naming each part's outcome, one of the
        /// dataset's outcome ids: classify by it instead of a verdict.
        #[arg(long, value_name = "ID", conflicts_with = "verdict")]
        outcome: Option<String>,
        /// Run only this sample. Repeatable; default: every sample.
        #[arg(long = "sample", value_name = "ID")]
        samples: Vec<String>,
        /// Fail a sample's run when it has taken longer than this.
        #[arg(long, value_name = "MS")]
        max_duration_ms: Option<u64>,
        /// Workflow input for every sample (not the sample input), parsed
        /// according to its declared type; over the workflow's defaults.
        /// Repeatable.
        #[arg(long = "input-value", short = 'i', value_name = "ID=VALUE")]
        inputs: Vec<String>,
        /// Configuration variable for every sample. Repeatable.
        #[arg(long = "set", short = 's', value_name = "ID=VALUE")]
        variables: Vec<String>,
        #[arg(long)]
        json: bool,
    },
    /// What the compiled plan of a workflow is: what each step waits for and
    /// why, what can run at the same time, whose results can be used again.
    Plan(performance::PlanArgs),
    /// Execute a workflow and say where its time and its memory went.
    Profile(performance::ProfileArgs),
    /// Execute a workflow repeatedly and report timing statistics.
    Bench(performance::BenchArgs),
    /// Compare two records of `ov bench --record`. Exit code 1: slower.
    BenchCompare(performance::CompareArgs),
    /// Pattern model files (`*.ovpattern.json`, docs/pattern-matching.md).
    Pattern {
        #[command(subcommand)]
        action: PatternAction,
    },
    /// A bounded look into a tensor file (`.npy`, or a resource file
    /// holding a tensor such as `*.ovtensor.json`): metadata, statistics of
    /// the selection and at most 4096 of its elements (ADR 0056). Never
    /// prints the whole tensor.
    Tensor {
        file: PathBuf,
        /// Leading indices to fix, comma-separated (`0,2`: batch 0,
        /// channel 2).
        #[arg(long, value_delimiter = ',')]
        index: Vec<usize>,
        /// First element shown, in C order within the selection.
        #[arg(long, default_value_t = 0)]
        offset: usize,
        /// Elements shown (at most 4096).
        #[arg(long, default_value_t = 16)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    /// Values saved as files: pattern models and any other type an
    /// extension registered a resource format for (ADR 0042).
    Resource {
        #[command(subcommand)]
        action: ResourceAction,
    },
}

// Parsed once per process: the size of the largest variant does not matter.
#[allow(clippy::large_enum_variant)]
#[derive(Subcommand)]
enum ResourceAction {
    /// Run a workflow once and save a published output as resource files
    /// (the format of the output's type; the main file must end with its
    /// suffix). Existing files are not replaced without --overwrite.
    Export {
        workflow: PathBuf,
        /// The published output to save.
        #[arg(long)]
        output: String,
        /// The main file to write.
        #[arg(long)]
        to: PathBuf,
        /// Replace files that exist.
        #[arg(long)]
        overwrite: bool,
        #[command(flatten)]
        run: RunArgs,
        #[arg(long)]
        json: bool,
    },
    /// Read a resource file completely, check it (version, companion files,
    /// integrity) and describe it.
    Inspect {
        file: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// The registered resource formats.
    Formats {
        #[arg(long)]
        json: bool,
    },
    /// Create a resource from a source file of another kind (a model file
    /// becoming a model resource, ADR 0057) and save it; the format is the
    /// destination's suffix. Options are a JSON object (`ov resource
    /// formats --json` gives their schema). Existing files are not
    /// replaced without --overwrite.
    Create {
        /// The source file (`part.onnx`).
        source: PathBuf,
        /// The main file to write (`part.ovmodel.json`).
        #[arg(long)]
        to: PathBuf,
        /// The options, as JSON text.
        #[arg(long, conflicts_with = "options_file")]
        options: Option<String>,
        /// A file holding the options as JSON.
        #[arg(long)]
        options_file: Option<PathBuf>,
        /// Show what would be created without writing anything; the
        /// format is the destination's, or --format.
        #[arg(long)]
        dry_run: bool,
        /// The format to preview with --dry-run when there is no --to.
        #[arg(long)]
        format: Option<String>,
        /// Start from a preset of the format's source (`ov resource formats
        /// --json` lists them); --options values replace the preset's.
        #[arg(long)]
        preset: Option<String>,
        /// Replace files that exist.
        #[arg(long)]
        overwrite: bool,
        #[arg(long)]
        json: bool,
    },
    /// Write the starter workflow of a resource: an ordinary workflow that
    /// tries it on its own (for a model: its preprocessing, inference and
    /// decoder, ADR 0058). Run it with `ov run`.
    Starter {
        /// The resource file (`part.ovmodel.json`).
        resource: PathBuf,
        /// The workflow to write (`try_part.ovflow.json`).
        #[arg(long)]
        to: PathBuf,
        /// Replace the workflow if it exists.
        #[arg(long)]
        overwrite: bool,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum PatternAction {
    /// Run a training workflow once and save the pattern model it publishes
    /// as a model file, with its template and mask PNG files beside it.
    Save {
        workflow: PathBuf,
        /// The published output that holds the model (`std.pattern_model`).
        #[arg(long)]
        output: String,
        /// The model file to write (`*.ovpattern.json`).
        #[arg(long)]
        to: PathBuf,
        /// Replace files that exist.
        #[arg(long)]
        overwrite: bool,
        #[command(flatten)]
        run: RunArgs,
        #[arg(long)]
        json: bool,
    },
}

#[derive(clap::Args)]
struct RunArgs {
    /// Workflow input, parsed according to its declared type. Repeatable.
    #[arg(long = "input", short = 'i', value_name = "ID=VALUE")]
    inputs: Vec<String>,
    /// Configuration variable, parsed according to its declared type. Repeatable.
    #[arg(long = "set", short = 's', value_name = "ID=VALUE")]
    variables: Vec<String>,
    /// Directory for resolving relative paths [default: the workflow's directory].
    #[arg(long)]
    base_dir: Option<PathBuf>,
    /// Run this subgraph of the workflow on its own; inputs are its inputs.
    #[arg(long, value_name = "ID")]
    subgraph: Option<String>,
    /// Fail the run when more than this many nodes have executed.
    #[arg(long, value_name = "N")]
    max_operations: Option<u64>,
    /// Fail the run when it has taken longer than this.
    #[arg(long, value_name = "MS")]
    max_duration_ms: Option<u64>,
    /// Fail the run when all loops together have run more iterations.
    #[arg(long, value_name = "N")]
    max_loop_iterations: Option<u64>,
    /// Fail the run when a list is longer than this.
    #[arg(long, value_name = "N")]
    max_collection_size: Option<usize>,
    /// How much of the run the report describes.
    #[arg(long, value_enum, default_value_t = TraceArg::Normal)]
    trace: TraceArg,
    /// Keep at most this many entries for nodes inside subgraphs.
    #[arg(long, value_name = "N")]
    max_trace_entries: Option<usize>,
    /// How much diagnostic output nodes produce (profiles and the like);
    /// results do not depend on it (ADR 0045).
    #[arg(long, value_enum, default_value_t = DiagnosticsArg::Full)]
    diagnostics: DiagnosticsArg,
    /// The most threads that may compute at the same time: steps, parts of
    /// steps and inference [default: as many as the machine has].
    #[arg(long, value_name = "N", default_value_t = 0, hide_default_value = true)]
    threads: usize,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum DiagnosticsArg {
    /// Results only: the fastest run.
    Off,
    /// Light diagnostics (placements, counts).
    Summary,
    /// Everything nodes can show.
    Full,
}

impl DiagnosticsArg {
    fn level(self) -> ov_core::DiagnosticLevel {
        match self {
            DiagnosticsArg::Off => ov_core::DiagnosticLevel::Off,
            DiagnosticsArg::Summary => ov_core::DiagnosticLevel::Summary,
            DiagnosticsArg::Full => ov_core::DiagnosticLevel::Full,
        }
    }
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum TraceArg {
    /// The result and what failed.
    Minimal,
    /// Every node with status and timing.
    Normal,
    /// As normal, with a short text of every output value.
    Debug,
}

impl Command {
    /// Whether stdout is read by a program.
    fn json(&self) -> bool {
        match self {
            Command::Nodes { json }
            | Command::Backends { json, .. }
            | Command::Tensor { json, .. }
            | Command::Types { json }
            | Command::Functions { json }
            | Command::Inspect { json, .. }
            | Command::Patch { json, .. }
            | Command::Validate { json, .. }
            | Command::Run { json, .. }
            | Command::Test { json, .. }
            | Command::Dataset { json, .. }
            | Command::Batch { json, .. }
            | Command::Plan(performance::PlanArgs { json, .. })
            | Command::Profile(performance::ProfileArgs { json, .. })
            | Command::Bench(performance::BenchArgs { json, .. })
            | Command::BenchCompare(performance::CompareArgs { json, .. })
            | Command::Pattern {
                action: PatternAction::Save { json, .. },
            }
            | Command::Resource {
                action:
                    ResourceAction::Export { json, .. }
                    | ResourceAction::Inspect { json, .. }
                    | ResourceAction::Create { json, .. }
                    | ResourceAction::Starter { json, .. }
                    | ResourceAction::Formats { json },
            } => *json,
            Command::Calibration { action } => action.json(),
            Command::Data { action } => action.json(),
            Command::Eval { action } => action.json(),
            Command::Optimize { action } => action.json(),
            Command::Train { action } => action.json(),
            Command::Record { action } => action.json(),
            Command::Experiment { action } => action.json(),
            Command::Preview(args) => args.json,
            Command::Compare { json, .. }
            | Command::Reuse { json, .. }
            | Command::Dependencies { json, .. } => *json,
            Command::Project { action } => action.json(),
            Command::Tasks { action } => action.json(),
            Command::Workbench { action } => action.json(),
            Command::Learn { json, .. } => *json,
            Command::Git { action } => action.json(),
            Command::Migrate { .. } => false,
            // Always one JSON document.
            Command::Tool { .. } => true,
        }
    }
}

/// A failure that prevents the command from being carried out (exit code 2).
struct Failure {
    /// Stable identifier of the kind of failure.
    code: std::borrow::Cow<'static, str>,
    message: String,
}

#[allow(non_snake_case)]
fn Failure(message: String) -> Failure {
    Failure {
        code: "command-failed".into(),
        message,
    }
}

impl Failure {
    fn new(code: impl Into<std::borrow::Cow<'static, str>>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl<E: std::error::Error> From<E> for Failure {
    fn from(error: E) -> Self {
        Failure(error.to_string())
    }
}

const SCHEMA_VERSION: u32 = 1;

/// The stack the command runs on. Windows gives the main thread 1 MiB,
/// Linux and macOS 8: a command must not depend on that, and parsing the
/// arguments alone takes more than 1 MiB in a debug build.
const STACK: usize = 8 << 20;

fn main() -> ExitCode {
    let run = std::thread::Builder::new()
        .name("ov".into())
        .stack_size(STACK)
        .spawn(command);
    match run.map(std::thread::JoinHandle::join) {
        Ok(Ok(code)) => code,
        // The panic has printed its message.
        Ok(Err(_)) => ExitCode::from(101),
        Err(e) => {
            eprintln!("error: cannot start: {e}");
            ExitCode::from(2)
        }
    }
}

fn command() -> ExitCode {
    let cli = Cli::parse();
    let json = cli.command.json();
    if json && std::env::var_os(JSON_TO).is_none() && ov_onnx::plugins_configured() {
        return isolated();
    }
    match dispatch(cli.command) {
        Ok(code) => code,
        Err(failure) => {
            eprintln!("error: {}", failure.message);
            if json {
                emit_json(
                    &serde_json::json!({
                        "schema": "openvision.error",
                        "schema_version": SCHEMA_VERSION,
                        "error": { "code": failure.code, "message": failure.message },
                    })
                    .to_string(),
                );
            }
            ExitCode::from(2)
        }
    }
}

/// Where a child started by [`isolated`] writes its JSON document.
const JSON_TO: &str = "OV_JSON_TO";

/// Writes the command's one JSON document: to standard output, or to the
/// file the parent named when this process runs isolated.
fn emit_json(text: &str) {
    match std::env::var_os(JSON_TO) {
        Some(path) => {
            if let Err(e) = std::fs::write(&path, format!("{text}\n")) {
                eprintln!("error: cannot write the JSON document: {e}");
            }
        }
        None => println!("{text}"),
    }
}

/// Runs this command again as a child whose standard output goes to
/// standard error, its JSON document coming back through a file: a plugin
/// execution provider is native code that may print to standard output
/// (ADR 0060), and `--json` promises exactly one JSON document there.
fn isolated() -> ExitCode {
    let fail = |code: &str, message: String| {
        eprintln!("error: {message}");
        println!(
            "{}",
            serde_json::json!({
                "schema": "openvision.error",
                "schema_version": SCHEMA_VERSION,
                "error": { "code": code, "message": message },
            })
        );
        ExitCode::from(2)
    };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let document =
        std::env::temp_dir().join(format!("ov-json-{}-{stamp}.json", std::process::id()));
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => return fail("isolation-failed", format!("cannot find this program: {e}")),
    };
    let status = std::process::Command::new(exe)
        .args(std::env::args_os().skip(1))
        .env(JSON_TO, &document)
        .stdout(std::process::Stdio::from(std::io::stderr()))
        .status();
    let status = match status {
        Ok(status) => status,
        Err(e) => return fail("isolation-failed", format!("cannot run the command: {e}")),
    };
    let text = std::fs::read_to_string(&document);
    let _ = std::fs::remove_file(&document);
    match text {
        Ok(text) => print!("{text}"),
        Err(_) => {
            return fail(
                "isolation-failed",
                format!("the command ended ({status}) without its JSON document"),
            );
        }
    }
    ExitCode::from(status.code().map_or(2, |c| u8::try_from(c).unwrap_or(2)))
}

/// Reads a workflow file, telling an unreadable file from an invalid one.
fn load(path: &Path) -> Result<Workflow, Failure> {
    let text = read(path)?;
    Workflow::from_json(&text).map_err(|error| {
        Failure::new(
            "invalid-workflow-file",
            format!("{}: {error}", path.display()),
        )
    })
}

fn read(path: &Path) -> Result<String, Failure> {
    std::fs::read_to_string(path).map_err(|error| {
        Failure::new(
            "unreadable-file",
            format!("cannot read {}: {error}", path.display()),
        )
    })
}

/// Builds the registry of statically linked extensions. This composition is
/// the only place that names concrete extensions.
fn build_registry(installed: &Installed) -> Result<Registry, Failure> {
    let mut registry = Registry::with_core()?;
    registry.load(&ov_std::StdExtension)?;
    registry.load(&ov_ext_example::ExampleExtension)?;
    registry.load(&ov_ext_example::ExampleSpatialExtension)?;
    registry.load(&ov_calib::CalibrationExtension)?;
    registry.load(&ov_opencv::OpenCvExtension)?;
    registry.load(&ov_codes::CodesExtension)?;
    registry.load(&ov_learn::LearnExtension)?;
    registry.load(&ov_ai::AiExtension)?;
    registry.load(&ov_ext_example::ExampleCalibrationExtension)?;
    registry.load(&ov_onnx::OnnxExtension)?;
    registry.load(&ov_data::DataExtension)?;
    registry.load(&ov_eval::EvalExtension)?;
    registry.load(&ov_optimize::OptimizeExtension)?;
    registry.load(&ov_train::TrainExtension)?;
    registry.load(&ov_ext_example::ExampleDataExtension)?;
    installed.load(&mut registry)?;
    Ok(registry)
}

fn dispatch(command: Command) -> Result<ExitCode, Failure> {
    // Looking for training workers reads their manifests and starts none.
    let installed = match &command {
        Command::Train { .. } => Installed::find(),
        _ => Installed::default(),
    };
    let registry = build_registry(&installed)?;
    match command {
        Command::Nodes { json } => nodes(&registry, json),
        Command::Types { json } => types(&registry, json),
        Command::Backends {
            json,
            check: Some(model),
            device,
            backend,
        } => check_model(&registry, &model, &backend, &device, json),
        Command::Backends { json, .. } => backends(&registry, json),
        Command::Tensor {
            file,
            index,
            offset,
            limit,
            json,
        } => tensor_window(&registry, &file, &index, offset, limit, json),
        Command::Tool { id, args } => tool(&registry, &id, &args),
        Command::Functions { json } => functions(&registry, json),
        Command::Calibration { action } => calibration::calibration(registry, action),
        Command::Data { action } => data::data(registry, action),
        Command::Eval { action } => data::eval(registry, action),
        Command::Optimize { action } => optimize::optimize(registry, action),
        Command::Train { action } => train::train(registry, installed, action),
        Command::Record { action } => {
            workbench::carry_out(registry, action.request()?, action.json())
        }
        Command::Experiment { action } => {
            workbench::carry_out(registry, action.request()?, action.json())
        }
        Command::Preview(args) => workbench::carry_out(registry, args.request()?, args.json),
        Command::Compare {
            before,
            after,
            results,
            values,
            json,
        } => workbench::compare(registry, &before, &after, results.then_some(&values), json),
        Command::Reuse {
            workflow,
            values,
            json,
        } => workbench::reuse(registry, &workflow, &values, json),
        Command::Dependencies {
            workflow,
            node,
            function,
            json,
        } => workbench::dependencies(registry, &workflow, &node, function.as_deref(), json),
        Command::Project { action } => {
            workbench::carry_out(registry, action.request(), action.json())
        }
        Command::Tasks { action } => {
            workbench::carry_out(registry, action.request(), action.json())
        }
        Command::Workbench { action } => workbench::workbench(registry, &action),
        Command::Git { action } => workbench::carry_out(registry, action.request()?, action.json()),
        Command::Learn { words, copy, json } => workbench::learn(registry, &words, copy, json),
        Command::Inspect {
            workflow,
            json,
            compact,
            max_nodes,
        } => inspect(&registry, &workflow, json, compact, max_nodes),
        Command::Patch {
            workflow,
            patch,
            dry_run,
            expect_hash,
            output,
            json,
        } => patch_file(
            registry,
            &workflow,
            &patch,
            dry_run,
            expect_hash,
            output.as_deref(),
            json,
        ),
        Command::Validate { workflow, json } => validate(&registry, &workflow, json),
        Command::Migrate { workflow, write } => migrate(&workflow, write),
        Command::Run {
            workflow,
            run,
            events,
            save,
            json,
        } => run_once(&registry, &workflow, &run, events, &save, json),
        Command::Test { suite, json } => test(&registry, &suite, json),
        Command::Dataset {
            dataset,
            import,
            name,
            json,
        } => dataset_file(&dataset, &import, name.as_deref(), json),
        Command::Batch {
            workflow,
            dataset,
            input,
            verdict,
            outcome,
            samples,
            max_duration_ms,
            inputs,
            variables,
            json,
        } => batch(
            registry,
            &workflow,
            &dataset,
            BatchArgs {
                input,
                verdict,
                outcome,
                samples,
                max_duration_ms,
                inputs,
                variables,
            },
            json,
        ),
        Command::Plan(args) => performance::plan(&registry, &args),
        Command::Profile(args) => performance::profile(&registry, &args),
        Command::Bench(args) => performance::bench(&registry, &args),
        Command::BenchCompare(args) => performance::compare(&args),
        Command::Pattern {
            action:
                PatternAction::Save {
                    workflow,
                    output,
                    to,
                    overwrite,
                    run,
                    json,
                },
        } => pattern_save(&registry, &workflow, &output, &to, overwrite, &run, json),
        Command::Resource { action } => match action {
            ResourceAction::Export {
                workflow,
                output,
                to,
                overwrite,
                run,
                json,
            } => {
                let info =
                    export_output(&registry, &workflow, &output, &to, overwrite, &run, None)?;
                if json {
                    print_json("openvision.resource-export", &info)?;
                } else {
                    describe_resource("saved", &info);
                }
                Ok(ExitCode::SUCCESS)
            }
            ResourceAction::Inspect { file, json } => {
                let info = ov_engine::inspect_resource(&registry, &file)
                    .map_err(|e| Failure::new(e.code, e.message))?;
                if json {
                    print_json("openvision.resource-inspect", &info)?;
                } else {
                    describe_resource("checked", &info);
                }
                Ok(ExitCode::SUCCESS)
            }
            ResourceAction::Create {
                source,
                to,
                options,
                options_file,
                dry_run,
                format,
                preset,
                overwrite,
                json,
            } => {
                let text = match (options, options_file) {
                    (Some(t), _) => t,
                    (None, Some(file)) => std::fs::read_to_string(&file).map_err(|e| {
                        Failure::new(
                            "options-unreadable",
                            format!("cannot read `{}`: {e}", file.display()),
                        )
                    })?,
                    (None, None) => "{}".into(),
                };
                let mut options: serde_json::Value = serde_json::from_str(&text).map_err(|e| {
                    Failure::new(
                        "invalid-resource-options",
                        format!("the options are not JSON: {e}"),
                    )
                })?;
                if let Some(id) = preset {
                    let definition = match &format {
                        Some(f) => ov_engine::format_by_id(&registry, f),
                        None => ov_engine::format_for_path(&registry, &to),
                    }
                    .map_err(|e| Failure::new(e.code, e.message))?;
                    let presets = definition
                        .format
                        .source
                        .as_ref()
                        .map(|s| s.presets.clone())
                        .unwrap_or_default();
                    let chosen = presets.iter().find(|p| p.id == id).ok_or_else(|| {
                        let ids: Vec<&str> = presets.iter().map(|p| p.id.as_str()).collect();
                        Failure::new(
                            "unknown-preset",
                            format!(
                                "{} has no preset `{id}` (presets: {})",
                                definition.format.format,
                                ids.join(", ")
                            ),
                        )
                    })?;
                    let mut merged = chosen.options.clone();
                    if let (Some(m), Some(o)) = (merged.as_object_mut(), options.as_object()) {
                        for (k, v) in o {
                            m.insert(k.clone(), v.clone());
                        }
                    }
                    options = merged;
                }
                if dry_run {
                    let format = match format {
                        Some(f) => f,
                        None => ov_engine::format_for_path(&registry, &to)
                            .map_err(|e| Failure::new(e.code, e.message))?
                            .format
                            .format
                            .clone(),
                    };
                    let summary =
                        ov_engine::preview_resource(&registry, &format, &source, &options)
                            .map_err(|e| Failure::new(e.code, e.message))?;
                    if json {
                        print_json(
                            "openvision.resource-preview",
                            &serde_json::json!({ "format": format, "summary": summary }),
                        )?;
                    } else {
                        eprintln!("would create {format} from {}", source.display());
                        describe_summary(&summary);
                    }
                    return Ok(ExitCode::SUCCESS);
                }
                let overwrite = if overwrite {
                    ov_engine::Overwrite::Replace
                } else {
                    ov_engine::Overwrite::Refuse
                };
                let info = ov_engine::create_resource(&registry, &source, &options, &to, overwrite)
                    .map_err(|e| Failure::new(e.code, e.message))?;
                if json {
                    print_json("openvision.resource-create", &info)?;
                } else {
                    describe_resource("created", &info);
                }
                Ok(ExitCode::SUCCESS)
            }
            ResourceAction::Starter {
                resource,
                to,
                overwrite,
                json,
            } => {
                let overwrite = if overwrite {
                    ov_engine::Overwrite::Replace
                } else {
                    ov_engine::Overwrite::Refuse
                };
                let written = ov_engine::create_starter(&registry, &resource, &to, overwrite)
                    .map_err(|e| Failure::new(e.code, e.message))?;
                if json {
                    print_json(
                        "openvision.resource-starter",
                        &serde_json::json!({ "workflow": written }),
                    )?;
                } else {
                    eprintln!("wrote {}", written.display());
                }
                Ok(ExitCode::SUCCESS)
            }
            ResourceAction::Formats { json } => {
                let formats: Vec<_> = registry
                    .resource_formats()
                    .map(|f| serde_json::json!({ "type": f.ty, "format": f.format }))
                    .collect();
                if json {
                    print_json(
                        "openvision.resource-formats",
                        &serde_json::json!({ "formats": formats }),
                    )?;
                } else {
                    for f in registry.resource_formats() {
                        eprintln!(
                            "{}  {} v{}  *{}",
                            f.ty, f.format.format, f.format.version, f.format.suffix
                        );
                    }
                }
                Ok(ExitCode::SUCCESS)
            }
        },
    }
}

fn tensor_window(
    registry: &Registry,
    file: &Path,
    index: &[usize],
    offset: usize,
    limit: usize,
    json: bool,
) -> Result<ExitCode, Failure> {
    let tensor = if file.extension().is_some_and(|e| e == "npy") {
        let bytes = std::fs::read(file)
            .map_err(|e| Failure::new("file-unreadable", format!("{}: {e}", file.display())))?;
        ov_core::Tensor::from_npy(&bytes).map_err(|e| Failure::new(e.code(), e.to_string()))?
    } else {
        let (value, _) = ov_engine::import_resource(registry, file)
            .map_err(|e| Failure::new(e.code, e.message))?;
        match value {
            ov_core::Value::Tensor(t) => t,
            other => {
                return Err(Failure::new(
                    "not-a-tensor",
                    format!(
                        "{} holds a {}, not a tensor",
                        file.display(),
                        other.value_type()
                    ),
                ));
            }
        }
    };
    let window = tensor
        .window(index, offset, limit)
        .map_err(|e| Failure::new(e.code(), e.to_string()))?;
    if json {
        print_json("openvision.tensor-window", &window)?;
    } else {
        let s = &window.statistics;
        let num = |v: Option<f64>| v.map_or("-".to_string(), |v| format!("{v}"));
        eprintln!("{}", tensor);
        eprintln!(
            "selection {:?} of shape {:?}: {} elements, min {} max {} mean {} std {} nan {} inf {}",
            window.index,
            window.shape,
            window.total,
            num(s.min),
            num(s.max),
            num(s.mean),
            num(s.std_dev),
            s.nan,
            s.infinite
        );
        eprintln!(
            "elements {}..{}{}: {:?}",
            window.offset,
            window.offset + window.values.len() as u64,
            if window.truncated { " (truncated)" } else { "" },
            window.values
        );
    }
    Ok(ExitCode::SUCCESS)
}

#[derive(Serialize)]
struct PatternSaved {
    name: String,
    checksum: String,
    files: Vec<PathBuf>,
}

/// Runs a workflow once and saves its published output `output` with the
/// output type's resource format (ADR 0042). A run that fails or leaves the
/// output invalid has nothing to save (exit 2).
fn export_output(
    registry: &Registry,
    workflow: &Path,
    output: &str,
    to: &Path,
    overwrite: bool,
    args: &RunArgs,
    expect: Option<&str>,
) -> Result<ov_engine::ResourceInfo, Failure> {
    let (mut executor, inputs, options) = prepare(registry, workflow, args)?;
    let report = executor.run(&inputs, &options);
    let Some((_, published)) = report.outputs.iter().find(|(id, _)| id.as_str() == output) else {
        return Err(Failure::new(
            "unknown-output",
            format!("the workflow publishes no output `{output}`"),
        ));
    };
    let value = match (&published.validity, &published.value) {
        (Validity::Valid, Some(value)) => value,
        (Validity::Invalid { reason }, _) => {
            return Err(Failure::new(
                "output-invalid",
                format!("the output `{output}` is invalid, so there is nothing to save: {reason}"),
            ));
        }
        (Validity::Valid, None) => {
            return Err(Failure::new(
                "output-invalid",
                format!("the output `{output}` has no value"),
            ));
        }
    };
    if let Some(expected) = expect {
        let ty = value.value_type();
        if ty.id().map(|id| id.as_str()) != Some(expected) {
            return Err(Failure::new(
                "type-mismatch",
                format!("the output `{output}` is a `{ty}`, not a `{expected}`"),
            ));
        }
    }
    let policy = if overwrite {
        ov_engine::Overwrite::Replace
    } else {
        ov_engine::Overwrite::Refuse
    };
    ov_engine::export_resource(registry, value, to, policy)
        .map_err(|e| Failure::new(e.code, e.message))
}

fn describe_resource(what: &str, info: &ov_engine::ResourceInfo) {
    for file in &info.files {
        eprintln!("  {}", file.display());
    }
    eprintln!(
        "{what} {} v{} ({}), {} bytes{}{}",
        info.format.format,
        info.version,
        info.ty,
        info.bytes,
        info.summary
            .name
            .as_deref()
            .map(|n| format!(", name {n}"))
            .unwrap_or_default(),
        info.summary
            .checksum
            .as_deref()
            .map(|c| format!(", checksum {c}"))
            .unwrap_or_default(),
    );
    describe_summary(&info.summary);
}

fn describe_summary(summary: &ov_core::ResourceSummary) {
    for (k, v) in &summary.details {
        eprintln!("  {k}: {v}");
    }
    for table in &summary.tables {
        eprintln!("  {} ({} rows)", table.title, table.total_rows);
        eprintln!("    {}", table.columns.join(" | "));
        for row in &table.rows {
            eprintln!("    {}", row.join(" | "));
        }
    }
}

/// `ov pattern save`: `ov resource export` for a pattern model, with the
/// pattern's own JSON report. A value of another type is `type-mismatch`.
fn pattern_save(
    registry: &Registry,
    workflow: &Path,
    output: &str,
    to: &Path,
    overwrite: bool,
    args: &RunArgs,
    json: bool,
) -> Result<ExitCode, Failure> {
    let info = export_output(
        registry,
        workflow,
        output,
        to,
        overwrite,
        args,
        Some("std.pattern_model"),
    )?;
    let saved = PatternSaved {
        name: info.summary.name.clone().unwrap_or_default(),
        checksum: info.summary.checksum.clone().unwrap_or_default(),
        files: info.files.clone(),
    };
    if json {
        print_json("openvision.pattern-save", &saved)?;
    } else {
        for file in &saved.files {
            eprintln!("wrote {}", file.display());
        }
        eprintln!(
            "pattern `{}` saved, checksum {}",
            saved.name, saved.checksum
        );
    }
    Ok(ExitCode::SUCCESS)
}

struct BatchArgs {
    input: String,
    verdict: Option<String>,
    outcome: Option<String>,
    samples: Vec<String>,
    max_duration_ms: Option<u64>,
    inputs: Vec<String>,
    variables: Vec<String>,
}

fn dataset_failure(error: ov_session::DatasetError) -> Failure {
    Failure::new(error.code(), error.to_string())
}

fn dataset_file(
    path: &Path,
    import: &[PathBuf],
    name: Option<&str>,
    json: bool,
) -> Result<ExitCode, Failure> {
    use ov_session::Dataset;
    let folder = ov_session::dataset_folder(path);
    let mut dataset = if path.exists() {
        Dataset::load(path).map_err(dataset_failure)?
    } else {
        let stem = path
            .file_name()
            .map(|n| {
                n.to_string_lossy()
                    .trim_end_matches(ov_session::DATASET_SUFFIX)
                    .to_owned()
            })
            .unwrap_or_default();
        Dataset::new(name.unwrap_or(&stem))
    };
    let mut added = Vec::new();
    for source in import {
        added.extend(
            dataset
                .import_folder(&folder, source)
                .map_err(dataset_failure)?,
        );
    }
    dataset.save(path).map_err(dataset_failure)?;
    let check = dataset.check_files(&folder);
    eprintln!(
        "{}: {} samples ({} added, {} missing, {} changed)",
        path.display(),
        dataset.samples.len(),
        added.len(),
        check.missing.len(),
        check.changed.len()
    );
    if json {
        print_json(
            "openvision.dataset-summary",
            &serde_json::json!({
                "dataset": dataset.name,
                "samples": dataset.samples.len(),
                "added": added,
                "files": check,
            }),
        )?;
    }
    Ok(ExitCode::SUCCESS)
}

/// `ID=VALUE` of a command-line argument.
fn split_assignment(argument: &str) -> Result<(&str, &str), Failure> {
    argument.split_once('=').ok_or_else(|| {
        Failure::new(
            "invalid-argument",
            format!("`{argument}` must have the form ID=VALUE"),
        )
    })
}

fn batch(
    registry: Registry,
    workflow: &Path,
    dataset_path: &Path,
    args: BatchArgs,
    json: bool,
) -> Result<ExitCode, Failure> {
    use ov_session::{BatchRequest, Dataset, Outcome, SampleId, Session};
    let interface = |id: &str| {
        InterfaceId::new(id).map_err(|e| Failure::new("invalid-argument", e.to_string()))
    };
    let dataset = Dataset::load(dataset_path).map_err(dataset_failure)?;
    let mut session = Session::new(Arc::new(registry));
    session
        .open(workflow)
        .map_err(|e| Failure::new("invalid-workflow-file", e.to_string()))?;
    // ID=VALUE as for `ov run`: a string input takes the text, anything
    // else is JSON or a bare word; the session decodes it by type.
    let literal = |text: &str, string: bool| {
        if string {
            Literal::String(text.to_owned())
        } else {
            serde_json::from_str::<Literal>(text)
                .unwrap_or_else(|_| Literal::String(text.to_owned()))
        }
    };
    let mut inputs = BTreeMap::new();
    for argument in &args.inputs {
        let (id, text) = split_assignment(argument)?;
        let id = interface(id)?;
        let string = session
            .workflow()
            .inputs
            .get(&id)
            .is_some_and(|d| d.ty.is(&core_types::STRING));
        inputs.insert(id, literal(text, string));
    }
    let mut variables = BTreeMap::new();
    for argument in &args.variables {
        let (id, text) = split_assignment(argument)?;
        let id =
            VariableId::new(id).map_err(|e| Failure::new("invalid-argument", e.to_string()))?;
        let string = session
            .workflow()
            .variables
            .get(&id)
            .is_some_and(|d| d.ty.is(&core_types::STRING));
        variables.insert(id, literal(text, string));
    }
    let request = BatchRequest {
        input: interface(&args.input)?,
        verdict: args.verdict.as_deref().map(interface).transpose()?,
        outcome: args.outcome.as_deref().map(interface).transpose()?,
        samples: args.samples.into_iter().map(SampleId).collect(),
        inputs,
        variables,
    };
    let budget = Budget {
        max_duration: args.max_duration_ms.map(Duration::from_millis),
        ..Budget::default()
    };
    let job = session
        .begin_batch(
            &dataset,
            &ov_session::dataset_folder(dataset_path),
            &request,
            budget,
        )
        .map_err(|e| {
            let view = ov_session::session::ErrorView::from(&e);
            Failure::new(
                match view.kind.as_str() {
                    "dataset" => "dataset",
                    "run_input" => "run-input",
                    "invalid_workflow" => "invalid-workflow",
                    _ => "batch-refused",
                },
                e.to_string(),
            )
        })?;
    let report = job.execute(&ov_core::CancellationToken::new(), |result| {
        let outcome = match result.outcome {
            Outcome::Accepted => "accepted",
            Outcome::Rejected => "rejected",
            Outcome::Classified => result.classification.as_deref().unwrap_or("classified"),
            Outcome::Invalid => "INVALID",
            Outcome::Cancelled => "cancelled",
        };
        let reason = result
            .reason
            .as_deref()
            .map(|r| format!(" ({r})"))
            .unwrap_or_default();
        let disagrees = if result.agrees == Some(false) {
            " DISAGREES with expected"
        } else {
            ""
        };
        eprintln!("{:<10} {}{disagrees}{reason}", outcome, result.name);
    });
    let counts = &report.counts;
    if report.outcome.is_some() {
        let per: Vec<String> = report
            .outcomes
            .iter()
            .map(|o| {
                format!(
                    "{} {}",
                    counts.by_outcome.get(&o.id).copied().unwrap_or(0),
                    o.id
                )
            })
            .collect();
        eprintln!(
            "{}; {} invalid, {} cancelled",
            per.join(", "),
            counts.invalid,
            counts.cancelled
        );
    } else {
        eprintln!(
            "{} accepted, {} rejected, {} invalid, {} cancelled",
            counts.accepted, counts.rejected, counts.invalid, counts.cancelled
        );
    }
    // Against the expected good/defective labels: every result kept apart,
    // then what accepted or rejected (an outcome by its acceptance).
    for (class, found) in &report.by_expected {
        let cells: Vec<String> = found.iter().map(|(f, n)| format!("{n} {f}")).collect();
        eprintln!("expected {class}: {}", cells.join(", "));
    }
    if !report.by_expected.is_empty() {
        let a = &report.agreement;
        eprintln!(
            "good accepted {}, good rejected {}, defective accepted {}, defective rejected {}",
            a.good_accepted, a.good_rejected, a.defective_accepted, a.defective_rejected
        );
    }
    let all_good = counts.invalid == 0
        && counts.cancelled == 0
        && report.results.iter().all(|r| r.agrees != Some(false));
    if json {
        emit_json(&serde_json::to_string_pretty(&report)?);
    }
    Ok(if all_good {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

/// Prints the one JSON document of a command, with its schema.
fn print_json<T: Serialize>(schema: &str, value: &T) -> Result<(), Failure> {
    let mut document = serde_json::to_value(value)?;
    if let Some(fields) = document.as_object_mut() {
        fields.insert("schema".to_owned(), schema.into());
        fields.insert("schema_version".to_owned(), SCHEMA_VERSION.into());
    }
    emit_json(&serde_json::to_string_pretty(&document)?);
    Ok(())
}

#[derive(Serialize)]
struct FunctionEntry<'a> {
    #[serde(flatten)]
    definition: &'a ov_core::FunctionDefinition,
    signature: String,
    extension: &'a ov_core::ExtensionId,
}

fn function_entries(registry: &Registry) -> Vec<FunctionEntry<'_>> {
    registry
        .functions()
        .map(|function| FunctionEntry {
            definition: &function.definition,
            signature: function.definition.signature(),
            extension: &function.extension,
        })
        .collect()
}

fn tool(registry: &Registry, id: &str, args: &str) -> Result<ExitCode, Failure> {
    let text = match args.strip_prefix('@') {
        Some(path) => std::fs::read_to_string(path)
            .map_err(|e| Failure::new("arguments-unreadable", format!("`{path}`: {e}")))?,
        None => args.to_string(),
    };
    let arguments: serde_json::Value = serde_json::from_str(&text).map_err(|e| {
        Failure::new(
            "invalid-arguments",
            format!("the arguments are not JSON: {e}"),
        )
    })?;
    let result = registry
        .call_agent_tool(id, &arguments)
        .ok_or_else(|| {
            Failure::new(
                "unknown-tool",
                format!("no agent tool `{id}` is registered"),
            )
        })?
        .map_err(|message| Failure::new("tool-failed", message))?;
    #[derive(Serialize)]
    struct Output<'a> {
        tool: &'a str,
        result: serde_json::Value,
    }
    print_json("openvision.tool-result", &Output { tool: id, result })?;
    Ok(ExitCode::SUCCESS)
}

fn check_model(
    registry: &Registry,
    model: &std::path::Path,
    backend: &str,
    device: &str,
    json: bool,
) -> Result<ExitCode, Failure> {
    let answer = ov_ai::check::check_model(model, backend, device, &registry.inference_backends())
        .map_err(|e| Failure::new(e.code, e.message))?;
    let compatible = answer["compatible"] == true;
    if json {
        print_json("openvision.model-check", &answer)?;
    } else if compatible {
        println!(
            "{} runs on {} ({}) with {} {}",
            model.display(),
            answer["device"].as_str().unwrap_or_default(),
            answer["provider"].as_str().unwrap_or("no provider named"),
            answer["backend"].as_str().unwrap_or_default(),
            answer["backend_version"].as_str().unwrap_or_default(),
        );
    } else {
        println!(
            "{} does not run on {device}: {} ({})",
            model.display(),
            answer["message"].as_str().unwrap_or_default(),
            answer["code"].as_str().unwrap_or_default(),
        );
    }
    Ok(if compatible {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

fn backends(registry: &Registry, json: bool) -> Result<ExitCode, Failure> {
    let reports = registry.inference_backends().reports();
    if json {
        #[derive(Serialize)]
        struct Output {
            backends: Vec<ov_core::BackendReport>,
        }
        print_json("openvision.backends", &Output { backends: reports })?;
        return Ok(ExitCode::SUCCESS);
    }
    if reports.is_empty() {
        println!("No inference backend is registered.");
    }
    for r in reports {
        let d = &r.description;
        let state = match &r.availability {
            ov_core::Availability::Available { detail } => format!("available ({detail})"),
            ov_core::Availability::Unavailable { reason } => format!("unavailable: {reason}"),
        };
        println!("{} {} — {} [{state}]", d.id, d.version, d.name);
        for f in &d.formats {
            println!("    format {} ({})", f.format, f.suffixes.join(", "));
        }
        for device in &r.devices {
            println!(
                "    device {} — {}{}",
                device.id,
                device.name,
                if device.available {
                    String::new()
                } else {
                    format!(" (unavailable: {})", device.detail)
                }
            );
        }
        for l in &d.limitations {
            println!("    limitation: {l}");
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn types(registry: &Registry, json: bool) -> Result<ExitCode, Failure> {
    if json {
        #[derive(Serialize)]
        struct Output<'a> {
            types: Vec<&'a ov_core::TypeDefinition>,
        }
        print_json(
            "openvision.types",
            &Output {
                types: registry.types().collect(),
            },
        )?;
    } else {
        for ty in registry.types() {
            println!("{} — {}", ty.id, ty.display_name);
            if !ty.description.is_empty() {
                println!("    {}", ty.description);
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn functions(registry: &Registry, json: bool) -> Result<ExitCode, Failure> {
    if json {
        #[derive(Serialize)]
        struct Output<'a> {
            functions: Vec<FunctionEntry<'a>>,
            expression_language: ov_engine::ExpressionLanguage,
        }
        print_json(
            "openvision.functions",
            &Output {
                functions: function_entries(registry),
                expression_language: ov_engine::expression_language(),
            },
        )?;
    } else {
        for function in registry.functions() {
            println!(
                "{} — {} [{}]",
                function.definition.signature(),
                function.definition.description,
                function.extension
            );
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn inspect(
    registry: &Registry,
    path: &Path,
    json: bool,
    compact: bool,
    max_nodes: Option<usize>,
) -> Result<ExitCode, Failure> {
    let workflow = load(path)?;
    if compact {
        print!("{}", ov_engine::compact(&workflow));
        return Ok(ExitCode::SUCCESS);
    }
    let inspection = ov_engine::inspect(&workflow, registry, max_nodes)?;
    if json {
        emit_json(&serde_json::to_string_pretty(&inspection)?);
        return Ok(ExitCode::SUCCESS);
    }
    println!("{} ({})", inspection.name, path.display());
    println!("content hash: {}", inspection.content_hash);
    println!(
        "{} nodes, {} subgraphs, {} bindings ({} expressions)",
        inspection.counts.nodes,
        inspection.counts.subgraphs,
        inspection.counts.bindings,
        inspection.counts.expressions
    );
    match &inspection.order {
        Some(order) => {
            let order: Vec<&str> = order.iter().map(|id| id.as_str()).collect();
            println!("valid — execution order: {}", order.join(" → "));
        }
        None => println!("invalid"),
    }
    for diagnostic in &inspection.diagnostics {
        println!("{}", describe_diagnostic(&workflow, diagnostic));
    }
    println!();
    print!("{}", ov_engine::compact(&workflow));
    Ok(ExitCode::SUCCESS)
}

/// Replaces `target` with `text` without ever leaving half a file: the
/// text goes to a new file next to it, which then takes its place.
fn write_replacing(target: &Path, text: &str) -> Result<(), Failure> {
    let failed = |error: std::io::Error| {
        Failure::new(
            "unwritable-file",
            format!("cannot write {}: {error}", target.display()),
        )
    };
    ov_engine::write_replacing(target, text).map_err(failed)
}

#[allow(clippy::too_many_arguments)]
fn patch_file(
    registry: Registry,
    path: &Path,
    patch_path: &Path,
    dry_run: bool,
    expect_hash: Option<String>,
    output: Option<&Path>,
    json: bool,
) -> Result<ExitCode, Failure> {
    use ov_session::{PATCH_RESULT_SCHEMA, Patch, Session};

    let read_before = read(path)?;
    let mut session = Session::new(std::sync::Arc::new(registry));
    session.open(path).map_err(|error| {
        Failure::new(
            "invalid-workflow-file",
            format!("{}: {error}", path.display()),
        )
    })?;
    let patch_text = read(patch_path)?;

    // From here on the command can be carried out; a refusal is its answer.
    let refused = |error: &ov_session::PatchError| -> Result<ExitCode, Failure> {
        eprintln!("refused: {error}");
        if json {
            print_json(
                PATCH_RESULT_SCHEMA,
                &serde_json::json!({
                    "applied": false,
                    "written": false,
                    "dry_run": dry_run,
                    "file": path,
                    "error": error.view(),
                }),
            )?;
        }
        Ok(ExitCode::from(1))
    };
    let mut patch = match Patch::from_json(&patch_text) {
        Ok(patch) => patch,
        Err(error) => return refused(&error),
    };
    if expect_hash.is_some() {
        patch.expected_content_hash = expect_hash;
    }
    let outcome = if dry_run {
        session.check_patch(&patch)
    } else {
        session.apply_patch(&patch)
    };
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(error) => return refused(&error),
    };

    let target = output.unwrap_or(path);
    let mut written = false;
    if outcome.applied {
        // Nothing may have happened to the file while the patch was
        // worked out.
        if read(path)? != read_before {
            let message = format!(
                "{} changed while the patch was applied; nothing was written",
                path.display()
            );
            eprintln!("refused: {message}");
            if json {
                print_json(
                    PATCH_RESULT_SCHEMA,
                    &serde_json::json!({
                        "applied": false,
                        "written": false,
                        "dry_run": false,
                        "file": path,
                        "error": { "code": "file-changed", "message": message,
                                   "operation": null, "reason": null, "diagnostics": [] },
                    }),
                )?;
            }
            return Ok(ExitCode::from(1));
        }
        write_replacing(target, &session.workflow_to_save().to_json()?)?;
        written = true;
    }

    if json {
        let mut document = serde_json::to_value(&outcome)?;
        if let Some(fields) = document.as_object_mut() {
            fields.insert("file".to_owned(), serde_json::json!(target));
            fields.insert("written".to_owned(), written.into());
        }
        emit_json(&serde_json::to_string_pretty(&document)?);
        return Ok(ExitCode::SUCCESS);
    }
    println!(
        "{}",
        match (dry_run, outcome.changed) {
            (true, true) => "the patch can be applied (dry run: nothing written)".to_owned(),
            (true, false) => "the patch changes nothing".to_owned(),
            (false, true) => format!("applied; wrote {}", target.display()),
            (false, false) => "the patch changes nothing; nothing written".to_owned(),
        }
    );
    for (name, id) in &outcome.resolved {
        println!("  {name} = {id}");
    }
    let changes = &outcome.changes;
    for (label, nodes) in [
        ("added", &changes.nodes_added),
        ("removed", &changes.nodes_removed),
        ("changed", &changes.nodes_changed),
        ("affected", &changes.affected),
    ] {
        if !nodes.is_empty() {
            println!("{label}: {}", nodes.join(", "));
        }
    }
    for diagnostic in &outcome.diagnostics {
        println!("{}", describe_diagnostic(session.workflow(), diagnostic));
    }
    println!(
        "{} — content hash {}",
        if outcome.executable {
            "valid"
        } else {
            "a draft: it has errors and cannot run"
        },
        outcome.content_hash
    );
    Ok(ExitCode::SUCCESS)
}

fn nodes(registry: &Registry, json: bool) -> Result<ExitCode, Failure> {
    if json {
        #[derive(Serialize)]
        struct NodeEntry<'a> {
            #[serde(flatten)]
            definition: &'a ov_core::NodeDefinition,
            extension: &'a ov_core::ExtensionId,
        }
        #[derive(Serialize)]
        struct Catalog<'a> {
            extensions: Vec<&'a ov_core::ExtensionManifest>,
            types: Vec<&'a ov_core::TypeDefinition>,
            nodes: Vec<NodeEntry<'a>>,
            functions: Vec<FunctionEntry<'a>>,
            expression_language: ov_engine::ExpressionLanguage,
            operations: Vec<ov_engine::OperationDescription>,
            agent_tools: Vec<ov_core::AgentToolDescription>,
            capabilities: Vec<CapabilityEntry<'a>>,
            backends: Vec<ov_core::BackendReport>,
            data: Vec<ov_core::data::DataContributionDescription>,
        }
        #[derive(Serialize)]
        struct CapabilityEntry<'a> {
            #[serde(flatten)]
            capability: &'a ov_core::ExtensionCapability,
            extension: &'a ov_core::ExtensionId,
        }
        print_json(
            "openvision.catalog",
            &Catalog {
                extensions: registry.extensions().collect(),
                types: registry.types().collect(),
                nodes: registry
                    .nodes()
                    .map(|node| NodeEntry {
                        definition: &node.definition,
                        extension: &node.extension,
                    })
                    .collect(),
                functions: function_entries(registry),
                expression_language: ov_engine::expression_language(),
                operations: ov_engine::operations(),
                agent_tools: registry.agent_tools().collect(),
                capabilities: registry
                    .declared_capabilities()
                    .map(|(extension, capability)| CapabilityEntry {
                        capability,
                        extension,
                    })
                    .collect(),
                backends: registry.inference_backends().reports(),
                data: registry.data().describe(),
            },
        )?;
        return Ok(ExitCode::SUCCESS);
    }
    println!("Extensions:");
    for extension in registry.extensions() {
        println!(
            "  {} {} — {}",
            extension.id, extension.version, extension.name
        );
    }
    println!("Capabilities:");
    for (extension, capability) in registry.declared_capabilities() {
        println!(
            "  {} [{extension}] — {}: {} ({} node types)",
            capability.id,
            if capability.available {
                "available"
            } else {
                "unavailable"
            },
            capability.detail,
            capability.node_types.len()
        );
    }
    println!("Types:");
    for ty in registry.types() {
        println!("  {} — {}", ty.id, ty.display_name);
    }
    println!("Nodes:");
    for node in registry.nodes() {
        let definition = &node.definition;
        let ports = |items: Vec<String>| items.join(", ");
        println!(
            "  {} v{} — {} [{}]",
            definition.id, definition.version, definition.display_name, node.extension
        );
        println!(
            "      in:  {}",
            ports(
                definition
                    .inputs
                    .iter()
                    .map(|p| format!("{}: {}", p.id, p.ty))
                    .collect()
            )
        );
        println!(
            "      out: {}",
            ports(
                definition
                    .outputs
                    .iter()
                    .map(|p| format!("{}: {}", p.id, p.ty))
                    .collect()
            )
        );
    }
    println!("Functions (for expressions):");
    for function in registry.functions() {
        println!(
            "  {} — {} [{}]",
            function.definition.signature(),
            function.definition.description,
            function.extension
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn validate(registry: &Registry, path: &Path, json: bool) -> Result<ExitCode, Failure> {
    let workflow = load(path)?;
    let result = compile(&workflow, registry);
    if json {
        #[derive(Serialize)]
        struct Output<'a> {
            valid: bool,
            content_hash: String,
            diagnostics: &'a [Diagnostic],
        }
        print_json(
            "openvision.validation",
            &Output {
                valid: result.plan.is_some(),
                content_hash: ov_engine::content_hash(&workflow)?,
                diagnostics: &result.diagnostics,
            },
        )?;
    } else {
        for diagnostic in &result.diagnostics {
            println!("{}", describe_diagnostic(&workflow, diagnostic));
        }
        match &result.plan {
            Some(plan) => {
                let order: Vec<&str> = plan.order().map(|id| id.as_str()).collect();
                println!("valid — execution order: {}", order.join(" → "));
            }
            None => println!("invalid"),
        }
    }
    Ok(if result.plan.is_some() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(2)
    })
}

/// Reports the format version of a workflow file and optionally rewrites it
/// in the current one. The original is never destroyed: it is copied to a
/// backup first, and an existing backup is never overwritten.
fn migrate(path: &Path, write: bool) -> Result<ExitCode, Failure> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| Failure(format!("cannot read {}: {error}", path.display())))?;
    let (mut workflow, migration) = Workflow::from_json_migrating(&text)?;
    let Some(migration) = migration else {
        println!(
            "{} is in the current format (version {}); nothing to do",
            path.display(),
            workflow.written_version()
        );
        return Ok(ExitCode::SUCCESS);
    };
    if !write {
        println!(
            "{} is in format version {} and can be upgraded to version {}; run again with --write",
            path.display(),
            migration.from,
            workflow.written_version()
        );
        return Ok(ExitCode::SUCCESS);
    }
    let backup = ov_engine::backup_path(path, migration.from);
    if backup.exists() {
        return Err(Failure(format!(
            "the backup {} already exists; move it away first",
            backup.display()
        )));
    }
    std::fs::copy(path, &backup)
        .map_err(|error| Failure(format!("cannot write {}: {error}", backup.display())))?;
    workflow.requires =
        ov_engine::requirements::requirements(&workflow, &build_registry(&Installed::default())?);
    workflow.save(path)?;
    println!(
        "upgraded {} from format version {} to {}; original kept as {}",
        path.display(),
        migration.from,
        workflow.written_version(),
        backup.display()
    );
    Ok(ExitCode::SUCCESS)
}

/// Loads and compiles a workflow and prepares everything needed to run it.
fn prepare(
    registry: &Registry,
    path: &Path,
    args: &RunArgs,
) -> Result<(Executor, BTreeMap<InterfaceId, Value>, RunOptions), Failure> {
    let mut workflow = Workflow::load(path)?;
    if let Some(id) = &args.subgraph {
        let id = SubgraphId::new(id.as_str())?;
        workflow = workflow
            .standalone(&id)
            .ok_or_else(|| Failure(format!("the workflow has no subgraph `{id}`")))?;
    }
    let result = compile(&workflow, registry);
    for diagnostic in &result.diagnostics {
        eprintln!("{}", describe_diagnostic(&workflow, diagnostic));
    }
    let Some(plan) = result.plan else {
        return Err(Failure(format!("workflow `{}` is invalid", path.display())));
    };

    let mut inputs = BTreeMap::new();
    for argument in &args.inputs {
        let Some((id, text)) = argument.split_once('=') else {
            return Err(Failure(format!(
                "input `{argument}` must have the form ID=VALUE"
            )));
        };
        let id = InterfaceId::new(id)?;
        let Some(decl) = workflow.inputs.get(&id) else {
            return Err(Failure(format!("the workflow declares no input `{id}`")));
        };
        let value = parse_input(registry, &decl.ty, text)
            .map_err(|message| Failure(format!("input `{id}`: {message}")))?;
        inputs.insert(id, value);
    }
    let mut variables = BTreeMap::new();
    for argument in &args.variables {
        let Some((id, text)) = argument.split_once('=') else {
            return Err(Failure(format!(
                "variable `{argument}` must have the form ID=VALUE"
            )));
        };
        let id = VariableId::new(id)?;
        let Some(decl) = workflow.variables.get(&id) else {
            return Err(Failure(format!("the workflow declares no variable `{id}`")));
        };
        if decl.scope != VariableScope::Configuration {
            return Err(Failure(format!(
                "variable `{id}` is not a configuration variable and cannot be set for a run"
            )));
        }
        let value = parse_input(registry, &decl.ty, text)
            .map_err(|message| Failure(format!("variable `{id}`: {message}")))?;
        variables.insert(id, value);
    }

    let base_dir = match &args.base_dir {
        Some(dir) => dir.clone(),
        None => path.parent().unwrap_or(Path::new("")).to_path_buf(),
    };
    let options = RunOptions {
        base_dir,
        variables,
        budget: Budget {
            max_operations: args.max_operations,
            max_duration: args.max_duration_ms.map(Duration::from_millis),
            max_loop_iterations: args.max_loop_iterations,
            max_collection_size: args.max_collection_size,
            ..Budget::default()
        },
        trace: {
            let defaults = ov_engine::TraceOptions::default();
            ov_engine::TraceOptions {
                level: match args.trace {
                    TraceArg::Minimal => ov_engine::TraceLevel::Minimal,
                    TraceArg::Normal => ov_engine::TraceLevel::Normal,
                    TraceArg::Debug => ov_engine::TraceLevel::Debug,
                },
                max_entries: args.max_trace_entries.unwrap_or(defaults.max_entries),
                ..defaults
            }
        },
        diagnostics: args.diagnostics.level(),
        threads: args.threads,
        ..RunOptions::default()
    };
    // The process does nothing but this: what nodes split up by themselves
    // keeps to the number as well.
    ov_core::threads::set_capacity(args.threads);
    Ok((Executor::new(plan)?, inputs, options))
}

/// Decodes a command-line value against the declared type of an input.
///
/// A string input takes the text as it is. Everything else is read as JSON
/// (`3`, `true`, `[1.5, 2]`, `{"nominal": 10}`); text that is not JSON is
/// tried as a bare word, so an enum variant needs no quotes.
fn parse_input(registry: &Registry, ty: &Type, text: &str) -> Result<Value, String> {
    if ty.is(&core_types::STRING) {
        return Ok(Value::from(text));
    }
    let literal =
        serde_json::from_str::<Literal>(text).unwrap_or_else(|_| Literal::String(text.to_owned()));
    registry
        .value_from_literal(&literal, ty)
        .map_err(|e| format!("`{text}` is not a valid `{ty}`: {e}"))
}

fn millis(nanoseconds: f64) -> String {
    format!("{:.4} ms", nanoseconds / 1e6)
}

fn print_report(report: &ExecutionReport) {
    println!("status: {:?}", report.status);
    for diagnostic in &report.diagnostics {
        println!("  {diagnostic}");
    }
    println!("outputs:");
    for (id, published) in &report.outputs {
        let unit = published
            .unit
            .as_ref()
            .map(|unit| format!(" {unit}"))
            .unwrap_or_default();
        match (&published.validity, &published.value) {
            (Validity::Valid, Some(value)) => println!("  {id} = {value}{unit}"),
            (Validity::Invalid { reason }, _) => println!("  {id} = <invalid: {reason}>"),
            (Validity::Valid, None) => println!("  {id} = <missing>"),
        }
    }
    if report.trace_level == ov_engine::TraceLevel::Minimal {
        // Only what failed is in the report; a breakdown would be wrong.
        if !report.nodes.is_empty() {
            println!("failed:");
            print_nodes(&report.nodes, 1);
        }
        println!("total: {}", millis(report.total_duration.as_nanos() as f64));
        return;
    }
    println!("nodes:");
    print_nodes(&report.nodes, 1);
    if report.trace_truncated {
        println!("  (the trace was cut: some subgraph runs are only counted)");
    }
    println!(
        "total: {} (nodes {}, engine overhead {})",
        millis(report.total_duration.as_nanos() as f64),
        millis(report.node_duration().as_nanos() as f64),
        millis(
            report
                .total_duration
                .saturating_sub(report.node_duration())
                .as_nanos() as f64
        ),
    );
}

/// One line per node; the subgraph runs of a structured operation follow
/// it, indented.
fn print_nodes(nodes: &[NodeReport], depth: usize) {
    let indent = "  ".repeat(depth);
    for node in nodes {
        let status = match node.status {
            NodeStatus::Ok => "ok",
            NodeStatus::Failed => "FAILED",
            NodeStatus::Skipped => "skipped",
        };
        let duration = if node.nested.is_empty() && node.nested_omitted == 0 {
            millis(node.duration.as_nanos() as f64)
        } else {
            format!(
                "{} (own {})",
                millis(node.duration.as_nanos() as f64),
                millis(node.exclusive_duration.as_nanos() as f64)
            )
        };
        print!(
            "{indent}{:<16} {:<28} {:<8} {:>12}",
            node.node.as_str(),
            node.node_type.as_str(),
            status,
            duration
        );
        match &node.error {
            Some(error) => {
                let code = error
                    .code
                    .as_deref()
                    .map(|code| format!(" [{code}]"))
                    .unwrap_or_default();
                if error.path.is_empty() {
                    println!("  {error}{code}");
                } else {
                    println!("  {error}{code} (in {})", error.path_text());
                }
            }
            None => println!(),
        }
        for run in &node.nested {
            let label = match &run.label {
                Some(label) => format!("{label}: "),
                None => String::new(),
            };
            match run.iteration {
                Some(iteration) => println!("{indent}  [{label}{} #{iteration}]", run.subgraph),
                None => println!("{indent}  [{label}{}]", run.subgraph),
            }
            print_nodes(&run.nodes, depth + 2);
        }
        if node.nested_omitted > 0 {
            println!(
                "{indent}  … {} more subgraph runs completed and are not listed",
                node.nested_omitted
            );
        }
    }
}

/// A run as a flat list of events.
#[derive(Serialize)]
struct Trace {
    status: RunStatus,
    total_duration_ns: u64,
    trace_level: ov_engine::TraceLevel,
    trace_truncated: bool,
    events: Vec<ov_engine::TraceEvent>,
}

fn run_once(
    registry: &Registry,
    path: &Path,
    args: &RunArgs,
    events: bool,
    save: &[String],
    json: bool,
) -> Result<ExitCode, Failure> {
    let save = save
        .iter()
        .map(|s| split_assignment(s))
        .collect::<Result<Vec<_>, _>>()?;
    let (mut executor, inputs, mut options) = prepare(registry, path, args)?;
    // The journal of the example extension: an in-memory resource, so that
    // a workflow with an effect can be run and its effect seen.
    let journal = ov_ext_example::Journal::new();
    options.resources.insert(std::sync::Arc::clone(&journal));
    let report = executor.run(&inputs, &options);
    for (id, file) in save {
        match report.outputs.iter().find(|(o, _)| o.as_str() == id) {
            Some((_, o)) => match &o.value {
                Some(ov_core::Value::Image(image)) => {
                    ov_calib_studio::save_png(image, Path::new(file))
                        .map_err(|e| Failure::new(e.code, e.message))?;
                }
                Some(_) => {
                    return Err(Failure::new(
                        "not-an-image",
                        format!("the output `{id}` is not an image"),
                    ));
                }
                // The run failed, and the report says why.
                None => {}
            },
            None => {
                return Err(Failure::new(
                    "unknown-output",
                    format!("the workflow has no output `{id}`"),
                ));
            }
        }
    }
    if events {
        let trace = Trace {
            status: report.status,
            total_duration_ns: u64::try_from(report.total_duration.as_nanos()).unwrap_or(u64::MAX),
            trace_level: report.trace_level,
            trace_truncated: report.trace_truncated,
            events: ov_engine::trace_events(&report),
        };
        if json {
            print_json("openvision.trace", &trace)?;
        } else {
            println!("status: {:?}", report.status);
            for event in &trace.events {
                println!(
                    "{:>5} {:<6} {:<10} {:>12} {:>12}  {}",
                    event.id,
                    event.parent.map(|p| p.to_string()).unwrap_or_default(),
                    event.status,
                    millis(event.inclusive_ns as f64),
                    millis(event.exclusive_ns as f64),
                    event.path
                );
            }
        }
    } else if json {
        print_json("openvision.run", &report)?;
    } else {
        print_report(&report);
        let entries = journal.entries();
        if !entries.is_empty() {
            println!("journal:");
            for entry in entries {
                println!("  {entry}");
            }
        }
    }
    Ok(if report.status == RunStatus::Completed {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

fn test(registry: &Registry, suite: &Path, json: bool) -> Result<ExitCode, Failure> {
    let report = match run_suite(suite, registry) {
        Ok(report) => report,
        Err(ov_engine::TestError::Compile { path, diagnostics }) => {
            for diagnostic in &diagnostics {
                eprintln!("{diagnostic}");
            }
            return Err(Failure(format!("workflow `{}` is invalid", path.display())));
        }
        Err(error) => return Err(error.into()),
    };
    if json {
        print_json("openvision.test-report", &report)?;
    } else {
        for case in &report.cases {
            println!(
                "{} {}",
                if case.passed { "PASS" } else { "FAIL" },
                case.name
            );
            for failure in &case.failures {
                println!("     {failure}");
            }
        }
        let passed = report.cases.iter().filter(|case| case.passed).count();
        println!("{passed} of {} cases passed", report.cases.len());
    }
    Ok(if report.passed() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory as _;

    /// An argument that is there twice, or a default that cannot be read,
    /// shows only when the command is used; here for all of them.
    #[test]
    fn every_command_can_be_parsed() {
        super::Cli::command().debug_assert();
    }
}
