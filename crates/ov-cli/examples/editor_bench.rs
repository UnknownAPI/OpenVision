//! What an answer to the editor costs, for graphs of 50 to 1000 nodes
//! (docs/interaction-performance.md): a node moved, the view moved, a value
//! changed, each with the state of the document as the window gets it.
//!
//!     cargo run --release -p ov-cli --example editor_bench
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use ov_core::{Literal, NodeId, PortId};
use ov_session::{EditCommand, LayoutUpdate, Position, Session, Viewport};
use serde_json::{Value, json};

const ROUNDS: usize = 30;

fn graph(n: usize) -> Value {
    let nodes: serde_json::Map<String, Value> = (0..n)
        .map(|i| {
            let a = match i {
                0 => json!({"const": 1.0}),
                _ => {
                    json!({"connection": {"node": format!("n{}", i - 1), "port": "result"}})
                }
            };
            let node = json!({"type": "std.math.add", "type_version": 1, "inputs": {"a": a, "b": {"const": 1.0}}});
            (format!("n{i}"), node)
        })
        .collect();
    json!({"format": "openvision.workflow", "format_version": 5, "name": "chain", "nodes": nodes})
}

/// Milliseconds in the middle, and near the worst.
fn spread(mut all: Vec<f64>) -> Value {
    all.sort_by(f64::total_cmp);
    json!({"p50_ms": all[all.len() / 2], "p95_ms": all[all.len() * 95 / 100]})
}

fn main() {
    let mut registry = ov_core::Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    let registry = Arc::new(registry);
    let folder = std::env::temp_dir().join(format!("ov-editor-bench-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut answers = BTreeMap::new();
    for n in [50, 100, 500, 1000] {
        let path = folder.join("chain.ovflow.json");
        std::fs::write(&path, graph(n).to_string()).unwrap();
        let mut session = Session::new(registry.clone());
        session.open(&path).unwrap();
        let id = NodeId::new("n7").unwrap();
        let port = PortId::new("b").unwrap();
        let mut bytes = 0;
        let mut measure = |change: &mut dyn FnMut(&mut Session, usize)| {
            let times = (0..ROUNDS).map(|i| {
                let began = Instant::now();
                change(&mut session, i);
                bytes = serde_json::to_string(&session.state()).unwrap().len();
                began.elapsed().as_secs_f64() * 1000.0
            });
            spread(times.collect())
        };
        let moved = measure(&mut |s, i| {
            let at = Position {
                x: i as f64,
                y: 0.0,
            };
            s.update_layout(LayoutUpdate::MoveNodes {
                positions: BTreeMap::from([(id.clone(), at)]),
            });
        });
        let viewed = measure(&mut |s, i| {
            s.update_layout(LayoutUpdate::SetViewport {
                viewport: Viewport {
                    x: i as f64,
                    y: 0.0,
                    zoom: 1.0,
                },
            });
        });
        let changed = measure(&mut |s, i| {
            s.apply(EditCommand::SetBinding {
                node: id.clone(),
                port: port.clone(),
                binding: Some(ov_engine::Binding::Const(Literal::Float(i as f64))),
            })
            .unwrap();
        });
        answers.insert(
            n,
            json!({"a node moved": moved, "the view moved": viewed, "a value changed": changed, "state_bytes": bytes}),
        );
    }
    let _ = std::fs::remove_dir_all(&folder);
    println!("{}", serde_json::to_string_pretty(&answers).unwrap());
}
