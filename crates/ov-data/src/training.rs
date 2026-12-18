//! Preparing data for training: the files a training program reads, and a
//! contract that says exactly what they are.
//!
//! Nothing is trained here. The steps stay apart: samples are *prepared*
//! (chosen, classes mapped, variations made), *exported* by a format, and
//! described; training, evaluating and deploying a model are other steps.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ov_core::data::{
    Acceptance, Annotation, AnnotationSchema, ClassRole, DataError, Derivation, Parameters,
    ResourceLink, ReviewState, Sample, SampleId, Shapes, Source,
};
use ov_core::training::TrainingTask;
use ov_core::{Image, PixelFormat};
use serde::{Deserialize, Serialize};

use crate::export::{Exported, Origin, write_samples};
use crate::files::{Result, digest, error, io, now, pretty};
use crate::manifest::{Author, Purpose};
use crate::query::{Query, Row};
use crate::run::WorkflowSource;
use crate::snapshot::{Snapshot, Watch};
use crate::store::Dataset;
use crate::transform::Recipe;

/// The file that describes prepared training data.
pub const TRAINING_FILE: &str = "openvision-training.json";
/// The most variations of one image.
const MAX_COPIES: u32 = 100;
/// The names of the two parts in the files.
const TRAIN: &str = "train";
const VALIDATION: &str = "validation";

/// What a task means for a dataset.
trait Served {
    fn usual_format(self) -> Option<(&'static str, Option<(&'static str, &'static str)>)>;
    fn learns(self, role: ClassRole) -> bool;
    fn served_by(self, annotation: &Annotation, schema: &AnnotationSchema) -> bool;
}

impl Served for TrainingTask {
    /// A format that keeps what the task needs, with its parameters.
    fn usual_format(self) -> Option<(&'static str, Option<(&'static str, &'static str)>)> {
        use TrainingTask as T;
        Some(match self {
            T::Classification => ("openvision.format.yolo", Some(("task", "classification"))),
            T::RotatedDetection => ("openvision.format.yolo", Some(("task", "rotated"))),
            T::Detection | T::InstanceSegmentation | T::Keypoints => {
                ("openvision.format.coco", None)
            }
            T::SemanticSegmentation | T::Anomaly => {
                ("openvision.format.masks", Some(("mode", "semantic")))
            }
            T::Text => ("openvision.format.records", None),
            T::MultiLabel | T::Pose | T::Embedding => return None,
        })
    }

    /// Whether classes of a role are among what the task learns.
    fn learns(self, role: ClassRole) -> bool {
        match self {
            Self::Classification | Self::MultiLabel | Self::Embedding => role == ClassRole::Label,
            Self::Anomaly => !matches!(role, ClassRole::Background | ClassRole::Ignore),
            _ => matches!(role, ClassRole::Object | ClassRole::Region),
        }
    }

    /// Whether an annotation shows something the task learns.
    fn served_by(self, a: &Annotation, schema: &AnnotationSchema) -> bool {
        let role = schema.class(&a.class).map(|c| c.role);
        match self {
            Self::Classification | Self::MultiLabel | Self::Embedding => {
                role == Some(ClassRole::Label)
            }
            Self::Anomaly => role.is_some_and(|r| self.learns(r)),
            Self::Text => a.text.as_ref().is_some_and(|t| !t.unreadable),
            Self::Keypoints => a
                .geometry
                .as_ref()
                .is_some_and(|g| g.ty.as_str() == crate::LANDMARKS),
            Self::Detection
            | Self::RotatedDetection
            | Self::Pose
            | Self::SemanticSegmentation
            | Self::InstanceSegmentation => {
                a.geometry.is_some() && matches!(role, Some(ClassRole::Object | ClassRole::Region))
            }
        }
    }
}

/// Further images made from those of the training part.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Augmentation {
    pub recipe: Recipe,
    /// Variations of every image, besides the image itself.
    pub copies: u32,
}

/// Proposals nobody has accepted, as labels that are trusted less. They are
/// never used to validate or to test with, and the contract counts them.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeakLabels {
    /// The least score of a proposal; one without a score is left out.
    pub minimum_score: f64,
    /// What such a label counts beside one that is ground truth, above 0 and
    /// at most 1.
    pub weight: f64,
}

/// Which annotations are learned from.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Trust {
    /// Only what a person accepted in a review. Otherwise everything that is
    /// ground truth: what people drew and what was imported count, too.
    pub reviewed_only: bool,
    /// Leaves out annotations marked as difficult.
    pub without_difficult: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub weak: Option<WeakLabels>,
}

impl Trust {
    fn check(&self) -> Result<()> {
        match self.weak {
            Some(w)
                if !(w.weight > 0.0
                    && w.weight <= 1.0
                    && (0.0..=1.0).contains(&w.minimum_score)) =>
            {
                error(
                    "invalid-parameter",
                    "weak labels have a weight above 0 and at most 1, and a score from 0 to 1",
                )
            }
            _ => Ok(()),
        }
    }

    fn truth(&self, a: &Annotation) -> bool {
        a.is_truth()
            && !(self.reviewed_only && a.state != ReviewState::Accepted)
            && !(self.without_difficult && a.difficult)
    }

    /// Whether a proposal serves as a weak label.
    fn weak(&self, a: &Annotation) -> bool {
        self.weak.is_some_and(|w| {
            a.state == ReviewState::Proposed
                && matches!(
                    a.source,
                    Source::Model | Source::Classical | Source::Propagation
                )
                && a.score.is_some_and(|s| s >= w.minimum_score)
        })
    }
}

/// What a sample without anything to learn means. "Nobody drew anything"
/// and "there is nothing" are not the same.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unmarked {
    /// An example without anything if a person accepted the sample or said
    /// that the part is good; left out otherwise.
    #[default]
    Reviewed,
    LeaveOut,
    /// An example without anything in any case.
    Background,
}

