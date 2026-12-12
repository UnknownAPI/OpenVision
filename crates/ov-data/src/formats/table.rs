//! Tables and lists of records.
//!
//! **CSV** (RFC 4180, UTF-8): one row per image with its label and
//! metadata, or one row per annotation with a box, a transcription or an
//! expected measurement. The first row names the columns.
//!
//! **JSON records**: a list of objects, or one object per line:
//! `{"image": "a.png", "label": "good", "metadata": {…}, "annotations":
//! [{"class": "scratch", "geometry": {"type": "std.rectangle", "value":
//! {…}}}]}` — the simplest way for a program to hand over typed
//! annotations of any kind.

use std::collections::BTreeMap;

use ov_core::data::{
    Acceptance, ClassRole, DataContribution, DataFiles, DataSink, DatasetFormat, ExportData,
    ExportReport, FieldKind, FieldValue, FindingLevel, FormatInfo, Geometry, ImportProblem,
    ImportedData, ImportedImage, ImportedSample, MeasurementReference, MetadataField, Parameters,
    Shapes, TextContent,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::coco::{kind_of, scalar};
use super::{
    Classes, ImageIndex, Keeps, Names, choice, imported, invalid, is, rectangle, report_losses,
    text, typed_metadata, words, wrong,
};
use crate::files::{Result, parse};
use crate::import::id_from;

const TABLE: &str = "openvision.format.table";
const RECORDS: &str = "openvision.format.records";
const FOLDER: &str = "The folder image paths are relative to, besides the file's own.";

struct Table;
struct Records;

pub(super) fn contributions() -> Vec<DataContribution> {
    vec![
        DataContribution::format(
            TABLE,
            "CSV table",
            "One row per image with label, partition and metadata, or one row per annotation with \
             box, text or expected measurement.",
            Table,
        )
        .with_parameters(vec![
            words("file", "Table", "The CSV file; the only one when left out."),
            words("images", "Image folder", FOLDER),
            words(
                "image_column",
                "Image column",
                "`image`, `path`, `file` or `filename` when left out.",
            ),
            words(
                "label_column",
                "Label column",
                "`label`, `class` or `category` when left out.",
            ),
            choice(
                "separator",
                "Separator",
                "Found from the first row when left out.",
                &["comma", "semicolon", "tab"],
            ),
            choice(
                "rows",
                "Rows",
                "What an export writes a row for.",
                &["samples", "annotations"],
            ),
        ]),
        DataContribution::format(
            RECORDS,
            "JSON records",
            "Samples with labels, metadata and typed annotations as a JSON list or as JSON lines.",
            Records,
        )
        .with_parameters(vec![
            words(
                "file",
                "File",
                "The JSON or JSONL file; the only one when left out.",
            ),
            words("images", "Image folder", FOLDER),
        ]),
    ]
}

// ---------------------------------------------------------------------------
// CSV

/// Rows with the line each begins on.
pub(crate) fn read_csv(source: &str, separator: char) -> Result<Vec<(usize, Vec<String>)>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let (mut quoted, mut was_quoted) = (false, false);
    let (mut line, mut first) = (1, 1);
    let mut chars = source.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\n' {
            line += 1;
        }
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    cell.push('"');
                    chars.next();
                }
                '"' => quoted = false,
                _ => cell.push(c),
            }
            continue;
        }
        match c {
            '"' if cell.is_empty() && !was_quoted => (quoted, was_quoted) = (true, true),
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' => {
                row.push(std::mem::take(&mut cell));
                let done = std::mem::take(&mut row);
                if was_quoted || done.iter().any(|c| !c.is_empty()) {
                    rows.push((first, done));
                }
                (was_quoted, first) = (false, line);
            }
            c if c == separator => {
                row.push(std::mem::take(&mut cell));
                was_quoted = false;
            }
            c => cell.push(c),
        }
    }
    if quoted {
        return wrong(format!("a quoted cell of line {first} does not end"));
    }
    if !cell.is_empty() || !row.is_empty() || was_quoted {
        row.push(cell);
        rows.push((first, row));
    }
    Ok(rows)
}

