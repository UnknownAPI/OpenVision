//! Finding samples: typed conditions, sorting, grouping, pages.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use ov_core::data::{
    AnnotationSchema, FieldValue, ReviewState, Sample, SampleId, Source, valid_timestamp,
};
use serde::{Deserialize, Serialize};

use crate::files::{Result, error};
use crate::snapshot::{Snapshot, Watch};

/// Rows of one page at most.
pub const MAX_PAGE: u32 = 1000;
/// Conditions of one query at most, nested ones included.
const MAX_CONDITIONS: usize = 200;
/// Groups one page lists at most.
pub const MAX_GROUPS: usize = 1000;

/// What the index keeps of an annotation.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnnotationRow {
    pub class: String,
    pub source: Source,
    pub state: ReviewState,
    /// Whether it is ground truth.
    pub truth: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub score: Option<f64>,
    /// Whether it has a place in the image.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub placed: bool,
    /// The quantity and value of an expected measurement: the one found on
    /// the part, or the nominal one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub measurement: Option<(String, f64)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub text: Option<String>,
}

/// A sample as lists and filters need it: everything but its geometry.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Row {
    pub id: SampleId,
    pub name: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub revision: u64,
    pub width: u32,
    pub height: u32,
    pub images: u32,
    /// The checksum of the first image.
    pub sha256: String,
    /// An image is outside the dataset's folder.
    #[serde(default)]
    pub linked: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub metadata: BTreeMap<String, FieldValue>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub tags: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub partition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub state: Option<ReviewState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub derived_from: Option<SampleId>,
    pub added: String,
    pub origin: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub annotations: Vec<AnnotationRow>,
}

impl Row {
    /// Changed with the fields, so that an old index is made again.
    pub(crate) const LAYOUT: u32 = 1;

    pub fn of(sample: &Sample) -> Self {
        let first = sample.images.first();
        Self {
            id: sample.id.clone(),
            name: sample.name.clone(),
            revision: sample.revision,
            width: first.map_or(0, |i| i.width),
            height: first.map_or(0, |i| i.height),
            images: sample.images.len() as u32,
            sha256: first.map(|i| i.sha256.clone()).unwrap_or_default(),
            linked: sample
                .images
                .iter()
                .any(|i| i.storage != ov_core::data::ImageStorage::Managed),
            metadata: sample.metadata.clone(),
            tags: sample.tags.clone(),
            partition: sample.partition.clone(),
            group: sample.group.clone(),
            state: sample.state,
            derived_from: sample.derived.as_ref().map(|d| d.from.clone()),
            added: sample.added.clone(),
            origin: sample.origin.clone(),
            annotations: sample
                .annotations
                .iter()
                .map(|a| AnnotationRow {
                    class: a.class.clone(),
                    source: a.source,
                    state: a.state,
                    truth: a.is_truth(),
                    score: a.score,
                    placed: a.geometry.is_some(),
                    measurement: a
                        .measurement
                        .as_ref()
                        .and_then(|m| m.value.or(m.nominal).map(|v| (m.quantity.clone(), v))),
                    text: a.text.as_ref().map(|t| t.text.clone()),
                })
                .collect(),
        }
    }

