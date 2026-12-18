//! Changes of a dataset's draft.
//!
//! A [`DataEdit`] is carried out completely or not at all, is one step of
//! undo, and can be tried first ([`Dataset::preview`]). Three rules hold for
//! every change, whoever asks for it and whatever it is:
//!
//! - the samples of a locked partition stay as they are;
//! - a locked annotation changes only by being unlocked;
//! - a program ([`Author::agent`]) neither changes nor makes ground truth:
//!   what it adds are proposals a person decides on.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::data::{
    Annotation, AnnotationId, AnnotationSchema, ClassDefinition, ClassRole, DataError, FieldValue,
    Geometry, MeasurementReference, MetadataField, Provenance, ResourceLink, ReviewNote,
    ReviewState, Sample, SampleId, Shapes, Source, TextContent, plane_map, valid_id,
};
use ov_core::{Literal, Mask, MaskOp, TypeId};
use serde::{Deserialize, Serialize};

use crate::files::{Result, error};
use crate::manifest::{Author, LockChange, Partition, SavedView};
use crate::query::Query;
use crate::snapshot::{Watch, unwatched};
use crate::store::{Applied, Dataset, Transaction};

/// The frame annotations are in: the pixels of their image.
pub const IMAGE_FRAME: &str = "image";
/// The type whose points get the names a class's skeleton gives.
pub const LANDMARKS: &str = "std.landmarks";
const MAX_TEXT: usize = 4000;
const MAX_TAG: usize = 64;

/// Samples named one by one, or those a query finds when the change is
/// made.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Selection {
    Samples(Vec<SampleId>),
    Found { query: Query },
}

impl From<&[SampleId]> for Selection {
    fn from(samples: &[SampleId]) -> Self {
        Selection::Samples(samples.to_vec())
    }
}

impl From<&SampleId> for Selection {
    fn from(id: &SampleId) -> Self {
        Selection::Samples(vec![id.clone()])
    }
}

/// What becomes of annotations whose class a new schema does not have.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum ClassMigration {
    /// They get another class.
    Become { class: String },
    /// They are deleted.
    Delete,
}

/// An annotation to add. Who made it and when is written down for it.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewAnnotation {
    pub class: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub geometry: Option<Geometry>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts",
        ts(as = "Option<BTreeMap<String, FieldValue>>", optional)
    )]
    pub attributes: BTreeMap<String, FieldValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub text: Option<TextContent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub measurement: Option<MeasurementReference>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub difficult: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub score: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub provenance: Option<Provenance>,
}

/// What changes about an annotation.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "set", rename_all = "snake_case", deny_unknown_fields)]
pub enum AnnotationChange {
    Class {
        class: String,
    },
    /// `None`: no value is recorded any more.
    Attribute {
        attribute: String,
        value: Option<FieldValue>,
    },
    Geometry {
        geometry: Option<Geometry>,
    },
    Text {
        text: Option<TextContent>,
    },
    Measurement {
        measurement: Option<Box<MeasurementReference>>,
    },
    Difficult {
        difficult: bool,
    },
    Locked {
        locked: bool,
    },
    /// Drags a handle of its geometry to a position in the image.
    Handle {
        handle: String,
        to: [f64; 2],
    },
    /// Takes away the vertex a handle stands for.
    RemoveVertex {
        handle: String,
    },
    /// Moves, turns or scales the geometry; a 3 × 3 matrix by rows.
    Transform {
        matrix: [f64; 9],
    },
    /// Adds what a round brush covers along a path, or erases it.
    Paint {
        path: Vec<[f64; 2]>,
        radius: f64,
        #[serde(default)]
        erase: bool,
        /// Pixels painted are taken from the other areas (annotations of
        /// classes with the role `region`) of the image.
        #[serde(default)]
        exclusive: bool,
    },
    /// Changes the connected pixels around a position: sets them where
    /// they are not set, clears them where they are.
    Flood {
        at: [f64; 2],
    },
    /// Sets every pixel the mask encloses.
    FillHoles,
    /// Replaces the geometry by the pixels it covers.
    ToMask,
    /// Combines its pixels with those of other annotations, which stay.
    Combine {
        with: Vec<AnnotationId>,
        operation: MaskOperation,
    },
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaskOperation {
    Union,
    Intersection,
    Difference,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "edit", rename_all = "snake_case", deny_unknown_fields)]
pub enum DataEdit {
    /// What is said of the dataset; what is left out stays.
    Describe {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        description: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        license: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        owner: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        source: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        attribution: Option<String>,
    },
    /// Replaces the classes. A class that annotations have can only go
    /// with a word about what becomes of them.
    SetSchema {
        schema: AnnotationSchema,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        #[cfg_attr(
            feature = "ts",
            ts(as = "Option<BTreeMap<String, ClassMigration>>", optional)
        )]
        migrate: BTreeMap<String, ClassMigration>,
    },
    /// Replaces the metadata fields. One that samples have values of can
    /// only go when it is named in `drop`; its values go with it.
    SetFields {
        fields: Vec<MetadataField>,
        #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<BTreeSet<String>>", optional))]
        drop: BTreeSet<String>,
    },
    /// Adds the partition or changes its name, role and description.
    DefinePartition {
        partition: Partition,
    },
    /// Takes away a partition without samples.
    RemovePartition {
        partition: String,
    },
    /// Locks a partition or, explicitly and with a reason, unlocks it.
    LockPartition {
        partition: String,
        locked: bool,
        reason: String,
    },
    SaveView {
        view: SavedView,
    },
    RemoveView {
        view: String,
    },
    /// Says that these samples are meant to look alike.
    MarkRepeats {
        samples: Vec<SampleId>,
    },
    Rename {
        sample: SampleId,
        name: String,
    },
    RemoveSamples {
        samples: Selection,
    },
    /// `None`: no value is recorded any more.
    SetField {
        samples: Selection,
        field: String,
        value: Option<FieldValue>,
    },
    Tag {
        samples: Selection,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
        add: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
        remove: Vec<String>,
    },
    SetPartition {
        samples: Selection,
        partition: Option<String>,
    },
    /// Says which physical thing the samples show.
    SetGroup {
        samples: Selection,
        group: Option<String>,
    },
    /// Says with which calibration images were taken: those with a role, or
    /// every image of the samples. The link names the file by its checksum.
    SetCalibration {
        samples: Selection,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        image: Option<String>,
        calibration: Option<ResourceLink>,
    },
    /// The review of the samples as a whole.
    SetState {
        samples: Selection,
        state: Option<ReviewState>,
    },
    /// Says a label of samples, or with `present: false` takes it back.
    /// Where the schema allows one label, it replaces the others.
    Label {
        samples: Selection,
        class: String,
        present: bool,
    },
    Annotate {
        sample: SampleId,
        annotations: Vec<NewAnnotation>,
    },
    /// Makes an annotation from the points a person clicked or dragged, as
    /// its type makes values from them.
    Draw {
        sample: SampleId,
        class: String,
        #[serde(rename = "type")]
        ty: TypeId,
        points: Vec<[f64; 2]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        image: Option<String>,
    },
    /// A new mask from a first stroke of the brush.
    DrawMask {
        sample: SampleId,
        class: String,
        path: Vec<[f64; 2]>,
        radius: f64,
        #[serde(default)]
        exclusive: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        image: Option<String>,
    },
    Change {
        sample: SampleId,
        annotations: Vec<AnnotationId>,
        change: AnnotationChange,
    },
    RemoveAnnotations {
        sample: SampleId,
        annotations: Vec<AnnotationId>,
    },
    /// Copies annotations, to the same sample or another one, moved by
    /// `offset` pixels.
    Copy {
        sample: SampleId,
        annotations: Vec<AnnotationId>,
        to: SampleId,
        offset: [f64; 2],
    },
    /// A decision about annotations, with a note.
    Review {
        sample: SampleId,
        annotations: Vec<AnnotationId>,
        state: ReviewState,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
        note: String,
    },
    /// Decides on every proposal of the samples that fulfils the criteria.
    ReviewProposals {
        samples: Selection,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        class: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        source: Option<Source>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        minimum_score: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        maximum_score: Option<f64>,
        state: ReviewState,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
        note: String,
    },
    /// Several changes as one.
    Batch {
        summary: String,
        edits: Vec<DataEdit>,
    },
}

