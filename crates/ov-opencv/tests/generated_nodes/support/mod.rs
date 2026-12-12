//! Helpers of the generated node tests (`generated_nodes.rs`): images of
//! every format with padded rows, and running one node with its defaults.

#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use ov_core::{
    CancellationToken, ExecContext, Image, NodeError, NodeTypeId, PixelFormat, PortId, Registry,
    Value,
};
use ov_opencv::OpenCvExtension;

const WIDTH: u32 = 24;
const HEIGHT: u32 = 16;

fn padded(format: PixelFormat, value: impl Fn(u32, u32) -> f64) -> Image {
    // One pixel of padding per row: a strided view for pointwise lending.
    laid_out(format, format.bytes_per_pixel(), 0xAB, value)
}

/// The image of [`image_of`] with `padding` bytes after every row, all
/// set to `fill` (0 padding: packed rows).
pub fn image_with_padding(format: PixelFormat, padding: usize, fill: u8) -> Image {
    laid_out(format, padding, fill, square)
}

fn square(x: u32, y: u32) -> f64 {
    if (4..12).contains(&x) && (3..9).contains(&y) {
        200.0
    } else {
        30.0
    }
}

fn laid_out(
    format: PixelFormat,
    padding: usize,
    fill: u8,
    value: impl Fn(u32, u32) -> f64,
) -> Image {
    let pixel = format.bytes_per_pixel();
    let stride = WIDTH as usize * pixel + padding;
    let mut data = vec![fill; stride * HEIGHT as usize];
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let v = value(x, y);
            let at = y as usize * stride + x as usize * pixel;
            let bytes: Vec<u8> = match format {
                PixelFormat::Gray8 => vec![v as u8],
                PixelFormat::Rgb8 => vec![v as u8; 3],
                PixelFormat::Rgba8 => vec![v as u8, v as u8, v as u8, 255],
                PixelFormat::Gray16 => (v as u16).to_le_bytes().to_vec(),
                PixelFormat::Gray32S => (v as i32).to_le_bytes().to_vec(),
                PixelFormat::Gray32F => (v as f32).to_le_bytes().to_vec(),
            };
            data[at..at + pixel].copy_from_slice(&bytes);
        }
    }
    Image::from_vec_with_stride(WIDTH, HEIGHT, format, stride, data)
        .unwrap()
        .with_frame("cam")
}

/// A dark image with a bright square, in frame `cam`, rows padded.
pub fn image_of(format: PixelFormat) -> Image {
    padded(format, square)
}

/// The pixel bytes of `image` without row padding.
pub fn packed_bytes(image: &Image) -> Vec<u8> {
    image.rows().flatten().copied().collect()
}

/// Every pixel `value`, in frame `cam`, rows padded.
pub fn uniform_of(format: PixelFormat, value: f64) -> Image {
    padded(format, |_, _| value)
}

/// A uniform 50 in the place of [`image_of`], `padding` bytes of `fill`
/// after each row: the second input of two-image nodes.
pub fn second_of(format: PixelFormat, padding: usize, fill: u8) -> Image {
    laid_out(format, padding, fill, |_, _| 50.0)
}

/// The image output.
pub fn image_in(outputs: &[(PortId, Value)]) -> Image {
    match &outputs
        .iter()
        .find(|(p, _)| p.as_str() == "image")
        .expect("an image output")
        .1
    {
        Value::Image(image) => image.clone(),
        other => panic!("{other:?}"),
    }
}

/// A numeric result as f64.
pub fn result_in(outputs: &[(PortId, Value)], id: &str) -> f64 {
    match outputs
        .iter()
        .find(|(p, _)| p.as_str() == id)
        .unwrap_or_else(|| panic!("no output {id}"))
        .1
    {
        Value::Float(v) => v,
        Value::Int(v) => v as f64,
        Value::Bool(v) => f64::from(u8::from(v)),
        // A point result: its x (frame and y are checked by hand tests).
        Value::Struct(ref s) => match s.field("x") {
            Some(Value::Float(x)) => *x,
            other => panic!("{id}: {other:?}"),
        },
        ref other => panic!("{id}: {other:?}"),
    }
}

pub fn assert_result(outputs: &[(PortId, Value)], id: &str, expected: f64, format: PixelFormat) {
    let v = result_in(outputs, id);
    assert!(
        (v - expected).abs() <= 1e-6 * expected.abs().max(1.0),
        "{format}: {id} is {v}, not {expected}"
    );
}

/// Every output in a comparable form: images as their packed bytes.
fn comparable(outputs: &[(PortId, Value)]) -> Vec<(String, Vec<u8>)> {
    let mut all: Vec<(String, Vec<u8>)> = outputs
        .iter()
        .map(|(p, v)| {
            let bytes = match v {
                Value::Image(image) => packed_bytes(image),
                other => format!("{other:?}").into_bytes(),
            };
            (p.as_str().to_owned(), bytes)
        })
        .collect();
    all.sort();
    all
}

/// Runs `node` on the same pixels laid out with several paddings and padding
/// values (the second image too, when there is one); every output must
/// equal the output for packed rows, byte for byte. This is what allows
/// (and checks) lending padded rows as a view.
pub fn assert_padding_is_ignored(node: &str, format: PixelFormat, second: Option<&str>) {
    let pixel = format.bytes_per_pixel();
    let run_laid_out = |padding: usize, fill: u8| {
        let input = image_with_padding(format, padding, fill);
        let params: Vec<(&str, Value)> = second
            .map(|id| (id, Value::Image(second_of(format, padding, fill))))
            .into_iter()
            .collect();
        comparable(&run_outputs(node, &input, &params).unwrap())
    };
    let reference = run_laid_out(0, 0);
    for (padding, fill) in [
        (1, 0x00),
        (pixel, 0x00),
        (pixel, 0xFF),
        (7 * pixel, 0x7F),
        (64, 0xFF),
    ] {
        assert!(
            run_laid_out(padding, fill) == reference,
            "{node}, {format}: {padding} bytes of padding set to {fill:#04x} changed the result"
        );
    }
}