    /// Where the annotation of the sample stands as a whole: what a person
    /// said, or what follows from its annotations.
    pub fn status(&self) -> Status {
        match self.state {
            Some(ReviewState::Accepted) => return Status::Accepted,
            Some(ReviewState::Rejected) => return Status::Rejected,
            Some(ReviewState::NeedsCorrection) => return Status::NeedsCorrection,
            Some(ReviewState::AwaitingReview) => return Status::AwaitingReview,
            Some(ReviewState::Proposed) => return Status::Proposed,
            Some(ReviewState::InProgress) => return Status::InProgress,
            None => {}
        }
        let any = |state| self.annotations.iter().any(|a| a.state == state);
        if self.annotations.is_empty() {
            Status::Unannotated
        } else if any(ReviewState::NeedsCorrection) {
            Status::NeedsCorrection
        } else if any(ReviewState::Proposed) {
            Status::Proposed
        } else if any(ReviewState::AwaitingReview) {
            Status::AwaitingReview
        } else if any(ReviewState::InProgress) {
            Status::InProgress
        } else if any(ReviewState::Accepted) {
            Status::Accepted
        } else {
            Status::Rejected
        }
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Unannotated,
    InProgress,
    Proposed,
    AwaitingReview,
    NeedsCorrection,
    Accepted,
    Rejected,
}

impl Status {
    pub fn name(self) -> &'static str {
        match self {
            Status::Unannotated => "unannotated",
            Status::InProgress => "in_progress",
            Status::Proposed => "proposed",
            Status::AwaitingReview => "awaiting_review",
            Status::NeedsCorrection => "needs_correction",
            Status::Accepted => "accepted",
            Status::Rejected => "rejected",
        }
    }
}

/// What is asked of a metadata value.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "test", rename_all = "snake_case", deny_unknown_fields)]
pub enum ValueTest {
    /// Nothing was recorded.
    Missing,
    /// It was recorded that it is not known.
    Unknown,
    /// A value is there and known.
    Known,
    OneOf {
        values: Vec<FieldValue>,
    },
    /// Numbers, limits included.
    Between {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        minimum: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        maximum: Option<f64>,
    },
    /// Dates, limits included; a date alone stands for the whole day.
    During {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        from: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        to: Option<String>,
    },
    /// Without regard to case.
    Contains {
        text: String,
    },
}

/// Seconds since a fixed day, to compare dates of different zones; with
/// `end`, a date alone stands for its last moment.
pub(crate) fn moment(text: &str, end: bool) -> Option<f64> {
    if !valid_timestamp(text) {
        return None;
    }
    let n = |a: usize, b: usize| text.get(a..b)?.parse::<f64>().ok();
    let (year, month, day) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    // Days of the civil calendar, March first.
    let (y, m) = if month <= 2.0 {
        (year - 1.0, month + 9.0)
    } else {
        (year, month - 3.0)
    };
    let days = 365.0 * y + (y / 4.0).floor() - (y / 100.0).floor()
        + (y / 400.0).floor()
        + ((153.0 * m + 2.0) / 5.0).floor()
        + day
        - 719_468.0;
    if text.len() == 10 {
        return Some(days * 86_400.0 + if end { 86_399.999_999 } else { 0.0 });
    }
    let (time, zone) = match text[19..].find(['Z', 'z', '+', '-']) {
        Some(i) => (&text[17..19 + i], &text[19 + i..]),
        None => (&text[17..], "Z"),
    };
    let offset = match zone.as_bytes().first() {
        Some(sign @ (b'+' | b'-')) => {
            let minutes = zone.get(1..3)?.parse::<f64>().ok()? * 60.0
                + zone.get(4..6)?.parse::<f64>().ok()?;
            if *sign == b'+' { minutes } else { -minutes }
        }
        _ => 0.0,
    };
    Some(
        days * 86_400.0 + n(11, 13)? * 3600.0 + n(14, 16)? * 60.0 + time.parse::<f64>().ok()?
            - offset * 60.0,
    )
}

fn within(value: f64, low: Option<f64>, high: Option<f64>) -> bool {
    low.is_none_or(|l| value >= l) && high.is_none_or(|h| value <= h)
}

fn has(text: &str, part: &str) -> bool {
    text.to_lowercase().contains(&part.to_lowercase())
}

