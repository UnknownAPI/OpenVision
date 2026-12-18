//! How far two annotators agree: people, or a person and a workflow. The
//! numbers say where they differ, never who is right.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::data::{Annotation, ClassRole, Geometry, ReviewState, SampleId, Shapes, Source};
use ov_metrics::detection::{
    ImageObjects, PredictedObject, PredictionFate, TruthObject, match_objects,
};
use ov_metrics::overlap::convex_iou;
use ov_metrics::statistics::{Kappa, Summary, cohens_kappa, summarise};
use serde::{Deserialize, Serialize};

use crate::edit::LANDMARKS;
use crate::files::{Result, error};
use crate::quality::metrics;
use crate::query::Query;
use crate::snapshot::{Snapshot, Watch};

/// Samples a report lists.
const LISTED: usize = 500;

/// The intersection over union of two geometries of one image. Convex
/// outlines are cut exactly; everything else is compared pixel by pixel.
/// `None` when one of them has no area.
pub fn overlap(
    shapes: Shapes<'_>,
    a: &Geometry,
    b: &Geometry,
    (width, height): (u32, u32),
) -> std::result::Result<Option<f64>, String> {
    let paints = |g: &Geometry| shapes.registry().overlay(&g.ty).is_some_and(|o| o.paints());
    if !paints(a) && !paints(b) {
        let (first, second) = (shapes.outlines(a)?, shapes.outlines(b)?);
        if first.is_empty() || second.is_empty() {
            return Ok(None);
        }
        // What lies beyond the image cannot be seen and does not count.
        let inside = |o: &[Vec<[f64; 2]>]| {
            o.iter().flatten().all(|[x, y]| {
                *x >= 0.0 && *y >= 0.0 && *x <= f64::from(width) && *y <= f64::from(height)
            })
        };
        if let ([first], [second], true) = (
            first.as_slice(),
            second.as_slice(),
            inside(&first) && inside(&second),
        ) {
            if let Ok(found) = convex_iou(first, second) {
                return Ok(found.value());
            }
        }
    }
    let (first, second) = (
        shapes.mask(a, width, height)?,
        shapes.mask(b, width, height)?,
    );
    first.iou(&second).map_err(|e| e.to_string())
}

/// Whose annotations: all conditions given must hold.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Annotator {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub source: Option<Source>,
    /// Only what counts as ground truth, or only what does not.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub truth: Option<bool>,
}

