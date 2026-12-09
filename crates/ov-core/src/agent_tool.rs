//! Agent tools: operations an extension offers to programs and AI agents
//! beside its nodes, types and functions.
//!
//! An agent tool is a pure function from JSON arguments to a JSON result:
//! it sees nothing but its arguments — no workflow, no session, no files,
//! no network — so offering it widens nothing an agent could reach. It is
//! described like everything else in the catalog (title, description, a
//! JSON Schema of its arguments) and named inside the namespace of the
//! extension that registers it (`example.annulus.describe` for
//! `example.spatial`… under `example.`). Hosts such as the MCP server
//! (`ov-mcp`) expose agent tools next to their own; calls are contained with
//! `catch_unwind` like every other call into extension code.

use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use serde::Serialize;

/// The signature of an agent tool: arguments to result, or a message.
pub type AgentToolFn =
    dyn Fn(&serde_json::Value) -> Result<serde_json::Value, String> + Send + Sync;

/// The largest result, in bytes of JSON, an agent tool may return.
pub const MAX_AGENT_TOOL_RESULT: usize = 1 << 20;

/// An agent tool as an extension registers it.
#[derive(Clone)]
pub struct AgentToolDefinition {
    /// Stable, lowercase, dot-separated; starts with the first segment of
    /// the registering extension's id.
    pub id: String,
    pub title: String,
    pub description: String,
    /// A JSON Schema (`"type": "object"`) of the arguments.
    pub input_schema: serde_json::Value,
    call: Arc<AgentToolFn>,
}

impl AgentToolDefinition {
    pub fn new<F>(
        id: impl Into<String>,
        title: impl Into<String>,
        description: impl Into<String>,
        input_schema: serde_json::Value,
        call: F,
    ) -> Self
    where
        F: Fn(&serde_json::Value) -> Result<serde_json::Value, String> + Send + Sync + 'static,
    {
        Self {
            id: id.into(),
            title: title.into(),
            description: description.into(),
            input_schema,
            call: Arc::new(call),
        }
    }

    /// Calls the tool. A panic or a result larger than
    /// [`MAX_AGENT_TOOL_RESULT`] is an error, never propagated.
    pub fn call(&self, arguments: &serde_json::Value) -> Result<serde_json::Value, String> {
        let result = match catch_unwind(AssertUnwindSafe(|| (self.call)(arguments))) {
            Ok(result) => result?,
            Err(_) => return Err(format!("agent tool `{}` panicked", self.id)),
        };
        let size = serde_json::to_vec(&result).map(|b| b.len()).unwrap_or(0);
        if size > MAX_AGENT_TOOL_RESULT {
            return Err(format!(
                "agent tool `{}` returned {size} bytes, more than {MAX_AGENT_TOOL_RESULT}",
                self.id
            ));
        }
        Ok(result)
    }

    /// Why the definition cannot be registered by extension `extension`.
    pub(crate) fn problem(&self, extension: &str) -> Option<String> {
        let namespace = extension.split('.').next().unwrap_or(extension);
        let well_formed = !self.id.is_empty()
            && self.id.split('.').all(|part| {
                !part.is_empty()
                    && part
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
            });
        if !well_formed {
            return Some("an agent tool id is lowercase words separated by dots".into());
        }
        if !self.id.starts_with(&format!("{namespace}.")) {
            return Some(format!(
                "an agent tool of extension `{extension}` is named `{namespace}.…`"
            ));
        }
        if self.title.trim().is_empty() || self.description.trim().is_empty() {
            return Some("an agent tool needs a title and a description".into());
        }
        if self.input_schema.get("type").and_then(|t| t.as_str()) != Some("object") {
            return Some("the input schema of an agent tool is a JSON Schema of an object".into());
        }
        None
    }
}

impl fmt::Debug for AgentToolDefinition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AgentToolDefinition({})", self.id)
    }
}

/// An agent tool as the catalog describes it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AgentToolDescription {
    pub id: String,
    pub title: String,
    pub description: String,
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub input_schema: serde_json::Value,
    pub extension: String,
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use serde_json::json;

    use super::*;
    use crate::id::ExtensionId;
    use crate::registry::{
        Extension, ExtensionManifest, Registrar, Registry, RegistryError, SDK_VERSION, Version,
    };

    struct Tools(Vec<AgentToolDefinition>);

    impl Extension for Tools {
        fn manifest(&self) -> ExtensionManifest {
            ExtensionManifest {
                id: ExtensionId::new("acme.vision").unwrap(),
                name: "Acme".into(),
                version: Version::new(0, 1, 0),
                sdk_version: SDK_VERSION,
                license: "Apache-2.0".into(),
                description: String::new(),
            }
        }

        fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
            for tool in &self.0 {
                registrar.register_agent_tool(tool.clone());
            }
            Ok(())
        }
    }

    fn object() -> serde_json::Value {
        json!({"type": "object", "properties": {"x": {"type": "number"}}})
    }

    fn double(id: &str) -> AgentToolDefinition {
        AgentToolDefinition::new(id, "Double", "Doubles x.", object(), |args| {
            let x = args
                .get("x")
                .and_then(serde_json::Value::as_f64)
                .ok_or("x is not a number")?;
            assert!(x != 13.0, "unlucky");
            if x > 1e9 {
                return Ok(json!("y".repeat(MAX_AGENT_TOOL_RESULT)));
            }
            Ok(json!({"y": 2.0 * x}))
        })
    }

    #[test]
    fn an_agent_tool_is_listed_and_called_contained() {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&Tools(vec![double("acme.double")])).unwrap();
        let listed: Vec<_> = registry.agent_tools().collect();
        assert_eq!(listed.len(), 1);
        assert_eq!(
            (listed[0].id.as_str(), listed[0].extension.as_str()),
            ("acme.double", "acme.vision")
        );
        let result = registry
            .call_agent_tool("acme.double", &json!({"x": 2}))
            .unwrap()
            .unwrap();
        assert_eq!(result, json!({"y": 4.0}));
        let error = registry
            .call_agent_tool("acme.double", &json!({}))
            .unwrap()
            .unwrap_err();
        assert!(error.contains("not a number"), "{error}");
        let error = registry
            .call_agent_tool("acme.double", &json!({"x": 13}))
            .unwrap()
            .unwrap_err();
        assert!(error.contains("panicked"), "{error}");
        let error = registry
            .call_agent_tool("acme.double", &json!({"x": 2e9}))
            .unwrap()
            .unwrap_err();
        assert!(error.contains("more than"), "{error}");
        assert!(
            registry
                .call_agent_tool("acme.triple", &json!({}))
                .is_none()
        );
    }

    #[test]
    fn agent_tools_are_named_in_their_extension_and_described() {
        for (tool, expected) in [
            (double("other.double"), "named `acme.…`"),
            (double("acme.Double"), "lowercase"),
            (
                AgentToolDefinition::new("acme.x", "X", "", object(), |_| Ok(json!(null))),
                "description",
            ),
            (
                AgentToolDefinition::new("acme.x", "X", "Y", json!({"type": "array"}), |_| {
                    Ok(json!(null))
                }),
                "object",
            ),
        ] {
            let mut registry = Registry::with_core().unwrap();
            let error = registry.load(&Tools(vec![tool])).unwrap_err();
            assert!(error.to_string().contains(expected), "{error}");
        }
        let mut registry = Registry::with_core().unwrap();
        let error = registry
            .load(&Tools(vec![double("acme.double"), double("acme.double")]))
            .unwrap_err();
        assert!(error.to_string().contains("already registered"), "{error}");
        assert_eq!(registry.agent_tools().count(), 0, "nothing was loaded");
    }
}
