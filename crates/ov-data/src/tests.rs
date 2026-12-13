//! The dataset service as its users see it.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use ov_core::Mask;
use ov_core::data::{
    Annotation, AnnotationId, FieldValue, MeasurementKind, MeasurementReference, ReviewState,
    SampleId, Shapes, Source,
};

use crate::testing::{add, bot, create, folder, me, rectangle, registry, schema, scratch};
use crate::{
    AnnotationChange, AnnotationFilter, CheckRequest, ClassMigration, Condition, DataEdit, Dataset,
    MaskOperation, NewAnnotation, PageRequest, Query, Selection, Sort, Status, ValueTest,
    unwatched,
};

fn edit(dataset: &mut Dataset, edit: DataEdit) -> crate::Applied {
    dataset.apply(&edit, &me(), None).unwrap()
}

fn fails(dataset: &mut Dataset, edit: DataEdit) -> String {
    dataset.apply(&edit, &me(), None).unwrap_err().code
}

fn annotate(sample: &SampleId, new: NewAnnotation) -> DataEdit {
    DataEdit::Annotate {
        sample: sample.clone(),
        annotations: vec![new],
    }
}

fn change(sample: &SampleId, id: &AnnotationId, change: AnnotationChange) -> DataEdit {
    DataEdit::Change {
        sample: sample.clone(),
        annotations: vec![id.clone()],
        change,
    }
}

fn mask(dataset: &Dataset, a: &Annotation) -> Mask {
    Shapes::new(dataset.registry())
        .mask(a.geometry.as_ref().unwrap(), 100, 80)
        .unwrap()
}

fn find(dataset: &Dataset, condition: Condition) -> Vec<String> {
    unwatched(|w| dataset.draft().select(&condition.into(), w))
        .unwrap()
        .into_iter()
        .map(|id| id.0)
        .collect()
}

#[test]
fn a_dataset_is_read_again_as_it_was_left() {
    let root = folder("reopen");
    let mut d = create(&root);
    let ids = add(&mut d, 3);
    edit(
        &mut d,
        annotate(&ids[1], scratch(rectangle(50., 40., 20., 10.))),
    );
    edit(
        &mut d,
        DataEdit::RemoveSamples {
            samples: (&ids[0]).into(),
        },
    );
    let again = Dataset::open(&root.join("dataset.ovset.json"), registry()).unwrap();
    assert_eq!(again.id(), d.id());
    assert_eq!((again.draft().len(), again.revision()), (2, d.revision()));
    assert_eq!(
        again.draft().get(&ids[1]).unwrap(),
        d.draft().get(&ids[1]).unwrap()
    );
    assert!(again.draft().get(&ids[0]).is_err());
    // Undo goes on after reading, and numbers are not given again.
    let mut again = again;
    again.undo(&me()).unwrap();
    assert_eq!(again.draft().len(), 3);
    again.undo(&me()).unwrap();
    assert!(again.draft().get(&ids[1]).unwrap().annotations.is_empty());
    let next = edit(
        &mut again,
        annotate(&ids[1], scratch(rectangle(50., 40., 2., 2.))),
    );
    assert_eq!(next.annotations, [AnnotationId::numbered(2)]);
    assert_eq!(again.redo(&me()).unwrap_err().code, "nothing-to-redo");
}

#[test]
fn a_version_never_changes_and_shares_what_is_the_same() {
    let root = folder("versions");
    let mut d = create(&root);
    let ids = add(&mut d, 600);
    let v1 = unwatched(|w| d.seal("first", &me(), w)).unwrap();
    assert_eq!(
        (v1.id.as_str(), v1.samples, v1.parent),
        ("v0001", 600, None)
    );
    assert_eq!(
        unwatched(|w| d.seal("again", &me(), w)).unwrap_err().code,
        "nothing-to-freeze"
    );
    edit(
        &mut d,
        annotate(&ids[0], scratch(rectangle(50., 40., 20., 10.))),
    );
    edit(
        &mut d,
        DataEdit::Rename {
            sample: ids[1].clone(),
            name: "other".into(),
        },
    );
    let v2 = unwatched(|w| d.seal("second", &me(), w)).unwrap();
    assert_eq!((v2.parent.as_deref(), v2.annotations), (Some("v0001"), 1));
    let (one, two) = (d.version("v0001").unwrap(), d.version("v0002").unwrap());
    assert!(one.get(&ids[0]).unwrap().annotations.is_empty());
    assert_eq!(one.get(&ids[1]).unwrap().name, "plate 1");
    assert_eq!(two.get(&ids[0]).unwrap().annotations.len(), 1);
    // 600 samples are two shards; the second is stored once.
    assert_ne!(one.shards[0], two.shards[0]);
    assert_eq!(one.shards[1], two.shards[1]);
    // The history names who did what and in which version it went.
    let told = d.history(&ids[0]).unwrap();
    let told: Vec<_> = told
        .iter()
        .map(|c| (c.version.as_deref().unwrap(), c.by.name.as_str()))
        .collect();
    assert_eq!(told, [("v0001", "Ada"), ("v0002", "Ada")]);
}

