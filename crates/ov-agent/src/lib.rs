//! OpenVision's agent tools: the catalog, the editing session, the engine
//! and the services of datasets, training, optimization, calibration and
//! work on workflow files, offered to AI agents and other programs as tools
//! with permissions (ADR 0026, ADR 0087).
//!
//! Every agent adapter uses this crate and implements no tool of its own:
//! `ov-mcp` adapts [`AgentService`] to the Model Context Protocol, and the
//! embedded assistant of the desktop uses it in-process. The tools only use
//! the services: they neither validate nor execute workflows themselves,
//! and a person's decisions are refused by the services to an agent.

mod calibration;
pub mod config;
mod data;
pub mod error;
pub mod guidance;
pub mod inspection;
mod optimize;
pub mod png;
pub mod schema;
pub mod service;
mod task;
pub mod tools;
mod train;
mod workbench;

use std::sync::Arc;

pub use config::{Config, Permission};
pub use error::ToolError;
pub use service::{AgentService, DocumentBrief, ImageReferenceInfo, SharedSession, ToolOutput};

/// The version of every result schema (`openvision.mcp.*`; the prefix is
/// kept so that MCP clients see no change).
pub const SCHEMA_VERSION: u32 = 1;

/// The registry of statically linked extensions, as the CLI and the
/// desktop compose it.
pub fn registry() -> Result<Arc<ov_core::Registry>, ov_core::RegistryError> {
    registry_with(&ov_train::service::Installed::default())
}

/// The same with the training backends of this computer.
pub fn registry_with(
    installed: &ov_train::service::Installed,
) -> Result<Arc<ov_core::Registry>, ov_core::RegistryError> {
    let mut registry = ov_core::Registry::with_core()?;
    registry.load(&ov_std::StdExtension)?;
    registry.load(&ov_ext_example::ExampleExtension)?;
    registry.load(&ov_ext_example::ExampleSpatialExtension)?;
    registry.load(&ov_calib::CalibrationExtension)?;
    registry.load(&ov_opencv::OpenCvExtension)?;
    registry.load(&ov_codes::CodesExtension)?;
    registry.load(&ov_learn::LearnExtension)?;
    registry.load(&ov_ai::AiExtension)?;
    registry.load(&ov_ext_example::ExampleCalibrationExtension)?;
    // Standard output carries the protocol, and a plugin execution
    // provider is native code that may write to it (ADR 0060).
    ov_onnx::disable_plugins();
    registry.load(&ov_onnx::OnnxExtension)?;
    registry.load(&ov_data::DataExtension)?;
    registry.load(&ov_eval::EvalExtension)?;
    registry.load(&ov_optimize::OptimizeExtension)?;
    registry.load(&ov_train::TrainExtension)?;
    registry.load(&ov_ext_example::ExampleDataExtension)?;
    installed.load(&mut registry)?;
    Ok(Arc::new(registry))
}
