//! A sample selector from an extension (ADR 0072): `example.wanted_class`
//! puts forward the samples a model takes for one class, so that somebody
//! who has few pictures of a kind of defect finds more of them.

use std::sync::Arc;

use ov_core::Registrar;
use ov_core::data::{DataError, FieldKind, FieldValue, MetadataField, Parameters};
use ov_core::selection::{
    Rating, SampleSelector, SelectionCandidate, SelectorDescription, SelectorNeed,
};
use ov_core::training::TrainingParameter;

pub const WANTED: &str = "example.wanted_class";

struct WantedClass;

impl SampleSelector for WantedClass {
    fn describe(&self) -> SelectorDescription {
        let mut class = MetadataField::new("class", "Class", FieldKind::Text);
        class.description = "The identifier of the class more samples are wanted of.".into();
        SelectorDescription {
            id: WANTED.into(),
            version: "1".into(),
            name: "Wanted class".into(),
            description: "The samples a model is most sure to show one class.".into(),
            needs: vec![SelectorNeed::Predictions],
            parameters: vec![TrainingParameter::new(class, FieldValue::Text("".into()))],
            limitations: vec![
                "It finds more of what the model knows already, not what it misses.".into(),
            ],
        }
    }

    fn rate(
        &self,
        candidates: &[SelectionCandidate<'_>],
        parameters: &Parameters,
    ) -> Result<Vec<Option<Rating>>, DataError> {
        let wanted = match parameters.get("class") {
            Some(FieldValue::Text(t)) if !t.is_empty() => t,
            _ => {
                return Err(DataError::new(
                    "invalid-parameter",
                    "say which `class` is wanted",
                ));
            }
        };
        let rate = |c: &SelectionCandidate<'_>| {
            let predicted = c.predicted?;
            let all = predicted.labels.iter().chain(&predicted.objects);
            let best = (all.filter(|s| s.class == *wanted).map(|s| s.score)).reduce(f64::max)?;
            Some(Rating {
                value: best,
                why: format!("the model says {wanted}, {best:.2}"),
            })
        };
        Ok(candidates.iter().map(rate).collect())
    }
}

pub fn register(registrar: &mut Registrar) {
    registrar.register_sample_selector(Arc::new(WantedClass));
}
