//! The discrete Fourier transform and frequency filtering (M6-D).
//!
//! A complex spectrum is two `gray32f` fields, real and imaginary parts:
//! OpenVision has no complex pixel format, and a spectrum is never turned
//! into an 8-bit picture by these nodes (Spectrum Magnitude computes the
//! displayable magnitude, explicitly). Spectra are in the frame
//! `frequency`, not in the image's frame: a pixel of a spectrum is a
//! frequency, not a place on the part. Its coordinates are frequency
//! indices (cycles per image): with Centred, (0, 0) is the zero frequency in
//! the middle of the spectrum; otherwise at pixel (0, 0) as OpenCV returns
//! it. Both parts share one source, so the viewer links them.

use opencv::core::{self, Mat, MatTraitConst, Vector};
use ov_core::{
    Affine2, EnumVariant, ExecContext, Image, ImageSpatial, InputDefinition, Literal,
    NodeDefinition, NodeError, NodeTypeId, OutputDefinition, PixelFormat, PortId, Registrar, Type,
    TypeDefinition, TypeId, Value, VariantId, core_types, stateless,
};

use crate::adapter::{float_param, unknown_variant};
use crate::channels::require_same_placement;
use crate::interop::{image_from_mat, lend_pointwise, opencv_error, require_format};

const CATEGORY: &str = "OpenCV/Frequency";
const FILTER_KIND: TypeId = TypeId::from_static("opencv.frequency_filter_kind");

/// The frame of spectra.
pub const FREQUENCY_FRAME: &str = "frequency";

fn input(id: &'static str, name: &str, ty: impl Into<Type>) -> InputDefinition {
    InputDefinition::new(PortId::from_static(id), name, ty)
}

fn output(id: &'static str, name: &str, ty: impl Into<Type>) -> OutputDefinition {
    OutputDefinition::new(PortId::from_static(id), name, ty)
}

/// The pixels of a gray32f image, row by row.
fn floats(image: &Image) -> Vec<f32> {
    let mut out = Vec::with_capacity(image.pixel_count());
    for row in image.rows() {
        out.extend(
            row.as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_ne_bytes(*b)),
        );
    }
    out
}

fn image_of(width: u32, height: u32, values: &[f32]) -> Result<Image, NodeError> {
    let bytes = values.iter().flat_map(|v| v.to_ne_bytes()).collect();
    Image::from_vec(width, height, PixelFormat::Gray32F, bytes)
        .map_err(|e| NodeError::internal(e.to_string()))
}

/// Moves every value by (dx, dy), wrapping around.
fn roll(values: &[f32], width: usize, height: usize, dx: usize, dy: usize) -> Vec<f32> {
    let mut out = vec![0.0; values.len()];
    for y in 0..height {
        let ty = (y + dy) % height;
        for x in 0..width {
            out[ty * width + (x + dx) % width] = values[y * width + x];
        }
    }
    out
}

/// The spatial metadata of a spectrum: frequency indices in the frame
/// `frequency`, the zero frequency at pixel (cx, cy).
fn spectrum_spatial(width: u32, height: u32, centred: bool) -> ImageSpatial {
    let (cx, cy) = if centred {
        (f64::from(width / 2), f64::from(height / 2))
    } else {
        (0.0, 0.0)
    };
    ImageSpatial {
        frame: FREQUENCY_FRAME.into(),
        // Pixel centres (i + ½) map to frequency indices i − cx.
        to_frame: Affine2::translation(-cx - 0.5, -cy - 0.5),
        ..ImageSpatial::default()
    }
}

/// The forward transform of a single-channel image as (real, imaginary)
/// values, not centred, scaled by 1/N when `normalized`.
fn forward(image: &Image, normalized: bool) -> Result<(Vec<f32>, Vec<f32>), NodeError> {
    lend_pointwise(image, |src, _| {
        let mut float = Mat::default();
        src.convert_to(&mut float, core::CV_32F, 1.0, 0.0)
            .map_err(opencv_error)?;
        let flags = core::DFT_COMPLEX_OUTPUT | if normalized { core::DFT_SCALE } else { 0 };
        let mut complex = Mat::default();
        core::dft(&float, &mut complex, flags, 0).map_err(opencv_error)?;
        let mut parts = Vector::<Mat>::new();
        core::split(&complex, &mut parts).map_err(opencv_error)?;
        let re = image_from_mat(&parts.get(0).map_err(opencv_error)?, PixelFormat::Gray32F)?;
        let im = image_from_mat(&parts.get(1).map_err(opencv_error)?, PixelFormat::Gray32F)?;
        Ok((floats(&re), floats(&im)))
    })
}

