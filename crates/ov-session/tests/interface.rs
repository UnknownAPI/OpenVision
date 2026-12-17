//! Order, sections and names of the inputs and outputs of a workflow and of
//! its functions.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use ov_core::{InterfaceId, Literal, NodeId, Registry, SubgraphId, Value};
use ov_engine::{Binding, Interface, RunStatus, Workflow};
use ov_session::{
    ChangedPart, EditCommand, EditError, LayoutUpdate, Session, SessionError, compare_workflows,
};
use serde_json::{Value as Json, json};

fn registry() -> Arc<Registry> {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    Arc::new(registry)
}

/// `part` is a function of two inputs, called by `one`, run for every item
/// of a list by `each`, and by both branches of `choose` beside `other`.
fn workflow() -> Workflow {
    let add = |a: Json, b: Json| json!({"type": "std.math.add", "type_version": 1, "inputs": {"a": a, "b": b}});
    let source = |node: &str, port: &str| json!({"type": "core.float", "source": {"node": node, "port": port}});
    let document = json!({
        "format": "openvision.workflow", "format_version": 5, "name": "Arranged",
        "inputs": {
            "alpha": {"type": "core.float", "default": 1.0},
            "beta": {"type": "core.float", "default": 10.0},
            "gamma": {"type": "core.float", "default": 100.0},
            "yes": {"type": "core.bool", "default": true},
        },
        "variables": {"twice": {"type": "core.float", "scope": "execution", "source": {"expression": "@beta * 2.0"}}},
        "subgraphs": {
            "part": {
                "inputs": {"height": {"type": "core.float"}, "offset": {"type": "core.float", "default": 0.5}, "width": {"type": "core.float"}},
                "outputs": {"area": source("sum", "result"), "rest": source("more", "result")},
                "nodes": {
                    "sum": add(json!({"input": "height"}), json!({"expression": "@width * 2.0"})),
                    "more": add(json!({"input": "offset"}), json!({"input": "height"})),
                },
            },
            "other": {
                "inputs": {"height": {"type": "core.float"}},
                "outputs": {"area": source("sum", "result"), "rest": source("sum", "result")},
                "nodes": {"sum": add(json!({"input": "height"}), json!({"const": 1.0}))},
            },
            "total": {
                "inputs": {"item": {"type": "core.float"}, "sum": {"type": "core.float"}},
                "outputs": {"sum": source("next", "result")},
                "nodes": {"next": add(json!({"input": "sum"}), json!({"input": "item"}))},
            },
        },
        "nodes": {
            "one": {"call": "part", "inputs": {"height": {"input": "alpha"}, "width": {"input": "beta"}}},
            "choose": {"if": {"then": "part", "else": "other"}, "inputs": {
                "condition": {"input": "yes"}, "height": {"input": "gamma"}, "width": {"variable": "twice"}}},
            "each": {"for_each": {"body": "total", "item": "item", "carry": ["sum"], "max_iterations": 5}, "inputs": {
                "items": {"const": [1.0, 2.0]}, "sum": {"expression": "$one.area + @alpha"}}},
            "end": add(json!({"connection": {"node": "each", "port": "sum"}}), json!({"expression": "$choose.area + $one.rest"})),
        },
        "outputs": {"answer": source("end", "result"), "first": source("one", "area"), "rest": source("choose", "rest")},
    });
    Workflow::from_json(&document.to_string()).unwrap()
}

