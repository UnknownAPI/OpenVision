//! Codes encoded by rxing's writers, drawn into images and read back: every
//! symbology the extension declares, several codes at once, placement,
//! untrusted and long content, filters and refusals. Deterministic.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;

use ov_core::{Affine2, CancellationToken, ExecContext, ImageSpatial, NodeTypeId, Registry, Type};
use rxing::{EncodeHints, MultiFormatWriter, Writer};

use super::*;

fn registry() -> Registry {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&CodesExtension).unwrap();
    registry
}

fn run(inputs: &[(&str, Value)]) -> Result<Vec<(PortId, Value)>, NodeError> {
    let registry = registry();
    let registered = registry
        .node(&NodeTypeId::new("codes.read").unwrap())
        .unwrap();
    let mut instance = registered.factory.create().unwrap();
    let mut values: Vec<(PortId, Value)> = inputs
        .iter()
        .map(|(p, v)| (PortId::new(*p).unwrap(), v.clone()))
        .collect();
    for input in &registered.definition.inputs {
        if !values.iter().any(|(p, _)| p == &input.id)
            && let Some(default) = &input.default
        {
            values.push((
                input.id.clone(),
                registry.value_from_literal(default, &input.ty).unwrap(),
            ));
        }
    }
    let types: Vec<(PortId, Type)> = registered
        .definition
        .outputs
        .iter()
        .map(|o| (o.id.clone(), o.ty.clone()))
        .collect();
    let mut outputs = Vec::new();
    let cancel = CancellationToken::new();
    let mut ctx =
        ExecContext::new(&values, &mut outputs, &cancel, Path::new(".")).with_output_types(&types);
    instance.execute(&mut ctx)?;
    Ok(outputs)
}

/// A white canvas with codes drawn at (x, y), each module `scale` pixels.
struct Canvas {
    w: usize,
    h: usize,
    pixels: Vec<u8>,
}

impl Canvas {
    fn new(w: usize, h: usize) -> Canvas {
        Canvas {
            w,
            h,
            pixels: vec![235; w * h],
        }
    }

    fn draw(&mut self, format: BarcodeFormat, text: &str, x: usize, y: usize, size: (i32, i32)) {
        let hints = EncodeHints {
            Margin: Some("0".into()),
            ..EncodeHints::default()
        };
        let m = MultiFormatWriter
            .encode_with_hints(text, &format, size.0, size.1, &hints)
            .unwrap();
        for j in 0..m.getHeight() {
            for i in 0..m.getWidth() {
                if m.get(i, j) {
                    let (px, py) = (x + i as usize, y + j as usize);
                    self.pixels[py * self.w + px] = 20;
                }
            }
        }
    }

    fn image(self) -> Image {
        Image::from_vec(
            self.w as u32,
            self.h as u32,
            PixelFormat::Gray8,
            self.pixels,
        )
        .unwrap()
    }
}

fn codes(outputs: &[(PortId, Value)]) -> Vec<(String, String)> {
    let list = outputs
        .iter()
        .find(|(p, _)| p.as_str() == "codes")
        .unwrap()
        .1
        .as_list()
        .unwrap()
        .items()
        .to_vec();
    list.iter()
        .map(|c| {
            let s = c.as_struct().unwrap();
            let symbology = s
                .field("symbology")
                .unwrap()
                .as_enum()
                .unwrap()
                .variant()
                .as_str()
                .to_owned();
            let Some(Value::String(text)) = s.field("text") else {
                panic!()
            };
            (symbology, text.to_string())
        })
        .collect()
}

fn first_code(outputs: &[(PortId, Value)]) -> Value {
    outputs
        .iter()
        .find(|(p, _)| p.as_str() == "codes")
        .unwrap()
        .1
        .as_list()
        .unwrap()
        .items()[0]
        .clone()
}

