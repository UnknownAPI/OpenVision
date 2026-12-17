//! Image handles and binary previews.
//!
//! A frontend never receives pixels inside JSON. Run results carry
//! [`ImageHandle`]s; the pixels are fetched separately, as bytes, through
//! [`encode_preview`].
//!
//! Ownership and lifetime: the [`ImageStore`] of a session holds a reference
//! to every image produced by the **most recent run** (no pixel copy — images
//! are reference counted). Storing a new run, or opening, creating or closing
//! a document, releases all previous images at once. Handle numbers are never
//! reused within a session, so a handle from an earlier run is detected as
//! stale instead of resolving to a different image.

use std::collections::BTreeMap;

use ov_core::{Affine2, Image, ImageCalibration, PixelFormat};
use serde::{Deserialize, Serialize};

/// Refers to an image held by a session's [`ImageStore`].
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ImageHandle(pub u64);

/// Metadata of an image result, sent alongside its handle.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ImageInfo {
    pub handle: ImageHandle,
    pub width: u32,
    pub height: u32,
    pub format: PixelFormat,
    /// The coordinate frame of the pixel coordinates.
    pub frame: String,
    /// The position of pixel (0, 0) in `frame`: overlays in that frame are
    /// drawn at their coordinates minus the origin.
    pub origin_x: f64,
    pub origin_y: f64,
    /// Pixel coordinates to coordinates in `frame` (`origin_*` is its
    /// translation). See [`ov_core::ImageSpatial`].
    pub to_frame: Affine2,
    /// Pixel coordinates to pixel coordinates of the acquisition
    /// (`source`): what crops, resizes and rotations did to the grid.
    pub to_source: Affine2,
    /// The physical size of the units of `frame`, if the image is
    /// calibrated (see [`crate::calibration_of`]).
    pub calibration: Option<ImageCalibration>,
    /// The acquisition the pixels came from (`Image::source`, below 2^53):
    /// a placement found in an image fits only images of the same source.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub source: u64,
}

/// Exact values of pixel `(x, y)`: one per channel (a float field's value,
/// NaN for no value). `None` outside the image.
pub fn sample_values(image: &Image, x: u32, y: u32) -> Option<Vec<f64>> {
    if x >= image.width() || y >= image.height() {
        return None;
    }
    if !image.format().is_8bit() {
        return image.scalar_at(x, y).map(|v| vec![v]);
    }
    let n = image.format().bytes_per_pixel();
    let row = image.row(y as usize);
    Some(
        row[x as usize * n..(x as usize + 1) * n]
            .iter()
            .map(|v| f64::from(*v))
            .collect(),
    )
}

/// Most raster overlays a run (or a pause) stores for display.
pub const MAX_RASTER_OVERLAYS: usize = 32;
/// Most bytes of raster overlays (values and coloured raster) a run stores.
pub const MAX_RASTER_BYTES: usize = 256 << 20;

/// Most images a session keeps pinned.
pub const MAX_PINNED_IMAGES: usize = 16;
/// Most pixel bytes a session keeps pinned (images shared by several pins
/// count once per pin: the bound is conservative).
pub const MAX_PINNED_BYTES: usize = 1 << 30;

/// An image kept across runs at someone's request, under its own handle.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PinnedImage {
    /// The pinned image; `info.handle` is the pin's own handle, distinct
    /// from the run handle it was pinned from.
    pub info: ImageInfo,
    /// What the person called it (by default the output it came from).
    pub label: String,
    /// The run handle it was pinned from.
    pub pinned_from: ImageHandle,
}

/// Why an image could not be pinned.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum PinError {
    #[error("at most {MAX_PINNED_IMAGES} images can be pinned; unpin one first")]
    TooMany,
    #[error("pinning this image would keep more than {} MiB pinned; unpin one first", MAX_PINNED_BYTES >> 20)]
    TooLarge,
}

/// The images of the most recent run, and the images pinned across runs.
///
/// Run images are released when the next run is stored; pinned ones only
/// when they are unpinned or the document changes. Both are bounded: a run
/// by what it produces, pins by [`MAX_PINNED_IMAGES`] and
/// [`MAX_PINNED_BYTES`].
#[derive(Default)]
pub struct ImageStore {
    next: u64,
    images: BTreeMap<ImageHandle, Image>,
    pinned: BTreeMap<ImageHandle, (Image, PinnedImage)>,
}

