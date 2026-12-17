//! What a study evaluates, on what, and what counts as right.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::data::{Acceptance, Parameters};
use ov_data::{OutputRule, Query, Recipe, ValueRule, WorkflowSetup};
use ov_metrics::detection::{ApMethod, DetectionOptions};
use ov_metrics::text::TextNormalisation;
use serde::{Deserialize, Serialize};

use crate::gate::Gate;

/// A study as it is asked for. Nothing in it can give a workflow what it is
/// compared with: the inputs of a run are images, metadata and constants.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StudyDefinition {
    pub name: String,
    /// What the inspection is for and what the study should show.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub objective: String,
    /// The frozen version: `v0002`.
    pub version: String,
    /// Which of its samples, usually a partition.
    #[serde(default)]
    pub query: Query,
    pub predictions: Predictions,
    /// Conditions every sample is tried under. Empty: the images as they
    /// are. Changed images are no further samples: every level has its own
    /// numbers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Level>>", optional))]
    pub levels: Vec<Level>,
    #[serde(default)]
    pub options: EvaluationOptions,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Gate>>", optional))]
    pub gates: Vec<Gate>,
}

/// Where the predictions come from.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "from", rename_all = "snake_case", deny_unknown_fields)]
#[allow(clippy::large_enum_variant)]
pub enum Predictions {
    /// A workflow that is run on every sample.
    Workflow {
        /// Its file.
        path: String,
        #[serde(default)]
        setup: WorkflowSetup,
        /// What its outputs say: labels, objects, areas, text, landmarks,
        /// measurements.
        #[serde(default)]
        outputs: Vec<OutputRule>,
        #[serde(default)]
        read: Readings,
        /// The longest a run may take, in seconds.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        time_limit: Option<f64>,
    },
    /// A file with what another program found: a COCO result list for the
    /// exported dataset, or a line of JSON per sample, as a study itself
    /// writes them.
    File { path: String },
}

/// Single values of a run that are kept beside the annotations.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Readings {
    /// A number that is higher the more defective the part looks.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub score: Option<ValueRule>,
    /// An image with such a number for every pixel, of the size of the
    /// inspected image.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub pixel_score: Option<PixelScore>,
    /// The decision of a measurement: `pass`, `fail`, `indeterminate` or
    /// `invalid`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub decision: Option<ValueRule>,
    /// Anything else worth seeing beside a result, by name.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts",
        ts(as = "Option<BTreeMap<String, ValueRule>>", optional)
    )]
    pub values: BTreeMap<String, ValueRule>,
}

/// Pixels are counted in bins over a fixed range, so that no image of
/// scores has to be kept.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PixelScore {
    pub output: ov_core::InterfaceId,
    /// The field, when the output is a structure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub value: Option<String>,
    /// Scores outside are counted at the nearer end.
    pub lower: f64,
    pub upper: f64,
    /// 512 when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub bins: Option<u32>,
}

/// One condition of a robustness study.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Level {
    pub name: String,
    /// What varies, when it is a number: the abscissa of a curve.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub value: Option<f64>,
    /// Without steps: the images as they are.
    #[serde(default)]
    pub recipe: Recipe,
}

/// One parameter tried at several values, everything else as it is.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sweep {
    pub transformation: String,
    pub parameter: String,
    pub values: Vec<f64>,
    /// The other parameters.
    #[serde(default)]
    pub parameters: Parameters,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub seed: u64,
}

impl Sweep {
    /// The unchanged images first, then one level per value.
    pub fn levels(&self) -> Vec<Level> {
        let mut levels = vec![Level {
            name: "unchanged".into(),
            ..Level::default()
        }];
        levels.extend(self.values.iter().map(|v| {
            let mut parameters = self.parameters.clone();
            let whole = v.fract() == 0.0;
            parameters.insert(
                self.parameter.clone(),
                // A whole number suits a parameter of either kind.
                if whole {
                    (*v as i64).into()
                } else {
                    (*v).into()
                },
            );
            Level {
                name: format!("{} {v}", self.parameter),
                value: Some(*v),
                recipe: Recipe {
                    steps: vec![ov_data::Step {
                        transformation: self.transformation.clone(),
                        parameters,
                        ..ov_data::Step::default()
                    }],
                    seed: self.seed,
                    ..Recipe::default()
                },
            }
        }));
        levels
    }
}

