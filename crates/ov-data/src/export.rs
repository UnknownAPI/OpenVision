//! Writing samples of an exact version into another format.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ov_core::data::{
    DataSink, ExportData, ExportReport, ImportProblem, Parameters, Sample, SampleId, Shapes,
};
use serde::{Deserialize, Serialize};

use crate::files::{Result, digest, error, inside, io, pretty, read};
use crate::manifest::Purpose;
use crate::query::Query;
use crate::snapshot::{Snapshot, Watch};
use crate::store::Dataset;

/// The file that says where an export came from.
pub const EXPORT_FILE: &str = "openvision-export.json";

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
        let bytes = read(&self.snapshot.reader().image_file(image)?)?;
        if digest(&bytes) != image.sha256 {
            self.snapshot.reader().verify_image(image)?;
        }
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
struct Origin<'a> {
    format: &'static str,
    format_version: u32,
    dataset: &'a str,
    name: &'a str,
    /// `draft` when it was not frozen.
    version: &'a str,
    manifest: Option<String>,
    license: &'a str,
    attribution: &'a str,
    written_as: &'a str,
    parameters: &'a Parameters,
    query: &'a Query,
    purpose: Option<Purpose>,
    unconfirmed: bool,
    samples: BTreeMap<SampleId, Vec<String>>,
    losses: &'a [ImportProblem],
    files: BTreeMap<String, String>,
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
        let occupied = std::fs::read_dir(target).is_ok_and(|mut d| d.next().is_some());
        if occupied || target.is_file() {
            return error(
                "target-not-empty",
                format!("`{}` is not an empty folder", target.display()),
            );
        }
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
        std::fs::create_dir_all(target).map_err(io(target, "create"))?;
        let mut sink = FolderSink {
            root: std::path::absolute(target).map_err(io(target, "resolve"))?,
            snapshot: &snapshot,
            files: BTreeMap::new(),
            images: BTreeMap::new(),
        };
        let version = snapshot.version().unwrap_or("draft");
        let registry = self.registry().clone();
        let mut report = contribution.export(
            &ExportData {
                name: &header.name,
                version,
                schema: &header.schema,
                fields: &header.fields,
                samples: &samples,
                shapes: Shapes::new(&registry),
                images: request.images,
                parameters: &request.parameters,
            },
            &mut sink,
        )?;
        if unconfirmed > 0 {
            report.lose(
                "unconfirmed-left-out",
                "annotations",
                format!("{unconfirmed} proposals and rejected annotations were left out"),
            );
        }
        if let Some(partition) = locked.first().filter(|_| request.purpose.is_none()) {
            report.lose(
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
        let count = sink.files.len() as u64;
        let checksum = digest(&pretty(&sink.files)?);
        let origin = Origin {
            format: "openvision.export",
            format_version: 1,
            dataset: self.id(),
            name: &header.name,
            version,
            manifest,
            license: &header.license,
            attribution: &header.attribution,
            written_as: &request.format,
            parameters: &request.parameters,
            query: &request.query,
            purpose: request.purpose,
            unconfirmed: request.unconfirmed,
            samples: std::mem::take(&mut sink.images),
            losses: &report.losses,
            files: std::mem::take(&mut sink.files),
        };
        let file = sink.root.join(EXPORT_FILE);
        std::fs::write(&file, pretty(&origin)?).map_err(io(&file, "write"))?;
        Ok(Exported {
            report,
            target: request.target.clone(),
            version: snapshot.version().map(Into::into),
            files: count,
            checksum,
        })
    }
}
