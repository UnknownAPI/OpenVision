//! What a score tells before a threshold is chosen: ROC and precision-recall
//! curves, their areas, threshold sweeps and histograms.
//!
//! A higher score means more likely positive (in inspection: defective),
//! and an item counts as positive from the threshold on
//! (`score >= threshold`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::classification::{BinaryCounts, DefectRates};
use crate::numeric::finite;
use crate::{Metric, MetricsError, reason};

/// The items that share one score.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Level {
    score: f64,
    /// Items with this score or a higher one.
    positives: u64,
    negatives: u64,
}

/// Scores of items whose truth is known, sorted once. Every curve and area
/// is computed from it. Ten million items take up to 400 MB and, optimised,
/// about a second; [`BinnedScores`] needs hardly any memory.
#[derive(Clone, Debug)]
pub struct RankedScores {
    /// From the highest score to the lowest.
    levels: Vec<Level>,
    positives: u64,
    negatives: u64,
}

/// One point of the ROC curve.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RocPoint {
    /// Positive from this score on; none for the first point, at which
    /// nothing is positive.
    pub threshold: Option<f64>,
    pub true_positives: u64,
    pub false_positives: u64,
    /// `TP / positives` and `FP / negatives`.
    pub true_positive_rate: Metric,
    pub false_positive_rate: Metric,
}

/// One point of the precision-recall curve.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PrecisionRecallPoint {
    /// Positive from this score on.
    pub threshold: f64,
    pub true_positives: u64,
    pub false_positives: u64,
    pub precision: f64,
    /// Undefined without positive items.
    pub recall: Metric,
}

/// What the two errors of an inspection cost, in any unit.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ErrorCosts {
    /// Of one defective item accepted.
    pub false_acceptance: f64,
    /// Of one good item rejected.
    pub false_rejection: f64,
    /// The share of defective items to expect in production. Without it
    /// the share among the evaluated items is taken, which is usually far
    /// higher.
    pub defective_share: Option<f64>,
}

/// The errors at one threshold.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ThresholdPoint {
    pub threshold: f64,
    pub rates: DefectRates,
    /// Per item: `π·FAR·c_FA + (1 - π)·FRR·c_FR` with π the share of
    /// defective items.
    pub expected_cost: Metric,
}

impl RankedScores {
    /// Sorts the scores; `true` marks a positive item. A score that is not
    /// finite is refused.
    pub fn new(items: impl IntoIterator<Item = (f64, bool)>) -> Result<Self, MetricsError> {
        // Adding zero turns -0 into 0: equal scores must sort together.
        let mut items: Vec<(f64, bool)> = items.into_iter().map(|(s, p)| (s + 0.0, p)).collect();
        finite("the scores", items.iter().map(|(s, _)| *s))?;
        items.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        let mut levels: Vec<Level> = Vec::new();
        let (mut positives, mut negatives) = (0, 0);
        for (score, positive) in items {
            positives += u64::from(positive);
            negatives += u64::from(!positive);
            let level = Level {
                score,
                positives,
                negatives,
            };
            match levels.last_mut() {
                Some(last) if last.score == score => *last = level,
                _ => levels.push(level),
            }
        }
        Ok(Self {
            levels,
            positives,
            negatives,
        })
    }

    pub fn positives(&self) -> u64 {
        self.positives
    }

    pub fn negatives(&self) -> u64 {
        self.negatives
    }

    /// The area under the ROC curve: the probability that a random positive
    /// scores higher than a random negative, equal scores counting half.
    /// Undefined unless both occur.
    pub fn auroc(&self) -> Metric {
        area_under_roc(self.levels.iter().map(|l| (l.positives, l.negatives)))
    }

    /// Average precision `Σ (Rₙ - Rₙ₋₁)·Pₙ` over the distinct scores from
    /// the highest down, without interpolation, as `average_precision_score`
    /// of scikit-learn. Undefined without positives. (The interpolated
    /// variants of object detection are in [`crate::detection`].)
    pub fn average_precision(&self) -> Metric {
        step_precision(self.levels.iter().map(|l| (l.positives, l.negatives)))
    }