/// What counts as right. All of it is part of the result.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EvaluationOptions {
    /// What a label means for the part, where it should differ from the
    /// schema.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts",
        ts(as = "Option<BTreeMap<String, Acceptance>>", optional)
    )]
    pub acceptance: BTreeMap<String, Acceptance>,
    /// Labels that decline to say what it is, such as `unknown`.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<BTreeSet<String>>", optional))]
    pub abstentions: BTreeSet<String>,
    pub objects: ObjectOptions,
    pub areas: AreaOptions,
    pub landmarks: LandmarkOptions,
    /// Changes made to both texts before they are compared again. The
    /// comparison of the unchanged texts is always reported.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub text: Option<TextNormalisation>,
    /// How many turns by equal angles leave a thing of a class as it is: 2
    /// for a rectangle without a mark. 1 when left out.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<BTreeMap<String, u32>>", optional))]
    pub symmetry: BTreeMap<String, u32>,
    /// Metrics extensions contribute.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<ContributedMetric>>", optional))]
    pub contributed: Vec<ContributedMetric>,
    pub confidence: ConfidenceOptions,
    /// What each outcome costs, for the mean cost of a part.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub costs: Option<OutcomeCosts>,
    /// Measure what the values of every run hold.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub memory: bool,
}

/// What the outcomes of an inspection cost, as somebody who knows the
/// business says: no number here is ever supposed.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutcomeCosts {
    /// A defective part that was accepted.
    pub false_acceptance: f64,
    /// A good part that was rejected or sent to rework.
    pub false_rejection: f64,
    /// A part nothing was decided about: a person looks at it.
    pub review: f64,
    /// A part without a valid result.
    pub invalid: f64,
    /// The share of defective parts in production. Without it the share
    /// among the samples counts, which is usually far higher.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub defective_share: Option<f64>,
    /// What the numbers are in: `EUR`.
    pub unit: String,
}

impl OutcomeCosts {
    pub(crate) fn check(&self) -> ov_data::Result<()> {
        let all = [
            self.false_acceptance,
            self.false_rejection,
            self.review,
            self.invalid,
        ];
        if all.iter().any(|c| !c.is_finite() || *c < 0.0) {
            return ov_data::error("invalid-option", "a cost is a finite number from 0 on");
        }
        if self
            .defective_share
            .is_some_and(|s| !(0.0..=1.0).contains(&s))
        {
            return ov_data::error("invalid-option", "a share is between 0 and 1");
        }
        Ok(())
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContributedMetric {
    pub metric: String,
    #[serde(default)]
    pub parameters: Parameters,
}

/// How found things are compared with those there are.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ObjectOptions {
    /// Only these classes; all with instances when empty.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<BTreeSet<String>>", optional))]
    pub classes: BTreeSet<String>,
    /// From this intersection over union on a thing is found. Counts,
    /// precision and recall use it.
    pub minimum_overlap: f64,
    /// Found things with a lower score do not count for those. Average
    /// precision uses all.
    pub minimum_score: f64,
    /// Of the average precision.
    pub overlaps: Vec<f64>,
    pub method: ApMethod,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub most_per_class: Option<u32>,
    /// A thing found with another class is still found.
    pub any_class: bool,
}

impl Default for ObjectOptions {
    fn default() -> Self {
        let coco = DetectionOptions::coco();
        Self {
            classes: BTreeSet::new(),
            minimum_overlap: 0.5,
            minimum_score: 0.0,
            overlaps: coco.iou_thresholds,
            method: coco.method,
            most_per_class: Some(100),
            any_class: false,
        }
    }
}

impl ObjectOptions {
    pub(crate) fn detection(&self) -> DetectionOptions {
        DetectionOptions {
            iou_thresholds: self.overlaps.clone(),
            method: self.method,
            most_per_class: self.most_per_class.map(|n| n as usize),
        }
    }
}

/// How areas are compared, pixel by pixel.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AreaOptions {
    /// Only these classes, of whatever role; all regions when empty.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<BTreeSet<String>>", optional))]
    pub classes: BTreeSet<String>,
    /// Compare whether a pixel belongs to any of the classes, not to which.
    pub merged: bool,
    /// A region counts as seen when this share of it was found.
    pub minimum_coverage: f64,
}

impl Default for AreaOptions {
    fn default() -> Self {
        Self {
            classes: BTreeSet::new(),
            merged: false,
            minimum_coverage: 0.5,
        }
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LandmarkOptions {
    /// A landmark is right within this distance: in pixels, or as a share
    /// of the diagonal of the box around the thing's landmarks.
    pub threshold: f64,
    pub relative: bool,
    pub include_occluded: bool,
}

impl Default for LandmarkOptions {
    fn default() -> Self {
        Self {
            threshold: 0.05,
            relative: true,
            include_occluded: true,
        }
    }
}

/// How the intervals are made.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ConfidenceOptions {
    pub level: f64,
    /// Resamples of a bootstrap; 0 for none.
    pub resamples: u32,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub seed: u64,
}

impl Default for ConfidenceOptions {
    fn default() -> Self {
        Self {
            level: 0.95,
            resamples: 1000,
            seed: 1,
        }
    }
}
