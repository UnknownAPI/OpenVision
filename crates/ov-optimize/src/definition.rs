//! What somebody wants an optimization to look for.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::data::Parameters;
use ov_core::{InterfaceId, Literal, NodeId, PortId, SubgraphId, VariableId};
use ov_data::{Result, error};
use ov_eval::{Gate, MetricValue, StudyDefinition, StudySummary};
use serde::{Deserialize, Serialize};

/// The most trials one optimization may have.
pub const MOST_TRIALS: u32 = 10_000;

/// Which setting of the workflow a parameter is.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case", deny_unknown_fields)]
pub enum Place {
    /// An input of the workflow.
    Input { input: InterfaceId },
    /// A constant or configuration variable.
    Variable { variable: VariableId },
    /// A constant of a node, in the workflow itself or in a function.
    Constant {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        function: Option<SubgraphId>,
        node: NodeId,
        input: PortId,
    },
}

impl std::fmt::Display for Place {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Input { input } => write!(f, "input:{input}"),
            Self::Variable { variable } => write!(f, "variable:{variable}"),
            Self::Constant {
                function: Some(function),
                node,
                input,
            } => write!(f, "constant:{function}/{node}.{input}"),
            Self::Constant { node, input, .. } => write!(f, "constant:{node}.{input}"),
        }
    }
}

/// The values a parameter may have.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "are", rename_all = "snake_case", deny_unknown_fields)]
pub enum Values {
    /// Numbers between two ends.
    Number {
        minimum: f64,
        maximum: f64,
        /// Only every so much from the minimum on; any number without it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        step: Option<f64>,
        /// Equal ratios are equally far apart: for what spans orders of
        /// magnitude.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        logarithmic: bool,
        /// The unit, when the setting is a quantity: `mm`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        unit: Option<String>,
    },
    /// Whole numbers between two ends. A minimum of 3 with a step of 2 gives
    /// odd ones.
    Integer {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        minimum: i64,
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        maximum: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(type = "number", optional))]
        step: Option<i64>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        logarithmic: bool,
    },
    Flag,
    /// One of these: modes, models, calibrations.
    Choice {
        values: Vec<Literal>,
    },
    /// Always what an expression over the parameters before it gives:
    /// `inner + 4`. It is no axis of the search.
    Computed {
        expression: String,
    },
}

/// One thing that is varied.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchParameter {
    /// How rules and results call it: letters, digits and `_`.
    pub id: String,
    pub at: Place,
    /// The field, when the setting is a structure and only a part of it is
    /// varied: `lower`, `centre.x`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub field: Option<String>,
    pub values: Values,
    /// When it matters at all, as an expression over the parameters before
    /// it: `method == "adaptive"`. Otherwise it keeps what the workflow has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub when: Option<String>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Aim {
    /// As the metric itself says; refused for one that does not.
    #[default]
    Better,
    Lowest,
    Highest,
    /// As near to a number as possible: a bias to 0.
    Near(f64),
}

/// Which condition of a robustness study counts, or how all of them do.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case", deny_unknown_fields)]
pub enum Over {
    /// The images as they are: the first condition.
    #[default]
    First,
    Level {
        name: String,
    },
    /// The condition with the worst number.
    Worst,
    /// The mean of all conditions. A weight left out is 1; the weights say
    /// how often a condition is expected and are part of the result.
    Mean {
        #[serde(default)]
        weights: BTreeMap<String, f64>,
    },
    /// The difference of the best and the worst condition.
    Spread,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Objective {
    /// The id of a metric of the evaluation: `acceptance.false_acceptance`,
    /// `time.median`, `cost.mean`, or one an extension contributes.
    pub metric: String,
    #[serde(default)]
    pub aim: Aim,
    #[serde(default)]
    pub over: Over,
}

/// A limit a candidate must keep.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Requirement {
    pub gate: Gate,
    /// Under every condition, not only that of the gate.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub everywhere: bool,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Search {
    /// `openvision.search.bayesian`, or what an extension contributes.
    pub strategy: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts",
        ts(as = "Option<BTreeMap<String, ov_core::data::FieldValue>>", optional)
    )]
    pub parameters: Parameters,
    #[serde(default = "one")]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub seed: u64,
}

