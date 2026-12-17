//! Controlled changes of images, and what becomes of the annotations.
//!
//! A changed image is made when it is needed and described by its steps and
//! seed; nothing is stored. It is a picture of the same part, never a new
//! acquisition: it adds nothing to the number of independent samples.

use std::collections::{BTreeMap, BTreeSet};

use ov_core::data::{
    Annotation, AnnotationSchema, ClassRole, DataContribution, DataError, FieldKind, FieldValue,
    Geometry, MetadataField, Parameters, Shapes, TransformEffect, Transformed, plane_map,
};
use ov_core::imaging::{Interpolation, place_on_canvas, resample};
use ov_core::mapping::{class_of, invert3, multiply3};
use ov_core::{
    Affine2, CancellationToken, Image, MappingClass, PixelFormat, PlaneMapping, Registry,
};
use ov_metrics::statistics::Rng;
use serde::{Deserialize, Serialize};

use crate::edit::{IMAGE_FRAME, LANDMARKS};
use crate::files::{Result, digest, error};

/// The longest side of an image a transformation makes.
const MAX_SIDE: f64 = 32_768.0;

/// One change of a recipe.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    /// The contribution that does it: `openvision.rotate` …
    pub transformation: String,
    #[serde(default)]
    pub parameters: Parameters,
    /// Parameters drawn evenly from a range, for every image anew.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts",
        ts(as = "Option<BTreeMap<String, [f64; 2]>>", optional)
    )]
    pub ranges: BTreeMap<String, [f64; 2]>,
    /// How often the step is taken; always when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub probability: Option<f64>,
}

/// Steps in their order, and what must not happen to the data.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Recipe {
    pub steps: Vec<Step>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub seed: u64,
    /// An annotation of which less is still seen is left out; 0.25 when
    /// left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub minimum_visible: Option<f64>,
    /// Effects the application does not allow: mirroring where there is
    /// text, colour where the colour is inspected …
    pub forbidden: BTreeSet<TransformEffect>,
    /// Classes whose meaning depends on the direction. For an image with one
    /// the steps that turn or mirror are left out ([`Recipe::vary`]).
    pub directional: BTreeSet<String>,
    /// Classes a result must still show when the original does.
    pub required: BTreeSet<String>,
}

/// A step as it was carried out.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppliedStep {
    pub transformation: String,
    pub parameters: Parameters,
    /// As text: it uses all 64 bits.
    pub seed: String,
}

/// What was done to an image, without its pixels.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Variation {
    pub steps: Vec<AppliedStep>,
    /// From old to new positions, by rows; left out when nothing moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub matrix: Option<[f64; 9]>,
    /// What no longer shows the scene, in the new image.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Geometry>>", optional))]
    pub hidden: Vec<Geometry>,
    pub width: u32,
    pub height: u32,
}

/// The annotations after a variation, and what could not be kept.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VariedAnnotations {
    pub annotations: Vec<Annotation>,
    /// The classes left out, with the reason. Codes: `not-visible`,
    /// `mirrored-text`, `measurement-not-transferable`,
    /// `defect-not-visible`, `invalid-geometry`.
    pub left_out: Vec<(String, String)>,
}

/// An annotated image after a recipe.
#[derive(Clone, Debug)]
pub struct Varied {
    pub image: Image,
    pub variation: Variation,
    pub annotations: Vec<Annotation>,
    /// As in [`VariedAnnotations`].
    pub left_out: Vec<(String, String)>,
}

fn seed_of(seed: u64, about: &str) -> u64 {
    let text = digest(format!("{seed}/{about}").as_bytes());
    u64::from_str_radix(&text[..16], 16).unwrap_or(seed)
}

impl Recipe {
    pub fn minimum_visible(&self) -> f64 {
        self.minimum_visible.unwrap_or(0.25)
    }

    /// Checks the steps against what is registered, and the effects against
    /// what is forbidden. The result are warnings: effects that do not suit
    /// what the schema records.
    pub fn check(&self, registry: &Registry, schema: &AnnotationSchema) -> Result<Vec<String>> {
        if !(0.0..=1.0).contains(&self.minimum_visible()) {
            return error("invalid-parameter", "the visible share is between 0 and 1");
        }
        for class in self.directional.iter().chain(&self.required) {
            if schema.class(class).is_none() {
                return error("unknown-class", format!("there is no class `{class}`"));
            }
        }
        let mut warnings = BTreeSet::new();
        for step in &self.steps {
            let c = registry
                .data()
                .find("transformation", &step.transformation)?;
            if step.probability.is_some_and(|p| !(0.0..=1.0).contains(&p)) {
                return error("invalid-parameter", "a probability is between 0 and 1");
            }
            for ends in 0..2 {
                let mut parameters = step.parameters.clone();
                for (id, range) in &step.ranges {
                    if range.iter().any(|v| v.is_nan()) || range[0] > range[1] {
                        return error(
                            "invalid-parameter",
                            format!("the range of `{id}` is reversed"),
                        );
                    }
                    parameters.insert(id.clone(), drawn(c, id, range[ends])?);
                }
                c.check(&parameters)?;
            }
            for effect in &c.effects {
                if self.forbidden.contains(effect) {
                    return error(
                        "forbidden-effect",
                        format!(
                            "`{}` changes the {}, which this recipe forbids",
                            c.id,
                            effect.name()
                        ),
                    );
                }
            }
            let has = |e| c.effects.contains(&e);
            let text = schema.classes.iter().any(|c| c.text);
            if has(TransformEffect::Mirroring) && text {
                warnings.insert(format!(
                    "`{}` mirrors: transcriptions are left out of its results",
                    c.id
                ));
            }
            if has(TransformEffect::Position) && schema.classes.iter().any(|c| c.measurement) {
                warnings.insert(format!(
                    "`{}` moves pixels: a calibration of the original camera does not describe \
                     the result, and measurements survive a mere shift or turn only",
                    c.id
                ));
            }
        }
        Ok(warnings.into_iter().collect())
    }

    /// Makes a variation of an annotated image and keeps what the recipe
    /// says of classes. `None`: a required class is no longer seen.
    pub fn vary(
        &self,
        registry: &Registry,
        schema: &AnnotationSchema,
        about: &str,
        image: &Image,
        annotations: &[Annotation],
    ) -> Result<Option<Varied>> {
        let has = |classes: &BTreeSet<String>, all: &[Annotation]| -> BTreeSet<String> {
            let there = all.iter().map(|a| a.class.clone());
            there.filter(|c| classes.contains(c)).collect()
        };
        let upright = !has(&self.directional, annotations).is_empty();
        let (image, variation) = self.carry_out(registry, about, image, upright)?;
        let varied = variation.annotations(
            Shapes::new(registry),
            schema,
            annotations,
            self.minimum_visible(),
        )?;
        let kept = has(&self.required, &varied.annotations);
        if !has(&self.required, annotations).is_subset(&kept) {
            return Ok(None);
        }
        Ok(Some(Varied {
            image,
            variation,
            annotations: varied.annotations,
            left_out: varied.left_out,
        }))
    }

