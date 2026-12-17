//! Dividing a dataset into partitions, and what partitions may be used for.
//!
//! Samples that belong together — one physical part, one source image, one
//! picture stored twice — form a unit, and a unit goes to one partition.
//! The same request over the same version always gives the same partitions.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::data::SampleId;
use ov_metrics::statistics::Rng;
use serde::{Deserialize, Serialize};

use crate::files::{Result, digest, error};
use crate::manifest::{Author, PartitionRole, PartitionUse, Purpose, SplitRecord};
use crate::query::{Key, Query, Row, check_key, groups_of, key, moment};
use crate::snapshot::{Snapshot, Watch};
use crate::store::{Applied, Dataset};

/// A part of the samples for a partition.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Share {
    pub partition: String,
    /// Compared with the other shares: 70, 15, 15 or 0.7, 0.15, 0.15.
    pub share: f64,
}

/// How units are handed out.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "snake_case", deny_unknown_fields)]
pub enum SplitMethod {
    /// At random, the same for the same seed.
    Random {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        seed: u64,
    },
    /// At random, with every class or value distributed like the whole.
    Stratified {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        seed: u64,
        /// `class`, `partition`, `field:camera` …; with several, every
        /// combination is a stratum.
        by: Vec<String>,
    },
    /// The oldest samples to the first partition, the newest to the last.
    Temporal {
        /// A field with dates, or `added`.
        by: String,
    },
    /// Each value to the partition named for it: lots, days, stations.
    ByValue {
        by: String,
        /// The partition of each value; samples with another one stay
        /// unassigned.
        assign: BTreeMap<String, String>,
    },
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SplitRequest {
    /// Which samples to divide; all when left out.
    #[serde(default)]
    pub query: Query,
    /// Not used by `by_value`.
    #[serde(default)]
    pub shares: Vec<Share>,
    pub method: SplitMethod,
    /// Samples with the same value of one of these stay together, besides
    /// those of one group, one source and with the same image:
    /// `field:lot`, `field:serial_number`.
    #[serde(default)]
    pub together: Vec<String>,
    /// Move samples that have a partition already.
    #[serde(default)]
    pub reassign: bool,
}

/// What a split does: the same before and after carrying it out.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SplitReport {
    /// Samples per partition that the split gives it.
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub counts: BTreeMap<String, u64>,
    /// Samples each partition was meant to get.
    pub wanted: BTreeMap<String, f64>,
    /// Per stratum: the samples in each partition.
    #[cfg_attr(feature = "ts", ts(type = "Record<string, Record<string, number>>"))]
    pub strata: BTreeMap<String, BTreeMap<String, u64>>,
    /// Sets of samples that had to stay together.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub units: u64,
    /// Samples in the largest of them.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub largest_unit: u64,
    /// With `temporal`: the first date of each partition.
    pub begins: BTreeMap<String, String>,
    /// Samples that stay unassigned, by reason.
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub left_out: BTreeMap<String, u64>,
    /// SHA-256 over every sample and its partition: two splits with the
    /// same one have the same members.
    pub membership: String,
    pub notes: Vec<String>,
}

/// Joins what belongs together.
#[derive(Default)]
pub(crate) struct Joined(Vec<usize>);

impl Joined {
    pub fn new(n: usize) -> Self {
        Self((0..n).collect())
    }

    pub fn root(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }

    pub fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.root(a), self.root(b));
        // The first one leads, so that the order of units is that of the
        // samples.
        self.0[a.max(b)] = a.min(b);
    }

    /// The members of every set, in order.
    pub fn sets(&mut self) -> Vec<Vec<usize>> {
        let mut sets: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for i in 0..self.0.len() {
            sets.entry(self.root(i)).or_default().push(i);
        }
        sets.into_values().collect()
    }
}

struct Unit {
    members: Vec<usize>,
    strata: BTreeMap<String, u64>,
    time: Option<(f64, String)>,
}

fn stratum(row: &Row, by: &[String]) -> String {
    let parts: Vec<String> = by
        .iter()
        .map(|by| {
            let values: Vec<String> = groups_of(row, by)
                .into_iter()
                .map(|v| v.unwrap_or_else(|| "(none)".into()))
                .collect();
            values.join("+")
        })
        .collect();
    if parts.is_empty() {
        "all".into()
    } else {
        parts.join(" · ")
    }
}