#[test]
fn a_damaged_version_is_noticed() {
    let root = folder("damage");
    let mut d = create(&root);
    add(&mut d, 2);
    let v1 = unwatched(|w| d.seal("first", &me(), w)).unwrap();
    let file = root
        .join("objects")
        .join(&v1.manifest[..2])
        .join(format!("{}.json", v1.manifest));
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replace("Plates", "Plants")).unwrap();
    assert_eq!(d.version("v0001").unwrap_err().code, "resource-corrupted");
}

#[test]
fn a_draft_can_begin_again_and_a_version_can_branch() {
    let root = folder("branch");
    let mut d = create(&root.join("a"));
    let ids = add(&mut d, 3);
    unwatched(|w| d.seal("first", &me(), w)).unwrap();
    edit(
        &mut d,
        DataEdit::RemoveSamples {
            samples: Selection::Samples(ids.clone()),
        },
    );
    let last = add(&mut d, 1);
    assert_eq!(
        d.restart_from("v0001", false, &me()).unwrap_err().code,
        "draft-changed"
    );
    d.restart_from("v0001", true, &me()).unwrap();
    assert_eq!(d.draft().len(), 3);
    // The number of the discarded sample is not given again.
    assert!(add(&mut d, 1)[0] > last[0]);

    let mut b = d.branch("v0001", &root.join("b"), "Branch").unwrap();
    assert_ne!(b.id(), d.id());
    let from = b.main().branched_from.clone().unwrap();
    assert_eq!(from.version.unwrap(), format!("{}/v0001", d.id()));
    let sample = b.draft().get(&ids[2]).unwrap();
    b.draft().reader().verify_image(&sample.images[0]).unwrap();
    edit(
        &mut b,
        DataEdit::RemoveSamples {
            samples: (&ids[0]).into(),
        },
    );
    assert_eq!((b.draft().len(), d.draft().len()), (2, 4));
}

#[test]
fn another_program_is_not_overwritten() {
    let root = folder("outside");
    let mut a = create(&root);
    let ids = add(&mut a, 2);
    let mut b = Dataset::open(&root, registry()).unwrap();
    let rename = |name: &str| DataEdit::Rename {
        sample: ids[0].clone(),
        name: name.into(),
    };
    edit(&mut a, rename("from a"));
    assert_eq!(fails(&mut b, rename("from b")), "externally-changed");
    assert_eq!(b.draft().get(&ids[0]).unwrap().name, "from a");
    edit(&mut b, rename("from b"));
    assert!(a.refresh().unwrap());
    assert_eq!(a.draft().get(&ids[0]).unwrap().name, "from b");
    let old = a.revision() - 1;
    let stale = a.apply(&rename("late"), &me(), Some(old));
    assert_eq!(stale.unwrap_err().code, "revision-conflict");
    // A line a crash cut short is not a change.
    let journal = root.join("draft").join("journal.jsonl");
    let mut text = std::fs::read(&journal).unwrap();
    text.extend_from_slice(b"{\"kind\":\"change\",\"at\":");
    std::fs::write(&journal, text).unwrap();
    let mut c = Dataset::open(&root, registry()).unwrap();
    assert_eq!(c.notices.len(), 1);
    edit(&mut c, rename("after the crash"));
    let d = Dataset::open(&root, registry()).unwrap();
    assert!(d.notices.is_empty());
    assert_eq!(d.draft().get(&ids[0]).unwrap().name, "after the crash");
}

