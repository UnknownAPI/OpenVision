//! Bayesian optimization: a Gaussian process says what to expect where
//! nothing was tried, and the next trial is where the most improvement is to
//! be expected (Jones, Schonlau and Welch, "Efficient Global Optimization of
//! Expensive Black-Box Functions", 1998).
//!
//! Several objectives become one by a weighting drawn anew for every call
//! (ParEGO: Knowles, 2006). Whether a point meets the requirements is
//! estimated by a second process, whose probability is a factor (after
//! Gardner et al., "Bayesian Optimization with Inequality Constraints",
//! 2014). Points of one call are chosen one after the other, each as if the
//! ones before had given what is expected of them.

use ov_core::data::{DataError, Parameters};
use ov_core::search::{
    AxisKind, Coordinate, Observation, SearchAxis, SearchDescription, SearchPoint, SearchState,
    SearchStrategy,
};
use ov_metrics::statistics::Rng;
use ov_metrics::statistics::distributions::normal_cdf;

use super::process::Process;
use super::{scatter, value, whole};

/// The most trials a process is fitted to: its cost grows with their cube.
const MOST: usize = 300;
const CANDIDATES: usize = 1500;

pub(super) struct Bayes;

impl SearchStrategy for Bayes {
    fn describe(&self) -> SearchDescription {
        SearchDescription {
            id: "openvision.search.bayesian".into(),
            version: "1".into(),
            name: "Bayesian".into(),
            description: "A Gaussian process (Matérn 5/2, lengths by marginal likelihood) with \
                          expected improvement, weighted by the probability that the requirements \
                          are met. Several objectives are weighted anew for every proposal \
                          (ParEGO)."
                .into(),
            parameters: vec![whole(
                "initial",
                "Random trials first",
                "0: twice the number of parameters and 3 more, a third of the budget at most.",
                0,
                (0.0, 1000.0),
            )],
            several_objectives: true,
            limitations: vec![
                "It is meant for up to about 20 parameters and some hundred trials.".into(),
                "Expected improvement is a guess of the model, not a confidence of the result."
                    .into(),
            ],
        }
    }

    fn propose(
        &self,
        state: &SearchState<'_>,
        parameters: &Parameters,
    ) -> Result<Vec<SearchPoint>, DataError> {
        let mut rng = Rng::new(state.seed);
        let initial = match value(parameters, "initial") as usize {
            0 => (2 * state.axes.len() + 3)
                .min((state.budget / 3) as usize)
                .max(2),
            n => n,
        };
        let seen = state.observations.len();
        let mut out = Vec::new();
        if seen < initial {
            scatter(state, &mut rng, state.count.min(initial - seen), &mut out);
            return Ok(out);
        }
        let mut data = Data::of(state, &mut rng);
        while out.len() < state.count {
            let Some(next) = data.next(state, &out, &mut rng) else {
                break;
            };
            out.push(next);
        }
        Ok(out)
    }
}

/// A point as numbers: a choice has one of its own for every value.
fn features(axes: &[SearchAxis], point: &SearchPoint, idle: &[bool]) -> Vec<f64> {
    let mut out = Vec::new();
    for (i, (axis, at)) in axes.iter().zip(point).enumerate() {
        let idle = idle.get(i).copied().unwrap_or(false);
        match (axis.kind, at) {
            (AxisKind::Unordered { values }, Coordinate::Step(n)) => {
                // Two different values are as far apart as the ends of a
                // range.
                let on = std::f64::consts::FRAC_1_SQRT_2;
                out.extend((0..values).map(|v| if v == *n && !idle { on } else { 0.0 }));
            }
            _ => out.push(if idle { 0.5 } else { axis.unit(*at) }),
        }
    }
    out
}

struct Data<'a> {
    /// Where the trials were; those just proposed are not among them.
    known: Vec<&'a Observation>,
    points: Vec<Vec<f64>>,
    /// One number per trial; `None` for a failed one.
    losses: Vec<Option<f64>>,
    /// 1 where the requirements are met, -1 where not.
    meets: Vec<f64>,
}

impl<'a> Data<'a> {
    fn of(state: &SearchState<'a>, rng: &mut Rng) -> Self {
        let mut known: Vec<&Observation> = state.observations.iter().collect();
        if known.len() > MOST {
            // The best ones say where to look, the latest ones where not.
            let latest = known.split_off(known.len() - MOST / 2);
            known.sort_by(|a, b| {
                let key = |o: &Observation| match &o.losses {
                    Some(l) => (o.violation.max(0.0), l.iter().sum::<f64>()),
                    None => (f64::INFINITY, f64::INFINITY),
                };
                let (a, b) = (key(a), key(b));
                a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
            });
            known.truncate(MOST - latest.len());
            known.extend(latest);
        }
        Self {
            points: (known.iter())
                .map(|o| features(state.axes, &o.point, &o.idle))
                .collect(),
            meets: (known.iter())
                .map(|o| if o.usable() { 1.0 } else { -1.0 })
                .collect(),
            losses: scalar(&known, state.objectives, rng),
            known,
        }
    }

