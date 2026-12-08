//! The editable, serializable workflow document.
//!
//! A workflow file holds *semantic* data only: declared inputs, published
//! outputs, node instances and their input bindings. Editor presentation
//! state (node positions, viewport) does not belong here. Maps are ordered by
//! identifier so that saving is deterministic and diffs are stable.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ov_core::{InterfaceId, Literal, NodeId, NodeTypeId, PortId, Type, TypeVarId, VariableId};
use serde::{Deserialize, Serialize};

/// Value of the `format` field identifying a workflow document.
pub const WORKFLOW_FORMAT: &str = "openvision.workflow";
/// The format version this build writes. Older versions are migrated when
/// they are read; see [`Workflow::from_json_migrating`].
///
/// - 1: milestone 1. Types are plain identifiers, constants are scalars.
/// - 2: milestone 2. Structured type expressions, composite constants,
///   explicit type arguments on node instances, variables and variable
///   bindings. Every version-1 document is a valid version-2 document, so
///   the migration only restamps the version.
pub const WORKFLOW_FORMAT_VERSION: u32 = 2;
/// The oldest format version this build can still read.
pub const OLDEST_WORKFLOW_FORMAT_VERSION: u32 = 1;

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
    /// Named, typed values with an explicit scope. See [`Variable`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub variables: BTreeMap<VariableId, Variable>,
    #[serde(default)]
    pub nodes: BTreeMap<NodeId, NodeInstance>,
}

/// When a variable gets its value and how long that value lives.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VariableScope {
    /// Fixed in the workflow file. The same in every run of every
    /// deployment; changing it is an edit of the workflow.
    Constant,
    /// A parameter of the workflow: has a default in the file and may be
    /// set from outside for a run (a recipe or line setting). Fixed for the
    /// duration of one run.
    Configuration,
    /// Computed once in every run from its `source`, then read-only until
    /// the run ends. Nothing survives into the next run.
    Execution,
}

/// A named, typed value that inputs can be bound to.
///
/// Variables are single-assignment: no node writes to one. A value either
/// comes from the file (`constant`), from the caller (`configuration`) or
/// from exactly one source evaluated once per run (`execution`). Mutable
/// variables need ordered side effects, which dataflow without control flow
/// cannot express; they are deliberately absent.
///
/// A variable is referred to by its identifier, never by its `name`.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Variable {
    /// Display name. May be changed freely; references use the identifier.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(rename = "type")]
    pub ty: Type,
    pub scope: VariableScope,
    /// `constant`: the value (required). `configuration`: the default, used
    /// when the caller sets nothing (if absent the caller must set it,
    /// unless the type is optional). Not allowed for `execution`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Literal>,
    /// `execution` only: where the value comes from in each run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Binding>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Physical unit of the value, if any (informational).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
}

impl Variable {
    pub fn constant(ty: impl Into<Type>, value: Literal) -> Self {
        Self::new(ty, VariableScope::Constant, Some(value), None)
    }

    pub fn configuration(ty: impl Into<Type>, default: Option<Literal>) -> Self {
        Self::new(ty, VariableScope::Configuration, default, None)
    }

    pub fn execution(ty: impl Into<Type>, source: Binding) -> Self {
        Self::new(ty, VariableScope::Execution, None, Some(source))
    }

    fn new(
        ty: impl Into<Type>,
        scope: VariableScope,
        value: Option<Literal>,
        source: Option<Binding>,
    ) -> Self {
        Self {
            name: String::new(),
            ty: ty.into(),
            scope,
            value,
            source,
            description: String::new(),
            unit: None,
        }
    }

    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowInput {
    #[serde(rename = "type")]
    pub ty: Type,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Used when the caller does not supply the input. An input of optional
    /// type without a default is absent when not supplied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Literal>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowOutput {
    #[serde(rename = "type")]
    pub ty: Type,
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
    /// Explicit choices for type parameters of a generic node type. Needed
    /// only where the compiler cannot infer a parameter from the inputs.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub type_args: BTreeMap<TypeVarId, Type>,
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
    /// A workflow variable, by identifier.
    Variable(VariableId),
    /// A typed expression over variables, workflow inputs and node outputs
    /// (see `docs/expressions.md`). The text is stored as written.
    Expression(String),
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
        "workflow format version {found} is not supported (this build reads versions {OLDEST_WORKFLOW_FORMAT_VERSION} to {WORKFLOW_FORMAT_VERSION})"
    )]
    UnsupportedVersion { found: u32 },
    #[error("invalid workflow document: {0}")]
    Invalid(serde_json::Error),
    #[error("cannot serialize workflow: {0}")]
    Serialize(serde_json::Error),
}

/// Records that a document was upgraded while it was read.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Migration {
    pub from: u32,
    pub to: u32,
}

/// Where the original of a migrated workflow file is kept:
/// `part.ovflow.json` → `part.ovflow.json.v1.bak`.
pub fn backup_path(workflow_path: &Path, version: u32) -> PathBuf {
    let mut name = workflow_path
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    name.push(format!(".v{version}.bak"));
    workflow_path.with_file_name(name)
}

