//! What a node would find in a graph before it is in it, and putting it
//! there as one step.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use ov_core::{NodeId, NodeTypeId, PortId, Registry};
use ov_session::{EditCommand, EditError, LayoutUpdate, PortDirection, PortRef, Position, Session};

fn opened(example: &str) -> Session {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_ext_example::ExampleExtension).unwrap();
    let mut session = Session::new(Arc::new(registry));
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(example);
    session.open(&file).unwrap();
    session
}

const RATIO: &str = "foreground-ratio/foreground_ratio.ovflow.json";

fn node(id: &str) -> NodeId {
    NodeId::new(id).unwrap()
}
fn port(id: &str) -> PortId {
    PortId::new(id).unwrap()
}
fn at(node_id: &str, port_id: &str) -> PortRef {
    PortRef {
        node: node(node_id),
        port: port(port_id),
    }
}
fn add(ty: &str, id: Option<&str>, position: Option<Position>) -> EditCommand {
    EditCommand::AddNode {
        node_type: NodeTypeId::new(ty).unwrap(),
        id: id.map(node),
        position,
    }
}

#[test]
fn an_offer_says_what_belongs_together_and_changes_nothing() {
    let session = opened(RATIO);
    let before = (session.workflow().clone(), session.revision());
    let offer = session
        .insertion_offer(add("example.image.invert", None, None))
        .unwrap();
    assert_eq!((session.workflow().clone(), session.revision()), before);
    // There is an `invert` already.
    assert_eq!(offer.node, node("invert_2"));
    let images = &offer.inputs[&port("image")];
    assert!(images.contains(&at("load", "image")), "{images:?}");
    assert!(!images.iter().any(|p| p.node == node("ratio")));
    // It fits where images go through, and nowhere else.
    let through: Vec<_> = offer
        .connections
        .iter()
        .map(|c| (c.from.node.as_str(), c.to.node.as_str()))
        .collect();
    assert!(through.contains(&("gray", "invert")), "{through:?}");
    assert!(!through.iter().any(|(_, to)| *to == "compare"));
    for c in &offer.connections {
        assert_eq!((c.input.as_str(), c.output.as_str()), ("image", "image"));
    }
}

/// The rules are those of the compiler: what is offered is what
/// `connection_candidates` finds by trying, once the node is there.
#[test]
fn an_offer_is_what_the_compiler_accepts_afterwards() {
    for example in [
        RATIO,
        "vision-studio/part_check.ovflow.json",
        "dimensional-inspection/dimensional_inspection.ovflow.json",
    ] {
        let session = opened(example);
        for ty in [
            "example.image.invert",
            "std.image.threshold",
            "std.math.add",
            "std.logic.not",
            "std.value.identity",
            "std.list.sum",
            "std.list.length",
        ] {
            let offer = session.insertion_offer(add(ty, None, None)).unwrap();
            let mut with = session.fork();
            with.apply(add(ty, None, None)).unwrap();
            for (port, found) in &offer.inputs {
                let mut tried = with.connection_candidates(&offer.node, port, PortDirection::Input);
                tried.sort();
                let mut found = found.clone();
                found.sort();
                assert_eq!(found, tried, "{example}: {ty}.{port}");
            }
            for (port, found) in &offer.outputs {
                let mut tried: Vec<_> = with
                    .connection_candidates(&offer.node, port, PortDirection::Output)
                    .into_iter()
                    .filter(|p| !with.workflow().nodes[&p.node].inputs.contains_key(&p.port))
                    .collect();
                tried.sort();
                let mut found = found.clone();
                found.sort();
                assert_eq!(found, tried, "{example}: {ty}.{port}");
            }
            // Put into each of the connections, it makes no new error.
            let errors = |s: &Session| s.diagnostics().iter().filter(|d| d.is_error()).count();
            let was = errors(&session);
            for c in &offer.connections {
                let mut put = session.fork();
                put.transact(None, into(&offer.node, ty, c)).unwrap();
                let wrong: Vec<_> = put
                    .diagnostics()
                    .into_iter()
                    .filter(|d| d.is_error() && d.location.node.as_ref() != Some(&offer.node))
                    .collect();
                assert!(wrong.len() <= was, "{example}: {ty} in {c:?}: {wrong:?}");
            }
        }
    }
}

