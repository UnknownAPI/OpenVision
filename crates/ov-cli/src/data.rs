//! `ov data` and `ov eval`: datasets and studies without a screen. Every
//! command is one request to `ov_eval::service`, the table of operations
//! MCP and the desktop use as well; nothing is computed here. What has no
//! command of its own is asked with `ov data do`.

use std::io::{IsTerminal, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use clap::Subcommand;
use ov_core::data::DataError;
use ov_core::{CancellationToken, Registry};
use ov_data::{Author, RunHost, Watch};
use ov_eval::service::{Desk, OPERATIONS, Request};
use serde_json::{Map, Value, json};

use super::{Failure, print_json, read, split_assignment};

/// Who does it, and how the answer is given.
#[derive(clap::Args)]
pub struct Common {
    /// The name recorded with a change [default: $OV_AUTHOR, or `ov`].
    #[arg(long, value_name = "NAME")]
    by: Option<String>,
    /// Records the change as made by a program, which may propose but not
    /// confirm, unlock or delete.
    #[arg(long)]
    agent: bool,
    #[arg(long)]
    pub(super) json: bool,
}

impl Common {
    pub(super) fn author(&self) -> Author {
        let name = (self.by.clone())
            .or_else(|| std::env::var("OV_AUTHOR").ok())
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| "ov".into());
        Author {
            name,
            agent: self.agent,
        }
    }
}

/// What workflows run with.
pub(super) fn run_host() -> RunHost {
    RunHost {
        resources: ov_core::Resources::new().with(ov_ext_example::Journal::new()),
        ..RunHost::default()
    }
}

#[derive(clap::Args)]
pub struct Which {
    /// Only these samples: a condition as JSON or `@file.json`
    /// (`{"is":"partition","partition":"test"}`).
    #[arg(long = "where", value_name = "CONDITION")]
    condition: Option<String>,
    /// Read this frozen version instead of the draft.
    #[arg(long, value_name = "VERSION")]
    version: Option<String>,
}

#[derive(clap::Args)]
pub struct NearArgs {
    /// Only exactly the same images, not nearly the same ones.
    #[arg(long)]
    exact: bool,
}