/// Upgrades a JSON document from `version` to `version + 1`.
fn migrate_one(document: &mut serde_json::Value, version: u32) {
    // 1 -> 2: version 2 only adds to version 1 (structured types where a
    // type identifier was the only form, composite constants, `type_args`).
    // Nothing has to be rewritten.
    if let Some(object) = document.as_object_mut() {
        object.insert("format_version".into(), (version + 1).into());
    }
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
            variables: BTreeMap::new(),
            nodes: BTreeMap::new(),
        }
    }

    /// Parses a workflow document, migrating it from an older format
    /// version if necessary. See [`Workflow::from_json_migrating`].
    pub fn from_json(text: &str) -> Result<Self, WorkflowFileError> {
        Self::from_json_migrating(text).map(|(workflow, _)| workflow)
    }

    /// Parses a workflow document and reports whether it was migrated.
    ///
    /// The format header is checked first so that a file from a newer
    /// version is reported as such rather than as a confusing schema error.
    /// A document in an older version is upgraded step by step in memory;
    /// the file it came from is not touched. The returned workflow is always
    /// in the current version.
    pub fn from_json_migrating(text: &str) -> Result<(Self, Option<Migration>), WorkflowFileError> {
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
        let found = header.format_version;
        if !(OLDEST_WORKFLOW_FORMAT_VERSION..=WORKFLOW_FORMAT_VERSION).contains(&found) {
            return Err(WorkflowFileError::UnsupportedVersion { found });
        }
        if found == WORKFLOW_FORMAT_VERSION {
            let workflow = serde_json::from_str(text).map_err(WorkflowFileError::Invalid)?;
            return Ok((workflow, None));
        }
        let mut document: serde_json::Value =
            serde_json::from_str(text).map_err(WorkflowFileError::Syntax)?;
        for version in found..WORKFLOW_FORMAT_VERSION {
            migrate_one(&mut document, version);
        }
        let workflow = serde_json::from_value(document).map_err(WorkflowFileError::Invalid)?;
        Ok((
            workflow,
            Some(Migration {
                from: found,
                to: WORKFLOW_FORMAT_VERSION,
            }),
        ))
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
                ty: ov_core::core_types::FLOAT.into(),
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
                type_args: BTreeMap::new(),
                inputs,
            },
        );
        workflow.outputs.insert(
            InterfaceId::from_static("total"),
            WorkflowOutput {
                ty: ov_core::core_types::FLOAT.into(),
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
        let ancient = r#"{"format": "openvision.workflow", "format_version": 0, "name": "x"}"#;
        assert!(matches!(
            Workflow::from_json(ancient),
            Err(WorkflowFileError::UnsupportedVersion { found: 0 })
        ));
    }

    #[test]
    fn version_1_documents_are_migrated_in_memory() {
        let v1 = r#"{
            "format": "openvision.workflow", "format_version": 1, "name": "old",
            "inputs": {"limit": {"type": "core.float", "default": 1}},
            "nodes": {"sum": {"type": "std.math.add", "type_version": 1,
                "inputs": {"a": {"const": 2.0}, "b": {"input": "limit"}}}}
        }"#;
        let (workflow, migration) = Workflow::from_json_migrating(v1).unwrap();
        assert_eq!(migration, Some(Migration { from: 1, to: 2 }));
        assert_eq!(workflow.format_version, WORKFLOW_FORMAT_VERSION);
        let limit = &workflow.inputs[&InterfaceId::from_static("limit")];
        assert_eq!(limit.ty, Type::from(ov_core::core_types::FLOAT));
        // Scalar constants keep their exact spelling: an integer stays an
        // integer, a float stays a float.
        assert_eq!(limit.default, Some(Literal::Int(1)));
        let sum = &workflow.nodes[&NodeId::from_static("sum")];
        assert_eq!(
            sum.inputs[&PortId::from_static("a")],
            Binding::Const(Literal::Float(2.0))
        );
        // Saving writes the current version; reading that back migrates nothing.
        let (again, migration) =
            Workflow::from_json_migrating(&workflow.to_json().unwrap()).unwrap();
        assert_eq!(migration, None);
        assert_eq!(again, workflow);
    }

    #[test]
    fn structured_types_and_composite_constants_round_trip() {
        let mut workflow = sample();
        workflow.inputs.insert(
            InterfaceId::from_static("values"),
            WorkflowInput {
                ty: Type::list(Type::optional(ov_core::core_types::FLOAT.into())),
                description: String::new(),
                default: Some(Literal::List(vec![Literal::Float(1.5), Literal::Null])),
            },
        );
        let text = workflow.to_json().unwrap();
        assert_eq!(Workflow::from_json(&text).unwrap(), workflow);
        assert!(text.contains(r#""type": "core.list""#), "{text}");
    }
}
