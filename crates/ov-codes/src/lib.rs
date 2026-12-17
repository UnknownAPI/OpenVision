//! Code reading for OpenVision: QR Code, Data Matrix and 1D barcodes,
//! decoded by [rxing](https://github.com/rxing-core/rxing) (a pure Rust
//! port of ZXing, Apache-2.0). An ordinary extension: it depends on
//! `ov-core` only and uses the standard library's point type by its id.
//!
//! Decoded content is untrusted data. The node reports it — text, raw
//! bytes, symbology, position — and never interprets it (no URL, command
//! or file name is acted on); its length is bounded. Reading is a
//! decoding, not a print-quality grading: no ISO/IEC 15415/15416 grade is
//! computed. See docs/code-reading.md.

use std::collections::HashSet;

use ov_core::{
    EnumVariant, ExecContext, Extension, ExtensionId, ExtensionManifest, FieldDefinition, FieldId,
    FunctionDefinition, FunctionError, FunctionId, Image, InputDefinition, Literal, NodeDefinition,
    NodeError, NodeTypeId, OutputDefinition, Overlay, OverlayDefinition, PixelFormat, PortId,
    Registrar, RegistryError, SDK_VERSION, Shape, Type, TypeDefinition, TypeId, Value, VariantId,
    Version, core_types, stateless,
};
use rxing::{BarcodeFormat, DecodeHints, RXingResult};

pub const EXTENSION_ID: &str = "openvision.codes";
pub const CODE: TypeId = TypeId::from_static("codes.code");
pub const SYMBOLOGY: TypeId = TypeId::from_static("codes.symbology");
/// The standard library's point (the extension requires `openvision.std`).
const STD_POINT: TypeId = TypeId::from_static("std.point2d");

/// Most codes one node reports.
const MAX_CODES: i64 = 256;

/// The symbologies the extension decodes and tests: (id, name, rxing
/// format, description). Nothing else is enabled.
const SYMBOLOGIES: [(&str, &str, BarcodeFormat, &str); 8] = [
    (
        "qr_code",
        "QR Code",
        BarcodeFormat::QR_CODE,
        "QR Code (ISO/IEC 18004), models 1 and 2.",
    ),
    (
        "data_matrix",
        "Data Matrix",
        BarcodeFormat::DATA_MATRIX,
        "Data Matrix ECC 200 (ISO/IEC 16022).",
    ),
    (
        "ean_13",
        "EAN-13",
        BarcodeFormat::EAN_13,
        "EAN-13 (ISO/IEC 15420).",
    ),
    ("ean_8", "EAN-8", BarcodeFormat::EAN_8, "EAN-8."),
    ("upc_a", "UPC-A", BarcodeFormat::UPC_A, "UPC-A."),
    ("upc_e", "UPC-E", BarcodeFormat::UPC_E, "UPC-E."),
    (
        "code_128",
        "Code 128",
        BarcodeFormat::CODE_128,
        "Code 128 (ISO/IEC 15417).",
    ),
    (
        "code_39",
        "Code 39",
        BarcodeFormat::CODE_39,
        "Code 39 (ISO/IEC 16388).",
    ),
];

pub struct CodesExtension;

impl Extension for CodesExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static(EXTENSION_ID),
            name: "Code Reading".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: "Reads QR Code, Data Matrix, EAN-13, EAN-8, UPC-A, UPC-E, Code 128 and \
                          Code 39 through rxing (Apache-2.0). Decoding only, no print-quality \
                          grading."
                .into(),
        }
    }

    fn requires(&self) -> Vec<ExtensionId> {
        vec![ExtensionId::from_static("openvision.std")]
    }

    fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
        register(registrar);
        Ok(())
    }
}

fn symbology_of(format: BarcodeFormat) -> Option<&'static str> {
    SYMBOLOGIES
        .iter()
        .find(|(_, _, f, _)| *f == format)
        .map(|(id, ..)| *id)
}