#[test]
fn a_change_happens_completely_or_not_at_all() {
    let root = folder("whole");
    let mut d = create(&root);
    let ids = add(&mut d, 4);
    let before = d.revision();
    let mut some = ids.clone();
    some.push("s009999".into());
    let set = |samples: Vec<SampleId>, value: f64| DataEdit::SetField {
        samples: Selection::Samples(samples),
        field: "exposure".into(),
        value: Some(value.into()),
    };
    assert_eq!(fails(&mut d, set(some, 5.0)), "unknown-sample");
    assert_eq!(fails(&mut d, set(ids.clone(), 5000.0)), "invalid-value");
    assert_eq!(d.revision(), before);
    assert!(d.draft().get(&ids[0]).unwrap().metadata.is_empty());
    // A preview says the same and changes nothing.
    let tried = d.preview(&set(ids.clone(), 5.0), &me()).unwrap();
    assert_eq!((tried.samples.len(), d.revision()), (4, before));
    let done = edit(&mut d, set(ids.clone(), 5.0));
    assert_eq!(done.summary, "set Exposure of 4 samples");
    // Setting what is there is no change.
    let same = edit(&mut d, set(ids.clone(), 5.0));
    assert_eq!(same.revision, done.revision);
    d.undo(&me()).unwrap();
    assert!(d.draft().get(&ids[3]).unwrap().metadata.is_empty());
    d.redo(&me()).unwrap();
    assert_eq!(
        d.draft().get(&ids[3]).unwrap().metadata["exposure"],
        5.0.into()
    );
}

#[test]
fn samples_are_found_by_what_is_known_of_them() {
    let root = folder("query");
    let mut d = create(&root);
    let ids = add(&mut d, 12);
    let one = |i: usize| Selection::from(&ids[i]);
    let set = |i: usize, field: &str, value: FieldValue| DataEdit::SetField {
        samples: one(i),
        field: field.into(),
        value: Some(value),
    };
    let unknown = FieldValue::Unknown {
        unknown: "no log".into(),
    };
    let label = |i: usize, class: &str| DataEdit::Label {
        samples: one(i),
        class: class.into(),
        present: true,
    };
    edit(
        &mut d,
        DataEdit::Batch {
            summary: "describe".into(),
            edits: vec![
                set(0, "exposure", 3.0.into()),
                set(1, "exposure", 8i64.into()),
                set(2, "exposure", unknown),
                set(1, "camera", "left".into()),
                DataEdit::Tag {
                    samples: Selection::Samples(ids[..3].to_vec()),
                    add: vec!["night".into()],
                    remove: vec![],
                },
                label(0, "good"),
                label(1, "bad"),
                annotate(&ids[1], scratch(rectangle(50., 40., 20., 10.))),
            ],
        },
    );
    let field = |value| Condition::Field {
        field: "exposure".into(),
        value,
    };
    let between = field(ValueTest::Between {
        minimum: Some(5.0),
        maximum: None,
    });
    assert_eq!(find(&d, between.clone()), ["s000002"]);
    assert_eq!(find(&d, field(ValueTest::Unknown)), ["s000003"]);
    assert_eq!(find(&d, field(ValueTest::Missing)).len(), 9);
    let night = Condition::Tag {
        tag: "night".into(),
    };
    let not = Condition::Not {
        of: Box::new(between),
    };
    assert_eq!(
        find(
            &d,
            Condition::All {
                of: vec![night, not]
            }
        ),
        ["s000001", "s000003"]
    );
    // A defect is also a scratch, which is a kind of one.
    let defects = Condition::Annotations {
        filter: AnnotationFilter {
            class: Some("defect".into()),
            truth: Some(true),
            ..AnnotationFilter::default()
        },
        minimum: None,
        maximum: None,
    };
    assert_eq!(find(&d, defects), ["s000002"]);
    let open = Condition::Status {
        status: Status::Unannotated,
    };
    assert_eq!(find(&d, open).len(), 10);

    let page = |request: &PageRequest| unwatched(|w| d.draft().page(request, w)).unwrap();
    let sorted = page(&PageRequest {
        sort: vec![Sort {
            by: "field:exposure".into(),
            descending: true,
        }],
        limit: Some(3),
        ..PageRequest::default()
    });
    let names: Vec<_> = sorted.rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(
        (names, sorted.total),
        (vec!["plate 1", "plate 0", "plate 2"], 12)
    );
    let by_name = page(&PageRequest {
        sort: vec![Sort {
            by: "name".into(),
            descending: false,
        }],
        offset: 9,
        ..PageRequest::default()
    });
    assert_eq!(by_name.rows[0].name, "plate 9");
    let grouped = page(&PageRequest {
        group_by: Some("class".into()),
        in_group: Some(Some("bad".into())),
        ..PageRequest::default()
    });
    let groups: BTreeMap<_, _> = grouped
        .groups
        .iter()
        .map(|g| (g.value.as_deref(), g.samples))
        .collect();
    assert_eq!(
        groups,
        [
            (None, 10),
            (Some("bad"), 1),
            (Some("good"), 1),
            (Some("scratch"), 1)
        ]
        .into()
    );
    assert_eq!((grouped.total, grouped.rows[0].id.as_str()), (1, "s000002"));
    // The same samples as a condition, also of the group without a value.
    let in_group = |value: Option<&str>| Condition::Grouped {
        by: "class".into(),
        value: value.map(Into::into),
    };
    assert_eq!(find(&d, in_group(Some("bad"))), ["s000002"]);
    assert_eq!(find(&d, in_group(None)).len(), 10);

    // The same from a version, with and without its index, as from the draft.
    unwatched(|w| d.seal("first", &me(), w)).unwrap();
    let again = find(&d, field(ValueTest::Known));
    assert_eq!(again, ["s000001", "s000002"]);
    std::fs::remove_dir_all(root.join("cache")).unwrap();
    let fresh = Dataset::open(&root, registry()).unwrap();
    assert_eq!(find(&fresh, field(ValueTest::Known)), again);
}

