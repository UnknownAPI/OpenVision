//! Pascal VOC: one XML file per image
//! (<http://host.robots.ox.ac.uk/pascal/VOC/voc2012/devkit_doc.pdf>).
//!
//! Boxes name the first and the last pixel they cover, counted from 1:
//! `xmin` 1 is the left edge of the image, `xmax` equal to the width its
//! right edge. Some annotation tools write positions counted from 0
//! instead; the parameter `positions` says so. `difficult` is kept as the
//! annotation's own flag, `truncated`, `occluded` and `pose` as attributes.
//! Segmentation is read from `SegmentationClass` and `SegmentationObject`
//! (palette images of class and object numbers, 255 for pixels to leave
//! out).

use std::collections::{BTreeMap, BTreeSet};

use ov_core::data::{
    ClassRole, DataContribution, DataFiles, DataSink, DatasetFormat, ExportData, ExportReport,
    FieldKind, FieldValue, FindingLevel, FormatInfo, ImportProblem, ImportedData, ImportedImage,
    ImportedSample, MetadataField, Parameters, Shapes,
};

use super::raster::LabelImage;
use super::{
    Classes, ImageIndex, Keeps, Names, choice, flag, imported, invalid, is, mask_geometry,
    rectangle, report_losses, short, switch, text, words, wrong,
};
use crate::files::Result;
use crate::import::stem;

const ID: &str = "openvision.format.voc";
/// The classes of the challenge in the order of its segmentation values.
const CLASSES: &[&str] = &[
    "aeroplane",
    "bicycle",
    "bird",
    "boat",
    "bottle",
    "bus",
    "car",
    "cat",
    "chair",
    "cow",
    "diningtable",
    "dog",
    "horse",
    "motorbike",
    "person",
    "pottedplant",
    "sheep",
    "sofa",
    "train",
    "tvmonitor",
];

struct Voc;

pub(super) fn contribution() -> DataContribution {
    DataContribution::format(
        ID,
        "Pascal VOC",
        "Boxes as XML files, partitions as image lists, segmentation as palette images.",
        Voc,
    )
    .with_parameters(vec![
        choice(
            "positions",
            "Positions",
            "`pixels`: first and last pixel counted from 1, as VOC defines it. `edges`: distances \
             from the image's corner, as some tools write them.",
            &["pixels", "edges"],
        ),
        switch(
            "segmentation",
            "Segmentation",
            "Read or write the segmentation images too (read when they are there).",
        ),
        words(
            "segmentation_classes",
            "Segmentation classes",
            "The class names of the values 1, 2 … separated by commas; those of the challenge \
             when left out.",
        ),
    ])
}

// ---------------------------------------------------------------------------
// The XML these files are written in: elements and text. Attributes,
// comments and declarations are skipped; nothing is fetched or expanded.

#[derive(Debug, Default)]
struct Element {
    name: String,
    text: String,
    children: Vec<Element>,
}

const MAX_DEPTH: usize = 32;

fn unescape(text: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let end = rest[at..].find(';')? + at;
        let entity = &rest[at + 1..end];
        out.push(match entity {
            "lt" => '<',
            "gt" => '>',
            "amp" => '&',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let code = entity.strip_prefix('#')?;
                let code = match code.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                    None => code.parse().ok()?,
                };
                char::from_u32(code)?
            }
        });
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

pub(super) fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn parse_xml(source: &str) -> Option<Element> {
    let mut stack = vec![Element::default()];
    let mut rest = source.trim_start_matches('\u{feff}');
    while !rest.is_empty() {
        let Some(at) = rest.find('<') else {
            stack.last_mut()?.text.push_str(&unescape(rest)?);
            break;
        };
        stack.last_mut()?.text.push_str(&unescape(&rest[..at])?);
        rest = &rest[at..];
        if let Some(after) = rest.strip_prefix("<!--") {
            rest = &after[after.find("-->")? + 3..];
        } else if let Some(after) = rest.strip_prefix("<![CDATA[") {
            let end = after.find("]]>")?;
            stack.last_mut()?.text.push_str(&after[..end]);
            rest = &after[end + 3..];
        } else if rest.starts_with("<?") || rest.starts_with("<!") {
            // A document type could define entities; those stay unknown.
            rest = &rest[rest.find('>')? + 1..];
        } else if let Some(after) = rest.strip_prefix("</") {
            let end = after.find('>')?;
            let done = stack.pop()?;
            if done.name != after[..end].trim() {
                return None;
            }
            stack.last_mut()?.children.push(done);
            rest = &after[end + 1..];
        } else {
            let end = rest.find('>')?;
            let tag = &rest[1..end];
            let closed = tag.ends_with('/');
            let name = tag.trim_end_matches('/').split_whitespace().next()?;
            let element = Element {
                name: name.to_owned(),
                ..Element::default()
            };
            if closed {
                stack.last_mut()?.children.push(element);
            } else if stack.len() > MAX_DEPTH {
                return None;
            } else {
                stack.push(element);
            }
            rest = &rest[end + 1..];
        }
    }
    let root = (stack.len() == 1).then(|| stack.pop()).flatten()?;
    root.children.into_iter().next()
}

