//! Curves and their areas against scikit-learn's documented examples, hand
//! calculations and counting all pairs.

#![allow(clippy::unwrap_used)]

use ov_metrics::curves::{BinnedScores, ErrorCosts, RankedScores, score_histograms};
use ov_metrics::statistics::Rng;
use ov_metrics::{Metric, reason};

fn close(metric: &Metric, expected: f64, tolerance: f64) {
    let actual = metric.value().unwrap();
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} is not {expected}"
    );
}

/// The example of `roc_auc_score` and `average_precision_score` in the
/// scikit-learn documentation.
const EXAMPLE: [(f64, bool); 4] = [(0.1, false), (0.4, false), (0.35, true), (0.8, true)];

#[test]
fn the_example_of_scikit_learn() {
    let scores = RankedScores::new(EXAMPLE).unwrap();
    // Of the four pairs only 0.35 < 0.4 is wrong: 0.75. Average precision
    // 0.83 in the documentation: ½·1 + ½·2/3 = 5/6.
    assert_eq!(scores.auroc(), Metric::Value(0.75));
    close(&scores.average_precision(), 5.0 / 6.0, 1e-15);
    let roc: Vec<(u64, u64)> = scores
        .roc_curve(100)
        .iter()
        .map(|p| (p.false_positives, p.true_positives))
        .collect();
    assert_eq!(roc, [(0, 0), (0, 1), (1, 1), (1, 2), (2, 2)]);
    let pr = scores.precision_recall_curve(100);
    let precision: Vec<f64> = pr.iter().map(|p| p.precision).collect();
    assert_eq!(precision, [1.0, 0.5, 2.0 / 3.0, 0.5]);
    assert_eq!(pr[2].recall, Metric::Value(1.0));
}

#[test]
fn the_multiclass_example_of_scikit_learn() {
    // Documented as 0.77 (digits cut off), the mean over three classes one
    // against the rest. By hand: ½·1 + ½·2/3, then twice ½·1 + ½·2/4,
    // together 7/3.
    let truth = [0, 0, 1, 1, 2, 2];
    let scores = [
        [0.7, 0.2, 0.1],
        [0.4, 0.3, 0.3],
        [0.1, 0.8, 0.1],
        [0.2, 0.3, 0.5],
        [0.4, 0.4, 0.2],
        [0.1, 0.2, 0.7],
    ];
    let mean = (0..3)
        .map(|class| {
            let items = truth
                .iter()
                .zip(&scores)
                .map(|(t, s)| (s[class], *t == class));
            let ranked = RankedScores::new(items).unwrap();
            ranked.average_precision().value().unwrap()
        })
        .sum::<f64>()
        / 3.0;
    assert!((mean - 7.0 / 9.0).abs() < 1e-15, "{mean}");
}

fn random_items(rng: &mut Rng, count: usize, steps: usize) -> Vec<(f64, bool)> {
    (0..count)
        .map(|_| {
            let positive = rng.below(3) == 0;
            let shift = if positive { steps / 4 } else { 0 };
            ((rng.below(steps) + shift) as f64 / 8.0 - 1.0, positive)
        })
        .collect()
}

/// AUROC by counting all pairs, average precision from its definition with
/// every threshold counted anew.
fn brute_force(items: &[(f64, bool)]) -> (f64, f64) {
    let of = |wanted: bool| items.iter().filter(move |i| i.1 == wanted).map(|i| i.0);
    let (p, n) = (of(true).count() as f64, of(false).count() as f64);
    let wins: f64 = of(true)
        .flat_map(|a| {
            of(false).map(move |b| f64::from(u8::from(a > b)) + 0.5 * f64::from(u8::from(a == b)))
        })
        .sum();
    let mut thresholds: Vec<f64> = items.iter().map(|i| i.0).collect();
    thresholds.sort_by(|a, b| b.total_cmp(a));
    thresholds.dedup();
    let (mut ap, mut before) = (0.0, 0.0);
    for t in thresholds {
        let tp = of(true).filter(|s| *s >= t).count() as f64;
        let fp = of(false).filter(|s| *s >= t).count() as f64;
        ap += (tp - before) / p * tp / (tp + fp);
        before = tp;
    }
    (wins / p / n, ap)
}

#[test]
fn areas_equal_counting_all_pairs() {
    let mut rng = Rng::new(1);
    for round in 0..200 {
        // From very many ties to hardly any.
        let items = random_items(&mut rng, 60, 1 + 5 * round);
        let (auroc, ap) = brute_force(&items);
        let ranked = RankedScores::new(items.iter().copied()).unwrap();
        close(&ranked.auroc(), auroc, 1e-13);
        close(&ranked.average_precision(), ap, 1e-13);
        // The limits from coarse bins hold the value.
        let mut binned = BinnedScores::new(0.0, 20.0, 1 + round).unwrap();
        for (score, positive) in &items {
            binned.add(*score, *positive).unwrap();
        }
        for (b, exact) in [(binned.auroc(), auroc), (binned.average_precision(), ap)] {
            let (low, high) = (b.lower.value().unwrap(), b.upper.value().unwrap());
            assert!(low <= exact + 1e-12 && exact <= high + 1e-12);
            let estimate = b.estimate.value().unwrap();
            assert!(low <= estimate + 1e-12 && estimate <= high + 1e-12);
        }
    }
}

