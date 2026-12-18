//! What is known of one sample under one condition: the result of the run
//! as it was, and what it says beside the ground truth.
//!
//! A result ([`SampleResult`]) knows nothing of the ground truth: it is
//! written before anything is compared. The evidence is made of both and can
//! be made again.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::data::{
    Acceptance, Annotation, AnnotationSchema, ClassRole, DataError, FieldValue, Geometry,
    MeasurementKind, Sample, SampleId, Shapes,
};
use ov_core::{Mask, MaskOp, Registry};
use ov_data::{ConversionProblem, LANDMARKS, Variation, landmarks_of, overlap, unit_factor};
use ov_metrics::classification::BinaryCounts;
use ov_metrics::conformity::ConformityDecision;
use ov_metrics::curves::BinnedScores;
use ov_metrics::detection::{
    ImageObjects, PredictedObject, PredictionFate, TruthObject, match_objects,
};
use ov_metrics::keypoints::{KeypointPair, Visibility, angle_error};
use ov_metrics::text::TextPair;
use serde::{Deserialize, Serialize};

use crate::definition::EvaluationOptions;
use crate::measurement::source_of;

/// What became of a run. Only `valid` is an answer about the part; a part
/// that is rejected is one, a run that failed is not.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    #[default]
    Valid,
    /// A node failed, or an output is not valid.
    Failed,
    Cancelled,
    /// It took longer, or did more, than was allowed.
    LimitExceeded,
    /// An image, model or calibration is not there or not what it was.
    MissingResource,
    /// This build or computer cannot do it.
    Unsupported,
    /// The file with the predictions says nothing about the sample.
    NoPrediction,
    /// It ran, but what it published does not fit the rules: an unknown
    /// class, a mask of another size.
    InvalidOutput,
}

impl RunState {
    pub fn name(self) -> &'static str {
        match self {
            Self::Valid => "valid",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::LimitExceeded => "limit exceeded",
            Self::MissingResource => "missing resource",
            Self::Unsupported => "unsupported",
            Self::NoPrediction => "no prediction",
            Self::InvalidOutput => "invalid output",
        }
    }
}

/// What one run said.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SampleResult {
    pub sample: SampleId,
    /// Which condition of the study, from 0.
    #[serde(default)]
    pub level: u32,
    #[serde(default)]
    pub state: RunState,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<ConversionProblem>>", optional))]
    pub problems: Vec<ConversionProblem>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Annotation>>", optional))]
    pub predicted: Vec<Annotation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub score: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub decision: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts",
        ts(as = "Option<BTreeMap<String, FieldValue>>", optional)
    )]
    pub values: BTreeMap<String, FieldValue>,
    /// Scores of the pixels inside and outside of what is marked as
    /// defective, counted while the image of scores was there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub pixels: Option<BinnedScores>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub duration_ms: Option<f64>,
    /// What the values of the run held together, every buffer once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub memory_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub variation: Option<Variation>,
}

/// Found and real things of one image, with how far they overlap.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ObjectEvidence {
    pub objects: ImageObjects,
    /// Prediction, truth and their intersection over union, where they
    /// meet at all.
    pub overlaps: Vec<(u32, u32, f64)>,
    /// At the overlap and score of the options, by class. There are no
    /// true negatives.
    pub classes: BTreeMap<String, BinaryCounts>,
    /// The same, all classes together.
    pub found: u32,
    pub missed: u32,
    pub false_found: u32,
    pub duplicates: u32,
}

impl ObjectEvidence {
    pub(crate) fn overlap(&self, prediction: usize, truth: usize) -> f64 {
        self.overlaps
            .iter()
            .find(|(p, t, _)| (*p as usize, *t as usize) == (prediction, truth))
            .map_or(0.0, |o| o.2)
    }
}

