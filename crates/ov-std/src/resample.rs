//! Operations that move pixels or place them in another frame: resizing,
//! rotating, mapping into a frame and attaching a calibration. Each records
//! what it did in the image's spatial metadata (`to_frame`, `to_source`,
//! `calibration`; ADR 0032), so positions, overlays and linked views stay
//! correct on the result.

use std::sync::Arc;

use ov_core::{
    Affine2, EnumVariant, ExecContext, Image, ImageSpatial, InputDefinition, Literal,
    NodeDefinition, NodeError, NodeTypeId, OutputDefinition, PixelFormat, PortId, Registrar,
    TypeDefinition, TypeId, VariantId, core_types, stateless,
};

use crate::frames::{TRANSFORM, Tf};
use crate::measure::{CALIBRATION, image_calibration};
use crate::quantities::ANGLE;

const IMAGE: PortId = PortId::from_static("image");
const CATEGORY: &str = "Image/Geometry";
/// How a value between pixel centres is found.
pub const INTERPOLATION: TypeId = TypeId::from_static("std.image.interpolation");

/// How a resampled pixel is computed from its neighbours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Interpolation {
    /// The value of the nearest pixel: never invents a value, so masks and
    /// class labels stay what they were.
    Nearest,
    /// Weighted by distance between the four nearest pixels: smooth, for
    /// images and continuous fields.
    Bilinear,
    /// The mean of the source pixels a result pixel covers, weighted by
    /// how much of each it covers (OpenCV's `INTER_AREA`): no aliasing
    /// when an image is made smaller, as the antialiased resizing models
    /// are trained with. Along an axis that grows, bilinear. Scaling only.
    Area,
}

impl Interpolation {
    pub(crate) fn input(ctx: &ExecContext<'_>, port: &str) -> Result<Self, NodeError> {
        Ok(match ctx.input_variant(port)? {
            "nearest" => Interpolation::Nearest,
            "area" => Interpolation::Area,
            _ => Interpolation::Bilinear,
        })
    }
}

fn image_error(error: ov_core::ImageError) -> NodeError {
    NodeError::internal(error.to_string())
}

/// The channels of pixel `(x, y)`, or `None` outside the image.
fn channels(image: &Image, x: i64, y: i64, out: &mut [f64]) -> bool {
    if x < 0 || y < 0 || x >= i64::from(image.width()) || y >= i64::from(image.height()) {
        return false;
    }
    let (x, y) = (x as usize, y as usize);
    match image.format() {
        PixelFormat::Gray16 | PixelFormat::Gray32S | PixelFormat::Gray32F => {
            out[0] = image.scalar_at(x as u32, y as u32).unwrap_or(f64::NAN);
        }
        format => {
            let n = format.bytes_per_pixel();
            let row = image.row(y);
            for (c, slot) in out.iter_mut().enumerate().take(n) {
                *slot = f64::from(row[x * n + c]);
            }
        }
    }
    true
}

/// A new `width × height` image whose pixel `(i, j)` takes the value of
/// `image` at `new_to_old(i + ½, j + ½)`; outside the source it is zero
/// (or NaN for a float field: no value). The spatial metadata is composed
/// with `new_to_old`.
pub(crate) fn resample(
    image: &Image,
    width: u32,
    height: u32,
    new_to_old: &Affine2,
    interpolation: Interpolation,
    cancel: &ov_core::CancellationToken,
) -> Result<Image, NodeError> {
    let format = image.format();
    if format == PixelFormat::Gray32S && interpolation != Interpolation::Nearest {
        return Err(NodeError::invalid_input(
            "a gray32s image (a label map or integer result) is resampled with nearest \
             interpolation only: interpolating labels would invent ones that do not exist",
        )
        .with_code("unsupported-interpolation"));
    }
    if interpolation == Interpolation::Area {
        return resample_area(image, width, height, new_to_old, cancel);
    }
    let float = format == PixelFormat::Gray32F;
    let scalar = !format.is_8bit();
    let n = if scalar { 1 } else { format.bytes_per_pixel() };
    let bpp = format.bytes_per_pixel();
    let mut data = vec![0u8; width as usize * height as usize * bpp];
    let empty = if float { f64::NAN } else { 0.0 };
    let mut a = [0.0; 4];
    let mut b = [0.0; 4];
    let mut c = [0.0; 4];
    let mut d = [0.0; 4];
    let mut value = [0.0; 4];
    for j in 0..height {
        if j % 64 == 0 && cancel.is_cancelled() {
            return Err(NodeError::cancelled());
        }
        for i in 0..width {
            let (sx, sy) = new_to_old.apply(f64::from(i) + 0.5, f64::from(j) + 0.5);
            let found = match interpolation {
                Interpolation::Nearest => {
                    channels(image, sx.floor() as i64, sy.floor() as i64, &mut value)
                }
                Interpolation::Bilinear | Interpolation::Area => {
                    let (fx, fy) = (sx - 0.5, sy - 0.5);
                    let (x0, y0) = (fx.floor() as i64, fy.floor() as i64);
                    let (tx, ty) = (fx - fx.floor(), fy - fy.floor());
                    // Clamp to the edge so the border pixels are not
                    // darkened, but only inside the image.
                    let inside = sx >= 0.0
                        && sy >= 0.0
                        && sx < f64::from(image.width())
                        && sy < f64::from(image.height());
                    if inside {
                        let cx = |x: i64| x.clamp(0, i64::from(image.width()) - 1);
                        let cy = |y: i64| y.clamp(0, i64::from(image.height()) - 1);
                        channels(image, cx(x0), cy(y0), &mut a);
                        channels(image, cx(x0 + 1), cy(y0), &mut b);
                        channels(image, cx(x0), cy(y0 + 1), &mut c);
                        channels(image, cx(x0 + 1), cy(y0 + 1), &mut d);
                        for k in 0..n {
                            let top = a[k] + (b[k] - a[k]) * tx;
                            let bottom = c[k] + (d[k] - c[k]) * tx;
                            value[k] = top + (bottom - top) * ty;
                        }
                    }
                    inside
                }
            };
            let at = (j as usize * width as usize + i as usize) * bpp;
            if float {
                let v = if found { value[0] } else { empty };
                data[at..at + 4].copy_from_slice(&(v as f32).to_le_bytes());
            } else if format == PixelFormat::Gray16 {
                let v = if found {
                    value[0].round().clamp(0.0, 65535.0) as u16
                } else {
                    0
                };
                data[at..at + 2].copy_from_slice(&v.to_le_bytes());
            } else if format == PixelFormat::Gray32S {
                // Nearest only (checked above): the value is copied exactly.
                let v = if found { value[0] as i32 } else { 0 };
                data[at..at + 4].copy_from_slice(&v.to_le_bytes());
            } else {
                for k in 0..n {
                    data[at + k] = if found {
                        value[k].round().clamp(0.0, 255.0) as u8
                    } else {
                        0
                    };
                }
            }
        }
    }
    let spatial = image.spatial().resampled(new_to_old);
    Ok(Image::from_vec(width, height, format, data)
        .map_err(image_error)?
        .derived_from(image)
        .with_spatial(spatial))
}