#[derive(Subcommand)]
pub enum DataAction {
    /// The datasets in a folder and its subfolders.
    List {
        #[arg(default_value = ".")]
        folder: PathBuf,
        /// How many folders deep to look.
        #[arg(long, default_value_t = 4)]
        depth: u32,
        #[command(flatten)]
        common: Common,
    },
    /// Make a dataset in an empty or new folder.
    Create {
        dataset: PathBuf,
        #[arg(long)]
        name: Option<String>,
        #[arg(long, default_value = "")]
        description: String,
        #[arg(long, default_value = "")]
        license: String,
        #[command(flatten)]
        common: Common,
    },
    /// Classes, fields, partitions, versions and the state of the draft.
    Info {
        dataset: PathBuf,
        #[arg(long)]
        version: Option<String>,
        #[command(flatten)]
        common: Common,
    },
    /// Add samples and annotations: a folder of images, or a dataset in
    /// another format (`ov data contributions` lists them).
    Import {
        dataset: PathBuf,
        source: PathBuf,
        /// `openvision.format.coco` and so on [default: found out].
        #[arg(long)]
        format: Option<String>,
        /// A parameter of the format. Repeatable.
        #[arg(long = "set", short = 's', value_name = "ID=VALUE")]
        settings: Vec<String>,
        /// Put new samples into this partition.
        #[arg(long)]
        partition: Option<String>,
        /// Tag new samples. Repeatable.
        #[arg(long = "tag")]
        tags: Vec<String>,
        /// Leave the images where they are and remember their checksums.
        #[arg(long)]
        link: bool,
        /// Everything else an import can be told, as JSON or `@file.json`.
        #[arg(long)]
        options: Option<String>,
        /// Only say what it would bring.
        #[arg(long)]
        dry_run: bool,
        #[command(flatten)]
        common: Common,
    },
    /// Find samples.
    Query {
        dataset: PathBuf,
        #[command(flatten)]
        which: Which,
        /// Sort by a value, descending with a leading `-`. Repeatable.
        #[arg(long, value_name = "KEY", allow_hyphen_values = true)]
        sort: Vec<String>,
        #[arg(long)]
        group_by: Option<String>,
        #[arg(long, default_value_t = 20)]
        limit: u32,
        #[arg(long, default_value_t = 0)]
        offset: u64,
        #[command(flatten)]
        common: Common,
    },
    /// One sample with its annotations, or its history.
    Show {
        dataset: PathBuf,
        sample: String,
        #[arg(long)]
        version: Option<String>,
        #[arg(long)]
        history: bool,
        #[command(flatten)]
        common: Common,
    },
    /// Change the draft: edits as JSON or `@file.json`, applied as one
    /// (`{"edit":"label","samples":["s000001"],"class":"good","present":true}`).
    Edit {
        dataset: PathBuf,
        #[arg(required = true)]
        edits: Vec<String>,
        /// Refuse unless the draft is at this revision.
        #[arg(long)]
        revision: Option<u64>,
        #[command(flatten)]
        common: Common,
    },
    /// Check samples and annotations. Exit 1 if there are errors.
    Check {
        dataset: PathBuf,
        #[command(flatten)]
        which: Which,
        #[command(flatten)]
        common: Common,
    },
    /// Make the draft a version that never changes again.
    Freeze {
        dataset: PathBuf,
        #[arg(long, short)]
        message: String,
        /// Freeze although the checks find errors.
        #[arg(long)]
        allow_errors: bool,
        /// Copy linked images into the dataset first.
        #[arg(long)]
        manage_images: bool,
        #[command(flatten)]
        common: Common,
    },
    /// What changed between two versions, or up to the draft.
    Diff {
        dataset: PathBuf,
        from: String,
        to: Option<String>,
        #[command(flatten)]
        common: Common,
    },
    /// Compare every file with its checksum. Exit 1 if one differs.
    Verify {
        dataset: PathBuf,
        #[arg(long)]
        version: Option<String>,
        #[command(flatten)]
        common: Common,
    },
    /// Divide samples into partitions, keeping groups together.
    Split {
        dataset: PathBuf,
        /// `training=0.7 validation=0.1 test=0.2`
        #[arg(required = true, value_name = "PARTITION=SHARE")]
        shares: Vec<String>,
        /// Keep the proportions of this value. Repeatable.
        #[arg(long = "stratify", value_name = "KEY")]
        stratify: Vec<String>,
        #[arg(long, default_value_t = 0)]
        seed: u64,
        /// Divide samples again that are in a partition already.
        #[arg(long)]
        reassign: bool,
        #[arg(long = "where", value_name = "CONDITION")]
        condition: Option<String>,
        #[arg(long)]
        dry_run: bool,
        #[command(flatten)]
        common: Common,
    },
    /// Samples with the same or nearly the same image. Removes nothing.
    Duplicates {
        dataset: PathBuf,
        #[command(flatten)]
        which: Which,
        #[command(flatten)]
        near: NearArgs,
        #[command(flatten)]
        common: Common,
    },
    /// What one partition may know of another. Exit 1 if something was
    /// found; finding nothing proves nothing.
    Leakage {
        dataset: PathBuf,
        #[arg(long)]
        version: Option<String>,
        #[command(flatten)]
        near: NearArgs,
        /// A value no two partitions may share (`camera`). Repeatable.
        #[arg(long, value_name = "KEY")]
        apart: Vec<String>,
        #[command(flatten)]
        common: Common,
    },
    /// Distributions, and what is missing.
    Quality {
        dataset: PathBuf,
        #[command(flatten)]
        which: Which,
        /// Compare the groups of this value (`partition`, `label`).
        #[arg(long)]
        by: Option<String>,
        /// Only these values. Repeatable.
        #[arg(long = "variable", value_name = "KEY")]
        variables: Vec<String>,
        #[arg(long)]
        json: bool,
    },
    /// What goes together with a label and could be mistaken for it.
    Bias {
        dataset: PathBuf,
        #[arg(default_value = "label")]
        target: String,
        #[command(flatten)]
        which: Which,
        #[command(flatten)]
        common: Common,
    },
    /// Run a workflow on samples and store what it finds as proposals.
    Propose {
        dataset: PathBuf,
        workflow: PathBuf,
        /// What becomes of an output, as JSON or `@file.json`:
        /// `{"output":"blobs","becomes":{"as":"annotations","class":"dirt"}}`.
        /// Repeatable.
        #[arg(long = "rule", required = true)]
        rules: Vec<String>,
        /// The workflow's inputs and variables, as JSON or `@file.json`.
        #[arg(long)]
        setup: Option<String>,
        #[arg(long = "where", value_name = "CONDITION")]
        condition: Option<String>,
        /// Only count, store nothing.
        #[arg(long)]
        dry_run: bool,
        #[command(flatten)]
        common: Common,
    },
    /// Write samples in another format, with a list of what it loses.
    Export {
        dataset: PathBuf,
        #[arg(long)]
        format: String,
        #[arg(long)]
        to: PathBuf,
        #[command(flatten)]
        which: Which,
        /// A parameter of the format. Repeatable.
        #[arg(long = "set", short = 's', value_name = "ID=VALUE")]
        settings: Vec<String>,
        /// Everything else an export can be told, as JSON or `@file.json`.
        #[arg(long)]
        options: Option<String>,
        #[command(flatten)]
        common: Common,
    },
    /// Formats, rules, analyzers, metrics, transformations and reports.
    Contributions {
        #[arg(long)]
        json: bool,
    },
    /// Every operation `do` knows, with an example.
    Operations {
        #[arg(long)]
        json: bool,
    },
    /// Any operation, as JSON or `@file.json` (`{"op":"undo"}`).
    Do {
        dataset: PathBuf,
        request: String,
        #[arg(long)]
        version: Option<String>,
        #[command(flatten)]
        common: Common,
    },
}

