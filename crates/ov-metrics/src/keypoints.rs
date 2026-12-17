//! Keypoints and poses: distances, shares of correct points, object
//! keypoint similarity, errors of position and angle.

use std::collections::BTreeMap;
use std::f64::consts::TAU;

use serde::{Deserialize, Serialize};

use crate::numeric::finite;
use crate::statistics::{Summary, summarise};
use crate::{Metric, MetricsError, Ratio, reason};

/// Whether a true keypoint can be seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum Visibility {
    /// Labelled and visible (2 in COCO).
    Visible,
    /// Labelled where it must be, but hidden (1 in COCO).
    Occluded,
    /// Not labelled; its position has no meaning (0 in COCO).
    Missing,
}

/// One keypoint of one object: where it is and where it was predicted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct KeypointPair {
    pub name: String,
    pub truth: [f64; 2],
    pub visibility: Visibility,
    /// None when the model gave no such point.
    pub prediction: Option<[f64; 2]>,
    /// The length errors of this object are divided by, such as the
    /// diagonal of its box; above zero.
    pub scale: f64,
}

/// The errors of the keypoints of one name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct KeypointErrors {
    /// True points by visibility. Missing ones are not evaluated, occluded
    /// ones only if that was asked for.
    pub visible: u64,
    pub occluded: u64,
    pub missing: u64,
    /// Evaluated true points without a prediction. They have no distance
    /// and are not in the summaries, but count as wrong in `correct`.
    pub undetected: u64,
    /// Predictions of points that are missing in the truth.
    pub unexpected: u64,
    /// Distances in the unit of the coordinates, and divided by the scale.
    pub distance: Summary,
    pub normalised_distance: Summary,
    /// PCK: predicted within `threshold` times the scale, the limit
    /// included, out of all evaluated true points.
    pub correct: Ratio,
}

/// The errors by keypoint name, and what they were computed with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct KeypointReport {
    pub threshold: f64,
    pub include_occluded: bool,
    pub per_name: BTreeMap<String, KeypointErrors>,
    /// All names together.
    pub all: KeypointErrors,
}

/// Errors of keypoints, by name and together. `threshold` is that of PCK,
/// as a fraction of the scale.
pub fn keypoint_report(
    pairs: &[KeypointPair],
    threshold: f64,
    include_occluded: bool,
) -> Result<KeypointReport, MetricsError> {
    finite("the threshold", [threshold])?;
    finite("the scales", pairs.iter().map(|p| p.scale))?;
    if pairs.iter().any(|p| p.scale <= 0.0) {
        return Err(MetricsError::argument(
            "the length keypoint errors are divided by must be above zero",
        ));
    }
    let labelled = pairs.iter().filter(|p| p.visibility != Visibility::Missing);
    finite("the true keypoints", labelled.flat_map(|p| p.truth))?;
    let predicted = pairs.iter().filter_map(|p| p.prediction).flatten();
    finite("the predicted keypoints", predicted)?;

    let mut by_name: BTreeMap<&str, Vec<&KeypointPair>> = BTreeMap::new();
    for pair in pairs {
        by_name.entry(&pair.name).or_default().push(pair);
    }
    let mut per_name = BTreeMap::new();
    for (name, chosen) in by_name {
        let errors = errors_of(&chosen, threshold, include_occluded)?;
        per_name.insert(name.to_owned(), errors);
    }
    let all: Vec<&KeypointPair> = pairs.iter().collect();
    Ok(KeypointReport {
        threshold,
        include_occluded,
        per_name,
        all: errors_of(&all, threshold, include_occluded)?,
    })
}

