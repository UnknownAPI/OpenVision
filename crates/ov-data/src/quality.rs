//! What a dataset is made of, and what goes together in it.
//!
//! A table of variables — metadata, image values, annotations — is
//! summarised, compared between groups, and used for the plainest question
//! of all: can the label be told without looking at the defect? When it
//! can, a model may learn just that. The analysis shows associations with
//! their counts and uncertainty; it never says what causes what.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::data::{
    Acceptance, ClassRole, FieldValue, Finding, FindingLevel, ImageRef, Sample, SampleId, Shapes,
};
use ov_metrics::Metric;
use ov_metrics::statistics::{
    BootstrapInterval, BootstrapOptions, Rng, Summary, chi_square_independence, cliffs_delta,
    cluster_bootstrap, cramers_v, one_way_anova, summarise,
};
use serde::{Deserialize, Serialize};

use crate::features::IMAGE_VALUES;
use crate::files::{Result, error};
use crate::query::{Query, Row, groups_of};
use crate::snapshot::{Snapshot, Watch};

/// Bins of a histogram.
const BINS: usize = 24;
/// Values of a category that are listed; the others are counted together.
const MAX_CATEGORIES: usize = 50;

/// What samples are compared by.
///
/// - `label`: the class said of the whole sample; `acceptance`: whether
///   that class is accepted; `class:<id>`: whether it has an annotation of
///   the class;
/// - `partition`, `status`, `origin`, `tag:<tag>`, `field:<id>`;
/// - `size`, `width`, `height`, `aspect`, and `image:<value>` for the values
///   of [`IMAGE_VALUES`];
/// - `annotations`, `area`, `area_x`, `area_y`: number, share of the image
///   and centre of what is annotated in it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Variable {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub unit: String,
    /// It says something about the annotations, so that it cannot explain
    /// a label without looking at the part.
    pub annotated: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Cell {
    Number(f64),
    Text(String),
    /// Nothing is recorded.
    Missing,
    /// It is recorded that it is not known.
    Unknown,
}

impl Cell {
    fn known(&self) -> bool {
        matches!(self, Cell::Number(_) | Cell::Text(_))
    }

    fn text(&self) -> Option<String> {
        match self {
            Cell::Number(n) => Some(n.to_string()),
            Cell::Text(t) => Some(t.clone()),
            _ => None,
        }
    }
}

/// Samples by variables.
pub(crate) struct Table {
    pub samples: Vec<SampleId>,
    /// The sample's part, or the sample itself: what resampling draws and
    /// cross-validation keeps together.
    pub units: Vec<String>,
    pub variables: Vec<Variable>,
    /// One column per variable.
    pub cells: Vec<Vec<Cell>>,
    pub unreadable: u64,
}

impl Table {
    pub fn column(&self, id: &str) -> Option<&Vec<Cell>> {
        let at = self.variables.iter().position(|v| v.id == id)?;
        self.cells.get(at)
    }

    fn numeric(&self, at: usize) -> bool {
        let mut any = false;
        for cell in &self.cells[at] {
            match cell {
                Cell::Text(_) => return false,
                Cell::Number(_) => any = true,
                _ => {}
            }
        }
        any
    }
}

impl Snapshot {
    /// Every variable there is, for lists to choose from.
    pub fn variables(&self) -> Vec<Variable> {
        let plain = |id: &str, name: &str| Variable {
            id: id.into(),
            name: name.into(),
            ..Variable::default()
        };
        let noted = |id: &str, name: &str| Variable {
            annotated: true,
            ..plain(id, name)
        };
        let header = self.header();
        let mut all = vec![
            noted("label", "Label"),
            noted("acceptance", "Accepted or not"),
        ];
        all.extend(
            header
                .schema
                .classes
                .iter()
                .filter(|c| c.role != ClassRole::Label)
                .map(|c| noted(&format!("class:{}", c.id), &format!("Has {}", c.name))),
        );
        all.extend([
            plain("partition", "Partition"),
            noted("status", "Review status"),
            plain("origin", "Import"),
            plain("size", "Image size"),
            plain("aspect", "Aspect ratio"),
        ]);
        all.extend(header.fields.iter().map(|f| Variable {
            unit: f.unit.clone().unwrap_or_default(),
            ..plain(&format!("field:{}", f.id), &f.name)
        }));
        all.extend(
            IMAGE_VALUES
                .iter()
                .map(|(id, name, _)| plain(&format!("image:{id}"), name)),
        );
        all.extend([
            noted("annotations", "Annotations in the image"),
            noted("area", "Annotated share of the image"),
            noted("area_x", "Centre of annotations, x"),
            noted("area_y", "Centre of annotations, y"),
        ]);
        all
    }

    fn named(&self, id: &str) -> Result<Variable> {
        if let Some(v) = self.variables().into_iter().find(|v| v.id == id) {
            return Ok(v);
        }
        match id {
            "width" | "height" => Ok(Variable {
                id: id.into(),
                name: format!("Image {id}"),
                unit: "px".into(),
                annotated: false,
            }),
            _ if id.starts_with("tag:") => Ok(Variable {
                id: id.into(),
                name: format!("Tag {}", &id[4..]),
                ..Variable::default()
            }),
            _ => error("unknown-variable", format!("there is no variable `{id}`")),
        }
    }

