//! Plain images, and the dataset manifests of batch runs (`*.ovdata.json`).

use std::collections::{BTreeMap, BTreeSet};

use ov_core::data::{
    Acceptance, ClassRole, DataContribution, DataFiles, DataSink, DatasetFormat, ExportData,
    ExportReport, FieldValue, FindingLevel, FormatInfo, ImportProblem, ImportedData, ImportedImage,
    ImportedSample, Parameters, Shapes,
};
use serde::{Deserialize, Serialize};

use super::raster::LabelImage;
use super::{
    Classes, Keeps, Names, flag, imported, mask_geometry, report_losses, switch, text,
    typed_metadata, words, wrong,
};
use crate::files::{Result, parse, pretty};
use crate::import::{is_image, unsupported_images};

const IMAGES: &str = "openvision.format.images";
const MANIFEST: &str = "openvision.format.ovdata";

struct Images;
struct Manifest;

pub(super) fn contributions() -> Vec<DataContribution> {
    vec![
        DataContribution::format(
            IMAGES,
            "Images",
            "Image files of a folder; optionally labelled by the folder they are in.",
            Images,
        )
        .with_parameters(vec![
            switch(
                "recursive",
                "Subfolders",
                "Read images of subfolders too (yes when left out).",
            ),
            switch(
                "folder_labels",
                "Folders are labels",
                "An image's label is the name of its folder.",
            ),
        ]),
        DataContribution::format(
            MANIFEST,
            "Batch dataset manifest",
            "The `*.ovdata.json` files batch runs read: images, expected outcomes, tags and \
             metadata.",
            Manifest,
        )
        .with_parameters(vec![
            words(
                "file",
                "Manifest",
                "The manifest; the only one when left out.",
            ),
            switch(
                "verify",
                "Verify checksums",
                "Compare every image with the manifest's checksum (yes when left out).",
            ),
            words(
                "mask_field",
                "Mask field",
                "The metadata entry that names a mask image; `ground_truth_mask` when left out.",
            ),
            words(
                "mask_class",
                "Mask class",
                "The class of these masks; `defect` when left out.",
            ),
        ]),
    ]
}

impl DatasetFormat for Images {
    fn info(&self) -> FormatInfo {
        FormatInfo {
            imports: true,
            exports: false,
        }
    }

    fn import(
        &self,
        files: &dyn DataFiles,
        parameters: &Parameters,
        _: Shapes<'_>,
    ) -> Result<ImportedData> {
        let recursive = flag(parameters, "recursive", true);
        let labelled = flag(parameters, "folder_labels", false);
        let mut data = ImportedData::default();
        let mut classes = Classes::default();
        for path in files.list().iter().filter(|f| is_image(f)) {
            let folder = path
                .rsplit_once('/')
                .map(|(d, _)| d.rsplit('/').next().unwrap_or(d));
            if !recursive && folder.is_some() {
                continue;
            }
            let annotations = match folder.filter(|_| labelled) {
                Some(name) => {
                    let id = classes.id(name, ClassRole::Label);
                    if let Some(c) = classes.get(&id) {
                        c.acceptance = super::table::acceptance_of(&id);
                    }
                    vec![imported(&id, None, IMAGES)]
                }
                None => Vec::new(),
            };
            data.samples.push(ImportedSample {
                images: vec![ImportedImage {
                    path: path.clone(),
                    ..ImportedImage::default()
                }],
                annotations,
                ..ImportedSample::default()
            });
        }
        classes.schema.single_label = labelled;
        data.schema = classes.schema;
        data.problems = unsupported_images(files);
        if data.samples.is_empty() && data.problems.is_empty() {
            return wrong("there are no images here");
        }
        Ok(data)
    }
}

// The manifest as `ov-session` writes it (format version 1 and 2).

