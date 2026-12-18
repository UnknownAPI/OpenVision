//! Images that are there twice, and samples of one partition that are
//! related to those of another.
//!
//! Nothing is deleted: two pictures of one part may be a mistake or a
//! repeatability study. What somebody marked as meant to look alike is
//! reported as such.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use ov_core::data::{
    AnalysisInput, Finding, FindingLevel, ImageRef, Parameters, Sample, SampleId, Shapes,
};
use serde::{Deserialize, Serialize};

use crate::features::{ImageFeatures, parallel};
use crate::files::{Result, error};
use crate::manifest::PartitionRole;
use crate::partition::Joined;
use crate::query::{Query, Row, check_key, groups_of};
use crate::snapshot::{Snapshot, Watch};

/// Groups a report lists; more are counted.
const MAX_GROUPS: usize = 2000;

/// Which images count as nearly the same.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Nearness {
    /// Bits of the 128-bit perceptual hash that may differ.
    pub bits: u32,
    /// Correlation of 16 × 16 pictures at least.
    pub likeness: f64,
}

impl Default for Nearness {
    fn default() -> Self {
        Self {
            bits: 6,
            likeness: 0.995,
        }
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct DuplicateRequest {
    pub query: Query,
    /// Look for images that are nearly the same too.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub near: Option<Nearness>,
}

/// What ties the samples of a group.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tie {
    /// The same file.
    Same,
    /// Pictures that look the same at a coarse glance.
    Near,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DuplicateGroup {
    pub tie: Tie,
    pub samples: Vec<SampleId>,
    /// The partitions they are in; `""`: unassigned.
    pub partitions: Vec<String>,
    /// Somebody said they are meant to look alike, or they show the same
    /// part (`group`) or come from one another.
    pub intended: Option<String>,
    /// The largest hash distance and smallest likeness of a pair that tied
    /// them; for `same` 0 and 1.
    pub bits: u32,
    pub likeness: f64,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct DuplicateReport {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub group_count: u64,
    /// The first [`MAX_GROUPS`]: the same files first, the closest of the
    /// others next.
    pub groups: Vec<DuplicateGroup>,
    /// Half of the images have their nearest neighbour within this many
    /// bits. Parts on one fixture all look alike: where this is small, near
    /// duplicates cannot be told from other images of the dataset.
    pub usual_bits: Option<f64>,
    pub notes: Vec<String>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub unreadable: u64,
}

struct Pictured {
    sample: SampleId,
    image: ImageRef,
    partition: Option<String>,
    group: Option<String>,
    from: Option<SampleId>,
}

fn pictures(snapshot: &Snapshot, query: &Query, watch: &Watch<'_>) -> Result<Vec<Pictured>> {
    query.check()?;
    let schema = &snapshot.header().schema;
    let mut all = Vec::new();
    snapshot.for_each(watch, |sample| {
        if query.condition.is_some() && !query.holds(&Row::of(sample), schema) {
            return Ok(());
        }
        all.extend(sample.images.iter().map(|image| Pictured {
            sample: sample.id.clone(),
            image: image.clone(),
            partition: sample.partition.clone(),
            group: sample.group.clone(),
            from: sample.derived.as_ref().map(|d| d.from.clone()),
        }));
        Ok(())
    })?;
    Ok(all)
}

type Pair = (usize, usize, u32, f64);

/// Pairs of images that are nearly, but not exactly, the same; and the
/// usual distance to the nearest other image.
fn near_pairs(
    all: &[Pictured],
    features: &BTreeMap<String, Arc<ImageFeatures>>,
    near: Nearness,
    watch: &Watch<'_>,
) -> Result<(Vec<Pair>, Option<f64>)> {
    // One picture per checksum: the others are the same anyway.
    let mut seen = BTreeSet::new();
    let known: Vec<(usize, &ImageFeatures)> = all
        .iter()
        .enumerate()
        .filter(|(_, p)| seen.insert(p.image.sha256.as_str()))
        .filter_map(|(i, p)| Some((i, features.get(&p.image.sha256)?.as_ref())))
        .collect();
    let places: Vec<usize> = (0..known.len()).collect();
    let found = parallel(&places, watch, |&a| {
        let (i, mine) = known[a];
        let mut pairs: Vec<Pair> = Vec::new();
        let mut closest = u32::MAX;
        for (b, (j, other)) in known.iter().enumerate() {
            if a == b {
                continue;
            }
            let bits = mine.distance(other);
            closest = closest.min(bits);
            if b > a && bits <= near.bits {
                // Pictures without structure say nothing about likeness.
                if let Some(l) = mine.likeness(other).filter(|l| *l >= near.likeness) {
                    pairs.push((i, *j, bits, l));
                }
            }
        }
        (pairs, closest)
    })?;
    let closest: Vec<f64> = found
        .iter()
        .filter(|(_, c)| *c != u32::MAX)
        .map(|(_, c)| f64::from(*c))
        .collect();
    let usual = ov_metrics::statistics::quantile(&closest, 0.5)
        .ok()
        .and_then(|m| m.value());
    Ok((found.into_iter().flat_map(|(p, _)| p).collect(), usual))
}

/// How samples look, to say which are nearly the same.
pub struct Looks {
    of: BTreeMap<SampleId, Arc<ImageFeatures>>,
    near: Nearness,
}

impl Looks {
    /// Whether two samples show nearly the same picture. What cannot be
    /// read looks like nothing else.
    pub fn alike(&self, a: &SampleId, b: &SampleId) -> bool {
        let Some((a, b)) = self.of.get(a).zip(self.of.get(b)) else {
            return false;
        };
        a.distance(b) <= self.near.bits && a.likeness(b).is_some_and(|l| l >= self.near.likeness)
    }
}

/// Why samples that look alike are meant to, if somebody said so.
fn intended(snapshot: &Snapshot, members: &[&Pictured]) -> Option<String> {
    let ids: BTreeSet<&SampleId> = members.iter().map(|p| &p.sample).collect();
    if snapshot
        .header()
        .repeats
        .iter()
        .any(|r| ids.iter().all(|id| r.contains(id)))
    {
        return Some("marked as repeated shots".into());
    }
    if let Some(group) = &members.first()?.group {
        if members.iter().all(|p| p.group.as_ref() == Some(group)) {
            return Some(format!("they show the same part, `{group}`"));
        }
    }
    let sources: BTreeSet<&SampleId> = members
        .iter()
        .map(|p| p.from.as_ref().unwrap_or(&p.sample))
        .collect();
    (sources.len() == 1 && ids.len() > 1).then(|| "one was made from the other".into())
}

impl Snapshot {
    /// How the first image of every named sample looks.
    pub fn looks(&self, samples: &[SampleId], near: Nearness, watch: &Watch<'_>) -> Result<Looks> {
        let mut images = Vec::new();
        for id in samples {
            if let Some(image) = self.get(id)?.images.first() {
                images.push((id.clone(), image.clone()));
            }
        }
        let all: Vec<ImageRef> = images.iter().map(|(_, i)| i.clone()).collect();
        let features = self.features(&all, watch)?;
        let of = (images.into_iter())
            .filter_map(|(id, i)| Some((id, features.all.get(&i.sha256)?.clone())))
            .collect();
        Ok(Looks { of, near })
    }

    /// Samples with the same or nearly the same images.
    pub fn duplicates(
        &self,
        request: &DuplicateRequest,
        watch: &Watch<'_>,
    ) -> Result<DuplicateReport> {
        let all = pictures(self, &request.query, watch)?;
        let mut report = DuplicateReport {
            samples: all.iter().map(|p| &p.sample).collect::<BTreeSet<_>>().len() as u64,
            ..DuplicateReport::default()
        };
        let mut same: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (i, p) in all.iter().enumerate() {
            same.entry(&p.image.sha256).or_default().push(i);
        }
        let mut groups = Vec::new();
        let mut add = |tie, members: Vec<&Pictured>, bits, likeness| {
            let ids: BTreeSet<&SampleId> = members.iter().map(|p| &p.sample).collect();
            if ids.len() < 2 {
                return;
            }
            let partitions: BTreeSet<String> = members
                .iter()
                .map(|p| p.partition.clone().unwrap_or_default())
                .collect();
            groups.push(DuplicateGroup {
                tie,
                intended: intended(self, &members),
                samples: ids.into_iter().cloned().collect(),
                partitions: partitions.into_iter().collect(),
                bits,
                likeness,
            });
        };
        for members in same.values().filter(|m| m.len() > 1) {
            add(
                Tie::Same,
                members.iter().map(|i| &all[*i]).collect(),
                0,
                1.0,
            );
        }
        if let Some(near) = request.near {
            let images: Vec<ImageRef> = all.iter().map(|p| p.image.clone()).collect();
            let features = self.features(&images, watch)?;
            report.unreadable = features.failed.len() as u64;
            let (pairs, usual) = near_pairs(&all, &features.all, near, watch)?;
            report.usual_bits = usual;
            let mut joined = Joined::new(all.len());
            for (a, b, ..) in &pairs {
                joined.join(*a, *b);
            }
            let mut worst: BTreeMap<usize, (u32, f64)> = BTreeMap::new();
            for (a, _, bits, likeness) in &pairs {
                let w = worst.entry(joined.root(*a)).or_insert((0, 1.0));
                *w = (w.0.max(*bits), w.1.min(*likeness));
            }
            for set in joined.sets().into_iter().filter(|s| s.len() > 1) {
                let (bits, likeness) = worst.get(&set[0]).copied().unwrap_or((0, 1.0));
                add(
                    Tie::Near,
                    set.iter().map(|i| &all[*i]).collect(),
                    bits,
                    likeness,
                );
            }
            if usual.is_some_and(|u| u <= f64::from(near.bits)) {
                report.notes.push(
                    "most images of this dataset are as close to another one as near \
                     duplicates are: they show like parts in one position, and looking alike \
                     says little here"
                        .into(),
                );
            }
            report.notes.push(
                "near duplicates are candidates for a person to look at, not findings".into(),
            );
        }
        report.group_count = groups.len() as u64;
        groups.sort_by(|a, b| {
            (a.tie, a.bits)
                .cmp(&(b.tie, b.bits))
                .then_with(|| a.samples[0].number().cmp(&b.samples[0].number()))
        });
        groups.truncate(MAX_GROUPS);
        report.groups = groups;
        Ok(report)
    }
}

/// What to look for across partitions.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct LeakageRequest {
    /// Compare how images look, too.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub near: Option<Nearness>,
    /// Values that must not occur in two partitions, such as
    /// `field:serial_number` or `field:lot`.
    pub apart: Vec<String>,
    /// Analyzers of extensions that look for more, with their parameters.
    pub analyzers: BTreeMap<String, Parameters>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct LeakageReport {
    /// Samples per partition; `""`: unassigned.
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub partitions: BTreeMap<String, u64>,
    pub findings: Vec<Finding>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub errors: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub warnings: u64,
    /// What was looked at, and what was not.
    pub looked_at: Vec<String>,
    pub not_looked_at: Vec<String>,
}

impl Snapshot {
    /// How bad it is when two partitions share something.
    fn severity(&self, partitions: &BTreeSet<&str>) -> Option<FindingLevel> {
        let roles: Vec<PartitionRole> = partitions
            .iter()
            .filter_map(|id| self.header().partition(id))
            .map(|p| p.role)
            .collect();
        if roles.len() < 2 {
            return None;
        }
        Some(if roles.contains(&PartitionRole::Test) {
            FindingLevel::Error
        } else if roles.contains(&PartitionRole::Validation) {
            FindingLevel::Warning
        } else {
            FindingLevel::Info
        })
    }

    /// Looks for ways in which data of one partition is known to another.
    /// What it finds is there; that it finds nothing proves nothing.
    pub fn leakage(
        &self,
        request: &LeakageRequest,
        shapes: Shapes<'_>,
        watch: &Watch<'_>,
    ) -> Result<LeakageReport> {
        for by in &request.apart {
            check_key(by, &["origin"])?;
        }
        let mut report = LeakageReport::default();
        // What ties samples, and the samples it ties in each partition.
        let mut ties: BTreeMap<(&str, String), BTreeMap<String, Vec<SampleId>>> = BTreeMap::new();
        let mut derived: Vec<(SampleId, SampleId, Option<String>)> = Vec::new();
        let mut place: BTreeMap<u64, Option<String>> = BTreeMap::new();
        let (mut unknown, mut ungrouped) = (BTreeMap::<&str, u64>::new(), 0u64);
        self.for_each(watch, |sample| {
            let partition = sample.partition.clone();
            *report
                .partitions
                .entry(partition.clone().unwrap_or_default())
                .or_default() += 1;
            if let Some(n) = sample.id.number() {
                place.insert(n, partition.clone());
            }
            if let Some(d) = &sample.derived {
                derived.push((sample.id.clone(), d.from.clone(), partition.clone()));
            }
            let Some(partition) = partition else {
                return Ok(());
            };
            let mut tie = |kind, value: String| {
                ties.entry((kind, value))
                    .or_default()
                    .entry(partition.clone())
                    .or_default()
                    .push(sample.id.clone());
            };
            for image in &sample.images {
                tie("image", image.sha256.clone());
            }
            match &sample.group {
                Some(g) => tie("group", g.clone()),
                None => ungrouped += 1,
            }
            if !request.apart.is_empty() {
                let row = Row::of(sample);
                for by in &request.apart {
                    match groups_of(&row, by).remove(0) {
                        Some(v) => tie(by, v),
                        None => *unknown.entry(by).or_default() += 1,
                    }
                }
            }
            Ok(())
        })?;
        let mut say = |code: &str, level, message: String, samples: Vec<SampleId>| {
            report.findings.push(Finding {
                samples,
                ..Finding::new(code, level, message)
            });
        };
        let names = |of: &BTreeSet<&str>| {
            let all: Vec<String> = of.iter().map(|p| format!("`{p}`")).collect();
            all.join(" and ")
        };
        for ((kind, value), members) in &ties {
            let of: BTreeSet<&str> = members.keys().map(String::as_str).collect();
            let Some(level) = self.severity(&of) else {
                continue;
            };
            let counts: Vec<String> = members
                .iter()
                .map(|(p, s)| format!("{} in `{p}`", s.len()))
                .collect();
            let (code, what) = match *kind {
                "image" => (
                    "same-image-across-partitions",
                    "the same image is".to_owned(),
                ),
                "group" => (
                    "same-part-across-partitions",
                    format!("images of the same part, `{value}`, are"),
                ),
                by => (
                    "same-value-across-partitions",
                    format!(
                        "samples with {} `{value}` are",
                        by.strip_prefix("field:").unwrap_or(by)
                    ),
                ),
            };
            let samples = members.values().flat_map(|s| s.iter().take(50)).cloned();
            say(
                code,
                level,
                format!("{what} in {} ({})", names(&of), counts.join(", ")),
                samples.collect(),
            );
        }
        for (id, from, partition) in derived {
            let source = from.number().and_then(|n| place.get(&n)).cloned().flatten();
            let of: BTreeSet<&str> = partition
                .iter()
                .chain(&source)
                .map(String::as_str)
                .collect();
            if let Some(level) = self.severity(&of) {
                say(
                    "derived-across-partitions",
                    level,
                    format!(
                        "`{id}` was made from `{from}`, and they are in {}",
                        names(&of)
                    ),
                    vec![id, from],
                );
            }
        }
        for p in &self.header().partitions {
            if p.role == PartitionRole::Test && p.exposed() {
                let uses: Vec<String> = p
                    .uses
                    .iter()
                    .map(|u| {
                        let detail = if u.detail.is_empty() {
                            String::new()
                        } else {
                            format!(" ({})", u.detail)
                        };
                        format!("{}{detail} on {}", u.purpose.name(), u.at)
                    })
                    .collect();
                say(
                    "evaluation-data-used-for-development",
                    FindingLevel::Error,
                    format!(
                        "the test partition `{}` served {}: it is no unseen data any more",
                        p.id,
                        uses.join(", ")
                    ),
                    Vec::new(),
                );
            }
            if p.role == PartitionRole::Test && p.locks.iter().any(|l| !l.locked) {
                say(
                    "evaluation-data-unlocked",
                    FindingLevel::Warning,
                    format!(
                        "the test partition `{}` was unlocked after it was locked",
                        p.id
                    ),
                    Vec::new(),
                );
            }
        }
        report.looked_at = vec![
            "identical images".into(),
            "parts (the samples' groups)".into(),
            "samples made from others".into(),
            "recorded uses of test partitions".into(),
        ];
        report.looked_at.extend(
            request
                .apart
                .iter()
                .map(|by| format!("equal values of {by}")),
        );
        if ungrouped > 0 {
            report.not_looked_at.push(format!(
                "{ungrouped} samples do not say which part they show"
            ));
        }
        for (by, n) in unknown {
            report
                .not_looked_at
                .push(format!("{n} samples have no value of {by}"));
        }
        match request.near {
            Some(near) => {
                let duplicates = self.duplicates(
                    &DuplicateRequest {
                        query: Query::default(),
                        near: Some(near),
                    },
                    watch,
                )?;
                for group in duplicates.groups.iter().filter(|g| g.tie == Tie::Near) {
                    let of: BTreeSet<&str> = group
                        .partitions
                        .iter()
                        .map(String::as_str)
                        .filter(|p| !p.is_empty())
                        .collect();
                    // A candidate is never more than a warning.
                    if let Some(level) = self.severity(&of) {
                        report.findings.push(Finding {
                            samples: group.samples.iter().take(50).cloned().collect(),
                            ..Finding::new(
                                "similar-images-across-partitions",
                                level.max(FindingLevel::Warning),
                                format!(
                                    "{} images that look nearly the same are in {}",
                                    group.samples.len(),
                                    names(&of)
                                ),
                            )
                        });
                    }
                }
                report
                    .looked_at
                    .push("images that look nearly the same".into());
                report.not_looked_at.extend(duplicates.notes);
            }
            None => report
                .not_looked_at
                .push("images that look nearly the same".into()),
        }
        for (id, parameters) in &request.analyzers {
            let analysis = self.analyze(id, parameters, &Query::default(), shapes, watch)?;
            report.findings.extend(analysis.findings);
            report.looked_at.push(format!("what `{id}` looks for"));
        }
        report.findings.sort_by_key(|f| f.level);
        let count = |level| report.findings.iter().filter(|f| f.level == level).count() as u64;
        (report.errors, report.warnings) =
            (count(FindingLevel::Error), count(FindingLevel::Warning));
        Ok(report)
    }

    /// Runs an analyzer over the samples a query finds.
    pub fn analyze(
        &self,
        id: &str,
        parameters: &Parameters,
        query: &Query,
        shapes: Shapes<'_>,
        watch: &Watch<'_>,
    ) -> Result<ov_core::data::Analysis> {
        query.check()?;
        let analyzer = shapes.registry().data().find("analyzer", id)?;
        let mut failed = None;
        let ranges = self.ranges();
        let mut samples = ranges
            .into_iter()
            .map_while(|range| {
                if watch.cancel.is_cancelled() {
                    return None;
                }
                match self.part(range) {
                    Ok(part) => Some(part),
                    Err(e) => {
                        failed = Some(e);
                        None
                    }
                }
            })
            .flatten()
            .filter(|s| query.holds(&Row::of(s), &self.header().schema))
            .map(|s| Sample::clone(&s));
        let analysis = analyzer.analyze(AnalysisInput {
            schema: &self.header().schema,
            fields: &self.header().fields,
            samples: &mut samples,
            shapes,
            parameters,
        });
        drop(samples);
        if watch.cancel.is_cancelled() {
            return error("cancelled", "it was cancelled; nothing was changed");
        }
        // Half of the samples are no basis for an analysis.
        match failed {
            Some(e) => Err(e),
            None => analysis,
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use crate::testing::{create, folder, me};
    use crate::{DataEdit, Dataset, Duplicates, ImportRequest, Purpose, unwatched};

    /// A textured picture; `seed` chooses the scene, `light` how bright it
    /// is.
    fn scene(seed: u32, light: u32) -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::GrayImage::from_fn(96, 64, |x, y| {
            let cell = (x / 8).wrapping_mul(7919) ^ (y / 8).wrapping_mul(104_729) ^ seed;
            let v = cell.wrapping_mul(2_654_435_761) >> 25;
            image::Luma([(v + light) as u8])
        })
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
        bytes.into_inner()
    }

    fn dataset(root: &std::path::Path, files: &[(&str, Vec<u8>)]) -> Dataset {
        let source = root.join("source");
        std::fs::create_dir_all(&source).unwrap();
        for (name, bytes) in files {
            std::fs::write(source.join(name), bytes).unwrap();
        }
        let mut d = create(&root.join("set"));
        let request = ImportRequest {
            source: source.to_string_lossy().into_owned(),
            duplicates: Duplicates::Add,
            ..ImportRequest::default()
        };
        d.import_now(&request, &me()).unwrap();
        d
    }

    fn edit(d: &mut Dataset, edit: DataEdit) {
        d.apply(&edit, &me(), None).unwrap();
    }

    fn place(d: &mut Dataset, n: u64, partition: &str) {
        let samples = (&SampleId::numbered(n)).into();
        let partition = Some(partition.into());
        edit(d, DataEdit::SetPartition { samples, partition });
    }

    fn leaks(d: &Dataset, request: &LeakageRequest) -> LeakageReport {
        let registry = d.registry().clone();
        unwatched(|w| d.draft().leakage(request, Shapes::new(&registry), w)).unwrap()
    }

    #[test]
    fn the_same_and_nearly_the_same_are_told_apart() {
        let root = folder("twins");
        let files = [
            ("a.png", scene(1, 40)),
            ("b.png", scene(2, 40)),
            ("c.png", scene(1, 40)),
            ("d.png", scene(3, 40)),
            // The second picture, a little brighter.
            ("e.png", scene(2, 52)),
        ];
        let mut d = dataset(&root, &files);
        let find = |d: &Dataset| {
            let request = DuplicateRequest {
                near: Some(Nearness::default()),
                ..DuplicateRequest::default()
            };
            unwatched(|w| d.draft().duplicates(&request, w)).unwrap()
        };
        let report = find(&d);
        let ids = |g: &DuplicateGroup| {
            g.samples
                .iter()
                .map(|s| s.number().unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(report.group_count, 2);
        assert_eq!(
            (report.groups[0].tie, ids(&report.groups[0])),
            (Tie::Same, vec![1, 3])
        );
        assert_eq!(
            (report.groups[1].tie, ids(&report.groups[1])),
            (Tie::Near, vec![2, 5])
        );
        assert!(report.groups.iter().all(|g| g.intended.is_none()));
        let pair = vec![SampleId::numbered(2), SampleId::numbered(5)];
        edit(&mut d, DataEdit::MarkRepeats { samples: pair });
        assert!(find(&d).groups[1].intended.is_some());
    }

    #[test]
    fn relations_across_partitions_are_found() {
        let root = folder("leaks");
        let files: Vec<(String, Vec<u8>)> = [1, 2, 1, 3, 4, 5]
            .iter()
            .enumerate()
            .map(|(i, s)| (format!("{i}.png"), scene(*s, 40)))
            .collect();
        let files: Vec<(&str, Vec<u8>)> =
            files.iter().map(|(n, b)| (n.as_str(), b.clone())).collect();
        let mut d = dataset(&root, &files);
        for (n, p) in [
            (1, "train"),
            (2, "train"),
            (3, "test"),
            (4, "train"),
            (5, "test"),
            (6, "validation"),
        ] {
            place(&mut d, n, p);
        }
        let mut request = LeakageRequest::default();
        let report = leaks(&d, &request);
        assert_eq!(report.errors, 1, "{report:?}");
        assert_eq!(report.findings[0].code, "same-image-across-partitions");
        assert_eq!(report.findings[0].samples.len(), 2);
        let pair = |a: u64, b: u64| vec![SampleId::numbered(a), SampleId::numbered(b)];
        let group = DataEdit::SetGroup {
            samples: pair(4, 6).as_slice().into(),
            group: Some("plate 4".into()),
        };
        edit(&mut d, group);
        let camera = DataEdit::SetField {
            samples: pair(2, 5).as_slice().into(),
            field: "camera".into(),
            value: Some("left".into()),
        };
        edit(&mut d, camera);
        request.apart = vec!["field:camera".into()];
        let codes = |r: &LeakageReport| -> Vec<(String, FindingLevel)> {
            r.findings
                .iter()
                .map(|f| (f.code.clone(), f.level))
                .collect()
        };
        use FindingLevel::{Error, Warning};
        let found = codes(&leaks(&d, &request));
        assert_eq!(
            found,
            [
                ("same-value-across-partitions".into(), Error),
                ("same-image-across-partitions".into(), Error),
                ("same-part-across-partitions".into(), Warning),
            ]
        );
        let now = d.draft();
        let query = crate::Condition::partition("test").into();
        unwatched(|w| d.record_use(&now, &query, Purpose::Tuning, "", &me(), w)).unwrap();
        let found = codes(&leaks(&d, &LeakageRequest::default()));
        assert!(found.contains(&("evaluation-data-used-for-development".into(), Error)));
    }
}
