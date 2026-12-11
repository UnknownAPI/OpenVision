//! OpenVision headless engine.
//!
//! Workflow documents ([`workflow`]), validation and lowering ([`compile`]),
//! execution ([`execute`]), workflow tests ([`testing`]) and benchmarks
//! ([`bench`]). This crate has no GUI, Tauri or async-runtime dependency; the
//! CLI, the desktop editor and the production runtime all drive it.

pub mod bench;
pub mod compile;
pub mod debug;
pub mod execute;
mod ops;
pub mod projection;
pub mod requirements;
pub mod resource_files;
pub mod testing;
pub mod trace;
pub mod workflow;

pub use bench::{
    BenchError, BenchOptions, BenchReport, NodeBench, PreparationBench, Stats,
    benchmark_preparation, run_benchmark,
};
pub use compile::{
    BindingDependencies, CompileResult, GraphAnalysis, NodeTypes, OperationBody, Plan,
    binding_dependencies, compile, describe_diagnostic, operation_definition, rewrite_expression,
};
pub use debug::{
    BreakWhen, Breakpoint, DebugCommand, DebugControl, DebugFrame, FrameValues, PausePoint,
    PauseReason,
};
pub use execute::{
    Budget, ExecutionReport, Executor, InstantiateError, NestedRun, NodeReport, NodeStatus,
    PublishedValue, RunObserver, RunOptions, RunProgress, RunStatus, TraceLevel, TraceOptions,
    Validity,
};
/// Line and column (one-based, in characters) of a byte offset in the text
/// of an expression.
pub use ov_expr::Reference as ExpressionReference;
pub use ov_expr::position as expression_position;
pub use ov_expr::{
    FormInfo as ExpressionForm, LanguageInfo as ExpressionLanguage,
    LanguageLimits as ExpressionLimits, OperatorInfo as ExpressionOperator,
    language as expression_language,
};
pub use projection::{
    Counts, GraphInspection, INSPECTION_SCHEMA, INSPECTION_SCHEMA_VERSION, InputInspection,
    Inspection, NodeInspection, Sizes, SubgraphInspection, compact, content_hash, inspect,
};
pub use resource_files::{
    Overwrite, ResourceInfo, create_resource, create_starter, export_resource, format_by_id,
    format_for_path, import_resource, inspect_resource, preview_resource, starter_workflow,
};
pub use testing::{
    CaseReport, Expectation, SuiteReport, TestCase, TestError, TestSuite, run_suite,
};
pub use trace::{TraceEvent, TraceEventKind, events as trace_events};
pub use workflow::{
    Binding, BodyChoices, BodyEditError, BodyRole, ExtensionRequirement, ForEachOperation, Graph,
    GraphMut, IfOperation, MatchCase, MatchOperation, Migration, NodeDocument, NodeInstance,
    NodeKind, OLDEST_WORKFLOW_FORMAT_VERSION, OperationDescription, OutputSource, RepeatOperation,
    Subgraph, TryOperation, Variable, VariableScope, WORKFLOW_FORMAT, WORKFLOW_FORMAT_VERSION,
    Workflow, WorkflowFileError, WorkflowInput, WorkflowOutput, backup_path, file_hash, fnv1a64,
    operations, write_replacing,
};