/// The inverse transform of (real, imaginary) values, not centred; scaled by
/// 1/N unless the forward transform was `normalized`.
fn inverse(
    width: u32,
    height: u32,
    re: &[f32],
    im: &[f32],
    normalized: bool,
) -> Result<(Image, Image), NodeError> {
    let (re, im) = (image_of(width, height, re)?, image_of(width, height, im)?);
    lend_pointwise(&re, |r, _| {
        lend_pointwise(&im, |i, _| {
            let mut list = Vector::<Mat>::new();
            list.push(r.try_clone().map_err(opencv_error)?);
            list.push(i.try_clone().map_err(opencv_error)?);
            let mut complex = Mat::default();
            core::merge(&list, &mut complex).map_err(opencv_error)?;
            let flags = core::DFT_INVERSE
                | core::DFT_COMPLEX_OUTPUT
                | if normalized { 0 } else { core::DFT_SCALE };
            let mut back = Mat::default();
            core::dft(&complex, &mut back, flags, 0).map_err(opencv_error)?;
            let mut parts = Vector::<Mat>::new();
            core::split(&back, &mut parts).map_err(opencv_error)?;
            Ok((
                image_from_mat(&parts.get(0).map_err(opencv_error)?, PixelFormat::Gray32F)?,
                image_from_mat(&parts.get(1).map_err(opencv_error)?, PixelFormat::Gray32F)?,
            ))
        })
    })
}

const INPUT_FORMATS: [PixelFormat; 3] = [
    PixelFormat::Gray8,
    PixelFormat::Gray16,
    PixelFormat::Gray32F,
];

fn dft(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    require_format(&image, &INPUT_FORMATS, "Fourier Transform")?;
    let centred: bool = ctx.input("centred")?;
    let normalized: bool = ctx.input("normalized")?;
    let (w, h) = (image.width(), image.height());
    let (mut re, mut im) = forward(&image, normalized)?;
    if centred {
        let (dx, dy) = ((w / 2) as usize, (h / 2) as usize);
        re = roll(&re, w as usize, h as usize, dx, dy);
        im = roll(&im, w as usize, h as usize, dx, dy);
    }
    let spatial = spectrum_spatial(w, h, centred);
    let real = image_of(w, h, &re)?.with_spatial(spatial.clone());
    let imaginary = image_of(w, h, &im)?.derived_from(&real);
    ctx.set_output("imaginary", imaginary)?;
    ctx.set_output("real", real)
}

fn read_spectrum(
    ctx: &ExecContext<'_>,
    node: &str,
) -> Result<(Image, Vec<f32>, Vec<f32>), NodeError> {
    let real: Image = ctx.input("real")?;
    let imaginary: Image = ctx.input("imaginary")?;
    require_format(&real, &[PixelFormat::Gray32F], &format!("{node} (real)"))?;
    require_format(
        &imaginary,
        &[PixelFormat::Gray32F],
        &format!("{node} (imaginary)"),
    )?;
    require_same_placement(&real, &imaginary, node, "imaginary")?;
    let (re, im) = (floats(&real), floats(&imaginary));
    Ok((real, re, im))
}