fn into(id: &NodeId, ty: &str, c: &ov_session::Between) -> Vec<EditCommand> {
    vec![
        add(ty, Some(id.as_str()), Some(Position { x: 400.0, y: 0.0 })),
        EditCommand::Connect {
            from_node: c.from.node.clone(),
            from_port: c.from.port.clone(),
            to_node: id.clone(),
            to_port: c.input.clone(),
        },
        EditCommand::Connect {
            from_node: id.clone(),
            from_port: c.output.clone(),
            to_node: c.to.node.clone(),
            to_port: c.to.port.clone(),
        },
    ]
}

#[test]
fn nodes_that_make_room_go_back_with_the_same_undo() {
    let mut session = opened(RATIO);
    let workflow = session.workflow().clone();
    let place = |s: &Session, id: &str| {
        let n = s.layout().nodes[&node(id)];
        (n.x, n.y)
    };
    let was = (place(&session, "invert"), place(&session, "threshold"));
    let offer = session
        .insertion_offer(add("example.image.invert", None, None))
        .unwrap();
    let c = offer
        .connections
        .iter()
        .find(|c| c.to.node == node("invert"))
        .unwrap();
    let moves: BTreeMap<_, _> = [("invert", 900.0), ("threshold", 1200.0), ("gone", 1.0)]
        .map(|(id, x)| (node(id), Position { x, y: 10.0 }))
        .into();
    session
        .transact_moving(
            None,
            into(&offer.node, "example.image.invert", c),
            None,
            moves,
        )
        .unwrap();
    assert_eq!(place(&session, "invert"), (900, 10));
    assert_eq!(place(&session, "invert_2"), (400, 0));
    let after = session.workflow().clone();
    session.undo().unwrap();
    assert_eq!(session.workflow(), &workflow);
    assert_eq!(
        (place(&session, "invert"), place(&session, "threshold")),
        was
    );
    assert!(!session.state().can_undo, "it was one step");
    session.redo().unwrap();
    assert_eq!(session.workflow(), &after);
    assert_eq!(place(&session, "threshold"), (1200, 10));
    // What is looked at is no part of a step.
    session.undo().unwrap();
    session.update_layout(LayoutUpdate::SetViewport {
        viewport: ov_session::Viewport {
            x: 5.0,
            y: 6.0,
            zoom: 0.7,
        },
    });
    session.redo().unwrap();
    assert!((session.layout().viewport.zoom - 0.7).abs() < 1e-9);
}

#[test]
fn a_refused_change_moves_nothing() {
    let mut session = opened(RATIO);
    let before = session.layout().clone();
    let moves = [(node("invert"), Position { x: 0.0, y: 0.0 })].into();
    assert!(
        session
            .transact_moving(None, vec![add("std.no.such", None, None)], None, moves)
            .is_err()
    );
    assert_eq!(session.layout(), &before);
}

#[test]
fn only_a_command_that_adds_a_node_has_an_offer() {
    let session = opened(RATIO);
    let refused = session.insertion_offer(EditCommand::RemoveNodes {
        nodes: vec![node("gray")],
    });
    assert_eq!(refused.unwrap_err(), EditError::AddsNoNode);
    // An operation brings its ports from the subgraphs made for it.
    let offer = session
        .insertion_offer(EditCommand::AddOperation {
            operation: "if".into(),
            within: None,
            id: None,
            position: None,
        })
        .unwrap();
    assert!(offer.inputs.contains_key(&port("condition")));
}

#[test]
fn what_may_come_after_a_node() {
    let session = opened(RATIO);
    let after = |id: &str| session.followers(None, &node(id));
    let has = |found: &[NodeTypeId], id: &str| found.iter().any(|ty| ty.as_str() == id);
    let images = after("gray");
    assert!(has(&images, "std.image.threshold") && has(&images, "example.image.invert"));
    assert!(!has(&images, "std.logic.not"));
    assert!(has(&after("compare"), "std.logic.not"));
    assert!(after("gone").is_empty());
    // Every one of them does, by what is offered for it.
    for ty in images.iter().take(40) {
        let offer = session
            .insertion_offer(add(ty.as_str(), None, None))
            .unwrap();
        let from = |ports: &Vec<PortRef>| ports.iter().any(|p| p.node == node("gray"));
        assert!(offer.inputs.values().any(from), "{ty}");
    }
}

