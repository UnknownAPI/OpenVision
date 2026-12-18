//! The provider interface (ADR 0088): what the assistant asks of a model
//! endpoint, independent of any vendor. No model identifier is written
//! here; models come from discovery or from the person's configuration.

use ov_core::CancellationToken;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::transfer::TransferClass;

/// Which endpoint a provider talks to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct ProviderInfo {
    /// The adapter: `openai-compatible`, `anthropic`, `gemini`, `mock`.
    pub kind: String,
    /// The base address, without credentials.
    pub endpoint: String,
    /// Derived from the endpoint, never declared by it.
    pub transfer: TransferClass,
}

/// What a model can take and do. `None` is unknown, never yes: the
/// assistant sends only what is known to be supported.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct Capabilities {
    pub image_input: Option<bool>,
    pub tool_calls: Option<bool>,
    pub parallel_tool_calls: Option<bool>,
    pub streaming: Option<bool>,
    /// Whether the provider reads an unchanged request prefix from a cache
    /// at a lower price (explicit breakpoints or automatic).
    pub prompt_cache: Option<bool>,
    pub context_length: Option<u64>,
    pub output_limit: Option<u64>,
}

/// Prices per token in US dollars, where the endpoint lists them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct Prices {
    pub input: Option<f64>,
    pub output: Option<f64>,
    pub cached_input: Option<f64>,
    pub cache_write: Option<f64>,
}

/// One model an endpoint offers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct ModelInfo {
    pub id: String,
    pub name: Option<String>,
    pub capabilities: Capabilities,
    pub prices: Prices,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
#[serde(rename_all = "snake_case")]
pub enum Role {
    User,
    Assistant,
    Tool,
}

/// A piece of a message.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Part {
    Text {
        text: String,
    },
    /// Pixels the model receives; `reference` says what they are (a run
    /// output, a region of a sample) so that a later turn can ask for them
    /// again once they have left the context.
    Image {
        media_type: String,
        data_base64: String,
        reference: String,
    },
}

/// A tool call as the model made it, assembled and checked: `arguments`
/// is a JSON object.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub arguments: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct Message {
    pub role: Role,
    pub parts: Vec<Part>,
    /// The calls of an assistant message.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCall>,
    /// The call a tool message answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

impl Message {
    pub fn user(text: impl Into<String>) -> Self {
        Self {
            role: Role::User,
            parts: vec![Part::Text { text: text.into() }],
            tool_calls: vec![],
            tool_call_id: None,
        }
    }

    pub fn text(&self) -> String {
        self.parts
            .iter()
            .filter_map(|p| match p {
                Part::Text { text } => Some(text.as_str()),
                Part::Image { .. } => None,
            })
            .collect::<Vec<_>>()
            .join("")
    }

    pub fn images(&self) -> usize {
        self.parts
            .iter()
            .filter(|p| matches!(p, Part::Image { .. }))
            .count()
    }
}

/// A tool the model may call, with the schema derived by the tool layer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub parameters: Value,
}

/// One request to a model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct Request {
    pub model: String,
    pub system: String,
    pub messages: Vec<Message>,
    pub tools: Vec<ToolDefinition>,
    pub max_output_tokens: u32,
    /// Indices of messages after which the prefix should be cached, for
    /// providers that take explicit breakpoints; others ignore it.
    pub cache_breakpoints: Vec<usize>,
}

/// Tokens and cost as the provider reported them. A field the provider did
/// not report is `None`, never 0.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct Usage {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cached_input_tokens: Option<u64>,
    pub cache_write_tokens: Option<u64>,
    /// US dollars.
    pub cost: Option<f64>,
    /// `reported` by the provider or `estimated` from listed prices.
    pub cost_source: Option<String>,
}

