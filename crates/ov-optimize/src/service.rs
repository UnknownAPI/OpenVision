//! Everything that can be asked of optimizations, as one table of
//! operations. The command line, MCP and the desktop pass requests on, so
//! each of them can do exactly what the others can.

use std::path::Path;

use ov_core::search::SearchDescription;
use ov_core::{InterfaceId, Literal, NodeId, PortId, SubgraphId, TypeKind, VariableId};
use ov_data::{Author, Dataset, Query, Result, Watch, WorkflowSource, error};
use ov_engine::{Binding, NodeKind, VariableScope};
use ov_eval::service::{Desk, Needs, PathUse, StudyView};
use ov_eval::{Predictions, ResultPage, ResultRequest, StudyComparison, StudySummary};
use ov_session::Patch;
use ov_tasks::{Long, tracked};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::analysis::Analysis;
use crate::definition::{Definition, Place};
use crate::optimization::{
    Optimization, OptimizationStatus, Record, Selection, State, Trial, TrialStatus,
};

/// A line of the list.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, Serialize)]
pub struct OptimizationLine {
    pub id: String,
    pub name: String,
    pub created: String,
    pub status: OptimizationStatus,
    pub strategy: String,
    pub trials: u32,
    pub usable: u32,
}

/// One that cannot be read.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, Serialize)]
pub struct BrokenOptimization {
    pub id: String,
    pub code: String,
    pub message: String,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, Serialize)]
pub struct OptimizationList {
    pub optimizations: Vec<OptimizationLine>,
    pub broken: Vec<BrokenOptimization>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, Serialize)]
pub struct OptimizationView {
    pub record: Record,
    pub state: State,
    pub status: OptimizationStatus,
    /// Trials that are over, and how many the budget has.
    pub done: u32,
    pub of: u32,
}

/// A part of the trials.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, Serialize)]
pub struct TrialPage {
    pub total: u32,
    pub trials: Vec<Trial>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, Serialize)]
pub struct TrialView {
    pub trial: Trial,
    /// The numbers of its evaluation; `None` until it is complete.
    pub summary: Option<StudySummary>,
}

/// A decision with the change of the workflow it is. Whoever may change the
/// workflow applies it like any patch.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, Serialize)]
pub struct Chosen {
    pub selection: Selection,
    /// The workflow file it is for, as seen from the dataset.
    pub workflow: String,
    pub patch: Patch,
}

/// A setting of a workflow that could be varied.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, Serialize)]
pub struct Adjustable {
    pub at: Place,
    pub name: String,
    pub description: String,
    /// The type, as it is written in a workflow.
    pub ty: String,
    pub value: Option<Literal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub minimum: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub maximum: Option<f64>,
    /// The values it can have, when they are few.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub choices: Vec<String>,
}

/// The most trials of one page.
pub const MOST_PER_PAGE: u32 = 500;

fn page() -> u32 {
    100
}

