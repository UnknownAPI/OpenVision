//! What is different between two runs, node output by node output (ADR 0087).
//!
//! There is one comparison: of two runs of an experiment, of a preview with
//! what the document gave last, of the result before a change with the result
//! after it. It goes by the identity of values ([`ov_core::content_key`]),
//! never by how they are printed, and it says when it cannot tell. Where only
//! one side has a value, both sides say what became of the node.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use ov_core::memory::MemoryReport;
use ov_core::{CancellationToken, Image, InterfaceId, NodeId, PortId, Value, content_key};
use ov_engine::{
    ExecutionReport, FrameValues, NodeStatus, OutputSource, RecordedOutput, RecordedValue,
    RunStatus, SkipReason,
};
use serde::{Deserialize, Serialize};

use crate::experiment::OutputDifference;

/// Pictures larger than this are said to differ without counting where: the
/// count is for a glance, and must not hold up what it is shown beside.
const MAX_COUNTED_PIXELS: usize = 32_000_000;

/// What became of a node in a run.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum NodeState {
    /// It ran, or its result was there already.
    Ran,
    Failed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        code: Option<String>,
        message: String,
    },
    Skipped {
        why: SkipReason,
    },
    /// It was not run because the changes cannot reach it: what it gave
    /// before is what it would give.
    NotReached,
    /// The workflow has no such node.
    Absent,
}

/// What a node did and made, as far as a comparison needs it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NodeFacts {
    #[serde(flatten)]
    pub state: NodeState,
    /// Described and identified, never the values themselves.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts",
        ts(as = "Option<BTreeMap<PortId, RecordedValue>>", optional)
    )]
    pub outputs: BTreeMap<PortId, RecordedValue>,
}

/// Whether two values are the same one.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Sameness {
    Same,
    Changed,
    /// One of them has no identity to compare: a value of an extension that
    /// gives none, a tensor on a device. Or the node was not asked for on one
    /// side, so that nobody knows what it would have made.
    Unknown,
}

/// Pixels that are not what they were.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct PixelDifference {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub different: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub of: u64,
}

/// One output of a node in two runs.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Serialize)]
pub struct PortDifference {
    pub port: PortId,
    pub same: Sameness,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub before: Option<RecordedValue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub after: Option<RecordedValue>,
    /// For two pictures of one size and format that are not the same, where
    /// both are at hand. None may differ: then it is where the picture came
    /// from or where it lies that changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub pixels: Option<PixelDifference>,
}

/// One node in two runs.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Serialize)]
pub struct NodeDifference {
    pub node: NodeId,
    pub before: NodeState,
    pub after: NodeState,
    /// Every output either side made. Empty where neither did, and for a
    /// node the changes cannot reach.
    pub outputs: Vec<PortDifference>,
}

/// Two runs, output by output: `before` is what the other is compared with.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Serialize)]
pub struct RunDifference {
    /// Of the runs: `completed`, `failed` or `cancelled`.
    pub statuses: (String, String),
    /// Every node of either workflow, by identifier.
    pub nodes: Vec<NodeDifference>,
    /// Outputs of the workflow that are not equal.
    pub differing: Vec<OutputDifference>,
    pub equal: Vec<InterfaceId>,
    /// Outputs that were not asked for, so that nothing is said of them.
    pub not_asked: Vec<InterfaceId>,
    /// Both were given the same inputs and variables; otherwise a
    /// difference may come from those.
    pub same_configuration: bool,
}

/// What a run gave, kept to compare and to show.
pub(crate) struct KeptRun {
    pub(crate) revision: u64,
    pub(crate) inputs_revision: u64,
    /// Without the values of nested runs: those are not kept.
    pub(crate) report: ExecutionReport,
    pub(crate) values: FrameValues,
    /// Values that had no room.
    pub(crate) left_out: BTreeMap<NodeId, BTreeMap<PortId, RecordedValue>>,
    /// Worked out when it is first asked for: a run nobody compares pays
    /// nothing for it.
    nodes: OnceLock<BTreeMap<NodeId, NodeFacts>>,
}

