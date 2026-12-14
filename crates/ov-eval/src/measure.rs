//! Metrics over evidence: every number with what it is out of, how sure it
//! is, and why it is missing when it is.
//!
//! A metric is kept as something that can be computed for any selection of
//! the samples. That is what a bootstrap needs, and what makes a paired
//! comparison of two studies possible.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::data::Acceptance;
use ov_metrics::classification::BinaryCounts;
use ov_metrics::conformity::{ConformityCase, conformity_report};
use ov_metrics::curves::{BinnedScores, RankedScores};
use ov_metrics::detection::{ApMethod, ImageObjects, evaluate_detection};
use ov_metrics::statistics::{
    BootstrapOptions, SampleLimits, clopper_pearson, cluster_bootstrap, quantile,
    small_sample_warnings, wilson, zero_event_upper_bound,
};
use ov_metrics::text::levenshtein;
use ov_metrics::{Metric, Ratio, reason};
use serde::{Deserialize, Serialize};

use crate::definition::{ConfidenceOptions, EvaluationOptions, OutcomeCosts};
use crate::evidence::{Evidence, RunState};

/// Most elementary steps all resamples of one bootstrap may take together.
const MOST_WORK: f64 = 4e8;
/// Fewer resamples than these say nothing about the ends of an interval.
const FEWEST_RESAMPLES: u32 = 200;

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Better {
    Higher,
    Lower,
    /// Neither: a bias is best at zero, a rate of reviews a matter of cost.
    #[default]
    Neither,
}

/// Where the value of the whole population may lie.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Interval {
    pub lower: f64,
    pub upper: f64,
    pub confidence: f64,
    /// `wilson`, `clopper_pearson` or `cluster_bootstrap`.
    pub method: String,
    /// Independent units it rests on: samples, or groups of samples.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub units: u64,
}

/// One number of an evaluation.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MetricValue {
    /// Stable: `acceptance.false_acceptance`, `areas.iou.scratch`.
    pub id: String,
    pub name: String,
    /// The number, or the code of the reason there is none.
    pub value: Metric,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub unit: Option<String>,
    pub better: Better,
    /// Of a share: how many of how many.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "[number, number]", optional))]
    pub counts: Option<(u64, u64)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub interval: Option<Interval>,
    /// What to keep in mind when reading it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub notes: Vec<String>,
}

type Compute<'a> = Box<dyn Fn(&[usize]) -> Metric + 'a>;

enum Kind<'a> {
    /// Events out of trials per sample.
    Share(Vec<(u64, u64)>, &'static str),
    /// Anything else, with what one evaluation costs.
    Of(Compute<'a>, f64),
}

/// A metric that can be computed for a selection of samples.
pub(crate) struct Measure<'a> {
    pub id: String,
    pub name: String,
    pub unit: Option<String>,
    pub better: Better,
    kind: Kind<'a>,
}

impl Measure<'_> {
    pub fn of(&self, samples: &[usize]) -> Metric {
        match &self.kind {
            Kind::Share(per, why) => sum(per, samples, why).metric,
            Kind::Of(compute, _) => compute(samples),
        }
    }

    pub fn work(&self) -> f64 {
        match &self.kind {
            Kind::Share(per, _) => per.len() as f64,
            Kind::Of(_, work) => *work,
        }
    }
}

fn sum(per: &[(u64, u64)], samples: &[usize], why: &str) -> Ratio {
    let (mut events, mut trials) = (0, 0);
    for s in samples {
        events += per[*s].0;
        trials += per[*s].1;
    }
    Ratio::new(events, trials, why)
}

/// Samples that belong together, as indices.
pub(crate) fn groups(evidence: &[&Evidence]) -> Vec<Vec<usize>> {
    let mut all: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, e) in evidence.iter().enumerate() {
        all.entry(&e.group).or_default().push(i);
    }
    all.into_values().collect()
}

pub(crate) fn resampling(options: &ConfidenceOptions, work: f64) -> Option<BootstrapOptions> {
    let possible = (MOST_WORK / work.max(1.0)).min(f64::from(options.resamples)) as u32;
    (possible >= FEWEST_RESAMPLES.min(options.resamples) && possible > 0).then_some(
        BootstrapOptions {
            resamples: possible,
            confidence: options.level,
            seed: options.seed,
        },
    )
}