    /// Carries the recipe out for one image. The same recipe, `about` (a
    /// sample, a copy) and image give the same result on every computer.
    pub fn apply(
        &self,
        registry: &Registry,
        about: &str,
        image: &Image,
    ) -> Result<(Image, Variation)> {
        self.carry_out(registry, about, image, false)
    }

    /// `upright`: without the steps that turn or mirror.
    fn carry_out(
        &self,
        registry: &Registry,
        about: &str,
        image: &Image,
        upright: bool,
    ) -> Result<(Image, Variation)> {
        let mut image = image.clone();
        let mut done = Variation::default();
        for (i, step) in self.steps.iter().enumerate() {
            let mut rng = Rng::new(seed_of(self.seed, &format!("{about}/{i}")));
            // Drawn in any case, so that a probability shifts nothing else.
            let taken = rng.uniform() < step.probability.unwrap_or(1.0);
            let c = registry
                .data()
                .find("transformation", &step.transformation)?;
            let mut parameters = step.parameters.clone();
            for (id, [low, high]) in &step.ranges {
                let value = low + (high - low) * rng.uniform();
                parameters.insert(id.clone(), drawn(c, id, value)?);
            }
            let seed = rng.next_u64();
            let turns = c.effects.contains(&TransformEffect::Rotation)
                || c.effects.contains(&TransformEffect::Mirroring);
            if !taken || (upright && turns) {
                continue;
            }
            let made = c.transform(&image, &parameters, seed)?;
            let (w, h) = (made.image.width(), made.image.height());
            if let Some(map) = &made.mapping {
                let Some(m) = map.matrix() else {
                    return error("unsupported-transform", "the mapping has no matrix");
                };
                done.matrix = Some(match &done.matrix {
                    Some(before) => multiply3(&m, before),
                    None => m,
                });
                let shapes = Shapes::new(registry);
                done.hidden = done
                    .hidden
                    .iter()
                    .map(|g| shapes.mapped(g, map, Some((w, h))))
                    .collect::<std::result::Result<_, _>>()
                    .map_err(|e| DataError::new("invalid-geometry", e))?;
            }
            done.hidden.extend(made.occluded);
            done.steps.push(AppliedStep {
                transformation: step.transformation.clone(),
                parameters,
                seed: seed.to_string(),
            });
            image = made.image;
        }
        (done.width, done.height) = (image.width(), image.height());
        Ok((image, done))
    }
}

fn drawn(c: &DataContribution, id: &str, value: f64) -> Result<FieldValue> {
    match c.parameters.iter().find(|p| p.id == id).map(|p| p.kind) {
        Some(FieldKind::Integer) => Ok(FieldValue::Integer(value.round() as i64)),
        Some(FieldKind::Number) => Ok(FieldValue::Number(value)),
        Some(_) => error("invalid-parameter", format!("`{id}` is not a number")),
        None => error(
            "invalid-parameter",
            format!("`{}` has no parameter `{id}`", c.id),
        ),
    }
}

impl Variation {
    /// Whether positions moved in another way than by a shift or a turn.
    fn rigid(&self) -> bool {
        self.matrix
            .is_none_or(|m| class_of(&m) <= MappingClass::Rigid)
    }

    pub fn mirrors(&self) -> bool {
        self.matrix
            .is_some_and(|m| (m[0] * m[4] - m[1] * m[3]) * m[8] < 0.0)
    }

    /// The annotations on the new image. `minimum_visible`: of which less
    /// is seen is left out, because it no longer says what is there.
    pub fn annotations(
        &self,
        shapes: Shapes<'_>,
        schema: &AnnotationSchema,
        annotations: &[Annotation],
        minimum_visible: f64,
    ) -> Result<VariedAnnotations> {
        let mut out = VariedAnnotations::default();
        let size = (self.width, self.height);
        let map = self
            .matrix
            .map(plane_map)
            .transpose()
            .map_err(|e| DataError::new("invalid-geometry", e.to_string()))?;
        let mut hidden: Option<ov_core::Mask> = None;
        for g in &self.hidden {
            let wrong = |e: String| DataError::new("invalid-geometry", e);
            let mask = shapes.mask(g, size.0, size.1).map_err(wrong)?;
            hidden = Some(match hidden {
                Some(all) => all
                    .combine(&mask, ov_core::MaskOp::Union)
                    .map_err(|e| wrong(e.to_string()))?,
                None => mask,
            });
        }
        let (mut placed, mut seen_any) = (false, false);
        for a in annotations {
            let mut leave = |why: &str| out.left_out.push((a.class.clone(), why.to_owned()));
            let mut a = a.clone();
            if a.measurement.is_some() && !self.rigid() {
                // The part did not grow with its picture.
                leave("measurement-not-transferable");
                continue;
            }
            if a.text.is_some() {
                if self.mirrors() {
                    leave("mirrored-text");
                    continue;
                }
                if let (Some(t), Some(_)) = (&mut a.text, self.matrix) {
                    t.direction = None;
                }
            }
            let ignored = schema
                .class(&a.class)
                .is_some_and(|c| c.role == ClassRole::Ignore);
            if let Some(g) = &a.geometry {
                placed |= !ignored;
                match moved(shapes, g, map.as_ref(), hidden.as_ref(), size) {
                    Ok((seen, g)) if seen > 0.0 && seen >= minimum_visible => {
                        seen_any |= !ignored;
                        if seen < 1.0 {
                            a.provenance
                                .get_or_insert_default()
                                .configuration
                                .insert("visible".into(), seen.into());
                        }
                        a.geometry = Some(g);
                    }
                    Ok(_) => {
                        leave("not-visible");
                        continue;
                    }
                    Err(_) => {
                        leave("invalid-geometry");
                        continue;
                    }
                }
            }
            out.annotations.push(a);
        }
        // Nobody could tell a defective part whose defects are cut off.
        if placed && !seen_any {
            let rejects = |a: &Annotation| {
                schema.class(&a.class).is_some_and(|c| {
                    c.role == ClassRole::Label && c.acceptance != ov_core::data::Acceptance::Accept
                })
            };
            for a in out.annotations.iter().filter(|a| rejects(a)) {
                out.left_out
                    .push((a.class.clone(), "defect-not-visible".into()));
            }
            out.annotations.retain(|a| !rejects(a));
        }
        Ok(out)
    }
}

