//! The OpenAI-compatible provider (ADR 0088): `POST {endpoint}/chat/completions`
//! with tools, images and streaming, and `GET {endpoint}/models` for
//! discovery. It serves OpenAI, OpenRouter and local servers alike; nothing
//! here names a vendor or a model. What an endpoint needs beyond the
//! protocol (a field asking for the cost, for instance) is configuration
//! (`extra_body`), and what a model can do is discovered or declared, never
//! assumed from the protocol.

use std::time::Duration;

use futures_util::StreamExt;
use ov_assistant::credentials::Secret;
use ov_assistant::provider::{Prices, Role, StopReason};
use ov_assistant::transfer::TransferClass;
use ov_assistant::{
    Capabilities, Completion, ErrorKind, Message, ModelInfo, ModelProvider, Part, ProviderError,
    ProviderInfo, Request, StreamEvent, ToolCall, Usage,
};
use ov_core::CancellationToken;
use serde_json::{Map, Value, json};

/// How the adapter talks to one endpoint.
#[derive(Clone, Debug)]
pub struct Options {
    /// The base address, e.g. `http://127.0.0.1:11434/v1`.
    pub endpoint: String,
    /// The longest a request may take, streaming included.
    pub timeout: Duration,
    /// Mark cache breakpoints (`cache_control`) in requests, for endpoints
    /// that take them; others would reject or ignore the field.
    pub cache_breakpoints: bool,
    /// Fields merged into every request body.
    pub extra_body: Option<Map<String, Value>>,
    /// Capabilities the person declared for models the endpoint does not
    /// describe; discovered values take precedence where present.
    pub declared: Capabilities,
}

impl Options {
    pub fn new(endpoint: &str) -> Self {
        Self {
            endpoint: endpoint.trim_end_matches('/').to_owned(),
            timeout: Duration::from_secs(300),
            cache_breakpoints: false,
            extra_body: None,
            declared: Capabilities::default(),
        }
    }
}

pub struct OpenAiCompatible {
    options: Options,
    secret: Option<Secret>,
    client: reqwest::Client,
    runtime: tokio::runtime::Runtime,
}

fn error(kind: ErrorKind, message: impl Into<String>) -> ProviderError {
    ProviderError::new(kind, message)
}

impl OpenAiCompatible {
    /// An adapter for `options.endpoint`, with the key sent as a bearer
    /// token (local servers usually need none). Creating it makes no
    /// request.
    pub fn new(options: Options, secret: Option<Secret>) -> Result<Self, ProviderError> {
        let client = reqwest::Client::builder()
            .timeout(options.timeout)
            .connect_timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| error(ErrorKind::Network, e.to_string()))?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .map_err(|e| error(ErrorKind::ProviderError, e.to_string()))?;
        Ok(Self {
            options,
            secret,
            client,
            runtime,
        })
    }

    fn authorized(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match &self.secret {
            Some(s) => request.bearer_auth(s.expose()),
            None => request,
        }
    }

    /// Runs `work` until it ends or `cancel` is set.
    fn block<T>(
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
}

