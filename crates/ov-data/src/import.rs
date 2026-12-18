//! Bringing files into a dataset.
//!
//! A format ([`ov_core::data::DatasetFormat`]) says what its files contain;
//! everything after that is the same for all of them: classes and fields
//! are merged, images are read, hashed and stored, duplicates are found,
//! annotations are checked. A preview is the same work without the last
//! step. Nothing that could not be taken is dropped in silence.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ov_core::data::{
    Annotation, AnnotationSchema, DataError, DataFiles, FieldKind, FieldValue, FindingLevel,
    ImageRef, ImageStorage, ImportProblem, ImportedData, ImportedSample, MetadataField,
    ObjectStore, Parameters, ReviewState, Sample, SampleId, Shapes, Source,
};
use ov_core::{Image, PixelFormat};
use serde::{Deserialize, Serialize};

use crate::edit::check_annotation;
use crate::files::{Result, digest, error, inside, io, now, read};
use crate::manifest::{Author, Header, ImportRecord, Partition, PartitionRole};
use crate::snapshot::{Watch, unwatched};
use crate::store::Dataset;

/// Problems a report lists; more are counted.
const LISTED: usize = 1000;
/// Samples a preview shows.
const SHOWN: usize = 50;
/// Files a folder may hold below it.
const MAX_FILES: usize = 5_000_000;
/// One file, whatever it is.
const MAX_FILE: u64 = 4 << 30;
/// Extensions of images this build reads.
pub const IMAGE_EXTENSIONS: &[&str] = &["bmp", "jpeg", "jpg", "pbm", "pgm", "png", "pnm", "ppm"];
/// Images it does not, but that should not be overlooked.
const OTHER_IMAGES: &[&str] = &["avif", "gif", "heic", "jp2", "raw", "tif", "tiff", "webp"];

