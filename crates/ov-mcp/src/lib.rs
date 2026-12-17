//! The OpenVision MCP server: the agent tools of `ov-agent` offered to AI
//! agents and other programs over the Model Context Protocol (ADR 0026,
//! ADR 0087).
//!
//! This crate only adapts: [`McpServer`] translates the protocol (rmcp,
//! stdio) to [`AgentService`], which holds every tool. What is re-exported
//! here keeps the paths that programs of `ov_mcp` used.

pub mod server;

pub use ov_agent::{
    AgentService, Config, Permission, SCHEMA_VERSION, ToolError, ToolOutput, config, error, png,
    registry, registry_with, service, tools,
};
pub use server::McpServer;