fn plural(n: usize, one: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {one}s")
    }
}

fn wrong<T>(code: &str) -> impl FnOnce(String) -> Result<T> + '_ {
    move |m| error(code, m)
}

/// The size of the image an annotation is on.
fn raster(sample: &Sample, image: Option<&str>) -> Result<(u32, u32)> {
    match sample.image(image) {
        Some(i) => Ok((i.width, i.height)),
        None => error(
            "invalid-image-reference",
            match image {
                Some(role) => format!("`{}` has no image `{role}`", sample.id),
                None => format!("`{}` has no image", sample.id),
            },
        ),
    }
}

/// Whether a class may have a geometry of a type.
fn check_geometry_type(class: &ClassDefinition, geometry: Option<&Geometry>) -> Result<()> {
    match (class.role, geometry) {
        (ClassRole::Label, Some(_)) => error(
            "geometry-not-allowed",
            format!("`{}` is said of a whole sample and has no place", class.id),
        ),
        (_, Some(g)) if !class.types.is_empty() && !class.types.contains(&g.ty) => {
            let allowed: Vec<&str> = class.types.iter().map(TypeId::as_str).collect();
            error(
                "geometry-not-allowed",
                format!(
                    "annotations of `{}` are {}, not {}",
                    class.id,
                    allowed.join(" or "),
                    g.ty
                ),
            )
        }
        _ => Ok(()),
    }
}

/// Checks what an annotation must be to be stored at all. What it should be
/// besides is for the checks of the dataset.
pub(crate) fn check_annotation(
    a: &Annotation,
    sample: &Sample,
    schema: &AnnotationSchema,
    shapes: Shapes<'_>,
) -> Result<()> {
    let Some(class) = schema.class(&a.class) else {
        return error(
            "unknown-class",
            format!("the dataset has no class `{}`", a.class),
        );
    };
    check_geometry_type(class, a.geometry.as_ref())?;
    if let Some(g) = &a.geometry {
        raster(sample, a.image.as_deref())?;
        let drawn = shapes.overlay(g).or_else(wrong("invalid-geometry"))?;
        if drawn.frame != IMAGE_FRAME {
            return error(
                "wrong-coordinate-frame",
                format!(
                    "the geometry is in frame `{}`; annotations are in the pixels of their \
                     image (`{IMAGE_FRAME}`), so map it there first",
                    drawn.frame
                ),
            );
        }
    } else if a.image.is_some() {
        raster(sample, a.image.as_deref())?;
    }
    for (id, value) in &a.attributes {
        let Some(field) = class.attributes.iter().find(|f| &f.id == id) else {
            return error(
                "unknown-attribute",
                format!("class `{}` has no attribute `{id}`", class.id),
            );
        };
        field.check(value).or_else(wrong("invalid-attribute"))?;
    }
    if a.score.is_some_and(|s| !s.is_finite()) {
        return error("invalid-annotation", "a score is a number");
    }
    if let Some(m) = &a.measurement {
        check_measurement(m)?;
    }
    if a.text.as_ref().is_some_and(|t| t.text.len() > MAX_TEXT) {
        return error(
            "invalid-annotation",
            format!("a transcription has at most {MAX_TEXT} bytes"),
        );
    }
    Ok(())
}

fn check_measurement(m: &MeasurementReference) -> Result<()> {
    let numbers = [m.nominal, m.lower, m.upper, m.value, m.uncertainty];
    if numbers.iter().flatten().any(|v| !v.is_finite()) {
        return error("invalid-measurement", "a measurement's numbers are finite");
    }
    if m.uncertainty.is_some_and(|u| u < 0.0) {
        return error("invalid-measurement", "an uncertainty is not negative");
    }
    if let (Some(a), Some(b)) = (m.lower, m.upper) {
        if a > b {
            return error("invalid-measurement", "the tolerance interval is reversed");
        }
    }
    if m.quantity.trim().is_empty() || m.unit.trim().is_empty() {
        return error(
            "invalid-measurement",
            "say what is measured and in which unit",
        );
    }
    Ok(())
}

/// Gives the points of landmarks the names of the class's skeleton.
fn name_landmarks(geometry: &mut Geometry, class: &ClassDefinition) {
    let (Some(skeleton), LANDMARKS) = (&class.skeleton, geometry.ty.as_str()) else {
        return;
    };
    let Literal::Map(fields) = &mut geometry.value else {
        return;
    };
    if let Some(Literal::List(points)) = fields.get_mut("points") {
        for (point, named) in points.iter_mut().zip(&skeleton.points) {
            if let Literal::Map(p) = point {
                p.insert("name".into(), Literal::String(named.id.clone()));
            }
        }
    }
}

struct Change<'a> {
    tx: &'a mut Transaction,
    shapes: Shapes<'a>,
    watch: &'a Watch<'a>,
}

