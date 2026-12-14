//! Steps along one axis at a time around the best point, smaller ones when
//! no larger one helps: a pattern search (Hooke and Jeeves, "Direct search
//! solution of numerical and statistical problems", 1961).

use ov_core::data::{DataError, Parameters};
use ov_core::search::{
    AxisKind, Coordinate, SearchAxis, SearchDescription, SearchPoint, SearchState, SearchStrategy,
};

use super::{incumbent, number, value};

pub(super) struct Local;

impl SearchStrategy for Local {
    fn describe(&self) -> SearchDescription {
        SearchDescription {
            id: "openvision.search.local".into(),
            version: "1".into(),
            name: "Local".into(),
            description: "A pattern search: from the settings there are, one step along one \
                          parameter at a time, and smaller steps when no larger one helps."
                .into(),
            parameters: vec![
                number(
                    "step",
                    "First step",
                    "As a share of the range.",
                    0.25,
                    (0.001, 1.0),
                ),
                number(
                    "precision",
                    "Last step",
                    "The search ends when no step down to this one helps.",
                    0.01,
                    (0.0001, 1.0),
                ),
            ],
            several_objectives: false,
            limitations: vec![
                "It ends in the best place near where it begins, which need not be the best one."
                    .into(),
                "Of several objectives a later one counts only where the earlier ones are equal."
                    .into(),
            ],
        }
    }

    fn propose(
        &self,
        state: &SearchState<'_>,
        parameters: &Parameters,
    ) -> Result<Vec<SearchPoint>, DataError> {
        let Some(best) = incumbent(state.observations).or(state.observations.first()) else {
            // Nothing was measured: the middle.
            let middle = |kind| match kind {
                AxisKind::Continuous => Coordinate::At(0.5),
                AxisKind::Ordered { values } | AxisKind::Unordered { values } => {
                    Coordinate::Step(values / 2)
                }
            };
            let point: SearchPoint = state.axes.iter().map(|a| middle(a.kind)).collect();
            let fine = (state.allowed)(&point);
            return Ok(fine.then_some(point).into_iter().collect());
        };
        let (mut step, last) = (value(parameters, "step"), value(parameters, "precision"));
        let mut out: Vec<SearchPoint> = Vec::new();
        // What was tried at a larger step is not allowed again, so the first
        // points left are those of the step the search is at.
        let mut first = true;
        // Whole numbers are followed to the last one, however many there are.
        let coarse = |step: f64| {
            let one = |a: &SearchAxis| match a.kind {
                AxisKind::Ordered { values } => stride(values, 2.0 * step) > 1,
                _ => false,
            };
            state.axes.iter().any(one)
        };
        while out.is_empty() && (first || step >= last || coarse(step)) {
            for (i, axis) in state.axes.iter().enumerate() {
                if axis.kind == AxisKind::Continuous && !first && step < last {
                    continue;
                }
                for at in around(axis.kind, best.point[i], step, first) {
                    let mut point = best.point.clone();
                    point[i] = at;
                    if out.len() < state.count && !out.contains(&point) && (state.allowed)(&point) {
                        out.push(point);
                    }
                }
            }
            first = false;
            step /= 2.0;
        }
        Ok(out)
    }
}

/// How many values a step is.
fn stride(values: u32, step: f64) -> i64 {
    ((f64::from(values.saturating_sub(1)) * step).round() as i64).max(1)
}

fn around(kind: AxisKind, at: Coordinate, step: f64, first: bool) -> Vec<Coordinate> {
    match (kind, at) {
        (AxisKind::Continuous, Coordinate::At(x)) => [x + step, x - step]
            .into_iter()
            .map(|v| Coordinate::At(v.clamp(0.0, 1.0)))
            .collect(),
        (AxisKind::Ordered { values }, Coordinate::Step(n)) => {
            let by = stride(values, step);
            let n = i64::from(n);
            [n + by, n - by]
                .into_iter()
                .map(|v| Coordinate::Step(v.clamp(0, i64::from(values) - 1) as u32))
                .collect()
        }
        // Nothing is near another one.
        (AxisKind::Unordered { values }, _) if first => (0..values).map(Coordinate::Step).collect(),
        _ => Vec::new(),
    }
}
