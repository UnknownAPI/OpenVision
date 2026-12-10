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
    if (6..18).contains(&x) && (4..12).contains(&y) {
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

/// Runs `node` on the same pixels laid out with several paddings and padding
/// values; every result must equal the result for packed rows, byte for
/// byte. This is what allows (and checks) lending padded rows as a view.
pub fn assert_padding_is_ignored(node: &str, format: PixelFormat) {
    let pixel = format.bytes_per_pixel();
    let reference = packed_bytes(&run(node, &image_with_padding(format, 0, 0), &[]).unwrap());
    for (padding, fill) in [
        (1, 0x00),
        (pixel, 0x00),
        (pixel, 0xFF),
        (7 * pixel, 0x7F),
        (64, 0xFF),
    ] {
        let input = image_with_padding(format, padding, fill);
        let output = run(node, &input, &[]).unwrap();
        assert!(
            packed_bytes(&output) == reference,
            "{node}, {format}: {padding} bytes of padding set to {fill:#04x} changed the result"
        );
    }
}

/// Every pixel `value`, in frame `cam`, rows padded.
pub fn uniform_of(format: PixelFormat, value: f64) -> Image {
    padded(format, |_, _| value)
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
