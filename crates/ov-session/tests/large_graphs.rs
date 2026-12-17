//! Connections in graphs as large as the window measures (interaction.mjs):
//! the same chain of additions, the same edits in the same order as a person
//! makes them there, below and above the size where the canvas draws only
//! what is in view.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::Arc;

use ov_core::{NodeId, PortId, Registry};
use ov_session::{EditCommand, LayoutUpdate, Position, Session};
use serde_json::{Value, json};

fn node(id: &str) -> NodeId {
    NodeId::new(id).unwrap()
}
fn port(id: &str) -> PortId {
    PortId::new(id).unwrap()
}

/// Additions in rows of 25, each of the sum before it (interaction.mjs).
fn chain(n: usize) -> Session {
    let mut nodes = serde_json::Map::new();
    let mut places = serde_json::Map::new();
    for i in 0..n {
        let a = if i == 0 {
            json!({"const": 1.0})
        } else {
            json!({"connection": {"node": format!("n{}", i - 1), "port": "result"}})
        };
        nodes.insert(format!("n{i}"), json!({"type": "std.math.add", "type_version": 1, "inputs": {"a": a, "b": {"const": 1.0}}}));
        places.insert(
            format!("n{i}"),
            json!({"x": (i % 25) * 260, "y": (i / 25) * 160}),
        );
    }
    let dir = std::env::temp_dir().join(format!("ov-large-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("graph.ovflow.json");
    let workflow = json!({"format": "openvision.workflow", "format_version": 5, "name": format!("{n} nodes"),
        "outputs": {"sum": {"type": "core.float", "source": {"node": format!("n{}", n - 1), "port": "result"}}}, "nodes": Value::Object(nodes)});
    std::fs::write(&file, workflow.to_string()).unwrap();
    let layout = json!({"format": "openvision.layout", "format_version": 2, "viewport": {"x": 60, "y": 60, "zoom": 0.6}, "nodes": Value::Object(places)});
    std::fs::write(dir.join("graph.ovflow.layout.json"), layout.to_string()).unwrap();
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_ext_example::ExampleExtension).unwrap();
    let mut session = Session::new(Arc::new(registry));
    session.open(&file).unwrap();
    session
}

fn binding(session: &Session, to: &str, input: &str) -> Value {
    let state = serde_json::to_value(session.state()).unwrap();
    state["workflow"]["nodes"][to]["inputs"][input].clone()
}

#[test]
fn a_connection_is_made_undone_redone_and_removed_at_every_size() {
    for n in [50, 100, 150, 151, 500, 1000] {
        let mut session = chain(n);
        let shown = session.state().revision;
        // A node dragged and the drag undone, as the scenario does first.
        let moved = BTreeMap::from([(node("n3"), Position { x: 900.0, y: 45.0 })]);
        session.update_layout(LayoutUpdate::MoveNodes { positions: moved });
        session.undo().unwrap();
        // The window sends the revision it shows; a layout step changes none.
        assert_eq!(
            session.state().revision,
            shown,
            "{n} nodes: undoing a move changes no revision"
        );
        let connect = EditCommand::Connect {
            from_node: node("n0"),
            from_port: port("result"),
            to_node: node("n2"),
            to_port: port("b"),
        };
        session.transact(Some(shown), vec![connect]).unwrap();
        assert_eq!(
            binding(&session, "n2", "b"),
            json!({"connection": {"node": "n0", "port": "result"}}),
            "{n} nodes: connected"
        );
        assert!(session.state().revision > shown);
        session.undo().unwrap();
        assert_eq!(
            binding(&session, "n2", "b"),
            json!({"const": 1.0}),
            "{n} nodes: undone"
        );
        session.redo().unwrap();
        assert_eq!(
            binding(&session, "n2", "b"),
            json!({"connection": {"node": "n0", "port": "result"}}),
            "{n} nodes: redone"
        );
        let now = session.state().revision;
        session
            .transact(
                Some(now),
                vec![EditCommand::Disconnect {
                    node: node("n2"),
                    port: port("b"),
                }],
            )
            .unwrap();
        assert!(
            binding(&session, "n2", "b").get("connection").is_none(),
            "{n} nodes: disconnected"
        );
    }
}

#[test]
#[ignore = "a measurement: cargo test --release -p ov-session --test large_graphs -- --ignored --nocapture"]
fn how_long_the_candidates_of_a_connection_take() {
    for n in [50, 150, 500, 1000] {
        let session = chain(n);
        let start = std::time::Instant::now();
        let found = session.connection_candidates(
            &node("n0"),
            &port("result"),
            ov_session::PortDirection::Output,
        );
        println!(
            "{n} nodes: {} candidates in {:?}",
            found.len(),
            start.elapsed()
        );
    }
}