/// A geometry on the new image, and the share of it that is seen.
fn moved(
    shapes: Shapes<'_>,
    geometry: &Geometry,
    map: Option<&ov_core::MatrixMapping>,
    hidden: Option<&ov_core::Mask>,
    size: (u32, u32),
) -> std::result::Result<(f64, Geometry), String> {
    let (mut seen, mut g) = match map {
        Some(map) => {
            let whole = shapes.mapped(geometry, map, None)?;
            let seen = shapes.visible(&whole, size.0, size.1)?;
            let paints = shapes
                .registry()
                .overlay(&whole.ty)
                .is_some_and(|o| o.paints());
            if paints && seen > 0.0 {
                (seen, shapes.mapped(geometry, map, Some(size))?)
            } else {
                (seen, whole)
            }
        }
        None => (1.0, geometry.clone()),
    };
    if let Some(hidden) = hidden {
        let mask = shapes.mask(&g, size.0, size.1)?;
        if !mask.is_empty() {
            let gone = mask.intersection_area(hidden).map_err(|e| e.to_string())?;
            seen *= 1.0 - gone as f64 / mask.area() as f64;
        }
    }
    if g.ty.as_str() == LANDMARKS {
        seen = landmarks(&mut g, hidden, size)?;
    }
    Ok((seen, g))
}

/// Says of every landmark whether it is still there and seen. The result is
/// the share that is.
fn landmarks(
    g: &mut Geometry,
    hidden: Option<&ov_core::Mask>,
    size: (u32, u32),
) -> std::result::Result<f64, String> {
    let mut value = serde_json::to_value(&g.value).map_err(|e| e.to_string())?;
    let (mut there, mut seen) = (0u32, 0u32);
    for p in value["points"].as_array_mut().into_iter().flatten() {
        if p["visibility"] == "missing" {
            continue;
        }
        there += 1;
        let (Some(x), Some(y)) = (p["position"]["x"].as_f64(), p["position"]["y"].as_f64()) else {
            continue;
        };
        if !(x >= 0.0 && y >= 0.0 && x < f64::from(size.0) && y < f64::from(size.1)) {
            p["visibility"] = "missing".into();
            continue;
        }
        if hidden.is_some_and(|m| m.contains(x as u32, y as u32)) {
            p["visibility"] = "occluded".into();
        }
        seen += 1;
    }
    g.value = serde_json::from_value(value).map_err(|e| e.to_string())?;
    Ok(if there == 0 {
        1.0
    } else {
        f64::from(seen) / f64::from(there)
    })
}

// ---------------------------------------------------------------------------
// The transformations themselves.

fn number(p: &Parameters, id: &str, usual: f64) -> f64 {
    p.get(id).and_then(FieldValue::as_f64).unwrap_or(usual)
}

/// Samples an 8-bit image bilinearly. Outside, the nearest border pixel is
/// repeated, or `fill` (0 to 1) is taken.
fn warp(
    image: &Image,
    (width, height): (u32, u32),
    old_to_new: [f64; 9],
    fill: Option<f64>,
) -> Result<Transformed> {
    let channels = bytes(image)?;
    let back = invert3(&old_to_new)
        .ok_or_else(|| DataError::new("invalid-parameter", "the transformation collapses"))?;
    let (w, h) = (image.width() as usize, image.height() as usize);
    let outside = fill.map(|f| (f.clamp(0.0, 1.0) * 255.0).round());
    let mut data = Vec::with_capacity(width as usize * height as usize * channels);
    for y in 0..height {
        for x in 0..width {
            let (u, v) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
            let z = back[6] * u + back[7] * v + back[8];
            // Centres of pixels lie at halves.
            let sx = (back[0] * u + back[1] * v + back[2]) / z - 0.5;
            let sy = (back[3] * u + back[4] * v + back[5]) / z - 0.5;
            let beyond = !(z > 0.0
                && sx >= -0.5
                && sy >= -0.5
                && sx <= w as f64 - 0.5
                && sy <= h as f64 - 0.5);
            if let (true, Some(fill)) = (beyond, outside) {
                for c in 0..channels {
                    data.push(if c == 3 { 255 } else { fill as u8 });
                }
                continue;
            }
            let sx = if sx.is_finite() { sx } else { 0.0 }.clamp(0.0, (w - 1) as f64);
            let sy = if sy.is_finite() { sy } else { 0.0 }.clamp(0.0, (h - 1) as f64);
            let (x0, y0) = (sx as usize, sy as usize);
            let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
            let (fx, fy) = (sx - x0 as f64, sy - y0 as f64);
            let (top, bottom) = (image.row(y0), image.row(y1));
            for c in 0..channels {
                let at = |row: &[u8], x: usize| f64::from(row[x * channels + c]);
                let a = at(top, x0) * (1.0 - fx) + at(top, x1) * fx;
                let b = at(bottom, x0) * (1.0 - fx) + at(bottom, x1) * fx;
                data.push((a * (1.0 - fy) + b * fy).round() as u8);
            }
        }
    }
    Ok(Transformed {
        image: made(image, width, height, data)?,
        mapping: Some(
            plane_map(old_to_new)
                .map_err(|e| DataError::new("invalid-parameter", e.to_string()))?,
        ),
        occluded: Vec::new(),
    })
}

/// Bytes per pixel of an 8-bit image.
fn bytes(image: &Image) -> Result<usize> {
    match image.format() {
        PixelFormat::Gray8 | PixelFormat::Rgb8 | PixelFormat::Rgba8 => {
            Ok(image.format().bytes_per_pixel())
        }
        other => error(
            "unsupported-image",
            format!("transformations take 8-bit images, not {other:?}"),
        ),
    }
}

fn made(like: &Image, width: u32, height: u32, data: Vec<u8>) -> Result<Image> {
    Image::from_vec(width, height, like.format(), data)
        .map_err(|e| DataError::new("unsupported-image", e.to_string()))
}

/// Changes every colour or gray value (0 to 255), pixel by pixel; alpha
/// stays.
fn recolour(
    image: &Image,
    mut change: impl FnMut(usize, usize, &mut [f64]),
) -> Result<Transformed> {
    let channels = bytes(image)?;
    let colours = channels.min(3);
    let mut data = Vec::with_capacity(image.width() as usize * image.height() as usize * channels);
    let mut values = [0.0; 3];
    for (y, row) in image.rows().enumerate() {
        for (x, pixel) in row.chunks_exact(channels).enumerate() {
            for (v, p) in values.iter_mut().zip(&pixel[..colours]) {
                *v = f64::from(*p);
            }
            change(x, y, &mut values[..colours]);
            data.extend(
                values[..colours]
                    .iter()
                    .map(|v| v.round().clamp(0.0, 255.0) as u8),
            );
            data.extend(&pixel[colours..]);
        }
    }
    Ok(Transformed {
        image: made(image, image.width(), image.height(), data)?,
        mapping: None,
        occluded: Vec::new(),
    })
}

