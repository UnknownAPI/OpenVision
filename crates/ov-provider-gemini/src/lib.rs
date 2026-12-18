//! The Gemini provider (ADR 0088): `POST {endpoint}/models/{model}:streamGenerateContent`
//! with function calls, images and streaming (server-sent events), and
//! `GET {endpoint}/models` for discovery, which says each model's limits.
//! A function result answers by the function's name, as the protocol wants;
//! images a tool returned go with it as inline data. Nothing here names a
//! model.

use std::collections::BTreeMap;
use std::time::Duration;

use ov_assistant::credentials::Secret;
use ov_assistant::provider::{Prices, Role, StopReason};
use ov_assistant::transfer::TransferClass;
use ov_assistant::{
    Capabilities, Completion, ErrorKind, ModelInfo, ModelProvider, Part, ProviderError,
    ProviderInfo, Request, StreamEvent, ToolCall, Usage,
};
use ov_core::CancellationToken;
use ov_provider_http::{Lines, Transport, error, from_status};
use serde_json::{Value, json};

#[derive(Clone, Debug)]
pub struct Options {
    /// The base address, e.g. `https://generativelanguage.googleapis.com/v1beta`.
    pub endpoint: String,
    pub timeout: Duration,
    /// What the person declared; discovered limits take precedence.
    pub declared: Capabilities,
}

impl Options {
    pub fn new(endpoint: &str) -> Self {
        Self {
            endpoint: endpoint.trim_end_matches('/').to_owned(),
            timeout: Duration::from_secs(300),
            declared: Capabilities::default(),
        }
    }
}

pub struct Gemini {
    options: Options,
    secret: Option<Secret>,
    transport: Transport,
}

impl Gemini {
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
        match &self.secret {
            Some(s) => request.header("x-goog-api-key", s.expose()),
            None => request,
        }
    }
}

impl ModelProvider for Gemini {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            kind: "gemini".into(),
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
        let url = format!(
            "{}/models/{}:streamGenerateContent?alt=sse",
            self.options.endpoint, request.model
        );
        let body = body(request);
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

/// The models of a `/models` answer that generate content, with the limits
/// it states; images and tools stay as declared, the list does not say.
pub fn parse_models(json: &Value, declared: &Capabilities) -> Vec<ModelInfo> {
    json.get("models")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|m| {
            m.get("supportedGenerationMethods")
                .and_then(Value::as_array)
                .is_none_or(|l| l.iter().any(|v| v.as_str() == Some("generateContent")))
        })
        .filter_map(|m| {
            let name = m.get("name").and_then(Value::as_str)?;
            Some(ModelInfo {
                id: name.strip_prefix("models/").unwrap_or(name).to_owned(),
                name: m
                    .get("displayName")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                capabilities: Capabilities {
                    streaming: declared.streaming.or(Some(true)),
                    context_length: m
                        .get("inputTokenLimit")
                        .and_then(Value::as_u64)
                        .or(declared.context_length),
                    output_limit: m
                        .get("outputTokenLimit")
                        .and_then(Value::as_u64)
                        .or(declared.output_limit),
                    ..declared.clone()
                },
                prices: Prices::default(),
            })
        })
        .collect()
}

fn part(p: &Part) -> Value {
    match p {
        Part::Text { text } => json!({"text": text}),
        Part::Image {
            media_type,
            data_base64,
            ..
        } => json!({"inlineData": {"mimeType": media_type, "data": data_base64}}),
    }
}

