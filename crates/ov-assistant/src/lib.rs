//! The engineering assistant of OpenVision (ADR 0088 to 0091).
//!
//! A conversation with a model that works through the same agent tools as
//! every other agent ([`ov_agent::AgentService`]): what it may do is the
//! grant of its [`Mode`], enforced by the tool layer; changes to a workflow
//! are [`Proposal`]s a person accepts; consequential operations wait for a
//! person's [`approval`](approval::Approvals); the budget is checked before
//! each request; what leaves the computer passes the [transfer
//! gate](transfer::TransferGate). The crate makes no network request: a
//! [`ModelProvider`] is implemented elsewhere (the OpenAI-compatible
//! adapter, the [mock](mock::MockProvider) for tests).

pub mod approval;
pub mod assistant;
pub mod budget;
pub mod context;
pub mod conversation;
pub mod credentials;
pub mod mock;
pub mod mode;
pub mod proposal;
pub mod provider;
pub mod transfer;

pub use assistant::{Assistant, AssistantEvent, TurnEnd};
pub use mode::Mode;
pub use proposal::Proposal;
pub use provider::{
    Capabilities, Completion, ErrorKind, Message, ModelInfo, ModelProvider, Part, ProviderError,
    ProviderInfo, Request, StreamEvent, ToolCall, ToolDefinition, Usage,
};
