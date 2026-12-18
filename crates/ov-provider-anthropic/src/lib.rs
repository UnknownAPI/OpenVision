//! The Anthropic provider (ADR 0088): `POST {endpoint}/messages` with tools,
//! images and streaming, and `GET {endpoint}/models` for discovery. Tool
//! results carry their images in this protocol, so a picture a tool returned
//! stays with its result. Nothing here names a model: what a model can do is
//! what the person declared, the protocol says nothing of it.

use std::time::Duration;

use ov_assistant::credentials::Secret;
use ov_assistant::provider::{Prices, Role, StopReason};
use ov_assistant::transfer::TransferClass;
use ov_assistant::{
    Capabilities, Completion, ErrorKind, ModelInfo, ModelProvider, Part, ProviderError,
    ProviderInfo, Request, StreamEvent, ToolCall, Usage,
};
use ov_core::CancellationToken;
use ov_provider_http::{Lines, Transport, arguments, error, from_status};
use serde_json::{Value, json};

/// The version of the protocol the requests are written in (a header the
/// API requires), not a model.
pub const API_VERSION: &str = "2023-06-01";

#[derive(Clone, Debug)]
pub struct Options {
    /// The base address, e.g. `https://api.anthropic.com/v1`.
    pub endpoint: String,
    pub timeout: Duration,
    /// Mark cache breakpoints (`cache_control`) on the system text and the
    /// messages the assistant chose.
    pub cache_breakpoints: bool,
    /// What the person declared about the models; the protocol's model list
    /// says nothing of capabilities.
    pub declared: Capabilities,
}

impl Options {
    pub fn new(endpoint: &str) -> Self {
        Self {
            endpoint: endpoint.trim_end_matches('/').to_owned(),
            timeout: Duration::from_secs(300),
            cache_breakpoints: false,
            declared: Capabilities::default(),
        }
    }
}

pub struct Anthropic {
    options: Options,
    secret: Option<Secret>,
    transport: Transport,
}

impl Anthropic {
    /// Creating it makes no request.
    pub fn new(options: Options, secret: Option<Secret>) -> Result<Self, ProviderError> {
        Ok(Self {
            transport: Transport::new(options.timeout)?,
            options,
            secret,
        })
    }

    fn authorized(
        &self,
        request: ov_provider_http::RequestBuilder,
    ) -> ov_provider_http::RequestBuilder {
        let request = request.header("anthropic-version", API_VERSION);
        match &self.secret {
            Some(s) => request.header("x-api-key", s.expose()),
            None => request,
        }
    }
}

impl ModelProvider for Anthropic {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            kind: "anthropic".into(),
            endpoint: self.options.endpoint.clone(),
            transfer: TransferClass::of(&self.options.endpoint),
        }
    }

    fn models(&self, cancel: &CancellationToken) -> Result<Vec<ModelInfo>, ProviderError> {
        let url = format!("{}/models", self.options.endpoint);
        let json = self
            .transport
            .json(self.authorized(self.transport.client().get(url)), cancel)?;
        Ok(parse_models(&json, &self.options.declared))
    }

    fn complete(
        &self,
        request: &Request,
        cancel: &CancellationToken,
        sink: &mut dyn FnMut(StreamEvent),
    ) -> Result<Completion, ProviderError> {
        let url = format!("{}/messages", self.options.endpoint);
        let body = body(request, &self.options);
        let http = self.authorized(self.transport.client().post(url).json(&body));
        let reader = self
            .transport
            .stream(http, Reader::default(), cancel, sink)?;
        let completion = reader.finish()?;
        for call in &completion.tool_calls {
            sink(StreamEvent::ToolCall { call: call.clone() });
        }
        sink(StreamEvent::Usage {
            usage: completion.usage.clone(),
        });
        Ok(completion)
    }
}

/// The models of a `/models` answer: their names, and what the person
/// declared, since the list says nothing more.
pub fn parse_models(json: &Value, declared: &Capabilities) -> Vec<ModelInfo> {
    json.get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| {
            Some(ModelInfo {
                id: m.get("id").and_then(Value::as_str)?.to_owned(),
                name: m
                    .get("display_name")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                capabilities: Capabilities {
                    streaming: declared.streaming.or(Some(true)),
                    ..declared.clone()
                },
                prices: Prices::default(),
            })
        })
        .collect()
}

fn block(part: &Part) -> Value {
    match part {
        Part::Text { text } => json!({"type": "text", "text": text}),
        Part::Image {
            media_type,
            data_base64,
            ..
        } => {
            json!({"type": "image", "source": {"type": "base64", "media_type": media_type, "data": data_base64}})
        }
    }
}

fn mark(blocks: &mut [Value]) {
    if let Some(last) = blocks.last_mut() {
        last["cache_control"] = json!({"type": "ephemeral"});
    }
}