/// The request body. A tool result names the function it answers (found
/// from the call's id), and turns of the same role are joined.
pub fn body(request: &Request) -> Value {
    let mut names: BTreeMap<&str, &str> = BTreeMap::new();
    let mut turns: Vec<(&str, Vec<Value>)> = vec![];
    for m in &request.messages {
        let (role, parts): (&str, Vec<Value>) = match m.role {
            Role::User => ("user", m.parts.iter().map(part).collect()),
            Role::Assistant => {
                let mut parts: Vec<Value> = m
                    .parts
                    .iter()
                    .filter(|p| !matches!(p, Part::Text { text } if text.is_empty()))
                    .map(part)
                    .collect();
                for c in &m.tool_calls {
                    names.insert(&c.id, &c.name);
                    let args = match &c.arguments {
                        Value::Object(_) => c.arguments.clone(),
                        other => json!({"unparsed": other}),
                    };
                    parts.push(json!({"functionCall": {"id": c.id, "name": c.name, "args": args}}));
                }
                ("model", parts)
            }
            Role::Tool => {
                let id = m.tool_call_id.as_deref().unwrap_or("");
                let text: String = m
                    .parts
                    .iter()
                    .filter_map(|p| match p {
                        Part::Text { text } => Some(text.as_str()),
                        Part::Image { .. } => None,
                    })
                    .collect();
                let mut parts = vec![json!({"functionResponse": {
                    "id": id,
                    "name": names.get(id).copied().unwrap_or(""),
                    "response": {"content": text},
                }})];
                parts.extend(
                    m.parts
                        .iter()
                        .filter(|p| matches!(p, Part::Image { .. }))
                        .map(part),
                );
                ("user", parts)
            }
        };
        if parts.is_empty() {
            continue;
        }
        match turns.last_mut() {
            Some((r, existing)) if *r == role => existing.extend(parts),
            _ => turns.push((role, parts)),
        }
    }
    let mut out = json!({
        "systemInstruction": {"parts": [{"text": request.system}]},
        "contents": turns.into_iter().map(|(role, parts)| json!({"role": role, "parts": parts})).collect::<Vec<_>>(),
        "generationConfig": {"maxOutputTokens": request.max_output_tokens},
    });
    if !request.tools.is_empty() {
        out["tools"] = json!([{"functionDeclarations": request.tools.iter()
            .map(|t| json!({"name": t.name, "description": t.description, "parametersJsonSchema": t.parameters}))
            .collect::<Vec<_>>()}]);
    }
    out
}

/// Builds a completion from the streamed responses; each carries whole
/// function calls, text in pieces and the usage so far.
#[derive(Default)]
pub struct Reader {
    text: String,
    calls: Vec<ToolCall>,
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
        if let Some(e) = json.get("error") {
            let code = e.get("code").and_then(Value::as_u64).unwrap_or(500) as u16;
            self.failure = Some(from_status(code, &json.to_string(), None));
            return Ok(vec![]);
        }
        let mut events = vec![];
        let candidate = json.pointer("/candidates/0");
        for p in candidate
            .and_then(|c| c.pointer("/content/parts"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(text) = p.get("text").and_then(Value::as_str)
                && !text.is_empty()
                && p.get("thought").and_then(Value::as_bool) != Some(true)
            {
                self.text.push_str(text);
                events.push(StreamEvent::TextDelta {
                    text: text.to_owned(),
                });
            }
            if let Some(call) = p.get("functionCall") {
                let n = self.calls.len();
                self.calls.push(ToolCall {
                    id: call
                        .get("id")
                        .and_then(Value::as_str)
                        .map_or_else(|| format!("call_{n}"), str::to_owned),
                    name: call
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    arguments: match call.get("args") {
                        Some(v @ Value::Object(_)) => v.clone(),
                        None | Some(Value::Null) => json!({}),
                        Some(other) => Value::String(other.to_string()),
                    },
                });
            }
        }
        if let Some(reason) = candidate
            .and_then(|c| c.get("finishReason"))
            .and_then(Value::as_str)
        {
            self.stop = Some(match reason {
                "STOP" => StopReason::End,
                "MAX_TOKENS" => StopReason::Length,
                _ => StopReason::Other,
            });
        }
        if let Some(u) = json.get("usageMetadata") {
            self.usage.input_tokens = u.get("promptTokenCount").and_then(Value::as_u64);
            self.usage.output_tokens = u.get("candidatesTokenCount").and_then(Value::as_u64);
            self.usage.cached_input_tokens =
                u.get("cachedContentTokenCount").and_then(Value::as_u64);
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
            .filter(|c| !c.name.is_empty())
            .collect();
        // The protocol ends a turn with calls as `STOP`.
        let stop = match self.stop {
            _ if !tool_calls.is_empty() => StopReason::ToolCalls,
            Some(s) => s,
            None => StopReason::End,
        };
        Ok(Completion {
            text: self.text,
            tool_calls,
            usage: self.usage,
            stop,
        })
    }
}
