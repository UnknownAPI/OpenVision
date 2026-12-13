//! Choosing samples for a review, on pictures whose difficulty is known:
//! the pool goes from clearly `left` over undecided to clearly `right`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::collections::BTreeSet;
use std::path::Path;

use common::*;
use ov_core::data::SampleId;
use ov_data::{
    Author, Condition, DataEdit, Dataset, FreezeRequest, ImportRequest, Partition, PartitionRole,
    RunHost, Status, unwatched,
};
use ov_train::active::{Decided, Selection, Waiting};
use ov_train::experiment::Trial;
use serde_json::{Value, json};

/// 41 pictures from all bright on the left to all bright on the right, and
/// five copies of the first with one other pixel.
fn pool(d: &mut Dataset, root: &Path) -> Vec<SampleId> {
    let folder = root.join("pool");
    std::fs::create_dir_all(&folder).unwrap();
    let draw = |share: f64, i: u32| {
        image::RgbImage::from_fn(40, 24, |x, y| {
            let mine = if x < 20 { share } else { 1.0 - share };
            let noise = (x * 5 + y * 11 + i * 29) % 37;
            let v = (60.0 + 110.0 * mine) as u8 + noise as u8;
            image::Rgb([v, v / 2 + 20, 255 - v])
        })
    };
    for i in 0..41u32 {
        let image = draw(1.0 - f64::from(i) / 40.0, i);
        image.save(folder.join(format!("p{i:02}.png"))).unwrap();
    }
    for i in 0..5 {
        let mut image = draw(1.0, 0);
        image.get_pixel_mut(30, 2 + i)[0] += 9;
        image.save(folder.join(format!("copy{i}.png"))).unwrap();
    }
    let before: BTreeSet<SampleId> = all(d).into_iter().collect();
    let define = DataEdit::DefinePartition {
        partition: Partition::new("pool", "pool", PartitionRole::Development),
    };
    d.apply(&define, &me(), None).unwrap();
    let request = ImportRequest {
        source: folder.to_string_lossy().into_owned(),
        partition: Some("pool".into()),
        ..ImportRequest::default()
    };
    d.import_now(&request, &me()).unwrap();
    let mut new: Vec<SampleId> = all(d).into_iter().filter(|i| !before.contains(i)).collect();
    new.sort_by_key(|id| name(d, id));
    assert_eq!(new.len(), 46);
    new
}

fn all(d: &Dataset) -> Vec<SampleId> {
    unwatched(|w| d.draft().select(&Default::default(), w)).unwrap()
}

fn name(d: &Dataset, id: &SampleId) -> String {
    d.draft().get(id).unwrap().name.clone()
}

fn select(d: &Dataset, request: Value) -> ov_data::Result<Selection> {
    let request = serde_json::from_value(request).unwrap();
    unwatched(|w| Selection::make(d, request, d.registry(), &RunHost::default(), &me(), w))
}

fn names(d: &Dataset, s: &Selection) -> Vec<String> {
    s.chosen.iter().map(|c| name(d, &c.sample)).collect()
}

/// The number in `p17`: 20 is undecided.
fn number(name: &str) -> i32 {
    let digits: String = name.chars().filter(char::is_ascii_digit).collect();
    digits.parse().unwrap()
}

