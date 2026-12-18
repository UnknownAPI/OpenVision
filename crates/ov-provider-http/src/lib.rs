//! The transport of the model provider adapters (ADR 0088). An adapter
//! builds its protocol's requests and parses its protocol's stream; how a
//! request is sent, stopped and turned into events is the same for all of
//! them and lives here. Nothing here names a vendor or a model.

use std::time::Duration;

use futures_util::StreamExt;
use ov_assistant::{ErrorKind, ProviderError, StreamEvent};
use ov_core::CancellationToken;
use serde_json::Value;

#[cfg(feature = "loopback")]
pub mod conformance;
#[cfg(feature = "loopback")]
pub mod loopback;

pub use reqwest::RequestBuilder;

pub fn error(kind: ErrorKind, message: impl Into<String>) -> ProviderError {
    ProviderError::new(kind, message)
}

/// A protocol's reader of a line-based stream (server-sent events).
pub trait Lines: Send {
    /// One line, without its end: the events it completes.
    fn line(&mut self, line: &str) -> Result<Vec<StreamEvent>, ProviderError>;
}

/// One HTTP client and the runtime it runs on. Creating it makes no request.
pub struct Transport {
    client: reqwest::Client,
    runtime: tokio::runtime::Runtime,
}

impl Transport {
    pub fn new(timeout: Duration) -> Result<Self, ProviderError> {
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .connect_timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| error(ErrorKind::Network, e.to_string()))?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .map_err(|e| error(ErrorKind::ProviderError, e.to_string()))?;
        Ok(Self { client, runtime })
    }

    pub fn client(&self) -> &reqwest::Client {
        &self.client
    }

    /// Runs `work` until it ends or `cancel` is set.
    pub fn block<T>(
        &self,
        cancel: &CancellationToken,
        work: impl std::future::Future<Output = Result<T, ProviderError>>,
    ) -> Result<T, ProviderError> {
        let cancel = cancel.clone();
        self.runtime.block_on(async move {
            let watch = async {
                while !cancel.is_cancelled() {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            };
            tokio::select! {
                out = work => out,
                () = watch => Err(error(ErrorKind::Cancelled, "cancelled")),
            }
        })
    }

    /// Sends `request` and reads its answer as JSON.
    pub fn json(
        &self,
        request: RequestBuilder,
        cancel: &CancellationToken,
    ) -> Result<Value, ProviderError> {
        self.block(cancel, async move {
            let response = request.send().await.map_err(transport)?;
            let status = response.status().as_u16();
            let retry = retry_after(response.headers());
            let text = response.text().await.map_err(transport)?;
            if status >= 400 {
                return Err(from_status(status, &text, retry));
            }
            serde_json::from_str(&text).map_err(|e| {
                error(
                    ErrorKind::ProviderError,
                    format!("the answer is not JSON: {e}"),
                )
            })
        })
    }

    /// Sends `request` and gives each line of its streamed answer to
    /// `lines`, handing the events to `sink` as they arrive. Returns the
    /// reader, which holds what the stream said in all.
    pub fn stream<L: Lines>(
        &self,
        request: RequestBuilder,
        mut lines: L,
        cancel: &CancellationToken,
        sink: &mut dyn FnMut(StreamEvent),
    ) -> Result<L, ProviderError> {
        let (sender, receiver) = std::sync::mpsc::channel::<StreamEvent>();
        let work = async move {
            let response = request.send().await.map_err(transport)?;
            let status = response.status().as_u16();
            let retry = retry_after(response.headers());
            if status >= 400 {
                let text = response.text().await.unwrap_or_default();
                return Err(from_status(status, &text, retry));
            }
            let mut stream = response.bytes_stream();
            let mut pending = String::new();
            while let Some(chunk) = stream.next().await {
                let chunk = chunk.map_err(transport)?;
                pending.push_str(&String::from_utf8_lossy(&chunk));
                while let Some(end) = pending.find('\n') {
                    let line: String = pending.drain(..=end).collect();
                    for event in lines.line(line.trim_end())? {
                        let _ = sender.send(event);
                    }
                }
            }
            if !pending.trim().is_empty() {
                for event in lines.line(pending.trim())? {
                    let _ = sender.send(event);
                }
            }
            Ok(lines)
        };
        // The events are delivered as they arrive: the request runs on the
        // runtime while this thread forwards them.
        std::thread::scope(|scope| {
            let running = scope.spawn(|| self.block(cancel, work));
            while let Ok(event) = receiver.recv() {
                sink(event);
            }
            running.join().unwrap_or_else(|_| {
                Err(error(ErrorKind::ProviderError, "the request thread failed"))
            })
        })
    }
}

pub fn transport(e: reqwest::Error) -> ProviderError {
    if e.is_timeout() {
        error(ErrorKind::Timeout, e.to_string())
    } else {
        error(ErrorKind::Network, e.to_string())
    }
}

fn retry_after(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse().ok())
}

/// The normalized error of an HTTP failure. The three protocols all put a
/// message at `/error/message`; the kind comes from the status and, for a
/// request a model cannot take, from what the message says.
pub fn from_status(status: u16, body: &str, retry: Option<u64>) -> ProviderError {
    let json: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let message = json
        .pointer("/error/message")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| body.chars().take(300).collect());
    let lower = message.to_lowercase();
    let kind = match status {
        401 | 403 => ErrorKind::Auth,
        402 => ErrorKind::Billing,
        // A key the service does not accept, said with a 400 by some.
        400 if lower.contains("api key") => ErrorKind::Auth,
        404 => ErrorKind::NotFound,
        408 => ErrorKind::Timeout,
        429 => ErrorKind::RateLimited,
        400 | 413 | 422
            if lower.contains("context")
                || lower.contains("too long")
                || lower.contains("maximum") && lower.contains("token") =>
        {
            ErrorKind::ContextTooLong
        }
        400 | 415 | 422
            if lower.contains("image")
                || lower.contains("tool")
                || lower.contains("function")
                || lower.contains("not support") =>
        {
            ErrorKind::UnsupportedInput
        }
        _ => ErrorKind::ProviderError,
    };
    ProviderError {
        kind,
        message: format!("HTTP {status}: {message}"),
        retry_after: retry,
    }
}

/// A number that may be written as a string (as prices often are).
pub fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

/// Arguments of a tool call as the model wrote them: an object, or its text
/// kept when it is not one, so that the assistant answers with the error.
pub fn arguments(text: &str) -> Value {
    if text.trim().is_empty() {
        return Value::Object(serde_json::Map::new());
    }
    match serde_json::from_str::<Value>(text) {
        Ok(v) if v.is_object() => v,
        _ => Value::String(text.to_owned()),
    }
}
