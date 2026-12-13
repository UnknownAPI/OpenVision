//! Classification metrics against counts made by hand.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;

use ov_metrics::classification::{
    ClassPrediction, ConfusionMatrix, MultilabelItem, multilabel_report,
};
use ov_metrics::{Metric, reason};

fn close(metric: &Metric, expected: f64) {
    let actual = metric.value().unwrap();
    assert!(
        (actual - expected).abs() < 1e-14,
        "{actual} is not {expected}"
    );
}

fn filled(cells: &[(&str, &str, u64)]) -> ConfusionMatrix {
    let mut matrix = ConfusionMatrix::default();
    for (truth, predicted, count) in cells {
        for _ in 0..*count {
            matrix.add(
                Some(truth),
                &ClassPrediction::Class((*predicted).to_owned()),
            );
        }
    }
    matrix
}

/// Truth in rows: cat 4 1 1, fish 6 2 2, hen 3 0 6.
fn animals() -> ConfusionMatrix {
    filled(&[
        ("cat", "cat", 4),
        ("cat", "fish", 1),
        ("cat", "hen", 1),
        ("fish", "cat", 6),
        ("fish", "fish", 2),
        ("fish", "hen", 2),
        ("hen", "cat", 3),
        ("hen", "hen", 6),
    ])
}

#[test]
fn three_classes() {
    let report = animals().report();
    // 4 + 2 + 6 = 12 of 25.
    assert_eq!(
        (report.accuracy.numerator, report.accuracy.denominator),
        (12, 25)
    );
    let cat = &report.per_class["cat"];
    // Predicted as cat 4 + 6 + 3 = 13, are cats 6, neither 25 - 13 - 6 + 4.
    close(&cat.precision.metric, 4.0 / 13.0);
    close(&cat.recall.metric, 4.0 / 6.0);
    close(&cat.specificity.metric, 10.0 / 19.0);
    close(&cat.f1.metric, 8.0 / 19.0);
    // Precision: 4/13, 2/3, 6/9; recall: 4/6, 2/10, 6/9.
    let a = &report.averages;
    close(
        &a.macro_average.precision.metric,
        (4.0 / 13.0 + 2.0 / 3.0 + 6.0 / 9.0) / 3.0,
    );
    let recall = (4.0 / 6.0 + 0.2 + 6.0 / 9.0) / 3.0;
    close(&a.macro_average.recall.metric, recall);
    close(&report.balanced_accuracy.metric, recall);
    // Weighted by 6, 10 and 9 items, the recall is the accuracy again.
    close(&a.weighted.recall.metric, 12.0 / 25.0);
    close(
        &a.weighted.precision.metric,
        (6.0 * 4.0 / 13.0 + 10.0 * 2.0 / 3.0 + 9.0 * 6.0 / 9.0) / 25.0,
    );
    for micro in [&a.micro.precision, &a.micro.recall, &a.micro.f1] {
        close(&micro.metric, 12.0 / 25.0);
    }
    // True negatives 10 + 14 + 13 = 37, false positives 13.
    close(&a.micro.specificity.metric, 37.0 / 50.0);
}

#[test]
fn nothing_is_dropped_silently() {
    let mut matrix = animals();
    matrix.add(Some("cat"), &ClassPrediction::Abstained);
    matrix.add(Some("cat"), &ClassPrediction::Invalid);
    matrix.add(Some("eel"), &ClassPrediction::Invalid);
    matrix.add(None, &ClassPrediction::Class("owl".to_owned()));
    let report = matrix.report();
    assert_eq!(report.items, 29);
    assert_eq!(
        (report.abstained, report.invalid, report.unlabelled),
        (1, 2, 1)
    );
    // The metrics stay those of the 25 items, the coverage tells.
    close(&report.accuracy.metric, 12.0 / 25.0);
    close(&report.coverage.metric, 25.0 / 28.0);
    close(&report.correct_of_labelled.metric, 12.0 / 28.0);
    // The eel was never judged and the owl has no truth: undefined, not 0.
    for class in ["eel", "owl"] {
        let c = &report.per_class[class];
        assert_eq!(c.recall.metric.reason(), Some(reason::NO_POSITIVES));
        assert_eq!(c.precision.metric.reason(), Some(reason::NO_PREDICTIONS));
        assert_eq!(c.f1.metric.reason(), Some(reason::CLASS_ABSENT));
    }
    assert_eq!(report.balanced_accuracy.defined, 3);
    assert_eq!(report.balanced_accuracy.undefined, 2);
}

#[test]
fn false_acceptance_and_rejection() {
    let matrix = filled(&[
        ("good", "good", 95),
        ("good", "scratch", 5),
        ("scratch", "scratch", 6),
        ("scratch", "dent", 1),
        ("scratch", "good", 1),
        ("dent", "good", 2),
    ]);
    let defects: BTreeSet<String> = ["scratch", "dent"].map(str::to_owned).into();
    let rates = matrix.defect_rates(&defects);
    // Ten defective, of which 3 accepted; a hundred good, 5 rejected.
    assert_eq!(rates.false_acceptance.numerator, 3);
    close(&rates.false_acceptance.metric, 0.3);
    close(&rates.false_rejection.metric, 0.05);
    let none = filled(&[("good", "good", 3)]).defect_rates(&defects);
    assert_eq!(
        none.false_acceptance.metric.reason(),
        Some(reason::NO_POSITIVES)
    );
    close(&none.false_rejection.metric, 0.0);
}

#[test]
fn one_class_and_no_items() {
    let one = filled(&[("a", "a", 3)]).report();
    close(&one.accuracy.metric, 1.0);
    let specificity = &one.per_class["a"].specificity.metric;
    assert_eq!(specificity.reason(), Some(reason::NO_NEGATIVES));
    let none = ConfusionMatrix::new(["a".to_owned()]).report();
    assert_eq!(none.accuracy.metric.reason(), Some(reason::NO_ITEMS));
    assert_eq!(
        none.balanced_accuracy.metric.reason(),
        Some(reason::NOTHING_DEFINED)
    );
}

#[test]
fn several_labels() {
    let item = |truth: &[&str], prediction: &[&str]| MultilabelItem {
        truth: truth.iter().map(|s| (*s).to_owned()).collect(),
        prediction: prediction.iter().map(|s| (*s).to_owned()).collect(),
    };
    let items = [
        item(&["a", "b"], &["a"]),
        item(&["b"], &["b"]),
        item(&[], &["a"]),
        item(&[], &[]),
    ];
    let report = multilabel_report(["c".to_owned()], &items);
    close(&report.exact_match.metric, 0.5);
    // b missing once, a too much once, of 4·3 decisions.
    close(&report.hamming_loss.metric, 2.0 / 12.0);
    close(&report.per_label["a"].precision.metric, 0.5);
    close(&report.per_label["b"].recall.metric, 0.5);
    // Summed: 2 right, 1 too much, 1 missing.
    close(&report.averages.micro.f1.metric, 4.0 / 6.0);
    // F1 of a and b is 2/3 each; c never occurs and is left out.
    let f1 = &report.averages.macro_average.f1;
    close(&f1.metric, 2.0 / 3.0);
    assert_eq!((f1.defined, f1.undefined), (2, 1));
    let none = multilabel_report([], &[]);
    assert_eq!(none.hamming_loss.metric.reason(), Some(reason::NO_ITEMS));
}
