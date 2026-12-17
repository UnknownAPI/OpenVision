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
    PixelFormat, Placement, PortId, Registrar, RegistryError, ResourceCodec, ResourceError,
    ResourceFile, ResourceFormatDefinition, ResourceSummary, Shape, Type, TypeDefinition, TypeId,
    Value, core_types, stateless,
};

use crate::frames::{TRANSFORM, Tf};
use crate::geometry::{POINT, RECTANGLE};
use crate::overlays::{placement, source_bits};
use crate::quantities::ANGLE;

pub const MODEL: TypeId = TypeId::from_static("std.pattern_model");
pub const MATCH: TypeId = TypeId::from_static("std.pattern_match");

const CATEGORY: &str = "Pattern";

pub(crate) fn f(id: &'static str, v: Value) -> (FieldId, Value) {
    (FieldId::from_static(id), v)
}

pub(crate) fn field<'a>(value: &'a Value, name: &str) -> Result<&'a Value, NodeError> {
    value
        .as_struct()
        .and_then(|s| s.field(name))
        .ok_or_else(|| NodeError::internal(format!("a value without `{name}`")))
}

pub(crate) fn number(value: &Value) -> Result<f64, NodeError> {
    match value {
        Value::Float(v) => Ok(*v),
        Value::Int(v) => Ok(*v as f64),
        Value::Quantity(q) => Ok(q.magnitude()),
        _ => Err(NodeError::internal("not a number")),
    }
}

pub(crate) fn text(value: &Value) -> Result<String, NodeError> {
    match value {
        Value::String(s) => Ok(s.to_string()),
        _ => Err(NodeError::internal("not a string")),
    }
}

pub(crate) fn optional(value: &Value) -> Option<&Value> {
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
    let used: Vec<f64> = (0..pixels.height() as usize)
        .flat_map(|y| {
            let inside = mask.as_ref().map(|mask| mask.row(y));
            (pixels.row(y).iter().enumerate())
                .filter(move |(x, _)| inside.is_none_or(|mask| mask[*x] != 0))
                .map(|(_, v)| f64::from(*v))
        })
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
    let algorithm = ALGORITHM;
    let checksum = checksum(&template, mask.as_ref(), algorithm, version, &frame);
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
            f("checksum", Value::String(checksum.into())),
        ],
    );
    ctx.set_output("model", model)
}

/// The algorithm of the models this module prepares.
const ALGORITHM: &str = "ov.ncc";

/// The checksum of a model's content: template pixels and size, mask,
/// placement in the model frame, algorithm, version and frame (FNV-1a 64,
/// hex).
fn checksum(
    template: &Image,
    mask: Option<&Image>,
    algorithm: &str,
    version: i64,
    frame: &str,
) -> String {
    let mut hash = fnv(rows(template), FNV_OFFSET);
    hash = fnv(
        format!("{}x{}", template.width(), template.height()).bytes(),
        hash,
    );
    if let Some(m) = mask {
        hash = fnv(rows(m), hash);
    }
    let a = &template.spatial().to_frame;
    hash = fnv(
        [a.a, a.b, a.c, a.d, a.tx, a.ty]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .chain(format!("{algorithm}/{version}/{frame}").bytes()),
        hash,
    );
    format!("{hash:016x}")
}

/// The file format of a saved pattern model (`*.ovpattern.json`).
pub const FILE_FORMAT: &str = "openvision.pattern";
/// Its version.
pub const FILE_FORMAT_VERSION: u32 = 1;

/// The template and mask files written beside a model file: for the stem
/// `bracket`, `bracket.template.png` and `bracket.mask.png`.
fn image_names(stem: &str) -> (String, String) {
    (format!("{stem}.template.png"), format!("{stem}.mask.png"))
}

fn resource_error(code: &'static str, message: String) -> ResourceError {
    ResourceError::new(code, message)
}

fn invalid_file(message: String) -> ResourceError {
    ResourceError::new("invalid-pattern-file", message)
}

fn png(image: &Image) -> Result<Vec<u8>, ResourceError> {
    let data: Vec<u8> = rows(image).collect();
    let buffer =
        image::GrayImage::from_raw(image.width(), image.height(), data).ok_or_else(|| {
            resource_error(
                "invalid-pattern-model",
                "a template of inconsistent size".into(),
            )
        })?;
    let mut bytes = std::io::Cursor::new(Vec::new());
    buffer
        .write_to(&mut bytes, image::ImageFormat::Png)
        .map_err(|e| resource_error("write-failed", format!("cannot encode a PNG: {e}")))?;
    Ok(bytes.into_inner())
}