impl ImageStore {
    /// The next handle follows `first`; handles already given stay.
    pub fn number_from(&mut self, first: u64) {
        self.next = self.next.max(first);
    }

    /// Keeps `image` alive and returns a new handle for it.
    pub fn insert(&mut self, image: Image) -> ImageInfo {
        let info = self.describe(&image);
        self.images.insert(info.handle, image);
        info
    }

    /// Metadata of `image` under a new handle.
    fn describe(&mut self, image: &Image) -> ImageInfo {
        self.next += 1;
        ImageInfo::of(ImageHandle(self.next), image)
    }
}

impl ImageInfo {
    /// The metadata of `image` under `handle`.
    pub fn of(handle: ImageHandle, image: &Image) -> ImageInfo {
        ImageInfo {
            handle,
            width: image.width(),
            height: image.height(),
            format: image.format(),
            frame: image.frame().to_owned(),
            origin_x: image.spatial().origin().0,
            origin_y: image.spatial().origin().1,
            to_frame: image.spatial().to_frame,
            to_source: image.spatial().to_source,
            calibration: image.spatial().calibration.as_deref().cloned(),
            source: image.source(),
        }
    }
}

impl ImageStore {
    /// The image for a handle (of the last run or pinned), or `None` if the
    /// handle is stale or unknown.
    pub fn get(&self, handle: ImageHandle) -> Option<&Image> {
        self.images
            .get(&handle)
            .or_else(|| self.pinned.get(&handle).map(|(image, _)| image))
    }

    /// Releases one image of the last run; its handle becomes stale.
    pub fn remove(&mut self, handle: ImageHandle) {
        self.images.remove(&handle);
    }

    /// Releases the images of the last run; pinned images stay. Their
    /// handles become stale.
    pub fn clear(&mut self) {
        self.images.clear();
    }

    /// Releases every image, pinned ones included.
    pub fn clear_all(&mut self) {
        self.images.clear();
        self.pinned.clear();
    }

    /// Keeps the run image `handle` beyond the next run, under a new handle.
    /// No pixels are copied. `None` if the handle is not a run image.
    pub fn pin(
        &mut self,
        handle: ImageHandle,
        label: String,
    ) -> Option<Result<PinnedImage, PinError>> {
        let image = self.images.get(&handle)?.clone();
        if self.pinned.len() >= MAX_PINNED_IMAGES {
            return Some(Err(PinError::TooMany));
        }
        // What is held is the whole buffer of each, once.
        let buffers: BTreeMap<usize, u64> = (self.pinned.values().map(|(image, _)| image))
            .chain([&image])
            .map(Image::backing)
            .collect();
        if buffers.values().sum::<u64>() > MAX_PINNED_BYTES as u64 {
            return Some(Err(PinError::TooLarge));
        }
        // A pin is a handle of its own, never reused, so a pin and the run
        // image it came from stay distinguishable.
        let info = self.describe(&image);
        let pin = PinnedImage {
            info,
            label,
            pinned_from: handle,
        };
        self.pinned.insert(pin.info.handle, (image, pin.clone()));
        Some(Ok(pin))
    }

    /// Releases a pinned image; `false` if `handle` is not pinned.
    pub fn unpin(&mut self, handle: ImageHandle) -> bool {
        self.pinned.remove(&handle).is_some()
    }

    /// The pinned images, oldest first.
    pub fn pinned(&self) -> Vec<PinnedImage> {
        self.pinned.values().map(|(_, pin)| pin.clone()).collect()
    }

    /// Images held: those of the last run and the pinned ones.
    pub fn len(&self) -> usize {
        self.images.len() + self.pinned.len()
    }

    pub fn is_empty(&self) -> bool {
        self.images.is_empty() && self.pinned.is_empty()
    }
}

/// First bytes of an encoded preview.
pub const PREVIEW_MAGIC: [u8; 4] = *b"OVIM";
pub const PREVIEW_VERSION: u32 = 1;
/// Size of the preview header in bytes.
pub const PREVIEW_HEADER_LEN: usize = 24;
/// Largest preview edge produced when the caller does not ask for less.
pub const DEFAULT_MAX_PREVIEW_DIMENSION: u32 = 4096;

