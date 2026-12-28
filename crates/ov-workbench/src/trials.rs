//! Previews, experiments, comparisons and the files of a project.

use std::collections::BTreeSet;
use std::path::Path;

use ov_core::Value;
use ov_core::data::DataError;
use ov_data::{Result, Watch, error};
use ov_engine::{EffectPolicy, RecordingPolicy, content_hash};
use ov_session::{
    Change, EditCommand, Experiment, ExperimentRun, Impact, Layout, LayoutLoad, Patch,
    PatchOutcome, PreviewRequest, PreviewView, ProjectIndex, Promotion, PromotionError, Reference,
    RunDifference, RunRequest, Session, Side, WorkflowComparison, compare_workflows, impact,
    layout_path,
};
use ov_tasks::TaskFailure;
use serde::Serialize;

use crate::{RunValues, Workbench, evidence, io, refused};

/// Two workflows.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, Serialize)]
pub struct Comparison {
    #[serde(flatten)]
    pub comparison: WorkflowComparison,
    /// Only where things are on the canvas differs.
    pub layout_only: bool,
    pub impact: Impact,
}

/// What an experiment is.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, Serialize)]
pub struct ExperimentView {
    pub name: String,
    /// The workflow it began from.
    pub workflow: Option<String>,
    /// Of that workflow when it began.
    pub base_content_hash: String,
    pub content_hash: String,
    /// What it changed.
    pub changes: Vec<Change>,
    /// What those may reach in the copy.
    pub impact: Impact,
    pub values: RunValues,
    pub runs: Vec<ExperimentRun>,
    /// Why it cannot run as it is, if it cannot.
    #[cfg_attr(feature = "ts", ts(type = "Array<unknown>"))]
    pub diagnostics: Vec<ov_core::Diagnostic>,
}

/// A run of an experiment.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, Serialize)]
pub struct RanExperiment {
    pub run: ExperimentRun,
    /// Where it was recorded, if that was asked for.
    pub recording: Option<String>,
}

/// What could be, or was, taken over.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, Serialize)]
pub struct PromotionView {
    pub workflow: String,
    /// Of the workflow file this was worked out for: what
    /// `experiment_promote` expects.
    pub content_hash: String,
    pub promotion: Promotion,
    /// The chosen changes as a patch (`ov patch`); absent with `problem`.
    pub patch: Option<Patch>,
    /// What the patch does, as far as the structure says.
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub outcome: Option<PatchOutcome>,
    /// Why there is no patch.
    pub problem: Option<TaskFailure>,
    /// The file was written.
    pub applied: bool,
}

/// Who uses a file of a project.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, Serialize)]
pub struct Usage {
    pub used_by: Vec<User>,
    /// Those, and what uses them in turn.
    pub may_concern: Vec<String>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, Serialize)]
pub struct User {
    pub path: String,
    pub reference: Reference,
}

impl ExperimentView {
    pub fn of(experiment: &Experiment) -> Result<Self> {
        let hash = |w| content_hash(w).map_err(|e| DataError::new("internal", e.to_string()));
        let copy = experiment.session();
        Ok(Self {
            name: experiment.name().to_owned(),
            workflow: (experiment.workflow_file()).map(|p| p.to_string_lossy().into_owned()),
            base_content_hash: hash(experiment.base())?,
            content_hash: hash(copy.workflow())?,
            changes: experiment.changes().changes,
            impact: impact(experiment.base(), copy.workflow(), copy.registry()),
            values: RunValues {
                inputs: experiment.inputs().clone(),
                variables: experiment.variables().clone(),
            },
            runs: experiment.runs().to_vec(),
            diagnostics: copy.diagnostics(),
        })
    }
}

/// A run to compare with: nodes with effects are left out, and results are
/// kept for what is run after it.
fn run_without_effects(session: &mut Session, request: RunRequest) -> Result<()> {
    let request = RunRequest {
        reuse: true,
        effects: EffectPolicy::Refuse,
        ..request
    };
    let job = session.begin_run_with(&request).map_err(|e| refused(&e))?;
    session.finish_run(job.execute()).map_err(|e| refused(&e))?;
    Ok(())
}

fn promotion_refused(error: &PromotionError) -> DataError {
    DataError::new(error.code(), error.to_string())
}

impl Workbench {
    pub(crate) fn preview(
        &self,
        workflow: &str,
        mut request: PreviewRequest,
        to: Option<&str>,
    ) -> Result<PreviewView> {
        let mut session = self.open(workflow)?;
        if request.revision != 0 && request.revision != session.revision() {
            return error("stale-revision", "a workflow file is at revision 0");
        }
        request.revision = session.revision();
        let most = (self.budget().max_duration).map(|d| d.as_millis() as u64);
        request.max_ms = match (request.max_ms, most) {
            (Some(asked), Some(most)) => Some(asked.min(most)),
            (asked, most) => asked.or(most),
        };
        if request.compare {
            // A file has no result yet to compare with: what it gives as it
            // is, with the values of the preview.
            let given = RunValues {
                inputs: request.inputs.clone(),
                variables: request.variables.clone(),
            };
            let mut plain = self.values(&given);
            plain.budget.max_duration = request.max_ms.map(std::time::Duration::from_millis);
            run_without_effects(&mut session, plain)?;
        }
        let shown = request.node.clone();
        let view = session.preview(&request).map_err(|e| refused(&e))?;
        if let Some(to) = to {
            let outputs = shown.as_ref().and_then(|node| view.node_outputs.get(node));
            let handle = (outputs.into_iter().flatten())
                .find_map(|output| output.image.as_ref())
                .map(|image| image.handle);
            let Some(handle) = handle else {
                return error("not-an-image", "the node made no image");
            };
            let image = session.image(handle).map_err(|e| refused(&e))?;
            evidence::save_image(&Value::Image(image), to)?;
        }
        Ok(view)
    }

