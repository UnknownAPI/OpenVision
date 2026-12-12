//! COCO object detection, instance segmentation and keypoints
//! (<https://cocodataset.org/#format-data>).
//!
//! Boxes are `[x, y, width, height]` and polygons lists of x, y, both
//! measured from the top left corner of the image: the numbers of
//! OpenVision. Keypoints are positions of pixels counted from 0, so their
//! centre is half a pixel further; `keypoint_offset` says otherwise for
//! files written by tools that measure. Several polygons of one object are
//! one area (their union), which becomes a mask; `iscrowd` becomes the
//! attribute `crowd`. A box beside an outline is what surrounds the
//! outline; beside landmarks it is kept in attributes.

use std::collections::BTreeMap;

use ov_core::Mask;
use ov_core::data::{
    ClassRole, DataContribution, DataFiles, DataSink, DatasetFormat, ExportData, ExportReport,
    FieldKind, FieldValue, FindingLevel, FormatInfo, ImportProblem, ImportedData, ImportedImage,
    ImportedSample, MetadataField, Parameters, SampleId, Shapes, Skeleton, SkeletonPoint,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    Classes, ImageIndex, Keeps, Names, choice, flag, imported, invalid, is, is_mask, landmarks,
    marks_of, mask_geometry, polygon, rectangle, report_losses, switch, text, words, wrong,
};
use crate::files::{Result, parse, pretty};

const ID: &str = "openvision.format.coco";
const BOX: [(&str, &str); 4] = [
    ("box_x", "Box left"),
    ("box_y", "Box top"),
    ("box_width", "Box width"),
    ("box_height", "Box height"),
];

struct Coco;

pub(super) fn contribution() -> DataContribution {
    DataContribution::format(
        ID,
        "COCO",
        "Boxes, polygons, run-length masks, instances and keypoints as COCO JSON; one file per \
         partition.",
        Coco,
    )
    .with_parameters(vec![
        words(
            "file",
            "Annotation file",
            "The JSON file to read; every COCO file below the folder when left out.",
        ),
        words(
            "images",
            "Image folder",
            "Where `file_name` is looked for besides the folder itself.",
        ),
        choice(
            "geometry",
            "Geometry",
            "What an object's annotation keeps when the file gives both: its outline or its box.",
            &["outline", "box"],
        ),
        switch(
            "measured_keypoints",
            "Keypoints are measured",
            "The file's keypoints are distances from the image's corner, not indices of pixels.",
        ),
    ])
}

#[derive(Deserialize)]
struct File {
    #[serde(default)]
    info: Value,
    #[serde(default)]
    licenses: Vec<Value>,
    images: Vec<ImageEntry>,
    #[serde(default)]
    annotations: Vec<Value>,
    #[serde(default)]
    categories: Vec<Category>,
}

#[derive(Deserialize)]
struct ImageEntry {
    id: Value,
    file_name: String,
    #[serde(default)]
    width: Option<u32>,
    #[serde(default)]
    height: Option<u32>,
    #[serde(default)]
    date_captured: Option<Value>,
}

#[derive(Deserialize)]
struct Category {
    id: i64,
    name: String,
    #[serde(default)]
    supercategory: Option<String>,
    #[serde(default)]
    keypoints: Vec<String>,
    #[serde(default)]
    skeleton: Vec<[i64; 2]>,
    /// Written by OpenVision, so that a class comes back as itself.
    #[serde(default)]
    openvision_id: Option<String>,
}

#[derive(Deserialize)]
struct Entry {
    #[serde(default)]
    id: Value,
    image_id: Value,
    category_id: i64,
    #[serde(default)]
    bbox: Option<Vec<f64>>,
    #[serde(default)]
    segmentation: Option<Value>,
    #[serde(default)]
    keypoints: Option<Vec<f64>>,
    #[serde(default)]
    iscrowd: Option<Value>,
    #[serde(default)]
    score: Option<f64>,
    #[serde(default)]
    attributes: BTreeMap<String, Value>,
}

