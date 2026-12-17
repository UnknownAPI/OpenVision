//! Transactions, patches and refactorings through the session.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use ov_core::{InterfaceId, NodeId, Registry, SubgraphId, Value, VariableId};
use ov_engine::{Binding, NodeKind, RunStatus, Validity};
use ov_session::{
    EditCommand, EditError, LayoutUpdate, Patch, PatchError, Position, Session, SessionError,
    ValidationPolicy,
};
use serde_json::json;

fn session() -> Session {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_ext_example::ExampleExtension).unwrap();
    Session::new(Arc::new(registry))
}

fn command(value: serde_json::Value) -> EditCommand {
    serde_json::from_value(value).unwrap()
}

fn node(id: &str) -> NodeId {
    NodeId::new(id).unwrap()
}

fn sub(id: &str) -> SubgraphId {
    SubgraphId::new(id).unwrap()
}

fn patch(value: serde_json::Value) -> Patch {
    Patch::from_json(&value.to_string()).unwrap()
}

fn float(run: &ov_session::RunView, id: &str) -> f64 {
    let published = &run.report.outputs[&InterfaceId::new(id).unwrap()];
    assert_eq!(published.validity, Validity::Valid, "output `{id}`");
    match published.value.clone().unwrap() {
        Value::Float(value) => value,
        other => panic!("{other:?}"),
    }
}

/// `scale = x * gain`, `offset = scale + 1`, `shifted = (scale + gain + x)
/// + offset`, read by `check` and `report`, with an order from `first` and
/// to `last`.
fn measuring() -> Session {
    let mut s = session();
    let add = |id: &str, ty: &str, inputs: serde_json::Value, after: serde_json::Value| {
        command(json!({"op": "insert_node", "id": id, "position": null,
            "node": {"type": ty, "type_version": 1, "inputs": inputs, "after": after}}))
    };
    s.transact(
        None,
        vec![
            command(json!({"op": "set_workflow_input", "id": "x",
                           "input": {"type": "core.float", "default": 3.0, "description": "The measured value."}})),
            command(json!({"op": "set_variable", "id": "gain",
                           "variable": {"type": "core.float", "scope": "configuration", "value": 2.0}})),
            add("first", "std.value.identity", json!({"value": {"const": 0.0}}), json!([])),
            add("scale", "std.math.multiply",
                json!({"a": {"input": "x"}, "b": {"variable": "gain"}}), json!(["first"])),
            add("offset", "std.math.add",
                json!({"a": {"connection": {"node": "scale", "port": "result"}}, "b": {"const": 1.0}}), json!([])),
            add("shifted", "std.math.add",
                json!({"a": {"expression": "$scale.result + gain + @x"},
                       "b": {"connection": {"node": "offset", "port": "result"}}}), json!([])),
            add("check", "std.math.greater_than",
                json!({"a": {"connection": {"node": "shifted", "port": "result"}}, "b": {"const": 5.0}}), json!([])),
            add("report", "std.value.identity",
                json!({"value": {"expression": "$offset.result * 2.0"}}), json!([])),
            add("last", "std.value.identity", json!({"value": {"const": 1.0}}), json!(["shifted"])),
            command(json!({"op": "set_workflow_output", "id": "ok",
                "output": {"type": "core.bool", "source": {"node": "check", "port": "result"}}})),
            command(json!({"op": "set_workflow_output", "id": "shifted",
                "output": {"type": "core.float", "source": {"node": "shifted", "port": "result"}}})),
            command(json!({"op": "set_workflow_output", "id": "twice",
                "output": {"type": "core.float", "source": {"node": "report", "port": "result"}}})),
        ],
    )
    .unwrap();
    assert_eq!(s.diagnostics(), []);
    s
}

fn extract(nodes: &[&str], subgraph: &str) -> EditCommand {
    command(
        json!({"op": "extract_subgraph", "nodes": nodes, "subgraph": subgraph,
                   "name": "Prepare"}),
    )
}