    /// The points of the ROC curve from (0, 0) to (1, 1), one per distinct
    /// score. With more than `most` points an even selection that keeps
    /// both ends; the area is never computed from the selection.
    pub fn roc_curve(&self, most: usize) -> Vec<RocPoint> {
        let point = |threshold, tp: u64, fp: u64| RocPoint {
            threshold,
            true_positives: tp,
            false_positives: fp,
            true_positive_rate: Metric::divide(
                tp as f64,
                self.positives as f64,
                reason::NO_POSITIVES,
            ),
            false_positive_rate: Metric::divide(
                fp as f64,
                self.negatives as f64,
                reason::NO_NEGATIVES,
            ),
        };
        let mut points = vec![point(None, 0, 0)];
        points.extend(
            selection(self.levels.len(), most.saturating_sub(1))
                .map(|i| self.levels[i])
                .map(|l| point(Some(l.score), l.positives, l.negatives)),
        );
        points
    }

    /// The points of the precision-recall curve from the highest score
    /// down, selected like those of [`RankedScores::roc_curve`].
    pub fn precision_recall_curve(&self, most: usize) -> Vec<PrecisionRecallPoint> {
        selection(self.levels.len(), most)
            .map(|i| self.levels[i])
            .map(|l| PrecisionRecallPoint {
                threshold: l.score,
                true_positives: l.positives,
                false_positives: l.negatives,
                precision: l.positives as f64 / (l.positives + l.negatives) as f64,
                recall: Metric::divide(
                    l.positives as f64,
                    self.positives as f64,
                    reason::NO_POSITIVES,
                ),
            })
            .collect()
    }

    /// The decisions at a threshold.
    pub fn counts_at(&self, threshold: f64) -> BinaryCounts {
        let reached = self.levels.partition_point(|l| l.score >= threshold);
        let (tp, fp) = match reached.checked_sub(1) {
            Some(i) => (self.levels[i].positives, self.levels[i].negatives),
            None => (0, 0),
        };
        BinaryCounts {
            true_positives: tp,
            false_positives: fp,
            false_negatives: self.positives - tp,
            true_negatives: self.negatives - fp,
        }
    }

    /// Errors and cost at each threshold, in the order given.
    pub fn sweep(
        &self,
        thresholds: &[f64],
        costs: &ErrorCosts,
    ) -> Result<Vec<ThresholdPoint>, MetricsError> {
        finite("the thresholds", thresholds.iter().copied())?;
        finite("the costs", [costs.false_acceptance, costs.false_rejection])?;
        let share = match costs.defective_share {
            Some(share) if (0.0..=1.0).contains(&share) => Some(share),
            Some(_) => {
                return Err(MetricsError::argument(
                    "the share of defective items must lie between 0 and 1",
                ));
            }
            None => {
                let all = (self.positives + self.negatives) as f64;
                (all > 0.0).then(|| self.positives as f64 / all)
            }
        };
        Ok(thresholds
            .iter()
            .map(|&threshold| {
                let rates = DefectRates::from(self.counts_at(threshold));
                ThresholdPoint {
                    threshold,
                    expected_cost: expected_cost(&rates, costs, share),
                    rates,
                }
            })
            .collect())
    }
}

/// A rate that is undefined matters only if its kind of item is expected.
fn expected_cost(rates: &DefectRates, costs: &ErrorCosts, share: Option<f64>) -> Metric {
    let Some(share) = share else {
        return Metric::undefined(reason::NO_ITEMS);
    };
    let mut sum = 0.0;
    for (weight, rate) in [
        (share * costs.false_acceptance, &rates.false_acceptance),
        (
            (1.0 - share) * costs.false_rejection,
            &rates.false_rejection,
        ),
    ] {
        match &rate.metric {
            _ if weight == 0.0 => {}
            Metric::Value(rate) => sum += weight * rate,
            undefined => return undefined.clone(),
        }
    }
    Metric::Value(sum)
}

