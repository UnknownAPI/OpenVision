//! What becomes of the outputs of a workflow: annotations, metadata values
//! or measurements, by rules that name outputs and fields, never nodes.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::data::{
    ClassDefinition, ClassRole, DataError, FieldKind, FieldValue, Geometry, MeasurementKind,
    MeasurementReference, MetadataField, Provenance, Sample, Shapes, TextContent,
};
use ov_core::{Image, InterfaceId, Mask, PixelFormat, Span, TypeId, Value};
use serde::{Deserialize, Serialize};

use crate::edit::{IMAGE_FRAME, LANDMARKS, NewAnnotation};
use crate::files::{Result, error};
use crate::manifest::Header;
use crate::run::{PreparedWorkflow, SampleRun};

/// How deep a geometry is looked for in a structure.
const DEPTH: usize = 2;
/// Items of one output that are turned into annotations.
const MAX_ITEMS: usize = 10_000;

/// What the pixels of an image output mean.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PixelMeaning {
    /// Every pixel that is not 0 belongs to one thing.
    #[default]
    Mask,
    /// Every value but 0 is a class: its number is the label.
    Classes,
    /// Every value but 0 is a thing of its own.
    Instances,
}

/// What one output becomes.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "as", rename_all = "snake_case", deny_unknown_fields)]
pub enum Target {
    /// Annotations: one per item of a list, per class or instance of an
    /// image, or one for a single value. For a class that is said of the
    /// whole sample, a label.
    Annotations {
        /// The class of all of them, unless `classes` has their label.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        class: Option<String>,
        /// The class for a label of the workflow; `null` leaves items with
        /// that label out. A label that is not here must be the id or name
        /// of a class.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        #[cfg_attr(
            feature = "ts",
            ts(as = "Option<BTreeMap<String, Option<String>>>", optional)
        )]
        classes: BTreeMap<String, Option<String>>,
        /// The type of geometry wanted; the first type the class allows
        /// when left out. A mask is made of whatever has an area.
        #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        ty: Option<TypeId>,
        /// The field with the geometry (`region.bounds`), when it should
        /// not be the first that fits.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        geometry: Option<String>,
        /// The field with the label, when it is not `label`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        label: Option<String>,
        /// The field with the score, when it is not `score`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        score: Option<String>,
        /// The field with a transcription; empty when the output is the text
        /// itself.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        text: Option<String>,
        /// Attributes of the class and the fields they come from.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<BTreeMap<String, String>>", optional))]
        attributes: BTreeMap<String, String>,
        /// Items below it are left out; items without a score stay.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        minimum_score: Option<f64>,
        /// The field that says whether an item counts (`accepted` of a
        /// class score): items where it is false are left out.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        accepted: Option<String>,
        /// Only the item with the highest score.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        best: bool,
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<PixelMeaning>", optional))]
        pixels: PixelMeaning,
    },
    /// A metadata value of the sample, in the unit of the field.
    Field {
        field: String,
        /// The field of a structure, when the output is one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        value: Option<String>,
    },
    /// What the workflow measured, as an annotation of a measurement
    /// class. It is never a reference for that workflow.
    Measurement {
        class: String,
        quantity: String,
        unit: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        value: Option<String>,
        /// The field with the standard uncertainty.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        uncertainty: Option<String>,
    },
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutputRule {
    pub output: InterfaceId,
    pub becomes: Target,
}

/// Something of an output that could not be used.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ConversionProblem {
    pub code: String,
    pub message: String,
}

/// What the rules made of one run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Converted {
    pub annotations: Vec<NewAnnotation>,
    pub fields: BTreeMap<String, FieldValue>,
    /// Each problem once, however many items have it.
    pub problems: BTreeSet<ConversionProblem>,
    /// Items the rules leave out: below the score or with a label that is
    /// not wanted.
    pub left_out: u32,
}

type Made<T> = std::result::Result<T, ConversionProblem>;

fn flaw(code: &str, message: impl Into<String>) -> ConversionProblem {
    ConversionProblem {
        code: code.into(),
        message: message.into(),
    }
}

fn invalid(message: String) -> ConversionProblem {
    flaw("invalid-geometry", message)
}

/// The present items of a value: of a list each one, else itself.
fn items(value: &Value) -> Vec<Value> {
    match value {
        Value::Optional(o) => o.value().map(items).unwrap_or_default(),
        Value::List(l) => l.items().iter().flat_map(items).collect(),
        other => vec![other.clone()],
    }
}