/// Encodes an image for display.
///
/// Layout (all integers little-endian `u32`): magic `OVIM`, version, preview
/// width, preview height, source width, source height, followed by
/// `width × height × 4` bytes of RGBA8 pixels, rows top to bottom, no padding.
///
/// Images whose longer edge exceeds `max_dimension` are reduced by an integer
/// factor using nearest-neighbour sampling (every *n*-th pixel); smaller
/// images are sent at full resolution. Gray becomes R=G=B with opaque alpha.
pub fn encode_preview(image: &Image, max_dimension: u32) -> Vec<u8> {
    let max_dimension = max_dimension.max(1);
    let longest = image.width().max(image.height());
    let step = longest.div_ceil(max_dimension).max(1);
    let width = image.width().div_ceil(step);
    let height = image.height().div_ceil(step);

    let mut out = Vec::with_capacity(PREVIEW_HEADER_LEN + width as usize * height as usize * 4);
    out.extend_from_slice(&PREVIEW_MAGIC);
    for value in [
        PREVIEW_VERSION,
        width,
        height,
        image.width(),
        image.height(),
    ] {
        out.extend_from_slice(&value.to_le_bytes());
    }

    let channels = image.format().bytes_per_pixel();
    let range = float_range(image);
    for row in image.rows().step_by(step as usize) {
        for pixel in row.chunks_exact(channels).step_by(step as usize) {
            match image.format() {
                PixelFormat::Gray8 => out.extend_from_slice(&[pixel[0], pixel[0], pixel[0], 255]),
                PixelFormat::Rgb8 => out.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]),
                PixelFormat::Rgba8 => out.extend_from_slice(pixel),
                PixelFormat::Gray16 | PixelFormat::Gray32S | PixelFormat::Gray32F => {
                    out.extend_from_slice(&scalar_gray(image.format(), pixel, range));
                }
            }
        }
    }
    out
}

/// The value of one pixel of a scalar image (`Gray16`, `Gray32S`,
/// `Gray32F`) from its little-endian bytes; `None` for other formats.
fn scalar_value(format: PixelFormat, bytes: &[u8]) -> Option<f32> {
    match format {
        PixelFormat::Gray16 => Some(f32::from(u16::from_le_bytes([bytes[0], bytes[1]]))),
        PixelFormat::Gray32S => {
            Some(i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f32)
        }
        PixelFormat::Gray32F => Some(f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])),
        PixelFormat::Gray8 | PixelFormat::Rgb8 | PixelFormat::Rgba8 => None,
    }
}

/// The smallest and largest finite value of a scalar image (`Gray16`,
/// `Gray32S`, `Gray32F`): how its pixels are shown as gray (the values
/// themselves are read with [`crate::sample_values`]). `None` for 8-bit
/// formats or no finite value.
pub fn float_range(image: &Image) -> Option<(f32, f32)> {
    if image.format().is_8bit() {
        return None;
    }
    let size = image.format().bytes_per_pixel();
    let mut range: Option<(f32, f32)> = None;
    for row in image.rows() {
        for bytes in row.chunks_exact(size) {
            let v = scalar_value(image.format(), bytes).unwrap_or(f32::NAN);
            if v.is_finite() {
                range = Some(match range {
                    None => (v, v),
                    Some((lo, hi)) => (lo.min(v), hi.max(v)),
                });
            }
        }
    }
    range
}

/// A float pixel as RGBA gray, stretched over `range`; no value (NaN or
/// infinite) is transparent.
fn scalar_gray(format: PixelFormat, bytes: &[u8], range: Option<(f32, f32)>) -> [u8; 4] {
    let v = scalar_value(format, bytes).unwrap_or(f32::NAN);
    match range {
        Some((lo, hi)) if v.is_finite() => {
            let t = if hi > lo { (v - lo) / (hi - lo) } else { 0.5 };
            let g = (t * 255.0).round().clamp(0.0, 255.0) as u8;
            [g, g, g, 255]
        }
        _ => [0, 0, 0, 0],
    }
}

