//! Experiments: kept apart from the document, and taken over on purpose.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use common::*;
use ov_core::{CancellationToken, Literal, Resources, VariableId};
use ov_engine::{RecordingPolicy, Workflow};
use ov_ext_example::journal::Journal;
use ov_session::{
    Change, ChangedPart, EditCommand, Experiment, ExperimentRun, Promotion, Readiness, Side,
};
use serde_json::json;

fn run(experiment: &mut Experiment, side: Side) -> ExperimentRun {
    let policy = RecordingPolicy::default();
    let (run, recording) = experiment
        .run(side, policy, CancellationToken::new())
        .unwrap();
    assert_eq!(recording.status, "completed");
    run
}

fn bright(run: &ExperimentRun) -> Option<Literal> {
    let output = &run.outputs[&interface("bright")];
    output.value.as_ref()?.literal.clone()
}

/// The index of the change of `id` at `port`.
fn find(promotion: &Promotion, id: &str, at: Option<&str>) -> usize {
    let is = |c: &Change| {
        c.id == id && c.port.as_ref().map(|p| p.as_str()) == at && c.part != ChangedPart::Output
    };
    let found = promotion.changes.iter().position(|c| is(&c.change));
    found.unwrap_or_else(|| panic!("no change of {id}: {promotion:?}"))
}

/// What was tried in the window is kept and taken over later, from a file.
#[test]
fn unsaved_changes_are_set_aside_and_taken_over_again() {
    let mut project = Project::new("experiment-aside");
    let saved = project.session.workflow().clone();
    (project.session)
        .apply(set("threshold", "threshold", json!(200)))
        .unwrap();
    let edited = project.session.workflow().clone();
    let aside = Experiment::set_aside(&project.session, "brighter");
    assert_eq!(
        (aside.base(), aside.session().workflow()),
        (&saved, &edited)
    );
    assert_eq!(project.session.workflow(), &edited);

    let file = project.folder.join("brighter.ovexp.json");
    aside.save(&file).unwrap();
    project.session.undo().unwrap();
    let kept = Experiment::open(&file, project.registry()).unwrap();
    let promotion = kept.promotion(&project.session);
    assert_eq!(promotion.changes.len(), 1);
    kept.promote(&mut project.session, &promotion, None)
        .unwrap();
    assert_eq!(project.session.workflow(), &edited);
}

#[test]
fn an_experiment_leaves_the_document_alone() {
    let project = Project::new("experiment-apart");
    project.settle();
    let before = project.session.workflow().clone();
    let file = std::fs::read(project.file()).unwrap();
    let mut experiment = Experiment::begin(&project.session, "brighter");
    let base = run(&mut experiment, Side::Base);
    (experiment.session_mut())
        .apply(set("threshold", "threshold", json!(200)))
        .unwrap();
    let tried = run(&mut experiment, Side::Experiment);
    assert_eq!(project.ran(), 1, "what did not change was used again");
    assert_eq!(bright(&base), Some(Literal::Int(38 * 48)));
    assert_eq!(bright(&tried), Some(Literal::Int(13 * 48)));
    assert_ne!(base.content_hash, tried.content_hash);

    let comparison = experiment.compare(1, 2).unwrap();
    assert!(comparison.same_configuration && comparison.equal.is_empty());
    assert_eq!(comparison.differing.len(), 2);
    assert!(experiment.compare(1, 3).is_none());

    assert_eq!(project.session.workflow(), &before);
    assert!(project.session.last_run().is_none());
    assert_eq!(std::fs::read(project.file()).unwrap(), file);
    // There is no file it could be saved over.
    assert!(experiment.session_mut().save(None).is_err());

    // A value for its runs changes no workflow at all.
    let changed = experiment.session().workflow().clone();
    let level = BTreeMap::from([(interface("level"), Literal::Int(0))]);
    experiment.set_values(level, BTreeMap::new());
    let again = run(&mut experiment, Side::Base);
    assert_eq!(bright(&again), Some(Literal::Int(63 * 48)));
    assert!(!experiment.compare(1, 3).unwrap().same_configuration);
    assert_eq!(experiment.session().workflow(), &changed);
}

#[test]
fn effects_need_something_to_act_on_that_is_not_real() {
    let mut project = Project::new("experiment-effects");
    let real = Journal::new();
    (project.session).set_resources(Resources::new().with(Arc::clone(&real)));
    let write = insert(
        "write",
        json!({"type": "example.journal.append", "type_version": 1,
               "inputs": {"entry": {"const": "rejected"}}}),
    );
    project.session.apply(write).unwrap();
    let mut experiment = Experiment::begin(&project.session, "quiet");
    assert!(!run(&mut experiment, Side::Experiment).simulated_effects);
    let simulated = Journal::new();
    experiment.simulate_with(Resources::new().with(Arc::clone(&simulated)));
    assert!(run(&mut experiment, Side::Experiment).simulated_effects);
    assert_eq!(simulated.entries(), ["rejected"]);
    assert!(real.entries().is_empty(), "never");
}