/// Which data a model learns from.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataChoice {
    pub task: TrainingTask,
    /// A frozen version: what a model learned from has to stay known.
    pub version: String,
    pub training: Query,
    /// Chooses the checkpoint and ends a training early. A model is judged
    /// with other samples.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub validation: Option<Query>,
    /// Partitions the model will be tested on. They are named in the
    /// contract and nothing of them is read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub test: Vec<String>,
    /// Classes the model learns as another one, or (`null`) not at all.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts",
        ts(as = "Option<BTreeMap<String, Option<String>>>", optional)
    )]
    pub classes: BTreeMap<String, Option<String>>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<Trust>", optional))]
    pub trust: Trust,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<Unmarked>", optional))]
    pub unmarked: Unmarked,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub augmentation: Option<Augmentation>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrainingRequest {
    pub task: TrainingTask,
    /// A frozen version: what a model learned from has to stay known.
    pub version: String,
    /// A folder that does not exist or is empty.
    pub target: String,
    pub training: Query,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub validation: Option<Query>,
    /// Partitions the model will be tested on. They are named in the
    /// contract and nothing of them is written.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub test: Vec<String>,
    /// The usual one of the task when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub format: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts",
        ts(as = "Option<BTreeMap<String, ov_core::data::FieldValue>>", optional)
    )]
    pub parameters: Parameters,
    /// Classes the model learns as another one, or (`null`) not at all.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts",
        ts(as = "Option<BTreeMap<String, Option<String>>>", optional)
    )]
    pub classes: BTreeMap<String, Option<String>>,
    /// The workflow that prepares an image for the model, so that training
    /// and inspection do the same. It is named, not carried out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub preprocessing: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<Trust>", optional))]
    pub trust: Trust,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<Unmarked>", optional))]
    pub unmarked: Unmarked,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub augmentation: Option<Augmentation>,
}

impl TrainingRequest {
    fn choice(&self) -> DataChoice {
        DataChoice {
            task: self.task,
            version: self.version.clone(),
            training: self.training.clone(),
            validation: self.validation.clone(),
            test: self.test.clone(),
            classes: self.classes.clone(),
            trust: self.trust,
            unmarked: self.unmarked,
            augmentation: self.augmentation.clone(),
        }
    }
}

/// One part of the data.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrainingPart {
    pub query: Query,
    /// Samples of the dataset.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples: u64,
    /// Images made from them.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub variations: u64,
    /// Different physical parts, as far as they are recorded. Variations
    /// add none.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub independent: u64,
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub partitions: BTreeMap<String, u64>,
    /// Annotations of every class, after the mapping.
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub classes: BTreeMap<String, u64>,
    /// How many of these annotations nobody accepted (weak labels).
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub weak: u64,
    /// SHA-256 over the ids of the samples in their order.
    #[serde(default)]
    pub membership: String,
}

/// A partition the model is tested on later.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TestReference {
    pub partition: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub samples: u64,
    pub locked: bool,
    /// The checksum of the list of its samples.
    pub membership: String,
}

/// A class a model learns.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LearnedClass {
    pub id: String,
    pub name: String,
    pub role: ClassRole,
    /// Classes of the dataset that became this one.
    pub from: BTreeSet<String>,
}

/// What a training program needs to know, and what is needed to say later
/// what a model was made from.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrainingContract {
    pub format: String,
    pub format_version: u32,
    pub created: String,
    pub by: Author,
    pub task: TrainingTask,
    pub dataset: ResourceLink,
    pub schema: AnnotationSchema,
    /// What is learned; which number the format gives a class is in its own
    /// files.
    pub classes: Vec<LearnedClass>,
    pub training: TrainingPart,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub validation: Option<TrainingPart>,
    pub test: Vec<TestReference>,
    /// How the files are written.
    pub written_as: String,
    #[cfg_attr(feature = "ts", ts(type = "Record<string, unknown>"))]
    pub parameters: Parameters,
    /// The checksum of the list of all files, in `openvision-export.json`.
    pub files: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub preprocessing: Option<ResourceLink>,
    #[serde(default)]
    pub trust: Trust,
    #[serde(default)]
    pub unmarked: Unmarked,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub augmentation: Option<Augmentation>,
    /// Which sample every variation was made from, and how.
    pub variations: BTreeMap<SampleId, Derivation>,
    pub warnings: Vec<String>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Prepared {
    pub contract: TrainingContract,
    pub export: Exported,
}

/// An image as a PNG file.
pub fn encode_png(image: &Image) -> Result<Vec<u8>> {
    let (w, h) = (image.width(), image.height());
    let data: Vec<u8> = (0..h as usize)
        .flat_map(|y| image.row(y).iter().copied())
        .collect();
    let made: Option<image::DynamicImage> = match image.format() {
        PixelFormat::Gray8 => image::GrayImage::from_raw(w, h, data).map(Into::into),
        PixelFormat::Rgb8 => image::RgbImage::from_raw(w, h, data).map(Into::into),
        PixelFormat::Rgba8 => image::RgbaImage::from_raw(w, h, data).map(Into::into),
        other => {
            return error(
                "unsupported-image",
                format!("an image of format {other:?} is not written"),
            );
        }
    };
    let made = made.ok_or_else(|| DataError::new("internal", "an image of inconsistent size"))?;
    let mut bytes = std::io::Cursor::new(Vec::new());
    made.write_to(&mut bytes, image::ImageFormat::Png)
        .map_err(|e| DataError::new("write-failed", format!("cannot encode a PNG: {e}")))?;
    Ok(bytes.into_inner())
}

/// Samples a query finds, with the annotations that are learned from.
fn chosen(
    snapshot: &Snapshot,
    query: &Query,
    trust: &Trust,
    weak: bool,
    watch: &Watch<'_>,
) -> Result<Vec<Sample>> {
    let mut samples = Vec::new();
    snapshot.for_each(watch, |sample| {
        if query.holds(&Row::of(sample), &snapshot.header().schema) {
            let mut sample = (**sample).clone();
            sample
                .annotations
                .retain(|a| trust.truth(a) || (weak && trust.weak(a)));
            samples.push(sample);
        }
        Ok(())
    })?;
    Ok(samples)
}

