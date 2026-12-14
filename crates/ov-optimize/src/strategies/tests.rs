//! Every search on functions whose best places are known by hand.
#![allow(clippy::unwrap_used)]

use ov_core::data::{FieldValue, Parameters};
use ov_core::search::{
    AxisKind, Coordinate, Observation, SearchAxis, SearchPoint, SearchState, SearchStrategy,
};

use super::bayes::{Bayes, expected_improvement};
use super::evolution::Evolution;
use super::grid::Grid;
use super::local::Local;
use super::random::Random;
use crate::pareto::{area_2d, front};

fn axis(id: &str, kind: AxisKind) -> SearchAxis {
    SearchAxis {
        id: id.into(),
        kind,
    }
}

fn plane() -> Vec<SearchAxis> {
    vec![
        axis("x", AxisKind::Continuous),
        axis("y", AxisKind::Continuous),
    ]
}

fn usual(strategy: &dyn SearchStrategy) -> Parameters {
    let parameters = strategy.describe().parameters;
    let each = parameters.into_iter().map(|p| (p.field.id, p.default));
    each.collect()
}

/// What a point gives: the losses, if it worked, and the violation.
type Function<'a> = &'a dyn Fn(&[f64]) -> (Option<Vec<f64>>, f64);

fn search(
    strategy: &dyn SearchStrategy,
    axes: &[SearchAxis],
    objectives: usize,
    (budget, batch): (usize, usize),
    seed: u64,
    f: Function<'_>,
) -> Vec<Observation> {
    let parameters = usual(strategy);
    let mut seen: Vec<Observation> = Vec::new();
    while seen.len() < budget {
        let tried: Vec<SearchPoint> = seen.iter().map(|o| o.point.clone()).collect();
        let points = strategy
            .propose(
                &SearchState {
                    axes,
                    objectives,
                    observations: &seen,
                    seed: seed * 1_000_003 + seen.len() as u64,
                    count: batch.min(budget - seen.len()),
                    budget: budget as u64,
                    allowed: &|p| !tried.contains(p),
                },
                &parameters,
            )
            .unwrap();
        if points.is_empty() {
            break;
        }
        for point in points {
            let at: Vec<f64> = axes.iter().zip(&point).map(|(a, c)| a.unit(*c)).collect();
            let (losses, violation) = f(&at);
            seen.push(Observation {
                idle: vec![false; axes.len()],
                point,
                losses,
                violation,
            });
        }
    }
    seen
}

fn best(seen: &[Observation]) -> f64 {
    seen.iter()
        .filter(|o| o.usable())
        .map(|o| o.losses.as_ref().unwrap()[0])
        .fold(f64::INFINITY, f64::min)
}

/// Branin-Hoo on its usual square, mapped to the unit square. Its lowest
/// value is 0.397887 (Surjanovic and Bingham, Virtual Library of Simulation
/// Experiments).
fn branin(u: &[f64]) -> (Option<Vec<f64>>, f64) {
    use std::f64::consts::PI;
    let (x, y) = (u[0] * 15.0 - 5.0, u[1] * 15.0);
    let a = y - 5.1 / (4.0 * PI * PI) * x * x + 5.0 / PI * x - 6.0;
    let value = a * a + 10.0 * (1.0 - 1.0 / (8.0 * PI)) * x.cos() + 10.0;
    (Some(vec![value]), 0.0)
}

#[test]
fn a_grid_visits_every_combination_once() {
    let axes = [
        axis("x", AxisKind::Continuous),
        axis("n", AxisKind::Ordered { values: 4 }),
        axis("c", AxisKind::Unordered { values: 3 }),
    ];
    let seen = search(&Grid, &axes, 1, (1000, 7), 1, &|_| (Some(vec![0.0]), 0.0));
    assert_eq!(seen.len(), 5 * 4 * 3);
    let quarters = [0.0, 0.25, 0.5, 0.75, 1.0];
    for x in quarters {
        for n in 0..4 {
            for c in 0..3 {
                let point = vec![Coordinate::At(x), Coordinate::Step(n), Coordinate::Step(c)];
                assert_eq!(seen.iter().filter(|o| o.point == point).count(), 1);
            }
        }
    }
    // A part of it already reaches every value.
    for n in 0..4 {
        assert!(seen[..20].iter().any(|o| o.point[1] == Coordinate::Step(n)));
    }
    let huge = vec![axis("n", AxisKind::Ordered { values: 1 << 30 })];
    assert!(Grid.refuses(&huge, &usual(&Grid)).is_some());
}

#[test]
fn random_points_are_spread_and_the_same_for_a_seed() {
    let f: Function<'_> = &|_| (Some(vec![0.0]), 0.0);
    let a = search(&Random, &plane(), 1, (400, 10), 3, f);
    assert_eq!(a, search(&Random, &plane(), 1, (400, 10), 3, f));
    assert_ne!(a, search(&Random, &plane(), 1, (400, 10), 4, f));
    let x = |o: &Observation| match o.point[0] {
        Coordinate::At(x) => x,
        Coordinate::Step(_) => unreachable!(),
    };
    for quarter in 0..4 {
        let low = f64::from(quarter) / 4.0;
        let n = a
            .iter()
            .filter(|o| (low..low + 0.25).contains(&x(o)))
            .count();
        // 100 expected; four standard deviations are 35.
        assert!((65..=135).contains(&n), "{n}");
    }
    // A space that is used up gives no more.
    let small = [axis("c", AxisKind::Unordered { values: 5 })];
    assert_eq!(search(&Random, &small, 1, (50, 3), 1, f).len(), 5);
}