pub(crate) fn csv_cell(text: &str) -> String {
    if text.contains(['"', ',', '\n', '\r']) || text != text.trim() {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

fn csv_line<'a>(cells: impl IntoIterator<Item = &'a String>) -> String {
    let cells: Vec<String> = cells.into_iter().map(|c| csv_cell(c)).collect();
    cells.join(",") + "\r\n"
}

/// The file to read: the one that was named, or the only one of its kind.
fn chosen(files: &dyn DataFiles, parameters: &Parameters, kinds: &[&str]) -> Result<String> {
    if let Some(file) = text(parameters, "file") {
        return Ok(file.to_owned());
    }
    let all: Vec<&String> = files
        .list()
        .iter()
        .filter(|f| {
            kinds.iter().any(|k| f.to_lowercase().ends_with(k)) && !f.ends_with(".ovdata.json")
        })
        .collect();
    match all[..] {
        [one] => Ok(one.clone()),
        [] => wrong(format!("there is no {} file", kinds.join(" or "))),
        _ => wrong(format!(
            "there are {} files it could be; name one with the parameter `file`",
            all.len()
        )),
    }
}

/// Image folders to look in: the file's own and the one that was named.
fn folders(file: &str, parameters: &Parameters) -> Vec<String> {
    let own = file.rsplit_once('/').map_or("", |(d, _)| d).to_owned();
    text(parameters, "images")
        .map(str::to_owned)
        .into_iter()
        .chain((!own.is_empty()).then_some(own))
        .collect()
}

/// Makes the labels of a sample: `good` and `bad` words are known.
fn label(classes: &mut Classes, name: &str) -> String {
    let id = classes.id(name, ClassRole::Label);
    if let Some(class) = classes.get(&id) {
        class.acceptance = acceptance_of(&id);
    }
    id
}

pub(super) fn acceptance_of(id: &str) -> Acceptance {
    match id {
        "good" | "ok" | "normal" | "pass" | "accept" | "accepted" => Acceptance::Accept,
        "bad" | "defective" | "nok" | "ng" | "anomaly" | "anomalous" | "fail" | "reject"
        | "rejected" => Acceptance::Reject,
        _ => Acceptance::Undecided,
    }
}

const BOX: [&str; 4] = ["left", "top", "right", "bottom"];
const MEASURE: [&str; 5] = ["value", "nominal", "lower", "upper", "uncertainty"];

impl DatasetFormat for Table {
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
        _: Shapes<'_>,
    ) -> Result<ImportedData> {
        let path = chosen(files, parameters, &[".csv", ".tsv"])?;
        let bytes = files.read(&path)?;
        let Ok(source) = std::str::from_utf8(&bytes) else {
            return wrong(format!("`{path}` is not UTF-8 text"));
        };
        let separator = match text(parameters, "separator") {
            Some("comma") => ',',
            Some("semicolon") => ';',
            Some(_) => '\t',
            None => {
                let first = source.lines().next().unwrap_or("");
                [',', ';', '\t']
                    .into_iter()
                    .max_by_key(|s| (first.matches(*s).count(), *s == ','))
                    .unwrap_or(',')
            }
        };
        let mut rows = read_csv(source, separator)?.into_iter();
        let Some((_, head)) = rows.next() else {
            return wrong(format!("`{path}` is empty"));
        };
        let head: Vec<String> = head.iter().map(|h| h.trim().to_owned()).collect();
        let column = |asked: Option<&str>, usual: &[&str]| -> Result<Option<usize>> {
            match asked {
                Some(name) => match head.iter().position(|h| h == name) {
                    Some(i) => Ok(Some(i)),
                    None => wrong(format!("`{path}` has no column `{name}`")),
                },
                None => Ok(head
                    .iter()
                    .position(|h| usual.contains(&h.to_lowercase().as_str()))),
            }
        };
        let Some(image) = column(
            text(parameters, "image_column"),
            &[
                "image",
                "path",
                "file",
                "filename",
                "file_name",
                "image_path",
            ],
        )?
        else {
            return wrong(format!(
                "`{path}` has no column of images; name it with `image_column` (columns: {})",
                head.join(", ")
            ));
        };
        let class = column(
            text(parameters, "label_column"),
            &["label", "class", "category"],
        )?;
        let usual = |name: &str| column(None, &[name]);
        let (name, partition, group) = (
            usual("name")?,
            match usual("partition")? {
                Some(p) => Some(p),
                None => usual("split")?,
            },
            usual("group")?,
        );
        let tags = usual("tags")?;
        let mut edges = Vec::new();
        for side in BOX {
            edges.extend(usual(side)?);
        }
        let edges: Option<[usize; 4]> = edges.try_into().ok();
        let written = usual("text")?;
        let quantity = usual("quantity")?;
        let unit = usual("unit")?;
        let numbers: Vec<Option<usize>> = if quantity.is_some() {
            MEASURE.iter().map(|m| usual(m)).collect::<Result<_>>()?
        } else {
            Vec::new()
        };
        let (method, instrument) = match quantity {
            Some(_) => (usual("method")?, usual("instrument")?),
            None => (None, None),
        };
        let known: Vec<usize> = [image]
            .into_iter()
            .chain(
                [
                    class, name, partition, group, tags, written, quantity, method, instrument,
                ]
                .into_iter()
                .flatten(),
            )
            .chain(unit.filter(|_| quantity.is_some()))
            .chain(edges.into_iter().flatten())
            .chain(numbers.iter().copied().flatten())
            .collect();
        let index = ImageIndex::new(files);
        let folders = folders(&path, parameters);
        let folders: Vec<&str> = folders.iter().map(String::as_str).collect();
        let mut data = ImportedData::default();
        let mut classes = Classes::default();
        let mut places: BTreeMap<String, usize> = BTreeMap::new();
        let mut metadata: Vec<(usize, BTreeMap<String, String>)> = Vec::new();
        for (line, row) in rows {
            let place = format!("{path}:{line}");
            let mut say = |code: &str, message: String| {
                data.problems.push(ImportProblem::new(
                    code,
                    FindingLevel::Error,
                    &place,
                    message,
                ));
            };
            if row.len() != head.len() {
                say(
                    "invalid-record",
                    format!("{} cells, but {} columns", row.len(), head.len()),
                );
                continue;
            }
            let cell = |i: Option<usize>| i.map(|i| row[i].trim()).filter(|t| !t.is_empty());
            let Some(file) = cell(Some(image)) else {
                say("missing-image", "the row names no image".into());
                continue;
            };
            let file = match index.find(file, &folders) {
                Ok(file) => file,
                Err(mut problem) => {
                    problem.message = format!("{} ({place})", problem.message);
                    data.problems.push(problem);
                    continue;
                }
            };
            let at = *places.entry(file.clone()).or_insert_with(|| {
                data.samples.push(ImportedSample {
                    name: cell(name).unwrap_or_default().to_owned(),
                    images: vec![ImportedImage {
                        path: file,
                        ..ImportedImage::default()
                    }],
                    partition: cell(partition).map(str::to_owned),
                    group: cell(group).map(str::to_owned),
                    tags: cell(tags)
                        .map(|t| t.split('|').map(|t| t.trim().to_owned()).collect())
                        .unwrap_or_default(),
                    ..ImportedSample::default()
                });
                let more = head
                    .iter()
                    .enumerate()
                    .filter(|(i, h)| !known.contains(i) && !h.is_empty())
                    .map(|(i, h)| (h.clone(), row[i].clone()))
                    .collect();
                metadata.push((data.samples.len() - 1, more));
                data.samples.len() - 1
            });
            let number = |i: usize| -> std::result::Result<Option<f64>, String> {
                match row[i].trim() {
                    "" => Ok(None),
                    t => match t.parse::<f64>() {
                        Ok(v) if v.is_finite() => Ok(Some(v)),
                        _ => Err(format!("`{t}` in column `{}` is not a number", head[i])),
                    },
                }
            };
            let made = (|| -> std::result::Result<_, String> {
                let mut sides = Vec::new();
                for i in edges.into_iter().flatten() {
                    sides.push(number(i)?);
                }
                let geometry = match sides[..] {
                    [Some(x0), Some(y0), Some(x1), Some(y1)] => {
                        if x1 < x0 || y1 < y0 {
                            return Err("the box ends before it begins".into());
                        }
                        Some(rectangle(x0, y0, x1, y1))
                    }
                    [] | [None, None, None, None] => None,
                    _ => return Err("the box is not complete".into()),
                };
                let mut v = [None; 5];
                for (slot, i) in v.iter_mut().zip(&numbers) {
                    if let Some(i) = i {
                        *slot = number(*i)?;
                    }
                }
                let measurement = cell(quantity).map(|q| MeasurementReference {
                    quantity: q.to_owned(),
                    unit: cell(unit).unwrap_or_default().to_owned(),
                    value: v[0],
                    nominal: v[1],
                    lower: v[2],
                    upper: v[3],
                    uncertainty: v[4],
                    method: cell(method).unwrap_or_default().to_owned(),
                    instrument: cell(instrument).unwrap_or_default().to_owned(),
                    ..MeasurementReference::default()
                });
                Ok((geometry, measurement))
            })();
            let (geometry, measurement) = match made {
                Ok(made) => made,
                Err(message) => {
                    say("invalid-annotation", message);
                    continue;
                }
            };
            let transcribed = cell(written).map(|t| TextContent {
                text: t.to_owned(),
                ..TextContent::default()
            });
            if geometry.is_none() && transcribed.is_none() && measurement.is_none() {
                if let Some(name) = cell(class) {
                    let id = label(&mut classes, name);
                    if !data.samples[at].annotations.iter().any(|a| a.class == id) {
                        data.samples[at]
                            .annotations
                            .push(imported(&id, None, TABLE));
                    }
                }
                continue;
            }
            let fallback = if measurement.is_some() {
                "measurement"
            } else if transcribed.is_some() {
                "text"
            } else {
                "object"
            };
            let role = if geometry.is_some() {
                ClassRole::Object
            } else {
                ClassRole::Label
            };
            let id = classes.id(cell(class).unwrap_or(fallback), role);
            if let Some(class) = classes.get(&id) {
                class.text |= transcribed.is_some();
                class.measurement |= measurement.is_some();
            }
            let mut a = imported(&id, geometry, TABLE);
            a.text = transcribed;
            a.measurement = measurement;
            data.samples[at].annotations.push(a);
        }
        let (fields, mut typed) = typed_metadata(&mut metadata);
        data.fields = fields;
        for (i, sample) in data.samples.iter_mut().enumerate() {
            sample.metadata = typed.remove(&i).unwrap_or_default();
        }
        let labels = data.samples.iter().map(|s| {
            s.annotations
                .iter()
                .filter(|a| a.geometry.is_none() && a.text.is_none() && a.measurement.is_none())
                .count()
        });
        classes.schema.single_label = labels.max().unwrap_or(0) == 1;
        data.schema = classes.schema;
        Ok(data)
    }

    fn export(&self, data: &ExportData<'_>, sink: &mut dyn DataSink) -> Result<ExportReport> {
        let per_sample = text(data.parameters, "rows") != Some("annotations");
        let mut report = ExportReport::default();
        let mut names = Names::new();
        let mut head: Vec<String> = ["image", "id", "name", "partition", "group", "tags"]
            .map(String::from)
            .into();
        if per_sample {
            head.push("label".into());
            head.extend(data.fields.iter().map(|f| f.id.clone()));
        } else {
            head.extend(
                [
                    "annotation",
                    "class",
                    "left",
                    "top",
                    "right",
                    "bottom",
                    "text",
                    "quantity",
                    "unit",
                    "value",
                    "nominal",
                    "lower",
                    "upper",
                    "uncertainty",
                    "method",
                    "instrument",
                ]
                .map(String::from),
            );
            report_losses(
                &mut report,
                &[],
                data.schema,
                &Keeps {
                    metadata: false,
                    attributes: false,
                    labels: true,
                },
            );
        }
        let mut out = csv_line(&head);
        for s in data.samples {
            let (name, extension) = names.of(s);
            let image = format!("images/{name}.{extension}");
            if data.images {
                sink.image(s, &image)?;
            }
            let tags: Vec<&str> = s.tags.iter().map(String::as_str).collect();
            let common = [
                image,
                s.id.to_string(),
                s.name.clone(),
                s.partition.clone().unwrap_or_default(),
                s.group.clone().unwrap_or_default(),
                tags.join("|"),
            ];
            report.samples += 1;
            if per_sample {
                let (labels, others): (Vec<_>, Vec<_>) = s.annotations.iter().partition(|a| {
                    data.schema.class(&a.class).map(|c| c.role) == Some(ClassRole::Label)
                        && a.measurement.is_none()
                        && a.text.is_none()
                });
                if let Some(a) = others.first() {
                    report.lose(
                        "annotations-not-kept",
                        a.id.as_str(),
                        "a row per sample has no place for annotations in the image; write a row \
                         per annotation",
                    );
                }
                if labels.len() > 1 {
                    report.lose(
                        "labels-joined",
                        s.id.as_str(),
                        "several labels of a sample are written into one cell, separated by `|`",
                    );
                }
                let label: Vec<&str> = labels.iter().map(|a| a.class.as_str()).collect();
                report.annotations += labels.len() as u64;
                let mut row: Vec<String> = common.into();
                row.push(label.join("|"));
                for f in data.fields {
                    row.push(match s.metadata.get(&f.id) {
                        None => String::new(),
                        Some(FieldValue::Unknown { .. }) => {
                            report.lose(
                                "unknown-values-empty",
                                s.id.as_str(),
                                "a value recorded as unknown is an empty cell, like one that was \
                                 not recorded",
                            );
                            String::new()
                        }
                        Some(v) => v.to_string(),
                    });
                }
                out.push_str(&csv_line(&row));
                continue;
            }
            if !s.metadata.is_empty() {
                report.lose(
                    "metadata-not-kept",
                    s.id.as_str(),
                    "a row per annotation does not repeat the sample's metadata",
                );
            }
            if s.annotations.is_empty() {
                report.lose(
                    "sample-left-out",
                    s.id.as_str(),
                    "a sample without annotations has no row",
                );
            }
            for a in &s.annotations {
                let mut row: Vec<String> = common.clone().into();
                row.extend([a.id.to_string(), a.class.clone()]);
                match &a.geometry {
                    Some(g) => {
                        if !is(g, "std.rectangle") {
                            report.lose(
                                "geometry-converted",
                                a.id.as_str(),
                                format!("{} is written as the box around it", g.ty),
                            );
                        }
                        let b = data.shapes.bounds(g).map_err(invalid)?;
                        row.extend(b.map(|v| v.to_string()));
                    }
                    None => row.extend([const { String::new() }; 4]),
                }
                if !a.attributes.is_empty() {
                    report.lose(
                        "attributes-not-kept",
                        a.id.as_str(),
                        "the table has no columns for attributes",
                    );
                }
                row.push(a.text.as_ref().map(|t| t.text.clone()).unwrap_or_default());
                let m = a.measurement.clone().unwrap_or_default();
                let number = |v: Option<f64>| v.map(|v| v.to_string()).unwrap_or_default();
                row.extend([
                    m.quantity,
                    m.unit,
                    number(m.value),
                    number(m.nominal),
                    number(m.lower),
                    number(m.upper),
                    number(m.uncertainty),
                    m.method,
                    m.instrument,
                ]);
                out.push_str(&csv_line(&row));
                report.annotations += 1;
            }
        }
        sink.write("samples.csv", out.as_bytes())?;
        Ok(report)
    }
}