/// Pixels of one image.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AreaEvidence {
    pub classes: BTreeMap<String, BinaryCounts>,
    /// Pixels with exactly the classes they should have.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub right: u64,
    /// All pixels that are not ignored.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub counted: u64,
    /// Real regions, and of how many enough was found.
    pub regions: u32,
    pub regions_seen: u32,
    /// Found regions that touch no real one.
    pub false_regions: u32,
}

/// Where a thing was found and which way it points, beside the truth.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PoseEvidence {
    pub class: String,
    /// Distance in pixels.
    pub position: f64,
    /// Difference in degrees, without the turns that change nothing.
    pub angle: f64,
}

/// A measurement beside its reference, in the unit of the reference.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MeasurementEvidence {
    pub class: String,
    pub quantity: String,
    pub unit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub measured: Option<f64>,
    /// Standard uncertainty the system stated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub uncertainty: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub reference: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub reference_uncertainty: Option<f64>,
    /// Where the reference comes from.
    pub kind: MeasurementKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub lower: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub upper: Option<f64>,
    /// What the system decided, when it said so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub decision: Option<ConformityDecision>,
}

/// One sample under one condition, compared.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    pub sample: SampleId,
    pub level: u32,
    /// Samples with the same are not independent of each other.
    pub group: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub partition: Option<String>,
    pub state: RunState,
    /// Codes of what went wrong.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<BTreeSet<String>>", optional))]
    pub problems: BTreeSet<String>,
    /// Labels.
    pub expected: BTreeSet<String>,
    pub predicted: BTreeSet<String>,
    /// What the labels mean for the part; nothing when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub expected_acceptance: Option<Acceptance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub predicted_acceptance: Option<Acceptance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub score: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub objects: Option<ObjectEvidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub areas: Option<AreaEvidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub pixels: Option<BinnedScores>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<KeypointPair>>", optional))]
    pub landmarks: Vec<KeypointPair>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<PoseEvidence>>", optional))]
    pub poses: Vec<PoseEvidence>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<TextPair>>", optional))]
    pub texts: Vec<TextPair>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<MeasurementEvidence>>", optional))]
    pub measurements: Vec<MeasurementEvidence>,
    /// Ground truth the condition made unusable: class and reason.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<(String, String)>>", optional))]
    pub left_out: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub duration_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "number", optional))]
    pub memory_bytes: Option<u64>,
}

/// Annotations that a change of the image removed: which, and why.
pub(crate) type LeftOut = Vec<(String, String)>;

/// What evidence is made with.
pub(crate) struct Judge<'a> {
    pub registry: &'a Registry,
    pub schema: &'a AnnotationSchema,
    pub options: &'a EvaluationOptions,
    /// The role of the inspected image; the first one without.
    pub role: Option<String>,
    /// The roles of the classes the predictions can have; `None`: any.
    /// What nothing looks for is neither found nor missed.
    pub sought: Option<BTreeSet<ClassRole>>,
}

fn severity(a: Acceptance) -> u8 {
    match a {
        Acceptance::Undecided => 0,
        Acceptance::Accept => 1,
        Acceptance::Review => 2,
        Acceptance::Rework => 3,
        Acceptance::Reject => 4,
    }
}

fn wrong(e: impl ToString) -> DataError {
    DataError::new("invalid-geometry", e.to_string())
}

/// Classes and their pixels, one entry per region.
type Regions = Vec<(String, Mask)>;