#[derive(Subcommand)]
pub enum EvalAction {
    /// The studies of a dataset.
    List {
        dataset: PathBuf,
        #[command(flatten)]
        common: Common,
    },
    /// Write a study down (its definition as JSON or `@file.json`) and run
    /// it. Exit 1 if a criterion is not met.
    Run {
        dataset: PathBuf,
        /// A definition, or the id of a study to go on with.
        study: String,
        /// Only write it down.
        #[arg(long)]
        prepare: bool,
        #[command(flatten)]
        common: Common,
    },
    /// What was asked and what came out. Exit 1 as for `run`.
    Show {
        dataset: PathBuf,
        study: String,
        #[command(flatten)]
        common: Common,
    },
    /// Samples by what came out: `wrong_label`, `missed`, `false_finding`,
    /// `false_acceptance`, `false_rejection`, `invalid`, or a filter as JSON.
    Results {
        dataset: PathBuf,
        study: String,
        #[arg(long = "filter", value_name = "FILTER")]
        filters: Vec<String>,
        #[arg(long, default_value_t = 0)]
        level: u32,
        #[arg(long, default_value_t = 20)]
        limit: u32,
        #[arg(long, default_value_t = 0)]
        offset: u32,
        #[command(flatten)]
        common: Common,
    },
    /// Two studies on the samples both have.
    Compare {
        dataset: PathBuf,
        first: String,
        second: String,
        #[command(flatten)]
        common: Common,
    },
    /// What every threshold on the score would mean, or with `--class` on
    /// the score of found things.
    Thresholds {
        dataset: PathBuf,
        study: String,
        #[arg(long)]
        class: Option<String>,
        #[arg(long, default_value_t = 0)]
        level: u32,
        #[command(flatten)]
        common: Common,
    },
    /// Analyse a study's measurements, or with `--csv` readings taken
    /// elsewhere (`part,measured` and `operator`, `trial`, `reference`).
    Measure {
        /// The dataset and the study; left out with `--csv`.
        #[arg(required_unless_present = "csv")]
        dataset: Option<PathBuf>,
        #[arg(required_unless_present = "csv")]
        study: Option<String>,
        #[arg(long, value_name = "FILE", conflicts_with_all = ["dataset", "study"])]
        csv: Option<PathBuf>,
        /// The class that is measured [default: the quantity].
        #[arg(long)]
        class: Option<String>,
        #[arg(long)]
        quantity: String,
        /// The unit of the readings of `--csv`.
        #[arg(long, default_value = "mm")]
        unit: String,
        /// What to analyse, as JSON or `@file.json`
        /// (`{"gauge":{"factor":"operator"},"linearity":true}`).
        #[arg(long)]
        analysis: Option<String>,
        #[command(flatten)]
        common: Common,
    },
    /// Write a report: `html`, `markdown`, `csv`, `json` or the id of an
    /// extension's report.
    Report {
        dataset: PathBuf,
        study: String,
        #[arg(long, default_value = "markdown")]
        format: String,
        /// The file; printed when left out.
        #[arg(long)]
        to: Option<PathBuf>,
        #[arg(long)]
        overwrite: bool,
        /// Compare with this study in it. Repeatable.
        #[arg(long = "against", value_name = "STUDY")]
        against: Vec<String>,
        /// A limitation to state. Repeatable.
        #[arg(long = "limitation")]
        limitations: Vec<String>,
        #[arg(long, default_value = "")]
        conclusion: String,
        #[command(flatten)]
        common: Common,
    },
}

