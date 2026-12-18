//! What the assistant's own work costs beside the model and the services
//! (spec section 16): the workflow brief of the context card for 1000
//! nodes, the tool layer's overhead per call, checking the numbers of an
//! answer, shaping a long history, and saving the conversation after each
//! step. Release build; local timings say an order of magnitude, CI and
//! reference hardware say the figures (docs/performance.md).
//!
//!     cargo run --release -p ov-assistant --example assistant_bench
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::sync::{Arc, Mutex};
use std::time::Instant;

use ov_agent::{AgentService, Config, Permission};
use ov_assistant::Mode;
use ov_assistant::claims::{Result as ToolResult, check_numbers};
use ov_assistant::context::{Shape, Strategy, shape};
use ov_assistant::conversation::{Conversation, ConversationStore, Entry, Evidence};
use ov_assistant::provider::{Message, Part, Role};
use serde_json::{Value, json};

fn graph(n: usize) -> Value {
    let nodes: serde_json::Map<String, Value> = (0..n)
        .map(|i| {
            let a = if i == 0 { json!({"const": 1.0}) } else { json!({"connection": {"node": format!("n{}", i - 1), "port": "result"}}) };
            (format!("n{i}"), json!({"type": "std.math.add", "type_version": 1, "inputs": {"a": a, "b": {"const": 1.0}}}))
        })
        .collect();
    json!({"format": "openvision.workflow", "format_version": 5, "name": "chain", "nodes": nodes})
}

fn spread(mut all: Vec<f64>) -> Value {
    all.sort_by(f64::total_cmp);
    json!({"p50_ms": all[all.len() / 2], "p95_ms": all[all.len() * 95 / 100], "rounds": all.len()})
}

fn time(rounds: usize, mut work: impl FnMut(usize)) -> Value {
    spread(
        (0..rounds)
            .map(|i| {
                let began = Instant::now();
                work(i);
                began.elapsed().as_secs_f64() * 1000.0
            })
            .collect(),
    )
}

/// A tool result of about 4 KB with numbers in it, as runs give them.
fn result_text(i: usize) -> String {
    let values: Vec<String> = (0..200)
        .map(|k| format!("{:.4}", (i * 200 + k) as f64 * 0.137))
        .collect();
    format!("{{\"outputs\": [{}]}}", values.join(", "))
}

fn main() {
    let folder = std::env::temp_dir().join(format!("ov-assistant-bench-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let registry = ov_agent::registry().unwrap();
    let mut out = serde_json::Map::new();

    // The brief of the context card: path, revision, content hash, diagnostics.
    let path = folder.join("chain.ovflow.json");
    std::fs::write(&path, graph(1000).to_string()).unwrap();
    let mut session = ov_session::Session::new(registry.clone());
    session.open(&path).unwrap();
    let mut service = AgentService::new(
        registry.clone(),
        Config::new(std::slice::from_ref(&folder), Permission::Read).unwrap(),
    );
    let document = service.adopt(Arc::new(Mutex::new(session))).unwrap();
    out.insert(
        "context_brief_1000_nodes".into(),
        time(50, |_| assert!(service.brief(&document).is_some())),
    );

    // The tool layer around a call whose service does nearly nothing.
    out.insert(
        "tool_overhead_list_documents".into(),
        time(1000, |_| {
            service.call("list_documents", json!({}), None).unwrap();
        }),
    );
    // The same service work without the tool layer, to tell them apart.
    out.insert(
        "service_brief_alone".into(),
        time(1000, |_| {
            service.brief(&document);
        }),
    );
    out.insert(
        "tool_listing_built".into(),
        time(1000, |_| {
            ov_agent::tools::all(&registry);
        }),
    );
    // And a refused call: permission checked before the arguments.
    out.insert(
        "tool_refusal".into(),
        time(1000, |_| {
            service
                .call("save_workflow", json!({"document": document}), None)
                .unwrap_err();
        }),
    );

    // Checking an answer's numbers against 250 results of about 4 KB.
    let texts: Vec<String> = (0..250).map(result_text).collect();
    let ids: Vec<String> = (0..250).map(|i| format!("c{i}")).collect();
    let results: Vec<ToolResult<'_>> = texts
        .iter()
        .zip(&ids)
        .map(|(text, call)| ToolResult {
            call,
            tool: "run_workflow",
            evidence: Evidence::Executed,
            text,
        })
        .collect();
    let answer = "The mean is 12.3456, the spread 0.274 and 17.5 % fail; the width is 4.1100 mm and 3 parts are out.";
    out.insert(
        "check_numbers_250_results".into(),
        time(50, |_| {
            check_numbers(answer, &results);
        }),
    );

    // Shaping a history of 500 messages (half of them tool results).
    let history: Vec<Message> = (0..500)
        .map(|i| match i % 2 {
            0 => Message::user(format!("Question {i}: what does node n{i} do?")),
            _ => Message {
                role: Role::Tool,
                parts: vec![Part::Text {
                    text: result_text(i),
                }],
                tool_calls: vec![],
                tool_call_id: Some(format!("c{i}")),
            },
        })
        .collect();
    let shaped = Shape::for_model(Some(128_000), Strategy::StablePrefix);
    out.insert(
        "shape_history_500_messages".into(),
        time(30, |_| {
            let mut h = history.clone();
            shape(&mut h, &shaped);
        }),
    );

    // Saving after a step, with 500 entries kept (results cut to 4000 characters).
    let mut conversation = Conversation::new("bench", Mode::Interactive, 0);
    for i in 0..500 {
        conversation.entries.push(match i % 2 {
            0 => Entry::User {
                text: format!("Question {i}"),
                attachments: vec![],
                card: Some("{}".into()),
            },
            _ => Entry::Tool {
                id: format!("c{i}"),
                tool: "run_workflow".into(),
                arguments: json!({"document": "d1"}),
                ok: true,
                evidence: Evidence::Executed,
                summary: "ran".into(),
                result: result_text(i).chars().take(4000).collect(),
                images: 0,
                revision: Some(3),
            },
        });
    }
    let store = ConversationStore::of_project(&folder);
    out.insert(
        "save_step_500_entries".into(),
        time(30, |_| store.save(&conversation).unwrap()),
    );
    let bytes = std::fs::metadata(folder.join(".openvision/conversations/bench.json"))
        .map(|m| m.len())
        .unwrap_or(0);
    out.insert("conversation_bytes_500_entries".into(), json!(bytes));

    println!(
        "{}",
        serde_json::to_string_pretty(&Value::Object(out)).unwrap()
    );
    let _ = std::fs::remove_dir_all(&folder);
}
