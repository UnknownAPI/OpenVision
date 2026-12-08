//! Functions callable from expressions.
//!
//! A function is a pure computation on values: the same arguments always
//! give the same result, and it has no access to files, devices or the
//! execution context. Extensions register functions through
//! [`crate::Registrar::register_function`] exactly as they register nodes;
//! the expression language itself knows none by name.

use std::fmt;
use std::sync::Arc;

use serde::Serialize;

use crate::id::{ExtensionId, FunctionId};
use crate::types::{Type, TypeParameter};
use crate::value::Value;

/// Why a function could not produce a result for its arguments.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct FunctionError {
    pub message: String,
}

impl FunctionError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

/// The implementation of one function signature. The arguments have exactly
/// the declared parameter types (after substitution of type parameters).
pub type FunctionImpl = Arc<dyn Fn(&[Value]) -> Result<Value, FunctionError> + Send + Sync>;

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FunctionParameter {
    /// For documentation and editor hints; calls are positional.
    pub name: String,
    #[serde(rename = "type")]
    pub ty: Type,
}

/// One signature of a function.
///
/// Registering the same identifier several times within one extension
/// overloads it (`abs` on integers and on floats). A call uses the first
/// signature, in registration order, whose parameters the arguments have
/// exactly; failing that, the first they can be converted to implicitly.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FunctionDefinition {
    /// The name written in an expression. Dot-separated words of lowercase
    /// letters, digits and `_`, each starting with a letter
    /// (`abs`, `acme.gauge.deviation`).
    pub id: FunctionId,
    pub description: String,
    pub type_params: Vec<TypeParameter>,
    pub params: Vec<FunctionParameter>,
    pub result: Type,
}

impl FunctionDefinition {
    pub fn new(id: FunctionId, result: impl Into<Type>) -> Self {
        Self {
            id,
            description: String::new(),
            type_params: Vec::new(),
            params: Vec::new(),
            result: result.into(),
        }
    }

    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    pub fn with_type_param(mut self, param: TypeParameter) -> Self {
        self.type_params.push(param);
        self
    }

    pub fn with_param(mut self, name: impl Into<String>, ty: impl Into<Type>) -> Self {
        self.params.push(FunctionParameter {
            name: name.into(),
            ty: ty.into(),
        });
        self
    }

    /// `name(a: type, b: type) -> type`, for messages and documentation.
    pub fn signature(&self) -> String {
        let params: Vec<String> = self
            .params
            .iter()
            .map(|param| format!("{}: {}", param.name, param.ty))
            .collect();
        format!("{}({}) -> {}", self.id, params.join(", "), self.result)
    }
}

/// A function signature together with its implementation and origin.
#[derive(Clone)]
pub struct RegisteredFunction {
    pub definition: FunctionDefinition,
    pub implementation: FunctionImpl,
    pub extension: ExtensionId,
}

impl fmt::Debug for RegisteredFunction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "RegisteredFunction({}, from `{}`)",
            self.definition.signature(),
            self.extension
        )
    }
}

/// Whether `id` can be written as a function name in an expression.
pub(crate) fn is_callable_name(id: &str) -> bool {
    id.split('.').all(|word| {
        let mut chars = word.chars();
        chars.next().is_some_and(|c| c.is_ascii_lowercase())
            && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core_types;

    #[test]
    fn signatures_read_like_declarations() {
        let definition =
            FunctionDefinition::new(FunctionId::from_static("clamp"), core_types::FLOAT)
                .with_param("value", core_types::FLOAT)
                .with_param("low", core_types::FLOAT);
        assert_eq!(
            definition.signature(),
            "clamp(value: core.float, low: core.float) -> core.float"
        );
    }

    #[test]
    fn callable_names_are_dotted_words() {
        for name in ["abs", "acme.gauge.deviation", "to_int", "atan2"] {
            assert!(is_callable_name(name), "{name}");
        }
        for name in ["2d", "a-b", "a..b", "a.", "_x", "a.2b"] {
            assert!(!is_callable_name(name), "{name}");
        }
    }
}