impl KeptRun {
    pub(crate) fn new(
        revision: u64,
        inputs_revision: u64,
        report: ExecutionReport,
        values: FrameValues,
    ) -> Self {
        Self {
            revision,
            inputs_revision,
            report,
            values,
            left_out: BTreeMap::new(),
            nodes: OnceLock::new(),
        }
    }

    pub(crate) fn nodes(&self) -> &BTreeMap<NodeId, NodeFacts> {
        self.nodes.get_or_init(|| {
            let mut nodes = node_facts(&self.report, &self.values.outputs);
            for (node, ports) in &self.left_out {
                if let Some(facts) = nodes.get_mut(node) {
                    facts.outputs.extend(ports.clone());
                }
            }
            nodes
        })
    }

    /// What of it has room in `max_bytes`, in the order it was made. A
    /// buffer several values share counts once. `None` when all of it has.
    pub(crate) fn within(&self, max_bytes: u64) -> Option<Self> {
        let mut memory = MemoryReport::new();
        for (_, _, value) in &self.values.outputs {
            memory.add(value);
        }
        if memory.total().backing_bytes <= max_bytes {
            return None;
        }
        memory = MemoryReport::new();
        let mut kept = Vec::new();
        let mut left_out: BTreeMap<NodeId, BTreeMap<PortId, RecordedValue>> = BTreeMap::new();
        for (node, port, value) in &self.values.outputs {
            let mut with = memory.clone();
            with.add(value);
            let (held, needed) = (memory.total().backing_bytes, with.total().backing_bytes);
            if needed > held && needed > max_bytes {
                let known = (self.nodes.get())
                    .and_then(|nodes| nodes.get(node)?.outputs.get(port).cloned());
                let mut told = known.unwrap_or_else(|| RecordedValue::told(value));
                told.left_out = Some("there was no room to keep it".to_owned());
                let ports = left_out.entry(node.clone()).or_default();
                ports.insert(port.clone(), told);
                continue;
            }
            memory = with;
            kept.push((node.clone(), port.clone(), value.clone()));
        }
        if left_out.is_empty() {
            return None;
        }
        let values = FrameValues {
            outputs: kept,
            ..self.values.clone()
        };
        Some(Self {
            left_out,
            ..Self::new(
                self.revision,
                self.inputs_revision,
                self.report.clone(),
                values,
            )
        })
    }

    /// Both were given the same.
    pub(crate) fn same_given(&self, other: &FrameValues) -> bool {
        same_values(&self.values.inputs, &other.inputs)
            && same_values(&self.values.variables, &other.variables)
    }

    fn image(&self, node: &NodeId, port: &PortId) -> Option<&Image> {
        let found = (self.values.outputs.iter()).find(|(n, p, _)| n == node && p == port);
        match found {
            Some((_, _, Value::Image(image))) => Some(image),
            _ => None,
        }
    }
}

/// The same names with the same values, in whatever order.
fn same_values<K: Ord>(a: &[(K, Value)], b: &[(K, Value)]) -> bool {
    let keyed = |values: &'_ [(K, Value)]| -> Option<Vec<ov_core::ContentKey>> {
        let mut sorted: Vec<_> = values.iter().collect();
        sorted.sort_by(|a, b| a.0.cmp(&b.0));
        sorted.iter().map(|(_, value)| content_key(value)).collect()
    };
    let names = |values: &[(K, Value)], other: &[(K, Value)]| {
        (values.iter()).all(|(name, _)| other.iter().any(|(there, _)| there == name))
    };
    names(a, b) && names(b, a) && keyed(a).is_some_and(|a| Some(a) == keyed(b))
}

/// What the nodes of a run did and made.
pub(crate) fn node_facts(
    report: &ExecutionReport,
    values: &[(NodeId, PortId, Value)],
) -> BTreeMap<NodeId, NodeFacts> {
    let mut nodes: BTreeMap<NodeId, NodeFacts> = (report.nodes.iter())
        .map(|node| {
            let state = match node.status {
                NodeStatus::Ok => NodeState::Ran,
                NodeStatus::Failed => NodeState::Failed {
                    code: node.error.as_ref().and_then(|e| e.code.clone()),
                    message: (node.error.as_ref()).map_or_else(String::new, |e| e.message.clone()),
                },
                NodeStatus::Skipped => NodeState::Skipped {
                    why: node.skipped.unwrap_or(SkipReason::Dependency),
                },
            };
            let facts = NodeFacts {
                state,
                outputs: BTreeMap::new(),
            };
            (node.node.clone(), facts)
        })
        .collect();
    for (node, port, value) in values {
        if let Some(facts) = nodes.get_mut(node) {
            facts
                .outputs
                .insert(port.clone(), RecordedValue::told(value));
        }
    }
    nodes
}

