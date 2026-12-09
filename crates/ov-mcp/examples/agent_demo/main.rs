//! The agent demonstration as a program:
//!
//! ```text
//! cargo build -p ov-cli -p ov-mcp
//! cargo run -p ov-mcp --example agent_demo -- [--server PATH] [--cli PATH]
//!     [--work DIR] [--transcript FILE]
//! ```
//!
//! Spawns the `ov-mcp` server (default: next to this program's target
//! directory), sends it real MCP requests over stdio, checks each answer,
//! saves the edited workflow and runs it with the `ov` CLI to compare.
//! Exit code 0: every check held; 1: one did not; 2: it could not run.

#![allow(clippy::print_stdout, clippy::print_stderr)]

mod scenario;

use std::path::PathBuf;
use std::process::ExitCode;

fn binary(name: &str) -> PathBuf {
    // target/<profile>/examples/agent_demo → target/<profile>/<name>
    let exe = std::env::current_exe().unwrap_or_default();
    let dir = exe
        .parent()
        .and_then(|examples| examples.parent())
        .map(PathBuf::from)
        .unwrap_or_default();
    dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

#[tokio::main]
async fn main() -> ExitCode {
    let mut server = binary("ov-mcp");
    let mut cli = Some(binary("ov"));
    let mut work = std::env::temp_dir().join("ov-agent-demo");
    let mut transcript_path: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let value = args.next().map(PathBuf::from);
        match (arg.as_str(), value) {
            ("--server", Some(v)) => server = v,
            ("--cli", Some(v)) => cli = Some(v),
            ("--work", Some(v)) => work = v,
            ("--transcript", Some(v)) => transcript_path = Some(v),
            _ => {
                eprintln!(
                    "usage: agent_demo [--server PATH] [--cli PATH] [--work DIR] [--transcript FILE]"
                );
                return ExitCode::from(2);
            }
        }
    }
    if !server.exists() {
        eprintln!(
            "no server at {}; run `cargo build -p ov-mcp` first",
            server.display()
        );
        return ExitCode::from(2);
    }
    let cli = cli.filter(|path| path.exists());
    let _ = std::fs::remove_dir_all(&work);
    if let Err(error) = std::fs::create_dir_all(&work) {
        eprintln!("{}: {error}", work.display());
        return ExitCode::from(2);
    }
    let setup = scenario::Setup { server, cli, work };
    match scenario::run(&setup).await {
        Ok(transcript) => {
            for check in &transcript.checks {
                eprintln!("ok    {check}");
            }
            for skipped in &transcript.skipped {
                eprintln!("skip  {skipped}");
            }
            eprintln!(
                "{} MCP requests, {} checks held, {} skipped",
                transcript.exchanges.len(),
                transcript.checks.len(),
                transcript.skipped.len()
            );
            if let Some(path) = transcript_path {
                match serde_json::to_string_pretty(&transcript) {
                    Ok(text) => {
                        if let Err(error) = std::fs::write(&path, text) {
                            eprintln!("{}: {error}", path.display());
                            return ExitCode::from(2);
                        }
                    }
                    Err(error) => {
                        eprintln!("{error}");
                        return ExitCode::from(2);
                    }
                }
            }
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("FAILED {message}");
            ExitCode::from(1)
        }
    }
}
