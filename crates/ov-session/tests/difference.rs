//! What is different between two runs, and the result before the last change
//! (ADR 0087).

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::collections::BTreeMap;

use common::*;
use ov_core::{CancellationToken, Literal};
use ov_engine::{RecordingPolicy, SkipReason};
use ov_session::{
    EditCommand, ErrorView, Experiment, LayoutUpdate, NodeDifference, NodeState, PixelDifference,
    PortDifference, PreviewLevel, PreviewRequest, RunDifference, RunRequest, Sameness, Session,
    SessionError, Side,
};
use serde_json::json;

fn asking(session: &Session, changes: Vec<EditCommand>) -> PreviewRequest {
    PreviewRequest {
        changes,
        compare: true,
        ..PreviewRequest::new(session.revision(), PreviewLevel::Downstream)
    }
}

fn of<'a>(difference: &'a RunDifference, id: &str) -> &'a NodeDifference {
    (difference.nodes.iter())
        .find(|n| n.node.as_str() == id)
        .unwrap()
}

fn output<'a>(difference: &'a RunDifference, id: &str, at: &str) -> &'a PortDifference {
    (of(difference, id).outputs.iter())
        .find(|o| o.port.as_str() == at)
        .unwrap()
}

fn names<T: ToString>(ids: &[T]) -> Vec<String> {
    ids.iter().map(ToString::to_string).collect()
}

fn code<T: std::fmt::Debug>(result: Result<T, SessionError>) -> String {
    let error = result.unwrap_err();
    ErrorView::from(&error).diagnostics[0].code.to_string()
}

fn differing(difference: &RunDifference) -> Vec<String> {
    (difference.differing.iter())
        .map(|d| d.output.to_string())
        .collect()
}

#[test]
fn a_preview_says_of_every_output_whether_it_is_what_it_was() {
    let mut project = Project::new("difference-preview");
    project.session.run().unwrap();
    let request = asking(
        &project.session,
        vec![set("threshold", "threshold", json!(200))],
    );
    let view = project.session.preview(&request).unwrap();
    let difference = view.difference.unwrap();
    assert!(view.not_compared.is_none() && difference.same_configuration);
    assert_eq!(
        difference.nodes.len(),
        7,
        "every node, also what did not run"
    );

    // Both values, and where a picture is another.
    let mask = output(&difference, "threshold", "image");
    assert_eq!(mask.same, Sameness::Changed);
    assert_eq!(
        mask.pixels,
        Some(PixelDifference {
            different: (38 - 13) * 48,
            of: 64 * 48
        })
    );
    let count = output(&difference, "count", "count");
    assert_eq!(count.same, Sameness::Changed);
    assert_eq!(count.before.as_ref().unwrap().summary, json!(38 * 48));
    assert_eq!(count.after.as_ref().unwrap().summary, json!(13 * 48));
    assert!(count.pixels.is_none());

    // What comes before the change is the same, by its content.
    let model = output(&difference, "model", "image");
    assert_eq!((model.same, model.pixels), (Sameness::Same, None));
    // What the change cannot reach did not run, and nothing is claimed to
    // have been compared.
    let window = of(&difference, "window");
    assert_eq!(
        (&window.before, &window.after),
        (&NodeState::Ran, &NodeState::NotReached)
    );
    assert!(window.outputs.is_empty());
    assert_eq!(differing(&difference), ["bright", "half"]);
    assert!(difference.equal.is_empty() && difference.not_asked.is_empty());
}

#[test]
fn a_change_that_changes_nothing_is_the_same_by_identity() {
    let mut project = Project::new("difference-same");
    project.session.run().unwrap();
    // No pixel lies between the two values.
    let request = asking(
        &project.session,
        vec![set("threshold", "threshold", json!(101))],
    );
    let difference = project.session.preview(&request).unwrap();
    let difference = difference.difference.unwrap();
    for node in &difference.nodes {
        for output in &node.outputs {
            assert_eq!(output.same, Sameness::Same, "{}.{}", node.node, output.port);
        }
    }
    assert!(difference.differing.is_empty());
    assert_eq!(names(&difference.equal), ["bright", "half"]);
}

