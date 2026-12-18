//! A deterministic provider for tests and graphical CI: it answers from a
//! script and records every request. It is never offered as a provider in
//! the application, and runs with it are never presented as
//! demonstrations.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use ov_core::CancellationToken;
use serde_json::Value;

use crate::provider::{
    Capabilities, Completion, ErrorKind, ModelInfo, ModelProvider, ProviderError, ProviderInfo,
    Request, StopReason, StreamEvent, ToolCall, Usage,
};
use crate::transfer::TransferClass;

/// One scripted answer.
#[derive(Clone, Debug)]
pub enum Step {
    /// Text in the given pieces, then tool calls (`(id, name, arguments)`).
    Answer {
        text: Vec<String>,
        calls: Vec<(String, String, Value)>,
        usage: Usage,
    },
    /// A tool call whose arguments are not a JSON object.
    Malformed {
        id: String,
        name: String,
        raw: String,
    },
    /// Fails at once; a failure that may be retried may be at once.
    Fail(ErrorKind, String),
    /// Streams this text, then the connection breaks (`network`).
    Interrupted(String),
    /// Streams this text a word every `pace_ms` (to measure the window
    /// while an answer arrives at the pace of a model).
    Paced { text: String, pace_ms: u64 },
    /// Waits until cancelled (to test cancellation).
    Hang,
}

impl Step {
    pub fn text(text: &str) -> Self {
        Step::Answer {
            text: text.split_inclusive(' ').map(str::to_owned).collect(),
            calls: vec![],
            usage: Usage::default(),
        }
    }

    pub fn call(id: &str, name: &str, arguments: Value) -> Self {
        Step::Answer {
            text: vec![],
            calls: vec![(id.into(), name.into(), arguments)],
            usage: Usage::default(),
        }
    }

    pub fn with_usage(self, usage: Usage) -> Self {
        match self {
            Step::Answer { text, calls, .. } => Step::Answer { text, calls, usage },
            other => other,
        }
    }
}

/// A script as a file, for graphical CI: `[{"text": "…"}, {"call":
/// {"id": "c1", "name": "list_files", "arguments": {}}}, {"fail":
/// "rate-limited"}, {"hang": true}]`. Documents are numbered in the order
/// they are opened or adopted (`d1`, `d2`, …), so a script can name them.
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScriptStep {
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub call: Option<ScriptCall>,
    #[serde(default)]
    pub fail: Option<ErrorKind>,
    #[serde(default)]
    pub hang: bool,
    /// With `text`: a word every this many milliseconds.
    #[serde(default)]
    pub pace_ms: Option<u64>,
}

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScriptCall {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub arguments: Value,
}

/// The steps of a script file's text.
pub fn script(text: &str) -> Result<Vec<Step>, serde_json::Error> {
    let steps: Vec<ScriptStep> = serde_json::from_str(text)?;
    Ok(steps
        .into_iter()
        .map(|s| {
            if s.hang {
                Step::Hang
            } else if let Some(kind) = s.fail {
                Step::Fail(kind, "scripted failure".into())
            } else if let (Some(text), Some(pace_ms)) = (s.text.clone(), s.pace_ms) {
                Step::Paced { text, pace_ms }
            } else {
                Step::Answer {
                    text: s
                        .text
                        .map(|t| t.split_inclusive(' ').map(str::to_owned).collect())
                        .unwrap_or_default(),
                    calls: s
                        .call
                        .map(|c| vec![(c.id, c.name, c.arguments)])
                        .unwrap_or_default(),
                    usage: Usage::default(),
                }
            }
        })
        .collect())
}

pub struct MockProvider {
    endpoint: String,
    pub model: ModelInfo,
    script: Mutex<VecDeque<Step>>,
    /// Every request received, in order.
    pub requests: Arc<Mutex<Vec<Request>>>,
}

