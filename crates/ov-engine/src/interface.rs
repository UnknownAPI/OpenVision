//! How the inputs and outputs of a graph are presented: in which order, under
//! which headings, and which are advanced settings.
//!
//! Presentation only. Inputs and outputs are identified by name everywhere:
//! bindings, callers and execution plans never read this, so arranging them
//! differently cannot change what a run computes.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::{InterfaceId, NodeDefinition, SubgraphId};
use serde::{Deserialize, Serialize};

use crate::workflow::{Graph, NodeKind, Subgraph};

/// Some inputs or outputs that are shown together.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InterfaceSection {
    /// The heading; empty for what stands without one, which always comes
    /// first and is never advanced.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// Settings most uses leave as they are: editors fold them away.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub advanced: bool,
    /// In the order they are shown.
    pub members: Vec<InterfaceId>,
}

/// The order and the sections of the inputs and outputs of a graph.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Interface {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<InterfaceSection>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<InterfaceSection>,
}

/// Every declared name once: the arranged ones as they are arranged, the
/// others in alphabetical order at the end of what stands without a heading.
fn resolve<'a>(
    sections: &[InterfaceSection],
    declared: impl Iterator<Item = &'a InterfaceId>,
) -> Vec<InterfaceSection> {
    let mut left: BTreeSet<&InterfaceId> = declared.collect();
    let mut resolved: Vec<InterfaceSection> = Vec::new();
    for section in sections {
        let members = (section.members.iter())
            .filter(|id| left.remove(id))
            .cloned();
        match resolved.iter_mut().find(|s| s.title == section.title) {
            Some(known) => known.members.extend(members),
            None => resolved.push(InterfaceSection {
                title: section.title.clone(),
                advanced: section.advanced,
                members: members.collect(),
            }),
        }
    }
    if !left.is_empty() {
        let others = left.into_iter().cloned();
        match resolved.iter_mut().find(|s| s.title.is_empty()) {
            Some(plain) => plain.members.extend(others),
            None => resolved.insert(
                0,
                InterfaceSection {
                    members: others.collect(),
                    ..InterfaceSection::default()
                },
            ),
        }
    }
    resolved.retain(|section| !section.members.is_empty());
    // Below a heading, what has none would seem to belong to it.
    if let Some(at) = resolved.iter().position(|s| s.title.is_empty()) {
        resolved[..=at].rotate_right(1);
        resolved[0].advanced = false;
    }
    resolved
}

impl Interface {
    pub fn is_empty(&self) -> bool {
        self.inputs.is_empty() && self.outputs.is_empty()
    }

    /// The arrangement with every input and output `graph` declares exactly
    /// once and nothing else.
    pub fn resolved(&self, graph: Graph<'_>) -> Interface {
        Interface {
            inputs: resolve(&self.inputs, graph.inputs.keys()),
            outputs: resolve(&self.outputs, graph.outputs.keys()),
        }
    }

    /// [`Interface::resolved`] without what says nothing: a side in
    /// alphabetical order without headings is left out.
    pub fn normalized(&self, graph: Graph<'_>) -> Interface {
        let says = |sections: &Vec<InterfaceSection>| match sections.as_slice() {
            [] => false,
            [one] => !one.title.is_empty() || one.advanced || !one.members.is_sorted(),
            _ => true,
        };
        let mut all = self.resolved(graph);
        if !says(&all.inputs) {
            all.inputs.clear();
        }
        if !says(&all.outputs) {
            all.outputs.clear();
        }
        all
    }

    /// The inputs of `graph` in the order they are shown.
    pub fn input_order(&self, graph: Graph<'_>) -> Vec<InterfaceId> {
        let all = resolve(&self.inputs, graph.inputs.keys());
        all.into_iter().flat_map(|s| s.members).collect()
    }

    /// The outputs of `graph` in the order they are shown.
    pub fn output_order(&self, graph: Graph<'_>) -> Vec<InterfaceId> {
        let all = resolve(&self.outputs, graph.outputs.keys());
        all.into_iter().flat_map(|s| s.members).collect()
    }

    /// Takes a name out, or gives it another one in its place.
    pub fn replace(&mut self, output: bool, id: &InterfaceId, to: Option<&InterfaceId>) {
        let sections = if output {
            &mut self.outputs
        } else {
            &mut self.inputs
        };
        for section in &mut *sections {
            match to {
                Some(to) => {
                    for member in &mut section.members {
                        if member == id {
                            *member = to.clone();
                        }
                    }
                }
                None => section.members.retain(|member| member != id),
            }
        }
        sections.retain(|section| !section.members.is_empty());
    }
}

/// Puts the ports of a structured operation in the order its subgraphs
/// arrange them. Ports of the operation itself (a condition, the items of a
/// loop) come first. Only for the definition that is shown: the plan of the
/// operation is made from the one before.
pub(crate) fn arrange(
    definition: &mut NodeDefinition,
    kind: &NodeKind,
    subgraphs: &BTreeMap<SubgraphId, Subgraph>,
) {
    let bodies = kind.subgraphs();
    let bodies: Vec<&Subgraph> = bodies.iter().filter_map(|id| subgraphs.get(*id)).collect();
    if bodies.iter().all(|body| body.interface.is_empty()) {
        return;
    }
    let mut inputs: Vec<InterfaceSection> = Vec::new();
    let mut outputs = Vec::new();
    for body in &bodies {
        let resolved = body.interface.resolved(body.graph());
        inputs.extend(resolved.inputs);
        outputs.extend(resolved.outputs);
    }
    // Sections of the same name in several branches are one.
    let names: BTreeSet<InterfaceId> = inputs.iter().flat_map(|s| s.members.clone()).collect();
    let inputs = resolve(&inputs, names.iter());
    let place = |sections: &[InterfaceSection], port: &str| {
        sections.iter().enumerate().find_map(|(at, section)| {
            let place = section.members.iter().position(|id| id.as_str() == port)?;
            Some((at + 1, place))
        })
    };
    for input in &mut definition.inputs {
        if let Some((at, _)) = place(&inputs, input.id.as_str()) {
            input.group.clone_from(&inputs[at - 1].title);
            input.advanced |= inputs[at - 1].advanced;
        }
    }
    // Stable: what has no place stays where it is, before the others.
    let key = |sections: &[InterfaceSection], port: &str| place(sections, port).unwrap_or((0, 0));
    (definition.inputs).sort_by_key(|input| key(&inputs, input.id.as_str()));
    (definition.outputs).sort_by_key(|output| key(&outputs, output.id.as_str()));
}