fn point(image: &Image, x: f64, y: f64) -> Value {
    let (fx, fy) = image.spatial().to_frame.apply(x, y);
    Value::structure(
        STD_POINT,
        vec![
            (FieldId::from_static("x"), Value::Float(fx)),
            (FieldId::from_static("y"), Value::Float(fy)),
            (
                FieldId::from_static("frame"),
                Value::String(image.frame().into()),
            ),
        ],
    )
}

fn internal(e: impl ToString) -> NodeError {
    NodeError::internal(e.to_string())
}

/// The text cut to at most `max` bytes at a character boundary, and
/// whether it was cut.
fn bounded(text: &str, max: usize) -> (&str, bool) {
    if text.len() <= max {
        return (text, false);
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    (&text[..end], true)
}

fn code_value(
    image: &Image,
    r: &RXingResult,
    id: &'static str,
    max: usize,
) -> Result<Value, NodeError> {
    let points: Vec<(f64, f64)> = r
        .getPoints()
        .iter()
        .map(|p| (f64::from(p.x), f64::from(p.y)))
        .collect();
    let n = points.len().max(1) as f64;
    let (cx, cy) = points
        .iter()
        .fold((0.0, 0.0), |(sx, sy), (x, y)| (sx + x / n, sy + y / n));
    let (text, truncated) = bounded(r.getText(), max);
    let raw = r.getRawBytes();
    let raw = &raw[..raw.len().min(max)];
    let list = |ty: Type, items: Vec<Value>| Value::list(ty, items).map_err(internal);
    let f = |name: &'static str, v: Value| (FieldId::from_static(name), v);
    Ok(Value::structure(
        CODE,
        vec![
            f(
                "symbology",
                Value::enumeration(SYMBOLOGY, VariantId::from_static(id)),
            ),
            f("text", Value::String(text.into())),
            f(
                "raw_bytes",
                list(
                    core_types::INT.into(),
                    raw.iter().map(|&b| Value::Int(i64::from(b))).collect(),
                )?,
            ),
            f("truncated", Value::Bool(truncated)),
            f(
                "points",
                list(
                    STD_POINT.into(),
                    points.iter().map(|&(x, y)| point(image, x, y)).collect(),
                )?,
            ),
            f("center", point(image, cx, cy)),
        ],
    ))
}

fn read(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    if image.format() != PixelFormat::Gray8 {
        return Err(NodeError::invalid_input(format!(
            "codes are read from gray8 images, not {}; convert it first",
            image.format()
        ))
        .with_code("unsupported-format"));
    }
    let max_codes: i64 = ctx.input("max_codes")?;
    let max_length: i64 = ctx.input("max_length")?;
    if !(1..=MAX_CODES).contains(&max_codes) || !(1..=1 << 20).contains(&max_length) {
        return Err(NodeError::invalid_input(format!(
            "Maximum Codes must be 1 to {MAX_CODES} and Maximum Length 1 to 2²⁰"
        ))
        .with_code("value-out-of-range"));
    }
    let wanted = ctx.input_variant("symbology")?;
    let formats: HashSet<BarcodeFormat> = SYMBOLOGIES
        .iter()
        .filter(|(id, ..)| wanted == "any" || *id == wanted)
        .map(|(_, _, f, _)| *f)
        .collect();
    let mut hints = DecodeHints {
        PossibleFormats: Some(formats),
        TryHarder: Some(ctx.input::<bool>("try_harder")?),
        ..DecodeHints::default()
    };
    let (w, h) = (image.width(), image.height());
    let mut luma = Vec::with_capacity(image.pixel_count());
    for row in image.rows() {
        luma.extend_from_slice(&row[..w as usize]);
    }
    // Nothing found is not an error: an empty list.
    let results = rxing::helpers::detect_multiple_in_luma_with_hints(luma, w, h, &mut hints)
        .unwrap_or_default();
    // One entry per symbol, in reading order (top to bottom, left to right
    // by centre): the multiple reader may find a symbol twice.
    let mut found: Vec<(f64, f64, &'static str, &RXingResult)> = Vec::new();
    for r in &results {
        let Some(id) = symbology_of(*r.getBarcodeFormat()) else {
            continue;
        };
        let pts = r.getPoints();
        let n = pts.len().max(1) as f64;
        let (cx, cy) = pts.iter().fold((0.0, 0.0), |(sx, sy), p| {
            (sx + f64::from(p.x) / n, sy + f64::from(p.y) / n)
        });
        let duplicate = found.iter().any(|(x, y, other, o)| {
            *other == id && o.getText() == r.getText() && (x - cx).hypot(y - cy) < 4.0
        });
        if !duplicate {
            found.push((cx, cy, id, r));
        }
    }
    found.sort_by(|a, b| {
        a.1.total_cmp(&b.1)
            .then(a.0.total_cmp(&b.0))
            .then(a.3.getText().cmp(b.3.getText()))
    });
    found.truncate(max_codes as usize);
    let codes = found
        .iter()
        .map(|(_, _, id, r)| code_value(&image, r, id, max_length as usize))
        .collect::<Result<Vec<_>, _>>()?;
    ctx.set_output("count", Value::Int(codes.len() as i64))?;
    ctx.set_output("found", Value::Bool(!codes.is_empty()))?;
    ctx.set_output("codes", Value::list(CODE.into(), codes).map_err(internal)?)
}

/// A code: its points joined (a quadrilateral or the scan line) and its
/// centre.
fn code_overlay(value: &Value) -> Result<Overlay, String> {
    let s = value.as_struct().ok_or("not a code")?;
    let xy = |p: &Value| -> Result<(f64, f64, String), String> {
        let p = p.as_struct().ok_or("not a point")?;
        let num = |n: &str| match p.field(n) {
            Some(Value::Float(v)) => Ok(*v),
            _ => Err(format!("no {n}")),
        };
        let frame = match p.field("frame") {
            Some(Value::String(f)) => f.to_string(),
            _ => return Err("no frame".into()),
        };
        Ok((num("x")?, num("y")?, frame))
    };
    let (cx, cy, frame) = xy(s.field("center").ok_or("no center")?)?;
    let points = s
        .field("points")
        .and_then(Value::as_list)
        .ok_or("no points")?
        .items()
        .iter()
        .map(|p| xy(p).map(|(x, y, _)| [x, y]))
        .collect::<Result<Vec<_>, _>>()?;
    let closed = points.len() > 2;
    Ok(Overlay::new(frame)
        .with_shape(Shape::Polyline { points, closed })
        .with_shape(Shape::Point { x: cx, y: cy }))
}

/// Whether `text` is digits whose last is the GS1 check digit of the
/// others (EAN-8, EAN-13, UPC-A, GTIN-14, SSCC): weights 3 and 1 from the
/// right, the total a multiple of 10. Not digits, or fewer than two: false.
pub fn gs1_check_digit_valid(text: &str) -> bool {
    let digits: Option<Vec<u32>> = text.chars().map(|c| c.to_digit(10)).collect();
    let Some(digits) = digits else {
        return false;
    };
    if digits.len() < 2 {
        return false;
    }
    let (body, check) = digits.split_at(digits.len() - 1);
    let sum: u32 = body
        .iter()
        .rev()
        .enumerate()
        .map(|(i, d)| if i % 2 == 0 { d * 3 } else { *d })
        .sum();
    (10 - sum % 10) % 10 == check[0]
}

fn register(r: &mut Registrar) {
    r.register_function(
        FunctionDefinition::new(FunctionId::from_static("codes.gs1_check"), core_types::BOOL)
            .with_description(
                "Whether a text is digits ending in the GS1 check digit of the others (EAN-8, \
             EAN-13, UPC-A, GTIN-14, SSCC). False for anything else.",
            )
            .with_param("text", core_types::STRING),
        |args| match args {
            [Value::String(text)] => Ok(Value::Bool(gs1_check_digit_valid(text))),
            _ => Err(FunctionError::new(
                "called with arguments that do not match its signature",
            )),
        },
    );
    let variant = |id: &'static str, name: &str, description: &str| {
        EnumVariant::new(VariantId::from_static(id), name).with_description(description)
    };
    let mut variants = vec![variant("any", "Any", "Every symbology listed here.")];
    variants.extend(
        SYMBOLOGIES
            .iter()
            .map(|(id, name, _, description)| variant(id, name, description)),
    );
    r.register_type(TypeDefinition::enumeration(
        SYMBOLOGY,
        "Symbology",
        "A code symbology the extension reads (and tests). Others are not enabled.",
        variants,
    ));
    let def = |id: &'static str, name: &str, ty: Type, description: &str| {
        FieldDefinition::new(FieldId::from_static(id), name, ty).with_description(description)
    };
    r.register_type(TypeDefinition::structure(
        CODE,
        "Code",
        "A decoded code. Its content is untrusted data from the image: shown and compared, \
         never acted upon.",
        vec![
            def(
                "symbology",
                "Symbology",
                SYMBOLOGY.into(),
                "Any is never reported.",
            ),
            def(
                "text",
                "Text",
                core_types::STRING.into(),
                "The decoded content as text (the decoder's character-set handling), at most \
                 Maximum Length bytes.",
            ),
            def(
                "raw_bytes",
                "Raw Bytes",
                Type::list(core_types::INT.into()),
                "The data codewords as the decoder reports them, 0 to 255 (2D symbols; empty \
                 for 1D), at most Maximum Length.",
            ),
            def(
                "truncated",
                "Truncated",
                core_types::BOOL.into(),
                "The text was longer than Maximum Length and was cut.",
            ),
            def(
                "points",
                "Points",
                Type::list(STD_POINT.into()),
                "Where the decoder located it, in the image's frame: finder patterns or \
                 corners of a 2D symbol, the ends of the scan line of a 1D one.",
            ),
            def(
                "center",
                "Center",
                STD_POINT.into(),
                "The mean of the points.",
            ),
        ],
    ));
    r.register_overlay(OverlayDefinition::new(CODE, code_overlay));
    let input = |id: &'static str, name: &str, ty: Type| {
        InputDefinition::new(PortId::from_static(id), name, ty)
    };
    let output = |id: &'static str, name: &str, ty: Type| {
        OutputDefinition::new(PortId::from_static(id), name, ty)
    };
    r.register_node(
        NodeDefinition::new(NodeTypeId::from_static("codes.read"), "Read Codes")
            .with_description(
                "Finds and decodes codes in a gray8 image: QR Code, Data \
                Matrix, EAN-13, EAN-8, UPC-A, UPC-E, Code 128 and Code 39 \
                (rxing). Each code is reported once, in reading order, with \
                its symbology, text, raw bytes and position; finding nothing \
                is an empty list, not an error. Decoding only: there is no \
                print-quality grading. Codes: `unsupported-format`, \
                `value-out-of-range`.",
            )
            .with_category("Codes")
            .with_input(input("image", "Image", core_types::IMAGE.into()))
            .with_input(
                input("symbology", "Symbology", SYMBOLOGY.into())
                    .with_default(Literal::String("any".into()))
                    .with_description("Read only this symbology, or any of them."),
            )
            .with_input(
                input("try_harder", "Try Harder", core_types::BOOL.into())
                    .with_default(Literal::Bool(true))
                    .with_description("Spend more time looking (rotated 1D codes, more rows).")
                    .advanced(),
            )
            .with_input(
                input("max_codes", "Maximum Codes", core_types::INT.into())
                    .with_default(Literal::Int(16))
                    .with_range(Some(1.0), Some(MAX_CODES as f64))
                    .with_description("At most this many codes are reported."),
            )
            .with_input(
                input("max_length", "Maximum Length", core_types::INT.into())
                    .with_default(Literal::Int(4096))
                    .with_range(Some(1.0), Some(f64::from(1 << 20)))
                    .with_description("Bytes of text and raw bytes kept per code.")
                    .advanced(),
            )
            .with_output(output("codes", "Codes", Type::list(CODE.into())))
            .with_output(output("count", "Count", core_types::INT.into()))
            .with_output(output("found", "Found", core_types::BOOL.into())),
        stateless(read),
    );
}

#[cfg(test)]
mod tests;