ov_eval::operations! {
    in "optimization/";
    strategies Strategies {} -> Vec<SearchDescription>, r#"{"op": "strategies"}"#,
        "The searches there are, extensions' included, with their parameters and limits.";
    adjustable Adjustable { path: String } -> Vec<Adjustable>,
        r#"{"op": "adjustable", "path": "inspect.ovwf.json"}"#,
        "The inputs, variables and constants of a workflow that could be varied.";
    optimizations Optimizations {} -> OptimizationList, r#"{"op": "optimizations"}"#,
        "The optimizations of the dataset.";
    optimization Optimization { optimization: String } -> OptimizationView,
        r#"{"op": "optimization", "optimization": "o0001"}"#,
        "What was asked, with what, how far it is, and what was decided.";
    create Create {
        definition: Box<Definition>,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        run: bool,
    } -> OptimizationView,
        r#"{"op": "create", "definition": {"name": "Fewer missed scratches", "evaluation": {"name": "trial", "version": "v0001", "query": {"condition": {"is": "partition", "partition": "val"}}, "predictions": {"from": "workflow", "path": "find.ovwf.json", "outputs": [{"output": "blobs", "becomes": {"as": "annotations", "class": "scratch"}}]}}, "parameters": [{"id": "level", "at": {"is": "input", "input": "level"}, "values": {"are": "number", "minimum": 20, "maximum": 220}}], "objectives": [{"metric": "objects.average_precision"}], "budget": {"trials": 30}}}"#,
        "Writes an optimization down: what may vary, what is to become better, the limits and the budget. Refused for samples of a locked partition.";
    run Run { optimization: String } -> OptimizationView,
        r#"{"op": "run", "optimization": "o0001"}"#,
        "Searches until the budget is used, or goes on with a search that was stopped. The workflow file stays as it is.";
    stop Stop { optimization: String } -> OptimizationView,
        r#"{"op": "stop", "optimization": "o0001"}"#,
        "Asks whoever runs it to stop. It is over when the status says so.";
    extend Extend {
        optimization: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
        trials: u32,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<f64>", optional))]
        seconds: f64,
    } -> OptimizationView,
        r#"{"op": "extend", "optimization": "o0001", "trials": 20}"#,
        "Gives a search more trials or time, which is written down.";
    trials Trials {
        optimization: String,
        /// Only trials of these statuses; all when empty.
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<TrialStatus>>", optional))]
        statuses: Vec<TrialStatus>,
        /// Only those that meet every requirement.
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        usable: bool,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
        offset: u32,
        #[serde(default = "page")]
        #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
        limit: u32,
    } -> TrialPage,
        r#"{"op": "trials", "optimization": "o0001", "usable": true, "limit": 20}"#,
        "The trials in their order, failed ones included, with settings, results and reasons.";
    trial Trial { optimization: String, trial: u32 } -> TrialView,
        r#"{"op": "trial", "optimization": "o0001", "trial": 3}"#,
        "One trial with every metric of its evaluation.";
    trial_results TrialResults {
        optimization: String,
        trial: u32,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<ResultRequest>", optional))]
        request: ResultRequest,
    } -> ResultPage,
        r#"{"op": "trial_results", "optimization": "o0001", "trial": 3, "request": {"filters": [{"is": "wrong_label"}]}}"#,
        "Samples of a trial by what came out: wrong, missed, invented, failed.";
    analyze Analyze { optimization: String } -> Analysis,
        r#"{"op": "analyze", "optimization": "o0001"}"#,
        "The trade-off between the objectives (Pareto front), the best by each, what goes along with what, and how sure it is. It chooses nothing.";
    compare_trials CompareTrials {
        optimization: String,
        first: u32,
        second: u32,
        /// Which condition, from 0.
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
        level: u32,
    } -> StudyComparison,
        r#"{"op": "compare_trials", "optimization": "o0001", "first": 1, "second": 7}"#,
        "Two trials sample by sample, with intervals of the difference.";
    select Select { optimization: String, trial: u32, reason: String } -> Chosen,
        r#"{"op": "select", "optimization": "o0001", "trial": 7, "reason": "no defect missed, 3 ms faster"}"#,
        "Writes down that a trial was chosen and why; the answer has the patch for the workflow, which is not applied.";
    evaluate Evaluate {
        optimization: String,
        trial: u32,
        query: Query,
        /// That of the search when left out.
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional))]
        version: Option<String>,
    } -> StudyView,
        r#"{"op": "evaluate", "optimization": "o0001", "trial": 7, "query": {"condition": {"is": "partition", "partition": "test"}}}"#,
        "Evaluates a chosen trial, or the settings there are, on other samples: a study of the dataset. Never part of a search.";
    delete Delete { optimization: String } -> OptimizationList,
        r#"{"op": "delete", "optimization": "o0001"}"#,
        "Deletes an optimization and its trials for good. Only a person can.";
}