/// The value of a measure over all samples with its interval.
pub(crate) fn value(
    m: &Measure<'_>,
    groups: &[Vec<usize>],
    options: &ConfidenceOptions,
) -> MetricValue {
    let all: Vec<usize> = groups.iter().flatten().copied().collect();
    let mut out = MetricValue {
        id: m.id.clone(),
        name: m.name.clone(),
        value: Metric::undefined(reason::NO_ITEMS),
        unit: m.unit.clone(),
        better: m.better,
        counts: None,
        interval: None,
        notes: Vec::new(),
    };
    let alone = groups.iter().all(|g| g.len() == 1);
    if let Kind::Share(per, why) = &m.kind {
        let total = sum(per, &all, why);
        out.value = total.metric;
        out.counts = Some((total.numerator, total.denominator));
        if total.denominator == 0 {
            return out;
        }
        let units = groups
            .iter()
            .filter(|g| g.iter().any(|s| per[*s].1 > 0))
            .count() as u64;
        let single = alone && per.iter().all(|(_, n)| *n <= 1);
        // What happened to every one of the units, or to none, leaves a
        // bootstrap nothing to draw from.
        let uniform = total.numerator == 0 || total.numerator == total.denominator;
        if single || uniform {
            let events = if total.numerator == 0 { 0 } else { units };
            let made = if single {
                wilson(total.numerator, total.denominator, options.level)
            } else {
                clopper_pearson(events, units, options.level)
            };
            if let Ok(i) = made {
                out.interval = Some(Interval {
                    lower: i.lower,
                    upper: i.upper,
                    confidence: options.level,
                    method: if single { "wilson" } else { "clopper_pearson" }.into(),
                    units,
                });
            }
        }
        if total.numerator == 0 && m.better == Better::Lower {
            if let Ok(most) = zero_event_upper_bound(units, options.level) {
                out.notes.push(format!(
                    "None in {units} independent cases does not mean never: with {:.0} % \
                     confidence the rate is below {:.2} %.",
                    options.level * 100.0,
                    most * 100.0
                ));
            }
        }
        if single {
            out.notes.extend(
                small_sample_warnings(total.numerator, total.denominator, &SampleLimits::default())
                    .into_iter()
                    .map(|w| w.message),
            );
        } else if units < SampleLimits::default().trials {
            out.notes.push(format!(
                "Only {units} independent groups: the interval is rough."
            ));
        }
        if out.interval.is_some() {
            return out;
        }
    } else {
        out.value = m.of(&all);
    }
    if out.value.value().is_none() || groups.len() < 2 || options.resamples == 0 {
        return out;
    }
    let Some(bootstrap) = resampling(options, m.work()) else {
        out.notes
            .push("No interval: resampling so many objects takes too long.".into());
        return out;
    };
    if let Ok(i) = cluster_bootstrap(groups, &bootstrap, |s| m.of(s)) {
        if let (Some(lower), Some(upper)) = (i.lower.value(), i.upper.value()) {
            out.interval = Some(Interval {
                lower,
                upper,
                confidence: options.level,
                method: "cluster_bootstrap".into(),
                units: i.units,
            });
        }
    }
    out
}

/// Defective or good, as far as the labels say.
pub(crate) fn defective(e: &Evidence) -> Option<bool> {
    match e.expected_acceptance? {
        Acceptance::Accept => Some(false),
        Acceptance::Reject | Acceptance::Rework => Some(true),
        Acceptance::Review | Acceptance::Undecided => None,
    }
}

fn held_back(a: Option<Acceptance>) -> bool {
    matches!(a, Some(Acceptance::Reject | Acceptance::Rework))
}

pub(crate) fn single_label(evidence: &[&Evidence]) -> bool {
    evidence
        .iter()
        .all(|e| e.expected.len() <= 1 && e.predicted.len() <= 1)
}

/// Whether the study says anything about labels at all.
pub(crate) fn has_labels(evidence: &[&Evidence]) -> bool {
    evidence.iter().any(|e| !e.predicted.is_empty())
        && evidence.iter().any(|e| !e.expected.is_empty())
}

/// Whether the study says what is to be done with a part. Saying nothing but
/// `unknown` of parts that are known to be good or bad is saying it, too.
pub(crate) fn has_acceptance(evidence: &[&Evidence]) -> bool {
    evidence.iter().any(|e| e.predicted_acceptance.is_some())
        || (has_labels(evidence) && evidence.iter().any(|e| e.expected_acceptance.is_some()))
}

pub(crate) fn scores_of(evidence: &[&Evidence], of: &[usize]) -> Vec<(f64, bool)> {
    of.iter()
        .filter_map(|i| Some((evidence[*i].score?, defective(evidence[*i])?)))
        .collect()
}

pub(crate) fn merged_pixels(evidence: &[&Evidence], of: &[usize]) -> Option<BinnedScores> {
    let mut all: Option<BinnedScores> = None;
    for p in of.iter().filter_map(|i| evidence[*i].pixels.as_ref()) {
        match &mut all {
            None => all = Some(p.clone()),
            Some(a) => {
                for (into, from) in [
                    (&mut a.positives, &p.positives),
                    (&mut a.negatives, &p.negatives),
                ] {
                    into.iter_mut().zip(from).for_each(|(a, b)| *a += b);
                }
            }
        }
    }
    all
}

struct Builder<'a> {
    evidence: &'a [&'a Evidence],
    all: Vec<Measure<'a>>,
}

impl<'a> Builder<'a> {
    fn push(
        &mut self,
        id: impl Into<String>,
        name: impl Into<String>,
        unit: Option<&str>,
        better: Better,
        kind: Kind<'a>,
    ) {
        self.all.push(Measure {
            id: id.into(),
            name: name.into(),
            unit: unit.map(str::to_owned),
            better,
            kind,
        });
    }

    /// A share: for every sample how many of how many; `None` when it does
    /// not count.
    fn share(
        &mut self,
        id: impl Into<String>,
        name: impl Into<String>,
        better: Better,
        why: &'static str,
        of: impl Fn(&Evidence) -> Option<(u64, u64)>,
    ) {
        let per = self
            .evidence
            .iter()
            .map(|e| of(e).unwrap_or_default())
            .collect();
        self.push(id, name, None, better, Kind::Share(per, why));
    }

