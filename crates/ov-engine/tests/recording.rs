//! Finding events, recording a run and looking at it later, and reading
//! what a node would be given: through public APIs only.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod structured;

use ov_core::{Image, ImageSpatial, NodeId, PixelFormat, Value};
use ov_engine::{
    Collected, EffectPolicy, InputProbe, Recorded, RecordedValues, Recording, RecordingPolicy,
    RunOptions, RunStatus, TraceOptions, TraceQuery, Workflow, find_events, trace_events,
};
use serde_json::json;
use structured::*;

/// `each` runs `check` for every value: `up` adds one, `record` has an
/// effect, `positive` fails below zero. `before` records 1 first.
fn checks() -> Workflow {
    workflow(json!({
        "inputs": {
            "values": {"type": {"type": "core.list", "args": ["core.int"]}},
            "picture": {"type": "core.image"}
        },
        "outputs": {"all": {"type": {"type": "core.list", "args": ["core.int"]},
                            "source": {"node": "each", "port": "x"}}},
        "subgraphs": {"check": {
            "inputs": {"item": {"type": "core.int"}},
            "outputs": {"x": {"type": "core.int", "source": {"node": "positive", "port": "x"}}},
            "nodes": {
                "up": {"type": "test.add", "type_version": 1, "inputs": {"a": {"input": "item"}}},
                "record": {"type": "test.record", "type_version": 1,
                           "inputs": {"n": {"const": 7},
                                      "x": {"connection": {"node": "up", "port": "sum"}}}},
                "positive": {"type": "test.positive", "type_version": 1,
                             "inputs": {"x": {"connection": {"node": "record", "port": "x"}}}}
            }
        }},
        "nodes": {
            "before": {"type": "test.add", "type_version": 1,
                       "inputs": {"a": {"const": 1}, "b": {"const": 2}}},
            "each": {"for_each": {"body": "check", "item": "item", "max_iterations": 10},
                     "inputs": {"items": {"input": "values"}}}
        }
    }))
}

struct Ran {
    recording: Recording,
    log: Log,
    registry: ov_core::Registry,
    events: Vec<ov_engine::TraceEvent>,
}

fn picture() -> Image {
    Image::from_vec(3, 2, PixelFormat::Gray8, vec![1, 2, 3, 4, 5, 6])
        .unwrap()
        .with_spatial(ImageSpatial::at("part", 10.0, 20.0))
}

fn record(values: &[i64], policy: RecordingPolicy) -> Ran {
    let (registry, log) = registry_with_log();
    let workflow = checks();
    let inputs = inputs(&[
        ("values", ints(values)),
        ("picture", Value::Image(picture())),
    ]);
    let options = RunOptions {
        trace: TraceOptions {
            keep_nested_values: true,
            ..TraceOptions::default()
        },
        ..RunOptions::default()
    };
    let mut made = Collected::default();
    let report = executor(&workflow, &registry).run_observed(&inputs, &options, &mut made);
    let recording = Recording::of(
        &Recorded {
            workflow: &workflow,
            revision: Some(4),
            registry: &registry,
            inputs: &inputs,
            options: &options,
            report: &report,
            values: &made.0,
        },
        policy,
    );
    Ran {
        events: trace_events(&report),
        recording,
        log,
        registry,
    }
}

#[test]
fn one_failed_component_is_found_without_reading_the_trace() {
    let events = record(&[4, 5, -9], RecordingPolicy::default()).events;
    let find = |query: TraceQuery| find_events(&events, &query);
    let paths = |query| -> Vec<String> {
        let page = find(query);
        page.events.into_iter().map(|e| e.path).collect()
    };
    let failed = TraceQuery {
        status: Some("failed".into()),
        node: Some(NodeId::from_static("positive")),
        ..TraceQuery::default()
    };
    assert_eq!(paths(failed), ["each[2]/positive"]);
    let second = TraceQuery {
        iteration: Some(1),
        ..TraceQuery::default()
    };
    assert_eq!(
        paths(second),
        [
            "each[1]",
            "each[1]/up",
            "each[1]/record",
            "each[1]/positive"
        ]
    );
    // A path is not a prefix of text: `each[1]` is not `each[10]`.
    let inside = TraceQuery {
        inside: Some("each[0]".into()),
        max_depth: Some(1),
        ..TraceQuery::default()
    };
    assert_eq!(paths(inside).len(), 4);
    // In pages, with how many there are.
    let mut query = TraceQuery {
        node: Some(NodeId::from_static("up")),
        limit: 2,
        ..TraceQuery::default()
    };
    let first = find(query.clone());
    assert_eq!((first.total, first.events.len()), (3, 2));
    query.after = first.next;
    let rest = find(query);
    assert_eq!((rest.total, rest.events.len(), rest.next), (3, 1, None));
}

#[test]
fn a_recording_is_looked_at_without_doing_anything_again() {
    let ran = record(&[4, 5, -9], RecordingPolicy::default());
    let recording = &ran.recording;
    let effects = ran.log.lock().unwrap().len();
    assert_eq!(effects, 3, "once per component");
    assert!(recording.failed());
    assert_eq!(recording.revision, Some(4));
    // No result is said to be none, with the reason: not an empty one.
    let all = &recording.outputs["all"];
    assert_eq!(all.validity, "invalid");
    assert!(all.value.is_none() && !all.reason.as_deref().unwrap().is_empty());
    let good = record(&[4, 5], RecordingPolicy::default()).recording;
    assert_eq!(good.outputs["all"].validity, "valid");
    assert!(good.outputs["all"].reason.is_none() && good.outputs["all"].value.is_some());
    assert_eq!(recording.left_out, Default::default());

    let at = recording.next_failure(None).unwrap();
    let moment = recording.at(at).unwrap();
    assert_eq!(moment.event.path, "each[2]/positive");
    assert_eq!(
        moment.event.error.as_ref().unwrap().code.as_deref(),
        Some("negative")
    );
    let around: Vec<_> = moment.around.iter().map(|e| e.path.as_str()).collect();
    assert_eq!(around, ["each", "each[2]"]);
    // What the component had, not what the others had.
    let up = &moment.values[&NodeId::from_static("up")][&port("sum")];
    assert!(matches!(up.value(), Some(Value::Int(-8))));
    assert!(moment.not_recorded.is_empty());
    assert_eq!(
        recording.next_failure(Some(at)),
        None,
        "the loop failed because of it"
    );
    assert_eq!(ran.log.lock().unwrap().len(), effects, "nothing ran");
}