fn luminance(v: &[f64]) -> f64 {
    match v {
        [r, g, b] => 0.2126 * r + 0.7152 * g + 0.0722 * b,
        _ => v[0],
    }
}

/// A matrix applied about the centre of the image.
fn about_centre(image: &Image, m: [f64; 9]) -> [f64; 9] {
    let (cx, cy) = (
        f64::from(image.width()) / 2.0,
        f64::from(image.height()) / 2.0,
    );
    let to = [1.0, 0.0, -cx, 0.0, 1.0, -cy, 0.0, 0.0, 1.0];
    let back = [1.0, 0.0, cx, 0.0, 1.0, cy, 0.0, 0.0, 1.0];
    multiply3(&back, &multiply3(&m, &to))
}

fn same_size(image: &Image) -> (u32, u32) {
    (image.width(), image.height())
}

fn blur(image: &Image, sigma: f64) -> Result<Transformed> {
    let channels = bytes(image)?;
    let radius = (3.0 * sigma).ceil() as usize;
    let mut kernel: Vec<f64> = (0..=radius)
        .map(|i| (-0.5 * (i as f64 / sigma).powi(2)).exp())
        .collect();
    let sum = kernel[0] + 2.0 * kernel[1..].iter().sum::<f64>();
    kernel.iter_mut().for_each(|k| *k /= sum);
    let (w, h) = (image.width() as usize, image.height() as usize);
    let source: Vec<f32> = image.rows().flatten().map(|v| f32::from(*v)).collect();
    // Border pixels are repeated.
    let pass = |from: &[f32], horizontal: bool| -> Vec<f32> {
        let mut to = vec![0.0; from.len()];
        for y in 0..h {
            for x in 0..w {
                for c in 0..channels {
                    let at = |offset: isize| {
                        let (x, y) = if horizontal {
                            ((x as isize + offset).clamp(0, w as isize - 1) as usize, y)
                        } else {
                            (x, (y as isize + offset).clamp(0, h as isize - 1) as usize)
                        };
                        f64::from(from[(y * w + x) * channels + c])
                    };
                    let mut v = kernel[0] * at(0);
                    for (i, k) in kernel.iter().enumerate().skip(1) {
                        v += k * (at(i as isize) + at(-(i as isize)));
                    }
                    to[(y * w + x) * channels + c] = v as f32;
                }
            }
        }
        to
    };
    let done = pass(&pass(&source, true), false);
    Ok(Transformed {
        image: made(
            image,
            image.width(),
            image.height(),
            done.into_iter().map(|v| v.round() as u8).collect(),
        )?,
        mapping: None,
        occluded: Vec::new(),
    })
}

fn compress(image: &Image, quality: u8) -> Result<Transformed> {
    let bad = |e: image::ImageError| DataError::new("unsupported-image", e.to_string());
    let (w, h) = same_size(image);
    let pixels: Vec<u8> = image.rows().flatten().copied().collect();
    let picture = match image.format() {
        PixelFormat::Gray8 => image::GrayImage::from_raw(w, h, pixels).map(Into::into),
        PixelFormat::Rgb8 => image::RgbImage::from_raw(w, h, pixels).map(Into::into),
        _ => {
            return error(
                "unsupported-image",
                "JPEG keeps gray and colour images without transparency",
            );
        }
    };
    let Some(picture): Option<image::DynamicImage> = picture else {
        return error("internal", "the image has another size than it says");
    };
    let mut file = std::io::Cursor::new(Vec::new());
    picture
        .write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(
            &mut file, quality,
        ))
        .map_err(bad)?;
    let read = image::load_from_memory(file.get_ref()).map_err(bad)?;
    let data = match image.format() {
        PixelFormat::Gray8 => read.to_luma8().into_raw(),
        _ => read.to_rgb8().into_raw(),
    };
    Ok(Transformed {
        image: made(image, w, h, data)?,
        mapping: None,
        occluded: Vec::new(),
    })
}

/// Covers a rectangle of the image's proportions with a uniform gray.
fn occlude(image: &Image, p: &Parameters, seed: u64) -> Result<Transformed> {
    let share = number(p, "share", 0.1);
    let side = share.sqrt();
    let (w, h) = (f64::from(image.width()), f64::from(image.height()));
    let (bw, bh) = ((w * side).round(), (h * side).round());
    let mut rng = Rng::new(seed);
    let mut place = |id: &str, free: f64| {
        let random = rng.uniform();
        (number(p, id, random) * free).round()
    };
    let (x, y) = (place("x", w - bw), place("y", h - bh));
    let gray = number(p, "gray", 0.5) * 255.0;
    let mut out = recolour(image, |px, py, v| {
        let (px, py) = (px as f64, py as f64);
        if px >= x && px < x + bw && py >= y && py < y + bh {
            v.fill(gray);
        }
    })?;
    if bw > 0.0 && bh > 0.0 {
        // A polygon is what every registry with shapes has; without one,
        // nothing can be annotated either.
        let points = [[x, y], [x + bw, y], [x + bw, y + bh], [x, y + bh]]
            .map(|[x, y]| serde_json::json!({"x": x, "y": y, "frame": IMAGE_FRAME}));
        out.occluded = vec![
            serde_json::from_value(serde_json::json!({
                "type": "std.polygon",
                "value": {"vertices": points},
            }))
            .map_err(|e| DataError::new("internal", e.to_string()))?,
        ];
    }
    Ok(out)
}

fn field(id: &str, name: &str, description: &str, low: f64, high: f64) -> MetadataField {
    MetadataField::new(id, name, FieldKind::Number)
        .between(low, high)
        .described(description)
}

fn needed(mut f: MetadataField) -> MetadataField {
    f.required = true;
    f
}

fn border() -> MetadataField {
    field(
        "fill",
        "Fill",
        "What is put where the scene ends, 0 black to 1 white; left out, the border is repeated.",
        0.0,
        1.0,
    )
}

fn fill(p: &Parameters) -> Option<f64> {
    p.get("fill").and_then(FieldValue::as_f64)
}