/// Saves and reads pattern models (ADR 0041, ADR 0042): a JSON description
/// (its fields, the template's placement in the model frame and the
/// checksum) with the template and mask as lossless PNG files beside it.
/// Images never pass through the JSON, and the training image's `source`
/// (an acquisition of one run) is not written.
pub struct PatternCodec;

impl PatternCodec {
    fn document(model: &Value, stem: &str) -> Result<Vec<ResourceFile>, NodeError> {
        if model.value_type() != MODEL {
            return Err(NodeError::invalid_input(format!(
                "a pattern model is needed, not a value of type `{}`",
                model.value_type()
            ))
            .with_code("type-mismatch"));
        }
        let Value::Image(template) = field(model, "template")? else {
            return Err(NodeError::internal("a template that is not an image"));
        };
        let mask = match optional(field(model, "mask")?) {
            Some(Value::Image(m)) => Some(m.clone()),
            _ => None,
        };
        let (template_name, mask_name) = image_names(stem);
        let point = |v: &Value| -> Result<ov_core::serde_json::Value, NodeError> {
            Ok(ov_core::serde_json::json!({
                "x": number(field(v, "x")?)?,
                "y": number(field(v, "y")?)?,
                "frame": text(field(v, "frame")?)?,
            }))
        };
        let region = field(model, "region")?;
        let a = template.spatial().to_frame;
        let document = ov_core::serde_json::json!({
            "format": FILE_FORMAT,
            "format_version": FILE_FORMAT_VERSION,
            "name": text(field(model, "name")?)?,
            "version": number(field(model, "version")?)? as i64,
            "algorithm": text(field(model, "algorithm")?)?,
            "frame": text(field(model, "frame")?)?,
            "origin": point(field(model, "origin")?)?,
            "region": {
                "center": point(field(region, "center")?)?,
                "width": number(field(region, "width")?)?,
                "height": number(field(region, "height")?)?,
            },
            "template": template_name,
            "mask": mask.as_ref().map(|_| mask_name.clone()),
            "placement": [a.a, a.b, a.c, a.d, a.tx, a.ty],
            "checksum": text(field(model, "checksum")?)?,
        });
        let json = ov_core::serde_json::to_string_pretty(&document)
            .map_err(|e| NodeError::internal(e.to_string()))?;
        let mut files = vec![ResourceFile {
            name: format!("{stem}{SUFFIX}"),
            bytes: (json + "\n").into_bytes(),
        }];
        let to_node = |e: ResourceError| NodeError::internal(e.message);
        files.push(ResourceFile {
            name: template_name,
            bytes: png(template).map_err(to_node)?,
        });
        if let Some(m) = &mask {
            files.push(ResourceFile {
                name: mask_name,
                bytes: png(m).map_err(to_node)?,
            });
        }
        Ok(files)
    }
}

impl ResourceCodec for PatternCodec {
    fn encode(&self, value: &Value, stem: &str) -> Result<Vec<ResourceFile>, ResourceError> {
        Self::document(value, stem).map_err(|e| {
            let code = if e.code.as_deref() == Some("type-mismatch") {
                "type-mismatch"
            } else {
                "invalid-pattern-model"
            };
            ResourceError::new(code, e.message)
        })
    }

