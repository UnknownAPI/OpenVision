//! A population whose better half has the next children: NSGA-II (Deb,
//! Pratap, Agarwal and Meyarivan, 2002) with blended crossover.

use ov_core::data::{DataError, Parameters};
use ov_core::search::{
    AxisKind, Coordinate, Observation, SearchAxis, SearchDescription, SearchPoint, SearchState,
    SearchStrategy,
};
use ov_metrics::statistics::Rng;

use super::{anywhere, number, scatter, value, whole};
use crate::pareto::{crowding, fronts};

pub(super) struct Evolution;

impl SearchStrategy for Evolution {
    fn describe(&self) -> SearchDescription {
        SearchDescription {
            id: "openvision.search.evolution".into(),
            version: "1".into(),
            name: "Evolution".into(),
            description: "NSGA-II: the best trials so far have children that mix and change their \
                          settings. Several objectives are compared by domination, so that it \
                          spreads along their trade-off."
                .into(),
            parameters: vec![
                whole(
                    "population",
                    "Population",
                    "How many of the best trials may have children; as many are drawn at random \
                     to begin with.",
                    12,
                    (4.0, 500.0),
                ),
                number(
                    "mutation",
                    "Mutation",
                    "How far a setting changes, as a share of its range.",
                    0.1,
                    (0.001, 1.0),
                ),
            ],
            several_objectives: true,
            limitations: vec![
                "It needs many trials: several times the population at least.".into(),
            ],
        }
    }

    fn propose(
        &self,
        state: &SearchState<'_>,
        parameters: &Parameters,
    ) -> Result<Vec<SearchPoint>, DataError> {
        let size = value(parameters, "population") as usize;
        let mutation = value(parameters, "mutation");
        let mut rng = Rng::new(state.seed);
        let mut out = Vec::new();
        let seen = state.observations.len();
        if seen < size {
            scatter(state, &mut rng, state.count.min(size - seen), &mut out);
            return Ok(out);
        }
        let parents = survivors(state.observations, size);
        for _ in 0..state.count * 200 {
            if out.len() >= state.count {
                break;
            }
            let (a, b) = (pick(&parents, &mut rng), pick(&parents, &mut rng));
            let child: SearchPoint = (state.axes.iter().enumerate())
                .map(|(i, axis)| {
                    let mixed = mix(axis, a.point[i], b.point[i], &mut rng);
                    if rng.uniform() < 1.0 / state.axes.len() as f64 {
                        mutate(axis, mixed, mutation, &mut rng)
                    } else {
                        mixed
                    }
                })
                .collect();
            if !out.contains(&child) && (state.allowed)(&child) {
                out.push(child);
            }
        }
        // Parents that have become alike have no new children.
        scatter(state, &mut rng, state.count, &mut out);
        Ok(out)
    }
}

/// The best trials, the best first; of equally good ones those with room
/// around them.
fn survivors(all: &[Observation], size: usize) -> Vec<&Observation> {
    let seen: Vec<&Observation> = all.iter().filter(|o| o.losses.is_some()).collect();
    // Nothing worked so far: the search goes on from what failed.
    let seen = if seen.is_empty() {
        all.iter().collect()
    } else {
        seen
    };
    let mut out = Vec::new();
    for front in fronts(&seen) {
        let room = crowding(&seen, &front);
        let mut order: Vec<usize> = (0..front.len()).collect();
        order.sort_by(|a, b| room[*b].total_cmp(&room[*a]).then(a.cmp(b)));
        out.extend(order.into_iter().map(|i| seen[front[i]]));
        if out.len() >= size {
            break;
        }
    }
    out.truncate(size);
    out
}

/// The better one of two drawn at random.
fn pick<'a>(parents: &[&'a Observation], rng: &mut Rng) -> &'a Observation {
    let n = parents.len();
    parents[rng.below(n).min(rng.below(n))]
}

/// Between the parents or a little outside of them.
fn mix(axis: &SearchAxis, a: Coordinate, b: Coordinate, rng: &mut Rng) -> Coordinate {
    let blend = |x: f64, y: f64, rng: &mut Rng| x + (y - x) * (rng.uniform() * 1.5 - 0.25);
    match (axis.kind, a, b) {
        (AxisKind::Continuous, Coordinate::At(x), Coordinate::At(y)) => {
            Coordinate::At(blend(x, y, rng).clamp(0.0, 1.0))
        }
        (AxisKind::Ordered { values }, Coordinate::Step(x), Coordinate::Step(y)) => {
            let v = blend(f64::from(x), f64::from(y), rng).round();
            Coordinate::Step(v.clamp(0.0, f64::from(values - 1)) as u32)
        }
        _ if rng.uniform() < 0.5 => a,
        _ => b,
    }
}

fn mutate(axis: &SearchAxis, at: Coordinate, by: f64, rng: &mut Rng) -> Coordinate {
    match (axis.kind, at) {
        (AxisKind::Continuous, Coordinate::At(x)) => {
            Coordinate::At((x + rng.normal() * by).clamp(0.0, 1.0))
        }
        (AxisKind::Ordered { values }, Coordinate::Step(n)) => {
            let last = f64::from(values - 1);
            let moved = (rng.normal() * by * last).round();
            // Less than one value would be no change at all.
            let moved = match moved == 0.0 {
                true if rng.uniform() < 0.5 => 1.0,
                true => -1.0,
                false => moved,
            };
            Coordinate::Step((f64::from(n) + moved).clamp(0.0, last) as u32)
        }
        _ => anywhere(axis, rng),
    }
}