#[test]
fn a_locked_partition_stays_as_it_is() {
    let root = folder("lock");
    let mut d = create(&root);
    let ids = add(&mut d, 2);
    let assign = |i: usize, p: Option<&str>| DataEdit::SetPartition {
        samples: (&ids[i]).into(),
        partition: p.map(Into::into),
    };
    let lock = |locked| DataEdit::LockPartition {
        partition: "test".into(),
        locked,
        reason: "final evaluation".into(),
    };
    edit(&mut d, assign(0, Some("test")));
    edit(&mut d, lock(true));
    assert_eq!(fails(&mut d, assign(0, None)), "partition-locked");
    assert_eq!(fails(&mut d, assign(1, Some("test"))), "partition-locked");
    let new = annotate(&ids[0], scratch(rectangle(50., 40., 20., 10.)));
    assert_eq!(fails(&mut d, new.clone()), "partition-locked");
    // Undo does not open it by the back door.
    d.undo(&me()).unwrap();
    assert!(d.draft().header().partition("test").unwrap().locked);
    assert_eq!(d.undo(&me()).unwrap_err().code, "partition-locked");
    assert_eq!(
        d.apply(&lock(false), &bot(), None).unwrap_err().code,
        "person-required"
    );
    edit(&mut d, lock(false));
    edit(&mut d, new);
    let told = &d.draft().header().partition("test").unwrap().locks.clone();
    let told: Vec<_> = told.iter().map(|l| (l.locked, l.by.as_str())).collect();
    assert_eq!(told, [(true, "Ada"), (false, "Ada")]);
}

#[test]
fn a_program_proposes_and_a_person_decides() {
    let root = folder("agent");
    let mut d = create(&root);
    let ids = add(&mut d, 1);
    let sample = &ids[0];
    let mine = edit(
        &mut d,
        annotate(sample, scratch(rectangle(50., 40., 20., 10.))),
    )
    .annotations
    .remove(0);
    let agent = |d: &mut Dataset, e: &DataEdit| d.apply(e, &bot(), None);
    let move_it = change(
        sample,
        &mine,
        AnnotationChange::Transform {
            matrix: [1., 0., 5., 0., 1., 0., 0., 0., 1.],
        },
    );
    for refused in [
        move_it.clone(),
        DataEdit::RemoveAnnotations {
            sample: sample.clone(),
            annotations: vec![mine.clone()],
        },
        DataEdit::RemoveSamples {
            samples: sample.into(),
        },
        DataEdit::SetState {
            samples: sample.into(),
            state: Some(ReviewState::Accepted),
        },
    ] {
        let code = agent(&mut d, &refused).unwrap_err().code;
        assert_eq!(code, "person-required", "{refused:?}");
    }
    // Claiming to be a person does not help.
    let mut new = scratch(rectangle(20., 20., 10., 10.));
    new.source = Some(Source::Human);
    new.score = Some(0.9);
    let id = agent(&mut d, &annotate(sample, new))
        .unwrap()
        .annotations
        .remove(0);
    let get = |d: &Dataset| {
        d.draft()
            .get(sample)
            .unwrap()
            .annotation(&id)
            .unwrap()
            .clone()
    };
    assert_eq!(
        (get(&d).source, get(&d).state),
        (Source::Model, ReviewState::Proposed)
    );
    let accept = DataEdit::Review {
        sample: sample.clone(),
        annotations: vec![id.clone()],
        state: ReviewState::Accepted,
        note: "checked".into(),
    };
    assert_eq!(agent(&mut d, &accept).unwrap_err().code, "person-required");
    // A person corrects it: where it came from stays.
    edit(
        &mut d,
        change(
            sample,
            &id,
            AnnotationChange::Handle {
                handle: "center".into(),
                to: [30., 20.],
            },
        ),
    );
    assert!(!get(&d).is_truth() && get(&d).corrected());
    edit(&mut d, accept);
    let a = get(&d);
    assert!(a.is_truth() && a.source == Source::Model && a.notes[0].text == "checked");
    let proposed = a.provenance.unwrap().proposed.unwrap();
    assert_eq!(proposed, rectangle(20., 20., 10., 10.).canonical(&d));
    edit(&mut d, move_it);
}

