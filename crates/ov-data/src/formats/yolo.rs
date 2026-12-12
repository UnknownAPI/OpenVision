//! Text labels of the YOLO family as Ultralytics documents them
//! (<https://docs.ultralytics.com/datasets/>): one line per object, numbers
//! divided by the image's width and height, classes counted from 0.
//!
//! - detection: `class cx cy width height`;
//! - rotated boxes: `class x1 y1 x2 y2 x3 y3 x4 y4`;
//! - segmentation: `class x1 y1 … xn yn`;
//! - keypoints: `class cx cy width height x1 y1 [v1] …`, as `kpt_shape`
//!   says;
//! - classification: one folder per class.
//!
//! The lines do not say which kind they are: eight numbers are a rotated
//! box or an outline of four points. Then the import asks. Darknet's
//! detection files are the same lines as the first kind.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::data::{
    Annotation, ClassRole, DataContribution, DataFiles, DataSink, DatasetFormat, ExportData,
    ExportReport, FieldKind, FieldValue, FindingLevel, FormatInfo, ImportProblem, ImportedData,
    ImportedImage, ImportedSample, MetadataField, Parameters, ReviewState, Shapes, Skeleton,
    SkeletonPoint, Source,
};

use super::{
    Classes, Keeps, Names, choice, imported, invalid, is, landmarks, marks_of, polygon, rectangle,
    report_losses, rotated, short, text, words, wrong,
};
use crate::files::{Result, error};
use crate::import::{is_image, stem};

const ID: &str = "openvision.format.yolo";
const KINDS: &[&str] = &[
    "detection",
    "rotated",
    "segmentation",
    "keypoints",
    "classification",
];

struct Yolo;

pub(super) fn contribution() -> DataContribution {
    DataContribution::format(
        ID,
        "YOLO text labels",
        "Detection, rotated boxes, segmentation, keypoints and classification as Ultralytics \
         YOLO reads them, with `data.yaml`.",
        Yolo,
    )
    .with_parameters(vec![
        choice(
            "task",
            "Task",
            "What the lines are. Found from the lines when left out, where they tell; an export \
             writes detection then.",
            KINDS,
        ),
        words(
            "file",
            "Data file",
            "The YAML file with the class names; `data.yaml` when left out.",
        ),
        words(
            "names",
            "Class names",
            "The classes in order, separated by commas, when there is no data file.",
        ),
    ])
}

/// The few things of a data file: names, partitions, the keypoints' shape.
/// Reads the subset of YAML these files are written in.
#[derive(Default, Debug)]
struct Config {
    names: Vec<String>,
    partitions: Vec<(String, Vec<String>)>,
    keypoints: Option<(usize, usize)>,
}

fn unquote(text: &str) -> String {
    let text = text.trim();
    for q in ['"', '\''] {
        if text.len() >= 2 && text.starts_with(q) && text.ends_with(q) {
            return text[1..text.len() - 1].replace("''", "'");
        }
    }
    text.to_owned()
}

/// Without a comment, which begins with `#` after a space.
fn uncomment(line: &str) -> &str {
    if line.trim_start().starts_with('#') {
        return "";
    }
    line.split(" #").next().unwrap_or(line).trim_end()
}

fn flow(text: &str) -> Option<Vec<String>> {
    let inner = text.trim().strip_prefix('[')?.strip_suffix(']')?;
    Some(
        inner
            .split(',')
            .map(unquote)
            .filter(|s| !s.is_empty())
            .collect(),
    )
}

