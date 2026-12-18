//! What the trials of an optimization say together, and what they do not.

use std::collections::BTreeMap;

use ov_core::data::{Finding, FindingLevel};
use ov_data::{Dataset, Result, Watch, error};
use ov_eval::{CompareRequest, Difference, StudyComparison, compare_studies};
use ov_metrics::statistics::spearman;
use serde::{Deserialize, Serialize};

use crate::definition::Achieved;
use crate::optimization::{Optimization, Trial, TrialStatus};
use crate::pareto::front;
use crate::space::Setting;

/// Fewer independent samples say little about a rate.
const FEW: u64 = 50;

/// A trial nothing is better than in every respect.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    pub trial: u32,
    pub baseline: bool,
    pub settings: Setting,
    pub objectives: Vec<Achieved>,
}

/// The best trial by one objective alone.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Best {
    pub metric: String,
    pub trial: u32,
    pub value: f64,
    /// Other usable trials whose interval contains that value: these
    /// samples do not tell them apart from it.
    pub alike: Vec<u32>,
}

/// How an objective goes along with a parameter over the trials: the rank
/// correlation, from -1 to 1. It is no effect by itself: a search tries
/// more where it found something.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Association {
    pub parameter: String,
    pub metric: String,
    pub correlation: f64,
    pub trials: u32,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Analysis {
    /// How many trials there are of each status.
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub trials: BTreeMap<String, u32>,
    /// Those that meet every requirement and have a number for every
    /// objective.
    pub usable: u32,
    /// The trade-off: what nothing is better than everywhere.
    pub front: Vec<Candidate>,
    pub best: Vec<Best>,
    pub associations: Vec<Association>,
    /// Independent samples or groups each trial was judged by.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub independent: u64,
    /// What to keep in mind. None of it decides anything.
    pub findings: Vec<Finding>,
}

fn finding(code: &str, level: FindingLevel, message: String) -> Finding {
    Finding::new(code, level, message)
}

impl Optimization {
    /// The trade-off between the objectives and how sure it is.
    pub fn analyse(&self, dataset: &Dataset, watch: &Watch<'_>) -> Result<Analysis> {
        let trials = self.trials()?;
        let definition = self.definition();
        let mut counts = BTreeMap::new();
        for t in &trials {
            *counts.entry(t.status.name().to_owned()).or_insert(0) += 1;
        }
        let usable: Vec<&Trial> = trials.iter().filter(|t| t.usable()).collect();
        let losses: Vec<Vec<f64>> = usable.iter().filter_map(|t| t.losses()).collect();
        let candidates: Vec<Candidate> = (front(&losses).into_iter())
            .map(|i| Candidate {
                trial: usable[i].number,
                baseline: usable[i].baseline,
                settings: usable[i].settings.clone(),
                objectives: usable[i].objectives.clone(),
            })
            .collect();
        let best: Vec<Best> = (0..definition.objectives.len())
            .filter_map(|k| {
                let of = |t: &&&Trial| t.objectives.get(k).and_then(|o| o.loss);
                let most = usable.iter().min_by(|a, b| {
                    let (a, b) = (of(a), of(b));
                    a.unwrap_or(f64::INFINITY)
                        .total_cmp(&b.unwrap_or(f64::INFINITY))
                })?;
                let value = most.objectives.get(k)?.value?;
                let alike = usable.iter().filter(|t| {
                    t.number != most.number
                        && t.objectives
                            .get(k)
                            .and_then(|o| o.interval.as_ref())
                            .is_some_and(|i| (i.lower..=i.upper).contains(&value))
                });
                Some(Best {
                    metric: definition.objectives[k].metric.clone(),
                    trial: most.number,
                    value,
                    alike: alike.map(|t| t.number).collect(),
                })
            })
            .collect();
        let independent = match trials.iter().find(|t| t.status == TrialStatus::Completed) {
            Some(t) => {
                let summary = self.study(t.number)?.summary()?;
                summary.levels.first().map_or(0, |l| l.independent)
            }
            None => 0,
        };
        let mut out = Analysis {
            trials: counts,
            usable: usable.len() as u32,
            associations: self.associations(dataset, &trials)?,
            independent,
            findings: Vec::new(),
            best,
            front: candidates,
        };
        out.findings = self.findings(dataset, &trials, &out, watch)?;
        Ok(out)
    }

    fn associations(&self, dataset: &Dataset, trials: &[Trial]) -> Result<Vec<Association>> {
        let space = self.space(dataset)?;
        let mut out = Vec::new();
        for (i, axis) in space.axes().iter().enumerate() {
            // A choice has no order.
            if matches!(axis.kind, ov_core::search::AxisKind::Unordered { values } if values > 2) {
                continue;
            }
            for (k, objective) in self.definition().objectives.iter().enumerate() {
                let (mut x, mut y) = (Vec::new(), Vec::new());
                for t in trials.iter().filter(|t| t.status == TrialStatus::Completed) {
                    let matters = !space.idle(&t.settings).get(i).copied().unwrap_or(true);
                    let value = t.objectives.get(k).and_then(|o| o.value);
                    if let (true, Some(at), Some(value)) = (matters, t.point.get(i), value) {
                        x.push(axis.unit(*at));
                        y.push(value);
                    }
                }
                if x.len() < 8 {
                    continue;
                }
                if let Some(r) = spearman(&x, &y).ok().and_then(|m| m.value()) {
                    out.push(Association {
                        parameter: axis.id.clone(),
                        metric: objective.metric.clone(),
                        correlation: r,
                        trials: x.len() as u32,
                    });
                }
            }
        }
        Ok(out)
    }