impl ValueTest {
    pub fn holds(&self, value: Option<&FieldValue>) -> bool {
        let known = value.filter(|v| !v.is_unknown());
        match self {
            ValueTest::Missing => value.is_none(),
            ValueTest::Unknown => value.is_some_and(FieldValue::is_unknown),
            ValueTest::Known => known.is_some(),
            ValueTest::OneOf { values } => known.is_some_and(|v| {
                values
                    .iter()
                    .any(|w| w == v || (w.as_f64().is_some() && w.as_f64() == v.as_f64()))
            }),
            ValueTest::Between { minimum, maximum } => known
                .and_then(FieldValue::as_f64)
                .is_some_and(|v| within(v, *minimum, *maximum)),
            ValueTest::During { from, to } => known
                .and_then(FieldValue::as_text)
                .and_then(|t| moment(t, false))
                .is_some_and(|t| {
                    within(
                        t,
                        from.as_deref().and_then(|f| moment(f, false)),
                        to.as_deref().and_then(|f| moment(f, true)),
                    )
                }),
            ValueTest::Contains { text } => known.is_some_and(|v| has(&v.to_string(), text)),
        }
    }

    fn problem(&self) -> Option<String> {
        if let ValueTest::During { from, to } = self {
            return from
                .iter()
                .chain(to)
                .find(|t| !valid_timestamp(t))
                .map(|t| format!("`{t}` is not a date (RFC 3339)"));
        }
        None
    }
}

/// Annotations a condition counts. What is left out does not matter.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnnotationFilter {
    /// A class or one below it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub class: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub state: Option<ReviewState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub truth: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub placed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub minimum_score: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub maximum_score: Option<f64>,
    /// The quantity of an expected measurement, with limits of its value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub quantity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub minimum_value: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub maximum_value: Option<f64>,
    /// Part of a transcription.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub text: Option<String>,
}

impl AnnotationFilter {
    fn holds(&self, a: &AnnotationRow, schema: &AnnotationSchema) -> bool {
        let scored = self.minimum_score.is_some() || self.maximum_score.is_some();
        let measured =
            self.quantity.is_some() || self.minimum_value.is_some() || self.maximum_value.is_some();
        self.class
            .as_ref()
            .is_none_or(|c| is_below(schema, &a.class, c))
            && self.source.is_none_or(|s| s == a.source)
            && self.state.is_none_or(|s| s == a.state)
            && self.truth.is_none_or(|t| t == a.truth)
            && self.placed.is_none_or(|p| p == a.placed)
            && (!scored
                || a.score
                    .is_some_and(|s| within(s, self.minimum_score, self.maximum_score)))
            && (!measured
                || a.measurement.as_ref().is_some_and(|(q, v)| {
                    self.quantity.as_ref().is_none_or(|wanted| wanted == q)
                        && within(*v, self.minimum_value, self.maximum_value)
                }))
            && self
                .text
                .as_ref()
                .is_none_or(|t| a.text.as_ref().is_some_and(|found| has(found, t)))
    }
}

/// Whether a class is `wanted` or one of its descendants.
pub fn is_below(schema: &AnnotationSchema, class: &str, wanted: &str) -> bool {
    let mut at = Some(class);
    // A schema has no cycles; the bound is for one that was not checked.
    for _ in 0..64 {
        match at {
            Some(c) if c == wanted => return true,
            Some(c) => at = schema.class(c).and_then(|c| c.parent.as_deref()),
            None => return false,
        }
    }
    false
}

/// What a sample must fulfil.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case", deny_unknown_fields)]
pub enum Condition {
    /// Every one of them holds.
    All {
        of: Vec<Condition>,
    },
    /// At least one of them holds.
    Any {
        of: Vec<Condition>,
    },
    Not {
        of: Box<Condition>,
    },
    /// In the name, the id, the group, a tag or a transcription.
    Text {
        contains: String,
    },
    Tag {
        tag: String,
    },
    /// `None`: not assigned.
    Partition {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        partition: Option<String>,
    },
    /// The physical thing seen; `None`: not recorded.
    Group {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        group: Option<String>,
    },
    Field {
        field: String,
        value: ValueTest,
    },
    /// The number of annotations of a kind; at least one unless told
    /// otherwise.
    Annotations {
        #[serde(default)]
        filter: AnnotationFilter,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        minimum: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        maximum: Option<u32>,
    },
    Status {
        status: Status,
    },
    /// Pixels of the first image.
    Size {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        minimum_width: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        maximum_width: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        minimum_height: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        maximum_height: Option<u32>,
    },
    /// Added by an import.
    Origin {
        origin: String,
    },
    /// Made from another sample.
    Derived,
    /// In a group of a page that was grouped `by` something; `None`: in
    /// the one of samples without a value.
    Grouped {
        by: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        value: Option<String>,
    },
    /// Samples named one by one: a selection, the mistakes of an
    /// evaluation.
    Listed {
        samples: BTreeSet<SampleId>,
    },
}