fn one() -> u64 {
    1
}

impl Default for Search {
    fn default() -> Self {
        Self {
            strategy: "openvision.search.bayesian".into(),
            parameters: Parameters::new(),
            seed: 1,
        }
    }
}

/// Where the search ends.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TrialBudget {
    /// The one with the settings there are is among them.
    pub trials: u32,
    /// All in all. A trial that has begun is completed.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub seconds: Option<f64>,
    /// Of one trial, which is then kept as timed out. A node that is running
    /// is not interrupted.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub trial_seconds: Option<f64>,
    /// How many trials run at the same time. Only 1 when time is measured.
    pub concurrent: u32,
    /// The search ends when this many trials in a row gave no better result.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub patience: Option<u32>,
    /// How much memory results that can be used again may take, in MiB:
    /// what does not depend on a parameter is then computed once. 0 for
    /// none; none either when time is measured.
    pub cache_mb: u32,
}

impl Default for TrialBudget {
    fn default() -> Self {
        Self {
            trials: 50,
            seconds: None,
            trial_seconds: None,
            concurrent: 1,
            patience: None,
            cache_mb: 1024,
        }
    }
}

/// An optimization, complete: what is written down never changes.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub description: String,
    /// What every trial is: a workflow on samples to develop with, what is
    /// read of it and how it is judged. Its criteria (`gates`) are
    /// requirements too.
    pub evaluation: StudyDefinition,
    pub parameters: Vec<SearchParameter>,
    /// What has to hold between parameters, as expressions: `inner < outer`,
    /// `size % 2 == 1`. A combination that breaks one is never run.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub rules: Vec<String>,
    pub objectives: Vec<Objective>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Requirement>>", optional))]
    pub requirements: Vec<Requirement>,
    /// The share of runs without a valid result a candidate may have. Parts
    /// that are never judged are never judged wrongly: without this limit a
    /// search is drawn to settings that fail.
    #[serde(default)]
    pub invalid_share: f64,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<Search>", optional))]
    pub search: Search,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<TrialBudget>", optional))]
    pub budget: TrialBudget,
}

/// The metric ids that are about how long something takes.
fn timed(metric: &str) -> bool {
    metric.starts_with("time.")
}

impl Definition {
    fn metrics(&self) -> impl Iterator<Item = &str> {
        let gates = self.requirements.iter().map(|r| &r.gate);
        let gates = gates.chain(&self.evaluation.gates);
        (self.objectives.iter().map(|o| o.metric.as_str())).chain(gates.map(|g| g.metric.as_str()))
    }

    /// Whether how long a run takes matters: trials then run alone and
    /// compute everything themselves.
    pub fn measures_time(&self) -> bool {
        self.metrics().any(timed)
    }

    pub(crate) fn measures_memory(&self) -> bool {
        self.metrics().any(|m| m.starts_with("memory."))
    }

