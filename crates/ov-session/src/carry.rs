//! A shape drawn on one picture, used on another: whether its positions mean
//! anything there, and what it is there. Two pictures of one size are not
//! therefore pictures of the same place, so the size alone never decides.
//! What is not known is named, with what a person may assume instead.

use ov_core::data::{Geometry, Shapes};
use ov_core::mapping::{MappingClass, MappingInfo, MatrixMapping};
use ov_core::{Affine2, DEFAULT_IMAGE_FRAME, Image, Registry, ShapeMap, Type};
use serde::{Deserialize, Serialize};

use crate::images::ImageInfo;
use crate::spatial::{
    ImageRelation, RelationKind, RelationProblem, ShapeValue, relate_pictures, unrelated,
};

/// Where the positions of a picture are, without the picture: light enough to
/// travel with a shape that was drawn on it.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PictureSpace {
    pub width: u32,
    pub height: u32,
    pub frame: String,
    /// Pixel coordinates to coordinates in `frame`.
    pub to_frame: Affine2,
    /// Pixel coordinates to pixel coordinates of the acquisition.
    pub to_source: Affine2,
    /// The acquisition the pixels came from, by its content (`Image::source`).
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub source: u64,
}

impl PictureSpace {
    pub fn of(image: &Image) -> Self {
        let spatial = image.spatial();
        Self {
            width: image.width(),
            height: image.height(),
            frame: image.frame().to_owned(),
            to_frame: spatial.to_frame,
            to_source: spatial.to_source,
            source: image.source(),
        }
    }
}

impl From<&ImageInfo> for PictureSpace {
    fn from(info: &ImageInfo) -> Self {
        Self {
            width: info.width,
            height: info.height,
            frame: info.frame.clone(),
            to_frame: info.to_frame,
            to_source: info.to_source,
            source: info.source,
        }
    }
}

/// What a person says about two pictures nothing is known to relate.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Assumption {
    /// The same pixel is the same place: a fixed camera over a part that
    /// always lies the same way. For pictures of one size.
    SamePixels,
    /// Both show the same scene in another resolution. For pictures of
    /// another size and the same proportions.
    WholePicture,
    /// The frame is the same one, not only called the same: the coordinates
    /// stay as they are.
    SameFrame,
}

/// What becomes of a shape on another picture.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Carry {
    /// How the pictures are known to be related.
    pub relation: RelationKind,
    /// What was assumed instead of known.
    pub assumed: Option<Assumption>,
    /// The shape in the frame of the picture it is carried to; `None` while
    /// nothing relates the pictures and nothing was assumed.
    pub shape: Option<ShapeValue>,
    /// Its coordinates are others than before.
    pub moved: bool,
    /// Pixels of the one picture to pixels of the other.
    pub pixels: Option<Affine2>,
    /// What is not known. It stays here when something was assumed.
    pub problem: Option<RelationProblem>,
    /// What may be assumed.
    pub choices: Vec<Assumption>,
}

impl Carry {
    fn refused(relation: RelationKind, code: &str, message: String) -> Self {
        Self {
            relation,
            assumed: None,
            shape: None,
            moved: false,
            pixels: None,
            problem: Some(RelationProblem {
                code: code.into(),
                message,
            }),
            choices: Vec::new(),
        }
    }
}

/// The frame a value is drawn in.
pub(crate) fn frame_of(registry: &Registry, shape: &ShapeValue) -> Result<String, String> {
    let ty = Type::from(shape.ty.clone());
    let value = registry
        .value_from_literal(&shape.value, &ty)
        .map_err(|e| e.to_string())?;
    let overlays = registry.overlays_of(&value)?;
    let first = overlays.first().ok_or("the value is drawn nowhere")?;
    Ok(first.frame.clone())
}

fn mapped(
    registry: &Registry,
    shape: &ShapeValue,
    (from, to): (&str, &str),
    map: &Affine2,
    raster: (u32, u32),
) -> Result<ShapeValue, String> {
    let ty = Type::from(shape.ty.clone());
    let value = registry
        .value_from_literal(&shape.value, &ty)
        .map_err(|e| e.to_string())?;
    let info = MappingInfo::new(from, to, MappingClass::Affine);
    let matrix = [map.a, map.b, map.tx, map.c, map.d, map.ty, 0.0, 0.0, 1.0];
    let mapping = MatrixMapping::new(info, matrix).map_err(|e| e.to_string())?;
    let value = registry.map_shape(
        &value,
        ShapeMap {
            mapping: &mapping,
            raster: Some(raster),
        },
    )?;
    let ty = value.value_type().id().cloned();
    let literal = registry
        .literal_from_value(&value)
        .ok_or("the shape cannot be written down")?;
    Ok(ShapeValue {
        ty: ty.ok_or("the shape has no type")?,
        value: literal,
    })
}

/// A value whose coordinates are pixels, in the frame those pixels are in.
pub(crate) fn from_pixels(
    registry: &Registry,
    shape: ShapeValue,
    info: &ImageInfo,
) -> Option<ShapeValue> {
    if info.to_frame == Affine2::IDENTITY {
        return Some(shape);
    }
    let frames = (info.frame.as_str(), info.frame.as_str());
    mapped(
        registry,
        &shape,
        frames,
        &info.to_frame,
        (info.width, info.height),
    )
    .ok()
}

