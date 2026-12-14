//! Points drawn evenly from the space.

use ov_core::data::{DataError, Parameters};
use ov_core::search::{SearchDescription, SearchPoint, SearchState, SearchStrategy};
use ov_metrics::statistics::Rng;

use super::scatter;

pub(super) struct Random;

impl SearchStrategy for Random {
    fn describe(&self) -> SearchDescription {
        SearchDescription {
            id: "openvision.search.random".into(),
            version: "1".into(),
            name: "Random".into(),
            description: "Points drawn evenly from the space. What every cleverer search has to \
                          be compared with."
                .into(),
            parameters: Vec::new(),
            several_objectives: true,
            limitations: vec!["It learns nothing from what it finds.".into()],
        }
    }

    fn propose(
        &self,
        state: &SearchState<'_>,
        _: &Parameters,
    ) -> Result<Vec<SearchPoint>, DataError> {
        let mut out = Vec::new();
        scatter(state, &mut Rng::new(state.seed), state.count, &mut out);
        Ok(out)
    }
}
