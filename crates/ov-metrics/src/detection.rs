//! Object detection: matching predictions to truths, counts at a score,
//! average precision in its named variants.
//!
//! Nothing here knows shapes: the overlap of a prediction and a truth comes
//! from the caller, so boxes, rotated boxes, masks and regions are matched
//! by the same rule.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::numeric::finite;
use crate::{AveragedMetric, Metric, MetricsError, Ratio, reason};

/// Something a detector found.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PredictedObject {
    pub class: String,
    pub score: f64,
}

/// Something that is there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct TruthObject {
    pub class: String,
    /// A region in which predictions are neither right nor wrong, such as a
    /// crowd or an object too damaged to label. It absorbs any number of
    /// predictions and is not missed when there are none.
    pub ignore: bool,
}

/// What is found and what is there in one image.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ImageObjects {
    pub predictions: Vec<PredictedObject>,
    pub truths: Vec<TruthObject>,
}

/// What became of a prediction.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum PredictionFate {
    /// It found this truth: a true positive.
    Matched { truth: usize, overlap: f64 },
    /// It overlaps this truth enough, but a prediction with a higher score
    /// has it: a false positive.
    Duplicate { truth: usize, overlap: f64 },
    /// No truth of its class overlaps enough: a false positive.
    Unmatched,
    /// It falls in this ignored region and does not count.
    Ignored { truth: usize, overlap: f64 },
    /// Beyond the number of predictions per image and class that count.
    OverLimit,
}

/// The matching of one image.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ImageMatching {
    /// One entry per prediction, in the order they were given.
    pub predictions: Vec<PredictionFate>,
    /// Per truth the prediction that found it; none for a missed object and
    /// for ignored regions.
    pub truths: Vec<Option<usize>>,
}

/// Matches the predictions of one image to its truths, one to one, within
/// each class, by the rule of the COCO evaluation: predictions in order of
/// falling score (equal scores in the order given) each take the truth that
/// is still free and overlaps them most, if by `iou_threshold` at least (of
/// equal overlaps the later truth). Only a prediction without such a truth
/// is tried on ignored regions.
///
/// `overlap(prediction, truth)` is asked only for pairs of the same class
/// and must return a finite number. For an ignored crowd region COCO uses
/// the share of the prediction that lies in the region instead of the IoU;
/// return that if you want it. At most `most_per_class` predictions per
/// class count, those with the highest scores (COCO: 100).
pub fn match_objects(
    image: &ImageObjects,
    iou_threshold: f64,
    most_per_class: Option<usize>,
    overlap: impl Fn(usize, usize) -> f64,
) -> Result<ImageMatching, MetricsError> {
    check_threshold(iou_threshold)?;
    let overlaps = Overlaps::of(image, overlap)?;
    Ok(overlaps.matching(image, iou_threshold, most_per_class))
}

fn check_threshold(threshold: f64) -> Result<(), MetricsError> {
    if threshold > 0.0 && threshold <= 1.0 {
        Ok(())
    } else {
        Err(MetricsError::argument(
            "an overlap threshold must be above 0 and at most 1",
        ))
    }
}

/// The overlaps of one image, asked for once and used at every threshold.
struct Overlaps {
    /// Predictions by falling score.
    order: Vec<usize>,
    /// Per prediction the truths of its class and their overlap.
    candidates: Vec<Vec<(usize, f64)>>,
}

impl Overlaps {
    fn of(
        image: &ImageObjects,
        overlap: impl Fn(usize, usize) -> f64,
    ) -> Result<Self, MetricsError> {
        finite("the scores", image.predictions.iter().map(|p| p.score))?;
        let mut order: Vec<usize> = (0..image.predictions.len()).collect();
        order.sort_by(|&a, &b| {
            by_falling_score(image.predictions[a].score, image.predictions[b].score)
        });
        let mut candidates = Vec::with_capacity(image.predictions.len());
        for (p, prediction) in image.predictions.iter().enumerate() {
            let of_class: Vec<(usize, f64)> = image
                .truths
                .iter()
                .enumerate()
                .filter(|(_, truth)| truth.class == prediction.class)
                .map(|(t, _)| (t, overlap(p, t)))
                .collect();
            finite("the overlaps", of_class.iter().map(|c| c.1))?;
            candidates.push(of_class);
        }
        Ok(Self { order, candidates })
    }

    fn matching(
        &self,
        image: &ImageObjects,
        threshold: f64,
        most_per_class: Option<usize>,
    ) -> ImageMatching {
        let mut truths = vec![None; image.truths.len()];
        let mut predictions = vec![PredictionFate::OverLimit; image.predictions.len()];
        let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
        for &p in &self.order {
            let rank = seen.entry(&image.predictions[p].class).or_default();
            *rank += 1;
            if most_per_class.is_some_and(|most| *rank > most) {
                continue;
            }
            let best = |wanted: &dyn Fn(usize) -> bool| {
                let mut best: Option<(usize, f64)> = None;
                for &(t, overlap) in &self.candidates[p] {
                    if overlap >= best.map_or(threshold, |b| b.1) && wanted(t) {
                        best = Some((t, overlap));
                    }
                }
                best
            };
            predictions[p] = if let Some((truth, overlap)) =
                best(&|t| !image.truths[t].ignore && truths[t].is_none())
            {
                truths[truth] = Some(p);
                PredictionFate::Matched { truth, overlap }
            } else if let Some((truth, overlap)) = best(&|t| image.truths[t].ignore) {
                PredictionFate::Ignored { truth, overlap }
            } else if let Some((truth, overlap)) = best(&|t| !image.truths[t].ignore) {
                PredictionFate::Duplicate { truth, overlap }
            } else {
                PredictionFate::Unmatched
            };
        }
        ImageMatching {
            predictions,
            truths,
        }
    }
}

