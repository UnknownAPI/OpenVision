//! Where a workflow spends its time, what can be used again, and what
//! depends on what.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ov_core::{InterfaceId, Literal, NodeId, SubgraphId, Value, VariableId};
use ov_data::{Result, error};
use ov_engine::{
    CacheOutcome, CacheStatistics, Executor, NodeProfile, NodeStatus, PlanDescription, Profile,
    ProfileObserver, RunOptions, compile,
};
use ov_session::{RunRequest, Session};
use serde::{Deserialize, Serialize};

use crate::{Workbench, refused};

/// Values for a run beside those of the workflow.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RunValues {
    pub inputs: BTreeMap<InterfaceId, Literal>,
    pub variables: BTreeMap<VariableId, Literal>,
}

/// A profile with what stands out.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, Serialize)]
pub struct ProfileView {
    /// Its nodes are those with the most work, at most as many as asked for.
    pub profile: Profile,
    /// The share of all work each of the first nodes has.
    pub most_work: Vec<Share>,
    pub nodes_omitted: usize,
    /// This program was built for speed. Times of one that was not say
    /// nothing about production.
    pub optimized_build: bool,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, Serialize)]
pub struct Share {
    pub path: String,
    /// Of the work of all nodes, 0 to 1.
    pub share: f64,
    /// Making it faster makes the whole faster.
    pub on_critical_path: bool,
}

/// What a second run with the same values would not compute again.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, Serialize)]
pub struct ReuseView {
    /// Of the second run.
    pub nodes: Vec<NodeReuse>,
    pub statistics: CacheStatistics,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub first_ns: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub second_ns: u64,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, Serialize)]
pub struct NodeReuse {
    pub node: NodeId,
    pub status: NodeStatus,
    pub outcome: Option<CacheOutcome>,
}

/// What a node needs and what needs it, in one graph.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, Default, Serialize)]
pub struct Dependencies {
    /// What it waits for directly: values, orders, effects.
    pub waits_for: BTreeSet<NodeId>,
    pub waited_for_by: BTreeSet<NodeId>,
    pub everything_before: BTreeSet<NodeId>,
    pub everything_after: BTreeSet<NodeId>,
    /// Outputs of the graph it may change.
    pub outputs: BTreeSet<InterfaceId>,
}

impl ProfileView {
    /// Runs what [`Session::prepared`] gave `warmup` times, then measures it:
    /// the same for who has the workflow open. Stopped through `watch`, it
    /// ends with `cancelled` and measures nothing: runs cut short say
    /// nothing about where the time goes.
    pub fn of(
        prepared: (Executor, BTreeMap<InterfaceId, Value>, RunOptions),
        warmup: u32,
        most: usize,
        watch: &ov_data::Watch<'_>,
    ) -> Result<Self> {
        let (mut executor, inputs, mut options) = prepared;
        // The runs stop when the profile is stopped.
        options.cancel = watch.cancel.clone();
        let stopped = || -> Result<()> {
            if watch.cancel.is_cancelled() {
                return error("cancelled", "the profile was stopped; nothing was measured");
            }
            Ok(())
        };
        let runs = u64::from(warmup) + 2;
        for run in 0..warmup {
            stopped()?;
            executor.run(&inputs, &options);
            (watch.progress)(u64::from(run) + 1, runs);
        }
        stopped()?;
        // Times from a run nobody watched: looking at values costs time.
        let report = executor.run(&inputs, &options);
        stopped()?;
        let mut profile = Profile::new(executor.plan(), &report, None);
        let mut observer = ProfileObserver::new();
        let watched = executor.run_observed(&inputs, &options, &mut observer);
        stopped()?;
        profile.take_memory(Profile::new(executor.plan(), &watched, Some(&observer)));
        let critical: BTreeSet<String> = (profile.critical_path.iter())
            .map(|step| step.node.to_string())
            .collect();
        let all = profile.work_ns.max(1) as f64;
        let share = |node: &NodeProfile| Share {
            path: node.path.clone(),
            share: node.own_work_ns as f64 / all,
            on_critical_path: critical.contains(node.path.split(['/', '[']).next().unwrap_or("")),
        };
        let most_work = profile.nodes.iter().take(5).map(share).collect();
        let most = if most == 0 { 50 } else { most };
        let nodes_omitted = profile.nodes.len().saturating_sub(most);
        profile.nodes.truncate(most);
        Ok(Self {
            profile,
            most_work,
            nodes_omitted,
            optimized_build: !cfg!(debug_assertions),
        })
    }
}

