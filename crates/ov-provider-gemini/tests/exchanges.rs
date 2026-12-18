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
use ov_provider_gemini::{Gemini, Options, parse_models};
use ov_provider_http::loopback::{self, Reply, Server, body_of};
use serde_json::json;

fn serve(replies: Vec<Reply>) -> Server {
    loopback::serve("/v1beta", replies).unwrap()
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

fn adapter(endpoint: &str) -> Gemini {
    Gemini::new(
        Options::new(endpoint),
        Some(Secret::new("test-sentinel-key")),
    )
    .unwrap()
}

#[test]
fn a_streamed_answer_with_a_function_call_and_cached_usage() {
    let server = serve(vec![Reply::stream(fixture("text-and-tool-call.sse"))]);
    let mut events = vec![];
    let completion = adapter(&server.endpoint)
        .complete(&request(), &CancellationToken::new(), &mut |e| {
            events.push(e)
        })
        .unwrap();
    // A thought part is not the answer.
    assert_eq!(completion.text, "I will look at the image.");
    assert_eq!(completion.stop, StopReason::ToolCalls);
    assert_eq!(completion.tool_calls.len(), 1);
    assert_eq!(completion.tool_calls[0].name, "get_image");
    assert_eq!(
        completion.tool_calls[0].arguments,
        json!({"document": "d1", "image": 3})
    );
    assert!(!completion.tool_calls[0].id.is_empty());
    assert_eq!(completion.usage.input_tokens, Some(1200));
    assert_eq!(completion.usage.cached_input_tokens, Some(800));
    assert_eq!(completion.usage.output_tokens, Some(42));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, StreamEvent::ToolCall { .. }))
    );
    let raw = &server.requests()[0];
    let head = raw.split("\r\n\r\n").next().unwrap().to_lowercase();
    assert!(
        head.starts_with("post /v1beta/models/configured-model:streamgeneratecontent?alt=sse"),
        "{head}"
    );
    assert!(head.contains("x-goog-api-key: test-sentinel-key"));
    let body = body_of(raw);
    assert!(!body.to_string().contains("test-sentinel-key"));
    assert_eq!(body["systemInstruction"]["parts"][0]["text"], "You help.");
    assert_eq!(
        body["tools"][0]["functionDeclarations"][0]["parametersJsonSchema"]["type"],
        "object"
    );
    let contents = body["contents"].as_array().unwrap();
    assert_eq!(
        contents
            .iter()
            .map(|c| c["role"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["user", "model", "user"]
    );
    assert_eq!(contents[1]["parts"][0]["functionCall"]["name"], "get_image");
    // The result answers by the function's name, with its image beside it.
    let response = &contents[2]["parts"][0]["functionResponse"];
    assert_eq!(response["name"], "get_image");
    assert_eq!(
        response["response"]["content"],
        "<tool_result>an image</tool_result>"
    );
    assert_eq!(
        contents[2]["parts"][1]["inlineData"]["mimeType"],
        "image/png"
    );
    assert_eq!(contents[2]["parts"][2]["text"], "And now?");
}

#[test]
fn failures_are_normalized() {
    let cases = [
        (
            400,
            r#"{"error":{"code":400,"message":"API key not valid. Please pass a valid API key.","status":"INVALID_ARGUMENT"}}"#,
            ErrorKind::Auth,
        ),
        (
            403,
            r#"{"error":{"code":403,"message":"Permission denied","status":"PERMISSION_DENIED"}}"#,
            ErrorKind::Auth,
        ),
        (
            404,
            r#"{"error":{"code":404,"message":"models/configured-model is not found","status":"NOT_FOUND"}}"#,
            ErrorKind::NotFound,
        ),
        (
            429,
            r#"{"error":{"code":429,"message":"Resource has been exhausted","status":"RESOURCE_EXHAUSTED"}}"#,
            ErrorKind::RateLimited,
        ),
        (
            400,
            r#"{"error":{"code":400,"message":"The input token count exceeds the maximum number of tokens allowed","status":"INVALID_ARGUMENT"}}"#,
            ErrorKind::ContextTooLong,
        ),
    ];
    for (status, body, kind) in cases {
        let server = serve(vec![Reply::json(status, body.into())]);
        let e = adapter(&server.endpoint)
            .complete(&request(), &CancellationToken::new(), &mut |_| {})
            .unwrap_err();
        assert_eq!(e.kind, kind, "{status}: {e:?}");
    }
    let server = serve(vec![Reply::stream(fixture("error-in-stream.sse"))]);
    let e = adapter(&server.endpoint)
        .complete(&request(), &CancellationToken::new(), &mut |_| {})
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::RateLimited);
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
    let e = adapter(&server.endpoint)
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
fn models_are_discovered_with_their_limits_and_nothing_assumed() {
    let server = serve(vec![Reply::json(200, fixture("models.json"))]);
    let models = adapter(&server.endpoint)
        .models(&CancellationToken::new())
        .unwrap();
    // Only models that generate content.
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].id, "fixture-large");
    assert_eq!(models[0].capabilities.context_length, Some(1_048_576));
    assert_eq!(models[0].capabilities.output_limit, Some(65_536));
    assert_eq!(models[0].capabilities.image_input, None);
    let declared = Capabilities {
        tool_calls: Some(true),
        ..Capabilities::default()
    };
    let with = parse_models(
        &serde_json::from_str(&fixture("models.json")).unwrap(),
        &declared,
    );
    assert_eq!(with[0].capabilities.tool_calls, Some(true));
}

#[test]
fn creating_an_adapter_makes_no_request() {
    let server = serve(vec![]);
    let a = adapter(&server.endpoint);
    assert_eq!(a.info().kind, "gemini");
    std::thread::sleep(Duration::from_millis(50));
    assert!(server.requests().is_empty());
}

#[test]
fn the_adapter_conforms_to_what_every_provider_must_do() {
    use ov_provider_http::conformance;
    let factory = |endpoint: &str| -> Box<dyn ModelProvider> {
        Box::new(
            ov_provider_gemini::Gemini::new(
                ov_provider_gemini::Options::new(endpoint),
                Some(Secret::new(conformance::SENTINEL_KEY)),
            )
            .unwrap(),
        )
    };
    conformance::check_all(&factory, "/v1beta", &request()).unwrap();
}