fn by_falling_score(a: f64, b: f64) -> std::cmp::Ordering {
    b.partial_cmp(&a).unwrap_or(std::cmp::Ordering::Equal)
}

/// How many objects were found when only predictions from a score on count.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DetectionCounts {
    pub true_positives: u64,
    /// Predictions that are wrong, the duplicates included.
    pub false_positives: u64,
    /// Of the false positives, those on an object that was already found.
    pub duplicates: u64,
    /// Objects that were not found.
    pub false_negatives: u64,
    /// Predictions in ignored regions; they count nowhere else.
    pub ignored: u64,
    /// `TP / (TP + FP)`; undefined without predictions.
    pub precision: Ratio,
    /// `TP / (TP + FN)`; undefined without objects.
    pub recall: Ratio,
}

/// Counts over images at `score` and above, for one class or for all.
/// Matching goes by falling score, so leaving out low scores afterwards
/// gives the same as matching without them.
pub fn detection_counts<'a>(
    images: impl IntoIterator<Item = (&'a ImageObjects, &'a ImageMatching)>,
    class: Option<&str>,
    score: f64,
) -> DetectionCounts {
    let wanted = |name: &str| class.is_none_or(|c| c == name);
    let (mut tp, mut fp, mut duplicates, mut ignored, mut objects) = (0, 0, 0, 0, 0);
    for (image, matching) in images {
        objects += image
            .truths
            .iter()
            .filter(|t| !t.ignore && wanted(&t.class))
            .count() as u64;
        for (prediction, fate) in image.predictions.iter().zip(&matching.predictions) {
            if prediction.score < score || !wanted(&prediction.class) {
                continue;
            }
            match fate {
                PredictionFate::Matched { .. } => tp += 1,
                PredictionFate::Duplicate { .. } => {
                    fp += 1;
                    duplicates += 1;
                }
                PredictionFate::Unmatched => fp += 1,
                PredictionFate::Ignored { .. } => ignored += 1,
                PredictionFate::OverLimit => {}
            }
        }
    }
    DetectionCounts {
        true_positives: tp,
        false_positives: fp,
        duplicates,
        false_negatives: objects - tp,
        ignored,
        precision: Ratio::new(tp, tp + fp, reason::NO_PREDICTIONS),
        recall: Ratio::new(tp, objects, reason::NO_POSITIVES),
    }
}

/// How the precision-recall curve becomes one number. All three first
/// replace the precision at a recall by the highest precision at that
/// recall or a higher one; values of different variants cannot be compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum ApMethod {
    /// Mean at the 11 recalls 0, 0.1 … 1 (PASCAL VOC until 2009).
    #[serde(rename = "voc2007_11_point")]
    Voc2007ElevenPoint,
    /// Area under the whole curve (PASCAL VOC from 2010 on).
    #[serde(rename = "voc_all_points")]
    VocAllPoints,
    /// Mean at the 101 recalls 0, 0.01 … 1 (COCO).
    #[serde(rename = "coco_101_point")]
    Coco101Point,
}

/// Average precision of ranked predictions: score and whether the
/// prediction found an object, of `objects` there are. Equal scores keep
/// the order given, as in the COCO evaluation. Undefined without objects, 0
/// without predictions. A recall is compared with the recalls of a method
/// as a fraction of whole numbers; evaluations that compare rounded
/// decimals can differ when a recall is exactly one of them.
pub fn average_precision(
    predictions: &[(f64, bool)],
    objects: u64,
    method: ApMethod,
) -> Result<Metric, MetricsError> {
    finite("the scores", predictions.iter().map(|p| p.0))?;
    let mut ranked = predictions.to_vec();
    ranked.sort_by(|a, b| by_falling_score(a.0, b.0));
    let found = ranked.iter().filter(|p| p.1).count() as u64;
    if objects == 0 {
        return Ok(Metric::undefined(reason::NO_POSITIVES));
    }
    if found > objects {
        return Err(MetricsError::argument(
            "more predictions found an object than there are objects",
        ));
    }
    // The precision after the k-th object was found, k from 1; then the
    // highest from there on.
    let mut precision = Vec::new();
    for (i, _) in ranked.iter().enumerate().filter(|(_, p)| p.1) {
        precision.push((precision.len() + 1) as f64 / (i + 1) as f64);
    }
    for k in (1..precision.len()).rev() {
        precision[k - 1] = f64::max(precision[k - 1], precision[k]);
    }
    let sampled = |points: u64| {
        let sum: f64 = (0..points)
            .map(|i| {
                // The first k with k/objects >= i/(points - 1), and at
                // recall 0 the highest precision of all.
                let k = (i * objects).div_ceil(points - 1).max(1);
                precision.get(k as usize - 1).copied().unwrap_or(0.0)
            })
            .sum();
        sum / points as f64
    };
    Ok(Metric::Value(match method {
        ApMethod::Voc2007ElevenPoint => sampled(11),
        ApMethod::VocAllPoints => precision.iter().sum::<f64>() / objects as f64,
        ApMethod::Coco101Point => sampled(101),
    }))
}