/// At most `most` indices of `0..length`, evenly spread with both ends; of
/// several a single one is the last.
fn selection(length: usize, most: usize) -> impl Iterator<Item = usize> {
    let count = length.min(most);
    (0..count).map(move |i| match count {
        1 => length - 1,
        _ => (i as u128 * (length - 1) as u128 / (count - 1) as u128) as usize,
    })
}

/// The area from counts summed from the highest score down: each step adds
/// its positives times the negatives below it, and half those beside it.
fn area_under_roc(levels: impl Iterator<Item = (u64, u64)>) -> Metric {
    // Twice the sum, in whole numbers, so that it is exact.
    let mut twice = 0_u128;
    let mut last = (0, 0);
    for (p, n) in levels {
        // Positives of earlier levels and half of this one's outrank the
        // negatives of this level.
        twice += u128::from(n - last.1) * (u128::from(last.0) + u128::from(p));
        last = (p, n);
    }
    let (positives, negatives) = last;
    if positives == 0 {
        Metric::undefined(reason::NO_POSITIVES)
    } else if negatives == 0 {
        Metric::undefined(reason::NO_NEGATIVES)
    } else {
        Metric::Value(0.5 * twice as f64 / positives as f64 / negatives as f64)
    }
}

fn step_precision(levels: impl Iterator<Item = (u64, u64)>) -> Metric {
    let (mut sum, mut last) = (0.0, 0);
    for (p, n) in levels {
        if p > last {
            sum += (p - last) as f64 * (p as f64 / (p + n) as f64);
        }
        last = p;
    }
    Metric::divide(sum, last as f64, reason::NO_POSITIVES)
}

/// Scores counted in bins of equal width instead of being kept: memory does
/// not grow with the number of items, as for every pixel of a dataset.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct BinnedScores {
    pub lower: f64,
    pub upper: f64,
    /// Positive and negative items per bin, from the lowest score up. The
    /// first and the last bin also take what lies outside the range.
    pub positives: Vec<u64>,
    pub negatives: Vec<u64>,
}

/// A metric from binned scores, and between which limits the metric of the
/// scores themselves lies, whatever their order within the bins.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct BinnedMetric {
    /// The metric as if all scores of a bin were equal.
    pub estimate: Metric,
    pub lower: Metric,
    pub upper: Metric,
}

impl BinnedScores {
    pub fn new(lower: f64, upper: f64, bins: usize) -> Result<Self, MetricsError> {
        bin_width(lower, upper, bins)?;
        Ok(Self {
            lower,
            upper,
            positives: vec![0; bins],
            negatives: vec![0; bins],
        })
    }

    /// Counts one item; a score that is not finite is refused.
    pub fn add(&mut self, score: f64, positive: bool) -> Result<(), MetricsError> {
        finite("the scores", [score])?;
        let counts = if positive {
            &mut self.positives
        } else {
            &mut self.negatives
        };
        let bin = bin_of(score, self.lower, self.upper, counts.len());
        if let Some(count) = counts.get_mut(bin) {
            *count += 1;
        }
        Ok(())
    }

    /// The counts summed from the highest bin down.
    fn levels(&self) -> impl Iterator<Item = (u64, u64)> {
        let pairs = self.positives.iter().zip(&self.negatives).rev();
        pairs.scan((0, 0), |sum, (p, n)| {
            sum.0 += p;
            sum.1 += n;
            Some(*sum)
        })
    }

