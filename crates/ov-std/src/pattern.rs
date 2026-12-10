//! Pattern models and pattern match results (M6-F, ADR 0041).
//!
//! A pattern model is prepared once (`std.pattern.train`: cut, checked,
//! checksummed) and matched many times (`opencv.imgproc.find_pattern`). It
//! is an ordinary value: its template is an immutable image in the model's
//! own frame, whose origin is the pattern's origin. A match's pose maps the
//! model frame into the searched image's frame, so it makes a fixture
//! (`std.fixture.make`).

use ov_core::{
    Affine2, ExecContext, FieldDefinition, FieldId, Image, ImageSpatial, InputDefinition, Literal,
    NodeDefinition, NodeError, NodeTypeId, OutputDefinition, Overlay, OverlayDefinition,
    PixelFormat, PortId, Registrar, RegistryError, Shape, Type, TypeDefinition, TypeId, Value,
    core_types, stateless,
};

use crate::frames::TRANSFORM;
use crate::geometry::{POINT, RECTANGLE};
use crate::quantities::ANGLE;

pub const MODEL: TypeId = TypeId::from_static("std.pattern_model");
pub const MATCH: TypeId = TypeId::from_static("std.pattern_match");

const CATEGORY: &str = "Pattern";

fn f(id: &'static str, v: Value) -> (FieldId, Value) {
    (FieldId::from_static(id), v)
}

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a Value, NodeError> {
    value
        .as_struct()
        .and_then(|s| s.field(name))
        .ok_or_else(|| NodeError::internal(format!("a value without `{name}`")))
}

fn number(value: &Value) -> Result<f64, NodeError> {
    match value {
        Value::Float(v) => Ok(*v),
        Value::Int(v) => Ok(*v as f64),
        Value::Quantity(q) => Ok(q.magnitude()),
        _ => Err(NodeError::internal("not a number")),
    }
}

fn text(value: &Value) -> Result<String, NodeError> {
    match value {
        Value::String(s) => Ok(s.to_string()),
        _ => Err(NodeError::internal("not a string")),
    }
}

fn optional(value: &Value) -> Option<&Value> {
    match value {
        Value::Optional(o) => o.value(),
        other => Some(other),
    }
}

/// FNV-1a, 64 bits: a fixed, dependency-free checksum of the model content.
fn fnv(bytes: impl IntoIterator<Item = u8>, mut hash: u64) -> u64 {
    for b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

const FNV_OFFSET: u64 = 0xCBF2_9CE4_8422_2325;

fn rows(image: &Image) -> impl Iterator<Item = u8> + '_ {
    let w = image.width() as usize * image.format().bytes_per_pixel();
    (0..image.height() as usize).flat_map(move |y| image.row(y)[..w].iter().copied())
}

