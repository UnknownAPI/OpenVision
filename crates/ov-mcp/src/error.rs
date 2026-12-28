//! Errors of tool calls: a stable code, a message and, where there are
//! some, diagnostics. Every error leaves the server's documents unchanged.

use ov_core::Diagnostic;
use ov_session::{DatasetError, ErrorView, PatchError, SessionError};
use serde::Serialize;

/// The schema of an error result (`structuredContent` of a tool result
/// with `isError: true`).
pub const ERROR_SCHEMA: &str = "openvision.mcp.error";

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ToolError {
    /// Stable, kebab-case; listed in `docs/mcp.md`.
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<Diagnostic>,
    /// Further structured facts (the operation of a patch that was
    /// rejected, the revision a document is at).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
}

impl ToolError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            message: message.into(),
            diagnostics: Vec::new(),
            details: None,
        }
    }

    pub fn with_details(mut self, details: serde_json::Value) -> Self {
        self.details = Some(details);
        self
    }

    pub fn invalid_arguments(message: impl Into<String>) -> Self {
        Self::new("invalid-arguments", message)
    }

    /// The error as the JSON a client receives.
    pub fn to_json(&self) -> serde_json::Value {
        let mut value = serde_json::to_value(self).unwrap_or_default();
        if let Some(object) = value.as_object_mut() {
            object.insert("schema".into(), ERROR_SCHEMA.into());
            object.insert("schema_version".into(), crate::SCHEMA_VERSION.into());
        }
        value
    }
}

impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl From<&SessionError> for ToolError {
    fn from(error: &SessionError) -> Self {
        let view = ErrorView::from(error);
        // A placement error names its precise cause (`frame-mismatch`,
        // `stale-fixture`); other kinds are codes already.
        let code = match error {
            SessionError::Placement { code, .. }
            | SessionError::Plot { code, .. }
            | SessionError::Comparison { code, .. } => code.to_string(),
            SessionError::Dataset(dataset) => dataset.code().to_owned(),
            SessionError::Measure(measure) => measure.code().to_owned(),
            SessionError::Resource(resource) => resource.code.to_owned(),
            _ => view.kind.replace('_', "-"),
        };
        Self {
            code,
            message: view.message,
            diagnostics: view.diagnostics,
            details: None,
        }
    }
}

impl From<DatasetError> for ToolError {
    fn from(error: DatasetError) -> Self {
        Self::new(error.code(), error.to_string())
    }
}

impl From<SessionError> for ToolError {
    fn from(error: SessionError) -> Self {
        Self::from(&error)
    }
}

impl From<PatchError> for ToolError {
    fn from(error: PatchError) -> Self {
        let view = error.view();
        Self {
            code: view.code.clone(),
            message: view.message.clone(),
            diagnostics: view.diagnostics.clone(),
            details: Some(serde_json::json!({
                "operation": view.operation,
                "reason": view.reason,
            })),
        }
    }
}