    pub(crate) fn check(&self) -> Result<()> {
        let wrong = |why: String| error("invalid-search", why);
        if self.name.trim().is_empty() {
            return wrong("the optimization needs a name".into());
        }
        if self.objectives.is_empty() {
            return wrong("say what is to become better: at least one objective".into());
        }
        if self.parameters.is_empty() {
            return wrong("say what may be varied: at least one parameter".into());
        }
        let mut seen = BTreeSet::new();
        for o in &self.objectives {
            if !seen.insert(format!("{} {:?}", o.metric, o.over)) {
                return wrong(format!("`{}` is an objective twice", o.metric));
            }
            if matches!(o.aim, Aim::Near(v) if !v.is_finite()) {
                return wrong(format!("`{}` aims at no finite number", o.metric));
            }
            let levels = self.evaluation.all_levels();
            let known = |name: &String| levels.iter().any(|l| &l.name == name);
            let unknown = match &o.over {
                Over::Level { name } if !known(name) => Some(name),
                Over::Mean { weights } => {
                    if weights.values().any(|w| !w.is_finite() || *w < 0.0) {
                        return wrong("a weight is a finite number from 0 on".into());
                    }
                    weights.keys().find(|n| !known(n))
                }
                _ => None,
            };
            if let Some(name) = unknown {
                return wrong(format!(
                    "`{}` names the condition `{name}`, which the evaluation does not have",
                    o.metric
                ));
            }
        }
        for r in &self.requirements {
            r.gate.check()?;
            if r.everywhere && r.gate.level.is_some() {
                return wrong(format!(
                    "the limit on `{}` is either for one condition or for every one",
                    r.gate.metric
                ));
            }
        }
        if !(0.0..=1.0).contains(&self.invalid_share) {
            return wrong("the share of runs without a result is between 0 and 1".into());
        }
        let b = &self.budget;
        if !(1..=MOST_TRIALS).contains(&b.trials) {
            return wrong(format!("an optimization has 1 to {MOST_TRIALS} trials"));
        }
        for (what, seconds) in [("the time", b.seconds), ("of one trial", b.trial_seconds)] {
            if seconds.is_some_and(|s| !(s.is_finite() && s > 0.0)) {
                return wrong(format!("the limit {what} is above 0 seconds"));
            }
        }
        if !(1..=64).contains(&b.concurrent) {
            return wrong("1 to 64 trials can run at the same time".into());
        }
        if b.concurrent > 1 && self.measures_time() {
            return wrong(
                "trials that run at the same time slow each other down: with a metric of time \
                 only one runs at once"
                    .into(),
            );
        }
        if b.patience == Some(0) {
            return wrong("a patience of 0 trials ends the search before it begins".into());
        }
        Ok(())
    }

    /// Every limit as a gate of the trials' evaluation.
    pub(crate) fn gates(&self) -> Vec<Gate> {
        let levels = self.evaluation.all_levels();
        let each = |gate: &Gate| {
            let named = levels.iter().map(|l| Gate {
                level: Some(l.name.clone()),
                ..gate.clone()
            });
            named.collect::<Vec<_>>()
        };
        let invalid = Gate {
            metric: "execution.invalid".into(),
            maximum: Some(self.invalid_share),
            ..Gate::default()
        };
        let mut out = each(&invalid);
        for r in &self.requirements {
            if r.everywhere {
                out.extend(each(&r.gate));
            } else {
                out.push(r.gate.clone());
            }
        }
        out.extend(self.evaluation.gates.iter().cloned());
        out
    }
}

/// What an objective came to in one trial.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "optimization/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Achieved {
    pub metric: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub value: Option<f64>,
    /// What the search compares: the lower the better.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub loss: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub unit: Option<String>,
    /// Where the value of the whole population may lie, when one condition
    /// counts and the metric has an interval.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub interval: Option<ov_eval::Interval>,
    /// Why there is no number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub undefined: Option<String>,
    /// Every condition with its number, when there are several: a mean may
    /// hide a bad one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(
        feature = "ts",
        ts(as = "Option<Vec<(String, Option<f64>)>>", optional)
    )]
    pub conditions: Vec<(String, Option<f64>)>,
}

impl Objective {
    /// Whether nobody has said what is better: neither the metric nor the aim.
    pub(crate) fn without_aim(&self, summary: &StudySummary) -> bool {
        matches!(self.aim, Aim::Better)
            && (summary.levels.iter())
                .flat_map(|l| &l.metrics)
                .any(|m| m.id == self.metric && m.better == ov_eval::Better::Neither)
    }