fn train(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let node = "Train Pattern";
    let image: Image = ctx.input("image")?;
    if image.format() != PixelFormat::Gray8 {
        return Err(NodeError::invalid_input(format!(
            "{node} takes gray8, not {} (convert it first)",
            image.format()
        ))
        .with_code("unsupported-format"));
    }
    let region = ctx.input_value("region")?.clone();
    let name: std::sync::Arc<str> = ctx.input("name")?;
    let frame: std::sync::Arc<str> = ctx.input("frame")?;
    let version: i64 = ctx.input("version")?;
    if name.trim().is_empty() || frame.trim().is_empty() {
        return Err(
            NodeError::invalid_input(format!("{node}: Name and Frame must not be empty"))
                .with_code("invalid-value"),
        );
    }
    let center = field(&region, "center")?;
    if text(field(center, "frame")?)? != image.frame() {
        return Err(NodeError::invalid_input(format!(
            "{node}: the region is not in the image's frame `{}`",
            image.frame()
        ))
        .with_code("frame-mismatch"));
    }
    let inverse = image
        .spatial()
        .to_frame
        .inverse()
        .ok_or_else(|| NodeError::invalid_input(format!("{node}: degenerate placement")))?;
    let (cx, cy) = (number(field(center, "x")?)?, number(field(center, "y")?)?);
    let (rw, rh) = (
        number(field(&region, "width")?)?,
        number(field(&region, "height")?)?,
    );
    let corners: Vec<(f64, f64)> = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)]
        .iter()
        .map(|(u, v)| inverse.apply(cx + u * rw, cy + v * rh))
        .collect();
    let bound = |pick: fn(&(f64, f64)) -> f64, max: bool| {
        let it = corners.iter().map(pick);
        if max {
            it.fold(f64::MIN, f64::max)
        } else {
            it.fold(f64::MAX, f64::min)
        }
    };
    let x0 = bound(|p| p.0, false).round().max(0.0) as u32;
    let y0 = bound(|p| p.1, false).round().max(0.0) as u32;
    let x1 = (bound(|p| p.0, true).round().max(0.0) as u32).min(image.width());
    let y1 = (bound(|p| p.1, true).round().max(0.0) as u32).min(image.height());
    if x1 <= x0 || y1 <= y0 {
        return Err(
            NodeError::invalid_input(format!("{node}: the region covers no pixel"))
                .with_code("roi-outside-image"),
        );
    }
    let (w, h) = (x1 - x0, y1 - y0);
    if w < 8 || h < 8 {
        return Err(NodeError::invalid_input(format!(
            "{node}: the region gives a {w}×{h} template; at least 8×8 pixels are needed"
        ))
        .with_code("pattern-too-small"));
    }
    let cut = |source: &Image| -> Result<Image, NodeError> {
        let data: Vec<u8> = (y0..y1)
            .flat_map(|y| source.row(y as usize)[x0 as usize..x1 as usize].to_vec())
            .collect();
        Image::from_vec(w, h, PixelFormat::Gray8, data)
            .map_err(|e| NodeError::internal(e.to_string()))
    };
    let pixels = cut(&image)?;
    let mask = match optional(ctx.input_value("mask")?) {
        Some(Value::Image(mask)) => {
            if mask.format() != PixelFormat::Gray8
                || (mask.width(), mask.height()) != (image.width(), image.height())
            {
                return Err(NodeError::invalid_input(format!(
                    "{node}: the mask must be gray8 of the image's size"
                ))
                .with_code("size-mismatch"));
            }
            Some(cut(mask)?)
        }
        _ => None,
    };
    // NCC is undefined on a flat template: refuse it here, not at matching.
    let used: Vec<f64> = pixels
        .data()
        .iter()
        .enumerate()
        .filter(|(i, _)| mask.as_ref().is_none_or(|m| m.data()[*i] != 0))
        .map(|(_, v)| f64::from(*v))
        .collect();
    let mean = used.iter().sum::<f64>() / used.len().max(1) as f64;
    let variance = used.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / used.len().max(1) as f64;
    if used.len() < 16 || variance < 1.0 {
        return Err(NodeError::invalid_input(format!(
            "{node}: the template has no contrast (standard deviation {:.2} over {} pixels)",
            variance.sqrt(),
            used.len()
        ))
        .with_code("pattern-without-contrast"));
    }
    // The origin, in the image's frame (default: the region's centre).
    let origin = match optional(ctx.input_value("origin")?) {
        Some(p) => {
            if text(field(p, "frame")?)? != image.frame() {
                return Err(NodeError::invalid_input(format!(
                    "{node}: the origin is not in the image's frame"
                ))
                .with_code("frame-mismatch"));
            }
            (number(field(p, "x")?)?, number(field(p, "y")?)?)
        }
        None => (cx, cy),
    };
    // Template pixel → model frame: the image's placement, shifted so the
    // origin is (0, 0). Scale and rotation of the placement are kept.
    let to = image.spatial().to_frame;
    let template_to_frame = Affine2 {
        a: to.a,
        b: to.b,
        c: to.c,
        d: to.d,
        tx: to.a * f64::from(x0) + to.b * f64::from(y0) + to.tx - origin.0,
        ty: to.c * f64::from(x0) + to.d * f64::from(y0) + to.ty - origin.1,
    };
    let offset = Affine2 {
        tx: f64::from(x0),
        ty: f64::from(y0),
        ..Affine2::IDENTITY
    };
    let spatial = |base: &ImageSpatial| ImageSpatial {
        frame: frame.clone(),
        to_frame: template_to_frame,
        to_source: offset.then(&base.to_source),
        calibration: base.calibration.clone(),
    };
    let template = pixels
        .derived_from(&image)
        .with_spatial(spatial(image.spatial()));
    let mask = mask.map(|m| {
        m.derived_from(&image)
            .with_spatial(spatial(image.spatial()))
    });
    let algorithm = "ov.ncc";
    let mut hash = fnv(rows(&template), FNV_OFFSET);
    hash = fnv(format!("{w}x{h}").bytes(), hash);
    if let Some(m) = &mask {
        hash = fnv(rows(m), hash);
    }
    let a = &template_to_frame;
    hash = fnv(
        [a.a, a.b, a.c, a.d, a.tx, a.ty]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .chain(format!("{algorithm}/{version}/{frame}").bytes()),
        hash,
    );
    let point = |x: f64, y: f64, fr: &str| {
        Value::structure(
            POINT,
            vec![
                f("x", Value::Float(x)),
                f("y", Value::Float(y)),
                f("frame", Value::String(fr.into())),
            ],
        )
    };
    let model = Value::structure(
        MODEL,
        vec![
            f("name", Value::String(name.clone())),
            f("version", Value::Int(version)),
            f("algorithm", Value::String(algorithm.into())),
            f("frame", Value::String(frame.clone())),
            f("template", Value::Image(template)),
            f(
                "mask",
                match mask {
                    Some(m) => Value::some(Value::Image(m)),
                    None => Value::none(core_types::IMAGE.into()),
                },
            ),
            f("origin", point(origin.0, origin.1, image.frame())),
            f("region", region),
            f("source", Value::Int(image.source() as i64)),
            f("checksum", Value::String(format!("{hash:016x}").into())),
        ],
    );
    ctx.set_output("model", model)
}

