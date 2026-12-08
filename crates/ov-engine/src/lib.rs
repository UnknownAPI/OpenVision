//! OpenVision headless engine.
//!
//! Workflow documents ([`workflow`]), validation and lowering ([`compile`]),
//! execution ([`execute`]), workflow tests ([`testing`]) and benchmarks
//! ([`bench`]). This crate has no GUI, Tauri or async-runtime dependency; the
//! CLI, the desktop editor and the production runtime all drive it.

pub mod bench;
pub mod compile;
pub mod execute;
pub mod testing;
pub mod workflow;

pub use bench::{
    BenchError, BenchOptions, BenchReport, NodeBench, PreparationBench, Stats,
    benchmark_preparation, run_benchmark,
};
pub use compile::{
    BindingDependencies, CompileResult, NodeTypes, Plan, binding_dependencies, compile,
    describe_diagnostic,
};
pub use execute::{
    ExecutionReport, Executor, InstantiateError, NodeReport, NodeStatus, PublishedValue,
    RunObserver, RunOptions, RunStatus, Validity,
};
/// Line and column (one-based, in characters) of a byte offset in the text
/// of an expression.
pub use ov_expr::position as expression_position;
pub use ov_expr::{
    FormInfo as ExpressionForm, LanguageInfo as ExpressionLanguage,
    LanguageLimits as ExpressionLimits, OperatorInfo as ExpressionOperator,
    language as expression_language,
};
pub use testing::{
    CaseReport, Expectation, SuiteReport, TestCase, TestError, TestSuite, run_suite,
};
pub use workflow::{
    Binding, Migration, NodeInstance, OLDEST_WORKFLOW_FORMAT_VERSION, OutputSource, Variable,
    VariableScope, WORKFLOW_FORMAT, WORKFLOW_FORMAT_VERSION, Workflow, WorkflowFileError,
    WorkflowInput, WorkflowOutput, backup_path,
};