fn present(value: Value) -> Option<Value> {
    match &value {
        Value::Optional(o) => present(o.value()?.clone()),
        _ => Some(value),
    }
}

/// The value a dotted path leads to, itself for an empty one; `None` when an
/// optional part is absent.
fn field(value: &Value, path: &str) -> Made<Option<Value>> {
    let Some(mut at) = present(value.clone()) else {
        return Ok(None);
    };
    if path.is_empty() {
        return Ok(Some(at));
    }
    for part in path.split('.') {
        let Some(next) = at.as_struct().and_then(|s| s.field(part).cloned()) else {
            return Err(flaw(
                "unknown-output-field",
                format!("`{}` has no field `{part}`", at.value_type()),
            ));
        };
        match present(next) {
            Some(v) => at = v,
            None => return Ok(None),
        }
    }
    Ok(Some(at))
}

/// A value as a label.
fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        Value::Int(i) => Some(i.to_string()),
        Value::Enum(e) => Some(e.variant().to_string()),
        Value::Optional(o) => text(o.value()?),
        _ => None,
    }
}

/// The geometries in a value, itself first, then field by field.
fn geometries(value: &Value, shapes: Shapes<'_>, depth: usize, into: &mut Vec<Value>) {
    if let Value::Optional(o) = value {
        if let Some(v) = o.value() {
            geometries(v, shapes, depth, into);
        }
        return;
    }
    let usable = value.value_type().id().is_some_and(|id| {
        // A shape that cannot be moved is a drawing, not an annotation.
        shapes.registry().overlay(id).is_some_and(|o| o.maps())
    });
    if usable || matches!(value, Value::Image(_)) {
        into.push(value.clone());
        return;
    }
    if let (Some(s), true) = (value.as_struct(), depth > 0) {
        for (_, inner) in s.fields() {
            geometries(inner, shapes, depth - 1, into);
        }
    }
}

/// The pixels of a mask image on the raster of the sample's image.
fn placed(image: &Image, mask: Mask, (width, height): (u32, u32)) -> Made<Mask> {
    let spatial = image.spatial();
    if &*spatial.frame != IMAGE_FRAME {
        return Err(flaw(
            "wrong-coordinate-frame",
            format!(
                "the pixels are in frame `{}`, not in that of the image",
                spatial.frame
            ),
        ));
    }
    let map = spatial.to_frame;
    if map.is_translation() && map.tx == 0.0 && map.ty == 0.0 {
        if (image.width(), image.height()) == (width, height) {
            return Ok(mask);
        }
        return Err(flaw(
            "mask-dimension-mismatch",
            format!(
                "the mask has {} × {} pixels and does not say where they lie in the image of \
                 {width} × {height}",
                image.width(),
                image.height()
            ),
        ));
    }
    let Some(back) = map.inverse() else {
        return Err(invalid("the mask has no extent".into()));
    };
    mask.resampled(width, height, |x, y| Some(back.apply(x, y)))
        .map_err(|e| invalid(e.to_string()))
}

/// The set pixels of an image per value, or of all values together.
fn layers(image: &Image, meaning: PixelMeaning) -> Made<BTreeMap<i64, Mask>> {
    if !matches!(
        image.format(),
        PixelFormat::Gray8 | PixelFormat::Gray16 | PixelFormat::Gray32S
    ) {
        return Err(flaw(
            "invalid-mask",
            format!("an image of format {:?} is not a mask", image.format()),
        ));
    }
    let mut spans: BTreeMap<i64, Vec<Span>> = BTreeMap::new();
    let mut row = vec![0i64; image.width() as usize];
    for y in 0..image.height() {
        for (x, value) in row.iter_mut().enumerate() {
            let v = image.scalar_at(x as u32, y).unwrap_or(0.0) as i64;
            *value = match meaning {
                PixelMeaning::Mask => i64::from(v != 0),
                _ => v,
            };
        }
        let mut start = 0;
        for same in row.chunk_by(|a, b| a == b) {
            let end = start + same.len() as u32;
            if same[0] != 0 {
                spans
                    .entry(same[0])
                    .or_default()
                    .push(Span { row: y, start, end });
            }
            start = end;
        }
        if spans.len() > MAX_ITEMS {
            return Err(flaw(
                "too-many-items",
                format!("the image has more than {MAX_ITEMS} values"),
            ));
        }
    }
    spans
        .into_iter()
        .map(|(value, spans)| {
            Mask::from_spans(image.width(), image.height(), spans)
                .map(|m| (value, m))
                .map_err(|e| flaw("invalid-mask", e.to_string()))
        })
        .collect()
}

