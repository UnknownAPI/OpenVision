//! The agent demonstration (`examples/agent_demo`) as a test: the
//! `ov-mcp` binary driven over real MCP through a complete task and its
//! failure cases. The CLI comparison runs when the `ov` binary has been
//! built next to it (as `cargo test` of the workspace does).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stderr)]

#[path = "../examples/agent_demo/scenario.rs"]
mod scenario;

use std::path::{Path, PathBuf};

#[tokio::test(flavor = "multi_thread")]
async fn the_agent_demonstration_succeeds_over_real_mcp() {
    let server = PathBuf::from(env!("CARGO_BIN_EXE_ov-mcp"));
    let cli = server
        .parent()
        .map(|dir| dir.join(format!("ov{}", std::env::consts::EXE_SUFFIX)))
        .filter(|path| path.exists());
    let work = Path::new(env!("CARGO_TARGET_TMPDIR")).join("ov-agent-demo");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let setup = scenario::Setup { server, cli, work };
    let transcript = match scenario::run(&setup).await {
        Ok(transcript) => transcript,
        Err(message) => panic!("{message}"),
    };
    for skipped in &transcript.skipped {
        eprintln!("skipped: {skipped}");
    }
    assert!(transcript.checks.len() > 40, "{}", transcript.checks.len());
    // Every failure case was exercised.
    for step in [
        "invalid input",
        "unknown node",
        "incompatible types",
        "invalid frame",
        "stale revision",
        "failed atomic patch",
        "unavailable image",
        "resource limit",
        "cancellation",
        "permission",
    ] {
        assert!(
            transcript.checks.iter().any(|c| c.starts_with(step)),
            "{step}"
        );
    }
}