/// Per result index along one axis, the source indices and weights:
/// the covered share of each source pixel when the axis shrinks (`scale`
/// ≥ 1 source pixels per result pixel), bilinear when it grows. Empty
/// where the result pixel lies outside the source.
fn axis_weights(out: u32, len: u32, scale: f64, offset: f64) -> Vec<Vec<(usize, f64)>> {
    let len_f = f64::from(len);
    (0..out)
        .map(|i| {
            let i = f64::from(i);
            let mut w = Vec::new();
            if scale >= 1.0 {
                let p0 = (i * scale + offset).max(0.0);
                let p1 = ((i + 1.0) * scale + offset).min(len_f);
                let mut k = p0.floor();
                while k < p1 {
                    let covered = (k + 1.0).min(p1) - k.max(p0);
                    if covered > 0.0 {
                        w.push((k as usize, covered));
                    }
                    k += 1.0;
                }
            } else {
                let centre = (i + 0.5) * scale + offset;
                if centre >= 0.0 && centre < len_f {
                    let f = centre - 0.5;
                    let x0 = f.floor();
                    let t = f - x0;
                    let clamp = |x: f64| x.clamp(0.0, len_f - 1.0) as usize;
                    w.push((clamp(x0), 1.0 - t));
                    w.push((clamp(x0 + 1.0), t));
                }
            }
            let total: f64 = w.iter().map(|(_, v)| v).sum();
            if total > 0.0 {
                for e in &mut w {
                    e.1 /= total;
                }
            }
            w
        })
        .collect()
}

/// [`Interpolation::Area`]: an axis-aligned scaling (and translation)
/// only, separable weights per axis.
fn resample_area(
    image: &Image,
    width: u32,
    height: u32,
    new_to_old: &Affine2,
    cancel: &ov_core::CancellationToken,
) -> Result<Image, NodeError> {
    if new_to_old.b != 0.0 || new_to_old.c != 0.0 || new_to_old.a <= 0.0 || new_to_old.d <= 0.0 {
        return Err(NodeError::invalid_input(
            "area interpolation averages over an axis-aligned rectangle: it is for resizing, \
             not for rotating or mapping; use bilinear",
        )
        .with_code("unsupported-interpolation"));
    }
    let format = image.format();
    let float = format == PixelFormat::Gray32F;
    let scalar = !format.is_8bit();
    let n = if scalar { 1 } else { format.bytes_per_pixel() };
    let bpp = format.bytes_per_pixel();
    let xs = axis_weights(width, image.width(), new_to_old.a, new_to_old.tx);
    let ys = axis_weights(height, image.height(), new_to_old.d, new_to_old.ty);
    let mut data = vec![0u8; width as usize * height as usize * bpp];
    let mut px = [0.0; 4];
    let mut value = [0.0; 4];
    for (j, wy) in ys.iter().enumerate() {
        if j % 16 == 0 && cancel.is_cancelled() {
            return Err(NodeError::cancelled());
        }
        for (i, wx) in xs.iter().enumerate() {
            let found = !wx.is_empty() && !wy.is_empty();
            value[..n].fill(0.0);
            if found {
                for &(y, vy) in wy {
                    for &(x, vx) in wx {
                        channels(image, x as i64, y as i64, &mut px);
                        for k in 0..n {
                            value[k] += px[k] * vx * vy;
                        }
                    }
                }
            }
            let at = (j * width as usize + i) * bpp;
            if float {
                let v = if found { value[0] } else { f64::NAN };
                data[at..at + 4].copy_from_slice(&(v as f32).to_le_bytes());
            } else if format == PixelFormat::Gray16 {
                let v = if found {
                    value[0].round().clamp(0.0, 65535.0) as u16
                } else {
                    0
                };
                data[at..at + 2].copy_from_slice(&v.to_le_bytes());
            } else {
                for k in 0..n {
                    data[at + k] = if found {
                        value[k].round().clamp(0.0, 255.0) as u8
                    } else {
                        0
                    };
                }
            }
        }
    }
    let spatial = image.spatial().resampled(new_to_old);
    Ok(Image::from_vec(width, height, format, data)
        .map_err(image_error)?
        .derived_from(image)
        .with_spatial(spatial))
}