/// What turns the outputs of a run into annotations and values.
struct Converter<'a> {
    shapes: Shapes<'a>,
    header: &'a Header,
    size: (u32, u32),
    out: Converted,
}

/// One thing an output says.
struct Item {
    value: Value,
    /// Its pixels, when it comes from an image.
    mask: Option<Mask>,
    label: Option<String>,
    score: Option<f64>,
    index: u32,
}

impl Converter<'_> {
    fn note(&mut self, problem: ConversionProblem) {
        self.out.problems.insert(problem);
    }

    /// A number in a unit; without one as it is.
    fn number(&self, value: &Value, unit: Option<&str>) -> Made<f64> {
        match (value, unit) {
            (Value::Float(v), _) => Ok(*v),
            (Value::Int(v), _) => Ok(*v as f64),
            (Value::Quantity(q), None) => Ok(q.magnitude()),
            (Value::Quantity(q), Some(unit)) => {
                let ty = q.quantity_type();
                let known = ty
                    .id()
                    .and_then(|id| self.shapes.registry().type_def(id))
                    .map(|d| d.units())
                    .unwrap_or_default();
                known
                    .iter()
                    .find(|u| u.id.as_str() == unit || u.symbol == unit)
                    .map(|u| q.in_unit(u))
                    .ok_or_else(|| flaw("wrong-unit", format!("`{ty}` is not given in `{unit}`")))
            }
            (other, _) => Err(flaw(
                "wrong-output-type",
                format!("`{}` is not a number", other.value_type()),
            )),
        }
    }

    fn paints(&self, id: &TypeId) -> bool {
        self.shapes
            .registry()
            .overlay(id)
            .is_some_and(|o| o.paints())
    }

    fn painted(&self, class: &ClassDefinition, wanted: &[TypeId], mask: &Mask) -> Made<Geometry> {
        let id = if wanted.is_empty() {
            self.shapes.paintable()
        } else {
            wanted.iter().find(|id| self.paints(id)).cloned()
        };
        let Some(id) = id else {
            return Err(flaw(
                "wrong-output-type",
                format!("annotations of `{}` are not masks", class.id),
            ));
        };
        if mask.is_empty() {
            return Err(flaw("empty-geometry", "a mask has no pixel"));
        }
        self.shapes.painted(&id, IMAGE_FRAME, mask).map_err(invalid)
    }

    fn geometry(
        &self,
        item: &Item,
        class: &ClassDefinition,
        path: Option<&str>,
        ty: Option<&TypeId>,
    ) -> Made<Option<Geometry>> {
        if class.role == ClassRole::Label {
            return Ok(None);
        }
        let wanted: Vec<TypeId> = match ty {
            Some(ty) => vec![ty.clone()],
            None => class.types.clone(),
        };
        if let Some(mask) = &item.mask {
            return self.painted(class, &wanted, mask).map(Some);
        }
        let mut found = Vec::new();
        match path {
            Some(path) => match field(&item.value, path)? {
                Some(v) => geometries(&v, self.shapes, 0, &mut found),
                None => return Ok(None),
            },
            None => geometries(&item.value, self.shapes, DEPTH, &mut found),
        }
        for id in &wanted {
            if let Some(v) = found.iter().find(|v| v.value_type().is(id)) {
                return self.shapes.geometry(v).map(Some).map_err(invalid);
            }
        }
        let masks = wanted.is_empty() || wanted.iter().any(|id| self.paints(id));
        if let (Some(Value::Image(image)), true) =
            (found.iter().find(|v| matches!(v, Value::Image(_))), masks)
        {
            return match layers(image, PixelMeaning::Mask)?.into_values().next() {
                Some(mask) => self
                    .painted(class, &wanted, &placed(image, mask, self.size)?)
                    .map(Some),
                None => Err(flaw("empty-geometry", "a mask has no pixel")),
            };
        }
        let shapes: Vec<Geometry> = found
            .iter()
            .filter(|v| !matches!(v, Value::Image(_)))
            .map(|v| self.shapes.geometry(v).map_err(invalid))
            .collect::<Made<_>>()?;
        // What encloses an area says more than a point inside it.
        let filled = shapes
            .iter()
            .find(|g| self.shapes.outlines(g).is_ok_and(|o| !o.is_empty()));
        if wanted.is_empty() {
            return match filled.or(shapes.first()) {
                Some(g) => Ok(Some(g.clone())),
                None => Err(flaw(
                    "wrong-output-type",
                    format!("`{}` has no place in the image", item.value.value_type()),
                )),
            };
        }
        if let (Some(g), true) = (filled, masks) {
            let mask = self
                .shapes
                .mask(g, self.size.0, self.size.1)
                .map_err(invalid)?;
            return self.painted(class, &wanted, &mask).map(Some);
        }
        let has: BTreeSet<String> = found.iter().map(|v| v.value_type().to_string()).collect();
        let has: Vec<String> = has.into_iter().collect();
        let wants: Vec<&str> = wanted.iter().map(TypeId::as_str).collect();
        Err(flaw(
            "wrong-output-type",
            format!(
                "`{}` needs {}; the output has {}",
                class.id,
                wants.join(" or "),
                if has.is_empty() {
                    "no geometry".into()
                } else {
                    has.join(", ")
                }
            ),
        ))
    }

    /// Named points as one annotation of landmarks.
    fn landmarks(&self, points: &[Value]) -> Made<Geometry> {
        let mut list = Vec::new();
        for (i, value) in points.iter().enumerate() {
            let mut found = Vec::new();
            geometries(value, self.shapes, 1, &mut found);
            let place = found
                .iter()
                .filter_map(Value::as_struct)
                .find_map(|s| match (s.field("x"), s.field("y")) {
                    (Some(Value::Float(x)), Some(Value::Float(y))) => Some((*x, *y)),
                    _ => None,
                })
                .ok_or_else(|| flaw("wrong-output-type", "the items are not points"))?;
            let part = |id: &str| value.as_struct().and_then(|s| s.field(id));
            list.push(serde_json::json!({
                "name": part("name").and_then(text).unwrap_or_else(|| format!("p{i}")),
                "position": {"x": place.0, "y": place.1},
                "visibility": match part("visible") {
                    Some(Value::Bool(false)) => "missing",
                    _ => "visible",
                },
            }));
        }
        let g: Geometry = serde_json::from_value(serde_json::json!({
            "type": LANDMARKS,
            "value": {"points": list},
        }))
        .map_err(|e| invalid(e.to_string()))?;
        let value = self.shapes.value(&g).map_err(invalid)?;
        self.shapes.geometry(&value).map_err(invalid)
    }

    /// The class of an item; `None` when items with its label are left out.
    fn class_of(
        &self,
        label: Option<&str>,
        class: Option<&str>,
        classes: &BTreeMap<String, Option<String>>,
    ) -> Made<Option<ClassDefinition>> {
        let schema = &self.header.schema;
        if let Some(mapped) = label.and_then(|l| classes.get(l)) {
            return Ok(mapped.as_deref().and_then(|id| schema.class(id)).cloned());
        }
        if let Some(class) = class {
            return Ok(schema.class(class).cloned());
        }
        let Some(label) = label else {
            return Err(flaw(
                "missing-class",
                "the output has no label; say which class it is",
            ));
        };
        schema
            .class(label)
            .or_else(|| schema.classes.iter().find(|c| c.name == label))
            .cloned()
            .map(Some)
            .ok_or_else(|| {
                flaw(
                    "unmapped-label",
                    format!("the dataset has no class for the label `{label}`"),
                )
            })
    }

    /// The items of an output with their labels and scores.
    fn read(
        &mut self,
        all: Vec<Value>,
        pixels: PixelMeaning,
        label: Option<&str>,
        score: Option<&str>,
    ) -> Vec<Item> {
        let mut found = Vec::new();
        for (i, value) in all.into_iter().take(MAX_ITEMS).enumerate() {
            if let Value::Image(image) = &value {
                let masks = match layers(image, pixels) {
                    Ok(masks) => masks,
                    Err(e) => {
                        self.note(e);
                        continue;
                    }
                };
                for (n, mask) in masks {
                    match placed(image, mask, self.size) {
                        Ok(mask) => found.push(Item {
                            value: value.clone(),
                            mask: Some(mask),
                            label: (pixels == PixelMeaning::Classes).then(|| n.to_string()),
                            score: None,
                            index: u32::try_from(n).unwrap_or(0),
                        }),
                        Err(e) => self.note(e),
                    }
                }
                continue;
            }
            let part = |named: Option<&str>, usual: &str| match named {
                Some(path) => field(&value, path),
                None if value.as_struct().is_some_and(|s| s.field(usual).is_some()) => {
                    field(&value, usual)
                }
                None => Ok(None),
            };
            let read = || -> Made<_> {
                let label = match part(label, "label")? {
                    Some(v) => text(&v),
                    None => text(&value),
                };
                let score = part(score, "score")?
                    .map(|v| self.number(&v, None))
                    .transpose()?;
                Ok((label, score))
            };
            match read() {
                Ok((label, score)) => found.push(Item {
                    label,
                    score,
                    mask: None,
                    index: i as u32,
                    value,
                }),
                Err(e) => self.note(e),
            }
        }
        found
    }

    fn annotations(&mut self, output: &InterfaceId, value: &Value, target: &Target) {
        let Target::Annotations {
            class,
            classes,
            ty,
            geometry,
            label,
            score,
            text: transcription,
            attributes,
            minimum_score,
            accepted,
            best,
            pixels,
        } = target
        else {
            return;
        };
        let all = items(value);
        if all.len() > MAX_ITEMS {
            self.note(flaw(
                "too-many-items",
                format!("`{output}` has {} items; {MAX_ITEMS} are used", all.len()),
            ));
        }
        let from = |index: u32| NewAnnotation {
            provenance: Some(Provenance {
                output: Some(output.to_string()),
                item: Some(index),
                ..Provenance::default()
            }),
            ..NewAnnotation::default()
        };
        // Points with names are one thing when the class is one of
        // landmarks.
        let one = class.as_deref().and_then(|c| self.header.schema.class(c));
        if let Some(one) = one {
            let wanted = ty.as_ref().or(one.types.first());
            let given = || {
                let mut found = Vec::new();
                all.iter()
                    .for_each(|v| geometries(v, self.shapes, 1, &mut found));
                found
                    .iter()
                    .any(|g| g.value_type().id().is_some_and(|t| t.as_str() == LANDMARKS))
            };
            if wanted.is_some_and(|t| t.as_str() == LANDMARKS) && !given() {
                if all.is_empty() {
                    return;
                }
                match self.landmarks(&all) {
                    Ok(g) => self.out.annotations.push(NewAnnotation {
                        class: one.id.clone(),
                        geometry: Some(g),
                        ..from(0)
                    }),
                    Err(e) => self.note(e),
                }
                return;
            }
        }
        let mut found = self.read(all, *pixels, label.as_deref(), score.as_deref());
        if *best {
            // The first of equal ones.
            let top = (0..found.len())
                .reduce(|a, b| {
                    if found[b].score > found[a].score {
                        b
                    } else {
                        a
                    }
                })
                .map(|i| found.swap_remove(i));
            found = top.into_iter().collect();
        }
        for item in found {
            if minimum_score.is_some_and(|m| item.score.is_some_and(|s| s < m)) {
                self.out.left_out += 1;
                continue;
            }
            let counts = match accepted.as_deref().map(|path| field(&item.value, path)) {
                None | Some(Ok(Some(Value::Bool(true)))) => true,
                Some(Ok(None | Some(Value::Bool(false)))) => false,
                Some(Ok(Some(_))) => {
                    self.note(flaw(
                        "wrong-output-type",
                        "what says whether an item counts is true or false",
                    ));
                    false
                }
                Some(Err(e)) => {
                    self.note(e);
                    false
                }
            };
            if !counts {
                self.out.left_out += 1;
                continue;
            }
            let make = || -> Made<Option<NewAnnotation>> {
                let Some(class) =
                    self.class_of(item.label.as_deref(), class.as_deref(), classes)?
                else {
                    return Ok(None);
                };
                let mut values = BTreeMap::new();
                for (id, path) in attributes {
                    // Not every class of the output has every attribute.
                    let Some(definition) = class.attributes.iter().find(|a| &a.id == id) else {
                        continue;
                    };
                    if let Some(v) = field(&item.value, path)? {
                        values.insert(id.clone(), self.field_value(&v, definition)?);
                    }
                }
                let transcribed = match transcription {
                    Some(path) => field(&item.value, path)?.as_ref().and_then(text),
                    None => None,
                };
                // A text alone is what the whole picture says.
                let whole = transcribed.is_some()
                    && geometry.is_none()
                    && ty.is_none()
                    && class.types.is_empty()
                    && text(&item.value).is_some();
                let place = match whole {
                    true => None,
                    false => self.geometry(&item, &class, geometry.as_deref(), ty.as_ref())?,
                };
                Ok(Some(NewAnnotation {
                    geometry: place,
                    class: class.id,
                    attributes: values,
                    text: transcribed.map(|text| TextContent {
                        text,
                        ..TextContent::default()
                    }),
                    score: item.score,
                    ..from(item.index)
                }))
            };
            match make() {
                Ok(Some(a)) => self.out.annotations.push(a),
                Ok(None) => self.out.left_out += 1,
                Err(e) => self.note(e),
            }
        }
    }

    fn field_value(&self, value: &Value, definition: &MetadataField) -> Made<FieldValue> {
        let made = match (definition.kind, value) {
            (FieldKind::Number, _) => {
                FieldValue::Number(self.number(value, definition.unit.as_deref())?)
            }
            (FieldKind::Integer, Value::Int(i)) => FieldValue::Integer(*i),
            (FieldKind::Boolean, Value::Bool(b)) => FieldValue::Boolean(*b),
            (FieldKind::Integer | FieldKind::Boolean, _) => {
                return Err(flaw(
                    "wrong-output-type",
                    format!(
                        "`{}` is not a value of `{}`",
                        value.value_type(),
                        definition.id
                    ),
                ));
            }
            _ => match text(value) {
                Some(t) => FieldValue::Text(t),
                None => {
                    return Err(flaw(
                        "wrong-output-type",
                        format!("`{}` is not text", value.value_type()),
                    ));
                }
            },
        };
        definition
            .check(&made)
            .map_err(|e| flaw("invalid-value", e))?;
        Ok(made)
    }

    /// The number a measurement rule reads, in its unit.
    fn measured(&self, value: &Value, path: Option<&str>, unit: &str) -> Made<Option<f64>> {
        let found = match path {
            Some(path) => field(value, path)?,
            None => items(value).into_iter().next(),
        };
        found.map(|v| self.number(&v, Some(unit))).transpose()
    }

    fn rule(&mut self, output: &InterfaceId, value: &Value, target: &Target) {
        match target {
            Target::Annotations { .. } => self.annotations(output, value, target),
            Target::Field {
                field: id,
                value: path,
            } => {
                let Some(definition) = self.header.field(id) else {
                    return;
                };
                let found = match path {
                    Some(path) => field(value, path),
                    None => Ok(items(value).into_iter().next()),
                };
                // What is absent is not recorded, it is not zero.
                match found.and_then(|v| v.map(|v| self.field_value(&v, definition)).transpose()) {
                    Ok(Some(v)) => {
                        self.out.fields.insert(id.clone(), v);
                    }
                    Ok(None) => {}
                    Err(e) => self.note(e),
                }
            }
            Target::Measurement {
                class,
                quantity,
                unit,
                value: path,
                uncertainty,
            } => {
                let read = || -> Made<_> {
                    let Some(measured) = self.measured(value, path.as_deref(), unit)? else {
                        return Ok(None);
                    };
                    let uncertainty = match uncertainty {
                        Some(path) => self.measured(value, Some(path), unit)?,
                        None => None,
                    };
                    Ok(Some((measured, uncertainty)))
                };
                match read() {
                    Ok(None) => {}
                    Ok(Some((measured, uncertainty))) => {
                        self.out.annotations.push(NewAnnotation {
                            class: class.clone(),
                            measurement: Some(MeasurementReference {
                                quantity: quantity.clone(),
                                unit: unit.clone(),
                                kind: MeasurementKind::WorkflowMeasurement,
                                value: Some(measured),
                                uncertainty,
                                ..MeasurementReference::default()
                            }),
                            provenance: Some(Provenance {
                                output: Some(output.to_string()),
                                ..Provenance::default()
                            }),
                            ..NewAnnotation::default()
                        });
                    }
                    Err(e) => self.note(e),
                }
            }
        }
    }
}

