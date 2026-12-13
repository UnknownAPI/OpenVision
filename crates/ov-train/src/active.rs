//! Choosing which samples a person looks at next (ADR 0072).
//!
//! A selection says who may be chosen, why each one was, and which model
//! said what. It is written down in `experiments/selections/s0001.json` of
//! the dataset and never changes afterwards, but for what people decide
//! about its samples. Reviewing happens where annotations are made; whether
//! a sample is done is read from the dataset.
//!
//! Samples of locked partitions are never chosen, nor those of a test
//! partition: whoever annotates a sample because a model finds it hard has
//! begun to develop with it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ov_core::data::{DataError, Parameters, ResourceLink, Sample, SampleId};
use ov_core::selection::{Predicted, ScoredClass, SelectionCandidate, SelectorDescription};
use ov_core::{Registry, Value};
use ov_data::{
    Author, Condition, DataEdit, Dataset, Existing, Nearness, OutputRule, PartitionRole,
    PreparedWorkflow, ProposeRequest, Query, Result, Row, RunHost, Snapshot, Status, Target,
    ValueRule, VectorDistance, VectorSource, Watch, WorkflowSetup, WorkflowSource, digest, error,
    now, pretty, read_json, replace,
};
use ov_eval::service::WorkflowUse;
use ov_eval::{Predictions, ResultFilter, ResultRequest, Study};
use serde::{Deserialize, Serialize};

use crate::experiment::store;
use crate::models::Candidate;

/// The folder with the selections, among the experiments.
pub const SELECTIONS: &str = "selections";
const FORMAT: &str = "openvision.review-selection";
const FORMAT_VERSION: u32 = 1;
/// The most samples one selection chooses.
pub const MOST_CHOSEN: u32 = 1000;
/// How many samples are looked at unless told otherwise.
const USUAL_POPULATION: u32 = 2000;
/// Rounds of the grouping; it has long settled by then.
const ROUNDS: usize = 30;
/// Similar samples shown with a chosen one.
const SIMILAR: usize = 4;

/// Whose predictions are read: a model of the dataset, or a workflow.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "from", rename_all = "snake_case", deny_unknown_fields)]
pub enum Asked {
    /// `m0001`, with what its task usually says.
    Model { model: String },
    Workflow {
        path: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<WorkflowSetup>", optional))]
        setup: WorkflowSetup,
        /// What becomes of its outputs: annotations with scores.
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<OutputRule>>", optional))]
        outputs: Vec<OutputRule>,
        /// An output that is a number; of an image, the mean of its pixels.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        number: Option<ValueRule>,
    },
}

/// Where the vectors of the pictures come from.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Space {
    pub vectors: VectorSource,
    /// The workflow whose output is the vector.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub workflow: Option<WorkflowUse>,
    pub distance: VectorDistance,
}

/// How chosen samples are kept from being all alike.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Spread {
    /// Each one is the farthest from those chosen before and from what is
    /// annotated (greedy k-centre).
    Farthest,
    /// The pictures are grouped (k-means), and every group gives its best
    /// rated one, or the one nearest to its centre.
    Groups,
}

/// Only samples a study has such results of: what a model got wrong.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HardExamples {
    pub study: String,
    /// One of them is enough.
    pub results: Vec<ResultFilter>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
    pub level: u32,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelectRequest {
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub name: String,
    /// Among which samples; all of the draft when left out.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<Query>", optional))]
    pub query: Query,
    /// How many are chosen.
    pub budget: u32,
    /// The selector that rates them (`openvision.margin`); at random when
    /// left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub by: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts",
        ts(as = "Option<BTreeMap<String, ov_core::data::FieldValue>>", optional)
    )]
    pub parameters: Parameters,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub asked: Option<Asked>,
    /// A second one, to see where they disagree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub second: Option<Asked>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub spread: Option<Spread>,
    /// With a selector and `spread`: it chooses among this many times the
    /// budget of the best rated ones.
    #[serde(default = "pool")]
    #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
    pub pool: u32,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<Space>", optional))]
    pub space: Space,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub hard: Option<HardExamples>,
    /// Pictures this alike count as one; of them one is chosen, and none
    /// when such a one is annotated already.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<Nearness>", optional))]
    pub near: Nearness,
    /// Choose nearly the same pictures, too.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub repeats: bool,
    /// Samples that are annotated may be chosen, too. They are with `hard`.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub annotated: bool,
    /// Decides between equals, and whom a random choice meets.
    #[serde(default = "one")]
    #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
    pub seed: u64,
    /// The most samples that are looked at, drawn at random from more.
    #[serde(default = "population")]
    #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
    pub population: u32,
}

fn one() -> u64 {
    1
}

fn pool() -> u32 {
    5
}

fn population() -> u32 {
    USUAL_POPULATION
}

