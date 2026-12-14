//! A compiled plan as data: what runs, what each step waits for, what may run
//! at the same time, whose results may be used again, and what the plan needs
//! to run at all (ADR 0073).
//!
//! The description is derived and read-only. It is what tools show, and what a
//! later packaging of validated workflows (M10) has to carry.

use ov_core::{Capabilities, NodeId, NodeTypeId, SubgraphId};
use serde::Serialize;

use crate::cache::NotKept;
use crate::compile::{Plan, Source, Step};

/// Why a step waits for an earlier one.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Waits {
    /// It reads what that step makes, or the workflow orders it after it. If
    /// that step fails, this one does not run.
    Needs,
    /// One of the two has effects and the other may see them. It only has to
    /// be over.
    Effects,
}

/// A step an earlier one has to be done for.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlanWait {
    pub node: NodeId,
    pub why: Waits,
}

/// A subgraph a step can run.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlanBody {
    /// What it is to the step: `body`, `then`, `else`, `case …`, `fallback`.
    pub role: String,
    pub subgraph: SubgraphId,
    /// Steps that run once for a whole loop because nothing they are given
    /// changes in it.
    pub once: Vec<NodeId>,
    pub plan: PlanDescription,
}

/// One step of a plan.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlanStep {
    pub node: NodeId,
    pub node_type: NodeTypeId,
    /// The fewest steps that have to be over before it, one after the other.
    /// Steps of one stage never wait for each other.
    pub stage: usize,
    pub waits: Vec<PlanWait>,
    pub capabilities: Capabilities,
    /// Why its result is never used again; absent when it may be.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub not_kept: Option<NotKept>,
    /// Inputs that are fixed in the workflow.
    pub constant_inputs: Vec<ov_core::PortId>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bodies: Vec<PlanBody>,
    /// For a loop: whether its iterations may run at the same time.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub iterations_apart: Option<bool>,
    /// What it took the last time this plan ran, in nanoseconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub last_ns: Option<u64>,
}

/// A compiled plan as data.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlanDescription {
    /// Equal for two plans that compute the same with the same versions of
    /// everything they are made with; names and descriptions do not matter.
    pub identity: String,
    /// The engine, the extensions and the backends with their versions.
    pub made_with: String,
    pub steps: Vec<PlanStep>,
    /// The most steps that can be ready at the same time by their stages.
    pub widest_stage: usize,
    /// The most a run can do by the bounds the workflow states: node
    /// executions and loop iterations, with those in subgraphs.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub most_operations: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub most_iterations: u64,
}

impl Plan {
    /// The plan as data.
    pub fn describe(&self) -> PlanDescription {
        let mut stages: Vec<usize> = Vec::with_capacity(self.steps.len());
        let mut width = std::collections::BTreeMap::<usize, usize>::new();
        let steps = self
            .steps
            .iter()
            .enumerate()
            .map(|(index, step)| {
                let stage = (step.waits.iter())
                    .filter_map(|wait| stages.get(*wait))
                    .max()
                    .map_or(0, |stage| stage + 1);
                stages.push(stage);
                *width.entry(stage).or_default() += 1;
                self.describe_step(index, step, stage)
            })
            .collect();
        let most = self.most();
        PlanDescription {
            identity: self.identity().to_string(),
            made_with: self.made_with.to_string(),
            steps,
            widest_stage: width.into_values().max().unwrap_or(0),
            most_operations: most.operations,
            most_iterations: most.iterations,
        }
    }

    fn describe_step(&self, index: usize, step: &Step, stage: usize) -> PlanStep {
        let last = self.costs[index].load(std::sync::atomic::Ordering::Relaxed);
        PlanStep {
            node: step.node.clone(),
            node_type: step.node_type.clone(),
            stage,
            waits: step
                .waits
                .iter()
                .map(|wait| PlanWait {
                    node: self.steps[*wait].node.clone(),
                    why: if step.deps.contains(wait) {
                        Waits::Needs
                    } else {
                        Waits::Effects
                    },
                })
                .collect(),
            capabilities: step.capabilities,
            not_kept: NotKept::by_nature(step.capabilities),
            constant_inputs: step
                .inputs
                .iter()
                .filter(|input| matches!(input.source, Source::Const(_)))
                .map(|input| input.port.clone())
                .collect(),
            bodies: step
                .bodies
                .iter()
                .map(|body| PlanBody {
                    role: body.role.clone(),
                    subgraph: body.subgraph.clone(),
                    once: step
                        .loops
                        .iter()
                        .flat_map(|shape| shape.once.iter().zip(&body.plan.steps))
                        .filter(|(once, _)| **once)
                        .map(|(_, step)| step.node.clone())
                        .collect(),
                    plan: body.plan.describe(),
                })
                .collect(),
            iterations_apart: step.loops.as_ref().map(|shape| shape.apart),
            last_ns: (last > 0).then_some(last),
        }
    }
}