#[test]
fn a_preview_ends_at_the_nodes_that_were_chosen() {
    let mut project = Project::new("difference-limited");
    project.session.run().unwrap();
    let mut request = asking(
        &project.session,
        vec![set("threshold", "threshold", json!(200))],
    );
    request.up_to = vec![node("threshold")];
    let view = project.session.preview(&request).unwrap();
    assert!(!view.authoritative);
    // `count`, `half` and `window`.
    assert_eq!((view.ran + view.reused, view.left_out), (4, 3));
    assert!(!view.node_outputs.contains_key(&node("count")));
    let difference = view.difference.unwrap();
    assert_eq!(
        output(&difference, "threshold", "image").same,
        Sameness::Changed
    );
    assert_eq!(
        of(&difference, "count").after,
        NodeState::Skipped {
            why: SkipReason::NotRequested
        }
    );
    // What it would have given is not known, so it is not said to have changed.
    let count = output(&difference, "count", "count");
    assert_eq!(count.same, Sameness::Unknown);
    assert!(count.before.is_some() && count.after.is_none());
    // The change does not reach it: nobody had to ask for it.
    assert_eq!(of(&difference, "window").after, NodeState::NotReached);
    // An output that was not asked for did not become invalid.
    assert!(difference.differing.is_empty() && difference.equal.is_empty());
    assert_eq!(names(&difference.not_asked), ["bright", "half"]);

    request.up_to = vec![node("nowhere")];
    assert_eq!(code(project.session.preview(&request)), "unknown-node");
    request.up_to = vec![node("threshold")];
    request.level = PreviewLevel::Full;
    assert_eq!(
        code(project.session.preview(&request)),
        "preview-not-limitable"
    );
}

#[test]
fn nothing_is_compared_with_a_result_of_another_document() {
    let mut project = Project::new("difference-stale");
    let request = asking(
        &project.session,
        vec![set("threshold", "threshold", json!(200))],
    );
    let view = project.session.preview(&request).unwrap();
    assert!(view.difference.is_none(), "it has not run at all");
    assert_eq!(view.not_compared.as_deref(), Some("no-current-result"));

    project.session.run().unwrap();
    project
        .session
        .apply(set("threshold", "threshold", json!(200)))
        .unwrap();
    let request = asking(&project.session, vec![set("window", "size", json!(5))]);
    let view = project.session.preview(&request).unwrap();
    assert!(view.difference.is_none() && view.not_compared.is_some());

    let mut request = asking(&project.session, Vec::new());
    request.level = PreviewLevel::Approximate;
    request.node = Some(node("window"));
    assert_eq!(
        code(project.session.preview(&request)),
        "preview-not-comparable"
    );
}

#[test]
fn both_sides_say_what_became_of_a_node() {
    let mut project = Project::new("difference-sides");
    project.session.run().unwrap();
    let twin = json!({"type": "test.window", "type_version": 1, "inputs": {
        "image": {"connection": {"node": "model", "port": "image"}}, "size": {"const": 3}}});
    let changes = vec![
        EditCommand::RemoveNodes {
            nodes: vec![node("window")],
        },
        insert("twin", twin),
    ];
    let view = project.session.preview(&asking(&project.session, changes));
    let difference = view.unwrap().difference.unwrap();
    let gone = of(&difference, "window");
    assert_eq!(
        (&gone.before, &gone.after),
        (&NodeState::Ran, &NodeState::Absent)
    );
    assert!(gone.outputs.iter().all(|o| o.after.is_none()));
    let new = of(&difference, "twin");
    assert_eq!(
        (&new.before, &new.after),
        (&NodeState::Absent, &NodeState::Ran)
    );
    assert_eq!(
        new.outputs[1].after.as_ref().unwrap().summary,
        json!(3),
        "{new:?}"
    );

    // A node that fails, and what waits for it.
    let changes = vec![set("load", "path", json!("nothing.ppm"))];
    let view = project.session.preview(&asking(&project.session, changes));
    let difference = view.unwrap().difference.unwrap();
    assert_eq!(difference.statuses.0, "completed");
    assert_eq!(difference.statuses.1, "failed");
    match &of(&difference, "load").after {
        NodeState::Failed { message, .. } => assert!(message.contains("nothing.ppm")),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        of(&difference, "gray").after,
        NodeState::Skipped {
            why: SkipReason::Dependency
        }
    );
    // An invalid output is a difference, not a value that is missing.
    let bright = &difference.differing[0];
    assert_eq!(bright.after.as_ref().unwrap().validity, "invalid");
}

