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
pub mod claims;
pub mod context;
pub mod conversation;
pub mod credentials;
pub mod host;
pub mod mock;
pub mod mode;
pub mod policy;
pub mod proposal;
pub mod provider;
pub mod transfer;

pub use assistant::{Assistant, AssistantEvent, TurnEnd};
pub use host::{Activity, Host, HostState, ImageAttachment, ImageRegion, Progress};
pub use mode::Mode;
pub use proposal::Proposal;
pub use provider::{
    Capabilities, Completion, ErrorKind, Message, ModelInfo, ModelProvider, Part, ProviderError,
    ProviderInfo, Request, StreamEvent, ToolCall, ToolDefinition, Usage,
};

#[cfg(all(test, feature = "ts"))]
mod bindings {
    use ts_rs::TS;

    /// `cargo test -p ov-assistant --features ts export_bindings`
    #[test]
    fn export_bindings_assistant() {
        let config = ts_rs::Config::from_env();
        crate::AssistantEvent::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        crate::TurnEnd::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        crate::conversation::Conversation::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        crate::context::ContextCard::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        crate::ModelInfo::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        crate::ProviderInfo::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        crate::budget::Limits::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        crate::budget::Spent::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        crate::host::Progress::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        crate::host::HostState::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        crate::host::ImageAttachment::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        crate::host::ProviderView::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        crate::host::ProviderKind::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        crate::policy::ProjectPolicy::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        crate::host::ChangedReference::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        crate::assistant::PointedShape::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        crate::claims::NumberCheck::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        crate::claims::Derived::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        crate::assistant::ResumeNote::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        crate::assistant::Listing::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
        crate::conversation::Listed::export_all(&config).unwrap_or_else(|e| panic!("{e}"));
    }
}