/// The bright square's centre (mean of the pixels above 115 in the first
/// channel), in frame coordinates.
fn square_centre(image: &Image) -> (f64, f64) {
    let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
    let channels = image.format().channels();
    for y in 0..image.height() {
        for x in 0..image.width() {
            let v = if image.format().is_8bit() {
                f64::from(image.row(y as usize)[x as usize * channels])
            } else {
                image.scalar_at(x, y).unwrap()
            };
            if v > 115.0 {
                let (fx, fy) = image
                    .spatial()
                    .pixel_to_frame(f64::from(x) + 0.5, f64::from(y) + 0.5);
                sx += fx;
                sy += fy;
                n += 1.0;
            }
        }
    }
    assert!(n > 0.0, "no bright pixel");
    (sx / n, sy / n)
}

/// An operation that moves pixels places its result so that the bright
/// square is where it was in the frame (within a pixel).
pub fn assert_square_in_place(node: &str, format: PixelFormat) {
    let input = image_of(format);
    let output = image_in(&run_outputs(node, &input, &[]).unwrap());
    let (a, b) = (square_centre(&input), square_centre(&output));
    assert!(
        (a.0 - b.0).abs() <= 1.0 && (a.1 - b.1).abs() <= 1.0,
        "{node}, {format}: the square is at {b:?} in the frame, not {a:?}"
    );
}

/// A second image of another size, frame or placement is refused.
pub fn assert_alignment_is_required(node: &str, format: PixelFormat, second: &str) {
    let input = image_of(format);
    let small = Image::from_vec(2, 2, format, vec![0; 4 * format.bytes_per_pixel()])
        .unwrap()
        .with_frame("cam");
    let elsewhere = second_of(format, 0, 0).with_frame("other");
    let shifted = second_of(format, 0, 0).with_spatial(ov_core::ImageSpatial::at("cam", 3.0, 0.0));
    for (other, code) in [
        (small, "size-mismatch"),
        (elsewhere, "frame-mismatch"),
        (shifted, "frame-mismatch"),
    ] {
        let error = run_outputs(node, &input, &[(second, Value::Image(other))]).unwrap_err();
        assert_eq!(error.code.as_deref(), Some(code), "{error:?}");
    }
    let other_format = if format == PixelFormat::Gray8 {
        PixelFormat::Gray16
    } else {
        PixelFormat::Gray8
    };
    let error = run_outputs(
        node,
        &input,
        &[(second, Value::Image(second_of(other_format, 0, 0)))],
    )
    .unwrap_err();
    assert_eq!(error.code.as_deref(), Some("format-mismatch"), "{error:?}");
}

/// Every channel of every pixel (alpha excluded) is `expected`.
pub fn assert_uniform(image: &Image, expected: f64, input_format: PixelFormat) {
    for y in 0..image.height() {
        for x in 0..image.width() {
            let values: Vec<f64> = match image.format() {
                PixelFormat::Rgb8 => image.row(y as usize)[x as usize * 3..x as usize * 3 + 3]
                    .iter()
                    .map(|v| f64::from(*v))
                    .collect(),
                PixelFormat::Rgba8 => image.row(y as usize)[x as usize * 4..x as usize * 4 + 3]
                    .iter()
                    .map(|v| f64::from(*v))
                    .collect(),
                _ => vec![image.scalar_at(x, y).unwrap()],
            };
            for v in values {
                assert!(
                    (v - expected).abs() < 1e-3,
                    "{input_format}: pixel ({x}, {y}) is {v}, not {expected}"
                );
            }
        }
    }
}

/// Runs `node` on `image` with `params` and the defaults of the others.
pub fn run_with(node: &str, image: &Image, params: &[(&str, Value)]) -> Result<Image, NodeError> {
    let outputs = run_outputs(node, image, params)?;
    match outputs
        .into_iter()
        .find(|(p, _)| p.as_str() == "image")
        .unwrap()
        .1
    {
        Value::Image(image) => Ok(image),
        other => panic!("{other:?}"),
    }
}

/// Every output of `node` run on `image` (see [`run_with`]).
pub fn run_outputs(
    node: &str,
    image: &Image,
    params: &[(&str, Value)],
) -> Result<Vec<(PortId, Value)>, NodeError> {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_calib::CalibrationExtension).unwrap();
    registry.load(&OpenCvExtension).unwrap();
    let registered = registry.node(&NodeTypeId::new(node).unwrap()).unwrap();
    let mut instance = registered.factory.create().unwrap();
    let mut values: Vec<(PortId, Value)> =
        vec![(PortId::from_static("image"), Value::Image(image.clone()))];
    values.extend(
        params
            .iter()
            .map(|(p, v)| (PortId::new(*p).unwrap(), v.clone())),
    );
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
    let mut outputs = Vec::new();
    let cancel = CancellationToken::new();
    let mut ctx = ExecContext::new(&values, &mut outputs, &cancel, Path::new("."));
    instance.execute(&mut ctx)?;
    Ok(outputs)
}

pub fn run(node: &str, image: &Image, params: &[(&str, Value)]) -> Result<Image, NodeError> {
    run_with(node, image, params)
}