impl Snapshot {
    /// What a split would do, with the partition of every sample that gets
    /// one.
    pub(crate) fn plan(
        &self,
        request: &SplitRequest,
        watch: &Watch<'_>,
    ) -> Result<(SplitReport, BTreeMap<u64, String>)> {
        request.query.check()?;
        let wrong = |m: String| error("invalid-split", m);
        for by in &request.together {
            check_key(by, &["origin"])?;
        }
        let targets: Vec<String> = match &request.method {
            SplitMethod::ByValue { by, assign } => {
                check_key(by, &["origin"])?;
                if assign.is_empty() {
                    return wrong("say which value goes to which partition".into());
                }
                let all: BTreeSet<&String> = assign.values().collect();
                all.into_iter().cloned().collect()
            }
            other => {
                match other {
                    SplitMethod::Stratified { by, .. } => {
                        if by.is_empty() {
                            return wrong("say what to stratify by".into());
                        }
                        for by in by {
                            check_key(by, &["class", "tag", "origin"])?;
                        }
                    }
                    SplitMethod::Temporal { by } if by != "added" && !by.starts_with("field:") => {
                        return wrong(format!("`{by}` is neither `added` nor a field"));
                    }
                    _ => {}
                }
                if request.shares.is_empty() {
                    return wrong("say which partitions get which share".into());
                }
                request.shares.iter().map(|s| s.partition.clone()).collect()
            }
        };
        if targets.iter().collect::<BTreeSet<_>>().len() != targets.len() {
            return wrong("a partition is named twice".into());
        }
        for id in &targets {
            match self.header.partition(id) {
                None => {
                    return error(
                        "unknown-partition",
                        format!("the dataset has no partition `{id}`"),
                    );
                }
                Some(p) if p.locked => {
                    return error(
                        "partition-locked",
                        format!("partition `{id}` is locked; its samples cannot change"),
                    );
                }
                Some(_) => {}
            }
        }
        let sum: f64 = request.shares.iter().map(|s| s.share).sum();
        if request
            .shares
            .iter()
            .any(|s| !s.share.is_finite() || s.share < 0.0)
            || (!request.shares.is_empty() && sum <= 0.0)
        {
            return wrong("shares are positive numbers".into());
        }

        // Every sample takes part in finding the units: a sample outside the
        // query can still tie others together or to a locked partition.
        let mut rows: Vec<(Row, bool)> = Vec::new();
        let mut first: BTreeMap<String, usize> = BTreeMap::new();
        let mut links: Vec<(usize, usize)> = Vec::new();
        let mut unlinked: BTreeMap<String, u64> = BTreeMap::new();
        self.for_each(watch, |sample| {
            let row = Row::of(sample);
            let i = rows.len();
            let mut ties: Vec<String> = sample
                .images
                .iter()
                .map(|image| format!("image {}", image.sha256))
                .collect();
            ties.push(format!("sample {}", row.id));
            ties.extend(row.derived_from.iter().map(|d| format!("sample {d}")));
            ties.extend(row.group.iter().map(|g| format!("group {g}")));
            for by in &request.together {
                match groups_of(&row, by).remove(0) {
                    Some(v) => ties.push(format!("{by} {v}")),
                    None => *unlinked.entry(by.clone()).or_default() += 1,
                }
            }
            for tie in ties {
                match first.get(&tie) {
                    Some(j) => links.push((*j, i)),
                    None => {
                        first.insert(tie, i);
                    }
                }
            }
            let wanted = request.query.holds(&row, &self.header.schema)
                && (request.reassign || row.partition.is_none());
            rows.push((row, wanted));
            Ok(())
        })?;
        let mut joined = Joined::new(rows.len());
        for (a, b) in links {
            joined.join(a, b);
        }

        let mut report = SplitReport::default();
        for (by, n) in unlinked {
            report
                .notes
                .push(format!("{n} samples have no `{by}` and are not tied by it"));
        }
        let mut planned: BTreeMap<u64, String> = BTreeMap::new();
        let mut give = |report: &mut SplitReport, unit: &Unit, to: &str| {
            for i in &unit.members {
                if let Some(n) = rows[*i].0.id.number() {
                    planned.insert(n, to.to_owned());
                }
            }
            for (s, n) in &unit.strata {
                *report
                    .strata
                    .entry(s.clone())
                    .or_default()
                    .entry(to.into())
                    .or_default() += n;
            }
        };
        let strata_by: &[String] = match &request.method {
            SplitMethod::Stratified { by, .. } => by,
            _ => &[],
        };
        let mut units = Vec::new();
        for members in joined.sets() {
            let free: Vec<usize> = members.iter().copied().filter(|i| rows[*i].1).collect();
            if free.is_empty() {
                continue;
            }
            let n = free.len() as u64;
            report.units += 1;
            report.largest_unit = report.largest_unit.max(n);
            // Where members that do not move are already.
            let fixed: BTreeSet<&String> = members
                .iter()
                .filter(|i| !rows[**i].1)
                .filter_map(|i| rows[*i].0.partition.as_ref())
                .collect();
            let locked = |id: &&String| self.header.partition(id).is_some_and(|p| p.locked);
            let mut unit = Unit {
                strata: BTreeMap::new(),
                time: None,
                members: free,
            };
            for i in &unit.members {
                *unit
                    .strata
                    .entry(stratum(&rows[*i].0, strata_by))
                    .or_default() += 1;
            }
            if fixed.iter().any(locked) || fixed.len() > 1 {
                *report
                    .left_out
                    .entry("related to samples of a locked or of several partitions".into())
                    .or_default() += n;
                continue;
            }
            if let Some(there) = fixed.first() {
                // It follows what it belongs to.
                give(&mut report, &unit, there);
                continue;
            }
            if let SplitMethod::Temporal { by } = &request.method {
                for i in &unit.members {
                    let Key::Text(text) = key(&rows[*i].0, by) else {
                        continue;
                    };
                    let Some(t) = moment(&text, false) else {
                        continue;
                    };
                    if unit.time.as_ref().is_none_or(|(u, _)| t < *u) {
                        unit.time = Some((t, text));
                    }
                }
                if unit.time.is_none() {
                    *report.left_out.entry("without a date".into()).or_default() += n;
                    continue;
                }
            }
            units.push(unit);
        }

        let total: u64 = units.iter().map(|u| u.members.len() as u64).sum();
        let share = |p: usize| {
            request
                .shares
                .get(p)
                .map_or(0.0, |s| if sum > 0.0 { s.share / sum } else { 0.0 })
        };
        if !request.shares.is_empty() {
            for (p, id) in targets.iter().enumerate() {
                report.wanted.insert(id.clone(), share(p) * total as f64);
            }
        }
        match &request.method {
            SplitMethod::ByValue { by, assign } => {
                for unit in &units {
                    let places: BTreeSet<Option<&String>> = unit
                        .members
                        .iter()
                        .map(|i| {
                            groups_of(&rows[*i].0, by)
                                .remove(0)
                                .and_then(|v| assign.get(&v))
                        })
                        .collect();
                    let n = unit.members.len() as u64;
                    match places.iter().collect::<Vec<_>>()[..] {
                        [Some(to)] => give(&mut report, unit, to),
                        [None] => {
                            *report
                                .left_out
                                .entry("with a value no partition is named for".into())
                                .or_default() += n;
                        }
                        _ => {
                            *report
                                .left_out
                                .entry(
                                    "belonging together, but with values of several partitions"
                                        .into(),
                                )
                                .or_default() += n;
                        }
                    }
                }
            }
            SplitMethod::Temporal { .. } => {
                units.sort_by(|a, b| {
                    let t = |u: &Unit| u.time.as_ref().map_or(0.0, |(t, _)| *t);
                    t(a).total_cmp(&t(b))
                });
                let (mut p, mut done, mut limit) = (0, 0u64, share(0) * total as f64);
                let mut last = f64::NAN;
                for unit in &units {
                    let (t, text) = unit.time.clone().unwrap_or_default();
                    // What was taken at one moment is not divided.
                    while done as f64 + 0.5 > limit && p + 1 < targets.len() && t != last {
                        p += 1;
                        limit += share(p) * total as f64;
                    }
                    report.begins.entry(targets[p].clone()).or_insert(text);
                    give(&mut report, unit, &targets[p]);
                    done += unit.members.len() as u64;
                    last = t;
                }
            }
            SplitMethod::Random { seed } | SplitMethod::Stratified { seed, .. } => {
                let mut rng = Rng::new(*seed);
                for i in (1..units.len()).rev() {
                    units.swap(i, rng.below(i + 1));
                }
                // Large units first: small ones even out what they leave.
                units.sort_by_key(|u| std::cmp::Reverse(u.members.len()));
                let mut totals: BTreeMap<&str, f64> = BTreeMap::new();
                for unit in &units {
                    for (s, n) in &unit.strata {
                        *totals.entry(s).or_default() += *n as f64;
                    }
                }
                let mut left: Vec<BTreeMap<&str, f64>> = (0..targets.len())
                    .map(|p| totals.iter().map(|(s, n)| (*s, n * share(p))).collect())
                    .collect();
                let mut room: Vec<f64> = (0..targets.len())
                    .map(|p| share(p) * total as f64)
                    .collect();
                for unit in &units {
                    let need = |p: usize| -> f64 {
                        unit.strata
                            .iter()
                            .map(|(s, n)| {
                                let of = totals.get(s.as_str()).copied().unwrap_or(1.0);
                                left[p].get(s.as_str()).copied().unwrap_or(0.0) * *n as f64 / of
                            })
                            .sum()
                    };
                    let mut best = 0;
                    let mut most = f64::NEG_INFINITY;
                    for p in (0..targets.len()).filter(|p| share(*p) > 0.0) {
                        let n = need(p);
                        let close = (n - most).abs() < 1e-9;
                        if (!close && n > most) || (close && room[p] > room[best] + 1e-9) {
                            (best, most) = (p, n);
                        }
                    }
                    for (s, n) in &unit.strata {
                        if let Some(v) = left[best].get_mut(s.as_str()) {
                            *v -= *n as f64;
                        }
                    }
                    room[best] -= unit.members.len() as f64;
                    give(&mut report, unit, &targets[best]);
                }
            }
        }
        for to in planned.values() {
            *report.counts.entry(to.clone()).or_default() += 1;
        }
        for (id, wanted) in &report.wanted {
            let got = report.counts.get(id).copied().unwrap_or(0) as f64;
            if *wanted >= 1.0 && got == 0.0 {
                report.notes.push(format!("`{id}` gets no sample"));
            } else if (got - wanted).abs() > (0.1 * wanted).max(1.0) {
                report.notes.push(format!(
                    "`{id}` gets {got} samples instead of {wanted:.0}: units cannot be divided"
                ));
            }
        }
        let lines: String = planned
            .iter()
            .map(|(n, to)| format!("{} {to}\n", SampleId::numbered(*n)))
            .collect();
        report.membership = digest(lines.as_bytes());
        Ok((report, planned))
    }
}