#[test]
fn the_result_before_a_change_is_kept_for_one_step() {
    let mut project = Project::new("difference-before");
    assert!(project.session.result_before().is_none());
    project.session.run().unwrap();
    assert!(project.session.result_before().is_none(), "nothing changed");
    assert_eq!(
        code(project.session.difference_from_before()),
        "no-result-before"
    );

    let brighter = |level| set("threshold", "threshold", json!(level));
    project.session.apply(brighter(200)).unwrap();
    project.ran();
    let before = project.session.result_before().unwrap();
    assert!(before.left_out.is_empty());
    assert_eq!(
        code(project.session.difference_from_before()),
        "no-current-result"
    );
    let shown = before.run.node_outputs[&node("threshold")][0].image.clone();
    let shown = shown.unwrap().handle;
    assert!(project.session.image(shown).is_ok());

    // The new result beside it: both can be looked at, and compared.
    project.session.run().unwrap();
    project.ran();
    let before = project.session.result_before().unwrap();
    let handle = before.run.node_outputs[&node("threshold")][0]
        .image
        .clone()
        .unwrap()
        .handle;
    let old = project.session.image(handle).unwrap();
    let bright = |image: &ov_core::Image| {
        (image.rows().flatten())
            .filter(|value| **value != 0)
            .count()
    };
    assert_eq!(bright(&old), 38 * 48);
    let difference = project.session.difference_from_before().unwrap();
    assert_eq!(differing(&difference), ["bright", "half"]);
    assert_eq!(output(&difference, "window", "size").same, Sameness::Same);
    assert_eq!(project.ran(), 0, "asking runs nothing");

    // Running again is no change: the step stays.
    project.session.run().unwrap();
    assert_eq!(
        differing(&project.session.difference_from_before().unwrap()),
        ["bright", "half"]
    );
    // An undo is one, and what was there before it is the result before.
    project.session.undo().unwrap();
    project.session.run().unwrap();
    let difference = project.session.difference_from_before().unwrap();
    let count = output(&difference, "count", "count");
    assert_eq!(count.before.as_ref().unwrap().summary, json!(13 * 48));
    assert_eq!(count.after.as_ref().unwrap().summary, json!(38 * 48));

    // Two changes without a run between: nobody saw what was before the
    // second, and the first is not passed off as it.
    project.session.apply(brighter(60)).unwrap();
    project.session.apply(brighter(70)).unwrap();
    assert!(project.session.result_before().is_none());
    assert!(
        project.session.image(handle).is_err(),
        "its pictures are released"
    );
}

#[test]
fn the_last_change_is_told_with_both_results() {
    let mut project = Project::new("difference-last-change");
    assert!(project.session.begin_last_change().is_none());
    project.session.run().unwrap();
    assert!(project.session.begin_last_change().is_none(), "no change");

    let brighter = |level| set("threshold", "threshold", json!(level));
    project.session.apply(brighter(200)).unwrap();
    assert!(project.session.begin_last_change().is_none(), "not run yet");
    project.session.run().unwrap();
    project.ran();
    let change = project.session.begin_last_change().unwrap();
    let change = change.compare().unwrap();
    assert_eq!(change.revision, project.session.revision());
    let [what] = change.changes.as_slice() else {
        panic!("{:?}", change.changes);
    };
    assert_eq!(what.id, "threshold");
    assert_eq!(what.port, Some(port("threshold")));
    assert_eq!(what.after, Some(json!({ "const": 200 })));
    assert_eq!(differing(&change.difference), ["bright", "half"]);
    let shown = &change.before.run.node_outputs[&node("threshold")][0];
    let shown = shown.image.as_ref().unwrap().handle;
    assert!(project.session.image(shown).is_ok());
    assert_eq!(project.ran(), 0, "asking runs nothing");

    // What cannot change a result is not the last change.
    project
        .session
        .apply(EditCommand::SetMetadata {
            name: "Another name".into(),
            description: String::new(),
        })
        .unwrap();
    let change = project.session.begin_last_change().unwrap();
    assert_eq!(change.compare().unwrap().changes.len(), 1);

    // Overtaken by a run, a change or another document, it says nothing.
    let late = project.session.begin_last_change().unwrap();
    project.session.run().unwrap();
    assert!(late.compare().is_none());
    let late = project.session.begin_last_change().unwrap();
    project.session.undo().unwrap();
    project.session.undo().unwrap();
    assert!(late.compare().is_none());
    project.session.run().unwrap();
    let late = project.session.begin_last_change().unwrap();
    project.session.new_document();
    assert!(late.compare().is_none());
    assert!(project.session.begin_last_change().is_none());
}