    /// Reads it from what an evaluation found.
    pub fn achieved(&self, summary: &StudySummary) -> Achieved {
        let mut out = Achieved {
            metric: self.metric.clone(),
            ..Achieved::default()
        };
        let undefined = |mut out: Achieved, why: String| {
            out.undefined = Some(why);
            out
        };
        let found: Vec<(&str, Option<&MetricValue>)> = (summary.levels.iter())
            .map(|l| {
                let metric = l.metrics.iter().find(|m| m.id == self.metric);
                (l.name.as_str(), metric)
            })
            .collect();
        let Some(about) = found.iter().find_map(|(_, m)| *m) else {
            return undefined(
                out,
                format!("the evaluation has no metric `{}`", self.metric),
            );
        };
        out.unit.clone_from(&about.unit);
        let number = |m: Option<&MetricValue>| m.and_then(|m| m.value.value());
        if found.len() > 1 {
            out.conditions = (found.iter())
                .map(|(name, m)| ((*name).to_owned(), number(*m)))
                .collect();
        }
        let loss = |value: f64| match self.aim {
            Aim::Better => match about.better {
                ov_eval::Better::Higher => Some(-value),
                ov_eval::Better::Lower => Some(value),
                ov_eval::Better::Neither => None,
            },
            Aim::Lowest => Some(value),
            Aim::Highest => Some(-value),
            Aim::Near(wanted) => Some((value - wanted).abs()),
        };
        if loss(0.0).is_none() {
            return undefined(
                out,
                format!("`{}` is not better high or low: say the aim", self.metric),
            );
        }
        let chosen: Vec<(&str, Option<&MetricValue>)> = match &self.over {
            Over::First => found.into_iter().take(1).collect(),
            Over::Level { name } => found.into_iter().filter(|(n, _)| n == name).collect(),
            Over::Mean { weights } => {
                let counts = |n: &str| weights.get(n).is_none_or(|w| *w > 0.0);
                found.into_iter().filter(|(n, _)| counts(n)).collect()
            }
            Over::Worst | Over::Spread => found,
        };
        let mut numbers = Vec::new();
        for (name, metric) in &chosen {
            match number(*metric) {
                Some(v) => numbers.push((*name, v)),
                // One that is missing may be the worst one.
                None => {
                    let why = metric.and_then(|m| m.value.reason()).unwrap_or("missing");
                    return undefined(out, format!("not defined under `{name}`: {why}"));
                }
            }
        }
        let by_loss = |(_, a): &&(&str, f64), (_, b): &&(&str, f64)| {
            let (a, b) = (
                loss(*a).unwrap_or(f64::INFINITY),
                loss(*b).unwrap_or(f64::INFINITY),
            );
            a.total_cmp(&b)
        };
        let worst = numbers.iter().max_by(by_loss).map(|(_, v)| *v);
        let value = match &self.over {
            Over::First | Over::Level { .. } | Over::Worst => worst,
            Over::Spread => {
                let best = numbers.iter().min_by(by_loss).map(|(_, v)| *v);
                worst.zip(best).map(|(w, b)| (w - b).abs())
            }
            Over::Mean { weights } => {
                let weight = |n: &str| weights.get(n).copied().unwrap_or(1.0);
                let sum: f64 = numbers.iter().map(|(n, _)| weight(n)).sum();
                let all: f64 = numbers.iter().map(|(n, v)| weight(n) * v).sum();
                (sum > 0.0).then(|| all / sum)
            }
        };
        let Some(value) = value.filter(|v| v.is_finite()) else {
            return undefined(out, "no condition has any weight".into());
        };
        out.value = Some(value);
        if matches!(self.over, Over::First | Over::Level { .. } | Over::Worst) {
            let of = chosen.iter().filter_map(|(_, m)| *m);
            let mut of = of.filter(|m| m.value.value() == Some(value));
            out.interval = of.next().and_then(|m| m.interval.clone());
        }
        out.loss = match self.over {
            // A difference of conditions is best when there is none.
            Over::Spread => Some(value),
            _ => loss(value),
        };
        out
    }
}