trait Canonical {
    fn canonical(&self, d: &Dataset) -> Self;
}

impl Canonical for ov_core::data::Geometry {
    fn canonical(&self, d: &Dataset) -> Self {
        let shapes = Shapes::new(d.registry());
        shapes.geometry(&shapes.value(self).unwrap()).unwrap()
    }
}

#[test]
fn a_label_as_proposed_is_confirmed_by_a_person_and_by_no_agent() {
    let root = folder("label");
    let mut d = create(&root);
    let sample = add(&mut d, 1).remove(0);
    let mut new = NewAnnotation {
        class: "good".into(),
        source: Some(Source::Model),
        score: Some(0.8),
        ..NewAnnotation::default()
    };
    new.geometry = None;
    d.apply(&annotate(&sample, new), &bot(), None).unwrap();
    let label = DataEdit::Label {
        samples: (&sample).into(),
        class: "good".into(),
        present: true,
    };
    let states = |d: &Dataset| -> Vec<(ReviewState, Source)> {
        let s = d.draft().get(&sample).unwrap();
        s.annotations.iter().map(|a| (a.state, a.source)).collect()
    };
    let proposed = (ReviewState::Proposed, Source::Model);
    d.apply(&label, &bot(), None).unwrap();
    let after = states(&d);
    assert!(after.iter().all(|(s, _)| *s == ReviewState::Proposed));
    assert_eq!(after[0], proposed);
    // The person's choice confirms what is there; it adds no second label.
    d.apply(&label, &me(), None).unwrap();
    assert!(states(&d).contains(&(ReviewState::Accepted, Source::Model)));
    assert_eq!(states(&d).len(), after.len());
}

#[test]
fn proposals_are_decided_on_by_stated_criteria() {
    let root = folder("bulk");
    let mut d = create(&root);
    let ids = add(&mut d, 2);
    for (i, score) in [0.2, 0.6, 0.9].into_iter().enumerate() {
        let mut new = scratch(rectangle(20. + 10. * i as f64, 20., 6., 6.));
        (new.source, new.score) = (Some(Source::Classical), Some(score));
        edit(&mut d, annotate(&ids[i % 2], new));
    }
    let all = || Selection::Found {
        query: Query::default(),
    };
    let decide = |minimum, maximum, state| DataEdit::ReviewProposals {
        samples: all(),
        class: None,
        source: Some(Source::Classical),
        minimum_score: minimum,
        maximum_score: maximum,
        state,
        note: "by score".into(),
    };
    let done = edit(&mut d, decide(Some(0.5), None, ReviewState::Accepted));
    assert_eq!(done.summary, "accept 2 proposals");
    edit(&mut d, decide(None, Some(0.5), ReviewState::Rejected));
    let mut states = Vec::new();
    for id in &ids {
        for a in &d.draft().get(id).unwrap().annotations {
            states.push((a.score.unwrap(), a.is_truth()));
        }
    }
    states.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(states, [(0.2, false), (0.6, true), (0.9, true)]);
}