pub(crate) fn status(report: &ExecutionReport) -> String {
    match report.status {
        RunStatus::Completed => "completed",
        RunStatus::Failed => "failed",
        RunStatus::Cancelled => "cancelled",
    }
    .to_owned()
}

fn sameness(before: Option<&RecordedValue>, after: Option<&RecordedValue>) -> Sameness {
    match (before, after) {
        (None, None) => Sameness::Same,
        (Some(a), Some(b)) => match (&a.key, &b.key) {
            (Some(a), Some(b)) if a == b => Sameness::Same,
            (Some(_), Some(_)) => Sameness::Changed,
            _ => Sameness::Unknown,
        },
        _ => Sameness::Changed,
    }
}

/// Node by node. `unreached` are those that did not run in the second
/// because its changes cannot reach them.
pub(crate) fn compare_nodes(
    before: &BTreeMap<NodeId, NodeFacts>,
    after: &BTreeMap<NodeId, NodeFacts>,
    unreached: &BTreeSet<NodeId>,
) -> Vec<NodeDifference> {
    let ids: BTreeSet<&NodeId> = before.keys().chain(after.keys()).collect();
    (ids.into_iter())
        .map(|id| {
            let state = |nodes: &BTreeMap<NodeId, NodeFacts>| {
                nodes.get(id).map_or(NodeState::Absent, |n| n.state.clone())
            };
            let mut difference = NodeDifference {
                node: id.clone(),
                before: state(before),
                after: state(after),
                outputs: Vec::new(),
            };
            let asked_not = NodeState::Skipped {
                why: SkipReason::NotRequested,
            };
            if difference.after == asked_not && unreached.contains(id) {
                difference.after = NodeState::NotReached;
                return difference;
            }
            let unasked = difference.before == asked_not || difference.after == asked_not;
            let none = BTreeMap::new();
            let made = |nodes: &'_ BTreeMap<NodeId, NodeFacts>| -> BTreeMap<PortId, RecordedValue> {
                nodes.get(id).map_or(&none, |n| &n.outputs).clone()
            };
            let (first, second) = (made(before), made(after));
            let ports: BTreeSet<&PortId> = first.keys().chain(second.keys()).collect();
            difference.outputs = (ports.into_iter())
                .map(|port| PortDifference {
                    port: port.clone(),
                    same: if unasked {
                        Sameness::Unknown
                    } else {
                        sameness(first.get(port), second.get(port))
                    },
                    before: first.get(port).cloned(),
                    after: second.get(port).cloned(),
                    pixels: None,
                })
                .collect();
            difference
        })
        .collect()
}

/// Outputs of the workflow: those that differ, and those that are equal.
pub(crate) fn compare_outputs(
    before: &BTreeMap<InterfaceId, RecordedOutput>,
    after: &BTreeMap<InterfaceId, RecordedOutput>,
) -> (Vec<OutputDifference>, Vec<InterfaceId>) {
    let (mut differing, mut equal) = (Vec::new(), Vec::new());
    let ids: BTreeSet<_> = before.keys().chain(after.keys()).collect();
    for id in ids {
        let (a, b) = (before.get(id), after.get(id));
        let validity = |output: Option<&RecordedOutput>| output.map(|o| o.validity.clone());
        let same = sameness(
            a.and_then(|o| o.value.as_ref()),
            b.and_then(|o| o.value.as_ref()),
        );
        if same == Sameness::Same && validity(a) == validity(b) {
            equal.push(id.clone());
        } else {
            differing.push(OutputDifference {
                output: id.clone(),
                before: a.cloned(),
                after: b.cloned(),
                certain: same != Sameness::Unknown,
            });
        }
    }
    (differing, equal)
}

/// Which outputs of a workflow take their value from which node.
pub(crate) type Sources = BTreeMap<InterfaceId, OutputSource>;

