//! Headless workflow tests: run a workflow with known inputs and assert its
//! published outputs.
//!
//! A test suite is a JSON document next to the workflow it exercises:
//!
//! ```json
//! {
//!   "format": "openvision.test",
//!   "format_version": 1,
//!   "workflow": "inspect.ovflow.json",
//!   "cases": [
//!     { "name": "good part",
//!       "inputs": { "image_path": "good.png" },
//!       "variables": { "tolerance": 0.05 },
//!       "expect": { "pass": { "equals": true },
//!                   "ratio": { "approx": { "value": 0.25, "tolerance": 0.001 } } } }
//!   ]
//! }
//! ```

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ov_core::{Diagnostic, InterfaceId, Literal, Registry, Value, VariableId};
use serde::{Deserialize, Serialize, Serializer};

use crate::compile::compile;
use crate::execute::{
    Executor, InstantiateError, PublishedValue, RunOptions, RunStatus, Validity, nanos,
};
use crate::workflow::{VariableScope, Workflow, WorkflowFileError};

pub const TEST_FORMAT: &str = "openvision.test";
pub const TEST_FORMAT_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestSuite {
    pub format: String,
    pub format_version: u32,
    /// Path of the workflow, relative to the suite file.
    pub workflow: String,
    pub cases: Vec<TestCase>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestCase {
    pub name: String,
    #[serde(default)]
    pub inputs: BTreeMap<InterfaceId, Literal>,
    /// Values for configuration variables, decoded against their declared
    /// types. Variables not listed keep their defaults.
    #[serde(default)]
    pub variables: BTreeMap<VariableId, Literal>,
    /// Expected run status; `completed` unless stated.
    #[serde(default = "completed")]
    pub status: RunStatus,
    /// Expectations on published outputs. Outputs not listed are not checked.
    #[serde(default)]
    pub expect: BTreeMap<InterfaceId, Expectation>,
    /// Limits for this run; the defaults of the engine where not stated.
    #[serde(default)]
    pub budget: CaseBudget,
    /// The kind of error (`budget`, `invalid-input`, …) at least one node
    /// of the workflow's own graph must have failed with.
    #[serde(default)]
    pub error_kind: Option<String>,
    /// The stable code (`frame-mismatch`, `localization-failed`, …) of the
    /// error at least one node of the workflow's own graph must have failed
    /// with.
    #[serde(default)]
    pub error_code: Option<String>,
}

/// The limits a test case can set ([`crate::Budget`]).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseBudget {
    #[serde(default)]
    pub max_operations: Option<u64>,
    #[serde(default)]
    pub max_loop_iterations: Option<u64>,
    #[serde(default)]
    pub max_collection_size: Option<usize>,
}

fn completed() -> RunStatus {
    RunStatus::Completed
}

/// An assertion on one published output.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Expectation {
    /// The output is valid and equals the literal exactly.
    Equals(Literal),
    /// The output is a valid number within `tolerance` of `value`.
    Approx { value: f64, tolerance: f64 },
    /// The output is invalid (its source failed or did not run).
    Invalid,
}

#[derive(Clone, Debug, Serialize)]
pub struct CaseReport {
    pub name: String,
    pub passed: bool,
    /// One human-readable message per failed assertion.
    pub failures: Vec<String>,
    #[serde(rename = "duration_ns", serialize_with = "as_nanos")]
    pub duration: Duration,
}

fn as_nanos<S: Serializer>(duration: &Duration, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_u64(nanos(*duration))
}

#[derive(Clone, Debug, Serialize)]
pub struct SuiteReport {
    pub workflow: PathBuf,
    pub cases: Vec<CaseReport>,
}