#[test]
fn a_cycle_from_a_model_to_a_better_dataset() {
    let root = folder();
    let mut d = dataset(&root.0);
    let trial = trained(&mut d, definition(json!({"epochs": 30})));
    let model = export(&d, &trial).unwrap();
    pool(&mut d, &root.0);
    let asked = json!({"from": "model", "model": model.id()});
    let doubtful = select(
        &d,
        json!({"name": "unsure", "budget": 6, "by": "openvision.margin", "asked": asked}),
    )
    .unwrap();
    // What is annotated, and the locked test partition, stay out.
    let p = &doubtful.population;
    assert_eq!(
        (p.found, p.locked, p.annotated, p.eligible),
        (106, 12, 48, 46)
    );
    // The undecided ones, with the reason and what the model said.
    assert_eq!(doubtful.chosen.len(), 6);
    for (c, name) in doubtful.chosen.iter().zip(names(&d, &doubtful)) {
        assert!((number(&name) - 20).abs() <= 8, "{name}");
        assert!(c.why[0].contains("against"), "{:?}", c.why);
        assert_eq!(c.predicted.as_ref().unwrap().labels.len(), 2);
    }
    let ratings: Vec<f64> = (doubtful.chosen.iter()).filter_map(|c| c.rating).collect();
    assert!(ratings.windows(2).all(|w| w[0] >= w[1]));
    assert!(doubtful.model.iter().any(|r| r.kind == "workflow"));
    assert!(doubtful.model.len() > 1);

    // A way to choose that the example extension brings (`ov-core` alone).
    let wanted = |class: &str| {
        let parameters = json!({"class": class});
        select(
            &d,
            json!({"budget": 3, "by": "example.wanted_class", "asked": asked, "parameters": parameters}),
        )
    };
    let clear = wanted("left").unwrap();
    for (c, name) in clear.chosen.iter().zip(names(&d, &clear)) {
        assert!(number(&name) < 12, "{name}");
        assert!(c.why[0].contains("the model says left"), "{:?}", c.why);
    }
    assert_eq!(wanted("").unwrap_err().code, "invalid-parameter");

    // Nothing changed in the dataset. Proposals do, and are no truth.
    let agent = Author::agent("a program");
    let mut doubtful = Selection::open(&d, &doubtful.id).unwrap();
    let registry = d.registry().clone();
    unwatched(|w| doubtful.propose(&mut d, &registry, &RunHost::default(), &agent, w)).unwrap();
    assert_eq!(doubtful.proposed.as_ref().unwrap().samples, 6);
    for c in &doubtful.chosen {
        let sample = d.draft().get(&c.sample).unwrap();
        assert_eq!(sample.truth().count(), 0);
        let proposal = &sample.annotations[0];
        assert!(proposal.source.proposes());
        assert!(!proposal.provenance.as_ref().unwrap().resources.is_empty());
    }
    let queue = Selection::open(&d, &doubtful.id).unwrap().queue(&d);
    assert_eq!(queue.open, 6);

    // A person skips one, defers one and corrects the others.
    let ids: Vec<SampleId> = doubtful.chosen.iter().map(|c| c.sample.clone()).collect();
    doubtful
        .decide(&d, &ids[..1], Some(Decided::Skipped), "blurred", &me())
        .unwrap();
    doubtful
        .decide(&d, &ids[1..2], Some(Decided::Deferred), "", &me())
        .unwrap();
    let edits = (ids[2..].iter())
        .map(|id| DataEdit::Label {
            samples: ov_data::Selection::from(id),
            class: if number(&name(&d, id)) < 20 {
                "left"
            } else {
                "right"
            }
            .into(),
            present: true,
        })
        .collect();
    let review = DataEdit::Batch {
        summary: "review".into(),
        edits,
    };
    d.apply(&review, &me(), None).unwrap();
    let queue = Selection::open(&d, &doubtful.id).unwrap().queue(&d);
    use Waiting::*;
    assert_eq!(
        queue.waiting,
        [Skipped, Deferred, Done, Done, Done, Done],
        "{:?}",
        queue.status
    );
    assert_eq!(queue.status[2], Some(Status::Accepted));

    // A new version, and a new experiment that says what it comes from.
    let freeze = FreezeRequest {
        message: "reviewed".into(),
        allow_errors: true,
        manage_images: false,
    };
    let version = unwatched(|w| d.freeze(&freeze, &me(), w)).unwrap();
    assert_eq!(version.id, "v0002");
    let mut next = definition(json!({"epochs": 30}));
    next.data.version = version.id;
    let both = [
        Condition::partition("training"),
        Condition::partition("pool"),
    ];
    next.data.training = Condition::Any { of: both.to_vec() }.into();
    let again = Trial::create(&d, next, Default::default(), &backends(&d), &me()).unwrap();
    let backends = backends(&d);
    unwatched(|w| again.run(&mut d, &backends, &me(), w)).unwrap();
    assert_eq!(again.samples().unwrap().training.len(), 40);
    // The old version, the old experiment and its model are as they were.
    assert_eq!(trial.samples().unwrap().training.len(), 36);
    assert_eq!(ov_train::models::approved(&d).len(), 0);
}