#[test]
fn bins_replace_a_million_scores() {
    // Scores uniform on [0, 1] for negatives, their square root for
    // positives: P(√U > V) = E√U = 2/3.
    let mut rng = Rng::new(3);
    let mut binned = BinnedScores::new(0.0, 1.0, 4096).unwrap();
    for i in 0..1_000_000 {
        let u = rng.uniform();
        let positive = i % 4 == 0;
        binned
            .add(if positive { u.sqrt() } else { u }, positive)
            .unwrap();
    }
    let auroc = binned.auroc();
    close(&auroc.estimate, 2.0 / 3.0, 0.003);
    assert!(auroc.upper.value().unwrap() - auroc.lower.value().unwrap() < 3e-4);
}

#[test]
fn without_one_of_the_classes() {
    let good = RankedScores::new([(0.1, false), (0.2, false)]).unwrap();
    assert_eq!(good.auroc().reason(), Some(reason::NO_POSITIVES));
    assert_eq!(
        good.average_precision().reason(),
        Some(reason::NO_POSITIVES)
    );
    let bad = RankedScores::new([(0.1, true)]).unwrap();
    assert_eq!(bad.auroc().reason(), Some(reason::NO_NEGATIVES));
    assert_eq!(bad.average_precision(), Metric::Value(1.0));
    let none = RankedScores::new([]).unwrap();
    assert_eq!(none.auroc().reason(), Some(reason::NO_POSITIVES));
    assert_eq!(none.roc_curve(10).len(), 1);
    let binned = BinnedScores::new(0.0, 1.0, 4).unwrap();
    assert_eq!(binned.auroc().lower.reason(), Some(reason::NO_POSITIVES));
    // All scores equal: nothing is told apart; -0 and 0 are equal.
    let ties = RankedScores::new([(0.0, true), (-0.0, false)]).unwrap();
    assert_eq!(ties.auroc(), Metric::Value(0.5));
    let wrong = RankedScores::new([(f64::NAN, true)]).unwrap_err();
    assert_eq!(wrong.code(), "not-finite");
}

#[test]
fn thresholds_and_their_cost() {
    let scores = RankedScores::new(EXAMPLE).unwrap();
    let mut costs = ErrorCosts {
        false_acceptance: 100.0,
        false_rejection: 2.0,
        defective_share: None,
    };
    let sweep = scores.sweep(&[0.0, 0.35, 0.5, 0.9], &costs).unwrap();
    let rates: Vec<(f64, f64)> = sweep
        .iter()
        .map(|p| {
            (
                p.rates.false_acceptance.value().unwrap(),
                p.rates.false_rejection.value().unwrap(),
            )
        })
        .collect();
    assert_eq!(rates, [(0.0, 1.0), (0.0, 0.5), (0.5, 0.0), (1.0, 0.0)]);
    // At 0.35: one good item of four items rejected, 2/4. At 0.5: one
    // defective of four accepted, 100/4.
    assert_eq!(sweep[1].expected_cost, Metric::Value(0.5));
    assert_eq!(sweep[2].expected_cost, Metric::Value(25.0));
    // One defective in a hundred: 0.01·½·100 = 0.5.
    costs.defective_share = Some(0.01);
    let sweep = scores.sweep(&[0.5], &costs).unwrap();
    close(&sweep[0].expected_cost, 0.5, 1e-15);
    costs.defective_share = Some(1.5);
    assert!(scores.sweep(&[0.5], &costs).is_err());
    // Defects are expected but were never seen: the cost is unknown.
    let good = RankedScores::new([(0.1, false)]).unwrap();
    costs.defective_share = Some(0.01);
    let unknown = &good.sweep(&[0.5], &costs).unwrap()[0].expected_cost;
    assert_eq!(unknown.reason(), Some(reason::NO_POSITIVES));
}

#[test]
fn a_selection_keeps_both_ends() {
    let items = (0..1000).map(|i| (f64::from(i), i % 2 == 0));
    let scores = RankedScores::new(items).unwrap();
    let curve = scores.roc_curve(11);
    assert_eq!(curve.len(), 11);
    assert_eq!(curve[0].threshold, None);
    assert_eq!(curve[10].true_positive_rate, Metric::Value(1.0));
    assert_eq!(scores.precision_recall_curve(0).len(), 0);
}

#[test]
fn histograms_by_class() {
    let items = [
        ("good", 0.0),
        ("good", 0.24),
        ("good", 0.25),
        ("bad", 1.0),
        ("bad", 1.1),
        ("bad", -0.1),
    ];
    let h = score_histograms(items, 0.0, 1.0, 4).unwrap();
    assert_eq!(h.classes["good"].bins, [2, 1, 0, 0]);
    let bad = &h.classes["bad"];
    assert_eq!((bad.below, bad.above), (1, 1));
    assert_eq!(bad.bins, [0, 0, 0, 1]);
    assert_eq!(h.bin_width, 0.25);
    assert!(score_histograms([], 1.0, 1.0, 4).is_err());
    assert!(score_histograms([], 0.0, 1.0, 0).is_err());
    assert!(score_histograms([("a", f64::INFINITY)], 0.0, 1.0, 4).is_err());
}