    pub(crate) fn table(
        &self,
        query: &Query,
        ids: &[String],
        shapes: Shapes<'_>,
        watch: &Watch<'_>,
    ) -> Result<Table> {
        query.check()?;
        let variables = ids
            .iter()
            .map(|id| self.named(id))
            .collect::<Result<Vec<_>>>()?;
        let schema = &self.header().schema;
        let placed = ids.iter().any(|i| i.starts_with("area"));
        let mut table = Table {
            samples: Vec::new(),
            units: Vec::new(),
            cells: vec![Vec::new(); variables.len()],
            variables,
            unreadable: 0,
        };
        let mut images: Vec<Option<ImageRef>> = Vec::new();
        self.for_each(watch, |sample| {
            let row = Row::of(sample);
            if !query.holds(&row, schema) {
                return Ok(());
            }
            let covered = if placed {
                Some(area(sample, self, shapes))
            } else {
                None
            };
            for (id, column) in ids.iter().zip(&mut table.cells) {
                column.push(cell(id, &row, covered.as_ref(), self));
            }
            table
                .units
                .push(row.group.clone().unwrap_or_else(|| format!("#{}", row.id)));
            table.samples.push(row.id);
            images.push(sample.images.first().cloned());
            Ok(())
        })?;
        if ids.iter().any(|i| i.starts_with("image:")) {
            let all: Vec<ImageRef> = images.iter().flatten().cloned().collect();
            let features = self.features(&all, watch)?;
            table.unreadable = features.failed.len() as u64;
            for (id, column) in ids.iter().zip(&mut table.cells) {
                let Some(value) = id.strip_prefix("image:") else {
                    continue;
                };
                for (cell, image) in column.iter_mut().zip(&images) {
                    let found = image
                        .as_ref()
                        .and_then(|i| features.all.get(&i.sha256))
                        .and_then(|f| f.values.get(value));
                    *cell = found.map_or(Cell::Missing, |v| Cell::Number(*v));
                }
            }
        }
        Ok(table)
    }
}

/// Share of the image that confirmed annotations cover, and their centre.
fn area(sample: &Sample, snapshot: &Snapshot, shapes: Shapes<'_>) -> Option<[f64; 3]> {
    let image = sample.images.first()?;
    let schema = &snapshot.header().schema;
    let mut whole: Option<ov_core::Mask> = None;
    for a in sample.truth().filter(|a| a.image.is_none()) {
        if schema.class(&a.class).map(|c| c.role) == Some(ClassRole::Ignore) {
            continue;
        }
        let Some(mask) = a
            .geometry
            .as_ref()
            .and_then(|g| shapes.mask(g, image.width, image.height).ok())
        else {
            continue;
        };
        whole = match whole {
            None => Some(mask),
            Some(w) => w.combine(&mask, ov_core::MaskOp::Union).ok(),
        };
    }
    let mask = whole.filter(|m| !m.is_empty())?;
    let (mut x, mut y) = (0.0, 0.0);
    for s in mask.spans() {
        let n = f64::from(s.end - s.start);
        x += n * f64::from(s.start + s.end) / 2.0;
        y += n * (f64::from(s.row) + 0.5);
    }
    let n = mask.area() as f64;
    let (w, h) = (f64::from(image.width), f64::from(image.height));
    Some([n / (w * h), x / n / w, y / n / h])
}