impl Config {
    fn parse(source: &str) -> Result<Self> {
        let mut config = Self::default();
        let mut keyed: BTreeMap<u32, String> = BTreeMap::new();
        let mut open: Option<String> = None;
        for line in source
            .lines()
            .map(uncomment)
            .filter(|l| !l.trim().is_empty())
        {
            let nested = line.starts_with([' ', '\t']) || line.starts_with('-');
            if nested {
                let item = line.trim();
                match open.as_deref() {
                    Some("names") => {
                        if let Some(name) = item.strip_prefix('-') {
                            keyed.insert(keyed.len() as u32, unquote(name));
                        } else if let Some((i, name)) = item.split_once(':') {
                            let Ok(i) = unquote(i).parse() else {
                                return wrong(format!("`{item}` does not number a class"));
                            };
                            keyed.insert(i, unquote(name));
                        }
                    }
                    Some(key @ ("train" | "val" | "test")) => {
                        if let Some(path) = item.strip_prefix('-') {
                            match config.partitions.iter_mut().find(|(k, _)| k == key) {
                                Some((_, all)) => all.push(unquote(path)),
                                None => config.partitions.push((key.into(), vec![unquote(path)])),
                            }
                        }
                    }
                    Some("kpt_shape") => {
                        if let Some(n) = item.strip_prefix('-').and_then(|n| n.trim().parse().ok())
                        {
                            let (a, b) = config.keypoints.unwrap_or((0, 0));
                            config.keypoints = Some(if a == 0 { (n, 0) } else { (a, n.max(b)) });
                        }
                    }
                    _ => {}
                }
                continue;
            }
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let (key, value) = (key.trim().to_owned(), value.trim());
            open = None;
            match key.as_str() {
                _ if value.is_empty() => open = Some(key),
                "names" => {
                    if let Some(names) = flow(value) {
                        keyed = (0..).zip(names).collect();
                    } else if let Some(inner) =
                        value.strip_prefix('{').and_then(|v| v.strip_suffix('}'))
                    {
                        for pair in inner.split(',') {
                            if let Some((i, name)) = pair.split_once(':') {
                                if let Ok(i) = unquote(i).parse() {
                                    keyed.insert(i, unquote(name));
                                }
                            }
                        }
                    }
                }
                "train" | "val" | "test" => {
                    let paths = flow(value).unwrap_or_else(|| vec![unquote(value)]);
                    config.partitions.push((key, paths));
                }
                "kpt_shape" => {
                    let n: Vec<usize> = flow(value)
                        .unwrap_or_default()
                        .iter()
                        .filter_map(|n| n.parse().ok())
                        .collect();
                    if let [points, dims] = n[..] {
                        config.keypoints = Some((points, dims));
                    }
                }
                _ => {}
            }
        }
        for (i, (at, name)) in keyed.into_iter().enumerate() {
            if i as u32 != at {
                return wrong(format!("class {i} has no name, but class {at} has"));
            }
            config.names.push(name);
        }
        // `path` is a place on the computer that made the file; what is below
        // it is found again wherever the folder is now.
        for (_, paths) in &mut config.partitions {
            for path in paths {
                let p = path.replace('\\', "/");
                let p = p.trim_start_matches("../").trim_start_matches("./");
                *path = p.trim_end_matches('/').to_owned();
            }
        }
        Ok(config)
    }
}

/// The label file of an image: `images` becomes `labels`, or it is beside
/// the image.
fn labels_of(image: &str, has: impl Fn(&str) -> bool) -> Option<String> {
    let base = image.rsplit_once('.').map_or(image, |(b, _)| b);
    let folders = base.match_indices("images/").map(|(i, _)| i);
    let mut places: Vec<String> = folders
        .filter(|i| *i == 0 || base.as_bytes()[i - 1] == b'/')
        .map(|i| format!("{}labels/{}.txt", &base[..i], &base[i + 7..]))
        .collect();
    places.reverse();
    places.push(format!("{base}.txt"));
    places.into_iter().find(|p| has(p))
}

/// What the lines of all label files are, where their lengths tell.
fn guess(lines: &BTreeSet<usize>, keypoints: Option<(usize, usize)>) -> Result<&'static str> {
    if let Some((points, dims)) = keypoints {
        if lines.contains(&(5 + points * dims)) {
            return Ok("keypoints");
        }
    }
    let only = |allowed: &[usize]| lines.iter().all(|n| allowed.contains(n));
    if lines.is_empty() || only(&[5, 6]) {
        Ok("detection")
    } else if only(&[9, 10]) {
        error(
            "ambiguous-format",
            "every line has eight numbers: a rotated box or an outline of four points. Say \
             which with the parameter `task`",
        )
    } else if lines.iter().all(|n| *n >= 7 && n % 2 == 1) {
        Ok("segmentation")
    } else {
        error(
            "ambiguous-format",
            "the lines are of different kinds; say which with the parameter `task`",
        )
    }
}