#[test]
fn nodes_are_extracted_into_a_subgraph_and_everything_is_reconnected() {
    let mut s = measuring();
    for (id, x, y) in [
        ("scale", 100.0, 40.0),
        ("offset", 300.0, 90.0),
        ("shifted", 500.0, 60.0),
    ] {
        s.update_layout(LayoutUpdate::MoveNodes {
            positions: [(node(id), Position { x, y })].into(),
        });
    }
    let before = s.run().unwrap();
    let (shifted, twice) = (float(&before, "shifted"), float(&before, "twice"));
    assert_eq!((shifted, twice), (18.0, 14.0));
    let original = s.workflow().clone();
    let revision = s.revision();

    s.apply(extract(&["scale", "offset", "shifted"], "prepare"))
        .unwrap();
    assert_eq!(s.revision(), revision + 1);
    assert_eq!(s.diagnostics(), [], "the result is valid");

    // A reusable definition: what the nodes read from outside is its
    // inputs, one per source, with the declared types and descriptions.
    let workflow = s.workflow();
    let prepare = &workflow.subgraphs[&sub("prepare")];
    assert_eq!(prepare.name, "Prepare");
    let inputs: Vec<(String, String)> = prepare
        .inputs
        .iter()
        .map(|(id, input)| (id.to_string(), input.ty.to_string()))
        .collect();
    assert_eq!(
        inputs,
        [
            ("gain".into(), "core.float".into()),
            ("x".into(), "core.float".into())
        ]
    );
    assert_eq!(
        prepare.inputs[&InterfaceId::new("x").unwrap()].description,
        "The measured value."
    );
    // What is read from them outside is its outputs.
    let outputs: Vec<(String, String, String)> = prepare
        .outputs
        .iter()
        .map(|(id, output)| {
            (
                id.to_string(),
                output.source.node.to_string(),
                output.ty.to_string(),
            )
        })
        .collect();
    assert_eq!(
        outputs,
        [
            ("offset_result".into(), "offset".into(), "core.float".into()),
            ("result".into(), "shifted".into(), "core.float".into()),
        ]
    );
    // The nodes keep their identifiers and their connections to each
    // other; bindings and expressions read the new inputs.
    assert_eq!(
        prepare
            .nodes
            .keys()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        ["offset", "scale", "shifted"]
    );
    let scale = &prepare.nodes[&node("scale")];
    assert_eq!(
        scale.inputs["a"],
        Binding::Input(InterfaceId::new("x").unwrap())
    );
    assert_eq!(
        scale.inputs["b"],
        Binding::Input(InterfaceId::new("gain").unwrap())
    );
    assert!(
        scale.after.is_empty(),
        "the order from outside moved to the call"
    );
    let inner = &prepare.nodes[&node("shifted")];
    assert_eq!(
        inner.inputs["a"],
        Binding::Expression("$scale.result + @gain + @x".into())
    );
    assert_eq!(
        inner.inputs["b"],
        Binding::Connection {
            node: node("offset"),
            port: "result".parse().unwrap()
        }
    );

    // One call in their place, bound to the original sources.
    assert_eq!(
        workflow
            .nodes
            .keys()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        ["check", "first", "last", "prepare", "report"]
    );
    let call = &workflow.nodes[&node("prepare")];
    assert!(matches!(&call.kind, NodeKind::Call { subgraph } if *subgraph == sub("prepare")));
    assert_eq!(
        call.inputs["x"],
        Binding::Input(InterfaceId::new("x").unwrap())
    );
    assert_eq!(
        call.inputs["gain"],
        Binding::Variable(VariableId::new("gain").unwrap())
    );
    assert_eq!(call.after, [node("first")].into());
    // Readers outside: a connection, an expression, an ordering and a
    // published output.
    assert_eq!(
        workflow.nodes[&node("check")].inputs["a"],
        Binding::Connection {
            node: node("prepare"),
            port: "result".parse().unwrap()
        }
    );
    assert_eq!(
        workflow.nodes[&node("report")].inputs["value"],
        Binding::Expression("$prepare.offset_result * 2.0".into())
    );
    assert_eq!(
        workflow.nodes[&node("last")].after,
        [node("prepare")].into()
    );
    assert_eq!(
        workflow.outputs[&InterfaceId::new("shifted").unwrap()]
            .source
            .node,
        node("prepare")
    );

    // The same results.
    let after = s.run().unwrap();
    assert_eq!(after.report.status, RunStatus::Completed);
    assert_eq!(
        (float(&after, "shifted"), float(&after, "twice")),
        (shifted, twice)
    );

    // The call is where the nodes were, and they keep their arrangement.
    let layout = s.layout();
    assert_eq!(
        (
            layout.nodes[&node("prepare")].x,
            layout.nodes[&node("prepare")].y
        ),
        (100, 40)
    );
    let inside = &layout.subgraphs[&sub("prepare")].nodes;
    assert_eq!((inside[&node("scale")].x, inside[&node("scale")].y), (0, 0));
    assert_eq!(
        (inside[&node("shifted")].x, inside[&node("shifted")].y),
        (400, 20)
    );

    // One undo step restores the workflow exactly; redo extracts again.
    let extracted = s.workflow().clone();
    s.undo().unwrap();
    assert_eq!(*s.workflow(), original);
    assert_eq!(s.layout().nodes[&node("offset")].x, 300, "where it was");
    s.redo().unwrap();
    assert_eq!(*s.workflow(), extracted);

    // Extraction works inside a subgraph as well.
    s.apply(command(
        json!({"op": "extract_subgraph", "nodes": ["scale"], "subgraph": "scaling",
                           "node": "scaled", "within": "prepare"}),
    ))
    .unwrap();
    assert_eq!(s.diagnostics(), []);
    let prepare = &s.workflow().subgraphs[&sub("prepare")];
    assert!(prepare.nodes.contains_key(&node("scaled")));
    assert_eq!(
        prepare.nodes[&node("shifted")].inputs["a"],
        Binding::Expression("$scaled.result + @gain + @x".into())
    );
    let again = s.run().unwrap();
    assert_eq!(
        (float(&again, "shifted"), float(&again, "twice")),
        (shifted, twice)
    );
}

