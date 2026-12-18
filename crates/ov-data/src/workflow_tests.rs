//! Workflows on samples: proposals, metadata values, assistance and
//! propagation. Every picture is drawn here, so what is expected is known
//! without running anything.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use ov_core::InterfaceId;
use ov_core::data::{
    FieldKind, FieldValue, MetadataField, ReviewState, Sample, SampleId, Shapes, Source,
};
use ov_engine::Workflow;
use serde_json::json;

use crate::testing::*;
use crate::*;

/// A dark picture with bright squares (x, y, side).
fn picture(squares: &[(u32, u32, u32)]) -> Vec<u8> {
    let mut image = image::GrayImage::from_pixel(120, 90, image::Luma([10]));
    for (x, y, side) in squares {
        for v in *y..(y + side).min(90) {
            for u in *x..(x + side).min(120) {
                image.put_pixel(u, v, image::Luma([200]));
            }
        }
    }
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

fn add_pictures(dataset: &mut Dataset, pictures: &[&[(u32, u32, u32)]]) -> Vec<SampleId> {
    let mut tx = dataset.begin(&me());
    let store = dataset.draft().reader().objects().clone();
    let ids = pictures
        .iter()
        .enumerate()
        .map(|(i, squares)| {
            let bytes = picture(squares);
            let sha256 = digest(&bytes);
            store.write(&sha256, "png", &bytes).unwrap();
            tx.add(Sample {
                name: format!("carrier {i}"),
                images: vec![ov_core::data::ImageRef {
                    role: "main".into(),
                    sha256,
                    extension: "png".into(),
                    bytes: bytes.len() as u64,
                    width: 120,
                    height: 90,
                    format: "gray8".into(),
                    storage: Default::default(),
                    original: None,
                    calibration: None,
                }],
                ..Sample::default()
            })
        })
        .collect();
    dataset.commit(tx, "add pictures".into()).unwrap();
    ids
}

fn workflow(value: serde_json::Value) -> WorkflowSource {
    let text = serde_json::to_string(&value).unwrap();
    WorkflowSource::new(Workflow::from_json(&text).unwrap(), Default::default()).unwrap()
}

/// Bright things of a picture: their blobs, the pixels, how many there are
/// and how wide the first one is.
fn finder() -> WorkflowSource {
    workflow(json!({
        "format": "openvision.workflow", "format_version": 5, "name": "Finder",
        "inputs": {
            "image": {"type": "core.image"},
            "level": {"type": "core.int", "default": 128},
        },
        "outputs": {
            "blobs": {"type": {"type": "core.list", "args": ["std.blob"]}, "source": {"node": "blobs", "port": "blobs"}},
            "count": {"type": "core.int", "source": {"node": "blobs", "port": "count"}},
            "labels": {"type": "core.image", "source": {"node": "label", "port": "labels"}},
            "pixels": {"type": "core.image", "source": {"node": "mask", "port": "image"}},
        },
        "nodes": {
            "mask": {"type": "std.image.threshold", "type_version": 1, "inputs": {"image": {"input": "image"}, "threshold": {"input": "level"}}},
            "label": {"type": "std.segment.label", "type_version": 1, "inputs": {"mask": {"connection": {"node": "mask", "port": "image"}}}},
            "blobs": {"type": "std.segment.blobs", "type_version": 1, "inputs": {"labels": {"connection": {"node": "label", "port": "labels"}}}},
        },
    }))
}

fn prepared(d: &Dataset, source: &WorkflowSource, setup: WorkflowSetup) -> PreparedWorkflow {
    PreparedWorkflow::new(source, &setup, d.registry(), &RunHost::default()).unwrap()
}

fn rule(value: serde_json::Value) -> OutputRule {
    serde_json::from_value(value).unwrap()
}

fn propose(d: &Dataset, w: &PreparedWorkflow, rules: Vec<OutputRule>) -> Proposal {
    let request = ProposeRequest {
        query: Query::default(),
        rules,
        existing: Existing::default(),
        source: None,
    };
    unwatched(|watch| d.draft().propose(w, &request, watch)).unwrap()
}

fn bounds(d: &Dataset, a: &ov_core::data::Annotation) -> [f64; 4] {
    Shapes::new(d.registry())
        .bounds(a.geometry.as_ref().unwrap())
        .unwrap()
}

fn assert_near(found: [f64; 4], wanted: [f64; 4]) {
    for (f, w) in found.iter().zip(wanted) {
        assert!((f - w).abs() < 1e-9, "{found:?} is not {wanted:?}");
    }
}

#[test]
fn blobs_become_proposals_that_a_person_accepts() {
    let root = folder("propose");
    let mut d = create(&root);
    let ids = add_pictures(&mut d, &[&[(10, 20, 30), (70, 40, 8)], &[]]);
    let finder = finder();
    let w = prepared(&d, &finder, WorkflowSetup::default());
    let rules = vec![rule(
        json!({"output": "blobs", "becomes": {"as": "annotations", "class": "scratch"}}),
    )];
    let proposal = propose(&d, &w, rules.clone());
    assert_eq!((proposal.samples, proposal.annotations), (2, 2));
    assert_eq!(proposal.with_proposals, 1);
    // Looking at it changed nothing.
    assert!(d.draft().get(&ids[0]).unwrap().annotations.is_empty());
    d.apply(proposal.edit.as_ref().unwrap(), &bot(), None)
        .unwrap();
    let sample = d.draft().get(&ids[0]).unwrap();
    let [first, second] = sample.annotations.as_slice() else {
        panic!("{:?}", sample.annotations)
    };
    // The blob gives its bounds, the first area in it.
    assert_near(bounds(&d, first), [10.0, 20.0, 40.0, 50.0]);
    assert_near(bounds(&d, second), [70.0, 40.0, 78.0, 48.0]);
    assert_eq!(
        (first.source, first.state),
        (Source::Classical, ReviewState::Proposed)
    );
    assert_eq!(sample.truth().count(), 0);
    let p = first.provenance.as_ref().unwrap();
    assert_eq!(p.output.as_deref(), Some("blobs"));
    assert_eq!(p.resources[0].name, "Finder");
    assert!(p.resources[0].checksum.is_some());
    assert_eq!(p.configuration["input:level"], json!(128));

    // Again: what nobody touched is replaced, what a person accepted stays.
    d.apply(
        &DataEdit::Review {
            sample: ids[0].clone(),
            annotations: vec![first.id.clone()],
            state: ReviewState::Accepted,
            note: String::new(),
        },
        &me(),
        None,
    )
    .unwrap();
    let again = propose(&d, &w, rules);
    assert_eq!((again.replaced, again.annotations), (1, 2));
    d.apply(again.edit.as_ref().unwrap(), &bot(), None).unwrap();
    let sample = d.draft().get(&ids[0]).unwrap();
    assert_eq!(sample.annotations.len(), 3);
    assert_eq!(sample.truth().count(), 1);
}

#[test]
fn pixels_become_masks_as_the_rule_says() {
    let root = folder("pixels");
    let mut d = create(&root);
    let ids = add_pictures(&mut d, &[&[(10, 20, 30), (70, 40, 8)]]);
    let finder = finder();
    let w = prepared(&d, &finder, WorkflowSetup::default());
    let areas = |d: &mut Dataset, rule_: serde_json::Value| {
        let proposal = propose(d, &w, vec![rule(rule_)]);
        assert_eq!(proposal.problems, vec![]);
        d.apply(proposal.edit.as_ref().unwrap(), &me(), None)
            .unwrap();
        let sample = d.draft().get(&ids[0]).unwrap();
        let found: Vec<(String, u64)> = sample
            .annotations
            .iter()
            .map(|a| {
                let shapes = Shapes::new(d.registry());
                let mask = shapes.mask(a.geometry.as_ref().unwrap(), 120, 90).unwrap();
                assert_eq!(a.geometry.as_ref().unwrap().ty.as_str(), "std.mask");
                (a.class.clone(), mask.area())
            })
            .collect();
        d.undo(&me()).unwrap();
        found
    };
    let one = |class: &str, area| (class.to_owned(), area);
    assert_eq!(
        areas(
            &mut d,
            json!({"output": "pixels", "becomes": {"as": "annotations", "class": "solder"}})
        ),
        [one("solder", 964)]
    );
    assert_eq!(
        areas(
            &mut d,
            json!({"output": "labels", "becomes": {"as": "annotations", "class": "scratch", "pixels": "instances"}})
        ),
        [one("scratch", 900), one("scratch", 64)]
    );
    // By class, with one class that is not wanted.
    assert_eq!(
        areas(
            &mut d,
            json!({"output": "labels", "becomes": {"as": "annotations", "pixels": "classes", "classes": {"1": null, "2": "board"}}})
        ),
        [one("board", 64)]
    );
    // A geometry with an area becomes a mask when a mask is asked for.
    assert_eq!(
        areas(
            &mut d,
            json!({"output": "blobs", "becomes": {"as": "annotations", "class": "scratch", "type": "std.mask"}})
        ),
        [one("scratch", 900), one("scratch", 64)]
    );
    // A label without a class is a problem, not a guess.
    let unknown = propose(
        &d,
        &w,
        vec![rule(
            json!({"output": "labels", "becomes": {"as": "annotations", "pixels": "classes"}}),
        )],
    );
    assert_eq!(unknown.problem_counts["unmapped-label"], 2);
    assert!(unknown.edit.is_none());
}

#[test]
fn a_workflow_computes_metadata_in_the_unit_of_the_field() {
    let root = folder("values");
    let mut d = create(&root);
    let ids = add_pictures(&mut d, &[&[(10, 20, 30)], &[]]);
    let mut fields = d.draft().header().fields.clone();
    fields.push(MetadataField::new("parts", "Parts", FieldKind::Integer).between(0.0, 10.0));
    d.apply(
        &DataEdit::SetFields {
            fields,
            drop: Default::default(),
        },
        &me(),
        None,
    )
    .unwrap();
    let finder = finder();
    let w = prepared(&d, &finder, WorkflowSetup::default());
    let proposal = propose(
        &d,
        &w,
        vec![rule(
            json!({"output": "count", "becomes": {"as": "field", "field": "parts"}}),
        )],
    );
    assert_eq!(proposal.values, 2);
    d.apply(proposal.edit.as_ref().unwrap(), &me(), None)
        .unwrap();
    let value = |i: usize| d.draft().get(&ids[i]).unwrap().metadata["parts"].clone();
    assert_eq!(
        (value(0), value(1)),
        (FieldValue::Integer(1), FieldValue::Integer(0))
    );
}

#[test]
fn a_failed_run_is_a_problem_and_replaces_nothing() {
    let root = folder("failed");
    let mut d = create(&root);
    let ids = add_pictures(&mut d, &[&[(10, 20, 30)]]);
    let finder = finder();
    let rules = vec![rule(
        json!({"output": "blobs", "becomes": {"as": "annotations", "class": "scratch"}}),
    )];
    let w = prepared(&d, &finder, WorkflowSetup::default());
    let proposal = propose(&d, &w, rules.clone());
    d.apply(proposal.edit.as_ref().unwrap(), &me(), None)
        .unwrap();
    // A level that the node refuses.
    let setup: WorkflowSetup = serde_json::from_value(json!({"inputs": {
        "image": {"from": "image"}, "level": {"from": "value", "value": 9000},
    }}))
    .unwrap();
    let broken = propose(&d, &prepared(&d, &finder, setup), rules);
    assert_eq!(broken.problem_counts["invalid-result"], 1, "{broken:?}");
    assert_eq!((broken.annotations, broken.replaced), (0, 0));
    assert!(broken.edit.is_none());
    assert_eq!(d.draft().get(&ids[0]).unwrap().annotations.len(), 1);
}

#[test]
fn locked_samples_are_left_alone_and_rules_are_checked() {
    let root = folder("locked-proposals");
    let mut d = create(&root);
    let ids = add_pictures(&mut d, &[&[(10, 20, 30)], &[(1, 1, 9)]]);
    d.apply(
        &DataEdit::Batch {
            summary: "lock".into(),
            edits: vec![
                DataEdit::SetPartition {
                    samples: Selection::from(&ids[0]),
                    partition: Some("test".into()),
                },
                DataEdit::LockPartition {
                    partition: "test".into(),
                    locked: true,
                    reason: "held out".into(),
                },
            ],
        },
        &me(),
        None,
    )
    .unwrap();
    let finder = finder();
    let w = prepared(&d, &finder, WorkflowSetup::default());
    let proposal = propose(
        &d,
        &w,
        vec![rule(
            json!({"output": "blobs", "becomes": {"as": "annotations", "class": "scratch"}}),
        )],
    );
    assert_eq!((proposal.locked, proposal.samples), (1, 1));
    d.apply(proposal.edit.as_ref().unwrap(), &bot(), None)
        .unwrap();
    for (bad, code) in [
        (
            json!({"output": "nothing", "becomes": {"as": "annotations"}}),
            "unknown-output",
        ),
        (
            json!({"output": "blobs", "becomes": {"as": "annotations", "class": "dent"}}),
            "unknown-class",
        ),
        (
            json!({"output": "blobs", "becomes": {"as": "annotations", "class": "scratch", "type": "core.int"}}),
            "invalid-rule",
        ),
        (
            json!({"output": "count", "becomes": {"as": "field", "field": "weight"}}),
            "unknown-field",
        ),
    ] {
        let e = w.check_rules(&[rule(bad)], d.draft().header()).unwrap_err();
        assert_eq!(e.code, code);
    }
}

/// Bright pixels inside the box a person draws: a small assistant that
/// works with what a person points at.
fn assistant() -> WorkflowSource {
    workflow(json!({
        "format": "openvision.workflow", "format_version": 5, "name": "Bright in box",
        "inputs": {
            "image": {"type": "core.image"},
            "box": {"type": {"type": "core.optional", "args": ["std.rectangle"]}},
        },
        "outputs": {"mask": {"type": "core.image", "source": {"node": "mask", "port": "image"}}},
        "nodes": {
            "box": {"type": "std.optional.require", "type_version": 1, "inputs": {"optional": {"input": "box"}}},
            "crop": {"type": "std.image.crop", "type_version": 1, "inputs": {"image": {"input": "image"}, "rectangle": {"connection": {"node": "box", "port": "value"}}}},
            "mask": {"type": "std.image.threshold", "type_version": 1, "inputs": {"image": {"connection": {"node": "crop", "port": "image"}}, "threshold": {"const": 100}}},
        },
    }))
}

#[test]
fn an_assistant_suggests_what_is_in_the_box_and_stores_nothing() {
    let root = folder("assist");
    let mut d = create(&root);
    let ids = add_pictures(&mut d, &[&[(10, 20, 30), (70, 40, 8)]]);
    let setup: WorkflowSetup = serde_json::from_value(
        json!({"inputs": {"image": {"from": "image"}, "box": {"from": "box"}}}),
    )
    .unwrap();
    let w = prepared(&d, &assistant(), setup);
    let mut request = AssistRequest {
        sample: ids[0].clone(),
        prompts: Prompts {
            corners: Some([[90.0, 60.0], [65.0, 35.0]]),
            ..Prompts::default()
        },
        rules: vec![rule(
            json!({"output": "mask", "becomes": {"as": "annotations", "class": "scratch", "type": "std.mask"}}),
        )],
    };
    let suggestion = unwatched(|watch| d.draft().assist(&w, &request, watch)).unwrap();
    assert_eq!(suggestion.problems, vec![]);
    let [a] = suggestion.annotations.as_slice() else {
        panic!()
    };
    let shapes = Shapes::new(d.registry());
    // The crop's pixels lie where they are in the whole picture.
    let mask = shapes.mask(a.geometry.as_ref().unwrap(), 120, 90).unwrap();
    assert_eq!((mask.area(), mask.bounds()), (64, Some([70, 40, 78, 48])));
    assert!(d.draft().get(&ids[0]).unwrap().annotations.is_empty());
    // A person keeps it: still a proposal until they accept it.
    let keep = DataEdit::Annotate {
        sample: ids[0].clone(),
        annotations: suggestion.annotations.clone(),
    };
    d.apply(&keep, &me(), None).unwrap();
    assert_eq!(
        d.draft().get(&ids[0]).unwrap().annotations[0].state,
        ReviewState::Proposed
    );
    // Points are not read by this assistant: it says so.
    request.prompts.positive = vec![[74.0, 44.0]];
    let e = unwatched(|watch| d.draft().assist(&w, &request, watch)).unwrap_err();
    assert_eq!(e.code, "prompt-not-supported");
}

#[test]
fn annotations_follow_a_matrix_to_other_images() {
    let root = folder("propagate");
    let mut d = create(&root);
    let ids = add_pictures(&mut d, &[&[(10, 20, 30)], &[(60, 20, 30)], &[]]);
    d.apply(
        &DataEdit::Annotate {
            sample: ids[0].clone(),
            annotations: vec![
                scratch(rectangle(25.0, 35.0, 30.0, 30.0)),
                scratch(rectangle(90.0, 35.0, 20.0, 10.0)),
            ],
        },
        &me(),
        None,
    )
    .unwrap();
    let request = PropagateRequest {
        from: ids[0].clone(),
        annotations: vec![],
        to: Condition::listed([ids[1].clone()]).into(),
        carrier: Carrier::Matrix {
            matrix: [1., 0., 50., 0., 1., 0., 0., 0., 1.],
        },
        minimum_visible: None,
    };
    let registry = d.registry().clone();
    let proposal = unwatched(|w| {
        d.draft()
            .propagate(Shapes::new(&registry), None, &request, w)
    })
    .unwrap();
    // The second one leaves the picture.
    assert_eq!((proposal.annotations, proposal.left_out), (1, 1));
    d.apply(proposal.edit.as_ref().unwrap(), &me(), None)
        .unwrap();
    let sample = d.draft().get(&ids[1]).unwrap();
    let a = &sample.annotations[0];
    assert_near(bounds(&d, a), [60.0, 20.0, 90.0, 50.0]);
    assert_eq!(
        (a.source, a.state),
        (Source::Propagation, ReviewState::Proposed)
    );
    let p = a.provenance.as_ref().unwrap();
    assert_eq!(p.from_sample.as_ref(), Some(&ids[0]));
    assert_eq!(p.transformation.unwrap()[2], 50.0);
    assert_eq!(sample.truth().count(), 0);
}

/// Finds how far the one bright thing moved from the source image.
fn tracker() -> WorkflowSource {
    let blobs = |image: &str| json!({"type": "std.segment.blobs", "type_version": 1, "inputs": {"labels": {"connection": {"node": image, "port": "image"}}}});
    let mask = |input: &str| json!({"type": "std.image.threshold", "type_version": 1, "inputs": {"image": {"input": input}, "threshold": {"const": 100}}});
    workflow(json!({
        "format": "openvision.workflow", "format_version": 5, "name": "Tracker",
        "inputs": {"image": {"type": "core.image"}, "source": {"type": "core.image"}},
        "outputs": {"motion": {"type": "std.transform2d", "source": {"node": "motion", "port": "value"}}},
        "nodes": {
            "a": mask("source"), "b": mask("image"),
            "blobs_a": blobs("a"), "blobs_b": blobs("b"),
            "motion": {"type": "std.transform2d.make", "type_version": 1, "inputs": {
                "from": {"const": "source"}, "to": {"const": "image"},
                "x": {"expression": "$blobs_b.blobs[0].centroid.x - $blobs_a.blobs[0].centroid.x"},
                "y": {"expression": "$blobs_b.blobs[0].centroid.y - $blobs_a.blobs[0].centroid.y"},
            }},
        },
    }))
}

#[test]
fn a_workflow_finds_the_motion_and_says_where_it_cannot() {
    let root = folder("track");
    let mut d = create(&root);
    let ids = add_pictures(&mut d, &[&[(10, 20, 30)], &[(63, 31, 30)], &[]]);
    d.apply(
        &DataEdit::Annotate {
            sample: ids[0].clone(),
            annotations: vec![scratch(rectangle(25.0, 35.0, 30.0, 30.0))],
        },
        &me(),
        None,
    )
    .unwrap();
    let setup: WorkflowSetup = serde_json::from_value(
        json!({"inputs": {"image": {"from": "image"}, "source": {"from": "source_image"}}}),
    )
    .unwrap();
    let w = prepared(&d, &tracker(), setup);
    let request = PropagateRequest {
        from: ids[0].clone(),
        annotations: vec![],
        to: Query::default(),
        carrier: Carrier::Workflow {
            output: InterfaceId::new("motion").unwrap(),
            inverse: false,
            score: None,
            minimum_score: None,
        },
        minimum_visible: None,
    };
    let registry = d.registry().clone();
    let proposal = unwatched(|watch| {
        d.draft()
            .propagate(Shapes::new(&registry), Some(&w), &request, watch)
    })
    .unwrap();
    assert_eq!(proposal.annotations, 1, "{proposal:?}");
    // The empty picture has nothing to follow: a problem, no annotation.
    assert_eq!(proposal.problem_counts["invalid-result"], 1);
    d.apply(proposal.edit.as_ref().unwrap(), &me(), None)
        .unwrap();
    let sample = d.draft().get(&ids[1]).unwrap();
    assert_near(bounds(&d, &sample.annotations[0]), [63.0, 31.0, 93.0, 61.0]);
    assert!(d.draft().get(&ids[2]).unwrap().annotations.is_empty());
    let p = sample.annotations[0].provenance.as_ref().unwrap();
    assert_eq!(p.resources[0].name, "Tracker");
}

#[test]
fn a_thumbnail_is_small_and_kept() {
    let root = folder("thumbnail");
    let mut d = create(&root);
    let ids = add_pictures(&mut d, &[&[(60, 0, 60)]]);
    let draft = d.draft();
    let image = draft.get(&ids[0]).unwrap().images[0].clone();
    let bytes = draft.reader().thumbnail(&image, 60).unwrap();
    let small = image::load_from_memory(&bytes).unwrap().to_luma8();
    assert_eq!((small.width(), small.height()), (64, 48));
    assert_eq!(
        (small.get_pixel(10, 10)[0], small.get_pixel(50, 10)[0]),
        (10, 200)
    );
    // The second time nothing is decoded.
    std::fs::remove_file(draft.reader().image_file(&image).unwrap()).unwrap();
    assert_eq!(draft.reader().thumbnail(&image, 64).unwrap(), bytes);
}

#[test]
fn a_changed_image_reaches_a_workflow_that_reads_files() {
    let root = folder("changed-file");
    let mut d = create(&root);
    let ids = add_pictures(&mut d, &[&[(10, 20, 30)], &[(10, 20, 30), (70, 20, 30)]]);
    let source = workflow(json!({
        "format": "openvision.workflow", "format_version": 5, "name": "From a file",
        "inputs": {"file": {"type": "core.string"}},
        "outputs": {
            "image": {"type": "core.image", "source": {"node": "load", "port": "image"}},
        },
        "nodes": {"load": {"type": "std.image.load", "type_version": 1, "inputs": {"path": {"input": "file"}}}},
    }));
    let setup = serde_json::from_value(json!({"inputs": {"file": {"from": "image"}}})).unwrap();
    let w = prepared(&d, &source, setup);
    let state = d.draft();
    let seen = unwatched(|watch| {
        w.each_varied(
            state.reader(),
            &ids,
            watch,
            |id| state.get(id),
            |_, image| {
                let dark: Vec<u8> = image.data().iter().map(|v| v / 2).collect();
                Ok(
                    ov_core::Image::from_vec(image.width(), image.height(), image.format(), dark)
                        .unwrap(),
                )
            },
            |_, run| {
                let (_, run) = run.unwrap();
                let ov_core::Value::Image(image) =
                    run.output(&InterfaceId::new("image").unwrap()).unwrap()
                else {
                    panic!("no image");
                };
                image.data().iter().copied().max().unwrap()
            },
        )
    })
    .unwrap();
    assert_eq!(seen, [100, 100], "half as bright");
    let mine = format!("openvision-{}-", std::process::id());
    let left = std::fs::read_dir(std::env::temp_dir())
        .unwrap()
        .filter(|f| {
            let name = f.as_ref().unwrap().file_name();
            name.to_string_lossy().starts_with(&mine)
        })
        .count();
    assert_eq!(left, 0, "files for one run are removed after it");
}

#[test]
fn a_workflow_runs_on_the_samples_a_query_finds_but_not_on_a_locked_partition() {
    let root = folder("run-samples");
    let mut d = create(&root);
    let ids = add_pictures(&mut d, &[&[(10, 20, 30), (70, 40, 8)], &[], &[(5, 5, 10)]]);
    let finder = finder();
    let w = prepared(&d, &finder, WorkflowSetup::default());
    let request: SampleRunsRequest =
        serde_json::from_value(json!({"outputs": ["count", "pixels"]})).unwrap();
    let runs = unwatched(|watch| d.draft().run_samples(&w, &request, watch)).unwrap();
    assert_eq!((runs.samples, runs.completed, runs.failed), (3, 3, 0));
    let count = &runs.outputs[&InterfaceId::new("count").unwrap()];
    assert_eq!(
        (count.valid, count.min, count.max),
        (3, Some(0.0), Some(2.0))
    );
    assert_eq!(count.mean, Some(1.0));
    assert_eq!(runs.runs[0].sample, ids[0]);
    assert_eq!(runs.runs[0].outputs["count"], json!(2));
    assert_eq!(runs.runs[0].outputs["pixels"]["width"], json!(120));
    assert!(runs.median_ms.is_some());

    let limited: SampleRunsRequest = serde_json::from_value(json!({"limit": 1})).unwrap();
    let runs = unwatched(|watch| d.draft().run_samples(&w, &limited, watch)).unwrap();
    assert_eq!((runs.samples, runs.beyond_limit), (1, 2));
    let wrong: SampleRunsRequest = serde_json::from_value(json!({"outputs": ["nothing"]})).unwrap();
    let e = unwatched(|watch| d.draft().run_samples(&w, &wrong, watch)).unwrap_err();
    assert_eq!(e.code, "unknown-output");

    // A locked partition is never run.
    for e in [
        DataEdit::SetPartition {
            samples: (&ids[0]).into(),
            partition: Some("test".into()),
        },
        DataEdit::LockPartition {
            partition: "test".into(),
            locked: true,
            reason: "final evaluation".into(),
        },
    ] {
        d.apply(&e, &me(), None).unwrap();
    }
    let runs = unwatched(|watch| d.draft().run_samples(&w, &request, watch)).unwrap();
    assert_eq!((runs.samples, runs.locked), (2, 1));
    assert!(runs.runs.iter().all(|r| r.sample != ids[0]));
}
