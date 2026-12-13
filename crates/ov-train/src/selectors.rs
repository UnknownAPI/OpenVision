//! The selectors OpenVision itself brings, registered like an extension's.
//!
//! All of them read what a model says of itself. A model can be sure and
//! wrong, above all on pictures unlike those it learned from: none of these
//! numbers is a calibrated probability.

use std::sync::Arc;

use ov_core::data::{DataError, FieldKind, FieldValue, MetadataField, Parameters};
use ov_core::selection::{
    Predicted, Rating, SampleSelector, ScoredClass, SelectionCandidate, SelectorDescription,
    SelectorNeed,
};
use ov_core::training::TrainingParameter;
use ov_core::{
    Extension, ExtensionId, ExtensionManifest, Registrar, RegistryError, SDK_VERSION, Version,
};

/// Registers the selectors.
pub struct TrainExtension;

impl Extension for TrainExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("openvision.train"),
            name: "OpenVision Training".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: "Ways to choose samples for a review: what a model is unsure of, where \
                          two models disagree, and what is unlike everything annotated."
                .into(),
        }
    }

    fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
        for k in KINDS {
            registrar.register_sample_selector(Arc::new(*k));
        }
        Ok(())
    }
}

type Rate = fn(&SelectionCandidate<'_>, &Parameters) -> Option<Rating>;

#[derive(Clone, Copy)]
struct Kind {
    id: &'static str,
    name: &'static str,
    about: &'static str,
    limit: &'static str,
    needs: &'static [SelectorNeed],
    parameters: &'static [Number],
    rate: Rate,
}

/// A parameter that is a number.
struct Number {
    id: &'static str,
    name: &'static str,
    about: &'static str,
    usual: f64,
}

const BOUNDARY: Number = Number {
    id: "threshold",
    name: "Threshold",
    about: "The score at which the decision changes.",
    usual: 0.5,
};

const KINDS: &[Kind] = &[
    Kind {
        id: "openvision.confidence",
        name: "Low confidence",
        about: "Samples whose best class has a low score: 1 − the highest score.",
        limit: "A score is what the model says, not how often it is right. A model is often sure \
                of pictures unlike all it has learned from.",
        needs: &[SelectorNeed::Predictions],
        parameters: &[],
        rate: confidence,
    },
    Kind {
        id: "openvision.margin",
        name: "Small margin",
        about: "Samples where two classes are close: 1 − the distance of the two highest scores.",
        limit: "Only for models that choose one of at least two classes.",
        needs: &[SelectorNeed::Predictions],
        parameters: &[],
        rate: margin,
    },
    Kind {
        id: "openvision.entropy",
        name: "High entropy",
        about: "Samples whose scores are spread over many classes: the entropy of the scores, \
                divided by its highest possible value.",
        limit: "Only for models whose scores sum to 1. Classes the decoder does not list count \
                as one.",
        needs: &[SelectorNeed::Predictions],
        parameters: &[],
        rate: entropy,
    },
    Kind {
        id: "openvision.doubtful_objects",
        name: "Doubtful objects",
        about: "Samples with a found object whose score is near the threshold, where a little \
                more or less decides.",
        limit: "An object the model has not seen at all leaves no score: what is missed entirely \
                is not found this way. Export with a low score threshold to see doubtful ones.",
        needs: &[SelectorNeed::Predictions],
        parameters: &[BOUNDARY],
        rate: objects,
    },
    Kind {
        id: "openvision.boundary",
        name: "Near the limit",
        about: "Samples whose number, as an anomaly score, is near the limit between good and \
                bad, above or below it.",
        limit: "The distance is relative to the limit: it compares samples of one model, not \
                models.",
        needs: &[SelectorNeed::Number],
        parameters: &[BOUNDARY],
        rate: boundary,
    },
    Kind {
        id: "openvision.lowest",
        name: "Lowest number",
        about: "Samples with the lowest number, as the mean confidence of a segmentation or the \
                score of a line of text.",
        limit: "Large sure areas hide a small doubtful one in a mean.",
        needs: &[SelectorNeed::Number],
        parameters: &[],
        rate: lowest,
    },
    Kind {
        id: "openvision.highest",
        name: "Highest number",
        about: "Samples with the highest number, as the most anomalous ones.",
        limit: "The highest are often the clear cases, which teach the least.",
        needs: &[SelectorNeed::Number],
        parameters: &[],
        rate: highest,
    },
    Kind {
        id: "openvision.disagreement",
        name: "Two models disagree",
        about: "Samples of which two models say different things: how far their class scores are \
                apart, or how different the numbers of objects of each class are.",
        limit: "Models that learned from the same samples share their mistakes. Places of objects \
                are not compared.",
        needs: &[SelectorNeed::Predictions, SelectorNeed::SecondOpinion],
        parameters: &[],
        rate: disagreement,
    },
    Kind {
        id: "openvision.novelty",
        name: "Unlike what is annotated",
        about: "Samples whose picture is farthest from every annotated one.",
        limit: "It is as good as the vectors: plain image values see brightness and contrast, \
                an embedding sees what it was trained for. Broken pictures are unusual, too.",
        needs: &[SelectorNeed::Vectors],
        parameters: &[],
        rate: novelty,
    },
];

impl SampleSelector for Kind {
    fn describe(&self) -> SelectorDescription {
        SelectorDescription {
            id: self.id.into(),
            version: "1".into(),
            name: self.name.into(),
            description: self.about.into(),
            needs: self.needs.to_vec(),
            parameters: (self.parameters.iter())
                .map(|p| {
                    let mut field = MetadataField::new(p.id, p.name, FieldKind::Number);
                    field.description = p.about.into();
                    TrainingParameter::new(field, FieldValue::Number(p.usual))
                })
                .collect(),
            limitations: vec![self.limit.into()],
        }
    }

    fn rate(
        &self,
        candidates: &[SelectionCandidate<'_>],
        parameters: &Parameters,
    ) -> Result<Vec<Option<Rating>>, DataError> {
        Ok((candidates.iter())
            .map(|c| (self.rate)(c, parameters))
            .collect())
    }
}

fn rating(value: f64, why: String) -> Option<Rating> {
    value.is_finite().then_some(Rating { value, why })
}

fn threshold(parameters: &Parameters) -> f64 {
    (parameters.get("threshold").and_then(FieldValue::as_f64)).unwrap_or(0.5)
}

fn said(c: &ScoredClass) -> String {
    format!("\"{}\" {:.2}", c.class, c.score)
}

fn labels<'a>(c: &SelectionCandidate<'a>) -> Option<&'a [ScoredClass]> {
    (c.predicted.map(|p| p.labels.as_slice())).filter(|l| !l.is_empty())
}

