//! Copies, sweeps and comparisons of experiments.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::*;
use ov_data::{Dataset, unwatched};
use ov_train::compare::{
    Change, Configuration, SweepRequest, compare, configuration, duplicate, from_configuration,
    sweep,
};
use ov_train::experiment::{Status, Trial};
use serde_json::json;

fn run(d: &mut Dataset, trial: &Trial) {
    let backends = backends(d);
    unwatched(|w| trial.run(d, &backends, &me(), w)).unwrap();
}

#[test]
fn experiments_are_copied_swept_and_compared() {
    let root = folder();
    let mut d = dataset(&root.0);
    let backends = backends(&d);
    let first = trained(&mut d, definition(json!({"epochs": 5})));
    let changes = [Change {
        path: "parameters.epochs".into(),
        value: json!(10),
    }];
    let copy = duplicate(&d, first.id(), &changes, &backends, &me()).unwrap();
    let origin = &copy.experiment.origin;
    assert_eq!(origin.experiment.as_deref(), Some("t0001"));
    assert_eq!(origin.changed, ["parameters.epochs"]);
    assert_eq!(copy.state().unwrap().status, Status::Draft);
    run(&mut d, &copy);

    let request: SweepRequest = serde_json::from_value(json!({
        "experiment": "t0001",
        "vary": [
            {"path": "parameters.learning_rate", "values": [0.01, 0.1]},
            {"path": "seed", "values": [1, 2, 3]},
        ],
    }))
    .unwrap();
    let all = sweep(&d, &request, &backends, &me()).unwrap();
    assert_eq!(all.len(), 6);
    for t in &all {
        // Read from the disk, as after a restart.
        let t = Trial::open(&d, t.id()).unwrap();
        assert_eq!(t.experiment.origin.sweep.as_deref(), Some("t0003"));
        assert!(!t.experiment.origin.changed.iter().any(|c| c == "name"));
    }
    let mut few = request.clone();
    few.draw = Some(2);
    assert_eq!(sweep(&d, &few, &backends, &me()).unwrap().len(), 2);
    let before = Trial::list(&d).len();
    few.vary[0].path = "parameters.nothing".into();
    assert_eq!(
        sweep(&d, &few, &backends, &me()).unwrap_err().code,
        "invalid-parameter"
    );
    few.vary[0].path = "nothing.at_all".into();
    assert!(sweep(&d, &few, &backends, &me()).is_err());
    few.vary[0].values = (0..9).map(|n| json!(n)).collect();
    few.vary[1].values = (0..9).map(|n| json!(n)).collect();
    few.draw = None;
    assert_eq!(
        sweep(&d, &few, &backends, &me()).unwrap_err().code,
        "too-many-experiments"
    );
    // A sweep that is refused leaves nothing behind.
    assert_eq!(Trial::list(&d).len(), before);

    let ids = [first.id().to_owned(), copy.id().to_owned()];
    let c = compare(&d, &ids).unwrap();
    assert!(c.same_data);
    assert_eq!(c.differences.len(), 1);
    assert_eq!(c.differences[0].path, "parameters.epochs");
    assert_eq!(c.differences[0].values, [json!(5), json!(10)]);
    assert_eq!(c.experiments[1].curves["training.loss"].len(), 10);
    assert!(c.experiments[0].best.contains_key("accuracy"));
}

#[test]
fn a_configuration_repeats_an_experiment_exactly() {
    let root = folder();
    let mut d = dataset(&root.0);
    let first = trained(&mut d, definition(json!({"epochs": 7})));
    let file = serde_json::to_string(&configuration(&d, first.id()).unwrap()).unwrap();
    let file: Configuration = serde_json::from_str(&file).unwrap();
    assert!(file.data.as_ref().unwrap().starts_with("sha256:"));
    assert!(file.dataset.is_some() && !file.environment.is_empty());
    let again = trained(&mut d, from_configuration(file).unwrap());
    let best = |t: &Trial| t.state().unwrap().outcome.unwrap().best.sha256;
    // The same numbers, bit by bit: the example backend has no threads.
    assert_eq!(best(&first), best(&again));
}