impl ModelProvider for OpenAiCompatible {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            kind: "openai-compatible".into(),
            endpoint: self.options.endpoint.clone(),
            transfer: TransferClass::of(&self.options.endpoint),
        }
    }

    fn models(&self, cancel: &CancellationToken) -> Result<Vec<ModelInfo>, ProviderError> {
        let url = format!("{}/models", self.options.endpoint);
        let request = self.authorized(self.client.get(url));
        let declared = self.options.declared.clone();
        self.block(cancel, async move {
            let response = request.send().await.map_err(transport)?;
            let status = response.status().as_u16();
            let retry = retry_after(response.headers());
            let text = response.text().await.map_err(transport)?;
            if status >= 400 {
                return Err(from_status(status, &text, retry));
            }
            let json: Value = serde_json::from_str(&text).map_err(|e| {
                error(
                    ErrorKind::ProviderError,
                    format!("the model list is not JSON: {e}"),
                )
            })?;
            Ok(parse_models(&json, &declared))
        })
    }

    fn complete(
        &self,
        request: &Request,
        cancel: &CancellationToken,
        sink: &mut dyn FnMut(StreamEvent),
    ) -> Result<Completion, ProviderError> {
        let url = format!("{}/chat/completions", self.options.endpoint);
        let body = body(request, &self.options);
        let http = self.authorized(self.client.post(url).json(&body));
        let (sender, receiver) = std::sync::mpsc::channel::<StreamEvent>();
        let work = async move {
            let response = http.send().await.map_err(transport)?;
            let status = response.status().as_u16();
            let retry = retry_after(response.headers());
            if status >= 400 {
                let text = response.text().await.unwrap_or_default();
                return Err(from_status(status, &text, retry));
            }
            let mut assembler = Assembler::default();
            let mut stream = response.bytes_stream();
            let mut pending = String::new();
            while let Some(chunk) = stream.next().await {
                let chunk = chunk.map_err(transport)?;
                pending.push_str(&String::from_utf8_lossy(&chunk));
                while let Some(end) = pending.find('\n') {
                    let line: String = pending.drain(..=end).collect();
                    for event in assembler.line(line.trim_end())? {
                        let _ = sender.send(event);
                    }
                }
            }
            if !pending.trim().is_empty() {
                for event in assembler.line(pending.trim())? {
                    let _ = sender.send(event);
                }
            }
            Ok(assembler)
        };
        // The events are delivered as they arrive: the request runs on the
        // adapter's runtime while this thread forwards them.
        let cancel_ = cancel.clone();
        let outcome = std::thread::scope(|scope| {
            let running = scope.spawn(|| self.block(&cancel_, work));
            while let Ok(event) = receiver.recv() {
                sink(event);
            }
            running.join().unwrap_or_else(|_| {
                Err(error(ErrorKind::ProviderError, "the request thread failed"))
            })
        });
        let assembler = outcome?;
        let completion = assembler.finish();
        for call in &completion.tool_calls {
            sink(StreamEvent::ToolCall { call: call.clone() });
        }
        sink(StreamEvent::Usage {
            usage: completion.usage.clone(),
        });
        Ok(completion)
    }
}