fn confidence(c: &SelectionCandidate<'_>, _: &Parameters) -> Option<Rating> {
    let best = labels(c)?.first()?;
    rating(1.0 - best.score, format!("at best {}", said(best)))
}

fn margin(c: &SelectionCandidate<'_>, _: &Parameters) -> Option<Rating> {
    let [first, second, ..] = labels(c)? else {
        return None;
    };
    rating(
        1.0 - (first.score - second.score),
        format!("{} against {}", said(first), said(second)),
    )
}

fn entropy(c: &SelectionCandidate<'_>, _: &Parameters) -> Option<Rating> {
    let labels = labels(c)?;
    let mut shares: Vec<f64> = labels.iter().map(|l| l.score.clamp(0.0, 1.0)).collect();
    let sum: f64 = shares.iter().sum();
    if sum > 1.01 {
        return None;
    }
    if sum < 0.99 {
        shares.push(1.0 - sum);
    }
    if shares.len() < 2 {
        return None;
    }
    let total: f64 = (shares.iter().filter(|s| **s > 0.0))
        .map(|s| -s * s.ln())
        .sum();
    let value = total / (shares.len() as f64).ln();
    rating(
        value,
        format!("entropy {value:.2} of 1 over {} classes", shares.len()),
    )
}

fn objects(c: &SelectionCandidate<'_>, parameters: &Parameters) -> Option<Rating> {
    let limit = threshold(parameters);
    let away = |o: &&ScoredClass| (o.score - limit).abs();
    let nearest = (c.predicted?.objects.iter()).min_by(|a, b| away(a).total_cmp(&away(b)))?;
    rating(
        1.0 - away(&nearest),
        format!("{} near the threshold {limit:.2}", said(nearest)),
    )
}

fn boundary(c: &SelectionCandidate<'_>, parameters: &Parameters) -> Option<Rating> {
    let (limit, number) = (threshold(parameters), c.number?);
    let away = (number - limit).abs() / limit.abs().max(f64::MIN_POSITIVE);
    rating(
        1.0 / (1.0 + away),
        format!("{number:.4} near the limit {limit:.4}"),
    )
}

fn lowest(c: &SelectionCandidate<'_>, _: &Parameters) -> Option<Rating> {
    rating(-c.number?, format!("only {:.4}", c.number?))
}

fn highest(c: &SelectionCandidate<'_>, _: &Parameters) -> Option<Rating> {
    rating(c.number?, format!("as much as {:.4}", c.number?))
}