#[test]
fn masks_are_painted_filled_and_kept_apart() {
    let root = folder("masks");
    let mut d = create(&root);
    let ids = add(&mut d, 1);
    let s = &ids[0];
    let draw = |class: &str, path: Vec<[f64; 2]>, exclusive| DataEdit::DrawMask {
        sample: s.clone(),
        class: class.into(),
        path,
        radius: 5.0,
        exclusive,
        image: None,
    };
    // Two instances may share pixels, and each keeps its own.
    let a =
        edit(&mut d, draw("scratch", vec![[20., 20.], [60., 20.]], false)).annotations[0].clone();
    let b =
        edit(&mut d, draw("scratch", vec![[40., 10.], [40., 40.]], false)).annotations[0].clone();
    let get =
        |d: &Dataset, id: &AnnotationId| mask(d, d.draft().get(s).unwrap().annotation(id).unwrap());
    let shared = get(&d, &a).intersection_area(&get(&d, &b)).unwrap();
    assert!(shared > 60, "{shared}");
    // Two areas may not: what the second takes, the first loses.
    let c = edit(&mut d, draw("solder", vec![[20., 60.], [60., 60.]], true)).annotations[0].clone();
    let before = get(&d, &c).area();
    let e = edit(&mut d, draw("board", vec![[40., 60.]], true)).annotations[0].clone();
    assert_eq!(get(&d, &c).area() + get(&d, &e).area(), before);
    assert_eq!(get(&d, &a).intersection_area(&get(&d, &b)).unwrap(), shared);
    // One undo takes back the stroke on both.
    d.undo(&me()).unwrap();
    assert_eq!(get(&d, &c).area(), before);

    let brush = |path: Vec<[f64; 2]>, erase| AnnotationChange::Paint {
        path,
        radius: 2.0,
        erase,
        exclusive: false,
    };
    // A ring, its inside filled, a hole punched, the hole flooded.
    let ring = vec![[70., 50.], [90., 50.], [90., 70.], [70., 70.], [70., 50.]];
    edit(&mut d, change(s, &a, brush(ring, false)));
    let open = get(&d, &a);
    assert!(!open.contains(80, 60));
    edit(&mut d, change(s, &a, AnnotationChange::FillHoles));
    assert!(get(&d, &a).contains(80, 60));
    edit(&mut d, change(s, &a, brush(vec![[80., 60.]], true)));
    assert!(!get(&d, &a).contains(80, 60));
    edit(
        &mut d,
        change(s, &a, AnnotationChange::Flood { at: [80.5, 60.5] }),
    );
    assert!(get(&d, &a).contains(80, 60));
    // Without the pixels of the other one.
    edit(
        &mut d,
        change(
            s,
            &a,
            AnnotationChange::Combine {
                with: vec![b.clone()],
                operation: MaskOperation::Difference,
            },
        ),
    );
    assert_eq!(get(&d, &a).intersection_area(&get(&d, &b)).unwrap(), 0);
    // A box becomes the pixels it covers.
    let f =
        edit(&mut d, annotate(s, scratch(rectangle(50., 40., 20., 10.)))).annotations[0].clone();
    edit(&mut d, change(s, &f, AnnotationChange::ToMask));
    assert_eq!(get(&d, &f).area(), 200);
    assert_eq!(get(&d, &f).bounds(), Some([40, 35, 60, 45]));
}

#[test]
fn classes_change_without_losing_annotations_in_silence() {
    let root = folder("schema");
    let mut d = create(&root);
    let ids = add(&mut d, 1);
    edit(
        &mut d,
        annotate(&ids[0], scratch(rectangle(50., 40., 20., 10.))),
    );
    let version = d.draft().header().schema.version;
    // A new name changes no annotation.
    let mut renamed = schema();
    renamed.classes[3].name = "Kratzer".into();
    let set = |schema, migrate| DataEdit::SetSchema { schema, migrate };
    edit(&mut d, set(renamed.clone(), BTreeMap::new()));
    assert_eq!(d.draft().header().schema.version, version + 1);
    let without = {
        let mut s = renamed.clone();
        s.classes.remove(3);
        s
    };
    assert_eq!(
        fails(&mut d, set(without.clone(), BTreeMap::new())),
        "class-in-use"
    );
    let into = ClassMigration::Become {
        class: "defect".into(),
    };
    edit(&mut d, set(without, [("scratch".into(), into)].into()));
    assert_eq!(
        d.draft().get(&ids[0]).unwrap().annotations[0].class,
        "defect"
    );
    d.undo(&me()).unwrap();
    assert_eq!(
        d.draft().get(&ids[0]).unwrap().annotations[0].class,
        "scratch"
    );

    let drop_field = |drop: &[&str]| DataEdit::SetFields {
        fields: vec![],
        drop: drop.iter().map(|f| (*f).to_owned()).collect(),
    };
    edit(
        &mut d,
        DataEdit::SetField {
            samples: (&ids[0]).into(),
            field: "camera".into(),
            value: Some("left".into()),
        },
    );
    assert_eq!(fails(&mut d, drop_field(&[])), "field-in-use");
    edit(&mut d, drop_field(&["camera"]));
    assert!(d.draft().get(&ids[0]).unwrap().metadata.is_empty());
}

