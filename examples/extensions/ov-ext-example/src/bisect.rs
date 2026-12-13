//! A search strategy from an extension (ADR 0077): `example.search.bisect`
//! looks beside the best trial, in the middle of the largest gap there. For
//! one number with one best place that is a bisection.

use std::sync::Arc;

use ov_core::Registrar;
use ov_core::data::{DataError, Parameters};
use ov_core::search::{
    AxisKind, Coordinate, Observation, SearchAxis, SearchDescription, SearchPoint, SearchState,
    SearchStrategy,
};

pub const BISECT: &str = "example.search.bisect";

struct Bisect;

/// Better first: what meets the requirements, then the first objective.
fn rank(o: &Observation) -> (f64, f64) {
    let loss = o.losses.as_ref().and_then(|l| l.first().copied());
    (
        loss.map_or(f64::INFINITY, |_| o.violation),
        loss.unwrap_or(f64::INFINITY),
    )
}

impl SearchStrategy for Bisect {
    fn describe(&self) -> SearchDescription {
        SearchDescription {
            id: BISECT.into(),
            version: "1".into(),
            name: "Bisection".into(),
            description: "One ordered parameter: the middle of the largest gap beside the best \
                          trials, one at a time."
                .into(),
            parameters: Vec::new(),
            several_objectives: false,
            limitations: vec!["It finds the nearest good place, not every one.".into()],
        }
    }

    fn refuses(&self, axes: &[SearchAxis], _: &Parameters) -> Option<String> {
        let one = axes.len() == 1 && !matches!(axes[0].kind, AxisKind::Unordered { .. });
        (!one).then(|| "it searches one ordered parameter".into())
    }

    fn propose(
        &self,
        state: &SearchState<'_>,
        _: &Parameters,
    ) -> Result<Vec<SearchPoint>, DataError> {
        let axis = &state.axes[0];
        let at = |unit: f64| match axis.kind {
            AxisKind::Ordered { values } => {
                Coordinate::Step((unit * f64::from(values - 1)).round() as u32)
            }
            _ => Coordinate::At(unit),
        };
        let mut places: Vec<(f64, (f64, f64))> = (state.observations.iter())
            .map(|o| (axis.unit(o.point[0]), rank(o)))
            .collect();
        places.sort_by(|a, b| a.0.total_cmp(&b.0));
        // The ends first, then the gaps beside the best trials, the larger
        // first: how large it is and where its middle lies.
        let mut wanted = vec![0.0, 1.0];
        let best = (places.iter().map(|p| p.1))
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut gaps: Vec<(f64, f64)> = (places.windows(2))
            .filter(|w| Some(w[0].1) == best || Some(w[1].1) == best)
            .map(|w| (w[1].0 - w[0].0, (w[0].0 + w[1].0) / 2.0))
            .collect();
        gaps.sort_by(|a, b| b.0.total_cmp(&a.0));
        wanted.extend(gaps.iter().filter(|g| g.0 > 1e-9).map(|g| g.1));
        let new = |p: &SearchPoint| {
            (state.allowed)(p) && state.observations.iter().all(|o| o.point != *p)
        };
        Ok(wanted
            .into_iter()
            .map(|u| vec![at(u)])
            .find(new)
            .into_iter()
            .collect())
    }
}

pub fn register(registrar: &mut Registrar) {
    registrar.register_search_strategy(Arc::new(Bisect));
}