    fn rate(
        &mut self,
        id: impl Into<String>,
        name: impl Into<String>,
        better: Better,
        why: &'static str,
        of: impl Fn(&Evidence) -> Option<bool>,
    ) {
        self.share(id, name, better, why, |e| of(e).map(|b| (u64::from(b), 1)));
    }

    fn of(
        &mut self,
        id: impl Into<String>,
        name: impl Into<String>,
        unit: Option<&str>,
        better: Better,
        work: f64,
        compute: impl Fn(&[usize]) -> Metric + 'a,
    ) {
        self.push(id, name, unit, better, Kind::Of(Box::new(compute), work));
    }

    /// Something of all values the selected samples have.
    fn values(
        &mut self,
        id: impl Into<String>,
        name: impl Into<String>,
        unit: Option<&str>,
        better: Better,
        of: impl Fn(&Evidence) -> Vec<f64>,
        compute: impl Fn(&[f64]) -> Metric + 'a,
    ) {
        let per: Vec<Vec<f64>> = self.evidence.iter().map(|e| of(e)).collect();
        let work = per.iter().map(Vec::len).sum::<usize>() as f64 * 4.0;
        self.of(id, name, unit, better, work, move |s| {
            let all: Vec<f64> = s.iter().flat_map(|i| per[*i].iter().copied()).collect();
            compute(&all)
        });
    }
}

fn mean(v: &[f64]) -> Metric {
    if v.is_empty() {
        Metric::undefined(reason::NO_ITEMS)
    } else {
        Metric::Value(v.iter().sum::<f64>() / v.len() as f64)
    }
}

fn at(p: f64) -> impl Fn(&[f64]) -> Metric {
    move |v| quantile(v, p).unwrap_or_else(|e| Metric::undefined(&e.to_string()))
}

/// Every metric the evidence allows.
pub(crate) fn measures<'a>(
    evidence: &'a [&'a Evidence],
    options: &'a EvaluationOptions,
) -> Vec<Measure<'a>> {
    use Better::{Higher, Lower, Neither};
    let n = evidence.len() as f64;
    let mut b = Builder {
        evidence,
        all: Vec::new(),
    };
    b.rate(
        "execution.invalid",
        "Runs without a valid result",
        Lower,
        reason::NO_ITEMS,
        |e| Some(e.state != RunState::Valid),
    );
    if has_labels(evidence) {
        if single_label(evidence) {
            labels(&mut b, options);
        } else {
            label_sets(&mut b);
        }
    }
    if has_acceptance(evidence) {
        if let Some(costs) = &options.costs {
            cost(&mut b, costs);
        }
        b.rate(
            "acceptance.agreement",
            "Parts treated as they should be",
            Higher,
            reason::NO_ITEMS,
            |e| Some(e.predicted_acceptance == Some(e.expected_acceptance?)),
        );
        b.rate(
            "acceptance.false_acceptance",
            "Defective parts accepted, of all defective, decided or not",
            Lower,
            reason::NO_POSITIVES,
            |e| defective(e)?.then_some(e.predicted_acceptance == Some(Acceptance::Accept)),
        );
        b.rate(
            "acceptance.defect_recall",
            "Defective parts rejected or reworked, of all defective",
            Higher,
            reason::NO_POSITIVES,
            |e| defective(e)?.then_some(held_back(e.predicted_acceptance)),
        );
        b.rate(
            "acceptance.false_rejection",
            "Good parts rejected or reworked, of all good, decided or not",
            Lower,
            reason::NO_NEGATIVES,
            |e| (!defective(e)?).then_some(held_back(e.predicted_acceptance)),
        );
        let decision = |e: &Evidence| {
            e.predicted_acceptance == Some(Acceptance::Accept) || held_back(e.predicted_acceptance)
        };
        b.rate(
            "acceptance.false_acceptance_decided",
            "Defective parts accepted, of the defective ones that were decided",
            Lower,
            reason::NO_DECISIONS,
            |e| {
                (defective(e)? && decision(e))
                    .then_some(e.predicted_acceptance == Some(Acceptance::Accept))
            },
        );
        b.rate(
            "acceptance.false_rejection_decided",
            "Good parts rejected or reworked, of the good ones that were decided",
            Lower,
            reason::NO_DECISIONS,
            |e| (!defective(e)? && decision(e)).then_some(held_back(e.predicted_acceptance)),
        );
        b.rate(
            "acceptance.review",
            "Parts sent to a person",
            Neither,
            reason::NO_ITEMS,
            |e| {
                e.expected_acceptance?;
                Some(e.predicted_acceptance == Some(Acceptance::Review))
            },
        );
        b.rate(
            "acceptance.undecided",
            "Parts without a decision (review, no answer, failed run)",
            Neither,
            reason::NO_ITEMS,
            |e| {
                e.expected_acceptance?;
                Some(
                    !held_back(e.predicted_acceptance)
                        && e.predicted_acceptance != Some(Acceptance::Accept),
                )
            },
        );
    }
    if evidence.iter().any(|e| e.score.is_some()) {
        let ranked = move |s: &[usize], f: fn(&RankedScores) -> Metric| {
            RankedScores::new(scores_of(evidence, s))
                .map_or_else(|e| Metric::undefined(&e.to_string()), |r| f(&r))
        };
        b.of(
            "score.auroc",
            "AUROC of the score, per image",
            None,
            Higher,
            n * 16.0,
            move |s| ranked(s, RankedScores::auroc),
        );
        b.of(
            "score.average_precision",
            "Average precision of the score, per image",
            None,
            Higher,
            n * 16.0,
            move |s| ranked(s, RankedScores::average_precision),
        );
        b.rate(
            "score.missing",
            "Samples without a score",
            Lower,
            reason::NO_ITEMS,
            |e| Some(e.score.is_none()),
        );
    }
    if evidence.iter().any(|e| e.objects.is_some()) {
        objects(&mut b, options);
    }
    if evidence.iter().any(|e| e.areas.is_some()) {
        areas(&mut b);
    }
    if let Some(p) = evidence.iter().find_map(|e| e.pixels.as_ref()) {
        let work = n * p.positives.len() as f64 * 2.0;
        b.of(
            "pixels.auroc",
            "AUROC of the pixel scores",
            None,
            Higher,
            work,
            move |s| {
                merged_pixels(evidence, s)
                    .map_or(Metric::undefined(reason::NO_ITEMS), |p| p.auroc().estimate)
            },
        );
        b.of(
            "pixels.average_precision",
            "Average precision of the pixel scores",
            None,
            Higher,
            work,
            move |s| {
                merged_pixels(evidence, s).map_or(Metric::undefined(reason::NO_ITEMS), |p| {
                    p.average_precision().estimate
                })
            },
        );
    }
    places(&mut b, options);
    texts(&mut b, options);
    measurements(&mut b);
    if evidence.iter().any(|e| e.duration_ms.is_some()) {
        let times = |e: &Evidence| e.duration_ms.into_iter().collect();
        b.values(
            "time.median",
            "Median time of a run",
            Some("ms"),
            Lower,
            times,
            at(0.5),
        );
        b.values(
            "time.p95",
            "95 % of the runs take at most",
            Some("ms"),
            Lower,
            times,
            at(0.95),
        );
        b.values(
            "time.mean",
            "Mean time of a run",
            Some("ms"),
            Lower,
            times,
            mean,
        );
    }
    if evidence.iter().any(|e| e.memory_bytes.is_some()) {
        let held = |e: &Evidence| {
            let bytes = e.memory_bytes.into_iter();
            bytes.map(|b| b as f64 / f64::from(1u32 << 20)).collect()
        };
        b.values(
            "memory.median",
            "Median memory of the values of a run",
            Some("MiB"),
            Lower,
            held,
            at(0.5),
        );
        b.values(
            "memory.max",
            "Most memory the values of a run held",
            Some("MiB"),
            Lower,
            held,
            at(1.0),
        );
    }
    b.all
}