fn to_json<T: Serialize>(value: &T) -> Result<Value> {
    serde_json::to_value(value)
        .map_err(|e| ov_core::data::DataError::new("internal", e.to_string()))
}

impl Request {
    /// What it does beside answering.
    pub fn needs(&self) -> Needs {
        match self {
            Self::Strategies {}
            | Self::Adjustable { .. }
            | Self::Optimizations {}
            | Self::Optimization { .. }
            | Self::Trials { .. }
            | Self::Trial { .. }
            | Self::TrialResults { .. }
            | Self::Analyze { .. }
            | Self::CompareTrials { .. } => Needs::Read,
            Self::Create { run: true, .. } | Self::Run { .. } | Self::Evaluate { .. } => Needs::Run,
            Self::Create { .. }
            | Self::Stop { .. }
            | Self::Extend { .. }
            | Self::Select { .. }
            | Self::Delete { .. } => Needs::Write,
        }
    }

    /// Whether it may take long.
    pub fn long(&self) -> bool {
        self.needs() == Needs::Run
    }

    /// Every path it names, so that a host can resolve and confine them.
    pub fn paths(&mut self) -> Vec<(PathUse, &mut String)> {
        match self {
            Self::Adjustable { path } => vec![(PathUse::Read, path)],
            Self::Create { definition, .. } => match &mut definition.evaluation.predictions {
                Predictions::Workflow { path, .. } | Predictions::File { path } => {
                    vec![(PathUse::Read, path)]
                }
            },
            _ => Vec::new(),
        }
    }
}

fn view(o: &Optimization) -> Result<OptimizationView> {
    let state = o.state()?;
    let more: u32 = state.extensions.iter().map(|e| e.trials).sum();
    let trials = o.trials()?;
    Ok(OptimizationView {
        status: o.status()?,
        done: trials
            .iter()
            .filter(|t| t.status != TrialStatus::Pending)
            .count() as u32,
        of: o.definition().budget.trials + more,
        record: o.record().clone(),
        state,
    })
}

fn list(dataset: &Dataset) -> OptimizationList {
    let mut out = OptimizationList {
        optimizations: Vec::new(),
        broken: Vec::new(),
    };
    for (id, found) in Optimization::list(dataset) {
        let line = found.and_then(|o| {
            let trials = o.trials()?;
            Ok(OptimizationLine {
                id: id.clone(),
                name: o.definition().name.clone(),
                created: o.record().created.clone(),
                status: o.status()?,
                strategy: o.record().strategy.id.clone(),
                trials: trials.len() as u32,
                usable: trials.iter().filter(|t| t.usable()).count() as u32,
            })
        });
        match line {
            Ok(line) => out.optimizations.push(line),
            Err(e) => out.broken.push(BrokenOptimization {
                id,
                code: e.code,
                message: e.message,
            }),
        }
    }
    out
}