/// What is asked, of which dataset and by whom.
struct Asked {
    dataset: PathBuf,
    version: Option<String>,
    request: Value,
    common: Common,
}

pub(super) fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// JSON given on the command line or in a file.
pub(super) fn given(argument: &str) -> Result<Value, Failure> {
    let held;
    let text = match argument.strip_prefix('@') {
        Some(file) => {
            held = read(Path::new(file))?;
            &held
        }
        None => argument,
    };
    serde_json::from_str(text)
        .map_err(|e| Failure::new("invalid-argument", format!("`{argument}`: {e}")))
}

/// `ID=VALUE` pairs; a value that is no JSON is text.
pub(super) fn settings(all: &[String]) -> Result<Value, Failure> {
    let mut out = Map::new();
    for one in all {
        let (id, value) = split_assignment(one)?;
        let value = serde_json::from_str(value).unwrap_or_else(|_| value.into());
        out.insert(id.to_owned(), value);
    }
    Ok(out.into())
}

pub(super) fn query(condition: Option<&str>) -> Result<Value, Failure> {
    Ok(match condition {
        Some(c) => json!({ "condition": given(c)? }),
        None => json!({}),
    })
}

fn near(args: &NearArgs) -> Value {
    if args.exact { Value::Null } else { json!({}) }
}

/// A request from its parts; what is null is left out, and `more` wins.
pub(super) fn request(op: &str, mut fields: Value, more: Option<Value>) -> Value {
    fields["op"] = op.into();
    if let Some(all) = fields.as_object_mut() {
        if let Some(Value::Object(more)) = more {
            all.extend(more);
        }
        all.retain(|_, v| !v.is_null());
    }
    fields
}

impl DataAction {
    pub fn json(&self) -> bool {
        match self {
            Self::Quality { json, .. }
            | Self::Contributions { json }
            | Self::Operations { json } => *json,
            Self::List { common, .. }
            | Self::Create { common, .. }
            | Self::Info { common, .. }
            | Self::Import { common, .. }
            | Self::Query { common, .. }
            | Self::Show { common, .. }
            | Self::Edit { common, .. }
            | Self::Check { common, .. }
            | Self::Freeze { common, .. }
            | Self::Diff { common, .. }
            | Self::Verify { common, .. }
            | Self::Split { common, .. }
            | Self::Duplicates { common, .. }
            | Self::Leakage { common, .. }
            | Self::Bias { common, .. }
            | Self::Propose { common, .. }
            | Self::Export { common, .. }
            | Self::Do { common, .. } => common.json,
        }
    }
}

impl EvalAction {
    pub fn json(&self) -> bool {
        match self {
            Self::List { common, .. }
            | Self::Run { common, .. }
            | Self::Show { common, .. }
            | Self::Results { common, .. }
            | Self::Compare { common, .. }
            | Self::Thresholds { common, .. }
            | Self::Measure { common, .. }
            | Self::Report { common, .. } => common.json,
        }
    }
}