impl PreparedWorkflow {
    /// Checks that rules name outputs, classes, types and fields there are.
    pub fn check_rules(&self, rules: &[OutputRule], header: &Header) -> Result<()> {
        if rules.is_empty() {
            return error("invalid-rule", "say what becomes of an output");
        }
        let class = |id: &String| match header.schema.class(id) {
            Some(_) => Ok(()),
            None => error("unknown-class", format!("the dataset has no class `{id}`")),
        };
        for rule in rules {
            if !self.outputs.contains_key(&rule.output) {
                let known: Vec<&str> = self.outputs.keys().map(InterfaceId::as_str).collect();
                return error(
                    "unknown-output",
                    format!(
                        "the workflow has no output `{}`; it has {}",
                        rule.output,
                        if known.is_empty() {
                            "none".into()
                        } else {
                            known.join(", ")
                        }
                    ),
                );
            }
            match &rule.becomes {
                Target::Annotations {
                    class: one,
                    classes,
                    ty,
                    ..
                } => {
                    one.iter().try_for_each(class)?;
                    classes.values().flatten().try_for_each(class)?;
                    if let Some(ty) = ty {
                        if !Shapes::new(self.registry()).is_geometry(ty) {
                            return error(
                                "invalid-rule",
                                format!("`{ty}` is not a type of geometry"),
                            );
                        }
                    }
                }
                Target::Field { field, .. } => {
                    if header.field(field).is_none() {
                        return error(
                            "unknown-field",
                            format!("the dataset has no metadata field `{field}`"),
                        );
                    }
                }
                Target::Measurement { class: one, .. } => class(one)?,
            }
        }
        Ok(())
    }