/// Parses the path and query of a preview request, `/<handle>` and
/// `max=<pixels>`, as used by frontends that fetch previews over a URL.
/// Without `max`, [`DEFAULT_MAX_PREVIEW_DIMENSION`] applies.
pub fn parse_preview_request(
    path: &str,
    query: Option<&str>,
) -> Result<(ImageHandle, u32), String> {
    let id = path.trim_start_matches('/');
    let handle = id
        .parse::<u64>()
        .map(ImageHandle)
        .map_err(|_| format!("`{id}` is not an image handle"))?;
    let mut max_dimension = DEFAULT_MAX_PREVIEW_DIMENSION;
    for pair in query
        .unwrap_or_default()
        .split('&')
        .filter(|p| !p.is_empty())
    {
        if let Some(value) = pair.strip_prefix("max=") {
            max_dimension = value
                .parse::<u32>()
                .ok()
                .filter(|max| *max > 0)
                .ok_or_else(|| format!("`{value}` is not a valid maximum dimension"))?;
        }
    }
    Ok((handle, max_dimension))
}

/// First bytes of an encoded region.
pub const REGION_MAGIC: [u8; 4] = *b"OVRG";
pub const REGION_VERSION: u32 = 1;
/// Size of the region header in bytes: the magic and eleven `u32`.
pub const REGION_HEADER_LEN: usize = 48;
/// Most pixels one region response may hold (after reduction).
pub const MAX_REGION_PIXELS: u64 = 4096 * 4096;
/// Deepest reduction level: 2^12 = 4096 source pixels per output pixel edge.
pub const MAX_REGION_LEVEL: u32 = 12;

/// A rectangle of an image's pixels, reduced by `2^level` on each axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegionRequest {
    /// Top-left source pixel.
    pub x: u32,
    pub y: u32,
    /// Size in source pixels; clipped to the image.
    pub width: u32,
    pub height: u32,
    /// Each output pixel is the mean of a `2^level` square of source pixels.
    pub level: u32,
}

/// Why a region cannot be encoded.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RegionError {
    #[error("the region starts outside the {width}×{height} image")]
    Outside { width: u32, height: u32 },
    #[error("the region is empty")]
    Empty,
    #[error("level {0} is deeper than {MAX_REGION_LEVEL}")]
    Level(u32),
    #[error("the region would hold {0} pixels, more than {MAX_REGION_PIXELS}")]
    TooLarge(u64),
}