#[test]
fn alike_pictures_are_chosen_once() {
    let root = folder();
    let mut d = dataset(&root.0);
    pool(&mut d, &root.0);
    let only = json!({"condition": {"is": "partition", "partition": "pool"}});
    let count = |s: &Selection| {
        let of = names(&d, s);
        of.iter().filter(|n| n.starts_with("copy")).count()
    };
    let near = json!({"bits": 4, "likeness": 0.998});
    let usual = select(&d, json!({"budget": 46, "query": only, "near": near})).unwrap();
    assert!(count(&usual) <= 1, "{:?}", names(&d, &usual));
    assert!(usual.population.alike + usual.population.alike_annotated >= 4);
    assert!(usual.notes.iter().any(|n| n.contains("could be chosen")));
    let all = select(
        &d,
        json!({"budget": 46, "query": only, "near": near, "repeats": true}),
    )
    .unwrap();
    assert_eq!((all.chosen.len(), count(&all)), (46, 5));
    // The same seed draws the same, another one others.
    let draw = |seed: u64| {
        let s = select(
            &d,
            json!({"budget": 8, "query": only, "repeats": true, "seed": seed}),
        );
        names(&d, &s.unwrap())
    };
    assert_eq!(draw(1), draw(1));
    assert_ne!(draw(1), draw(2));
}

#[test]
fn a_spread_choice_covers_more_than_the_first_ones() {
    let root = folder();
    let mut d = dataset(&root.0);
    pool(&mut d, &root.0);
    for spread in ["farthest", "groups"] {
        let s = select(
            &d,
            json!({
                "budget": 5, "spread": spread, "repeats": true,
                "query": {"condition": {"is": "partition", "partition": "pool"}},
                "space": {"vectors": {"kind": "picture"}},
            }),
        )
        .unwrap();
        let mut at: Vec<i32> = (names(&d, &s).iter())
            .map(|n| if n.starts_with("copy") { 0 } else { number(n) })
            .collect();
        at.sort_unstable();
        // No part of the way from left to right is left out.
        let widest = at.windows(2).map(|w| w[1] - w[0]).max().unwrap();
        assert!(widest <= 16 && at[4] - at[0] >= 20, "{spread}: {at:?}");
        assert_eq!(s.chosen[0].similar.len(), 4);
    }
    let novel = select(
        &d,
        json!({
            "budget": 5, "by": "openvision.novelty", "repeats": true,
            "space": {"vectors": {"kind": "picture"}},
        }),
    )
    .unwrap();
    // Nothing annotated is undecided.
    for n in names(&d, &novel) {
        assert!((number(&n) - 20).abs() <= 8, "{n}");
    }
}

#[test]
fn hard_examples_come_from_a_study_but_never_from_a_locked_partition() {
    let root = folder();
    let mut d = dataset(&root.0);
    // Hardly trained and with the wrong rate, it is often wrong.
    let trial = trained(&mut d, definition(json!({"epochs": 30})));
    let mut model = export(&d, &trial).unwrap();
    let mut everywhere = evaluation(&model, "test");
    everywhere.query = Default::default();
    let host = RunHost::default();
    let evidence = unwatched(|w| model.evaluate(&d, &everywhere.clone(), &host, &me(), w)).unwrap();
    let found = select(
        &d,
        json!({
            "budget": 50, "repeats": true,
            "hard": {"study": evidence.study, "results": [{"is": "predicted", "class": "right"}]},
        }),
    )
    .unwrap();
    // Half of the 60 are `right`; six of them are in the locked partition.
    assert_eq!((found.population.found, found.population.locked), (30, 6));
    assert_eq!(found.chosen.len(), 24);
    for c in &found.chosen {
        let sample = d.draft().get(&c.sample).unwrap();
        assert_ne!(sample.partition.as_deref(), Some("test"));
        assert!(c.why.iter().any(|w| w.contains("hard example")));
    }
}

#[test]
fn what_is_missing_is_said() {
    let root = folder();
    let d = dataset(&root.0);
    let code = |r: Value| select(&d, r).unwrap_err().code;
    assert_eq!(code(json!({"budget": 0})), "invalid-parameter");
    assert_eq!(
        code(json!({"budget": 3, "by": "openvision.unheard"})),
        "unknown-selector"
    );
    assert_eq!(
        code(json!({"budget": 3, "by": "openvision.margin"})),
        "missing-input"
    );
    assert_eq!(
        code(json!({"budget": 3, "asked": {"from": "model", "model": "m0009"}})),
        "unknown-model"
    );
    assert!(Selection::open(&d, "../s0001").is_err());
}