/// The mean cost of a part. Where the share of defective parts is given, the
/// good and the defective ones are weighted by it.
fn cost<'a>(b: &mut Builder<'a>, costs: &'a OutcomeCosts) {
    // Whether it is defective, and what it cost.
    let per: Vec<Option<(bool, f64)>> = (b.evidence.iter())
        .map(|e| {
            let defective = defective(e)?;
            let cost = if e.state != RunState::Valid {
                costs.invalid
            } else {
                match e.predicted_acceptance {
                    Some(Acceptance::Accept) if defective => costs.false_acceptance,
                    Some(Acceptance::Accept) => 0.0,
                    other if held_back(other) && defective => 0.0,
                    other if held_back(other) => costs.false_rejection,
                    _ => costs.review,
                }
            };
            Some((defective, cost))
        })
        .collect();
    let work = per.len() as f64;
    b.of(
        "cost.mean",
        "Mean cost of a part",
        Some(&costs.unit),
        Better::Lower,
        work,
        move |s| {
            let of = |wanted: Option<bool>| {
                let chosen = s.iter().filter_map(|i| per[*i]);
                let chosen = chosen.filter(|(d, _)| wanted.is_none_or(|w| w == *d));
                let (n, sum) = chosen.fold((0u64, 0.0), |(n, sum), (_, c)| (n + 1, sum + c));
                (n > 0).then(|| sum / n as f64)
            };
            let Some(share) = costs.defective_share else {
                return of(None).map_or(Metric::undefined(reason::NO_ITEMS), Metric::Value);
            };
            // A kind of part that does not occur needs no sample.
            let part = |weight: f64, wanted, why| match (weight == 0.0, of(Some(wanted))) {
                (true, _) => Ok(0.0),
                (false, Some(mean)) => Ok(weight * mean),
                (false, None) => Err(why),
            };
            let bad = part(share, true, reason::NO_POSITIVES);
            let good = part(1.0 - share, false, reason::NO_NEGATIVES);
            match (bad, good) {
                (Ok(a), Ok(b)) => Metric::Value(a + b),
                (Err(why), _) | (_, Err(why)) => Metric::undefined(why),
            }
        },
    );
}

