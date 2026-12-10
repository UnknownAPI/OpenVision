//! Structured diagnostics produced by validation and execution.

use std::fmt;

use serde::Serialize;

use crate::id::{ExtensionId, InterfaceId, NodeId, NodeTypeId, PortId, SubgraphId, VariableId};

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
}

/// A range of bytes in the text of an expression.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct TextSpan {
    pub start: usize,
    /// One past the last byte.
    pub end: usize,
}

impl TextSpan {
    pub fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    /// The smallest span covering both.
    pub fn to(self, other: TextSpan) -> Self {
        Self {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }
}

/// Where in a workflow a diagnostic applies. All parts are optional.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Location {
    /// The subgraph the other parts are in. Absent for the workflow's own
    /// graph.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subgraph: Option<SubgraphId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node: Option<NodeId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<PortId>,
    /// A declared workflow input or published output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interface: Option<InterfaceId>,
    /// A workflow variable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variable: Option<VariableId>,
    /// The part of an expression the diagnostic is about. The expression is
    /// the binding of `node`.`port` or the source of `variable`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span: Option<TextSpan>,
}

/// What a workflow needs that this installation does not have: the node
/// type, the extension it comes from and, when that extension is loaded but
/// cannot provide it, the capability it lacks. Present on the diagnostics
/// `extension-missing`, `capability-unavailable` and, when anything is
/// known, `unknown-node-type`.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MissingRequirement {
    pub node_type: NodeTypeId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extension: Option<ExtensionId>,
    /// The extension version the workflow was saved with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recorded_version: Option<String>,
    /// The extension's capability that is unavailable here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capability: Option<String>,
    /// Why it is unavailable, as the extension says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// A problem report with a stable machine-readable `code`.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: &'static str,
    pub message: String,
    pub location: Location,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub missing: Option<Box<MissingRequirement>>,
}

impl Diagnostic {
    pub fn error(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(Severity::Error, code, message)
    }

    pub fn warning(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(Severity::Warning, code, message)
    }

    fn new(severity: Severity, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            severity,
            code,
            message: message.into(),
            location: Location::default(),
            missing: None,
        }
    }

    pub fn with_missing(mut self, missing: MissingRequirement) -> Self {
        self.missing = Some(Box::new(missing));
        self
    }

    pub fn at_subgraph(mut self, subgraph: &SubgraphId) -> Self {
        self.location.subgraph = Some(subgraph.clone());
        self
    }

    pub fn at_node(mut self, node: &NodeId) -> Self {
        self.location.node = Some(node.clone());
        self
    }

    pub fn at_port(mut self, port: &PortId) -> Self {
        self.location.port = Some(port.clone());
        self
    }

    pub fn at_interface(mut self, interface: &InterfaceId) -> Self {
        self.location.interface = Some(interface.clone());
        self
    }

    pub fn at_variable(mut self, variable: &VariableId) -> Self {
        self.location.variable = Some(variable.clone());
        self
    }

    pub fn at_span(mut self, span: TextSpan) -> Self {
        self.location.span = Some(span);
        self
    }

    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let severity = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        write!(f, "{severity}[{}]", self.code)?;
        if let Some(subgraph) = &self.location.subgraph {
            write!(f, " subgraph `{subgraph}`")?;
        }
        if let Some(node) = &self.location.node {
            write!(f, " node `{node}`")?;
        }
        if let Some(port) = &self.location.port {
            write!(f, " port `{port}`")?;
        }
        if let Some(interface) = &self.location.interface {
            write!(f, " interface `{interface}`")?;
        }
        if let Some(variable) = &self.location.variable {
            write!(f, " variable `{variable}`")?;
        }
        write!(f, ": {}", self.message)
    }
}