impl Usage {
    /// Adds `other`, keeping unknown as unknown only when neither knows.
    pub fn add(&mut self, other: &Usage) {
        fn sum<T: std::ops::Add<Output = T> + Copy>(a: Option<T>, b: Option<T>) -> Option<T> {
            match (a, b) {
                (Some(a), Some(b)) => Some(a + b),
                (a, None) => a,
                (None, b) => b,
            }
        }
        self.input_tokens = sum(self.input_tokens, other.input_tokens);
        self.output_tokens = sum(self.output_tokens, other.output_tokens);
        self.cached_input_tokens = sum(self.cached_input_tokens, other.cached_input_tokens);
        self.cache_write_tokens = sum(self.cache_write_tokens, other.cache_write_tokens);
        self.cost = sum(self.cost, other.cost);
        if other.cost_source.is_some() {
            self.cost_source.clone_from(&other.cost_source);
        }
    }
}

/// What arrives while a model answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamEvent {
    TextDelta {
        text: String,
    },
    /// A complete call, checked before anything acts on it.
    ToolCall {
        call: ToolCall,
    },
    Usage {
        usage: Usage,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    /// The model ended its answer.
    End,
    /// It asks for tool results.
    ToolCalls,
    /// The output limit was reached.
    Length,
    Other,
}

/// A whole answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
pub struct Completion {
    pub text: String,
    pub tool_calls: Vec<ToolCall>,
    pub usage: Usage,
    pub stop: StopReason,
}

/// The normalized failures of a provider (spec section 3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
#[serde(rename_all = "kebab-case")]
pub enum ErrorKind {
    Auth,
    NotFound,
    RateLimited,
    ContextTooLong,
    UnsupportedInput,
    MalformedToolCall,
    Network,
    Timeout,
    ProviderError,
    Cancelled,
    /// Refused before sending: the request could exceed the budget.
    Budget,
    /// Refused before sending: the person has not consented to a transfer.
    TransferConsent,
    /// The provider refused for the account: no credits or quota left
    /// (HTTP 402). Never retried; the person adds credits.
    Billing,
}

impl ErrorKind {
    pub fn code(self) -> &'static str {
        match self {
            ErrorKind::Auth => "auth",
            ErrorKind::NotFound => "not-found",
            ErrorKind::RateLimited => "rate-limited",
            ErrorKind::ContextTooLong => "context-too-long",
            ErrorKind::UnsupportedInput => "unsupported-input",
            ErrorKind::MalformedToolCall => "malformed-tool-call",
            ErrorKind::Network => "network",
            ErrorKind::Timeout => "timeout",
            ErrorKind::ProviderError => "provider-error",
            ErrorKind::Cancelled => "cancelled",
            ErrorKind::Budget => "budget",
            ErrorKind::TransferConsent => "transfer-consent",
            ErrorKind::Billing => "billing",
        }
    }

    /// Whether the same model request may be sent again (never a tool call).
    pub fn retryable(self) -> bool {
        matches!(
            self,
            ErrorKind::RateLimited | ErrorKind::Network | ErrorKind::Timeout
        )
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "assistant/"))]
#[error("{}: {message}", kind.code())]
pub struct ProviderError {
    pub kind: ErrorKind,
    pub message: String,
    /// Seconds, when the provider says when to try again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after: Option<u64>,
}

impl ProviderError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            retry_after: None,
        }
    }
}

/// A model endpoint. Implementations make the network requests; calls block
/// the calling thread (the assistant runs on its own) and end promptly when
/// `cancel` is set, with [`ErrorKind::Cancelled`].
pub trait ModelProvider: Send + Sync {
    fn info(&self) -> ProviderInfo;

    /// The models the endpoint lists, with what it says about them. An
    /// endpoint that lists none answers with an empty list: the model is
    /// then the one configured.
    fn models(&self, cancel: &CancellationToken) -> Result<Vec<ModelInfo>, ProviderError>;

    /// One answer, streamed into `sink` as it arrives and returned whole.
    fn complete(
        &self,
        request: &Request,
        cancel: &CancellationToken,
        sink: &mut dyn FnMut(StreamEvent),
    ) -> Result<Completion, ProviderError>;
}