    /// What the rules make of a run. An output without a valid value is a
    /// problem of its own (`invalid-result`), never an empty result.
    /// `size`: of the inspected image, when it is not that of the sample.
    pub fn convert(
        &self,
        rules: &[OutputRule],
        run: &SampleRun,
        sample: &Sample,
        size: Option<(u32, u32)>,
        header: &Header,
    ) -> Converted {
        let role = self.image_role();
        let own = sample.image(role.as_deref()).map(|i| (i.width, i.height));
        let size = size.or(own).unwrap_or_default();
        let mut converter = Converter {
            shapes: Shapes::new(self.registry()),
            header,
            size,
            out: Converted::default(),
        };
        for rule in rules {
            match run.output(&rule.output) {
                Ok(value) => converter.rule(&rule.output, value, &rule.becomes),
                Err(e) => converter.note(flaw(
                    &e.code,
                    format!("output `{}`: {}", rule.output, e.message),
                )),
            }
        }
        for a in &mut converter.out.annotations {
            if a.geometry.is_some() {
                a.image.clone_from(&role);
            }
        }
        converter.out
    }
}

/// A part of an output: the output itself or a field of it.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ValueRule {
    pub output: InterfaceId,
    /// The field (`value.length`), when the output is a structure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub value: Option<String>,
}