/// What to evaluate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DetectionOptions {
    pub iou_thresholds: Vec<f64>,
    pub method: ApMethod,
    /// Predictions per image and class that count; none for all.
    pub most_per_class: Option<usize>,
}

impl DetectionOptions {
    /// The COCO convention: IoU 0.50 to 0.95 in steps of 0.05, 101 recalls,
    /// 100 predictions per image and class. The mean of the report is then
    /// what COCO calls AP.
    pub fn coco() -> Self {
        Self {
            iou_thresholds: (10..20).map(|i| f64::from(i) / 20.0).collect(),
            method: ApMethod::Coco101Point,
            most_per_class: Some(100),
        }
    }
}

/// Average precision of one class at one overlap threshold.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ClassAveragePrecision {
    /// Objects of the class, without ignored regions.
    pub objects: u64,
    /// Predictions that counted: neither ignored nor over the limit.
    pub predictions: u64,
    pub average_precision: Metric,
}

/// The results at one overlap threshold.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ThresholdAveragePrecision {
    pub iou_threshold: f64,
    pub per_class: BTreeMap<String, ClassAveragePrecision>,
    /// mAP: the mean over the classes that have objects.
    pub mean: AveragedMetric,
}

/// Average precision per threshold and class.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DetectionReport {
    pub options: DetectionOptions,
    pub images: u64,
    pub thresholds: Vec<ThresholdAveragePrecision>,
    /// The mean over all thresholds and classes.
    pub mean: AveragedMetric,
}

/// Evaluates a detector over images. `overlap(image, prediction, truth)`
/// is as for [`match_objects`]. Classes are those that occur on either
/// side; one without objects is undefined and left out of the means.
pub fn evaluate_detection(
    images: &[ImageObjects],
    options: &DetectionOptions,
    overlap: impl Fn(usize, usize, usize) -> f64,
) -> Result<DetectionReport, MetricsError> {
    for threshold in &options.iou_thresholds {
        check_threshold(*threshold)?;
    }
    let mut overlaps = Vec::with_capacity(images.len());
    let mut classes: BTreeSet<&str> = BTreeSet::new();
    for (i, image) in images.iter().enumerate() {
        overlaps.push(Overlaps::of(image, |p, t| overlap(i, p, t))?);
        classes.extend(image.predictions.iter().map(|p| p.class.as_str()));
        classes.extend(image.truths.iter().map(|t| t.class.as_str()));
    }
    let mut objects: BTreeMap<&str, u64> = BTreeMap::new();
    for truth in images.iter().flat_map(|i| &i.truths) {
        *objects.entry(&truth.class).or_default() += u64::from(!truth.ignore);
    }
    let mut thresholds = Vec::with_capacity(options.iou_thresholds.len());
    for &iou_threshold in &options.iou_thresholds {
        let mut ranked: BTreeMap<&str, Vec<(f64, bool)>> =
            classes.iter().map(|c| (*c, Vec::new())).collect();
        for (image, overlaps) in images.iter().zip(&overlaps) {
            let matching = overlaps.matching(image, iou_threshold, options.most_per_class);
            // By falling score within the image, so that equal scores keep
            // the order in which they were matched.
            for &p in &overlaps.order {
                let found = match matching.predictions[p] {
                    PredictionFate::Matched { .. } => true,
                    PredictionFate::Duplicate { .. } | PredictionFate::Unmatched => false,
                    PredictionFate::Ignored { .. } | PredictionFate::OverLimit => continue,
                };
                let prediction = &image.predictions[p];
                if let Some(list) = ranked.get_mut(prediction.class.as_str()) {
                    list.push((prediction.score, found));
                }
            }
        }
        let mut per_class = BTreeMap::new();
        for (class, list) in ranked {
            let objects = objects.get(class).copied().unwrap_or(0);
            let result = ClassAveragePrecision {
                objects,
                predictions: list.len() as u64,
                average_precision: average_precision(&list, objects, options.method)?,
            };
            per_class.insert(class.to_owned(), result);
        }
        thresholds.push(ThresholdAveragePrecision {
            iou_threshold,
            mean: AveragedMetric::mean(per_class.values().map(|c| &c.average_precision)),
            per_class,
        });
    }
    let all = thresholds.iter().flat_map(|t| t.per_class.values());
    let mean = AveragedMetric::mean(all.map(|c| &c.average_precision));
    Ok(DetectionReport {
        options: options.clone(),
        images: images.len() as u64,
        thresholds,
        mean,
    })
}
