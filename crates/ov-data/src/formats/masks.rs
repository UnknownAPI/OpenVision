//! Images beside images of their masks.
//!
//! - `binary`: every pixel that is not 0 is the class; a class per folder
//!   when masks are in folders named after classes (`ground_truth/crack/…`);
//! - `semantic`: a pixel's value is its class;
//! - `instance`: a pixel's value is its object, all of one class;
//! - `objects`: one file per object, `<image>/<number>_<class>.png`, where
//!   objects may overlap. This is the one that keeps everything.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::data::{
    Annotation, ClassRole, DataContribution, DataFiles, DataSink, DatasetFormat, ExportData,
    ExportReport, FindingLevel, FormatInfo, ImportProblem, ImportedData, ImportedImage,
    ImportedSample, Parameters, Shapes,
};

use super::raster::LabelImage;
use super::{
    Classes, Keeps, Names, choice, imported, invalid, is_mask, mask_geometry, report_losses, text,
    words, wrong,
};
use crate::files::{Result, error, pretty};
use crate::import::{is_image, stem};

const ID: &str = "openvision.format.masks";
const MODES: &[&str] = &["binary", "semantic", "instance", "objects"];

struct Masks;

pub(super) fn contribution() -> DataContribution {
    DataContribution::format(
        ID,
        "Mask images",
        "Images and, in a folder beside them, images that mark areas: binary masks, class maps, \
         object maps, or one file per object.",
        Masks,
    )
    .with_parameters(vec![
        choice(
            "mode",
            "Mode",
            "What a pixel's value means; `binary` for an import and `semantic` for an export \
             when left out.",
            MODES,
        ),
        words(
            "masks",
            "Mask folder",
            "The folder of the masks; `masks`, `Masks` or `ground_truth` when left out.",
        ),
        words(
            "suffix",
            "Mask suffix",
            "What a mask's name has after the image's, such as `_mask`.",
        ),
        words(
            "class",
            "Class",
            "The class of binary and object masks; `defect` when left out.",
        ),
        words(
            "values",
            "Values",
            "The classes of a class map: `1=scratch,2=dent`. Values without a name get one.",
        ),
    ])
}

fn names_of(values: &str) -> Result<BTreeMap<u16, String>> {
    values
        .split(',')
        .filter(|p| !p.trim().is_empty())
        .map(|pair| {
            let parsed = pair
                .split_once('=')
                .and_then(|(v, name)| Some((v.trim().parse().ok()?, name.trim().to_owned())));
            match parsed {
                Some(p) => Ok(p),
                None => error(
                    "invalid-parameter",
                    format!("`{pair}` is not `value=class`"),
                ),
            }
        })
        .collect()
}

/// Where a path is below a folder named `folder`: before and after it.
fn split<'a>(path: &'a str, folder: &str) -> Option<(&'a str, &'a str)> {
    if let Some(rest) = path.strip_prefix(&format!("{folder}/")) {
        return Some(("", rest));
    }
    let at = path.find(&format!("/{folder}/"))?;
    Some((&path[..at], &path[at + folder.len() + 2..]))
}

struct Reader<'a> {
    files: &'a dyn DataFiles,
    shapes: Shapes<'a>,
    mode: &'a str,
    class: &'a str,
    values: BTreeMap<u16, String>,
}