impl Change<'_> {
    fn chosen(&self, selection: &Selection) -> Result<Vec<SampleId>> {
        match selection {
            Selection::Samples(ids) => Ok(ids.clone()),
            Selection::Found { query } => {
                let mut ids = self.tx.draft.select(query, self.watch)?;
                // Samples an earlier part of the batch removed.
                ids.retain(|id| {
                    id.number()
                        .is_none_or(|n| !matches!(self.tx.samples.get(&n), Some(None)))
                });
                Ok(ids)
            }
        }
    }

    /// Changes every chosen sample.
    fn each(
        &mut self,
        selection: &Selection,
        mut change: impl FnMut(&mut Sample) -> Result<()>,
    ) -> Result<usize> {
        let ids = self.chosen(selection)?;
        let total = ids.len() as u64;
        for (i, id) in ids.iter().enumerate() {
            if i % 256 == 0 {
                self.watch.step(i as u64, total)?;
            }
            change(self.tx.sample(id)?)?;
        }
        Ok(ids.len())
    }

    fn class(&self, id: &str) -> Result<&ClassDefinition> {
        self.tx.header.schema.class(id).ok_or_else(|| {
            DataError::new("unknown-class", format!("the dataset has no class `{id}`"))
        })
    }

    fn add(&mut self, sample: &SampleId, new: NewAnnotation) -> Result<AnnotationId> {
        let by = self.tx.by.clone();
        let at = self.tx.at.clone();
        let class = self.class(&new.class)?;
        if class.retired {
            return error(
                "class-retired",
                format!("class `{}` is no longer used for new annotations", class.id),
            );
        }
        let mut geometry = new.geometry;
        if let Some(g) = &mut geometry {
            // As its type writes it: defaults filled in, limits checked.
            let value = self.shapes.value(g).or_else(wrong("invalid-geometry"))?;
            *g = self
                .shapes
                .geometry(&value)
                .or_else(wrong("invalid-geometry"))?;
        }
        let mut source = new.source.unwrap_or_default();
        if by.agent && !source.proposes() {
            source = Source::Model;
        }
        let annotation = Annotation {
            id: self.tx.annotation_id(),
            revision: 1,
            image: new.image,
            class: new.class,
            geometry,
            attributes: new.attributes,
            text: new.text,
            measurement: new.measurement,
            source,
            state: if source.proposes() {
                ReviewState::Proposed
            } else {
                ReviewState::InProgress
            },
            score: new.score,
            difficult: new.difficult.unwrap_or(false),
            locked: false,
            author: by.name,
            created: at.clone(),
            modified: at,
            notes: Vec::new(),
            provenance: new.provenance,
        };
        let id = annotation.id.clone();
        let shapes = self.shapes;
        let schema = self.tx.header.schema.clone();
        let sample = self.tx.sample(sample)?;
        check_annotation(&annotation, sample, &schema, shapes)?;
        sample.annotations.push(annotation);
        Ok(id)
    }

    /// Changes annotations of a sample, raising their revision.
    fn annotations(
        &mut self,
        sample: &SampleId,
        ids: &[AnnotationId],
        mut change: impl FnMut(&mut Annotation, &Sample, Shapes<'_>) -> Result<()>,
    ) -> Result<()> {
        let (at, shapes) = (self.tx.at.clone(), self.shapes);
        let schema = self.tx.header.schema.clone();
        let before = self.tx.look(sample)?;
        let record = self.tx.sample(sample)?;
        for id in ids {
            let Some(i) = record.annotations.iter().position(|a| &a.id == id) else {
                return error(
                    "unknown-annotation",
                    format!("`{sample}` has no annotation `{id}`"),
                );
            };
            let mut changed = record.annotations[i].clone();
            change(&mut changed, &before, shapes)?;
            check_annotation(&changed, &before, &schema, shapes)?;
            if changed != record.annotations[i] {
                if record.annotations[i].locked && changed.locked {
                    return error(
                        "annotation-locked",
                        format!("annotation `{id}` is locked; unlock it first"),
                    );
                }
                changed.revision += 1;
                changed.modified = at.clone();
                record.annotations[i] = changed;
            }
        }
        Ok(())
    }

    fn mask_of(shapes: Shapes<'_>, a: &Annotation, size: (u32, u32)) -> Result<Mask> {
        match &a.geometry {
            Some(g) => shapes
                .mask(g, size.0, size.1)
                .or_else(wrong("invalid-geometry")),
            None => Mask::empty(size.0, size.1)
                .map_err(|e| DataError::new("invalid-geometry", e.to_string())),
        }
    }

    fn painted(shapes: Shapes<'_>, a: &Annotation, mask: &Mask) -> Result<Geometry> {
        // A type of the annotation's own that can be painted stays.
        let own = a
            .geometry
            .as_ref()
            .map(|g| g.ty.clone())
            .filter(|ty| shapes.registry().overlay(ty).is_some_and(|o| o.paints()));
        let Some(ty) = own.or_else(|| shapes.paintable()) else {
            return error(
                "no-mask-type",
                "no registered type can hold a mask; load the standard library",
            );
        };
        shapes
            .painted(&ty, IMAGE_FRAME, mask)
            .or_else(wrong("invalid-geometry"))
    }

    fn mask_error(e: ov_core::MaskError) -> DataError {
        DataError::new("invalid-geometry", e.to_string())
    }

    fn change(
        &mut self,
        sample: &SampleId,
        ids: &[AnnotationId],
        change: &AnnotationChange,
    ) -> Result<()> {
        use AnnotationChange as C;
        let mut taken: Option<(Mask, Option<String>)> = None;
        self.annotations(sample, ids, |a, sample, shapes| {
            let before = a.clone();
            let geometry = |a: &Annotation| {
                a.geometry.clone().ok_or_else(|| {
                    DataError::new(
                        "invalid-geometry",
                        format!("annotation `{}` has no geometry", a.id),
                    )
                })
            };
            let store =
                |value: &ov_core::Value| shapes.geometry(value).or_else(wrong("invalid-geometry"));
            match change {
                C::Class { class } => a.class.clone_from(class),
                C::Attribute { attribute, value } => match value {
                    Some(v) => {
                        a.attributes.insert(attribute.clone(), v.clone());
                    }
                    None => {
                        a.attributes.remove(attribute);
                    }
                },
                C::Geometry { geometry } => {
                    a.geometry = match geometry {
                        Some(g) => {
                            Some(store(&shapes.value(g).or_else(wrong("invalid-geometry"))?)?)
                        }
                        None => None,
                    };
                }
                C::Text { text } => a.text.clone_from(text),
                C::Measurement { measurement } => {
                    a.measurement = measurement.as_deref().cloned();
                }
                C::Difficult { difficult } => a.difficult = *difficult,
                C::Locked { locked } => a.locked = *locked,
                C::Handle { handle, to } => {
                    let value = shapes
                        .value(&geometry(a)?)
                        .or_else(wrong("invalid-geometry"))?;
                    let moved = shapes
                        .registry()
                        .move_handle(&value, handle, to[0], to[1])
                        .or_else(wrong("invalid-geometry"))?;
                    a.geometry = Some(store(&moved)?);
                }
                C::RemoveVertex { handle } => {
                    let value = shapes
                        .value(&geometry(a)?)
                        .or_else(wrong("invalid-geometry"))?;
                    let left = shapes
                        .registry()
                        .remove_handle(&value, handle)
                        .or_else(wrong("invalid-geometry"))?;
                    a.geometry = Some(store(&left)?);
                }
                C::Transform { matrix } => {
                    let map = plane_map(*matrix)
                        .map_err(|e| DataError::new("invalid-geometry", e.to_string()))?;
                    let size = raster(sample, a.image.as_deref())?;
                    a.geometry = Some(
                        shapes
                            .mapped(&geometry(a)?, &map, Some(size))
                            .or_else(wrong("invalid-geometry"))?,
                    );
                }
                C::Paint {
                    path,
                    radius,
                    erase,
                    exclusive,
                } => {
                    let size = raster(sample, a.image.as_deref())?;
                    let stroke = Mask::from_stroke(size.0, size.1, path, *radius)
                        .map_err(Self::mask_error)?;
                    let op = if *erase {
                        MaskOp::Difference
                    } else {
                        MaskOp::Union
                    };
                    let mask = Self::mask_of(shapes, a, size)?
                        .combine(&stroke, op)
                        .map_err(Self::mask_error)?;
                    a.geometry = Some(Self::painted(shapes, a, &mask)?);
                    if *exclusive && !*erase {
                        taken = Some((stroke, a.image.clone()));
                    }
                }
                C::Flood { at } => {
                    let size = raster(sample, a.image.as_deref())?;
                    let inside = at[0] >= 0.0
                        && at[1] >= 0.0
                        && at[0] < f64::from(size.0)
                        && at[1] < f64::from(size.1);
                    if !inside {
                        return error("invalid-geometry", "the position is outside the image");
                    }
                    let (x, y) = (at[0] as u32, at[1] as u32);
                    let mask = Self::mask_of(shapes, a, size)?;
                    let op = if mask.contains(x, y) {
                        MaskOp::Difference
                    } else {
                        MaskOp::Union
                    };
                    let mask = mask
                        .combine(&mask.connected(x, y), op)
                        .map_err(Self::mask_error)?;
                    a.geometry = Some(Self::painted(shapes, a, &mask)?);
                }
                C::FillHoles | C::ToMask => {
                    let size = raster(sample, a.image.as_deref())?;
                    geometry(a)?;
                    let mask = Self::mask_of(shapes, a, size)?;
                    if matches!(change, C::ToMask) {
                        if mask.is_empty() {
                            return error(
                                "invalid-geometry",
                                format!("annotation `{}` covers no pixel", a.id),
                            );
                        }
                        a.geometry = Some(Self::painted(shapes, a, &mask)?);
                    } else {
                        a.geometry = Some(Self::painted(shapes, a, &mask.filled())?);
                    }
                }
                C::Combine { with, operation } => {
                    let size = raster(sample, a.image.as_deref())?;
                    let mut mask = Self::mask_of(shapes, a, size)?;
                    for id in with {
                        let other = sample
                            .annotation(id)
                            .filter(|o| o.image == a.image)
                            .ok_or_else(|| {
                                DataError::new(
                                    "unknown-annotation",
                                    format!("there is no annotation `{id}` on the same image"),
                                )
                            })?;
                        let op = match operation {
                            MaskOperation::Union => MaskOp::Union,
                            MaskOperation::Intersection => MaskOp::Intersection,
                            MaskOperation::Difference => MaskOp::Difference,
                        };
                        mask = mask
                            .combine(&Self::mask_of(shapes, other, size)?, op)
                            .map_err(Self::mask_error)?;
                    }
                    a.geometry = Some(Self::painted(shapes, a, &mask)?);
                }
            }
            note_correction(&before, a);
            Ok(())
        })?;
        match taken {
            Some((stroke, image)) => self.take_from_others(sample, ids, &stroke, image.as_deref()),
            None => Ok(()),
        }
    }

    /// Removes pixels from the other areas of an image, so that every pixel
    /// has one class.
    fn take_from_others(
        &mut self,
        sample: &SampleId,
        but: &[AnnotationId],
        stroke: &Mask,
        image: Option<&str>,
    ) -> Result<()> {
        let schema = &self.tx.header.schema;
        let others: Vec<AnnotationId> = self
            .tx
            .look(sample)?
            .annotations
            .iter()
            .filter(|a| {
                !but.contains(&a.id)
                    && a.image.as_deref() == image
                    && a.geometry.is_some()
                    && a.state != ReviewState::Rejected
                    && schema
                        .class(&a.class)
                        .is_some_and(|c| c.role == ClassRole::Region)
            })
            .map(|a| a.id.clone())
            .collect();
        self.annotations(sample, &others, |a, _, shapes| {
            let size = (stroke.width(), stroke.height());
            let mask = Self::mask_of(shapes, a, size)?;
            let shared = mask.intersection_area(stroke).map_err(Self::mask_error)?;
            if shared > 0 {
                let left = mask
                    .combine(stroke, MaskOp::Difference)
                    .map_err(Self::mask_error)?;
                a.geometry = Some(Self::painted(shapes, a, &left)?);
            }
            Ok(())
        })
    }

    fn review(
        &mut self,
        sample: &SampleId,
        ids: &[AnnotationId],
        state: ReviewState,
        note: &str,
    ) -> Result<()> {
        if note.len() > MAX_TEXT {
            return error("invalid-text", "the note is too long");
        }
        let (at, by) = (self.tx.at.clone(), self.tx.by.name.clone());
        self.annotations(sample, ids, |a, _, _| {
            if a.state != state || !note.is_empty() {
                a.state = state;
                a.notes.push(ReviewNote {
                    at: at.clone(),
                    by: by.clone(),
                    state,
                    text: note.to_owned(),
                });
            }
            Ok(())
        })
    }

    fn set_schema(
        &mut self,
        schema: &AnnotationSchema,
        migrate: &BTreeMap<String, ClassMigration>,
    ) -> Result<()> {
        if let Some(problem) = schema.problem() {
            return error("invalid-schema", problem);
        }
        for class in &schema.classes {
            for ty in &class.types {
                if !self.shapes.is_geometry(ty) {
                    return error(
                        "invalid-schema",
                        format!(
                            "class `{}`: `{ty}` is not a type annotations can have",
                            class.id
                        ),
                    );
                }
            }
        }
        for (from, migration) in migrate {
            if let ClassMigration::Become { class } = migration {
                if schema.class(class).is_none() {
                    return error(
                        "invalid-schema",
                        format!("`{from}` cannot become `{class}`: there is no such class"),
                    );
                }
            }
        }
        // Samples with annotations that the new schema does not fit.
        let mut lost: BTreeMap<String, u64> = BTreeMap::new();
        let mut affected = Vec::new();
        self.tx.draft.for_each_row(self.watch, |row| {
            let mut hit = false;
            for a in &row.annotations {
                if schema.class(&a.class).is_none() || migrate.contains_key(&a.class) {
                    hit = true;
                    if !migrate.contains_key(&a.class) {
                        *lost.entry(a.class.clone()).or_default() += 1;
                    }
                }
            }
            if hit {
                affected.push(row.id.clone());
            }
            Ok(())
        })?;
        if !lost.is_empty() {
            let list: Vec<String> = lost
                .iter()
                .map(|(class, n)| format!("`{class}` ({n})"))
                .collect();
            return error(
                "class-in-use",
                format!(
                    "annotations have classes the new schema does not: {}. Say for each what \
                     becomes of them: another class, or deletion",
                    list.join(", ")
                ),
            );
        }
        let version = self.tx.header.schema.version.max(schema.version) + 1;
        let same = {
            let mut a = schema.clone();
            a.version = self.tx.header.schema.version;
            a == self.tx.header.schema
        };
        if !same {
            self.tx.header.schema = schema.clone();
            self.tx.header.schema.version = version;
        }
        for id in affected {
            let sample = self.tx.sample(&id)?;
            sample
                .annotations
                .retain(|a| !matches!(migrate.get(&a.class), Some(ClassMigration::Delete)));
            for a in &mut sample.annotations {
                if let Some(ClassMigration::Become { class }) = migrate.get(&a.class) {
                    a.class.clone_from(class);
                    a.revision += 1;
                }
            }
            let sample = self.tx.look(&id)?;
            for a in &sample.annotations {
                check_annotation(a, &sample, schema, self.shapes)?;
            }
        }
        Ok(())
    }

    fn set_fields(&mut self, fields: &[MetadataField], drop: &BTreeSet<String>) -> Result<()> {
        let mut ids = BTreeSet::new();
        for field in fields {
            if let Some(problem) = field.problem() {
                return error("invalid-field", problem);
            }
            if !ids.insert(field.id.as_str()) {
                return error(
                    "invalid-field",
                    format!("field `{}` is defined twice", field.id),
                );
            }
        }
        let mut problems: BTreeMap<String, (u64, String)> = BTreeMap::new();
        let mut affected = Vec::new();
        self.tx.draft.for_each_row(self.watch, |row| {
            for (id, value) in &row.metadata {
                let problem = match fields.iter().find(|f| &f.id == id) {
                    Some(field) => field.check(value).err(),
                    None if drop.contains(id) => {
                        affected.push(row.id.clone());
                        None
                    }
                    None => Some(format!(
                        "samples have values of `{id}`, which is not a field any more; name it \
                         among the fields to drop if its values may go"
                    )),
                };
                if let Some(problem) = problem {
                    problems.entry(id.clone()).or_insert((0, problem)).0 += 1;
                }
            }
            Ok(())
        })?;
        if let Some((_, (n, problem))) = problems.first_key_value() {
            return error(
                "field-in-use",
                format!("{problem} ({})", plural(*n as usize, "sample")),
            );
        }
        self.tx.header.fields = fields.to_vec();
        affected.dedup();
        for id in affected {
            self.tx
                .sample(&id)?
                .metadata
                .retain(|field, _| !drop.contains(field));
        }
        Ok(())
    }

    fn partition(&mut self, id: &str) -> Result<&mut Partition> {
        self.tx
            .header
            .partitions
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| {
                DataError::new(
                    "unknown-partition",
                    format!("the dataset has no partition `{id}`"),
                )
            })
    }

    /// Carries out one edit and says what it did.
    fn run(&mut self, edit: &DataEdit, depth: u32) -> Result<String> {
        Ok(match edit {
            DataEdit::Describe {
                name,
                description,
                license,
                owner,
                source,
                attribution,
            } => {
                if name.as_ref().is_some_and(|n| n.trim().is_empty()) {
                    return error("invalid-name", "a dataset needs a name");
                }
                let header = &mut self.tx.header;
                for (place, text) in [
                    (&mut header.name, name),
                    (&mut header.description, description),
                    (&mut header.license, license),
                    (&mut header.owner, owner),
                    (&mut header.source, source),
                    (&mut header.attribution, attribution),
                ] {
                    if let Some(text) = text {
                        text.trim().clone_into(place);
                    }
                }
                "describe the dataset".into()
            }
            DataEdit::SetSchema { schema, migrate } => {
                self.set_schema(schema, migrate)?;
                "change the classes".into()
            }
            DataEdit::SetFields { fields, drop } => {
                self.set_fields(fields, drop)?;
                "change the metadata fields".into()
            }
            DataEdit::DefinePartition { partition } => {
                if !valid_id(&partition.id) || partition.name.trim().is_empty() {
                    return error(
                        "invalid-partition",
                        "a partition needs an id (lower-case letters, digits, `_`, `-`) and a \
                         name",
                    );
                }
                match self.partition(&partition.id) {
                    Ok(p) => {
                        if p.locked && p.role != partition.role {
                            return locked(&partition.id);
                        }
                        p.name.clone_from(&partition.name);
                        p.role = partition.role;
                        p.description.clone_from(&partition.description);
                    }
                    Err(_) => self.tx.header.partitions.push(Partition {
                        locked: false,
                        locks: Vec::new(),
                        uses: Vec::new(),
                        ..partition.clone()
                    }),
                }
                format!("define partition {}", partition.name)
            }
            DataEdit::RemovePartition { partition } => {
                if self.partition(partition)?.locked {
                    return locked(partition);
                }
                let used = self
                    .tx
                    .draft
                    .select(
                        &crate::query::Condition::partition(partition).into(),
                        self.watch,
                    )?
                    .len();
                if used > 0 {
                    return error(
                        "partition-in-use",
                        format!("{} are in `{partition}`", plural(used, "sample")),
                    );
                }
                self.tx.header.partitions.retain(|p| &p.id != partition);
                format!("remove partition {partition}")
            }
            DataEdit::LockPartition {
                partition,
                locked,
                reason,
            } => {
                if self.tx.by.agent && !locked {
                    return error(
                        "person-required",
                        "only a person unlocks a partition; tell them why you need it",
                    );
                }
                if reason.trim().is_empty() {
                    return error("reason-required", "say why");
                }
                let change = LockChange {
                    at: self.tx.at.clone(),
                    by: self.tx.by.name.clone(),
                    locked: *locked,
                    reason: reason.trim().to_owned(),
                };
                let p = self.partition(partition)?;
                if p.locked != *locked {
                    p.locked = *locked;
                    p.locks.push(change);
                }
                format!(
                    "{} partition {partition}",
                    if *locked { "lock" } else { "unlock" }
                )
            }
            DataEdit::SaveView { view } => {
                if !valid_id(&view.id) || view.name.trim().is_empty() {
                    return error("invalid-name", "a view needs an id and a name");
                }
                view.query.check()?;
                let views = &mut self.tx.header.views;
                match views.iter_mut().find(|v| v.id == view.id) {
                    Some(v) => v.clone_from(view),
                    None => views.push(view.clone()),
                }
                format!("save view {}", view.name)
            }
            DataEdit::RemoveView { view } => {
                let views = &mut self.tx.header.views;
                let before = views.len();
                views.retain(|v| &v.id != view);
                if views.len() == before {
                    return error("unknown-view", format!("there is no view `{view}`"));
                }
                format!("remove view {view}")
            }
            DataEdit::MarkRepeats { samples } => {
                for id in samples {
                    self.tx.look(id)?;
                }
                let mut group: BTreeSet<SampleId> = samples.iter().cloned().collect();
                if group.len() < 2 {
                    return error("invalid-selection", "name at least two samples");
                }
                let repeats = &mut self.tx.header.repeats;
                repeats.retain(|r| {
                    let joined = r.iter().any(|id| group.contains(id));
                    if joined {
                        group.extend(r.iter().cloned());
                    }
                    !joined
                });
                repeats.push(group.into_iter().collect());
                format!("mark {} as repeated shots", plural(samples.len(), "sample"))
            }
            DataEdit::Rename { sample, name } => {
                if name.trim().is_empty() || name.len() > MAX_TEXT {
                    return error("invalid-name", "a sample needs a name");
                }
                name.trim().clone_into(&mut self.tx.sample(sample)?.name);
                format!("rename {sample}")
            }
            DataEdit::RemoveSamples { samples } => {
                let ids = self.chosen(samples)?;
                for id in &ids {
                    self.tx.remove(id)?;
                }
                format!("remove {}", plural(ids.len(), "sample"))
            }
            DataEdit::SetField {
                samples,
                field,
                value,
            } => {
                let Some(definition) = self.tx.header.field(field).cloned() else {
                    return error(
                        "unknown-field",
                        format!("the dataset has no metadata field `{field}`"),
                    );
                };
                if let Some(v) = value {
                    definition.check(v).or_else(wrong("invalid-value"))?;
                }
                let n = self.each(samples, |s| {
                    match value {
                        Some(v) => {
                            s.metadata.insert(field.clone(), v.clone());
                        }
                        None => {
                            s.metadata.remove(field);
                        }
                    }
                    Ok(())
                })?;
                format!("set {} of {}", definition.name, plural(n, "sample"))
            }
            DataEdit::Tag {
                samples,
                add,
                remove,
            } => {
                if let Some(tag) = add
                    .iter()
                    .find(|t| t.trim().is_empty() || t.len() > MAX_TAG || t.trim() != *t)
                {
                    return error(
                        "invalid-tag",
                        format!("`{tag}` is not a tag: 1 to {MAX_TAG} bytes, no outer spaces"),
                    );
                }
                let n = self.each(samples, |s| {
                    s.tags.extend(add.iter().cloned());
                    s.tags.retain(|t| !remove.contains(t));
                    Ok(())
                })?;
                format!("tag {}", plural(n, "sample"))
            }
            DataEdit::SetPartition { samples, partition } => {
                if let Some(id) = partition {
                    self.partition(id)?;
                }
                let n = self.each(samples, |s| {
                    s.partition.clone_from(partition);
                    Ok(())
                })?;
                match partition {
                    Some(p) => format!("assign {} to {p}", plural(n, "sample")),
                    None => format!("take {} out of their partition", plural(n, "sample")),
                }
            }
            DataEdit::SetGroup { samples, group } => {
                if group.as_ref().is_some_and(|g| g.trim().is_empty()) {
                    return error("invalid-name", "a group needs a name");
                }
                let n = self.each(samples, |s| {
                    s.group.clone_from(group);
                    Ok(())
                })?;
                format!("set the part of {}", plural(n, "sample"))
            }
            DataEdit::SetCalibration {
                samples,
                image,
                calibration,
            } => {
                if calibration.as_ref().is_some_and(|c| c.checksum.is_none()) {
                    return error(
                        "invalid-checksum",
                        "a calibration is named by its checksum; its path may come to mean another",
                    );
                }
                let n = self.each(samples, |s| {
                    let mut found = false;
                    for i in &mut s.images {
                        if image.as_ref().is_none_or(|role| *role == i.role) {
                            i.calibration.clone_from(calibration);
                            found = true;
                        }
                    }
                    if !found {
                        return error(
                            "invalid-image-reference",
                            format!("sample `{}` has no such image", s.id),
                        );
                    }
                    Ok(())
                })?;
                match calibration {
                    Some(c) => format!("say that {} used `{}`", plural(n, "sample"), c.name),
                    None => format!("take the calibration off {}", plural(n, "sample")),
                }
            }
            DataEdit::SetState { samples, state } => {
                let n = self.each(samples, |s| {
                    s.state = *state;
                    Ok(())
                })?;
                format!("set the review of {}", plural(n, "sample"))
            }
            DataEdit::Label {
                samples,
                class,
                present,
            } => {
                let definition = self.class(class)?;
                if definition.role != ClassRole::Label {
                    return error(
                        "geometry-not-allowed",
                        format!("`{class}` is not a label; draw it"),
                    );
                }
                let name = definition.name.clone();
                let single = self.tx.header.schema.single_label;
                let labels: BTreeSet<String> = self
                    .tx
                    .header
                    .schema
                    .labels()
                    .map(|c| c.id.clone())
                    .collect();
                let ids = self.chosen(samples)?;
                for id in &ids {
                    let sample = self.tx.look(id)?;
                    let live = |a: &Annotation| a.state != ReviewState::Rejected;
                    let had = sample
                        .annotations
                        .iter()
                        .any(|a| &a.class == class && a.is_truth());
                    let goes = |a: &Annotation| {
                        live(a)
                            && if *present {
                                single && labels.contains(&a.class) && &a.class != class
                            } else {
                                &a.class == class
                            }
                    };
                    if let Some(a) = sample.annotations.iter().find(|a| goes(a) && a.locked) {
                        return error(
                            "annotation-locked",
                            format!("annotation `{}` of `{id}` is locked", a.id),
                        );
                    }
                    if sample.annotations.iter().any(goes) {
                        self.tx.sample(id)?.annotations.retain(|a| !goes(a));
                    }
                    // What a person labels as was proposed confirms it.
                    let proposed: Vec<AnnotationId> = (sample.annotations.iter())
                        .filter(|a| &a.class == class && live(a) && a.source.proposes())
                        .map(|a| a.id.clone())
                        .collect();
                    if *present && !had && !proposed.is_empty() && !self.tx.by.agent {
                        self.review(id, &proposed, ReviewState::Accepted, "")?;
                    } else if *present && !had {
                        self.add(
                            id,
                            NewAnnotation {
                                class: class.clone(),
                                ..NewAnnotation::default()
                            },
                        )?;
                    }
                }
                let n = plural(ids.len(), "sample");
                if *present {
                    format!("label {n} {name}")
                } else {
                    format!("take label {name} off {n}")
                }
            }
            DataEdit::Annotate {
                sample,
                annotations,
            } => {
                for new in annotations {
                    self.add(sample, new.clone())?;
                }
                format!(
                    "add {} to {sample}",
                    plural(annotations.len(), "annotation")
                )
            }
            DataEdit::Draw {
                sample,
                class,
                ty,
                points,
                image,
            } => {
                let value = self
                    .shapes
                    .registry()
                    .create_value(ty, IMAGE_FRAME, points)
                    .or_else(wrong("invalid-geometry"))?;
                let mut geometry = self
                    .shapes
                    .geometry(&value)
                    .or_else(wrong("invalid-geometry"))?;
                name_landmarks(&mut geometry, self.class(class)?);
                self.add(
                    sample,
                    NewAnnotation {
                        class: class.clone(),
                        image: image.clone(),
                        geometry: Some(geometry),
                        ..NewAnnotation::default()
                    },
                )?;
                format!("draw {class} on {sample}")
            }
            DataEdit::DrawMask {
                sample,
                class,
                path,
                radius,
                exclusive,
                image,
            } => {
                let record = self.tx.look(sample)?;
                let size = raster(&record, image.as_deref())?;
                let stroke =
                    Mask::from_stroke(size.0, size.1, path, *radius).map_err(Self::mask_error)?;
                if stroke.is_empty() {
                    return error("invalid-geometry", "the stroke touches no pixel");
                }
                let geometry = Self::painted(self.shapes, &Annotation::default(), &stroke)?;
                let id = self.add(
                    sample,
                    NewAnnotation {
                        class: class.clone(),
                        image: image.clone(),
                        geometry: Some(geometry),
                        ..NewAnnotation::default()
                    },
                )?;
                if *exclusive {
                    self.take_from_others(sample, &[id], &stroke, image.as_deref())?;
                }
                format!("paint {class} on {sample}")
            }
            DataEdit::Change {
                sample,
                annotations,
                change,
            } => {
                self.change(sample, annotations, change)?;
                format!(
                    "{} {} of {sample}",
                    change.verb(),
                    plural(annotations.len(), "annotation")
                )
            }
            DataEdit::RemoveAnnotations {
                sample,
                annotations,
            } => {
                let record = self.tx.look(sample)?;
                for id in annotations {
                    match record.annotation(id) {
                        Some(a) if a.locked => {
                            return error(
                                "annotation-locked",
                                format!("annotation `{id}` is locked; unlock it first"),
                            );
                        }
                        Some(_) => {}
                        None => {
                            return error(
                                "unknown-annotation",
                                format!("`{sample}` has no annotation `{id}`"),
                            );
                        }
                    }
                }
                self.tx
                    .sample(sample)?
                    .annotations
                    .retain(|a| !annotations.contains(&a.id));
                format!(
                    "delete {} of {sample}",
                    plural(annotations.len(), "annotation")
                )
            }
            DataEdit::Copy {
                sample,
                annotations,
                to,
                offset,
            } => {
                let from = self.tx.look(sample)?;
                let target = self.tx.look(to)?;
                let map = plane_map([1., 0., offset[0], 0., 1., offset[1], 0., 0., 1.])
                    .map_err(|e| DataError::new("invalid-geometry", e.to_string()))?;
                for id in annotations {
                    let Some(a) = from.annotation(id) else {
                        return error(
                            "unknown-annotation",
                            format!("`{sample}` has no annotation `{id}`"),
                        );
                    };
                    let size = raster(&target, a.image.as_deref())?;
                    let geometry = match &a.geometry {
                        Some(g) => Some(
                            self.shapes
                                .mapped(g, &map, Some(size))
                                .or_else(wrong("invalid-geometry"))?,
                        ),
                        None => None,
                    };
                    self.add(
                        to,
                        NewAnnotation {
                            class: a.class.clone(),
                            image: a.image.clone(),
                            geometry,
                            attributes: a.attributes.clone(),
                            text: a.text.clone(),
                            measurement: a.measurement.clone(),
                            difficult: Some(a.difficult),
                            // A person copying a proposal does not check it.
                            source: a.source.proposes().then_some(a.source),
                            score: a.score,
                            provenance: a.provenance.clone(),
                        },
                    )?;
                }
                format!("copy {} to {to}", plural(annotations.len(), "annotation"))
            }
            DataEdit::Review {
                sample,
                annotations,
                state,
                note,
            } => {
                self.review(sample, annotations, *state, note)?;
                format!(
                    "{} {} of {sample}",
                    state_verb(*state),
                    plural(annotations.len(), "annotation")
                )
            }
            DataEdit::ReviewProposals {
                samples,
                class,
                source,
                minimum_score,
                maximum_score,
                state,
                note,
            } => {
                let mut count = 0;
                for id in self.chosen(samples)? {
                    let chosen: Vec<AnnotationId> = self
                        .tx
                        .look(&id)?
                        .annotations
                        .iter()
                        .filter(|a| {
                            a.state == ReviewState::Proposed
                                && class.as_ref().is_none_or(|c| c == &a.class)
                                && source.is_none_or(|s| s == a.source)
                                // Without a score, a limit is not met.
                                && minimum_score.is_none_or(|m| a.score.is_some_and(|s| s >= m))
                                && maximum_score.is_none_or(|m| a.score.is_some_and(|s| s <= m))
                        })
                        .map(|a| a.id.clone())
                        .collect();
                    count += chosen.len();
                    if !chosen.is_empty() {
                        self.review(&id, &chosen, *state, note)?;
                    }
                }
                format!("{} {}", state_verb(*state), plural(count, "proposal"))
            }
            DataEdit::Batch { summary, edits } => {
                if depth > 0 {
                    return error("invalid-edit", "a batch does not contain batches");
                }
                if summary.trim().is_empty() {
                    return error("invalid-edit", "say what the batch does");
                }
                for edit in edits {
                    self.run(edit, depth + 1)?;
                }
                summary.trim().to_owned()
            }
        })
    }
}

