//! OpenVision's own exchange format: everything, with identities.
//!
//! `package.ovpkg.json` holds what is said of the dataset, `samples.jsonl`
//! a sample per line as datasets store them, `images/` the images under
//! their checksums. An import into an empty dataset keeps the ids of
//! samples and annotations.

use std::collections::BTreeMap;

use ov_core::data::{
    AnnotationSchema, DataContribution, DataFiles, DataSink, DatasetFormat, ExportData,
    ExportReport, FindingLevel, FormatInfo, ImportProblem, ImportedData, ImportedImage,
    ImportedSample, MetadataField, Parameters, Sample, Shapes,
};
use serde::{Deserialize, Serialize};

use super::wrong;
use crate::files::{Result, json, parse, pretty};

const ID: &str = "openvision.format.package";
const FILE: &str = "package.ovpkg.json";
const FORMAT: &str = "openvision.dataset-package";

struct Package;

pub(super) fn contribution() -> DataContribution {
    DataContribution::format(
        ID,
        "OpenVision package",
        "Samples, annotations with their history, classes and images, complete and with their \
         identities, as files to pass on.",
        Package,
    )
}

#[derive(Serialize, Deserialize)]
struct Head {
    format: String,
    format_version: u32,
    name: String,
    version: String,
    schema: AnnotationSchema,
    fields: Vec<MetadataField>,
}

impl DatasetFormat for Package {
    fn info(&self) -> FormatInfo {
        FormatInfo {
            imports: true,
            exports: true,
        }
    }

    fn import(&self, files: &dyn DataFiles, _: &Parameters, _: Shapes<'_>) -> Result<ImportedData> {
        let head: Head = parse(&files.read(FILE)?, FILE)?;
        if head.format != FORMAT || head.format_version != 1 {
            return wrong(format!(
                "`{FILE}` is `{}` version {}; this build reads `{FORMAT}` version 1",
                head.format, head.format_version
            ));
        }
        let mut data = ImportedData {
            schema: head.schema,
            fields: head.fields,
            ..ImportedData::default()
        };
        let place = "samples.jsonl";
        for (i, line) in files.read(place)?.split(|b| *b == b'\n').enumerate() {
            if line.is_empty() {
                continue;
            }
            let sample: Sample = match parse(line, place) {
                Ok(s) => s,
                Err(e) => {
                    data.problems.push(ImportProblem::new(
                        "invalid-record",
                        FindingLevel::Error,
                        format!("{place}:{}", i + 1),
                        e.message,
                    ));
                    continue;
                }
            };
            if !sample.resources.is_empty() {
                data.problems.push(ImportProblem::new(
                    "resources-left-out",
                    FindingLevel::Warning,
                    sample.id.as_str(),
                    "files attached to the sample besides its images are not in the package",
                ));
            }
            data.samples.push(ImportedSample {
                id: Some(sample.id.0),
                name: sample.name,
                images: sample
                    .images
                    .into_iter()
                    .map(|i| ImportedImage {
                        path: format!("images/{}.{}", i.sha256, i.extension),
                        role: i.role,
                        size: Some((i.width, i.height)),
                        calibration: i.calibration,
                    })
                    .collect(),
                metadata: sample.metadata,
                tags: sample.tags.into_iter().collect(),
                partition: sample.partition,
                group: sample.group,
                annotations: sample.annotations,
                state: sample.state,
                derived: sample.derived,
            });
        }
        Ok(data)
    }

    fn export(&self, data: &ExportData<'_>, sink: &mut dyn DataSink) -> Result<ExportReport> {
        let mut report = ExportReport::default();
        let head = Head {
            format: FORMAT.into(),
            format_version: 1,
            name: data.name.into(),
            version: data.version.into(),
            schema: data.schema.clone(),
            fields: data.fields.to_vec(),
        };
        sink.write(FILE, &pretty(&head)?)?;
        let mut lines = Vec::new();
        let mut written = BTreeMap::new();
        for s in data.samples {
            lines.extend(json(s)?);
            lines.push(b'\n');
            if data.images {
                for (i, image) in s.images.iter().enumerate() {
                    let path = format!("images/{}.{}", image.sha256, image.extension);
                    if written.insert(path.clone(), ()).is_none() {
                        // A sink copies a sample's first image.
                        let mut one = s.clone();
                        one.images.swap(0, i);
                        sink.image(&one, &path)?;
                    }
                }
            }
            if !s.resources.is_empty() {
                report.lose(
                    "resources-left-out",
                    s.id.as_str(),
                    "files attached to samples besides their images are not written",
                );
            }
            report.samples += 1;
            report.annotations += s.annotations.len() as u64;
        }
        sink.write("samples.jsonl", &lines)?;
        Ok(report)
    }
}