fn part(query: &Query, samples: &[Sample], made: &[Sample]) -> TrainingPart {
    let ids: Vec<&str> = samples.iter().map(|s| s.id.as_str()).collect();
    let mut p = TrainingPart {
        query: query.clone(),
        samples: samples.len() as u64,
        variations: made.len() as u64,
        independent: 0,
        partitions: BTreeMap::new(),
        classes: BTreeMap::new(),
        weak: 0,
        membership: format!("sha256:{}", digest(ids.join("\n").as_bytes())),
    };
    let mut groups = BTreeSet::new();
    for s in samples {
        groups.insert(s.group.as_deref().unwrap_or(s.id.as_str()));
        let of = s.partition.clone().unwrap_or_default();
        *p.partitions.entry(of).or_default() += 1;
        p.weak += s.annotations.iter().filter(|a| !a.is_truth()).count() as u64;
    }
    p.independent = groups.len() as u64;
    for a in samples.iter().chain(made).flat_map(|s| &s.annotations) {
        *p.classes.entry(a.class.clone()).or_default() += 1;
    }
    p
}

/// What ties samples of two parts: the same thing, or the same picture.
fn shared(a: &[Sample], b: &[Sample]) -> Vec<String> {
    let mut notes = Vec::new();
    let groups: BTreeSet<&String> = a.iter().filter_map(|s| s.group.as_ref()).collect();
    let both = b
        .iter()
        .filter(|s| s.group.as_ref().is_some_and(|g| groups.contains(g)))
        .count();
    if both > 0 {
        notes.push(format!(
            "{both} samples to validate with show parts that are learned from, too: validation \
             will look better than it is"
        ));
    }
    let pictures: BTreeSet<&str> = a
        .iter()
        .flat_map(|s| s.images.iter().map(|i| i.sha256.as_str()))
        .collect();
    let known = |s: &Sample| {
        s.images
            .iter()
            .any(|i| pictures.contains(i.sha256.as_str()))
    };
    let both = b.iter().filter(|s| known(s)).count();
    if both > 0 {
        notes.push(format!(
            "{both} samples to validate with have an image that is learned from"
        ));
    }
    notes
}

/// Whether a sample is labelled, and only as good.
fn normal(sample: &Sample, schema: &AnnotationSchema) -> bool {
    let mut labels = sample
        .annotations
        .iter()
        .filter_map(|a| schema.class(&a.class))
        .filter(|c| c.role == ClassRole::Label)
        .peekable();
    labels.peek().is_some() && labels.all(|c| c.acceptance == Acceptance::Accept)
}

/// Whether somebody said that there is nothing to find on a sample.
fn nothing_there(sample: &Sample, schema: &AnnotationSchema) -> bool {
    sample.state == Some(ReviewState::Accepted) || normal(sample, schema)
}

/// Samples made from others, with their files.
#[derive(Default)]
struct Made {
    samples: Vec<Sample>,
    files: BTreeMap<SampleId, Vec<u8>>,
    origins: BTreeMap<SampleId, Derivation>,
    warnings: Vec<String>,
}

impl Augmentation {
    fn make(
        &self,
        snapshot: &Snapshot,
        shapes: Shapes<'_>,
        samples: &[Sample],
        watch: &Watch<'_>,
    ) -> Result<Made> {
        let header = snapshot.header();
        let mut made = Made::default();
        let (mut unchanged, mut lost) = (0u64, 0u64);
        // Not the dataset's: these samples exist in the files only.
        let mut next = header.next_sample;
        for (i, sample) in samples.iter().enumerate() {
            watch.step(i as u64, samples.len() as u64)?;
            let Some(image) = sample.images.first() else {
                continue;
            };
            let pixels = snapshot.reader().pixels(image)?;
            for copy in 1..=self.copies {
                let about = format!("{}/{copy}", sample.id);
                let varied = self.recipe.vary(
                    shapes.registry(),
                    &header.schema,
                    &about,
                    &pixels,
                    &sample.annotations,
                )?;
                let Some(varied) = varied else {
                    lost += 1;
                    continue;
                };
                if varied.variation.steps.is_empty() {
                    // The same picture again teaches nothing.
                    unchanged += 1;
                    continue;
                }
                let bytes = encode_png(&varied.image)?;
                let mut new = sample.clone();
                new.id = SampleId::numbered(next);
                next += 1;
                new.name = format!("{}~{copy}", sample.name);
                new.annotations = varied.annotations;
                new.images.truncate(1);
                for i in &mut new.images {
                    i.sha256 = digest(&bytes);
                    i.extension = "png".into();
                    i.bytes = bytes.len() as u64;
                    (i.width, i.height) = (varied.image.width(), varied.image.height());
                    // It describes the original camera.
                    i.calibration = None;
                }
                let origin = Derivation {
                    from: sample.id.clone(),
                    operation: "augmentation".into(),
                    parameters: serde_json::to_value(&varied.variation)
                        .map_err(|e| DataError::new("internal", e.to_string()))?,
                };
                new.derived = Some(origin.clone());
                made.origins.insert(new.id.clone(), origin);
                made.files.insert(new.id.clone(), bytes);
                made.samples.push(new);
            }
        }
        if unchanged > 0 {
            made.warnings.push(format!(
                "{unchanged} variations were left out because no step was taken"
            ));
        }
        if lost > 0 {
            made.warnings.push(format!(
                "{lost} variations were left out because they no longer show a required class"
            ));
        }
        Ok(made)
    }
}