impl Judge<'_> {
    pub fn shapes(&self) -> Shapes<'_> {
        Shapes::new(self.registry)
    }

    fn role_of(&self, class: &str) -> Option<ClassRole> {
        self.schema.class(class).map(|c| c.role)
    }

    /// The ground truth on the inspected image; on the changed image when
    /// there was a change.
    pub fn truth(
        &self,
        sample: &Sample,
        variation: Option<&Variation>,
        minimum_visible: f64,
    ) -> ov_data::Result<(Vec<Annotation>, LeftOut)> {
        let here = sample.image(self.role.as_deref()).map(|i| &i.role);
        let truth: Vec<Annotation> = sample
            .truth()
            .filter(|a| {
                let on = sample.image(a.image.as_deref()).map(|i| &i.role);
                a.geometry.is_none() || on == here
            })
            .cloned()
            .collect();
        match variation {
            None => Ok((truth, Vec::new())),
            Some(v) => {
                let made = v.annotations(self.shapes(), self.schema, &truth, minimum_visible)?;
                Ok((made.annotations, made.left_out))
            }
        }
    }

    pub fn size(&self, sample: &Sample, variation: Option<&Variation>) -> (u32, u32) {
        match (variation, sample.image(self.role.as_deref())) {
            (Some(v), _) => (v.width, v.height),
            (None, Some(i)) => (i.width, i.height),
            (None, None) => (0, 0),
        }
    }

    /// What is marked as defective, and what does not count, as pixels.
    pub fn defects(&self, truth: &[Annotation], size: (u32, u32)) -> ov_data::Result<(Mask, Mask)> {
        let classes = &self.options.areas.classes;
        let marked = |a: &&Annotation| {
            self.role_of(&a.class) != Some(ClassRole::Ignore)
                && (classes.is_empty() || classes.contains(&a.class))
        };
        Ok((
            self.union(truth.iter().filter(marked), size)?,
            self.ignored(truth, size)?,
        ))
    }

    fn ignored(&self, truth: &[Annotation], size: (u32, u32)) -> ov_data::Result<Mask> {
        let ignored = |a: &&Annotation| self.role_of(&a.class) == Some(ClassRole::Ignore);
        self.union(truth.iter().filter(ignored), size)
    }

    fn union<'a>(
        &self,
        all: impl Iterator<Item = &'a Annotation>,
        (w, h): (u32, u32),
    ) -> ov_data::Result<Mask> {
        let mut out = Mask::empty(w, h).map_err(wrong)?;
        for g in all.filter_map(|a| a.geometry.as_ref()) {
            let mask = self.shapes().mask(g, w, h).map_err(wrong)?;
            out = out.combine(&mask, MaskOp::Union).map_err(wrong)?;
        }
        Ok(out)
    }

    /// What the labels mean together: the worst of them.
    fn acceptance(&self, labels: &BTreeSet<String>) -> Option<Acceptance> {
        let of = |l: &String| {
            let changed = self.options.acceptance.get(l).copied();
            changed.or_else(|| self.schema.class(l).map(|c| c.acceptance))
        };
        labels
            .iter()
            .filter_map(of)
            .filter(|a| *a != Acceptance::Undecided)
            .max_by_key(|a| severity(*a))
    }

    /// Compares a result with the ground truth of its sample.
    pub fn compare(
        &self,
        sample: &Sample,
        group: String,
        result: &SampleResult,
        minimum_visible: f64,
    ) -> ov_data::Result<Evidence> {
        let (mut truth, left_out) =
            self.truth(sample, result.variation.as_ref(), minimum_visible)?;
        let measurements = self.measurements(&truth, result);
        truth.retain(|a| self.role_of(&a.class).is_none_or(|r| self.seeks(r)));
        let size = self.size(sample, result.variation.as_ref());
        // Where an inspection gave no answer, nothing was found: what is
        // there is missed, and said so.
        let found: &[Annotation] = match result.state {
            RunState::Valid => &result.predicted,
            _ => &[],
        };
        let labels = |all: &[Annotation]| -> BTreeSet<String> {
            all.iter()
                .filter(|a| self.role_of(&a.class) == Some(ClassRole::Label))
                .map(|a| a.class.clone())
                .collect()
        };
        let (expected, predicted) = (labels(&truth), labels(found));
        let mut e = Evidence {
            sample: sample.id.clone(),
            level: result.level,
            group,
            partition: sample.partition.clone(),
            state: result.state,
            problems: result.problems.iter().map(|p| p.code.clone()).collect(),
            expected_acceptance: self.acceptance(&expected),
            predicted_acceptance: self.acceptance(&predicted),
            expected,
            predicted,
            score: result.score,
            pixels: result.pixels.clone(),
            left_out,
            measurements,
            objects: self.objects(&truth, found, size)?,
            areas: self.areas(&truth, found, size)?,
            texts: self.texts(&truth, found, size)?,
            duration_ms: result.duration_ms,
            memory_bytes: result.memory_bytes,
            ..Evidence::default()
        };
        self.landmarks(&truth, found, &mut e);
        Ok(e)
    }

    /// Labels stay: a score is judged by them without one being said, and
    /// their metrics exist only where something said one.
    fn seeks(&self, role: ClassRole) -> bool {
        matches!(role, ClassRole::Ignore | ClassRole::Label)
            || self.sought.as_ref().is_none_or(|s| s.contains(&role))
    }

    fn wants_object(&self, class: &str) -> bool {
        if !self.role_of(class).is_none_or(|r| self.seeks(r)) {
            return false;
        }
        let classes = &self.options.objects.classes;
        if classes.is_empty() {
            self.role_of(class) == Some(ClassRole::Object)
        } else {
            classes.contains(class)
        }
    }

    fn has_area(&self, g: &Geometry) -> bool {
        g.ty.as_str() != LANDMARKS && self.shapes().outlines(g).is_ok_and(|o| !o.is_empty())
    }

    fn objects(
        &self,
        truth: &[Annotation],
        found: &[Annotation],
        size: (u32, u32),
    ) -> ov_data::Result<Option<ObjectEvidence>> {
        let o = &self.options.objects;
        let real: Vec<(&Annotation, &Geometry, bool)> = truth
            .iter()
            .filter_map(|a| {
                let g = a.geometry.as_ref()?;
                let region = self.role_of(&a.class) == Some(ClassRole::Ignore);
                (region || self.wants_object(&a.class) && self.has_area(g))
                    .then_some((a, g, region))
            })
            .collect();
        let said: Vec<(&Annotation, &Geometry)> = found
            .iter()
            .filter_map(|a| Some((a, a.geometry.as_ref()?)))
            .filter(|(a, g)| self.wants_object(&a.class) && self.has_area(g))
            .collect();
        if said.is_empty() && real.iter().all(|(_, _, region)| *region) {
            return Ok(None);
        }
        let name = |class: &str| if o.any_class { "any" } else { class }.to_owned();
        let classes: BTreeSet<String> = said.iter().map(|(a, _)| name(&a.class)).collect();
        let mut e = ObjectEvidence::default();
        for (a, _) in &said {
            e.objects.predictions.push(PredictedObject {
                class: name(&a.class),
                score: a.score.unwrap_or(1.0),
            });
        }
        for (a, g, region) in real {
            // What is left out of the evaluation is so for every class.
            let of: Vec<String> = if region {
                classes.iter().cloned().collect()
            } else {
                vec![name(&a.class)]
            };
            for class in of {
                let index = e.objects.truths.len() as u32;
                for (p, (b, h)) in said.iter().enumerate() {
                    if name(&b.class) != class {
                        continue;
                    }
                    let share = if region {
                        self.covered(h, g, size)?
                    } else {
                        overlap(self.shapes(), h, g, size).map_err(wrong)?
                    };
                    if let Some(v) = share.filter(|v| *v > 0.0) {
                        e.overlaps.push((p as u32, index, v));
                    }
                }
                e.objects.truths.push(TruthObject {
                    class,
                    ignore: region || a.difficult,
                });
            }
        }
        // Of all predictions, those that count.
        let kept: Vec<usize> = (0..said.len())
            .filter(|p| e.objects.predictions[*p].score >= o.minimum_score)
            .collect();
        let chosen = ImageObjects {
            predictions: kept
                .iter()
                .map(|p| e.objects.predictions[*p].clone())
                .collect(),
            truths: e.objects.truths.clone(),
        };
        let matching = match_objects(
            &chosen,
            o.minimum_overlap,
            o.most_per_class.map(|n| n as usize),
            |p, t| e.overlap(kept[p], t),
        )
        .map_err(wrong)?;
        for (said, fate) in chosen.predictions.iter().zip(&matching.predictions) {
            let of = e.classes.entry(said.class.clone()).or_default();
            match fate {
                PredictionFate::Matched { .. } => {
                    e.found += 1;
                    of.true_positives += 1;
                }
                PredictionFate::Duplicate { .. } | PredictionFate::Unmatched => {
                    e.duplicates += u32::from(matches!(fate, PredictionFate::Duplicate { .. }));
                    e.false_found += 1;
                    of.false_positives += 1;
                }
                PredictionFate::Ignored { .. } | PredictionFate::OverLimit => {}
            }
        }
        for (there, by) in chosen.truths.iter().zip(&matching.truths) {
            if !there.ignore && by.is_none() {
                e.missed += 1;
                let of = e.classes.entry(there.class.clone()).or_default();
                of.false_negatives += 1;
            }
        }
        Ok(Some(e))
    }

    /// The share of a geometry that lies in a region.
    fn covered(
        &self,
        g: &Geometry,
        region: &Geometry,
        (w, h): (u32, u32),
    ) -> ov_data::Result<Option<f64>> {
        let a = self.shapes().mask(g, w, h).map_err(wrong)?;
        let b = self.shapes().mask(region, w, h).map_err(wrong)?;
        let shared = a.intersection_area(&b).map_err(wrong)?;
        Ok((!a.is_empty()).then(|| shared as f64 / a.area() as f64))
    }

    fn areas(
        &self,
        truth: &[Annotation],
        found: &[Annotation],
        (w, h): (u32, u32),
    ) -> ov_data::Result<Option<AreaEvidence>> {
        let o = &self.options.areas;
        let wants = |class: &str| {
            self.role_of(class).is_some_and(|role| {
                self.seeks(role)
                    && match o.classes.is_empty() {
                        true => role == ClassRole::Region,
                        false => o.classes.contains(class),
                    }
            })
        };
        let wanted: Vec<&str> = self
            .schema
            .classes
            .iter()
            .map(|c| c.id.as_str())
            .filter(|c| wants(c))
            .collect();
        if wanted.is_empty() || w == 0 || h == 0 {
            return Ok(None);
        }
        let ignored = self.ignored(truth, (w, h))?;
        let regions = |all: &[Annotation]| -> ov_data::Result<Regions> {
            let mut out = Vec::new();
            for a in all.iter().filter(|a| wants(&a.class)) {
                let Some(g) = &a.geometry else { continue };
                let mask = self.shapes().mask(g, w, h).map_err(wrong)?;
                let mask = mask.combine(&ignored, MaskOp::Difference).map_err(wrong)?;
                if !mask.is_empty() {
                    let class = if o.merged { "any" } else { &a.class };
                    out.push((class.to_owned(), mask));
                }
            }
            Ok(out)
        };
        let (real, said) = (regions(truth)?, regions(found)?);
        let union = |of: &Regions, class: &str| -> ov_data::Result<Mask> {
            let mut all = Mask::empty(w, h).map_err(wrong)?;
            for (_, m) in of.iter().filter(|(c, _)| c == class) {
                all = all.combine(m, MaskOp::Union).map_err(wrong)?;
            }
            Ok(all)
        };
        let counted = u64::from(w) * u64::from(h) - ignored.area();
        let mut e = AreaEvidence {
            counted,
            ..AreaEvidence::default()
        };
        let mut unlike = Mask::empty(w, h).map_err(wrong)?;
        for class in if o.merged { vec!["any"] } else { wanted } {
            let (t, p) = (union(&real, class)?, union(&said, class)?);
            let both = t.intersection_area(&p).map_err(wrong)?;
            e.classes.insert(
                class.to_owned(),
                BinaryCounts {
                    true_positives: both,
                    false_positives: p.area() - both,
                    false_negatives: t.area() - both,
                    true_negatives: counted + both - t.area() - p.area(),
                },
            );
            for (a, b) in [(&t, &p), (&p, &t)] {
                let only = a.combine(b, MaskOp::Difference).map_err(wrong)?;
                unlike = unlike.combine(&only, MaskOp::Union).map_err(wrong)?;
            }
        }
        e.right = counted - unlike.area();
        let meets = |mask: &Mask, others: &Regions, class: &str| -> ov_data::Result<u64> {
            mask.intersection_area(&union(others, class)?)
                .map_err(wrong)
        };
        for (class, mask) in &real {
            let seen = meets(mask, &said, class)?;
            e.regions += 1;
            e.regions_seen += u32::from(seen as f64 >= o.minimum_coverage * mask.area() as f64);
        }
        for (class, mask) in &said {
            e.false_regions += u32::from(meets(mask, &real, class)? == 0);
        }
        Ok(Some(e))
    }

    /// Landmarks and poses: things of a class are paired one to one, the
    /// nearest first.
    fn landmarks(&self, truth: &[Annotation], found: &[Annotation], e: &mut Evidence) {
        let of = |all: &[Annotation]| -> Vec<(String, Geometry, [f64; 2])> {
            all.iter()
                .filter_map(|a| {
                    let g = a.geometry.clone()?;
                    let at = place_of(&g)?;
                    Some((a.class.clone(), g, at))
                })
                .collect()
        };
        let (real, said) = (of(truth), of(found));
        let mut near: Vec<(f64, usize, usize)> = Vec::new();
        for (t, a) in real.iter().enumerate() {
            for (p, b) in said.iter().enumerate().filter(|(_, b)| a.0 == b.0) {
                near.push(((a.2[0] - b.2[0]).hypot(a.2[1] - b.2[1]), t, p));
            }
        }
        near.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.1, a.2).cmp(&(b.1, b.2))));
        let mut partner = vec![None; real.len()];
        let mut taken = BTreeSet::new();
        for (_, t, p) in near {
            if partner[t].is_none() && taken.insert(p) {
                partner[t] = Some(p);
            }
        }
        for ((class, g, _), p) in real.iter().zip(partner) {
            let other = p.map(|p| &said[p].1);
            let points = landmarks_of(g);
            if !points.is_empty() {
                let found = other.map(landmarks_of).unwrap_or_default();
                let extent = |i: usize| {
                    let of = || points.values().map(|(p, _)| p[i]);
                    let (low, high) = (of().reduce(f64::min), of().reduce(f64::max));
                    high.unwrap_or_default() - low.unwrap_or_default()
                };
                let diagonal = extent(0).hypot(extent(1));
                let scale = if self.options.landmarks.relative && diagonal > 0.0 {
                    diagonal
                } else {
                    1.0
                };
                for (name, (position, visible)) in &points {
                    e.landmarks.push(KeypointPair {
                        prediction: found.get(name).map(|(p, _)| *p),
                        name: format!("{class}.{name}"),
                        truth: *position,
                        visibility: if *visible {
                            Visibility::Visible
                        } else {
                            Visibility::Occluded
                        },
                        scale,
                    });
                }
            }
            if let (Some(a), Some(b)) = (pose_of(g), other.and_then(pose_of)) {
                let turns = self
                    .options
                    .symmetry
                    .get(class)
                    .copied()
                    .unwrap_or(1)
                    .max(1);
                if let Ok(angle) = angle_error(b.1.to_radians(), a.1.to_radians(), turns) {
                    e.poses.push(PoseEvidence {
                        class: class.clone(),
                        position: (a.0[0] - b.0[0]).hypot(a.0[1] - b.0[1]),
                        angle: angle.abs().to_degrees(),
                    });
                }
            }
        }
    }

    /// Transcriptions: by the place they are at when they have one, by the
    /// class otherwise. What was not read is the empty text.
    fn texts(
        &self,
        truth: &[Annotation],
        found: &[Annotation],
        size: (u32, u32),
    ) -> ov_data::Result<Vec<TextPair>> {
        let mut pairs = Vec::new();
        let mut taken = BTreeSet::new();
        for a in truth {
            let Some(text) = a.text.as_ref().filter(|t| !t.unreadable) else {
                continue;
            };
            let mut best: Option<(f64, usize)> = None;
            for (i, b) in found.iter().enumerate() {
                if b.class != a.class || b.text.is_none() || taken.contains(&i) {
                    continue;
                }
                let near = match (&a.geometry, &b.geometry) {
                    (Some(g), Some(h)) => overlap(self.shapes(), g, h, size)
                        .map_err(wrong)?
                        .unwrap_or(0.0),
                    // Nothing says it is another text.
                    _ => 1.0,
                };
                if near > 0.0 && best.is_none_or(|(v, _)| near > v) {
                    best = Some((near, i));
                }
            }
            let read = best.and_then(|(_, i)| {
                taken.insert(i);
                found[i].text.as_ref()
            });
            pairs.push(TextPair {
                reference: text.text.clone(),
                read: read.map(|t| t.text.clone()).unwrap_or_default(),
            });
        }
        Ok(pairs)
    }

    fn measurements(
        &self,
        truth: &[Annotation],
        result: &SampleResult,
    ) -> Vec<MeasurementEvidence> {
        let valid = result.state == RunState::Valid;
        let decision = match result.decision.as_deref() {
            _ if !valid => Some(ConformityDecision::Invalid),
            Some("pass" | "conforming") => Some(ConformityDecision::Pass),
            Some("fail" | "nonconforming") => Some(ConformityDecision::Fail),
            Some("indeterminate") => Some(ConformityDecision::Indeterminate),
            Some(_) => Some(ConformityDecision::Invalid),
            None => None,
        };
        let mut all = Vec::new();
        for a in truth {
            let Some(m) = &a.measurement else { continue };
            let said = result
                .predicted
                .iter()
                .filter(|p| valid && p.class == a.class)
                .filter_map(|p| p.measurement.as_ref())
                .find(|p| p.quantity == m.quantity);
            let factor = said.and_then(|p| unit_factor(self.registry, &p.unit, &m.unit));
            all.push(MeasurementEvidence {
                class: a.class.clone(),
                quantity: m.quantity.clone(),
                unit: m.unit.clone(),
                measured: said.and_then(|p| Some(p.value? * factor?)),
                uncertainty: said.and_then(|p| Some(p.uncertainty? * factor?)),
                // What is asked for is no value of this part.
                reference: m.value.filter(|_| source_of(m.kind).is_some()),
                reference_uncertainty: m.uncertainty,
                kind: m.kind,
                lower: m.lower,
                upper: m.upper,
                decision,
            });
        }
        all
    }
}

/// Position and angle in degrees of a geometry that has both.
fn pose_of(g: &Geometry) -> Option<([f64; 2], f64)> {
    let v = serde_json::to_value(&g.value).ok()?;
    let angle = v.get("angle")?;
    let value = angle.get("value")?.as_f64()?;
    let degrees = match angle.get("unit")?.as_str()? {
        "deg" => value,
        "rad" => value.to_degrees(),
        _ => return None,
    };
    let at = v.get("center").unwrap_or(&v);
    Some(([at.get("x")?.as_f64()?, at.get("y")?.as_f64()?], degrees))
}

/// Where a thing with a pose or landmarks is.
fn place_of(g: &Geometry) -> Option<[f64; 2]> {
    if let Some((at, _)) = pose_of(g) {
        return Some(at);
    }
    let all: Vec<[f64; 2]> = landmarks_of(g).into_values().map(|(p, _)| p).collect();
    let n = all.len() as f64;
    (n > 0.0).then(|| {
        [
            all.iter().map(|p| p[0]).sum::<f64>() / n,
            all.iter().map(|p| p[1]).sum::<f64>() / n,
        ]
    })
}