#[test]
fn a_recording_is_the_same_after_saving() {
    let ran = record(&[1, 2], RecordingPolicy::default());
    let folder = std::env::temp_dir().join(format!("ov-recording-{}", std::process::id()));
    let place = folder.join("one");
    ran.recording.save(&place).unwrap();
    assert!(ran.recording.save(&place).is_err(), "never over another");
    let read = Recording::open(&place, &ran.registry).unwrap();
    assert_eq!(read.events, ran.recording.events);
    assert_eq!(read.content_hash, ran.recording.content_hash);
    assert!(read.differences(&ran.recording).is_empty());
    let kept = &read.configuration.inputs[&ov_core::InterfaceId::from_static("picture")];
    let Some(Value::Image(image)) = kept.value() else {
        panic!("the image is there");
    };
    assert_eq!(image.contiguous().data(), [1, 2, 3, 4, 5, 6]);
    assert_eq!(image.spatial(), picture().spatial());
    // Shortened or exchanged pixels are noticed.
    std::fs::write(place.join(&kept.pixels.as_ref().unwrap().file), [1, 2]).unwrap();
    assert!(Recording::open(&place, &ran.registry).is_err());
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn what_was_not_kept_is_said_to_be_missing() {
    let few = RecordingPolicy {
        values: RecordedValues::AroundFailures,
        nodes: vec!["each[2]".into()],
        images: false,
        max_events: 8,
        ..RecordingPolicy::default()
    };
    let recording = record(&[1, 2, 3], few).recording;
    assert_eq!(recording.events.len(), 8);
    assert_eq!(recording.left_out.events, 6);
    let picture = &recording.configuration.inputs[&ov_core::InterfaceId::from_static("picture")];
    assert!(picture.value().is_none() && picture.left_out.is_some());
    assert!(recording.left_out.values > 0);

    let none = RecordingPolicy {
        max_bytes: 0,
        ..RecordingPolicy::default()
    };
    let recording = record(&[1], none).recording;
    let picture = &recording.configuration.inputs[&ov_core::InterfaceId::from_static("picture")];
    assert_eq!(picture.left_out.as_deref(), Some("the recording is full"));
}

#[test]
fn two_recordings_say_where_they_differ() {
    let first = record(&[1, 2], RecordingPolicy::default()).recording;
    let second = record(&[1, 3], RecordingPolicy::default()).recording;
    let paths: Vec<_> = (first.differences(&second).into_iter())
        .map(|d| (d.path, d.how))
        .collect();
    let different = "different";
    assert_eq!(
        paths,
        [
            ("each".to_owned(), different),
            ("each[1]/positive".to_owned(), different),
            ("each[1]/record".to_owned(), different),
            ("each[1]/up".to_owned(), different),
        ]
    );
}

#[test]
fn what_a_node_would_read_is_found_without_running_it() {
    let (registry, log) = registry_with_log();
    let workflow = checks();
    let each = NodeId::from_static("each");
    let probe = InputProbe::new(each.clone());
    let options = RunOptions {
        target: Some([each].into()),
        effects: EffectPolicy::Refuse,
        probe: Some(std::sync::Arc::clone(&probe)),
        ..RunOptions::default()
    };
    let inputs = inputs(&[
        ("values", ints(&[1, 2])),
        ("picture", Value::Image(picture())),
    ]);
    let report = executor(&workflow, &registry).run(&inputs, &options);
    assert_eq!(report.status, RunStatus::Failed);
    let error = node_report(&report, "each").error.as_ref().unwrap();
    assert_eq!(error.code.as_deref(), Some("probed"));
    let read = probe.take().unwrap();
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].0, port("items"));
    assert!(probe.take().is_none() && log.lock().unwrap().is_empty());
}

#[test]
fn a_recorded_run_can_be_repeated_to_compare_it() {
    let ran = record(&[4, 5], RecordingPolicy::default());
    let effects = ran.log.lock().unwrap().len();
    let again = ran.recording.again(
        &ran.registry,
        std::path::Path::new("."),
        ov_core::CancellationToken::new(),
    );
    let again = again.unwrap();
    assert_eq!(
        ran.log.lock().unwrap().len(),
        effects,
        "effects do not happen twice"
    );
    // The loop has an effect in it, so it did not run; what did is the same.
    let how: Vec<_> = (ran.recording.differences(&again).into_iter())
        .map(|d| (d.path.split('[').next().unwrap().to_owned(), d.how))
        .collect();
    assert!(
        !how.is_empty()
            && how
                .iter()
                .all(|h| h == &("each".to_owned(), "only-in-first"))
    );

    let without = RecordingPolicy {
        images: false,
        ..RecordingPolicy::default()
    };
    let error = record(&[4], without).recording.again(
        &ran.registry,
        std::path::Path::new("."),
        ov_core::CancellationToken::new(),
    );
    assert_eq!(
        error.unwrap_err().to_string(),
        "the value of `picture` was not kept"
    );
}