impl Reader<'_> {
    fn read(&self, path: &str, inner: &str, classes: &mut Classes) -> Result<Vec<Annotation>> {
        let map = LabelImage::read(&self.files.read(path)?, path)?;
        let masks = map.masks()?;
        let mut found = Vec::new();
        let mut add =
            |classes: &mut Classes, name: &str, role, mask: &ov_core::Mask| -> Result<()> {
                let class = classes.id(name, role);
                found.push(imported(
                    &class,
                    Some(mask_geometry(self.shapes, mask)?),
                    ID,
                ));
                Ok(())
            };
        match self.mode {
            "semantic" => {
                for (value, mask) in masks.iter().filter(|(v, _)| **v != 0) {
                    let name = self
                        .values
                        .get(value)
                        .cloned()
                        .unwrap_or_else(|| format!("value {value}"));
                    add(classes, &name, ClassRole::Region, mask)?;
                }
            }
            "instance" => {
                for (_, mask) in masks.iter().filter(|(v, _)| **v != 0) {
                    add(classes, self.class, ClassRole::Object, mask)?;
                }
            }
            mode => {
                let mut area = ov_core::Mask::empty(map.width, map.height)
                    .map_err(|e| invalid(e.to_string()))?;
                for (_, mask) in masks.iter().filter(|(v, _)| **v != 0) {
                    area = area
                        .combine(mask, ov_core::MaskOp::Union)
                        .map_err(|e| invalid(e.to_string()))?;
                }
                if area.is_empty() {
                    return Ok(found);
                }
                let name = if mode == "objects" {
                    stem(inner).split_once('_').map(|(_, class)| class)
                } else {
                    None
                };
                add(
                    classes,
                    name.unwrap_or(self.class),
                    ClassRole::Object,
                    &area,
                )?;
            }
        }
        Ok(found)
    }
}