fn cell(id: &str, row: &Row, area: Option<&Option<[f64; 3]>>, snapshot: &Snapshot) -> Cell {
    let schema = &snapshot.header().schema;
    let text = |t: Option<String>| t.map_or(Cell::Missing, Cell::Text);
    let bit = |v: bool| Cell::Text(if v { "yes" } else { "no" }.into());
    let labels = || -> BTreeSet<&str> {
        row.annotations
            .iter()
            .filter(|a| a.truth && schema.class(&a.class).map(|c| c.role) == Some(ClassRole::Label))
            .map(|a| a.class.as_str())
            .collect()
    };
    let part = |i: usize| match area {
        Some(Some(a)) => Cell::Number(a[i]),
        _ => Cell::Missing,
    };
    match id {
        "label" => {
            let all: Vec<&str> = labels().into_iter().collect();
            text((!all.is_empty()).then(|| all.join("+")))
        }
        "acceptance" => {
            let all: BTreeSet<Acceptance> = labels()
                .into_iter()
                .filter_map(|c| schema.class(c))
                .map(|c| c.acceptance)
                .collect();
            // One reason to reject is enough.
            if all.contains(&Acceptance::Reject) {
                Cell::Text("reject".into())
            } else if all.len() == 1 && all.contains(&Acceptance::Accept) {
                Cell::Text("accept".into())
            } else {
                Cell::Missing
            }
        }
        "width" => Cell::Number(f64::from(row.width)),
        "height" => Cell::Number(f64::from(row.height)),
        "size" => Cell::Text(format!("{} × {}", row.width, row.height)),
        "aspect" if row.height > 0 => Cell::Number(f64::from(row.width) / f64::from(row.height)),
        "annotations" => Cell::Number(
            row.annotations
                .iter()
                .filter(|a| a.truth && a.placed)
                .count() as f64,
        ),
        "area" => match area {
            Some(Some(a)) => Cell::Number(a[0]),
            _ => Cell::Number(0.0),
        },
        "area_x" => part(1),
        "area_y" => part(2),
        "partition" | "status" | "origin" => text(groups_of(row, id).remove(0)),
        _ => {
            if let Some(class) = id.strip_prefix("class:") {
                bit(row.annotations.iter().any(|a| a.truth && a.class == class))
            } else if let Some(tag) = id.strip_prefix("tag:") {
                bit(row.tags.contains(tag))
            } else if let Some(field) = id.strip_prefix("field:") {
                match row.metadata.get(field) {
                    None => Cell::Missing,
                    Some(FieldValue::Unknown { .. }) => Cell::Unknown,
                    Some(v) => v
                        .as_f64()
                        .map_or_else(|| Cell::Text(v.to_string()), Cell::Number),
                }
            } else {
                Cell::Missing
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Distributions

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct DistributionRequest {
    pub query: Query,
    /// The variables to describe; those that say how the images were made
    /// and labelled when left out.
    pub variables: Vec<String>,
    /// Describe them for every value of this variable: `label`,
    /// `partition`, `field:camera`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub by: Option<String>,
}

/// A variable among the samples of one group.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Distribution {
    /// The group's value; `None`: all samples.
    pub group: Option<String>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub count: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub missing: u64,
    /// Recorded as unknown.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub unknown: u64,
    /// Of numbers.
    pub summary: Option<Summary>,
    /// Samples per bin of the variable's `edges`.
    #[cfg_attr(feature = "ts", ts(type = "Array<number>"))]
    pub histogram: Vec<u64>,
    /// Samples per value of the variable's `values`; the last one counts
    /// those that are not listed, when there are any.
    #[cfg_attr(feature = "ts", ts(type = "Array<number>"))]
    pub counts: Vec<u64>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct VariableReport {
    pub variable: Variable,
    /// Of numbers: limits of the histogram's bins, one more than bins.
    pub edges: Vec<f64>,
    /// Of categories: the values, most frequent first.
    pub values: Vec<String>,
    /// All samples, then each group.
    pub groups: Vec<Distribution>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ClassCount {
    pub class: String,
    /// Samples with a confirmed annotation of the class, and how many
    /// annotations there are.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub annotations: u64,
    /// Per partition; `""`: unassigned.
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub partitions: BTreeMap<String, u64>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct QualityReport {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples: u64,
    /// Parts, as far as they are recorded.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub units: u64,
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub partitions: BTreeMap<String, u64>,
    pub classes: Vec<ClassCount>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub unlabelled: u64,
    /// Samples without any confirmed annotation.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub unannotated: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub unreadable: u64,
    pub variables: Vec<VariableReport>,
    pub findings: Vec<Finding>,
}

fn described(table: &Table, at: usize, groups: &BTreeMap<String, Vec<usize>>) -> VariableReport {
    let column = &table.cells[at];
    let mut report = VariableReport {
        variable: table.variables[at].clone(),
        ..VariableReport::default()
    };
    let numeric = table.numeric(at);
    if numeric {
        let values = column.iter().filter_map(|c| match c {
            Cell::Number(n) => Some(*n),
            _ => None,
        });
        let (low, high) = values.fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| {
            (l.min(v), h.max(v))
        });
        let width = if high > low { high - low } else { 1.0 };
        report.edges = (0..=BINS)
            .map(|i| low + width * i as f64 / BINS as f64)
            .collect();
    } else {
        let mut counts: BTreeMap<String, u64> = BTreeMap::new();
        for text in column.iter().filter_map(Cell::text) {
            *counts.entry(text).or_default() += 1;
        }
        let mut all: Vec<(String, u64)> = counts.into_iter().collect();
        all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        report.values = all.into_iter().take(MAX_CATEGORIES).map(|v| v.0).collect();
    }
    let place: BTreeMap<&String, usize> = report
        .values
        .iter()
        .enumerate()
        .map(|(i, v)| (v, i))
        .collect();
    let everything: Vec<usize> = (0..column.len()).collect();
    let mut all = vec![(None, &everything)];
    all.extend(groups.iter().map(|(g, members)| (Some(g.clone()), members)));
    for (group, members) in all {
        let mut d = Distribution {
            group,
            ..Distribution::default()
        };
        let mut numbers = Vec::new();
        if numeric {
            d.histogram = vec![0; BINS];
        } else {
            d.counts = vec![0; report.values.len()];
        }
        let mut others = 0;
        for i in members {
            match &column[*i] {
                Cell::Missing => d.missing += 1,
                Cell::Unknown => d.unknown += 1,
                Cell::Number(n) if numeric => {
                    d.count += 1;
                    let (low, high) = (report.edges[0], report.edges[BINS]);
                    let bin = ((n - low) / (high - low) * BINS as f64) as usize;
                    d.histogram[bin.min(BINS - 1)] += 1;
                    numbers.push(*n);
                }
                known => {
                    d.count += 1;
                    match known.text().and_then(|t| place.get(&t).copied()) {
                        Some(p) => d.counts[p] += 1,
                        None => others += 1,
                    }
                }
            }
        }
        if others > 0 {
            d.counts.push(others);
        }
        if numeric {
            d.summary = summarise(&numbers).ok();
        }
        report.groups.push(d);
    }
    report
}

impl Snapshot {
    /// What the samples are, and what is missing.
    pub fn quality(
        &self,
        request: &DistributionRequest,
        shapes: Shapes<'_>,
        watch: &Watch<'_>,
    ) -> Result<QualityReport> {
        let chosen: Vec<String> = if request.variables.is_empty() {
            self.variables()
                .into_iter()
                .map(|v| v.id)
                .filter(|id| !id.starts_with("class:") && id != "acceptance" && id != "status")
                .collect()
        } else {
            request.variables.clone()
        };
        let mut ids = chosen.clone();
        let by = request.by.clone();
        if let Some(by) = by.as_ref().filter(|by| !ids.contains(by)) {
            ids.push(by.clone());
        }
        let table = self.table(&request.query, &ids, shapes, watch)?;
        let mut report = QualityReport {
            samples: table.samples.len() as u64,
            units: table.units.iter().collect::<BTreeSet<_>>().len() as u64,
            unreadable: table.unreadable,
            ..QualityReport::default()
        };
        let schema = &self.header().schema;
        let mut classes: BTreeMap<&str, ClassCount> = schema
            .classes
            .iter()
            .map(|c| {
                let count = ClassCount {
                    class: c.id.clone(),
                    ..ClassCount::default()
                };
                (c.id.as_str(), count)
            })
            .collect();
        self.for_each_row(watch, |row| {
            if !request.query.holds(row, schema) {
                return Ok(());
            }
            let partition = row.partition.clone().unwrap_or_default();
            *report.partitions.entry(partition.clone()).or_default() += 1;
            let mut seen = BTreeSet::new();
            let mut labelled = false;
            for a in row.annotations.iter().filter(|a| a.truth) {
                labelled |= schema.class(&a.class).map(|c| c.role) == Some(ClassRole::Label);
                if let Some(count) = classes.get_mut(a.class.as_str()) {
                    count.annotations += 1;
                    if seen.insert(&a.class) {
                        count.samples += 1;
                        *count.partitions.entry(partition.clone()).or_default() += 1;
                    }
                }
            }
            report.unlabelled += u64::from(!labelled);
            report.unannotated += u64::from(!row.annotations.iter().any(|a| a.truth));
            Ok(())
        })?;
        report.classes = classes.into_values().collect();
        let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        if let Some(column) = by.as_ref().and_then(|by| table.column(by)) {
            for (i, cell) in column.iter().enumerate() {
                let value = match cell {
                    Cell::Missing => "(missing)".into(),
                    Cell::Unknown => "(unknown)".into(),
                    known => known.text().unwrap_or_default(),
                };
                groups.entry(value).or_default().push(i);
            }
            if groups.len() > MAX_CATEGORIES {
                return error(
                    "too-many-groups",
                    format!(
                        "`{}` has {} values; compare by something with at most {MAX_CATEGORIES}",
                        by.unwrap_or_default(),
                        groups.len()
                    ),
                );
            }
        }
        for at in 0..chosen.len() {
            report.variables.push(described(&table, at, &groups));
        }
        self.notable(&table, &mut report);
        Ok(report)
    }

    /// Points a person should look at, each with its numbers.
    fn notable(&self, table: &Table, report: &mut QualityReport) {
        let mut findings = Vec::new();
        let mut say = |code: &str, level, message: String, samples: Vec<SampleId>| {
            findings.push(Finding {
                samples,
                ..Finding::new(code, level, message)
            });
        };
        let schema = &self.header().schema;
        let n = report.samples;
        if n == 0 {
            return;
        }
        if schema.labels().next().is_some() && report.unlabelled > 0 {
            say(
                "missing-labels",
                FindingLevel::Info,
                format!("{} of {n} samples have no label", report.unlabelled),
                Vec::new(),
            );
        }
        let labels: Vec<&ClassCount> = report
            .classes
            .iter()
            .filter(|c| {
                c.samples > 0 && schema.class(&c.class).map(|d| d.role) == Some(ClassRole::Label)
            })
            .collect();
        if let (Some(most), Some(least)) = (
            labels.iter().max_by_key(|c| c.samples),
            labels.iter().min_by_key(|c| c.samples),
        ) {
            if most.samples >= 10 * least.samples {
                say(
                    "class-imbalance",
                    FindingLevel::Info,
                    format!(
                        "`{}` has {} samples and `{}` only {}: look at each class on its own, \
                         overall accuracy says little",
                        most.class, most.samples, least.class, least.samples
                    ),
                    Vec::new(),
                );
            }
        }
        for (i, variable) in report.variables.iter().enumerate() {
            let all = &variable.groups[0];
            let id = &variable.variable.id;
            if id.starts_with("field:") && all.missing > 0 && all.count > 0 {
                say(
                    "missing-metadata",
                    FindingLevel::Info,
                    format!(
                        "`{}` is not recorded for {} of {n} samples",
                        variable.variable.name, all.missing
                    ),
                    Vec::new(),
                );
            }
            if id == "size" && variable.values.len() > 1 {
                say(
                    "mixed-image-sizes",
                    FindingLevel::Info,
                    format!(
                        "images have {} different sizes, most often {}",
                        variable.values.len(),
                        variable.values[0]
                    ),
                    Vec::new(),
                );
            }
            if !matches!(
                id.as_str(),
                "image:brightness" | "image:contrast" | "image:sharpness"
            ) {
                continue;
            }
            // Far from the others by the spread of the middle half, which
            // the outliers themselves do not widen.
            let Some(summary) = &all.summary else {
                continue;
            };
            let (Some(q1), Some(q3)) = (
                summary.lower_quartile.value(),
                summary.upper_quartile.value(),
            ) else {
                continue;
            };
            let reach = 3.0 * (q3 - q1);
            if all.count < 20 || reach <= 0.0 {
                continue;
            }
            let odd: Vec<SampleId> = table.cells[i]
                .iter()
                .zip(&table.samples)
                .filter(|(c, _)| matches!(c, Cell::Number(v) if *v < q1 - reach || *v > q3 + reach))
                .map(|(_, id)| id.clone())
                .collect();
            if !odd.is_empty() {
                say(
                    "unusual-images",
                    FindingLevel::Warning,
                    format!(
                        "{} of {} images have an unusual {} (more than three interquartile \
                         ranges from the middle half)",
                        odd.len(),
                        all.count,
                        variable.variable.name.to_lowercase()
                    ),
                    odd.into_iter().take(100).collect(),
                );
            }
        }
        report.findings = findings;
    }
}

// ---------------------------------------------------------------------------
// Associations

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct AssociationRequest {
    pub query: Query,
    /// What might be told from the other variables: `acceptance`, `label`,
    /// `class:<id>`, `partition`.
    pub target: String,
    /// What it might be told from; everything that says nothing about the
    /// annotations when left out.
    pub factors: Vec<String>,
    /// Parts of the cross-validation.
    pub folds: u32,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub seed: u64,
    /// Draws of the bootstrap.
    pub resamples: u32,
}

impl Default for AssociationRequest {
    fn default() -> Self {
        Self {
            query: Query::default(),
            target: "acceptance".into(),
            factors: Vec::new(),
            folds: 5,
            seed: 0,
            resamples: 1000,
        }
    }
}

/// How one variable goes together with the target.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Association {
    pub variable: Variable,
    pub numeric: bool,
    /// Samples with both values.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub count: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub missing: u64,
    /// The measure: `eta_squared` (share of the variance of the numbers
    /// that the target's values explain) or `cramers_v` (0: independent, 1:
    /// one follows from the other; corrected for small samples).
    pub measure: String,
    pub effect: Metric,
    /// Of the analysis of variance or the chi-square test: how likely such
    /// an effect is when there is none. Many variables are looked at, and
    /// images of one part are no independent samples: read it as a hint.
    pub p_value: Metric,
    /// For numbers and a target with two values: how often a value of the
    /// first is above one of the second, minus the reverse.
    pub cliffs_delta: Option<Metric>,
    /// How well the target is told from this variable alone, on samples the
    /// rule was not made with.
    pub predicted: Option<Predicted>,
}

/// Balanced accuracy of a small decision tree, cross-validated.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Predicted {
    /// Mean of the recalls of the target's values; guessing gives
    /// `chance`.
    pub balanced_accuracy: BootstrapInterval,
    pub chance: f64,
    /// Samples of the rarest value of the target.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub rarest: u64,
    /// The rules made from all samples, for reading.
    pub rules: Vec<String>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AssociationReport {
    pub request: AssociationRequest,
    /// Samples whose target is known, per value.
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub classes: BTreeMap<String, u64>,
    /// Samples whose target is not known; they are left out.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub undecided: u64,
    /// Strongest first.
    pub associations: Vec<Association>,
    /// From all variables together.
    pub together: Option<Predicted>,
    pub findings: Vec<Finding>,
    pub notes: Vec<String>,
}

/// A question a rule asks.
#[derive(Clone, Debug)]
enum Test {
    AtMost(f64),
    Is(String),
    Missing,
}

impl Test {
    fn holds(&self, cell: &Cell) -> bool {
        match (self, cell) {
            (Test::AtMost(limit), Cell::Number(v)) => v <= limit,
            (Test::Is(text), Cell::Text(t)) => t == text,
            (Test::Missing, c) => !c.known(),
            _ => false,
        }
    }
}

/// A small tree of yes-or-no questions: the simplest thing that can learn.
enum Tree {
    Leaf(usize),
    Ask {
        column: usize,
        test: Test,
        yes: Box<Tree>,
        no: Box<Tree>,
    },
}

struct Learner<'a> {
    columns: &'a [&'a [Cell]],
    target: &'a [usize],
    classes: usize,
    least: usize,
}

impl Learner<'_> {
    fn weights(&self, members: &[usize]) -> Vec<f64> {
        let mut counts = vec![0.0; self.classes];
        for i in members {
            counts[self.target[*i]] += 1.0;
        }
        counts
    }

    /// Weighted impurity: every class counts the same, however rare.
    fn impurity(counts: &[f64], class_weight: &[f64]) -> (f64, f64) {
        let w: Vec<f64> = counts
            .iter()
            .zip(class_weight)
            .map(|(c, w)| c * w)
            .collect();
        let sum: f64 = w.iter().sum();
        if sum <= 0.0 {
            return (0.0, 0.0);
        }
        (sum, 1.0 - w.iter().map(|v| (v / sum).powi(2)).sum::<f64>())
    }

    fn grow(&self, members: &[usize], class_weight: &[f64], depth: usize) -> Tree {
        let counts = self.weights(members);
        let (weight, impurity) = Self::impurity(&counts, class_weight);
        let mut leaf = 0;
        for c in 0..self.classes {
            if counts[c] * class_weight[c] > counts[leaf] * class_weight[leaf] + 1e-12 {
                leaf = c;
            }
        }
        if depth == 0 || impurity < 1e-9 || members.len() < 2 * self.least {
            return Tree::Leaf(leaf);
        }
        let mut best: Option<(f64, usize, Test)> = None;
        for (at, column) in self.columns.iter().enumerate() {
            let mut offer = |yes: &[f64], test: Test| {
                let no: Vec<f64> = counts.iter().zip(yes).map(|(a, b)| a - b).collect();
                let size = |c: &[f64]| c.iter().sum::<f64>() as usize;
                if size(yes) < self.least || size(&no) < self.least {
                    return;
                }
                let (wy, iy) = Self::impurity(yes, class_weight);
                let (wn, inn) = Self::impurity(&no, class_weight);
                let gain = impurity - (wy * iy + wn * inn) / weight;
                if gain > best.as_ref().map_or(1e-9, |b| b.0 + 1e-12) {
                    best = Some((gain, at, test));
                }
            };
            let mut numbers: Vec<(f64, usize)> = Vec::new();
            let mut texts: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
            let mut missing = vec![0.0; self.classes];
            for i in members {
                let class = self.target[*i];
                match &column[*i] {
                    Cell::Number(v) => numbers.push((*v, class)),
                    Cell::Text(t) => {
                        texts.entry(t).or_insert_with(|| vec![0.0; self.classes])[class] += 1.0;
                    }
                    _ => missing[class] += 1.0,
                }
            }
            for (text, yes) in texts {
                offer(&yes, Test::Is(text.to_owned()));
            }
            offer(&missing, Test::Missing);
            numbers.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut yes = vec![0.0; self.classes];
            for pair in numbers.windows(2) {
                yes[pair[0].1] += 1.0;
                if pair[0].0 < pair[1].0 {
                    offer(&yes, Test::AtMost((pair[0].0 + pair[1].0) / 2.0));
                }
            }
        }
        let Some((_, column, test)) = best else {
            return Tree::Leaf(leaf);
        };
        let (yes, no): (Vec<usize>, Vec<usize>) = members
            .iter()
            .partition(|i| test.holds(&self.columns[column][**i]));
        Tree::Ask {
            yes: Box::new(self.grow(&yes, class_weight, depth - 1)),
            no: Box::new(self.grow(&no, class_weight, depth - 1)),
            column,
            test,
        }
    }

    fn learn(&self, members: &[usize], depth: usize) -> Tree {
        let weight: Vec<f64> = self
            .weights(members)
            .iter()
            .map(|n| if *n > 0.0 { 1.0 / n } else { 0.0 })
            .collect();
        self.grow(members, &weight, depth)
    }
}

impl Tree {
    fn answer(&self, columns: &[&[Cell]], i: usize) -> usize {
        match self {
            Tree::Leaf(class) => *class,
            Tree::Ask {
                column,
                test,
                yes,
                no,
            } => if test.holds(&columns[*column][i]) {
                yes
            } else {
                no
            }
            .answer(columns, i),
        }
    }

    fn rules(&self, names: &[&Variable], classes: &[String], path: &str, out: &mut Vec<String>) {
        match self {
            Tree::Leaf(class) => {
                let when = if path.is_empty() { "always" } else { path };
                out.push(format!("{when}: {}", classes[*class]));
            }
            Tree::Ask {
                column,
                test,
                yes,
                no,
            } => {
                let name = &names[*column].name;
                let (y, n) = match test {
                    Test::AtMost(v) => {
                        let v = (v * 1e4).round() / 1e4;
                        (format!("{name} ≤ {v}"), format!("{name} > {v}"))
                    }
                    Test::Is(t) => (format!("{name} is {t}"), format!("{name} is not {t}")),
                    Test::Missing => (
                        format!("{name} is not recorded"),
                        format!("{name} is recorded"),
                    ),
                };
                let and = |q: String| {
                    if path.is_empty() {
                        q
                    } else {
                        format!("{path} and {q}")
                    }
                };
                yes.rules(names, classes, &and(y), out);
                no.rules(names, classes, &and(n), out);
            }
        }
    }
}

fn balanced(target: &[usize], answers: &[usize], classes: usize, drawn: &[usize]) -> Metric {
    let (mut right, mut all) = (vec![0.0; classes], vec![0.0; classes]);
    for i in drawn {
        all[target[*i]] += 1.0;
        right[target[*i]] += f64::from(u8::from(answers[*i] == target[*i]));
    }
    if all.contains(&0.0) {
        return Metric::undefined(ov_metrics::reason::NO_POSITIVES);
    }
    Metric::Value(right.iter().zip(&all).map(|(r, n)| r / n).sum::<f64>() / classes as f64)
}

struct Question<'a> {
    table: &'a Table,
    /// Rows of the table whose target is known.
    rows: Vec<usize>,
    target: Vec<usize>,
    classes: Vec<String>,
    /// The rows of each unit, as places in `rows`.
    units: Vec<Vec<usize>>,
    fold: Vec<usize>,
    request: &'a AssociationRequest,
}