fn opened(folder: &str) -> (Session, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("ov-interface-{folder}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("part.ovflow.json");
    workflow().save(&path).unwrap();
    let mut session = Session::new(registry());
    session.open(&path).unwrap();
    assert!(session.state().valid, "{:?}", session.diagnostics());
    (session, path)
}

fn command(value: Json) -> EditCommand {
    serde_json::from_value(value).unwrap()
}

fn within(subgraph: &str, inner: Json) -> EditCommand {
    command(json!({"op": "within", "subgraph": subgraph, "command": inner}))
}

fn name(id: &str) -> InterfaceId {
    InterfaceId::new(id).unwrap()
}

fn answers(session: &mut Session) -> Vec<f64> {
    let run = session.run().unwrap();
    assert_eq!(run.report.status, RunStatus::Completed);
    (run.report.outputs.values())
        .map(|output| match output.value {
            Some(Value::Float(value)) => value,
            ref other => panic!("{other:?}"),
        })
        .collect()
}

fn refused(session: &mut Session, command: EditCommand) -> EditError {
    let before = session.workflow().clone();
    let error = match session.apply(command).unwrap_err() {
        SessionError::Edit(error) => error,
        other => panic!("{other}"),
    };
    assert_eq!(session.workflow(), &before, "nothing changed");
    error
}

#[test]
fn what_is_arranged_is_kept_undone_and_changes_no_result() {
    let (mut session, path) = opened("arranged");
    let original = std::fs::read_to_string(&path).unwrap();
    assert!(
        original.contains("\"format_version\": 5"),
        "an earlier build reads it"
    );
    let before = session.workflow().clone();
    let results = answers(&mut session);
    let order = |s: &Session| -> Vec<(String, bool, Vec<String>)> {
        (s.state().interface.inputs.into_iter())
            .map(|s| {
                (
                    s.title,
                    s.advanced,
                    s.members.iter().map(ToString::to_string).collect(),
                )
            })
            .collect()
    };
    let plain = |ids: &[&str]| ids.iter().map(ToString::to_string).collect::<Vec<_>>();
    assert_eq!(
        order(&session),
        [(
            String::new(),
            false,
            plain(&["alpha", "beta", "gamma", "yes"])
        )]
    );

    session
        .apply(command(json!({"op": "arrange_interface", "interface": {
            "inputs": [{"members": ["gamma", "alpha"]}, {"title": "Limits", "advanced": true, "members": ["beta"]}],
            "outputs": [{"members": ["rest", "answer"]}],
        }})))
        .unwrap();
    // What was not named follows where nothing has a heading.
    let wanted = [
        (String::new(), false, plain(&["gamma", "alpha", "yes"])),
        ("Limits".to_owned(), true, plain(&["beta"])),
    ];
    assert_eq!(order(&session), wanted);
    assert_eq!(
        session.workflow().inputs,
        before.inputs,
        "the declarations are the same"
    );
    assert_eq!(
        session.workflow().nodes,
        before.nodes,
        "and so is every binding"
    );
    assert_eq!(answers(&mut session), results);

    let compared = compare_workflows(&before, session.workflow(), None, &registry());
    assert!(compared.same_meaning);
    let parts: Vec<_> = compared.changes.iter().map(|c| c.part).collect();
    assert_eq!(parts, [ChangedPart::Arrangement]);

    let state = session.state();
    assert!(
        state.results_revision < state.revision,
        "the results still hold"
    );

    session.save(None).unwrap();
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("\"format_version\": 6")
    );
    let mut again = Session::new(registry());
    again.open(&path).unwrap();
    assert_eq!(order(&again), wanted);

    session.undo().unwrap();
    assert_eq!(session.workflow(), &before);
    session.redo().unwrap();
    assert_eq!(order(&session), wanted);
    // Alphabetical again says nothing, and the file is the one it was.
    session
        .apply(command(json!({"op": "arrange_interface", "interface": {
            "inputs": [{"members": ["alpha", "beta", "gamma", "yes"]}]}})))
        .unwrap();
    assert_eq!(session.workflow().interface, Interface::default());
    session.save(None).unwrap();
    // Saving also notes the extensions that are needed.
    let written = std::fs::read_to_string(&path).unwrap();
    assert!(written.contains("\"format_version\": 5"));
    let mut written = Workflow::from_json(&written).unwrap();
    written.requires.clear();
    assert_eq!(written.to_json().unwrap(), original);

    let twice = command(
        json!({"op": "arrange_interface", "interface": {"inputs": [{"members": ["beta", "beta"]}]}}),
    );
    assert_eq!(refused(&mut session, twice).code(), "arranged-twice");
    let unknown = command(
        json!({"op": "arrange_interface", "interface": {"outputs": [{"members": ["beta"]}]}}),
    );
    assert_eq!(refused(&mut session, unknown).code(), "unknown-output");
}