/// Which samples. Without a condition: all of them.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Query {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub condition: Option<Condition>,
}

impl From<Condition> for Query {
    fn from(condition: Condition) -> Self {
        Self {
            condition: Some(condition),
        }
    }
}

impl Condition {
    pub fn partition(id: &str) -> Self {
        Condition::Partition {
            partition: Some(id.into()),
        }
    }

    pub fn listed(samples: impl IntoIterator<Item = SampleId>) -> Self {
        Condition::Listed {
            samples: samples.into_iter().collect(),
        }
    }

    pub fn holds(&self, row: &Row, schema: &AnnotationSchema) -> bool {
        match self {
            Condition::All { of } => of.iter().all(|c| c.holds(row, schema)),
            Condition::Any { of } => of.iter().any(|c| c.holds(row, schema)),
            Condition::Not { of } => !of.holds(row, schema),
            Condition::Text { contains } => {
                has(&row.name, contains)
                    || has(row.id.as_str(), contains)
                    || row.group.as_ref().is_some_and(|g| has(g, contains))
                    || row.tags.iter().any(|t| has(t, contains))
                    || row
                        .annotations
                        .iter()
                        .any(|a| a.text.as_ref().is_some_and(|t| has(t, contains)))
            }
            Condition::Tag { tag } => row.tags.contains(tag),
            Condition::Partition { partition } => &row.partition == partition,
            Condition::Group { group } => &row.group == group,
            Condition::Field { field, value } => value.holds(row.metadata.get(field)),
            Condition::Annotations {
                filter,
                minimum,
                maximum,
            } => {
                let n = row
                    .annotations
                    .iter()
                    .filter(|a| filter.holds(a, schema))
                    .count() as u32;
                let least = minimum.unwrap_or(u32::from(maximum.is_none()));
                n >= least && maximum.is_none_or(|m| n <= m)
            }
            Condition::Status { status } => row.status() == *status,
            Condition::Size {
                minimum_width,
                maximum_width,
                minimum_height,
                maximum_height,
            } => {
                minimum_width.is_none_or(|m| row.width >= m)
                    && maximum_width.is_none_or(|m| row.width <= m)
                    && minimum_height.is_none_or(|m| row.height >= m)
                    && maximum_height.is_none_or(|m| row.height <= m)
            }
            Condition::Origin { origin } => &row.origin == origin,
            Condition::Derived => row.derived_from.is_some(),
            Condition::Grouped { by, value } => groups_of(row, by).contains(value),
            Condition::Listed { samples } => samples.contains(&row.id),
        }
    }

    fn count(&self, depth: usize) -> std::result::Result<usize, String> {
        if depth > 20 {
            return Err("conditions are nested more than 20 deep".into());
        }
        Ok(1 + match self {
            Condition::All { of } | Condition::Any { of } => of
                .iter()
                .map(|c| c.count(depth + 1))
                .sum::<std::result::Result<usize, String>>()?,
            Condition::Not { of } => of.count(depth + 1)?,
            Condition::Field { value, .. } => match value.problem() {
                Some(p) => return Err(p),
                None => 0,
            },
            Condition::Grouped { by, .. } => match check_key(by, GROUPS) {
                Err(e) => return Err(e.message),
                Ok(()) => 0,
            },
            _ => 0,
        })
    }
}