/// What a planned use of samples means for the partitions they are in.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct UseReport {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples: u64,
    /// Samples per partition; `""`: unassigned.
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub partitions: BTreeMap<String, u64>,
    /// What the use costs: test data that is no longer unseen.
    pub warnings: Vec<String>,
}

impl Snapshot {
    /// Whether samples may serve a purpose. A locked partition serves
    /// evaluation only; using other test data to develop with is possible,
    /// and said.
    pub fn may_use(&self, query: &Query, purpose: Purpose, watch: &Watch<'_>) -> Result<UseReport> {
        query.check()?;
        let mut report = UseReport::default();
        self.for_each_row(watch, |row| {
            if query.holds(row, &self.header.schema) {
                report.samples += 1;
                *report
                    .partitions
                    .entry(row.partition.clone().unwrap_or_default())
                    .or_default() += 1;
            }
            Ok(())
        })?;
        for (id, n) in &report.partitions {
            let Some(p) = self.header.partition(id) else {
                continue;
            };
            if purpose.develops() && p.locked {
                return error(
                    "partition-locked",
                    format!(
                        "{n} of the samples are in the locked partition `{id}`, which serves \
                         evaluation only, not {}",
                        purpose.name()
                    ),
                );
            }
            if purpose.develops() && p.role == PartitionRole::Test {
                report.warnings.push(format!(
                    "{} with {n} samples of the test partition `{id}`: results on it are no \
                     longer independent",
                    purpose.name()
                ));
            }
            if purpose == Purpose::Training && p.role == PartitionRole::Validation {
                report.warnings.push(format!(
                    "training with {n} samples of the validation partition `{id}`"
                ));
            }
            if purpose == Purpose::Evaluation && p.role == PartitionRole::Test && p.exposed() {
                let uses: BTreeSet<&str> = p
                    .uses
                    .iter()
                    .filter(|u| u.purpose.develops())
                    .map(|u| u.purpose.name())
                    .collect();
                report.warnings.push(format!(
                    "the test partition `{id}` was used for {}: this is not an evaluation on \
                     unseen data",
                    uses.into_iter().collect::<Vec<_>>().join(" and ")
                ));
            }
        }
        Ok(report)
    }
}