fn errors_of(
    pairs: &[&KeypointPair],
    threshold: f64,
    include_occluded: bool,
) -> Result<KeypointErrors, MetricsError> {
    let count = |v| pairs.iter().filter(|p| p.visibility == v).count() as u64;
    let (mut distances, mut normalised) = (Vec::new(), Vec::new());
    let (mut undetected, mut unexpected, mut correct) = (0, 0, 0);
    for pair in pairs {
        match (pair.visibility, pair.prediction) {
            (Visibility::Missing, prediction) => unexpected += u64::from(prediction.is_some()),
            (Visibility::Occluded, _) if !include_occluded => {}
            (_, None) => undetected += 1,
            (_, Some(prediction)) => {
                let distance = position_error(&prediction, &pair.truth);
                let relative = distance / pair.scale;
                distances.push(distance);
                normalised.push(relative);
                correct += u64::from(relative <= threshold);
            }
        }
    }
    let evaluated = distances.len() as u64 + undetected;
    Ok(KeypointErrors {
        visible: count(Visibility::Visible),
        occluded: count(Visibility::Occluded),
        missing: count(Visibility::Missing),
        undetected,
        unexpected,
        distance: summarise(&distances)?,
        normalised_distance: summarise(&normalised)?,
        correct: Ratio::new(correct, evaluated, reason::NO_ITEMS),
    })
}

/// A true keypoint for [`object_keypoint_similarity`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct OksKeypoint {
    pub truth: [f64; 2],
    pub visibility: Visibility,
    /// None counts as a similarity of 0.
    pub prediction: Option<[f64; 2]>,
    /// The spread σ of human labelling of this point, relative to the size
    /// of the object; above zero.
    pub sigma: f64,
}

/// The object keypoint similarity of COCO: the mean over the labelled
/// points (visible or occluded) of `exp(-d² / (2·s²·k²))` with `s²` the
/// area of the object and `k = 2σ`. Undefined when no point is labelled;
/// COCO then falls back to distances from the box, which is not done here.
pub fn object_keypoint_similarity(
    points: &[OksKeypoint],
    area: f64,
) -> Result<Metric, MetricsError> {
    let sigmas = points.iter().map(|p| p.sigma);
    finite("area and sigmas", sigmas.chain([area]))?;
    if area <= 0.0 || points.iter().any(|p| p.sigma <= 0.0) {
        return Err(MetricsError::argument(
            "the area and the sigmas of keypoints must be above zero",
        ));
    }
    let (mut sum, mut labelled) = (0.0, 0.0);
    for point in points {
        if point.visibility == Visibility::Missing {
            continue;
        }
        labelled += 1.0;
        if let Some(prediction) = point.prediction {
            let d = position_error(&prediction, &point.truth);
            finite("the keypoints", [d])?;
            let k = 2.0 * point.sigma;
            sum += (-d * d / (2.0 * area * k * k)).exp();
        }
    }
    Ok(Metric::divide(sum, labelled, reason::NO_ITEMS))
}

/// The distance of two points in any number of dimensions.
pub fn position_error<const N: usize>(predicted: &[f64; N], truth: &[f64; N]) -> f64 {
    let pairs = predicted.iter().zip(truth);
    pairs.fold(0.0_f64, |length, (a, b)| length.hypot(a - b))
}

/// The angle in `(-π, π]` that differs from this one by whole turns.
pub fn wrap_angle(angle: f64) -> f64 {
    wrap(angle, TAU)
}

/// Into `(-period/2, period/2]`.
fn wrap(angle: f64, period: f64) -> f64 {
    let rest = angle.rem_euclid(period);
    if rest > 0.5 * period {
        rest - period
    } else {
        rest
    }
}

/// The signed error `predicted - truth` of an angle in radians, of an
/// object that looks the same after every turn by `2π/symmetry`: in
/// `(-π/symmetry, π/symmetry]`. A symmetry of 1 is none; 0 is refused,
/// since an object symmetric under every turn has no angle.
pub fn angle_error(predicted: f64, truth: f64, symmetry: u32) -> Result<f64, MetricsError> {
    finite("the angles", [predicted, truth])?;
    if symmetry == 0 {
        return Err(MetricsError::argument(
            "the order of symmetry must be at least 1",
        ));
    }
    Ok(wrap(predicted - truth, TAU / f64::from(symmetry)))
}