#[test]
fn an_extraction_that_would_not_be_equivalent_changes_nothing() {
    let mut s = measuring();
    s.apply(command(json!({"op": "set_variable", "id": "count",
                           "variable": {"type": "core.int", "scope": "state", "value": 0}})))
        .unwrap();
    s.apply(command(
        json!({"op": "insert_node", "id": "bump", "position": null,
        "node": {"set": "count", "inputs": {"value": {"expression": "count + 1"}}}}),
    ))
    .unwrap();
    let original = s.workflow().clone();
    let revision = s.revision();
    let refused = |s: &mut Session, edit: EditCommand| match s.apply(edit) {
        Err(SessionError::Edit(error)) => error,
        other => panic!("{other:?}"),
    };

    // `offset` lies between `scale` and `shifted`.
    let error = refused(&mut s, extract(&["scale", "shifted"], "prepare"));
    assert_eq!(error.code(), "not-extractable");
    assert!(error.to_string().contains("lies between"), "{error}");
    // State belongs to the graph that declares it.
    let error = refused(&mut s, extract(&["bump"], "prepare"));
    assert!(
        error.to_string().contains("state variable `count`"),
        "{error}"
    );
    assert_eq!(
        refused(&mut s, extract(&[], "prepare")).code(),
        "not-extractable"
    );
    assert_eq!(
        refused(&mut s, extract(&["scale", "nowhere"], "prepare")),
        EditError::UnknownNode(node("nowhere"))
    );
    // The id of the call must be free unless a selected node gives it up.
    let taken = command(json!({"op": "extract_subgraph", "nodes": ["scale"],
                               "subgraph": "prepare", "node": "check"}));
    assert_eq!(
        refused(&mut s, taken),
        EditError::DuplicateNode(node("check"))
    );

    assert_eq!(*s.workflow(), original);
    assert_eq!(s.revision(), revision);

    // An existing subgraph is never overwritten.
    s.apply(extract(&["scale"], "prepare")).unwrap();
    assert_eq!(
        refused(&mut s, extract(&["offset"], "prepare")),
        EditError::DuplicateSubgraph(sub("prepare"))
    );
}

