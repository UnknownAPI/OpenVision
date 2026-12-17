//! Writing samples of an exact version into another format.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ov_core::data::{
    AnnotationSchema, DataContribution, DataSink, ExportData, ExportReport, ImportProblem,
    Parameters, Sample, SampleId, Shapes,
};
use serde::{Deserialize, Serialize};

use crate::files::{Result, digest, error, inside, io, pretty, read};
use crate::manifest::Purpose;
use crate::query::Query;
use crate::snapshot::{Snapshot, Watch};
use crate::store::Dataset;

/// The file that says where an export came from.
pub const EXPORT_FILE: &str = "openvision-export.json";

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportRequest {
    pub format: String,
    /// A folder that does not exist or is empty.
    pub target: String,
    /// A version; the draft when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub version: Option<String>,
    #[serde(default)]
    pub query: Query,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts",
        ts(as = "Option<BTreeMap<String, ov_core::data::FieldValue>>", optional)
    )]
    pub parameters: Parameters,
    /// Copy the images too.
    #[serde(default = "yes")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub images: bool,
    /// Write proposals and rejected annotations as well. Without it only
    /// ground truth is written, since most formats cannot tell them apart.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub unconfirmed: bool,
    /// What the files are for. Locked partitions are only for evaluation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub purpose: Option<Purpose>,
}

fn yes() -> bool {
    true
}

impl ExportRequest {
    pub fn new(format: &str, target: &Path) -> Self {
        Self {
            format: format.into(),
            target: target.to_string_lossy().into_owned(),
            version: None,
            query: Query::default(),
            parameters: Parameters::new(),
            images: true,
            unconfirmed: false,
            purpose: None,
        }
    }
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Exported {
    #[serde(flatten)]
    #[cfg_attr(feature = "ts", ts(flatten))]
    pub report: ExportReport,
    pub target: String,
    /// The version that was written; `None`: the draft, which can change.
    pub version: Option<String>,
    pub files: u64,
    /// The checksum of the list of all files: two exports with the same one
    /// are the same.
    pub checksum: String,
}

/// Files below a new folder.
struct FolderSink<'a> {
    root: PathBuf,
    snapshot: &'a Snapshot,
    files: BTreeMap<String, String>,
    images: BTreeMap<SampleId, Vec<String>>,
    /// Images that are not in the dataset: variations.
    made: &'a BTreeMap<SampleId, Vec<u8>>,
}

impl FolderSink<'_> {
    fn place(&self, path: &str) -> Result<PathBuf> {
        if !inside(path) {
            return error(
                "outside-target",
                format!("`{path}` is not below the export's folder"),
            );
        }
        if self.files.contains_key(path) {
            return error("file-exists", format!("`{path}` would be written twice"));
        }
        let file = self.root.join(path);
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder).map_err(io(folder, "create"))?;
        }
        Ok(file)
    }
}

impl DataSink for FolderSink<'_> {
    fn write(&mut self, path: &str, bytes: &[u8]) -> Result<()> {
        let file = self.place(path)?;
        std::fs::write(&file, bytes).map_err(io(&file, "write"))?;
        self.files.insert(path.into(), digest(bytes));
        Ok(())
    }

    fn image(&mut self, sample: &Sample, path: &str) -> Result<()> {
        let Some(image) = sample.images.first() else {
            return error("missing-image", format!("`{}` has no image", sample.id));
        };
        let file = self.place(path)?;
        let bytes = match self.made.get(&sample.id) {
            Some(bytes) => bytes.clone(),
            None => {
                let bytes = read(&self.snapshot.reader().image_file(image)?)?;
                if digest(&bytes) != image.sha256 {
                    self.snapshot.reader().verify_image(image)?;
                }
                bytes
            }
        };
        std::fs::write(&file, &bytes).map_err(io(&file, "write"))?;
        self.files.insert(path.into(), image.sha256.clone());
        self.images
            .entry(sample.id.clone())
            .or_default()
            .push(path.into());
        Ok(())
    }
}

#[derive(Serialize)]
pub(crate) struct Origin<'a> {
    pub format: &'static str,
    pub format_version: u32,
    pub dataset: &'a str,
    pub name: &'a str,
    /// `draft` when it was not frozen.
    pub version: &'a str,
    pub manifest: Option<String>,
    pub license: &'a str,
    pub attribution: &'a str,
    pub written_as: &'a str,
    pub parameters: &'a Parameters,
    pub query: &'a Query,
    pub purpose: Option<Purpose>,
    pub unconfirmed: bool,
    pub samples: BTreeMap<SampleId, Vec<String>>,
    pub losses: &'a [ImportProblem],
    pub files: BTreeMap<String, String>,
}

/// An empty folder, or one that is not there yet.
fn free(target: &Path) -> Result<()> {
    let occupied = std::fs::read_dir(target).is_ok_and(|mut d| d.next().is_some());
    if occupied || target.is_file() {
        return error(
            "target-not-empty",
            format!("`{}` is not an empty folder", target.display()),
        );
    }
    Ok(())
}