/// Whom a selection could choose from.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Population {
    /// The query finds.
    pub found: u32,
    /// In locked partitions: never chosen.
    pub locked: u32,
    /// In test partitions: never chosen.
    pub test: u32,
    /// Annotated already.
    pub annotated: u32,
    /// More than are looked at.
    pub not_looked_at: u32,
    /// Without what the selector needs, or the model failed on them.
    pub unrated: u32,
    /// Left out because they look nearly the same as a chosen one.
    pub alike: u32,
    /// Left out because they look nearly the same as an annotated one.
    pub alike_annotated: u32,
    /// Could be chosen.
    pub eligible: u32,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Chosen {
    pub sample: SampleId,
    /// What the selector gave it; higher is sooner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub rating: Option<f64>,
    /// Its place among all that were rated, from 1.
    pub place: u32,
    pub why: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub predicted: Option<Predicted>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub second: Option<Predicted>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub number: Option<f64>,
    /// Nearly the same pictures that were left out for it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SampleId>>", optional))]
    pub alike: Vec<SampleId>,
    /// The nearest samples, annotated or not.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SampleId>>", optional))]
    pub similar: Vec<SampleId>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decided {
    /// Not worth it; it stays as it is.
    Skipped,
    Deferred,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Decision {
    pub decided: Decided,
    pub by: Author,
    pub at: String,
    #[serde(default)]
    pub note: String,
}

/// Proposals made of what the model said.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Proposals {
    pub at: String,
    pub by: Author,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub annotations: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples: u64,
}

/// The file of a selection.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Selection {
    pub format: String,
    pub format_version: u32,
    /// `s0001`, counted per dataset.
    pub id: String,
    pub created: String,
    pub by: Author,
    pub request: SelectRequest,
    /// The state of the draft it was made of.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub revision: u64,
    /// The selector, as it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub selector: Option<SelectorDescription>,
    /// The workflow and every file it named, with checksums.
    pub model: Vec<ResourceLink>,
    pub second: Vec<ResourceLink>,
    pub population: Population,
    pub chosen: Vec<Chosen>,
    pub notes: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(type = "Record<string, Decision>"))]
    pub decisions: BTreeMap<SampleId, Decision>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub proposed: Option<Proposals>,
}

/// Where the review of a chosen sample stands.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Waiting {
    Open,
    Deferred,
    Skipped,
    /// A person has decided about everything on it since.
    Done,
    /// It is not in the dataset any more.
    Gone,
}

/// A selection with where its review stands.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Queue {
    pub selection: Selection,
    /// In the order of `selection.chosen`.
    pub waiting: Vec<Waiting>,
    /// How the dataset itself calls the state of each.
    pub status: Vec<Option<Status>>,
    pub open: u32,
}

/// One line about a selection.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SelectionLine {
    pub id: String,
    pub name: String,
    pub created: String,
    pub by: Author,
    pub selector: Option<String>,
    pub chosen: u32,
    pub open: u32,
}

/// A random number that is the same on every computer.
fn mix(seed: u64, text: &str) -> u64 {
    let hex = digest(format!("{seed}/{text}").as_bytes());
    u64::from_str_radix(&hex[..16], 16).unwrap_or(0)
}

/// Numbers from 0 to 1 that follow each other.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> f64 {
        // SplitMix64 (Steele, Lea and Flood 2014).
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// The square of the distance.
fn apart(a: &[f32], b: &[f32]) -> f64 {
    (a.iter().zip(b))
        .map(|(x, y)| f64::from(x - y).powi(2))
        .sum()
}