impl MockProvider {
    /// A mock at `endpoint` (its transfer class follows from it) with a
    /// model that takes images and tools.
    pub fn new(endpoint: &str, steps: Vec<Step>) -> Self {
        Self {
            endpoint: endpoint.to_owned(),
            model: ModelInfo {
                id: "fixture-model".into(),
                name: Some("Scripted fixture".into()),
                capabilities: Capabilities {
                    image_input: Some(true),
                    tool_calls: Some(true),
                    parallel_tool_calls: Some(true),
                    streaming: Some(true),
                    prompt_cache: Some(false),
                    context_length: Some(100_000),
                    output_limit: Some(4000),
                },
                prices: Default::default(),
            },
            script: Mutex::new(steps.into()),
            requests: Arc::default(),
        }
    }

    pub fn with_capabilities(mut self, capabilities: Capabilities) -> Self {
        self.model.capabilities = capabilities;
        self
    }
}

impl ModelProvider for MockProvider {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            kind: "mock".into(),
            endpoint: self.endpoint.clone(),
            transfer: TransferClass::of(&self.endpoint),
        }
    }

    fn models(&self, _cancel: &CancellationToken) -> Result<Vec<ModelInfo>, ProviderError> {
        Ok(vec![self.model.clone()])
    }

    fn complete(
        &self,
        request: &Request,
        cancel: &CancellationToken,
        sink: &mut dyn FnMut(StreamEvent),
    ) -> Result<Completion, ProviderError> {
        if let Ok(mut r) = self.requests.lock() {
            r.push(request.clone());
        }
        let step = self
            .script
            .lock()
            .ok()
            .and_then(|mut s| s.pop_front())
            .unwrap_or_else(|| Step::text("(the script has ended)"));
        match step {
            Step::Answer { text, calls, usage } => {
                let mut whole = String::new();
                for piece in text {
                    if cancel.is_cancelled() {
                        return Err(ProviderError::new(ErrorKind::Cancelled, "cancelled"));
                    }
                    whole.push_str(&piece);
                    sink(StreamEvent::TextDelta { text: piece });
                }
                let calls: Vec<ToolCall> = calls
                    .into_iter()
                    .map(|(id, name, arguments)| ToolCall {
                        id,
                        name,
                        arguments,
                    })
                    .collect();
                for call in &calls {
                    sink(StreamEvent::ToolCall { call: call.clone() });
                }
                sink(StreamEvent::Usage {
                    usage: usage.clone(),
                });
                Ok(Completion {
                    text: whole,
                    stop: if calls.is_empty() {
                        StopReason::End
                    } else {
                        StopReason::ToolCalls
                    },
                    tool_calls: calls,
                    usage,
                })
            }
            Step::Malformed { id, name, raw } => Err(ProviderError::new(
                ErrorKind::MalformedToolCall,
                format!("call {id} of `{name}`: arguments are not a JSON object: {raw}"),
            )),
            Step::Fail(kind, message) => {
                let mut e = ProviderError::new(kind, message);
                if kind.retryable() {
                    e.retry_after = Some(0);
                }
                Err(e)
            }
            Step::Paced { text, pace_ms } => {
                for word in text.split_inclusive(' ') {
                    if cancel.is_cancelled() {
                        return Err(ProviderError::new(ErrorKind::Cancelled, "cancelled"));
                    }
                    sink(StreamEvent::TextDelta {
                        text: word.to_owned(),
                    });
                    std::thread::sleep(std::time::Duration::from_millis(pace_ms));
                }
                Ok(Completion {
                    text,
                    tool_calls: vec![],
                    usage: Usage::default(),
                    stop: StopReason::End,
                })
            }
            Step::Interrupted(text) => {
                for word in text.split_inclusive(' ') {
                    sink(StreamEvent::TextDelta {
                        text: word.to_owned(),
                    });
                }
                Err(ProviderError::new(
                    ErrorKind::Network,
                    "the connection broke",
                ))
            }
            Step::Hang => {
                while !cancel.is_cancelled() {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(ProviderError::new(ErrorKind::Cancelled, "cancelled"))
            }
        }
    }
}