impl DatasetFormat for Masks {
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
        let mode = text(parameters, "mode").unwrap_or("binary");
        let folder = match text(parameters, "masks") {
            Some(f) => f.trim_matches('/').to_owned(),
            None => ["masks", "Masks", "ground_truth"]
                .into_iter()
                .find(|f| files.list().iter().any(|p| split(p, f).is_some()))
                .map(str::to_owned)
                .ok_or_else(|| {
                    ov_core::data::DataError::new(
                        "invalid-file",
                        "there is no folder `masks`, `Masks` or `ground_truth`; name it with the \
                         parameter `masks`",
                    )
                })?,
        };
        let suffix = text(parameters, "suffix").unwrap_or("");
        let reader = Reader {
            files,
            shapes,
            mode,
            class: text(parameters, "class").unwrap_or("defect"),
            values: names_of(text(parameters, "values").unwrap_or(""))?,
        };
        let is_label = |f: &str| is_image(f) && !f.ends_with(".jpg") && !f.ends_with(".jpeg");
        let images: Vec<&String> = files
            .list()
            .iter()
            .filter(|f| is_image(f) && split(f, &folder).is_none())
            .collect();
        if images.is_empty() {
            return wrong("there are no images beside the masks");
        }
        let mut by_stem: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (i, image) in images.iter().enumerate() {
            by_stem.entry(stem(image)).or_default().push(i);
        }
        let mut data = ImportedData::default();
        let mut classes = Classes::default();
        data.samples = images
            .iter()
            .map(|path| ImportedSample {
                images: vec![ImportedImage {
                    path: (*path).clone(),
                    ..ImportedImage::default()
                }],
                ..ImportedSample::default()
            })
            .collect();
        let mut masked = BTreeSet::new();
        for path in files.list().iter().filter(|f| is_label(f)) {
            let Some((_, inner)) = split(path, &folder) else {
                continue;
            };
            let name = if mode == "objects" {
                inner.rsplit_once('/').map_or("", |(d, _)| d)
            } else {
                stem(path)
            };
            let name = name.rsplit('/').next().unwrap_or(name);
            let name = name.strip_suffix(suffix).unwrap_or(name);
            let place = inner.rsplit_once('/').map_or("", |(d, _)| d);
            let mut say = |code: &str, message: String| {
                data.problems
                    .push(ImportProblem::new(code, FindingLevel::Error, path, message));
            };
            let candidates = by_stem.get(name).cloned().unwrap_or_default();
            let image = match candidates[..] {
                [] => {
                    say("missing-image", format!("there is no image `{name}`"));
                    continue;
                }
                [one] => one,
                ref many => {
                    // The same folders below images and masks: the image
                    // whose folder ends the same way.
                    let same: Vec<usize> = many
                        .iter()
                        .copied()
                        .filter(|i| {
                            let d = images[*i].rsplit_once('/').map_or("", |(d, _)| d);
                            !place.is_empty() && (d == place || d.ends_with(&format!("/{place}")))
                        })
                        .collect();
                    let [one] = same[..] else {
                        say(
                            "ambiguous-match",
                            format!("{} images are called `{name}`", many.len()),
                        );
                        continue;
                    };
                    one
                }
            };
            match reader.read(path, inner, &mut classes) {
                Ok(found) => {
                    masked.insert(image);
                    data.samples[image].annotations.extend(found);
                }
                Err(e) => say(&e.code, e.message),
            }
        }
        for (i, image) in images.iter().enumerate() {
            if !masked.contains(&i) {
                data.problems.push(ImportProblem::new(
                    "missing-annotation",
                    FindingLevel::Info,
                    *image,
                    "there is no mask: it may show nothing or not be annotated",
                ));
            }
        }
        data.schema = classes.schema;
        data.problems
            .extend(crate::import::unsupported_images(files));
        Ok(data)
    }

    fn export(&self, data: &ExportData<'_>, sink: &mut dyn DataSink) -> Result<ExportReport> {
        let mode = text(data.parameters, "mode").unwrap_or("semantic");
        let only = text(data.parameters, "class");
        let mut report = ExportReport::default();
        report_losses(
            &mut report,
            data.samples,
            data.schema,
            &Keeps {
                metadata: false,
                attributes: false,
                labels: false,
            },
        );
        let classes: Vec<_> = super::placed_classes(data.schema)
            .into_iter()
            .filter(|c| only.is_none_or(|o| o == c.id))
            .collect();
        if classes.is_empty() {
            return error(
                "not-representable",
                "there is no class with a place to write",
            );
        }
        let mut names = Names::new();
        for s in data.samples {
            let Some(image) = s.images.first() else {
                continue;
            };
            let (name, extension) = names.of(s);
            let split = s.partition.as_deref().unwrap_or("all");
            if data.images {
                sink.image(s, &format!("images/{split}/{name}.{extension}"))?;
            }
            let mut map = LabelImage::empty(image.width, image.height);
            let mut written = 0u16;
            for a in &s.annotations {
                let Some(class) = classes.iter().position(|c| c.id == a.class) else {
                    if data.schema.class(&a.class).map(|c| c.role) == Some(ClassRole::Ignore) {
                        report.lose(
                            "ignored-areas-not-kept",
                            a.id.as_str(),
                            "areas to leave out are not written",
                        );
                    }
                    continue;
                };
                let Some(g) = &a.geometry else { continue };
                let mask = data
                    .shapes
                    .mask(g, image.width, image.height)
                    .map_err(invalid)?;
                if mask.is_empty() {
                    report.lose(
                        "geometry-not-kept",
                        a.id.as_str(),
                        format!("{} covers no pixel and was left out", g.ty),
                    );
                    continue;
                }
                if !is_mask(data.shapes, g) {
                    report.lose(
                        "geometry-converted",
                        a.id.as_str(),
                        format!("{} is written as the pixels it covers", g.ty),
                    );
                }
                if written == u16::MAX {
                    return error("not-representable", "more objects than a mask has values");
                }
                written += 1;
                if mode == "objects" {
                    let mut one = LabelImage::empty(image.width, image.height);
                    one.set(&mask, 255);
                    sink.write(
                        &format!("masks/{split}/{name}/{written}_{}.png", a.class),
                        &one.png()?,
                    )?;
                } else {
                    let value = match mode {
                        "semantic" => class as u16 + 1,
                        "instance" => written,
                        _ => 255,
                    };
                    if map.set(&mask, value) > 0 {
                        report.lose(
                            "overlap-not-kept",
                            a.id.as_str(),
                            "a pixel has one value; where two overlap the later one is written",
                        );
                    }
                }
                report.annotations += 1;
            }
            match mode {
                "objects" => {}
                _ => sink.write(&format!("masks/{split}/{name}.png"), &map.png()?)?,
            }
            if mode == "binary" || mode == "instance" {
                if let Some(a) = s.annotations.first().filter(|_| classes.len() > 1) {
                    report.lose(
                        "classes-not-kept",
                        a.id.as_str(),
                        "the masks do not say which class an area has; write one class at a time",
                    );
                }
            }
            report.samples += 1;
        }
        if mode == "semantic" {
            let values: BTreeMap<u16, &str> =
                (1..).zip(classes.iter().map(|c| c.id.as_str())).collect();
            sink.write("classes.json", &pretty(&values)?)?;
        }
        Ok(report)
    }
}