impl Question<'_> {
    /// How well the target is told from some columns on unseen units.
    fn predict(&self, columns: &[usize], depth: usize) -> Result<Option<Predicted>> {
        let mut counts = vec![0u64; self.classes.len()];
        for c in &self.target {
            counts[*c] += 1;
        }
        let rarest = counts.iter().copied().min().unwrap_or(0);
        let folds = self.request.folds as usize;
        if self.classes.len() < 2 || (rarest as usize) < folds {
            return Ok(None);
        }
        let cells: Vec<Vec<Cell>> = columns
            .iter()
            .map(|c| {
                self.rows
                    .iter()
                    .map(|r| self.table.cells[*c][*r].clone())
                    .collect()
            })
            .collect();
        let cells: Vec<&[Cell]> = cells.iter().map(Vec::as_slice).collect();
        let learner = Learner {
            columns: &cells,
            target: &self.target,
            classes: self.classes.len(),
            least: (self.rows.len() / 100).max(3),
        };
        let mut answers = vec![0; self.rows.len()];
        for fold in 0..folds {
            let (held, rest): (Vec<usize>, Vec<usize>) =
                (0..self.rows.len()).partition(|i| self.fold[*i] == fold);
            let tree = learner.learn(&rest, depth);
            for i in held {
                answers[i] = tree.answer(&cells, i);
            }
        }
        let options = BootstrapOptions {
            resamples: self.request.resamples.max(1),
            seed: self.request.seed,
            ..BootstrapOptions::default()
        };
        let classes = self.classes.len();
        let interval = cluster_bootstrap(&self.units, &options, |drawn| {
            balanced(&self.target, &answers, classes, drawn)
        })
        .map_err(metrics)?;
        let everything: Vec<usize> = (0..self.rows.len()).collect();
        let names: Vec<&Variable> = columns.iter().map(|c| &self.table.variables[*c]).collect();
        let mut rules = Vec::new();
        learner
            .learn(&everything, depth)
            .rules(&names, &self.classes, "", &mut rules);
        Ok(Some(Predicted {
            balanced_accuracy: interval,
            chance: 1.0 / classes as f64,
            rarest,
            rules,
        }))
    }

    fn associate(&self, at: usize) -> Result<Association> {
        let numeric = self.table.numeric(at);
        let column = &self.table.cells[at];
        let known: Vec<(usize, &Cell)> = self
            .rows
            .iter()
            .zip(&self.target)
            .map(|(r, t)| (*t, &column[*r]))
            .filter(|(_, c)| c.known())
            .collect();
        let mut delta = None;
        let (measure, effect, p_value) = if numeric {
            let mut groups = vec![Vec::new(); self.classes.len()];
            for (t, cell) in &known {
                if let Cell::Number(v) = cell {
                    groups[*t].push(*v);
                }
            }
            if let [a, b] = &groups[..] {
                delta = Some(cliffs_delta(a, b).map_err(metrics)?);
            }
            let anova = one_way_anova(&groups).map_err(metrics)?;
            ("eta_squared", anova.eta_squared, anova.p_value)
        } else {
            let mut table: BTreeMap<String, Vec<u64>> = BTreeMap::new();
            for (t, cell) in &known {
                if let Some(text) = cell.text() {
                    table
                        .entry(text)
                        .or_insert_with(|| vec![0; self.classes.len()])[*t] += 1;
                }
            }
            let counts: Vec<Vec<u64>> = table.into_values().collect();
            let p = chi_square_independence(&counts).map_err(metrics)?.p_value;
            ("cramers_v", cramers_v(&counts, true).map_err(metrics)?, p)
        };
        Ok(Association {
            variable: self.table.variables[at].clone(),
            numeric,
            count: known.len() as u64,
            missing: (self.rows.len() - known.len()) as u64,
            measure: measure.into(),
            effect,
            p_value,
            cliffs_delta: delta,
            predicted: self.predict(&[at], 2)?,
        })
    }
}