fn inverse_dft(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let node = "Inverse Fourier Transform";
    let (real, mut re, mut im) = read_spectrum(ctx, node)?;
    let centred: bool = ctx.input("centred")?;
    let normalized: bool = ctx.input("normalized")?;
    let (w, h) = (real.width(), real.height());
    if centred {
        // Undo the centring: move by the rest of the way round.
        let (dx, dy) = ((w - w / 2) as usize, (h - h / 2) as usize);
        re = roll(&re, w as usize, h as usize, dx, dy);
        im = roll(&im, w as usize, h as usize, dx, dy);
    }
    let (image, residual) = inverse(w, h, &re, &im, normalized)?;
    let like = match ctx.input_value("like")? {
        Value::Optional(o) => match o.value() {
            Some(Value::Image(i)) => Some(i.clone()),
            _ => None,
        },
        Value::Image(i) => Some(i.clone()),
        _ => None,
    };
    let image = match &like {
        Some(like) => {
            if (like.width(), like.height()) != (w, h) {
                return Err(NodeError::invalid_input(format!(
                    "{node}: Like is {}×{}, the spectrum {w}×{h}",
                    like.width(),
                    like.height()
                ))
                .with_code("size-mismatch"));
            }
            image.derived_from(like)
        }
        None => image,
    };
    ctx.set_output("imaginary", residual.derived_from(&image))?;
    ctx.set_output("image", image)
}

fn spectrum_magnitude(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let (real, re, im) = read_spectrum(ctx, "Spectrum Magnitude")?;
    let logarithmic: bool = ctx.input("logarithmic")?;
    let values: Vec<f32> = re
        .iter()
        .zip(&im)
        .map(|(a, b)| {
            let m = f64::from(*a).hypot(f64::from(*b));
            (if logarithmic { m.ln_1p() } else { m }) as f32
        })
        .collect();
    let magnitude = image_of(real.width(), real.height(), &values)?.derived_from(&real);
    ctx.set_output("magnitude", magnitude)
}

fn frequency_filter(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    require_format(&image, &INPUT_FORMATS, "Frequency Filter")?;
    let high = match ctx.input_variant("kind")? {
        "low_pass" => false,
        "high_pass" => true,
        other => return Err(unknown_variant("kind", other)),
    };
    let cutoff = float_param(ctx, "cutoff", "Cutoff", Some(0.001), Some(0.5))?;
    let (w, h) = (image.width() as usize, image.height() as usize);
    let (mut re, mut im) = forward(&image, false)?;
    // Signed frequency of index k along an axis of n samples, in cycles
    // per pixel.
    let freq = |k: usize, n: usize| {
        let k = k as f64;
        let n = n as f64;
        if k <= n / 2.0 { k / n } else { (k - n) / n }
    };
    let two_sigma2 = 2.0 * cutoff * cutoff;
    for y in 0..h {
        let fy = freq(y, h);
        for x in 0..w {
            let fx = freq(x, w);
            let gain = (-(fx * fx + fy * fy) / two_sigma2).exp();
            let gain = (if high { 1.0 - gain } else { gain }) as f32;
            re[y * w + x] *= gain;
            im[y * w + x] *= gain;
        }
    }
    let (filtered, _) = inverse(image.width(), image.height(), &re, &im, false)?;
    ctx.set_output("image", filtered.derived_from(&image))
}

fn bool_input(id: &'static str, name: &str, default: bool, description: &str) -> InputDefinition {
    input(id, name, core_types::BOOL)
        .with_default(Literal::Bool(default))
        .with_description(description)
}

/// The discrete cosine transform of a single-channel image (`inverse`:
/// of coefficients) as f32 values. OpenCV transforms even sizes only.
fn cosine(image: &Image, inverse: bool, node: &str) -> Result<Vec<f32>, NodeError> {
    if image.width() % 2 == 1 || image.height() % 2 == 1 {
        return Err(NodeError::invalid_input(format!(
            "{node}: the discrete cosine transform needs an even width and height, not {} × {}",
            image.width(),
            image.height()
        ))
        .with_code("odd-size"));
    }
    lend_pointwise(image, |src, _| {
        let mut float = Mat::default();
        src.convert_to(&mut float, core::CV_32F, 1.0, 0.0)
            .map_err(opencv_error)?;
        let mut out = Mat::default();
        let flags = if inverse { core::DCT_INVERSE } else { 0 };
        core::dct(&float, &mut out, flags).map_err(opencv_error)?;
        Ok(floats(&image_from_mat(&out, PixelFormat::Gray32F)?))
    })
}