/// What a run is compared with, and what is known of its reach.
#[derive(Default)]
pub(crate) struct Reach {
    /// Nodes the changes cannot reach.
    pub(crate) unreached: BTreeSet<NodeId>,
    /// Where the outputs of the changed workflow come from.
    pub(crate) sources: Sources,
    /// Outputs the changes themselves add or declare differently.
    pub(crate) redeclared: BTreeSet<InterfaceId>,
}

/// Two runs that are at hand. `None` when it was stopped.
pub(crate) fn compare_runs(
    before: &KeptRun,
    after: &KeptRun,
    reach: &Reach,
    cancel: &CancellationToken,
) -> Option<RunDifference> {
    let mut nodes = compare_nodes(before.nodes(), after.nodes(), &reach.unreached);
    for node in &mut nodes {
        for output in &mut node.outputs {
            if cancel.is_cancelled() {
                return None;
            }
            if output.same == Sameness::Changed {
                output.pixels = (before.image(&node.node, &output.port))
                    .zip(after.image(&node.node, &output.port))
                    .and_then(|(a, b)| different_pixels(a, b));
            }
        }
    }
    let told = |run: &KeptRun| -> BTreeMap<InterfaceId, RecordedOutput> {
        (run.report.outputs.iter())
            .map(|(id, published)| (id.clone(), RecordedOutput::told(published)))
            .collect()
    };
    let (mut first, mut second) = (told(before), told(after));
    // An output nobody asked for is not one that became invalid.
    let (mut unchanged, mut not_asked) = (Vec::new(), Vec::new());
    for (id, source) in &reach.sources {
        match nodes.iter().find(|n| n.node == source.node) {
            Some(node) if node.after == NodeState::NotReached => {
                if reach.redeclared.contains(id) {
                    not_asked.push(id.clone());
                } else {
                    unchanged.push(id.clone());
                }
            }
            Some(NodeDifference {
                after:
                    NodeState::Skipped {
                        why: SkipReason::NotRequested,
                    },
                ..
            }) => not_asked.push(id.clone()),
            _ => continue,
        }
        first.remove(id);
        second.remove(id);
    }
    let (differing, mut equal) = compare_outputs(&first, &second);
    equal.append(&mut unchanged);
    equal.sort();
    Some(RunDifference {
        statuses: (status(&before.report), status(&after.report)),
        nodes,
        differing,
        equal,
        not_asked,
        same_configuration: before.same_given(&after.values),
    })
}

/// How many pixels of two pictures of one size and format differ in any
/// channel; `None` when they cannot be laid over each other pixel by pixel
/// or are too large to be counted beside something else.
fn different_pixels(a: &Image, b: &Image) -> Option<PixelDifference> {
    let comparable = a.width() == b.width() && a.height() == b.height() && a.format() == b.format();
    if !comparable || a.pixel_count() > MAX_COUNTED_PIXELS {
        return None;
    }
    let size = a.format().bytes_per_pixel();
    let different: usize = (a.rows().zip(b.rows()))
        .filter(|(a, b)| a != b)
        .map(|(a, b)| {
            (a.chunks_exact(size).zip(b.chunks_exact(size)))
                .filter(|(a, b)| a != b)
                .count()
        })
        .sum();
    Some(PixelDifference {
        different: different as u64,
        of: a.pixel_count() as u64,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn what_has_no_identity_is_never_said_to_be_the_same() {
        let known = RecordedValue::told(&Value::Int(1));
        assert!(known.key.is_some());
        let mut without = known.clone();
        without.key = None;
        for (a, b) in [(&without, &without), (&known, &without), (&without, &known)] {
            assert_eq!(sameness(Some(a), Some(b)), Sameness::Unknown);
        }
        assert_eq!(sameness(Some(&known), Some(&known)), Sameness::Same);

        // Nor is an output of the workflow, and it is said to be uncertain.
        let output = |value: &RecordedValue| {
            let told = RecordedOutput {
                validity: "valid".to_owned(),
                reason: None,
                value: Some(value.clone()),
                unit: None,
            };
            BTreeMap::from([(InterfaceId::new("n").unwrap(), told)])
        };
        let (differing, equal) = compare_outputs(&output(&without), &output(&without));
        assert!(equal.is_empty() && !differing[0].certain);
    }
}
