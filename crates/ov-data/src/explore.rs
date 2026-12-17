//! Looking for similar, unusual and possibly mislabelled samples in a space
//! of vectors: simple image values, small pictures, or what a learned model
//! publishes.
//!
//! Distances are computed in the whole space. The plane of a projection only
//! draws the points; two that lie together there can be far apart.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::data::{DataError, ImageRef, SampleId};
use ov_core::{InterfaceId, Value};
use serde::{Deserialize, Serialize};

use crate::features::{parallel, parallel_with};
use crate::files::{Result, digest, error, json, read, replace};
use crate::propose::SampleProblem;
use crate::query::Query;
use crate::run::PreparedWorkflow;
use crate::snapshot::{Snapshot, Watch};

/// Every pair of samples is compared, so there is an end to it.
pub const MAX_EXPLORED: usize = 20_000;
const MAX_DIMENSIONS: usize = 8192;

/// Where the vectors come from.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum VectorSource {
    /// The simple image values, each brought to mean 0 and deviation 1.
    #[default]
    ImageValues,
    /// The picture in 16 × 16 gray cells.
    Picture,
    /// An output of a workflow: an embedding, a tensor or a list of
    /// numbers.
    Output { output: InterfaceId },
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VectorDistance {
    #[default]
    Euclidean,
    /// 1 − the cosine of the angle: what most learned embeddings are
    /// trained for.
    Cosine,
}

