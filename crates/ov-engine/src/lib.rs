//! OpenVision headless engine.
//!
//! Workflow documents ([`workflow`]), validation and lowering ([`compile`]),
//! execution ([`execute`]), workflow tests ([`testing`]) and benchmarks
//! ([`bench`]). This crate has no GUI, Tauri or async-runtime dependency; the
//! CLI, the desktop editor and the production runtime all drive it.

pub mod bench;
pub mod cache;
pub mod compile;
pub mod debug;
pub mod execute;
mod interface;
mod ops;
pub mod plan;
pub mod profile;
pub mod projection;
pub mod record;
pub mod recording;
pub mod requirements;
pub mod resource_files;
mod schedule;
pub mod testing;
pub mod trace;
pub mod workflow;

pub use bench::{
    BenchError, BenchOptions, BenchReport, NodeBench, PreparationBench, Stats,
    benchmark_preparation, run_benchmark,
};
pub use cache::{Cache, CacheOutcome, CacheStatistics, NotKept};
pub use compile::{
    BindingDependencies, CompileResult, GraphAnalysis, NodeTypes, OperationBody, Plan,
    binding_dependencies, compile, describe_diagnostic, operation_definition, rewrite_expression,
    takes,
};
pub use debug::{
    BreakEvent, BreakWhen, Breakpoint, DebugCommand, DebugControl, DebugFrame, DebugSettings,
    Evaluation, EvaluationProblem, FrameValues, MAX_WATCHES, PausePoint, PauseReason, Watched,
    evaluate_over,
};
pub use execute::{
    Budget, EffectPolicy, ExecutionReport, Executor, InputProbe, InstantiateError, NestedRun,
    NodeReport, NodeStatus, PublishedValue, RunObserver, RunOptions, RunProgress, RunStatus,
    SkipReason, TraceLevel, TraceOptions, Validity,
};
pub use interface::{Interface, InterfaceSection};
/// Line and column (one-based, in characters) of a byte offset in the text
/// of an expression.
pub use ov_expr::Reference as ExpressionReference;
pub use ov_expr::position as expression_position;
pub use ov_expr::{
    FormInfo as ExpressionForm, LanguageInfo as ExpressionLanguage,
    LanguageLimits as ExpressionLimits, OperatorInfo as ExpressionOperator,
    language as expression_language,
};
pub use plan::{PlanBody, PlanDescription, PlanStep, PlanWait, Waits};
pub use profile::{MemoryProfile, NodeProfile, Profile, ProfileObserver, chrome_trace};
pub use projection::{
    Counts, GraphInspection, INSPECTION_SCHEMA, INSPECTION_SCHEMA_VERSION, InputInspection,
    Inspection, NodeInspection, Sizes, SubgraphInspection, compact, content_hash, inspect,
};
pub use record::{
    BenchmarkRecord, Incomparable, Machine, RecordComparison, Verdict, compare_records,
};
pub use recording::{
    AgainError, Collected, Moment, Recorded, RecordedOutput, RecordedValue, RecordedValues,
    Recording, RecordingPolicy, ValueDifference,
};
pub use resource_files::{
    Overwrite, ResourceComparison, ResourceInfo, compare_resources, create_resource,
    create_starter, create_starter_with, export_resource, format_by_id, format_for_path,
    import_resource, inspect_resource, preview_resource, starter_workflow,
};
pub use testing::{
    CaseReport, Expectation, SuiteReport, TestCase, TestError, TestSuite, run_suite,
};
pub use trace::{
    TraceEvent, TraceEventKind, TracePage, TraceQuery, events as trace_events, find as find_events,
};
pub use workflow::{
    Binding, BodyChoices, BodyEditError, BodyRole, ExtensionRequirement, ForEachOperation, Graph,
    GraphMut, IfOperation, MatchCase, MatchOperation, Migration, NodeDocument, NodeInstance,
    NodeKind, OLDEST_WORKFLOW_FORMAT_VERSION, OperationDescription, OutputSource, RepeatOperation,
    Subgraph, TryOperation, Variable, VariableScope, WORKFLOW_FORMAT, WORKFLOW_FORMAT_VERSION,
    Workflow, WorkflowFileError, WorkflowInput, WorkflowOutput, backup_path, file_hash, fnv1a64,
    operations, write_replacing,
};
