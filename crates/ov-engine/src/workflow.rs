//! The editable, serializable workflow document.
//!
//! A workflow file holds *semantic* data only: declared inputs, published
//! outputs, node instances and their input bindings. Editor presentation
//! state (node positions, viewport) does not belong here. Maps are ordered by
//! identifier so that saving is deterministic and diffs are stable.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ov_core::{InterfaceId, Literal, NodeId, NodeTypeId, PortId, TypeId};
use serde::{Deserialize, Serialize};

/// Value of the `format` field identifying a workflow document.
pub const WORKFLOW_FORMAT: &str = "openvision.workflow";
/// The format version this build reads and writes.
pub const WORKFLOW_FORMAT_VERSION: u32 = 1;

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workflow {
    pub format: String,
    pub format_version: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Public inputs, supplied by the caller on every run.
    #[serde(default)]
    pub inputs: BTreeMap<InterfaceId, WorkflowInput>,
    /// Published outputs. Everything else inside the workflow is private.
    #[serde(default)]
    pub outputs: BTreeMap<InterfaceId, WorkflowOutput>,
    #[serde(default)]
    pub nodes: BTreeMap<NodeId, NodeInstance>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowInput {
    #[serde(rename = "type")]
    pub ty: TypeId,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Used when the caller does not supply the input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Literal>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowOutput {
    #[serde(rename = "type")]
    pub ty: TypeId,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Physical unit of the value, if any (informational in this version).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    pub source: OutputSource,
}

/// The node output a published workflow output takes its value from.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutputSource {
    pub node: NodeId,
    pub port: PortId,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeInstance {
    /// The node definition this instance refers to.
    #[serde(rename = "type")]
    pub ty: NodeTypeId,
    /// Version of the definition the instance was authored against.
    pub type_version: u32,
    /// Where each input port gets its value. Unbound ports use the
    /// definition's default.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inputs: BTreeMap<PortId, Binding>,
}

/// The single source of an input port's value.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Binding {
    /// A constant stored in the workflow.
    Const(Literal),
    /// The output port of another node.
    Connection { node: NodeId, port: PortId },
    /// A declared workflow input.
    Input(InterfaceId),
}

#[derive(Debug, thiserror::Error)]
pub enum WorkflowFileError {
    #[error("cannot read `{path}`: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("cannot write `{path}`: {source}")]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("not valid JSON: {0}")]
    Syntax(serde_json::Error),
    #[error("not a workflow document: expected format `{WORKFLOW_FORMAT}`, found `{0}`")]
    WrongFormat(String),
    #[error(
        "workflow format version {found} is not supported (this build supports version {WORKFLOW_FORMAT_VERSION})"
    )]
    UnsupportedVersion { found: u32 },
    #[error("invalid workflow document: {0}")]
    Invalid(serde_json::Error),
    #[error("cannot serialize workflow: {0}")]
    Serialize(serde_json::Error),
}

#[derive(Deserialize)]
struct Header {
    format: String,
    format_version: u32,
}