#[test]
fn what_waits_for_a_run_is_what_a_change_can_reach() {
    let mut project = Project::new("difference-waiting");
    let waiting = |session: &Session| names(&session.state().waiting);
    let brighter = |level| set("threshold", "threshold", json!(level));
    project.session.apply(brighter(100)).unwrap();
    assert!(waiting(&project.session).is_empty(), "nothing ran");
    project.session.run().unwrap();
    assert!(waiting(&project.session).is_empty());

    project.session.apply(brighter(200)).unwrap();
    let after = waiting(&project.session);
    assert!(after.contains(&"threshold".to_owned()) && after.contains(&"count".to_owned()));
    assert!(!after.contains(&"load".to_owned()) && !after.contains(&"gray".to_owned()));
    // Taken back, everything is as the last run left it.
    project.session.undo().unwrap();
    assert!(waiting(&project.session).is_empty());

    // Two changes since the run: both count.
    project.session.apply(brighter(60)).unwrap();
    project
        .session
        .apply(set("window", "size", json!(5)))
        .unwrap();
    assert!(waiting(&project.session).len() > after.len());
    // A run of an earlier state leaves what was changed after it began.
    let job = project.session.begin_run().unwrap();
    project.session.apply(brighter(61)).unwrap();
    project.session.finish_run(job.execute()).unwrap();
    assert_eq!(waiting(&project.session), after);
    project.session.run().unwrap();
    assert!(waiting(&project.session).is_empty());

    // Other inputs may reach anything.
    project.session.update_layout(LayoutUpdate::SetRunInput {
        id: interface("level"),
        value: Some(Literal::Int(200)),
    });
    let nodes = project.session.workflow().nodes.len();
    assert_eq!(waiting(&project.session).len(), nodes);
}

#[test]
fn a_run_with_other_inputs_releases_the_result_before() {
    let mut project = Project::new("difference-inputs");
    project.session.run().unwrap();
    project
        .session
        .apply(set("window", "size", json!(5)))
        .unwrap();
    assert!(project.session.result_before().is_some());
    let request = RunRequest {
        inputs: BTreeMap::from([(interface("level"), Literal::Int(200))]),
        ..RunRequest::default()
    };
    let job = project.session.begin_run_with(&request).unwrap();
    project.session.finish_run(job.execute()).unwrap();
    assert!(project.session.result_before().is_none());

    // A preview with other run values is compared, and says so.
    let mut request = asking(&project.session, Vec::new());
    request.level = PreviewLevel::Full;
    request.inputs = BTreeMap::from([(interface("level"), Literal::Int(60))]);
    let view = project.session.preview(&request).unwrap();
    let difference = view.difference.unwrap();
    assert!(!difference.same_configuration);
    assert_eq!(differing(&difference), ["bright", "half"]);
}

#[test]
fn what_has_no_room_is_described_and_still_told_apart() {
    let mut project = Project::new("difference-room");
    project.session.limit_result_before(0);
    project.session.run().unwrap();
    project
        .session
        .apply(set("threshold", "threshold", json!(200)))
        .unwrap();
    let before = project.session.result_before().unwrap();
    assert!(!before.run.node_outputs.contains_key(&node("threshold")));
    let told = &before.left_out[&node("threshold")][&port("image")];
    assert!(told.left_out.is_some() && told.key.is_some());
    assert!(
        before.run.node_outputs.contains_key(&node("count")),
        "a number needs none"
    );
    assert_eq!(project.session.retained_images(), 4 + 1, "the last run's");

    project.session.run().unwrap();
    let difference = project.session.difference_from_before().unwrap();
    let mask = output(&difference, "threshold", "image");
    assert_eq!((mask.same, mask.pixels), (Sameness::Changed, None));
    assert_eq!(output(&difference, "model", "image").same, Sameness::Same);
}

#[test]
fn runs_of_an_experiment_are_compared_node_by_node() {
    let project = Project::new("difference-experiment");
    let mut experiment = Experiment::begin(&project.session, "brighter");
    let run = |experiment: &mut Experiment, side| {
        experiment
            .run(side, RecordingPolicy::default(), CancellationToken::new())
            .unwrap();
    };
    run(&mut experiment, Side::Base);
    (experiment.session_mut())
        .apply(set("threshold", "threshold", json!(200)))
        .unwrap();
    run(&mut experiment, Side::Experiment);

    // From its file, as another program reads it.
    let file = project.folder.join("brighter.ovexp.json");
    experiment.save(&file).unwrap();
    let kept = Experiment::open(&file, project.registry()).unwrap();
    let comparison = kept.compare(1, 2).unwrap();
    assert!(comparison.nodes_known);
    let changed: Vec<&str> = (comparison.nodes.iter())
        .filter(|n| n.outputs.iter().any(|o| o.same != Sameness::Same))
        .map(|n| n.node.as_str())
        .collect();
    assert_eq!(changed, ["count", "half", "threshold"]);

    // One written before nodes were kept says that it does not know.
    let mut old: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    for run in old["runs"].as_array_mut().unwrap() {
        run.as_object_mut().unwrap().remove("nodes").unwrap();
    }
    std::fs::write(&file, old.to_string()).unwrap();
    let kept = Experiment::open(&file, project.registry()).unwrap();
    let comparison = kept.compare(1, 2).unwrap();
    assert!(!comparison.nodes_known && comparison.nodes.is_empty());
    assert_eq!(comparison.differing.len(), 2);
}