/// The built-in transformations.
pub(crate) fn contributions() -> Vec<DataContribution> {
    use TransformEffect::{Colour, Detail, Hiding, Intensity, Mirroring, Position, Rotation, Size};
    let make = DataContribution::transformation::<
        Box<dyn Fn(&Image, &Parameters, u64) -> Result<Transformed> + Send + Sync>,
    >;
    let margins = |what: &str| -> Vec<MetadataField> {
        ["left", "top", "right", "bottom"]
            .map(|side| {
                let mut f = field(side, side, &format!("Pixels {what} there."), 0.0, MAX_SIDE);
                f.kind = FieldKind::Integer;
                f
            })
            .to_vec()
    };
    let margin = |p: &Parameters, id: &str| number(p, id, 0.0) as i64;
    vec![
        make(
            "openvision.translate",
            "Shift",
            "Moves the scene; the image keeps its size.",
            Box::new(|i, p, _| {
                let (x, y) = (number(p, "x", 0.0), number(p, "y", 0.0));
                warp(
                    i,
                    same_size(i),
                    [1.0, 0.0, x, 0.0, 1.0, y, 0.0, 0.0, 1.0],
                    fill(p),
                )
            }),
        )
        .with_parameters(vec![
            field("x", "Right", "Pixels to the right.", -MAX_SIDE, MAX_SIDE),
            field("y", "Down", "Pixels down.", -MAX_SIDE, MAX_SIDE),
            border(),
        ])
        .with_effects(&[Position]),
        make(
            "openvision.rotate",
            "Turn",
            "Turns the scene about the centre; the image keeps its size and corners are cut off.",
            Box::new(|i, p, _| {
                let (sin, cos) = number(p, "angle", 0.0).to_radians().sin_cos();
                let m = [cos, sin, 0.0, -sin, cos, 0.0, 0.0, 0.0, 1.0];
                warp(i, same_size(i), about_centre(i, m), fill(p))
            }),
        )
        .with_parameters(vec![
            needed(field("angle", "Angle", "Counter-clockwise as seen.", -360.0, 360.0).in_unit("°")),
            border(),
        ])
        .with_effects(&[Position, Rotation]),
        make(
            "openvision.zoom",
            "Zoom",
            "Enlarges or shrinks the scene about the centre; the image keeps its size.",
            Box::new(|i, p, _| {
                let f = number(p, "factor", 1.0);
                let m = [f, 0.0, 0.0, 0.0, f, 0.0, 0.0, 0.0, 1.0];
                warp(i, same_size(i), about_centre(i, m), fill(p))
            }),
        )
        .with_parameters(vec![
            needed(field("factor", "Factor", "Above 1 enlarges.", 0.05, 20.0)),
            border(),
        ])
        .with_effects(&[Position, Size]),
        make(
            "openvision.resolution",
            "Resolution",
            "The same scene with fewer or more pixels: shrinking averages, enlarging interpolates.",
            Box::new(|i, p, _| {
                let f = number(p, "factor", 1.0);
                let side = |n: u32| (f64::from(n) * f).round().clamp(1.0, MAX_SIDE) as u32;
                let (w, h) = (side(i.width()), side(i.height()));
                let (sx, sy) = (
                    f64::from(w) / f64::from(i.width()),
                    f64::from(h) / f64::from(i.height()),
                );
                let image = resample(
                    i,
                    w,
                    h,
                    &Affine2::scaling(1.0 / sx, 1.0 / sy),
                    if f < 1.0 { Interpolation::Area } else { Interpolation::Bilinear },
                    &CancellationToken::new(),
                )
                .map_err(|e| DataError::new("invalid-parameter", e.to_string()))?;
                Ok(Transformed {
                    image: plain(&image)?,
                    mapping: plane_map([sx, 0.0, 0.0, 0.0, sy, 0.0, 0.0, 0.0, 1.0]).ok(),
                    occluded: Vec::new(),
                })
            }),
        )
        .with_parameters(vec![needed(field(
            "factor",
            "Factor",
            "New over old number of pixels per side.",
            0.01,
            8.0,
        ))])
        .with_effects(&[Position, Size, Detail]),
        make(
            "openvision.crop",
            "Crop",
            "Cuts borders off.",
            Box::new(move |i, p, _| {
                let (l, t) = (margin(p, "left"), margin(p, "top"));
                let w = i64::from(i.width()) - l - margin(p, "right");
                let h = i64::from(i.height()) - t - margin(p, "bottom");
                if w < 1 || h < 1 {
                    return error("invalid-parameter", "nothing is left of the image");
                }
                canvas(i, w as u32, h as u32, -l, -t, 0.0)
            }),
        )
        .with_parameters(margins("removed"))
        .with_effects(&[Position, Hiding]),
        make(
            "openvision.pad",
            "Pad",
            "Adds borders of one gray.",
            Box::new(move |i, p, _| {
                let (l, t) = (margin(p, "left"), margin(p, "top"));
                let w = i64::from(i.width()) + l + margin(p, "right");
                let h = i64::from(i.height()) + t + margin(p, "bottom");
                if w as f64 > MAX_SIDE || h as f64 > MAX_SIDE {
                    return error("invalid-parameter", "the image would be too large");
                }
                canvas(i, w as u32, h as u32, l, t, fill(p).unwrap_or(0.0))
            }),
        )
        .with_parameters({
            let mut all = margins("added");
            all.push(field("fill", "Fill", "0 black (the usual) to 1 white.", 0.0, 1.0));
            all
        })
        .with_effects(&[Position]),
        make(
            "openvision.perspective",
            "Perspective",
            "As if the camera were tilted: one side comes nearer, the other recedes.",
            Box::new(|i, p, _| {
                let m = [
                    1.0,
                    0.0,
                    0.0,
                    0.0,
                    1.0,
                    0.0,
                    number(p, "horizontal", 0.0) * 2.0 / f64::from(i.width()),
                    number(p, "vertical", 0.0) * 2.0 / f64::from(i.height()),
                    1.0,
                ];
                warp(i, same_size(i), about_centre(i, m), fill(p))
            }),
        )
        .with_parameters(vec![
            field(
                "horizontal",
                "Horizontal",
                "At h the right edge is 1/(1 + h) as high as before, the left 1/(1 − h).",
                -0.9,
                0.9,
            ),
            field(
                "vertical",
                "Vertical",
                "At v the lower edge is 1/(1 + v) as wide as before, the upper 1/(1 − v).",
                -0.9,
                0.9,
            ),
            border(),
        ])
        .with_effects(&[Position, Size]),
        make(
            "openvision.mirror",
            "Mirror",
            "Left becomes right, or top bottom. Text and handed parts become something else.",
            Box::new(|i, p, _| {
                let upright = p.get("axis").and_then(FieldValue::as_text) == Some("vertical");
                let (x, y) = if upright { (1.0, -1.0) } else { (-1.0, 1.0) };
                let m = [x, 0.0, 0.0, 0.0, y, 0.0, 0.0, 0.0, 1.0];
                warp(i, same_size(i), about_centre(i, m), None)
            }),
        )
        .with_parameters(vec![
            MetadataField::new("axis", "Direction", FieldKind::Choice)
                .one_of(&["horizontal", "vertical"])
                .described("Horizontal, the usual, exchanges left and right."),
        ])
        .with_effects(&[Position, Mirroring]),
        make(
            "openvision.brightness",
            "Brightness",
            "Adds the same to every value.",
            Box::new(|i, p, _| {
                let add = number(p, "offset", 0.0) * 255.0;
                recolour(i, |_, _, v| v.iter_mut().for_each(|v| *v += add))
            }),
        )
        .with_parameters(vec![needed(field(
            "offset",
            "Offset",
            "Of the range from black to white.",
            -1.0,
            1.0,
        ))])
        .with_effects(&[Intensity]),
        make(
            "openvision.contrast",
            "Contrast",
            "Spreads the values about the mean brightness of the image.",
            Box::new(|i, p, _| {
                let f = number(p, "factor", 1.0);
                let (mut sum, mut n) = (0.0, 0.0);
                recolour(i, |_, _, v| {
                    sum += luminance(v);
                    n += 1.0;
                })?;
                let mean = sum / n;
                recolour(i, |_, _, v| {
                    v.iter_mut().for_each(|v| *v = mean + f * (*v - mean));
                })
            }),
        )
        .with_parameters(vec![needed(field(
            "factor",
            "Factor",
            "Below 1 flattens, 0 leaves one gray.",
            0.0,
            10.0,
        ))])
        .with_effects(&[Intensity]),
        make(
            "openvision.gamma",
            "Gamma",
            "Raises every value, 0 to 1, to a power: below 1 lightens the shadows.",
            Box::new(|i, p, _| {
                let power = number(p, "power", 1.0);
                recolour(i, |_, _, v| {
                    v.iter_mut()
                        .for_each(|v| *v = (*v / 255.0).powf(power) * 255.0);
                })
            }),
        )
        .with_parameters(vec![needed(field("power", "Power", "1 changes nothing.", 0.1, 10.0))])
        .with_effects(&[Intensity]),
        make(
            "openvision.shade",
            "Uneven light",
            "Darkens the image evenly from one side to the other.",
            Box::new(|i, p, _| {
                let strength = number(p, "strength", 0.5);
                let (sin, cos) = number(p, "direction", 0.0).to_radians().sin_cos();
                let (w, h) = (f64::from(i.width()), f64::from(i.height()));
                let reach = (w * cos.abs() + h * sin.abs()) / 2.0;
                recolour(i, |x, y, v| {
                    let along = (x as f64 + 0.5 - w / 2.0) * cos - (y as f64 + 0.5 - h / 2.0) * sin;
                    let light = 1.0 - strength * (along / reach + 1.0) / 2.0;
                    v.iter_mut().for_each(|v| *v *= light);
                })
            }),
        )
        .with_parameters(vec![
            needed(field("strength", "Strength", "The share of light missing at the dark end.", 0.0, 1.0)),
            field("direction", "Direction", "Where it is dark: 0 right, 90 up.", -360.0, 360.0).in_unit("°"),
        ])
        .with_effects(&[Intensity]),
        make(
            "openvision.saturation",
            "Colour saturation",
            "Moves colours towards gray or away from it. Gray images stay as they are.",
            Box::new(|i, p, _| {
                let f = number(p, "factor", 1.0);
                recolour(i, |_, _, v| {
                    let gray = luminance(v);
                    v.iter_mut().for_each(|v| *v = gray + f * (*v - gray));
                })
            }),
        )
        .with_parameters(vec![needed(field("factor", "Factor", "0 is gray, 1 changes nothing.", 0.0, 5.0))])
        .with_effects(&[Colour]),
        make(
            "openvision.tint",
            "Colour of the light",
            "Multiplies red and blue, as a warmer or colder lamp does. Gray images stay as they are.",
            Box::new(|i, p, _| {
                let (red, blue) = (number(p, "red", 1.0), number(p, "blue", 1.0));
                recolour(i, |_, _, v| {
                    if let [r, _, b] = v {
                        *r *= red;
                        *b *= blue;
                    }
                })
            }),
        )
        .with_parameters(vec![
            field("red", "Red", "1 changes nothing.", 0.0, 5.0),
            field("blue", "Blue", "1 changes nothing.", 0.0, 5.0),
        ])
        .with_effects(&[Colour]),
        make(
            "openvision.noise",
            "Noise",
            "Adds normally distributed noise to every value, independent from pixel to pixel.",
            Box::new(|i, p, seed| {
                let deviation = number(p, "deviation", 0.0) * 255.0;
                let mut rng = Rng::new(seed);
                recolour(i, |_, _, v| {
                    v.iter_mut().for_each(|v| *v += deviation * rng.normal());
                })
            }),
        )
        .with_parameters(vec![needed(field(
            "deviation",
            "Standard deviation",
            "Of the range from black to white.",
            0.0,
            1.0,
        ))])
        .with_effects(&[Detail]),
        make(
            "openvision.blur",
            "Blur",
            "A Gaussian blur, as of a lens slightly out of focus.",
            Box::new(|i, p, _| match number(p, "sigma", 0.0) {
                sigma if sigma > 0.0 => blur(i, sigma),
                _ => recolour(i, |_, _, _| {}),
            }),
        )
        .with_parameters(vec![needed(field(
            "sigma",
            "Standard deviation",
            "In pixels; 0 changes nothing.",
            0.0,
            50.0,
        ))])
        .with_effects(&[Detail]),
        make(
            "openvision.jpeg",
            "JPEG compression",
            "Stores the image as JPEG and reads it back.",
            Box::new(|i, p, _| compress(i, number(p, "quality", 75.0) as u8)),
        )
        .with_parameters(vec![{
            let mut f = needed(field("quality", "Quality", "1 worst to 100 best.", 1.0, 100.0));
            f.kind = FieldKind::Integer;
            f
        }])
        .with_effects(&[Detail]),
        make(
            "openvision.occlude",
            "Cover",
            "Covers a part of the image with a gray rectangle.",
            Box::new(occlude),
        )
        .with_parameters(vec![
            needed(field("share", "Share", "Of the area of the image.", 0.0, 1.0)),
            field("x", "Across", "0 left to 1 right; random when left out.", 0.0, 1.0),
            field("y", "Down", "0 top to 1 bottom; random when left out.", 0.0, 1.0),
            field("gray", "Gray", "0 black to 1 white; 0.5 when left out.", 0.0, 1.0),
        ])
        .with_effects(&[Hiding]),
    ]
}