/// The bytes of one pixel of `format` with every channel `fill` (alpha
/// opaque), saturated to the format's range.
fn fill_pixel(format: PixelFormat, fill: f64) -> Vec<u8> {
    match format {
        PixelFormat::Gray8 => vec![fill.round().clamp(0.0, 255.0) as u8],
        PixelFormat::Rgb8 => vec![fill.round().clamp(0.0, 255.0) as u8; 3],
        PixelFormat::Rgba8 => {
            let v = fill.round().clamp(0.0, 255.0) as u8;
            vec![v, v, v, 255]
        }
        PixelFormat::Gray16 => (fill.round().clamp(0.0, 65535.0) as u16)
            .to_le_bytes()
            .to_vec(),
        PixelFormat::Gray32S => (fill.round().clamp(f64::from(i32::MIN), f64::from(i32::MAX))
            as i32)
            .to_le_bytes()
            .to_vec(),
        PixelFormat::Gray32F => (fill as f32).to_le_bytes().to_vec(),
    }
}

/// A `width × height` image filled with `fill`, with `image` copied so
/// that its pixel `(x, y)` lands at `(x + dx, y + dy)` (offsets may be
/// negative: a crop). The spatial metadata is composed with the
/// translation, and the source kept (ADR 0050).
pub(crate) fn place_on_canvas(
    image: &Image,
    width: u32,
    height: u32,
    dx: i64,
    dy: i64,
    fill: f64,
) -> Result<Image, NodeError> {
    let format = image.format();
    let bpp = format.bytes_per_pixel();
    let pixel = fill_pixel(format, fill);
    let row_bytes = width as usize * bpp;
    let mut data: Vec<u8> = pixel
        .iter()
        .copied()
        .cycle()
        .take(row_bytes * height as usize)
        .collect();
    let (sw, sh) = (i64::from(image.width()), i64::from(image.height()));
    let x0 = dx.max(0);
    let x1 = (dx + sw).min(i64::from(width));
    for y in dy.max(0)..(dy + sh).min(i64::from(height)) {
        if x1 <= x0 {
            break;
        }
        let src = image.row((y - dy) as usize);
        let from = ((x0 - dx) as usize) * bpp;
        let to = ((x1 - dx) as usize) * bpp;
        let at = y as usize * row_bytes + x0 as usize * bpp;
        data[at..at + (to - from)].copy_from_slice(&src[from..to]);
    }
    let spatial = image
        .spatial()
        .resampled(&Affine2::translation(-(dx as f64), -(dy as f64)));
    Ok(Image::from_vec(width, height, format, data)
        .map_err(image_error)?
        .derived_from(image)
        .with_spatial(spatial))
}

/// Scales `image` to fit `width × height` keeping its aspect ratio and
/// pads the rest with `fill`, centred; an odd leftover pixel goes right
/// and down. Returns the image, the scale and the offsets of the content.
pub(crate) fn letterbox(
    image: &Image,
    width: u32,
    height: u32,
    fill: f64,
    interpolation: Interpolation,
    cancel: &ov_core::CancellationToken,
) -> Result<(Image, f64, u32, u32), NodeError> {
    let (w, h) = (f64::from(image.width()), f64::from(image.height()));
    let scale = (f64::from(width) / w).min(f64::from(height) / h);
    let nw = ((w * scale).round() as u32).clamp(1, width);
    let nh = ((h * scale).round() as u32).clamp(1, height);
    let scaled = if nw == image.width() && nh == image.height() {
        image.clone()
    } else {
        let new_to_old = Affine2::scaling(w / f64::from(nw), h / f64::from(nh));
        resample(image, nw, nh, &new_to_old, interpolation, cancel)?
    };
    let (left, top) = ((width - nw) / 2, (height - nh) / 2);
    let out = place_on_canvas(
        &scaled,
        width,
        height,
        i64::from(left),
        i64::from(top),
        fill,
    )?;
    Ok((out, scale, left, top))
}

fn letterbox_node(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let input: Image = ctx.input("image")?;
    let (width, height) = (size(ctx, "width")?, size(ctx, "height")?);
    let fill: f64 = ctx.input("fill")?;
    let interpolation = Interpolation::input(ctx, "interpolation")?;
    let (out, scale, left, top) = letterbox(
        &input,
        width,
        height,
        fill,
        interpolation,
        ctx.cancellation(),
    )?;
    ctx.set_output("image", out)?;
    ctx.set_output("scale", ov_core::Value::Float(scale))?;
    ctx.set_output("left", ov_core::Value::Int(i64::from(left)))?;
    ctx.set_output("top", ov_core::Value::Int(i64::from(top)))
}