/// One vector per sample.
#[derive(Clone, Debug, Default)]
pub struct Vectors {
    pub samples: Vec<SampleId>,
    pub rows: Vec<Vec<f32>>,
    pub dimensions: usize,
    pub failed: Vec<SampleProblem>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ExploreRequest {
    pub query: Query,
    pub vectors: VectorSource,
    pub distance: VectorDistance,
    /// How many nearest samples a sample is compared with; 5 when 0.
    pub neighbours: u32,
    /// The most similar samples to this one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub similar_to: Option<SampleId>,
    /// Unusual and doubtful samples to list, 20 when 0.
    pub listed: u32,
    /// Size of a subset that covers the space as evenly as possible.
    pub diverse: u32,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MapPoint {
    pub sample: SampleId,
    pub x: f64,
    pub y: f64,
    /// Its label, when it has exactly one.
    #[cfg_attr(feature = "ts", ts(optional))]
    pub label: Option<String>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Distant {
    pub sample: SampleId,
    /// In the whole space.
    pub distance: f64,
}

/// A sample whose neighbours mostly have another label. It may be
/// mislabelled, or rare, or the vectors may not show the difference.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Doubtful {
    pub sample: SampleId,
    pub label: String,
    /// What most of the neighbours are.
    pub neighbours: String,
    /// Their share.
    pub share: f64,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ExploreReport {
    pub dimensions: u32,
    /// `principal component analysis`.
    pub projection: String,
    pub points: Vec<MapPoint>,
    /// The share of the variance the two axes show.
    pub shown_variance: f64,
    pub similar: Vec<Distant>,
    /// Samples by their mean distance to their neighbours, farthest first.
    pub unusual: Vec<Distant>,
    pub doubtful: Vec<Doubtful>,
    /// In the order chosen: the first few already cover the most.
    pub diverse: Vec<SampleId>,
    pub failed: Vec<SampleProblem>,
    /// What to keep in mind when reading it.
    pub notes: Vec<String>,
}

fn numbers(value: &Value) -> Option<Vec<f32>> {
    match value {
        Value::Optional(o) => numbers(o.value()?),
        Value::Tensor(t) => Some(
            t.head(t.len())
                .ok()?
                .into_iter()
                .map(|e| e.as_f64() as f32)
                .collect(),
        ),
        Value::List(l) => l
            .items()
            .iter()
            .map(|v| match v {
                Value::Float(f) => Some(*f as f32),
                Value::Int(i) => Some(*i as f32),
                _ => None,
            })
            .collect(),
        // An embedding is a structure around its tensor.
        Value::Struct(s) => s.field("vector").and_then(numbers),
        _ => None,
    }
}

/// Brings every column to mean 0 and deviation 1; a constant one to 0.
fn standardise(rows: &mut [Vec<f32>]) {
    let Some(first) = rows.first() else { return };
    let n = rows.len() as f64;
    for c in 0..first.len() {
        let mean = rows.iter().map(|r| f64::from(r[c])).sum::<f64>() / n;
        let variance = rows
            .iter()
            .map(|r| (f64::from(r[c]) - mean).powi(2))
            .sum::<f64>()
            / n;
        let deviation = variance.sqrt();
        for r in rows.iter_mut() {
            r[c] = if deviation > 1e-9 {
                ((f64::from(r[c]) - mean) / deviation) as f32
            } else {
                0.0
            };
        }
    }
}

impl Snapshot {
    /// A vector per sample a query finds. `workflow` is needed for
    /// [`VectorSource::Output`]; its results are kept by image.
    pub fn vectors(
        &self,
        query: &Query,
        source: &VectorSource,
        workflow: Option<&PreparedWorkflow>,
        watch: &Watch<'_>,
    ) -> Result<Vectors> {
        let samples = self.select(query, watch)?;
        if samples.len() > MAX_EXPLORED {
            return error(
                "too-many-samples",
                format!(
                    "{} samples are too many to compare with each other; choose at most \
                     {MAX_EXPLORED}",
                    samples.len()
                ),
            );
        }
        let mut out = Vectors::default();
        let rows: Vec<Result<Vec<f32>>> = match source {
            VectorSource::ImageValues | VectorSource::Picture => {
                self.plain_vectors(&samples, source, watch)?
            }
            VectorSource::Output { output } => {
                let Some(workflow) = workflow else {
                    return error("missing-input", "say which workflow gives the vectors");
                };
                if !workflow.outputs.contains_key(output) {
                    return error(
                        "unknown-output",
                        format!("the workflow has no output `{output}`"),
                    );
                }
                self.output_vectors(&samples, output, workflow, watch)?
            }
        };
        for (sample, row) in samples.into_iter().zip(rows) {
            let checked = row.and_then(|row| {
                if row.is_empty() || row.iter().any(|v| !v.is_finite()) {
                    return error("invalid-vector", "the vector is empty or not finite");
                }
                if row.len() > MAX_DIMENSIONS {
                    return error(
                        "invalid-vector",
                        format!("a vector has at most {MAX_DIMENSIONS} numbers"),
                    );
                }
                if out.dimensions != 0 && row.len() != out.dimensions {
                    return error(
                        "invalid-vector",
                        format!(
                            "it has {} numbers, the others {}",
                            row.len(),
                            out.dimensions
                        ),
                    );
                }
                Ok(row)
            });
            match checked {
                Ok(row) => {
                    out.dimensions = row.len();
                    out.samples.push(sample);
                    out.rows.push(row);
                }
                Err(e) => out.failed.push(SampleProblem {
                    sample,
                    code: e.code,
                    message: e.message,
                }),
            }
        }
        if *source == VectorSource::ImageValues {
            standardise(&mut out.rows);
        }
        Ok(out)
    }

    fn plain_vectors(
        &self,
        samples: &[SampleId],
        source: &VectorSource,
        watch: &Watch<'_>,
    ) -> Result<Vec<Result<Vec<f32>>>> {
        let images: Vec<Option<ImageRef>> = samples
            .iter()
            .map(|id| Ok(self.get(id)?.images.first().cloned()))
            .collect::<Result<_>>()?;
        let all: Vec<ImageRef> = images.iter().flatten().cloned().collect();
        let features = self.features(&all, watch)?;
        let found: Vec<_> = images
            .iter()
            .map(|image| {
                let Some(image) = image else {
                    return error("invalid-image-reference", "the sample has no image");
                };
                features.all.get(&image.sha256).cloned().ok_or_else(|| {
                    features
                        .failed
                        .iter()
                        .find(|(sha, _)| sha == &image.sha256)
                        .map_or_else(
                            || DataError::new("unsupported-image", "the image cannot be read"),
                            |(_, e)| e.clone(),
                        )
                })
            })
            .collect();
        // A value not every image has would compare what is absent.
        let names: BTreeSet<&String> = found
            .iter()
            .flatten()
            .map(|f| f.values.keys().collect::<BTreeSet<_>>())
            .reduce(|a, b| a.intersection(&b).copied().collect())
            .unwrap_or_default();
        Ok(found
            .iter()
            .map(|f| match (f, source) {
                (Err(e), _) => Err(e.clone()),
                (Ok(f), VectorSource::Picture) => {
                    Ok(f.cells.iter().map(|c| f32::from(*c) / 255.0).collect())
                }
                (Ok(f), _) => Ok(names
                    .iter()
                    .filter_map(|n| f.values.get(*n))
                    .map(|v| *v as f32)
                    .collect()),
            })
            .collect())
    }

    fn output_vectors(
        &self,
        samples: &[SampleId],
        output: &InterfaceId,
        workflow: &PreparedWorkflow,
        watch: &Watch<'_>,
    ) -> Result<Vec<Result<Vec<f32>>>> {
        // What the vectors depend on besides the image. With metadata as
        // inputs they depend on the sample, and nothing is kept.
        let about = digest(&json(&(
            &workflow.resources,
            &workflow.configuration,
            output,
            workflow.image_role(),
        ))?);
        let file = self
            .reader()
            .root()
            .join("cache")
            .join("vectors")
            .join(format!("{}.json", &about[..32]));
        let keep = workflow.fields.is_empty();
        let mut known: BTreeMap<String, Vec<f32>> = if keep {
            read(&file)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default()
        } else {
            BTreeMap::new()
        };
        let role = workflow.image_role();
        let image = |id: &SampleId| -> Result<Option<String>> {
            Ok(self
                .get(id)?
                .image(role.as_deref())
                .map(|i| i.sha256.clone()))
        };
        let images: Vec<Option<String>> = samples.iter().map(image).collect::<Result<_>>()?;
        let missing: Vec<&SampleId> = samples
            .iter()
            .zip(&images)
            .filter(|(_, sha)| sha.as_ref().is_none_or(|s| !known.contains_key(s)))
            .map(|(id, _)| id)
            .collect();
        let made = workflow.each(
            self.reader(),
            &missing,
            watch,
            |id| self.get(id),
            |_, run| {
                let (_, run) = run?;
                let value = run.output(output)?;
                numbers(value).ok_or_else(|| {
                    DataError::new(
                        "wrong-output-type",
                        format!("`{}` is not a vector", value.value_type()),
                    )
                })
            },
        )?;
        let mut made: BTreeMap<&SampleId, Result<Vec<f32>>> =
            missing.iter().copied().zip(made).collect();
        let mut rows = Vec::with_capacity(samples.len());
        for (id, sha) in samples.iter().zip(&images) {
            let row = match (made.remove(id), sha) {
                (Some(row), Some(sha)) => {
                    if let Ok(r) = &row {
                        known.insert(sha.clone(), r.clone());
                    }
                    row
                }
                (Some(row), None) => row,
                (None, sha) => sha
                    .as_ref()
                    .and_then(|s| known.get(s).cloned())
                    .ok_or_else(|| DataError::new("internal", "a vector is missing")),
            };
            rows.push(row);
        }
        if keep && !missing.is_empty() {
            // A folder that cannot be written still can be explored.
            let _ = replace(&file, &json(&known)?);
        }
        Ok(rows)
    }

    /// Similar, unusual, doubtful and diverse samples, and a map of all.
    pub fn explore(
        &self,
        request: &ExploreRequest,
        workflow: Option<&PreparedWorkflow>,
        watch: &Watch<'_>,
    ) -> Result<ExploreReport> {
        let vectors = self.vectors(&request.query, &request.vectors, workflow, watch)?;
        let labels = vectors
            .samples
            .iter()
            .map(|id| self.label(id))
            .collect::<Result<Vec<_>>>()?;
        let listed = match request.listed {
            0 => 20,
            n => n as usize,
        };
        let mut report = ExploreReport {
            dimensions: vectors.dimensions as u32,
            projection: "principal component analysis".into(),
            failed: vectors.failed.clone(),
            ..ExploreReport::default()
        };
        let n = vectors.samples.len();
        if n < 3 {
            report
                .notes
                .push("Fewer than three samples have a vector; nothing is compared.".into());
            return Ok(report);
        }
        let space = Space::new(&vectors.rows, request.distance);
        let k = (request.neighbours.max(1) as usize).min(n - 1);
        let k = if request.neighbours == 0 {
            5.min(n - 1)
        } else {
            k
        };
        let all: Vec<usize> = (0..n).collect();
        let nearest = parallel(&all, watch, |i| space.nearest(*i, k))?;
        if let Some(id) = &request.similar_to {
            let Some(i) = vectors.samples.iter().position(|s| s == id) else {
                return error(
                    "unknown-sample",
                    format!("`{id}` is not among the samples that have a vector"),
                );
            };
            report.similar = space
                .nearest(i, listed.min(n - 1))
                .into_iter()
                .map(|(d, j)| Distant {
                    sample: vectors.samples[j].clone(),
                    distance: d,
                })
                .collect();
        }
        let mut unusual: Vec<Distant> = nearest
            .iter()
            .zip(&vectors.samples)
            .map(|(near, id)| Distant {
                sample: id.clone(),
                distance: near.iter().map(|(d, _)| d).sum::<f64>() / near.len() as f64,
            })
            .collect();
        unusual.sort_by(|a, b| b.distance.total_cmp(&a.distance));
        unusual.truncate(listed);
        report.unusual = unusual;
        report.doubtful = doubtful(&vectors.samples, &labels, &nearest, listed);
        if request.diverse > 0 {
            report.diverse = space
                .spread(request.diverse as usize)
                .into_iter()
                .map(|i| vectors.samples[i].clone())
                .collect();
        }
        let (points, shown) = project(&vectors.rows, watch)?;
        report.shown_variance = shown;
        report.points = points
            .into_iter()
            .zip(vectors.samples)
            .zip(labels)
            .map(|(([x, y], sample), label)| MapPoint {
                sample,
                x,
                y,
                label,
            })
            .collect();
        report.notes.push(format!(
            "The map shows two directions of {}, with {:.0} % of the variance: distances on it are \
             not the distances the lists use.",
            vectors.dimensions,
            shown * 100.0
        ));
        if request.vectors != VectorSource::Picture && request.vectors == VectorSource::ImageValues
        {
            report.notes.push(
                "The vectors are simple image values (brightness, sharpness, foreground): they \
                 show how pictures were taken rather than what is on them."
                    .into(),
            );
        }
        Ok(report)
    }

    fn label(&self, id: &SampleId) -> Result<Option<String>> {
        let sample = self.get(id)?;
        let schema = &self.header().schema;
        let labels: BTreeSet<&String> = sample
            .truth()
            .filter(|a| {
                schema
                    .class(&a.class)
                    .is_some_and(|c| c.role == ov_core::data::ClassRole::Label)
            })
            .map(|a| &a.class)
            .collect();
        Ok(match labels.len() {
            1 => labels.into_iter().next().cloned(),
            _ => None,
        })
    }
}

/// Samples most of whose labelled neighbours have another label.
fn doubtful(
    samples: &[SampleId],
    labels: &[Option<String>],
    nearest: &[Vec<(f64, usize)>],
    listed: usize,
) -> Vec<Doubtful> {
    let mut found = Vec::new();
    for (i, near) in nearest.iter().enumerate() {
        let Some(label) = &labels[i] else { continue };
        let mut votes: BTreeMap<&String, usize> = BTreeMap::new();
        for other in near.iter().filter_map(|(_, j)| labels[*j].as_ref()) {
            *votes.entry(other).or_default() += 1;
        }
        let total: usize = votes.values().sum();
        let Some((other, count)) = votes
            .into_iter()
            .reduce(|a, b| if b.1 > a.1 { b } else { a })
        else {
            continue;
        };
        if other != label && 2 * count > total {
            found.push(Doubtful {
                sample: samples[i].clone(),
                label: label.clone(),
                neighbours: other.clone(),
                share: count as f64 / total as f64,
            });
        }
    }
    found.sort_by(|a, b| b.share.total_cmp(&a.share));
    found.truncate(listed);
    found
}

/// Distances between rows.
struct Space {
    rows: Vec<Vec<f32>>,
    cosine: bool,
}

impl Space {
    fn new(rows: &[Vec<f32>], distance: VectorDistance) -> Self {
        let cosine = distance == VectorDistance::Cosine;
        let mut rows = rows.to_vec();
        if cosine {
            for r in &mut rows {
                let length = r.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>().sqrt();
                if length > 0.0 {
                    r.iter_mut()
                        .for_each(|v| *v = (f64::from(*v) / length) as f32);
                }
            }
        }
        Self { rows, cosine }
    }

    fn distance(&self, i: usize, j: usize) -> f64 {
        let mut sum = 0.0_f32;
        for (a, b) in self.rows[i].iter().zip(&self.rows[j]) {
            sum += (a - b) * (a - b);
        }
        // For unit vectors the squared distance is 2 (1 − cos).
        if self.cosine {
            f64::from(sum) / 2.0
        } else {
            f64::from(sum).sqrt()
        }
    }

    /// The `k` nearest others, the nearest first; of equal ones the first.
    fn nearest(&self, i: usize, k: usize) -> Vec<(f64, usize)> {
        let mut all: Vec<(f64, usize)> = (0..self.rows.len())
            .filter(|j| *j != i)
            .map(|j| (self.distance(i, j), j))
            .collect();
        let order = |a: &(f64, usize), b: &(f64, usize)| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1));
        if k < all.len() {
            all.select_nth_unstable_by(k, order);
            all.truncate(k);
        }
        all.sort_by(order);
        all
    }

    /// `count` rows, each the farthest from those before it; the first is
    /// the one nearest to the centre.
    fn spread(&self, count: usize) -> Vec<usize> {
        let n = self.rows.len();
        let dimensions = self.rows[0].len();
        let centre: Vec<f64> = (0..dimensions)
            .map(|c| self.rows.iter().map(|r| f64::from(r[c])).sum::<f64>() / n as f64)
            .collect();
        let off = |i: usize| -> f64 {
            self.rows[i]
                .iter()
                .zip(&centre)
                .map(|(v, c)| (f64::from(*v) - c).powi(2))
                .sum()
        };
        let first = (0..n)
            .reduce(|a, b| if off(b) < off(a) { b } else { a })
            .unwrap_or(0);
        let mut chosen = vec![first];
        let mut far: Vec<f64> = (0..n).map(|i| self.distance(i, first)).collect();
        while chosen.len() < count.min(n) {
            let next = (0..n)
                .reduce(|a, b| if far[b] > far[a] { b } else { a })
                .unwrap_or(0);
            // Only copies of chosen rows are left.
            if far[next] <= 0.0 {
                break;
            }
            chosen.push(next);
            for (i, f) in far.iter_mut().enumerate() {
                *f = f.min(self.distance(i, next));
            }
        }
        chosen
    }
}

/// The rows on their two principal axes, and the share of the variance those
/// show. Found by power iteration from a fixed start, so the result is always
/// the same; the sign of an axis is fixed by its largest component.
fn project(rows: &[Vec<f32>], watch: &Watch<'_>) -> Result<(Vec<[f64; 2]>, f64)> {
    let (n, d) = (rows.len(), rows[0].len());
    let mean: Vec<f64> = (0..d)
        .map(|c| rows.iter().map(|r| f64::from(r[c])).sum::<f64>() / n as f64)
        .collect();
    let total: f64 = rows
        .iter()
        .map(|r| {
            r.iter()
                .zip(&mean)
                .map(|(v, m)| (f64::from(*v) - m).powi(2))
                .sum::<f64>()
        })
        .sum();
    if total <= 0.0 {
        return Ok((vec![[0.0; 2]; n], 1.0));
    }
    let dot = |r: &[f32], axis: &[f64]| -> f64 {
        r.iter()
            .zip(&mean)
            .zip(axis)
            .map(|((v, m), a)| (f64::from(*v) - m) * a)
            .sum()
    };
    let parts: Vec<&[Vec<f32>]> = rows.chunks(n.div_ceil(16)).collect();
    let mut axes: Vec<Vec<f64>> = Vec::new();
    let mut shown = 0.0;
    for a in 0..2.min(d) {
        let mut axis: Vec<f64> = (0..d)
            .map(|i| 1.0 + ((i * 7 + a * 3) % 11) as f64)
            .collect();
        let mut strength = 0.0;
        for _ in 0..300 {
            for other in &axes {
                let along: f64 = axis.iter().zip(other).map(|(x, y)| x * y).sum();
                axis.iter_mut()
                    .zip(other)
                    .for_each(|(x, y)| *x -= along * y);
            }
            let length = axis.iter().map(|x| x * x).sum::<f64>().sqrt();
            if length <= 1e-300 {
                break;
            }
            axis.iter_mut().for_each(|x| *x /= length);
            let sums = parallel_with(
                &parts,
                16,
                &Watch {
                    cancel: watch.cancel,
                    progress: &|_, _| {},
                },
                || (),
                |(), part| {
                    let mut sum = vec![0.0; d];
                    for r in *part {
                        let along = dot(r, &axis);
                        for ((s, v), m) in sum.iter_mut().zip(r).zip(&mean) {
                            *s += along * (f64::from(*v) - m);
                        }
                    }
                    sum
                },
            )?;
            let mut next = vec![0.0; d];
            for sum in sums {
                next.iter_mut().zip(sum).for_each(|(x, y)| *x += y);
            }
            let now: f64 = next.iter().zip(&axis).map(|(x, y)| x * y).sum();
            let settled = (now - strength).abs() <= 1e-10 * now.abs();
            strength = now;
            if settled {
                break;
            }
            axis = next;
        }
        for other in &axes {
            let along: f64 = axis.iter().zip(other).map(|(x, y)| x * y).sum();
            axis.iter_mut()
                .zip(other)
                .for_each(|(x, y)| *x -= along * y);
        }
        let length = axis.iter().map(|x| x * x).sum::<f64>().sqrt();
        let largest = axis
            .iter()
            .copied()
            .reduce(|a, b| if b.abs() > a.abs() { b } else { a })
            .unwrap_or(1.0);
        if length > 1e-300 {
            let scale = length * largest.signum();
            axis.iter_mut().for_each(|x| *x /= scale);
        }
        shown += strength / total;
        axes.push(axis);
    }
    let points = rows
        .iter()
        .map(|r| {
            let at = |i: usize| axes.get(i).map_or(0.0, |axis| dot(r, axis));
            [at(0), at(1)]
        })
        .collect();
    Ok((points, shown.clamp(0.0, 1.0)))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use crate::snapshot::unwatched;

    #[test]
    fn the_plane_shows_the_two_longest_directions() {
        // Points on a tilted line with a little width across it.
        let (sin, cos) = 0.5_f64.sin_cos();
        let rows: Vec<Vec<f32>> = (0..40)
            .map(|i| {
                let along = f64::from(i) - 19.5;
                let across = if i % 2 == 0 { 0.5 } else { -0.5 };
                vec![
                    (along * cos - across * sin) as f32,
                    (along * sin + across * cos) as f32,
                    3.0,
                ]
            })
            .collect();
        let (points, shown) = unwatched(|w| project(&rows, w)).unwrap();
        assert!((shown - 1.0).abs() < 1e-6);
        // The variance is that of the integers, n (n² − 1) / 12 in all. The
        // alternating offset leans the axis by far less than a hundredth.
        let along: f64 = points.iter().map(|p| p[0] * p[0]).sum();
        assert!((along - 5330.0).abs() < 1.0, "{along}");
        assert!((points[39][0] - points[0][0]).abs() > 38.9);
    }

    #[test]
    fn neighbours_spread_and_doubt_are_as_counted_by_hand() {
        let rows: Vec<Vec<f32>> = [0.0, 1.0, 2.0, 10.0, 11.0, 12.5]
            .iter()
            .map(|x| vec![*x])
            .collect();
        let space = Space::new(&rows, VectorDistance::Euclidean);
        assert_eq!(space.nearest(1, 2), [(1.0, 0), (1.0, 2)]);
        assert_eq!(space.nearest(5, 1), [(1.5, 4)]);
        // The mean is 6.08: 10 is nearest, then the ends.
        assert_eq!(space.spread(3), [3, 0, 5]);
        let samples: Vec<SampleId> = (1..=6).map(SampleId::numbered).collect();
        let labels: Vec<Option<String>> = ["a", "a", "b", "b", "b", "b"]
            .iter()
            .map(|l| Some((*l).to_owned()))
            .collect();
        let nearest: Vec<_> = (0..6).map(|i| space.nearest(i, 2)).collect();
        // The third says b and lies among a.
        let found = doubtful(&samples, &labels, &nearest, 9);
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].sample.clone(), found[0].share),
            (SampleId::numbered(3), 1.0)
        );
    }

    #[test]
    fn the_cosine_distance_ignores_length() {
        let rows = vec![
            vec![1.0, 0.0],
            vec![9.0, 0.0],
            vec![0.0, 2.0],
            vec![-1.0, 0.0],
        ];
        let space = Space::new(&rows, VectorDistance::Cosine);
        assert!(space.distance(0, 1).abs() < 1e-7);
        assert!((space.distance(0, 2) - 1.0).abs() < 1e-6);
        assert!((space.distance(0, 3) - 2.0).abs() < 1e-6);
    }
}