/// One label per sample. What was not answered is wrong, not left out.
fn labels(b: &mut Builder<'_>, options: &EvaluationOptions) {
    let decided = |e: &Evidence| {
        e.predicted
            .first()
            .is_some_and(|p| !options.abstentions.contains(p))
    };
    let right = |e: &Evidence| !e.expected.is_empty() && e.expected == e.predicted;
    b.rate(
        "labels.accuracy",
        "Right labels, of all labelled samples: not decided counts as not right",
        Better::Higher,
        reason::NO_ITEMS,
        |e| (!e.expected.is_empty()).then(|| right(e)),
    );
    b.rate(
        "labels.accuracy_decided",
        "Right labels, of those the inspection decided",
        Better::Higher,
        reason::NO_DECISIONS,
        |e| (!e.expected.is_empty() && decided(e)).then(|| right(e)),
    );
    let classes: BTreeSet<String> = b
        .evidence
        .iter()
        .flat_map(|e| e.expected.iter().chain(&e.predicted))
        .filter(|c| !options.abstentions.contains(*c))
        .cloned()
        .collect();
    let evidence = b.evidence;
    let n = evidence.len() as f64;
    let names = classes.clone();
    for (id, title, only_decided) in [
        (
            "labels.balanced_accuracy",
            "Mean over the classes of the share recognised, of all labelled samples: \
             not decided counts as not recognised",
            false,
        ),
        (
            "labels.balanced_accuracy_decided",
            "Mean over the classes of the share recognised, of those the inspection decided",
            true,
        ),
    ] {
        let count = names.len();
        // Per sample the number of its class, and whether it was recognised.
        let per: Vec<Option<(usize, bool)>> = evidence
            .iter()
            .map(|e| {
                let class = names.iter().position(|c| e.expected.contains(c))?;
                (!only_decided || decided(e)).then(|| (class, right(e)))
            })
            .collect();
        b.of(id, title, None, Better::Higher, n, move |s| {
            let mut counts = vec![(0u32, 0u32); count];
            for (class, right) in s.iter().filter_map(|i| per[*i]) {
                counts[class].0 += u32::from(right);
                counts[class].1 += 1;
            }
            let shares: Vec<f64> = counts
                .iter()
                .filter(|(_, of)| *of > 0)
                .map(|(hit, of)| f64::from(*hit) / f64::from(*of))
                .collect();
            mean(&shares)
        });
    }
    for class in classes {
        per_label(b, &class);
    }
}

fn per_label(b: &mut Builder<'_>, class: &str) {
    b.rate(
        format!("labels.recall.{class}"),
        format!("Recognised as `{class}`, of all that are"),
        Better::Higher,
        reason::NO_POSITIVES,
        |e| {
            e.expected
                .contains(class)
                .then(|| e.predicted.contains(class))
        },
    );
    b.rate(
        format!("labels.precision.{class}"),
        format!("Really `{class}`, of all called so"),
        Better::Higher,
        reason::NO_PREDICTIONS,
        |e| {
            (e.predicted.contains(class) && !e.expected.is_empty())
                .then(|| e.expected.contains(class))
        },
    );
    // Its numerator and denominator are sums over samples as well.
    b.share(
        format!("labels.f1.{class}"),
        format!("F1 of `{class}`"),
        Better::Higher,
        reason::CLASS_ABSENT,
        |e| {
            if e.expected.is_empty() {
                return None;
            }
            let (t, p) = (e.expected.contains(class), e.predicted.contains(class));
            Some((2 * u64::from(t && p), u64::from(t) + u64::from(p)))
        },
    );
}

/// Any number of labels per sample.
fn label_sets(b: &mut Builder<'_>) {
    let classes: BTreeSet<String> = b
        .evidence
        .iter()
        .flat_map(|e| e.expected.iter().chain(&e.predicted))
        .cloned()
        .collect();
    let count = classes.len() as u64;
    b.rate(
        "labels.exact_match",
        "All labels right, of all labelled samples",
        Better::Higher,
        reason::NO_ITEMS,
        |e| (!e.expected.is_empty()).then(|| e.expected == e.predicted),
    );
    b.share(
        "labels.hamming_loss",
        "Wrong or missing labels, of all possible ones",
        Better::Lower,
        reason::NO_ITEMS,
        |e| {
            let unlike = e.expected.symmetric_difference(&e.predicted).count() as u64;
            (!e.expected.is_empty()).then_some((unlike, count))
        },
    );
    b.share(
        "labels.micro_f1",
        "F1 over all labels together",
        Better::Higher,
        reason::CLASS_ABSENT,
        |e| {
            let both = e.expected.intersection(&e.predicted).count() as u64;
            (!e.expected.is_empty())
                .then_some((2 * both, (e.expected.len() + e.predicted.len()) as u64))
        },
    );
    for class in classes {
        per_label(b, &class);
    }
}