    /// AUROC. Only pairs within a bin are uncertain, and the estimate takes
    /// each as half: the error is at most `½·Σ pᵢnᵢ / (P·N)`.
    pub fn auroc(&self) -> BinnedMetric {
        let estimate = area_under_roc(self.levels());
        let within: f64 = self
            .positives
            .iter()
            .zip(&self.negatives)
            .map(|(p, n)| *p as f64 * *n as f64)
            .sum();
        let (p, n) = self.levels().last().unwrap_or((0, 0));
        let error = 0.5 * within / p as f64 / n as f64;
        BinnedMetric {
            lower: estimate.map(|v| (v - error).max(0.0)),
            upper: estimate.map(|v| (v + error).min(1.0)),
            estimate,
        }
    }

    /// Average precision. The lower limit supposes the negatives of every
    /// bin above its positives, the upper limit all positives first.
    pub fn average_precision(&self) -> BinnedMetric {
        let (mut low, mut high) = (0.0, 0.0);
        let mut last = (0, 0);
        for (p, n) in self.levels() {
            if p > last.0 {
                let (before, now) = (last.0 as f64, p as f64);
                high += (now - before) * (now / (now + last.1 as f64));
                // Σ k/(k + n) over the new positives, from below by the
                // integral of the increasing function x/(x + n).
                let n = n as f64;
                low += now - before;
                if n > 0.0 {
                    low -= n * ((now + n) / (before + n)).ln();
                }
            }
            last = (p, n);
        }
        let of = |sum: f64| Metric::divide(sum, last.0 as f64, reason::NO_POSITIVES);
        BinnedMetric {
            estimate: step_precision(self.levels()),
            lower: of(low.max(0.0)),
            upper: of(high),
        }
    }
}

fn bin_width(lower: f64, upper: f64, bins: usize) -> Result<f64, MetricsError> {
    finite("the range of the bins", [lower, upper, upper - lower])?;
    if bins == 0 || lower >= upper {
        return Err(MetricsError::argument(
            "a histogram needs at least one bin and an upper limit above the lower",
        ));
    }
    Ok((upper - lower) / bins as f64)
}

/// The bin of a score, the outer bins taking what lies outside. A score on
/// a border belongs to the bin above it, `upper` to the last bin.
fn bin_of(score: f64, lower: f64, upper: f64, bins: usize) -> usize {
    let position = (score - lower) / (upper - lower) * bins as f64;
    // The cast takes negative numbers to 0.
    (position as usize).min(bins.saturating_sub(1))
}

/// Histograms of the scores of several classes over the same bins.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ScoreHistograms {
    pub lower: f64,
    pub upper: f64,
    pub bin_width: f64,
    pub classes: BTreeMap<String, ClassHistogram>,
}

/// The histogram of one class.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ClassHistogram {
    /// Items per bin; a score on a border belongs to the bin above it, the
    /// upper limit to the last bin.
    pub bins: Vec<u64>,
    /// Items outside the range, which are in no bin.
    pub below: u64,
    pub above: u64,
}

/// Counts the scores of every class in `bins` bins of equal width.
pub fn score_histograms<'a>(
    items: impl IntoIterator<Item = (&'a str, f64)>,
    lower: f64,
    upper: f64,
    bins: usize,
) -> Result<ScoreHistograms, MetricsError> {
    let bin_width = bin_width(lower, upper, bins)?;
    let mut classes: BTreeMap<String, ClassHistogram> = BTreeMap::new();
    for (class, score) in items {
        finite("the scores", [score])?;
        if !classes.contains_key(class) {
            let empty = ClassHistogram {
                bins: vec![0; bins],
                ..ClassHistogram::default()
            };
            classes.insert(class.to_owned(), empty);
        }
        let Some(histogram) = classes.get_mut(class) else {
            continue;
        };
        if score < lower {
            histogram.below += 1;
        } else if score > upper {
            histogram.above += 1;
        } else {
            histogram.bins[bin_of(score, lower, upper, bins)] += 1;
        }
    }
    Ok(ScoreHistograms {
        lower,
        upper,
        bin_width,
        classes,
    })
}
