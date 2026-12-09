//! The OpenVision expression language.
//!
//! An expression is a small, typed, side-effect-free formula bound to a node
//! input or defining a variable: `abs($measure.width - nominal) <= tolerance`.
//! The language is specified in `docs/expressions.md`.
//!
//! Use is in three steps, each done once and kept:
//!
//! 1. [`parse`] turns text into an [`Expr`] (syntax only) and tells what the
//!    expression refers to ([`Expr::references`]).
//! 2. [`check`] resolves names through a [`Scope`], resolves function calls
//!    against the [`ov_core::Registry`], checks types and produces a
//!    [`Compiled`] expression.
//! 3. [`Compiled::evaluate`] computes the value. It never looks at the text
//!    again.
//!
//! This crate knows no function by name: `abs` is registered by the standard
//! library like any extension function. It depends on `ov-core` only.

mod check;
mod eval;
mod language;
mod lexer;
mod parser;

use std::sync::atomic::{AtomicU64, Ordering};

use ov_core::TextSpan;

pub use check::{Checked, Missing, Scope, check};
pub use eval::{Compiled, EvalError};
pub use language::{FormInfo, LanguageInfo, LanguageLimits, OperatorInfo, language};
pub use parser::{Expr, Reference, References, parse};

/// Longest accepted expression text, in bytes.
pub const MAX_SOURCE_LEN: usize = 4096;
/// Deepest accepted nesting of parentheses, lists, calls and the like.
pub const MAX_DEPTH: usize = 32;
/// Highest accepted syntax tree; bounds chains such as `a + b + c + …`.
pub const MAX_TREE_DEPTH: usize = 128;

/// What kind of problem an [`ExprError`] reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Syntax,
    /// Too long or too deeply nested.
    TooComplex,
    UnknownVariable,
    UnknownInput,
    UnknownNode,
    UnknownPort,
    UnknownFunction,
    UnknownField,
    /// The types do not fit.
    Type,
    /// Quantities of different physical dimensions are combined.
    Dimension,
    /// A literal whose type depends on its context has none
    /// (`none`, `#variant`, `[]`, `{…}`).
    Untyped,
}

impl ErrorKind {
    /// The stable diagnostic code for this kind of problem.
    pub fn code(self) -> &'static str {
        match self {
            ErrorKind::Syntax => "expression-syntax",
            ErrorKind::TooComplex => "expression-too-complex",
            ErrorKind::UnknownVariable => "unknown-variable",
            ErrorKind::UnknownInput => "unknown-workflow-input",
            ErrorKind::UnknownNode => "unknown-source-node",
            ErrorKind::UnknownPort => "unknown-output-port",
            ErrorKind::UnknownFunction => "unknown-function",
            ErrorKind::UnknownField => "unknown-field",
            ErrorKind::Type => "type-mismatch",
            ErrorKind::Dimension => "dimension-mismatch",
            ErrorKind::Untyped => "untyped-expression",
        }
    }
}

/// A problem found while parsing or checking, with the part of the text it
/// is about.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct ExprError {
    pub kind: ErrorKind,
    pub span: TextSpan,
    pub message: String,
}

impl ExprError {
    pub fn new(kind: ErrorKind, span: TextSpan, message: impl Into<String>) -> Self {
        Self {
            kind,
            span,
            message: message.into(),
        }
    }
}

/// The 1-based line and column (in characters) of a byte offset.
pub fn position(source: &str, offset: usize) -> (usize, usize) {
    let mut end = offset.min(source.len());
    while !source.is_char_boundary(end) {
        end -= 1;
    }
    let before = &source[..end];
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
    (line, column)
}

static PARSES: AtomicU64 = AtomicU64::new(0);

fn count_parse() {
    PARSES.fetch_add(1, Ordering::Relaxed);
}

/// How many times [`parse`] has been called in this process. A diagnostic
/// counter: it lets a test or benchmark show that running a compiled
/// workflow parses nothing.
pub fn parse_count() -> u64 {
    PARSES.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_count_lines_and_characters() {
        let source = "a +\n  é * b";
        assert_eq!(position(source, 0), (1, 1));
        assert_eq!(position(source, 2), (1, 3));
        assert_eq!(position(source, 6), (2, 3));
        // `é` is two bytes; the `*` after it is the fifth character.
        assert_eq!(position(source, 9), (2, 5));
        assert_eq!(position(source, 999), (2, 8));
    }

    #[test]
    fn every_kind_has_a_distinct_kebab_case_code() {
        let kinds = [
            ErrorKind::Syntax,
            ErrorKind::TooComplex,
            ErrorKind::UnknownVariable,
            ErrorKind::UnknownInput,
            ErrorKind::UnknownNode,
            ErrorKind::UnknownPort,
            ErrorKind::UnknownFunction,
            ErrorKind::UnknownField,
            ErrorKind::Type,
            ErrorKind::Untyped,
        ];
        let codes: std::collections::BTreeSet<&str> = kinds.iter().map(|k| k.code()).collect();
        assert_eq!(codes.len(), kinds.len());
        assert!(
            codes
                .iter()
                .all(|code| { code.chars().all(|c| c.is_ascii_lowercase() || c == '-') })
        );
    }
}