#[derive(Serialize, Deserialize)]
struct File {
    format: String,
    format_version: u32,
    name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    description: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    outcomes: Vec<Outcome>,
    #[serde(default)]
    next_id: u64,
    samples: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
struct Outcome {
    id: String,
    name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<String>,
    #[serde(default)]
    order: i32,
    #[serde(default)]
    severity: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    routing: Option<String>,
    #[serde(default)]
    acceptance: Acceptance,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    id: String,
    path: String,
    name: String,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    tags: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    expected: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    expected_outcome: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    metadata: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    checksum: Option<String>,
}

impl DatasetFormat for Manifest {
    fn info(&self) -> FormatInfo {
        FormatInfo {
            imports: true,
            exports: true,
        }
    }

    fn import(
        &self,
        files: &dyn DataFiles,
        parameters: &Parameters,
        shapes: Shapes<'_>,
    ) -> Result<ImportedData> {
        let path = match text(parameters, "file") {
            Some(p) => p.to_owned(),
            None => {
                let mut all = files.list().iter().filter(|f| f.ends_with(".ovdata.json"));
                match (all.next(), all.next()) {
                    (Some(one), None) => one.clone(),
                    (None, _) => return wrong("there is no `*.ovdata.json` here"),
                    _ => return wrong("there are several manifests; name one with `file`"),
                }
            }
        };
        let file: File = parse(&files.read(&path)?, &path)?;
        if file.format != "openvision.dataset" || !(1..=2).contains(&file.format_version) {
            return wrong(format!(
                "`{path}` is not a dataset manifest of version 1 or 2"
            ));
        }
        let folder = path.rsplit_once('/').map_or("", |(d, _)| d);
        let below = |p: &str| {
            if folder.is_empty() || std::path::Path::new(p).is_absolute() {
                p.to_owned()
            } else {
                format!("{folder}/{p}")
            }
        };
        let mask_field = text(parameters, "mask_field").unwrap_or("ground_truth_mask");
        let mask_class = text(parameters, "mask_class").unwrap_or("defect");
        let verify = flag(parameters, "verify", true);
        let mut data = ImportedData::default();
        if !file.description.is_empty() {
            data.info
                .insert("description".into(), file.description.clone());
        }
        let mut classes = Classes::default();
        for o in &file.outcomes {
            let id = classes.known(&o.id, &o.name, ClassRole::Label);
            if let Some(c) = classes.get(&id) {
                c.description.clone_from(&o.description);
                c.color.clone_from(&o.color);
                c.acceptance = o.acceptance;
            }
        }
        let mut metadata = Vec::new();
        for entry in file.samples {
            let image = below(&entry.path);
            let mut sample = ImportedSample {
                id: Some(entry.id.clone()),
                name: entry.name,
                tags: entry.tags.into_iter().collect(),
                ..ImportedSample::default()
            };
            // The outcome says more than good or defective.
            let expected = entry.expected.filter(|e| e != "unknown");
            if let Some(name) = entry.expected_outcome.or(expected) {
                let id = classes.known(&name, &name, ClassRole::Label);
                if let Some(c) = classes.get(&id) {
                    if c.acceptance == Acceptance::Undecided {
                        c.acceptance = super::table::acceptance_of(&id);
                    }
                }
                sample.annotations.push(imported(&id, None, MANIFEST));
            }
            if let Some(known) = entry.checksum.filter(|_| verify) {
                if let Ok(bytes) = files.read(&image) {
                    if ov_engine::fnv1a64(&bytes) != known {
                        data.problems.push(ImportProblem::new(
                            "resource-changed",
                            FindingLevel::Warning,
                            &image,
                            "the image is not the one the manifest was made with",
                        ));
                    }
                }
            }
            let mut values = entry.metadata;
            if let Some(mask) = values.get(mask_field) {
                let place = below(mask);
                let areas = files
                    .read(&place)
                    .and_then(|b| LabelImage::read(&b, &place))
                    .and_then(|i| i.masks());
                match areas {
                    Ok(areas) => {
                        let mut whole: Option<ov_core::Mask> = None;
                        for (_, area) in areas.into_iter().filter(|(v, _)| *v != 0) {
                            whole = Some(match whole {
                                None => area,
                                Some(w) => w
                                    .combine(&area, ov_core::MaskOp::Union)
                                    .map_err(|e| super::invalid(e.to_string()))?,
                            });
                        }
                        if let Some(area) = whole {
                            let class = classes.id(mask_class, ClassRole::Object);
                            let g = mask_geometry(shapes, &area)?;
                            sample.annotations.push(imported(&class, Some(g), MANIFEST));
                        }
                        values.remove(mask_field);
                    }
                    Err(e) => data.problems.push(ImportProblem::new(
                        "missing-mask",
                        FindingLevel::Error,
                        &place,
                        e.message,
                    )),
                }
            }
            sample.images.push(ImportedImage {
                path: image,
                ..ImportedImage::default()
            });
            metadata.push((data.samples.len(), values));
            data.samples.push(sample);
        }
        let (fields, mut typed) = typed_metadata(&mut metadata);
        data.fields = fields;
        for (i, sample) in data.samples.iter_mut().enumerate() {
            sample.metadata = typed.remove(&i).unwrap_or_default();
        }
        classes.schema.single_label = true;
        data.schema = classes.schema;
        Ok(data)
    }