fn adjustable(source: &WorkflowSource, registry: &ov_core::Registry) -> Vec<Adjustable> {
    let workflow = &source.workflow;
    let choices = |ty: &ov_core::Type| -> Vec<String> {
        match ty
            .id()
            .and_then(|id| registry.type_def(id))
            .map(|t| &t.kind)
        {
            Some(TypeKind::Enum { variants, .. }) => {
                variants.iter().map(|v| v.id.to_string()).collect()
            }
            _ => Vec::new(),
        }
    };
    let mut out = Vec::new();
    let order = workflow.interface.input_order(workflow.graph());
    for (id, input) in (order.iter()).filter_map(|id| workflow.inputs.get_key_value(id)) {
        // What has no value gets something of every sample.
        if input.default.is_none() {
            continue;
        }
        out.push(Adjustable {
            at: Place::Input {
                input: InterfaceId::clone(id),
            },
            name: id.to_string(),
            description: input.description.clone(),
            choices: choices(&input.ty),
            ty: input.ty.to_string(),
            value: input.default.clone(),
            minimum: None,
            maximum: None,
        });
    }
    for (id, variable) in &workflow.variables {
        if !matches!(
            variable.scope,
            VariableScope::Constant | VariableScope::Configuration
        ) {
            continue;
        }
        out.push(Adjustable {
            at: Place::Variable {
                variable: VariableId::clone(id),
            },
            name: if variable.name.is_empty() {
                id.to_string()
            } else {
                variable.name.clone()
            },
            description: String::new(),
            choices: choices(&variable.ty),
            ty: variable.ty.to_string(),
            value: variable.value.clone(),
            minimum: None,
            maximum: None,
        });
    }
    let graphs = std::iter::once((None, &workflow.nodes))
        .chain((workflow.subgraphs.iter()).map(|(id, s)| (Some(SubgraphId::clone(id)), &s.nodes)));
    for (function, nodes) in graphs {
        for (id, node) in nodes {
            let NodeKind::Node { ty, .. } = &node.kind else {
                continue;
            };
            let Some(registered) = registry.node(ty) else {
                continue;
            };
            for port in &registered.definition.inputs {
                let value = match node.inputs.get(&port.id) {
                    Some(Binding::Const(value)) => Some(value.clone()),
                    None => port.default.clone(),
                    Some(_) => continue,
                };
                if value.is_none() {
                    continue;
                }
                let inside = function.iter().map(|f| format!("{f}/")).collect::<String>();
                out.push(Adjustable {
                    at: Place::Constant {
                        function: function.clone(),
                        node: NodeId::clone(id),
                        input: PortId::clone(&port.id),
                    },
                    name: format!("{inside}{id}: {}", port.display_name),
                    description: port.description.clone(),
                    choices: choices(&port.ty),
                    ty: port.ty.to_string(),
                    value,
                    minimum: port.range.and_then(|r| r.min),
                    maximum: port.range.and_then(|r| r.max),
                });
            }
        }
    }
    out
}

/// The files an optimization reads lie in the folders this program may
/// read, also when somebody else wrote it down.
fn may_read(desk: &Desk, dataset: &Dataset, o: &Optimization) -> Result<()> {
    if let Predictions::Workflow { path, .. } = &o.definition().evaluation.predictions {
        if !desk.allows(&dataset.root().join(path)) {
            return error(
                "path-not-allowed",
                "the workflow of the optimization lies outside the folders this program may read",
            );
        }
    }
    Ok(())
}