struct Lines<'a> {
    task: &'a str,
    keypoints: Option<(usize, usize)>,
}

impl Lines<'_> {
    fn annotation(
        &self,
        n: &[f64],
        class: &str,
        (w, h): (f64, f64),
        classes: &mut Classes,
    ) -> Result<Annotation> {
        let points = |n: &[f64]| -> Vec<[f64; 2]> {
            n.chunks_exact(2).map(|p| [p[0] * w, p[1] * h]).collect()
        };
        let surround = |n: &[f64]| {
            let (cx, cy, bw, bh) = (n[0] * w, n[1] * h, n[2] * w, n[3] * h);
            [cx - bw / 2.0, cy - bh / 2.0, bw, bh]
        };
        let count = |expected: &str| invalid(format!("{} numbers are not {expected}", n.len()));
        let (geometry, score, extra) = match self.task {
            "detection" => {
                if n.len() != 4 && n.len() != 5 {
                    return Err(count("a box"));
                }
                let [x, y, bw, bh] = surround(n);
                (rectangle(x, y, x + bw, y + bh), n.get(4), None)
            }
            "rotated" => {
                if n.len() != 8 && n.len() != 9 {
                    return Err(count("four corners"));
                }
                let p = points(&n[..8]);
                let corners = [p[0], p[1], p[2], p[3]];
                let mut back = corners;
                back.reverse();
                let g = rotated(&corners)
                    .or_else(|| rotated(&back))
                    .unwrap_or_else(|| polygon(&corners));
                (g, n.get(8), None)
            }
            "segmentation" => {
                if n.len() < 6 || n.len() % 2 != 0 {
                    return Err(count("an outline of at least three points"));
                }
                (polygon(&points(n)), None, None)
            }
            _ => {
                let Some((many, dims)) = self.keypoints.filter(|(_, d)| *d == 2 || *d == 3) else {
                    return error(
                        "ambiguous-format",
                        "keypoints need `kpt_shape` in the data file",
                    );
                };
                if n.len() != 4 + many * dims {
                    return Err(count(&format!("a box and {many} keypoints")));
                }
                let marks: Vec<_> = n[4..]
                    .chunks_exact(dims)
                    .enumerate()
                    .map(|(i, p)| {
                        let seen = match p.get(2).map(|v| *v as i64) {
                            Some(0) => "missing",
                            Some(1) => "occluded",
                            _ => "visible",
                        };
                        (format!("p{}", i + 1), [p[0] * w, p[1] * h], seen)
                    })
                    .collect();
                if let Some(class) = classes.get(class) {
                    class.skeleton.get_or_insert_with(|| Skeleton {
                        points: marks
                            .iter()
                            .map(|(name, ..)| SkeletonPoint {
                                id: name.clone(),
                                name: name.clone(),
                                required: false,
                            })
                            .collect(),
                        edges: Vec::new(),
                    });
                }
                (landmarks(&marks), None, Some(surround(n)))
            }
        };
        let mut a = imported(class, Some(geometry), ID);
        if let Some(b) = extra {
            for ((id, name), v) in [
                ("box_x", "Box left"),
                ("box_y", "Box top"),
                ("box_width", "Box width"),
                ("box_height", "Box height"),
            ]
            .into_iter()
            .zip(b)
            {
                classes.attribute(class, MetadataField::new(id, name, FieldKind::Number));
                a.attributes.insert(id.into(), v.into());
            }
        }
        if let Some(score) = score {
            a.score = Some(*score);
            a.source = Source::Model;
            a.state = ReviewState::Proposed;
        }
        Ok(a)
    }
}