fn margin(ctx: &ExecContext<'_>, port: &str) -> Result<u32, NodeError> {
    let v: i64 = ctx.input(port)?;
    u32::try_from(v)
        .ok()
        .filter(|v| *v <= 65_536)
        .ok_or_else(|| {
            NodeError::invalid_input(format!("{port} must be between 0 and 65536, got {v}"))
                .with_code("invalid-size")
        })
}

fn pad(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let input: Image = ctx.input("image")?;
    let (l, t, r, b) = (
        margin(ctx, "left")?,
        margin(ctx, "top")?,
        margin(ctx, "right")?,
        margin(ctx, "bottom")?,
    );
    let fill: f64 = ctx.input("fill")?;
    let width = input.width() + l + r;
    let height = input.height() + t + b;
    if width > 65_536 || height > 65_536 {
        return Err(
            NodeError::invalid_input("the padded image would exceed 65536 pixels")
                .with_code("invalid-size"),
        );
    }
    let out = place_on_canvas(&input, width, height, i64::from(l), i64::from(t), fill)?;
    ctx.set_output("image", out)
}

fn center_crop(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let input: Image = ctx.input("image")?;
    let (width, height) = (size(ctx, "width")?, size(ctx, "height")?);
    if width > input.width() || height > input.height() {
        return Err(NodeError::invalid_input(format!(
            "a {width}×{height} crop does not fit in a {}×{} image; letterbox or pad instead",
            input.width(),
            input.height()
        ))
        .with_code("invalid-size"));
    }
    let dx = -i64::from((input.width() - width) / 2);
    let dy = -i64::from((input.height() - height) / 2);
    let out = place_on_canvas(&input, width, height, dx, dy, 0.0)?;
    ctx.set_output("image", out)
}

fn size(ctx: &ExecContext<'_>, port: &str) -> Result<u32, NodeError> {
    let v: i64 = ctx.input(port)?;
    u32::try_from(v)
        .ok()
        .filter(|v| (1..=65_536).contains(v))
        .ok_or_else(|| {
            NodeError::invalid_input(format!("{port} must be between 1 and 65536, got {v}"))
        })
}

fn resize(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let input: Image = ctx.input("image")?;
    let (width, height) = (size(ctx, "width")?, size(ctx, "height")?);
    let interpolation = Interpolation::input(ctx, "interpolation")?;
    let new_to_old = Affine2::scaling(
        f64::from(input.width()) / f64::from(width),
        f64::from(input.height()) / f64::from(height),
    );
    let out = resample(
        &input,
        width,
        height,
        &new_to_old,
        interpolation,
        ctx.cancellation(),
    )?;
    ctx.set_output("image", out)
}

/// The map from pixels of an image rotated by `angle` (counter-clockwise as
/// people see it, y pointing down) to pixels of the original, and the size
/// of the rotated image (the bounding box of the original).
pub fn rotation(width: u32, height: u32, angle: f64) -> (u32, u32, Affine2) {
    let (w, h) = (f64::from(width), f64::from(height));
    let (sin, cos) = angle.sin_cos();
    // Snap exact quarter turns so 90° gives the transposed size.
    let snap = |v: f64| if v.abs() < 1e-12 { 0.0 } else { v };
    let (sin, cos) = (snap(sin), snap(cos));
    let new_w = (w * cos.abs() + h * sin.abs() - 1e-9).ceil().max(1.0);
    let new_h = (w * sin.abs() + h * cos.abs() - 1e-9).ceil().max(1.0);
    // Turning the content counter-clockwise on screen (y down) is the
    // matrix [[cos, sin], [-sin, cos]]; old = R⁻¹ (new − c_new) + c_old.
    let inverse = Affine2 {
        a: cos,
        b: -sin,
        c: sin,
        d: cos,
        tx: 0.0,
        ty: 0.0,
    };
    let map = Affine2::translation(-new_w / 2.0, -new_h / 2.0)
        .then(&inverse)
        .then(&Affine2::translation(w / 2.0, h / 2.0));
    (new_w as u32, new_h as u32, map)
}

fn rotate(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let input: Image = ctx.input("image")?;
    let angle = ctx
        .input_value("angle")?
        .as_quantity()
        .map(|q| q.base_value())
        .filter(|a| a.is_finite())
        .ok_or_else(|| NodeError::invalid_input("the angle is not a finite angle"))?;
    let interpolation = Interpolation::input(ctx, "interpolation")?;
    let (w, h, map) = rotation(input.width(), input.height(), angle);
    let out = resample(&input, w, h, &map, interpolation, ctx.cancellation())?;
    ctx.set_output("image", out)
}

fn map_frame(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let input: Image = ctx.input("image")?;
    let tf = Tf::input(ctx, "transform")?;
    if tf.from != input.frame() {
        return Err(NodeError::invalid_input(format!(
            "the transform maps frame `{}` but the image is in `{}`",
            tf.from,
            input.frame()
        ))
        .with_code("frame-mismatch"));
    }
    let map = Affine2::similarity(tf.scale, tf.theta, tf.x, tf.y);
    let spatial = input.spatial();
    let to_frame = spatial.to_frame.then(&map);
    if to_frame.inverse().is_none() {
        return Err(
            NodeError::invalid_input("the transform collapses the image")
                .with_code("degenerate-transform"),
        );
    }
    let out = input.with_spatial(ImageSpatial {
        frame: tf.to.as_str().into(),
        to_frame,
        to_source: spatial.to_source,
        // A calibration describes the units of one frame, not of another.
        calibration: None,
    });
    ctx.set_output("image", out)
}

