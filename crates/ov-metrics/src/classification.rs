//! Classification: confusion matrix, per-class and averaged metrics,
//! false acceptance and false rejection, several labels per item.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{AveragedMetric, Ratio, reason};

/// Counts of a yes/no question: is the item (pixel, label) of the class?
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct BinaryCounts {
    /// Of the class, and said to be.
    pub true_positives: u64,
    /// Not of the class, but said to be.
    pub false_positives: u64,
    /// Of the class, but said not to be.
    pub false_negatives: u64,
    /// Not of the class, and said not to be.
    pub true_negatives: u64,
}

impl BinaryCounts {
    /// Counts one decision.
    pub fn add(&mut self, truth: bool, predicted: bool) {
        match (truth, predicted) {
            (true, true) => self.true_positives += 1,
            (false, true) => self.false_positives += 1,
            (true, false) => self.false_negatives += 1,
            (false, false) => self.true_negatives += 1,
        }
    }

    /// `TP / (TP + FP)`; undefined when nothing was predicted.
    pub fn precision(&self) -> Ratio {
        let predicted = self.true_positives + self.false_positives;
        Ratio::new(self.true_positives, predicted, reason::NO_PREDICTIONS)
    }

    /// `TP / (TP + FN)`; undefined when the class does not occur.
    pub fn recall(&self) -> Ratio {
        let positives = self.true_positives + self.false_negatives;
        Ratio::new(self.true_positives, positives, reason::NO_POSITIVES)
    }

    /// `TN / (TN + FP)`; undefined when only the class occurs.
    pub fn specificity(&self) -> Ratio {
        let negatives = self.true_negatives + self.false_positives;
        Ratio::new(self.true_negatives, negatives, reason::NO_NEGATIVES)
    }

    /// `2·TP / (2·TP + FP + FN)`, the harmonic mean of precision and
    /// recall, also called Dice coefficient. 0 when the class occurs or is
    /// predicted but never both; undefined when neither happens.
    pub fn f1(&self) -> Ratio {
        let twice = 2 * self.true_positives;
        let all = twice + self.false_positives + self.false_negatives;
        Ratio::new(twice, all, reason::CLASS_ABSENT)
    }

    /// `TP / (TP + FP + FN)`, intersection over union.
    pub fn iou(&self) -> Ratio {
        let union = self.true_positives + self.false_positives + self.false_negatives;
        Ratio::new(self.true_positives, union, reason::CLASS_ABSENT)
    }

    fn plus(self, other: &Self) -> Self {
        Self {
            true_positives: self.true_positives + other.true_positives,
            false_positives: self.false_positives + other.false_positives,
            false_negatives: self.false_negatives + other.false_negatives,
            true_negatives: self.true_negatives + other.true_negatives,
        }
    }
}

/// The metrics of one class against all others.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ClassMetrics {
    pub counts: BinaryCounts,
    pub precision: Ratio,
    pub recall: Ratio,
    pub specificity: Ratio,
    pub f1: Ratio,
}

impl From<BinaryCounts> for ClassMetrics {
    fn from(counts: BinaryCounts) -> Self {
        Self {
            counts,
            precision: counts.precision(),
            recall: counts.recall(),
            specificity: counts.specificity(),
            f1: counts.f1(),
        }
    }
}

/// An average of every metric over the classes. A class for which a metric
/// is undefined is left out of the average of that metric and counted; it
/// is never taken as 0.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ClassAverages {
    pub precision: AveragedMetric,
    pub recall: AveragedMetric,
    pub specificity: AveragedMetric,
    pub f1: AveragedMetric,
}

impl ClassAverages {
    fn over(
        classes: &BTreeMap<String, ClassMetrics>,
        weight: impl Fn(&BinaryCounts) -> f64,
    ) -> Self {
        let average = |pick: fn(&ClassMetrics) -> &Ratio| {
            AveragedMetric::weighted(
                classes
                    .values()
                    .map(|c| (&pick(c).metric, weight(&c.counts))),
            )
        };
        Self {
            precision: average(|c| &c.precision),
            recall: average(|c| &c.recall),
            specificity: average(|c| &c.specificity),
            f1: average(|c| &c.f1),
        }
    }
}

/// The three usual averages over classes or labels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Averages {
    /// Every class counts the same.
    pub macro_average: ClassAverages,
    /// The counts of all classes added up, then the metric once. With one
    /// class per item, precision, recall and F1 all equal the accuracy.
    pub micro: ClassMetrics,
    /// Every class counts with the number of items that are of it.
    pub weighted: ClassAverages,
}