#[test]
fn a_node_is_renamed_everywhere_it_is_named() {
    let mut s = measuring();
    let before = s.run().unwrap();
    let place = s.layout().nodes[&node("scale")];

    s.apply(command(
        json!({"op": "rename_node", "node": "scale", "to": "gain_stage"}),
    ))
    .unwrap();
    assert_eq!(s.diagnostics(), []);
    let workflow = s.workflow();
    assert!(!workflow.nodes.contains_key(&node("scale")));
    // A connection, an expression and an `after` list named it; so did nothing else.
    assert_eq!(
        workflow.nodes[&node("offset")].inputs["a"],
        Binding::Connection {
            node: node("gain_stage"),
            port: ov_core::PortId::new("result").unwrap()
        }
    );
    assert_eq!(
        workflow.nodes[&node("shifted")].inputs["a"],
        Binding::Expression("$gain_stage.result + gain + @x".into())
    );
    assert!(
        workflow.nodes[&node("gain_stage")]
            .after
            .contains(&node("first"))
    );
    // It keeps its place on the canvas, and the run is the same.
    assert_eq!(s.layout().nodes[&node("gain_stage")], place);
    let after = s.run().unwrap();
    assert_eq!(float(&after, "shifted"), float(&before, "shifted"));

    // What runs after it, and the outputs it publishes, follow too.
    s.apply(command(
        json!({"op": "rename_node", "node": "shifted", "to": "moved"}),
    ))
    .unwrap();
    let workflow = s.workflow();
    assert!(workflow.nodes[&node("last")].after.contains(&node("moved")));
    assert_eq!(
        workflow.outputs[&InterfaceId::new("shifted").unwrap()]
            .source
            .node,
        node("moved")
    );
    assert_eq!(s.diagnostics(), []);

    // One undo step each.
    s.undo().unwrap();
    assert!(s.workflow().nodes.contains_key(&node("shifted")));
    s.undo().unwrap();
    assert!(s.workflow().nodes.contains_key(&node("scale")));
    assert_eq!(s.layout().nodes[&node("scale")], place);

    let error = s
        .apply(command(
            json!({"op": "rename_node", "node": "scale", "to": "offset"}),
        ))
        .unwrap_err();
    assert!(
        matches!(error, SessionError::Edit(EditError::DuplicateNode(_))),
        "{error}"
    );
    let error = s
        .apply(command(
            json!({"op": "rename_node", "node": "nothing", "to": "x"}),
        ))
        .unwrap_err();
    assert!(
        matches!(error, SessionError::Edit(EditError::UnknownNode(_))),
        "{error}"
    );
}

#[test]
fn a_node_inside_a_subgraph_is_renamed_there() {
    let mut s = measuring();
    s.apply(extract(&["offset", "report"], "prepare")).unwrap();
    s.apply(command(json!({"op": "within", "subgraph": "prepare",
        "command": {"op": "rename_node", "node": "offset", "to": "plus_one"}})))
        .unwrap();
    assert_eq!(s.diagnostics(), []);
    let inside = &s.workflow().subgraphs[&sub("prepare")];
    assert!(inside.nodes.contains_key(&node("plus_one")));
    assert_eq!(
        inside.nodes[&node("report")].inputs["value"],
        Binding::Expression("$plus_one.result * 2.0".into())
    );
}

#[test]
fn a_variable_is_renamed_everywhere_it_is_named() {
    let mut s = measuring();
    s.transact(
        None,
        vec![
            command(json!({"op": "set_variable", "id": "doubled", "variable": {
                "type": "core.float", "scope": "execution", "source": {"expression": "gain * 2.0"}}})),
            command(json!({"op": "set_variable", "id": "count",
                           "variable": {"type": "core.int", "scope": "state", "value": 0}})),
            command(json!({"op": "insert_node", "id": "bump", "position": null,
                "node": {"set": "count", "inputs": {"value": {"expression": "count + 1"}}}})),
        ],
    )
    .unwrap();
    s.update_layout(LayoutUpdate::SetRunVariable {
        id: VariableId::new("gain").unwrap(),
        value: Some(ov_core::Literal::Float(4.0)),
    });
    let before = float(&s.run().unwrap(), "shifted");

    s.transact(
        None,
        vec![
            command(json!({"op": "rename_variable", "id": "gain", "to": "factor"})),
            command(json!({"op": "rename_variable", "id": "count", "to": "steps"})),
        ],
    )
    .unwrap();
    assert_eq!(s.diagnostics(), []);
    let workflow = s.workflow();
    assert!(
        !workflow
            .variables
            .contains_key(&VariableId::new("gain").unwrap())
    );
    assert_eq!(
        workflow.nodes[&node("scale")].inputs["b"],
        Binding::Variable(VariableId::new("factor").unwrap())
    );
    assert_eq!(
        workflow.nodes[&node("shifted")].inputs["a"],
        Binding::Expression("$scale.result + factor + @x".into())
    );
    assert_eq!(
        workflow.variables[&VariableId::new("doubled").unwrap()].source,
        Some(Binding::Expression("factor * 2.0".into()))
    );
    let bump = &workflow.nodes[&node("bump")];
    assert!(matches!(&bump.kind, NodeKind::Set { variable } if variable.as_str() == "steps"));
    assert_eq!(
        bump.inputs["value"],
        Binding::Expression("steps + 1".into())
    );
    // The value the editor runs with follows the variable.
    assert_eq!(float(&s.run().unwrap(), "shifted"), before);

    let error = s
        .apply(command(
            json!({"op": "rename_variable", "id": "factor", "to": "steps"}),
        ))
        .unwrap_err();
    assert!(
        matches!(error, SessionError::Edit(EditError::DuplicateVariable(_))),
        "{error}"
    );
    let error = s
        .apply(command(
            json!({"op": "rename_variable", "id": "gain", "to": "g"}),
        ))
        .unwrap_err();
    assert!(
        matches!(error, SessionError::Edit(EditError::UnknownVariable(_))),
        "{error}"
    );
}