impl SuiteReport {
    pub fn passed(&self) -> bool {
        self.cases.iter().all(|case| case.passed)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum TestError {
    #[error("cannot read test suite `{path}`: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("invalid test suite `{path}`: {message}")]
    Invalid { path: PathBuf, message: String },
    #[error("workflow `{path}`: {source}")]
    Workflow {
        path: PathBuf,
        source: WorkflowFileError,
    },
    #[error("workflow `{path}` does not compile ({} diagnostics)", .diagnostics.len())]
    Compile {
        path: PathBuf,
        diagnostics: Vec<Diagnostic>,
    },
    #[error(transparent)]
    Instantiate(#[from] InstantiateError),
}

/// Loads a suite file, compiles its workflow and runs every case with a
/// freshly reset executor. Relative paths in the workflow resolve against the
/// suite file's directory.
pub fn run_suite(suite_path: &Path, registry: &Registry) -> Result<SuiteReport, TestError> {
    let text = std::fs::read_to_string(suite_path).map_err(|source| TestError::Read {
        path: suite_path.to_path_buf(),
        source,
    })?;
    let invalid = |message: String| TestError::Invalid {
        path: suite_path.to_path_buf(),
        message,
    };
    let suite: TestSuite = serde_json::from_str(&text).map_err(|e| invalid(e.to_string()))?;
    if suite.format != TEST_FORMAT || suite.format_version != TEST_FORMAT_VERSION {
        return Err(invalid(format!(
            "expected format `{TEST_FORMAT}` version {TEST_FORMAT_VERSION}, found `{}` version {}",
            suite.format, suite.format_version
        )));
    }

    let base_dir = suite_path.parent().unwrap_or(Path::new("")).to_path_buf();
    let workflow_path = base_dir.join(&suite.workflow);
    let workflow = Workflow::load(&workflow_path).map_err(|source| TestError::Workflow {
        path: workflow_path.clone(),
        source,
    })?;
    let compiled = compile(&workflow, registry);
    let Some(plan) = compiled.plan else {
        return Err(TestError::Compile {
            path: workflow_path,
            diagnostics: compiled.diagnostics,
        });
    };
    let mut executor = Executor::new(plan)?;

    let mut cases = Vec::with_capacity(suite.cases.len());
    for case in &suite.cases {
        executor.reset();
        let mut failures = Vec::new();
        let mut inputs = BTreeMap::new();
        for (id, literal) in &case.inputs {
            // Inputs are decoded against the declared input type, exactly
            // like constants in the workflow.
            match workflow.inputs.get(id) {
                Some(decl) => match registry.value_from_literal(literal, &decl.ty) {
                    Ok(value) => {
                        inputs.insert(id.clone(), value);
                    }
                    Err(e) => failures.push(format!("input `{id}`: {e}")),
                },
                None => failures.push(format!("the workflow declares no input `{id}`")),
            }
        }
        let mut variables = BTreeMap::new();
        for (id, literal) in &case.variables {
            match workflow.variables.get(id) {
                Some(decl) if decl.scope == VariableScope::Configuration => {
                    match registry.value_from_literal(literal, &decl.ty) {
                        Ok(value) => {
                            variables.insert(id.clone(), value);
                        }
                        Err(e) => failures.push(format!("variable `{id}`: {e}")),
                    }
                }
                Some(_) => failures.push(format!(
                    "variable `{id}` is not a configuration variable and cannot be set"
                )),
                None => failures.push(format!("the workflow declares no variable `{id}`")),
            }
        }
        let options = RunOptions {
            base_dir: base_dir.clone(),
            variables,
            budget: crate::Budget {
                max_operations: case.budget.max_operations,
                max_loop_iterations: case.budget.max_loop_iterations,
                max_collection_size: case.budget.max_collection_size,
                ..crate::Budget::default()
            },
            ..RunOptions::default()
        };
        let report = executor.run(&inputs, &options);
        if let Some(expected) = &case.error_kind {
            let kinds: Vec<String> = report
                .nodes
                .iter()
                .filter_map(|node| node.error.as_ref())
                .filter_map(|error| match serde_json::to_value(error.kind) {
                    Ok(serde_json::Value::String(kind)) => Some(kind),
                    _ => None,
                })
                .collect();
            if !kinds.contains(expected) {
                failures.push(format!(
                    "expected a node to fail with an error of kind `{expected}` but the kinds were [{}]",
                    kinds.join(", ")
                ));
            }
        }
        if let Some(expected) = &case.error_code {
            let codes: Vec<&str> = report
                .nodes
                .iter()
                .filter_map(|node| node.error.as_ref()?.code.as_deref())
                .collect();
            if !codes.contains(&expected.as_str()) {
                failures.push(format!(
                    "expected a node to fail with the error code `{expected}` but the codes were [{}]",
                    codes.join(", ")
                ));
            }
        }
        if report.status != case.status {
            let detail: Vec<String> = report
                .diagnostics
                .iter()
                .map(ToString::to_string)
                .chain(report.nodes.iter().filter_map(|node| {
                    node.error
                        .as_ref()
                        .map(|error| format!("node `{}`: {error}", node.node))
                }))
                .collect();
            failures.push(format!(
                "expected run status {:?} but it was {:?}{}{}",
                case.status,
                report.status,
                if detail.is_empty() { "" } else { ": " },
                detail.join("; ")
            ));
        }
        for (id, expectation) in &case.expect {
            match report.outputs.get(id) {
                Some(published) => {
                    if let Err(message) = check(registry, expectation, published) {
                        failures.push(format!("output `{id}`: {message}"));
                    }
                }
                None => failures.push(format!("output `{id}` is not published by the workflow")),
            }
        }
        cases.push(CaseReport {
            name: case.name.clone(),
            passed: failures.is_empty(),
            failures,
            duration: report.total_duration,
        });
    }
    Ok(SuiteReport {
        workflow: workflow_path,
        cases,
    })
}

fn check(
    registry: &Registry,
    expectation: &Expectation,
    published: &PublishedValue,
) -> Result<(), String> {
    let valid_value = || match (&published.validity, &published.value) {
        (Validity::Valid, Some(value)) => Ok(value),
        (Validity::Invalid { reason }, _) => Err(format!(
            "expected a valid value but it is invalid ({reason})"
        )),
        (Validity::Valid, None) => Err("valid output without a value".to_owned()),
    };
    match expectation {
        Expectation::Invalid => match &published.validity {
            Validity::Invalid { .. } => Ok(()),
            Validity::Valid => Err("expected an invalid output but it is valid".to_owned()),
        },
        Expectation::Equals(literal) => {
            let value = valid_value()?;
            // The expectation is a constant of the output's own type.
            let expected = registry
                .value_from_literal(literal, &value.value_type())
                .map_err(|e| format!("the expected value does not fit the output: {e}"))?;
            match value.try_eq(&expected) {
                Some(true) => Ok(()),
                Some(false) => Err(format!("expected {expected} but got {value}")),
                None => Err(format!(
                    "values of type `{}` cannot be compared for equality",
                    value.value_type()
                )),
            }
        }
        Expectation::Approx {
            value: expected,
            tolerance,
        } => {
            let actual = match valid_value()? {
                Value::Float(v) => *v,
                Value::Int(v) => *v as f64,
                other => {
                    return Err(format!(
                        "expected a number but got `{}`",
                        other.value_type()
                    ));
                }
            };
            if (actual - expected).abs() <= *tolerance {
                Ok(())
            } else {
                Err(format!(
                    "expected {expected} ± {tolerance} but got {actual}"
                ))
            }
        }
    }
}
