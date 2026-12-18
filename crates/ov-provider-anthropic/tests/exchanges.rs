//! The adapter against a loopback server answering constructed exchanges
//! (`tests/exchanges/`). No request leaves the computer.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use ov_assistant::credentials::Secret;
use ov_assistant::provider::{Role, StopReason};
use ov_assistant::{
    Capabilities, ErrorKind, Message, ModelProvider, Part, Request, StreamEvent, ToolCall,
    ToolDefinition,
};
use ov_core::CancellationToken;
use ov_provider_anthropic::{Anthropic, Options, parse_models};
use ov_provider_http::loopback::{self, Reply, Server, body_of};
use serde_json::{Value, json};

fn serve(replies: Vec<Reply>) -> Server {
    loopback::serve("/v1", replies).unwrap()
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/exchanges")
            .join(name),
    )
    .unwrap()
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
                tool_calls: vec![ToolCall {
                    id: "c0".into(),
                    name: "get_image".into(),
                    arguments: json!({"image": 3}),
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
            Message::user("And now?"),
        ],
        tools: vec![ToolDefinition {
            name: "get_image".into(),
            description: "An image.".into(),
            parameters: json!({"type": "object", "properties": {"image": {"type": "integer"}}}),
        }],
        max_output_tokens: 1000,
        cache_breakpoints: vec![2],
    }
}

fn adapter(endpoint: &str, cache: bool) -> Anthropic {
    let mut options = Options::new(endpoint);
    options.cache_breakpoints = cache;
    Anthropic::new(options, Some(Secret::new("test-sentinel-key"))).unwrap()
}

#[test]
fn a_streamed_answer_with_a_fragmented_tool_call_and_cached_usage() {
    let server = serve(vec![Reply::stream(fixture("text-and-tool-call.sse"))]);
    let mut events = vec![];
    let completion = adapter(&server.endpoint, false)
        .complete(&request(), &CancellationToken::new(), &mut |e| {
            events.push(e)
        })
        .unwrap();
    assert_eq!(completion.text, "I will look at the image.");
    assert_eq!(completion.stop, StopReason::ToolCalls);
    assert_eq!(completion.tool_calls.len(), 1);
    assert_eq!(completion.tool_calls[0].id, "toolu_1");
    assert_eq!(
        completion.tool_calls[0].arguments,
        json!({"document": "d1", "image": 3})
    );
    assert_eq!(completion.usage.input_tokens, Some(1200));
    assert_eq!(completion.usage.cached_input_tokens, Some(900));
    assert_eq!(completion.usage.cache_write_tokens, Some(100));
    assert_eq!(completion.usage.output_tokens, Some(42));
    let deltas: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            StreamEvent::TextDelta { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(deltas, ["I will look", " at the image."]);
    // The request: headers, the key never in the body, images in the tool result.
    let raw = &server.requests()[0];
    let head = raw.split("\r\n\r\n").next().unwrap().to_lowercase();
    assert!(head.starts_with("post /v1/messages"));
    assert!(head.contains("x-api-key: test-sentinel-key"));
    assert!(head.contains("anthropic-version: "));
    let body = body_of(raw);
    assert!(!body.to_string().contains("test-sentinel-key"));
    assert_eq!(body["stream"], true);
    assert_eq!(body["tools"][0]["input_schema"]["type"], "object");
    let messages = body["messages"].as_array().unwrap();
    // user, assistant (tool_use), user (tool_result + the next question joined)
    assert_eq!(
        messages
            .iter()
            .map(|m| m["role"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["user", "assistant", "user"]
    );
    assert_eq!(messages[1]["content"][0]["type"], "tool_use");
    let result = &messages[2]["content"][0];
    assert_eq!(result["type"], "tool_result");
    assert_eq!(result["tool_use_id"], "c0");
    assert_eq!(result["content"][1]["type"], "image");
    assert_eq!(result["content"][1]["source"]["media_type"], "image/png");
    assert_eq!(messages[2]["content"][1]["text"], "And now?");
    assert!(!body.to_string().contains("cache_control"));
}

#[test]
fn cache_breakpoints_are_marked_only_when_configured() {
    let server = serve(vec![Reply::stream(fixture("text-and-tool-call.sse"))]);
    adapter(&server.endpoint, true)
        .complete(&request(), &CancellationToken::new(), &mut |_| {})
        .unwrap();
    let body = body_of(&server.requests()[0]);
    assert_eq!(body["system"][0]["cache_control"]["type"], "ephemeral");
    // Message 2 (the tool result) is the breakpoint.
    assert_eq!(
        body["messages"][2]["content"][0]["cache_control"]["type"],
        "ephemeral"
    );
}

#[test]
fn failures_are_normalized() {
    let cases = [
        (
            401,
            r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#,
            ErrorKind::Auth,
        ),
        (
            404,
            r#"{"type":"error","error":{"type":"not_found_error","message":"model: configured-model"}}"#,
            ErrorKind::NotFound,
        ),
        (
            429,
            r#"{"type":"error","error":{"type":"rate_limit_error","message":"slow down"}}"#,
            ErrorKind::RateLimited,
        ),
        (
            400,
            r#"{"type":"error","error":{"type":"invalid_request_error","message":"prompt is too long: 300000 tokens > 200000 maximum"}}"#,
            ErrorKind::ContextTooLong,
        ),
        (
            529,
            r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#,
            ErrorKind::ProviderError,
        ),
    ];
    for (status, body, kind) in cases {
        let server = serve(vec![Reply::json(status, body.into())]);
        let e = adapter(&server.endpoint, false)
            .complete(&request(), &CancellationToken::new(), &mut |_| {})
            .unwrap_err();
        assert_eq!(e.kind, kind, "{status}: {e:?}");
        assert!(!e.message.contains("test-sentinel-key"));
    }
    let server = serve(vec![Reply::stream(fixture("error-in-stream.sse"))]);
    let e = adapter(&server.endpoint, false)
        .complete(&request(), &CancellationToken::new(), &mut |_| {})
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::ProviderError);
    assert!(e.message.contains("Overloaded"));
}

#[test]
fn cancelling_drops_a_stalled_stream_within_250_ms() {
    let server = serve(vec![Reply::Stall]);
    let cancel = CancellationToken::new();
    let stopper = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        stopper.cancel();
    });
    let began = Instant::now();
    let e = adapter(&server.endpoint, false)
        .complete(&request(), &cancel, &mut |_| {})
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Cancelled);
    assert!(
        began.elapsed() < Duration::from_millis(450),
        "{:?}",
        began.elapsed()
    );
}