/// Two nodes created without ids, connected to each other and published.
fn building(policy: &str) -> serde_json::Value {
    json!({
        "format": "openvision.patch", "format_version": 1, "policy": policy,
        "description": "x * 2 + 1",
        "operations": [
            {"op": "set_workflow_input", "id": "x", "input": {"type": "core.float", "default": 3.0}},
            {"op": "add_node", "node_type": "std.math.multiply", "id": null, "position": null, "ref": "product"},
            {"op": "add_node", "node_type": "std.math.add", "id": null, "position": null, "ref": "sum"},
            {"op": "set_binding", "node": {"$ref": "product"}, "port": "a", "binding": {"input": "x"}},
            {"op": "set_binding", "node": {"$ref": "product"}, "port": "b", "binding": {"const": 2.0}},
            {"op": "connect", "from_node": {"$ref": "product"}, "from_port": "result",
             "to_node": {"$ref": "sum"}, "to_port": "a"},
            {"op": "set_binding", "node": {"$ref": "sum"}, "port": "b", "binding": {"const": 1.0}},
            {"op": "set_workflow_output", "id": "y",
             "output": {"type": "core.float", "source": {"node": {"$ref": "sum"}, "port": "result"}}}
        ]
    })
}

fn taken() -> EditCommand {
    command(
        json!({"op": "insert_node", "id": null, "position": null, "node": {
        "type": "std.math.add", "type_version": 1,
        "inputs": {"a": {"const": 1.0}, "b": {"const": 1.0}}}}),
    )
}

#[test]
fn a_patch_creates_and_connects_nodes_without_knowing_their_ids() {
    let mut s = session();
    // A node that takes the id the patch would otherwise get.
    s.apply(taken()).unwrap();
    let revision = s.revision();
    let mut request = patch(building("executable"));
    request.expected_revision = Some(revision);

    // A dry run reports everything and changes nothing.
    let before = serde_json::to_value(s.state()).unwrap();
    let dry = s.check_patch(&request).unwrap();
    assert!(dry.dry_run && !dry.applied && dry.changed && dry.executable);
    assert_eq!(
        (dry.revision_before, dry.revision),
        (revision, revision + 1)
    );
    assert_eq!(
        dry.resolved,
        [
            ("product".to_owned(), "multiply".to_owned()),
            ("sum".to_owned(), "add_2".to_owned())
        ]
        .into()
    );
    assert_eq!(dry.changes.nodes_added, ["add_2", "multiply"]);
    assert_eq!(dry.changes.inputs_changed, [InterfaceId::new("x").unwrap()]);
    assert_eq!(
        dry.changes.outputs_changed,
        [InterfaceId::new("y").unwrap()]
    );
    assert_eq!(dry.changes.affected, ["add_2", "multiply"]);
    assert_eq!(
        serde_json::to_value(s.state()).unwrap(),
        before,
        "nothing changed"
    );
    assert_eq!(s.revision(), revision);

    // Applying gives what the dry run announced.
    let applied = s.apply_patch(&request).unwrap();
    assert!(applied.applied && !applied.dry_run);
    assert_eq!(applied.resolved, dry.resolved);
    assert_eq!(applied.changes, dry.changes);
    assert_eq!(applied.diagnostics, dry.diagnostics);
    assert_eq!(s.revision(), dry.revision);
    assert_eq!(float(&s.run().unwrap(), "y"), 7.0);

    // The patch was written against the revision before: it is now stale.
    let error = s.apply_patch(&request).unwrap_err();
    assert_eq!(
        error,
        PatchError::StaleRevision {
            expected: revision,
            actual: revision + 1
        }
    );
    assert_eq!(error.code(), "stale-revision");
    assert_eq!(
        s.check_patch(&request).unwrap_err().code(),
        "stale-revision"
    );

    // The same check by content, for workflows that have no revision.
    let mut by_content = patch(building("structural"));
    by_content.expected_content_hash = Some(applied.content_hash_before.clone());
    let error = s.check_patch(&by_content).unwrap_err();
    assert_eq!(error.code(), "stale-content");
    assert_eq!(
        applied.content_hash,
        ov_engine::content_hash(s.workflow()).unwrap()
    );
    assert_ne!(applied.content_hash, applied.content_hash_before);
    by_content.expected_content_hash = Some(applied.content_hash.clone());
    assert!(s.check_patch(&by_content).is_ok());

    // One undo step for the whole patch, and redo brings it back.
    let patched = s.workflow().clone();
    s.undo().unwrap();
    assert_eq!(s.workflow().nodes.len(), 1);
    assert!(s.workflow().inputs.is_empty());
    s.redo().unwrap();
    assert_eq!(*s.workflow(), patched);

    // The same patch on the same document gives the same file.
    let mut other = session();
    other.apply(taken()).unwrap();
    other.apply_patch(&patch(building("executable"))).unwrap();
    assert_eq!(
        other.workflow().to_json().unwrap(),
        s.workflow().to_json().unwrap()
    );
}