#[test]
fn what_is_chosen_is_taken_over_in_one_step() {
    let mut project = Project::new("experiment-choose");
    let before = project.session.workflow().clone();
    let mut experiment = Experiment::begin(&project.session, "two ideas");
    let copy = experiment.session_mut();
    copy.apply(set("threshold", "threshold", json!(200)))
        .unwrap();
    copy.apply(set("window", "size", json!(15))).unwrap();
    let promotion = experiment.promotion(&project.session);
    assert_eq!(promotion.changes.len(), 2);
    assert!(!promotion.document_moved_on);
    assert!(promotion.impact.outputs.contains(&interface("bright")));

    let chosen = BTreeSet::from([find(&promotion, "threshold", Some("threshold"))]);
    let outcome = experiment
        .promote(&mut project.session, &promotion, Some(&chosen))
        .unwrap();
    assert!(outcome.applied);
    let nodes = &project.session.workflow().nodes;
    assert_eq!(nodes[&node("window")], before.nodes[&node("window")]);
    assert_ne!(nodes[&node("threshold")], before.nodes[&node("threshold")]);
    // What was looked at is not what is there any more.
    let error = experiment
        .promote(&mut project.session, &promotion, None)
        .unwrap_err();
    assert_eq!(error.code(), "stale-revision");
    // One step back.
    project.session.undo().unwrap();
    assert_eq!(project.session.workflow(), &before);
}

#[test]
fn both_changed_the_same_is_a_conflict_and_elsewhere_is_not() {
    let mut project = Project::new("experiment-conflict");
    let mut experiment = Experiment::begin(&project.session, "both");
    let copy = experiment.session_mut();
    copy.apply(set("threshold", "threshold", json!(200)))
        .unwrap();
    copy.apply(set("window", "size", json!(15))).unwrap();
    let remove = EditCommand::RemoveNodes {
        nodes: vec![node("half")],
    };
    // The document moves on: one change the same, one different, one of a
    // node the experiment removed.
    let document = &mut project.session;
    document.apply(set("window", "size", json!(15))).unwrap();
    document
        .apply(set("threshold", "threshold", json!(30)))
        .unwrap();
    document.apply(set("half", "x", json!(4.0))).unwrap();
    copy.apply(remove).unwrap();

    let promotion = experiment.promotion(document);
    assert!(promotion.document_moved_on);
    let of = |id, port| &promotion.changes[find(&promotion, id, port)].readiness;
    assert_eq!(of("window", Some("size")), &Readiness::Done);
    assert!(
        matches!(of("threshold", Some("threshold")), Readiness::Conflict { document } if document.len() == 1)
    );
    assert!(matches!(of("half", None), Readiness::Conflict { .. }));
    let conflict = BTreeSet::from([find(&promotion, "threshold", Some("threshold"))]);
    let before = document.workflow().clone();
    let error = experiment
        .promote(document, &promotion, Some(&conflict))
        .unwrap_err();
    assert_eq!(error.code(), "promotion-conflict");
    assert_eq!(document.workflow(), &before);
}

/// Nodes, functions, variables and interface at once: the document with
/// everything taken over is the experiment.
#[test]
fn every_kind_of_change_can_be_taken_over() {
    let mut project = Project::new("experiment-all");
    let mut body: serde_json::Value = serde_json::from_str(&document().to_json().unwrap()).unwrap();
    body["name"] = json!("Dark pixels");
    body["inputs"]["scale"] = json!({"type": "core.float", "default": 3.0});
    body["variables"] = json!({"limit": {"type": "core.int", "scope": "constant", "value": 5}});
    body["outputs"].as_object_mut().unwrap().remove("half");
    body["outputs"]["third"] =
        json!({"type": "core.float", "source": {"node": "outer", "port": "y"}});
    let nodes = body["nodes"].as_object_mut().unwrap();
    nodes.remove("half");
    nodes.remove("window");
    nodes.insert(
        "outer".into(),
        json!({"call": "outer", "inputs": {
            "x": {"connection": {"node": "count", "port": "count"}}, "by": {"input": "scale"}}}),
    );
    nodes["threshold"]["inputs"]["threshold"] = json!({"variable": "limit"});
    nodes["threshold"]["after"] = json!(["load"]);
    // A function that runs a new one whose name sorts behind it.
    body["subgraphs"] = json!({
        "outer": {
            "inputs": {"x": {"type": "core.float"}, "by": {"type": "core.float"}},
            "outputs": {"y": {"type": "core.float", "source": {"node": "run", "port": "y"}}},
            "nodes": {"run": {"call": "third",
                              "inputs": {"x": {"input": "x"}, "by": {"input": "by"}}}}
        },
        "third": {
            "name": "Third", "category": "Math",
            "inputs": {"x": {"type": "core.float"}, "by": {"type": "core.float"}},
            "outputs": {"y": {"type": "core.float", "source": {"node": "divide", "port": "result"}}},
            "nodes": {"divide": {"type": "std.math.divide", "type_version": 1,
                                 "inputs": {"a": {"input": "x"}, "b": {"input": "by"}}}}
        }
    });
    let wanted = Workflow::from_json(&body.to_string()).unwrap();
    let file = project.folder.join("wanted.ovflow.json");
    std::fs::write(&file, wanted.to_json().unwrap()).unwrap();

    let mut experiment = Experiment::begin(&project.session, "everything");
    experiment.session_mut().open(&file).unwrap();
    let promotion = experiment.promotion(&project.session);
    assert!((promotion.changes.iter()).all(|c| c.readiness == Readiness::Ready));
    let parts: BTreeSet<ChangedPart> = promotion.changes.iter().map(|c| c.change.part).collect();
    for part in [
        ChangedPart::Node,
        ChangedPart::Connection,
        ChangedPart::Order,
        ChangedPart::Variable,
        ChangedPart::Input,
        ChangedPart::Output,
        ChangedPart::Function,
        ChangedPart::Description,
    ] {
        assert!(parts.contains(&part), "{part:?}");
    }
    (experiment.promote(&mut project.session, &promotion, None)).unwrap();
    let strip = |w: &Workflow| Workflow {
        requires: Default::default(),
        ..w.clone()
    };
    assert_eq!(strip(project.session.workflow()), strip(&wanted));
    let limit = VariableId::new("limit").unwrap();
    assert!(project.session.workflow().variables.contains_key(&limit));
    assert!(!(project.session.workflow().subgraphs).contains_key(&function("halve")));
}

