//! What every model provider adapter must do, whatever its protocol, as
//! checks an adapter's tests run (feature `loopback`). An adapter of a
//! protocol OpenVision does not know yet is conformant when these pass and
//! its own exchanges are tested (ADR 0088, docs/assistant.md "Adding a
//! provider"). Each check starts its own loopback server; nothing leaves
//! the computer.

use std::time::{Duration, Instant};

use ov_assistant::{ErrorKind, ModelProvider, Request};
use ov_core::CancellationToken;

use crate::loopback::{Reply, serve};

/// Makes an adapter for an endpoint, holding the sentinel key the checks
/// look for.
pub type Factory<'a> = &'a dyn Fn(&str) -> Box<dyn ModelProvider>;

/// The key the factory must give its adapter, so that the checks can say
/// where it must never appear.
pub const SENTINEL_KEY: &str = "conformance-sentinel-key";

fn check(ok: bool, what: impl Into<String>) -> Result<(), String> {
    if ok { Ok(()) } else { Err(what.into()) }
}

/// Creating an adapter makes no request (the application starts without
/// any, spec section 14).
pub fn makes_no_request_on_creation(factory: Factory, path: &str) -> Result<(), String> {
    let server = serve(path, vec![]).map_err(|e| e.to_string())?;
    let _adapter = factory(&server.endpoint);
    std::thread::sleep(Duration::from_millis(50));
    check(
        server.requests().is_empty(),
        "creating the adapter made a request",
    )
}

/// A stream that stalls is dropped within 250 ms of cancelling, and the
/// answer is `cancelled`.
pub fn stops_a_stalled_stream(
    factory: Factory,
    path: &str,
    request: &Request,
) -> Result<(), String> {
    let server = serve(path, vec![Reply::Stall]).map_err(|e| e.to_string())?;
    let adapter = factory(&server.endpoint);
    let cancel = CancellationToken::new();
    let stopper = cancel.clone();
    let asked = Instant::now();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(150));
        stopper.cancel();
    });
    let outcome = adapter.complete(request, &cancel, &mut |_| {});
    let took = asked.elapsed();
    match outcome {
        Err(e) if e.kind == ErrorKind::Cancelled => check(
            took < Duration::from_millis(150 + 250 + 100),
            format!("cancelled only after {took:?}"),
        ),
        other => Err(format!("a cancelled stream ended with {other:?}")),
    }
}

/// HTTP failures come back normalized, with the service's words, a
/// `Retry-After` kept, and never the key.
pub fn normalizes_failures(factory: Factory, path: &str, request: &Request) -> Result<(), String> {
    let body = |m: &str| format!("{{\"error\": {{\"message\": \"{m}\"}}}}");
    let cases = [
        (401, body("invalid key"), ErrorKind::Auth),
        (403, body("not allowed"), ErrorKind::Auth),
        (404, body("no such model"), ErrorKind::NotFound),
        (402, body("insufficient credits"), ErrorKind::Billing),
        (500, body("internal"), ErrorKind::ProviderError),
    ];
    for (status, text, kind) in cases {
        let server = serve(path, vec![Reply::json(status, text)]).map_err(|e| e.to_string())?;
        let e = match factory(&server.endpoint).complete(
            request,
            &CancellationToken::new(),
            &mut |_| {},
        ) {
            Err(e) => e,
            Ok(_) => return Err(format!("HTTP {status} was taken for an answer")),
        };
        check(
            e.kind == kind,
            format!("HTTP {status} became {:?}, not {kind:?}", e.kind),
        )?;
        check(
            !e.message.contains(SENTINEL_KEY),
            format!("HTTP {status}: the key is in the error"),
        )?;
    }
    let server = serve(
        path,
        vec![Reply::Body {
            status: 429,
            headers: vec![("Retry-After".into(), "7".into())],
            body: body("slow down"),
        }],
    )
    .map_err(|e| e.to_string())?;
    match factory(&server.endpoint).complete(request, &CancellationToken::new(), &mut |_| {}) {
        Err(e) => {
            check(
                e.kind == ErrorKind::RateLimited,
                format!("HTTP 429 became {:?}", e.kind),
            )?;
            check(
                e.retry_after == Some(7),
                format!("Retry-After became {:?}", e.retry_after),
            )
        }
        Ok(_) => Err("HTTP 429 was taken for an answer".into()),
    }
}

/// The key travels in a header only: never in a request body.
pub fn keeps_the_key_out_of_bodies(
    factory: Factory,
    path: &str,
    request: &Request,
) -> Result<(), String> {
    let server = serve(path, vec![Reply::json(500, "{}".into())]).map_err(|e| e.to_string())?;
    let _ = factory(&server.endpoint).complete(request, &CancellationToken::new(), &mut |_| {});
    let sent = server.requests();
    check(!sent.is_empty(), "no request was made")?;
    for raw in &sent {
        let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((raw, ""));
        check(!body.contains(SENTINEL_KEY), "the key is in a request body")?;
        check(head.contains(SENTINEL_KEY), "the key was not sent at all")?;
    }
    Ok(())
}

/// Every check above.
pub fn check_all(factory: Factory, path: &str, request: &Request) -> Result<(), String> {
    makes_no_request_on_creation(factory, path)?;
    stops_a_stalled_stream(factory, path, request)?;
    normalizes_failures(factory, path, request)?;
    keeps_the_key_out_of_bodies(factory, path, request)
}
