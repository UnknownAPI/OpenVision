//! Runtime values.
//!
//! [`Value`] is what flows along graph connections at run time. Built-in kinds
//! are native enum variants; extensions add their own kinds through
//! [`CustomValue`]. [`Literal`] is the small serializable subset that may be
//! written into a workflow file as a constant.

use std::any::Any;
use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::core_types;
use crate::id::TypeId;
use crate::image::{Image, PixelFormat};

/// A value defined by an extension. Shared immutably between nodes.
pub trait CustomValue: Any + Send + Sync + fmt::Debug {
    /// The registered type of this value.
    fn value_type(&self) -> TypeId;
    /// Access for downcasting to the concrete type.
    fn as_any(&self) -> &dyn Any;
    /// Short human-readable rendering for inspectors and logs.
    fn display(&self) -> String {
        format!("{self:?}")
    }
}

/// A strongly typed runtime value. Cloning is cheap (large payloads are shared).
#[derive(Clone, Debug)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    String(Arc<str>),
    Image(Image),
    Custom(Arc<dyn CustomValue>),
}

impl Value {
    /// The registered type identifier of this value.
    pub fn value_type(&self) -> TypeId {
        match self {
            Value::Bool(_) => core_types::BOOL,
            Value::Int(_) => core_types::INT,
            Value::Float(_) => core_types::FLOAT,
            Value::String(_) => core_types::STRING,
            Value::Image(_) => core_types::IMAGE,
            Value::Custom(custom) => custom.value_type(),
        }
    }

    /// Wraps an extension-defined value.
    pub fn custom(value: impl CustomValue) -> Self {
        Value::Custom(Arc::new(value))
    }

    /// Downcasts an extension-defined value to its concrete type.
    pub fn downcast_ref<T: CustomValue>(&self) -> Option<&T> {
        match self {
            Value::Custom(custom) => custom.as_any().downcast_ref::<T>(),
            _ => None,
        }
    }

    /// A serializable description of the value. Scalars are reported exactly;
    /// images and custom values are reported as metadata only — pixel data is
    /// never serialized through this path.
    pub fn summary(&self) -> ValueSummary {
        match self {
            Value::Bool(v) => ValueSummary::Literal(Literal::Bool(*v)),
            Value::Int(v) => ValueSummary::Literal(Literal::Int(*v)),
            Value::Float(v) => ValueSummary::Literal(Literal::Float(*v)),
            Value::String(v) => ValueSummary::Literal(Literal::String(v.to_string())),
            Value::Image(image) => ValueSummary::Image {
                ty: core_types::IMAGE,
                width: image.width(),
                height: image.height(),
                format: image.format(),
            },
            Value::Custom(custom) => ValueSummary::Opaque {
                ty: custom.value_type(),
                display: custom.display(),
            },
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Bool(v) => write!(f, "{v}"),
            Value::Int(v) => write!(f, "{v}"),
            Value::Float(v) => write!(f, "{v}"),
            Value::String(v) => write!(f, "{v:?}"),
            Value::Image(image) => write!(f, "{image:?}"),
            Value::Custom(custom) => f.write_str(&custom.display()),
        }
    }
}

/// Serializes as [`Value::summary`] (lossy for images and custom values by design).
impl Serialize for Value {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.summary().serialize(serializer)
    }
}

/// Serializable description of a [`Value`].
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum ValueSummary {
    Literal(Literal),
    Image {
        #[serde(rename = "type")]
        ty: TypeId,
        width: u32,
        height: u32,
        format: PixelFormat,
    },
    Opaque {
        #[serde(rename = "type")]
        ty: TypeId,
        display: String,
    },
}

/// A constant that can be stored in a workflow file.
///
/// JSON numbers without a fraction are `Int`, others `Float`; the registry's
/// implicit conversions adapt a literal to the port it is bound to.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Literal {
    Bool(bool),
    Int(i64),
    Float(f64),
    String(String),
}

impl From<Literal> for Value {
    fn from(literal: Literal) -> Self {
        match literal {
            Literal::Bool(v) => Value::Bool(v),
            Literal::Int(v) => Value::Int(v),
            Literal::Float(v) => Value::Float(v),
            Literal::String(v) => Value::String(Arc::from(v)),
        }
    }
}

impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Value::Bool(v)
    }
}
impl From<i64> for Value {
    fn from(v: i64) -> Self {
        Value::Int(v)
    }
}
impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Value::Float(v)
    }
}
impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Value::String(Arc::from(v))
    }
}
impl From<String> for Value {
    fn from(v: String) -> Self {
        Value::String(Arc::from(v))
    }
}
impl From<Image> for Value {
    fn from(v: Image) -> Self {
        Value::Image(v)
    }
}

/// Typed extraction of a built-in kind from a [`Value`].
pub trait FromValue: Sized {
    /// Type name used in error messages.
    const EXPECTED: &'static str;
    fn from_value(value: &Value) -> Option<Self>;
}

impl FromValue for bool {
    const EXPECTED: &'static str = "core.bool";
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Bool(v) => Some(*v),
            _ => None,
        }
    }
}
impl FromValue for i64 {
    const EXPECTED: &'static str = "core.int";
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Int(v) => Some(*v),
            _ => None,
        }
    }
}
impl FromValue for f64 {
    const EXPECTED: &'static str = "core.float";
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Float(v) => Some(*v),
            _ => None,
        }
    }
}
impl FromValue for Arc<str> {
    const EXPECTED: &'static str = "core.string";
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::String(v) => Some(Arc::clone(v)),
            _ => None,
        }
    }
}
impl FromValue for Image {
    const EXPECTED: &'static str = "core.image";
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Image(v) => Some(v.clone()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_distinguish_int_and_float_in_json() {
        assert_eq!(
            serde_json::from_str::<Literal>("1").unwrap(),
            Literal::Int(1)
        );
        assert_eq!(
            serde_json::from_str::<Literal>("1.0").unwrap(),
            Literal::Float(1.0)
        );
        assert_eq!(
            serde_json::from_str::<Literal>("true").unwrap(),
            Literal::Bool(true)
        );
        assert_eq!(serde_json::to_string(&Literal::Float(1.0)).unwrap(), "1.0");
    }

    #[test]
    fn image_values_serialize_as_metadata_only() {
        let image = Image::from_vec(2, 1, PixelFormat::Gray8, vec![1, 2]).unwrap();
        let json = serde_json::to_string(&Value::Image(image)).unwrap();
        assert_eq!(
            json,
            r#"{"type":"core.image","width":2,"height":1,"format":"gray8"}"#
        );
    }
}
