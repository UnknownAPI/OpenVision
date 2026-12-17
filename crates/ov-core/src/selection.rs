//! Choosing samples for a person to look at next (ADR 0072): what an
//! extension gives when it knows another reason why a sample is worth it.
//!
//! A [`SampleSelector`] rates samples by what is known of them: what a
//! model said, and a vector of their picture. It does not choose: which
//! samples may be chosen at all, how many, and that they are not all alike
//! is decided outside, the same for every selector.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::data::{DataError, Parameters, SampleId};
use crate::training::TrainingParameter;

/// What a selector needs to know.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectorNeed {
    /// What a model says of the sample.
    Predictions,
    /// What a second model says of it.
    SecondOpinion,
    /// A number an output gives, as an anomaly score.
    Number,
    /// A vector of the picture.
    Vectors,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SelectorDescription {
    /// In the extension's namespace.
    pub id: String,
    pub version: String,
    pub name: String,
    pub description: String,
    pub needs: Vec<SelectorNeed>,
    pub parameters: Vec<TrainingParameter>,
    /// How the rating may be read, and how not.
    pub limitations: Vec<String>,
}

/// A class with the score a model gave it.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScoredClass {
    pub class: String,
    /// 0 to 1 for most models. It is what the model says, not a
    /// probability that it is right.
    pub score: f64,
}

/// What a model said of one sample.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Predicted {
    /// Of the whole sample, the highest score first.
    pub labels: Vec<ScoredClass>,
    /// Of every thing found in the picture.
    pub objects: Vec<ScoredClass>,
}

/// A sample that may be chosen.
#[derive(Clone, Debug)]
pub struct SelectionCandidate<'a> {
    pub sample: &'a SampleId,
    /// `None`: no model was asked, or it failed on this sample.
    pub predicted: Option<&'a Predicted>,
    pub second: Option<&'a Predicted>,
    pub number: Option<f64>,
    /// Vectors of one selection have the same length.
    pub vector: Option<&'a [f32]>,
    /// How far the vector is from the nearest sample that is annotated.
    pub known_within: Option<f64>,
}

/// How much a sample is worth a look.
#[derive(Clone, Debug, PartialEq)]
pub struct Rating {
    /// The higher, the sooner. Finite.
    pub value: f64,
    /// Why, for the person who looks: `"good" 0.52 against "scratch" 0.47`.
    pub why: String,
}

/// Something that says which samples are worth a look. Calls are contained:
/// a panic is an error of the selector.
pub trait SampleSelector: Send + Sync {
    fn describe(&self) -> SelectorDescription;
    /// One rating per candidate, in their order; `None` where it cannot
    /// say, and such samples are not chosen. The same candidates and
    /// parameters give the same ratings.
    fn rate(
        &self,
        candidates: &[SelectionCandidate<'_>],
        parameters: &Parameters,
    ) -> Result<Vec<Option<Rating>>, DataError>;
}

/// The selectors of every loaded extension.
#[derive(Clone, Default)]
pub struct SampleSelectors(pub(crate) BTreeMap<String, Arc<dyn SampleSelector>>);

impl SampleSelectors {
    pub fn describe(&self) -> Vec<SelectorDescription> {
        (self.0.iter())
            .filter_map(|(id, s)| contained(id, || Ok(s.describe())).ok())
            .collect()
    }

    /// Rates candidates with the selector `id`, after its parameters were
    /// checked and completed.
    pub fn rate(
        &self,
        id: &str,
        candidates: &[SelectionCandidate<'_>],
        given: &Parameters,
    ) -> Result<Vec<Option<Rating>>, DataError> {
        let Some(selector) = self.0.get(id) else {
            let known: Vec<&str> = self.0.keys().map(String::as_str).collect();
            return Err(DataError::new(
                "unknown-selector",
                format!("there is no selector `{id}`; there is {}", known.join(", ")),
            ));
        };
        let about = contained(id, || Ok(selector.describe()))?;
        let parameters = crate::training::complete(id, &about.parameters, given)?;
        let ratings = contained(id, || selector.rate(candidates, &parameters))?;
        if ratings.len() != candidates.len() {
            return Err(DataError::new(
                "invalid-selection",
                format!(
                    "`{id}` gave {} ratings for {} samples",
                    ratings.len(),
                    candidates.len()
                ),
            ));
        }
        if ratings.iter().flatten().any(|r| !r.value.is_finite()) {
            return Err(DataError::new(
                "invalid-selection",
                format!("a rating of `{id}` is not a finite number"),
            ));
        }
        Ok(ratings)
    }
}

pub(crate) fn contained<T>(
    id: &str,
    work: impl FnOnce() -> Result<T, DataError>,
) -> Result<T, DataError> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| {
        Err(DataError::new(
            "selector-panicked",
            format!("the selector `{id}` panicked"),
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{FieldKind, FieldValue, MetadataField};

    /// Gives what its parameter says: a rating too few, one that is no
    /// number, a panic, or a proper one.
    struct Odd;

    impl SampleSelector for Odd {
        fn describe(&self) -> SelectorDescription {
            SelectorDescription {
                id: "test.odd".into(),
                version: "1".into(),
                name: "Odd".into(),
                description: "Misbehaves.".into(),
                needs: vec![],
                parameters: vec![TrainingParameter::new(
                    MetadataField::new("how", "How", FieldKind::Text),
                    FieldValue::Text("well".into()),
                )],
                limitations: vec![],
            }
        }

        fn rate(
            &self,
            candidates: &[SelectionCandidate<'_>],
            parameters: &Parameters,
        ) -> Result<Vec<Option<Rating>>, DataError> {
            let rating = |value| {
                let why = "because".into();
                vec![Some(Rating { value, why }); candidates.len()]
            };
            match &parameters["how"] {
                FieldValue::Text(t) if t == "few" => Ok(vec![]),
                FieldValue::Text(t) if t == "nan" => Ok(rating(f64::NAN)),
                FieldValue::Text(t) if t == "panic" => panic!("on purpose"),
                _ => Ok(rating(1.0)),
            }
        }
    }

    #[test]
    fn a_selector_is_contained_and_its_ratings_are_checked() {
        let mut all = SampleSelectors::default();
        all.0.insert("test.odd".into(), Arc::new(Odd));
        assert_eq!(all.describe()[0].id, "test.odd");
        let sample = SampleId::from("s000001");
        let one = [SelectionCandidate {
            sample: &sample,
            predicted: None,
            second: None,
            number: None,
            vector: None,
            known_within: None,
        }];
        let rate = |id: &str, name: &str, value: FieldValue| {
            all.rate(id, &one, &Parameters::from([(name.into(), value)]))
        };
        let how = |how: &str| rate("test.odd", "how", FieldValue::Text(how.into()));
        assert_eq!(how("well").unwrap()[0].as_ref().unwrap().value, 1.0);
        assert!(all.rate("test.odd", &one, &Parameters::default()).is_ok());
        let code = |r: Result<Vec<Option<Rating>>, DataError>| r.unwrap_err().code;
        assert_eq!(code(how("few")), "invalid-selection");
        assert_eq!(code(how("nan")), "invalid-selection");
        assert_eq!(code(how("panic")), "selector-panicked");
        assert_eq!(
            code(rate("test.none", "how", FieldValue::Integer(1))),
            "unknown-selector"
        );
        assert!(rate("test.odd", "how", FieldValue::Integer(1)).is_err());
        assert!(rate("test.odd", "other", FieldValue::Integer(1)).is_err());
    }
}
