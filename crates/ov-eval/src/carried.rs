//! A shape of another picture on a sample: a proposal a person confirms.
//! Where it is from is checked here, not only in a window, and what was
//! known or assumed of the two pictures is written down with it.

use std::collections::BTreeMap;

use ov_core::Image;
use ov_core::data::Sample;
use ov_core::data::{AnnotationId, Geometry, Provenance, SampleId, Shapes, Source};
use ov_data::{Applied, DataEdit, NewAnnotation, Result, Snapshot, error};
use ov_session::{Assumption, Carry, PictureSpace, ShapeValue, carry_shape};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Where a shape was drawn.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShapeOrigin {
    /// As a person calls it: `load.image`, `sample s000004`.
    pub name: String,
    pub picture: PictureSpace,
    /// A sample of this dataset it is from: it must still show that picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sample: Option<SampleId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub annotation: Option<AnnotationId>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CarryRequest {
    pub sample: SampleId,
    /// The role of its image; the first one when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub image: Option<String>,
    pub class: String,
    pub shape: Geometry,
    pub from: ShapeOrigin,
    /// What to assume when nothing relates the pictures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub assume: Option<Assumption>,
    /// Make the proposal; otherwise only say what it would be.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub apply: bool,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Serialize)]
pub struct Carried {
    pub carry: Carry,
    pub applied: Option<Applied>,
}

fn pixels(snapshot: &Snapshot, sample: &Sample, role: Option<&str>) -> Result<Image> {
    match sample.image(role) {
        Some(image) => snapshot.reader().pixels(image),
        None => error("invalid-image-reference", "the sample has no such image"),
    }
}

/// What becomes of the shape, and the change that proposes it.
pub(crate) fn carried(
    draft: &Snapshot,
    shapes: Shapes<'_>,
    request: &CarryRequest,
) -> Result<(Carry, Option<DataEdit>)> {
    let CarryRequest { from, .. } = request;
    if let Some(id) = &from.sample {
        let sample = draft.get(id)?;
        let shown = PictureSpace::of(&pixels(draft, &sample, from.image.as_deref())?);
        if shown != from.picture {
            return error(
                "source-changed",
                format!("`{id}` does not show the picture the shape was drawn on"),
            );
        }
        if let Some(annotation) = &from.annotation {
            let known = sample.annotations.iter().find(|a| &a.id == annotation);
            let shape = known.and_then(|a| a.geometry.as_ref());
            if !shape.is_some_and(|shape| shape.same_as(&request.shape)) {
                return error(
                    "source-changed",
                    format!("annotation `{annotation}` of `{id}` is not this shape any more"),
                );
            }
        }
    } else if from.annotation.is_some() {
        return error(
            "source-changed",
            "an annotation is of a sample: name it, too",
        );
    }
    let sample = draft.get(&request.sample)?;
    let to = PictureSpace::of(&pixels(draft, &sample, request.image.as_deref())?);
    let shape = ShapeValue {
        ty: request.shape.ty.clone(),
        value: request.shape.value.clone(),
    };
    let carry = carry_shape(
        shapes.registry(),
        &shape,
        &from.picture,
        &to,
        request.assume,
    );
    let Some(made) = &carry.shape else {
        return match &carry.problem {
            Some(problem) if request.apply => error(&problem.code, problem.message.clone()),
            _ => Ok((carry, None)),
        };
    };
    let mut configuration: BTreeMap<String, Value> = BTreeMap::from([
        ("from".into(), json!(from.name)),
        ("picture".into(), json!(from.picture.source)),
        ("frame".into(), json!(from.picture.frame)),
        ("relation".into(), json!(carry.relation)),
    ]);
    if let Some(assumed) = carry.assumed {
        configuration.insert("assumed".into(), json!(assumed));
    }
    let annotation = NewAnnotation {
        class: request.class.clone(),
        image: request.image.clone(),
        geometry: Some(Geometry {
            ty: made.ty.clone(),
            value: made.value.clone(),
        }),
        source: Some(Source::Propagation),
        provenance: Some(Provenance {
            configuration,
            from_sample: from.sample.clone(),
            from_annotation: from.annotation.clone(),
            transformation: carry
                .pixels
                .map(|m| [m.a, m.b, m.tx, m.c, m.d, m.ty, 0.0, 0.0, 1.0]),
            ..Provenance::default()
        }),
        ..NewAnnotation::default()
    };
    let edit = DataEdit::Annotate {
        sample: request.sample.clone(),
        annotations: vec![annotation],
    };
    Ok((carry, Some(edit)))
}