fn choices(from: &PictureSpace, to: &PictureSpace) -> Vec<Assumption> {
    let mut all = Vec::new();
    if (from.width, from.height) == (to.width, to.height) {
        all.push(Assumption::SamePixels);
    } else if f64::from(to.width) > 0.0 && f64::from(from.width) > 0.0 {
        let (x, y) = scales(from, to);
        // One pixel more or less is what a resolution is rounded to.
        let rounding = 1.0 / f64::from(from.height.min(to.height).max(1));
        if (x / y - 1.0).abs() <= rounding {
            all.push(Assumption::WholePicture);
        }
    }
    if from.frame == to.frame && from.frame != DEFAULT_IMAGE_FRAME {
        all.push(Assumption::SameFrame);
    }
    all
}

fn scales(from: &PictureSpace, to: &PictureSpace) -> (f64, f64) {
    (
        f64::from(to.width) / f64::from(from.width),
        f64::from(to.height) / f64::from(from.height),
    )
}

/// What `shape`, drawn on the picture `from`, is on the picture `to`. They
/// may be of different runs, workflows and datasets: that both name a frame
/// the same is then no relation, it has to be said.
pub fn carry_shape(
    registry: &Registry,
    shape: &ShapeValue,
    from: &PictureSpace,
    to: &PictureSpace,
    assume: Option<Assumption>,
) -> Carry {
    let mut relation = relate_pictures(from, to);
    if relation.kind == RelationKind::SharedFrame {
        relation = unrelated(
            "frame-only-by-name",
            format!(
                "both pictures are in a frame called `{}`, but nothing shows that it is the \
                 same one: they are from different runs",
                from.frame
            ),
        );
    }
    carry_related(registry, shape, from, to, &relation, assume)
}

/// [`carry_shape`] for a relation that was found already.
pub(crate) fn carry_related(
    registry: &Registry,
    shape: &ShapeValue,
    from: &PictureSpace,
    to: &PictureSpace,
    relation: &ImageRelation,
    assume: Option<Assumption>,
) -> Carry {
    let kind = relation.kind;
    match frame_of(registry, shape) {
        Err(message) => return Carry::refused(kind, "invalid-geometry", message),
        Ok(frame) if frame != from.frame => {
            return Carry::refused(
                kind,
                "shape-in-another-frame",
                format!(
                    "the shape is in the frame `{frame}`, the picture it is said to be from in \
                     `{}`",
                    from.frame
                ),
            );
        }
        Ok(_) => {}
    }
    let (pixels, assumed) = if let Some(map) = relation.a_to_b {
        (map, None)
    } else {
        let choices = choices(from, to);
        let Some(assumed) = assume.filter(|a| choices.contains(a)) else {
            return Carry {
                relation: kind,
                assumed: None,
                shape: None,
                moved: false,
                pixels: None,
                problem: relation.problem.clone(),
                choices,
            };
        };
        let map = match assumed {
            Assumption::SamePixels => Some(Affine2::IDENTITY),
            Assumption::WholePicture => {
                let (x, y) = scales(from, to);
                Some(Affine2 {
                    a: x,
                    d: y,
                    ..Affine2::IDENTITY
                })
            }
            Assumption::SameFrame => to.to_frame.inverse().map(|back| from.to_frame.then(&back)),
        };
        let Some(map) = map else {
            return Carry::refused(kind, "invalid-pixel-mapping", "not invertible".into());
        };
        (map, Some(assumed))
    };
    let Some(back) = from.to_frame.inverse() else {
        return Carry::refused(kind, "invalid-pixel-mapping", "not invertible".into());
    };
    let map = back.then(&pixels).then(&to.to_frame);
    let stays = from.frame == to.frame && crate::session::same_map(&map, &Affine2::IDENTITY);
    let carried = if stays {
        Ok(shape.clone())
    } else {
        let frames = (from.frame.as_str(), to.frame.as_str());
        mapped(registry, shape, frames, &map, (to.width, to.height))
    };
    let carried = match carried {
        Ok(carried) => carried,
        Err(message) => return Carry::refused(kind, "shape-not-transferable", message),
    };
    if !is_seen(registry, &carried, to) {
        return Carry::refused(
            kind,
            "outside-picture",
            "the shape lies outside the picture it is carried to".into(),
        );
    }
    Carry {
        relation: kind,
        assumed,
        shape: Some(carried),
        moved: !stays,
        pixels: Some(pixels),
        problem: assumed.and(relation.problem.clone()),
        choices: Vec::new(),
    }
}

/// Some of the shape is on the picture.
fn is_seen(registry: &Registry, shape: &ShapeValue, on: &PictureSpace) -> bool {
    let Some(back) = on.to_frame.inverse() else {
        return false;
    };
    let frames = (on.frame.as_str(), DEFAULT_IMAGE_FRAME);
    let Ok(there) = mapped(registry, shape, frames, &back, (on.width, on.height)) else {
        // What cannot be drawn in pixels is not thereby outside.
        return true;
    };
    let geometry = Geometry {
        ty: there.ty,
        value: there.value,
    };
    Shapes::new(registry)
        .visible(&geometry, on.width, on.height)
        .is_ok_and(|share| share > 0.0)
}
