//! Looking for better settings (ADR 0077): what an extension gives when it
//! knows another way to choose the next trials.
//!
//! A [`SearchStrategy`] sees a space of axes, what earlier trials gave, and
//! says which points to try next. It knows nothing of workflows, samples or
//! files: what an axis stands for, whether a trial is allowed, how it is
//! measured and what is kept of it is decided outside, the same for every
//! strategy. It keeps nothing between calls either, so a search goes on
//! after an interruption as if there had been none.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::data::{DataError, Parameters};
use crate::training::TrainingParameter;

/// What the positions on an axis are.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum AxisKind {
    /// Every position from 0 to 1. A logarithmic range is already spread
    /// evenly.
    Continuous,
    /// This many values in their order: whole numbers, steps.
    Ordered { values: u32 },
    /// This many values without an order: models, modes.
    Unordered { values: u32 },
}

/// One thing that is varied.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchAxis {
    pub id: String,
    pub kind: AxisKind,
}

impl SearchAxis {
    /// Where a position lies between 0 and 1: what a model of the space
    /// computes with.
    pub fn unit(&self, at: Coordinate) -> f64 {
        match (self.kind, at) {
            (_, Coordinate::At(x)) => x,
            (
                AxisKind::Ordered { values } | AxisKind::Unordered { values },
                Coordinate::Step(n),
            ) => {
                if values > 1 {
                    f64::from(n) / f64::from(values - 1)
                } else {
                    0.5
                }
            }
            (AxisKind::Continuous, Coordinate::Step(_)) => 0.5,
        }
    }

    /// Whether it is a position on this axis.
    pub fn has(&self, at: Coordinate) -> bool {
        match (self.kind, at) {
            (AxisKind::Continuous, Coordinate::At(x)) => (0.0..=1.0).contains(&x),
            (
                AxisKind::Ordered { values } | AxisKind::Unordered { values },
                Coordinate::Step(n),
            ) => n < values,
            _ => false,
        }
    }
}

/// A position on an axis.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Coordinate {
    /// On a continuous axis, from 0 to 1.
    At(f64),
    /// On the others: the number of the value, from 0.
    Step(u32),
}

/// One position per axis, in their order.
pub type SearchPoint = Vec<Coordinate>;

/// What a trial gave.
#[derive(Clone, Debug, PartialEq)]
pub struct Observation {
    pub point: SearchPoint,
    /// Axes without a meaning in this trial, because of what another one
    /// was set to.
    pub idle: Vec<bool>,
    /// One number per objective, the lower the better; `None` when the trial
    /// failed or a number is not defined.
    pub losses: Option<Vec<f64>>,
    /// How far it is from meeting every requirement; 0: it meets them.
    pub violation: f64,
}

impl Observation {
    /// It was measured and meets every requirement.
    pub fn usable(&self) -> bool {
        self.losses.is_some() && self.violation <= 0.0
    }
}

/// What a strategy is asked.
pub struct SearchState<'a> {
    pub axes: &'a [SearchAxis],
    pub objectives: usize,
    /// Every trial so far, in their order; the first one is what is there
    /// today.
    pub observations: &'a [Observation],
    /// Of this call: the same question gets the same answer.
    pub seed: u64,
    /// How many points are wanted.
    pub count: usize,
    /// How many trials there will be at most, those before included.
    pub budget: u64,
    /// Whether a point may be tried: it meets the rules of the space and was
    /// not tried before.
    pub allowed: &'a (dyn Fn(&SearchPoint) -> bool + 'a),
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchDescription {
    /// In the extension's namespace.
    pub id: String,
    pub version: String,
    pub name: String,
    /// What it does, with the name of the method where it has one.
    pub description: String,
    pub parameters: Vec<TrainingParameter>,
    /// Whether it compares several objectives by itself, rather than only
    /// the first one.
    pub several_objectives: bool,
    pub limitations: Vec<String>,
}

/// Something that says what to try next. Calls are contained: a panic is an
/// error of the strategy.
pub trait SearchStrategy: Send + Sync {
    fn describe(&self) -> SearchDescription;
    /// At most `count` points that are allowed and differ from each other;
    /// none when there is nothing left to try.
    fn propose(
        &self,
        state: &SearchState<'_>,
        parameters: &Parameters,
    ) -> Result<Vec<SearchPoint>, DataError>;
    /// Why it cannot search this space, such as a grid over a continuous
    /// axis.
    fn refuses(&self, axes: &[SearchAxis], parameters: &Parameters) -> Option<String> {
        let _ = (axes, parameters);
        None
    }
}

/// The strategies of every loaded extension.
#[derive(Clone, Default)]
pub struct SearchStrategies(pub(crate) BTreeMap<String, Arc<dyn SearchStrategy>>);

impl SearchStrategies {
    pub fn describe(&self) -> Vec<SearchDescription> {
        (self.0.iter())
            .filter_map(|(id, s)| contained(id, || Ok(s.describe())).ok())
            .collect()
    }

