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
pub use compile::{CompileResult, NodeTypes, Plan, compile};
pub use execute::{
    ExecutionReport, Executor, InstantiateError, NodeReport, NodeStatus, PublishedValue,
    RunObserver, RunOptions, RunStatus, Validity,
};
pub use testing::{
    CaseReport, Expectation, SuiteReport, TestCase, TestError, TestSuite, run_suite,
};
pub use workflow::{
    Binding, Migration, NodeInstance, OLDEST_WORKFLOW_FORMAT_VERSION, OutputSource, Variable,
    VariableScope, WORKFLOW_FORMAT, WORKFLOW_FORMAT_VERSION, Workflow, WorkflowFileError,
    WorkflowInput, WorkflowOutput, backup_path,
};