#[test]
fn a_local_search_walks_to_the_lowest_place_and_ends() {
    let bowl: Function<'_> = &|u| {
        let v = (u[0] - 0.83).powi(2) + 2.0 * (u[1] - 0.21).powi(2);
        (Some(vec![v]), 0.0)
    };
    let seen = search(&Local, &plane(), 1, (500, 1), 1, bowl);
    assert!(seen.len() < 100, "{}", seen.len());
    // The last step is 0.25/16 = 0.0156: the place is known to half of it.
    assert!(best(&seen) < 3.0 * 0.0079f64.powi(2), "{}", best(&seen));
    // Steps and choices too.
    let axes = [
        axis("n", AxisKind::Ordered { values: 101 }),
        axis("c", AxisKind::Unordered { values: 4 }),
    ];
    let seen = search(&Local, &axes, 1, (500, 4), 1, &|u| {
        let right = (u[1] - 2.0 / 3.0).abs() < 1e-9;
        (
            Some(vec![f64::from(u8::from(!right)) + (u[0] - 0.37).abs()]),
            0.0,
        )
    });
    assert!(best(&seen) < 1e-9);
}

#[test]
fn expected_improvement_is_that_of_the_formula() {
    // With mean 0, deviation 1 and best 0 it is the density at 0.
    let at = expected_improvement(0.0, 0.0, 1.0);
    assert!((at - 0.398_942_280_4).abs() < 1e-9);
    // z = 1: 1·Φ(1) + φ(1) = 0.841344746 + 0.241970725.
    assert!((expected_improvement(1.0, 0.0, 1.0) - 1.083_315_471).abs() < 1e-7);
    assert_eq!(expected_improvement(1.0, 0.25, 0.0), 0.75);
    assert_eq!(expected_improvement(1.0, 2.0, 0.0), 0.0);
}

/// The middle of seven searches: how far above the lowest value of the
/// function they ended.
fn gap(strategy: &dyn SearchStrategy, size: (usize, usize)) -> f64 {
    let mut all: Vec<f64> = (1..=7)
        .map(|seed| best(&search(strategy, &plane(), 1, size, seed, &branin)) - 0.397_887)
        .collect();
    all.sort_by(f64::total_cmp);
    assert!(all[0] > -1e-5, "nothing is below the lowest value");
    all[3]
}

#[test]
fn the_bayesian_search_learns_from_what_it_sees() {
    let (learned, drawn) = (gap(&Bayes, (35, 1)), gap(&Random, (35, 1)));
    assert!(learned < 0.05, "{learned}");
    assert!(learned * 10.0 < drawn, "{learned} {drawn}");
}

#[test]
fn the_bayesian_search_keeps_to_what_is_required() {
    // The lowest place is not usable, and a part of the space fails. What is
    // left is best at x = 0.6: 0.36.
    let f: Function<'_> = &|u| {
        if u[1] > 0.9 {
            return (None, 0.0);
        }
        let short = (0.6 - u[0]).max(0.0);
        (Some(vec![u[0] * u[0] + (u[1] - 0.5).powi(2)]), short)
    };
    let seen = search(&Bayes, &plane(), 1, (40, 2), 5, f);
    assert!((0.36..0.38).contains(&best(&seen)), "{}", best(&seen));
    let late = &seen[20..];
    assert!(late.iter().filter(|o| o.losses.is_none()).count() <= 3);
}

/// Two objectives whose trade-off is known: the front of `x²` and
/// `(x - 1)²` (Schaffer) with a distance that only makes both worse.
fn trade(u: &[f64]) -> (Option<Vec<f64>>, f64) {
    let off = 4.0 * (u[1] - 0.3).powi(2);
    (
        Some(vec![u[0] * u[0] + off, (u[0] - 1.0).powi(2) + off]),
        0.0,
    )
}

#[test]
fn several_objectives_give_a_front_not_a_point() {
    // The area below the true front up to (1, 1): 1 - ∫(1 - √t)² dt = 5/6.
    let covered = |strategy: &dyn SearchStrategy, seed| {
        let seen = search(strategy, &plane(), 2, (80, 4), seed, &trade);
        let losses: Vec<Vec<f64>> = seen.iter().filter_map(|o| o.losses.clone()).collect();
        assert!(front(&losses).len() >= 8);
        area_2d(&losses, [1.0, 1.0])
    };
    let drawn = covered(&Random, 1).max(covered(&Random, 2));
    for strategy in [&Evolution as &dyn SearchStrategy, &Bayes] {
        for seed in [1, 2] {
            let found = covered(strategy, seed);
            assert!(found <= 5.0 / 6.0);
            let name = strategy.describe().id;
            assert!(found > 0.74 && found > drawn, "{name}: {found} {drawn}");
        }
    }
}

#[test]
fn evolution_improves_on_chance() {
    let (evolved, drawn) = (gap(&Evolution, (120, 6)), gap(&Random, (120, 6)));
    assert!(evolved * 2.0 < drawn, "{evolved} {drawn}");
}

#[test]
fn parameters_have_a_default_within_their_range() {
    let all: [&dyn SearchStrategy; 5] = [&Grid, &Random, &Local, &Bayes, &Evolution];
    for strategy in all {
        let about = strategy.describe();
        assert!(!about.description.is_empty() && !about.limitations.is_empty());
        for p in about.parameters {
            let default = FieldValue::as_f64(&p.default).unwrap();
            assert!(p.field.minimum.unwrap() <= default && default <= p.field.maximum.unwrap());
        }
    }
}