#[test]
fn every_declared_symbology_is_read() {
    let cases = [
        (
            BarcodeFormat::QR_CODE,
            "qr_code",
            "OV-1234 lot 7",
            (120, 120),
        ),
        (
            BarcodeFormat::DATA_MATRIX,
            "data_matrix",
            "SN 0042",
            (120, 120),
        ),
        (BarcodeFormat::EAN_13, "ean_13", "4006381333931", (190, 60)),
        (BarcodeFormat::EAN_8, "ean_8", "96385074", (134, 60)),
        (BarcodeFormat::UPC_A, "upc_a", "036000291452", (190, 60)),
        (BarcodeFormat::UPC_E, "upc_e", "01234565", (102, 60)),
        (BarcodeFormat::CODE_128, "code_128", "ABC-123/x", (220, 60)),
        (BarcodeFormat::CODE_39, "code_39", "PART-77", (260, 60)),
    ];
    assert_eq!(
        cases.len(),
        SYMBOLOGIES.len(),
        "every declared symbology is tested"
    );
    for (format, id, text, size) in cases {
        let mut canvas = Canvas::new(300, 160);
        canvas.draw(format, text, 20, 20, size);
        let o = run(&[("image", Value::Image(canvas.image()))]).unwrap();
        assert_eq!(codes(&o), vec![(id.to_owned(), text.to_owned())], "{id}");
    }
}

#[test]
fn several_codes_are_reported_once_in_reading_order_with_positions() {
    // Centres at y ≈ 75, 190 and 280 (a 1D code's points are its scan line).
    let mut canvas = Canvas::new(400, 340);
    canvas.draw(BarcodeFormat::DATA_MATRIX, "B-low", 250, 140, (100, 100));
    canvas.draw(BarcodeFormat::QR_CODE, "A-top", 30, 20, (110, 110));
    canvas.draw(BarcodeFormat::EAN_13, "4006381333931", 20, 250, (190, 60));
    let image = canvas.image();
    let o = run(&[("image", Value::Image(image.clone()))]).unwrap();
    let found = codes(&o);
    assert_eq!(
        found,
        vec![
            ("qr_code".to_owned(), "A-top".to_owned()),
            ("data_matrix".to_owned(), "B-low".to_owned()),
            ("ean_13".to_owned(), "4006381333931".to_owned()),
        ]
    );
    // The QR code's centre lies inside its drawn square (30..140, 20..130).
    let qr = first_code(&o);
    let center = qr
        .as_struct()
        .unwrap()
        .field("center")
        .unwrap()
        .as_struct()
        .unwrap();
    let (Some(Value::Float(x)), Some(Value::Float(y))) = (center.field("x"), center.field("y"))
    else {
        panic!()
    };
    assert!(
        (30.0..140.0).contains(x) && (20.0..130.0).contains(y),
        "({x}, {y})"
    );
    // Deterministic: the same image gives the same outputs.
    let again = run(&[("image", Value::Image(image))]).unwrap();
    assert_eq!(format!("{o:?}"), format!("{again:?}"));
}

#[test]
fn positions_are_in_the_image_frame() {
    let mut canvas = Canvas::new(200, 200);
    canvas.draw(BarcodeFormat::QR_CODE, "placed", 40, 40, (110, 110));
    let plain = canvas.image();
    // The same pixels, each 0.5 units of frame `stage`, offset by (100, 50).
    let placed = plain.with_spatial(ImageSpatial {
        frame: "stage".into(),
        to_frame: Affine2 {
            a: 0.5,
            b: 0.0,
            c: 0.0,
            d: 0.5,
            tx: 100.0,
            ty: 50.0,
        },
        ..plain.spatial().clone()
    });
    let center = |image: Image| {
        let o = run(&[("image", Value::Image(image))]).unwrap();
        let c = first_code(&o);
        let p = c.as_struct().unwrap().field("center").unwrap().clone();
        let p = p.as_struct().unwrap();
        let (Some(Value::Float(x)), Some(Value::Float(y)), Some(Value::String(f))) =
            (p.field("x"), p.field("y"), p.field("frame"))
        else {
            panic!()
        };
        (*x, *y, f.to_string())
    };
    let (x0, y0, f0) = center(plain);
    let (x1, y1, f1) = center(placed);
    assert_eq!((f0.as_str(), f1.as_str()), ("image", "stage"));
    assert!((x1 - (100.0 + x0 / 2.0)).abs() < 1e-9 && (y1 - (50.0 + y0 / 2.0)).abs() < 1e-9);
}

