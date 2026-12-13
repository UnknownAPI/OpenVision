//! The built-in dataset formats, each a contribution like an extension's.
//!
//! Positions: OpenVision counts pixel edges, pixel (0, 0) covers 0…1. Every
//! format says in its module how its numbers relate to that.

use std::collections::BTreeMap;

use ov_core::data::{
    Annotation, AnnotationSchema, ClassDefinition, ClassRole, DataContribution, DataError,
    DataFiles, ExportReport, FieldKind, FieldValue, Geometry, ImportProblem, MetadataField,
    Parameters, Sample, Shapes, Source, valid_timestamp,
};
use ov_core::{Literal, Mask, TypeId};

use crate::files::{Result, error};
use crate::import::{id_from, is_image, stem};

pub(crate) mod coco;
mod manifest;
mod masks;
mod package;
mod raster;
mod table;
mod voc;
mod yolo;

#[cfg(test)]
mod tests;

pub(crate) fn contributions() -> Vec<DataContribution> {
    let mut all = manifest::contributions();
    all.extend([
        coco::contribution(),
        yolo::contribution(),
        voc::contribution(),
        masks::contribution(),
        package::contribution(),
    ]);
    all.extend(table::contributions());
    all
}

pub(crate) fn wrong<T>(message: impl Into<String>) -> Result<T> {
    error("invalid-file", message)
}

pub(crate) fn invalid(message: impl Into<String>) -> DataError {
    DataError::new("invalid-annotation", message)
}

// ---------------------------------------------------------------------------
// Parameters

pub(crate) fn text<'a>(parameters: &'a Parameters, id: &str) -> Option<&'a str> {
    parameters
        .get(id)
        .and_then(FieldValue::as_text)
        .filter(|t| !t.is_empty())
}

pub(crate) fn flag(parameters: &Parameters, id: &str, otherwise: bool) -> bool {
    match parameters.get(id) {
        Some(FieldValue::Boolean(v)) => *v,
        _ => otherwise,
    }
}

pub(crate) fn choice(id: &str, name: &str, description: &str, allowed: &[&str]) -> MetadataField {
    MetadataField::new(id, name, FieldKind::Choice)
        .described(description)
        .one_of(allowed)
}

pub(crate) fn words(id: &str, name: &str, description: &str) -> MetadataField {
    MetadataField::new(id, name, FieldKind::Text).described(description)
}

pub(crate) fn switch(id: &str, name: &str, description: &str) -> MetadataField {
    MetadataField::new(id, name, FieldKind::Boolean).described(description)
}

// ---------------------------------------------------------------------------
// Geometry