    /// The point of the highest expected improvement among many.
    fn next(
        &mut self,
        state: &SearchState<'_>,
        chosen: &[SearchPoint],
        rng: &mut Rng,
    ) -> Option<SearchPoint> {
        // Trials with a result, which of them they are and the result.
        let measured: Vec<(usize, f64)> = (self.losses.iter().enumerate())
            .filter_map(|(i, l)| Some((i, (*l)?)))
            .collect();
        let points: Vec<Vec<f64>> = (measured.iter())
            .map(|(i, _)| self.points[*i].clone())
            .collect();
        let results: Vec<f64> = measured.iter().map(|(_, l)| *l).collect();
        let loss = Process::fit(&points, &results);
        let best = (measured.iter())
            .filter(|(i, _)| self.meets[*i] > 0.0)
            .map(|(_, l)| *l)
            .min_by(f64::total_cmp);
        let mixed = self.meets.iter().any(|m| *m != self.meets[0]);
        let meets = mixed
            .then(|| Process::fit(&self.points, &self.meets))
            .flatten();

        let mut candidates = Vec::new();
        scatter(
            &SearchState {
                allowed: &|p| !chosen.contains(p) && (state.allowed)(p),
                ..*state
            },
            rng,
            CANDIDATES,
            &mut candidates,
        );
        // Around the best ones, nearer and nearer.
        let mut order = measured.clone();
        order.sort_by(|(a, x), (b, y)| {
            (self.meets[*b].total_cmp(&self.meets[*a])).then(x.total_cmp(y))
        });
        let centres: Vec<&SearchPoint> = (order.iter().take(5))
            .filter_map(|(i, _)| self.known.get(*i).map(|o| &o.point))
            .collect();
        for centre in &centres {
            for k in 0..CANDIDATES / 5 {
                let by = 0.2 * 0.5f64.powi((k % 6) as i32);
                let point = near(state.axes, centre, by, rng);
                if !chosen.contains(&point) && (state.allowed)(&point) {
                    candidates.push(point);
                }
            }
        }
        let worth = |point: &SearchPoint| {
            let x = features(state.axes, point, &[]);
            let chance = meets.as_ref().map_or(1.0, |p| {
                let (mean, deviation) = p.at(&x);
                normal_cdf(mean / deviation.max(1e-9))
            });
            match (&loss, best) {
                (Some(loss), Some(best)) => {
                    let (mean, deviation) = loss.at(&x);
                    expected_improvement(best, mean, deviation) * chance
                }
                // Nothing usable so far: where it is likeliest to be.
                _ => chance,
            }
        };
        let mut found: Option<(f64, &SearchPoint)> = None;
        for point in &candidates {
            let worth = worth(point);
            if found.is_none_or(|(most, _)| worth > most) {
                found = Some((worth, point));
            }
        }
        let next = found.map(|(_, p)| p.clone())?;
        let x = features(state.axes, &next, &[]);
        self.losses.push(loss.map(|l| l.at(&x).0));
        self.points.push(x);
        self.meets.push(1.0);
        Some(next)
    }
}

/// By how much a normally distributed result is expected to be below `best`.
pub(super) fn expected_improvement(best: f64, mean: f64, deviation: f64) -> f64 {
    let gain = best - mean;
    if deviation <= 0.0 {
        return gain.max(0.0);
    }
    let z = gain / deviation;
    let density = (-0.5 * z * z).exp() / std::f64::consts::TAU.sqrt();
    gain * normal_cdf(z) + deviation * density
}

/// One number per trial: of several objectives the augmented Chebyshev
/// distance from the best of each, with weights drawn at random.
fn scalar(known: &[&Observation], objectives: usize, rng: &mut Rng) -> Vec<Option<f64>> {
    if objectives <= 1 {
        let first = |o: &&Observation| o.losses.as_ref()?.first().copied();
        return known.iter().map(first).collect();
    }
    let draws: Vec<f64> = (0..objectives)
        .map(|_| -(1.0 - rng.uniform()).ln())
        .collect();
    let sum: f64 = draws.iter().sum::<f64>().max(f64::MIN_POSITIVE);
    let ranges: Vec<(f64, f64)> = (0..objectives)
        .map(|k| {
            let all = known.iter().filter_map(|o| o.losses.as_ref()?.get(k));
            all.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
                (a.min(*v), b.max(*v))
            })
        })
        .collect();
    let of = |o: &&Observation| {
        let losses = o.losses.as_ref()?;
        let parts = losses.iter().zip(&ranges).zip(&draws).map(|((v, r), w)| {
            let span = r.1 - r.0;
            let share = if span > 0.0 { (v - r.0) / span } else { 0.0 };
            share * w / sum
        });
        let (most, all) = parts.fold((0.0f64, 0.0), |(m, s), p| (m.max(p), s + p));
        Some(most + 0.05 * all)
    };
    known.iter().map(of).collect()
}

fn near(axes: &[SearchAxis], centre: &SearchPoint, by: f64, rng: &mut Rng) -> SearchPoint {
    let moved = |axis: &SearchAxis, at: &Coordinate, rng: &mut Rng| match (axis.kind, *at) {
        (AxisKind::Continuous, Coordinate::At(x)) => {
            Coordinate::At((x + rng.normal() * by).clamp(0.0, 1.0))
        }
        (AxisKind::Ordered { values }, Coordinate::Step(n)) => {
            let last = f64::from(values - 1);
            let v = f64::from(n) + rng.normal() * (by * last).max(0.6);
            Coordinate::Step(v.round().clamp(0.0, last) as u32)
        }
        (_, at) if rng.uniform() < 0.8 => at,
        _ => super::anywhere(axis, rng),
    };
    let each = axes.iter().zip(centre);
    each.map(|(a, c)| moved(a, c, rng)).collect()
}