impl Annotator {
    fn made(&self, a: &Annotation) -> bool {
        a.state != ReviewState::Rejected
            && self.author.as_ref().is_none_or(|w| w == &a.author)
            && self.source.is_none_or(|s| s == a.source)
            && self.truth.is_none_or(|t| t == a.is_truth())
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgreementRequest {
    #[serde(default)]
    pub query: Query,
    pub first: Annotator,
    pub second: Annotator,
    /// Two things are the same one from this overlap on; 0.5 when left
    /// out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub minimum_overlap: Option<f64>,
}

/// How the things with an area compare.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ObjectAgreement {
    /// Marked by both.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub both: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub only_first: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub only_second: u64,
    /// Of those marked by both: the overlap.
    pub overlap: Summary,
    /// Of those marked by both: whether the class is the same.
    pub classes: Kappa,
    /// Class of the first, class of the second, how many.
    #[cfg_attr(feature = "ts", ts(type = "Record<string, Record<string, number>>"))]
    pub confusion: BTreeMap<String, BTreeMap<String, u64>>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LabelAgreement {
    /// Samples both gave exactly one label.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples: u64,
    pub kappa: Kappa,
    #[cfg_attr(feature = "ts", ts(type = "Record<string, Record<string, number>>"))]
    pub confusion: BTreeMap<String, BTreeMap<String, u64>>,
}

/// A sample on which the two differ.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Disagreement {
    pub sample: SampleId,
    pub about: Vec<String>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgreementReport {
    /// Samples both annotated.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub only_first: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub only_second: u64,
    pub minimum_overlap: f64,
    pub labels: LabelAgreement,
    pub objects: ObjectAgreement,
    /// Distance in pixels between landmarks of the same name, by name.
    pub landmarks: BTreeMap<String, Summary>,
    /// Second minus first, by quantity and unit (`diameter [mm]`).
    pub measurements: BTreeMap<String, Summary>,
    pub disagreements: Vec<Disagreement>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub disagreement_count: u64,
    /// Geometries that could not be compared.
    pub problems: BTreeSet<String>,
}

type Pairs = BTreeMap<String, BTreeMap<String, u64>>;

fn kappa(pairs: &Pairs) -> Result<Kappa> {
    let names: BTreeSet<&String> = pairs
        .iter()
        .flat_map(|(a, row)| std::iter::once(a).chain(row.keys()))
        .collect();
    let table: Vec<Vec<u64>> = names
        .iter()
        .map(|a| {
            names
                .iter()
                .map(|b| pairs.get(*a).and_then(|r| r.get(*b)).copied().unwrap_or(0))
                .collect()
        })
        .collect();
    cohens_kappa(&table).map_err(metrics)
}

/// The named positions of a landmarks geometry; those marked missing have
/// none.
pub fn landmarks_of(geometry: &Geometry) -> BTreeMap<String, ([f64; 2], bool)> {
    let value = serde_json::to_value(&geometry.value).unwrap_or_default();
    let mut found = BTreeMap::new();
    for p in value["points"].as_array().into_iter().flatten() {
        let seen = p["visibility"].as_str().unwrap_or("visible");
        let place = (p["position"]["x"].as_f64(), p["position"]["y"].as_f64());
        if let (Some(name), (Some(x), Some(y)), true) =
            (p["name"].as_str(), place, seen != "missing")
        {
            found.insert(name.to_owned(), ([x, y], seen == "visible"));
        }
    }
    found
}

impl Snapshot {
    /// Compares what two annotators said about the same samples.
    pub fn agreement(
        &self,
        request: &AgreementRequest,
        shapes: Shapes<'_>,
        watch: &Watch<'_>,
    ) -> Result<AgreementReport> {
        if request.first == request.second {
            return error("invalid-selection", "name two different annotators");
        }
        let least = request.minimum_overlap.unwrap_or(0.5);
        if !(least > 0.0 && least <= 1.0) {
            return error("invalid-selection", "the overlap is above 0 and at most 1");
        }
        let schema = &self.header().schema;
        let label = |a: &&Annotation| {
            schema
                .class(&a.class)
                .is_some_and(|c| c.role == ClassRole::Label)
        };
        let (mut samples, mut only_first, mut only_second) = (0, 0, 0);
        let (mut labels, mut classes) = (Pairs::new(), Pairs::new());
        let mut labelled = 0;
        let (mut both, mut alone_first, mut alone_second) = (0, 0, 0);
        let mut overlaps = Vec::new();
        let mut distances: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        let mut differences: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        let mut disagreements = Vec::new();
        let mut disagreement_count = 0;
        let mut problems = BTreeSet::new();
        let found = self.select(&request.query, watch)?;
        let total = found.len() as u64;
        for (done, id) in found.iter().enumerate() {
            watch.step(done as u64, total)?;
            let sample = self.get(id)?;
            let of = |who: &Annotator| -> Vec<&Annotation> {
                sample.annotations.iter().filter(|a| who.made(a)).collect()
            };
            let (first, second) = (of(&request.first), of(&request.second));
            match (first.is_empty(), second.is_empty()) {
                (true, true) => continue,
                (false, true) => {
                    only_first += 1;
                    continue;
                }
                (true, false) => {
                    only_second += 1;
                    continue;
                }
                (false, false) => samples += 1,
            }
            let mut about = Vec::new();
            let one = |all: &[&Annotation]| {
                let names: BTreeSet<String> = all
                    .iter()
                    .filter(|a| label(a))
                    .map(|a| a.class.clone())
                    .collect();
                match names.len() {
                    1 => names.into_iter().next(),
                    _ => None,
                }
            };
            if let (Some(a), Some(b)) = (one(&first), one(&second)) {
                labelled += 1;
                if a != b {
                    about.push(format!("label: {a} or {b}"));
                }
                *labels.entry(a).or_default().entry(b).or_default() += 1;
            }

            // Things with an area, image by image. What they are called is
            // compared afterwards, so the matching must not look at it.
            let roles: BTreeSet<Option<&String>> = first
                .iter()
                .chain(&second)
                .map(|a| a.image.as_ref())
                .collect();
            for role in roles {
                let Some(image) = sample.image(role.map(String::as_str)) else {
                    continue;
                };
                let size = (image.width, image.height);
                let areas = |all: &[&Annotation]| -> Vec<(String, Geometry)> {
                    all.iter()
                        .filter(|a| a.image.as_ref() == role)
                        .filter_map(|a| Some((a.class.clone(), a.geometry.clone()?)))
                        .filter(|(_, g)| {
                            g.ty.as_str() != LANDMARKS
                                && shapes.outlines(g).is_ok_and(|o| !o.is_empty())
                        })
                        .collect()
                };
                let (a, b) = (areas(&first), areas(&second));
                let thing = String::from("thing");
                let objects = ImageObjects {
                    predictions: b
                        .iter()
                        .map(|_| PredictedObject {
                            class: thing.clone(),
                            score: 1.0,
                        })
                        .collect(),
                    truths: a
                        .iter()
                        .map(|_| TruthObject {
                            class: thing.clone(),
                            ignore: false,
                        })
                        .collect(),
                };
                let problem = std::cell::RefCell::new(None);
                let matching = match_objects(&objects, least, None, |p, t| {
                    overlap(shapes, &a[t].1, &b[p].1, size)
                        .unwrap_or_else(|e| {
                            problem.replace(Some(e));
                            None
                        })
                        .unwrap_or(0.0)
                })
                .map_err(metrics)?;
                problems.extend(problem.into_inner());
                for (p, fate) in matching.predictions.iter().enumerate() {
                    if let PredictionFate::Matched { truth, overlap } = fate {
                        both += 1;
                        overlaps.push(*overlap);
                        let (x, y) = (&a[*truth].0, &b[p].0);
                        if x != y {
                            about.push(format!("class: {x} or {y}"));
                        }
                        *classes
                            .entry(x.clone())
                            .or_default()
                            .entry(y.clone())
                            .or_default() += 1;
                    } else {
                        alone_second += 1;
                        about.push(format!("{} only by the second", b[p].0));
                    }
                }
                for (t, partner) in matching.truths.iter().enumerate() {
                    if partner.is_none() {
                        alone_first += 1;
                        about.push(format!("{} only by the first", a[t].0));
                    }
                }
            }

            // Landmarks and measurements of the same class, when each said
            // it once.
            let single = |all: &[&Annotation], class: &str, with: fn(&Annotation) -> bool| {
                let mut of = all.iter().filter(|a| a.class == class && with(a));
                match (of.next(), of.next()) {
                    (Some(a), None) => Some((*a).clone()),
                    _ => None,
                }
            };
            let names: BTreeSet<&String> = first.iter().map(|a| &a.class).collect();
            for class in names {
                let marked: fn(&Annotation) -> bool = |a| {
                    a.geometry
                        .as_ref()
                        .is_some_and(|g| g.ty.as_str() == LANDMARKS)
                };
                if let (Some(a), Some(b)) = (
                    single(&first, class, marked),
                    single(&second, class, marked),
                ) {
                    if let (Some(a), Some(b)) = (&a.geometry, &b.geometry) {
                        let other = landmarks_of(b);
                        for (name, (p, _)) in landmarks_of(a) {
                            if let Some((q, _)) = other.get(&name) {
                                distances
                                    .entry(name)
                                    .or_default()
                                    .push((p[0] - q[0]).hypot(p[1] - q[1]));
                            }
                        }
                    }
                }
                let (Some(a), Some(b)) = (
                    single(&first, class, |a| a.measurement.is_some()),
                    single(&second, class, |a| a.measurement.is_some()),
                ) else {
                    continue;
                };
                if let (Some(a), Some(b)) = (&a.measurement, &b.measurement) {
                    if let (Some(x), Some(y)) = (a.value, b.value) {
                        if a.unit == b.unit && a.quantity == b.quantity {
                            differences
                                .entry(format!("{} [{}]", a.quantity, a.unit))
                                .or_default()
                                .push(y - x);
                        } else {
                            about.push(format!(
                                "measurement: {} in {} or {} in {}",
                                a.quantity, a.unit, b.quantity, b.unit
                            ));
                        }
                    }
                }
            }
            if !about.is_empty() {
                disagreement_count += 1;
                if disagreements.len() < LISTED {
                    disagreements.push(Disagreement {
                        sample: id.clone(),
                        about,
                    });
                }
            }
        }
        let summaries = |all: BTreeMap<String, Vec<f64>>| -> Result<BTreeMap<String, Summary>> {
            all.into_iter()
                .map(|(name, values)| Ok((name, summarise(&values).map_err(metrics)?)))
                .collect()
        };
        Ok(AgreementReport {
            samples,
            only_first,
            only_second,
            minimum_overlap: least,
            labels: LabelAgreement {
                samples: labelled,
                kappa: kappa(&labels)?,
                confusion: labels,
            },
            objects: ObjectAgreement {
                both,
                only_first: alone_first,
                only_second: alone_second,
                overlap: summarise(&overlaps).map_err(metrics)?,
                classes: kappa(&classes)?,
                confusion: classes,
            },
            landmarks: summaries(distances)?,
            measurements: summaries(differences)?,
            disagreements,
            disagreement_count,
            problems,
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use crate::snapshot::unwatched;
    use crate::testing::*;
    use crate::{Author, DataEdit, NewAnnotation};

    fn near(a: Option<f64>, b: f64) {
        assert!((a.unwrap() - b).abs() < 1e-9, "{a:?} is not {b}");
    }

    #[test]
    fn overlaps_are_exact_for_boxes_and_counted_for_masks() {
        let registry = registry();
        let shapes = Shapes::new(&registry);
        // 10 × 10 boxes 5 apart share 50 of 150.
        let (a, b) = (
            rectangle(10.0, 10.0, 10.0, 10.0),
            rectangle(15.0, 10.0, 10.0, 10.0),
        );
        near(overlap(shapes, &a, &b, (40, 40)).unwrap(), 1.0 / 3.0);
        // A quarter of a pixel apart: pixels could not tell.
        let c = rectangle(10.25, 10.0, 10.0, 10.0);
        near(overlap(shapes, &a, &c, (40, 40)).unwrap(), 9.75 / 10.25);
        let ty = shapes.paintable().unwrap();
        let mask = shapes.mask(&b, 40, 40).unwrap();
        let painted = shapes.painted(&ty, "image", &mask).unwrap();
        near(overlap(shapes, &a, &painted, (40, 40)).unwrap(), 1.0 / 3.0);
    }

    #[test]
    fn two_people_are_compared_without_a_winner() {
        let root = folder("agreement");
        let mut d = create(&root);
        let ids = add(&mut d, 4);
        let (ada, bob) = (me(), Author::person("Bob"));
        let label = |d: &mut crate::Dataset, i: usize, class: &str, who: &Author| {
            d.apply(
                &DataEdit::Annotate {
                    sample: ids[i].clone(),
                    annotations: vec![NewAnnotation {
                        class: class.into(),
                        ..NewAnnotation::default()
                    }],
                },
                who,
                None,
            )
            .unwrap();
        };
        // Ada: good good bad bad. Bob: good bad bad, and nothing on the last.
        for (i, a) in ["good", "good", "bad", "bad"].iter().enumerate() {
            label(&mut d, i, a, &ada);
        }
        for (i, b) in ["good", "bad", "bad"].iter().enumerate() {
            label(&mut d, i, b, &bob);
        }
        for (who, all) in [
            (
                &ada,
                vec![rectangle(20., 20., 10., 10.), rectangle(60., 60., 8., 8.)],
            ),
            (&bob, vec![rectangle(22., 20., 10., 10.)]),
        ] {
            d.apply(
                &DataEdit::Annotate {
                    sample: ids[0].clone(),
                    annotations: all.into_iter().map(scratch).collect(),
                },
                who,
                None,
            )
            .unwrap();
        }
        let who = |name: &str| Annotator {
            author: Some(name.into()),
            ..Annotator::default()
        };
        let request = AgreementRequest {
            first: who("Ada"),
            second: who("Bob"),
            ..AgreementRequest::default()
        };
        let registry = d.registry().clone();
        let r = unwatched(|w| d.draft().agreement(&request, Shapes::new(&registry), w)).unwrap();
        assert_eq!((r.samples, r.only_first, r.only_second), (3, 1, 0));
        // Observed 2/3; by chance (2·1 + 1·2)/9 = 4/9; kappa (2/3 − 4/9)/(5/9).
        near(r.labels.kappa.kappa.value(), 0.4);
        let o = &r.objects;
        assert_eq!((o.both, o.only_first, o.only_second), (1, 1, 0));
        near(o.overlap.mean.value(), 8.0 / 12.0);
        assert_eq!(r.disagreement_count, 2);
        assert_eq!(r.disagreements[0].about, ["scratch only by the first"]);
        assert_eq!(r.disagreements[1].about, ["label: good or bad"]);
        // Nothing was changed by looking.
        assert_eq!(d.draft().get(&ids[1]).unwrap().annotations.len(), 2);
    }
}