pub(crate) fn metrics(e: ov_metrics::MetricsError) -> ov_core::data::DataError {
    ov_core::data::DataError::new("metric-failed", e.to_string())
}

impl Snapshot {
    /// What goes together with a label, partition or class, and how well it
    /// could be told from that alone.
    pub fn associations(
        &self,
        request: &AssociationRequest,
        shapes: Shapes<'_>,
        watch: &Watch<'_>,
    ) -> Result<AssociationReport> {
        if !(2..=50).contains(&request.folds) {
            return error("invalid-parameter", "between 2 and 50 folds");
        }
        let target = self.named(&request.target)?;
        let mut ids = if request.factors.is_empty() {
            self.variables()
                .into_iter()
                .filter(|v| !v.annotated && v.id != target.id)
                .map(|v| v.id)
                .collect()
        } else {
            request.factors.clone()
        };
        if ids.contains(&target.id) {
            return error(
                "invalid-parameter",
                format!("`{}` is told from itself", target.id),
            );
        }
        ids.push(target.id.clone());
        let table = self.table(&request.query, &ids, shapes, watch)?;
        let last = ids.len() - 1;
        let (mut rows, mut values) = (Vec::new(), Vec::new());
        for (i, cell) in table.cells[last].iter().enumerate() {
            if let Some(text) = cell.text() {
                rows.push(i);
                values.push(text);
            }
        }
        let mut classes: BTreeMap<String, u64> = BTreeMap::new();
        for v in &values {
            *classes.entry(v.clone()).or_default() += 1;
        }
        if classes.len() > MAX_CATEGORIES {
            return error(
                "too-many-groups",
                format!(
                    "`{}` has {} values; this compares at most {MAX_CATEGORIES}",
                    target.id,
                    classes.len()
                ),
            );
        }
        let names: Vec<String> = classes.keys().cloned().collect();
        let target_at: Vec<usize> = values
            .iter()
            .map(|v| names.iter().position(|n| n == v).unwrap_or(0))
            .collect();
        let mut units: BTreeMap<&String, Vec<usize>> = BTreeMap::new();
        for (i, r) in rows.iter().enumerate() {
            units.entry(&table.units[*r]).or_default().push(i);
        }
        // Units with their rarest class first, dealt out one after the
        // other, so that every fold has some of each class.
        let mut rng = Rng::new(request.seed);
        let mut order: Vec<(&Vec<usize>, usize)> = units
            .values()
            .map(|members| {
                let rare = members
                    .iter()
                    .map(|i| target_at[*i])
                    .min_by_key(|c| classes[&names[*c]])
                    .unwrap_or(0);
                (members, rare)
            })
            .collect();
        for i in (1..order.len()).rev() {
            order.swap(i, rng.below(i + 1));
        }
        order.sort_by_key(|(_, rare)| *rare);
        let mut fold = vec![0; rows.len()];
        for (k, (members, _)) in order.iter().enumerate() {
            for i in *members {
                fold[*i] = k % request.folds as usize;
            }
        }
        let question = Question {
            units: units.values().cloned().collect(),
            table: &table,
            rows,
            target: target_at,
            classes: names.clone(),
            fold,
            request,
        };
        let mut report = AssociationReport {
            request: request.clone(),
            undecided: (table.samples.len() - question.rows.len()) as u64,
            associations: Vec::new(),
            together: None,
            findings: Vec::new(),
            notes: vec![
                "Associations are not causes: what goes together with a label may have made it, \
                 follow from it, or come with it because of how the data was collected."
                    .into(),
            ],
            classes,
        };
        if names.len() < 2 {
            report.notes.push(format!(
                "`{}` does not vary among these samples: there is nothing to compare",
                target.id
            ));
            return Ok(report);
        }
        for (at, column) in table.cells.iter().enumerate().take(last) {
            watch.step(at as u64, last as u64)?;
            // A variable that is the same everywhere explains nothing.
            if question
                .rows
                .windows(2)
                .all(|w| column[w[0]] == column[w[1]])
            {
                continue;
            }
            report.associations.push(question.associate(at)?);
        }
        let all: Vec<usize> = (0..last).collect();
        report.together = question.predict(&all, 3)?;
        if report.together.is_none() {
            report.notes.push(format!(
                "too few samples of the rarest value for {} folds: how well it could be told is \
                 not estimated",
                request.folds
            ));
        }
        let strength = |a: &Association| {
            let told = a
                .predicted
                .as_ref()
                .and_then(|p| Some(p.balanced_accuracy.estimate.value()? - p.chance));
            (told.unwrap_or(0.0), a.effect.value().unwrap_or(0.0))
        };
        report.associations.sort_by(|a, b| {
            let (x, y) = (strength(a), strength(b));
            y.0.total_cmp(&x.0).then_with(|| y.1.total_cmp(&x.1))
        });
        for a in &report.associations {
            let Some(p) = &a.predicted else { continue };
            let (Some(value), Some(low), Some(high)) = (
                p.balanced_accuracy.estimate.value(),
                p.balanced_accuracy.lower.value(),
                p.balanced_accuracy.upper.value(),
            ) else {
                continue;
            };
            // Clearly above guessing, and by enough to matter.
            if low > p.chance && value >= p.chance + 0.15 * (1.0 - p.chance) {
                report.findings.push(Finding::new(
                    "possible-confounder",
                    FindingLevel::Warning,
                    format!(
                        "{} can be told from {} alone with a balanced accuracy of {value:.2} \
                         (95 % interval {low:.2} to {high:.2}, guessing {:.2}): a model may learn \
                         this instead of the defect. Compare results within equal values of it",
                        target.name,
                        a.variable.name.to_lowercase(),
                        p.chance
                    ),
                ));
            }
        }
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use crate::testing::{add, create, folder, me, rectangle, scratch};
    use crate::{DataEdit, Dataset, unwatched};

    fn label(d: &mut Dataset, ids: &[SampleId], class: &str) {
        let edit = DataEdit::Label {
            samples: ids.into(),
            class: class.into(),
            present: true,
        };
        d.apply(&edit, &me(), None).unwrap();
    }

    fn set(d: &mut Dataset, ids: &[SampleId], field: &str, value: FieldValue) {
        let edit = DataEdit::SetField {
            samples: ids.into(),
            field: field.into(),
            value: Some(value),
        };
        d.apply(&edit, &me(), None).unwrap();
    }

    fn associations(d: &Dataset, request: &AssociationRequest) -> AssociationReport {
        let registry = d.registry().clone();
        unwatched(|w| d.draft().associations(request, Shapes::new(&registry), w)).unwrap()
    }

    /// 60 good and 40 bad samples; the camera agrees with the label except
    /// for `off` of each, the exposure does not care.
    fn confounded(root: &std::path::Path, off: usize) -> Dataset {
        let mut d = create(root);
        let ids = add(&mut d, 100);
        label(&mut d, &ids[..60], "good");
        label(&mut d, &ids[60..], "bad");
        let (mut left, mut right) = (ids[..60 - off].to_vec(), ids[60 + off..].to_vec());
        right.extend_from_slice(&ids[60 - off..60]);
        left.extend_from_slice(&ids[60..60 + off]);
        set(&mut d, &left, "camera", "left".into());
        set(&mut d, &right, "camera", "right".into());
        for (i, id) in ids.iter().enumerate() {
            let v = FieldValue::Number(((i * 37) % 100) as f64);
            set(&mut d, std::slice::from_ref(id), "exposure", v);
        }
        d
    }

    #[test]
    fn a_camera_that_gives_the_label_away_is_found() {
        let root = folder("confounded");
        let d = confounded(&root, 6);
        let request = AssociationRequest {
            factors: vec!["field:exposure".into(), "field:camera".into()],
            ..AssociationRequest::default()
        };
        let report = associations(&d, &request);
        assert_eq!(report.classes["reject"], 40);
        let camera = &report.associations[0];
        assert_eq!(camera.variable.id, "field:camera");
        // 54 of 60 and 34 of 40 are where the rule puts them.
        let told = camera.predicted.as_ref().unwrap();
        let value = told.balanced_accuracy.estimate.value().unwrap();
        assert!(
            (value - (54.0 / 60.0 + 34.0 / 40.0) / 2.0).abs() < 1e-9,
            "{value}"
        );
        assert!(told.balanced_accuracy.lower.value().unwrap() > 0.75);
        assert_eq!(
            told.rules,
            ["Camera is left: accept", "Camera is not left: reject"]
        );
        assert_eq!(report.findings.len(), 1);
        let exposure = &report.associations[1];
        assert!(exposure.effect.value().unwrap() < 0.05);
        let value = exposure.predicted.as_ref().unwrap();
        let interval = &value.balanced_accuracy;
        assert!(interval.lower.value().unwrap() < 0.55, "{interval:?}");
        // The same request gives the same report.
        assert_eq!(associations(&d, &request), report);
    }

    #[test]
    fn nothing_is_claimed_from_too_little() {
        let root = folder("little");
        let mut d = create(&root);
        let ids = add(&mut d, 12);
        label(&mut d, &ids[..9], "good");
        let request = AssociationRequest {
            factors: vec!["image:brightness".into()],
            ..AssociationRequest::default()
        };
        let one = associations(&d, &request);
        assert!(one.associations.is_empty() && one.notes.len() == 2);
        label(&mut d, &ids[9..], "bad");
        let few = associations(&d, &request);
        assert_eq!(few.associations[0].predicted, None);
        assert!(few.findings.is_empty());
        // The images get brighter one by one, so the effect itself is there.
        assert_eq!(few.associations[0].cliffs_delta, Some(Metric::Value(-1.0)));
    }

    #[test]
    fn shots_of_one_part_are_not_counted_as_evidence_twice() {
        let root = folder("shots");
        let mut d = create(&root);
        let ids = add(&mut d, 60);
        // Six parts of ten shots; every part has its own exposure.
        for (i, shots) in ids.chunks(10).enumerate() {
            label(&mut d, shots, if i < 3 { "good" } else { "bad" });
            let group = DataEdit::SetGroup {
                samples: shots.into(),
                group: Some(format!("part {i}")),
            };
            d.apply(&group, &me(), None).unwrap();
            let v = FieldValue::Number([5.0, 1.0, 9.0, 3.0, 7.0, 2.0][i]);
            set(&mut d, shots, "exposure", v);
        }
        let request = AssociationRequest {
            factors: vec!["field:exposure".into()],
            folds: 3,
            ..AssociationRequest::default()
        };
        let report = associations(&d, &request);
        let p = report.associations[0].predicted.as_ref().unwrap();
        // With shots in both training and test it would look perfect.
        assert!(
            p.balanced_accuracy.estimate.value().unwrap() < 0.75,
            "{p:?}"
        );
        assert_eq!(p.balanced_accuracy.units, 6);
        assert!(report.findings.is_empty());
    }

    #[test]
    fn a_dataset_is_described_with_what_is_missing() {
        let root = folder("described");
        let mut d = create(&root);
        let ids = add(&mut d, 40);
        label(&mut d, &ids[..30], "good");
        label(&mut d, &ids[30..32], "bad");
        set(&mut d, &ids[..10], "camera", "left".into());
        let unknown = FieldValue::Unknown {
            unknown: "lost".into(),
        };
        set(&mut d, &ids[10..15], "camera", unknown);
        // A quarter of the image, its centre at (25, 60) of 100 × 80.
        let edit = DataEdit::Annotate {
            sample: ids[30].clone(),
            annotations: vec![scratch(rectangle(25.0, 60.0, 50.0, 40.0))],
        };
        d.apply(&edit, &me(), None).unwrap();
        let registry = d.registry().clone();
        let request = DistributionRequest {
            by: Some("label".into()),
            variables: [
                "field:camera",
                "area",
                "area_x",
                "area_y",
                "image:brightness",
            ]
            .map(String::from)
            .into(),
            ..DistributionRequest::default()
        };
        let q = unwatched(|w| d.draft().quality(&request, Shapes::new(&registry), w)).unwrap();
        assert_eq!((q.samples, q.unlabelled, q.unannotated), (40, 8, 8));
        let camera = &q.variables[0].groups[0];
        assert_eq!((camera.count, camera.unknown, camera.missing), (10, 5, 25));
        let groups: Vec<&str> = q.variables[0]
            .groups
            .iter()
            .filter_map(|g| g.group.as_deref())
            .collect();
        assert_eq!(groups, ["(missing)", "bad", "good"]);
        let highest = |i: usize| {
            let s = q.variables[i].groups[0].summary.as_ref().unwrap();
            s.maximum.value().unwrap()
        };
        assert_eq!((highest(1), highest(2), highest(3)), (0.25, 0.25, 0.75));
        let light = &q.variables[4];
        assert_eq!(light.edges.len(), light.groups[0].histogram.len() + 1);
        assert_eq!(light.groups[0].histogram.iter().sum::<u64>(), 40);
        let codes: Vec<&str> = q.findings.iter().map(|f| f.code.as_str()).collect();
        assert_eq!(
            codes,
            ["missing-labels", "class-imbalance", "missing-metadata"]
        );
        let bad = q.classes.iter().find(|c| c.class == "scratch").unwrap();
        assert_eq!((bad.samples, bad.annotations), (1, 1));
    }
}