fn dct(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    require_format(&image, &INPUT_FORMATS, "Cosine Transform")?;
    let (w, h) = (image.width(), image.height());
    let values = cosine(&image, false, "Cosine Transform")?;
    // Coefficients are frequencies, not places on the part: the frame
    // `frequency`, coefficient (0, 0) at pixel (0, 0).
    let coefficients = image_of(w, h, &values)?.with_spatial(spectrum_spatial(w, h, false));
    ctx.set_output("coefficients", coefficients)
}

fn inverse_dct(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let node = "Inverse Cosine Transform";
    let coefficients: Image = ctx.input("coefficients")?;
    require_format(&coefficients, &[PixelFormat::Gray32F], node)?;
    let (w, h) = (coefficients.width(), coefficients.height());
    let image = image_of(w, h, &cosine(&coefficients, true, node)?)?;
    let image = match ctx.input_value("like")? {
        Value::Optional(o) => match o.value() {
            Some(Value::Image(like)) => {
                if (like.width(), like.height()) != (w, h) {
                    return Err(NodeError::invalid_input(format!(
                        "{node}: Like is {}×{}, the coefficients {w}×{h}",
                        like.width(),
                        like.height()
                    ))
                    .with_code("size-mismatch"));
                }
                image.derived_from(like)
            }
            _ => image,
        },
        _ => image,
    };
    ctx.set_output("image", image)
}