#[test]
fn what_cannot_be_an_annotation_is_refused() {
    let root = folder("refused");
    let mut d = create(&root);
    let ids = add(&mut d, 1);
    let try_it = |d: &mut Dataset, change: &dyn Fn(&mut NewAnnotation)| {
        let mut new = scratch(rectangle(50., 40., 20., 10.));
        change(&mut new);
        fails(d, annotate(&ids[0], new))
    };
    for (change, code) in [
        (
            &(|n: &mut NewAnnotation| n.class = "rust".into()) as &dyn Fn(&mut NewAnnotation),
            "unknown-class",
        ),
        (&|n| n.class = "good".into(), "geometry-not-allowed"),
        (
            &|n| n.image = Some("left".into()),
            "invalid-image-reference",
        ),
        (
            &|n| n.geometry = Some(rectangle(50., 40., -1., 10.)),
            "invalid-geometry",
        ),
        (
            &|n| {
                n.attributes.insert("depth".into(), 11.0.into());
            },
            "invalid-attribute",
        ),
        (
            &|n| {
                n.attributes.insert("width".into(), 1.0.into());
            },
            "unknown-attribute",
        ),
        (
            &|n| {
                n.geometry = Some(
                    serde_json::from_value(serde_json::json!({"type": "std.rectangle", "value":
                        {"center": {"frame": "part", "x": 5, "y": 5}, "width": 1, "height": 1}}))
                    .unwrap(),
                );
            },
            "wrong-coordinate-frame",
        ),
    ] {
        assert_eq!(try_it(&mut d, change), code);
    }
}

#[test]
fn checks_say_what_is_wrong_and_can_be_told_what_matters() {
    let root = folder("check");
    let mut d = create(&root);
    let ids = add(&mut d, 2);
    let mut limited = schema();
    limited.classes[3].maximum_overlap = Some(0.1);
    limited.classes[3].minimum_area = Some(50.0);
    limited.classes[3].attributes[0].required = true;
    edit(
        &mut d,
        DataEdit::SetSchema {
            schema: limited,
            migrate: BTreeMap::new(),
        },
    );
    for g in [
        rectangle(50., 40., 20., 10.),
        rectangle(52., 40., 20., 10.),
        rectangle(2., 2., 8., 4.),
        rectangle(200., 2., 8., 8.),
    ] {
        edit(&mut d, annotate(&ids[0], scratch(g)));
    }
    let run = |request: &CheckRequest| {
        let registry = d.registry().clone();
        unwatched(|w| d.draft().check(request, Shapes::new(&registry), w)).unwrap()
    };
    let report = run(&CheckRequest::default());
    let count = |code: &str| {
        report
            .counts
            .iter()
            .find(|c| c.code == code)
            .map_or(0, |c| c.count)
    };
    assert_eq!(
        (
            count("outside-image"),
            count("out-of-bounds"),
            count("overlapping-annotations"),
            count("missing-attribute"),
            count("missing-label"),
            count("missing-annotation")
        ),
        (1, 1, 1, 4, 2, 1)
    );
    // The two at the edges cover 6 × 4 and no pixel.
    assert_eq!(count("unusual-size"), 2);
    assert_eq!(report.errors, 1);
    assert_eq!(report.findings[0].code, "outside-image");
    let strict = run(&CheckRequest {
        query: Condition::listed([ids[1].clone()]).into(),
        levels: [("missing-label".into(), ov_core::data::FindingLevel::Error)].into(),
        ignore: BTreeSet::from(["missing-annotation".into()]),
        ..CheckRequest::default()
    });
    assert_eq!(
        (strict.samples, strict.errors, strict.counts.len()),
        (1, 1, 1)
    );
}