    fn export(&self, data: &ExportData<'_>, sink: &mut dyn DataSink) -> Result<ExportReport> {
        let mut report = ExportReport::default();
        report_losses(
            &mut report,
            data.samples,
            data.schema,
            &Keeps {
                metadata: true,
                attributes: true,
                labels: true,
            },
        );
        let mut names = Names::new();
        let mut samples = Vec::new();
        for s in data.samples {
            let (name, extension) = names.of(s);
            let path = format!("images/{name}.{extension}");
            if data.images {
                sink.image(s, &path)?;
            }
            let label = s
                .annotations
                .iter()
                .find(|a| data.schema.class(&a.class).map(|c| c.role) == Some(ClassRole::Label));
            if s.annotations.iter().any(|a| a.geometry.is_some()) {
                report.lose(
                    "annotations-not-kept",
                    s.id.as_str(),
                    "a manifest has no place for annotations in the image",
                );
            }
            if s.group.is_some() {
                report.lose(
                    "group-not-kept",
                    s.id.as_str(),
                    "a manifest does not say which samples show the same part",
                );
            }
            let expected = label
                .and_then(|a| data.schema.class(&a.class))
                .and_then(|c| match c.acceptance {
                    Acceptance::Accept => Some("good".to_owned()),
                    Acceptance::Reject => Some("defective".to_owned()),
                    _ => None,
                });
            let mut tags = s.tags.clone();
            tags.extend(s.partition.clone());
            samples.push(Entry {
                id: s.id.0.clone(),
                path,
                name: s.name.clone(),
                tags,
                expected,
                expected_outcome: label.map(|a| a.class.clone()),
                metadata: s
                    .metadata
                    .iter()
                    .filter(|(_, v)| !matches!(v, FieldValue::Unknown { .. }))
                    .map(|(k, v)| (k.clone(), v.to_string()))
                    .collect(),
                checksum: None,
            });
            report.samples += 1;
            report.annotations += u64::from(label.is_some());
        }
        let outcomes: Vec<Outcome> = data
            .schema
            .labels()
            .zip(0..)
            .map(|(c, order)| Outcome {
                id: c.id.clone(),
                name: c.name.clone(),
                description: c.description.clone(),
                color: c.color.clone(),
                order,
                severity: 0,
                routing: None,
                acceptance: c.acceptance,
            })
            .collect();
        let next_id = data
            .samples
            .iter()
            .filter_map(|s| s.id.number())
            .max()
            .unwrap_or(0)
            + 1;
        let file = File {
            format: "openvision.dataset".into(),
            format_version: 2,
            name: data.name.into(),
            description: format!("{} of dataset `{}`", data.version, data.name),
            outcomes,
            next_id,
            samples,
        };
        sink.write("dataset.ovdata.json", &pretty(&file)?)?;
        Ok(report)
    }
}