    fn version_of(&self, main: &[u8]) -> Result<u32, ResourceError> {
        let doc: ov_core::serde_json::Value = ov_core::serde_json::from_slice(main)
            .map_err(|e| invalid_file(format!("not JSON: {e}")))?;
        if doc
            .get("format")
            .and_then(ov_core::serde_json::Value::as_str)
            != Some(FILE_FORMAT)
        {
            return Err(invalid_file(format!("not an {FILE_FORMAT} file")));
        }
        doc.get("format_version")
            .and_then(ov_core::serde_json::Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .filter(|v| *v > 0)
            .ok_or_else(|| invalid_file("`format_version` must be a positive integer".into()))
    }

    fn decode(
        &self,
        main: &[u8],
        companion: &mut dyn FnMut(&str) -> Result<Vec<u8>, ResourceError>,
    ) -> Result<Value, ResourceError> {
        decode_model(main, companion)
    }

    fn summarize(&self, value: &Value) -> ResourceSummary {
        let text_of = |name: &str| match field(value, name) {
            Ok(Value::String(s)) => Some(s.to_string()),
            Ok(Value::Int(i)) => Some(i.to_string()),
            _ => None,
        };
        let mut details = std::collections::BTreeMap::new();
        for name in ["algorithm", "frame", "version"] {
            if let Some(t) = text_of(name) {
                details.insert(name.to_owned(), t);
            }
        }
        if let Ok(Value::Image(t)) = field(value, "template") {
            details.insert(
                "template".to_owned(),
                format!("{}×{} gray8", t.width(), t.height()),
            );
        }
        let masked = matches!(field(value, "mask").map(optional), Ok(Some(_)));
        details.insert(
            "mask".to_owned(),
            if masked { "yes" } else { "none" }.to_owned(),
        );
        ResourceSummary {
            tables: Vec::new(),
            name: text_of("name"),
            checksum: text_of("checksum"),
            details,
        }
    }
}

/// The suffix of a model file.
pub const SUFFIX: &str = ".ovpattern.json";

/// The resource format of `std.pattern_model` (ADR 0042), loaded in a
/// workflow by `std.pattern.load`.
pub fn resource_format() -> ResourceFormatDefinition {
    ResourceFormatDefinition::new(
        MODEL,
        FILE_FORMAT,
        FILE_FORMAT_VERSION,
        SUFFIX,
        "A pattern model: a JSON description with the template and mask as PNG files beside it, \
         verified by its checksum when read.",
        std::sync::Arc::new(PatternCodec),
    )
    .with_max_bytes(64 * 1024 * 1024)
    .with_loader(
        NodeTypeId::from_static("std.pattern.load"),
        PortId::from_static("path"),
    )
}

fn decode_model(
    main: &[u8],
    companion: &mut dyn FnMut(&str) -> Result<Vec<u8>, ResourceError>,
) -> Result<Value, ResourceError> {
    let doc: ov_core::serde_json::Value = ov_core::serde_json::from_slice(main)
        .map_err(|e| invalid_file(format!("not JSON: {e}")))?;
    let get = |key: &str| {
        doc.get(key)
            .ok_or_else(|| invalid_file(format!("no `{key}`")))
    };
    let string = |v: &ov_core::serde_json::Value, key: &str| -> Result<String, ResourceError> {
        v.get(key)
            .and_then(ov_core::serde_json::Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| invalid_file(format!("`{key}` must be text")))
    };
    let float = |v: &ov_core::serde_json::Value, key: &str| -> Result<f64, ResourceError> {
        v.get(key)
            .and_then(ov_core::serde_json::Value::as_f64)
            .ok_or_else(|| invalid_file(format!("`{key}` must be a number")))
    };
    if doc
        .get("format")
        .and_then(ov_core::serde_json::Value::as_str)
        != Some(FILE_FORMAT)
    {
        return Err(invalid_file(format!("not an {FILE_FORMAT} file")));
    }
    let version_of_file = get("format_version")?.as_u64().unwrap_or(0);
    if version_of_file != u64::from(FILE_FORMAT_VERSION) {
        return Err(ResourceError::new(
            "incompatible-resource-version",
            format!("format version {version_of_file}; this build reads {FILE_FORMAT_VERSION}"),
        ));
    }
    let name = string(&doc, "name")?;
    let frame = string(&doc, "frame")?;
    let algorithm = string(&doc, "algorithm")?;
    let version = get("version")?
        .as_i64()
        .ok_or_else(|| invalid_file("`version` must be an integer".into()))?;
    let placement: Vec<f64> = get("placement")?
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(ov_core::serde_json::Value::as_f64)
                .collect()
        })
        .unwrap_or_default();
    let [a, b, c, d, tx, ty] = placement[..] else {
        return Err(invalid_file("`placement` must be six numbers".into()));
    };
    let spatial = ImageSpatial {
        frame: frame.as_str().into(),
        to_frame: Affine2 { a, b, c, d, tx, ty },
        ..ImageSpatial::default()
    };
    let mut gray = |file: &str| -> Result<Image, ResourceError> {
        let bytes = companion(file)?;
        let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
            .map_err(|e| invalid_file(format!("`{file}` is not a PNG image: {e}")))?;
        let image::DynamicImage::ImageLuma8(buffer) = decoded else {
            return Err(invalid_file(format!("`{file}` is not 8-bit gray")));
        };
        let (w, h) = (buffer.width(), buffer.height());
        let image = Image::from_vec(w, h, PixelFormat::Gray8, buffer.into_raw())
            .map_err(|e| invalid_file(format!("`{file}`: {e}")))?;
        Ok(image.with_spatial(spatial.clone()))
    };
    let template = gray(&string(&doc, "template")?)?;
    let source = template.source() as i64;
    let mask = match get("mask")? {
        ov_core::serde_json::Value::Null => None,
        ov_core::serde_json::Value::String(file) => {
            let m = gray(file)?;
            if (m.width(), m.height()) != (template.width(), template.height()) {
                return Err(invalid_file(
                    "the mask and the template differ in size".into(),
                ));
            }
            Some(m)
        }
        _ => return Err(invalid_file("`mask` must be a file name or null".into())),
    };
    let stored = string(&doc, "checksum")?;
    let actual = checksum(&template, mask.as_ref(), &algorithm, version, &frame);
    if stored != actual {
        return Err(ResourceError::new(
            "checksum-mismatch",
            format!(
                "the checksum is {actual}, not {stored} as recorded: the model's files were \
                 changed or belong to another model"
            ),
        ));
    }
    let point = |v: &ov_core::serde_json::Value| -> Result<Value, ResourceError> {
        Ok(Value::structure(
            POINT,
            vec![
                f("x", Value::Float(float(v, "x")?)),
                f("y", Value::Float(float(v, "y")?)),
                f("frame", Value::String(string(v, "frame")?.into())),
            ],
        ))
    };
    let region = get("region")?;
    let region = Value::structure(
        RECTANGLE,
        vec![
            f(
                "center",
                point(
                    region
                        .get("center")
                        .ok_or_else(|| invalid_file("the region has no centre".into()))?,
                )?,
            ),
            f("width", Value::Float(float(region, "width")?)),
            f("height", Value::Float(float(region, "height")?)),
        ],
    );
    Ok(Value::structure(
        MODEL,
        vec![
            f("name", Value::String(name.into())),
            f("version", Value::Int(version)),
            f("algorithm", Value::String(algorithm.into())),
            f("frame", Value::String(frame.into())),
            f("template", Value::Image(template)),
            f(
                "mask",
                match mask {
                    Some(m) => Value::some(Value::Image(m)),
                    None => Value::none(core_types::IMAGE.into()),
                },
            ),
            f("origin", point(get("origin")?)?),
            f("region", region),
            // The training image's acquisition means nothing outside its
            // run: a loaded model's source is its template's.
            f("source", Value::Int(source)),
            f("checksum", Value::String(stored.into())),
        ],
    ))
}

