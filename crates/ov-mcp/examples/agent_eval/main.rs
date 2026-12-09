//! Runs the agent evaluation tasks of `evaluation/tasks`:
//!
//! ```text
//! cargo build -p ov-mcp
//! cargo run -p ov-mcp --example agent_eval -- [--agent scripted|idle]
//!     [--task ID] [--server PATH] [--report FILE]
//! cargo run -p ov-mcp --example agent_eval -- --prompts
//! ```
//!
//! Prints one line per task and, with `--report`, writes every score as
//! JSON. Exit code 0: every task succeeded; 1: one did not; 2: the
//! evaluation could not run.

#![allow(clippy::print_stdout, clippy::print_stderr)]

mod harness;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    let exe = std::env::current_exe().unwrap_or_default();
    let mut server = exe
        .parent()
        .and_then(Path::parent)
        .map(|dir| dir.join(format!("ov-mcp{}", std::env::consts::EXE_SUFFIX)))
        .unwrap_or_default();
    let mut agent = "scripted".to_owned();
    let mut only: Option<String> = None;
    let mut report: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--prompts" {
            // The instructions an agent would receive, one per task.
            let tasks = harness::load_tasks(
                &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../evaluation/tasks"),
            );
            for task in tasks.unwrap_or_default() {
                println!("{} ({}): {}", task.id, task.title, task.prompt);
            }
            return ExitCode::SUCCESS;
        }
        let value = args.next();
        match (arg.as_str(), value) {
            ("--agent", Some(v)) => agent = v,
            ("--task", Some(v)) => only = Some(v),
            ("--server", Some(v)) => server = PathBuf::from(v),
            ("--report", Some(v)) => report = Some(PathBuf::from(v)),
            _ => {
                eprintln!(
                    "usage: agent_eval [--agent scripted|idle] [--task ID] [--server PATH] [--report FILE] | --prompts"
                );
                return ExitCode::from(2);
            }
        }
    }
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let tasks = match harness::load_tasks(&repository.join("evaluation/tasks")) {
        Ok(tasks) => tasks,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(2);
        }
    };
    let mut scores = Vec::new();
    for task in tasks
        .iter()
        .filter(|t| only.as_deref().is_none_or(|id| t.id == id))
    {
        let work = std::env::temp_dir().join(format!("ov-agent-eval-{}", task.id));
        match harness::evaluate(task, &repository, &server, &work, &agent).await {
            Ok(score) => {
                println!("{} — {}", task.id, task.title);
                println!(
                    "  {:<20} {:<8} {} calls ({} errors, {} recovered, {} refused), {:.2} s{}",
                    score.task,
                    if score.success { "success" } else { "FAILED" },
                    score.tool_calls,
                    score.tool_errors,
                    score.recovered_errors,
                    score.refused_calls,
                    score.seconds,
                    score
                        .failure
                        .as_deref()
                        .map(|f| format!(": {f}"))
                        .unwrap_or_default()
                );
                scores.push(score);
            }
            Err(error) => {
                eprintln!("{}: {error}", task.id);
                return ExitCode::from(2);
            }
        }
    }
    let succeeded = scores.iter().filter(|s| s.success).count();
    println!(
        "{succeeded} of {} tasks succeeded (agent `{agent}`)",
        scores.len()
    );
    if let Some(path) = report {
        let document = serde_json::json!({
            "schema": harness::SCORE_SCHEMA,
            "schema_version": 1,
            "agent": agent,
            "scores": scores,
        });
        let written = serde_json::to_string_pretty(&document)
            .map_err(|e| e.to_string())
            .and_then(|text| std::fs::write(&path, text).map_err(|e| e.to_string()));
        if let Err(error) = written {
            eprintln!("{}: {error}", path.display());
            return ExitCode::from(2);
        }
    }
    if succeeded == scores.len() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