impl Averages {
    fn of(classes: &BTreeMap<String, ClassMetrics>) -> Self {
        let sum = classes
            .values()
            .fold(BinaryCounts::default(), |sum, c| sum.plus(&c.counts));
        Self {
            macro_average: ClassAverages::over(classes, |_| 1.0),
            micro: sum.into(),
            weighted: ClassAverages::over(classes, |c| {
                (c.true_positives + c.false_negatives) as f64
            }),
        }
    }
}

/// What a classifier said about an item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum ClassPrediction {
    Class(String),
    /// It declined to decide, for example below a confidence threshold.
    Abstained,
    /// There is no result: the run failed or the image was unusable.
    Invalid,
}

/// Counts of items by true class and predicted class. Items without a
/// truth, and items without a predicted class, are counted beside the
/// matrix and never dropped.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ConfusionMatrix {
    /// Every class that was declared or has occurred on either side.
    pub classes: BTreeSet<String>,
    /// True class, then predicted class; pairs that never occurred are
    /// missing.
    pub counts: BTreeMap<String, BTreeMap<String, u64>>,
    /// Labelled items the classifier abstained from, by true class.
    pub abstained: BTreeMap<String, u64>,
    /// Labelled items without a valid result, by true class.
    pub invalid: BTreeMap<String, u64>,
    /// Items without a truth, whatever was predicted.
    pub unlabelled: u64,
}

/// What a confusion matrix says. Every metric but `correct_of_labelled` is
/// over the items that have both a truth and a predicted class; read them
/// together with `coverage`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ClassificationReport {
    /// All items that were added.
    pub items: u64,
    pub abstained: u64,
    pub invalid: u64,
    pub unlabelled: u64,
    /// Items with a truth and a predicted class, out of those with a truth.
    pub coverage: Ratio,
    /// Right, out of the items with a truth and a predicted class.
    pub accuracy: Ratio,
    /// Right, out of all items with a truth: abstentions and invalid
    /// results count as not right.
    pub correct_of_labelled: Ratio,
    /// The mean recall over the classes that occur in the truth, among the
    /// items with a predicted class, like `accuracy`.
    pub balanced_accuracy: AveragedMetric,
    pub per_class: BTreeMap<String, ClassMetrics>,
    pub averages: Averages,
}

impl ConfusionMatrix {
    /// A matrix that knows these classes even if they never occur.
    pub fn new(classes: impl IntoIterator<Item = String>) -> Self {
        Self {
            classes: classes.into_iter().collect(),
            ..Self::default()
        }
    }

    /// Adds one item.
    pub fn add(&mut self, truth: Option<&str>, prediction: &ClassPrediction) {
        if let ClassPrediction::Class(class) = prediction {
            self.classes.insert(class.clone());
        }
        let Some(truth) = truth else {
            self.unlabelled += 1;
            return;
        };
        self.classes.insert(truth.to_owned());
        let count = match prediction {
            ClassPrediction::Class(class) => self
                .counts
                .entry(truth.to_owned())
                .or_default()
                .entry(class.clone())
                .or_default(),
            ClassPrediction::Abstained => self.abstained.entry(truth.to_owned()).or_default(),
            ClassPrediction::Invalid => self.invalid.entry(truth.to_owned()).or_default(),
        };
        *count += 1;
    }

    /// The number of items of the true class predicted as the other.
    pub fn count(&self, truth: &str, predicted: &str) -> u64 {
        let row = self.counts.get(truth);
        row.and_then(|row| row.get(predicted)).copied().unwrap_or(0)
    }