pub fn data(registry: Registry, action: DataAction) -> Result<ExitCode, Failure> {
    let (dataset, version, request, common) = match action {
        DataAction::List {
            folder,
            depth,
            common,
        } => {
            let found = Desk::new(Arc::new(registry), RunHost::default()).find(&folder, depth);
            let answer = json!({ "datasets": found });
            return give("list", &answer, common.json, true);
        }
        DataAction::Operations { json } => {
            return give(
                "operations",
                &json!({ "operations": OPERATIONS }),
                json,
                true,
            );
        }
        DataAction::Contributions { json } => (
            PathBuf::new(),
            None,
            request("contributions", json!({}), None),
            Common {
                by: None,
                agent: false,
                json,
            },
        ),
        DataAction::Create {
            dataset,
            name,
            description,
            license,
            common,
        } => {
            let name = name.unwrap_or_else(|| {
                let folder = ov_data::folder_of(&dataset);
                folder
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
            });
            let fields = json!({"name": name, "description": description, "license": license});
            (dataset, None, request("create", fields, None), common)
        }
        DataAction::Info {
            dataset,
            version,
            common,
        } => (
            dataset,
            version,
            request("overview", json!({}), None),
            common,
        ),
        DataAction::Import {
            dataset,
            source,
            format,
            settings: chosen,
            partition,
            tags,
            link,
            options,
            dry_run,
            common,
        } => {
            let op = if dry_run { "preview_import" } else { "import" };
            let fields = json!({
                "source": text(&source), "format": format, "parameters": settings(&chosen)?,
                "partition": partition, "tags": tags, "link": link,
            });
            let more = options.as_deref().map(given).transpose()?;
            (dataset, None, request(op, fields, more), common)
        }
        DataAction::Query {
            dataset,
            which,
            sort,
            group_by,
            limit,
            offset,
            common,
        } => {
            let sort: Vec<Value> = sort
                .iter()
                .map(|s| match s.strip_prefix('-') {
                    Some(by) => json!({"by": by, "descending": true}),
                    None => json!({ "by": s }),
                })
                .collect();
            let fields = json!({
                "query": query(which.condition.as_deref())?, "sort": sort,
                "group_by": group_by, "limit": limit, "offset": offset,
            });
            (
                dataset,
                which.version,
                request("page", fields, None),
                common,
            )
        }
        DataAction::Show {
            dataset,
            sample,
            version,
            history,
            common,
        } => {
            let op = if history { "history" } else { "sample" };
            (
                dataset,
                version,
                request(op, json!({ "sample": sample }), None),
                common,
            )
        }
        DataAction::Edit {
            dataset,
            edits,
            revision,
            common,
        } => {
            let mut all = edits
                .iter()
                .map(|e| given(e))
                .collect::<Result<Vec<_>, _>>()?;
            let edit = match all.len() {
                1 => all.remove(0),
                n => json!({"edit": "batch", "summary": format!("{n} changes"), "edits": all}),
            };
            let fields = json!({"edit": edit, "expected_revision": revision});
            (dataset, None, request("edit", fields, None), common)
        }
        DataAction::Check {
            dataset,
            which,
            common,
        } => {
            let fields = json!({ "query": query(which.condition.as_deref())? });
            (
                dataset,
                which.version,
                request("check", fields, None),
                common,
            )
        }
        DataAction::Freeze {
            dataset,
            message,
            allow_errors,
            manage_images,
            common,
        } => {
            let fields = json!({
                "message": message, "allow_errors": allow_errors, "manage_images": manage_images,
            });
            (dataset, None, request("freeze", fields, None), common)
        }
        DataAction::Diff {
            dataset,
            from,
            to,
            common,
        } => {
            let fields = json!({"from": from, "to": to});
            (
                dataset,
                None,
                request("compare_versions", fields, None),
                common,
            )
        }
        DataAction::Verify {
            dataset,
            version,
            common,
        } => (dataset, version, request("verify", json!({}), None), common),
        DataAction::Split {
            dataset,
            shares,
            stratify,
            seed,
            reassign,
            condition,
            dry_run,
            common,
        } => {
            let mut parts = Vec::new();
            for share in &shares {
                let (partition, share) = split_assignment(share)?;
                let share: f64 = share.parse().map_err(|_| {
                    Failure::new("invalid-argument", format!("`{share}` is not a number"))
                })?;
                parts.push(json!({"partition": partition, "share": share}));
            }
            let method = if stratify.is_empty() {
                json!({"method": "random", "seed": seed})
            } else {
                json!({"method": "stratified", "seed": seed, "by": stratify})
            };
            let op = if dry_run { "preview_split" } else { "split" };
            let fields = json!({
                "shares": parts, "method": method, "reassign": reassign,
                "query": query(condition.as_deref())?,
            });
            (dataset, None, request(op, fields, None), common)
        }
        DataAction::Duplicates {
            dataset,
            which,
            near: n,
            common,
        } => {
            let fields = json!({"query": query(which.condition.as_deref())?, "near": near(&n)});
            (
                dataset,
                which.version,
                request("duplicates", fields, None),
                common,
            )
        }
        DataAction::Leakage {
            dataset,
            version,
            near: n,
            apart,
            common,
        } => {
            let fields = json!({"near": near(&n), "apart": apart});
            (dataset, version, request("leakage", fields, None), common)
        }
        DataAction::Quality {
            dataset,
            which,
            by,
            variables,
            json,
        } => {
            let fields = json!({
                "query": query(which.condition.as_deref())?, "by": by, "variables": variables,
            });
            let common = Common {
                by: None,
                agent: false,
                json,
            };
            (
                dataset,
                which.version,
                request("quality", fields, None),
                common,
            )
        }
        DataAction::Bias {
            dataset,
            target,
            which,
            common,
        } => {
            let fields = json!({"query": query(which.condition.as_deref())?, "target": target});
            (
                dataset,
                which.version,
                request("associations", fields, None),
                common,
            )
        }
        DataAction::Propose {
            dataset,
            workflow,
            rules,
            setup,
            condition,
            dry_run,
            common,
        } => {
            let rules = rules
                .iter()
                .map(|r| given(r))
                .collect::<Result<Vec<_>, _>>()?;
            let setup = setup.as_deref().map(given).transpose()?;
            let fields = json!({
                "workflow": {"path": text(&workflow), "setup": setup.unwrap_or_else(|| json!({}))},
                "request": {"query": query(condition.as_deref())?, "rules": rules},
                "apply": !dry_run,
            });
            (dataset, None, request("propose", fields, None), common)
        }
        DataAction::Export {
            dataset,
            format,
            to,
            which,
            settings: chosen,
            options,
            common,
        } => {
            let fields = json!({
                "format": format, "target": text(&to), "version": which.version,
                "query": query(which.condition.as_deref())?, "parameters": settings(&chosen)?,
            });
            let more = options.as_deref().map(given).transpose()?;
            (dataset, None, request("export", fields, more), common)
        }
        DataAction::Do {
            dataset,
            request,
            version,
            common,
        } => (dataset, version, given(&request)?, common),
    };
    ask(
        registry,
        Asked {
            dataset,
            version,
            request,
            common,
        },
    )
}