#[test]
fn a_patch_that_fails_leaves_the_document_unchanged() {
    let mut s = measuring();
    let original = s.workflow().clone();
    let (revision, state) = (s.revision(), serde_json::to_value(s.state()).unwrap());
    let refused = |s: &mut Session, operations: serde_json::Value| {
        let request = patch(json!({"format": "openvision.patch", "format_version": 1,
                                   "policy": "structural", "operations": operations}));
        let checked = s.check_patch(&request).unwrap_err();
        let applied = s.apply_patch(&request).unwrap_err();
        assert_eq!(checked, applied, "a dry run fails like the real one");
        applied
    };

    // The third operation is rejected after two that were accepted.
    let error = refused(
        &mut s,
        json!([
            {"op": "add_node", "node_type": "std.math.add", "id": "extra", "position": null},
            {"op": "remove_nodes", "nodes": ["report"]},
            {"op": "connect", "from_node": "nowhere", "from_port": "result", "to_node": "extra", "to_port": "a"}
        ]),
    );
    assert_eq!(
        error,
        PatchError::Rejected {
            operation: 2,
            source: EditError::UnknownNode(node("nowhere"))
        }
    );
    let view = error.view();
    assert_eq!(
        (view.code.as_str(), view.operation, view.reason.as_deref()),
        ("operation-rejected", Some(2), Some("unknown-node"))
    );

    let error = refused(
        &mut s,
        json!([
            {"op": "connect", "from_node": {"$ref": "later"}, "from_port": "result", "to_node": "check", "to_port": "a"}
        ]),
    );
    assert_eq!(error.code(), "unknown-reference");
    let error = refused(
        &mut s,
        json!([
            {"op": "add_node", "node_type": "std.math.add", "id": null, "position": null, "ref": "a"},
            {"op": "add_node", "node_type": "std.math.add", "id": null, "position": null, "ref": "a"}
        ]),
    );
    assert_eq!(
        (error.code(), error.operation()),
        ("duplicate-reference", Some(1))
    );
    let error = refused(
        &mut s,
        json!([{"op": "remove_nodes", "nodes": ["report"], "ref": "gone"}]),
    );
    assert_eq!(error.code(), "nothing-to-reference");
    let error = refused(
        &mut s,
        json!([{"op": "add_node", "node_type": "std.math.add", "id": null,
                                        "position": null, "ref": "Not A Name"}]),
    );
    assert_eq!(error.code(), "invalid-reference-name");
    let error = refused(&mut s, json!([{"op": "paint_node", "node": "check"}]));
    assert_eq!(
        (error.code(), error.operation()),
        ("invalid-operation", Some(0))
    );

    assert_eq!(*s.workflow(), original);
    assert_eq!(s.revision(), revision);
    assert_eq!(serde_json::to_value(s.state()).unwrap(), state);
    assert!(matches!(s.redo(), Err(SessionError::NothingToRedo)));

    // Documents that are not patches of this version.
    let text = |value: serde_json::Value| Patch::from_json(&value.to_string()).unwrap_err().code();
    assert_eq!(
        text(json!({"format": "openvision.workflow", "format_version": 3})),
        "wrong-format"
    );
    assert_eq!(
        text(
            json!({"format": "openvision.patch", "format_version": 2, "policy": "structural",
                           "operations": []})
        ),
        "unsupported-version"
    );
    // The policy is never assumed.
    assert_eq!(
        text(json!({"format": "openvision.patch", "format_version": 1, "operations": []})),
        "invalid-patch"
    );
    assert_eq!(Patch::from_json("{").unwrap_err().code(), "invalid-patch");
}