    pub(crate) fn compare_results(
        &self,
        before: &str,
        after: &str,
        values: &RunValues,
    ) -> Result<RunDifference> {
        let (mut first, mut second) = (self.open(before)?, self.open(after)?);
        run_without_effects(&mut first, self.values(values))?;
        run_without_effects(&mut second, self.values(values))?;
        second.difference_from(&first).map_err(|e| refused(&e))
    }

    pub(crate) fn compare_workflows(&self, before: &str, after: &str) -> Result<Comparison> {
        let (a, b) = (self.open(before)?, self.open(after)?);
        // Positions made up for a workflow without a layout are no
        // difference: only two that were laid out are compared.
        let layout = |path: &str| match Layout::load(&layout_path(Path::new(path))) {
            LayoutLoad::Loaded(layout) => Some(layout),
            LayoutLoad::Missing | LayoutLoad::Unusable(_) => None,
        };
        let layouts = layout(before).zip(layout(after));
        let (first, second) = (a.workflow(), b.workflow());
        let layouts = layouts.as_ref().map(|(a, b)| (a, b));
        let comparison = compare_workflows(first, second, layouts, &self.registry);
        Ok(Comparison {
            layout_only: comparison.layout_only(),
            impact: impact(first, second, &self.registry),
            comparison,
        })
    }

    pub(crate) fn experiment(&self, file: &str) -> Result<Experiment> {
        let path = Path::new(file);
        let mut experiment = Experiment::open(path, self.registry()).map_err(io(path))?;
        experiment.limit_runs(self.budget().clone());
        Ok(experiment)
    }

    pub(crate) fn begin(&self, workflow: &str, name: String, to: &str) -> Result<ExperimentView> {
        let path = Path::new(to);
        if path.exists() {
            return error("file-exists", format!("{to} exists already"));
        }
        let experiment = Experiment::begin(&self.open(workflow)?, name);
        experiment.save(path).map_err(io(path))?;
        ExperimentView::of(&experiment)
    }

    pub(crate) fn change(
        &self,
        file: &str,
        changes: Vec<EditCommand>,
        values: Option<RunValues>,
    ) -> Result<ExperimentView> {
        let mut experiment = self.experiment(file)?;
        if !changes.is_empty() {
            (experiment.session_mut().transact(None, changes)).map_err(|e| refused(&e))?;
        }
        if let Some(values) = values {
            experiment.set_values(values.inputs, values.variables);
        }
        experiment
            .save(Path::new(file))
            .map_err(io(Path::new(file)))?;
        ExperimentView::of(&experiment)
    }

    pub(crate) fn run(
        &self,
        file: &str,
        side: Side,
        record: Option<&str>,
        watch: &Watch<'_>,
    ) -> Result<RanExperiment> {
        let mut experiment = self.experiment(file)?;
        let policy = RecordingPolicy::default();
        let (run, recording) =
            (experiment.run(side, policy, watch.cancel.clone())).map_err(|e| refused(&e))?;
        if let Some(to) = record {
            recording.save(Path::new(to)).map_err(io(Path::new(to)))?;
        }
        experiment
            .save(Path::new(file))
            .map_err(io(Path::new(file)))?;
        Ok(RanExperiment {
            run,
            recording: record.map(str::to_owned),
        })
    }

    /// With `apply` (the content hash that was looked at) the workflow file
    /// is written.
    pub(crate) fn promotion(
        &self,
        file: &str,
        chosen: Option<Vec<usize>>,
        apply: Option<&str>,
    ) -> Result<PromotionView> {
        let experiment = self.experiment(file)?;
        let Some(workflow) = experiment.workflow_file() else {
            return error("no-workflow", "the experiment began from no file");
        };
        self.may_open(workflow)?;
        let workflow = workflow.to_string_lossy().into_owned();
        let mut document: Session = self.open(&workflow)?;
        let hash = (content_hash(document.workflow()))
            .map_err(|e| DataError::new("internal", e.to_string()))?;
        if apply.is_some_and(|expected| expected != hash) {
            return error(
                "stale-content",
                format!("the workflow has the content hash {hash} now: look at it again"),
            );
        }
        let promotion = experiment.promotion(&document);
        let chosen: Option<BTreeSet<usize>> = chosen.map(|c| c.into_iter().collect());
        let patch = experiment.patch(&document, &promotion, chosen.as_ref());
        let mut view = PromotionView {
            workflow,
            content_hash: hash.clone(),
            promotion,
            patch: None,
            outcome: None,
            problem: None,
            applied: false,
        };
        let outcome = patch.and_then(|patch| {
            let outcome = if apply.is_some() {
                document.apply_patch(&patch)?
            } else {
                document.check_patch(&patch)?
            };
            Ok((patch, outcome))
        });
        match outcome {
            Ok((mut patch, outcome)) => {
                // For a file there is no revision to compare.
                patch.expected_revision = None;
                patch.expected_content_hash = Some(hash);
                view.patch = Some(patch);
                view.outcome = Some(outcome);
            }
            Err(error) if apply.is_some() => return Err(promotion_refused(&error)),
            Err(error) => view.problem = Some(promotion_refused(&error).into()),
        }
        if apply.is_some() {
            document.save(None).map_err(|e| refused(&e))?;
            view.applied = true;
        }
        Ok(view)
    }