fn disagreement(c: &SelectionCandidate<'_>, _: &Parameters) -> Option<Rating> {
    let (one, two) = (c.predicted?, c.second?);
    let of = |p: &Predicted, class: &str| -> f64 {
        (p.labels.iter().filter(|l| l.class == class))
            .map(|l| l.score)
            .sum()
    };
    let classes = |pick: fn(&Predicted) -> &Vec<ScoredClass>| {
        let mut all: Vec<&str> = (pick(one).iter().chain(pick(two)))
            .map(|l| l.class.as_str())
            .collect();
        all.sort_unstable();
        all.dedup();
        all
    };
    if let Some((a, b)) = one.labels.first().zip(two.labels.first()) {
        let away: f64 = (classes(|p| &p.labels).iter())
            .map(|class| (of(one, class) - of(two, class)).abs())
            .sum();
        return rating(away / 2.0, format!("{} and {}", said(a), said(b)));
    }
    let count =
        |p: &Predicted, class: &str| p.objects.iter().filter(|o| o.class == class).count() as f64;
    let all = classes(|p| &p.objects);
    let (mut apart, mut most) = (0.0, 0.0);
    for class in all {
        let (a, b) = (count(one, class), count(two, class));
        apart += (a - b).abs();
        most += a.max(b);
    }
    rating(
        if most > 0.0 { apart / most } else { 0.0 },
        format!(
            "{} objects and {} objects",
            one.objects.len(),
            two.objects.len()
        ),
    )
}

fn novelty(c: &SelectionCandidate<'_>, _: &Parameters) -> Option<Rating> {
    let away = c.known_within?;
    rating(away, format!("{away:.3} from the nearest annotated one"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use ov_core::Registry;
    use ov_core::data::SampleId;

    fn said_of(labels: &[(&str, f64)], objects: &[(&str, f64)]) -> Predicted {
        let of = |all: &[(&str, f64)]| {
            (all.iter())
                .map(|(class, score)| ScoredClass {
                    class: (*class).into(),
                    score: *score,
                })
                .collect()
        };
        Predicted {
            labels: of(labels),
            objects: of(objects),
        }
    }

    fn rate(id: &str, one: &Predicted, two: Option<&Predicted>, number: f64) -> Option<f64> {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&TrainExtension).unwrap();
        let sample = SampleId::from("s1");
        let c = SelectionCandidate {
            sample: &sample,
            predicted: Some(one),
            second: two,
            number: Some(number),
            vector: None,
            known_within: None,
        };
        let parameters = Parameters::new();
        let all = registry
            .sample_selectors()
            .rate(id, &[c], &parameters)
            .unwrap();
        all[0].as_ref().map(|r| r.value)
    }

    fn near(a: Option<f64>, b: f64) {
        assert!((a.unwrap() - b).abs() < 1e-9, "{a:?} is not {b}");
    }

    #[test]
    fn what_a_model_is_unsure_of_is_rated_as_the_books_say() {
        let p = said_of(&[("a", 0.5), ("b", 0.25), ("c", 0.25)], &[]);
        near(rate("openvision.confidence", &p, None, 0.0), 0.5);
        near(rate("openvision.margin", &p, None, 0.0), 0.75);
        // 1.5 bits of at most log2(3).
        near(rate("openvision.entropy", &p, None, 0.0), 1.5 / 3f64.log2());
        // Independent classes have no common entropy; one class no margin.
        let many = said_of(&[("a", 0.9), ("b", 0.8)], &[]);
        assert_eq!(rate("openvision.entropy", &many, None, 0.0), None);
        let one = said_of(&[("a", 0.9)], &[]);
        assert_eq!(rate("openvision.margin", &one, None, 0.0), None);
        let o = said_of(&[], &[("a", 0.95), ("a", 0.4)]);
        near(rate("openvision.doubtful_objects", &o, None, 0.0), 0.9);
        assert_eq!(rate("openvision.confidence", &o, None, 0.0), None);
        near(rate("openvision.boundary", &o, None, 0.75), 1.0 / 1.5);
    }

    #[test]
    fn two_models_are_compared() {
        let a = said_of(&[("a", 0.9), ("b", 0.1)], &[]);
        let b = said_of(&[("b", 0.6), ("a", 0.4)], &[]);
        near(rate("openvision.disagreement", &a, Some(&b), 0.0), 0.5);
        near(rate("openvision.disagreement", &a, Some(&a), 0.0), 0.0);
        let x = said_of(&[], &[("a", 0.9), ("a", 0.8), ("b", 0.7)]);
        let y = said_of(&[], &[("a", 0.9)]);
        near(
            rate("openvision.disagreement", &x, Some(&y), 0.0),
            2.0 / 3.0,
        );
        assert_eq!(rate("openvision.disagreement", &x, None, 0.0), None);
    }
}