/// The partition a file is named after: `instances_train2017.json`.
fn partition_of(path: &str) -> Option<String> {
    let stem = crate::import::stem(path);
    let last = stem
        .rsplit(['_', '-'])
        .next()?
        .trim_end_matches(char::is_numeric);
    let usual = ["train", "val", "valid", "validation", "test", "reference"];
    if usual.contains(&last) {
        return Some(last.to_owned());
    }
    // As this module writes them.
    stem.strip_prefix("instances_")
        .filter(|p| !p.is_empty() && *p != "all")
        .map(str::to_owned)
}

pub(super) fn scalar(value: &Value) -> Option<FieldValue> {
    match value {
        Value::Bool(v) => Some((*v).into()),
        Value::Number(n) => n
            .as_i64()
            .map(FieldValue::from)
            .or_else(|| n.as_f64().map(FieldValue::from)),
        Value::String(s) => Some(s.as_str().into()),
        Value::Object(o) => match (o.len(), o.get("unknown")) {
            (1, Some(Value::String(why))) => Some(FieldValue::Unknown {
                unknown: why.clone(),
            }),
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn kind_of(value: &FieldValue) -> FieldKind {
    match value {
        FieldValue::Boolean(_) => FieldKind::Boolean,
        FieldValue::Integer(_) => FieldKind::Integer,
        FieldValue::Number(_) => FieldKind::Number,
        FieldValue::Text(_) | FieldValue::Unknown { .. } => FieldKind::Text,
    }
}

/// A segmentation as COCO writes it: polygons, or run lengths.
pub(crate) fn segmentation(
    value: &Value,
    size: (u32, u32),
    shapes: Shapes<'_>,
) -> Result<Option<ov_core::data::Geometry>> {
    match value {
        Value::Array(parts) if parts.is_empty() => Ok(None),
        Value::Array(parts) => {
            let mut polygons = Vec::new();
            for part in parts {
                let numbers: Vec<f64> = serde_json::from_value(part.clone())
                    .map_err(|e| invalid(format!("the polygon is not a list of numbers: {e}")))?;
                if numbers.len() < 6 || numbers.len() % 2 != 0 {
                    return Err(invalid(format!(
                        "a polygon has {} numbers; it needs x and y of at least three points",
                        numbers.len()
                    )));
                }
                polygons.push(
                    numbers
                        .chunks_exact(2)
                        .map(|p| [p[0], p[1]])
                        .collect::<Vec<_>>(),
                );
            }
            if let [one] = polygons.as_slice() {
                return Ok(Some(polygon(one)));
            }
            let error = |e: ov_core::MaskError| invalid(e.to_string());
            let mut area = Mask::empty(size.0, size.1).map_err(error)?;
            for p in polygons {
                let part = Mask::from_contours(size.0, size.1, &[p]).map_err(error)?;
                area = area.combine(&part, ov_core::MaskOp::Union).map_err(error)?;
            }
            mask_geometry(shapes, &area).map(Some)
        }
        Value::Object(rle) => {
            let side: Vec<u32> = rle
                .get("size")
                .and_then(|s| serde_json::from_value(s.clone()).ok())
                .unwrap_or_default();
            let [height, width] = side[..] else {
                return Err(invalid("run lengths need `size`: height and width"));
            };
            if (width, height) != size {
                return Err(invalid(format!(
                    "the mask is {width} × {height} pixels, the image {} × {}",
                    size.0, size.1
                )));
            }
            let mask = match rle.get("counts") {
                Some(Value::String(text)) => Mask::from_coco(width, height, text),
                Some(list @ Value::Array(_)) => {
                    let counts: Vec<i64> = serde_json::from_value(list.clone())
                        .map_err(|e| invalid(format!("the run lengths: {e}")))?;
                    Mask::from_coco_counts(width, height, &counts)
                }
                _ => return Err(invalid("run lengths need `counts`")),
            }
            .map_err(|e| invalid(e.to_string()))?;
            mask_geometry(shapes, &mask).map(Some)
        }
        Value::Null => Ok(None),
        _ => Err(invalid("a segmentation is polygons or run lengths")),
    }
}

impl Coco {
    fn read(
        data: &mut ImportedData,
        classes: &mut Classes,
        (path, file): (&str, File),
        index: &ImageIndex<'_>,
        parameters: &Parameters,
        shapes: Shapes<'_>,
    ) {
        let folder = path.rsplit_once('/').map_or("", |(d, _)| d);
        let up = folder.rsplit_once('/').map_or("", |(d, _)| d);
        let partition = partition_of(path);
        let mut folders = vec![folder.to_owned(), format!("{up}/images")];
        folders.push("images".into());
        if let Some(p) = &partition {
            folders.push(format!("images/{p}"));
            folders.push(p.clone());
        }
        if let Some(f) = text(parameters, "images") {
            folders.insert(0, f.to_owned());
        }
        let folders: Vec<&str> = folders
            .iter()
            .map(|f| f.trim_start_matches('/'))
            .filter(|f| !f.is_empty())
            .collect();
        for (key, text) in [
            ("description", file.info.get("description")),
            ("source", file.info.get("url")),
            ("attribution", file.info.get("contributor")),
            ("license", file.licenses.first().and_then(|l| l.get("name"))),
        ] {
            if let Some(Value::String(text)) = text {
                if !text.is_empty() {
                    data.info.entry(key.into()).or_insert_with(|| text.clone());
                }
            }
        }
        let mut categories = BTreeMap::new();
        for c in &file.categories {
            let id = match &c.openvision_id {
                Some(id) if ov_core::data::valid_id(id) => {
                    classes.known(id, &c.name, ClassRole::Object)
                }
                _ => classes.id(&c.name, ClassRole::Object),
            };
            let parent = c
                .supercategory
                .as_ref()
                .filter(|s| !s.is_empty() && *s != &c.name && *s != "none")
                .map(|s| classes.id(s, ClassRole::Object));
            if let Some(class) = classes.get(&id) {
                if class.parent.is_none() {
                    class.parent = parent;
                }
                if !c.keypoints.is_empty() && class.skeleton.is_none() {
                    let name = |i: i64| {
                        usize::try_from(i - 1)
                            .ok()
                            .and_then(|i| c.keypoints.get(i).cloned())
                    };
                    class.skeleton = Some(Skeleton {
                        points: c
                            .keypoints
                            .iter()
                            .map(|name| SkeletonPoint {
                                id: name.clone(),
                                name: name.clone(),
                                required: false,
                            })
                            .collect(),
                        edges: c
                            .skeleton
                            .iter()
                            .filter_map(|[a, b]| Some([name(*a)?, name(*b)?]))
                            .collect(),
                    });
                }
            }
            categories.insert(c.id, (id, c.keypoints.clone()));
        }
        let mut places: BTreeMap<String, usize> = BTreeMap::new();
        for image in &file.images {
            let found = match index.find(&image.file_name, &folders) {
                Ok(path) => path,
                Err(problem) => {
                    data.problems.push(problem);
                    continue;
                }
            };
            let mut sample = ImportedSample {
                id: Some(format!("{path}#{}", image.id)),
                images: vec![ImportedImage {
                    path: found,
                    size: image.width.zip(image.height),
                    ..ImportedImage::default()
                }],
                partition: partition.clone(),
                ..ImportedSample::default()
            };
            if let Some(Value::String(date)) = &image.date_captured {
                let date = date.replace(' ', "T");
                if date.len() > 10 && ov_core::data::valid_timestamp(&format!("{date}Z")) {
                    let field = MetadataField::new("captured", "Captured", FieldKind::Timestamp);
                    if !data.fields.iter().any(|f| f.id == field.id) {
                        data.fields.push(field);
                    }
                    sample
                        .metadata
                        .insert("captured".into(), format!("{date}Z").as_str().into());
                }
            }
            if places
                .insert(image.id.to_string(), data.samples.len())
                .is_some()
            {
                data.problems.push(ImportProblem::new(
                    "ambiguous-match",
                    FindingLevel::Error,
                    path,
                    format!("two images have the id {}", image.id),
                ));
            }
            data.samples.push(sample);
        }
        for raw in &file.annotations {
            let mut say = |code: &str, id: &Value, message: String| {
                data.problems.push(ImportProblem::new(
                    code,
                    FindingLevel::Error,
                    format!("{path}: annotation {id}"),
                    message,
                ));
            };
            let entry: Entry = match serde_json::from_value(raw.clone()) {
                Ok(e) => e,
                Err(e) => {
                    say(
                        "invalid-annotation",
                        raw.get("id").unwrap_or(&Value::Null),
                        e.to_string(),
                    );
                    continue;
                }
            };
            let Some(sample) = places.get(&entry.image_id.to_string()) else {
                say(
                    "missing-image",
                    &entry.id,
                    format!("it is on image {}, which is not there", entry.image_id),
                );
                continue;
            };
            let Some((class, names)) = categories.get(&entry.category_id) else {
                say(
                    "unknown-class",
                    &entry.id,
                    format!("there is no category {}", entry.category_id),
                );
                continue;
            };
            let sample = &mut data.samples[*sample];
            let size = sample.images[0].size;
            match Self::annotation(&entry, class, names, size, classes, parameters, shapes) {
                Ok(a) => sample.annotations.push(a),
                Err(e) => say(&e.code, &entry.id, e.message),
            }
        }
    }

    fn annotation(
        entry: &Entry,
        class: &str,
        names: &[String],
        size: Option<(u32, u32)>,
        classes: &mut Classes,
        parameters: &Parameters,
        shapes: Shapes<'_>,
    ) -> Result<ov_core::data::Annotation> {
        let bbox = match entry.bbox.as_deref() {
            Some([x, y, w, h]) if *w >= 0.0 && *h >= 0.0 => Some([*x, *y, *w, *h]),
            Some(other) => return Err(invalid(format!("`{other:?}` is not a box"))),
            None => None,
        };
        let marks = entry
            .keypoints
            .as_ref()
            .filter(|k| !k.is_empty() && !names.is_empty())
            .map(|k| {
                if k.len() != names.len() * 3 {
                    return Err(invalid(format!(
                        "{} numbers are not x, y and visibility of {} keypoints",
                        k.len(),
                        names.len()
                    )));
                }
                let half = if flag(parameters, "measured_keypoints", false) {
                    0.0
                } else {
                    0.5
                };
                Ok(k.chunks_exact(3)
                    .zip(names)
                    .map(|(k, name)| match k[2] as i64 {
                        0 => (name.clone(), [0.0, 0.0], "missing"),
                        1 => (name.clone(), [k[0] + half, k[1] + half], "occluded"),
                        _ => (name.clone(), [k[0] + half, k[1] + half], "visible"),
                    })
                    .collect::<Vec<_>>())
            })
            .transpose()?;
        let boxed = text(parameters, "geometry") == Some("box");
        let outline = match (&entry.segmentation, size) {
            (Some(s), Some(size)) if !boxed => segmentation(s, size, shapes)?,
            (Some(s @ Value::Array(p)), None) if !boxed && p.len() == 1 => {
                segmentation(s, (1, 1), shapes)?
            }
            (Some(Value::Object(_) | Value::Array(_)), None) if !boxed => {
                return Err(invalid("the image's width and height are missing"));
            }
            _ => None,
        };
        let geometry = match (&marks, outline, bbox) {
            (Some(marks), ..) => landmarks(marks),
            (None, Some(outline), _) => outline,
            (None, None, Some([x, y, w, h])) => rectangle(x, y, x + w, y + h),
            (None, None, None) => {
                return Err(invalid("it has neither a box nor an outline nor keypoints"));
            }
        };
        let mut a = imported(class, Some(geometry), ID);
        let mut attribute = |id: &str, name: &str, value: FieldValue| {
            classes.attribute(class, MetadataField::new(id, name, kind_of(&value)));
            a.attributes.insert(id.into(), value);
        };
        if let (Some(_), Some(bbox)) = (&marks, bbox) {
            for ((id, name), v) in BOX.iter().zip(bbox) {
                attribute(id, name, v.into());
            }
        }
        if matches!(&entry.iscrowd, Some(Value::Number(n)) if n.as_i64() == Some(1))
            || entry.iscrowd == Some(Value::Bool(true))
        {
            attribute("crowd", "Crowd", true.into());
        }
        for (name, value) in &entry.attributes {
            if let Some(value) = scalar(value) {
                attribute(&crate::import::id_from(name), name, value);
            }
        }
        if let Some(score) = entry.score {
            a.score = Some(score);
            a.source = ov_core::data::Source::Model;
            a.state = ov_core::data::ReviewState::Proposed;
        }
        if let Some(p) = &mut a.provenance {
            p.external_id = Some(entry.id.to_string().trim_matches('"').to_owned());
        }
        Ok(a)
    }
}

/// What another program found, by sample, and what could not be used.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResultFile {
    pub found: BTreeMap<SampleId, Vec<ov_core::data::Annotation>>,
    pub problems: Vec<ImportProblem>,
}

/// Reads a COCO result list (`[{"image_id", "category_id", "bbox" …}]`)
/// made for this dataset's COCO export: images and categories have the
/// numbers the export gives them. An image may also be named.
pub fn coco_results(
    bytes: &[u8],
    snapshot: &crate::Snapshot,
    shapes: Shapes<'_>,
    watch: &crate::Watch<'_>,
) -> Result<ResultFile> {
    let entries: Vec<Value> = parse(bytes, "the result list")?;
    let schema = &snapshot.header().schema;
    let classes = super::placed_classes(schema);
    let mut images = BTreeMap::new();
    snapshot.for_each(watch, |sample| {
        if let Some(image) = sample.images.first() {
            let place = (sample.id.clone(), (image.width, image.height));
            if let Some(number) = sample.id.number() {
                images.insert(number.to_string(), place.clone());
            }
            images.insert(json!(sample.name).to_string(), place);
        }
        Ok(())
    })?;
    let mut out = ResultFile::default();
    let mut unused = Classes::default();
    for (i, raw) in entries.into_iter().enumerate() {
        let made = serde_json::from_value::<Entry>(raw)
            .map_err(|e| invalid(e.to_string()))
            .and_then(|entry| {
                let Some((id, size)) = images.get(&entry.image_id.to_string()) else {
                    return Err(ov_core::data::DataError::new(
                        "missing-image",
                        format!("there is no image {}", entry.image_id),
                    ));
                };
                let class = usize::try_from(entry.category_id - 1)
                    .ok()
                    .and_then(|i| classes.get(i));
                let Some(class) = class else {
                    return Err(ov_core::data::DataError::new(
                        "unknown-class",
                        format!("there is no category {}", entry.category_id),
                    ));
                };
                let names: Vec<String> = class
                    .skeleton
                    .iter()
                    .flat_map(|s| s.points.iter().map(|p| p.id.clone()))
                    .collect();
                let found = Coco::annotation(
                    &entry,
                    &class.id,
                    &names,
                    Some(*size),
                    &mut unused,
                    &Parameters::new(),
                    shapes,
                )?;
                Ok((id.clone(), found))
            });
        match made {
            Ok((id, found)) => out.found.entry(id).or_default().push(found),
            Err(e) => out.problems.push(ImportProblem::new(
                &e.code,
                FindingLevel::Error,
                format!("result {}", i + 1),
                e.message,
            )),
        }
    }
    Ok(out)
}

impl DatasetFormat for Coco {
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
        let index = ImageIndex::new(files);
        let mut data = ImportedData::default();
        let mut classes = Classes::default();
        let mut read = 0;
        if let Some(path) = text(parameters, "file") {
            let file: File = parse(&files.read(path)?, path)?;
            read += 1;
            Self::read(
                &mut data,
                &mut classes,
                (path, file),
                &index,
                parameters,
                shapes,
            );
        } else {
            for path in files.list().iter().filter(|f| f.ends_with(".json")) {
                // Other JSON files beside the data are none of ours.
                let Ok(file) = parse::<File>(&files.read(path)?, path) else {
                    continue;
                };
                read += 1;
                Self::read(
                    &mut data,
                    &mut classes,
                    (path, file),
                    &index,
                    parameters,
                    shapes,
                );
            }
        }
        if read == 0 {
            return wrong("no file here has COCO's `images`, `annotations` and `categories`");
        }
        data.schema = classes.schema;
        data.problems
            .extend(crate::import::unsupported_images(files));
        Ok(data)
    }

    fn export(&self, data: &ExportData<'_>, sink: &mut dyn DataSink) -> Result<ExportReport> {
        let half = if flag(data.parameters, "measured_keypoints", false) {
            0.0
        } else {
            0.5
        };
        let mut report = ExportReport::default();
        report_losses(
            &mut report,
            data.samples,
            data.schema,
            &Keeps {
                metadata: false,
                attributes: true,
                labels: false,
            },
        );
        let classes = super::placed_classes(data.schema);
        let names: Vec<Value> = classes
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let parent = c
                    .parent
                    .as_ref()
                    .and_then(|p| data.schema.class(p))
                    .map_or("", |p| p.name.as_str());
                let mut entry = json!({
                    "id": i + 1,
                    "name": c.name,
                    "supercategory": parent,
                    "openvision_id": c.id,
                });
                if let Some(s) = &c.skeleton {
                    let at = |id: &str| s.points.iter().position(|p| p.id == id).map(|i| i + 1);
                    let edges: Vec<[usize; 2]> = s
                        .edges
                        .iter()
                        .filter_map(|[a, b]| Some([at(a)?, at(b)?]))
                        .collect();
                    entry["keypoints"] = json!(s.points.iter().map(|p| &p.id).collect::<Vec<_>>());
                    entry["skeleton"] = json!(edges);
                }
                entry
            })
            .collect();
        let mut files: BTreeMap<&str, (Vec<Value>, Vec<Value>)> = BTreeMap::new();
        let mut used = Names::new();
        for sample in data.samples {
            let Some(image) = sample.images.first() else {
                continue;
            };
            let partition = sample.partition.as_deref().unwrap_or("all");
            let (name, extension) = used.of(sample);
            let name = format!("{partition}/{name}.{extension}");
            if data.images {
                sink.image(sample, &format!("images/{name}"))?;
            }
            let number = sample.id.number().unwrap_or(0);
            let (images, annotations) = files.entry(partition).or_default();
            images.push(json!({
                "id": number,
                "file_name": name,
                "width": image.width,
                "height": image.height,
            }));
            report.samples += 1;
            for a in &sample.annotations {
                let Some(category) = classes.iter().position(|c| c.id == a.class) else {
                    if data.schema.class(&a.class).map(|c| c.role) == Some(ClassRole::Ignore) {
                        report.lose(
                            "ignored-areas-not-kept",
                            a.id.as_str(),
                            "COCO has no areas to leave out; they are not written",
                        );
                    }
                    continue;
                };
                let Some(g) = &a.geometry else { continue };
                let size = (image.width, image.height);
                let mask = data.shapes.mask(g, size.0, size.1).map_err(invalid)?;
                let mut entry = json!({
                    "id": a.id.number().unwrap_or(0),
                    "image_id": number,
                    "category_id": category + 1,
                    "iscrowd": i32::from(a.attributes.get("crowd") == Some(&true.into())),
                });
                let [x0, y0, x1, y1] = data.shapes.bounds(g).map_err(invalid)?;
                let mut bbox = [x0, y0, x1 - x0, y1 - y0];
                let mut area = mask.area() as f64;
                if is(g, "std.landmarks") {
                    let given = data
                        .schema
                        .class(&a.class)
                        .and_then(|c| c.skeleton.as_ref());
                    let marks = marks_of(g);
                    let order: Vec<&String> = match given {
                        Some(s) => s.points.iter().map(|p| &p.id).collect(),
                        None => marks.iter().map(|m| &m.0).collect(),
                    };
                    let mut numbers = Vec::new();
                    let mut seen = 0;
                    for name in order {
                        match marks.iter().find(|m| &m.0 == name) {
                            Some((_, p, v)) if *v != "missing" => {
                                let level = if *v == "occluded" { 1.0 } else { 2.0 };
                                numbers.extend([p[0] - half, p[1] - half, level]);
                                seen += 1;
                            }
                            _ => numbers.extend([0.0, 0.0, 0.0]),
                        }
                    }
                    entry["keypoints"] = json!(numbers);
                    entry["num_keypoints"] = json!(seen);
                    let box_at = |i: usize| a.attributes.get(BOX[i].0).and_then(|v| v.as_f64());
                    if let (Some(x), Some(y), Some(w), Some(h)) =
                        (box_at(0), box_at(1), box_at(2), box_at(3))
                    {
                        bbox = [x, y, w, h];
                    }
                    area = bbox[2] * bbox[3];
                } else if is(g, "std.rectangle") {
                    area = bbox[2] * bbox[3];
                    entry["segmentation"] = json!([]);
                } else if is(g, "std.polygon") {
                    let outlines = data.shapes.outlines(g).map_err(invalid)?;
                    let flat: Vec<Vec<f64>> = outlines
                        .iter()
                        .map(|o| o.iter().flatten().copied().collect())
                        .collect();
                    entry["segmentation"] = json!(flat);
                } else if mask.is_empty() {
                    report.lose(
                        "geometry-not-kept",
                        a.id.as_str(),
                        format!("COCO has no place for {}", g.ty),
                    );
                    continue;
                } else {
                    if !is_mask(data.shapes, g) {
                        report.lose(
                            "geometry-converted",
                            a.id.as_str(),
                            format!("{} is written as the pixels it covers", g.ty),
                        );
                    }
                    entry["segmentation"] = json!({
                        "size": [size.1, size.0],
                        "counts": mask.to_coco(),
                    });
                }
                entry["bbox"] = json!(bbox);
                entry["area"] = json!(area);
                if let Some(score) = a.score.filter(|_| !a.is_truth()) {
                    entry["score"] = json!(score);
                }
                let more: BTreeMap<&String, &FieldValue> = a
                    .attributes
                    .iter()
                    .filter(|(k, _)| *k != "crowd" && !BOX.iter().any(|b| b.0 == *k))
                    .collect();
                if !more.is_empty() {
                    entry["attributes"] = json!(more);
                }
                annotations.push(entry);
                report.annotations += 1;
            }
        }
        for (partition, (images, annotations)) in files {
            let file = json!({
                "info": {
                    "description": data.name,
                    "version": data.version,
                },
                "images": images,
                "annotations": annotations,
                "categories": names,
            });
            sink.write(
                &format!("annotations/instances_{partition}.json"),
                &pretty(&file)?,
            )?;
        }
        Ok(report)
    }
}