/// k-means with k-means++ starts: the group of every row and the squared
/// distance to its centre. There is at least one row.
fn groups(rows: &[&[f32]], k: usize, seed: u64, watch: &Watch<'_>) -> Result<Vec<(usize, f64)>> {
    let mut dice = Dice(seed);
    let first = ((dice.next() * rows.len() as f64) as usize).min(rows.len() - 1);
    let mut centres: Vec<Vec<f32>> = vec![rows[first].to_vec()];
    let mut near: Vec<f64> = rows.iter().map(|r| apart(r, &centres[0])).collect();
    while centres.len() < k {
        let total: f64 = near.iter().sum();
        if total <= 0.0 {
            break;
        }
        let mut left = dice.next() * total;
        let mut at = near.len() - 1;
        for (i, d) in near.iter().enumerate() {
            left -= d;
            if left < 0.0 {
                at = i;
                break;
            }
        }
        centres.push(rows[at].to_vec());
        for (n, r) in near.iter_mut().zip(rows) {
            *n = n.min(apart(r, rows[at]));
        }
    }
    let mut found = vec![(usize::MAX, 0.0); rows.len()];
    for round in 0..ROUNDS {
        watch.step(round as u64, ROUNDS as u64)?;
        let mut moved = false;
        for (f, r) in found.iter_mut().zip(rows) {
            let best = (centres.iter().enumerate())
                .map(|(i, c)| (i, apart(r, c)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap_or((0, 0.0));
            moved |= best.0 != f.0;
            *f = best;
        }
        if !moved {
            break;
        }
        for (i, c) in centres.iter_mut().enumerate() {
            let mine: Vec<&&[f32]> = (rows.iter().zip(&found))
                .filter(|(_, f)| f.0 == i)
                .map(|(r, _)| r)
                .collect();
            if mine.is_empty() {
                continue;
            }
            for (d, v) in c.iter_mut().enumerate() {
                let sum: f64 = mine.iter().map(|r| f64::from(r[d])).sum();
                *v = (sum / mine.len() as f64) as f32;
            }
        }
    }
    Ok(found)
}

/// A workflow that is asked about samples, and how its answers are read.
struct Adviser {
    workflow: PreparedWorkflow,
    outputs: Vec<OutputRule>,
    number: Option<ValueRule>,
    /// The limit a model suggests for its number.
    limit: Option<f64>,
}

/// What was said of one sample, and the number.
type Said = (Predicted, Option<f64>);

impl Adviser {
    fn new(
        dataset: &Dataset,
        asked: &Asked,
        registry: &Arc<Registry>,
        host: &RunHost,
    ) -> Result<Self> {
        let (path, setup, outputs, number, limit) = match asked {
            Asked::Workflow {
                path,
                setup,
                outputs,
                number,
            } => (
                PathBuf::from(path),
                setup.clone(),
                outputs.clone(),
                number.clone(),
                None,
            ),
            Asked::Model { model } => {
                let candidate = Candidate::open(dataset, model)?;
                candidate.intact(dataset)?;
                let (definition, number, limit) = candidate.asked(dataset)?;
                let Predictions::Workflow {
                    path,
                    setup,
                    outputs,
                    ..
                } = definition
                else {
                    return error("internal", "a model is asked through a workflow");
                };
                (dataset.root().join(path), setup, outputs, number, limit)
            }
        };
        let workflow =
            PreparedWorkflow::new(&WorkflowSource::load(&path)?, &setup, registry, host)?;
        Ok(Self {
            workflow,
            outputs,
            number,
            limit,
        })
    }

    /// What it says of each sample.
    fn ask(
        &self,
        snapshot: &Snapshot,
        samples: &[SampleId],
        watch: &Watch<'_>,
    ) -> Result<Vec<Result<Said>>> {
        // Every class with its score is wanted, not what a threshold left.
        let open: Vec<OutputRule> = (self.outputs.iter().cloned())
            .map(|mut rule| {
                if let Target::Annotations {
                    best,
                    accepted,
                    minimum_score,
                    ..
                } = &mut rule.becomes
                {
                    (*best, *accepted, *minimum_score) = (false, None, None);
                }
                rule
            })
            .collect();
        self.workflow.check_rules(&open, snapshot.header())?;
        self.workflow.each(
            snapshot.reader(),
            samples,
            watch,
            |id| snapshot.get(id),
            |_, run| {
                let (sample, run) = run?;
                if let Some(why) = run.failure() {
                    return error("run-failed", why);
                }
                let made = (self.workflow).convert(&open, &run, &sample, None, snapshot.header());
                let mut said = Predicted::default();
                for a in made.annotations {
                    let Some(score) = a.score else { continue };
                    let one = ScoredClass {
                        class: a.class,
                        score,
                    };
                    if a.geometry.is_some() {
                        said.objects.push(one);
                    } else {
                        said.labels.push(one);
                    }
                }
                for all in [&mut said.labels, &mut said.objects] {
                    all.sort_by(|a, b| b.score.total_cmp(&a.score));
                }
                let number = match &self.number {
                    None => None,
                    Some(rule) => match rule.read(&run)? {
                        Some(Value::Image(image)) => mean(&image),
                        _ => rule.number(&run)?,
                    },
                };
                Ok((said, number))
            },
        )
    }
}

fn mean(image: &ov_core::Image) -> Option<f64> {
    let (mut sum, mut n) = (0.0, 0u64);
    for y in 0..image.height() {
        for x in 0..image.width() {
            sum += image.scalar_at(x, y)?;
            n += 1;
        }
    }
    (n > 0).then(|| sum / n as f64)
}

/// What is known of the samples that may be chosen, in one order.
struct Known {
    samples: Vec<SampleId>,
    first: Vec<Option<Said>>,
    second: Vec<Option<Predicted>>,
    /// Vectors of these and of the annotated samples.
    vectors: BTreeMap<SampleId, Vec<f32>>,
    /// How far each is from the nearest annotated one.
    within: Vec<Option<f64>>,
    rated: Vec<Option<(f64, String)>>,
}

fn folder(dataset: &Dataset) -> PathBuf {
    store(dataset).join(SELECTIONS)
}

fn is_id(id: &str) -> bool {
    let digits = id.strip_prefix('s');
    id.len() < 20 && digits.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn ids(folder: &Path) -> Vec<String> {
    let mut ids: Vec<String> = (std::fs::read_dir(folder).into_iter().flatten().flatten())
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let id = name.strip_suffix(".json")?;
            is_id(id).then(|| id.to_owned())
        })
        .collect();
    ids.sort_by_key(|n| (n.len(), n.clone()));
    ids
}

fn truth(sample: &Sample) -> bool {
    sample.annotations.iter().any(|a| a.is_truth())
}

impl SelectRequest {
    fn check(&self) -> Result<()> {
        let refused = |m: &str| error("invalid-parameter", m);
        if self.budget == 0 || self.budget > MOST_CHOSEN {
            return refused(&format!("a budget is from 1 to {MOST_CHOSEN} samples"));
        }
        if self.population < self.budget || self.population as usize > ov_data::MAX_EXPLORED {
            return refused(&format!(
                "the population is at least the budget and at most {}",
                ov_data::MAX_EXPLORED
            ));
        }
        if self.pool == 0 {
            return refused("the pool is at least once the budget");
        }
        if self.hard.as_ref().is_some_and(|h| h.results.is_empty()) {
            return refused("say which results are hard examples");
        }
        Ok(())
    }

    /// The same for the same seed, whatever order samples are met in.
    fn chance(&self, id: &SampleId) -> u64 {
        mix(self.seed, id.as_str())
    }
}

impl Selection {
    /// Chooses samples and writes down why. The dataset does not change.
    pub fn make(
        dataset: &Dataset,
        request: SelectRequest,
        registry: &Arc<Registry>,
        host: &RunHost,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<Self> {
        request.check()?;
        let snapshot = dataset.draft();
        let mut population = Population::default();
        let eligible = eligible(dataset, &snapshot, &request, &mut population, watch)?;
        let selector = match &request.by {
            None => None,
            Some(id) => {
                let all = registry.sample_selectors().describe();
                let known: Vec<&str> = all.iter().map(|s| s.id.as_str()).collect();
                let Some(found) = all.iter().find(|s| &s.id == id) else {
                    return error(
                        "unknown-selector",
                        format!("there is no selector `{id}`; there is {}", known.join(", ")),
                    );
                };
                Some(found.clone())
            }
        };
        let adviser = |asked: &Option<Asked>| {
            (asked.as_ref())
                .map(|a| Adviser::new(dataset, a, registry, host))
                .transpose()
        };
        let advisers = [adviser(&request.asked)?, adviser(&request.second)?];
        let [model, second] = [&advisers[0], &advisers[1]]
            .map(|a| (a.as_ref()).map_or_else(Vec::new, |a| a.workflow.resources.clone()));
        let look = Look {
            snapshot: &snapshot,
            request: &request,
            registry,
            host,
            watch,
        };
        let mut notes = Vec::new();
        let mut known = look.at(eligible, selector.as_ref(), &advisers, &mut notes)?;
        look.rate(&mut known, selector.as_ref(), advisers[0].as_ref())?;
        let chosen = look.choose(&known, &mut population)?;
        if chosen.len() < request.budget as usize {
            notes.push(format!(
                "only {} of {} samples could be chosen",
                chosen.len(),
                request.budget
            ));
        }
        let selection = Self {
            format: FORMAT.into(),
            format_version: FORMAT_VERSION,
            id: String::new(),
            created: now(),
            by: by.clone(),
            revision: dataset.revision(),
            selector,
            model,
            second,
            population,
            chosen,
            notes,
            decisions: BTreeMap::new(),
            proposed: None,
            request,
        };
        selection.keep(dataset)
    }

    /// Writes it under the next free id.
    fn keep(mut self, dataset: &Dataset) -> Result<Self> {
        let folder = folder(dataset);
        let io = |e: std::io::Error| DataError::new("io", format!("{}: {e}", folder.display()));
        std::fs::create_dir_all(&folder).map_err(io)?;
        let last = ids(&folder).last().and_then(|n| n[1..].parse::<u64>().ok());
        let mut number = last.unwrap_or(0);
        loop {
            number += 1;
            self.id = format!("s{number:04}");
            let file = folder.join(format!("{}.json", self.id));
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&file)
            {
                Ok(_) => break,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(io(e)),
            }
        }
        self.save(dataset)?;
        Ok(self)
    }

    fn save(&self, dataset: &Dataset) -> Result<()> {
        let file = folder(dataset).join(format!("{}.json", self.id));
        replace(&file, &pretty(self)?)
    }

    pub fn open(dataset: &Dataset, id: &str) -> Result<Self> {
        let file = folder(dataset).join(format!("{id}.json"));
        if !is_id(id) || !file.is_file() {
            return error("unknown-selection", format!("there is no selection `{id}`"));
        }
        let found: Self = read_json(&file)?;
        if found.format != FORMAT || found.format_version > FORMAT_VERSION {
            return error(
                "unsupported-format-version",
                format!("selection `{id}` was written by a later OpenVision"),
            );
        }
        Ok(found)
    }

    pub fn list(dataset: &Dataset) -> Vec<Self> {
        (ids(&folder(dataset)).iter())
            .filter_map(|id| Self::open(dataset, id).ok())
            .collect()
    }

    /// Where its review stands, as the draft says now.
    pub fn queue(self, dataset: &Dataset) -> Queue {
        let snapshot = dataset.draft();
        let mut queue = Queue {
            waiting: Vec::new(),
            status: Vec::new(),
            open: 0,
            selection: self,
        };
        for c in &queue.selection.chosen {
            let sample = snapshot.get(&c.sample).ok();
            let status = sample.as_ref().map(|s| Row::of(s).status());
            let decided = queue.selection.decisions.get(&c.sample);
            let waiting = match (&sample, status, decided) {
                (None, ..) => Waiting::Gone,
                // What was accepted before was chosen although it was.
                (Some(s), Some(Status::Accepted | Status::Rejected), _)
                    if touched(s, &queue.selection.created) =>
                {
                    Waiting::Done
                }
                (_, _, Some(d)) if d.decided == Decided::Skipped => Waiting::Skipped,
                (_, _, Some(_)) => Waiting::Deferred,
                _ => Waiting::Open,
            };
            queue.open += u32::from(waiting == Waiting::Open);
            queue.waiting.push(waiting);
            queue.status.push(status);
        }
        queue
    }

    pub fn line(self, dataset: &Dataset) -> SelectionLine {
        let queue = self.queue(dataset);
        let s = queue.selection;
        SelectionLine {
            name: s.request.name.clone(),
            selector: s.request.by.clone(),
            chosen: s.chosen.len() as u32,
            open: queue.open,
            id: s.id,
            created: s.created,
            by: s.by,
        }
    }

    /// Skips or defers samples, or with `None` opens them again. The
    /// samples themselves do not change.
    pub fn decide(
        &mut self,
        dataset: &Dataset,
        samples: &[SampleId],
        decided: Option<Decided>,
        note: &str,
        by: &Author,
    ) -> Result<()> {
        let known: BTreeSet<&SampleId> = self.chosen.iter().map(|c| &c.sample).collect();
        if let Some(other) = samples.iter().find(|s| !known.contains(s)) {
            return error(
                "unknown-sample",
                format!("`{other}` is not in selection `{}`", self.id),
            );
        }
        for sample in samples {
            match decided {
                None => {
                    self.decisions.remove(sample);
                }
                Some(decided) => {
                    let decision = Decision {
                        decided,
                        by: by.clone(),
                        at: now(),
                        note: note.to_owned(),
                    };
                    self.decisions.insert(sample.clone(), decision);
                }
            }
        }
        self.save(dataset)
    }

    /// Stores what the model says of the chosen samples as proposals, which
    /// count for nothing until a person accepts them.
    pub fn propose(
        &mut self,
        dataset: &mut Dataset,
        registry: &Arc<Registry>,
        host: &RunHost,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<ov_data::Proposal> {
        let Some(asked) = self.request.asked.clone() else {
            return error(
                "missing-input",
                "no model was asked for this selection, so there is nothing to propose",
            );
        };
        let adviser = Adviser::new(dataset, &asked, registry, host)?;
        let sums = |l: &[ResourceLink]| -> Vec<Option<String>> {
            l.iter().map(|r| r.checksum.clone()).collect()
        };
        if sums(&adviser.workflow.resources) != sums(&self.model) {
            return error(
                "model-changed",
                "the model or workflow is not the one the selection was made with",
            );
        }
        let request = ProposeRequest {
            query: Condition::listed(self.chosen.iter().map(|c| c.sample.clone())).into(),
            rules: adviser.outputs.clone(),
            existing: Existing::default(),
            source: None,
        };
        let revision = dataset.revision();
        let mut proposal = dataset
            .draft()
            .propose(&adviser.workflow, &request, watch)?;
        if let Some(mut edit) = proposal.edit.take() {
            if let DataEdit::Batch { summary, .. } = &mut edit {
                *summary = format!("proposals for selection `{}`", self.id);
            }
            dataset.apply(&edit, by, Some(revision))?;
        }
        self.proposed = Some(Proposals {
            at: now(),
            by: by.clone(),
            annotations: proposal.annotations,
            samples: proposal.with_proposals,
        });
        self.save(dataset)?;
        Ok(proposal)
    }

    /// Forgets a selection. Samples and annotations stay.
    pub fn delete(self, dataset: &Dataset) -> Result<()> {
        let file = folder(dataset).join(format!("{}.json", self.id));
        std::fs::remove_file(&file)
            .map_err(|e| DataError::new("io", format!("{}: {e}", file.display())))
    }
}

/// Whether a person did something to a sample since then.
fn touched(sample: &Sample, since: &str) -> bool {
    (sample.annotations.iter()).any(|a| a.modified.as_str() >= since || a.created.as_str() >= since)
        || (sample.state.is_some() && sample.annotations.is_empty())
}

/// The samples that may be chosen, the same for every selector.
fn eligible(
    dataset: &Dataset,
    snapshot: &Snapshot,
    request: &SelectRequest,
    population: &mut Population,
    watch: &Watch<'_>,
) -> Result<Vec<SampleId>> {
    let hard = match &request.hard {
        None => None,
        Some(h) => {
            let study = Study::open(dataset, &h.study)?;
            let mut found = BTreeSet::new();
            for filter in &h.results {
                let page = study.page(&ResultRequest {
                    level: h.level,
                    filters: vec![filter.clone()],
                    limit: u32::MAX,
                    ..ResultRequest::default()
                })?;
                found.extend(page.results.into_iter().map(|e| e.sample));
            }
            Some(found)
        }
    };
    let mut open = Vec::new();
    for id in snapshot.select(&request.query, watch)? {
        if hard.as_ref().is_some_and(|h| !h.contains(&id)) {
            continue;
        }
        population.found += 1;
        let sample = snapshot.get(&id)?;
        let partition = (sample.partition.as_deref()).and_then(|p| snapshot.header().partition(p));
        if partition.is_some_and(|p| p.locked) {
            population.locked += 1;
        } else if partition.is_some_and(|p| p.role == PartitionRole::Test) {
            population.test += 1;
        } else if truth(&sample) && !request.annotated && hard.is_none() {
            population.annotated += 1;
        } else {
            open.push(id);
        }
    }
    if open.len() > request.population as usize {
        population.not_looked_at = open.len() as u32 - request.population;
        open.sort_by_key(|id| request.chance(id));
        open.truncate(request.population as usize);
    }
    population.eligible = open.len() as u32;
    Ok(open)
}

/// Annotated samples a model may have learned from.
fn annotated(snapshot: &Snapshot, watch: &Watch<'_>) -> Result<Vec<SampleId>> {
    let mut all = Vec::new();
    for id in snapshot.select(&Query::default(), watch)? {
        let sample = snapshot.get(&id)?;
        let kept = (sample.partition.as_deref())
            .and_then(|p| snapshot.header().partition(p))
            .is_some_and(|p| p.locked || p.role == PartitionRole::Test);
        if !kept && truth(&sample) {
            all.push(id);
        }
    }
    Ok(all)
}

/// A selection in the making.
struct Look<'a> {
    snapshot: &'a Snapshot,
    request: &'a SelectRequest,
    registry: &'a Arc<Registry>,
    host: &'a RunHost,
    watch: &'a Watch<'a>,
}

impl Look<'_> {
    /// Asks the models and finds the vectors, as far as they are needed.
    fn at(
        &self,
        samples: Vec<SampleId>,
        selector: Option<&SelectorDescription>,
        [first, second]: &[Option<Adviser>; 2],
        notes: &mut Vec<String>,
    ) -> Result<Known> {
        use ov_core::selection::SelectorNeed as Need;
        let needs = |need| selector.is_some_and(|s| s.needs.contains(&need));
        let missing = |m: &str| error("missing-input", m);
        if needs(Need::Predictions) && first.is_none() {
            return missing("this selector needs a model to ask");
        }
        if needs(Need::SecondOpinion) && second.is_none() {
            return missing("this selector compares two models");
        }
        if needs(Need::Number) && first.as_ref().is_none_or(|a| a.number.is_none()) {
            return missing("this selector needs an output of the model that is a number");
        }
        let mut failed = BTreeMap::<String, u32>::new();
        let mut ask = |adviser: &Option<Adviser>| -> Result<Vec<Option<Said>>> {
            let Some(adviser) = adviser else {
                return Ok(samples.iter().map(|_| None).collect());
            };
            let mut all = Vec::new();
            for said in adviser.ask(self.snapshot, &samples, self.watch)? {
                if let Err(e) = &said {
                    *failed
                        .entry(format!("{}: {}", e.code, e.message))
                        .or_default() += 1;
                }
                all.push(said.ok());
            }
            Ok(all)
        };
        let first = ask(first)?;
        let second = (ask(second)?.into_iter())
            .map(|s| s.map(|(said, _)| said))
            .collect();
        for (why, n) in failed.iter().take(5) {
            notes.push(format!("the model gave nothing for {n} samples: {why}"));
        }
        let mut known = Known {
            rated: samples.iter().map(|_| None).collect(),
            within: vec![None; samples.len()],
            vectors: BTreeMap::new(),
            samples,
            first,
            second,
        };
        if needs(Need::Vectors) || self.request.spread.is_some() {
            let some = self.vectors(&mut known, notes)?;
            if !some && needs(Need::Vectors) {
                return error(
                    "nothing-annotated",
                    "nothing is annotated yet, so nothing is unlike it: use `spread`",
                );
            }
        }
        Ok(known)
    }

    /// Finds the vectors; the answer is whether anything is annotated.
    fn vectors(&self, known: &mut Known, notes: &mut Vec<String>) -> Result<bool> {
        let annotated = annotated(self.snapshot, self.watch)?;
        let of: BTreeSet<SampleId> = known.samples.iter().chain(&annotated).cloned().collect();
        let space = &self.request.space;
        let workflow = match &space.workflow {
            None => None,
            Some(w) => Some(PreparedWorkflow::new(
                &WorkflowSource::load(Path::new(&w.path))?,
                &w.setup,
                self.registry,
                self.host,
            )?),
        };
        let found = self.snapshot.vectors(
            &Condition::listed(of).into(),
            &space.vectors,
            workflow.as_ref(),
            self.watch,
        )?;
        if let Some(p) = found.failed.first() {
            notes.push(format!(
                "{} samples have no vector: {}",
                found.failed.len(),
                p.message
            ));
        }
        for (id, mut row) in found.samples.into_iter().zip(found.rows) {
            if space.distance == VectorDistance::Cosine {
                let length = row.iter().map(|v| v * v).sum::<f32>().sqrt();
                if length > 0.0 {
                    row.iter_mut().for_each(|v| *v /= length);
                }
            }
            known.vectors.insert(id, row);
        }
        for (w, id) in known.within.iter_mut().zip(&known.samples) {
            let Some(mine) = known.vectors.get(id) else {
                continue;
            };
            *w = (annotated.iter().filter(|o| *o != id))
                .filter_map(|o| Some(apart(mine, known.vectors.get(o)?).sqrt()))
                .min_by(f64::total_cmp);
        }
        Ok(!annotated.is_empty())
    }

    fn rate(
        &self,
        known: &mut Known,
        selector: Option<&SelectorDescription>,
        adviser: Option<&Adviser>,
    ) -> Result<()> {
        let Some(selector) = selector else {
            return Ok(());
        };
        let mut parameters = self.request.parameters.clone();
        // The limit between good and bad is the model's own, unless told.
        let takes = selector
            .parameters
            .iter()
            .any(|p| p.field.id == "threshold");
        if let Some(limit) = adviser.and_then(|a| a.limit).filter(|_| takes) {
            (parameters.entry("threshold".into()))
                .or_insert(ov_core::data::FieldValue::Number(limit));
        }
        let candidates: Vec<SelectionCandidate<'_>> = (known.samples.iter().enumerate())
            .map(|(i, sample)| SelectionCandidate {
                sample,
                predicted: known.first[i].as_ref().map(|(said, _)| said),
                second: known.second[i].as_ref(),
                number: known.first[i].as_ref().and_then(|(_, n)| *n),
                vector: known.vectors.get(sample).map(Vec::as_slice),
                known_within: known.within[i],
            })
            .collect();
        let all = self.registry.sample_selectors();
        let ratings = all.rate(&selector.id, &candidates, &parameters)?;
        known.rated = (ratings.into_iter())
            .map(|r| r.map(|r| (r.value, r.why)))
            .collect();
        Ok(())
    }

    /// Takes the budget from what was rated, keeping alike pictures apart.
    fn choose(&self, known: &Known, population: &mut Population) -> Result<Vec<Chosen>> {
        let request = self.request;
        let rated = request.by.is_some();
        let mut order: Vec<usize> = (0..known.samples.len())
            .filter(|i| !rated || known.rated[*i].is_some())
            .collect();
        population.unrated = (known.samples.len() - order.len()) as u32;
        let value = |i: usize| known.rated[i].as_ref().map_or(0.0, |r| r.0);
        let chance: Vec<u64> = known.samples.iter().map(|id| request.chance(id)).collect();
        order.sort_by(|a, b| {
            value(*b)
                .total_cmp(&value(*a))
                .then(chance[*a].cmp(&chance[*b]))
        });
        let mut place = vec![0u32; known.samples.len()];
        for (n, i) in order.iter().enumerate() {
            place[*i] = n as u32 + 1;
        }
        let budget = request.budget as usize;
        let looks = if request.repeats {
            None
        } else {
            let reviewed = annotated(self.snapshot, self.watch)?;
            let of: BTreeSet<SampleId> = known.samples.iter().chain(&reviewed).cloned().collect();
            let all: Vec<SampleId> = of.into_iter().collect();
            let looks = self.snapshot.looks(&all, request.near, self.watch)?;
            Some((looks, reviewed))
        };
        let mut basket = Basket {
            known,
            looks,
            chosen: Vec::new(),
            alike: BTreeMap::new(),
            near_known: 0,
            budget,
        };
        match request.spread {
            None => {
                for i in order.iter().copied() {
                    if basket.full() {
                        break;
                    }
                    basket.offer(i);
                }
            }
            Some(how) => {
                order.retain(|i| known.vectors.contains_key(&known.samples[*i]));
                if rated {
                    order.truncate(budget.saturating_mul(request.pool as usize));
                }
                match how {
                    Spread::Farthest => basket.farthest(order, self.watch)?,
                    Spread::Groups => {
                        basket.by_groups(&order, rated, request.seed, self.watch)?;
                    }
                }
            }
        }
        population.alike = basket.alike.values().map(|a| a.len() as u32).sum();
        population.alike_annotated = basket.near_known;
        let Basket {
            chosen, mut alike, ..
        } = basket;
        Ok((chosen.into_iter())
            .map(|i| {
                let sample = known.samples[i].clone();
                let (predicted, number) = match &known.first[i] {
                    Some((said, number)) => (Some(said.clone()), *number),
                    None => (None, None),
                };
                Chosen {
                    rating: known.rated[i].as_ref().map(|r| r.0),
                    place: place[i],
                    why: self.why(known.rated[i].as_ref().map(|r| r.1.as_str())),
                    predicted,
                    second: known.second[i].clone(),
                    number,
                    alike: alike.remove(&i).unwrap_or_default(),
                    similar: similar(known, &sample),
                    sample,
                }
            })
            .collect())
    }

    fn why(&self, rated: Option<&str>) -> Vec<String> {
        let mut why: Vec<String> = rated.into_iter().map(str::to_owned).collect();
        match self.request.spread {
            None if rated.is_none() => why.push("drawn at random".into()),
            None => {}
            Some(Spread::Farthest) => {
                why.push("far from the others and from what is annotated".into());
            }
            Some(Spread::Groups) => why.push("stands for a group of similar pictures".into()),
        }
        if let Some(h) = &self.request.hard {
            why.push(format!("a hard example of study {}", h.study));
        }
        why
    }
}