fn objects(b: &mut Builder<'_>, options: &EvaluationOptions) {
    let o = &options.objects;
    let how = format!(
        "overlap ≥ {}{}",
        o.minimum_overlap,
        if o.minimum_score > 0.0 {
            format!(", score ≥ {}", o.minimum_score)
        } else {
            String::new()
        }
    );
    let counts = |e: &Evidence, class: Option<&str>| -> BinaryCounts {
        let mut all = BinaryCounts::default();
        for (name, c) in e.objects.iter().flat_map(|o| &o.classes) {
            if class.is_none_or(|k| k == name) {
                all.true_positives += c.true_positives;
                all.false_positives += c.false_positives;
                all.false_negatives += c.false_negatives;
            }
        }
        all
    };
    let mut classes: Vec<Option<String>> = vec![None];
    let named: BTreeSet<String> = b
        .evidence
        .iter()
        .filter_map(|e| e.objects.as_ref())
        .flat_map(|o| o.classes.keys().cloned())
        .collect();
    if named.len() > 1 {
        classes.extend(named.into_iter().map(Some));
    }
    for class in classes {
        let (end, what) = match &class {
            Some(c) => (format!(".{c}"), format!("`{c}`")),
            None => (String::new(), "Objects".into()),
        };
        b.share(
            format!("objects.recall{end}"),
            format!("{what} found, of all there are ({how})"),
            Better::Higher,
            reason::NO_POSITIVES,
            |e| {
                let c = counts(e, class.as_deref());
                Some((c.true_positives, c.true_positives + c.false_negatives))
            },
        );
        b.share(
            format!("objects.precision{end}"),
            format!("{what} really there, of all found ({how})"),
            Better::Higher,
            reason::NO_PREDICTIONS,
            |e| {
                let c = counts(e, class.as_deref());
                Some((c.true_positives, c.true_positives + c.false_positives))
            },
        );
    }
    b.values(
        "objects.false_per_image",
        format!("Found but not there, per image ({how})"),
        None,
        Better::Lower,
        |e| vec![counts(e, None).false_positives as f64],
        mean,
    );
    let method = match o.method {
        ApMethod::Coco101Point => "101 recalls, COCO",
        ApMethod::VocAllPoints => "all points, VOC 2010",
        ApMethod::Voc2007ElevenPoint => "11 recalls, VOC 2007",
    };
    let evidence = b.evidence;
    let total: usize = evidence
        .iter()
        .filter_map(|e| e.objects.as_ref())
        .map(|o| 4 * o.objects.predictions.len() + 4 * o.objects.truths.len() + o.overlaps.len())
        .sum();
    let mut kinds = vec![(
        "objects.average_precision".to_owned(),
        match o.overlaps.as_slice() {
            [only] => format!("Mean average precision at overlap {only} ({method})"),
            [first, .., last] => {
                format!("Mean average precision over overlaps {first} to {last} ({method})")
            }
            [] => return,
        },
        o.detection(),
    )];
    if o.overlaps.len() > 1 && o.overlaps.contains(&0.5) {
        let mut half = o.detection();
        half.iou_thresholds = vec![0.5];
        kinds.push((
            "objects.average_precision_50".into(),
            format!("Mean average precision at overlap 0.5 ({method})"),
            half,
        ));
    }
    for (id, name, detection) in kinds {
        let work = (total + evidence.len()) as f64 * 4.0 * detection.iou_thresholds.len() as f64;
        b.of(id, name, None, Better::Higher, work, move |s| {
            let with: Vec<_> = s
                .iter()
                .filter_map(|i| evidence[*i].objects.as_ref())
                .collect();
            let images: Vec<ImageObjects> = with.iter().map(|o| o.objects.clone()).collect();
            evaluate_detection(&images, &detection, |i, p, t| with[i].overlap(p, t))
                .map_or_else(|e| Metric::undefined(&e.to_string()), |r| r.mean.metric)
        });
    }
}

