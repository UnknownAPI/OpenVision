//! Stable string identifiers.
//!
//! Identifiers are the durable names used in saved workflows and extension
//! contracts. They are independent of display names and restricted to a small
//! portable character set: `[a-z0-9_.-]`, starting with a letter or digit, at
//! most [`MAX_ID_LEN`] bytes. Dots namespace by convention (`std.image.load`).

use std::borrow::Borrow;
use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::str::FromStr;
use std::sync::Arc;

/// Maximum identifier length in bytes.
pub const MAX_ID_LEN: usize = 128;

/// Error returned when a string is not a valid identifier.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid identifier `{value}`: {reason}")]
pub struct IdError {
    pub value: String,
    pub reason: &'static str,
}

const fn check(value: &str) -> Result<(), &'static str> {
    let bytes = value.as_bytes();
    if bytes.is_empty() {
        return Err("must not be empty");
    }
    if bytes.len() > MAX_ID_LEN {
        return Err("must be at most 128 bytes long");
    }
    if !(bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit()) {
        return Err("must start with a lowercase ASCII letter or digit");
    }
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'.' || c == b'-') {
            return Err("may only contain lowercase ASCII letters, digits, `_`, `.` and `-`");
        }
        i += 1;
    }
    Ok(())
}

#[derive(Clone)]
enum Repr {
    Static(&'static str),
    Shared(Arc<str>),
}

impl Repr {
    fn as_str(&self) -> &str {
        match self {
            Repr::Static(s) => s,
            Repr::Shared(s) => s,
        }
    }
}

macro_rules! define_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, serde::Serialize, serde::Deserialize)]
        #[serde(try_from = "String", into = "String")]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(type = "string"))]
        pub struct $name(Repr);

        impl $name {
            /// Validates and creates an identifier.
            pub fn new(value: impl AsRef<str>) -> Result<Self, IdError> {
                let value = value.as_ref();
                match check(value) {
                    Ok(()) => Ok(Self(Repr::Shared(Arc::from(value)))),
                    Err(reason) => Err(IdError { value: value.to_owned(), reason }),
                }
            }

            /// Creates an identifier from a string literal without allocating.
            ///
            /// # Panics
            ///
            /// Panics if the literal is not a valid identifier. This is a
            /// programmer error in a source-code literal; when used to
            /// initialise a `const` it is reported at compile time.
            pub const fn from_static(value: &'static str) -> Self {
                match check(value) {
                    Ok(()) => Self(Repr::Static(value)),
                    Err(_) => panic!("invalid static identifier literal"),
                }
            }

            pub fn as_str(&self) -> &str {
                self.0.as_str()
            }
        }

        impl PartialEq for $name {
            fn eq(&self, other: &Self) -> bool {
                self.as_str() == other.as_str()
            }
        }
        impl Eq for $name {}
        impl PartialOrd for $name {
            fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
                Some(self.cmp(other))
            }
        }
        impl Ord for $name {
            fn cmp(&self, other: &Self) -> Ordering {
                self.as_str().cmp(other.as_str())
            }
        }
        impl Hash for $name {
            fn hash<H: Hasher>(&self, state: &mut H) {
                self.as_str().hash(state)
            }
        }
        impl Borrow<str> for $name {
            fn borrow(&self) -> &str {
                self.as_str()
            }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({:?})", stringify!($name), self.as_str())
            }
        }
        /// A string of `[a-z0-9_.-]`, starting with a letter or digit.
        #[cfg(feature = "schema")]
        impl schemars::JsonSchema for $name {
            fn schema_name() -> std::borrow::Cow<'static, str> {
                stringify!($name).into()
            }
            fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
                schemars::json_schema!({
                    "type": "string",
                    "pattern": "^[a-z0-9][a-z0-9_.-]*$",
                    "maxLength": MAX_ID_LEN,
                    "description": "A stable identifier: lowercase letters, digits, `_`, `.` and `-`, starting with a letter or digit; dots namespace (`std.image.load`)."
                })
            }
        }

        impl TryFrom<String> for $name {
            type Error = IdError;
            fn try_from(value: String) -> Result<Self, IdError> {
                Self::new(value)
            }
        }
        impl From<$name> for String {
            fn from(id: $name) -> String {
                id.as_str().to_owned()
            }
        }
        impl FromStr for $name {
            type Err = IdError;
            fn from_str(value: &str) -> Result<Self, IdError> {
                Self::new(value)
            }
        }
    };
}

define_id!(
    /// Identifies a registered data type, e.g. `core.image`.
    TypeId
);
define_id!(
    /// Identifies a registered node definition, e.g. `std.image.threshold`.
    NodeTypeId
);
define_id!(
    /// Identifies an input or output port within one node definition.
    PortId
);
define_id!(
    /// Identifies a node instance within one workflow.
    NodeId
);
define_id!(
    /// Identifies a declared workflow input or published output.
    InterfaceId
);
define_id!(
    /// Identifies an extension, e.g. `openvision.std`.
    ExtensionId
);
define_id!(
    /// Names a type variable in a generic signature, e.g. `t`.
    TypeVarId
);
define_id!(
    /// Identifies a variant within one enum type.
    VariantId
);
define_id!(
    /// Identifies a field within one structure type.
    FieldId
);
define_id!(
    /// Identifies a variable within one workflow.
    VariableId
);
define_id!(
    /// Identifies a registered expression function, e.g. `abs`.
    FunctionId
);
define_id!(
    /// Identifies a subgraph (a reusable graph with a typed interface)
    /// within one workflow.
    SubgraphId
);
define_id!(
    /// Identifies a unit of a quantity type, e.g. `mm` or `deg`. Unique
    /// within its quantity type and stored in constants.
    UnitId
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_valid_identifiers() {
        for ok in ["a", "std.image.load", "node_1", "9lives", "a-b.c_d"] {
            assert!(NodeTypeId::new(ok).is_ok(), "{ok}");
        }
    }

    #[test]
    fn rejects_invalid_identifiers() {
        let too_long = "a".repeat(MAX_ID_LEN + 1);
        for bad in [
            "",
            "Upper",
            ".leading",
            "has space",
            "ünï",
            too_long.as_str(),
        ] {
            assert!(PortId::new(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn static_and_shared_are_equal_and_serialize_as_strings() {
        let a = TypeId::from_static("core.bool");
        let b = TypeId::new("core.bool").unwrap();
        assert_eq!(a, b);
        assert_eq!(serde_json::to_string(&a).unwrap(), "\"core.bool\"");
        let parsed: TypeId = serde_json::from_str("\"core.bool\"").unwrap();
        assert_eq!(parsed, a);
        assert!(serde_json::from_str::<TypeId>("\"Not Valid\"").is_err());
    }
}
