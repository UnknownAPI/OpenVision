//! What a workflow needs of extensions, and what is missing here.
//!
//! A workflow records in `requires` which extension each of its node types
//! comes from. An installation that lacks one keeps the workflow intact
//! (nodes, connections, bindings, constants, interface, layout and the
//! record itself) and reports each node it cannot run with what is
//! missing: the extension (`extension-missing`), a capability of a loaded
//! extension (`capability-unavailable`), or, when nothing is known,
//! `unknown-node-type`. Nothing here is specific to an extension.

use std::collections::BTreeMap;

use ov_core::{Diagnostic, ExtensionId, MissingRequirement, NodeTypeId, Registry};

use crate::workflow::{ExtensionRequirement, NodeKind, Workflow};

/// Every node type of the workflow and its subgraphs, registered or not.
fn node_types(workflow: &Workflow) -> impl Iterator<Item = &NodeTypeId> {
    workflow
        .nodes
        .values()
        .chain(workflow.subgraphs.values().flat_map(|s| s.nodes.values()))
        .filter_map(|node| match &node.kind {
            NodeKind::Node { ty, .. } => Some(ty),
            _ => None,
        })
}

/// The requirements to record for `workflow`: for each registered node type
/// the extension that registers it, at its current version; for each node
/// type registered by nobody here, what the workflow recorded before.
pub fn requirements(
    workflow: &Workflow,
    registry: &Registry,
) -> BTreeMap<ExtensionId, ExtensionRequirement> {
    let mut out: BTreeMap<ExtensionId, ExtensionRequirement> = BTreeMap::new();
    for ty in node_types(workflow) {
        if let Some(manifest) = registry.extension_of_node(ty) {
            let entry = out.entry(manifest.id.clone()).or_default();
            entry.version = manifest.version.to_string();
            entry.node_types.insert(ty.clone());
        } else if let Some((extension, recorded)) = recorded(workflow, ty) {
            let entry = out.entry(extension.clone()).or_default();
            if entry.version.is_empty() {
                entry.version.clone_from(&recorded.version);
            }
            entry.node_types.insert(ty.clone());
        }
    }
    out
}

fn recorded<'a>(
    workflow: &'a Workflow,
    ty: &NodeTypeId,
) -> Option<(&'a ExtensionId, &'a ExtensionRequirement)> {
    workflow
        .requires
        .iter()
        .find(|(_, requirement)| requirement.node_types.contains(ty))
}

/// The diagnostic for a node whose type is not registered: what is missing
/// and why, as far as the registry and the workflow's record tell.
pub fn missing_node_type(workflow: &Workflow, registry: &Registry, ty: &NodeTypeId) -> Diagnostic {
    let missing = MissingRequirement {
        node_type: ty.clone(),
        extension: None,
        recorded_version: None,
        capability: None,
        reason: None,
    };
    let recorded = recorded(workflow, ty);
    let recorded_version = recorded.map(|(_, r)| r.version.clone());
    if let Some(unavailable) = registry.unavailable_node(ty) {
        let capability = unavailable.capability;
        return Diagnostic::error(
            "capability-unavailable",
            format!(
                "node type `{ty}` needs {} (capability `{}` of extension `{}`), which is unavailable here: {}",
                capability.name, capability.id, unavailable.extension, capability.detail
            ),
        )
        .with_missing(MissingRequirement {
            extension: Some(unavailable.extension.clone()),
            recorded_version,
            capability: Some(capability.id.clone()),
            reason: Some(capability.detail.clone()),
            ..missing
        });
    }
    match recorded {
        Some((extension, requirement)) => {
            let loaded = registry.extensions().find(|m| &m.id == extension);
            let (code, message) = match loaded {
                None => (
                    "extension-missing",
                    format!(
                        "node type `{ty}` comes from extension `{extension}` (version {} when saved), which is not installed here",
                        requirement.version
                    ),
                ),
                Some(manifest) => (
                    "unknown-node-type",
                    format!(
                        "node type `{ty}` is not registered: extension `{extension}` {} does not provide it (version {} did when the workflow was saved)",
                        manifest.version, requirement.version
                    ),
                ),
            };
            Diagnostic::error(code, message).with_missing(MissingRequirement {
                extension: Some(extension.clone()),
                recorded_version,
                ..missing
            })
        }
        None => Diagnostic::error(
            "unknown-node-type",
            format!("node type `{ty}` is not registered"),
        ),
    }
}