/// Every type that can be drawn is an annotation: nothing here names one.
#[test]
fn every_shape_is_drawn_moved_edited_and_kept() {
    use ov_core::Gesture;
    let root = folder("shapes");
    let mut d = create(&root);
    let id = add(&mut d, 1).remove(0);
    let registry = registry();
    let shapes = Shapes::new(&registry);
    let gestures: Vec<_> = registry
        .types()
        .filter_map(|t| t.creation.map(|g| (t.id.clone(), g)))
        .filter(|(ty, _)| shapes.is_geometry(ty))
        .collect();
    let names: BTreeSet<&str> = gestures.iter().map(|(t, _)| t.as_str()).collect();
    for expected in [
        "std.circle",
        "std.ellipse",
        "std.landmarks",
        "std.point2d",
        "std.polygon",
        "std.polyline",
        "std.rectangle",
        "std.rotated_rectangle",
        "std.segment2d",
    ] {
        assert!(names.contains(expected), "{expected} in {names:?}");
    }
    for (ty, gesture) in gestures.clone() {
        let points: Vec<[f64; 2]> = match gesture {
            Gesture::Click => vec![[30.0, 20.0]],
            Gesture::Drag => vec![[30.0, 20.0], [42.0, 34.0]],
            Gesture::Clicks { .. } => vec![[30.0, 20.0], [42.0, 34.0], [25.0, 40.0]],
        };
        edit(
            &mut d,
            DataEdit::Draw {
                sample: id.clone(),
                class: "defect".into(),
                ty: ty.clone(),
                points,
                image: None,
            },
        );
        let last = |d: &Dataset| {
            d.draft()
                .get(&id)
                .unwrap()
                .annotations
                .last()
                .unwrap()
                .clone()
        };
        let drawn = last(&d);
        let geometry = drawn.geometry.clone().unwrap();
        assert_eq!(geometry.ty, ty);
        assert!(drawn.is_truth());
        let before = shapes.bounds(&geometry).unwrap();

        let moved = AnnotationChange::Transform {
            matrix: [1.0, 0.0, 5.0, 0.0, 1.0, 3.0, 0.0, 0.0, 1.0],
        };
        edit(&mut d, change(&id, &drawn.id, moved));
        let geometry = last(&d).geometry.unwrap();
        let after = shapes.bounds(&geometry).unwrap();
        for (i, by) in [5.0, 3.0, 5.0, 3.0].into_iter().enumerate() {
            assert!((after[i] - before[i] - by).abs() < 1e-6, "{ty}: {after:?}");
        }
        let handle = shapes.overlay(&geometry).unwrap().handles[0].clone();
        let pulled = AnnotationChange::Handle {
            handle: handle.id.clone(),
            to: [handle.x + 2.0, handle.y + 1.0],
        };
        edit(&mut d, change(&id, &drawn.id, pulled));
        let pulled = last(&d);
        assert_ne!(pulled.geometry, Some(geometry), "{ty}");
        assert_eq!((pulled.id, pulled.revision), (drawn.id, 3));
    }
    let kept = d.draft().get(&id).unwrap().annotations.clone();
    assert_eq!(kept.len(), names.len());
    drop(d);
    let again = Dataset::open(&root, registry).unwrap();
    assert_eq!(again.draft().get(&id).unwrap().annotations, kept);
}

#[test]
fn images_and_measurements_say_which_calibration_they_used() {
    let root = folder("calibrated");
    let mut d = create(&root);
    let ids = add(&mut d, 2);
    let file = root.join("bench.ovcalib.json");
    std::fs::write(&file, "{}").unwrap();
    let link = crate::resource_link(&file, "bench.ovcalib.json".into(), &registry()).unwrap();
    assert_eq!(link.name, "bench.ovcalib.json");
    // SHA-256 of `{}`.
    let known = "sha256:44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a";
    assert_eq!(link.checksum.as_deref(), Some(known));
    let say = |calibration| DataEdit::SetCalibration {
        samples: (&ids[0]).into(),
        image: None,
        calibration,
    };
    edit(&mut d, say(Some(link.clone())));
    let mut new = scratch(rectangle(50., 40., 20., 10.));
    new.measurement = Some(MeasurementReference {
        quantity: "width".into(),
        unit: "mm".into(),
        kind: MeasurementKind::WorkflowMeasurement,
        value: Some(2.0),
        calibration: Some(link.clone()),
        ..MeasurementReference::default()
    });
    edit(&mut d, annotate(&ids[0], new));
    let version = unwatched(|w| d.seal("calibrated", &me(), w)).unwrap();
    // What is frozen keeps its calibration when the draft gets another one.
    edit(&mut d, say(None));
    let held = d.version(&version.id).unwrap();
    let (held, now) = (held.get(&ids[0]).unwrap(), d.draft().get(&ids[0]).unwrap());
    assert_eq!(held.images[0].calibration.as_ref(), Some(&link));
    assert_eq!(now.images[0].calibration, None);
    let measured = now.annotations[0].measurement.as_ref().unwrap();
    assert_eq!(measured.calibration.as_ref(), Some(&link));

    let mut loose = link;
    loose.checksum = None;
    assert_eq!(fails(&mut d, say(Some(loose))), "invalid-checksum");
    let wrong = DataEdit::SetCalibration {
        samples: (&ids[0]).into(),
        image: Some("left".into()),
        calibration: None,
    };
    assert_eq!(fails(&mut d, wrong), "invalid-image-reference");
}