#[test]
fn an_experiment_goes_on_after_the_program_was_closed() {
    let project = Project::new("experiment-file");
    let mut experiment = Experiment::begin(&project.session, "later");
    run(&mut experiment, Side::Base);
    (experiment.session_mut())
        .apply(set("threshold", "threshold", json!(200)))
        .unwrap();
    let folder = project.folder.join("experiments");
    std::fs::create_dir(&folder).unwrap();
    let file = folder.join("later.ovexp.json");
    experiment.save(&file).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("\"../bright.ovflow.json\""), "{text}");

    let mut read = Experiment::open(&file, project.registry()).unwrap();
    assert_eq!(read.name(), "later");
    assert_eq!(read.changes(), experiment.changes());
    // The picture is found beside the workflow, and runs go on counting.
    let tried = run(&mut read, Side::Experiment);
    assert_eq!(
        (tried.number, bright(&tried)),
        (2, Some(Literal::Int(13 * 48)))
    );
    assert_eq!(read.compare(1, 2).unwrap().differing.len(), 2);
}

/// The copy of an experiment is edited as a document of its own, with the
/// ordinary session: commands, undo, runs. Kept, it goes into the experiment
/// file; the workflow it began from stays as it is to the byte.
#[test]
fn the_copy_is_edited_as_a_document_and_kept_in_the_experiment() {
    let project = Project::new("experiment-copy");
    let workflow_file = std::fs::read(project.file()).unwrap();
    let file = project.folder.join("copy.ovexp.json");
    let mut experiment = Experiment::begin(&project.session, "copy");
    let level = BTreeMap::from([(interface("level"), Literal::Int(60))]);
    experiment.set_values(level.clone(), BTreeMap::new());
    let base = run(&mut experiment, Side::Base);
    experiment.save(&file).unwrap();

    let mut copy = Experiment::edit_copy(&file, project.registry()).unwrap();
    assert_eq!(copy.path(), None, "it has no workflow file of its own");
    assert!(!copy.is_dirty() && !copy.has_unsaved_work());
    assert_eq!(
        copy.layout().run_inputs,
        level,
        "it runs with the experiment's values"
    );
    copy.apply(set("threshold", "threshold", json!(200)))
        .unwrap();
    copy.apply(set("threshold", "threshold", json!(150)))
        .unwrap();
    copy.undo().unwrap();
    assert!(copy.is_dirty() && copy.state().can_undo);
    // The ordinary engine runs it, without effects to act on.
    let ran = copy.run().unwrap();
    assert_eq!(ran.report.status, ov_engine::RunStatus::Completed);
    assert!(
        copy.save(None).is_err(),
        "there is no workflow file to save over"
    );

    Experiment::keep_copy(&file, &mut copy).unwrap();
    assert!(!copy.is_dirty(), "kept, nothing is unsaved");
    assert_eq!(std::fs::read(project.file()).unwrap(), workflow_file);
    let kept = Experiment::open(&file, project.registry()).unwrap();
    assert_eq!(kept.session().workflow(), copy.workflow());
    assert_eq!(kept.base(), project.session.workflow());
    assert_eq!(kept.runs().len(), 1, "its runs stay");
    assert_eq!(kept.inputs(), &level);
    let changes = kept.changes().changes;
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!(changes[0].id, "threshold");
    // What its runs read is kept with them.
    let files: Vec<&str> = base.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(files, ["picture.ppm"]);
    assert_eq!(kept.runs()[0].files, base.files);
    assert!(base.files[0].bytes > 0 && base.files[0].hash.is_some());
}