/// Writes samples with a format, and beside them where they are from.
#[allow(clippy::too_many_arguments)]
pub(crate) fn write_samples(
    contribution: &DataContribution,
    snapshot: &Snapshot,
    schema: &AnnotationSchema,
    samples: &[Sample],
    made: &BTreeMap<SampleId, Vec<u8>>,
    target: &Path,
    shapes: Shapes<'_>,
    images: bool,
    origin: Origin<'_>,
) -> Result<Exported> {
    free(target)?;
    std::fs::create_dir_all(target).map_err(io(target, "create"))?;
    let mut sink = FolderSink {
        root: std::path::absolute(target).map_err(io(target, "resolve"))?,
        snapshot,
        files: BTreeMap::new(),
        images: BTreeMap::new(),
        made,
    };
    let header = snapshot.header();
    let mut report = contribution.export(
        &ExportData {
            name: &header.name,
            version: origin.version,
            schema,
            fields: &header.fields,
            samples,
            shapes,
            images,
            parameters: origin.parameters,
        },
        &mut sink,
    )?;
    for l in origin.losses {
        report.lose(&l.code, l.place.clone(), l.message.clone());
    }
    let files = sink.files.len() as u64;
    let checksum = digest(&pretty(&sink.files)?);
    let origin = Origin {
        samples: std::mem::take(&mut sink.images),
        files: std::mem::take(&mut sink.files),
        losses: &report.losses,
        ..origin
    };
    let file = sink.root.join(EXPORT_FILE);
    std::fs::write(&file, pretty(&origin)?).map_err(io(&file, "write"))?;
    Ok(Exported {
        report,
        target: target.to_string_lossy().into_owned(),
        version: snapshot.version().map(Into::into),
        files,
        checksum,
    })
}

impl Dataset {
    pub fn export(&self, request: &ExportRequest, watch: &Watch<'_>) -> Result<Exported> {
        let contribution = self.registry().data().find("format", &request.format)?;
        if !contribution.as_format().is_some_and(|f| f.exports) {
            return error(
                "format-unsupported",
                format!("`{}` is not written", request.format),
            );
        }
        let snapshot = self.snapshot(request.version.as_deref())?;
        let target = Path::new(&request.target);
        free(target)?;
        let header = snapshot.header();
        let mut samples = Vec::new();
        let mut unconfirmed = 0u64;
        let mut locked = BTreeSet::new();
        snapshot.for_each(watch, |sample| {
            let row = crate::query::Row::of(sample);
            if !request.query.holds(&row, &header.schema) {
                return Ok(());
            }
            if let Some(p) = sample.partition.as_deref() {
                if header.partition(p).is_some_and(|p| p.locked) {
                    locked.insert(p.to_owned());
                }
            }
            let mut sample = (**sample).clone();
            if !request.unconfirmed {
                let before = sample.annotations.len();
                sample.annotations.retain(|a| a.is_truth());
                unconfirmed += (before - sample.annotations.len()) as u64;
            }
            samples.push(sample);
            Ok(())
        })?;
        request.query.check()?;
        if let (Some(partition), Some(purpose)) = (locked.first(), request.purpose) {
            if purpose.develops() {
                return error(
                    "partition-locked",
                    format!(
                        "partition `{partition}` is locked: its samples are for evaluation, not \
                         for {}. Leave it out of the query",
                        purpose.name()
                    ),
                );
            }
        }
        if samples.is_empty() {
            return error("nothing-to-export", "no sample fulfils the query");
        }
        let mut losses = ExportReport::default();
        if unconfirmed > 0 {
            losses.lose(
                "unconfirmed-left-out",
                "annotations",
                format!("{unconfirmed} proposals and rejected annotations were left out"),
            );
        }
        if let Some(partition) = locked.first().filter(|_| request.purpose.is_none()) {
            losses.lose(
                "locked-partition",
                partition,
                format!(
                    "samples of the locked partition `{partition}` are among the files; they are \
                     not for training or tuning"
                ),
            );
        }
        let manifest = match snapshot.version() {
            Some(v) => Some(format!("sha256:{}", self.record(v)?.manifest)),
            None => None,
        };
        write_samples(
            contribution,
            &snapshot,
            &header.schema,
            &samples,
            &BTreeMap::new(),
            target,
            Shapes::new(self.registry()),
            request.images,
            Origin {
                format: "openvision.export",
                format_version: 1,
                dataset: self.id(),
                name: &header.name,
                version: snapshot.version().unwrap_or("draft"),
                manifest,
                license: &header.license,
                attribution: &header.attribution,
                written_as: &request.format,
                parameters: &request.parameters,
                query: &request.query,
                purpose: request.purpose,
                unconfirmed: request.unconfirmed,
                samples: BTreeMap::new(),
                losses: &losses.losses,
                files: BTreeMap::new(),
            },
        )
    }
}