impl Query {
    pub fn holds(&self, row: &Row, schema: &AnnotationSchema) -> bool {
        self.condition.as_ref().is_none_or(|c| c.holds(row, schema))
    }

    pub fn check(&self) -> Result<()> {
        let Some(condition) = &self.condition else {
            return Ok(());
        };
        match condition.count(0) {
            Err(m) => error("invalid-query", m),
            Ok(n) if n > MAX_CONDITIONS => error(
                "invalid-query",
                format!("a query has at most {MAX_CONDITIONS} conditions, not {n}"),
            ),
            Ok(_) => Ok(()),
        }
    }

    /// Both conditions.
    pub fn and(self, more: Condition) -> Self {
        match self.condition {
            None => more.into(),
            Some(c) => Condition::All { of: vec![c, more] }.into(),
        }
    }
}

/// What samples are ordered by: `name`, `id`, `added`, `partition`,
/// `group`, `status`, `annotations`, `width`, `height`, `score` (the
/// highest) or a metadata field as `field:exposure`.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sort {
    pub by: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub descending: bool,
}

/// A value to order by. What is missing comes last, in either direction.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Key {
    Number(f64),
    Text(String),
    Missing,
}

impl Key {
    fn compare(&self, other: &Key, descending: bool) -> Ordering {
        let order = match (self, other) {
            (Key::Missing, Key::Missing) => return Ordering::Equal,
            (Key::Missing, _) => return Ordering::Greater,
            (_, Key::Missing) => return Ordering::Less,
            (Key::Number(a), Key::Number(b)) => a.total_cmp(b),
            (Key::Text(a), Key::Text(b)) => natural(a, b),
            (Key::Number(_), Key::Text(_)) => Ordering::Less,
            (Key::Text(_), Key::Number(_)) => Ordering::Greater,
        };
        if descending { order.reverse() } else { order }
    }
}

/// Names in the order people expect: `part 9` before `part 10`.
fn natural(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    let digits = |it: &mut std::iter::Peekable<std::str::Chars<'_>>| {
        let mut text = String::new();
        while let Some(c) = it.next_if(char::is_ascii_digit) {
            text.push(c);
        }
        text
    };
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let (m, n) = (digits(&mut x), digits(&mut y));
                let (m, n) = (m.trim_start_matches('0'), n.trim_start_matches('0'));
                match m.len().cmp(&n.len()).then_with(|| m.cmp(n)) {
                    Ordering::Equal => {}
                    other => return other,
                }
            }
            (Some(c), Some(d)) => {
                match c.to_lowercase().cmp(d.to_lowercase()) {
                    Ordering::Equal => {}
                    other => return other,
                }
                x.next();
                y.next();
            }
        }
    }
}

fn value_key(value: Option<&FieldValue>) -> Key {
    match value {
        None | Some(FieldValue::Unknown { .. }) => Key::Missing,
        Some(v) => match v.as_f64() {
            Some(n) => Key::Number(n),
            None => Key::Text(v.to_string()),
        },
    }
}

pub(crate) fn key(row: &Row, by: &str) -> Key {
    let text = |t: &Option<String>| t.clone().map_or(Key::Missing, Key::Text);
    match by {
        "id" => Key::Number(row.id.number().unwrap_or(0) as f64),
        "name" => Key::Text(row.name.clone()),
        "added" => Key::Text(row.added.clone()),
        "partition" => text(&row.partition),
        "group" => text(&row.group),
        "status" => Key::Number(f64::from(row.status() as u8)),
        "annotations" => Key::Number(row.annotations.len() as f64),
        "width" => Key::Number(f64::from(row.width)),
        "height" => Key::Number(f64::from(row.height)),
        "score" => row
            .annotations
            .iter()
            .filter_map(|a| a.score)
            .reduce(f64::max)
            .map_or(Key::Missing, Key::Number),
        _ => value_key(by.strip_prefix("field:").and_then(|f| row.metadata.get(f))),
    }
}