fn areas(b: &mut Builder<'_>) {
    let classes: BTreeSet<String> = b
        .evidence
        .iter()
        .filter_map(|e| e.areas.as_ref())
        .flat_map(|a| a.classes.keys().cloned())
        .collect();
    let of = |e: &Evidence, class: &str| -> BinaryCounts {
        e.areas
            .as_ref()
            .and_then(|a| a.classes.get(class))
            .copied()
            .unwrap_or_default()
    };
    for class in &classes {
        type Part = fn(BinaryCounts) -> (u64, u64);
        let parts: [(&str, &str, &'static str, Part); 4] = [
            (
                "iou",
                "Intersection over union of",
                reason::CLASS_ABSENT,
                |c| {
                    (
                        c.true_positives,
                        c.true_positives + c.false_positives + c.false_negatives,
                    )
                },
            ),
            ("dice", "Dice coefficient of", reason::CLASS_ABSENT, |c| {
                (
                    2 * c.true_positives,
                    2 * c.true_positives + c.false_positives + c.false_negatives,
                )
            }),
            (
                "precision",
                "Pixels really of, of all found as",
                reason::NO_PREDICTIONS,
                |c| (c.true_positives, c.true_positives + c.false_positives),
            ),
            (
                "recall",
                "Pixels found, of all of",
                reason::NO_POSITIVES,
                |c| (c.true_positives, c.true_positives + c.false_negatives),
            ),
        ];
        for (id, name, why, part) in parts {
            b.share(
                format!("areas.{id}.{class}"),
                format!("{name} `{class}`"),
                Better::Higher,
                why,
                |e| Some(part(of(e, class))),
            );
        }
    }
    let evidence = b.evidence;
    if classes.len() > 1 {
        let names: Vec<String> = classes.iter().cloned().collect();
        let work = (evidence.len() * names.len()) as f64 * 4.0;
        b.of(
            "areas.mean_iou",
            "Mean intersection over union of the classes",
            None,
            Better::Higher,
            work,
            move |s| {
                let mut counts = vec![(0u64, 0u64); names.len()];
                for i in s {
                    for (sum, class) in counts.iter_mut().zip(&names) {
                        let c = of(evidence[*i], class);
                        sum.0 += c.true_positives;
                        sum.1 += c.true_positives + c.false_positives + c.false_negatives;
                    }
                }
                let all: Vec<f64> = counts
                    .iter()
                    .filter(|(_, of)| *of > 0)
                    .map(|(both, any)| *both as f64 / *any as f64)
                    .collect();
                mean(&all)
            },
        );
    }
    b.share(
        "areas.accuracy",
        "Pixels with the right class",
        Better::Higher,
        reason::NO_ITEMS,
        |e| e.areas.as_ref().map(|a| (a.right, a.counted)),
    );
    b.share(
        "areas.region_recall",
        "Real regions seen, of all",
        Better::Higher,
        reason::NO_POSITIVES,
        |e| {
            e.areas
                .as_ref()
                .map(|a| (u64::from(a.regions_seen), u64::from(a.regions)))
        },
    );
    b.values(
        "areas.false_regions_per_image",
        "Found regions that touch no real one, per image",
        None,
        Better::Lower,
        |e| e.areas.iter().map(|a| f64::from(a.false_regions)).collect(),
        mean,
    );
    for (id, name, pick) in [
        (
            "areas.false_area",
            "Pixels wrongly found, per image",
            (|c| c.false_positives) as fn(&BinaryCounts) -> u64,
        ),
        ("areas.missed_area", "Pixels missed, per image", |c| {
            c.false_negatives
        }),
    ] {
        b.values(
            id,
            name,
            Some("px²"),
            Better::Lower,
            |e| {
                e.areas
                    .iter()
                    .map(|a| a.classes.values().map(pick).sum::<u64>() as f64)
                    .collect()
            },
            mean,
        );
    }
}

/// Landmarks and poses.
fn places(b: &mut Builder<'_>, options: &EvaluationOptions) {
    use ov_metrics::keypoints::Visibility;
    let o = &options.landmarks;
    if b.evidence.iter().any(|e| !e.landmarks.is_empty()) {
        let counts = |v: Visibility| v != Visibility::Occluded || o.include_occluded;
        b.share(
            "landmarks.correct",
            format!(
                "Landmarks within {} {}",
                o.threshold,
                if o.relative {
                    "of the thing's size"
                } else {
                    "pixels"
                }
            ),
            Better::Higher,
            reason::NO_ITEMS,
            |e| {
                let of: Vec<_> = e
                    .landmarks
                    .iter()
                    .filter(|l| counts(l.visibility))
                    .collect();
                let near = of.iter().filter(|l| {
                    l.prediction.is_some_and(|p| {
                        (p[0] - l.truth[0]).hypot(p[1] - l.truth[1]) <= o.threshold * l.scale
                    })
                });
                Some((near.count() as u64, of.len() as u64))
            },
        );
        b.share(
            "landmarks.undetected",
            "Landmarks that were not found",
            Better::Lower,
            reason::NO_ITEMS,
            |e| {
                let of: Vec<_> = e
                    .landmarks
                    .iter()
                    .filter(|l| counts(l.visibility))
                    .collect();
                let none = of.iter().filter(|l| l.prediction.is_none()).count();
                Some((none as u64, of.len() as u64))
            },
        );
        b.values(
            "landmarks.mean_error",
            "Mean distance of found landmarks",
            Some("px"),
            Better::Lower,
            |e| {
                e.landmarks
                    .iter()
                    .filter(|l| counts(l.visibility))
                    .filter_map(|l| {
                        let p = l.prediction?;
                        Some((p[0] - l.truth[0]).hypot(p[1] - l.truth[1]))
                    })
                    .collect()
            },
            mean,
        );
    }
    if b.evidence.iter().any(|e| !e.poses.is_empty()) {
        let position = |e: &Evidence| e.poses.iter().map(|p| p.position).collect();
        let angle = |e: &Evidence| e.poses.iter().map(|p| p.angle).collect();
        for (id, name, p) in [
            ("poses.position_median", "Median position error", 0.5),
            (
                "poses.position_p95",
                "95 % of the positions are within",
                0.95,
            ),
        ] {
            b.values(id, name, Some("px"), Better::Lower, position, at(p));
        }
        for (id, name, p) in [
            ("poses.angle_median", "Median angle error", 0.5),
            ("poses.angle_p95", "95 % of the angles are within", 0.95),
        ] {
            b.values(id, name, Some("°"), Better::Lower, angle, at(p));
        }
    }
}

fn texts(b: &mut Builder<'_>, options: &EvaluationOptions) {
    if b.evidence.iter().all(|e| e.texts.is_empty()) {
        return;
    }
    let mut kinds = vec![("", "", None)];
    if let Some(n) = &options.text {
        kinds.push(("_normalised", " after normalising both", Some(n)));
    }
    for (end, what, normalise) in kinds {
        let pairs = |e: &Evidence| -> Vec<(String, String)> {
            let change = |t: &String| normalise.map_or_else(|| t.clone(), |n| n.apply(t));
            e.texts
                .iter()
                .map(|t| (change(&t.reference), change(&t.read)))
                .collect()
        };
        b.share(
            format!("text.exact{end}"),
            format!("Texts read without an error{what}"),
            Better::Higher,
            reason::NO_ITEMS,
            |e| {
                let all = pairs(e);
                let same = all.iter().filter(|(a, b)| a == b).count();
                Some((same as u64, all.len() as u64))
            },
        );
        b.share(
            format!("text.character_error_rate{end}"),
            format!("Wrong, missing and added characters, of those there are{what}"),
            Better::Lower,
            reason::EMPTY_REFERENCE,
            |e| {
                Some(pairs(e).iter().fold((0, 0), |(edits, length), (a, b)| {
                    (
                        edits + levenshtein(a, b) as u64,
                        length + a.chars().count() as u64,
                    )
                }))
            },
        );
    }
}

/// The measurements of one class and quantity, in one unit.
pub(crate) fn measured_kinds(evidence: &[&Evidence]) -> BTreeSet<(String, String, String)> {
    evidence
        .iter()
        .flat_map(|e| &e.measurements)
        .map(|m| (m.class.clone(), m.quantity.clone(), m.unit.clone()))
        .collect()
}

pub(crate) fn conformity_of(m: &crate::MeasurementEvidence) -> Option<ConformityCase> {
    let conforming = m.reference.and_then(|r| {
        (m.lower.is_some() || m.upper.is_some())
            .then(|| m.lower.is_none_or(|l| r >= l) && m.upper.is_none_or(|u| r <= u))
    });
    Some(ConformityCase {
        conforming,
        decision: m.decision?,
    })
}

fn measurements(b: &mut Builder<'_>) {
    for (class, quantity, unit) in measured_kinds(b.evidence) {
        let key = if class == quantity {
            class.clone()
        } else {
            format!("{class}.{quantity}")
        };
        let evidence = b.evidence;
        let of = {
            let (class, quantity, unit) = (class.clone(), quantity.clone(), unit.clone());
            move |e: &Evidence| -> Vec<crate::MeasurementEvidence> {
                e.measurements
                    .iter()
                    .filter(|m| m.class == class && m.quantity == quantity && m.unit == unit)
                    .cloned()
                    .collect()
            }
        };
        let name = |what: &str| format!("{what} of `{quantity}`");
        b.share(
            format!("measurement.{key}.missing"),
            name("References without a measurement"),
            Better::Lower,
            reason::NO_ITEMS,
            |e| {
                let all = of(e);
                let missing = all.iter().filter(|m| m.measured.is_none()).count();
                Some((missing as u64, all.len() as u64))
            },
        );
        let errors = |e: &Evidence| -> Vec<f64> {
            of(e)
                .iter()
                .filter_map(|m| Some(m.measured? - m.reference?))
                .collect()
        };
        let u = Some(unit.as_str());
        b.values(
            format!("measurement.{key}.bias"),
            name("Mean error (bias)"),
            u,
            Better::Neither,
            errors,
            mean,
        );
        b.values(
            format!("measurement.{key}.absolute_bias"),
            name("Size of the bias"),
            u,
            Better::Lower,
            errors,
            |v| mean(v).map(f64::abs),
        );
        b.values(
            format!("measurement.{key}.mean_absolute_error"),
            name("Mean absolute error"),
            u,
            Better::Lower,
            |e| errors(e).into_iter().map(f64::abs).collect(),
            mean,
        );
        b.values(
            format!("measurement.{key}.rms_error"),
            name("Root mean square error"),
            u,
            Better::Lower,
            |e| errors(e).into_iter().map(|v| v * v).collect(),
            |v| mean(v).map(f64::sqrt),
        );
        b.values(
            format!("measurement.{key}.standard_deviation"),
            name("Standard deviation of the error"),
            u,
            Better::Lower,
            errors,
            |v| {
                if v.len() < 2 {
                    return Metric::undefined(reason::TOO_FEW_VALUES);
                }
                let m = v.iter().sum::<f64>() / v.len() as f64;
                let s = v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (v.len() - 1) as f64;
                Metric::Value(s.sqrt())
            },
        );
        b.values(
            format!("measurement.{key}.largest_error"),
            name("Largest absolute error"),
            u,
            Better::Lower,
            |e| errors(e).into_iter().map(f64::abs).collect(),
            at(1.0),
        );
        if evidence
            .iter()
            .any(|e| of(e).iter().any(|m| m.uncertainty.is_some()))
        {
            b.values(
                format!("measurement.{key}.stated_uncertainty"),
                name("Mean standard uncertainty stated"),
                u,
                Better::Lower,
                |e| of(e).iter().filter_map(|m| m.uncertainty).collect(),
                mean,
            );
        }
        let cases = |e: &Evidence| -> Vec<ConformityCase> {
            of(e).iter().filter_map(conformity_of).collect()
        };
        if evidence.iter().all(|e| cases(e).is_empty()) {
            continue;
        }
        type Pick = fn(&ov_metrics::conformity::ConformityReport) -> &Ratio;
        for (id, what, better, why, pick) in [
            (
                "false_acceptance",
                "Nonconforming parts passed",
                Better::Lower,
                reason::NO_POSITIVES,
                (|r| &r.false_acceptance) as Pick,
            ),
            (
                "false_rejection",
                "Conforming parts failed",
                Better::Lower,
                reason::NO_NEGATIVES,
                |r| &r.false_rejection,
            ),
            (
                "indeterminate",
                "Decisions left open",
                Better::Neither,
                reason::NO_ITEMS,
                |r| &r.indeterminate,
            ),
        ] {
            b.share(
                format!("measurement.{key}.{id}"),
                name(what),
                better,
                why,
                |e| {
                    let report = conformity_report(&cases(e));
                    let r = pick(&report);
                    Some((r.numerator, r.denominator))
                },
            );
        }
    }
}