fn match_overlay(value: &Value) -> Result<Overlay, String> {
    let get = |n: &str| field(value, n).map_err(|e| e.message);
    let position = get("position")?;
    let x = number(field(position, "x").map_err(|e| e.message)?).map_err(|e| e.message)?;
    let y = number(field(position, "y").map_err(|e| e.message)?).map_err(|e| e.message)?;
    let frame = text(field(position, "frame").map_err(|e| e.message)?).map_err(|e| e.message)?;
    let angle = number(get("angle")?).map_err(|e| e.message)?.to_radians();
    let score = number(get("score")?).map_err(|e| e.message)?;
    let model = text(get("model")?).map_err(|e| e.message)?;
    Ok(Overlay::new(frame)
        .with_shape(Shape::Axes {
            x,
            y,
            angle,
            length: 20.0,
            name: model,
        })
        .with_shape(Shape::Label {
            x,
            y,
            text: format!("{score:.3}"),
        }))
}

fn def(id: &'static str, name: &str, ty: impl Into<Type>, description: &str) -> FieldDefinition {
    FieldDefinition::new(FieldId::from_static(id), name, ty).with_description(description)
}

fn input(id: &'static str, name: &str, ty: impl Into<Type>) -> InputDefinition {
    InputDefinition::new(PortId::from_static(id), name, ty)
}