impl Workbench {
    pub(crate) fn open(&self, workflow: &str) -> Result<Session> {
        let mut session = Session::new(self.registry());
        session.set_resources(self.resources.clone());
        session.open(Path::new(workflow)).map_err(|e| refused(&e))?;
        Ok(session)
    }

    fn values(&self, values: &RunValues) -> RunRequest {
        RunRequest {
            inputs: values.inputs.clone(),
            variables: values.variables.clone(),
            budget: self.budget().clone(),
            ..RunRequest::default()
        }
    }

    pub(crate) fn plan(&self, workflow: &str) -> Result<PlanDescription> {
        let session = self.open(workflow)?;
        match compile(session.workflow(), session.registry()).plan {
            Some(plan) => Ok(plan.describe()),
            None => error(
                "invalid-workflow",
                "the workflow has errors: see `ov validate`",
            ),
        }
    }

    pub(crate) fn profile(
        &self,
        workflow: &str,
        values: &RunValues,
        warmup: u32,
        most: usize,
        watch: &ov_data::Watch<'_>,
    ) -> Result<ProfileView> {
        let session = self.open(workflow)?;
        let mut request = self.values(values);
        request.cancel = Some(watch.cancel.clone());
        let prepared = session.prepared(&request).map_err(|e| refused(&e))?;
        ProfileView::of(prepared, warmup, most, watch)
    }

    pub(crate) fn reuse(&self, workflow: &str, values: &RunValues) -> Result<ReuseView> {
        let mut session = self.open(workflow)?;
        let request = RunRequest {
            reuse: true,
            // Two runs, and effects should not happen for this.
            effects: ov_engine::EffectPolicy::Refuse,
            ..self.values(values)
        };
        let mut run = || {
            let job = session.begin_run_with(&request).map_err(|e| refused(&e))?;
            session
                .finish_run(job.execute())
                .map(|view| view.report)
                .map_err(|e| refused(&e))
        };
        let (first, second) = (run()?, run()?);
        let nodes = (second.nodes.into_iter())
            .map(|n| NodeReuse {
                node: n.node,
                status: n.status,
                outcome: n.cache,
            })
            .collect();
        let ns = |d: std::time::Duration| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX);
        Ok(ReuseView {
            nodes,
            statistics: session.reuse_statistics(),
            first_ns: ns(first.total_duration),
            second_ns: ns(second.total_duration),
        })
    }

    pub(crate) fn dependencies(
        &self,
        workflow: &str,
        node: &NodeId,
        function: Option<&SubgraphId>,
    ) -> Result<Dependencies> {
        let session = self.open(workflow)?;
        let alone;
        let graph = match function {
            None => session.workflow(),
            Some(id) => match session.workflow().standalone(id) {
                Some(of) => {
                    alone = of;
                    &alone
                }
                None => return error("unknown-function", format!("there is no function `{id}`")),
            },
        };
        let Some(plan) = compile(graph, session.registry()).plan else {
            return error(
                "invalid-workflow",
                "the workflow has errors: see `ov validate`",
            );
        };
        let waits: BTreeMap<NodeId, BTreeSet<NodeId>> = (plan.describe().steps.into_iter())
            .map(|step| (step.node, step.waits.into_iter().map(|w| w.node).collect()))
            .collect();
        let Some(direct) = waits.get(node) else {
            return error("unknown-node", format!("there is no node `{node}`"));
        };
        let mut found = Dependencies {
            waits_for: direct.clone(),
            ..Dependencies::default()
        };
        // The plan is in an order in which nothing waits for what follows.
        let mut open: Vec<&NodeId> = direct.iter().collect();
        while let Some(next) = open.pop() {
            if found.everything_before.insert(next.clone()) {
                open.extend(waits.get(next).into_iter().flatten());
            }
        }
        let mut open = vec![node];
        while let Some(next) = open.pop() {
            for (other, needs) in &waits {
                if needs.contains(next) {
                    if next == node {
                        found.waited_for_by.insert(other.clone());
                    }
                    if found.everything_after.insert(other.clone()) {
                        open.push(other);
                    }
                }
            }
        }
        found.outputs = (graph.outputs.iter())
            .filter(|(_, output)| {
                &output.source.node == node || found.everything_after.contains(&output.source.node)
            })
            .map(|(id, _)| id.clone())
            .collect();
        Ok(found)
    }
}