#[test]
fn a_draft_is_accepted_structurally_and_refused_where_it_has_to_run() {
    let mut s = session();
    // `b` of the product stays unbound and has no default.
    let mut draft = building("structural");
    draft["operations"].as_array_mut().unwrap().remove(4);
    let mut strict = draft.clone();
    strict["policy"] = json!("executable");

    let error = s.apply_patch(&patch(strict.clone())).unwrap_err();
    let PatchError::NotExecutable { diagnostics } = &error else {
        panic!("{error:?}");
    };
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].code, "missing-input");
    assert_eq!(diagnostics[0].location.node, Some(node("multiply")));
    assert_eq!(error.view().diagnostics, *diagnostics);
    assert!(s.workflow().nodes.is_empty(), "nothing was committed");
    assert_eq!(s.revision(), 0);

    // As a draft it is committed, and says that it cannot run.
    let outcome = s.apply_patch(&patch(draft)).unwrap();
    assert!(outcome.applied && !outcome.executable);
    assert_eq!(outcome.diagnostics.len(), 1);
    assert!(matches!(s.run(), Err(SessionError::Invalid { .. })));

    // Completing it satisfies the strict policy.
    let complete = patch(
        json!({"format": "openvision.patch", "format_version": 1, "policy": "executable",
        "expected_revision": outcome.revision,
        "operations": [{"op": "set_binding", "node": "multiply", "port": "b", "binding": {"const": 2.0}}]}),
    );
    let outcome = s.apply_patch(&complete).unwrap();
    assert!(outcome.executable);
    assert_eq!(outcome.changes.nodes_changed, ["multiply"]);
    // What depends on the changed node is affected too.
    assert_eq!(outcome.changes.affected, ["add", "multiply"]);
    assert_eq!(float(&s.run().unwrap(), "y"), 7.0);

    // A patch that changes nothing is accepted and is no revision.
    let revision = s.revision();
    let outcome = s.apply_patch(&complete_without_revision()).unwrap();
    assert!(!outcome.changed && !outcome.applied);
    assert_eq!((outcome.revision, s.revision()), (revision, revision));
}

fn complete_without_revision() -> Patch {
    Patch::of(
        ValidationPolicy::Executable,
        &[command(
            json!({"op": "set_binding", "node": "multiply", "port": "b", "binding": {"const": 2.0}}),
        )],
    )
}