    fn find(&self, id: &str) -> Result<&Arc<dyn SearchStrategy>, DataError> {
        self.0.get(id).ok_or_else(|| {
            let known: Vec<&str> = self.0.keys().map(String::as_str).collect();
            DataError::new(
                "unknown-strategy",
                format!("there is no search `{id}`; there is {}", known.join(", ")),
            )
        })
    }

    /// Its description and every parameter with its value, if it can search
    /// the space.
    pub fn check(
        &self,
        id: &str,
        axes: &[SearchAxis],
        given: &Parameters,
    ) -> Result<(SearchDescription, Parameters), DataError> {
        let strategy = self.find(id)?;
        let about = contained(id, || Ok(strategy.describe()))?;
        let parameters = crate::training::complete(id, &about.parameters, given)?;
        match contained(id, || Ok(strategy.refuses(axes, &parameters)))? {
            Some(why) => Err(DataError::new("invalid-search", format!("`{id}`: {why}"))),
            None => Ok((about, parameters)),
        }
    }

    /// Asks for the next points. What is not allowed, is no point of the
    /// space or comes twice is an error of the strategy.
    pub fn propose(
        &self,
        id: &str,
        state: &SearchState<'_>,
        given: &Parameters,
    ) -> Result<Vec<SearchPoint>, DataError> {
        let (_, parameters) = self.check(id, state.axes, given)?;
        let strategy = self.find(id)?;
        let points = contained(id, || strategy.propose(state, &parameters))?;
        let wrong = |why: &str| {
            let text = format!("`{id}` proposed a point that {why}");
            Err(DataError::new("invalid-proposal", text))
        };
        if points.len() > state.count {
            return wrong("nobody asked for");
        }
        for (i, p) in points.iter().enumerate() {
            let fits = p.len() == state.axes.len()
                && state.axes.iter().zip(p).all(|(axis, at)| axis.has(*at));
            if !fits {
                return wrong("is not in the space");
            }
            if !(state.allowed)(p) {
                return wrong("is not allowed or was tried before");
            }
            if points[..i].contains(p) {
                return wrong("it had proposed already");
            }
        }
        Ok(points)
    }
}

pub(crate) fn contained<T>(
    id: &str,
    work: impl FnOnce() -> Result<T, DataError>,
) -> Result<T, DataError> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| {
        Err(DataError::new(
            "strategy-panicked",
            format!("the search `{id}` panicked"),
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{FieldKind, FieldValue, MetadataField};

    struct Odd;

    impl SearchStrategy for Odd {
        fn describe(&self) -> SearchDescription {
            SearchDescription {
                id: "test.odd".into(),
                version: "1".into(),
                name: "Odd".into(),
                description: "Misbehaves.".into(),
                parameters: vec![TrainingParameter::new(
                    MetadataField::new("how", "How", FieldKind::Text),
                    FieldValue::Text("well".into()),
                )],
                several_objectives: false,
                limitations: vec![],
            }
        }

        fn propose(
            &self,
            _: &SearchState<'_>,
            parameters: &Parameters,
        ) -> Result<Vec<SearchPoint>, DataError> {
            use Coordinate::{At, Step};
            match &parameters["how"] {
                FieldValue::Text(t) if t == "panic" => panic!("on purpose"),
                FieldValue::Text(t) if t == "outside" => Ok(vec![vec![At(2.0), Step(0)]]),
                FieldValue::Text(t) if t == "short" => Ok(vec![vec![At(0.5)]]),
                FieldValue::Text(t) if t == "forbidden" => Ok(vec![vec![At(0.5), Step(1)]]),
                FieldValue::Text(t) if t == "twice" => Ok(vec![vec![At(0.5), Step(0)]; 2]),
                FieldValue::Text(t) if t == "many" => Ok(vec![vec![At(0.5), Step(0)]; 3]),
                _ => Ok(vec![vec![At(0.5), Step(0)]]),
            }
        }
    }

    #[test]
    fn a_strategy_is_contained_and_its_points_are_checked() {
        let mut all = SearchStrategies::default();
        all.0.insert("test.odd".into(), Arc::new(Odd));
        let axes = [
            SearchAxis {
                id: "a".into(),
                kind: AxisKind::Continuous,
            },
            SearchAxis {
                id: "b".into(),
                kind: AxisKind::Unordered { values: 2 },
            },
        ];
        let state = SearchState {
            axes: &axes,
            objectives: 1,
            observations: &[],
            seed: 1,
            count: 2,
            budget: 10,
            allowed: &|p| p[1] == Coordinate::Step(0),
        };
        let ask = |how: &str| {
            let given = Parameters::from([("how".into(), FieldValue::Text(how.into()))]);
            all.propose("test.odd", &state, &given)
        };
        assert_eq!(ask("well").unwrap().len(), 1);
        for how in ["outside", "short", "forbidden", "twice", "many"] {
            assert_eq!(ask(how).unwrap_err().code, "invalid-proposal", "{how}");
        }
        assert_eq!(ask("panic").unwrap_err().code, "strategy-panicked");
        let none = all.propose("test.none", &state, &Parameters::default());
        assert_eq!(none.unwrap_err().code, "unknown-strategy");
    }
}