impl AnnotationChange {
    fn verb(&self) -> &'static str {
        match self {
            AnnotationChange::Class { .. } => "change the class of",
            AnnotationChange::Attribute { .. } => "set an attribute of",
            AnnotationChange::Text { .. } => "transcribe",
            AnnotationChange::Measurement { .. } => "set the measurement of",
            AnnotationChange::Difficult { .. } => "mark the difficulty of",
            AnnotationChange::Locked { locked: true } => "lock",
            AnnotationChange::Locked { locked: false } => "unlock",
            AnnotationChange::Paint { erase: true, .. } => "erase from",
            AnnotationChange::Paint { .. } => "paint on",
            AnnotationChange::Flood { .. } | AnnotationChange::FillHoles => "fill",
            AnnotationChange::ToMask => "make a mask of",
            AnnotationChange::Combine { .. } => "combine masks of",
            AnnotationChange::Geometry { .. }
            | AnnotationChange::Handle { .. }
            | AnnotationChange::RemoveVertex { .. }
            | AnnotationChange::Transform { .. } => "reshape",
        }
    }
}

fn state_verb(state: ReviewState) -> &'static str {
    match state {
        ReviewState::Proposed => "make proposals of",
        ReviewState::InProgress => "reopen",
        ReviewState::AwaitingReview => "submit",
        ReviewState::Accepted => "accept",
        ReviewState::Rejected => "reject",
        ReviewState::NeedsCorrection => "send back",
    }
}

