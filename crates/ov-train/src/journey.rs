//! Where the work on a dataset stands, from its pictures to what is looked at
//! again: what is done, what waits, and which samples are meant. It is read
//! from what is there, never kept, so that it cannot say anything else than
//! the dataset does. It recommends an order; it forbids nothing.

use std::collections::BTreeMap;

use ov_core::data::Shapes;
use ov_data::{
    Condition, Dataset, LeakageRequest, PageRequest, PartitionRole, Query, Result, Status as Stand,
    Watch,
};
use ov_eval::{Study, StudyStatus};
use serde::Serialize;

use crate::active::Selection;
use crate::experiment::{Status, Trial};

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum JourneyStep {
    Images,
    Classes,
    Annotate,
    /// Proposals and questions a person decides about.
    Review,
    Divide,
    /// What partitions have in common.
    Leakage,
    Freeze,
    Train,
    Evaluate,
    /// Samples chosen to be annotated next.
    Improve,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Standing {
    Done,
    /// Something waits here.
    Open,
    /// It needs a step before it.
    Later,
    /// Not every dataset needs it.
    Optional,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct JourneyLine {
    pub step: JourneyStep,
    pub standing: Standing,
    /// How many wait, or of what is done how many there are.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub count: u64,
    /// The samples meant, to look at them.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub samples: Option<Query>,
    /// The version, study, experiment or selection meant.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub about: Option<String>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Journey {
    pub steps: Vec<JourneyLine>,
    /// The first step at which something waits.
    pub next: Option<JourneyStep>,
    /// The revision of the draft it is about.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub revision: u64,
}

/// How many samples have each value of a variable; `""`: none.
fn counted(dataset: &Dataset, by: &str, watch: &Watch<'_>) -> Result<BTreeMap<String, u64>> {
    let request = PageRequest {
        group_by: Some(by.to_owned()),
        limit: Some(1),
        ..PageRequest::default()
    };
    let page = dataset.draft().page(&request, watch)?;
    let groups = page.groups.into_iter();
    Ok(groups
        .map(|g| (g.value.unwrap_or_default(), g.samples))
        .collect())
}

pub(crate) fn journey(dataset: &Dataset, shapes: Shapes<'_>, watch: &Watch<'_>) -> Result<Journey> {
    let draft = dataset.draft();
    let header = draft.header();
    let images = draft.len();
    let mut steps: Vec<JourneyLine> = Vec::new();
    let mut add = |step, standing, count, samples: Option<Query>, about: Option<String>| {
        steps.push(JourneyLine {
            step,
            standing,
            count,
            samples,
            about,
        });
    };
    let waits = |count: u64, before: bool| match (before, count) {
        (false, _) => Standing::Later,
        (true, 0) => Standing::Done,
        (true, _) => Standing::Open,
    };
    let any = images > 0;
    let there = |yes: bool| if yes { Standing::Done } else { Standing::Open };

    add(JourneyStep::Images, there(any), images, None, None);
    let classes = header.schema.classes.iter().filter(|c| !c.retired).count() as u64;
    add(
        JourneyStep::Classes,
        there(classes > 0),
        classes,
        None,
        None,
    );

    let status = counted(dataset, "status", watch)?;
    let of = |all: &[Stand]| -> u64 { all.iter().filter_map(|s| status.get(s.name())).sum() };
    let query = |all: &[Stand]| {
        let of = all.iter().map(|s| Condition::Status { status: *s });
        Some(Query::from(Condition::Any { of: of.collect() }))
    };
    let bare = [Stand::Unannotated];
    let left = of(&bare);
    let begun = any && classes > 0;
    add(
        JourneyStep::Annotate,
        waits(left, begun),
        left,
        query(&bare),
        None,
    );
    let asked = [
        Stand::Proposed,
        Stand::AwaitingReview,
        Stand::NeedsCorrection,
    ];
    let open = of(&asked);
    let annotated = begun && left < images;
    add(
        JourneyStep::Review,
        waits(open, annotated),
        open,
        query(&asked),
        None,
    );

    let partitions = counted(dataset, "partition", watch)?;
    let without = partitions.get("").copied().unwrap_or(0);
    let role = |role: PartitionRole| {
        let mut all = header.partitions.iter().filter(|p| p.role == role);
        all.any(|p| partitions.get(&p.id).is_some_and(|n| *n > 0))
    };
    let alone = Some(Query::from(Condition::Partition { partition: None }));
    add(
        JourneyStep::Divide,
        waits(without, any),
        without,
        alone,
        None,
    );
    let divided = partitions.keys().filter(|p| !p.is_empty()).count() > 1;
    let shared = if divided {
        let report = draft.leakage(&LeakageRequest::default(), shapes, watch)?;
        report.errors
    } else {
        0
    };
    add(
        JourneyStep::Leakage,
        waits(shared, divided),
        shared,
        None,
        None,
    );

    let newest = dataset.versions().last().map(|v| v.id.clone());
    let frozen = !dataset.changed();
    let standing = match (annotated, frozen) {
        (_, true) => Standing::Done,
        (true, false) => Standing::Open,
        (false, false) => Standing::Later,
    };
    let versions = dataset.versions().len() as u64;
    add(
        JourneyStep::Freeze,
        standing,
        versions,
        None,
        newest.clone(),
    );

    // What was made of the version that holds now.
    let current = |version: &str| newest.as_deref() == Some(version);
    let trials = Trial::list(dataset);
    let trained = trials.iter().filter(|t| {
        current(&t.experiment.definition.data.version)
            && t.state()
                .is_ok_and(|s| matches!(s.status, Status::Completed | Status::Exported))
    });
    let trained = trained.count() as u64;
    let standing = match (&newest, trained) {
        (None, _) => Standing::Later,
        (Some(_), 0) => Standing::Optional,
        _ => Standing::Done,
    };
    let learns = role(PartitionRole::Training);
    let standing = if standing == Standing::Optional && !learns {
        Standing::Later
    } else {
        standing
    };
    add(JourneyStep::Train, standing, trained, None, newest.clone());

    let (studies, _) = Study::list(dataset)?;
    let done = studies
        .iter()
        .filter(|s| s.status == StudyStatus::Completed && current(&s.definition.version));
    let done = done.count() as u64;
    let standing = match (&newest, done) {
        (None, _) => Standing::Later,
        (Some(_), n) => there(n > 0),
    };
    add(JourneyStep::Evaluate, standing, done, None, newest.clone());

    let chosen = Selection::list(dataset).into_iter();
    let chosen = chosen.map(|s| s.line(dataset)).filter(|s| s.open > 0);
    let waiting = chosen.max_by(|a, b| a.id.cmp(&b.id));
    let (standing, count, about) = match waiting {
        Some(s) => (Standing::Open, u64::from(s.open), Some(s.id)),
        None if studies.is_empty() => (Standing::Later, 0, None),
        None => (Standing::Optional, 0, None),
    };
    add(JourneyStep::Improve, standing, count, None, about);

    let next = steps.iter().find(|s| s.standing == Standing::Open);
    Ok(Journey {
        next: next.map(|s| s.step),
        steps,
        revision: dataset.revision(),
    })
}