/// The data a model learns from, before it is written in any form.
#[derive(Debug)]
pub struct SelectedData {
    pub snapshot: Snapshot,
    /// The classes that are learned, with those that say what to leave out.
    pub schema: AnnotationSchema,
    /// The training samples, then the variations made of them.
    pub training: Vec<Sample>,
    pub validation: Vec<Sample>,
    /// The pictures of the variations, as PNG files.
    pub files: BTreeMap<SampleId, Vec<u8>>,
    /// Everything about it except how it is written.
    pub contract: TrainingContract,
    uses: Vec<(Query, Purpose)>,
}

impl DataChoice {
    /// Checks the mapping of classes.
    fn check_classes(&self, schema: &AnnotationSchema) -> Result<()> {
        for (from, to) in &self.classes {
            for id in [Some(from), to.as_ref()].into_iter().flatten() {
                if schema.class(id).is_none() {
                    return error("unknown-class", format!("there is no class `{id}`"));
                }
            }
            let role = |id: &str| schema.class(id).map(|c| c.role);
            if let Some(to) = to {
                if role(to) != role(from) || self.classes.contains_key(to) {
                    return error(
                        "invalid-parameter",
                        format!(
                            "`{from}` cannot become `{to}`: it has another role or is mapped \
                             itself"
                        ),
                    );
                }
            }
        }
        Ok(())
    }

    /// The classes that are learned, with those that say what to leave out.
    fn learned(&self, schema: &AnnotationSchema) -> AnnotationSchema {
        let mut schema = schema.clone();
        schema.classes.retain(|c| {
            (self.task.learns(c.role) || c.role == ClassRole::Ignore)
                && !self.classes.contains_key(&c.id)
        });
        schema
    }

    fn map_classes(&self, samples: &mut [Sample], learned: &AnnotationSchema) {
        for s in samples {
            s.annotations.retain_mut(|a| {
                match self.classes.get(&a.class) {
                    Some(None) => return false,
                    Some(Some(to)) => a.class.clone_from(to),
                    None => {}
                }
                learned.class(&a.class).is_some()
            });
        }
    }

    /// What is wrong with the two parts, or keeps them from serving well.
    fn check_parts(
        &self,
        training: &[Sample],
        validation: &[Sample],
        schema: &AnnotationSchema,
    ) -> Result<Vec<String>> {
        if training.is_empty() {
            return error("nothing-to-export", "no sample fulfils the training query");
        }
        let learned: BTreeSet<&SampleId> = training.iter().map(|s| &s.id).collect();
        if let Some(s) = validation.iter().find(|s| learned.contains(&s.id)) {
            return error(
                "parts-overlap",
                format!("`{}` is in both the training and the validation part", s.id),
            );
        }
        let mut warnings = shared(training, validation);
        if validation.is_empty() {
            warnings.push("there is no validation part".into());
        }
        if self.task == TrainingTask::Anomaly {
            if let Some(s) = training.iter().find(|s| !normal(s, schema)) {
                return error(
                    "abnormal-in-training",
                    format!(
                        "`{}` is not labelled as good: what is normal is learned from good \
                         samples only",
                        s.id
                    ),
                );
            }
            if !validation.is_empty() && validation.iter().all(|s| normal(s, schema)) {
                warnings.push(
                    "the validation part has no abnormal sample: it cannot show what is found"
                        .into(),
                );
            }
        }
        Ok(warnings)
    }
}