/// Keeps what was proposed once a person changes it, and takes the
/// annotation back to work.
fn note_correction(before: &Annotation, after: &mut Annotation) {
    let reshaped = match (&before.geometry, &after.geometry) {
        (Some(before), Some(after)) => !before.same_as(after),
        (before, after) => before != after,
    };
    let renamed = before.class != after.class;
    if !reshaped && !renamed {
        return;
    }
    if before.source.proposes() {
        let provenance = after.provenance.get_or_insert_default();
        if reshaped && provenance.proposed.is_none() {
            provenance.proposed.clone_from(&before.geometry);
        }
        if renamed {
            provenance
                .configuration
                .entry("proposed_class".into())
                .or_insert_with(|| before.class.clone().into());
        }
    }
    if matches!(
        after.state,
        ReviewState::Proposed | ReviewState::NeedsCorrection
    ) {
        after.state = ReviewState::InProgress;
    }
}

fn locked<T>(partition: &str) -> Result<T> {
    error(
        "partition-locked",
        format!(
            "partition `{partition}` is locked: its samples stay as they are until a person \
             unlocks it, which is recorded"
        ),
    )
}

/// The rules that hold for every change of samples.
pub(crate) fn guard(
    before: Option<&Sample>,
    after: Option<&Sample>,
    partitions: &[Partition],
    by: &Author,
) -> Result<()> {
    for id in [before, after]
        .into_iter()
        .flatten()
        .filter_map(|s| s.partition.as_deref())
    {
        if partitions.iter().any(|p| p.locked && p.id == id) {
            return locked(id);
        }
    }
    if !by.agent {
        return Ok(());
    }
    let trusted = |a: &Annotation| a.is_truth() || a.locked;
    let person = |what: &str| {
        error(
            "person-required",
            format!("{what} is for a person to decide; propose it instead"),
        )
    };
    for a in before
        .iter()
        .flat_map(|s| &s.annotations)
        .filter(|a| trusted(a))
    {
        if after.and_then(|s| s.annotation(&a.id)) != Some(a) {
            return person(&format!("changing the confirmed annotation `{}`", a.id));
        }
    }
    for a in after
        .iter()
        .flat_map(|s| &s.annotations)
        .filter(|a| trusted(a))
    {
        let known = before
            .and_then(|s| s.annotation(&a.id))
            .is_some_and(trusted);
        // What an import read from a file is what the file says.
        if !known && a.source != Source::Import {
            return person("confirming an annotation");
        }
    }
    let confirmed = |s: Option<&Sample>| s.and_then(|s| s.state) == Some(ReviewState::Accepted);
    if confirmed(after) != confirmed(before) {
        return person("accepting a sample, or taking that back,");
    }
    Ok(())
}