pub fn eval(registry: Registry, action: EvalAction) -> Result<ExitCode, Failure> {
    let (dataset, request, common) = match action {
        EvalAction::List { dataset, common } => {
            (dataset, request("studies", json!({}), None), common)
        }
        EvalAction::Run {
            dataset,
            study,
            prepare,
            common,
        } => {
            let begins = study.trim_start().starts_with(['{', '@']);
            let asked = if begins {
                let fields = json!({"definition": given(&study)?, "run": !prepare});
                request("create_study", fields, None)
            } else {
                request("run_study", json!({ "study": study }), None)
            };
            (dataset, asked, common)
        }
        EvalAction::Show {
            dataset,
            study,
            common,
        } => (
            dataset,
            request("study", json!({ "study": study }), None),
            common,
        ),
        EvalAction::Results {
            dataset,
            study,
            filters,
            level,
            limit,
            offset,
            common,
        } => {
            let filters = filters
                .iter()
                .map(|f| match f.trim_start().starts_with(['{', '@']) {
                    true => given(f),
                    false => Ok(json!({ "is": f })),
                })
                .collect::<Result<Vec<_>, _>>()?;
            let page =
                json!({"level": level, "filters": filters, "limit": limit, "offset": offset});
            let fields = json!({"study": study, "request": page});
            (dataset, request("results", fields, None), common)
        }
        EvalAction::Compare {
            dataset,
            first,
            second,
            common,
        } => {
            let fields = json!({"first": first, "second": second});
            (dataset, request("compare_studies", fields, None), common)
        }
        EvalAction::Thresholds {
            dataset,
            study,
            class,
            level,
            common,
        } => {
            let subject = match class {
                Some(class) => json!({"on": "objects", "class": class}),
                None => json!({"on": "score"}),
            };
            let fields = json!({"study": study, "request": {"subject": subject, "level": level}});
            (dataset, request("thresholds", fields, None), common)
        }
        EvalAction::Measure {
            dataset,
            study,
            csv,
            class,
            quantity,
            unit,
            analysis,
            common,
        } => {
            let analysis = match analysis {
                Some(a) => given(&a)?,
                None => json!({}),
            };
            let asked = match csv {
                Some(file) => {
                    let fields = json!({
                        "csv": read(&file)?, "quantity": quantity, "unit": unit,
                        "analysis": analysis,
                    });
                    request("analyze_measurements", fields, None)
                }
                None => {
                    let class = class.unwrap_or_else(|| quantity.clone());
                    let inner = json!({"class": class, "quantity": quantity, "analysis": analysis});
                    request(
                        "measurements",
                        json!({"study": study, "request": inner}),
                        None,
                    )
                }
            };
            (dataset.unwrap_or_default(), asked, common)
        }
        EvalAction::Report {
            dataset,
            study,
            format,
            to,
            overwrite,
            against,
            limitations,
            conclusion,
            common,
        } => {
            let format = match format.contains('.') {
                true => format,
                false => format!("openvision.report.{format}"),
            };
            let comparisons: Vec<Value> = against
                .iter()
                .map(|other| json!({"first": other, "second": study}))
                .collect();
            let fields = json!({
                "study": study, "format": format, "to": to.as_deref().map(text),
                "overwrite": overwrite, "limitations": limitations, "conclusion": conclusion,
                "comparisons": comparisons,
            });
            (dataset, request("report", fields, None), common)
        }
    };
    let asked = Asked {
        dataset,
        version: None,
        request,
        common,
    };
    ask(registry, asked)
}