    pub(crate) fn index(&self, folder: &str) -> Result<ProjectIndex> {
        ProjectIndex::open(Path::new(folder), &self.registry).map_err(io(Path::new(folder)))
    }

    pub(crate) fn usage(&self, folder: &str, path: &str) -> Result<Usage> {
        let index = self.index(folder)?;
        let used_by: Vec<User> = (index.used_by(path).into_iter())
            .map(|(path, reference)| User { path, reference })
            .collect();
        if used_by.is_empty() && index.entry(path).is_none() {
            return error("not-found", format!("the project has no file `{path}`"));
        }
        Ok(Usage {
            used_by,
            may_concern: index.may_concern(path),
        })
    }
}

/// An experiment file of a project.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, Serialize)]
pub struct ExperimentEntry {
    /// From the folder, with `/`.
    pub path: String,
    /// The name it has inside.
    pub name: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    /// When it was last written, in seconds since 1970; absent where the
    /// file system does not say.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub modified: Option<u64>,
}

/// The experiments of a project, the oldest first.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, Serialize)]
pub struct ExperimentList {
    pub experiments: Vec<ExperimentEntry>,
    /// Of all of them.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    /// What was deleted just now, from the folder with `/`.
    pub deleted: Vec<String>,
}

impl Workbench {
    pub(crate) fn experiments(&self, folder: &str, deleted: Vec<String>) -> Result<ExperimentList> {
        let index = self.index(folder)?;
        let root = index.root().to_path_buf();
        let mut experiments: Vec<ExperimentEntry> = (index.entries())
            .filter(|entry| entry.format.as_deref() == Some(ov_session::EXPERIMENT_FORMAT))
            .map(|entry| {
                let metadata = std::fs::metadata(root.join(&entry.path)).ok();
                let modified = (metadata.and_then(|m| m.modified().ok()))
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|since| since.as_secs());
                ExperimentEntry {
                    path: entry.path.clone(),
                    name: entry.name.clone(),
                    bytes: entry.bytes,
                    modified,
                }
            })
            .collect();
        experiments.sort_by(|a, b| (a.modified, &a.path).cmp(&(b.modified, &b.path)));
        Ok(ExperimentList {
            bytes: experiments.iter().map(|e| e.bytes).sum(),
            experiments,
            deleted,
        })
    }

    /// Deletes experiment files inside `folder`: each is checked before any
    /// is deleted.
    pub(crate) fn delete_experiments(&self, folder: &str, paths: &[String]) -> Result<Vec<String>> {
        if paths.is_empty() {
            return error("nothing-chosen", "no experiment was named");
        }
        let root = Path::new(folder)
            .canonicalize()
            .map_err(io(Path::new(folder)))?;
        let mut files = Vec::with_capacity(paths.len());
        for path in paths {
            let named = Path::new(path);
            let plain = (named.components()).all(|c| matches!(c, std::path::Component::Normal(_)));
            if !plain || !path.ends_with(".ovexp.json") {
                return error(
                    "not-an-experiment",
                    format!("`{path}` is not an experiment file of the folder"),
                );
            }
            let file = root.join(named);
            let link = std::fs::symlink_metadata(&file).map_err(io(&file))?;
            let whole = file.canonicalize().map_err(io(&file))?;
            if !link.is_file() || !whole.starts_with(&root) {
                return error(
                    "path-outside-folder",
                    format!("`{path}` does not lie inside the folder"),
                );
            }
            let text = std::fs::read(&whole).map_err(io(&whole))?;
            let format = serde_json::from_slice::<serde_json::Value>(&text)
                .ok()
                .and_then(|v| v.get("format").and_then(|f| f.as_str()).map(str::to_owned));
            if format.as_deref() != Some(ov_session::EXPERIMENT_FORMAT) {
                return error("not-an-experiment", format!("`{path}` is no experiment"));
            }
            files.push((path.clone(), whole));
        }
        let mut deleted = Vec::with_capacity(files.len());
        for (path, file) in files {
            std::fs::remove_file(&file).map_err(io(&file))?;
            deleted.push(path);
        }
        Ok(deleted)
    }
}