impl Yolo {
    /// Folders named after classes: `train/scratch/7.png`.
    fn folders(files: &dyn DataFiles) -> Result<ImportedData> {
        let mut data = ImportedData::default();
        let mut classes = Classes::default();
        for path in files.list().iter().filter(|f| is_image(f)) {
            let parts: Vec<&str> = path.split('/').collect();
            let [before @ .., class, _] = parts.as_slice() else {
                data.problems.push(ImportProblem::new(
                    "missing-annotation",
                    FindingLevel::Warning,
                    path,
                    "it is in no folder named after a class",
                ));
                continue;
            };
            let id = classes.id(class, ClassRole::Label);
            data.samples.push(ImportedSample {
                images: vec![ImportedImage {
                    path: path.clone(),
                    ..ImportedImage::default()
                }],
                partition: before
                    .last()
                    .filter(|p| ["train", "val", "valid", "test"].contains(p))
                    .map(|p| (*p).to_owned()),
                annotations: vec![imported(&id, None, ID)],
                ..ImportedSample::default()
            });
        }
        classes.schema.single_label = true;
        data.schema = classes.schema;
        Ok(data)
    }
}

impl DatasetFormat for Yolo {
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
        let task = text(parameters, "task");
        if task == Some("classification") {
            return Self::folders(files);
        }
        let has = |p: &str| files.list().binary_search_by(|f| f.as_str().cmp(p)).is_ok();
        let place = text(parameters, "file").map(str::to_owned).or_else(|| {
            ["data.yaml", "dataset.yaml"]
                .iter()
                .find(|f| has(f))
                .map(|f| (*f).to_owned())
        });
        let mut config = match &place {
            Some(path) => Config::parse(&String::from_utf8_lossy(&files.read(path)?))?,
            None => Config::default(),
        };
        if let Some(names) = text(parameters, "names") {
            config.names = names.split(',').map(|n| n.trim().to_owned()).collect();
        }
        // Lists of images instead of folders.
        let mut listed: BTreeMap<String, String> = BTreeMap::new();
        for (partition, paths) in &config.partitions {
            for path in paths.iter().filter(|p| p.ends_with(".txt")) {
                let Some(path) = files
                    .list()
                    .iter()
                    .find(|f| *f == path || f.ends_with(&format!("/{path}")))
                else {
                    continue;
                };
                for line in String::from_utf8_lossy(&files.read(path)?).lines() {
                    let line = line.trim().trim_start_matches("./").replace('\\', "/");
                    listed.insert(line, partition.clone());
                }
            }
        }
        let partition = |image: &str| {
            listed.get(image).cloned().or_else(|| {
                config
                    .partitions
                    .iter()
                    .find(|(_, paths)| {
                        paths.iter().any(|p| {
                            !p.is_empty() && format!("/{image}").contains(&format!("/{p}/"))
                        })
                    })
                    .map(|(name, _)| name.clone())
            })
        };
        let mut data = ImportedData::default();
        // An image, its label file and the numbers of its lines.
        type Rows = (String, Vec<Vec<f64>>);
        let mut found: Vec<(String, Option<Rows>)> = Vec::new();
        let mut lengths = BTreeSet::new();
        let mut used = BTreeSet::new();
        for image in files.list().iter().filter(|f| is_image(f)) {
            let Some(path) = labels_of(image, has) else {
                found.push((image.clone(), None));
                continue;
            };
            let mut lines = Vec::new();
            for (i, line) in String::from_utf8_lossy(&files.read(&path)?)
                .lines()
                .enumerate()
                .filter(|(_, l)| !l.trim().is_empty())
            {
                let numbers: std::result::Result<Vec<f64>, _> =
                    line.split_whitespace().map(str::parse).collect();
                match numbers {
                    Ok(n) if n.len() >= 5 && n.iter().all(|v| v.is_finite()) => {
                        lengths.insert(n.len());
                        lines.push(n);
                    }
                    _ => data.problems.push(ImportProblem::new(
                        "invalid-annotation",
                        FindingLevel::Error,
                        format!("{path}:{}", i + 1),
                        format!("`{line}` is not a class and its numbers"),
                    )),
                }
            }
            used.insert(path.clone());
            found.push((image.clone(), Some((path, lines))));
        }
        for path in files
            .list()
            .iter()
            .filter(|f| f.ends_with(".txt") && (f.starts_with("labels/") || f.contains("/labels/")))
        {
            if !used.contains(path) {
                data.problems.push(ImportProblem::new(
                    "missing-image",
                    FindingLevel::Error,
                    path,
                    format!("there is no image `{}`", stem(path)),
                ));
            }
        }
        let lines = Lines {
            task: match task {
                Some(task) => task,
                None => guess(&lengths, config.keypoints)?,
            },
            keypoints: config.keypoints,
        };
        let mut classes = Classes::default();
        let ids: Vec<String> = config
            .names
            .iter()
            .map(|n| classes.id(n, ClassRole::Object))
            .collect();
        for (image, labels) in found {
            let mut sample = ImportedSample {
                partition: partition(&image),
                ..ImportedSample::default()
            };
            if let Some((path, rows)) = labels {
                let size = match files.image_size(&image) {
                    Ok((w, h)) => (f64::from(w), f64::from(h)),
                    // The import says what is wrong with the image.
                    Err(_) => (1.0, 1.0),
                };
                for (i, row) in rows.iter().enumerate() {
                    let at = row[0];
                    let known =
                        (at.fract() == 0.0 && (0.0..1e6).contains(&at)).then_some(at as usize);
                    let result = match (known, known.and_then(|at| ids.get(at))) {
                        (Some(_), Some(id)) => lines.annotation(&row[1..], id, size, &mut classes),
                        (Some(at), None) if config.names.is_empty() => {
                            let id = classes.id(&format!("class {at}"), ClassRole::Object);
                            lines.annotation(&row[1..], &id, size, &mut classes)
                        }
                        _ => Err(ov_core::data::DataError::new(
                            "unknown-class",
                            format!("there is no class {at}"),
                        )),
                    };
                    match result {
                        Ok(a) => sample.annotations.push(a),
                        Err(e) => data.problems.push(ImportProblem::new(
                            &e.code,
                            FindingLevel::Error,
                            format!("{path}: object {}", i + 1),
                            e.message,
                        )),
                    }
                }
            } else {
                data.problems.push(ImportProblem::new(
                    "missing-annotation",
                    FindingLevel::Info,
                    &image,
                    "there is no label file: it may show nothing or not be annotated",
                ));
            }
            sample.images.push(ImportedImage {
                path: image,
                ..ImportedImage::default()
            });
            data.samples.push(sample);
        }
        data.schema = classes.schema;
        data.problems
            .extend(crate::import::unsupported_images(files));
        Ok(data)
    }

    fn export(&self, data: &ExportData<'_>, sink: &mut dyn DataSink) -> Result<ExportReport> {
        let task = text(data.parameters, "task").unwrap_or("detection");
        let mut report = ExportReport::default();
        report_losses(
            &mut report,
            data.samples,
            data.schema,
            &Keeps {
                metadata: false,
                attributes: false,
                labels: task == "classification",
            },
        );
        let partition = |p: Option<&str>| {
            match p {
                Some("validation") => "val",
                Some(p) => p,
                None => "train",
            }
            .to_owned()
        };
        let unassigned = data.samples.iter().find(|s| s.partition.is_none());
        if let Some(s) = unassigned {
            report.lose(
                "partition-assumed",
                s.id.as_str(),
                "samples without a partition are written as `train`, since the format has no \
                 other place for them",
            );
        }
        let mut names = Names::new();
        if task == "classification" {
            for s in data.samples {
                let labels: Vec<_> = s
                    .annotations
                    .iter()
                    .filter(|a| {
                        data.schema.class(&a.class).map(|c| c.role) == Some(ClassRole::Label)
                    })
                    .collect();
                let [label] = labels[..] else {
                    report.lose(
                        "sample-left-out",
                        s.id.as_str(),
                        format!(
                            "classification needs exactly one label per sample, this one has {}",
                            labels.len()
                        ),
                    );
                    continue;
                };
                let (name, extension) = names.of(s);
                if data.images {
                    let split = partition(s.partition.as_deref());
                    sink.image(s, &format!("{split}/{}/{name}.{extension}", label.class))?;
                }
                report.samples += 1;
                report.annotations += 1;
            }
            return Ok(report);
        }
        let classes = super::placed_classes(data.schema);
        let skeletons: BTreeSet<Vec<&str>> = classes
            .iter()
            .filter_map(|c| c.skeleton.as_ref())
            .map(|s| s.points.iter().map(|p| p.id.as_str()).collect())
            .collect();
        let order: Vec<&str> = skeletons.first().cloned().unwrap_or_default();
        if task == "keypoints" && (skeletons.len() != 1 || order.is_empty()) {
            return error(
                "not-representable",
                format!(
                    "the format has one list of keypoints for all classes; the dataset has {}",
                    skeletons.len()
                ),
            );
        }
        let mut splits = BTreeSet::new();
        for s in data.samples {
            let Some(image) = s.images.first() else {
                continue;
            };
            let (w, h) = (f64::from(image.width), f64::from(image.height));
            let (name, extension) = names.of(s);
            let split = partition(s.partition.as_deref());
            let mut out = String::new();
            for a in &s.annotations {
                let Some(class) = classes.iter().position(|c| c.id == a.class) else {
                    if data.schema.class(&a.class).map(|c| c.role) == Some(ClassRole::Ignore) {
                        report.lose(
                            "ignored-areas-not-kept",
                            a.id.as_str(),
                            "the format has no areas to leave out",
                        );
                    }
                    continue;
                };
                let Some(g) = &a.geometry else { continue };
                let [x0, y0, x1, y1] = data.shapes.bounds(g).map_err(invalid)?;
                let boxed = |b: [f64; 4]| {
                    vec![
                        (b[0] + b[2]) / 2.0 / w,
                        (b[1] + b[3]) / 2.0 / h,
                        (b[2] - b[0]) / w,
                        (b[3] - b[1]) / h,
                    ]
                };
                let mut converted = false;
                let numbers = match task {
                    "detection" => {
                        converted = !is(g, "std.rectangle");
                        boxed([x0, y0, x1, y1])
                    }
                    "keypoints" => {
                        if !is(g, "std.landmarks") {
                            report.lose(
                                "geometry-not-kept",
                                a.id.as_str(),
                                format!("{} is no set of keypoints and was left out", g.ty),
                            );
                            continue;
                        }
                        let at = |id: &str| a.attributes.get(id).and_then(FieldValue::as_f64);
                        let mut n =
                            match (at("box_x"), at("box_y"), at("box_width"), at("box_height")) {
                                (Some(x), Some(y), Some(bw), Some(bh)) => {
                                    boxed([x, y, x + bw, y + bh])
                                }
                                _ => {
                                    report.lose(
                                        "box-made-up",
                                        a.id.as_str(),
                                        "the box around keypoints is the smallest one; the format \
                                     needs one and the annotation has none",
                                    );
                                    boxed([x0, y0, x1, y1])
                                }
                            };
                        let marks = marks_of(g);
                        for id in &order {
                            match marks.iter().find(|m| m.0 == *id) {
                                Some((_, p, v)) if *v != "missing" => n.extend([
                                    p[0] / w,
                                    p[1] / h,
                                    if *v == "occluded" { 1.0 } else { 2.0 },
                                ]),
                                _ => n.extend([0.0; 3]),
                            }
                        }
                        n
                    }
                    "rotated" => {
                        let outline = data.shapes.outlines(g).map_err(invalid)?;
                        let corners = match outline.first() {
                            Some(o)
                                if o.len() == 4
                                    && (is(g, "std.rotated_rectangle")
                                        || is(g, "std.rectangle")) =>
                            {
                                o.clone()
                            }
                            _ => {
                                converted = true;
                                vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
                            }
                        };
                        corners.iter().flat_map(|p| [p[0] / w, p[1] / h]).collect()
                    }
                    _ => {
                        let mut outlines = data.shapes.outlines(g).map_err(invalid)?;
                        if outlines.is_empty() {
                            report.lose(
                                "geometry-not-kept",
                                a.id.as_str(),
                                format!("{} covers no area and was left out", g.ty),
                            );
                            continue;
                        }
                        if outlines.len() > 1 {
                            // One outline per object: holes and parts would
                            // need an invented connection.
                            report.lose(
                                "parts-not-kept",
                                a.id.as_str(),
                                "only the largest outline of an object with holes or several \
                                 parts is written",
                            );
                            outlines.sort_by(|a, b| area(b).total_cmp(&area(a)));
                        }
                        converted = !is(g, "std.polygon");
                        outlines[0]
                            .iter()
                            .flat_map(|p| [p[0] / w, p[1] / h])
                            .collect()
                    }
                };
                if converted {
                    report.lose(
                        "geometry-converted",
                        a.id.as_str(),
                        format!("{} is written as what {task} has", g.ty),
                    );
                }
                out.push_str(&class.to_string());
                for v in numbers {
                    out.push(' ');
                    out.push_str(&short(v, 10));
                }
                out.push('\n');
                report.annotations += 1;
            }
            if data.images {
                sink.image(s, &format!("images/{split}/{name}.{extension}"))?;
            }
            sink.write(&format!("labels/{split}/{name}.txt"), out.as_bytes())?;
            splits.insert(split);
            report.samples += 1;
        }
        let mut yaml = String::from("# Written by OpenVision; see openvision-export.json\n");
        for split in &splits {
            yaml.push_str(&format!("{split}: images/{split}\n"));
        }
        if task == "keypoints" {
            yaml.push_str(&format!("kpt_shape: [{}, 3]\n", order.len()));
        }
        yaml.push_str("names:\n");
        for (i, class) in classes.iter().enumerate() {
            yaml.push_str(&format!("  {i}: '{}'\n", class.name.replace('\'', "''")));
        }
        sink.write("data.yaml", yaml.as_bytes())?;
        Ok(report)
    }
}