/// Reads a model file and checks it (format and version, the template and
/// mask files, the checksum), through the generic resource reader. Codes:
/// `pattern-not-found` for a missing file, `invalid-pattern-file`,
/// `checksum-mismatch`, and the reader's own (`resource-too-large`, …).
pub fn read_model(path: &std::path::Path) -> Result<Value, NodeError> {
    read_model_files(path).map(|read| read.value)
}

fn read_model_files(path: &std::path::Path) -> Result<ov_core::ReadResource, NodeError> {
    ov_core::read_resource(&resource_format(), path).map_err(|e| {
        let code = match e.code {
            "resource-not-found" => "pattern-not-found",
            other => other,
        };
        let shown = path.display();
        NodeError::invalid_input(format!("pattern model `{shown}`: {}", e.message)).with_code(code)
    })
}

fn load(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let path: std::sync::Arc<str> = ctx.input("path")?;
    let full = ctx.resolve_path(&path);
    let read = read_model_files(&full)?;
    for file in read.files {
        ctx.depends_on(file);
    }
    ctx.set_output("model", read.value)
}

/// A match places the model's frame in the searched image's frame, for the
/// images of the acquisition it was found in: the model (its template and
/// origin) can be drawn over the image, and views linked through it.
fn match_placement(value: &Value) -> Result<Placement, String> {
    let pose = Tf::read(field(value, "pose").map_err(|e| e.message)?)?;
    let source = match field(value, "source").map_err(|e| e.message)? {
        Value::Int(source) => source_bits(*source)?,
        _ => return Err("the source is not an integer".into()),
    };
    Ok(placement(&pose, Some(source)))
}