/// Pixels without the place they had in another image: the result stands
/// for an image a camera took.
fn plain(image: &Image) -> Result<Image> {
    made(
        image,
        image.width(),
        image.height(),
        image.rows().flatten().copied().collect(),
    )
}

fn canvas(image: &Image, w: u32, h: u32, dx: i64, dy: i64, fill: f64) -> Result<Transformed> {
    bytes(image)?;
    let placed = place_on_canvas(image, w, h, dx, dy, (fill * 255.0).round())
        .map_err(|e| DataError::new("invalid-parameter", e.to_string()))?;
    Ok(Transformed {
        image: plain(&placed)?,
        mapping: plane_map([1.0, 0.0, dx as f64, 0.0, 1.0, dy as f64, 0.0, 0.0, 1.0]).ok(),
        occluded: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use crate::testing::{rectangle, registry, schema};
    use ov_core::Mask;

    /// A bright rectangle on dark ground and the same as a geometry.
    fn scene() -> (Image, Geometry) {
        let mut data = vec![20u8; 160 * 120];
        for y in 40..70 {
            for x in 60..110 {
                data[y * 160 + x] = 220;
            }
        }
        (
            Image::from_vec(160, 120, PixelFormat::Gray8, data).unwrap(),
            rectangle(85.0, 55.0, 50.0, 30.0),
        )
    }

    fn recipe(id: &str, parameters: serde_json::Value) -> Recipe {
        Recipe {
            steps: vec![Step {
                transformation: format!("openvision.{id}"),
                parameters: serde_json::from_value(parameters).unwrap(),
                ..Step::default()
            }],
            seed: 7,
            ..Recipe::default()
        }
    }

    fn annotation(class: &str, geometry: Option<Geometry>) -> Annotation {
        Annotation {
            class: class.into(),
            geometry,
            ..Annotation::default()
        }
    }

    #[test]
    fn annotations_follow_the_pixels() {
        let registry = registry();
        let shapes = Shapes::new(&registry);
        let (image, shape) = scene();
        let painted = shapes
            .painted(
                &shapes.paintable().unwrap(),
                "image",
                &shapes.mask(&shape, 160, 120).unwrap(),
            )
            .unwrap();
        for (id, parameters) in [
            ("translate", serde_json::json!({"x": 12.0, "y": -7.0})),
            ("rotate", serde_json::json!({"angle": 27.0})),
            ("zoom", serde_json::json!({"factor": 1.3})),
            ("resolution", serde_json::json!({"factor": 0.5})),
            ("resolution", serde_json::json!({"factor": 1.7})),
            (
                "crop",
                serde_json::json!({"left": 20, "top": 11, "right": 3}),
            ),
            ("pad", serde_json::json!({"left": 9, "bottom": 5})),
            (
                "perspective",
                serde_json::json!({"horizontal": 0.2, "vertical": -0.1}),
            ),
            ("mirror", serde_json::json!({})),
            ("mirror", serde_json::json!({"axis": "vertical"})),
        ] {
            let (changed, v) = recipe(id, parameters)
                .apply(&registry, "s", &image)
                .unwrap();
            assert_eq!((v.width, v.height), (changed.width(), changed.height()));
            // What is bright in the picture, found without any geometry.
            let seen = Mask::from_pixels(&changed, |p| p > 120).unwrap();
            for g in [&shape, &painted] {
                let all = [annotation("scratch", Some(g.clone()))];
                let made = v.annotations(shapes, &schema(), &all, 0.1).unwrap();
                let g = made.annotations[0].geometry.as_ref().unwrap();
                let says = shapes.mask(g, v.width, v.height).unwrap();
                let iou = seen.iou(&says).unwrap().unwrap();
                assert!(iou > 0.94, "{id}: {iou}");
            }
        }
    }

    #[test]
    fn turning_goes_the_way_it_says() {
        let registry = registry();
        let (image, _) = scene();
        let turned = recipe("rotate", serde_json::json!({"angle": 90.0}));
        let (_, v) = turned.apply(&registry, "s", &image).unwrap();
        let m = v.matrix.unwrap();
        // Right of the centre goes above it.
        let p = [
            m[0] * 100.0 + m[1] * 60.0 + m[2],
            m[3] * 100.0 + m[4] * 60.0 + m[5],
        ];
        assert!(
            (p[0] - 80.0).abs() < 1e-9 && (p[1] - 40.0).abs() < 1e-9,
            "{p:?}"
        );
    }

    #[test]
    fn what_is_cut_off_covered_or_mirrored_is_left_out() {
        let registry = registry();
        let shapes = Shapes::new(&registry);
        let (image, shape) = scene();
        let all = [
            annotation("bad", None),
            annotation("scratch", Some(shape.clone())),
        ];
        // 30 of 50 columns remain, 60 %.
        let (_, v) = recipe("translate", serde_json::json!({"x": -80.0}))
            .apply(&registry, "s", &image)
            .unwrap();
        let kept = v.annotations(shapes, &schema(), &all, 0.5).unwrap();
        let visible = &kept.annotations[1]
            .provenance
            .as_ref()
            .unwrap()
            .configuration["visible"];
        assert!((visible.as_f64().unwrap() - 0.6).abs() < 0.02, "{visible}");
        // Asked for more, the scratch goes, and with it what it proved.
        let none = v.annotations(shapes, &schema(), &all, 0.7).unwrap();
        assert!(none.annotations.is_empty());
        assert_eq!(
            none.left_out,
            [
                ("scratch".to_owned(), "not-visible".to_owned()),
                ("bad".to_owned(), "defect-not-visible".to_owned()),
            ]
        );
        // A cover over everything hides it as well.
        let (covered, v) = recipe("occlude", serde_json::json!({"share": 1.0, "gray": 0.0}))
            .apply(&registry, "s", &image)
            .unwrap();
        assert!(covered.rows().flatten().all(|p| *p == 0));
        assert!(v.matrix.is_none());
        assert!(
            v.annotations(shapes, &schema(), &all, 0.25)
                .unwrap()
                .annotations
                .is_empty()
        );

        let mut read = annotation("scratch", Some(shape));
        read.text = Some(ov_core::data::TextContent {
            text: "LOT 7".into(),
            ..Default::default()
        });
        let mut measured = annotation("scratch", None);
        measured.measurement = Some(Default::default());
        let (_, v) = recipe("mirror", serde_json::json!({}))
            .apply(&registry, "s", &image)
            .unwrap();
        let out = v
            .annotations(shapes, &schema(), &[read, measured.clone()], 0.25)
            .unwrap();
        let why: Vec<&str> = out.left_out.iter().map(|(_, w)| w.as_str()).collect();
        assert_eq!(why, ["mirrored-text", "measurement-not-transferable"]);
        // A part that was only turned has its size still.
        let (_, v) = recipe("rotate", serde_json::json!({"angle": 5.0}))
            .apply(&registry, "s", &image)
            .unwrap();
        assert_eq!(
            v.annotations(shapes, &schema(), &[measured], 0.25)
                .unwrap()
                .annotations
                .len(),
            1
        );
    }

    #[test]
    fn landmarks_say_whether_they_are_still_seen() {
        let registry = registry();
        let shapes = Shapes::new(&registry);
        let (image, _) = scene();
        let at =
            |name: &str, x: f64| serde_json::json!({"name": name, "position": {"x": x, "y": 60.0}});
        let g: Geometry = serde_json::from_value(serde_json::json!({
            "type": "std.landmarks",
            "value": {"points": [at("left", 10.0), at("middle", 80.0), at("right", 150.0)]},
        }))
        .unwrap();
        let steps = [
            recipe("translate", serde_json::json!({"x": 30.0})).steps,
            // A bar of a ninth of the area in the centre: x 53 to 107.
            recipe(
                "occlude",
                serde_json::json!({"share": 1.0 / 9.0, "x": 0.5, "y": 0.5}),
            )
            .steps,
        ]
        .concat();
        let (_, v) = Recipe {
            steps,
            ..Recipe::default()
        }
        .apply(&registry, "s", &image)
        .unwrap();
        let out = v
            .annotations(shapes, &schema(), &[annotation("scratch", Some(g))], 0.25)
            .unwrap();
        let points = crate::landmarks_of(out.annotations[0].geometry.as_ref().unwrap());
        assert_eq!(points["left"], ([40.0, 60.0], true));
        assert_eq!(points["middle"], ([110.0, 60.0], true));
        assert!(!points.contains_key("right"));
    }

    #[test]
    fn classes_say_what_may_happen_to_their_images() {
        let registry = registry();
        let (image, shape) = scene();
        let all = [annotation("defect", Some(shape))];
        let steps = |r: &Recipe| {
            let made = r.vary(&registry, &schema(), "s", &image, &all).unwrap();
            made.map(|v| v.variation.steps.len())
        };
        let mut turned = recipe("rotate", serde_json::json!({"angle": 30.0}));
        assert_eq!(steps(&turned), Some(1));
        turned.directional.insert("defect".into());
        assert_eq!(steps(&turned), Some(0));
        // Of another class it says nothing.
        turned.directional = ["board".to_owned()].into();
        assert_eq!(steps(&turned), Some(1));
        // The first 50 columns do not show the thing from 60 to 110.
        let corner = serde_json::json!({"right": 110, "bottom": 70});
        let mut cut = recipe("crop", corner);
        assert_eq!(steps(&cut), Some(1));
        cut.required.insert("defect".into());
        assert_eq!(steps(&cut), None);
    }

    #[test]
    fn recipes_repeat_and_refuse() {
        let registry = registry();
        let (image, _) = scene();
        let mut random = recipe("noise", serde_json::json!({}));
        random.steps[0]
            .ranges
            .insert("deviation".into(), [0.02, 0.1]);
        assert!(random.check(&registry, &schema()).unwrap().is_empty());
        let (a, va) = random.apply(&registry, "s000001", &image).unwrap();
        let (b, vb) = random.apply(&registry, "s000001", &image).unwrap();
        let (c, vc) = random.apply(&registry, "s000002", &image).unwrap();
        assert_eq!((a.data(), &va), (b.data(), &vb));
        assert_ne!(a.data(), c.data());
        assert_ne!(va.steps[0].parameters, vc.steps[0].parameters);
        // The noise has the deviation that was drawn, about zero.
        let d: Vec<f64> = a
            .data()
            .iter()
            .zip(image.data())
            .filter(|(_, o)| **o == 220)
            .map(|(n, o)| f64::from(*n) - f64::from(*o))
            .collect();
        let mean = d.iter().sum::<f64>() / d.len() as f64;
        assert!(mean.abs() < 2.0, "{mean}");

        let code = |r: &Recipe| r.check(&registry, &schema()).unwrap_err().code;
        let mut mirror = recipe("mirror", serde_json::json!({}));
        mirror.forbidden.insert(TransformEffect::Mirroring);
        assert_eq!(code(&mirror), "forbidden-effect");
        assert_eq!(
            code(&recipe("nothing", serde_json::json!({}))),
            "unknown-contribution"
        );
        assert_eq!(
            code(&recipe("rotate", serde_json::json!({}))),
            "invalid-parameter"
        );
        let mut never = recipe("blur", serde_json::json!({"sigma": 3.0}));
        never.steps[0].probability = Some(0.0);
        let (same, v) = never.apply(&registry, "s", &image).unwrap();
        assert!(v.steps.is_empty() && same.data() == image.data());
    }

    #[test]
    fn appearance_changes_as_its_definition_says() {
        let registry = registry();
        let (image, _) = scene();
        let of =
            |id: &str, p: serde_json::Value| recipe(id, p).apply(&registry, "s", &image).unwrap().0;
        // 20 + 0.1 · 255 = 45.5 and 220 + 25.5 cut at white.
        let b = of("brightness", serde_json::json!({"offset": 0.1}));
        assert_eq!((b.row(0)[0], b.row(50)[80]), (46, 246));
        // The mean is 20 + 200 · 1500/19200 = 35.625.
        let c = of("contrast", serde_json::json!({"factor": 0.5}));
        assert_eq!((c.row(0)[0], c.row(50)[80]), (28, 128));
        // A blur keeps the sum, and of a straight edge the middle.
        let s = of("blur", serde_json::json!({"sigma": 2.0}));
        let (l, r) = (f64::from(s.row(55)[59]), f64::from(s.row(55)[60]));
        assert!(((l + r) / 2.0 - 120.0).abs() <= 1.0, "{l} {r}");
        let j = of("jpeg", serde_json::json!({"quality": 100}));
        assert!(
            j.data()
                .iter()
                .zip(image.data())
                .all(|(a, b)| a.abs_diff(*b) < 8)
        );
        assert_ne!(
            of("jpeg", serde_json::json!({"quality": 5})).data(),
            image.data()
        );
    }
}