impl ValueRule {
    /// What it says; `None` when it is absent.
    pub fn read(&self, run: &SampleRun) -> Result<Option<Value>> {
        let value = run.output(&self.output)?;
        match &self.value {
            Some(path) => field(value, path).map_err(|e| DataError::new(&e.code, e.message)),
            None => Ok(present(value.clone())),
        }
    }

    pub fn number(&self, run: &SampleRun) -> Result<Option<f64>> {
        match self.read(run)? {
            None => Ok(None),
            Some(Value::Float(v)) if v.is_finite() => Ok(Some(v)),
            Some(Value::Int(v)) => Ok(Some(v as f64)),
            Some(Value::Bool(v)) => Ok(Some(f64::from(u8::from(v)))),
            Some(Value::Quantity(q)) => Ok(Some(q.magnitude())),
            Some(other) => error(
                "wrong-output-type",
                format!(
                    "`{}` of type `{}` is not a finite number",
                    self.output,
                    other.value_type()
                ),
            ),
        }
    }

    pub fn text(&self, run: &SampleRun) -> Result<Option<String>> {
        Ok(self.read(run)?.as_ref().and_then(text))
    }
}

/// By what a number in the unit `from` is multiplied to be in `to`: both a
/// unit id or symbol of one registered quantity. `None`: they do not
/// measure the same.
pub fn unit_factor(registry: &ov_core::Registry, from: &str, to: &str) -> Option<f64> {
    if from == to {
        return Some(1.0);
    }
    registry.types().find_map(|t| {
        let of = |name: &str| {
            t.units()
                .iter()
                .find(|u| u.id.as_str() == name || u.symbol == name)
                .map(|u| u.factor)
        };
        Some(of(from)? / of(to)?)
    })
}
