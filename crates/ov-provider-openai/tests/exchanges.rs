//! The adapter against a loopback server that answers with fixture
//! exchanges (`tests/exchanges/`, constructed in the protocol's documented
//! format, not recorded from a vendor). No request leaves the computer.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ov_assistant::credentials::Secret;
use ov_assistant::provider::Role;
use ov_assistant::{
    Capabilities, ErrorKind, Message, ModelProvider, Part, Request, StreamEvent, ToolDefinition,
};
use ov_core::CancellationToken;
use ov_provider_openai::{OpenAiCompatible, Options, parse_models};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// What the server answers to one request.
#[derive(Clone)]
enum Reply {
    Body {
        status: u16,
        headers: Vec<(String, String)>,
        body: String,
    },
    /// Headers, then nothing until the connection is dropped.
    Stall,
}

struct Server {
    endpoint: String,
    requests: Arc<Mutex<Vec<String>>>,
    _runtime: tokio::runtime::Runtime,
}

fn serve(replies: Vec<Reply>) -> Server {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let listener = runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    let requests: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = requests.clone();
    runtime.spawn(async move {
        let mut replies = replies.into_iter();
        while let Ok((mut socket, _)) = listener.accept().await {
            let Some(reply) = replies.next() else { break };
            let mut buffer = vec![];
            let mut chunk = [0u8; 8192];
            // Read the head, then the body by its length.
            loop {
                let n = socket.read(&mut chunk).await.unwrap_or(0);
                if n == 0 { break; }
                buffer.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&buffer).to_string();
                if let Some(head_end) = text.find("\r\n\r\n") {
                    let length = text[..head_end].lines()
                        .find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0)))
                        .unwrap_or(0);
                    if buffer.len() >= head_end + 4 + length { break; }
                }
            }
            seen.lock().unwrap().push(String::from_utf8_lossy(&buffer).to_string());
            match reply {
                Reply::Body { status, headers, body } => {
                    let mut head = format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n", body.len());
                    for (k, v) in headers { head.push_str(&format!("{k}: {v}\r\n")); }
                    head.push_str("\r\n");
                    let _ = socket.write_all(head.as_bytes()).await;
                    let _ = socket.write_all(body.as_bytes()).await;
                    let _ = socket.shutdown().await;
                }
                Reply::Stall => {
                    let _ = socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n").await;
                    tokio::time::sleep(Duration::from_secs(30)).await;
                }
            }
        }
    });
    Server {
        endpoint,
        requests,
        _runtime: runtime,
    }
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/exchanges")
            .join(name),
    )
    .unwrap()
}

fn stream(name: &str) -> Reply {
    Reply::Body {
        status: 200,
        headers: vec![("Content-Type".into(), "text/event-stream".into())],
        body: fixture(name),
    }
}

fn request() -> Request {
    Request {
        model: "configured-model".into(),
        system: "You help.".into(),
        messages: vec![
            Message::user("Look at the part."),
            Message {
                role: Role::Assistant,
                parts: vec![Part::Text {
                    text: String::new(),
                }],
                tool_calls: vec![ov_assistant::ToolCall {
                    id: "c0".into(),
                    name: "get_image".into(),
                    arguments: json!({"node": "load"}),
                }],
                tool_call_id: None,
            },
            Message {
                role: Role::Tool,
                parts: vec![
                    Part::Text {
                        text: "<tool_result>an image</tool_result>".into(),
                    },
                    Part::Image {
                        media_type: "image/png".into(),
                        data_base64: "iVBORw0K".into(),
                        reference: "load.image".into(),
                    },
                ],
                tool_calls: vec![],
                tool_call_id: Some("c0".into()),
            },
        ],
        tools: vec![ToolDefinition {
            name: "list_files".into(),
            description: "Lists files.".into(),
            parameters: json!({"type": "object"}),
        }],
        max_output_tokens: 500,
        cache_breakpoints: vec![2],
    }
}

fn adapter(endpoint: &str) -> OpenAiCompatible {
    OpenAiCompatible::new(
        Options::new(endpoint),
        Some(Secret::new("sk-test-sentinel")),
    )
    .unwrap()
}

fn body_of(raw: &str) -> Value {
    serde_json::from_str(&raw[raw.find("\r\n\r\n").unwrap() + 4..]).unwrap()
}