pub(crate) fn extension(path: &str) -> String {
    Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

pub(crate) fn is_image(path: &str) -> bool {
    IMAGE_EXTENSIONS.contains(&extension(path).as_str())
}

/// The name of a file without folders and extension.
pub(crate) fn stem(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

/// Whether a path matches a pattern: `*` and `?` within a name, `**` across
/// folders.
pub(crate) fn matches(pattern: &str, path: &str) -> bool {
    fn at(p: &[char], t: &[char]) -> bool {
        match p.split_first() {
            None => t.is_empty(),
            Some(('*', rest)) if rest.first() == Some(&'*') => {
                let rest = &rest[1..];
                let after = rest.strip_prefix(&['/']).unwrap_or(rest);
                at(after, t) || (0..t.len()).any(|i| at(rest, &t[i..]) || at(after, &t[i + 1..]))
            }
            Some(('*', rest)) => {
                let end = t.iter().position(|c| *c == '/').unwrap_or(t.len());
                (0..=end).any(|i| at(rest, &t[i..]))
            }
            Some(('?', rest)) => t.first().is_some_and(|c| *c != '/') && at(rest, &t[1..]),
            Some((c, rest)) => t.first() == Some(c) && at(rest, &t[1..]),
        }
    }
    let chars = |s: &str| s.chars().collect::<Vec<_>>();
    at(&chars(pattern), &chars(path))
}

/// What an image file says about itself, without decoding its pixels.
fn describe_image(
    bytes: impl std::io::BufRead + std::io::Seek,
    place: &str,
) -> Result<(u32, u32, String, bool)> {
    use image::ImageDecoder;
    let unreadable = |e: String| {
        DataError::new(
            "unsupported-image",
            format!("`{place}` is not an image this build reads: {e}"),
        )
    };
    let mut decoder = image::ImageReader::new(bytes)
        .with_guessed_format()
        .map_err(|e| unreadable(e.to_string()))?
        .into_decoder()
        .map_err(|e| unreadable(e.to_string()))?;
    let (width, height) = decoder.dimensions();
    if width == 0 || height == 0 || width > 65_535 || height > 65_535 {
        return Err(unreadable(format!("it is {width} × {height} pixels")));
    }
    let format = match decoder.color_type() {
        image::ColorType::L8 => "gray8",
        image::ColorType::L16 => "gray16",
        image::ColorType::Rgb8 => "rgb8",
        image::ColorType::Rgba8 => "rgba8",
        image::ColorType::La8 => "gray8 with alpha",
        _ => "16-bit colour",
    };
    let turned = decoder
        .orientation()
        .is_ok_and(|o| o != image::metadata::Orientation::NoTransforms);
    Ok((width, height, format.to_owned(), turned))
}

/// The pixels of an image file, as the standard library reads them.
pub fn decode_image(bytes: &[u8], place: &str) -> Result<Image> {
    let decoded = image::load_from_memory(bytes).map_err(|e| {
        DataError::new(
            "unsupported-image",
            format!("`{place}` is not an image this build reads: {e}"),
        )
    })?;
    let (width, height) = (decoded.width(), decoded.height());
    let (format, data) = match decoded {
        image::DynamicImage::ImageLuma8(b) => (PixelFormat::Gray8, b.into_raw()),
        image::DynamicImage::ImageRgb8(b) => (PixelFormat::Rgb8, b.into_raw()),
        image::DynamicImage::ImageRgba8(b) => (PixelFormat::Rgba8, b.into_raw()),
        other => (PixelFormat::Rgb8, other.to_rgb8().into_raw()),
    };
    Image::from_vec(width, height, format, data)
        .map_err(|e| DataError::new("unsupported-image", format!("`{place}`: {e}")))
}

/// The files below a folder, and nothing else.
pub struct FolderFiles {
    root: PathBuf,
    list: Vec<String>,
}

impl FolderFiles {
    /// `source` is a folder or one file in it; the folder is listed either
    /// way, since annotations refer to files beside them.
    pub fn open(source: &Path) -> Result<Self> {
        let root = if source.is_dir() {
            source.to_path_buf()
        } else {
            std::fs::metadata(source).map_err(io(source, "open"))?;
            source.parent().unwrap_or(Path::new(".")).to_path_buf()
        };
        let root = std::path::absolute(&root).map_err(io(&root, "resolve"))?;
        let mut list = Vec::new();
        let mut open = vec![String::new()];
        while let Some(folder) = open.pop() {
            let path = root.join(&folder);
            for entry in std::fs::read_dir(&path).map_err(io(&path, "list"))? {
                let entry = entry.map_err(io(&path, "list"))?;
                let name = entry.file_name().to_string_lossy().into_owned();
                // Links could lead anywhere; hidden files are no data.
                let kind = entry.file_type().map_err(io(&path, "list"))?;
                if name.starts_with('.') || kind.is_symlink() {
                    continue;
                }
                let place = if folder.is_empty() {
                    name
                } else {
                    format!("{folder}/{name}")
                };
                if kind.is_dir() {
                    open.push(place);
                } else {
                    list.push(place);
                    if list.len() > MAX_FILES {
                        return error(
                            "too-many-files",
                            format!("`{}` holds more than {MAX_FILES} files", root.display()),
                        );
                    }
                }
            }
        }
        list.sort_unstable();
        Ok(Self { root, list })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn keep(&mut self, only: impl Fn(&str) -> bool) {
        self.list.retain(|f| only(f));
    }
}

impl DataFiles for FolderFiles {
    fn list(&self) -> &[String] {
        &self.list
    }

    fn read(&self, path: &str) -> Result<Vec<u8>> {
        if !inside(path) {
            return error(
                "outside-source",
                format!("`{path}` is not below the imported folder"),
            );
        }
        let file = self.root.join(path);
        let size = std::fs::metadata(&file).map_err(io(&file, "read"))?.len();
        if size > MAX_FILE {
            return error("file-too-large", format!("`{path}` is too large"));
        }
        read(&file)
    }

    fn image_size(&self, path: &str) -> Result<(u32, u32)> {
        if !inside(path) {
            return error(
                "outside-source",
                format!("`{path}` is not below the imported folder"),
            );
        }
        let file = self.root.join(path);
        let open = std::fs::File::open(&file).map_err(io(&file, "read"))?;
        let (width, height, ..) = describe_image(std::io::BufReader::new(open), path)?;
        Ok((width, height))
    }

    fn image(&self, path: &str) -> Result<Image> {
        decode_image(&self.read(path)?, path)
    }
}

/// What to do with an image the dataset has already.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Duplicates {
    /// Leaves it out and says so.
    #[default]
    Skip,
    /// Adds what the files know to the sample that is there: metadata it
    /// does not have, tags, annotations. What it has wins.
    Merge,
    /// Adds another sample of the same image.
    Add,
}

/// How the physical thing a sample shows is found from its file.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case", deny_unknown_fields)]
pub enum GroupRule {
    /// A metadata field.
    Field { field: String },
    /// The file's folder.
    Folder,
    /// The first `parts` parts of the name between separators:
    /// `plate-07-left` with `-` and 2 is `plate-07`.
    Name { separator: String, parts: u32 },
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ImportRequest {
    /// A folder, or a file in it.
    pub source: String,
    /// The id of the format; found from the files when left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub format: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts",
        ts(as = "Option<BTreeMap<String, FieldValue>>", optional)
    )]
    pub parameters: Parameters,
    /// Only images whose path matches one of these patterns or is one of
    /// these files (`*`, `?`, `**`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub include: Vec<String>,
    /// Leave images where they are and remember the path and the checksum,
    /// instead of copying them into the dataset.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub link: bool,
    /// Read images the files refer to outside the source's folder.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub outside: bool,
    pub duplicates: Duplicates,
    /// Classes of the files by classes of the dataset; an empty one leaves
    /// annotations of the class out.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<BTreeMap<String, String>>", optional))]
    pub classes: BTreeMap<String, String>,
    /// Likewise for metadata fields.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<BTreeMap<String, String>>", optional))]
    pub fields: BTreeMap<String, String>,
    /// Likewise for partitions: an empty one leaves samples unassigned.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<BTreeMap<String, String>>", optional))]
    pub partitions: BTreeMap<String, String>,
    /// For samples the files assign to none.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub partition: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub group: Option<GroupRule>,
    /// Where the review of imported annotations stands: awaiting review
    /// unless told otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub state: Option<ReviewState>,
}

/// An image of the import that is in the dataset, or in the import twice.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Duplicate {
    pub path: String,
    /// The sample that has the same image.
    pub of: SampleId,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ImportReport {
    /// Whether it was done, or only tried.
    pub done: bool,
    pub id: String,
    pub format: String,
    /// Samples in the files.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub found: u64,
    /// Samples made.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub added: u64,
    /// Samples that were there and got something new.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub merged: u64,
    /// Samples left out because their image is there.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub skipped: u64,
    /// Samples that could not be taken; the problems say why.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub failed: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub annotations: u64,
    /// Added samples the files say nothing about.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub unannotated: u64,
    pub duplicates: Vec<Duplicate>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub duplicate_count: u64,
    pub new_classes: Vec<String>,
    pub new_fields: Vec<String>,
    pub new_partitions: Vec<String>,
    pub problems: Vec<ImportProblem>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub problem_count: u64,
    /// Problems by code.
    pub problem_kinds: BTreeMap<String, u32>,
    /// The first samples as they were or would be added.
    pub examples: Vec<Sample>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub revision: u64,
}

impl ImportReport {
    fn say(&mut self, problem: ImportProblem) {
        self.problem_count += 1;
        *self.problem_kinds.entry(problem.code.clone()).or_default() += 1;
        if self.problems.len() < LISTED {
            self.problems.push(problem);
        }
    }
}

/// An image as it will be stored.
struct Loaded {
    image: ImageRef,
    turned: bool,
}

/// The most likely format of some files.
pub fn suggest_format(files: &dyn DataFiles, source: &Path) -> String {
    let name = source.file_name().map(|n| n.to_string_lossy().into_owned());
    let list = files.list();
    let any = |test: &dyn Fn(&str) -> bool| list.iter().any(|f| test(f));
    let chosen = |suffix: &str| {
        source.is_file()
            && name
                .as_ref()
                .is_some_and(|n| n.to_lowercase().ends_with(suffix))
    };
    let json = |f: &str| {
        files.read(f).ok().and_then(|bytes| {
            // The beginning is enough to tell the kinds apart.
            let head = String::from_utf8_lossy(&bytes[..bytes.len().min(1 << 20)]).into_owned();
            head.contains("\"images\"").then_some(())
        })
    };
    let id = if chosen(".ovdata.json") {
        "ovdata"
    } else if chosen("package.ovpkg.json") || any(&|f| f == "package.ovpkg.json") {
        "package"
    } else if chosen(".csv") {
        "table"
    } else if chosen(".json") {
        match name.as_deref().and_then(json) {
            Some(()) => "coco",
            None => "records",
        }
    } else if chosen(".yaml") || chosen(".yml") || any(&|f| f == "data.yaml" || f == "dataset.yaml")
    {
        "yolo"
    } else if any(&|f| f.ends_with(".xml") && f.contains("Annotations")) {
        "voc"
    } else if any(&|f| f.ends_with(".ovdata.json")) {
        "ovdata"
    } else if any(&|f| {
        let folder = f.rsplit_once('/').map_or("", |(d, _)| d).to_lowercase();
        is_image(f)
            && folder
                .split('/')
                .any(|d| d == "masks" || d == "ground_truth")
    }) {
        "masks"
    } else if list
        .iter()
        .filter(|f| f.ends_with(".json"))
        .take(8)
        .any(|f| json(f).is_some())
    {
        "coco"
    } else {
        "images"
    };
    format!("openvision.format.{id}")
}

impl Dataset {
    /// What an import would do: the same work without keeping anything.
    pub fn preview_import(
        &self,
        request: &ImportRequest,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<ImportReport> {
        let (_, report) = self.read_import(request, by, false, watch)?;
        Ok(report)
    }

    /// Adds what files contain, as one change that can be undone.
    pub fn import(
        &mut self,
        request: &ImportRequest,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<ImportReport> {
        let (tx, mut report) = self.read_import(request, by, true, watch)?;
        let applied = self.commit(
            tx,
            format!(
                "import {} samples and {} annotations ({})",
                report.added, report.annotations, report.id
            ),
        )?;
        report.revision = applied.revision;
        report.done = true;
        Ok(report)
    }

    /// Imports without somebody watching, for tests and small sets.
    pub fn import_now(&mut self, request: &ImportRequest, by: &Author) -> Result<ImportReport> {
        unwatched(|watch| self.import(request, by, watch))
    }

    fn read_import(
        &self,
        request: &ImportRequest,
        by: &Author,
        store: bool,
        watch: &Watch<'_>,
    ) -> Result<(crate::store::Transaction, ImportReport)> {
        let source = Path::new(&request.source);
        let mut files = FolderFiles::open(source)?;
        let format = match &request.format {
            Some(id) => id.clone(),
            None => suggest_format(&files, source),
        };
        let contribution = self.registry().data().find("format", &format)?.clone();
        if !contribution.as_format().is_some_and(|f| f.imports) {
            return error("format-unsupported", format!("`{format}` is not read"));
        }
        if !request.include.is_empty() {
            files.keep(|f| !is_image(f) || request.include.iter().any(|p| matches(p, f) || p == f));
        }
        let registry = self.registry().clone();
        let shapes = Shapes::new(&registry);
        let mut parameters = request.parameters.clone();
        // A format with a choice of files is told which one was chosen.
        if source.is_file()
            && contribution.parameters.iter().any(|p| p.id == "file")
            && !parameters.contains_key("file")
        {
            let name = source.file_name().unwrap_or_default().to_string_lossy();
            parameters.insert("file".into(), FieldValue::Text(name.into_owned()));
        }
        let data = contribution.import(&files, &parameters, shapes)?;
        watch.step(0, data.samples.len() as u64)?;

        let draft = self.draft();
        let mut tx = self.begin(by);
        let mut report = ImportReport {
            id: format!("i{:04}", tx.header.imports.len() + 1),
            format: format.clone(),
            found: data.samples.len() as u64,
            revision: self.revision(),
            ..ImportReport::default()
        };
        for problem in &data.problems {
            report.say(problem.clone());
        }
        merge_schema(&mut tx.header, &data, request, &mut report)?;
        merge_fields(&mut tx.header, &data, request, &mut report)?;

        let mut known: HashMap<String, SampleId> = HashMap::new();
        draft.for_each_row(watch, |row| {
            known
                .entry(row.sha256.clone())
                .or_insert_with(|| row.id.clone());
            Ok(())
        })?;
        // A set that is a whole keeps its identities.
        let keep_ids = draft.is_empty() && tx.header.next_sample == 1;
        let mut names: HashMap<String, SampleId> = HashMap::new();
        let mut derived = Vec::new();
        let total = data.samples.len() as u64;
        let objects = draft.reader().objects().clone();
        let place = Place {
            files: &files,
            root: self.root(),
            objects: store.then_some(&objects),
            link: request.link,
            outside: request.outside,
        };
        for (i, batch) in data.samples.chunks(256).enumerate() {
            watch.step(i as u64 * 256, total)?;
            let loaded = place.load(batch);
            for (found, images) in batch.iter().zip(loaded) {
                let images = match images {
                    Ok(images) => images,
                    Err(problems) => {
                        report.failed += 1;
                        problems.into_iter().for_each(|p| report.say(p));
                        continue;
                    }
                };
                let path = found.images.first().map(|i| i.path.as_str()).unwrap_or("");
                for (loaded, file) in images.iter().zip(&found.images) {
                    let size = (loaded.image.width, loaded.image.height);
                    if let Some(said) = file.size.filter(|s| *s != size) {
                        report.say(ImportProblem::new(
                            "image-size-mismatch",
                            FindingLevel::Warning,
                            &file.path,
                            format!(
                                "the files say it is {} × {} pixels, it is {} × {}: the \
                                 annotations were made for another image",
                                said.0, said.1, size.0, size.1
                            ),
                        ));
                    }
                    if loaded.turned {
                        report.say(ImportProblem::new(
                            "orientation-ignored",
                            FindingLevel::Warning,
                            &file.path,
                            "the file says it should be shown turned; it is read as it is \
                             stored, and annotations made on the turned image do not fit",
                        ));
                    }
                }
                let first = images
                    .first()
                    .map(|i| i.image.sha256.clone())
                    .unwrap_or_default();
                let twin = known.get(&first).cloned();
                if let Some(of) = &twin {
                    report.duplicate_count += 1;
                    if report.duplicates.len() < LISTED {
                        report.duplicates.push(Duplicate {
                            path: path.into(),
                            of: of.clone(),
                        });
                    }
                    if let Some(name) = &found.id {
                        names.entry(name.clone()).or_insert_with(|| of.clone());
                    }
                    if request.duplicates == Duplicates::Skip {
                        report.skipped += 1;
                        continue;
                    }
                }
                let merge = twin.filter(|_| request.duplicates == Duplicates::Merge);
                let mut sample = match &merge {
                    Some(id) => tx.look(id)?,
                    None => Sample {
                        name: if found.name.trim().is_empty() {
                            stem(path).to_owned()
                        } else {
                            found.name.trim().to_owned()
                        },
                        images: images.into_iter().map(|l| l.image).collect(),
                        origin: report.id.clone(),
                        state: found.state,
                        ..Sample::default()
                    },
                };
                let before = sample.clone();
                describe(
                    &mut sample,
                    found,
                    path,
                    request,
                    &mut tx.header,
                    &mut report,
                )?;
                let kept = keep_ids
                    .then(|| found.id.as_deref().map(SampleId::from))
                    .flatten()
                    .filter(|id| {
                        id.number()
                            .is_some_and(|n| n > 0 && !tx.samples.contains_key(&n))
                    });
                let mut taken = 0;
                for annotation in &found.annotations {
                    let annotation =
                        match take(annotation, &sample, &tx.header.schema, shapes, request) {
                            Ok(Some(a)) => a,
                            Ok(None) => continue,
                            Err(e) => {
                                report.say(ImportProblem::new(
                                    &e.code,
                                    FindingLevel::Error,
                                    path,
                                    e.message,
                                ));
                                continue;
                            }
                        };
                    if merge.is_some() && has_already(&before, &annotation) {
                        continue;
                    }
                    let id = match kept.as_ref().and(annotation.id.number()) {
                        Some(n) if tx.claim_annotation(n) => annotation.id.clone(),
                        _ => tx.annotation_id(),
                    };
                    let at = tx.at.clone();
                    sample.annotations.push(Annotation {
                        id,
                        revision: 1,
                        author: if annotation.author.is_empty() {
                            by.name.clone()
                        } else {
                            annotation.author.clone()
                        },
                        created: if annotation.created.is_empty() {
                            at.clone()
                        } else {
                            annotation.created.clone()
                        },
                        modified: at,
                        ..annotation
                    });
                    taken += 1;
                }
                report.annotations += taken;
                let shown = report.examples.len() < SHOWN;
                let id = if let Some(id) = merge {
                    if sample != before {
                        report.merged += 1;
                        if shown {
                            report.examples.push(sample.clone());
                        }
                        let target = tx.sample(&id)?;
                        sample.revision = target.revision;
                        *target = sample;
                    } else {
                        report.skipped += 1;
                    }
                    id
                } else {
                    report.added += 1;
                    report.unannotated += u64::from(sample.annotations.is_empty());
                    let id = match kept {
                        Some(id) => tx.put(id, sample),
                        None => tx.add(sample),
                    };
                    if shown {
                        report.examples.push(tx.look(&id)?);
                    }
                    id
                };
                if let Some(d) = &found.derived {
                    derived.push((id.clone(), d.clone()));
                }
                if let Some(name) = &found.id {
                    names.insert(name.clone(), id.clone());
                }
                known.entry(first).or_insert(id);
            }
        }
        for (id, mut d) in derived {
            match names.get(&d.from.0) {
                Some(from) => {
                    d.from = from.clone();
                    tx.sample(&id)?.derived = Some(d);
                }
                None => report.say(ImportProblem::new(
                    "unknown-sample",
                    FindingLevel::Warning,
                    id.as_str(),
                    format!(
                        "it was made from `{}`, which is not in the import; the relation is lost",
                        d.from
                    ),
                )),
            }
        }
        for (key, text) in &data.info {
            let header = &mut tx.header;
            let place = match key.as_str() {
                "license" => &mut header.license,
                "description" => &mut header.description,
                "source" => &mut header.source,
                "attribution" => &mut header.attribution,
                "owner" => &mut header.owner,
                _ => continue,
            };
            if place.is_empty() {
                place.clone_from(text);
            } else if key == "license" && place != text {
                report.say(ImportProblem::new(
                    "different-license",
                    FindingLevel::Warning,
                    &request.source,
                    format!("the files are under `{text}`, the dataset under `{place}`"),
                ));
            }
        }
        tx.header.imports.push(ImportRecord {
            id: report.id.clone(),
            at: now(),
            by: by.name.clone(),
            format,
            source: request.source.clone(),
            parameters,
            samples: report.added + report.merged,
            annotations: report.annotations,
            problems: report.problems.iter().take(50).cloned().collect(),
            problem_count: report.problem_count,
        });
        tx.check()?;
        Ok((tx, report))
    }
}

/// A class id made from a name somebody else chose.
pub(crate) fn id_from(name: &str) -> String {
    let mut id = String::new();
    for c in name.trim().chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            id.push(c);
        } else if !id.is_empty() && !id.ends_with('_') {
            id.push('_');
        }
        if id.len() >= 60 {
            break;
        }
    }
    let id = id.trim_end_matches('_');
    if id.is_empty() {
        format!("c_{}", &digest(name.as_bytes())[..8])
    } else {
        id.to_owned()
    }
}

fn renamed<'a>(map: &'a BTreeMap<String, String>, id: &'a str) -> Option<&'a str> {
    match map.get(id) {
        Some(to) if to.is_empty() => None,
        Some(to) => Some(to),
        None => Some(id),
    }
}

fn merge_schema(
    header: &mut Header,
    data: &ImportedData,
    request: &ImportRequest,
    report: &mut ImportReport,
) -> Result<()> {
    let before = header.schema.classes.len();
    if before == 0 {
        header.schema.single_label = data.schema.single_label;
    }
    for class in &data.schema.classes {
        let Some(id) = renamed(&request.classes, &class.id) else {
            continue;
        };
        match header.schema.classes.iter_mut().find(|c| c.id == id) {
            Some(there) => {
                if there.role != class.role {
                    report.say(ImportProblem::new(
                        "class-conflict",
                        FindingLevel::Warning,
                        &class.id,
                        format!(
                            "the files use class `{id}` as {:?}, the dataset as {:?}; the \
                             dataset's definition stays",
                            class.role, there.role
                        ),
                    ));
                }
                for attribute in &class.attributes {
                    if !there.attributes.iter().any(|a| a.id == attribute.id) {
                        there.attributes.push(attribute.clone());
                    }
                }
                if there.skeleton.is_none() {
                    there.skeleton.clone_from(&class.skeleton);
                }
            }
            None => {
                let mut class = class.clone();
                id.clone_into(&mut class.id);
                class.parent = class
                    .parent
                    .and_then(|p| renamed(&request.classes, &p).map(str::to_owned));
                report.new_classes.push(id.to_owned());
                header.schema.classes.push(class);
            }
        }
    }
    let ids: BTreeSet<String> = header.schema.classes.iter().map(|c| c.id.clone()).collect();
    for class in &mut header.schema.classes[before..] {
        class.parent = class.parent.take().filter(|p| ids.contains(p));
    }
    if let Some(problem) = header.schema.problem() {
        return error("invalid-schema", format!("the imported classes: {problem}"));
    }
    if !report.new_classes.is_empty() {
        header.schema.version += 1;
    }
    Ok(())
}

fn merge_fields(
    header: &mut Header,
    data: &ImportedData,
    request: &ImportRequest,
    report: &mut ImportReport,
) -> Result<()> {
    for field in &data.fields {
        let Some(id) = renamed(&request.fields, &field.id) else {
            continue;
        };
        if header.field(id).is_none() {
            let mut field: MetadataField = field.clone();
            id.clone_into(&mut field.id);
            if let Some(problem) = field.problem() {
                return error("invalid-field", format!("the imported field: {problem}"));
            }
            report.new_fields.push(id.to_owned());
            header.fields.push(field);
        }
    }
    Ok(())
}

/// The role a partition's name suggests.
fn role_of(id: &str) -> PartitionRole {
    match id {
        "train" | "training" => PartitionRole::Training,
        "val" | "valid" | "validation" => PartitionRole::Validation,
        "test" | "testing" => PartitionRole::Test,
        "reference" | "references" => PartitionRole::Reference,
        "calibration" => PartitionRole::Calibration,
        "development" | "dev" => PartitionRole::Development,
        _ => PartitionRole::Custom,
    }
}

/// Puts what the files say of a sample on it. What it has already wins.
fn describe(
    sample: &mut Sample,
    found: &ImportedSample,
    path: &str,
    request: &ImportRequest,
    header: &mut Header,
    report: &mut ImportReport,
) -> Result<()> {
    for (id, value) in &found.metadata {
        let Some(id) = renamed(&request.fields, id) else {
            continue;
        };
        let Some(field) = header.field(id) else {
            report.say(ImportProblem::new(
                "unknown-field",
                FindingLevel::Warning,
                path,
                format!("`{id}` is not a metadata field; the value was left out"),
            ));
            continue;
        };
        let value = convert(field, value);
        if let Err(problem) = field.check(&value) {
            report.say(ImportProblem::new(
                "invalid-metadata",
                FindingLevel::Warning,
                path,
                format!("{problem}; the value was left out"),
            ));
            continue;
        }
        match sample.metadata.get(id) {
            Some(there) if *there != value => report.say(ImportProblem::new(
                "import-conflict",
                FindingLevel::Warning,
                path,
                format!("`{id}` is {there} in the dataset and {value} in the files; {there} stays"),
            )),
            Some(_) => {}
            None => {
                sample.metadata.insert(id.to_owned(), value);
            }
        }
    }
    sample
        .tags
        .extend(found.tags.iter().chain(&request.tags).cloned());
    let partition = match &found.partition {
        Some(p) => renamed(&request.partitions, p).map(str::to_owned),
        None => request.partition.clone(),
    };
    if let Some(id) = partition.filter(|_| sample.partition.is_none()) {
        // The usual names of the same thing.
        let usual = match id.as_str() {
            "training" => "train",
            "val" | "valid" => "validation",
            "testing" => "test",
            other => other,
        };
        let id = if header.partition(&id).is_some() {
            id
        } else {
            let id = id_from(usual);
            if header.partition(&id).is_none() {
                header
                    .partitions
                    .push(Partition::new(&id, usual, role_of(&id)));
                report.new_partitions.push(id.clone());
            }
            id
        };
        sample.partition = Some(id);
    }
    if sample.group.is_none() {
        sample.group = found.group.clone().or_else(|| match &request.group {
            Some(GroupRule::Field { field }) => sample
                .metadata
                .get(field)
                .filter(|v| !v.is_unknown())
                .map(ToString::to_string),
            Some(GroupRule::Folder) => path.rsplit_once('/').map(|(folder, _)| folder.to_owned()),
            Some(GroupRule::Name { separator, parts }) if !separator.is_empty() => {
                let all: Vec<&str> = stem(path).split(separator.as_str()).collect();
                let most = all.len().min(*parts as usize);
                Some(all[..most].join(separator)).filter(|g| !g.is_empty())
            }
            _ => None,
        });
    }
    Ok(())
}

/// A value as the field's kind writes it: `7` is the text "7" for a field
/// that holds text, and 7 for a number.
fn convert(field: &MetadataField, value: &FieldValue) -> FieldValue {
    match (field.kind, value) {
        (_, FieldValue::Unknown { .. }) => value.clone(),
        (FieldKind::Text | FieldKind::Choice, FieldValue::Text(_)) => value.clone(),
        (FieldKind::Text | FieldKind::Choice, v) => FieldValue::Text(v.to_string()),
        (_, FieldValue::Text(text)) => match field.parse(text) {
            Ok(Some(v)) => v,
            _ => value.clone(),
        },
        (FieldKind::Number, v) => v.as_f64().map_or_else(|| value.clone(), FieldValue::Number),
        _ => value.clone(),
    }
}

/// An imported annotation as the dataset keeps it; `None`: its class is
/// left out on request.
fn take(
    found: &Annotation,
    sample: &Sample,
    schema: &AnnotationSchema,
    shapes: Shapes<'_>,
    request: &ImportRequest,
) -> Result<Option<Annotation>> {
    let Some(class) = renamed(&request.classes, &found.class) else {
        return Ok(None);
    };
    let mut a = found.clone();
    class.clone_into(&mut a.class);
    if a.source == Source::Import {
        a.state = request.state.unwrap_or(ReviewState::AwaitingReview);
    }
    if let Some(g) = &mut a.geometry {
        let wrong = |m: String| DataError::new("invalid-annotation", m);
        *g = shapes
            .geometry(&shapes.value(g).map_err(wrong)?)
            .map_err(wrong)?;
    }
    check_annotation(&a, sample, schema, shapes)
        .map_err(|e| DataError::new("invalid-annotation", e.message))?;
    Ok(Some(a))
}

/// Whether a sample has an annotation that says the same.
fn has_already(sample: &Sample, new: &Annotation) -> bool {
    sample.annotations.iter().any(|a| {
        a.class == new.class
            && a.geometry == new.geometry
            && a.text == new.text
            && a.measurement == new.measurement
            && a.image == new.image
    })
}

/// Where images come from and go to.
struct Place<'a> {
    files: &'a FolderFiles,
    root: &'a Path,
    objects: Option<&'a Arc<dyn ObjectStore>>,
    link: bool,
    outside: bool,
}

