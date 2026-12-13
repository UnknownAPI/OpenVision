//! Every combination of evenly spread values.

use ov_core::data::{DataError, Parameters};
use ov_core::search::{
    AxisKind, Coordinate, SearchAxis, SearchDescription, SearchPoint, SearchState, SearchStrategy,
};

use super::{value, whole};

/// More combinations are no grid anybody finishes.
const MOST: u64 = 10_000_000;

pub(super) struct Grid;

fn sizes(axes: &[SearchAxis], parameters: &Parameters) -> Vec<u64> {
    let of = |axis: &SearchAxis| match axis.kind {
        AxisKind::Continuous => value(parameters, "values") as u64,
        AxisKind::Ordered { values } | AxisKind::Unordered { values } => u64::from(values),
    };
    axes.iter().map(of).collect()
}

fn total(sizes: &[u64]) -> Option<u64> {
    let all = sizes.iter().try_fold(1u64, |n, s| n.checked_mul(*s))?;
    (all <= MOST).then_some(all)
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

impl SearchStrategy for Grid {
    fn describe(&self) -> SearchDescription {
        SearchDescription {
            id: "openvision.search.grid".into(),
            version: "1".into(),
            name: "Grid".into(),
            description: "Every combination of evenly spread values, in an order that reaches all \
                          parts of the space early."
                .into(),
            parameters: vec![whole(
                "values",
                "Values per continuous range",
                "Its ends are among them. Whole numbers and choices are tried completely.",
                5,
                (2.0, 1000.0),
            )],
            several_objectives: true,
            limitations: vec![
                "The number of combinations multiplies with every parameter.".into(),
                "It learns nothing from what it finds.".into(),
            ],
        }
    }

    fn refuses(&self, axes: &[SearchAxis], parameters: &Parameters) -> Option<String> {
        total(&sizes(axes, parameters))
            .is_none()
            .then(|| format!("the grid has more than {MOST} combinations"))
    }

    fn propose(
        &self,
        state: &SearchState<'_>,
        parameters: &Parameters,
    ) -> Result<Vec<SearchPoint>, DataError> {
        let sizes = sizes(state.axes, parameters);
        let total = total(&sizes).unwrap_or(0);
        // A stride without a common divisor visits each combination once.
        let mut stride = ((total as f64 * 0.618_033_988_75) as u64).max(1);
        while gcd(stride, total.max(1)) != 1 {
            stride += 1;
        }
        let mut out = Vec::new();
        let mut at = 0u64;
        for _ in 0..total {
            if out.len() >= state.count {
                break;
            }
            let mut rest = at;
            let point: SearchPoint = (state.axes.iter().zip(&sizes))
                .map(|(axis, size)| {
                    let n = rest % size;
                    rest /= size;
                    match axis.kind {
                        AxisKind::Continuous => Coordinate::At(n as f64 / (*size - 1) as f64),
                        _ => Coordinate::Step(n as u32),
                    }
                })
                .collect();
            if (state.allowed)(&point) {
                out.push(point);
            }
            at = (at + stride) % total;
        }
        Ok(out)
    }
}