#[test]
fn a_streamed_answer_with_a_fragmented_tool_call_and_cached_usage() {
    let server = serve(vec![stream("text-and-tool-call.sse")]);
    let mut events = vec![];
    let completion = adapter(&server.endpoint)
        .complete(&request(), &CancellationToken::new(), &mut |e| {
            events.push(e)
        })
        .unwrap();
    assert_eq!(completion.text, "Let me list the files.");
    assert_eq!(completion.tool_calls.len(), 1);
    assert_eq!(completion.tool_calls[0].name, "list_files");
    assert_eq!(completion.tool_calls[0].arguments, json!({"limit": 20}));
    assert_eq!(completion.usage.input_tokens, Some(1200));
    assert_eq!(completion.usage.cached_input_tokens, Some(1000));
    assert_eq!(completion.usage.cost, Some(0.00042));
    // Text arrived in pieces, before the call.
    let deltas = events
        .iter()
        .filter(|e| matches!(e, StreamEvent::TextDelta { .. }))
        .count();
    assert!(deltas >= 3);
    assert!(matches!(
        events.iter().rev().nth(1),
        Some(StreamEvent::ToolCall { .. })
    ));
    // What was sent.
    let raw = &server.requests.lock().unwrap()[0];
    assert!(raw.starts_with("POST /v1/chat/completions"));
    assert!(
        raw.to_lowercase()
            .contains("authorization: bearer sk-test-sentinel")
    );
    let body = body_of(raw);
    assert_eq!(body["model"], "configured-model");
    assert_eq!(body["stream"], true);
    assert_eq!(body["tools"][0]["function"]["name"], "list_files");
    let messages = body["messages"].as_array().unwrap();
    // The tool's image follows the tool result in a user message.
    assert_eq!(messages[3]["role"], "tool");
    assert_eq!(messages[4]["role"], "user");
    assert!(
        messages[4]["content"][1]["image_url"]["url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
    // No cache markers unless configured.
    assert!(!body.to_string().contains("cache_control"));
}

#[test]
fn cache_breakpoints_and_extra_fields_are_sent_only_when_configured() {
    let server = serve(vec![stream("text-only.sse")]);
    let mut options = Options::new(&server.endpoint);
    options.cache_breakpoints = true;
    options.extra_body = Some(
        json!({"usage": {"include": true}})
            .as_object()
            .unwrap()
            .clone(),
    );
    let provider = OpenAiCompatible::new(options, None).unwrap();
    provider
        .complete(&request(), &CancellationToken::new(), &mut |_| {})
        .unwrap();
    let raw = &server.requests.lock().unwrap()[0];
    assert!(!raw.to_lowercase().contains("authorization"));
    let body = body_of(raw);
    assert_eq!(body["usage"]["include"], true);
    // The system text and the marked message carry the breakpoint.
    assert_eq!(
        body["messages"][0]["content"][0]["cache_control"]["type"],
        "ephemeral"
    );
    assert_eq!(
        body["messages"][3]["content"][0]["cache_control"]["type"],
        "ephemeral"
    );
}

#[test]
fn failures_are_normalized() {
    let cases = [
        (
            401,
            "{\"error\":{\"message\":\"invalid key\"}}",
            vec![],
            ErrorKind::Auth,
        ),
        (
            404,
            "{\"error\":{\"message\":\"no such model\"}}",
            vec![],
            ErrorKind::NotFound,
        ),
        (
            429,
            "{\"error\":{\"message\":\"slow down\"}}",
            vec![("Retry-After".to_string(), "7".to_string())],
            ErrorKind::RateLimited,
        ),
        (
            400,
            "{\"error\":{\"message\":\"This model's maximum context length is 8192 tokens\"}}",
            vec![],
            ErrorKind::ContextTooLong,
        ),
        (
            400,
            "{\"error\":{\"message\":\"this model does not support image input\"}}",
            vec![],
            ErrorKind::UnsupportedInput,
        ),
        (502, "bad gateway", vec![], ErrorKind::ProviderError),
    ];
    for (status, body, headers, kind) in cases {
        let server = serve(vec![Reply::Body {
            status,
            headers,
            body: body.into(),
        }]);
        let e = adapter(&server.endpoint)
            .complete(&request(), &CancellationToken::new(), &mut |_| {})
            .unwrap_err();
        assert_eq!(e.kind, kind, "{status}: {e}");
        if kind == ErrorKind::RateLimited {
            assert_eq!(e.retry_after, Some(7));
        }
        assert!(!e.message.contains("sk-test-sentinel"));
    }
    // An error inside the stream.
    let server = serve(vec![stream("error-in-stream.sse")]);
    let e = adapter(&server.endpoint)
        .complete(&request(), &CancellationToken::new(), &mut |_| {})
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::RateLimited);
    // Nobody listening.
    let e = adapter("http://127.0.0.1:9/v1")
        .complete(&request(), &CancellationToken::new(), &mut |_| {})
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Network);
}

#[test]
fn cancelling_drops_a_stalled_stream_within_250_ms() {
    let server = serve(vec![Reply::Stall]);
    let cancel = CancellationToken::new();
    let c = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        c.cancel();
    });
    let started = Instant::now();
    let e = adapter(&server.endpoint)
        .complete(&request(), &cancel, &mut |_| {})
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Cancelled);
    let after = started.elapsed().saturating_sub(Duration::from_millis(200));
    assert!(after < Duration::from_millis(250), "{after:?}");
}

