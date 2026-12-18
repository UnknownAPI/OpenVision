//! Freezing, verifying and comparing versions.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::data::{AnnotationId, ImageStorage, ImportProblem, Sample, SampleId, Shapes};
use serde::{Deserialize, Serialize};

use crate::check::CheckRequest;
use crate::files::{Result, digest, error, read};
use crate::manifest::{Author, VersionRecord};
use crate::snapshot::{Snapshot, Watch};
use crate::store::Dataset;

/// Problems or samples a report lists; more are counted.
const LISTED: usize = 1000;

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FreezeRequest {
    /// What the version is, for people.
    pub message: String,
    /// Freeze although the checks found errors. They are in the version's
    /// message then.
    #[serde(default)]
    pub allow_errors: bool,
    /// Copy linked images into the dataset first, so that the version does
    /// not depend on files somebody can change.
    #[serde(default)]
    pub manage_images: bool,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct IntegrityReport {
    pub version: Option<String>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples: u64,
    /// Different images checked.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub images: u64,
    /// Of these, files outside the dataset.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub linked: u64,
    /// Images that somebody changed, lost or damaged; the place is the
    /// sample.
    pub problems: Vec<ImportProblem>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub problem_count: u64,
}

/// What changed about a sample.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SampleDifference {
    pub sample: SampleId,
    pub name: String,
    /// `name`, `images`, `metadata.exposure`, `tags`, `partition`, `group`,
    /// `state`.
    pub changed: Vec<String>,
    pub annotations_added: Vec<AnnotationId>,
    pub annotations_removed: Vec<AnnotationId>,
    pub annotations_changed: Vec<AnnotationId>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Comparison {
    /// `None`: the draft.
    pub from: Option<String>,
    pub to: Option<String>,
    /// What changed about the dataset itself: `schema`, `fields` …
    pub header: Vec<String>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub unchanged: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub added_count: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub removed_count: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub changed_count: u64,
    /// The first thousand of each.
    pub added: Vec<SampleId>,
    pub removed: Vec<SampleId>,
    pub changed: Vec<SampleDifference>,
    /// Samples by partition before and after, where the numbers differ.
    pub partitions: BTreeMap<String, (u64, u64)>,
    /// Annotations that are ground truth by class, where the numbers
    /// differ.
    pub classes: BTreeMap<String, (u64, u64)>,
}

/// How a sample became another one; `None`: it did not.
pub(crate) fn difference(a: &Sample, b: &Sample) -> Option<SampleDifference> {
    let mut d = SampleDifference {
        sample: b.id.clone(),
        name: b.name.clone(),
        ..SampleDifference::default()
    };
    let mut say = |what: &str, differs: bool| {
        if differs {
            d.changed.push(what.to_owned());
        }
    };
    say("name", a.name != b.name);
    say("images", a.images != b.images || a.resources != b.resources);
    say("tags", a.tags != b.tags);
    say("partition", a.partition != b.partition);
    say("group", a.group != b.group);
    say("state", a.state != b.state);
    say("derived", a.derived != b.derived);
    let fields: BTreeSet<&String> = a.metadata.keys().chain(b.metadata.keys()).collect();
    for field in fields {
        say(
            &format!("metadata.{field}"),
            a.metadata.get(field) != b.metadata.get(field),
        );
    }
    for old in &a.annotations {
        match b.annotation(&old.id) {
            None => d.annotations_removed.push(old.id.clone()),
            Some(new) if new != old => d.annotations_changed.push(old.id.clone()),
            Some(_) => {}
        }
    }
    for new in &b.annotations {
        if a.annotation(&new.id).is_none() {
            d.annotations_added.push(new.id.clone());
        }
    }
    let same = d.changed.is_empty()
        && d.annotations_added.is_empty()
        && d.annotations_removed.is_empty()
        && d.annotations_changed.is_empty();
    (!same).then_some(d)
}

impl Snapshot {
    /// Looks at every image of the samples: whether it is there and is
    /// still bit by bit what was recorded.
    pub fn verify(&self, watch: &Watch<'_>) -> Result<IntegrityReport> {
        let mut report = IntegrityReport {
            version: self.version().map(Into::into),
            ..IntegrityReport::default()
        };
        // An image two samples share is read once; a linked one per path.
        let mut seen = BTreeSet::new();
        self.for_each(watch, |sample| {
            report.samples += 1;
            let say = |report: &mut IntegrityReport, e: ov_core::data::DataError| {
                report.problem_count += 1;
                if report.problems.len() < LISTED {
                    report.problems.push(ImportProblem::new(
                        &e.code,
                        ov_core::data::FindingLevel::Error,
                        sample.id.as_str(),
                        e.message,
                    ));
                }
            };
            for image in &sample.images {
                watch.step(report.samples, self.len())?;
                let link = match &image.storage {
                    ImageStorage::Managed => None,
                    ImageStorage::Linked { path } => Some(path.clone()),
                };
                if !seen.insert((image.sha256.clone(), link.clone())) {
                    continue;
                }
                report.images += 1;
                report.linked += u64::from(link.is_some());
                if let Err(e) = self.reader().verify_image(image) {
                    say(&mut report, e);
                }
            }
            for resource in &sample.resources {
                if let Err(e) = self
                    .reader()
                    .objects()
                    .read(&resource.sha256, &resource.extension)
                {
                    say(&mut report, e);
                }
            }
            Ok(())
        })?;
        Ok(report)
    }

    /// What became of this snapshot's samples in another one of the same
    /// dataset.
    pub fn compare(&self, to: &Snapshot, watch: &Watch<'_>) -> Result<Comparison> {
        let mut c = Comparison {
            from: self.version().map(Into::into),
            to: to.version().map(Into::into),
            ..Comparison::default()
        };
        let (a, b) = (self.header(), to.header());
        for (name, differs) in [
            ("name", a.name != b.name),
            ("description", a.description != b.description),
            ("license", a.license != b.license),
            ("owner", a.owner != b.owner),
            ("source", a.source != b.source),
            ("attribution", a.attribution != b.attribution),
            ("schema", a.schema != b.schema),
            ("fields", a.fields != b.fields),
            ("partitions", a.partitions != b.partitions),
            ("repeats", a.repeats != b.repeats),
        ] {
            if differs {
                c.header.push(name.into());
            }
        }
        let count = |map: &mut BTreeMap<String, (u64, u64)>, key: &str, after: bool| {
            let entry = map.entry(key.to_owned()).or_default();
            if after {
                entry.1 += 1;
            } else {
                entry.0 += 1;
            }
        };
        for (snapshot, after) in [(self, false), (to, true)] {
            snapshot.for_each_row(watch, |row| {
                let partition = row.partition.as_deref().unwrap_or("");
                count(&mut c.partitions, partition, after);
                for a in row.annotations.iter().filter(|a| a.truth) {
                    count(&mut c.classes, &a.class, after);
                }
                Ok(())
            })?;
        }
        let mut ranges: BTreeSet<u64> = self.ranges().into_iter().collect();
        ranges.extend(to.ranges());
        let total = ranges.len() as u64;
        for (i, range) in ranges.into_iter().enumerate() {
            watch.step(i as u64, total)?;
            // Parts that are stored once for both are equal unread.
            if let Some(samples) = self.shared(to, range) {
                c.unchanged += samples;
                continue;
            }
            let (old, new) = (self.part(range)?, to.part(range)?);
            let old: BTreeMap<&SampleId, _> = old.iter().map(|s| (&s.id, s)).collect();
            let new: BTreeMap<&SampleId, _> = new.iter().map(|s| (&s.id, s)).collect();
            for (id, a) in &old {
                match new.get(id) {
                    None => {
                        c.removed_count += 1;
                        if c.removed.len() < LISTED {
                            c.removed.push((*id).clone());
                        }
                    }
                    Some(b) => match difference(a, b) {
                        None => c.unchanged += 1,
                        Some(d) => {
                            c.changed_count += 1;
                            if c.changed.len() < LISTED {
                                c.changed.push(d);
                            }
                        }
                    },
                }
            }
            for id in new.keys() {
                if !old.contains_key(id) {
                    c.added_count += 1;
                    if c.added.len() < LISTED {
                        c.added.push((*id).clone());
                    }
                }
            }
        }
        c.partitions.retain(|_, (a, b)| a != b);
        c.classes.retain(|_, (a, b)| a != b);
        Ok(c)
    }
}

impl Dataset {
    /// Makes the draft an immutable version, after the checks and after
    /// looking at every linked image.
    pub fn freeze(
        &mut self,
        request: &FreezeRequest,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<VersionRecord> {
        if request.message.trim().is_empty() {
            return error("invalid-name", "say what the version is");
        }
        let registry = self.registry().clone();
        let report = self
            .draft()
            .check(&CheckRequest::default(), Shapes::new(&registry), watch)?;
        let mut message = request.message.trim().to_owned();
        if report.errors > 0 {
            let first = report
                .findings
                .first()
                .map(|f| {
                    let of = f
                        .samples
                        .first()
                        .map(|s| format!("{s}: "))
                        .unwrap_or_default();
                    format!("{of}{}", f.message)
                })
                .unwrap_or_default();
            if !request.allow_errors {
                return error(
                    "invalid-annotations",
                    format!(
                        "the checks found {} errors ({first}); correct them or freeze \
                         explicitly with them",
                        report.errors
                    ),
                );
            }
            message.push_str(&format!(" [frozen with {} errors]", report.errors));
        }
        if request.manage_images {
            self.manage_images(by, watch)?;
        }
        // Managed images were checked when they were written; a file
        // outside can have changed since.
        let mut linked = Vec::new();
        self.draft().for_each_row(watch, |row| {
            if row.linked {
                linked.push(row.id.clone());
            }
            Ok(())
        })?;
        let draft = self.draft();
        for (i, id) in linked.iter().enumerate() {
            watch.step(i as u64, linked.len() as u64)?;
            for image in &draft.get(id)?.images {
                if image.storage != ImageStorage::Managed {
                    draft.reader().verify_image(image)?;
                }
            }
        }
        self.seal(&message, by, watch)
    }

    /// Copies linked images into the dataset.
    pub fn manage_images(&mut self, by: &Author, watch: &Watch<'_>) -> Result<u64> {
        let draft = self.draft();
        let mut tx = self.begin(by);
        let mut linked = Vec::new();
        draft.for_each_row(watch, |row| {
            if row.linked {
                linked.push(row.id.clone());
            }
            Ok(())
        })?;
        for (i, id) in linked.iter().enumerate() {
            watch.step(i as u64, linked.len() as u64)?;
            for image in &mut tx.sample(id)?.images {
                if image.storage == ImageStorage::Managed {
                    continue;
                }
                let bytes = read(&draft.reader().image_file(image)?)?;
                if digest(&bytes) != image.sha256 {
                    draft.reader().verify_image(image)?;
                }
                draft
                    .reader()
                    .objects()
                    .write(&image.sha256, &image.extension, &bytes)?;
                image.storage = ImageStorage::Managed;
            }
        }
        // Not a change of what a sample shows, so locked partitions allow it.
        self.commit(tx, format!("copy {} linked images", linked.len()))?;
        Ok(linked.len() as u64)
    }
}