// ---------------------------------------------------------------------------
// JSON

#[derive(Deserialize)]
struct Record {
    #[serde(alias = "path", alias = "file", alias = "file_name")]
    image: String,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    labels: Vec<String>,
    #[serde(default, alias = "split")]
    partition: Option<String>,
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    metadata: BTreeMap<String, Value>,
    #[serde(default)]
    annotations: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordAnnotation {
    class: String,
    #[serde(default)]
    geometry: Option<Geometry>,
    #[serde(default)]
    attributes: BTreeMap<String, Value>,
    #[serde(default)]
    text: Option<TextContent>,
    #[serde(default)]
    measurement: Option<MeasurementReference>,
    #[serde(default)]
    difficult: bool,
    #[serde(default)]
    score: Option<f64>,
}

impl DatasetFormat for Records {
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
        _: Shapes<'_>,
    ) -> Result<ImportedData> {
        let path = chosen(files, parameters, &[".json", ".jsonl"])?;
        let bytes = files.read(&path)?;
        let values: Vec<Value> = if path.ends_with(".jsonl") {
            bytes
                .split(|b| *b == b'\n')
                .filter(|l| !l.trim_ascii().is_empty())
                .map(|l| parse(l, &path))
                .collect::<Result<_>>()?
        } else {
            match parse::<Value>(&bytes, &path)? {
                Value::Array(all) => all,
                Value::Object(mut o) => match o.remove("samples") {
                    Some(Value::Array(all)) => all,
                    _ => return wrong(format!("`{path}` has no list of `samples`")),
                },
                _ => return wrong(format!("`{path}` is not a list of records")),
            }
        };
        let index = ImageIndex::new(files);
        let folders = folders(&path, parameters);
        let folders: Vec<&str> = folders.iter().map(String::as_str).collect();
        let mut data = ImportedData::default();
        let mut classes = Classes::default();
        let mut most = 0;
        for (i, value) in values.into_iter().enumerate() {
            let place = format!("{path}: record {}", i + 1);
            let record: Record = match serde_json::from_value(value) {
                Ok(r) => r,
                Err(e) => {
                    data.problems.push(ImportProblem::new(
                        "invalid-record",
                        FindingLevel::Error,
                        place,
                        e.to_string(),
                    ));
                    continue;
                }
            };
            let image = match index.find(&record.image, &folders) {
                Ok(image) => image,
                Err(mut problem) => {
                    problem.message = format!("{} ({place})", problem.message);
                    data.problems.push(problem);
                    continue;
                }
            };
            let mut sample = ImportedSample {
                id: record.id,
                name: record.name,
                images: vec![ImportedImage {
                    path: image,
                    ..ImportedImage::default()
                }],
                partition: record.partition,
                group: record.group,
                tags: record.tags,
                ..ImportedSample::default()
            };
            for (name, value) in &record.metadata {
                let Some(value) = scalar(value) else {
                    if !value.is_null() {
                        data.problems.push(ImportProblem::new(
                            "invalid-metadata",
                            FindingLevel::Warning,
                            &place,
                            format!("`{name}` is neither text nor a number nor true or false"),
                        ));
                    }
                    continue;
                };
                let id = id_from(name);
                let kind = kind_of(&value);
                match data.fields.iter_mut().find(|f| f.id == id) {
                    Some(f) if f.kind == kind || value.is_unknown() => {}
                    Some(f) => {
                        let numbers = [FieldKind::Integer, FieldKind::Number];
                        f.kind = if numbers.contains(&f.kind) && numbers.contains(&kind) {
                            FieldKind::Number
                        } else {
                            FieldKind::Text
                        };
                    }
                    None => data.fields.push(MetadataField::new(&id, name, kind)),
                }
                sample.metadata.insert(id, value);
            }
            let labels: Vec<String> = record.label.into_iter().chain(record.labels).collect();
            most = most.max(labels.len());
            for name in labels {
                let id = label(&mut classes, &name);
                sample.annotations.push(imported(&id, None, RECORDS));
            }
            for (n, raw) in record.annotations.into_iter().enumerate() {
                let found: RecordAnnotation = match serde_json::from_value(raw) {
                    Ok(a) => a,
                    Err(e) => {
                        data.problems.push(ImportProblem::new(
                            "invalid-annotation",
                            FindingLevel::Error,
                            format!("{place}, annotation {}", n + 1),
                            e.to_string(),
                        ));
                        continue;
                    }
                };
                let role = if found.geometry.is_some() {
                    ClassRole::Object
                } else {
                    ClassRole::Label
                };
                let id = classes.id(&found.class, role);
                if let Some(class) = classes.get(&id) {
                    class.text |= found.text.is_some();
                    class.measurement |= found.measurement.is_some();
                }
                let mut a = imported(&id, found.geometry, RECORDS);
                for (name, value) in &found.attributes {
                    if let Some(value) = scalar(value) {
                        let key = id_from(name);
                        classes.attribute(&id, MetadataField::new(&key, name, kind_of(&value)));
                        a.attributes.insert(key, value);
                    }
                }
                a.text = found.text;
                a.measurement = found.measurement;
                a.difficult = found.difficult;
                a.score = found.score;
                if a.score.is_some() {
                    a.source = ov_core::data::Source::Model;
                    a.state = ov_core::data::ReviewState::Proposed;
                }
                sample.annotations.push(a);
            }
            data.samples.push(sample);
        }
        classes.schema.single_label = most == 1;
        data.schema = classes.schema;
        Ok(data)
    }