/// A search as a task: others see how far it is and can stop it.
fn search<R>(
    o: &Optimization,
    path: &Path,
    by: &Author,
    watch: &Watch<'_>,
    work: impl FnOnce(&Watch<'_>) -> Result<R>,
) -> Result<R> {
    let record = o.record();
    let long = Long {
        kind: "optimization.run",
        title: format!("Optimization {} {}", record.id, record.definition.name),
        by,
        backend: None,
        own_queue: None,
        result: json!({ "optimization": record.id }),
    };
    tracked(path, long, watch, work)
}

/// Carries an operation out on the dataset at `path`.
pub fn ask(
    desk: &Desk,
    path: &Path,
    request: Request,
    by: &Author,
    watch: &Watch<'_>,
) -> Result<Value> {
    let registry = desk.registry();
    match &request {
        Request::Strategies {} => {
            return to_json::<answers::strategies>(&registry.search_strategies().describe());
        }
        Request::Adjustable { path } => {
            let source = WorkflowSource::load(Path::new(path))?;
            return to_json::<answers::adjustable>(&adjustable(&source, registry));
        }
        _ => {}
    }
    // A dataset of its own: who only looks need not wait for a search, and a
    // search sees one state of it.
    let mut dataset = desk.separate(path)?;
    let open = |dataset: &Dataset, id: &str| Optimization::open(dataset, id);
    match request {
        Request::Strategies {} | Request::Adjustable { .. } => error("internal", "answered before"),
        Request::Optimizations {} => to_json::<answers::optimizations>(&list(&dataset)),
        Request::Optimization { optimization } => {
            to_json::<answers::optimization>(&view(&open(&dataset, &optimization)?)?)
        }
        Request::Create { definition, run } => {
            let here = Path::new(".");
            let o = Optimization::create(&dataset, *definition, here, desk.host(), by, watch)?;
            if run {
                search(&o, path, by, watch, |watch| {
                    o.run(&mut dataset, desk.host(), by, watch)
                })?;
            }
            to_json::<answers::create>(&view(&o)?)
        }
        Request::Run { optimization } => {
            let o = open(&dataset, &optimization)?;
            may_read(desk, &dataset, &o)?;
            search(&o, path, by, watch, |watch| {
                o.run(&mut dataset, desk.host(), by, watch)
            })?;
            to_json::<answers::run>(&view(&o)?)
        }
        Request::Stop { optimization } => {
            let o = open(&dataset, &optimization)?;
            o.stop()?;
            to_json::<answers::stop>(&view(&o)?)
        }
        Request::Extend {
            optimization,
            trials,
            seconds,
        } => {
            let o = open(&dataset, &optimization)?;
            o.extend(trials, seconds, by)?;
            to_json::<answers::extend>(&view(&o)?)
        }
        Request::Trials {
            optimization,
            statuses,
            usable,
            offset,
            limit,
        } => {
            let found: Vec<Trial> = (open(&dataset, &optimization)?.trials()?.into_iter())
                .filter(|t| statuses.is_empty() || statuses.contains(&t.status))
                .filter(|t| !usable || t.usable())
                .collect();
            to_json::<answers::trials>(&TrialPage {
                total: found.len() as u32,
                trials: (found.into_iter())
                    .skip(offset as usize)
                    .take(limit.min(MOST_PER_PAGE) as usize)
                    .collect(),
            })
        }
        Request::Trial {
            optimization,
            trial,
        } => {
            let o = open(&dataset, &optimization)?;
            let found = o.trial(trial)?;
            to_json::<answers::trial>(&TrialView {
                summary: match found.status {
                    TrialStatus::Completed => Some(o.study(trial)?.summary()?),
                    _ => None,
                },
                trial: found,
            })
        }
        Request::TrialResults {
            optimization,
            trial,
            request,
        } => {
            let study = open(&dataset, &optimization)?.study(trial)?;
            to_json::<answers::trial_results>(&study.page(&request)?)
        }
        Request::Analyze { optimization } => {
            let o = open(&dataset, &optimization)?;
            to_json::<answers::analyze>(&o.analyse(&dataset, watch)?)
        }
        Request::CompareTrials {
            optimization,
            first,
            second,
            level,
        } => {
            let o = open(&dataset, &optimization)?;
            let found = o.compare(&dataset, first, second, level, watch)?;
            to_json::<answers::compare_trials>(&found)
        }
        Request::Select {
            optimization,
            trial,
            reason,
        } => {
            let o = open(&dataset, &optimization)?;
            let (selection, patch) = o.select(&dataset, trial, &reason, by)?;
            let workflow = match &o.definition().evaluation.predictions {
                Predictions::Workflow { path, .. } | Predictions::File { path } => path.clone(),
            };
            to_json::<answers::select>(&Chosen {
                selection,
                workflow,
                patch,
            })
        }
        Request::Evaluate {
            optimization,
            trial,
            query,
            version,
        } => {
            let o = open(&dataset, &optimization)?;
            may_read(desk, &dataset, &o)?;
            let mut study =
                o.final_study(&dataset, trial, query, version, desk.host(), by, watch)?;
            let summary = study.run(&dataset, desk.host(), watch)?;
            to_json::<answers::evaluate>(&StudyView::new(
                study.record().clone(),
                Some(summary),
                study.choices()?,
            ))
        }
        Request::Delete { optimization } => {
            if by.agent {
                return error("person-required", "only a person deletes an optimization");
            }
            open(&dataset, &optimization)?.delete()?;
            to_json::<answers::delete>(&list(&dataset))
        }
    }
}