#[test]
fn content_is_reported_verbatim_and_bounded() {
    // Untrusted content: a URL-like string with a control character and
    // non-ASCII text comes back as it is, never acted on.
    let hostile = "javascript:alert(1)\u{7};rm -rf / ÄÖÜ €";
    let mut canvas = Canvas::new(260, 260);
    canvas.draw(BarcodeFormat::QR_CODE, hostile, 20, 20, (200, 200));
    let image = canvas.image();
    let o = run(&[("image", Value::Image(image.clone()))]).unwrap();
    assert_eq!(codes(&o), vec![("qr_code".to_owned(), hostile.to_owned())]);
    let code = first_code(&o);
    let raw = code
        .as_struct()
        .unwrap()
        .field("raw_bytes")
        .unwrap()
        .as_list()
        .unwrap()
        .len();
    assert!(raw > 0, "a 2D symbol reports its codewords");
    // Bounded: 10 bytes, cut at a character boundary.
    let cut = run(&[
        ("image", Value::Image(image)),
        ("max_length", Value::Int(10)),
    ])
    .unwrap();
    let code = first_code(&cut);
    let s = code.as_struct().unwrap();
    assert!(matches!(s.field("text"), Some(Value::String(t)) if &**t == "javascript"));
    assert!(matches!(s.field("truncated"), Some(Value::Bool(true))));
    assert!(s.field("raw_bytes").unwrap().as_list().unwrap().len() <= 10);
}

#[test]
fn filters_nothing_found_and_refusals() {
    let mut canvas = Canvas::new(300, 160);
    canvas.draw(BarcodeFormat::EAN_13, "4006381333931", 20, 20, (190, 60));
    let image = canvas.image();
    // Another symbology asked for: nothing found, not an error.
    let qr_only = run(&[
        ("image", Value::Image(image.clone())),
        (
            "symbology",
            Value::enumeration(SYMBOLOGY, VariantId::from_static("qr_code")),
        ),
    ])
    .unwrap();
    assert!(codes(&qr_only).is_empty());
    assert!(matches!(
        qr_only
            .iter()
            .find(|(p, _)| p.as_str() == "found")
            .unwrap()
            .1,
        Value::Bool(false)
    ));
    let blank = Canvas::new(100, 100).image();
    assert!(codes(&run(&[("image", Value::Image(blank))]).unwrap()).is_empty());
    let rgb = Image::from_vec(4, 4, PixelFormat::Rgb8, vec![0; 48]).unwrap();
    let e = run(&[("image", Value::Image(rgb))]).unwrap_err();
    assert_eq!(e.code.as_deref(), Some("unsupported-format"));
    let e = run(&[("image", Value::Image(image)), ("max_codes", Value::Int(0))]).unwrap_err();
    assert_eq!(e.code.as_deref(), Some("value-out-of-range"));
}

#[test]
fn the_gs1_check_digit_is_verified() {
    for valid in [
        "4006381333931",
        "96385074",
        "036000291452",
        "00012345600012",
    ] {
        assert!(gs1_check_digit_valid(valid), "{valid}");
    }
    for invalid in [
        "4006381333932",
        "9638507",
        "",
        "7",
        "ABC-123",
        "40063813339 1",
    ] {
        assert!(!gs1_check_digit_valid(invalid), "{invalid}");
    }
    // Registered as an expression function.
    let registry = registry();
    assert!(
        registry
            .functions()
            .any(|f| f.definition.id.as_str() == "codes.gs1_check")
    );
}

/// A code draws as its outline (2D) or scan line (1D) in the image frame,
/// labelled with its text.
#[test]
fn a_code_draws_as_its_outline() {
    let mut canvas = Canvas::new(300, 160);
    canvas.draw(BarcodeFormat::QR_CODE, "A-top", 20, 20, (110, 110));
    canvas.draw(BarcodeFormat::EAN_13, "4006381333931", 150, 40, (130, 60));
    let o = run(&[("image", Value::Image(canvas.image()))]).unwrap();
    let registry = registry();
    let list = o.iter().find(|(p, _)| p.as_str() == "codes").unwrap();
    let items = list.1.as_list().unwrap().items().to_vec();
    assert_eq!(items.len(), 2);
    for code in &items {
        let overlays = registry.overlays_of(code).unwrap();
        assert_eq!(overlays.len(), 1);
        assert_eq!(overlays[0].frame, "image");
        assert!(!overlays[0].shapes.is_empty());
    }
}