fn transport(e: reqwest::Error) -> ProviderError {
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

/// The normalized error of an HTTP failure.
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

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

/// The models of a `/models` answer, with what it says about each; what
/// it does not say stays unknown, or as the person declared it.
pub fn parse_models(json: &Value, declared: &Capabilities) -> Vec<ModelInfo> {
    let items = json
        .get("data")
        .or_else(|| json.get("models"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    items
        .iter()
        .filter_map(|m| {
            let id = m.get("id").and_then(Value::as_str)?.to_owned();
            let inputs = m
                .pointer("/architecture/input_modalities")
                .and_then(Value::as_array);
            let parameters = m.get("supported_parameters").and_then(Value::as_array);
            let has = |list: Option<&Vec<Value>>, what: &str| {
                list.map(|l| l.iter().any(|v| v.as_str() == Some(what)))
            };
            let pricing = m.get("pricing");
            let price = |k: &str| pricing.and_then(|p| p.get(k)).and_then(number);
            let cached = price("input_cache_read");
            Some(ModelInfo {
                id,
                name: m.get("name").and_then(Value::as_str).map(str::to_owned),
                capabilities: Capabilities {
                    image_input: has(inputs, "image").or(declared.image_input),
                    tool_calls: has(parameters, "tools").or(declared.tool_calls),
                    parallel_tool_calls: has(parameters, "parallel_tool_calls")
                        .filter(|y| *y)
                        .or(declared.parallel_tool_calls),
                    streaming: declared.streaming.or(Some(true)),
                    prompt_cache: cached.map(|_| true).or(declared.prompt_cache),
                    context_length: m
                        .get("context_length")
                        .and_then(Value::as_u64)
                        .or(declared.context_length),
                    output_limit: m
                        .pointer("/top_provider/max_completion_tokens")
                        .and_then(Value::as_u64)
                        .or(declared.output_limit),
                },
                prices: Prices {
                    input: price("prompt"),
                    output: price("completion"),
                    cached_input: cached,
                    cache_write: price("input_cache_write"),
                },
            })
        })
        .collect()
}

fn content(parts: &[Part], cache: bool) -> Value {
    let mut out: Vec<Value> = parts
        .iter()
        .map(|p| match p {
            Part::Text { text } => json!({"type": "text", "text": text}),
            Part::Image {
                media_type,
                data_base64,
                ..
            } => json!({"type": "image_url",
                "image_url": {"url": format!("data:{media_type};base64,{data_base64}")}}),
        })
        .collect();
    if cache && let Some(last) = out.last_mut() {
        last["cache_control"] = json!({"type": "ephemeral"});
    }
    Value::Array(out)
}

/// The request body. Images a tool returned go in a user message right
/// after the tool results (tool messages carry text only in this protocol).
pub fn body(request: &Request, options: &Options) -> Value {
    let mut messages = vec![if options.cache_breakpoints {
        json!({"role": "system", "content": content(&[Part::Text { text: request.system.clone() }], true)})
    } else {
        json!({"role": "system", "content": request.system})
    }];
    let mut images: Vec<Part> = vec![];
    for (i, m) in request.messages.iter().enumerate() {
        let cache = options.cache_breakpoints && request.cache_breakpoints.contains(&i);
        if m.role != Role::Tool && !images.is_empty() {
            let mut parts = vec![Part::Text {
                text: "Images the tools above returned:".into(),
            }];
            parts.append(&mut images);
            messages.push(json!({"role": "user", "content": content(&parts, false)}));
        }
        match m.role {
            Role::User => {
                messages.push(json!({"role": "user", "content": content(&m.parts, cache)}))
            }
            Role::Assistant => {
                let mut msg = json!({"role": "assistant", "content": m.text()});
                if !m.tool_calls.is_empty() {
                    msg["tool_calls"] = m
                        .tool_calls
                        .iter()
                        .map(|c| json!({"id": c.id, "type": "function", "function": {"name": c.name,
                            "arguments": match &c.arguments { Value::String(s) => s.clone(), v => v.to_string() }}}))
                        .collect();
                }
                messages.push(msg);
            }
            Role::Tool => {
                let text: Vec<Part> = m
                    .parts
                    .iter()
                    .filter(|p| matches!(p, Part::Text { .. }))
                    .cloned()
                    .collect();
                images.extend(
                    m.parts
                        .iter()
                        .filter(|p| matches!(p, Part::Image { .. }))
                        .cloned(),
                );
                let body = if cache {
                    content(&text, true)
                } else {
                    Value::String(
                        Message {
                            parts: text,
                            ..m.clone()
                        }
                        .text(),
                    )
                };
                messages
                    .push(json!({"role": "tool", "tool_call_id": m.tool_call_id, "content": body}));
            }
        }
    }
    if !images.is_empty() {
        let mut parts = vec![Part::Text {
            text: "Images the tools above returned:".into(),
        }];
        parts.append(&mut images);
        messages.push(json!({"role": "user", "content": content(&parts, false)}));
    }
    let mut out = json!({
        "model": request.model,
        "messages": messages,
        "stream": true,
        "stream_options": {"include_usage": true},
        "max_tokens": request.max_output_tokens,
    });
    if !request.tools.is_empty() {
        out["tools"] = request
            .tools
            .iter()
            .map(|t| json!({"type": "function", "function": {"name": t.name, "description": t.description, "parameters": t.parameters}}))
            .collect();
    }
    if let (Some(extra), Some(o)) = (&options.extra_body, out.as_object_mut()) {
        for (k, v) in extra {
            o.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }
    out
}

/// Builds a completion from the lines of a server-sent event stream.
#[derive(Default)]
pub struct Assembler {
    text: String,
    /// By index: id, name, the arguments' text.
    calls: Vec<(String, String, String)>,
    usage: Usage,
    stop: Option<StopReason>,
    done: bool,
}

impl Assembler {
    /// One line of the stream: the text deltas it carries.
    pub fn line(&mut self, line: &str) -> Result<Vec<StreamEvent>, ProviderError> {
        let Some(data) = line.strip_prefix("data:") else {
            return Ok(vec![]);
        };
        let data = data.trim();
        if data == "[DONE]" {
            self.done = true;
            return Ok(vec![]);
        }
        let json: Value = serde_json::from_str(data).map_err(|e| {
            error(
                ErrorKind::ProviderError,
                format!("a stream event is not JSON: {e}"),
            )
        })?;
        if let Some(e) = json.get("error") {
            let code = e.get("code").and_then(Value::as_u64).unwrap_or(500) as u16;
            return Err(from_status(code, &json!({"error": e}).to_string(), None));
        }
        let mut events = vec![];
        if let Some(choice) = json.pointer("/choices/0") {
            if let Some(text) = choice.pointer("/delta/content").and_then(Value::as_str)
                && !text.is_empty()
            {
                self.text.push_str(text);
                events.push(StreamEvent::TextDelta {
                    text: text.to_owned(),
                });
            }
            for call in choice
                .pointer("/delta/tool_calls")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let index = call.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                while self.calls.len() <= index {
                    self.calls.push(Default::default());
                }
                let slot = &mut self.calls[index];
                if let Some(id) = call.get("id").and_then(Value::as_str) {
                    slot.0 = id.to_owned();
                }
                if let Some(name) = call.pointer("/function/name").and_then(Value::as_str) {
                    slot.1.push_str(name);
                }
                if let Some(args) = call.pointer("/function/arguments").and_then(Value::as_str) {
                    slot.2.push_str(args);
                }
            }
            if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
                self.stop = Some(match reason {
                    "stop" => StopReason::End,
                    "tool_calls" | "function_call" => StopReason::ToolCalls,
                    "length" => StopReason::Length,
                    _ => StopReason::Other,
                });
            }
        }
        if let Some(u) = json.get("usage").filter(|u| u.is_object()) {
            self.usage = Usage {
                input_tokens: u.get("prompt_tokens").and_then(Value::as_u64),
                output_tokens: u.get("completion_tokens").and_then(Value::as_u64),
                cached_input_tokens: u
                    .pointer("/prompt_tokens_details/cached_tokens")
                    .and_then(Value::as_u64),
                cache_write_tokens: u
                    .pointer("/prompt_tokens_details/cache_write_tokens")
                    .and_then(Value::as_u64),
                cost: u.get("cost").and_then(number),
                cost_source: u.get("cost").map(|_| "reported".to_owned()),
            };
        }
        Ok(events)
    }

    /// The whole answer. Arguments that are not a JSON object are kept as
    /// their text, so that the assistant answers the call with the error.
    pub fn finish(self) -> Completion {
        let tool_calls: Vec<ToolCall> = self
            .calls
            .into_iter()
            .filter(|(_, name, _)| !name.is_empty())
            .enumerate()
            .map(|(i, (id, name, args))| {
                let arguments = if args.trim().is_empty() {
                    json!({})
                } else {
                    match serde_json::from_str::<Value>(&args) {
                        Ok(v) if v.is_object() => v,
                        _ => Value::String(args),
                    }
                };
                ToolCall {
                    id: if id.is_empty() {
                        format!("call_{i}")
                    } else {
                        id
                    },
                    name,
                    arguments,
                }
            })
            .collect();
        let stop = self.stop.unwrap_or(if tool_calls.is_empty() {
            StopReason::End
        } else {
            StopReason::ToolCalls
        });
        Completion {
            text: self.text,
            tool_calls,
            usage: self.usage,
            stop,
        }
    }
}