#[test]
fn what_could_stand_at_the_open_end_of_a_connection() {
    let session = opened(RATIO);
    let ends = |id: &str, p: &str, side| session.wire_ends(None, &node(id), &port(p), side);
    let images = ends("gray", "image", PortDirection::Output);
    let threshold = images
        .iter()
        .find(|end| end.node_type.as_str() == "std.image.threshold")
        .unwrap();
    assert_eq!((threshold.port.as_str(), threshold.wanted), ("image", true));
    assert!(
        !images
            .iter()
            .any(|end| end.node_type.as_str() == "std.logic.not")
    );
    // What is made for it stands first.
    assert!(images.windows(2).all(|two| two[0].wanted >= two[1].wanted));

    let sources = ends("gray", "image", PortDirection::Input);
    assert!(
        sources
            .iter()
            .any(|end| end.node_type.as_str() == "std.image.load")
    );
    assert!(
        !sources
            .iter()
            .any(|end| end.node_type.as_str() == "std.logic.not")
    );
    assert!(ends("gone", "image", PortDirection::Output).is_empty());
    assert!(ends("gray", "gone", PortDirection::Output).is_empty());

    // Each of them can really be connected there, as one change.
    for end in images.iter().take(25) {
        let mut session = opened(RATIO);
        let new = node("put_here");
        let connected = session.transact(
            None,
            vec![
                add(end.node_type.as_str(), Some("put_here"), None),
                EditCommand::Connect {
                    from_node: node("gray"),
                    from_port: port("image"),
                    to_node: new,
                    to_port: end.port.clone(),
                },
            ],
        );
        connected.unwrap_or_else(|e| panic!("{}: {e}", end.node_type));
        let about = session.state().diagnostics;
        assert!(
            !about.iter().any(|d| d.code == "type-mismatch"),
            "{}",
            end.node_type
        );
    }
}

#[test]
fn what_makes_one_value_fit_where_another_is_wanted() {
    let session = opened(RATIO);
    let between = |a: PortRef, b: PortRef| session.conversions(None, &a, &b);
    // A number is wanted and a picture is there: something has to measure it.
    let found = between(at("gray", "image"), at("compare", "a"));
    for way in &found {
        let mut trial = opened(RATIO);
        let connect = |from: PortRef, to: PortRef| EditCommand::Connect {
            from_node: from.node,
            from_port: from.port,
            to_node: to.node,
            to_port: to.port,
        };
        trial
            .transact(
                None,
                vec![
                    add(way.node_type.as_str(), Some("between"), None),
                    connect(at("gray", "image"), at("between", way.input.as_str())),
                    connect(at("between", way.output.as_str()), at("compare", "a")),
                ],
            )
            .unwrap_or_else(|e| panic!("{}: {e}", way.node_type));
        let codes: Vec<_> = trial
            .state()
            .diagnostics
            .into_iter()
            .map(|d| d.code)
            .collect();
        assert!(
            !codes.contains(&"type-mismatch"),
            "{}: {codes:?}",
            way.node_type
        );
    }
    assert!(!found.is_empty());
    // It would read itself: nothing helps there.
    assert!(between(at("compare", "result"), at("gray", "image")).is_empty());
    assert!(between(at("gray", "image"), at("gray", "image")).is_empty());
}

#[test]
fn what_a_node_reads_and_what_reads_it() {
    let session = opened(RATIO);
    let gray = session.reach(None, &node("gray"));
    assert_eq!(gray.reads, [node("load")].into());
    assert!(gray.read_by.contains(&node("ratio")) && gray.read_by.contains(&node("compare")));
    let load = session.reach(None, &node("load"));
    assert!(load.reads.is_empty() && load.read_by.contains(&node("gray")));
    assert!(session.reach(None, &node("gone")).read_by.is_empty());
}

#[test]
fn a_graph_in_order_is_read_from_left_to_right_and_nothing_lies_on_anything() {
    for example in [
        RATIO,
        "vision-studio/part_check.ovflow.json",
        "industrial-inspection/industrial_inspection.ovflow.json",
    ] {
        let session = opened(example);
        let size = ov_session::Size { w: 224.0, h: 150.0 };
        let sizes = session
            .workflow()
            .nodes
            .keys()
            .map(|id| (id.clone(), size))
            .collect();
        let places = session.arrangement(None, &sizes);
        assert_eq!(places.len(), session.workflow().nodes.len(), "{example}");
        assert_eq!(places, session.arrangement(None, &sizes), "{example}");
        for (id, place) in &places {
            for source in session.reach(None, id).reads {
                assert!(
                    places[&source].x + size.w < place.x,
                    "{example}: {source} before {id}"
                );
            }
            for (other, beside) in &places {
                let apart =
                    (place.x - beside.x).abs() >= size.w || (place.y - beside.y).abs() >= size.h;
                assert!(id == other || apart, "{example}: {id} and {other}");
            }
        }
    }
}