    fn export(&self, data: &ExportData<'_>, sink: &mut dyn DataSink) -> Result<ExportReport> {
        let mut report = ExportReport::default();
        let mut names = Names::new();
        let mut out = String::new();
        for s in data.samples {
            let (name, extension) = names.of(s);
            let image = format!("images/{name}.{extension}");
            if data.images {
                sink.image(s, &image)?;
            }
            if s.images.len() > 1 {
                report.lose(
                    "views-not-kept",
                    s.id.as_str(),
                    "only the first image of a sample is written",
                );
            }
            let mut labels = Vec::new();
            let mut annotations = Vec::new();
            for a in &s.annotations {
                let plain = a.geometry.is_none()
                    && a.text.is_none()
                    && a.measurement.is_none()
                    && a.attributes.is_empty();
                if plain && data.schema.class(&a.class).map(|c| c.role) == Some(ClassRole::Label) {
                    labels.push(&a.class);
                } else {
                    let mut entry = json!({ "class": a.class });
                    let mut put = |key: &str, value: Option<Value>| {
                        if let Some(v) = value {
                            entry[key] = v;
                        }
                    };
                    put("geometry", a.geometry.as_ref().map(|g| json!(g)));
                    put("text", a.text.as_ref().map(|t| json!(t)));
                    put("measurement", a.measurement.as_ref().map(|m| json!(m)));
                    put(
                        "attributes",
                        (!a.attributes.is_empty()).then(|| json!(a.attributes)),
                    );
                    put("difficult", a.difficult.then_some(json!(true)));
                    put("score", a.score.filter(|_| !a.is_truth()).map(|s| json!(s)));
                    annotations.push(entry);
                }
                report.annotations += 1;
            }
            let mut record = json!({
                "image": image,
                "id": s.id,
                "name": s.name,
                "labels": labels,
                "metadata": s.metadata,
                "tags": s.tags,
                "annotations": annotations,
            });
            if let Some(p) = &s.partition {
                record["partition"] = json!(p);
            }
            if let Some(g) = &s.group {
                record["group"] = json!(g);
            }
            out.push_str(&record.to_string());
            out.push('\n');
            report.samples += 1;
        }
        if data.samples.iter().any(|s| !s.annotations.is_empty()) {
            report.lose(
                "history-not-kept",
                "annotations",
                "who made and reviewed an annotation, and the definitions of classes, are only in \
                 an OpenVision package",
            );
        }
        sink.write("samples.jsonl", out.as_bytes())?;
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn csv_keeps_what_is_quoted() {
        let rows = read_csv(
            "\u{feff}a,b\r\n\"x, \"\"y\"\"\",\"two\nlines\"\r\n\r\n1,\n",
            ',',
        )
        .unwrap();
        assert_eq!(
            rows,
            [
                (1, vec!["a".into(), "b".into()]),
                (2, vec!["x, \"y\"".into(), "two\nlines".to_owned()]),
                (5, vec!["1".into(), String::new()]),
            ]
        );
        assert!(read_csv("\"a", ',').is_err());
        let hard = "a \"b\", c\r\n".to_owned();
        let line = csv_line([&hard, &"".to_owned()]);
        assert_eq!(read_csv(&line, ',').unwrap()[0].1, [hard, String::new()]);
    }
}