#[test]
fn malformed_input_is_kept_for_the_assistant_to_answer() {
    let server = serve(vec![Reply::stream(fixture("malformed-input.sse"))]);
    let completion = adapter(&server.endpoint, false)
        .complete(&request(), &CancellationToken::new(), &mut |_| {})
        .unwrap();
    assert_eq!(
        completion.tool_calls[0].arguments,
        Value::String("{\"document\": ".into())
    );
}

#[test]
fn models_are_discovered_with_nothing_assumed() {
    let server = serve(vec![Reply::json(200, fixture("models.json"))]);
    let models = adapter(&server.endpoint, false)
        .models(&CancellationToken::new())
        .unwrap();
    assert_eq!(models.len(), 2);
    assert_eq!(models[0].id, "fixture-large");
    assert_eq!(models[0].name.as_deref(), Some("Fixture Large"));
    assert_eq!(models[0].capabilities.image_input, None);
    assert_eq!(models[0].capabilities.tool_calls, None);
    let declared = Capabilities {
        image_input: Some(true),
        tool_calls: Some(true),
        ..Capabilities::default()
    };
    let with = parse_models(
        &serde_json::from_str(&fixture("models.json")).unwrap(),
        &declared,
    );
    assert_eq!(with[1].capabilities.tool_calls, Some(true));
}

#[test]
fn creating_an_adapter_makes_no_request() {
    let server = serve(vec![]);
    let a = adapter(&server.endpoint, false);
    assert_eq!(a.info().kind, "anthropic");
    std::thread::sleep(Duration::from_millis(50));
    assert!(server.requests().is_empty());
}

#[test]
fn the_adapter_conforms_to_what_every_provider_must_do() {
    use ov_provider_http::conformance;
    let factory = |endpoint: &str| -> Box<dyn ModelProvider> {
        Box::new(
            ov_provider_anthropic::Anthropic::new(
                ov_provider_anthropic::Options::new(endpoint),
                Some(Secret::new(conformance::SENTINEL_KEY)),
            )
            .unwrap(),
        )
    };
    conformance::check_all(&factory, "/v1", &request()).unwrap();
}
