//! Why an input was refused.

use serde::{Deserialize, Serialize};

/// An input no metric can be computed from. [`MetricsError::code`] is
/// stable, the sentence is for people.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum MetricsError {
    /// A value is NaN or infinite.
    #[error("{what} contains a value that is not a finite number")]
    NotFinite { what: String },
    /// Two lists that belong together have different lengths.
    #[error("{what} must have the same length, but have {left} and {right}")]
    LengthMismatch {
        what: String,
        left: usize,
        right: usize,
    },
    /// An argument is outside what the function accepts.
    #[error("{message}")]
    InvalidArgument { message: String },
    /// The readings do not form the study that was asked for.
    #[error("{message}")]
    StudyRefused { code: String, message: String },
}

impl MetricsError {
    /// The stable kebab-case code.
    pub fn code(&self) -> &str {
        match self {
            Self::NotFinite { .. } => "not-finite",
            Self::LengthMismatch { .. } => "length-mismatch",
            Self::InvalidArgument { .. } => "invalid-argument",
            Self::StudyRefused { code, .. } => code,
        }
    }

    pub(crate) fn argument(message: impl Into<String>) -> Self {
        Self::InvalidArgument {
            message: message.into(),
        }
    }

    pub(crate) fn study(code: &str, message: impl Into<String>) -> Self {
        Self::StudyRefused {
            code: code.to_owned(),
            message: message.into(),
        }
    }
}
