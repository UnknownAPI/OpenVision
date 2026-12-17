//! Two studies side by side: only on the samples both have, with the same
//! rules for both, and as pairs, because both saw the same parts.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::data::{DataError, Sample, SampleId};
use ov_data::{Dataset, Result, Watch, error, parallel};
use ov_metrics::statistics::{McNemarTest, cluster_bootstrap, mcnemar_exact};
use ov_metrics::{Metric, reason};
use serde::{Deserialize, Serialize};

use crate::evidence::{Evidence, RunState};
use crate::measure::{self, Better, Interval, Measure};
use crate::study::{Study, StudyRecord, group_of};

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompareRequest {
    /// The study that is there.
    pub first: String,
    /// The one it is compared with.
    pub second: String,
    /// Which condition of each, from 0.
    #[serde(default)]
    pub first_level: u32,
    #[serde(default)]
    pub second_level: u32,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Difference {
    /// The second study is better, and the interval of the difference does
    /// not contain zero.
    Better,
    Worse,
    /// The numbers differ clearly; whether that is good depends.
    Different,
    /// The interval contains zero, or there is none: these samples do not
    /// tell the two apart.
    NotShown,
    /// One of the two is not defined.
    Undefined,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MetricComparison {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub unit: Option<String>,
    pub better: Better,
    pub first: Metric,
    pub second: Metric,
    /// Second less first.
    pub difference: Metric,
    /// Of the difference, from resampling the same parts for both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub interval: Option<Interval>,
    pub verdict: Difference,
}

/// Samples by which of the studies was right.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PairedOutcomes {
    /// What is right: the label, or how the part is treated.
    pub of: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub both_right: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub both_wrong: u64,
    /// Right in the first study only.
    pub lost: Vec<SampleId>,
    /// Right in the second study only.
    pub gained: Vec<SampleId>,
    /// Whether as many were lost as gained. It supposes independent
    /// samples; left out when groups have several.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub test: Option<McNemarTest>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StudyComparison {
    pub first: String,
    pub second: String,
    pub first_name: String,
    pub second_name: String,
    /// What is not the same: the workflow, a model, a setting …
    pub differs: Vec<String>,
    /// What keeps the numbers from being simply compared.
    pub warnings: Vec<String>,
    /// Samples in both with the same images and ground truth: the only
    /// ones the numbers are of.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub common: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub only_first: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub only_second: u64,
    /// In both, with other images or other ground truth.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub changed: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub independent: u64,
    pub metrics: Vec<MetricComparison>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub outcomes: Option<PairedOutcomes>,
}

fn differences(a: &StudyRecord, b: &StudyRecord) -> Vec<String> {
    let mut out = Vec::new();
    let links = |r: &StudyRecord| -> BTreeMap<(String, String), Option<String>> {
        r.resources
            .iter()
            .map(|l| ((l.kind.clone(), l.name.clone()), l.checksum.clone()))
            .collect()
    };
    let (x, y) = (links(a), links(b));
    for key in x.keys().chain(y.keys()).collect::<BTreeSet<_>>() {
        let (kind, name) = key;
        match (x.get(key), y.get(key)) {
            (Some(p), Some(q)) if p == q => {}
            (Some(_), Some(_)) => out.push(format!("{kind} `{name}` changed")),
            (Some(_), None) => out.push(format!("{kind} `{name}` only in the first")),
            _ => out.push(format!("{kind} `{name}` only in the second")),
        }
    }
    let keys: BTreeSet<&String> = a
        .configuration
        .keys()
        .chain(b.configuration.keys())
        .collect();
    for key in keys {
        let text = |r: &StudyRecord| {
            r.configuration
                .get(key)
                .map_or("not set".into(), |v| v.to_string())
        };
        let (p, q) = (text(a), text(b));
        if p != q {
            out.push(format!("{key}: {p} and {q}"));
        }
    }
    if a.environment.software != b.environment.software {
        out.push("software versions".into());
    }
    out
}

/// What a comparison rests on: pictures and ground truth of a sample.
fn substance(sample: &Sample) -> Result<String> {
    let images: Vec<(&str, &str)> = sample
        .images
        .iter()
        .map(|i| (i.role.as_str(), i.sha256.as_str()))
        .collect();
    let truth: Vec<_> = sample
        .truth()
        .map(|a| {
            (
                &a.class,
                &a.image,
                &a.geometry,
                &a.text,
                &a.measurement,
                a.difficult,
            )
        })
        .collect();
    serde_json::to_string(&(images, truth)).map_err(|e| DataError::new("internal", e.to_string()))
}

/// The facts of a condition, with the rules of `rules` where the study had
/// others.
fn facts(
    study: &Study,
    rules: &Study,
    dataset: &Dataset,
    level: u32,
    watch: &Watch<'_>,
) -> Result<BTreeMap<SampleId, Evidence>> {
    let (own, wanted) = (
        &study.record().definition.options,
        &rules.record().definition.options,
    );
    let all = if own == wanted {
        study.evidence()?
    } else {
        // Evidence can be made again from what the runs said.
        let snapshot = study.snapshot(dataset)?;
        let mut judge = study.judge(dataset.registry(), &snapshot);
        judge.options = wanted;
        let visible = study
            .record()
            .definition
            .all_levels()
            .get(level as usize)
            .map_or(0.25, |l| l.recipe.minimum_visible());
        let results: Vec<_> = study
            .results()?
            .into_values()
            .filter(|r| r.level == level)
            .collect();
        parallel(&results, watch, |r| {
            let sample = snapshot.get(&r.sample)?;
            judge.compare(&sample, group_of(&sample), r, visible)
        })?
        .into_iter()
        .collect::<Result<Vec<_>>>()?
    };
    let found: BTreeMap<SampleId, Evidence> = all
        .into_iter()
        .filter(|e| e.level == level)
        .map(|e| (e.sample.clone(), e))
        .collect();
    if found.is_empty() {
        return error(
            "unknown-level",
            format!(
                "study `{}` has no results under condition {level}",
                study.record().id
            ),
        );
    }
    Ok(found)
}

/// Compares two completed studies of one dataset.
pub fn compare(
    dataset: &Dataset,
    request: &CompareRequest,
    watch: &Watch<'_>,
) -> Result<StudyComparison> {
    let (a, b) = (
        Study::open(dataset, &request.first)?,
        Study::open(dataset, &request.second)?,
    );
    compare_studies(dataset, (&a, &b), request, watch)
}

/// The same for studies that are open; `request` says which conditions.
pub fn compare_studies(
    dataset: &Dataset,
    (a, b): (&Study, &Study),
    request: &CompareRequest,
    watch: &Watch<'_>,
) -> Result<StudyComparison> {
    let (ra, rb) = (a.record(), b.record());
    let mut warnings = Vec::new();
    let mut first = facts(a, a, dataset, request.first_level, watch)?;
    let mut second = facts(b, a, dataset, request.second_level, watch)?;
    if ra.definition.options != rb.definition.options {
        warnings.push(
            "The studies count differently. Both are evaluated here by the rules of the first; \
             the numbers of the second are not those in its own summary."
                .into(),
        );
    }
    let before = (first.len(), second.len());
    first.retain(|id, _| second.contains_key(id));
    second.retain(|id, _| first.contains_key(id));
    let shared = first.len();
    if ra.dataset != rb.dataset {
        let (x, y) = (a.snapshot(dataset)?, b.snapshot(dataset)?);
        let ids: Vec<SampleId> = first.keys().cloned().collect();
        let same = parallel(&ids, watch, |id| -> Result<bool> {
            Ok(substance(&*x.get(id)?)? == substance(&*y.get(id)?)?)
        })?;
        for (id, same) in ids.iter().zip(same) {
            if !same? {
                first.remove(id);
                second.remove(id);
            }
        }
        warnings.push(format!(
            "The studies are on different versions ({} and {}).",
            ra.definition.version, rb.definition.version
        ));
    }
    if first.is_empty() {
        return error(
            "nothing-in-common",
            "the studies have no sample with the same images and ground truth in common",
        );
    }
    let common = first.len();
    if before.0 != common || before.1 != common {
        warnings.push(format!(
            "The studies are not about the same samples ({} and {}). Every number here is of the \
             {common} they share.",
            before.0, before.1
        ));
    }
    let levels = |r: &StudyRecord, n: u32| {
        let all = r.definition.all_levels();
        all.get(n as usize).map(|l| l.recipe.clone())
    };
    if levels(ra, request.first_level) != levels(rb, request.second_level) {
        warnings.push("The images were changed differently in the two.".into());
    }
    let (ea, eb) = (&ra.environment, &rb.environment);
    if (&ea.processor, ea.logical_processors, &ea.os)
        != (&eb.processor, eb.logical_processors, &eb.os)
    {
        warnings.push("They ran on different computers: the times do not compare.".into());
    }
    if ra.partitions != rb.partitions {
        warnings.push("They use different partitions.".into());
    }

    let x: Vec<&Evidence> = first.values().collect();
    let y: Vec<&Evidence> = second.values().collect();
    let groups = measure::groups(&x);
    let options = &ra.definition.options;
    let (mx, my) = (
        measure::measures(&x, options),
        measure::measures(&y, options),
    );
    let mut metrics = Vec::new();
    for m in &mx {
        if let Some(n) = my.iter().find(|n| n.id == m.id) {
            metrics.push(both(m, n, &groups, options));
        }
    }
    let compared = metrics.iter().filter(|m| m.interval.is_some()).count();
    if compared > 20 {
        warnings.push(format!(
            "{compared} metrics are compared: about {:.0} of them would differ clearly by chance \
             alone if nothing had changed.",
            compared as f64 * (1.0 - options.confidence.level)
        ));
    }
    Ok(StudyComparison {
        first: ra.id.clone(),
        second: rb.id.clone(),
        first_name: ra.definition.name.clone(),
        second_name: rb.definition.name.clone(),
        differs: differences(ra, rb),
        warnings,
        common: common as u64,
        only_first: (before.0 - shared) as u64,
        only_second: (before.1 - shared) as u64,
        changed: (shared - common) as u64,
        independent: groups.len() as u64,
        outcomes: outcomes(&x, &y, groups.len()),
        metrics,
    })
}

fn both(
    m: &Measure<'_>,
    n: &Measure<'_>,
    groups: &[Vec<usize>],
    options: &crate::EvaluationOptions,
) -> MetricComparison {
    let minus = |s: &[usize]| match (m.of(s), n.of(s)) {
        (Metric::Value(a), Metric::Value(b)) => Metric::Value(b - a),
        (Metric::Undefined(why), _) | (_, Metric::Undefined(why)) => Metric::Undefined(why),
    };
    let all: Vec<usize> = groups.iter().flatten().copied().collect();
    let difference = minus(&all);
    let resampling = measure::resampling(&options.confidence, m.work() + n.work())
        .filter(|_| groups.len() > 1 && difference.value().is_some());
    let interval = resampling
        .and_then(|b| cluster_bootstrap(groups, &b, minus).ok())
        .and_then(|i| {
            Some(Interval {
                lower: i.lower.value()?,
                upper: i.upper.value()?,
                confidence: options.confidence.level,
                method: "paired_cluster_bootstrap".into(),
                units: i.units,
            })
        });
    let verdict = match (difference.value(), &interval) {
        (None, _) => Difference::Undefined,
        (Some(d), Some(i)) if i.lower > 0.0 || i.upper < 0.0 => match m.better {
            Better::Neither => Difference::Different,
            Better::Higher if d > 0.0 => Difference::Better,
            Better::Lower if d < 0.0 => Difference::Better,
            _ => Difference::Worse,
        },
        _ => Difference::NotShown,
    };
    MetricComparison {
        id: m.id.clone(),
        name: m.name.clone(),
        unit: m.unit.clone(),
        better: m.better,
        first: m.of(&all),
        second: n.of(&all),
        difference,
        interval,
        verdict,
    }
}

/// Counts pairs by label, or by how the parts are treated where there are
/// no labels on both sides.
fn outcomes(x: &[&Evidence], y: &[&Evidence], groups: usize) -> Option<PairedOutcomes> {
    let labels = measure::has_labels(x) || measure::has_labels(y);
    let treated = x.iter().chain(y).any(|e| e.predicted_acceptance.is_some());
    let right = |e: &Evidence| -> Option<bool> {
        if labels {
            (!e.expected.is_empty())
                .then(|| e.state == RunState::Valid && e.expected == e.predicted)
        } else {
            let expected = e.expected_acceptance?;
            Some(e.predicted_acceptance == Some(expected))
        }
    };
    if !labels && !treated {
        return None;
    }
    let mut out = PairedOutcomes {
        of: if labels { "label" } else { "treatment" }.into(),
        ..PairedOutcomes::default()
    };
    for (a, b) in x.iter().zip(y) {
        match (right(a)?, right(b)?) {
            (true, true) => out.both_right += 1,
            (false, false) => out.both_wrong += 1,
            (true, false) => out.lost.push(a.sample.clone()),
            (false, true) => out.gained.push(a.sample.clone()),
        }
    }
    if groups == x.len() {
        out.test = Some(mcnemar_exact(
            out.lost.len() as u64,
            out.gained.len() as u64,
        ));
    }
    Some(out)
}

/// A metric along the conditions of a robustness study: condition, the
/// number that varies, and the metric.
pub fn curve(summary: &crate::StudySummary, metric: &str) -> Vec<(String, Option<f64>, Metric)> {
    summary
        .levels
        .iter()
        .map(|l| {
            let value = l
                .metric(metric)
                .map_or(Metric::undefined(reason::NO_ITEMS), |m| m.value.clone());
            (l.name.clone(), l.value, value)
        })
        .collect()
}