impl Transaction {
    /// Checks every changed sample against the rules that always hold.
    pub(crate) fn check(&self) -> Result<()> {
        let partitions = &self.draft.header().partitions;
        for (n, after) in &self.samples {
            let before = if *n < self.draft.header().next_sample {
                self.draft.find(*n)?
            } else {
                None
            };
            guard(before.as_deref(), after.as_ref(), partitions, &self.by)?;
            if let Some(p) = after.as_ref().and_then(|s| s.partition.as_deref()) {
                if self.header.partition(p).is_none() {
                    return error(
                        "unknown-partition",
                        format!("the dataset has no partition `{p}`"),
                    );
                }
            }
        }
        Ok(())
    }
}

impl Dataset {
    fn transact(
        &self,
        edit: &DataEdit,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<(Transaction, String)> {
        let mut tx = self.begin(by);
        let registry = self.registry().clone();
        let summary = Change {
            tx: &mut tx,
            shapes: Shapes::new(&registry),
            watch,
        }
        .run(edit, 0)?;
        tx.check()?;
        Ok((tx, summary))
    }

    /// Carries out a change. With `revision`, only if the draft is still at
    /// that revision.
    pub fn apply(
        &mut self,
        edit: &DataEdit,
        by: &Author,
        revision: Option<u64>,
    ) -> Result<Applied> {
        unwatched(|watch| self.apply_watched(edit, by, revision, watch))
    }

    pub fn apply_watched(
        &mut self,
        edit: &DataEdit,
        by: &Author,
        revision: Option<u64>,
        watch: &Watch<'_>,
    ) -> Result<Applied> {
        self.expect(revision)?;
        let (tx, summary) = self.transact(edit, by, watch)?;
        self.commit(tx, summary)
    }

    /// What a change would do, without doing it: the same checks and the
    /// same errors.
    pub fn preview(&self, edit: &DataEdit, by: &Author) -> Result<Applied> {
        let (tx, summary) = unwatched(|watch| self.transact(edit, by, watch))?;
        Ok(Applied {
            revision: self.revision(),
            summary,
            samples: tx.samples.keys().map(|n| SampleId::numbered(*n)).collect(),
            annotations: tx.annotations,
        })
    }
}
