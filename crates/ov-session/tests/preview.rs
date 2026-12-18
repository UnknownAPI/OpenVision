//! Previews: what they run, what they leave alone, and what they claim.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::*;
use ov_core::{Resources, Scalar, ValueSummary};
use ov_engine::RunStatus;
use ov_ext_example::journal::Journal;
use ov_session::{
    ErrorView, PreviewLevel, PreviewRequest, PreviewView, RunRequest, Session, SessionError,
};
use serde_json::json;

fn at(session: &Session, level: PreviewLevel, of: &str) -> PreviewRequest {
    PreviewRequest {
        node: Some(node(of)),
        ..PreviewRequest::new(session.revision(), level)
    }
}

fn int(view: &PreviewView, of: &str, output: &str) -> i64 {
    let found = view.node_outputs[&node(of)]
        .iter()
        .find(|o| o.port.as_str() == output)
        .unwrap();
    match found.value {
        ValueSummary::Scalar(Scalar::Int(value)) => value,
        ref other => panic!("{other:?}"),
    }
}

fn code(error: &SessionError) -> String {
    ErrorView::from(error).diagnostics[0].code.to_string()
}

#[test]
fn a_threshold_is_moved_without_running_the_model_again() {
    let mut project = Project::new("preview-threshold");
    project.settle();
    project.session.run_reusing().expect("the document runs");
    assert_eq!(project.ran(), 1);
    let before = project.session.workflow().clone();
    let last = serde_json::to_value(project.session.last_run()).unwrap();
    for (level, bright) in [(60, 48 * 48), (200, 13 * 48)] {
        let mut request = at(&project.session, PreviewLevel::Downstream, "threshold");
        request.changes = vec![set("threshold", "threshold", json!(level))];
        let view = project.session.preview(&request).unwrap();
        assert_eq!(int(&view, "count", "count"), bright);
        assert!(view.temporary && !view.authoritative);
        // What takes no time is computed again rather than kept.
        assert!(view.reused >= 1 && view.ran >= 3);
        assert!(view.latency_ns > 0);
        assert!(
            !view.node_outputs.contains_key(&node("window")),
            "not reached"
        );
    }
    assert_eq!(project.ran(), 0);
    // The document, its history and its result are what they were.
    assert_eq!(project.session.workflow(), &before);
    assert!(!project.session.is_dirty() && project.session.undo().is_err());
    assert_eq!(
        serde_json::to_value(project.session.last_run()).unwrap(),
        last
    );
}

#[test]
fn only_the_node_runs_unless_more_is_asked_for() {
    let mut project = Project::new("preview-exact");
    project.settle();
    let request = at(&project.session, PreviewLevel::Exact, "threshold");
    let view = project.session.preview(&request).unwrap();
    assert_eq!(view.ran, 4);
    assert!(!view.node_outputs.contains_key(&node("count")));
    assert!(!view.temporary && !view.authoritative);

    let full = PreviewRequest::new(project.session.revision(), PreviewLevel::Full);
    let view = project.session.preview(&full).unwrap();
    assert!(view.authoritative, "everything ran, as in a run");
    assert!(view.reused >= 1);
    assert_eq!(project.ran(), 1, "once for both");
}

#[test]
fn a_reduced_picture_says_so_and_stays_where_it_was() {
    let mut project = Project::new("preview-reduced");
    let mut request = at(&project.session, PreviewLevel::Approximate, "window");
    request.max_side = Some(16);
    let view = project.session.preview(&request).unwrap();
    let reduction = view.reduction.as_ref().unwrap();
    assert_eq!(reduction.factor, 4.0);
    assert_eq!(
        reduction.adjusted[&port("size")],
        "3",
        "nine pixels, four times smaller"
    );
    assert_eq!(int(&view, "window", "size"), 3);
    assert!(!view.authoritative && view.level == PreviewLevel::Approximate);
    let image = view.node_outputs[&node("window")][0].image.clone().unwrap();
    assert_eq!((image.width, image.height), (16, 12));
    // Drawn over the original it covers the same place.
    assert_eq!((image.to_frame.a, image.to_frame.d), (4.0, 4.0));
    assert!(project.session.image(image.handle).is_ok());

    // Small enough already: the node itself, at full size.
    request.max_side = Some(64);
    let view = project.session.preview(&request).unwrap();
    assert!(view.reduction.is_none() && view.level == PreviewLevel::Exact);
    assert_eq!(int(&view, "window", "size"), 9);
    assert!(project.session.image(image.handle).is_err(), "released");

    // A window that cannot be seen at that size is not shown as something else.
    request.max_side = Some(16);
    request.changes = vec![set("window", "size", json!(1))];
    let error = project.session.preview(&request).unwrap_err();
    assert_eq!(code(&error), "preview-not-approximable");
    // Neither is a node that says nothing about it.
    let request = at(&project.session, PreviewLevel::Approximate, "model");
    let error = project.session.preview(&request).unwrap_err();
    assert_eq!(code(&error), "preview-not-approximable");
}