impl Dataset {
    /// Refuses samples that are in a locked partition by now, and copies of
    /// their pictures. The version a model learns from may be older than the
    /// lock, and a sample may have moved since.
    fn refuse_locked<'s>(
        &self,
        samples: impl Iterator<Item = &'s Sample>,
        watch: &Watch<'_>,
    ) -> Result<()> {
        let now = self.snapshot(None)?;
        let locked = |s: &Sample| {
            let id = s.partition.as_deref()?;
            now.header().partition(id).filter(|p| p.locked)
        };
        if !now.header().partitions.iter().any(|p| p.locked) {
            return Ok(());
        }
        let (mut ids, mut pictures) = (BTreeSet::new(), BTreeSet::new());
        for s in samples {
            ids.insert(s.id.clone());
            pictures.extend(s.images.iter().map(|i| i.sha256.clone()));
        }
        let (mut same, mut copies) = (BTreeMap::new(), BTreeMap::new());
        now.for_each(watch, |s| {
            if let Some(p) = locked(s) {
                let copy = || s.images.iter().any(|i| pictures.contains(&i.sha256));
                if ids.contains(&s.id) {
                    *same.entry(p.id.clone()).or_insert(0u64) += 1;
                } else if copy() {
                    *copies.entry(p.id.clone()).or_insert(0u64) += 1;
                }
            }
            Ok(())
        })?;
        if let Some((id, n)) = same.first_key_value() {
            return error(
                "partition-locked",
                format!(
                    "{n} of the samples are in partition `{id}` by now, which is locked and \
                     serves evaluation only"
                ),
            );
        }
        if let Some((id, n)) = copies.first_key_value() {
            return error(
                "partition-locked",
                format!(
                    "{n} pictures of the locked partition `{id}` are among the samples under \
                     another id: what is learned from would be tested on"
                ),
            );
        }
        Ok(())
    }

    /// Chooses what a model learns from: samples, annotations, classes and
    /// variations, with the contract that says so. Locked partitions are
    /// refused. Nothing is written and no use is recorded.
    pub fn select_training(
        &self,
        choice: &DataChoice,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<SelectedData> {
        let snapshot = self.version(&choice.version)?;
        let header = snapshot.header().clone();
        let schema = &header.schema;
        let registry = self.registry().clone();
        choice.check_classes(schema)?;
        choice.trust.check()?;
        let mut warnings = Vec::new();
        if let Some(a) = &choice.augmentation {
            if !(1..=MAX_COPIES).contains(&a.copies) || a.recipe.steps.is_empty() {
                return error(
                    "invalid-parameter",
                    format!("an augmentation has steps and 1 to {MAX_COPIES} variations"),
                );
            }
            warnings.extend(a.recipe.check(&registry, schema)?);
        }

        // May they be used at all? What a validation set says changes the
        // model, too.
        let mut uses = vec![(choice.training.clone(), Purpose::Training)];
        uses.extend(choice.validation.clone().map(|q| (q, Purpose::Tuning)));
        for (query, purpose) in &uses {
            warnings.extend(snapshot.may_use(query, *purpose, watch)?.warnings);
        }
        let mut training = chosen(&snapshot, &choice.training, &choice.trust, true, watch)?;
        let mut validation = match &choice.validation {
            Some(query) => chosen(&snapshot, query, &choice.trust, false, watch)?,
            None => Vec::new(),
        };
        self.refuse_locked(training.iter().chain(&validation), watch)?;
        warnings.extend(choice.check_parts(&training, &validation, schema)?);
        if !training.iter().any(|s| choice.serves(s, schema)) {
            return error(
                "nothing-to-learn",
                "no training sample has an annotation this task learns from",
            );
        }
        choice.leave_out(&mut training, schema, "training", &mut warnings);
        choice.leave_out(&mut validation, schema, "validation", &mut warnings);
        let taught = choice.learned(schema);
        choice.map_classes(&mut training, &taught);
        choice.map_classes(&mut validation, &taught);
        if !training.iter().any(|s| {
            s.annotations
                .iter()
                .any(|a| choice.task.served_by(a, schema))
        }) {
            return error(
                "nothing-to-learn",
                "no training sample has an annotation of a class that is learned",
            );
        }
        let test = test_references(&snapshot, &choice.test, watch)?;
        let made = match &choice.augmentation {
            Some(a) => a.make(&snapshot, Shapes::new(&registry), &training, watch)?,
            None => Made::default(),
        };
        warnings.extend(made.warnings);
        let becomes = |id: &str| -> BTreeSet<String> {
            let all = choice.classes.iter();
            all.filter(|(_, to)| to.as_deref() == Some(id))
                .map(|(from, _)| from.clone())
                .collect()
        };
        let classes = taught
            .classes
            .iter()
            .filter(|c| c.role != ClassRole::Ignore)
            .map(|c| LearnedClass {
                id: c.id.clone(),
                name: c.name.clone(),
                role: c.role,
                from: becomes(&c.id),
            })
            .collect();
        let contract = TrainingContract {
            format: "openvision.training-data".into(),
            format_version: 1,
            created: now(),
            by: by.clone(),
            task: choice.task,
            dataset: self.record(&choice.version)?.link(&header.name),
            schema: schema.clone(),
            classes,
            training: part(&choice.training, &training, &made.samples),
            validation: choice
                .validation
                .as_ref()
                .map(|q| part(q, &validation, &[])),
            test,
            written_as: String::new(),
            parameters: Parameters::new(),
            files: String::new(),
            preprocessing: None,
            trust: choice.trust,
            unmarked: choice.unmarked,
            augmentation: choice.augmentation.clone(),
            variations: made.origins,
            warnings,
        };
        training.extend(made.samples);
        Ok(SelectedData {
            snapshot,
            schema: taught,
            training,
            validation,
            files: made.files,
            contract,
            uses,
        })
    }

    /// Writes down which partitions a training uses, and for what.
    pub fn record_training(
        &mut self,
        data: &SelectedData,
        detail: &str,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<()> {
        for (query, purpose) in &data.uses {
            self.record_use(&data.snapshot, query, *purpose, detail, by, watch)?;
        }
        Ok(())
    }

    /// Writes training data with its contract. The use of the partitions is
    /// recorded; a locked one is refused.
    pub fn prepare_training(
        &mut self,
        request: &TrainingRequest,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<Prepared> {
        let registry = self.registry().clone();
        let usual = request.task.usual_format();
        let Some(format) = request.format.clone().or(usual.map(|(f, _)| f.into())) else {
            return error(
                "format-unsupported",
                format!("no format is usual for `{}`: name one", request.task.name()),
            );
        };
        let mut parameters = request.parameters.clone();
        if let (None, Some((_, Some((key, value))))) = (&request.format, usual) {
            parameters.entry(key.into()).or_insert_with(|| value.into());
        }
        let contribution = registry.data().find("format", &format)?;
        if !contribution.as_format().is_some_and(|f| f.exports) {
            return error("format-unsupported", format!("`{format}` is not written"));
        }
        let preprocessing = match &request.preprocessing {
            Some(path) => Some(WorkflowSource::load(Path::new(path))?.link),
            None => None,
        };
        let data = self.select_training(&request.choice(), by, watch)?;
        // Written down before the first file exists.
        let detail = format!("training data in `{}`", request.target);
        self.record_training(&data, &detail, by, watch)?;
        let mut samples = data.training;
        for s in &mut samples {
            s.partition = Some(TRAIN.into());
        }
        for mut s in data.validation {
            s.partition = Some(VALIDATION.into());
            samples.push(s);
        }
        let record = self.record(&request.version)?;
        let header = data.snapshot.header();
        let export = write_samples(
            contribution,
            &data.snapshot,
            &data.schema,
            &samples,
            &data.files,
            Path::new(&request.target),
            Shapes::new(&registry),
            true,
            Origin {
                format: "openvision.export",
                format_version: 1,
                dataset: self.id(),
                name: &header.name,
                version: &request.version,
                manifest: Some(format!("sha256:{}", record.manifest)),
                license: &header.license,
                attribution: &header.attribution,
                written_as: &format,
                parameters: &parameters,
                query: &request.training,
                purpose: Some(Purpose::Training),
                unconfirmed: request.trust.weak.is_some(),
                samples: BTreeMap::new(),
                losses: &[],
                files: BTreeMap::new(),
            },
        )?;
        let mut contract = data.contract;
        (contract.warnings).extend(export.report.losses.iter().map(|l| l.message.clone()));
        contract.written_as = format;
        contract.parameters = parameters;
        contract.files = format!("sha256:{}", export.checksum);
        contract.preprocessing = preprocessing;
        let file = Path::new(&request.target).join(TRAINING_FILE);
        std::fs::write(&file, pretty(&contract)?).map_err(io(&file, "write"))?;
        Ok(Prepared { contract, export })
    }
}

impl DataChoice {
    fn serves(&self, sample: &Sample, schema: &AnnotationSchema) -> bool {
        let mut all = sample.annotations.iter();
        all.any(|a| self.task.served_by(a, schema))
    }

    /// Whether an annotation says that something is wrong, with a class that
    /// is left out.
    fn hides(&self, a: &Annotation, schema: &AnnotationSchema) -> bool {
        matches!(self.classes.get(&a.class), Some(None))
            && schema.class(&a.class).is_some_and(|c| {
                TrainingTask::Anomaly.learns(c.role)
                    && !(c.role == ClassRole::Label && c.acceptance == Acceptance::Accept)
            })
    }

    /// Leaves out samples of which nobody said what they show.
    fn leave_out(
        &self,
        samples: &mut Vec<Sample>,
        schema: &AnnotationSchema,
        part: &str,
        warnings: &mut Vec<String>,
    ) {
        use TrainingTask as T;
        // One class, one text, one set of points: without it there is no
        // example at all.
        let needs_one = matches!(
            self.task,
            T::Classification | T::Embedding | T::Text | T::Keypoints
        );
        let (mut unsaid, mut empty, mut unlearned) = (0, 0, 0);
        samples.retain(|s| {
            // Without what is wrong with it, it would pass for a good one.
            if self.task == T::Anomaly && s.annotations.iter().any(|a| self.hides(a, schema)) {
                unlearned += 1;
                return false;
            }
            if self.serves(s, schema) {
                return true;
            }
            let background = match self.unmarked {
                Unmarked::Background => true,
                Unmarked::LeaveOut => false,
                Unmarked::Reviewed => nothing_there(s, schema),
            };
            if background && !needs_one {
                empty += 1;
                return true;
            }
            unsaid += 1;
            false
        });
        if unsaid > 0 {
            warnings.push(format!(
                "{unsaid} {part} samples were left out: nothing of this task is annotated on them, \
                 and that does not say that there is nothing"
            ));
        }
        if unlearned > 0 {
            warnings.push(format!(
                "{unlearned} {part} samples were left out: what is wrong with them is of a class \
                 that is not learned"
            ));
        }
        if empty > 0 {
            warnings.push(format!(
                "{empty} {part} samples are examples without anything to find"
            ));
        }
    }
}

fn test_references(
    snapshot: &Snapshot,
    wanted: &[String],
    watch: &Watch<'_>,
) -> Result<Vec<TestReference>> {
    let mut members: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for id in wanted {
        if snapshot.header().partition(id).is_none() {
            return error("unknown-partition", format!("there is no partition `{id}`"));
        }
        members.insert(id, Vec::new());
    }
    snapshot.for_each(watch, |s| {
        if let Some(list) = s.partition.as_deref().and_then(|p| members.get_mut(p)) {
            list.push(s.id.to_string());
        }
        Ok(())
    })?;
    Ok(members
        .into_iter()
        .map(|(id, list)| TestReference {
            partition: id.into(),
            samples: list.len() as u64,
            locked: snapshot.header().partition(id).is_some_and(|p| p.locked),
            membership: format!("sha256:{}", digest(list.join("\n").as_bytes())),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use crate::testing::{Folder, add, create, folder, me};
    use crate::{Condition, DataEdit, FreezeRequest, NewAnnotation, unwatched};
    use serde_json::json;

    /// Eight plates: 1 to 4 to learn from, 5 and 6 to validate with, 7 and
    /// 8 to test on. Odd ones are good, even ones have a scratch.
    fn plates() -> (Folder, Dataset) {
        let root = folder("training");
        let mut d = create(&root);
        let ids = add(&mut d, 8);
        let mut edits = Vec::new();
        for (i, id) in ids.iter().enumerate() {
            let mut annotations = vec![json!({"class": if i % 2 == 0 { "good" } else { "bad" }})];
            if i % 2 == 1 {
                annotations.push(json!({"class": "scratch", "geometry": {
                    "type": "std.rectangle",
                    "value": {"center": {"x": 5.0, "y": 4.0}, "width": 2.0, "height": 2.0},
                }}));
            }
            let annotations: Vec<NewAnnotation> =
                serde_json::from_value(annotations.into()).unwrap();
            edits.push(DataEdit::Annotate {
                sample: id.clone(),
                annotations,
            });
            let partition = ["train", "train", "validation", "test"][i / 2];
            edits.push(DataEdit::SetPartition {
                samples: id.into(),
                partition: Some(partition.into()),
            });
        }
        let all = DataEdit::Batch {
            summary: "plates".into(),
            edits,
        };
        d.apply(&all, &me(), None).unwrap();
        freeze(&mut d);
        (root, d)
    }

    fn freeze(d: &mut Dataset) {
        let request = FreezeRequest {
            message: "ready".into(),
            ..FreezeRequest::default()
        };
        unwatched(|w| d.freeze(&request, &me(), w)).unwrap();
    }

    fn request(root: &Folder, task: TrainingTask) -> TrainingRequest {
        TrainingRequest {
            task,
            version: "v0001".into(),
            target: root.join("out").to_string_lossy().into_owned(),
            training: Condition::partition("train").into(),
            validation: Some(Condition::partition("validation").into()),
            test: vec!["test".into()],
            format: None,
            parameters: Parameters::new(),
            classes: BTreeMap::new(),
            preprocessing: None,
            trust: Trust::default(),
            unmarked: Unmarked::default(),
            augmentation: None,
        }
    }

    fn prepare(d: &mut Dataset, r: &TrainingRequest) -> Result<Prepared> {
        unwatched(|w| d.prepare_training(r, &me(), w))
    }

    #[test]
    fn a_contract_says_what_is_learned_and_the_test_part_stays_out() {
        let (root, mut d) = plates();
        let mut r = request(&root, TrainingTask::Detection);
        r.classes.insert("scratch".into(), Some("defect".into()));
        let made = prepare(&mut d, &r).unwrap();
        let c = &made.contract;
        assert_eq!((c.training.samples, c.training.independent), (4, 4));
        assert_eq!(c.training.classes["defect"], 2);
        assert!(!c.training.classes.contains_key("scratch"));
        assert_eq!(c.validation.as_ref().unwrap().samples, 2);
        assert_eq!((c.test[0].samples, c.test[0].locked), (2, false));
        assert!(c.dataset.checksum.as_ref().unwrap().starts_with("sha256:"));
        // Labels of whole plates are not learned by a detector, and neither
        // is a class that became another one.
        let learned: Vec<&str> = c.classes.iter().map(|c| c.id.as_str()).collect();
        assert!(!learned.contains(&"good") && !learned.contains(&"scratch"));
        let defect = c.classes.iter().find(|c| c.id == "defect").unwrap();
        assert!(defect.from.contains("scratch"));

        // The files hold six samples, and the written contract is this one.
        let out = root.join("out");
        let count = |part: &str| {
            let file = out.join(format!("annotations/instances_{part}.json"));
            let file: serde_json::Value = crate::read_json(&file).unwrap();
            let of = |key: &str| file[key].as_array().unwrap().len();
            (of("images"), of("annotations"))
        };
        assert_eq!((count("train"), count("validation")), ((4, 2), (2, 1)));
        assert!(!out.join("annotations/instances_test.json").exists());
        let written: TrainingContract = crate::read_json(&out.join(TRAINING_FILE)).unwrap();
        assert_eq!(&written, c);
        // What was used is on record; the test partition was not.
        let draft = d.draft();
        let uses = |id: &str| draft.header().partition(id).unwrap().uses.len();
        assert_eq!((uses("train"), uses("validation"), uses("test")), (1, 1, 0));
    }

    #[test]
    fn a_locked_partition_is_not_learned_from() {
        let (root, mut d) = plates();
        let lock = DataEdit::LockPartition {
            partition: "test".into(),
            locked: true,
            reason: "final".into(),
        };
        d.apply(&lock, &me(), None).unwrap();
        freeze(&mut d);
        let mut r = request(&root, TrainingTask::Detection);
        r.version = "v0002".into();
        let named = r.clone();
        r.training = Query::default();
        r.validation = None;
        assert_eq!(prepare(&mut d, &r).unwrap_err().code, "partition-locked");
        assert!(!root.join("out").exists());
        // Naming it as the test part is fine.
        assert!(prepare(&mut d, &named).unwrap().contract.test[0].locked);
    }

    #[test]
    fn what_is_normal_is_learned_from_good_samples() {
        let (root, mut d) = plates();
        let mut r = request(&root, TrainingTask::Anomaly);
        let refused = prepare(&mut d, &r).unwrap_err();
        assert_eq!(refused.code, "abnormal-in-training");
        r.training = Condition::listed([1, 3].map(SampleId::numbered)).into();
        let c = prepare(&mut d, &r).unwrap().contract;
        assert_eq!(c.training.samples, 2);
        // The abnormal one is kept to validate with.
        assert_eq!(c.validation.unwrap().classes["bad"], 1);

        let choose = |d: &Dataset, r: &TrainingRequest| {
            unwatched(|w| d.select_training(&r.choice(), &me(), w))
                .unwrap()
                .contract
        };
        // Without the class that says what is wrong it is no good one.
        for class in ["bad", "scratch"] {
            r.classes = BTreeMap::from([(class.to_owned(), None)]);
            let c = choose(&d, &r);
            assert_eq!(c.validation.as_ref().unwrap().samples, 1, "{class}");
            let said = |w: &String| w.contains("of a class that is not learned");
            assert!(c.warnings.iter().any(said), "{:?}", c.warnings);
        }
        // Neither is one of which nobody said anything.
        r.classes.clear();
        let bare = DataEdit::RemoveAnnotations {
            sample: SampleId::numbered(6),
            annotations: (d
                .draft()
                .get(&SampleId::numbered(6))
                .unwrap()
                .annotations
                .iter())
            .map(|a| a.id.clone())
            .collect(),
        };
        d.apply(&bare, &me(), None).unwrap();
        let request = FreezeRequest {
            message: "bare".into(),
            ..FreezeRequest::default()
        };
        unwatched(|w| d.freeze(&request, &me(), w)).unwrap();
        r.version = "v0002".into();
        let c = choose(&d, &r);
        assert_eq!(c.validation.unwrap().samples, 1);
        r.unmarked = Unmarked::Background;
        let c = choose(&d, &r);
        assert_eq!(c.validation.unwrap().samples, 2);
    }

    #[test]
    fn what_is_locked_by_now_is_learned_from_in_no_version() {
        let (root, mut d) = plates();
        let r = request(&root, TrainingTask::Detection);
        let choose = |d: &Dataset| unwatched(|w| d.select_training(&r.choice(), &me(), w));
        choose(&d).unwrap();
        // One sample of version 1 is put aside for the last test.
        let moved = DataEdit::SetPartition {
            samples: crate::Selection::from(&SampleId::numbered(5)),
            partition: Some("test".into()),
        };
        d.apply(&moved, &me(), None).unwrap();
        choose(&d).unwrap();
        let lock = DataEdit::LockPartition {
            partition: "test".into(),
            locked: true,
            reason: "for the last test".into(),
        };
        d.apply(&lock, &me(), None).unwrap();
        let refused = choose(&d).unwrap_err();
        assert_eq!(refused.code, "partition-locked");
        assert!(refused.message.contains("`test` by now"), "{refused:?}");
    }

    #[test]
    fn variations_are_made_of_the_training_part_only_and_say_so() {
        let (root, mut d) = plates();
        let mut r = request(&root, TrainingTask::Detection);
        let recipe = json!({
            "steps": [{"transformation": "openvision.brightness", "parameters": {"offset": 0.1}}],
            "seed": 7,
        });
        r.augmentation = Some(Augmentation {
            copies: 2,
            recipe: serde_json::from_value(recipe).unwrap(),
        });
        let c = prepare(&mut d, &r).unwrap().contract;
        assert_eq!((c.training.samples, c.training.variations), (4, 8));
        // More pictures, not more parts.
        assert_eq!(c.training.independent, 4);
        assert_eq!(c.variations.len(), 8);
        assert_eq!(
            c.variations[&SampleId::numbered(9)].from,
            SampleId::numbered(1)
        );
        assert_eq!(c.validation.unwrap().variations, 0);
        let files = std::fs::read_dir(root.join("out/images/train"))
            .unwrap()
            .count();
        assert_eq!(files, 12);
    }

    #[test]
    fn proposals_are_learned_from_only_when_asked_for_and_are_counted() {
        let (root, mut d) = plates();
        let ids = [1, 5].map(SampleId::numbered);
        for id in &ids {
            let proposed: Vec<NewAnnotation> = serde_json::from_value(json!([
                {"class": "scratch", "source": "model", "score": 0.9, "geometry": {
                    "type": "std.rectangle",
                    "value": {"center": {"x": 50.0, "y": 40.0}, "width": 9.0, "height": 9.0}}},
                {"class": "scratch", "source": "model", "score": 0.3, "geometry": {
                    "type": "std.rectangle",
                    "value": {"center": {"x": 20.0, "y": 40.0}, "width": 9.0, "height": 9.0}}},
            ]))
            .unwrap();
            let edit = DataEdit::Annotate {
                sample: id.clone(),
                annotations: proposed,
            };
            d.apply(&edit, &crate::testing::bot(), None).unwrap();
        }
        freeze(&mut d);
        let mut r = request(&root, TrainingTask::Detection);
        r.version = "v0002".into();
        r.unmarked = Unmarked::LeaveOut;
        // Unless asked for, a proposal is not there at all.
        let c = prepare(&mut d, &r).unwrap().contract;
        assert_eq!((c.training.samples, c.training.weak), (2, 0));

        r.trust.weak = Some(WeakLabels {
            minimum_score: 0.5,
            weight: 0.5,
        });
        r.target = root.join("weak").to_string_lossy().into_owned();
        let c = prepare(&mut d, &r).unwrap().contract;
        // The one above the score, and none to validate with.
        assert_eq!((c.training.samples, c.training.weak), (3, 1));
        assert_eq!(c.validation.unwrap().weak, 0);

        // Only what was reviewed: nobody reviewed a plate.
        r.trust = Trust {
            reviewed_only: true,
            ..Trust::default()
        };
        r.target = root.join("reviewed").to_string_lossy().into_owned();
        assert!(prepare(&mut d, &r).is_err());
        r.trust.weak = Some(WeakLabels {
            minimum_score: 0.5,
            weight: 0.0,
        });
        assert_eq!(prepare(&mut d, &r).unwrap_err().code, "invalid-parameter");
    }

    #[test]
    fn a_picture_nobody_marked_is_no_example_of_nothing() {
        let (root, mut d) = plates();
        // A fifth plate to learn from, about which nobody said anything.
        let new = add(&mut d, 1);
        let edit = DataEdit::SetPartition {
            samples: (&new[0]).into(),
            partition: Some("train".into()),
        };
        d.apply(&edit, &me(), None).unwrap();
        freeze(&mut d);
        let mut r = request(&root, TrainingTask::Detection);
        r.version = "v0002".into();
        for (unmarked, samples) in [
            // Two with a scratch, two that were called good.
            (Unmarked::Reviewed, 4),
            (Unmarked::LeaveOut, 2),
            (Unmarked::Background, 5),
        ] {
            r.unmarked = unmarked;
            r.target = root
                .join(format!("{unmarked:?}"))
                .to_string_lossy()
                .into_owned();
            let c = prepare(&mut d, &r).unwrap().contract;
            assert_eq!(c.training.samples, samples, "{unmarked:?}");
        }
    }

    #[test]
    fn a_text_needs_no_place_to_be_learned() {
        let (root, mut d) = plates();
        for (n, text) in [(1, "AB-1"), (5, "CD-2")] {
            let annotations =
                serde_json::from_value(json!([{"class": "defect", "text": {"text": text}}]))
                    .unwrap();
            let edit = DataEdit::Annotate {
                sample: SampleId::numbered(n),
                annotations,
            };
            d.apply(&edit, &me(), None).unwrap();
        }
        freeze(&mut d);
        let mut r = request(&root, TrainingTask::Text);
        r.version = "v0002".into();
        let c = prepare(&mut d, &r).unwrap().contract;
        assert_eq!(c.training.samples, 1);
        assert_eq!(c.validation.unwrap().samples, 1);
    }

    #[test]
    fn the_tasks_have_files_for_what_they_learn() {
        use TrainingTask as T;
        for (task, file) in [
            (T::Classification, "train"),
            (T::RotatedDetection, "data.yaml"),
            (T::SemanticSegmentation, "masks"),
            (T::InstanceSegmentation, "annotations/instances_train.json"),
        ] {
            let (root, mut d) = plates();
            prepare(&mut d, &request(&root, task)).unwrap();
            assert!(root.join("out").join(file).exists(), "{task:?}: {file}");
        }
        for task in [T::Text, T::Keypoints] {
            let (root, mut d) = plates();
            let refused = prepare(&mut d, &request(&root, task)).unwrap_err();
            assert_eq!(refused.code, "nothing-to-learn", "{task:?}");
        }
    }
}