pub fn register(r: &mut Registrar) {
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("opencv.core.dct"),
            "Cosine Transform",
        )
        .with_description(
            "The two-dimensional discrete cosine transform of a gray8, gray16 or gray32f image \
             (OpenCV `cv::dct`) as a gray32f field of coefficients of the image's size, in the \
             frame `frequency` (coefficient (0, 0) at pixel (0, 0)). Width and height must be \
             even (`odd-size`).",
        )
        .with_category(CATEGORY)
        .with_input(input("image", "Image", core_types::IMAGE))
        .with_output(output("coefficients", "Coefficients", core_types::IMAGE)),
        stateless(dct),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("opencv.core.inverse_dct"),
            "Inverse Cosine Transform",
        )
        .with_description(
            "Coefficients of a cosine transform back to a gray32f image (OpenCV `cv::idct`). \
             Placed like Like when given; otherwise in no particular frame. Width and height \
             must be even (`odd-size`).",
        )
        .with_category(CATEGORY)
        .with_input(input("coefficients", "Coefficients", core_types::IMAGE))
        .with_input(
            input("like", "Like", Type::optional(core_types::IMAGE.into()))
                .with_default(Literal::Null),
        )
        .with_output(output("image", "Image", core_types::IMAGE)),
        stateless(inverse_dct),
    );
    r.register_type(TypeDefinition::enumeration(
        FILTER_KIND,
        "Frequency Filter",
        "Which frequencies a frequency filter keeps.",
        vec![
            EnumVariant::new(VariantId::from_static("low_pass"), "Low pass")
                .with_description("Keeps slow variations (smooths); the mean is kept."),
            EnumVariant::new(VariantId::from_static("high_pass"), "High pass")
                .with_description("Keeps fine detail and edges; the mean becomes 0."),
        ],
    ));
    let centred = || {
        bool_input(
            "centred",
            "Centred",
            true,
            "Zero frequency in the middle of the spectrum (pixel (⌊w/2⌋, ⌊h/2⌋)) rather than \
             at pixel (0, 0).",
        )
    };
    let normalized = || {
        bool_input(
            "normalized",
            "Normalized",
            false,
            "Divide the forward transform by the pixel count (the zero frequency is then the \
             mean); the inverse must be told the same.",
        )
    };
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("opencv.core.dft"),
            "Fourier Transform",
        )
        .with_description(
            "The discrete Fourier transform of a gray8, gray16 or gray32f image (OpenCV \
                 `cv::dft`, any size), as its real and imaginary parts: two gray32f fields of \
                 the image's size in the frame `frequency`, whose coordinates are frequency \
                 indices in cycles per image. Not an image of the part: show it with Spectrum \
                 Magnitude.",
        )
        .with_category(CATEGORY)
        .with_input(input("image", "Image", core_types::IMAGE))
        .with_input(centred())
        .with_input(normalized())
        .with_output(output("real", "Real", core_types::IMAGE))
        .with_output(output("imaginary", "Imaginary", core_types::IMAGE)),
        stateless(dft),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("opencv.core.inverse_dft"),
            "Inverse Fourier Transform",
        )
        .with_description(
            "The image a spectrum (real and imaginary gray32f fields of one size) is the \
             transform of (OpenCV `cv::dft` with DFT_INVERSE), as a gray32f field: the real \
             part. Imaginary is the imaginary part, close to 0 for the spectrum of a real \
             image, larger after an edit that broke its symmetry. Centred and Normalized must \
             be as in the forward transform. With Like, the result is placed like that image \
             (same size required).",
        )
        .with_category(CATEGORY)
        .with_input(input("real", "Real", core_types::IMAGE))
        .with_input(input("imaginary", "Imaginary", core_types::IMAGE))
        .with_input(centred())
        .with_input(normalized())
        .with_input(
            input("like", "Like", Type::optional(core_types::IMAGE.into()))
                .with_default(Literal::Null)
                .with_description("An image whose frame, placement and source the result takes."),
        )
        .with_output(output("image", "Image", core_types::IMAGE))
        .with_output(output("imaginary", "Imaginary", core_types::IMAGE)),
        stateless(inverse_dft),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("opencv.core.spectrum_magnitude"),
            "Spectrum Magnitude",
        )
        .with_description(
            "The magnitude |F| of a spectrum, or ln(1 + |F|) with Logarithmic (the usual \
             display of a spectrum), as a gray32f field in the spectrum's frame: an explicit \
             visualisation step, with the exact values kept (show it with a heat map).",
        )
        .with_category(CATEGORY)
        .with_input(input("real", "Real", core_types::IMAGE))
        .with_input(input("imaginary", "Imaginary", core_types::IMAGE))
        .with_input(bool_input(
            "logarithmic",
            "Logarithmic",
            true,
            "ln(1 + |F|) rather than |F|: compresses the large zero-frequency peak.",
        ))
        .with_output(output("magnitude", "Magnitude", core_types::IMAGE)),
        stateless(spectrum_magnitude),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("opencv.core.frequency_filter"),
            "Frequency Filter",
        )
        .with_description(
            "Filters a gray8, gray16 or gray32f image in the frequency domain with a Gaussian \
             gain exp(−f²/2σ²) (low pass) or 1 − exp(−f²/2σ²) (high pass), f in cycles per \
             pixel and σ the Cutoff (OpenCV `cv::dft` forward and inverse). The result is a \
             gray32f field of the input's size, frame and source: a high pass is signed. The \
             image is treated as periodic: its opposite borders meet.",
        )
        .with_category(CATEGORY)
        .with_input(input("image", "Image", core_types::IMAGE))
        .with_input(
            input("kind", "Kind", FILTER_KIND).with_default(Literal::String("low_pass".into())),
        )
        .with_input(
            input("cutoff", "Cutoff", core_types::FLOAT)
                .with_default(Literal::Float(0.05))
                .with_description(
                    "σ of the Gaussian in cycles per pixel, 0.001 to 0.5 (0.5 is the finest \
                     detail an image holds).",
                ),
        )
        .with_output(output("image", "Image", core_types::IMAGE)),
        stateless(frequency_filter),
    );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn rolling_by_half_and_back_is_the_identity_for_odd_and_even_sizes() {
        for (w, h) in [(4usize, 3usize), (5, 6), (1, 1), (7, 7)] {
            let values: Vec<f32> = (0..w * h).map(|v| v as f32).collect();
            let there = roll(&values, w, h, w / 2, h / 2);
            let back = roll(&there, w, h, w - w / 2, h - h / 2);
            assert_eq!(back, values, "{w}×{h}");
            // The zero frequency (index 0) is at (⌊w/2⌋, ⌊h/2⌋).
            assert_eq!(there[(h / 2) * w + w / 2], 0.0);
        }
    }
}