fn calibrate(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let input: Image = ctx.input("image")?;
    let (frame, calibration) = image_calibration(ctx.input_value("calibration")?)
        .map_err(|message| NodeError::invalid_input(message).with_code("invalid-calibration"))?;
    if frame != input.frame() {
        return Err(NodeError::invalid_input(format!(
            "the calibration is for frame `{frame}` but the image is in `{}`",
            input.frame()
        ))
        .with_code("calibration-mismatch"));
    }
    if let Some(problem) = calibration.problem() {
        return Err(NodeError::invalid_input(problem).with_code("invalid-calibration"));
    }
    let spatial = ImageSpatial {
        calibration: Some(Arc::new(calibration)),
        ..input.spatial().clone()
    };
    ctx.set_output("image", input.with_spatial(spatial))
}

pub fn register(registrar: &mut Registrar) {
    let variant = |id: &'static str, name: &str, description: &str| {
        EnumVariant::new(VariantId::from_static(id), name).with_description(description)
    };
    registrar.register_type(TypeDefinition::enumeration(
        INTERPOLATION,
        "Interpolation",
        "How a value between pixel centres is computed.",
        vec![
            variant(
                "nearest",
                "Nearest",
                "The nearest pixel's value. Invents no value: use it for masks and labels.",
            ),
            variant(
                "bilinear",
                "Bilinear",
                "Weighted between the four nearest pixels. For images and continuous fields.",
            ),
            variant(
                "area",
                "Area",
                "The mean of the source pixels a result pixel covers, weighted by coverage: no \
                 aliasing when an image is made smaller (as models are trained with). Bilinear \
                 along an axis that grows. Resizing and letterboxing only.",
            ),
        ],
    ));
    let interpolation = |default: &str| {
        InputDefinition::new(
            PortId::from_static("interpolation"),
            "Interpolation",
            INTERPOLATION,
        )
        .with_default(Literal::String(default.into()))
        .with_description("Nearest for masks and labels, bilinear for images and fields.")
    };
    let image_in = || InputDefinition::new(IMAGE, "Image", core_types::IMAGE);
    let image_out = || OutputDefinition::new(IMAGE, "Image", core_types::IMAGE);
    registrar.register_node(
        NodeDefinition::new(NodeTypeId::from_static("std.image.resize"), "Resize Image")
            .with_description(
                "Resamples the image to a new width and height. The result keeps the frame, \
                 source and calibration; its pixels are scaled in the frame, so positions \
                 found in it are in the frame's coordinates and its view links to the \
                 original's.",
            )
            .with_category(CATEGORY)
            .with_input(image_in())
            .with_input(
                InputDefinition::new(PortId::from_static("width"), "Width", core_types::INT)
                    .with_description("Pixels, 1 to 65536."),
            )
            .with_input(
                InputDefinition::new(PortId::from_static("height"), "Height", core_types::INT)
                    .with_description("Pixels, 1 to 65536."),
            )
            .with_input(interpolation("bilinear"))
            .with_output(image_out()),
        stateless(resize),
    );
    registrar.register_node(
        NodeDefinition::new(NodeTypeId::from_static("std.image.letterbox"), "Letterbox Image")
            .with_description(
                "Scales the image to fit Width × Height keeping its aspect ratio and pads the \
                 rest with Fill, centred (an odd leftover pixel goes to the right and bottom). \
                 The result keeps the frame and source: positions found in it map back to the \
                 original image exactly (ADR 0050). Scale, Left and Top say where the content is.",
            )
            .with_category(CATEGORY)
            .with_input(image_in())
            .with_input(
                InputDefinition::new(PortId::from_static("width"), "Width", core_types::INT)
                    .with_description("Pixels, 1 to 65536."),
            )
            .with_input(
                InputDefinition::new(PortId::from_static("height"), "Height", core_types::INT)
                    .with_description("Pixels, 1 to 65536."),
            )
            .with_input(
                InputDefinition::new(PortId::from_static("fill"), "Fill", core_types::FLOAT)
                    .with_default(Literal::Float(0.0))
                    .with_description("The value of the padding in every channel (a model's convention, such as 114)."),
            )
            .with_input(interpolation("bilinear"))
            .with_output(image_out())
            .with_output(OutputDefinition::new(PortId::from_static("scale"), "Scale", core_types::FLOAT).with_description("Output pixels per input pixel."))
            .with_output(OutputDefinition::new(PortId::from_static("left"), "Left", core_types::INT).with_description("Padding on the left, in pixels."))
            .with_output(OutputDefinition::new(PortId::from_static("top"), "Top", core_types::INT).with_description("Padding at the top, in pixels.")),
        stateless(letterbox_node),
    );
    let margin_in = |id: &'static str, name: &str| {
        InputDefinition::new(PortId::from_static(id), name, core_types::INT)
            .with_default(Literal::Int(0))
            .with_description("Pixels, 0 to 65536.")
    };
    registrar.register_node(
        NodeDefinition::new(NodeTypeId::from_static("std.image.pad"), "Pad Image")
            .with_description(
                "Adds margins of Fill around the image. Keeps frame and source: the original \
                 pixels stay where they were in the frame.",
            )
            .with_category(CATEGORY)
            .with_input(image_in())
            .with_input(margin_in("left", "Left"))
            .with_input(margin_in("top", "Top"))
            .with_input(margin_in("right", "Right"))
            .with_input(margin_in("bottom", "Bottom"))
            .with_input(
                InputDefinition::new(PortId::from_static("fill"), "Fill", core_types::FLOAT)
                    .with_default(Literal::Float(0.0))
                    .with_description("The value of the margins in every channel."),
            )
            .with_output(image_out()),
        stateless(pad),
    );
    registrar.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.image.center_crop"),
            "Centre Crop",
        )
        .with_description(
            "The Width × Height pixels at the centre of the image (an odd leftover pixel is \
                 cut on the right and bottom). Keeps frame and source. A crop larger than the \
                 image is `invalid-size`.",
        )
        .with_category(CATEGORY)
        .with_input(image_in())
        .with_input(
            InputDefinition::new(PortId::from_static("width"), "Width", core_types::INT)
                .with_description("Pixels, at most the image's width."),
        )
        .with_input(
            InputDefinition::new(PortId::from_static("height"), "Height", core_types::INT)
                .with_description("Pixels, at most the image's height."),
        )
        .with_output(image_out()),
        stateless(center_crop),
    );
    registrar.register_node(
        NodeDefinition::new(NodeTypeId::from_static("std.image.rotate"), "Rotate Image")
            .with_description(
                "Turns the image about its centre, counter-clockwise as people see it, into \
                 the bounding box of the turned image; uncovered pixels are 0 (NaN for a \
                 float field). Keeps frame, source and calibration: the pixels are rotated \
                 in the frame.",
            )
            .with_category(CATEGORY)
            .with_input(image_in())
            .with_input(
                InputDefinition::new(PortId::from_static("angle"), "Angle", ANGLE)
                    .with_description("Counter-clockwise on screen."),
            )
            .with_input(interpolation("bilinear"))
            .with_output(image_out()),
        stateless(rotate),
    );
    registrar.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.image.map_frame"),
            "Place Image in Frame",
        )
        .with_description(
            "The same pixels, placed in another frame through a transform from the image's \
                 frame (for example the inverse of a fixture's pose, to place an image in the \
                 part's frame). No pixel is resampled. A calibration is dropped: it described \
                 the units of the old frame. Fails with `frame-mismatch` when the transform \
                 does not start in the image's frame.",
        )
        .with_category(CATEGORY)
        .with_input(image_in())
        .with_input(InputDefinition::new(
            PortId::from_static("transform"),
            "Transform",
            TRANSFORM,
        ))
        .with_output(image_out()),
        stateless(map_frame),
    );
    registrar.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.image.calibrate"),
            "Calibrate Image",
        )
        .with_description(
            "Attaches a calibration (the physical size of a unit of the image's frame) to \
                 the image, so viewers and agents can show physical lengths and areas. The \
                 pixels are shared. Fails with `calibration-mismatch` when the calibration is \
                 for another frame and `invalid-calibration` when it has no identity or no \
                 positive size.",
        )
        .with_category(CATEGORY)
        .with_input(image_in())
        .with_input(InputDefinition::new(
            PortId::from_static("calibration"),
            "Calibration",
            CALIBRATION,
        ))
        .with_output(image_out()),
        stateless(calibrate),
    );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use ov_core::{Literal, Registry, Type, Value};

    use super::*;
    use crate::StdExtension;
    use crate::test_support::{output, run_node};

    fn registry() -> Registry {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&StdExtension).unwrap();
        registry
    }

    fn value(ty: TypeId, json: &str) -> Value {
        let literal: Literal = serde_json::from_str(json).unwrap();
        registry()
            .value_from_literal(&literal, &Type::from(ty))
            .unwrap()
    }

    fn image(out: &[(PortId, Value)]) -> Image {
        match output(out, "image") {
            Value::Image(image) => image,
            other => panic!("{other:?}"),
        }
    }

    fn resize_with(
        source: Image,
        width: i64,
        height: i64,
        how: &'static str,
    ) -> Result<Image, ov_core::NodeError> {
        run_node(
            "std.image.resize",
            &[
                ("image", Value::Image(source)),
                ("width", Value::Int(width)),
                ("height", Value::Int(height)),
                (
                    "interpolation",
                    Value::enumeration(INTERPOLATION, VariantId::from_static(how)),
                ),
            ],
        )
        .map(|out| image(&out))
    }

    #[test]
    fn area_interpolation_averages_what_each_pixel_covers() {
        let gray =
            |w: u32, h: u32, v: Vec<u8>| Image::from_vec(w, h, PixelFormat::Gray8, v).unwrap();
        // Halving: each result pixel is the mean of a 2×2 block.
        let source = gray(4, 2, vec![0, 100, 10, 30, 200, 60, 50, 70]);
        let half = resize_with(source.clone(), 2, 1, "area").unwrap();
        assert_eq!(half.row(0), [90, 40]);
        // A fractional footprint weights the pixel it covers partly:
        // [0, 1.5) gives (0 + 90 / 2) / 1.5 = 30, [1.5, 3) gives 150.
        let third = resize_with(gray(3, 1, vec![0, 90, 180]), 2, 1, "area").unwrap();
        assert_eq!(third.row(0), [30, 150]);
        // A fine pattern shrunk 8× is its mean with area, aliased with bilinear.
        let stripes: Vec<u8> = (0..64 * 8)
            .map(|i| if (i % 64) % 4 == 3 { 200 } else { 0 })
            .collect();
        let fine = gray(64, 8, stripes);
        let area = resize_with(fine.clone(), 8, 1, "area").unwrap();
        assert_eq!(area.row(0), [50; 8]);
        let bilinear = resize_with(fine, 8, 1, "bilinear").unwrap();
        assert_eq!(bilinear.row(0), [100; 8]);
        // Growing is bilinear.
        let grown = resize_with(source.clone(), 8, 4, "area").unwrap();
        let reference = resize_with(source.clone(), 8, 4, "bilinear").unwrap();
        assert!((0..4).all(|y| grown.row(y) == reference.row(y)));
        // Rotating with area is refused; label maps take nearest only.
        let error = run_node(
            "std.image.rotate",
            &[
                ("image", Value::Image(source)),
                (
                    "angle",
                    value(ANGLE, r#"{"value": 30, "unit": "deg"}"#),
                ),
                (
                    "interpolation",
                    Value::enumeration(INTERPOLATION, VariantId::from_static("area")),
                ),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("unsupported-interpolation"));
    }

    #[test]
    fn sixteen_bit_and_label_images_keep_their_depth_and_values() {
        let data: Vec<u8> = [1000u16, 60000]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let deep = Image::from_vec(2, 1, PixelFormat::Gray16, data).unwrap();
        let big = resize_with(deep.clone(), 4, 1, "nearest").unwrap();
        assert_eq!(big.format(), PixelFormat::Gray16);
        let values: Vec<u16> = (0..4).map(|x| big.u16_at(x, 0).unwrap()).collect();
        assert_eq!(values, [1000, 1000, 60000, 60000]);
        // Bilinear interpolates in 16 bits, not 8.
        let smooth = resize_with(deep, 4, 1, "bilinear").unwrap();
        assert!(smooth.u16_at(1, 0).unwrap() > 255);

        let labels: Vec<u8> = [-5i32, 70000]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let labels = Image::from_vec(2, 1, PixelFormat::Gray32S, labels).unwrap();
        let big = resize_with(labels.clone(), 4, 1, "nearest").unwrap();
        let values: Vec<i32> = (0..4).map(|x| big.i32_at(x, 0).unwrap()).collect();
        assert_eq!(values, [-5, -5, 70000, 70000]);
        let error = resize_with(labels, 4, 1, "bilinear").unwrap_err();
        assert_eq!(error.code.as_deref(), Some("unsupported-interpolation"));
    }

    /// A 4 × 2 gray image with values 0, 10, 20, … row by row.
    fn ramp() -> Image {
        Image::from_vec(4, 2, PixelFormat::Gray8, (0..8).map(|v| v * 10).collect()).unwrap()
    }

    #[test]
    fn resizing_records_the_scale_and_nearest_invents_no_values() {
        let source = ramp().with_frame("cam");
        let out = run_node(
            "std.image.resize",
            &[
                ("image", Value::Image(source.clone())),
                ("width", Value::Int(8)),
                ("height", Value::Int(4)),
                (
                    "interpolation",
                    Value::enumeration(INTERPOLATION, VariantId::from_static("nearest")),
                ),
            ],
        )
        .unwrap();
        let big = image(&out);
        assert_eq!((big.width(), big.height()), (8, 4));
        // Every value of the result is a value of the source.
        assert!(big.data().iter().all(|v| v % 10 == 0));
        assert_eq!(big.row(0)[..4], [0, 0, 10, 10]);
        // Same frame and source; pixels are half units of the frame.
        assert_eq!(big.frame(), "cam");
        assert_eq!(big.source(), source.source());
        assert_eq!(big.spatial().to_frame, Affine2::scaling(0.5, 0.5));
        assert_eq!(big.spatial().to_source, Affine2::scaling(0.5, 0.5));
        // Bilinear makes values in between.
        let out = run_node(
            "std.image.resize",
            &[
                ("image", Value::Image(source)),
                ("width", Value::Int(8)),
                ("height", Value::Int(2)),
            ],
        )
        .unwrap();
        assert_eq!(image(&out).row(0)[..4], [0, 3, 8, 13]);
        assert!(
            run_node(
                "std.image.resize",
                &[
                    ("image", Value::Image(ramp())),
                    ("width", Value::Int(0)),
                    ("height", Value::Int(2))
                ],
            )
            .is_err()
        );
    }

    #[test]
    fn rotating_a_quarter_turn_transposes_and_keeps_positions_in_the_frame() {
        let angle = value(crate::quantities::ANGLE, r#"{"value": 90, "unit": "deg"}"#);
        let out = run_node(
            "std.image.rotate",
            &[
                ("image", Value::Image(ramp())),
                ("angle", angle),
                (
                    "interpolation",
                    Value::enumeration(INTERPOLATION, VariantId::from_static("nearest")),
                ),
            ],
        )
        .unwrap();
        let turned = image(&out);
        assert_eq!((turned.width(), turned.height()), (2, 4));
        // Counter-clockwise on screen: the top-right pixel (30) goes to the
        // top-left, the top-left (0) to the bottom-left.
        assert_eq!(turned.row(0), [30, 70]);
        assert_eq!(turned.row(3), [0, 40]);
        // A pixel centre of the result maps to the frame position of the
        // source pixel it came from.
        let (x, y) = turned.spatial().pixel_to_frame(0.5, 0.5);
        assert!((x - 3.5).abs() < 1e-9 && (y - 0.5).abs() < 1e-9, "{x} {y}");
    }

    #[test]
    fn a_float_field_is_resampled_with_no_value_outside() {
        let data: Vec<u8> = [0.25f32, 0.75]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let field = Image::from_vec(2, 1, PixelFormat::Gray32F, data).unwrap();
        let angle = value(crate::quantities::ANGLE, r#"{"value": 45, "unit": "deg"}"#);
        let out = run_node(
            "std.image.rotate",
            &[("image", Value::Image(field)), ("angle", angle)],
        )
        .unwrap();
        let turned = image(&out);
        assert_eq!(turned.format(), PixelFormat::Gray32F);
        let values: Vec<f32> = (0..turned.height())
            .flat_map(|y| (0..turned.width()).map(move |x| (x, y)))
            .map(|(x, y)| turned.float_at(x, y).unwrap())
            .collect();
        assert!(values.iter().any(|v| v.is_nan()), "corners have no value");
        assert!(
            values
                .iter()
                .filter(|v| v.is_finite())
                .all(|v| (0.25..=0.75).contains(v))
        );
    }

    #[test]
    fn an_image_is_placed_in_a_frame_and_calibrated_without_copying_pixels() {
        let source = ramp();
        let tf = value(
            crate::frames::TRANSFORM,
            r#"{"from": "image", "to": "part", "x": -1, "y": 0, "angle": {"value": 0, "unit": "deg"}, "scale": 0.5}"#,
        );
        let out = run_node(
            "std.image.map_frame",
            &[
                ("image", Value::Image(source.clone())),
                ("transform", tf.clone()),
            ],
        )
        .unwrap();
        let placed = image(&out);
        assert!(placed.shares_buffer_with(&source));
        assert_eq!(placed.frame(), "part");
        assert_eq!(placed.spatial().pixel_to_frame(2.0, 2.0), (0.0, 1.0));
        assert_eq!(placed.spatial().to_source, Affine2::IDENTITY);
        // The transform must start in the image's frame.
        let err = run_node(
            "std.image.map_frame",
            &[("image", Value::Image(placed)), ("transform", tf)],
        )
        .unwrap_err();
        assert_eq!(err.code.as_deref(), Some("frame-mismatch"));

        let calibration = value(
            CALIBRATION,
            r#"{"pixel_size": {"value": 20, "unit": "um"}, "id": "station-1", "version": 2}"#,
        );
        let out = run_node(
            "std.image.calibrate",
            &[
                ("image", Value::Image(source.clone())),
                ("calibration", calibration),
            ],
        )
        .unwrap();
        let c = image(&out);
        let cal = c.spatial().calibration.clone().unwrap();
        assert_eq!(
            (cal.id.as_str(), cal.version, cal.unit.as_str()),
            ("station-1", 2, "um")
        );
        assert!((cal.metres_per_unit - 20e-6).abs() < 1e-15);
        // Without an identity, or for another frame: refused.
        let anonymous = value(
            CALIBRATION,
            r#"{"pixel_size": {"value": 20, "unit": "um"}}"#,
        );
        let err = run_node(
            "std.image.calibrate",
            &[
                ("image", Value::Image(source.clone())),
                ("calibration", anonymous),
            ],
        )
        .unwrap_err();
        assert_eq!(err.code.as_deref(), Some("invalid-calibration"));
        let other = value(
            CALIBRATION,
            r#"{"frame": "part", "pixel_size": {"value": 1, "unit": "mm"}, "id": "x"}"#,
        );
        let err = run_node(
            "std.image.calibrate",
            &[("image", Value::Image(source)), ("calibration", other)],
        )
        .unwrap_err();
        assert_eq!(err.code.as_deref(), Some("calibration-mismatch"));
    }

    #[test]
    fn a_crop_of_a_resized_image_stays_in_the_frame() {
        let out = run_node(
            "std.image.resize",
            &[
                ("image", Value::Image(ramp())),
                ("width", Value::Int(8)),
                ("height", Value::Int(4)),
            ],
        )
        .unwrap();
        let big = image(&out);
        // The rectangle [1, 3) × [0, 1) of the frame is 4 × 2 pixels.
        let rect = value(
            crate::geometry::RECTANGLE,
            r#"{"center": {"x": 2, "y": 0.5}, "width": 2, "height": 1}"#,
        );
        let out = run_node(
            "std.image.crop",
            &[("image", Value::Image(big)), ("rectangle", rect)],
        )
        .unwrap();
        let crop = image(&out);
        assert_eq!((crop.width(), crop.height()), (4, 2));
        assert_eq!(crop.spatial().pixel_to_frame(0.0, 0.0), (1.0, 0.0));
    }
}