fn ask(registry: Registry, asked: Asked) -> Result<ExitCode, Failure> {
    let Asked {
        dataset,
        version,
        request,
        common,
    } = asked;
    let request: Request = serde_json::from_value(request)
        .map_err(|e| Failure::new("invalid-argument", e.to_string()))?;
    let by = common.author();
    let desk = Desk::new(Arc::new(registry), run_host());
    let op = request.name();
    let progress = Progress::new();
    let watch = Watch {
        cancel: &CancellationToken::new(),
        progress: &|done, total| progress.show(done, total),
    };
    let answer = desk.ask(&dataset, version.as_deref(), request, &by, &watch);
    progress.clear();
    let answer = answer.map_err(coded)?;
    if let ("report", false, Some(text)) = (op, common.json, answer["text"].as_str()) {
        print!("{text}");
        return Ok(ExitCode::SUCCESS);
    }
    give(op, &answer, common.json, is_yes(op, &answer))
}

pub(super) fn coded(e: DataError) -> Failure {
    Failure::new(e.code, e.message)
}

/// Whether what was asked came out well (exit code 0 or 1).
fn is_yes(op: &str, answer: &Value) -> bool {
    let none = |key: &str| answer[key].as_u64().unwrap_or(0) == 0;
    match op {
        "check" | "leakage" => none("errors"),
        "verify" => none("problem_count"),
        "propose" | "propagate" | "propose_alike" => {
            let problems = answer["proposal"]["problem_counts"].as_object();
            problems.is_none_or(Map::is_empty)
        }
        "carry" => !answer["carry"]["shape"].is_null(),
        "study" | "create_study" | "run_study" => {
            let gates = answer["summary"]["gates"].as_array();
            gates.is_none_or(|all| all.iter().all(|g| g["verdict"] == "pass"))
        }
        _ => true,
    }
}

fn give(op: &str, answer: &Value, json: bool, yes: bool) -> Result<ExitCode, Failure> {
    give_as("data", op, answer, json, yes)
}

pub(super) fn give_as(
    of: &str,
    op: &str,
    answer: &Value,
    json: bool,
    yes: bool,
) -> Result<ExitCode, Failure> {
    if json {
        // An answer that is no object has no room for the schema.
        let document = match answer {
            Value::Object(_) => answer.clone(),
            other => json!({ "answer": other }),
        };
        print_json(
            &format!("openvision.{of}.{}", op.replace('_', "-")),
            &document,
        )?;
    } else {
        let mut out = String::new();
        outline(answer, 0, &mut out);
        print!("{out}");
    }
    Ok(ExitCode::from(u8::from(!yes)))
}

/// How far a long operation is, on a terminal's standard error.
pub(super) struct Progress {
    shown: std::sync::Mutex<Option<Instant>>,
    terminal: bool,
}

impl Progress {
    pub(super) fn new() -> Self {
        Self {
            shown: std::sync::Mutex::new(None),
            terminal: std::io::stderr().is_terminal(),
        }
    }

    pub(super) fn show(&self, done: u64, total: u64) {
        if !self.terminal {
            return;
        }
        let Ok(mut shown) = self.shown.lock() else {
            return;
        };
        if shown.is_none_or(|at| at.elapsed() > Duration::from_millis(200)) {
            *shown = Some(Instant::now());
            eprint!("\r{done} of {total} ");
            let _ = std::io::stderr().flush();
        }
    }