/// Of a closed outline (shoelace).
fn area(outline: &[[f64; 2]]) -> f64 {
    let next = outline.iter().cycle().skip(1);
    let twice: f64 = outline
        .iter()
        .zip(next)
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum();
    (twice / 2.0).abs()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn data_files_are_read_in_their_usual_forms() {
        let a = Config::parse(
            "path: ../datasets/x # root\ntrain: images/train\nval: [a, b]\nnc: 2\nnames: ['good part', bad]\nkpt_shape: [17, 3]\n",
        )
        .unwrap();
        assert_eq!(a.names, ["good part", "bad"]);
        assert_eq!(a.keypoints, Some((17, 3)));
        let b =
            Config::parse("names:\n  0: \"a\"\n  1: b # second\ntrain:\n  - x\n  - y\n").unwrap();
        assert_eq!(b.names, ["a", "b"]);
        assert_eq!(
            b.partitions,
            [("train".into(), vec!["x".into(), "y".into()])]
        );
        let c = Config::parse("names:\n- a\n- b\n").unwrap();
        assert_eq!(c.names, ["a", "b"]);
        assert!(Config::parse("names:\n  0: a\n  2: b\n").is_err());
    }

    #[test]
    fn eight_numbers_are_not_guessed() {
        assert_eq!(guess(&[5].into(), None).unwrap(), "detection");
        assert_eq!(guess(&[9, 15].into(), None).unwrap(), "segmentation");
        assert_eq!(
            guess(&[9].into(), None).unwrap_err().code,
            "ambiguous-format"
        );
        assert_eq!(guess(&[11].into(), Some((2, 3))).unwrap(), "keypoints");
    }
}