/// The request body. Tool results go in the user turn that follows the
/// calls, with their images; turns of the same role are joined, as the
/// protocol wants them alternating.
pub fn body(request: &Request, options: &Options) -> Value {
    let mut turns: Vec<(String, Vec<Value>)> = vec![];
    for (i, m) in request.messages.iter().enumerate() {
        let (role, mut blocks) = match m.role {
            Role::User => ("user", m.parts.iter().map(block).collect::<Vec<_>>()),
            Role::Assistant => {
                let mut blocks: Vec<Value> = m
                    .parts
                    .iter()
                    .filter(|p| !matches!(p, Part::Text { text } if text.is_empty()))
                    .map(block)
                    .collect();
                blocks.extend(m.tool_calls.iter().map(|c| {
                    let input = match &c.arguments {
                        Value::Object(_) => c.arguments.clone(),
                        // What the model wrote that was not an object goes
                        // back as it was, under a name that says so.
                        other => json!({"unparsed": other}),
                    };
                    json!({"type": "tool_use", "id": c.id, "name": c.name, "input": input})
                }));
                ("assistant", blocks)
            }
            Role::Tool => (
                "user",
                vec![json!({
                    "type": "tool_result",
                    "tool_use_id": m.tool_call_id,
                    "content": m.parts.iter().map(block).collect::<Vec<_>>(),
                })],
            ),
        };
        if options.cache_breakpoints && request.cache_breakpoints.contains(&i) {
            mark(&mut blocks);
        }
        if blocks.is_empty() {
            continue;
        }
        match turns.last_mut() {
            Some((r, existing)) if r == role => existing.extend(blocks),
            _ => turns.push((role.to_owned(), blocks)),
        }
    }
    let mut system = vec![json!({"type": "text", "text": request.system})];
    if options.cache_breakpoints {
        mark(&mut system);
    }
    let mut out = json!({
        "model": request.model,
        "max_tokens": request.max_output_tokens,
        "system": system,
        "messages": turns.into_iter().map(|(role, content)| json!({"role": role, "content": content})).collect::<Vec<_>>(),
        "stream": true,
    });
    if !request.tools.is_empty() {
        out["tools"] = request
            .tools
            .iter()
            .map(|t| json!({"name": t.name, "description": t.description, "input_schema": t.parameters}))
            .collect();
    }
    out
}

/// Builds a completion from the protocol's typed stream events.
#[derive(Default)]
pub struct Reader {
    text: String,
    /// By block index: id, name, the input's text.
    calls: Vec<(usize, String, String, String)>,
    usage: Usage,
    stop: Option<StopReason>,
    failure: Option<ProviderError>,
}

impl Lines for Reader {
    fn line(&mut self, line: &str) -> Result<Vec<StreamEvent>, ProviderError> {
        let Some(data) = line.strip_prefix("data:") else {
            return Ok(vec![]);
        };
        let json: Value = serde_json::from_str(data.trim()).map_err(|e| {
            error(
                ErrorKind::ProviderError,
                format!("a stream event is not JSON: {e}"),
            )
        })?;
        let mut events = vec![];
        match json.get("type").and_then(Value::as_str).unwrap_or("") {
            "message_start" => {
                if let Some(u) = json.pointer("/message/usage") {
                    self.usage.input_tokens = u.get("input_tokens").and_then(Value::as_u64);
                    self.usage.cached_input_tokens =
                        u.get("cache_read_input_tokens").and_then(Value::as_u64);
                    self.usage.cache_write_tokens =
                        u.get("cache_creation_input_tokens").and_then(Value::as_u64);
                    self.usage.output_tokens = u.get("output_tokens").and_then(Value::as_u64);
                }
            }
            "content_block_start" => {
                let index = json.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                if let Some(b) = json.get("content_block")
                    && b.get("type").and_then(Value::as_str) == Some("tool_use")
                {
                    let text = |k: &str| b.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
                    self.calls
                        .push((index, text("id"), text("name"), String::new()));
                }
            }
            "content_block_delta" => {
                let index = json.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let delta = json.get("delta");
                match delta.and_then(|d| d.get("type")).and_then(Value::as_str) {
                    Some("text_delta") => {
                        if let Some(text) =
                            delta.and_then(|d| d.get("text")).and_then(Value::as_str)
                            && !text.is_empty()
                        {
                            self.text.push_str(text);
                            events.push(StreamEvent::TextDelta {
                                text: text.to_owned(),
                            });
                        }
                    }
                    Some("input_json_delta") => {
                        let part = delta
                            .and_then(|d| d.get("partial_json"))
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if let Some(call) = self.calls.iter_mut().find(|c| c.0 == index) {
                            call.3.push_str(part);
                        }
                    }
                    _ => {}
                }
            }
            "message_delta" => {
                if let Some(reason) = json.pointer("/delta/stop_reason").and_then(Value::as_str) {
                    self.stop = Some(match reason {
                        "end_turn" | "stop_sequence" => StopReason::End,
                        "tool_use" => StopReason::ToolCalls,
                        "max_tokens" => StopReason::Length,
                        _ => StopReason::Other,
                    });
                }
                if let Some(n) = json.pointer("/usage/output_tokens").and_then(Value::as_u64) {
                    self.usage.output_tokens = Some(n);
                }
            }
            "error" => {
                let kind = json
                    .pointer("/error/type")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let status = match kind {
                    "authentication_error" | "permission_error" => 401,
                    "not_found_error" => 404,
                    "rate_limit_error" => 429,
                    "request_too_large" => 413,
                    "invalid_request_error" => 400,
                    _ => 500,
                };
                self.failure = Some(from_status(status, &json.to_string(), None));
            }
            _ => {}
        }
        Ok(events)
    }
}

impl Reader {
    /// The whole answer, or the error the stream ended with.
    pub fn finish(self) -> Result<Completion, ProviderError> {
        if let Some(failure) = self.failure {
            return Err(failure);
        }
        let tool_calls: Vec<ToolCall> = self
            .calls
            .into_iter()
            .filter(|c| !c.2.is_empty())
            .enumerate()
            .map(|(i, (_, id, name, input))| ToolCall {
                id: if id.is_empty() {
                    format!("call_{i}")
                } else {
                    id
                },
                name,
                arguments: arguments(&input),
            })
            .collect();
        let stop = self.stop.unwrap_or(if tool_calls.is_empty() {
            StopReason::End
        } else {
            StopReason::ToolCalls
        });
        Ok(Completion {
            text: self.text,
            tool_calls,
            usage: self.usage,
            stop,
        })
    }
}