/// How far an evaluation is from meeting its gates, in units of the limits;
/// 0 when every one is met.
pub(crate) fn violation(summary: &StudySummary) -> f64 {
    let of = |r: &ov_eval::GateResult| {
        if r.verdict == ov_eval::Verdict::Pass {
            return 0.0;
        }
        // It is not met, however near it is.
        const MISSED: f64 = 1e-6;
        let Some(found) = &r.found else {
            return 1.0;
        };
        let ends = match (&found.interval, r.gate.basis) {
            (Some(i), ov_eval::GateBasis::Interval) => Some((i.lower, i.upper)),
            _ => found.value.value().map(|v| (v, v)),
        };
        let Some((lower, upper)) = ends else {
            return 1.0;
        };
        let beyond = |by: f64, limit: f64| by.max(0.0) / limit.abs().max(1.0);
        let low = r.gate.minimum.map_or(0.0, |m| beyond(m - lower, m));
        let high = r.gate.maximum.map_or(0.0, |m| beyond(upper - m, m));
        low + high + MISSED
    };
    summary.gates.iter().map(of).sum()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use ov_eval::{Better, LevelSummary};
    use ov_metrics::Metric;

    fn summary(values: &[(&str, Option<f64>)], better: Better) -> StudySummary {
        let level = |(name, value): &(&str, Option<f64>)| LevelSummary {
            name: (*name).into(),
            metrics: vec![MetricValue {
                id: "m".into(),
                name: "M".into(),
                value: value.map_or(Metric::undefined("no-positives"), Metric::Value),
                unit: None,
                better,
                counts: None,
                interval: None,
                notes: Vec::new(),
            }],
            ..LevelSummary::default()
        };
        StudySummary {
            levels: values.iter().map(level).collect(),
            gates: Vec::new(),
        }
    }

    fn over(over: Over, aim: Aim, s: &StudySummary) -> (Option<f64>, Option<f64>) {
        let objective = Objective {
            metric: "m".into(),
            aim,
            over,
        };
        let a = objective.achieved(s);
        (a.value, a.loss)
    }

    #[test]
    fn conditions_are_combined_as_said() {
        let s = summary(
            &[
                ("unchanged", Some(0.9)),
                ("dark", Some(0.5)),
                ("bright", Some(0.7)),
            ],
            Better::Higher,
        );
        let better = Aim::Better;
        assert_eq!(over(Over::First, better, &s), (Some(0.9), Some(-0.9)));
        assert_eq!(over(Over::Worst, better, &s), (Some(0.5), Some(-0.5)));
        // Where less is better the worst is the highest.
        assert_eq!(over(Over::Worst, Aim::Lowest, &s), (Some(0.9), Some(0.9)));
        let bright = Over::Level {
            name: "bright".into(),
        };
        assert_eq!(over(bright, better, &s).0, Some(0.7));
        let mean = over(
            Over::Mean {
                weights: BTreeMap::new(),
            },
            better,
            &s,
        )
        .0
        .unwrap();
        assert!((mean - 0.7).abs() < 1e-12);
        let weights = BTreeMap::from([("dark".to_owned(), 0.0), ("bright".to_owned(), 3.0)]);
        // (0.9 + 3·0.7) / 4
        let mean = over(Over::Mean { weights }, better, &s).0.unwrap();
        assert!((mean - 0.75).abs() < 1e-12);
        let (spread, loss) = over(Over::Spread, better, &s);
        assert!((spread.unwrap() - 0.4).abs() < 1e-12 && loss == spread);
        let (value, loss) = over(Over::First, Aim::Near(1.0), &s);
        assert!(value == Some(0.9) && (loss.unwrap() - 0.1).abs() < 1e-12);
    }

    #[test]
    fn what_is_not_defined_is_not_hidden() {
        let s = summary(&[("unchanged", Some(0.9)), ("dark", None)], Better::Higher);
        assert_eq!(over(Over::Worst, Aim::Better, &s), (None, None));
        let mean = Over::Mean {
            weights: BTreeMap::new(),
        };
        assert_eq!(over(mean, Aim::Better, &s), (None, None));
        assert_eq!(over(Over::First, Aim::Better, &s).0, Some(0.9));
        // A metric without a better side needs an aim.
        let s = summary(&[("unchanged", Some(0.9))], Better::Neither);
        assert_eq!(over(Over::First, Aim::Better, &s), (None, None));
        assert_eq!(over(Over::First, Aim::Lowest, &s).1, Some(0.9));
    }
}