pub fn register(r: &mut Registrar) -> Result<(), RegistryError> {
    let model = TypeDefinition::structure(
        MODEL,
        "Pattern Model",
        "A prepared pattern: what to search for and how it was made. Template (gray8) and \
         Mask are immutable images in the model's Frame, whose (0, 0) is the pattern's \
         origin; Origin and Region record where it was taken from (in the training image's \
         frame), Source that image's acquisition. Name and Version identify it; Checksum \
         (FNV-1a 64 of pixels, mask, placement, algorithm, version and frame) changes \
         whenever anything that affects matching changes. No native object is held.",
        vec![
            def(
                "name",
                "Name",
                core_types::STRING,
                "Identifies the pattern.",
            ),
            def(
                "version",
                "Version",
                core_types::INT,
                "Chosen by whoever trains it.",
            ),
            def(
                "algorithm",
                "Algorithm",
                core_types::STRING,
                "How it is matched (`ov.ncc`).",
            ),
            def(
                "frame",
                "Frame",
                core_types::STRING,
                "The model's coordinate frame.",
            ),
            def(
                "template",
                "Template",
                core_types::IMAGE,
                "The pattern's pixels.",
            ),
            def(
                "mask",
                "Mask",
                Type::optional(core_types::IMAGE.into()),
                "Pixels that count (non-zero); all when none.",
            ),
            def(
                "origin",
                "Origin",
                POINT,
                "The origin, where it was trained.",
            ),
            def("region", "Region", RECTANGLE, "The training region."),
            def(
                "source",
                "Source",
                core_types::INT,
                "Acquisition it was trained from.",
            ),
            def(
                "checksum",
                "Checksum",
                core_types::STRING,
                "Content checksum (hex).",
            ),
        ],
    );
    r.register_type(model.clone());
    r.register_struct_nodes(&model, CATEGORY)?;
    let found = TypeDefinition::structure(
        MATCH,
        "Pattern Match",
        "Where a pattern was found: its origin (Position) and orientation in the searched \
         image's frame, the scale, the normalised correlation Score (−1 to 1; not a \
         probability) and Pose, the transform from the model's frame to the image's frame, \
         usable as a fixture's pose. Rank orders the matches of one search, best first.",
        vec![
            def("model", "Model", core_types::STRING, "The model's name."),
            def(
                "position",
                "Position",
                POINT,
                "The pattern's origin in the image's frame.",
            ),
            def("angle", "Angle", ANGLE, "Rotation of the pattern."),
            def(
                "scale",
                "Scale",
                core_types::FLOAT,
                "Size relative to the model.",
            ),
            def(
                "score",
                "Score",
                core_types::FLOAT,
                "Normalised correlation at the match.",
            ),
            def("pose", "Pose", TRANSFORM, "Model frame → image frame."),
            def("rank", "Rank", core_types::INT, "0 for the best match."),
        ],
    );
    r.register_type(found.clone());
    r.register_struct_nodes(&found, CATEGORY)?;
    r.register_overlay(OverlayDefinition::new(MATCH, match_overlay));
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.pattern.train"),
            "Train Pattern",
        )
        .with_description(
            "Prepares a pattern model from a region of a gray8 image (the pixels of the \
                 region's bounding box): checks it (at least 8×8 pixels: `pattern-too-small`; \
                 contrast in the used pixels: `pattern-without-contrast`), places the template \
                 in the model's Frame with Origin (default: the region's centre) at (0, 0), and \
                 checksums it. Matching is a separate node; a model can be matched in many \
                 images and runs.",
        )
        .with_category(CATEGORY)
        .with_input(input("image", "Image", core_types::IMAGE))
        .with_input(input("region", "Region", RECTANGLE))
        .with_input(
            input("origin", "Origin", Type::optional(POINT.into())).with_default(Literal::Null),
        )
        .with_input(
            input("mask", "Mask", Type::optional(core_types::IMAGE.into()))
                .with_default(Literal::Null)
                .with_description("gray8 of the image's size; non-zero pixels count."),
        )
        .with_input(
            input("name", "Name", core_types::STRING)
                .with_default(Literal::String("pattern".into())),
        )
        .with_input(
            input("frame", "Frame", core_types::STRING)
                .with_default(Literal::String("pattern".into())),
        )
        .with_input(input("version", "Version", core_types::INT).with_default(Literal::Int(1)))
        .with_output(OutputDefinition::new(
            PortId::from_static("model"),
            "Model",
            MODEL,
        )),
        stateless(train),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::run_node;

    fn rectangle(cx: f64, cy: f64, w: f64, h: f64, frame: &str) -> Value {
        Value::structure(
            RECTANGLE,
            vec![
                f(
                    "center",
                    Value::structure(
                        POINT,
                        vec![
                            f("x", Value::Float(cx)),
                            f("y", Value::Float(cy)),
                            f("frame", Value::String(frame.into())),
                        ],
                    ),
                ),
                f("width", Value::Float(w)),
                f("height", Value::Float(h)),
            ],
        )
    }

    fn textured(w: u32, h: u32) -> Image {
        let data = (0..w * h)
            .map(|i| ((i % w) * 7 + (i / w) * 13 % 97) as u8)
            .collect();
        Image::from_vec(w, h, PixelFormat::Gray8, data).unwrap()
    }

    #[test]
    fn training_places_the_template_in_the_model_frame_and_checksums_it() {
        let image = textured(64, 48).with_spatial(ImageSpatial::at("camera", 100.0, 50.0));
        let train = |name: &str, region: Value| {
            run_node(
                "std.pattern.train",
                &[
                    ("image", Value::Image(image.clone())),
                    ("region", region),
                    ("name", Value::String(name.into())),
                ],
            )
        };
        let out = train("p", rectangle(130.0, 70.0, 20.0, 16.0, "camera")).unwrap();
        let model = out[0].1.clone();
        let Value::Image(template) = field(&model, "template").unwrap().clone() else {
            panic!()
        };
        assert_eq!((template.width(), template.height()), (20, 16));
        assert_eq!(template.frame(), "pattern");
        // The region's centre (the default origin) is (0, 0) in the model frame.
        let (x, y) = template.spatial().to_frame.apply(10.0, 8.0);
        assert!(x.abs() < 1e-9 && y.abs() < 1e-9);
        assert_eq!(template.source(), image.source());
        let checksum = text(field(&model, "checksum").unwrap()).unwrap();
        assert_eq!(checksum.len(), 16);
        let again = train("p", rectangle(130.0, 70.0, 20.0, 16.0, "camera")).unwrap();
        assert_eq!(
            text(field(&again[0].1, "checksum").unwrap()).unwrap(),
            checksum
        );
        let moved = train("p", rectangle(131.0, 70.0, 20.0, 16.0, "camera")).unwrap();
        assert_ne!(
            text(field(&moved[0].1, "checksum").unwrap()).unwrap(),
            checksum
        );
        // Refusals.
        let small = train("p", rectangle(130.0, 70.0, 6.0, 6.0, "camera")).unwrap_err();
        assert_eq!(small.code.as_deref(), Some("pattern-too-small"));
        let flat = Image::from_vec(32, 32, PixelFormat::Gray8, vec![9; 1024]).unwrap();
        let error = run_node(
            "std.pattern.train",
            &[
                ("image", Value::Image(flat)),
                ("region", rectangle(16.0, 16.0, 20.0, 20.0, "image")),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("pattern-without-contrast"));
        let error = train("p", rectangle(130.0, 70.0, 20.0, 16.0, "part")).unwrap_err();
        assert_eq!(error.code.as_deref(), Some("frame-mismatch"));
    }
}