type Images = std::result::Result<Vec<Loaded>, Vec<ImportProblem>>;

impl Place<'_> {
    /// Reads the images of some samples, several at a time.
    fn load(&self, samples: &[ImportedSample]) -> Vec<Images> {
        let lease = ov_core::threads::lease(samples.len().clamp(1, 16) - 1);
        let workers = lease.threads();
        let next = AtomicUsize::new(0);
        let mut done: Vec<(usize, Images)> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..workers)
                .map(|_| {
                    scope.spawn(|| {
                        let mut mine = Vec::new();
                        loop {
                            let i = next.fetch_add(1, Ordering::Relaxed);
                            let Some(sample) = samples.get(i) else {
                                return mine;
                            };
                            mine.push((i, self.images(sample)));
                        }
                    })
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|h| h.join().unwrap_or_default())
                .collect()
        });
        done.sort_by_key(|(i, _)| *i);
        let mut all: Vec<Images> = done.into_iter().map(|(_, images)| images).collect();
        // Only after a worker panicked, which reading a file does not do.
        all.resize_with(samples.len(), || Err(Vec::new()));
        all
    }

    fn images(&self, sample: &ImportedSample) -> Images {
        let mut problems = Vec::new();
        let mut images = Vec::new();
        if sample.images.is_empty() {
            problems.push(ImportProblem::new(
                "missing-image",
                FindingLevel::Error,
                &sample.name,
                "no image is given",
            ));
        }
        for found in &sample.images {
            match self.image(&found.path) {
                Ok(mut loaded) => {
                    loaded.image.role = if found.role.is_empty() {
                        "image".into()
                    } else {
                        found.role.clone()
                    };
                    loaded.image.calibration.clone_from(&found.calibration);
                    images.push(loaded);
                }
                Err(e) => {
                    let code = if e.code == "file-missing" {
                        "missing-image"
                    } else {
                        &e.code
                    };
                    problems.push(ImportProblem::new(
                        code,
                        FindingLevel::Error,
                        &found.path,
                        e.message,
                    ));
                }
            }
        }
        if problems.is_empty() {
            Ok(images)
        } else {
            Err(problems)
        }
    }

    fn image(&self, path: &str) -> Result<Loaded> {
        let (bytes, file) = if inside(path) {
            (self.files.read(path)?, self.files.root().join(path))
        } else if self.outside {
            let file = self.files.root().join(path);
            (read(&file)?, file)
        } else {
            return error(
                "outside-source",
                format!(
                    "`{path}` is not below the imported folder; allow files outside it if you \
                     trust the source"
                ),
            );
        };
        let kind = extension(path);
        if OTHER_IMAGES.contains(&kind.as_str()) {
            return error(
                "unsupported-image",
                format!("this build does not read `{kind}` images: `{path}`"),
            );
        }
        let (width, height, format, turned) = describe_image(std::io::Cursor::new(&bytes), path)?;
        let sha256 = digest(&bytes);
        let storage = if self.link {
            // Relative to the dataset where the file is beside it in the
            // same project (`../images/…`), so that a project moved or
            // copied as a whole keeps its links; absolute otherwise.
            let file = match file.strip_prefix(self.root) {
                Ok(relative) => relative.to_path_buf(),
                Err(_) => match self.root.parent().and_then(|p| file.strip_prefix(p).ok()) {
                    Some(relative) => Path::new("..").join(relative),
                    None => file,
                },
            };
            ImageStorage::Linked {
                path: file.to_string_lossy().replace('\\', "/"),
            }
        } else {
            if let Some(objects) = self.objects {
                objects.write(&sha256, &kind, &bytes)?;
            }
            ImageStorage::Managed
        };
        Ok(Loaded {
            image: ImageRef {
                role: String::new(),
                sha256,
                extension: kind,
                bytes: bytes.len() as u64,
                width,
                height,
                format,
                storage,
                original: Some(path.to_owned()),
                calibration: None,
            },
            turned,
        })
    }
}

/// Images below a folder that a format found no use for.
pub(crate) fn unsupported_images(files: &dyn DataFiles) -> Vec<ImportProblem> {
    files
        .list()
        .iter()
        .filter(|f| OTHER_IMAGES.contains(&extension(f).as_str()))
        .map(|f| {
            ImportProblem::new(
                "unsupported-image",
                FindingLevel::Warning,
                f,
                format!("this build does not read `{}` images", extension(f)),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_stay_within_a_folder_unless_told_otherwise() {
        for (pattern, path, yes) in [
            ("*.png", "a.png", true),
            ("*.png", "x/a.png", false),
            ("**/*.png", "x/y/a.png", true),
            ("**/*.png", "a.png", true),
            ("x/**", "x/y/a.png", true),
            ("x/**", "y/a.png", false),
            ("plate_??.png", "plate_07.png", true),
            ("plate_??.png", "plate_7.png", false),
        ] {
            assert_eq!(matches(pattern, path), yes, "{pattern} {path}");
        }
    }

    #[test]
    fn names_become_identifiers() {
        assert_eq!(id_from("Missing Hole"), "missing_hole");
        assert_eq!(id_from(" 3-Riß! "), "3_ri");
        assert!(id_from("划痕").starts_with("c_"));
    }
}
