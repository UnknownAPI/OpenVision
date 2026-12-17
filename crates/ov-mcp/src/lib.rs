//! The OpenVision MCP server: the catalog, the editing session and the
//! engine offered to AI agents and other programs as Model Context
//! Protocol tools (ADR 0026).
//!
//! [`AgentService`] holds the tools and is independent of MCP; [`McpServer`]
//! adapts it to the protocol (rmcp, stdio). The service only uses
//! `ov-session` and `ov-engine`: it neither validates nor executes
//! workflows itself.

mod calibration;
pub mod config;
mod data;
pub mod error;
mod optimize;
pub mod png;
pub mod server;
pub mod service;
pub mod tools;
mod train;
mod workbench;

use std::sync::Arc;

pub use config::{Config, Permission};
pub use error::ToolError;
pub use server::McpServer;
pub use service::{AgentService, ToolOutput};

/// The version of every result schema (`openvision.mcp.*`).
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