impl Element {
    fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|c| c.name == name)
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.child(name)
            .map(|c| c.text.trim())
            .filter(|t| !t.is_empty())
    }

    fn number(&self, name: &str) -> Option<f64> {
        self.get(name)?.parse().ok().filter(|v: &f64| v.is_finite())
    }
}

// ---------------------------------------------------------------------------

fn truth(v: &str) -> bool {
    matches!(v, "1" | "true" | "True" | "Yes" | "yes")
}

impl Voc {
    fn objects(
        root: &Element,
        sample: &mut ImportedSample,
        classes: &mut Classes,
        edge: f64,
        say: &mut dyn FnMut(&str, usize, String),
    ) {
        for (i, object) in root
            .children
            .iter()
            .filter(|c| c.name == "object")
            .enumerate()
        {
            let Some(name) = object.get("name") else {
                say("missing-class", i, "the object has no name".into());
                continue;
            };
            let corners = object.child("bndbox").and_then(|b| {
                Some([
                    b.number("xmin")?,
                    b.number("ymin")?,
                    b.number("xmax")?,
                    b.number("ymax")?,
                ])
            });
            let Some([x0, y0, x1, y1]) = corners else {
                say("missing-geometry", i, "the object has no box".into());
                continue;
            };
            let (x0, y0) = (x0 - edge, y0 - edge);
            if x1 < x0 || y1 < y0 {
                say(
                    "invalid-annotation",
                    i,
                    format!("the box ends before it begins: {x0}, {y0}, {x1}, {y1}"),
                );
                continue;
            }
            let class = classes.id(name, ClassRole::Object);
            let mut a = imported(&class, Some(rectangle(x0, y0, x1, y1)), ID);
            a.difficult = object.get("difficult").is_some_and(truth);
            for (id, title) in [("truncated", "Truncated"), ("occluded", "Occluded")] {
                if let Some(v) = object.get(id) {
                    classes.attribute(&class, MetadataField::new(id, title, FieldKind::Boolean));
                    a.attributes.insert(id.into(), truth(v).into());
                }
            }
            if let Some(pose) = object.get("pose").filter(|p| *p != "Unspecified") {
                classes.attribute(&class, MetadataField::new("pose", "Pose", FieldKind::Text));
                a.attributes.insert("pose".into(), pose.into());
            }
            sample.annotations.push(a);
        }
    }

    /// Adds the areas of the segmentation images to a sample.
    fn areas(
        files: &dyn DataFiles,
        (class_map, object_map): (&str, Option<&str>),
        names: &[String],
        sample: &mut ImportedSample,
        classes: &mut Classes,
        shapes: Shapes<'_>,
    ) -> Result<()> {
        let read = |p: &str| LabelImage::read(&files.read(p)?, p);
        let map = read(class_map)?;
        let values = map.masks()?;
        let mut add = |value: u16, area: &ov_core::Mask, instance: bool| -> Result<()> {
            let class = match value {
                0 => return Ok(()),
                255 => classes.id("void", ClassRole::Ignore),
                v => {
                    let name = names
                        .get(usize::from(v) - 1)
                        .cloned()
                        .unwrap_or_else(|| format!("value {v}"));
                    let role = if instance {
                        ClassRole::Object
                    } else {
                        ClassRole::Region
                    };
                    classes.id(&name, role)
                }
            };
            sample
                .annotations
                .push(imported(&class, Some(mask_geometry(shapes, area)?), ID));
            Ok(())
        };
        let Some(objects) = object_map else {
            for (value, area) in &values {
                add(*value, area, false)?;
            }
            return Ok(());
        };
        for (number, area) in &read(objects)?.masks()? {
            if *number == 0 || *number == 255 {
                continue;
            }
            // The class most of the object's pixels have.
            let mut best = (0, 0);
            for (value, mask) in values.iter().filter(|(v, _)| **v != 0 && **v != 255) {
                let shared = mask
                    .intersection_area(area)
                    .map_err(|e| invalid(e.to_string()))?;
                if shared > best.1 {
                    best = (*value, shared);
                }
            }
            add(best.0, area, true)?;
        }
        if let Some(void) = values.get(&255) {
            add(255, void, false)?;
        }
        Ok(())
    }
}