/// Encodes a rectangle of `image` for a viewer that draws large images in
/// tiles and needs exact pixel values at full resolution.
///
/// Layout (all integers little-endian `u32`): magic `OVRG`, version, then
/// the region actually covered after clipping — x, y, width, height in
/// source pixels — the level, the output width and height, the channels
/// per output pixel, and the source width and height; followed by
/// `out_width × out_height × channels` bytes, rows top to bottom, no
/// padding.
///
/// Gray stays one channel and RGB three: a viewer expands them for display,
/// so a gray tile costs a quarter of RGBA. Level 0 copies the source bytes
/// exactly; deeper levels average each `2^level` square (clipped at the
/// image's edge), so a reduced view shows every pixel's contribution
/// instead of every n-th pixel.
pub fn encode_region(image: &Image, request: &RegionRequest) -> Result<Vec<u8>, RegionError> {
    let (iw, ih) = (image.width(), image.height());
    if request.x >= iw || request.y >= ih {
        return Err(RegionError::Outside {
            width: iw,
            height: ih,
        });
    }
    if request.level > MAX_REGION_LEVEL {
        return Err(RegionError::Level(request.level));
    }
    let width = request.width.min(iw - request.x);
    let height = request.height.min(ih - request.y);
    if width == 0 || height == 0 {
        return Err(RegionError::Empty);
    }
    let factor = 1u32 << request.level;
    let out_width = width.div_ceil(factor);
    let out_height = height.div_ceil(factor);
    let pixels = u64::from(out_width) * u64::from(out_height);
    if pixels > MAX_REGION_PIXELS {
        return Err(RegionError::TooLarge(pixels));
    }
    let channels = match image.format() {
        PixelFormat::Gray8 => 1,
        PixelFormat::Rgb8 => 3,
        // A scalar image is sent as RGBA gray (see `scalar_gray`).
        PixelFormat::Rgba8 | PixelFormat::Gray16 | PixelFormat::Gray32S | PixelFormat::Gray32F => 4,
    };
    let mut out = Vec::with_capacity(REGION_HEADER_LEN + pixels as usize * channels);
    out.extend_from_slice(&REGION_MAGIC);
    for value in [
        REGION_VERSION,
        request.x,
        request.y,
        width,
        height,
        request.level,
        out_width,
        out_height,
        channels as u32,
        iw,
        ih,
    ] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    debug_assert_eq!(out.len(), REGION_HEADER_LEN);
    let (x0, y0) = (request.x as usize, request.y as usize);
    // A scalar image is converted to RGBA gray first, row by row.
    let scalar = !image.format().is_8bit();
    let converted: Vec<Vec<u8>> = if scalar {
        let range = float_range(image);
        let size = image.format().bytes_per_pixel();
        image
            .rows()
            .skip(y0)
            .take(height as usize)
            .map(|row| {
                row[x0 * size..(x0 + width as usize) * size]
                    .chunks_exact(size)
                    .flat_map(|p| scalar_gray(image.format(), p, range))
                    .collect()
            })
            .collect()
    } else {
        Vec::new()
    };
    let rows: Vec<&[u8]> = if scalar {
        converted.iter().map(Vec::as_slice).collect()
    } else {
        image
            .rows()
            .skip(y0)
            .take(height as usize)
            .map(|row| &row[x0 * channels..(x0 + width as usize) * channels])
            .collect()
    };
    if factor == 1 {
        for row in rows {
            out.extend_from_slice(row);
        }
        return Ok(out);
    }
    let factor = factor as usize;
    let mut sums = vec![0u32; out_width as usize * channels];
    let mut counts = vec![0u32; out_width as usize];
    for band in rows.chunks(factor) {
        sums.iter_mut().for_each(|s| *s = 0);
        counts.iter_mut().for_each(|c| *c = 0);
        for row in band {
            for (column, pixel) in row.chunks_exact(channels).enumerate() {
                let cell = column / factor;
                counts[cell] += 1;
                for (channel, value) in pixel.iter().enumerate() {
                    sums[cell * channels + channel] += u32::from(*value);
                }
            }
        }
        for (cell, count) in counts.iter().enumerate() {
            for channel in 0..channels {
                let sum = sums[cell * channels + channel];
                // Rounded mean; a count is at least 1 for every cell.
                out.push(((sum + count / 2) / (*count).max(1)) as u8);
            }
        }
    }
    Ok(out)
}

/// What a viewer asks for at `/<handle>?…`: the whole image as a preview
/// (`max=`, [`encode_preview`]) or a region (`x=&y=&w=&h=&level=`,
/// [`encode_region`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageRequest {
    Preview {
        handle: ImageHandle,
        max_dimension: u32,
    },
    Region {
        handle: ImageHandle,
        region: RegionRequest,
    },
}