    fn findings(
        &self,
        dataset: &Dataset,
        trials: &[Trial],
        found: &Analysis,
        watch: &Watch<'_>,
    ) -> Result<Vec<Finding>> {
        use FindingLevel::{Info, Warning};
        let mut out = Vec::new();
        let completed = found.trials.get("completed").copied().unwrap_or(0);
        if completed == 0 {
            return Ok(out);
        }
        if found.usable == 0 {
            out.push(finding(
                "no-usable-trial",
                Warning,
                "No trial meets every requirement: there is no candidate. The trials say by how \
                 much each one misses them."
                    .into(),
            ));
        }
        if completed > 1 {
            out.push(finding(
                "chosen-by-the-same-samples",
                Info,
                format!(
                    "All {completed} trials were evaluated on the same {} independent samples. \
                     Selection favours chance, so the results of the best trial are \
                     optimistic. Confirm it on other samples.",
                    found.independent
                ),
            ));
        }
        if found.independent < FEW {
            out.push(finding(
                "few-samples",
                Warning,
                format!(
                    "Only {} independent samples: a single part changes a rate by {:.1} \
                     percentage points.",
                    found.independent,
                    100.0 / (found.independent.max(1)) as f64
                ),
            ));
        }
        for b in found.best.iter().filter(|b| !b.alike.is_empty()) {
            out.push(finding(
                "not-told-apart",
                Info,
                format!(
                    "Trial {1} has the best `{0}`, but its value lies within the intervals of \
                     {2} other usable trials: the difference is not significant on these \
                     samples.",
                    b.metric,
                    b.trial,
                    b.alike.len()
                ),
            ));
        }
        let lost: u32 = (["failed", "timed out", "rejected"].iter())
            .filter_map(|s| found.trials.get(*s))
            .sum();
        if lost > 0 {
            out.push(finding(
                "trials-without-result",
                Info,
                format!("{lost} trials gave no result. They are kept with their reason."),
            ));
        }
        let space = self.space(dataset)?;
        for (i, axis) in space.axes().iter().enumerate() {
            if matches!(axis.kind, ov_core::search::AxisKind::Unordered { .. }) {
                continue;
            }
            let at: Vec<f64> = (trials.iter())
                .filter(|t| !t.baseline && found.front.iter().any(|c| c.trial == t.number))
                .filter_map(|t| t.point.get(i).map(|p| axis.unit(*p)))
                .collect();
            for (end, name) in [(0.0, "lowest"), (1.0, "highest")] {
                if !at.is_empty() && at.iter().all(|x| (x - end).abs() < 0.02) {
                    out.push(finding(
                        "at-the-end-of-a-range",
                        Info,
                        format!(
                            "Every candidate has the {name} value of `{}`: a better one may lie \
                             beyond the range.",
                            axis.id
                        ),
                    ));
                }
            }
        }
        // Whether it is better than what is there, sample by sample.
        let baseline = trials
            .iter()
            .find(|t| t.baseline && t.status == TrialStatus::Completed);
        if let (Some(base), Some(b)) = (baseline, found.best.first()) {
            if b.trial != base.number {
                let pair = self.compare(dataset, base.number, b.trial, 0, watch)?;
                let metric = pair.metrics.iter().find(|m| m.id == b.metric);
                let shown = metric.is_some_and(|m| m.verdict == Difference::Better);
                out.push(if shown {
                    finding(
                        "better-than-before",
                        Info,
                        format!(
                            "Trial {1} improves `{0}` over the baseline; the interval of the \
                             paired difference excludes zero. It was selected on these \
                             samples, so the real improvement is likely smaller.",
                            b.metric, b.trial
                        ),
                    )
                } else {
                    finding(
                        "not-shown-to-be-better",
                        Warning,
                        format!(
                            "By `{}` trial {} is not shown to be better than the settings there \
                             are: these samples do not tell the two apart.",
                            b.metric, b.trial
                        ),
                    )
                });
            }
        }
        Ok(out)
    }

    /// Two trials sample by sample, as any two studies are compared.
    pub fn compare(
        &self,
        dataset: &Dataset,
        first: u32,
        second: u32,
        level: u32,
        watch: &Watch<'_>,
    ) -> Result<StudyComparison> {
        if first == second {
            return error("invalid-option", "two different trials are compared");
        }
        let (a, b) = (self.study(first)?, self.study(second)?);
        let request = CompareRequest {
            first: a.record().id.clone(),
            second: b.record().id.clone(),
            first_level: level,
            second_level: level,
        };
        compare_studies(dataset, (&a, &b), &request, watch)
    }
}
