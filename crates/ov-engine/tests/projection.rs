//! The descriptions of a workflow for programs: derived, deterministic,
//! and never a second source of truth.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ov_core::Registry;
use ov_engine::{Workflow, compact, content_hash, inspect};

const COUNTER: &str = r#"{
  "format": "openvision.workflow", "format_version": 3, "name": "Counter",
  "description": "Counts in two steps.",
  "inputs": { "by": { "type": "core.int", "default": 1, "description": "The step." } },
  "variables": { "total": { "type": "core.int", "scope": "state", "value": 0 } },
  "outputs": { "total": { "type": "core.int", "source": { "node": "second", "port": "value" } } },
  "subgraphs": {
    "bump": {
      "inputs": { "from": { "type": "core.int" } },
      "variables": { "next": { "type": "core.int", "scope": "execution", "source": { "expression": "@from + 1" } } },
      "outputs": {},
      "nodes": {}
    }
  },
  "nodes": {
    "first": { "set": "total", "inputs": { "value": { "expression": "total + @by" } } },
    "second": { "set": "total", "after": ["first"],
                "inputs": { "value": { "connection": { "node": "first", "port": "value" } } } },
    "odd-one": { "type": "missing.node", "type_version": 1, "inputs": { "x": { "const": "a \"b\"" } } }
  }
}"#;

#[test]
fn a_workflow_is_described_with_what_the_compiler_resolved() {
    let registry = Registry::with_core().unwrap();
    let workflow = Workflow::from_json(COUNTER).unwrap();
    let inspection = inspect(&workflow, &registry, None).unwrap();
    assert_eq!(inspection.name, "Counter");
    assert!(!inspection.valid, "a node type is not registered");
    assert!(inspection.order.is_none());
    assert!(
        inspection
            .diagnostics
            .iter()
            .any(|d| d.code == "unknown-node-type")
    );
    assert_eq!(
        (
            inspection.counts.nodes,
            inspection.counts.subgraphs,
            inspection.counts.bindings,
            inspection.counts.expressions
        ),
        (3, 1, 4, 2)
    );
    let first = &inspection.graph.nodes["first"];
    assert_eq!(first.kind, "core.set");
    assert_eq!(first.operation, Some(serde_json::json!("total")));
    assert_eq!(first.inputs["value"].ty.to_string(), "core.int");
    assert_eq!(first.outputs["value"].to_string(), "core.int");
    assert_eq!(inspection.graph.nodes["second"].after.len(), 1);
    // A node of an unknown type is listed with what the file says.
    let unknown = &inspection.graph.nodes["odd-one"];
    assert_eq!(unknown.kind, "missing.node");
    assert!(unknown.inputs.is_empty() && unknown.capabilities.is_none());
    assert_eq!(inspection.subgraphs["bump"].graph.inputs.len(), 1);

    // A limit shortens the lists, not the facts.
    let limited = inspect(&workflow, &registry, Some(1)).unwrap();
    assert_eq!(
        (limited.graph.nodes.len(), limited.graph.nodes_omitted),
        (1, 2)
    );
    assert_eq!(limited.counts, inspection.counts);
    assert_eq!(limited.diagnostics, inspection.diagnostics);

    // The same workflow gives the same description, byte for byte.
    let again = inspect(&Workflow::from_json(COUNTER).unwrap(), &registry, None).unwrap();
    assert_eq!(
        serde_json::to_string(&again).unwrap(),
        serde_json::to_string(&inspection).unwrap()
    );
}

#[test]
fn the_compact_projection_says_what_is_computed_in_one_line_per_thing() {
    let workflow = Workflow::from_json(COUNTER).unwrap();
    assert_eq!(
        compact(&workflow),
        r#"workflow "Counter"
in by: core.int = 1
state total: core.int = 0
first = set total(value={total + @by})
odd-one = missing.node(x="a \"b\"")
second = set total(value=$first.value) after first
out total: core.int = $second.value
subgraph bump
  in from: core.int
  let next: core.int = {@from + 1}
"#
    );
    // Smaller than the file even without its whitespace.
    let inspection = inspect(&workflow, &Registry::with_core().unwrap(), None).unwrap();
    assert_eq!(inspection.sizes.compact, compact(&workflow).len());
    assert_eq!(
        inspection.sizes.canonical,
        workflow.to_json().unwrap().len()
    );
    assert!(inspection.sizes.compact * 2 < inspection.sizes.canonical_minified);
}

#[test]
fn the_content_hash_follows_the_meaning_of_the_file_not_its_formatting() {
    let workflow = Workflow::from_json(COUNTER).unwrap();
    let hash = content_hash(&workflow).unwrap();
    assert!(hash.starts_with("fnv1a64:") && hash.len() == 24);
    // Written out and read back, with other whitespace: the same.
    let minified: serde_json::Value = serde_json::from_str(&workflow.to_json().unwrap()).unwrap();
    let reread = Workflow::from_json(&minified.to_string()).unwrap();
    assert_eq!(content_hash(&reread).unwrap(), hash);
    // Any change of content: another.
    let mut changed = workflow.clone();
    changed.description.push('!');
    assert_ne!(content_hash(&changed).unwrap(), hash);
}