/// A model's frame is the training image's frame moved to the origin (no
/// rotation or scale, see `train`): placed there for the training
/// image's acquisition only. A loaded model's source is its template's,
/// so it places nothing over other images.
fn model_placement(value: &Value) -> Result<Placement, String> {
    let get = |n: &str| field(value, n).map_err(|e| e.message);
    let origin = get("origin")?;
    let coordinate = |n: &str| -> Result<f64, String> {
        number(field(origin, n).map_err(|e| e.message)?).map_err(|e| e.message)
    };
    let source = match get("source")? {
        Value::Int(source) => source_bits(*source)?,
        _ => return Err("the source is not an integer".into()),
    };
    Ok(Placement {
        from: text(get("frame")?).map_err(|e| e.message)?,
        to: text(field(origin, "frame").map_err(|e| e.message)?).map_err(|e| e.message)?,
        x: coordinate("x")?,
        y: coordinate("y")?,
        angle: 0.0,
        scale: 1.0,
        source: Some(source),
    })
}

/// A model drawn in its own frame: the outline of its template (the
/// training region as used) and axes at the origin, named after the model.
/// Drawn over the template, or through a match over a searched image.
fn model_overlay(value: &Value) -> Result<Overlay, String> {
    let get = |n: &str| field(value, n).map_err(|e| e.message);
    let frame = text(get("frame")?).map_err(|e| e.message)?;
    let name = text(get("name")?).map_err(|e| e.message)?;
    let Value::Image(template) = get("template")? else {
        return Err("the template is not an image".into());
    };
    let to_frame = template.spatial().to_frame;
    let (w, h) = (f64::from(template.width()), f64::from(template.height()));
    let corners = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]
        .iter()
        .map(|&(x, y)| {
            let (x, y) = to_frame.apply(x, y);
            [x, y]
        })
        .collect();
    Ok(Overlay::new(frame)
        .with_shape(Shape::Polyline {
            points: corners,
            closed: true,
        })
        .with_shape(Shape::Axes {
            x: 0.0,
            y: 0.0,
            angle: 0.0,
            length: 20.0,
            name,
        }))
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
    r.register_overlay(
        OverlayDefinition::new(MODEL, model_overlay).with_placement(model_placement),
    );
    r.register_resource_format(resource_format());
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
            def(
                "source",
                "Source",
                core_types::INT,
                "Acquisition the match was found in: the pose applies to its images only.",
            ),
        ],
    );
    r.register_type(found.clone());
    r.register_struct_nodes(&found, CATEGORY)?;
    r.register_overlay(
        OverlayDefinition::new(MATCH, match_overlay).with_placement(match_placement),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.pattern.train"),
            "Train Pattern",
        )
        .with_description(
            "Creates a pattern model from a region of a gray8 image, using \
            the pixels of the region's bounding box. The region must be at \
            least 8 × 8 pixels (`pattern-too-small`) and have contrast in the \
            pixels used (`pattern-without-contrast`). The template is placed \
            in the model's Frame with Origin (by default the centre of the \
            region) at (0, 0), and a checksum identifies it. Searching is done \
            by Find Shape; one model can be searched for in any number of \
            images.",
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
    r.register_node(
        NodeDefinition::new(NodeTypeId::from_static("std.pattern.load"), "Load Pattern")
            .with_description(
                "Loads a pattern model saved with `ov pattern save` (a `*.ovpattern.json` \
                 file with its template and mask PNG files beside it). Relative paths resolve \
                 against the run's base directory. The content is checked against the \
                 recorded checksum (`checksum-mismatch`); a missing file is \
                 `pattern-not-found`, a malformed one `invalid-pattern-file`.",
            )
            .with_category(CATEGORY)
            .with_input(input("path", "Path", core_types::STRING))
            .with_output(OutputDefinition::new(
                PortId::from_static("model"),
                "Model",
                MODEL,
            ))
            // Reads the file system: results depend on external state.
            .with_capabilities(ov_core::Capabilities::READS_FILES),
        stateless(load),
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

    #[test]
    fn a_saved_model_loads_with_the_same_content_and_refuses_changes() {
        let dir = std::env::temp_dir().join(format!("ov-std-pattern-file-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let image = textured(64, 48).with_spatial(ImageSpatial::at("camera", 100.0, 50.0));
        let mut mask = vec![0u8; 64 * 48];
        for y in 10..40 {
            for x in 20..50 {
                mask[y * 64 + x] = 255;
            }
        }
        let mask = Image::from_vec(64, 48, PixelFormat::Gray8, mask).unwrap();
        let model = run_node(
            "std.pattern.train",
            &[
                ("image", Value::Image(image)),
                ("region", rectangle(135.0, 75.0, 30.0, 28.0, "camera")),
                ("mask", Value::some(Value::Image(mask))),
                ("name", Value::String("bracket".into())),
                ("frame", Value::String("bracket".into())),
                ("version", Value::Int(3)),
            ],
        )
        .unwrap()[0]
            .1
            .clone();
        let path = dir.join("bracket.ovpattern.json");
        let written = PatternCodec.encode(&model, "bracket").unwrap();
        assert_eq!(written.len(), 3);
        for file in &written {
            std::fs::write(dir.join(&file.name), &file.bytes).unwrap();
        }
        assert!(dir.join("bracket.template.png").exists());
        assert!(dir.join("bracket.mask.png").exists());

        // Through the node, with a path relative to the base directory.
        let loaded = crate::test_support::run_node_in(
            "std.pattern.load",
            &[("path", Value::String("bracket.ovpattern.json".into()))],
            &dir,
        )
        .unwrap()[0]
            .1
            .clone();
        for name in [
            "name",
            "version",
            "algorithm",
            "frame",
            "origin",
            "region",
            "checksum",
        ] {
            assert_eq!(
                format!("{:?}", field(&loaded, name).unwrap()),
                format!("{:?}", field(&model, name).unwrap()),
                "{name}"
            );
        }
        let image_of = |v: &Value, name: &str| match optional(field(v, name).unwrap()) {
            Some(Value::Image(i)) => i.clone(),
            other => panic!("{other:?}"),
        };
        for name in ["template", "mask"] {
            let (a, b) = (image_of(&model, name), image_of(&loaded, name));
            assert_eq!(a.data(), b.data(), "{name}");
            assert_eq!(a.frame(), b.frame());
            assert_eq!(
                format!("{:?}", a.spatial().to_frame),
                format!("{:?}", b.spatial().to_frame)
            );
        }

        // A changed template no longer matches the recorded checksum.
        let template = dir.join("bracket.template.png");
        let mut changed = image::open(&template).unwrap().to_luma8();
        changed.put_pixel(3, 3, image::Luma([changed.get_pixel(3, 3)[0] ^ 0xFF]));
        changed.save(&template).unwrap();
        let error = read_model(&path).unwrap_err();
        assert_eq!(error.code.as_deref(), Some("checksum-mismatch"));
        // A missing file and another format.
        let error = read_model(&dir.join("absent.ovpattern.json")).unwrap_err();
        assert_eq!(error.code.as_deref(), Some("pattern-not-found"));
        std::fs::write(
            dir.join("other.ovpattern.json"),
            r#"{"format": "openvision.workflow"}"#,
        )
        .unwrap();
        let error = read_model(&dir.join("other.ovpattern.json")).unwrap_err();
        assert_eq!(error.code.as_deref(), Some("invalid-pattern-file"));
        // Only a pattern model can be written.
        let error = PatternCodec.encode(&Value::Int(1), "x").unwrap_err();
        assert_eq!(error.code, "type-mismatch");
        // A file naming a companion outside its folder is refused.
        let escaping = std::fs::read_to_string(&path)
            .unwrap()
            .replace("bracket.template.png", "../bracket.template.png");
        std::fs::write(dir.join("escape.ovpattern.json"), escaping).unwrap();
        let error = read_model(&dir.join("escape.ovpattern.json")).unwrap_err();
        assert_eq!(error.code.as_deref(), Some("invalid-resource-name"));
        // A newer format version is refused before anything else is read.
        let newer = std::fs::read_to_string(&path)
            .unwrap()
            .replace("\"format_version\": 1", "\"format_version\": 2");
        std::fs::write(dir.join("newer.ovpattern.json"), newer).unwrap();
        let error = read_model(&dir.join("newer.ovpattern.json")).unwrap_err();
        assert_eq!(error.code.as_deref(), Some("incompatible-resource-version"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