impl Dataset {
    /// What a split would do.
    pub fn preview_split(&self, request: &SplitRequest, watch: &Watch<'_>) -> Result<SplitReport> {
        Ok(self.draft().plan(request, watch)?.0)
    }

    /// Divides samples into partitions and records how.
    pub fn split(
        &mut self,
        request: &SplitRequest,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<(SplitReport, Applied)> {
        let (report, planned) = self.draft().plan(request, watch)?;
        let mut tx = self.begin(by);
        for (n, to) in &planned {
            tx.sample(&SampleId::numbered(*n))?.partition = Some(to.clone());
        }
        tx.header.splits.push(SplitRecord {
            at: tx.at.clone(),
            by: by.name.clone(),
            request: serde_json::to_value(request)
                .map_err(|e| ov_core::data::DataError::new("internal", e.to_string()))?,
            counts: report.counts.clone(),
            membership: report.membership.clone(),
        });
        tx.check()?;
        let named: Vec<String> = report
            .counts
            .iter()
            .map(|(id, n)| format!("{n} {id}"))
            .collect();
        let summary = format!("divide samples: {}", named.join(", "));
        let applied = self.commit(tx, summary)?;
        Ok((report, applied))
    }

    /// Checks that samples may serve a purpose and writes the use down for
    /// their partitions, so that nobody calls them unseen later. Undo does
    /// not take it back.
    pub fn record_use(
        &mut self,
        snapshot: &Snapshot,
        query: &Query,
        purpose: Purpose,
        detail: &str,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<UseReport> {
        let report = snapshot.may_use(query, purpose, watch)?;
        if !purpose.develops() {
            return Ok(report);
        }
        let mut tx = self.begin(by);
        for id in report.partitions.keys() {
            let Some(p) = tx.header.partitions.iter_mut().find(|p| &p.id == id) else {
                continue;
            };
            if p.locked {
                // Locked since that version was frozen.
                return error(
                    "partition-locked",
                    format!("partition `{id}` is locked by now and serves evaluation only"),
                );
            }
            if !p
                .uses
                .iter()
                .any(|u| u.purpose == purpose && u.detail == detail)
            {
                p.uses.push(PartitionUse {
                    at: tx.at.clone(),
                    by: by.name.clone(),
                    purpose,
                    detail: detail.into(),
                });
            }
        }
        self.commit(tx, format!("use samples for {}", purpose.name()))?;
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use crate::testing::{add, create, folder, me};
    use crate::{Condition, DataEdit, unwatched};

    fn shares(all: &[(&str, f64)]) -> Vec<Share> {
        all.iter()
            .map(|(p, s)| Share {
                partition: (*p).into(),
                share: *s,
            })
            .collect()
    }

    fn request(method: SplitMethod) -> SplitRequest {
        SplitRequest {
            query: Query::default(),
            shares: shares(&[("train", 70.0), ("validation", 15.0), ("test", 15.0)]),
            method,
            together: Vec::new(),
            reassign: false,
        }
    }

    fn set(
        d: &mut Dataset,
        ids: &[SampleId],
        field: &str,
        value: impl Into<ov_core::data::FieldValue>,
    ) {
        let edit = DataEdit::SetField {
            samples: ids.into(),
            field: field.into(),
            value: Some(value.into()),
        };
        d.apply(&edit, &me(), None).unwrap();
    }

    fn partitions(d: &Dataset) -> Vec<Option<String>> {
        let mut all = Vec::new();
        unwatched(|w| {
            d.draft().for_each_row(w, |r| {
                all.push(r.partition.clone());
                Ok(())
            })
        })
        .unwrap();
        all
    }

    #[test]
    fn a_split_is_exact_repeatable_and_recorded() {
        let root = folder("split");
        let mut d = create(&root);
        add(&mut d, 200);
        let r = request(SplitMethod::Random { seed: 7 });
        let a = unwatched(|w| d.preview_split(&r, w)).unwrap();
        assert_eq!(
            a.counts,
            [("test", 30), ("train", 140), ("validation", 30)]
                .map(|(p, n)| (p.to_owned(), n))
                .into()
        );
        assert!(partitions(&d).iter().all(Option::is_none));
        let (b, _) = unwatched(|w| d.split(&r, &me(), w)).unwrap();
        assert_eq!(a, b);
        assert_eq!(d.draft().header().splits[0].membership, a.membership);
        let again: SplitRequest =
            serde_json::from_value(d.draft().header().splits[0].request.clone()).unwrap();
        assert_eq!(again, r);
        // Nothing is left to divide; moving has to be asked for.
        let c = unwatched(|w| d.preview_split(&r, w)).unwrap();
        assert!(c.counts.is_empty());
        let other = SplitRequest {
            reassign: true,
            ..request(SplitMethod::Random { seed: 8 })
        };
        let c = unwatched(|w| d.preview_split(&other, w)).unwrap();
        assert_ne!(c.membership, a.membership);
    }

    #[test]
    fn rare_classes_reach_every_partition() {
        let root = folder("strata");
        let mut d = create(&root);
        let ids = add(&mut d, 200);
        for (class, ids) in [("bad", &ids[..20]), ("good", &ids[20..])] {
            let label = DataEdit::Label {
                samples: ids.into(),
                class: class.into(),
                present: true,
            };
            d.apply(&label, &me(), None).unwrap();
        }
        let r = request(SplitMethod::Stratified {
            seed: 1,
            by: vec!["class".into()],
        });
        let report = unwatched(|w| d.preview_split(&r, w)).unwrap();
        let bad = &report.strata["bad"];
        assert_eq!((bad["train"], bad["validation"], bad["test"]), (14, 3, 3));
        let good = &report.strata["good"];
        assert_eq!(
            (good["train"], good["validation"], good["test"]),
            (126, 27, 27)
        );
    }

    #[test]
    fn what_belongs_together_stays_together() {
        let root = folder("units");
        let mut d = create(&root);
        let ids = add(&mut d, 100);
        // Twenty plates of five shots each, and a lot over two plates.
        for (i, shots) in ids.chunks(5).enumerate() {
            let group = DataEdit::SetGroup {
                samples: shots.into(),
                group: Some(format!("plate {i}")),
            };
            d.apply(&group, &me(), None).unwrap();
        }
        set(&mut d, &ids[4..6], "camera", "left");
        let mut r = request(SplitMethod::Random { seed: 3 });
        r.together = vec!["field:camera".into()];
        let (report, _) = unwatched(|w| d.split(&r, &me(), w)).unwrap();
        assert_eq!((report.units, report.largest_unit), (19, 10));
        let all = partitions(&d);
        assert_eq!(all[0], all[9]);
        for shots in all.chunks(5) {
            assert!(shots.iter().all(|p| p == &shots[0] && p.is_some()));
        }
        assert_eq!(report.counts["train"], 70);
    }

    #[test]
    fn a_new_shot_follows_its_part_but_not_into_a_locked_partition() {
        let root = folder("follow");
        let mut d = create(&root);
        let ids = add(&mut d, 4);
        for (i, p) in [(0, "train"), (2, "test")] {
            for edit in [
                DataEdit::SetGroup {
                    samples: (&ids[i..i + 2]).into(),
                    group: Some(p.into()),
                },
                DataEdit::SetPartition {
                    samples: (&ids[i]).into(),
                    partition: Some(p.into()),
                },
            ] {
                d.apply(&edit, &me(), None).unwrap();
            }
        }
        let lock = DataEdit::LockPartition {
            partition: "test".into(),
            locked: true,
            reason: "final".into(),
        };
        d.apply(&lock, &me(), None).unwrap();
        let mut r = request(SplitMethod::Random { seed: 3 });
        let refused = unwatched(|w| d.preview_split(&r, w)).unwrap_err();
        assert_eq!(refused.code, "partition-locked");
        r.shares = shares(&[("validation", 1.0)]);
        let (report, _) = unwatched(|w| d.split(&r, &me(), w)).unwrap();
        assert_eq!(report.left_out.values().sum::<u64>(), 1);
        let all = partitions(&d);
        assert_eq!(all[1].as_deref(), Some("train"));
        assert_eq!(all[3], None);
    }

    #[test]
    fn newer_samples_go_to_later_partitions() {
        let root = folder("time");
        let mut d = create(&root);
        let ids = add(&mut d, 20);
        for (i, id) in ids.iter().enumerate().take(19) {
            // The two around the first limit were taken at one moment.
            let day = if i == 14 { 13 } else { i } + 1;
            set(
                &mut d,
                std::slice::from_ref(id),
                "taken",
                &*format!("2026-03-{day:02}"),
            );
        }
        let mut r = request(SplitMethod::Temporal {
            by: "field:taken".into(),
        });
        r.shares = shares(&[("train", 14.0), ("test", 5.0)]);
        let (report, _) = unwatched(|w| d.split(&r, &me(), w)).unwrap();
        assert_eq!((report.counts["train"], report.counts["test"]), (15, 4));
        assert_eq!(report.begins["test"], "2026-03-16");
        assert_eq!(report.left_out["without a date"], 1);
    }

    #[test]
    fn lots_go_where_they_are_sent() {
        let root = folder("lots");
        let mut d = create(&root);
        let ids = add(&mut d, 6);
        set(&mut d, &ids[..3], "camera", "left");
        set(&mut d, &ids[3..5], "camera", "right");
        let mut r = request(SplitMethod::ByValue {
            by: "field:camera".into(),
            assign: [("left", "train"), ("right", "test")]
                .map(|(a, b)| (a.to_owned(), b.to_owned()))
                .into(),
        });
        r.shares.clear();
        let (report, _) = unwatched(|w| d.split(&r, &me(), w)).unwrap();
        assert_eq!((report.counts["train"], report.counts["test"]), (3, 2));
        assert_eq!(partitions(&d)[5], None);
    }

    #[test]
    fn developing_with_test_data_is_written_down_for_good() {
        let root = folder("uses");
        let mut d = create(&root);
        let ids = add(&mut d, 4);
        let assign = DataEdit::SetPartition {
            samples: (&ids[..2]).into(),
            partition: Some("test".into()),
        };
        d.apply(&assign, &me(), None).unwrap();
        let test: Query = Condition::partition("test").into();
        let now = d.draft();
        let clean = unwatched(|w| now.may_use(&test, Purpose::Evaluation, w)).unwrap();
        assert!(clean.warnings.is_empty());
        let tune = |d: &mut Dataset| {
            unwatched(|w| {
                d.record_use(
                    &now,
                    &test,
                    Purpose::ThresholdSelection,
                    "study 1",
                    &me(),
                    w,
                )
            })
        };
        assert_eq!(tune(&mut d).unwrap().warnings.len(), 1);
        tune(&mut d).unwrap();
        assert_eq!(d.draft().header().partition("test").unwrap().uses.len(), 1);
        let _ = d.undo(&me());
        let later = d.draft();
        assert!(later.header().partition("test").unwrap().exposed());
        let evaluated = unwatched(|w| later.may_use(&test, Purpose::Evaluation, w)).unwrap();
        assert!(evaluated.warnings[0].contains("threshold selection"));
        let lock = DataEdit::LockPartition {
            partition: "test".into(),
            locked: true,
            reason: "final".into(),
        };
        d.apply(&lock, &me(), None).unwrap();
        assert_eq!(tune(&mut d).unwrap_err().code, "partition-locked");
    }
}