    pub fn report(&self) -> ClassificationReport {
        let mut of_class: BTreeMap<&str, u64> = BTreeMap::new();
        let mut said_class: BTreeMap<&str, u64> = BTreeMap::new();
        let (mut scored, mut right) = (0, 0);
        for (truth, row) in &self.counts {
            for (predicted, count) in row {
                *of_class.entry(truth).or_default() += count;
                *said_class.entry(predicted).or_default() += count;
                scored += count;
                right += if truth == predicted { *count } else { 0 };
            }
        }
        let per_class: BTreeMap<String, ClassMetrics> = self
            .classes
            .iter()
            .map(|class| {
                let true_positives = self.count(class, class);
                let of = of_class.get(class.as_str()).copied().unwrap_or(0);
                let said = said_class.get(class.as_str()).copied().unwrap_or(0);
                let counts = BinaryCounts {
                    true_positives,
                    false_positives: said - true_positives,
                    false_negatives: of - true_positives,
                    true_negatives: scored + true_positives - of - said,
                };
                (class.clone(), counts.into())
            })
            .collect();
        let abstained: u64 = self.abstained.values().sum();
        let invalid: u64 = self.invalid.values().sum();
        let labelled = scored + abstained + invalid;
        ClassificationReport {
            items: labelled + self.unlabelled,
            abstained,
            invalid,
            unlabelled: self.unlabelled,
            coverage: Ratio::new(scored, labelled, reason::NO_ITEMS),
            accuracy: Ratio::new(right, scored, reason::NO_ITEMS),
            correct_of_labelled: Ratio::new(right, labelled, reason::NO_ITEMS),
            balanced_accuracy: AveragedMetric::mean(per_class.values().map(|c| &c.recall.metric)),
            averages: Averages::of(&per_class),
            per_class,
        }
    }

    /// False acceptance and rejection when these classes are defects and
    /// all others are good. An item of one defect class taken for another
    /// defect is rejected, as it should be.
    pub fn defect_rates(&self, defects: &BTreeSet<String>) -> DefectRates {
        let mut counts = BinaryCounts::default();
        for (truth, row) in &self.counts {
            for (predicted, count) in row {
                let cell = match (defects.contains(truth), defects.contains(predicted)) {
                    (true, true) => &mut counts.true_positives,
                    (true, false) => &mut counts.false_negatives,
                    (false, true) => &mut counts.false_positives,
                    (false, false) => &mut counts.true_negatives,
                };
                *cell += count;
            }
        }
        DefectRates::from(counts)
    }
}

/// The two errors of an inspection that accepts or rejects. Of the counts,
/// a positive is a defective item, predicted positive means rejected.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DefectRates {
    pub counts: BinaryCounts,
    /// Defective items that were accepted, out of all defective items.
    pub false_acceptance: Ratio,
    /// Good items that were rejected, out of all good items.
    pub false_rejection: Ratio,
}

impl From<BinaryCounts> for DefectRates {
    fn from(counts: BinaryCounts) -> Self {
        let defective = counts.true_positives + counts.false_negatives;
        let good = counts.true_negatives + counts.false_positives;
        Self {
            counts,
            false_acceptance: Ratio::new(counts.false_negatives, defective, reason::NO_POSITIVES),
            false_rejection: Ratio::new(counts.false_positives, good, reason::NO_NEGATIVES),
        }
    }
}

/// An item that may carry any number of labels, on both sides.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct MultilabelItem {
    pub truth: BTreeSet<String>,
    pub prediction: BTreeSet<String>,
}

/// Metrics of a classifier that gives any number of labels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct MultilabelReport {
    pub items: u64,
    pub per_label: BTreeMap<String, ClassMetrics>,
    pub averages: Averages,
    /// Items with exactly the right set of labels, out of all items.
    pub exact_match: Ratio,
    /// Wrong yes/no decisions, out of items times labels.
    pub hamming_loss: Ratio,
}

/// Evaluates the items. `labels` names labels that count even if they never
/// occur; they change the Hamming loss and the specificity.
pub fn multilabel_report(
    labels: impl IntoIterator<Item = String>,
    items: &[MultilabelItem],
) -> MultilabelReport {
    let mut labels: BTreeSet<String> = labels.into_iter().collect();
    for item in items {
        labels.extend(item.truth.iter().chain(&item.prediction).cloned());
    }
    let per_label: BTreeMap<String, ClassMetrics> = labels
        .into_iter()
        .map(|label| {
            let mut counts = BinaryCounts::default();
            for item in items {
                counts.add(
                    item.truth.contains(&label),
                    item.prediction.contains(&label),
                );
            }
            (label, counts.into())
        })
        .collect();
    let count = items.len() as u64;
    let exact = items.iter().filter(|i| i.truth == i.prediction).count() as u64;
    let averages = Averages::of(&per_label);
    let sum = &averages.micro.counts;
    MultilabelReport {
        items: count,
        exact_match: Ratio::new(exact, count, reason::NO_ITEMS),
        hamming_loss: Ratio::new(
            sum.false_positives + sum.false_negatives,
            count * per_label.len() as u64,
            reason::NO_ITEMS,
        ),
        per_label,
        averages,
    }
}
