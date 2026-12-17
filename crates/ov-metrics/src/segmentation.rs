//! Segmentation: metrics of label maps, pixel by pixel, and the overlap of
//! regions for matching them as objects.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::classification::BinaryCounts;
use crate::numeric::same_length;
use crate::overlap::iou_from_areas;
use crate::{AveragedMetric, Metric, MetricsError, Ratio, reason};

/// Pixels by true class and predicted class. Add label maps one after the
/// other to evaluate a dataset: the metrics are then over all its pixels,
/// not means over images.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PixelConfusion {
    /// Class names; a label is an index into this list.
    pub classes: Vec<String>,
    /// Pixels by true class, then predicted class.
    pub counts: Vec<Vec<u64>>,
    /// Pixels that were marked to be ignored.
    pub ignored: u64,
}

/// The metrics of one class.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PixelClassMetrics {
    /// Pixels: right, wrongly marked, missed, rightly left out.
    pub counts: BinaryCounts,
    /// `TP / (TP + FP + FN)`. Undefined when the class occurs on neither
    /// side; 0 when only one side has it.
    pub iou: Ratio,
    /// `2·TP / (2·TP + FP + FN)`.
    pub dice: Ratio,
    pub precision: Ratio,
    pub recall: Ratio,
}

impl From<BinaryCounts> for PixelClassMetrics {
    fn from(counts: BinaryCounts) -> Self {
        Self {
            counts,
            iou: counts.iou(),
            dice: counts.f1(),
            precision: counts.precision(),
            recall: counts.recall(),
        }
    }
}

/// What the label maps say. The means are over the classes that occur; the
/// background counts as a class like the others.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SegmentationReport {
    /// Pixels that were evaluated, and pixels that were ignored.
    pub pixels: u64,
    pub ignored: u64,
    /// Pixels with the right class, out of those evaluated.
    pub pixel_accuracy: Ratio,
    pub per_class: BTreeMap<String, PixelClassMetrics>,
    pub mean_iou: AveragedMetric,
    pub mean_dice: AveragedMetric,
}

impl PixelConfusion {
    /// Refused if a name occurs twice.
    pub fn new(classes: Vec<String>) -> Result<Self, MetricsError> {
        let twice = (1..classes.len()).find(|&i| classes[..i].contains(&classes[i]));
        if let Some(i) = twice {
            return Err(MetricsError::argument(format!(
                "two classes have the name \"{}\"",
                classes[i]
            )));
        }
        let n = classes.len();
        Ok(Self {
            classes,
            counts: vec![vec![0; n]; n],
            ignored: 0,
        })
    }

    /// Adds pixels given as truth, prediction and whether to ignore the
    /// pixel. An ignored pixel may hold any label. On an unknown label the
    /// pixels before it have been added.
    pub fn add(
        &mut self,
        pixels: impl IntoIterator<Item = (u32, u32, bool)>,
    ) -> Result<(), MetricsError> {
        for (truth, prediction, ignore) in pixels {
            if ignore {
                self.ignored += 1;
                continue;
            }
            let row = self.counts.get_mut(truth as usize);
            let Some(count) = row.and_then(|row| row.get_mut(prediction as usize)) else {
                return Err(MetricsError::argument(format!(
                    "a pixel has the labels {truth} (truth) and {prediction} (prediction), but there are {} classes",
                    self.classes.len()
                )));
            };
            *count += 1;
        }
        Ok(())
    }

    /// Adds two label maps of the same size, with a mask of pixels to
    /// ignore if there is one.
    pub fn add_maps(
        &mut self,
        truth: &[u32],
        prediction: &[u32],
        ignore: Option<&[bool]>,
    ) -> Result<(), MetricsError> {
        same_length("the label maps", truth.len(), prediction.len())?;
        if let Some(ignore) = ignore {
            same_length("label map and ignore mask", truth.len(), ignore.len())?;
        }
        let pairs = truth.iter().zip(prediction).enumerate();
        self.add(pairs.map(|(i, (t, p))| (*t, *p, ignore.is_some_and(|m| m[i]))))
    }

    pub fn report(&self) -> SegmentationReport {
        let pixels: u64 = self.counts.iter().flatten().sum();
        let mut right = 0;
        let mut per_class = BTreeMap::new();
        for (c, name) in self.classes.iter().enumerate() {
            let true_positives = self.counts[c][c];
            let of: u64 = self.counts[c].iter().sum();
            let said: u64 = self.counts.iter().map(|row| row[c]).sum();
            right += true_positives;
            let counts = BinaryCounts {
                true_positives,
                false_positives: said - true_positives,
                false_negatives: of - true_positives,
                true_negatives: pixels + true_positives - of - said,
            };
            per_class.insert(name.clone(), PixelClassMetrics::from(counts));
        }
        let mean = |pick: fn(&PixelClassMetrics) -> &Metric| {
            AveragedMetric::mean(per_class.values().map(pick))
        };
        SegmentationReport {
            pixels,
            ignored: self.ignored,
            pixel_accuracy: Ratio::new(right, pixels, reason::NO_ITEMS),
            mean_iou: mean(|c| &c.iou.metric),
            mean_dice: mean(|c| &c.dice.metric),
            per_class,
        }
    }
}

/// Areas of numbered regions in two label maps and of what they share. The
/// label 0 is background and no region. Gives the overlaps with which
/// [`crate::detection`] matches regions as objects.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RegionOverlaps {
    truth_areas: BTreeMap<u32, u64>,
    prediction_areas: BTreeMap<u32, u64>,
    shared: BTreeMap<(u32, u32), u64>,
}

impl RegionOverlaps {
    /// Counts the pixels of two label maps of the same size.
    pub fn new(truth: &[u32], prediction: &[u32]) -> Result<Self, MetricsError> {
        same_length("the label maps", truth.len(), prediction.len())?;
        let mut counted = Self::default();
        for (&t, &p) in truth.iter().zip(prediction) {
            if t != 0 {
                *counted.truth_areas.entry(t).or_default() += 1;
            }
            if p != 0 {
                *counted.prediction_areas.entry(p).or_default() += 1;
            }
            if t != 0 && p != 0 {
                *counted.shared.entry((t, p)).or_default() += 1;
            }
        }
        Ok(counted)
    }

    /// The labels of the true regions, in rising order.
    pub fn truths(&self) -> impl Iterator<Item = u32> {
        self.truth_areas.keys().copied()
    }

    /// The labels of the predicted regions, in rising order.
    pub fn predictions(&self) -> impl Iterator<Item = u32> {
        self.prediction_areas.keys().copied()
    }

    /// Intersection over union of two regions, in pixels; undefined when
    /// neither label occurs.
    pub fn iou(&self, truth: u32, prediction: u32) -> Metric {
        let area = |map: &BTreeMap<u32, u64>, label| map.get(&label).copied().unwrap_or(0) as f64;
        let shared = self.shared.get(&(truth, prediction)).copied().unwrap_or(0);
        iou_from_areas(
            shared as f64,
            area(&self.truth_areas, truth),
            area(&self.prediction_areas, prediction),
        )
    }
}