#[test]
fn a_function_gives_its_order_and_sections_to_the_nodes_that_run_it() {
    let (mut session, _) = opened("function");
    let results = answers(&mut session);
    session
        .apply(within("part", json!({"op": "arrange_interface", "interface": {
            "inputs": [{"members": ["width", "height"]}, {"title": "Fine tuning", "advanced": true, "members": ["offset"]}],
            "outputs": [{"members": ["rest", "area"]}]}})))
        .unwrap();
    let state = session.state();
    let ports = |node: &str| {
        let d = &state.definitions[&NodeId::new(node).unwrap()];
        let ins: Vec<_> = d
            .inputs
            .iter()
            .map(|i| (i.id.to_string(), i.group.clone(), i.advanced))
            .collect();
        (
            ins,
            d.outputs
                .iter()
                .map(|o| o.id.to_string())
                .collect::<Vec<_>>(),
        )
    };
    let port = |id: &str, group: &str, advanced| (id.to_owned(), group.to_owned(), advanced);
    let (inputs, outputs) = ports("one");
    assert_eq!(
        inputs,
        [
            port("width", "", false),
            port("height", "", false),
            port("offset", "Fine tuning", true)
        ]
    );
    assert_eq!(outputs, ["rest", "area"]);
    // What belongs to the operation itself stands first.
    let (inputs, _) = ports("choose");
    let first: Vec<_> = inputs.iter().map(|(id, _, _)| id.as_str()).collect();
    assert_eq!(first, ["condition", "width", "height", "offset"]);
    assert!(state.valid, "branches agree by name, whatever their order");
    assert_eq!(answers(&mut session), results);
}

#[test]
fn an_input_is_renamed_wherever_the_workflow_names_it() {
    let (mut session, _) = opened("rename");
    session.update_layout(LayoutUpdate::SetRunInput {
        id: name("beta"),
        value: Some(Literal::Float(20.0)),
    });
    session
        .apply(command(json!({"op": "arrange_interface", "interface": {"inputs": [{"title": "Limits", "members": ["beta"]}]}})))
        .unwrap();
    let results = answers(&mut session);
    session
        .apply(command(
            json!({"op": "rename_workflow_input", "id": "beta", "to": "limit"}),
        ))
        .unwrap();
    assert_eq!(session.diagnostics(), []);
    let w = session.workflow();
    assert_eq!(
        w.nodes[&NodeId::new("one").unwrap()].inputs["width"],
        Binding::Input(name("limit"))
    );
    let twice = w.variables.values().next().unwrap();
    assert_eq!(
        twice.source,
        Some(Binding::Expression("@limit * 2.0".into()))
    );
    assert_eq!(w.interface.inputs[1].members, [name("limit")]);
    assert_eq!(
        answers(&mut session),
        results,
        "it runs with the same value"
    );
    session.undo().unwrap();
    assert_eq!(answers(&mut session), results, "and after undo, too");

    let taken = command(json!({"op": "rename_workflow_input", "id": "beta", "to": "alpha"}));
    assert_eq!(refused(&mut session, taken).code(), "duplicate-interface");
    let unknown = command(json!({"op": "rename_workflow_output", "id": "nothing", "to": "x"}));
    assert_eq!(refused(&mut session, unknown).code(), "unknown-output");
}