/// What is chosen so far.
struct Basket<'k> {
    known: &'k Known,
    looks: Option<(ov_data::Looks, Vec<SampleId>)>,
    chosen: Vec<usize>,
    /// Left out for a chosen one.
    alike: BTreeMap<usize, Vec<SampleId>>,
    near_known: u32,
    budget: usize,
}

impl Basket<'_> {
    fn full(&self) -> bool {
        self.chosen.len() >= self.budget
    }

    /// Takes it, unless something like it is there.
    fn offer(&mut self, i: usize) -> bool {
        let sample = &self.known.samples[i];
        if let Some((looks, reviewed)) = &self.looks {
            let same = |j: &&usize| looks.alike(sample, &self.known.samples[**j]);
            if let Some(j) = self.chosen.iter().find(same).copied() {
                self.alike.entry(j).or_default().push(sample.clone());
                return false;
            }
            if (reviewed.iter()).any(|r| r != sample && looks.alike(sample, r)) {
                self.near_known += 1;
                return false;
            }
        }
        self.chosen.push(i);
        true
    }

    fn farthest(&mut self, mut order: Vec<usize>, watch: &Watch<'_>) -> Result<()> {
        let known = self.known;
        let row = |i: usize| known.vectors.get(&known.samples[i]);
        let mut away: Vec<f64> = (known.within.iter())
            .map(|w| w.unwrap_or(f64::INFINITY))
            .collect();
        while !self.full() && !order.is_empty() {
            watch.step(self.chosen.len() as u64, self.budget as u64)?;
            // Of equally far ones the best rated, which is the first.
            let mut at = 0;
            for n in 1..order.len() {
                if away[order[n]] > away[order[at]] {
                    at = n;
                }
            }
            let i = order.remove(at);
            if self.offer(i) {
                for j in &order {
                    if let Some((a, b)) = row(i).zip(row(*j)) {
                        away[*j] = away[*j].min(apart(a, b).sqrt());
                    }
                }
            }
        }
        Ok(())
    }

    fn by_groups(
        &mut self,
        order: &[usize],
        rated: bool,
        seed: u64,
        watch: &Watch<'_>,
    ) -> Result<()> {
        if order.is_empty() {
            return Ok(());
        }
        let known = self.known;
        let rows: Vec<&[f32]> = (order.iter())
            .filter_map(|i| known.vectors.get(&known.samples[*i]).map(Vec::as_slice))
            .collect();
        let found = groups(&rows, self.budget.min(rows.len()), seed, watch)?;
        let mut members: BTreeMap<usize, Vec<(usize, f64)>> = BTreeMap::new();
        for (i, (group, away)) in order.iter().zip(found) {
            members.entry(group).or_default().push((*i, away));
        }
        let mut members: Vec<Vec<(usize, f64)>> = members.into_values().collect();
        if !rated {
            for m in &mut members {
                m.sort_by(|a, b| a.1.total_cmp(&b.1));
            }
        }
        members.sort_by_key(|m| std::cmp::Reverse(m.len()));
        // One of each group, the largest first; then a second one of each.
        let mut queues: Vec<_> = members.into_iter().map(Vec::into_iter).collect();
        while !self.full() && !queues.is_empty() {
            queues.retain_mut(|q| {
                while !self.full() {
                    match q.next() {
                        None => return false,
                        Some((i, _)) if self.offer(i) => break,
                        Some(_) => {}
                    }
                }
                true
            });
        }
        Ok(())
    }
}

fn similar(known: &Known, sample: &SampleId) -> Vec<SampleId> {
    let Some(mine) = known.vectors.get(sample) else {
        return Vec::new();
    };
    let mut all: Vec<(f64, &SampleId)> = (known.vectors.iter())
        .filter(|(id, _)| *id != sample)
        .map(|(id, row)| (apart(mine, row), id))
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all.into_iter()
        .take(SIMILAR)
        .map(|(_, id)| id.clone())
        .collect()
}