fn map(fields: impl IntoIterator<Item = (&'static str, Literal)>) -> Literal {
    Literal::Map(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

fn point(p: [f64; 2]) -> Literal {
    map([("x", Literal::Float(p[0])), ("y", Literal::Float(p[1]))])
}

/// An upright box by its edges.
pub(crate) fn rectangle(x0: f64, y0: f64, x1: f64, y1: f64) -> Geometry {
    Geometry {
        ty: TypeId::from_static("std.rectangle"),
        value: map([
            ("center", point([(x0 + x1) / 2.0, (y0 + y1) / 2.0])),
            ("width", Literal::Float(x1 - x0)),
            ("height", Literal::Float(y1 - y0)),
        ]),
    }
}

/// Four corners in order as a rotated box, when they are one; the first
/// side is its width.
pub(crate) fn rotated(c: &[[f64; 2]; 4]) -> Option<Geometry> {
    let side = |a: [f64; 2], b: [f64; 2]| [b[0] - a[0], b[1] - a[1]];
    let (u, v) = (side(c[0], c[1]), side(c[1], c[2]));
    let (w, h) = (u[0].hypot(u[1]), v[0].hypot(v[1]));
    let fourth = [c[0][0] + v[0] - c[3][0], c[0][1] + v[1] - c[3][1]];
    let slack = 0.01 * w.max(h) + 0.05;
    let square = (u[0] * v[0] + u[1] * v[1]).abs() <= slack * w.max(h);
    // Corners in the other sense would turn the height against the width.
    let turns = u[0] * v[1] - u[1] * v[0] > 0.0;
    if w <= 0.0 || h <= 0.0 || fourth[0].hypot(fourth[1]) > slack || !square || !turns {
        return None;
    }
    let mean = |i: usize| c.iter().map(|p| p[i]).sum::<f64>() / 4.0;
    let angle = map([
        ("value", Literal::Float(u[1].atan2(u[0]).to_degrees())),
        ("unit", Literal::String("deg".into())),
    ]);
    Some(Geometry {
        ty: TypeId::from_static("std.rotated_rectangle"),
        value: map([
            ("center", point([mean(0), mean(1)])),
            ("width", Literal::Float(w)),
            ("height", Literal::Float(h)),
            ("angle", angle),
        ]),
    })
}

pub(crate) fn polygon(points: &[[f64; 2]]) -> Geometry {
    Geometry {
        ty: TypeId::from_static("std.polygon"),
        value: map([(
            "vertices",
            Literal::List(points.iter().map(|p| point(*p)).collect()),
        )]),
    }
}

pub(crate) fn mask_geometry(shapes: Shapes<'_>, mask: &Mask) -> Result<Geometry> {
    let ty = shapes
        .paintable()
        .ok_or_else(|| DataError::new("no-mask-type", "no registered type can hold a mask"))?;
    shapes
        .painted(&ty, crate::edit::IMAGE_FRAME, mask)
        .map_err(invalid)
}

/// A landmark: name, position, `visible`, `occluded` or `missing`.
pub(crate) type Mark = (String, [f64; 2], &'static str);

pub(crate) fn landmarks(marks: &[Mark]) -> Geometry {
    let points = marks
        .iter()
        .map(|(name, p, visibility)| {
            map([
                ("name", Literal::String(name.clone())),
                ("position", point(*p)),
                ("visibility", Literal::String((*visibility).into())),
            ])
        })
        .collect();
    Geometry {
        ty: TypeId::from_static("std.landmarks"),
        value: map([("points", Literal::List(points))]),
    }
}

fn number(value: &Literal) -> Option<f64> {
    match value {
        Literal::Int(v) => Some(*v as f64),
        Literal::Float(v) => Some(*v),
        _ => None,
    }
}

/// The landmarks of a geometry, as [`landmarks`] takes them.
pub(crate) fn marks_of(geometry: &Geometry) -> Vec<Mark> {
    let Literal::Map(fields) = &geometry.value else {
        return Vec::new();
    };
    let Some(Literal::List(points)) = fields.get("points") else {
        return Vec::new();
    };
    points
        .iter()
        .filter_map(|p| {
            let Literal::Map(p) = p else { return None };
            let Some(Literal::String(name)) = p.get("name") else {
                return None;
            };
            let Some(Literal::Map(at)) = p.get("position") else {
                return None;
            };
            let visibility = match p.get("visibility") {
                Some(Literal::String(v)) if v == "occluded" => "occluded",
                Some(Literal::String(v)) if v == "missing" => "missing",
                _ => "visible",
            };
            Some((
                name.clone(),
                [number(at.get("x")?)?, number(at.get("y")?)?],
                visibility,
            ))
        })
        .collect()
}

pub(crate) fn is(geometry: &Geometry, ty: &str) -> bool {
    geometry.ty.as_str() == ty
}

pub(crate) fn is_mask(shapes: Shapes<'_>, geometry: &Geometry) -> bool {
    shapes
        .registry()
        .overlay(&geometry.ty)
        .is_some_and(|o| o.paints())
}

// ---------------------------------------------------------------------------
// Samples and classes

pub(crate) fn imported(class: &str, geometry: Option<Geometry>, format: &str) -> Annotation {
    Annotation {
        class: class.into(),
        geometry,
        source: Source::Import,
        provenance: Some(ov_core::data::Provenance {
            format: Some(format.into()),
            ..ov_core::data::Provenance::default()
        }),
        ..Annotation::default()
    }
}

/// Collects the classes a set of files uses under its own names.
#[derive(Default)]
pub(crate) struct Classes {
    pub(crate) schema: AnnotationSchema,
    by_name: BTreeMap<String, String>,
}

impl Classes {
    /// The id for a name; two names never share one.
    pub(crate) fn id(&mut self, name: &str, role: ClassRole) -> String {
        if let Some(id) = self.by_name.get(name) {
            return id.clone();
        }
        let base = id_from(name);
        let mut id = base.clone();
        let mut n = 2;
        while self.schema.class(&id).is_some() {
            id = format!("{base}_{n}");
            n += 1;
        }
        self.schema
            .classes
            .push(ClassDefinition::new(&id, name, role));
        self.by_name.insert(name.into(), id.clone());
        id
    }

    /// A class whose id is known.
    pub(crate) fn known(&mut self, id: &str, name: &str, role: ClassRole) -> String {
        if self.schema.class(id).is_none() {
            self.schema
                .classes
                .push(ClassDefinition::new(id, name, role));
        }
        self.by_name.insert(name.into(), id.into());
        id.into()
    }

    pub(crate) fn get(&mut self, id: &str) -> Option<&mut ClassDefinition> {
        self.schema.classes.iter_mut().find(|c| c.id == id)
    }

    pub(crate) fn attribute(&mut self, class: &str, field: MetadataField) {
        if let Some(class) = self.get(class) {
            match class.attributes.iter_mut().find(|a| a.id == field.id) {
                // An integer among numbers is a number.
                Some(a) if a.kind == FieldKind::Integer && field.kind == FieldKind::Number => {
                    a.kind = FieldKind::Number;
                }
                Some(a) if a.kind != field.kind && field.kind != FieldKind::Integer => {
                    a.kind = FieldKind::Text;
                }
                Some(_) => {}
                None => class.attributes.push(field),
            }
        }
    }
}

/// The kind all texts of a column have: the most specific that fits.
pub(crate) fn infer<'a>(texts: impl Iterator<Item = &'a str> + Clone) -> FieldKind {
    let mut given = texts.filter(|t| !t.trim().is_empty()).peekable();
    if given.peek().is_none() {
        return FieldKind::Text;
    }
    let all = |test: &dyn Fn(&str) -> bool| given.clone().all(|t| test(t.trim()));
    // A number with leading zeros is a name.
    let plain = |t: &str| {
        let digits = t.trim_start_matches(['-', '+']);
        !(digits.len() > 1 && digits.starts_with('0') && !digits.starts_with("0."))
    };
    if all(&|t| matches!(t, "true" | "false" | "True" | "False")) {
        FieldKind::Boolean
    } else if all(&|t| plain(t) && t.parse::<i64>().is_ok()) {
        FieldKind::Integer
    } else if all(&|t| plain(t) && t.parse::<f64>().is_ok_and(f64::is_finite)) {
        FieldKind::Number
    } else if all(&valid_timestamp) {
        FieldKind::Timestamp
    } else {
        FieldKind::Text
    }
}

/// Makes typed fields and values of texts.
pub(crate) fn typed_metadata(
    samples: &mut [(usize, BTreeMap<String, String>)],
) -> (
    Vec<MetadataField>,
    BTreeMap<usize, BTreeMap<String, FieldValue>>,
) {
    let mut names: Vec<&String> = Vec::new();
    for (_, values) in samples.iter() {
        for name in values.keys() {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    let mut fields = Vec::new();
    let mut typed: BTreeMap<usize, BTreeMap<String, FieldValue>> = BTreeMap::new();
    for name in names {
        let column = samples
            .iter()
            .filter_map(|(_, v)| v.get(name).map(String::as_str));
        let mut id = id_from(name);
        while fields.iter().any(|f: &MetadataField| f.id == id) {
            id.push('_');
        }
        let field = MetadataField::new(&id, name, infer(column));
        for (i, values) in samples.iter() {
            let Some(text) = values.get(name).filter(|t| !t.trim().is_empty()) else {
                continue;
            };
            let value = match field.parse(text) {
                Ok(Some(v)) => v,
                _ => FieldValue::Text(text.clone()),
            };
            typed.entry(*i).or_default().insert(id.clone(), value);
        }
        fields.push(field);
    }
    (fields, typed)
}

/// Finds the image file a name means.
pub(crate) struct ImageIndex<'a> {
    files: &'a [String],
    by_stem: BTreeMap<String, Vec<&'a String>>,
}

impl<'a> ImageIndex<'a> {
    pub(crate) fn new(files: &'a dyn DataFiles) -> Self {
        let mut by_stem: BTreeMap<String, Vec<&String>> = BTreeMap::new();
        for file in files.list().iter().filter(|f| is_image(f)) {
            by_stem.entry(stem(file).to_owned()).or_default().push(file);
        }
        Self {
            files: files.list(),
            by_stem,
        }
    }

    pub(crate) fn has(&self, path: &str) -> bool {
        self.files
            .binary_search_by(|f| f.as_str().cmp(path))
            .is_ok()
    }

    /// The file itself, the file below one of `folders`, or the only image
    /// of that name.
    pub(crate) fn find(
        &self,
        name: &str,
        folders: &[&str],
    ) -> std::result::Result<String, ImportProblem> {
        let name = name.replace('\\', "/");
        let name = name.trim_start_matches("./");
        if self.has(name) {
            return Ok(name.to_owned());
        }
        for folder in folders {
            let path = format!("{}/{name}", folder.trim_end_matches('/'));
            if self.has(&path) {
                return Ok(path);
            }
        }
        let tail = name.rsplit('/').next().unwrap_or(name);
        let named: Vec<&&String> = self
            .by_stem
            .get(stem(name))
            .map(|all| {
                let exact: Vec<_> = all
                    .iter()
                    .filter(|f| f.rsplit('/').next() == Some(tail))
                    .collect();
                if exact.is_empty() && !is_image(name) {
                    all.iter().collect()
                } else {
                    exact
                }
            })
            .unwrap_or_default();
        use ov_core::data::FindingLevel::Error;
        match named.as_slice() {
            [one] => Ok((**one).clone()),
            [] => Err(ImportProblem::new(
                "missing-image",
                Error,
                name,
                "there is no such image",
            )),
            many => Err(ImportProblem::new(
                "ambiguous-match",
                Error,
                name,
                format!(
                    "it could be {} files, such as `{}` and `{}`",
                    many.len(),
                    many[0],
                    many[1]
                ),
            )),
        }
    }
}

/// A file name for a sample's image that no other sample has.
pub(crate) struct Names(BTreeMap<String, u32>);

impl Names {
    pub(crate) fn new() -> Self {
        Self(BTreeMap::new())
    }

    /// Without folder; keeps the sample's name where it can.
    pub(crate) fn of(&mut self, sample: &Sample) -> (String, String) {
        let extension = sample
            .images
            .first()
            .map_or("png", |i| i.extension.as_str())
            .to_owned();
        let clean: String = sample
            .name
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') {
                    c
                } else {
                    '_'
                }
            })
            .take(100)
            .collect();
        let clean = clean.trim_matches('.').to_owned();
        let base = if clean.is_empty() {
            sample.id.0.clone()
        } else {
            clean
        };
        let key = base.to_lowercase();
        let name = if self.0.insert(key, 1).is_none() {
            base
        } else {
            let unique = format!("{base}_{}", sample.id);
            self.0.insert(unique.to_lowercase(), 1);
            unique
        };
        (name, extension)
    }
}

/// Reports what only a sample or an annotation of OpenVision has, for
/// formats that keep boxes or outlines only.
pub(crate) struct Keeps {
    pub(crate) metadata: bool,
    pub(crate) attributes: bool,
    pub(crate) labels: bool,
}

pub(crate) fn report_losses(
    report: &mut ExportReport,
    samples: &[Sample],
    schema: &AnnotationSchema,
    keeps: &Keeps,
) {
    for s in samples {
        if !keeps.metadata && !(s.metadata.is_empty() && s.tags.is_empty()) {
            report.lose(
                "metadata-not-kept",
                s.id.as_str(),
                "the format has no place for metadata and tags",
            );
        }
        if s.group.is_some() && !keeps.metadata {
            report.lose(
                "group-not-kept",
                s.id.as_str(),
                "the format does not say which samples show the same part",
            );
        }
        if s.images.len() > 1 {
            report.lose(
                "views-not-kept",
                s.id.as_str(),
                "only the first image of a sample is written",
            );
        }
        for a in &s.annotations {
            let role = schema.class(&a.class).map(|c| c.role);
            if role == Some(ClassRole::Label) && !keeps.labels {
                report.lose(
                    "labels-not-kept",
                    a.id.as_str(),
                    "the format has no place for labels of whole samples",
                );
            }
            if !keeps.attributes && !a.attributes.is_empty() {
                report.lose(
                    "attributes-not-kept",
                    a.id.as_str(),
                    "the format has no place for attributes",
                );
            }
            if a.text.is_some() {
                report.lose(
                    "text-not-kept",
                    a.id.as_str(),
                    "the format has no place for transcriptions",
                );
            }
            if a.measurement.is_some() {
                report.lose(
                    "measurement-not-kept",
                    a.id.as_str(),
                    "the format has no place for expected measurements",
                );
            }
        }
    }
}

/// A number with as many digits as it needs, at most `digits` after the
/// point.
pub(crate) fn short(v: f64, digits: usize) -> String {
    let text = format!("{v:.digits$}");
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        &text
    };
    if text == "-0" {
        "0".into()
    } else {
        text.into()
    }
}

/// Classes annotations with a place have, in the schema's order: their
/// position is the index formats with numbered classes use.
pub(crate) fn placed_classes(schema: &AnnotationSchema) -> Vec<&ClassDefinition> {
    schema
        .classes
        .iter()
        .filter(|c| matches!(c.role, ClassRole::Object | ClassRole::Region))
        .collect()
}
