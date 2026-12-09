//! `ov-mcp`: the OpenVision MCP server over stdio.
//!
//! ```text
//! ov-mcp [--root DIR]... [--profile read|edit|run|write]
//!        [--max-run-duration-ms N] [--max-run-operations N] [--max-documents N]
//! ```
//!
//! Every path a tool names must lie under a root (default: the current
//! directory). The profile limits what tools may do (default `run`: no
//! file is written). The protocol goes over stdin and stdout; messages for
//! people go to stderr.

use std::path::PathBuf;
use std::process::ExitCode;

use ov_mcp::{AgentService, Config, McpServer, Permission};
use rmcp::ServiceExt;

const USAGE: &str = "usage: ov-mcp [--root DIR]... [--profile read|edit|run|write] \
[--max-run-duration-ms N] [--max-run-operations N] [--max-documents N]";

fn number(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<u64, String> {
    let text = args.next().ok_or(format!("{flag} needs a number"))?;
    text.parse()
        .map_err(|_| format!("{flag}: `{text}` is not a non-negative integer"))
}

fn parse() -> Result<Config, String> {
    let mut roots = Vec::new();
    let mut profile = Permission::Run;
    let (mut duration, mut operations, mut documents) = (None, None, None);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => roots.push(PathBuf::from(
                args.next().ok_or("--root needs a directory")?,
            )),
            "--profile" => {
                let name = args.next().ok_or("--profile needs a name")?;
                profile = Permission::parse_profile(&name)
                    .ok_or_else(|| format!("unknown profile `{name}`"))?;
            }
            "--max-run-duration-ms" => duration = Some(number(&mut args, &arg)?),
            "--max-run-operations" => operations = Some(number(&mut args, &arg)?),
            "--max-documents" => documents = Some(number(&mut args, &arg)?),
            "--help" | "-h" => return Err(USAGE.into()),
            other => return Err(format!("unknown argument `{other}`\n{USAGE}")),
        }
    }
    if roots.is_empty() {
        roots.push(std::env::current_dir().map_err(|e| e.to_string())?);
    }
    let mut config = Config::new(&roots, profile)?;
    if let Some(duration) = duration {
        config.max_run_duration_ms = duration;
    }
    if let Some(operations) = operations {
        config.max_run_operations = operations;
    }
    if let Some(documents) = documents {
        config.max_documents = documents.clamp(1, 1000) as usize;
    }
    Ok(config)
}

#[tokio::main]
async fn main() -> ExitCode {
    let config = match parse() {
        Ok(config) => config,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(2);
        }
    };
    let registry = match ov_mcp::registry() {
        Ok(registry) => registry,
        Err(error) => {
            eprintln!("cannot load the extensions: {error}");
            return ExitCode::from(2);
        }
    };
    eprintln!(
        "ov-mcp {}: profile `{}`, roots {}",
        env!("CARGO_PKG_VERSION"),
        config.profile.name(),
        config
            .roots
            .iter()
            .map(|r| r.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    );
    let server = McpServer::new(AgentService::new(registry, config));
    let running = match server.serve(rmcp::transport::stdio()).await {
        Ok(running) => running,
        Err(error) => {
            eprintln!("the MCP connection could not start: {error}");
            return ExitCode::from(2);
        }
    };
    match running.waiting().await {
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("the server stopped: {error}");
            ExitCode::from(2)
        }
    }
}