    pub(super) fn clear(&self) {
        if self.shown.lock().is_ok_and(|s| s.is_some()) {
            eprint!("\r{:40}\r", "");
        }
    }
}

/// Rows of a table and items of a list printed for people; `--json` has all.
const LISTED: usize = 25;
/// Columns wider than this are cut.
const WIDE: usize = 48;

fn flat(value: &Value) -> Option<String> {
    Some(match value {
        Value::Null => "—".into(),
        Value::String(s) => s.replace('\n', " "),
        Value::Number(n) => match n.as_f64() {
            Some(f) if !(n.is_u64() || n.is_i64()) => format!("{}", (f * 1e6).round() / 1e6),
            _ => n.to_string(),
        },
        Value::Bool(b) => (if *b { "yes" } else { "no" }).into(),
        Value::Array(all) => {
            let items: Option<Vec<String>> = all
                .iter()
                .map(|v| {
                    if v.is_array() || v.is_object() {
                        None
                    } else {
                        flat(v)
                    }
                })
                .collect();
            let items = items?;
            match items.len() {
                0 => "none".into(),
                n if n > LISTED => format!("{} … ({n})", items[..LISTED].join(", ")),
                _ => items.join(", "),
            }
        }
        Value::Object(m) if m.is_empty() => "none".into(),
        Value::Object(_) => return None,
    })
}

/// What is not worth a line.
fn blank(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(s) => s.is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::Object(m) => m.is_empty(),
        _ => false,
    }
}

/// The fields of an object, what names it first.
fn ordered(fields: &Map<String, Value>) -> impl Iterator<Item = (&String, &Value)> {
    let first = |key: &str| matches!(key, "id" | "name" | "sample" | "code" | "level");
    let named = fields.iter().filter(move |(k, _)| first(k));
    named.chain(fields.iter().filter(move |(k, _)| !first(k)))
}

/// An answer as indented text, lists of alike things as tables.
fn outline(value: &Value, depth: usize, out: &mut String) {
    let pad = "  ".repeat(depth);
    match value {
        Value::Object(fields) => {
            for (key, value) in ordered(fields).filter(|(_, v)| !blank(v)) {
                let key = key.replace('_', " ");
                match flat(value) {
                    Some(text) => out.push_str(&format!("{pad}{key}: {text}\n")),
                    None => {
                        out.push_str(&format!("{pad}{key}:\n"));
                        outline(value, depth + 1, out);
                    }
                }
            }
        }
        Value::Array(items) => {
            table(items, &pad, depth, out);
            if items.len() > LISTED {
                out.push_str(&format!("{pad}… {} in all\n", items.len()));
            }
        }
        other => out.push_str(&format!("{pad}{}\n", flat(other).unwrap_or_default())),
    }
}

fn table(items: &[Value], pad: &str, depth: usize, out: &mut String) {
    let shown = &items[..items.len().min(LISTED)];
    // Columns: whatever is short in some item.
    let mut columns: Vec<&String> = Vec::new();
    for item in shown.iter().filter_map(Value::as_object) {
        for (key, value) in ordered(item) {
            if !blank(value) && flat(value).is_some() && !columns.contains(&key) {
                columns.push(key);
            }
        }
    }
    if columns.is_empty() {
        for item in shown {
            match flat(item) {
                Some(text) => out.push_str(&format!("{pad}{text}\n")),
                None => outline(item, depth, out),
            }
        }
        return;
    }
    let cell = |item: &Value, key: &str| {
        let text = item.get(key).and_then(flat).unwrap_or_default();
        match text.char_indices().nth(WIDE) {
            Some((end, _)) => format!("{}…", &text[..end]),
            None => text,
        }
    };
    let mut rows = vec![
        columns
            .iter()
            .map(|c| c.replace('_', " "))
            .collect::<Vec<_>>(),
    ];
    rows.extend(
        shown
            .iter()
            .map(|i| columns.iter().map(|c| cell(i, c)).collect()),
    );
    let widths: Vec<usize> = (0..columns.len())
        .map(|c| rows.iter().map(|r| r[c].chars().count()).max().unwrap_or(0))
        .collect();
    for row in rows {
        let cells: Vec<String> = row
            .iter()
            .zip(&widths)
            .map(|(text, width)| format!("{text:width$}"))
            .collect();
        out.push_str(&format!("{pad}{}\n", cells.join("  ").trim_end()));
    }
}
