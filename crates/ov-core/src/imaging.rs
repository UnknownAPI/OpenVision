//! Resampling an image into a new grid (SDK 0.11): the kernels behind
//! `std.image.resize`, `std.image.letterbox`, `std.image.rotate` and the
//! model preprocessing of `ai.preprocess`, shared so that an extension
//! resizes exactly as the standard library does. Every result records the
//! mapping in its spatial metadata (ADR 0032), so positions found on it map
//! back to the source.

use crate::{Affine2, CancellationToken, Image, NodeError, PixelFormat};

fn image_error(error: crate::ImageError) -> NodeError {
    NodeError::internal(error.to_string())
}

/// How a resampled pixel is computed from its neighbours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interpolation {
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
    /// The interpolation named `nearest`, `bilinear` or `area`.
    pub fn from_name(name: &str) -> Option<Interpolation> {
        match name {
            "nearest" => Some(Interpolation::Nearest),
            "bilinear" => Some(Interpolation::Bilinear),
            "area" => Some(Interpolation::Area),
            _ => None,
        }
    }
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
pub fn resample(
    image: &Image,
    width: u32,
    height: u32,
    new_to_old: &Affine2,
    interpolation: Interpolation,
    cancel: &CancellationToken,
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
    let empty = if float { f64::NAN } else { 0.0 };
    let fill = |j: usize, data: &mut [u8]| {
        if j % 64 == 0 && cancel.is_cancelled() {
            return false;
        }
        let mut a = [0.0; 4];
        let mut b = [0.0; 4];
        let mut c = [0.0; 4];
        let mut d = [0.0; 4];
        let mut value = [0.0; 4];
        for i in 0..width {
            let (sx, sy) = new_to_old.apply(f64::from(i) + 0.5, j as f64 + 0.5);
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
            let at = i as usize * bpp;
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
        true
    };
    let row = width as usize * bpp;
    let data = crate::threads::fill_rows(height as usize, row, band(width, 1.0), fill)
        .ok_or_else(NodeError::cancelled)?;
    let spatial = image.spatial().resampled(new_to_old);
    Ok(Image::from_vec(width, height, format, data)
        .map_err(image_error)?
        .derived_from(image)
        .with_spatial(spatial))
}

/// The fewest rows worth a thread: about 2^15 pixels looked at, some hundred
/// microseconds.
fn band(width: u32, looked_at: f64) -> usize {
    let row = f64::from(width.max(1)) * looked_at;
    (32_768.0 / row).ceil().max(1.0) as usize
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
    cancel: &CancellationToken,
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
    let fill = |j: usize, data: &mut [u8]| {
        if j % 16 == 0 && cancel.is_cancelled() {
            return false;
        }
        let wy = &ys[j];
        let mut px = [0.0; 4];
        let mut value = [0.0; 4];
        for (i, wx) in xs.iter().enumerate() {
            let found = !wx.is_empty() && !wy.is_empty();
            value[..n].fill(0.0);
            if found && !scalar {
                for &(y, vy) in wy {
                    let row = image.row(y);
                    for &(x, vx) in wx {
                        for (sum, p) in value.iter_mut().zip(&row[x * n..(x + 1) * n]) {
                            *sum += f64::from(*p) * vx * vy;
                        }
                    }
                }
            } else if found {
                for &(y, vy) in wy {
                    for &(x, vx) in wx {
                        channels(image, x as i64, y as i64, &mut px);
                        for k in 0..n {
                            value[k] += px[k] * vx * vy;
                        }
                    }
                }
            }
            let at = i * bpp;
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
        true
    };
    let row = width as usize * bpp;
    let covered = (new_to_old.a * new_to_old.d).max(1.0);
    let data = crate::threads::fill_rows(height as usize, row, band(width, covered), fill)
        .ok_or_else(NodeError::cancelled)?;
    let spatial = image.spatial().resampled(new_to_old);
    Ok(Image::from_vec(width, height, format, data)
        .map_err(image_error)?
        .derived_from(image)
        .with_spatial(spatial))
}

/// The bytes of one pixel of `format` with every channel `fill` (alpha
/// opaque), saturated to the format's range.
pub(crate) fn fill_pixel(format: PixelFormat, fill: f64) -> Vec<u8> {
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
pub fn place_on_canvas(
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
pub fn letterbox(
    image: &Image,
    width: u32,
    height: u32,
    fill: f64,
    interpolation: Interpolation,
    cancel: &CancellationToken,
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