/// What samples are grouped by beside what they are sorted by.
const GROUPS: &[&str] = &["class", "tag", "origin"];

const SORTS: &[&str] = &[
    "id",
    "name",
    "added",
    "partition",
    "group",
    "status",
    "annotations",
    "width",
    "height",
    "score",
];

pub(crate) fn check_key(by: &str, more: &[&str]) -> Result<()> {
    if by.starts_with("field:") || SORTS.contains(&by) || more.contains(&by) {
        return Ok(());
    }
    error(
        "invalid-query",
        format!(
            "`{by}` is not something samples are ordered or grouped by; use {} or field:<id>",
            SORTS.join(", ")
        ),
    )
}

/// The groups a sample belongs to: one, or with `label` one per class.
pub(crate) fn groups_of(row: &Row, by: &str) -> Vec<Option<String>> {
    let one = |v: Option<String>| vec![v];
    match by {
        "class" => {
            let classes: BTreeSet<&String> = row
                .annotations
                .iter()
                .filter(|a| a.truth)
                .map(|a| &a.class)
                .collect();
            if classes.is_empty() {
                one(None)
            } else {
                classes.into_iter().cloned().map(Some).collect()
            }
        }
        "tag" if row.tags.is_empty() => one(None),
        "tag" => row.tags.iter().cloned().map(Some).collect(),
        "status" => one(Some(row.status().name().into())),
        "origin" => one(Some(row.origin.clone()).filter(|o| !o.is_empty())),
        _ => one(match key(row, by) {
            Key::Missing => None,
            Key::Text(t) => Some(t),
            Key::Number(n) => Some(n.to_string()),
        }),
    }
}

/// Which samples to show, in which order.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageRequest {
    #[serde(default)]
    pub query: Query,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Sort>>", optional))]
    pub sort: Vec<Sort>,
    /// As for sorting, also `class`, `tag` and `origin`. A sample with
    /// several classes or tags is in several groups.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub group_by: Option<String>,
    /// Only the samples of one group: its value, `null` for samples
    /// without one.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "given"
    )]
    #[cfg_attr(feature = "ts", ts(type = "string | null", optional))]
    pub in_group: Option<Option<String>>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub offset: u64,
    /// At most [`MAX_PAGE`]; 100 when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub limit: Option<u32>,
}