impl Workflow {
    /// An empty workflow in the current format version.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            format: WORKFLOW_FORMAT.to_owned(),
            format_version: WORKFLOW_FORMAT_VERSION,
            name: name.into(),
            description: String::new(),
            inputs: BTreeMap::new(),
            outputs: BTreeMap::new(),
            nodes: BTreeMap::new(),
        }
    }

    /// Parses a workflow document. The format header is checked first so that
    /// a file from a newer version is reported as such rather than as a
    /// confusing schema error. This is where migrations from older versions
    /// will be applied.
    pub fn from_json(text: &str) -> Result<Self, WorkflowFileError> {
        let header: Header = serde_json::from_str(text).map_err(|e| {
            if e.is_syntax() || e.is_eof() {
                WorkflowFileError::Syntax(e)
            } else {
                WorkflowFileError::Invalid(e)
            }
        })?;
        if header.format != WORKFLOW_FORMAT {
            return Err(WorkflowFileError::WrongFormat(header.format));
        }
        if header.format_version != WORKFLOW_FORMAT_VERSION {
            return Err(WorkflowFileError::UnsupportedVersion {
                found: header.format_version,
            });
        }
        serde_json::from_str(text).map_err(WorkflowFileError::Invalid)
    }

    /// Serializes deterministically: pretty-printed, keys in a fixed order,
    /// terminated by a newline.
    pub fn to_json(&self) -> Result<String, WorkflowFileError> {
        let mut text = serde_json::to_string_pretty(self).map_err(WorkflowFileError::Serialize)?;
        text.push('\n');
        Ok(text)
    }

    pub fn load(path: &Path) -> Result<Self, WorkflowFileError> {
        let text = std::fs::read_to_string(path).map_err(|source| WorkflowFileError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_json(&text)
    }

    pub fn save(&self, path: &Path) -> Result<(), WorkflowFileError> {
        std::fs::write(path, self.to_json()?).map_err(|source| WorkflowFileError::Write {
            path: path.to_path_buf(),
            source,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Workflow {
        let mut workflow = Workflow::new("sample");
        workflow.inputs.insert(
            InterfaceId::from_static("limit"),
            WorkflowInput {
                ty: TypeId::from_static("core.float"),
                description: "Upper limit".into(),
                default: Some(Literal::Float(0.5)),
            },
        );
        let mut inputs = BTreeMap::new();
        inputs.insert(PortId::from_static("a"), Binding::Const(Literal::Int(2)));
        inputs.insert(
            PortId::from_static("b"),
            Binding::Input(InterfaceId::from_static("limit")),
        );
        workflow.nodes.insert(
            NodeId::from_static("sum"),
            NodeInstance {
                ty: NodeTypeId::from_static("std.math.add"),
                type_version: 1,
                inputs,
            },
        );
        workflow.outputs.insert(
            InterfaceId::from_static("total"),
            WorkflowOutput {
                ty: TypeId::from_static("core.float"),
                description: String::new(),
                unit: Some("mm".into()),
                source: OutputSource {
                    node: NodeId::from_static("sum"),
                    port: PortId::from_static("result"),
                },
            },
        );
        workflow
    }

    #[test]
    fn round_trips_and_is_deterministic() {
        let workflow = sample();
        let text = workflow.to_json().unwrap();
        let parsed = Workflow::from_json(&text).unwrap();
        assert_eq!(parsed, workflow);
        assert_eq!(parsed.to_json().unwrap(), text);
        assert!(text.ends_with("}\n"));
    }

    #[test]
    fn binding_json_shapes_are_stable() {
        let text = sample().to_json().unwrap();
        assert!(text.contains(r#""const": 2"#), "{text}");
        assert!(text.contains(r#""input": "limit""#), "{text}");
        let connection: Binding =
            serde_json::from_str(r#"{"connection": {"node": "a", "port": "out"}}"#).unwrap();
        assert_eq!(
            connection,
            Binding::Connection {
                node: NodeId::from_static("a"),
                port: PortId::from_static("out")
            }
        );
    }

    #[test]
    fn reports_wrong_format_and_version_precisely() {
        let wrong = r#"{"format": "something.else", "format_version": 1, "name": "x"}"#;
        assert!(matches!(
            Workflow::from_json(wrong),
            Err(WorkflowFileError::WrongFormat(_))
        ));
        let newer = r#"{"format": "openvision.workflow", "format_version": 99, "name": "x"}"#;
        assert!(matches!(
            Workflow::from_json(newer),
            Err(WorkflowFileError::UnsupportedVersion { found: 99 })
        ));
        assert!(matches!(
            Workflow::from_json("{ not json"),
            Err(WorkflowFileError::Syntax(_))
        ));
        let unknown_field =
            r#"{"format": "openvision.workflow", "format_version": 1, "name": "x", "bogus": 1}"#;
        assert!(matches!(
            Workflow::from_json(unknown_field),
            Err(WorkflowFileError::Invalid(_))
        ));
    }
}