#[test]
fn what_runs_a_function_follows_when_its_interface_is_renamed() {
    let (mut session, _) = opened("callers");
    let results = answers(&mut session);
    for (graph, op, id, to) in [
        // Only one of the branches has it: the port goes along.
        ("part", "rename_workflow_input", "width", "breadth"),
        // Both have it: the node keeps the old port for the other branch.
        ("part", "rename_workflow_input", "height", "depth"),
        ("total", "rename_workflow_input", "item", "element"),
        // Carried from run to run, it is an input and an output.
        ("total", "rename_workflow_input", "sum", "so_far"),
    ] {
        session
            .apply(within(graph, json!({"op": op, "id": id, "to": to})))
            .unwrap();
        assert_eq!(session.diagnostics(), [], "{id} to {to}");
        assert_eq!(answers(&mut session), results, "{id} to {to}");
    }
    let nodes = &session.workflow().nodes;
    let bound = |node: &str| {
        let all = nodes[&NodeId::new(node).unwrap()].inputs.keys();
        all.map(ToString::to_string).collect::<Vec<_>>()
    };
    assert_eq!(bound("one"), ["breadth", "depth"]);
    assert_eq!(bound("choose"), ["breadth", "condition", "depth", "height"]);
    assert_eq!(
        nodes[&NodeId::new("end").unwrap()].inputs["a"],
        Binding::Connection {
            node: NodeId::new("each").unwrap(),
            port: ov_core::PortId::new("so_far").unwrap()
        }
    );
    let part = &session.workflow().subgraphs[&SubgraphId::new("part").unwrap()];
    assert!(part.inputs.contains_key(&name("depth")) && !part.inputs.contains_key(&name("height")));

    // Every branch has to give the same outputs, so one alone is refused.
    let alone = within(
        "part",
        json!({"op": "rename_workflow_output", "id": "area", "to": "surface"}),
    );
    assert_eq!(refused(&mut session, alone).code(), "not-renamable");
    // The condition of the node would become the value of the input.
    let clash = within(
        "part",
        json!({"op": "rename_workflow_input", "id": "breadth", "to": "condition"}),
    );
    assert_eq!(refused(&mut session, clash).code(), "not-renamable");
}

#[test]
fn an_output_of_a_function_is_renamed_where_it_is_read() {
    let (mut session, _) = opened("outputs");
    session.apply(command(json!({"op": "set_binding", "node": "end", "port": "b", "binding": {"expression": "$one.area + $one.rest"}}))).unwrap();
    session
        .apply(command(
            json!({"op": "remove_workflow_output", "id": "rest"}),
        ))
        .unwrap();
    session
        .apply(command(json!({"op": "remove_nodes", "nodes": ["choose"]})))
        .unwrap();
    let results = answers(&mut session);
    session
        .apply(within(
            "part",
            json!({"op": "rename_workflow_output", "id": "area", "to": "surface"}),
        ))
        .unwrap();
    assert_eq!(session.diagnostics(), []);
    let w = session.workflow();
    assert_eq!(
        w.nodes[&NodeId::new("end").unwrap()].inputs["b"],
        Binding::Expression("$one.surface + $one.rest".into())
    );
    assert_eq!(w.outputs[&name("first")].source.port.as_str(), "surface");
    assert_eq!(answers(&mut session), results);
}

#[test]
fn arranging_here_and_declaring_there_go_together() {
    let registry = registry();
    let base = workflow();
    let with = |commands: Vec<EditCommand>| {
        let mut session = Session::new(Arc::clone(&registry));
        let folder =
            std::env::temp_dir().join(format!("ov-interface-merge-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("w.ovflow.json");
        base.save(&path).unwrap();
        session.open(&path).unwrap();
        session.transact(None, commands).unwrap();
        session
    };
    let ours = with(vec![command(
        json!({"op": "arrange_interface", "interface": {"inputs": [{"members": ["yes", "gamma"]}]}}),
    )]);
    let theirs = with(vec![command(
        json!({"op": "set_workflow_input", "id": "delta", "input": {"type": "core.float", "default": 2.0}}),
    )]);
    let (a, b) = (ours.workflow().clone(), theirs.workflow().clone());
    let layout = ov_session::Layout::default();
    let sides = ov_session::merge::Sides {
        base: (&base, &layout),
        ours: (&a, &layout),
        theirs: (&b, &layout),
    };
    let view = ov_session::merge::merge_view(&sides, &registry);
    assert!(view.conflicts.is_empty(), "{:?}", view.conflicts);
    let merged = ov_session::merge::resolve(ours, &sides, &registry, &Default::default()).unwrap();
    let order = merged.state().interface.inputs[0]
        .members
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    assert_eq!(order, ["yes", "gamma", "alpha", "beta", "delta"]);
}