/// Tells `null` from nothing.
fn given<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GroupCount {
    /// `None`: samples without a value.
    pub value: Option<String>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples: u64,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Page {
    /// Samples that fulfil the query (and are in the group).
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub total: u64,
    /// Samples there are.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub all: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub offset: u64,
    pub rows: Vec<Row>,
    /// With `group_by`: every group with its samples, at most
    /// [`MAX_GROUPS`].
    pub groups: Vec<GroupCount>,
}

impl Snapshot {
    /// The ids of the samples a query finds, by number.
    pub fn select(&self, query: &Query, watch: &Watch<'_>) -> Result<Vec<SampleId>> {
        query.check()?;
        let mut found = Vec::new();
        self.for_each_row(watch, |row| {
            if query.holds(row, &self.header.schema) {
                found.push(row.id.clone());
            }
            Ok(())
        })?;
        Ok(found)
    }

    /// One page of what a query finds.
    pub fn page(&self, request: &PageRequest, watch: &Watch<'_>) -> Result<Page> {
        request.query.check()?;
        for sort in &request.sort {
            check_key(&sort.by, &[])?;
        }
        if let Some(by) = &request.group_by {
            check_key(by, GROUPS)?;
        }
        let limit = u64::from(request.limit.unwrap_or(100).min(MAX_PAGE));
        let range = request.offset..request.offset.saturating_add(limit);
        let mut page = Page {
            all: self.len(),
            offset: request.offset,
            ..Page::default()
        };
        let mut groups: BTreeMap<Option<String>, u64> = BTreeMap::new();
        let mut keys: Vec<(Vec<Key>, u64)> = Vec::new();
        let mut rows: BTreeMap<u64, Row> = BTreeMap::new();
        self.for_each_row(watch, |row| {
            if !request.query.holds(row, &self.header.schema) {
                return Ok(());
            }
            if let Some(by) = &request.group_by {
                let of = groups_of(row, by);
                let wanted = request.in_group.as_ref().is_none_or(|g| of.contains(g));
                for group in of {
                    *groups.entry(group).or_default() += 1;
                }
                if !wanted {
                    return Ok(());
                }
            }
            if request.sort.is_empty() {
                if range.contains(&page.total) {
                    page.rows.push(row.clone());
                }
            } else {
                let number = row.id.number().unwrap_or(0);
                keys.push((
                    request.sort.iter().map(|s| key(row, &s.by)).collect(),
                    number,
                ));
            }
            page.total += 1;
            Ok(())
        })?;
        if !request.sort.is_empty() {
            keys.sort_by(|(a, m), (b, n)| {
                request
                    .sort
                    .iter()
                    .zip(a.iter().zip(b))
                    .map(|(s, (a, b))| a.compare(b, s.descending))
                    .find(|o| o.is_ne())
                    .unwrap_or_else(|| m.cmp(n))
            });
            for (_, number) in keys
                .iter()
                .skip(usize::try_from(range.start).unwrap_or(usize::MAX))
                .take(limit as usize)
            {
                if let Some(sample) = self.find(*number)? {
                    rows.insert(*number, Row::of(&sample));
                }
                if let Some(row) = rows.get(number) {
                    page.rows.push(row.clone());
                }
            }
        }
        page.groups = groups
            .into_iter()
            .map(|(value, samples)| GroupCount { value, samples })
            .collect();
        page.groups.sort_by(|a, b| match (&a.value, &b.value) {
            (Some(a), Some(b)) => natural(a, b),
            (a, b) => a.is_none().cmp(&b.is_none()),
        });
        page.groups.truncate(MAX_GROUPS);
        Ok(page)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn dates_compare_across_zones() {
        let at = |t| moment(t, false).unwrap();
        assert_eq!(at("2026-03-01T00:30:00+01:00"), at("2026-02-28T23:30:00Z"));
        assert_eq!(at("2024-03-01") - at("2024-02-28"), 2.0 * 86_400.0);
        let day = ValueTest::During {
            from: Some("2026-12-11".into()),
            to: Some("2026-12-11".into()),
        };
        assert!(day.holds(Some(&"2026-12-11T23:59:59.5Z".into())));
        assert!(!day.holds(Some(&"2026-12-12T00:00:00Z".into())));
        assert!(!day.holds(None));
    }

    #[test]
    fn missing_unknown_and_false_are_three_things() {
        let unknown = FieldValue::Unknown {
            unknown: "torn".into(),
        };
        assert!(ValueTest::Missing.holds(None) && !ValueTest::Missing.holds(Some(&unknown)));
        assert!(ValueTest::Unknown.holds(Some(&unknown)) && !ValueTest::Unknown.holds(None));
        assert!(ValueTest::Known.holds(Some(&false.into())));
        assert!(!ValueTest::Known.holds(Some(&unknown)));
        let four = ValueTest::OneOf {
            values: vec![4i64.into()],
        };
        assert!(four.holds(Some(&4.0.into())) && !four.holds(Some(&"4".into())));
    }

    #[test]
    fn names_are_ordered_as_people_count() {
        let mut names = vec!["part 10", "Part 9", "part 009b", "part 1"];
        names.sort_by(|a, b| natural(a, b));
        assert_eq!(names, ["part 1", "Part 9", "part 009b", "part 10"]);
        // Last, whatever the direction.
        assert_eq!(
            Key::Missing.compare(&Key::Number(1.0), true),
            Ordering::Greater
        );
    }
}