#[test]
fn malformed_arguments_are_kept_for_the_assistant_to_answer() {
    let server = serve(vec![stream("malformed-arguments.sse")]);
    let completion = adapter(&server.endpoint)
        .complete(&request(), &CancellationToken::new(), &mut |_| {})
        .unwrap();
    assert_eq!(
        completion.tool_calls[0].arguments,
        Value::String("{\"limit\": 2".into())
    );
}

#[test]
fn models_are_discovered_with_what_the_endpoint_says_and_nothing_more() {
    let described = parse_models(
        &serde_json::from_str(&fixture("models-described.json")).unwrap(),
        &Capabilities::default(),
    );
    let m = &described[0];
    assert_eq!(m.capabilities.image_input, Some(true));
    assert_eq!(m.capabilities.tool_calls, Some(true));
    assert_eq!(m.capabilities.prompt_cache, Some(true));
    assert_eq!(m.capabilities.context_length, Some(200_000));
    assert_eq!(m.prices.input, Some(0.000002));
    let bare = parse_models(
        &serde_json::from_str(&fixture("models-bare.json")).unwrap(),
        &Capabilities::default(),
    );
    assert_eq!(bare[0].capabilities.image_input, None);
    assert_eq!(bare[0].capabilities.tool_calls, None);
    assert_eq!(bare[0].prices.input, None);
    // What the person declared fills the unknown.
    let declared = Capabilities {
        tool_calls: Some(true),
        ..Default::default()
    };
    let bare = parse_models(
        &serde_json::from_str(&fixture("models-bare.json")).unwrap(),
        &declared,
    );
    assert_eq!(bare[0].capabilities.tool_calls, Some(true));
    // Through the adapter.
    let server = serve(vec![Reply::Body {
        status: 200,
        headers: vec![],
        body: fixture("models-described.json"),
    }]);
    let listed = adapter(&server.endpoint)
        .models(&CancellationToken::new())
        .unwrap();
    assert_eq!(listed.len(), 2);
    assert!(server.requests.lock().unwrap()[0].starts_with("GET /v1/models"));
}

#[test]
fn creating_an_adapter_makes_no_request() {
    let server = serve(vec![]);
    let _provider = adapter(&server.endpoint);
    std::thread::sleep(Duration::from_millis(50));
    assert!(server.requests.lock().unwrap().is_empty());
}

#[test]
fn the_assistant_answers_through_the_adapter_on_the_real_tool_layer() {
    use ov_assistant::context::ContextCard;
    use ov_assistant::{Assistant, Mode, TurnEnd};
    let root = std::env::temp_dir().join(format!("ov-provider-e2e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::copy(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/guarded-log/guarded_log.ovflow.json"),
        root.join("notes.ovflow.json"),
    )
    .unwrap();
    // The model calls `list_files`, then answers.
    let server = serve(vec![
        stream("text-and-tool-call.sse"),
        stream("text-only.sse"),
    ]);
    let provider = Arc::new(adapter(&server.endpoint));
    let model = ov_assistant::ModelInfo {
        id: "configured-model".into(),
        capabilities: Capabilities {
            tool_calls: Some(true),
            ..Default::default()
        },
        ..Default::default()
    };
    let config =
        ov_agent::Config::new(std::slice::from_ref(&root), ov_agent::Permission::Read).unwrap();
    let service = ov_agent::AgentService::new(ov_agent::registry().unwrap(), config);
    let mut assistant = Assistant::new(service, provider, model, Mode::ReadAndExplain, "e2e");
    let mut deltas = String::new();
    let end = assistant.turn(
        "What is here?",
        &ContextCard::default(),
        vec![],
        &CancellationToken::new(),
        &mut |e| {
            if let ov_assistant::AssistantEvent::TextDelta { text } = e {
                deltas.push_str(&text);
            }
        },
    );
    assert_eq!(end, TurnEnd::Answered);
    assert_eq!(deltas, "Let me list the files.Hello.");
    // The second request carries the tool's real result.
    let second = body_of(&server.requests.lock().unwrap()[1]);
    let tool = second["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["role"] == "tool")
        .unwrap()
        .clone();
    assert!(
        tool["content"]
            .as_str()
            .unwrap()
            .contains("notes.ovflow.json"),
        "{tool}"
    );
    assert_eq!(assistant.spent.usage.cached_input_tokens, Some(1000));
}

#[test]
fn no_model_identifier_is_written_into_the_assistant_or_the_adapter() {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let vendors = [
        "gpt-", "claude", "gemini", "llama", "mistral", "qwen", "deepseek", "sonnet", "opus",
        "haiku",
    ];
    for dir in [
        crates.join("ov-assistant/src"),
        crates.join("ov-provider-openai/src"),
    ] {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let text = std::fs::read_to_string(&path).unwrap().to_lowercase();
            for v in vendors {
                // Named in a comment as an example of a local server is not a
                // model identifier: only string literals count.
                let literal = text.split('"').skip(1).step_by(2).any(|s| s.contains(v));
                assert!(!literal, "{} has a string with `{v}`", path.display());
            }
        }
    }
}