#[test]
fn an_old_answer_is_never_shown_for_a_new_question() {
    let mut project = Project::new("preview-late");
    let request = at(&project.session, PreviewLevel::Exact, "threshold");
    let first = project.session.begin_preview(&request).unwrap();
    let second = project.session.begin_preview(&request).unwrap();
    // The first was asked to stop, so it did nothing.
    let first = first.execute().unwrap();
    assert_eq!(project.ran(), 0);
    let second = second.execute().unwrap();
    assert!(matches!(
        project.session.finish_preview(first),
        Err(SessionError::Superseded)
    ));
    project.session.finish_preview(second).unwrap();

    // The document moved on while it ran.
    let late = project.session.begin_preview(&request).unwrap();
    project
        .session
        .apply(set("threshold", "threshold", json!(1)))
        .unwrap();
    let late = late.execute().unwrap();
    assert!(matches!(
        project.session.finish_preview(late),
        Err(SessionError::Superseded)
    ));
    assert!(matches!(
        project.session.begin_preview(&request).err(),
        Some(SessionError::StaleRevision { .. })
    ));
}

#[test]
fn drawing_a_shape_runs_nothing() {
    let mut project = Project::new("preview-drawn");
    let crop = insert(
        "crop",
        json!({"type": "std.image.crop", "type_version": 1, "inputs": {
            "image": {"connection": {"node": "gray", "port": "image"}},
            "rectangle": {"const": {"center": {"x": 9.0, "y": 9.0, "frame": "image"},
                                    "width": 10.0, "height": 8.0}}}}),
    );
    let mut request = at(&project.session, PreviewLevel::Visual, "crop");
    request.changes = vec![crop];
    let view = project.session.preview(&request).unwrap();
    assert_eq!(view.drawn[&port("rectangle")].len(), 1);
    assert!(view.report.is_none() && view.ran == 0 && project.ran() == 0);
}

#[test]
fn effects_do_not_happen_in_a_preview() {
    let mut project = Project::new("preview-effects");
    let journal = Journal::new();
    (project.session).set_resources(Resources::new().with(std::sync::Arc::clone(&journal)));
    let write = insert(
        "write",
        json!({"type": "example.journal.append", "type_version": 1,
               "inputs": {"entry": {"const": "rejected"}}}),
    );
    let mut request = PreviewRequest::new(project.session.revision(), PreviewLevel::Full);
    request.changes = vec![write];
    let view = project.session.preview(&request).unwrap();
    assert!(journal.entries().is_empty());
    assert_eq!(view.report.unwrap().status, RunStatus::Completed);
    assert!(!view.authoritative, "something was left out");
}

trait Reusing {
    fn run_reusing(&mut self) -> Result<(), SessionError>;
}

impl Reusing for Session {
    fn run_reusing(&mut self) -> Result<(), SessionError> {
        let request = RunRequest {
            reuse: true,
            ..RunRequest::default()
        };
        let outcome = self.begin_run_with(&request)?.execute();
        self.finish_run(outcome).map(drop)
    }
}

#[test]
fn what_a_patch_would_give_is_computed_on_a_copy_and_the_document_stays() {
    let mut project = Project::new("preview-patch");
    project.session.run_reusing().expect("the document runs");
    let before = project.session.workflow().clone();
    let last = serde_json::to_value(project.session.last_run()).unwrap();
    let revision = project.session.revision();
    let patch = |expected: u64| {
        ov_session::Patch::from_json(
            &json!({
                "format": ov_session::PATCH_FORMAT,
                "format_version": ov_session::PATCH_FORMAT_VERSION,
                "expected_revision": expected,
                "policy": "structural",
                "operations": [{"op": "set_binding", "node": "threshold", "port": "threshold", "binding": {"const": 200}}]
            })
            .to_string(),
        )
        .unwrap()
    };
    let job = project
        .session
        .begin_patch_preview(&patch(revision))
        .unwrap();
    let view = project
        .session
        .finish_preview(job.execute().unwrap())
        .unwrap();
    assert_eq!(view.level, PreviewLevel::Full);
    assert!(view.temporary);
    assert_eq!(int(&view, "count", "count"), 13 * 48);
    // Nothing of the document changed: its workflow, revision and last run.
    assert_eq!(project.session.workflow(), &before);
    assert_eq!(project.session.revision(), revision);
    assert_eq!(
        serde_json::to_value(project.session.last_run()).unwrap(),
        last
    );
    // A patch for another revision is refused with the patch's own code.
    let stale = project
        .session
        .begin_patch_preview(&patch(revision + 1))
        .err()
        .unwrap();
    assert_eq!(code(&stale), "stale-revision");
}