impl DatasetFormat for Voc {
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
        let edge = if text(parameters, "positions") == Some("edges") {
            0.0
        } else {
            1.0
        };
        let names: Vec<String> = match text(parameters, "segmentation_classes") {
            Some(t) => t.split(',').map(|n| n.trim().to_owned()).collect(),
            None => CLASSES.iter().map(|n| (*n).to_owned()).collect(),
        };
        let index = ImageIndex::new(files);
        let mut data = ImportedData::default();
        let mut classes = Classes::default();
        // ImageSets/Main/train.txt lists names; trainval repeats others.
        let mut partitions: BTreeMap<String, String> = BTreeMap::new();
        for path in files.list() {
            let Some((folder, _)) = path.rsplit_once('/') else {
                continue;
            };
            let name = stem(path);
            if folder.contains("ImageSets")
                && path.ends_with(".txt")
                && [
                    "train",
                    "val",
                    "test",
                    "reference",
                    "development",
                    "calibration",
                ]
                .contains(&name)
            {
                for line in String::from_utf8_lossy(&files.read(path)?).lines() {
                    if let Some(id) = line.split_whitespace().next() {
                        partitions.entry(id.into()).or_insert_with(|| name.into());
                    }
                }
            }
        }
        let mut seen = BTreeSet::new();
        for path in files.list().iter().filter(|f| f.ends_with(".xml")) {
            let bytes = files.read(path)?;
            let root = parse_xml(&String::from_utf8_lossy(&bytes));
            let Some(root) = root.filter(|r| r.name == "annotation") else {
                data.problems.push(ImportProblem::new(
                    "invalid-file",
                    FindingLevel::Error,
                    path,
                    "it is not a VOC annotation",
                ));
                continue;
            };
            let name = stem(path).to_owned();
            let mut folders = vec!["JPEGImages".to_owned(), "images".into()];
            if let Some((up, _)) = path
                .rsplit_once('/')
                .map(|(d, _)| d)
                .and_then(|d| d.rsplit_once('/'))
            {
                folders.insert(0, format!("{up}/JPEGImages"));
                folders.insert(1, format!("{up}/images"));
            }
            let folders: Vec<&str> = folders.iter().map(String::as_str).collect();
            // `filename` is sometimes wrong after images were renamed.
            let found = match root.get("filename") {
                Some(file) => index
                    .find(file, &folders)
                    .or_else(|e| index.find(&name, &folders).map_err(|_| e)),
                None => index.find(&name, &folders),
            };
            let image = match found {
                Ok(image) => image,
                Err(mut problem) => {
                    problem.message = format!("{} ({path})", problem.message);
                    data.problems.push(problem);
                    continue;
                }
            };
            let size = root.child("size").and_then(|s| {
                let side = |n| s.number(n).filter(|v| *v > 0.0).map(|v| v as u32);
                Some((side("width")?, side("height")?))
            });
            let mut sample = ImportedSample {
                name: name.clone(),
                partition: partitions.get(&name).cloned(),
                ..ImportedSample::default()
            };
            seen.insert(image.clone());
            sample.images.push(ImportedImage {
                path: image,
                size,
                ..ImportedImage::default()
            });
            Self::objects(&root, &mut sample, &mut classes, edge, &mut |code, i, m| {
                data.problems.push(ImportProblem::new(
                    code,
                    FindingLevel::Error,
                    format!("{path}: object {}", i + 1),
                    m,
                ));
            });
            data.samples.push(sample);
        }
        if flag(parameters, "segmentation", true) {
            let by_name: BTreeMap<String, usize> = data
                .samples
                .iter()
                .enumerate()
                .map(|(i, s)| (s.name.clone(), i))
                .collect();
            for path in files.list().iter().filter(|f| {
                f.starts_with("SegmentationClass/") || f.contains("/SegmentationClass/")
            }) {
                seen.insert(path.clone());
                let objects = path.replacen("SegmentationClass", "SegmentationObject", 1);
                let objects = index.has(&objects).then_some(objects);
                let name = stem(path);
                let at = match by_name.get(name) {
                    Some(i) => *i,
                    None => match index.find(&format!("{name}.jpg"), &["JPEGImages"]) {
                        Ok(image) => {
                            data.samples.push(ImportedSample {
                                name: name.into(),
                                partition: partitions.get(name).cloned(),
                                images: vec![ImportedImage {
                                    path: image,
                                    ..ImportedImage::default()
                                }],
                                ..ImportedSample::default()
                            });
                            data.samples.len() - 1
                        }
                        Err(problem) => {
                            data.problems.push(problem);
                            continue;
                        }
                    },
                };
                if let Err(e) = Self::areas(
                    files,
                    (path, objects.as_deref()),
                    &names,
                    &mut data.samples[at],
                    &mut classes,
                    shapes,
                ) {
                    data.problems.push(ImportProblem::new(
                        &e.code,
                        FindingLevel::Error,
                        path,
                        e.message,
                    ));
                }
            }
        }
        if data.samples.is_empty() && data.problems.is_empty() {
            return wrong("there are no VOC annotations (XML files) here");
        }
        data.schema = classes.schema;
        data.problems
            .extend(crate::import::unsupported_images(files));
        Ok(data)
    }

    fn export(&self, data: &ExportData<'_>, sink: &mut dyn DataSink) -> Result<ExportReport> {
        let pixels = text(data.parameters, "positions") != Some("edges");
        let segment = flag(data.parameters, "segmentation", false);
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
        if segment && classes.len() > 254 {
            return crate::files::error(
                "not-representable",
                "VOC's segmentation images have room for 254 classes",
            );
        }
        let mut sets: BTreeMap<String, String> = BTreeMap::new();
        let mut names = Names::new();
        for s in data.samples {
            let Some(image) = s.images.first() else {
                continue;
            };
            let (name, extension) = names.of(s);
            let split = match s.partition.as_deref() {
                Some("validation") => "val",
                Some(p) => p,
                None => "all",
            };
            let set = sets.entry(split.to_owned()).or_default();
            set.push_str(&name);
            set.push('\n');
            let mut xml = format!(
                "<annotation>\n  <folder>JPEGImages</folder>\n  \
                 <filename>{name}.{extension}</filename>\n  <size>\n    <width>{}</width>\n    \
                 <height>{}</height>\n    <depth>{}</depth>\n  </size>\n  \
                 <segmented>{}</segmented>\n",
                image.width,
                image.height,
                if image.format.starts_with("gray") {
                    1
                } else {
                    3
                },
                i32::from(segment),
            );
            let mut class_map = LabelImage::empty(image.width, image.height);
            let mut object_map = LabelImage::empty(image.width, image.height);
            let mut objects = 0u16;
            let mut areas = Vec::new();
            for a in &s.annotations {
                let class = data.schema.class(&a.class);
                let role = class.map(|c| c.role);
                if a.geometry.is_none() || role == Some(ClassRole::Label) {
                    continue;
                }
                let (Some(g), Some(class)) = (&a.geometry, class) else {
                    continue;
                };
                if segment {
                    let mask = data
                        .shapes
                        .mask(g, image.width, image.height)
                        .map_err(invalid)?;
                    areas.push((a, mask));
                }
                if role == Some(ClassRole::Ignore) {
                    if !segment {
                        report.lose(
                            "ignored-areas-not-kept",
                            a.id.as_str(),
                            "boxes cannot say what to leave out; write the segmentation too",
                        );
                    }
                    continue;
                }
                let [x0, y0, x1, y1] = data.shapes.bounds(g).map_err(invalid)?;
                if !is(g, "std.rectangle") && !segment {
                    report.lose(
                        "geometry-converted",
                        a.id.as_str(),
                        format!("{} is written as the box around it", g.ty),
                    );
                }
                let corners = if pixels {
                    let c = [x0 + 1.0, y0 + 1.0, x1, y1];
                    if c.iter().any(|v| (v - v.round()).abs() > 1e-6) {
                        report.lose(
                            "positions-rounded",
                            a.id.as_str(),
                            "boxes are written as whole pixels",
                        );
                    }
                    [x0.floor() + 1.0, y0.floor() + 1.0, x1.ceil(), y1.ceil()]
                } else {
                    [x0, y0, x1, y1]
                };
                let bit = |id: &str| match a.attributes.get(id) {
                    Some(FieldValue::Boolean(v)) => {
                        format!("    <{id}>{}</{id}>\n", i32::from(*v))
                    }
                    _ => String::new(),
                };
                let pose = match a.attributes.get("pose") {
                    Some(FieldValue::Text(p)) => escape(p),
                    _ => "Unspecified".into(),
                };
                xml.push_str(&format!(
                    "  <object>\n    <name>{}</name>\n    <pose>{pose}</pose>\n{}{}    \
                     <difficult>{}</difficult>\n    <bndbox>\n      <xmin>{}</xmin>\n      \
                     <ymin>{}</ymin>\n      <xmax>{}</xmax>\n      <ymax>{}</ymax>\n    \
                     </bndbox>\n  </object>\n",
                    escape(&class.name),
                    bit("truncated"),
                    bit("occluded"),
                    i32::from(a.difficult),
                    short(corners[0], 6),
                    short(corners[1], 6),
                    short(corners[2], 6),
                    short(corners[3], 6),
                ));
                if a.attributes
                    .keys()
                    .any(|k| !["truncated", "occluded", "pose"].contains(&k.as_str()))
                {
                    report.lose(
                        "attributes-not-kept",
                        a.id.as_str(),
                        "VOC has no place for other attributes than pose, truncated and occluded",
                    );
                }
                report.annotations += 1;
            }
            xml.push_str("</annotation>\n");
            sink.write(&format!("Annotations/{name}.xml"), xml.as_bytes())?;
            if data.images {
                sink.image(s, &format!("JPEGImages/{name}.{extension}"))?;
            }
            if segment {
                for (a, mask) in &areas {
                    let at = classes.iter().position(|c| c.id == a.class);
                    let value = at.map_or(255, |i| i as u16 + 1);
                    if objects == 254 {
                        return crate::files::error(
                            "not-representable",
                            format!("`{}` has more than 254 objects", s.id),
                        );
                    }
                    objects += 1;
                    let mut replaced = class_map.set(mask, value);
                    replaced += object_map.set(mask, if value == 255 { 255 } else { objects });
                    if replaced > 0 {
                        report.lose(
                            "overlap-not-kept",
                            a.id.as_str(),
                            "a pixel has one object; where two overlap the later one is written",
                        );
                    }
                }
                sink.write(
                    &format!("SegmentationClass/{name}.png"),
                    &class_map.palette_png()?,
                )?;
                sink.write(
                    &format!("SegmentationObject/{name}.png"),
                    &object_map.palette_png()?,
                )?;
            }
            report.samples += 1;
        }
        for (split, list) in sets {
            sink.write(&format!("ImageSets/Main/{split}.txt"), list.as_bytes())?;
        }
        if segment {
            let list: Vec<&str> = classes.iter().map(|c| c.name.as_str()).collect();
            sink.write("segmentation_classes.txt", list.join(",").as_bytes())?;
        }
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn xml_is_read_without_expanding_what_a_document_defines() {
        let x = parse_xml(
            "<?xml version=\"1.0\"?><!-- a --><annotation verified=\"yes\"><filename>a &amp; b.jpg</filename><object><name>r&#233;f</name><part/></object></annotation>",
        )
        .unwrap();
        assert_eq!(x.get("filename"), Some("a & b.jpg"));
        assert_eq!(x.child("object").unwrap().get("name"), Some("réf"));
        assert!(parse_xml("<!DOCTYPE a [<!ENTITY x \"y\">]><a>&x;</a>").is_none());
        assert!(parse_xml("<a><b></a></b>").is_none());
        assert!(parse_xml(&"<a>".repeat(100)).is_none());
    }
}
