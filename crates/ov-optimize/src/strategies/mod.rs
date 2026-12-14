//! The searches that come with OpenVision, registered like those of any
//! extension.

mod bayes;
mod evolution;
mod grid;
mod local;
mod process;
mod random;

use std::sync::Arc;

use ov_core::data::{FieldKind, FieldValue, MetadataField, Parameters};
use ov_core::search::{AxisKind, Coordinate, Observation, SearchAxis, SearchPoint, SearchState};
use ov_core::training::TrainingParameter;
use ov_core::{
    Extension, ExtensionId, ExtensionManifest, Registrar, RegistryError, SDK_VERSION, Version,
};
use ov_metrics::statistics::Rng;

/// Registers the searches.
pub struct OptimizeExtension;

impl Extension for OptimizeExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("openvision.search"),
            name: "OpenVision Search".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: "Searches for better settings: grid, random, local, Bayesian and \
                          evolutionary."
                .into(),
        }
    }

    fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
        registrar.register_search_strategy(Arc::new(grid::Grid));
        registrar.register_search_strategy(Arc::new(random::Random));
        registrar.register_search_strategy(Arc::new(local::Local));
        registrar.register_search_strategy(Arc::new(bayes::Bayes));
        registrar.register_search_strategy(Arc::new(evolution::Evolution));
        Ok(())
    }
}

/// How often a place is drawn before a space counts as used up.
const DRAWS: usize = 20_000;

fn anywhere(axis: &SearchAxis, rng: &mut Rng) -> Coordinate {
    match axis.kind {
        AxisKind::Continuous => Coordinate::At(rng.uniform()),
        AxisKind::Ordered { values } | AxisKind::Unordered { values } => {
            Coordinate::Step(rng.below(values as usize) as u32)
        }
    }
}

/// Adds random points until `wanted` are there or none seems to be left.
fn scatter(state: &SearchState<'_>, rng: &mut Rng, wanted: usize, out: &mut Vec<SearchPoint>) {
    for _ in 0..DRAWS {
        if out.len() >= wanted {
            return;
        }
        let point: SearchPoint = state.axes.iter().map(|a| anywhere(a, rng)).collect();
        if !out.contains(&point) && (state.allowed)(&point) {
            out.push(point);
        }
    }
}

/// The best trial by its requirements, then the first objective, then the
/// next one where that is the same. The earlier one of equals.
fn incumbent(observations: &[Observation]) -> Option<&Observation> {
    let order = |a: &Observation, b: &Observation| {
        (a.violation.max(0.0).total_cmp(&b.violation.max(0.0))).then_with(|| {
            let pairs = a.losses.iter().flatten().zip(b.losses.iter().flatten());
            pairs
                .map(|(x, y)| x.total_cmp(y))
                .find(|c| c.is_ne())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
    };
    let measured = observations.iter().filter(|o| o.losses.is_some());
    measured.min_by(|a, b| order(a, b))
}

fn whole(id: &str, name: &str, about: &str, default: i64, range: (f64, f64)) -> TrainingParameter {
    let mut field = MetadataField::new(id, name, FieldKind::Integer);
    field.description = about.into();
    (field.minimum, field.maximum) = (Some(range.0), Some(range.1));
    TrainingParameter::new(field, FieldValue::Integer(default))
}

fn number(id: &str, name: &str, about: &str, default: f64, range: (f64, f64)) -> TrainingParameter {
    let mut field = MetadataField::new(id, name, FieldKind::Number);
    field.description = about.into();
    (field.minimum, field.maximum) = (Some(range.0), Some(range.1));
    TrainingParameter::new(field, FieldValue::Number(default))
}

/// A parameter that was completed and checked.
fn value(parameters: &Parameters, id: &str) -> f64 {
    parameters
        .get(id)
        .and_then(FieldValue::as_f64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;