/// Parses `/<handle>` with either `max=` or a region query. A region needs
/// `x`, `y`, `w` and `h`; `level` defaults to 0.
pub fn parse_image_request(path: &str, query: Option<&str>) -> Result<ImageRequest, String> {
    let pairs: Vec<(&str, &str)> = query
        .unwrap_or_default()
        .split('&')
        .filter(|p| !p.is_empty())
        .filter_map(|p| p.split_once('='))
        .collect();
    let get = |name: &str| pairs.iter().find(|(key, _)| *key == name).map(|(_, v)| *v);
    if get("x").is_none() && get("w").is_none() {
        let (handle, max_dimension) = parse_preview_request(path, query)?;
        return Ok(ImageRequest::Preview {
            handle,
            max_dimension,
        });
    }
    let (handle, _) = parse_preview_request(path, None)?;
    let number = |name: &str, default: Option<u32>| -> Result<u32, String> {
        match get(name) {
            Some(value) => value
                .parse::<u32>()
                .map_err(|_| format!("`{value}` is not a valid `{name}`")),
            None => default.ok_or_else(|| format!("a region request needs `{name}`")),
        }
    };
    Ok(ImageRequest::Region {
        handle,
        region: RegionRequest {
            x: number("x", None)?,
            y: number("y", None)?,
            width: number("w", None)?,
            height: number("h", None)?,
            level: number("level", Some(0))?,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(bytes: &[u8]) -> Vec<u32> {
        bytes[4..PREVIEW_HEADER_LEN]
            .chunks_exact(4)
            .map(|chunk| u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
            .collect()
    }

    #[test]
    fn store_hands_out_unique_handles_and_clear_makes_them_stale() {
        let image = Image::from_vec(1, 1, PixelFormat::Gray8, vec![1]).unwrap();
        let mut store = ImageStore::default();
        let first = store.insert(image.clone());
        let second = store.insert(image.clone());
        assert_ne!(first.handle, second.handle);
        assert_eq!(
            (first.width, first.height, first.format),
            (1, 1, PixelFormat::Gray8)
        );
        // No pixel copy: the stored image is the same buffer.
        assert!(store.get(first.handle).unwrap().shares_buffer_with(&image));

        store.clear();
        assert!(store.is_empty());
        assert!(store.get(first.handle).is_none());
        // Numbers are not reused, so the old handle can never alias a new image.
        let third = store.insert(image);
        assert!(third.handle > second.handle);
        assert!(store.get(first.handle).is_none());
    }

    #[test]
    fn encodes_every_pixel_format_as_rgba() {
        let gray = Image::from_vec(2, 1, PixelFormat::Gray8, vec![7, 200]).unwrap();
        let bytes = encode_preview(&gray, 100);
        assert_eq!(&bytes[..4], b"OVIM");
        assert_eq!(header(&bytes), [1, 2, 1, 2, 1]);
        assert_eq!(
            &bytes[PREVIEW_HEADER_LEN..],
            &[7, 7, 7, 255, 200, 200, 200, 255]
        );

        let rgb = Image::from_vec(1, 1, PixelFormat::Rgb8, vec![1, 2, 3]).unwrap();
        assert_eq!(
            &encode_preview(&rgb, 100)[PREVIEW_HEADER_LEN..],
            &[1, 2, 3, 255]
        );

        let rgba = Image::from_vec(1, 1, PixelFormat::Rgba8, vec![1, 2, 3, 4]).unwrap();
        assert_eq!(
            &encode_preview(&rgba, 100)[PREVIEW_HEADER_LEN..],
            &[1, 2, 3, 4]
        );
    }

    #[test]
    fn row_padding_is_not_part_of_the_preview() {
        let padded =
            Image::from_vec_with_stride(1, 2, PixelFormat::Gray8, 3, vec![5, 99, 99, 6, 99, 99])
                .unwrap();
        let bytes = encode_preview(&padded, 100);
        assert_eq!(&bytes[PREVIEW_HEADER_LEN..], &[5, 5, 5, 255, 6, 6, 6, 255]);
    }

    #[test]
    fn large_images_are_subsampled_and_report_their_source_size() {
        // 5x3 gray ramp, limited to 2 pixels on the longer edge -> step 3.
        let data: Vec<u8> = (0..15).collect();
        let image = Image::from_vec(5, 3, PixelFormat::Gray8, data).unwrap();
        let bytes = encode_preview(&image, 2);
        assert_eq!(header(&bytes), [1, 2, 1, 5, 3]);
        let pixels: Vec<u8> = bytes[PREVIEW_HEADER_LEN..]
            .chunks_exact(4)
            .map(|p| p[0])
            .collect();
        assert_eq!(pixels, [0, 3]);
        assert_eq!(bytes.len(), PREVIEW_HEADER_LEN + 2 * 4);
    }

    #[test]
    fn parses_preview_requests_and_rejects_malformed_ones() {
        assert_eq!(
            parse_preview_request("/42", None),
            Ok((ImageHandle(42), DEFAULT_MAX_PREVIEW_DIMENSION))
        );
        assert_eq!(
            parse_preview_request("/7", Some("max=512&x=1")),
            Ok((ImageHandle(7), 512))
        );
        for (path, query) in [
            ("/abc", None),
            ("/", None),
            ("/-1", None),
            ("/1", Some("max=0")),
            ("/1", Some("max=big")),
        ] {
            assert!(
                parse_preview_request(path, query).is_err(),
                "{path} {query:?}"
            );
        }
    }

    fn region_header(bytes: &[u8]) -> Vec<u32> {
        bytes[4..REGION_HEADER_LEN]
            .chunks_exact(4)
            .map(|chunk| u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
            .collect()
    }

    fn ramp(width: u32, height: u32, format: PixelFormat) -> Image {
        let channels = format.bytes_per_pixel();
        let data = (0..width as usize * height as usize * channels)
            .map(|i| (i % 256) as u8)
            .collect();
        Image::from_vec(width, height, format, data).unwrap()
    }

    #[test]
    fn a_level_0_region_holds_the_exact_source_bytes_in_their_own_channels() {
        let image = ramp(6, 4, PixelFormat::Gray8);
        let region = RegionRequest {
            x: 1,
            y: 2,
            width: 3,
            height: 2,
            level: 0,
        };
        let bytes = encode_region(&image, &region).unwrap();
        assert_eq!(&bytes[..4], b"OVRG");
        assert_eq!(region_header(&bytes), [1, 1, 2, 3, 2, 0, 3, 2, 1, 6, 4]);
        assert_eq!(&bytes[REGION_HEADER_LEN..], &[13, 14, 15, 19, 20, 21]);

        let rgb = ramp(2, 2, PixelFormat::Rgb8);
        let bytes = encode_region(
            &rgb,
            &RegionRequest {
                x: 1,
                y: 1,
                width: 9,
                height: 9,
                level: 0,
            },
        )
        .unwrap();
        // Clipped to the image; three channels, not four.
        assert_eq!(region_header(&bytes)[1..9], [1, 1, 1, 1, 0, 1, 1, 3]);
        assert_eq!(&bytes[REGION_HEADER_LEN..], &[9, 10, 11]);
    }

    #[test]
    fn deeper_levels_average_each_square_and_clip_at_the_edge() {
        // 5×3 gray: rows 0..5, 5..10, 10..15.
        let data: Vec<u8> = (0..15).collect();
        let image = Image::from_vec(5, 3, PixelFormat::Gray8, data).unwrap();
        let all = RegionRequest {
            x: 0,
            y: 0,
            width: 5,
            height: 3,
            level: 1,
        };
        let bytes = encode_region(&image, &all).unwrap();
        assert_eq!(region_header(&bytes)[5..8], [1, 3, 2]);
        // Means of {0,1,5,6}=3, {2,3,7,8}=5, {4,9}=6.5→7 (rounded), {10,11}=10.5→11,
        // {12,13}=12.5→13, {14}=14.
        assert_eq!(&bytes[REGION_HEADER_LEN..], &[3, 5, 7, 11, 13, 14]);
    }

    #[test]
    fn regions_outside_empty_too_deep_or_too_large_are_refused() {
        let image = ramp(4, 4, PixelFormat::Gray8);
        let request = |x, y, width, height, level| RegionRequest {
            x,
            y,
            width,
            height,
            level,
        };
        assert!(matches!(
            encode_region(&image, &request(4, 0, 1, 1, 0)),
            Err(RegionError::Outside { .. })
        ));
        assert_eq!(
            encode_region(&image, &request(0, 0, 0, 1, 0)),
            Err(RegionError::Empty)
        );
        assert_eq!(
            encode_region(&image, &request(0, 0, 1, 1, 13)),
            Err(RegionError::Level(13))
        );
        let large = Image::from_vec(4097, 4097, PixelFormat::Gray8, vec![0; 4097 * 4097]).unwrap();
        assert!(matches!(
            encode_region(&large, &request(0, 0, 4097, 4097, 0)),
            Err(RegionError::TooLarge(_))
        ));
        assert!(encode_region(&large, &request(0, 0, 4097, 4097, 1)).is_ok());
    }

    #[test]
    fn image_requests_are_previews_or_regions() {
        assert_eq!(
            parse_image_request("/3", Some("max=256")),
            Ok(ImageRequest::Preview {
                handle: ImageHandle(3),
                max_dimension: 256
            })
        );
        assert_eq!(
            parse_image_request("/3", Some("x=512&y=0&w=512&h=512&level=2")),
            Ok(ImageRequest::Region {
                handle: ImageHandle(3),
                region: RegionRequest {
                    x: 512,
                    y: 0,
                    width: 512,
                    height: 512,
                    level: 2
                }
            })
        );
        assert!(parse_image_request("/3", Some("x=1&w=2")).is_err());
        assert!(parse_image_request("/3", Some("x=-1&y=0&w=2&h=2")).is_err());
    }
}
