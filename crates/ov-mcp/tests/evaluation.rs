//! The evaluation harness (`examples/agent_eval`) on every task in
//! `evaluation/tasks`: the scripted agent solves each one, and an agent
//! that changes nothing solves none, so the score reflects outcomes.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../examples/agent_eval/harness.rs"]
#[allow(dead_code)]
mod harness;

use std::path::{Path, PathBuf};

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

async fn scores(agent: &str) -> Vec<harness::Score> {
    let server = PathBuf::from(env!("CARGO_BIN_EXE_ov-mcp"));
    let tasks = harness::load_tasks(&repository().join("evaluation/tasks")).unwrap();
    assert!(tasks.len() >= 3);
    let mut scores = Vec::new();
    for task in &tasks {
        let work = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("ov-agent-eval-{agent}-{}", task.id));
        scores.push(
            harness::evaluate(task, &repository(), &server, &work, agent)
                .await
                .unwrap(),
        );
    }
    scores
}

#[tokio::test(flavor = "multi_thread")]
async fn the_scripted_agent_solves_every_task() {
    for score in scores("scripted").await {
        assert!(
            score.success,
            "{}: {:?} {:?}",
            score.task, score.failure, score.acceptance
        );
        assert_eq!(score.refused_calls, 0);
        assert!(score.tool_calls > 2);
        assert!(score.tokens.is_none());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_that_changes_nothing_fails_every_task() {
    for score in scores("idle").await {
        assert!(!score.success, "{}", score.task);
        // The unchanged workflow was saved; it fails its acceptance suite
        // or, when it does not even compile, cannot be scored.
        assert!(
            score.acceptance.as_ref().is_none_or(|a| !a.passed),
            "{}",
            score.task
        );
    }
}