#[test]
fn a_patch_refers_to_the_subgraphs_an_operation_creates_and_reports_what_it_affects() {
    let mut s = measuring();
    let request = patch(json!({
        "format": "openvision.patch", "format_version": 1, "policy": "executable",
        "operations": [
            {"op": "add_operation", "operation": "try", "within": null, "id": null, "position": null, "ref": "guard"},
            {"op": "within", "subgraph": {"$ref": "guard.body"}, "command":
                {"op": "set_workflow_input", "id": "value", "input": {"type": "core.float"}}},
            {"op": "within", "subgraph": {"$ref": "guard.body"}, "command":
                {"op": "insert_node", "id": "root", "position": null, "node": {
                    "type": "std.control.require", "type_version": 1, "inputs": {
                        "condition": {"expression": "@value >= 0.0"}, "value": {"input": "value"},
                        "message": {"const": "negative"}}}}},
            {"op": "within", "subgraph": {"$ref": "guard.body"}, "command":
                {"op": "set_workflow_output", "id": "value",
                 "output": {"type": "core.float", "source": {"node": "root", "port": "value"}}}},
            {"op": "within", "subgraph": {"$ref": "guard.fallback"}, "command":
                {"op": "insert_node", "id": "zero", "position": null, "node": {
                    "type": "std.value.identity", "type_version": 1, "inputs": {"value": {"const": 0.0}}}}},
            {"op": "within", "subgraph": {"$ref": "guard.fallback"}, "command":
                {"op": "set_workflow_output", "id": "value",
                 "output": {"type": "core.float", "source": {"node": "zero", "port": "result"}}}},
            {"op": "set_binding", "node": {"$ref": "guard"}, "port": "value",
             "binding": {"connection": {"node": "scale", "port": "result"}}},
            {"op": "set_binding", "node": "offset", "port": "a",
             "binding": {"connection": {"node": {"$ref": "guard"}, "port": "value"}}},
            {"op": "extract_subgraph", "nodes": ["check"], "subgraph": "judge", "ref": "judged"}
        ]
    }));
    let outcome = s.apply_patch(&request).unwrap();
    assert_eq!(
        outcome.resolved,
        [
            ("guard".to_owned(), "try".to_owned()),
            ("guard.body".to_owned(), "try_body".to_owned()),
            ("guard.fallback".to_owned(), "try_fallback".to_owned()),
            ("judged".to_owned(), "judge".to_owned()),
        ]
        .into()
    );
    let changes = &outcome.changes;
    assert_eq!(
        changes.nodes_added,
        [
            "judge",
            "judge/check",
            "try",
            "try_body/root",
            "try_fallback/zero"
        ]
    );
    assert_eq!(changes.nodes_removed, ["check"]);
    assert_eq!(changes.nodes_changed, ["offset"]);
    assert_eq!(
        changes.subgraphs_added,
        [sub("judge"), sub("try_body"), sub("try_fallback")]
    );
    // `scale`, `first` and `last`'s own value are as before; everything
    // downstream of the new node is not.
    assert_eq!(
        changes.affected,
        [
            "judge",
            "judge/check",
            "last",
            "offset",
            "report",
            "shifted",
            "try",
            "try_body/root",
            "try_fallback/zero"
        ]
    );
    assert_eq!(float(&s.run().unwrap(), "shifted"), 18.0);

    // A later change inside a subgraph affects the nodes that run it.
    let inside = patch(
        json!({"format": "openvision.patch", "format_version": 1, "policy": "executable",
        "operations": [{"op": "within", "subgraph": "try_fallback", "command":
            {"op": "set_binding", "node": "zero", "port": "value", "binding": {"const": 1.0}}}]}),
    );
    let outcome = s.check_patch(&inside).unwrap();
    assert_eq!(outcome.changes.subgraphs_changed, [sub("try_fallback")]);
    assert_eq!(outcome.changes.nodes_changed, ["try_fallback/zero"]);
    assert_eq!(
        outcome.changes.affected,
        [
            "judge",
            "last",
            "offset",
            "report",
            "shifted",
            "try",
            "try_fallback/zero"
        ]
    );
}

#[test]
fn what_a_patch_would_change_is_said_with_both_sides_and_changes_nothing() {
    let mut s = session();
    s.apply(taken()).unwrap();
    let revision = s.revision();
    let before = serde_json::to_value(s.state()).unwrap();
    let mut request = patch(json!({
        "format": "openvision.patch", "format_version": 1, "policy": "structural",
        "operations": [
            {"op": "set_binding", "node": "add", "port": "b", "binding": {"const": 5.0}}
        ]
    }));
    request.expected_revision = Some(revision);
    let changes = s.patch_changes(&request).unwrap();
    assert_eq!(changes.revision, revision);
    assert!(!changes.same_meaning);
    let text = serde_json::to_string(&changes).unwrap();
    assert!(text.contains("add"), "{text}");
    assert!(!changes.changes.is_empty());
    // Nothing changed.
    assert_eq!(serde_json::to_value(s.state()).unwrap(), before);
    // A stale patch is refused like any other.
    request.expected_revision = Some(revision + 7);
    assert!(matches!(
        s.patch_changes(&request).unwrap_err(),
        PatchError::StaleRevision { .. }
    ));
}
