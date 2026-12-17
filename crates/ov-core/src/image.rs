//! Image buffers.
//!
//! Ownership model (see `docs/adr/0005-image-ownership.md`): an [`Image`] is an
//! immutable, reference-counted pixel buffer. Cloning an `Image` clones a
//! pointer, never pixels. Nodes never mutate their inputs; a node that changes
//! pixels allocates a new buffer. A buffer is freed when the last `Image`
//! referring to it is dropped.
//!
//! Spatial metadata (see `docs/adr/0023-fixtures-and-image-metadata.md`)
//! travels with the pixels but separately from them: the coordinate frame
//! the pixel coordinates are in, the position of pixel (0, 0) in that frame,
//! and the **source**, an identity of the acquisition the pixels came from.
//! Changing metadata never copies pixels.

use std::fmt;
use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Serialize};

/// Pixel layout of an [`Image`]. Interleaved, 8 bits per channel, except:
///
/// - `Gray16`: one unsigned 16-bit value per pixel (little endian), e.g. a
///   high-dynamic-range sensor image or a depth map. Values are never
///   rescaled to 8 bits implicitly.
/// - `Gray32S`: one signed 32-bit integer per pixel (little endian): a label
///   map (0 background, 1… a component) or an integer result such as an
///   accumulator. Not an intensity image.
/// - `Gray32F`: one 32-bit float per pixel (little endian), a scalar field
///   such as a heat map, distance or gradient magnitude; NaN means "no value".
///
/// Channel order is fixed: `Rgb8` is red, green, blue and `Rgba8` adds alpha.
/// There is no BGR format; an adapter to a library that orders channels
/// differently converts explicitly, never by reinterpreting the bytes.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PixelFormat {
    Gray8,
    Rgb8,
    Rgba8,
    #[serde(rename = "gray16")]
    Gray16,
    #[serde(rename = "gray32s")]
    Gray32S,
    #[serde(rename = "gray32f")]
    Gray32F,
}

impl PixelFormat {
    pub const fn bytes_per_pixel(self) -> usize {
        match self {
            PixelFormat::Gray8 => 1,
            PixelFormat::Rgb8 => 3,
            PixelFormat::Rgba8 => 4,
            PixelFormat::Gray16 => 2,
            PixelFormat::Gray32S => 4,
            PixelFormat::Gray32F => 4,
        }
    }

    /// Channels per pixel.
    pub const fn channels(self) -> usize {
        match self {
            PixelFormat::Gray8
            | PixelFormat::Gray16
            | PixelFormat::Gray32S
            | PixelFormat::Gray32F => 1,
            PixelFormat::Rgb8 => 3,
            PixelFormat::Rgba8 => 4,
        }
    }

    /// Whether a pixel is one 8-bit intensity or 8-bit colour channels, the
    /// formats image files and displays use directly.
    pub const fn is_8bit(self) -> bool {
        matches!(
            self,
            PixelFormat::Gray8 | PixelFormat::Rgb8 | PixelFormat::Rgba8
        )
    }
}

impl fmt::Display for PixelFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            PixelFormat::Gray8 => "gray8",
            PixelFormat::Rgb8 => "rgb8",
            PixelFormat::Rgba8 => "rgba8",
            PixelFormat::Gray16 => "gray16",
            PixelFormat::Gray32S => "gray32s",
            PixelFormat::Gray32F => "gray32f",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImageError {
    #[error("image dimensions must be non-zero (got {width}x{height})")]
    EmptyDimensions { width: u32, height: u32 },
    #[error("stride {stride} is smaller than one row of pixels ({row_bytes} bytes)")]
    StrideTooSmall { stride: usize, row_bytes: usize },
    #[error("pixel buffer has {actual} bytes but the image layout requires {required}")]
    BufferSizeMismatch { actual: usize, required: usize },
    #[error("image dimensions {width}x{height} overflow the addressable size")]
    TooLarge { width: u32, height: u32 },
}

struct Buffer {
    width: u32,
    height: u32,
    format: PixelFormat,
    stride: usize,
    /// Where pixel (0, 0) starts in `data`: not zero for a view of a part.
    offset: usize,
    /// Shared with the images this one is a part of.
    data: Arc<Vec<u8>>,
    /// Hash of the pixels, computed on first use.
    content: OnceLock<u64>,
    /// The same pixels with packed rows, made when first asked for
    /// ([`Image::contiguous`]).
    packed: OnceLock<Arc<Buffer>>,
}

impl Buffer {
    fn row_bytes(&self) -> usize {
        self.width as usize * self.format.bytes_per_pixel()
    }

    /// The bytes from the first pixel to the last, with what is between rows.
    fn bytes(&self) -> &[u8] {
        // A buffer of its own keeps the padding of its last row.
        let length = if self.offset == 0 && self.data.len() == self.stride * self.height as usize {
            self.data.len()
        } else {
            self.stride * (self.height as usize - 1) + self.row_bytes()
        };
        &self.data[self.offset..self.offset + length]
    }

    fn rows(&self) -> impl Iterator<Item = &[u8]> {
        let row_bytes = self.row_bytes();
        self.bytes()
            .chunks(self.stride)
            .map(move |row| &row[..row_bytes])
    }
}

/// The frame of an image that was given none: the pixel frame of the
/// inspected image.
pub const DEFAULT_IMAGE_FRAME: &str = "image";

/// An affine map of the plane: `(x, y) ↦ (a·x + b·y + tx, c·x + d·y + ty)`.
///
/// Image metadata uses it for pixel coordinates: pixel `(i, j)` covers the
/// unit square with top-left corner `(i, j)`, so its centre is
/// `(i + ½, j + ½)` before mapping.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Affine2 {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub tx: f64,
    pub ty: f64,
}

/// Relative tolerance for classifying a map (translation, similarity).
const AFFINE_EPS: f64 = 1e-9;

impl Affine2 {
    pub const IDENTITY: Affine2 = Affine2 {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        tx: 0.0,
        ty: 0.0,
    };

    pub const fn translation(x: f64, y: f64) -> Affine2 {
        Affine2 {
            tx: x,
            ty: y,
            ..Affine2::IDENTITY
        }
    }

    /// Scaling about the origin, `sx` along x and `sy` along y.
    pub const fn scaling(sx: f64, sy: f64) -> Affine2 {
        Affine2 {
            a: sx,
            d: sy,
            ..Affine2::IDENTITY
        }
    }

    /// Rotation by `angle` radians (counter-clockwise for y up; clockwise
    /// on screen, where y points down), scaled by `scale`, then
    /// translated: the similarity `std.transform2d` describes.
    pub fn similarity(scale: f64, angle: f64, x: f64, y: f64) -> Affine2 {
        let (sin, cos) = angle.sin_cos();
        Affine2 {
            a: scale * cos,
            b: -scale * sin,
            c: scale * sin,
            d: scale * cos,
            tx: x,
            ty: y,
        }
    }

    pub fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        (
            self.a * x + self.b * y + self.tx,
            self.c * x + self.d * y + self.ty,
        )
    }

    /// The linear part applied to a direction (no translation).
    pub fn apply_vector(&self, x: f64, y: f64) -> (f64, f64) {
        (self.a * x + self.b * y, self.c * x + self.d * y)
    }

    /// `self` followed by `next`: `next(self(p))`.
    pub fn then(&self, next: &Affine2) -> Affine2 {
        Affine2 {
            a: next.a * self.a + next.b * self.c,
            b: next.a * self.b + next.b * self.d,
            c: next.c * self.a + next.d * self.c,
            d: next.c * self.b + next.d * self.d,
            tx: next.a * self.tx + next.b * self.ty + next.tx,
            ty: next.c * self.tx + next.d * self.ty + next.ty,
        }
    }

    pub fn determinant(&self) -> f64 {
        self.a * self.d - self.b * self.c
    }

    pub fn is_finite(&self) -> bool {
        [self.a, self.b, self.c, self.d, self.tx, self.ty]
            .iter()
            .all(|v| v.is_finite())
    }

    /// The inverse map, or `None` if the map is not finite or collapses
    /// the plane (a determinant that is zero relative to the coefficients).
    pub fn inverse(&self) -> Option<Affine2> {
        let det = self.determinant();
        let size = self
            .a
            .abs()
            .max(self.b.abs())
            .max(self.c.abs())
            .max(self.d.abs());
        if !self.is_finite() || size == 0.0 || det.abs() <= AFFINE_EPS * size * size {
            return None;
        }
        let (a, b, c, d) = (self.d / det, -self.b / det, -self.c / det, self.a / det);
        Some(Affine2 {
            a,
            b,
            c,
            d,
            tx: -(a * self.tx + b * self.ty),
            ty: -(c * self.tx + d * self.ty),
        })
    }

    fn near(x: f64, y: f64, scale: f64) -> bool {
        (x - y).abs() <= AFFINE_EPS * scale.max(1.0)
    }

    /// Only a translation: the linear part is the identity.
    pub fn is_translation(&self) -> bool {
        Self::near(self.a, 1.0, 1.0)
            && Self::near(self.d, 1.0, 1.0)
            && Self::near(self.b, 0.0, 1.0)
            && Self::near(self.c, 0.0, 1.0)
    }

    /// The pixel axes stay parallel to the frame axes (no rotation or
    /// shear; scale may differ per axis, positive or negative).
    pub fn is_axis_aligned(&self) -> bool {
        let s = self.mean_scale();
        Self::near(self.b, 0.0, s) && Self::near(self.c, 0.0, s)
    }

    /// Rotation, uniform scale and translation, without reflection: it
    /// keeps angles, circles and the ratios of lengths.
    pub fn is_similarity(&self) -> bool {
        let s = self.mean_scale();
        self.determinant() > 0.0 && Self::near(self.a, self.d, s) && Self::near(self.b, -self.c, s)
    }

    /// The two axes stay perpendicular (rotation and possibly different
    /// scales along the pixel axes): a pixel rectangle maps to a rectangle.
    pub fn keeps_right_angles(&self) -> bool {
        let dot = self.a * self.b + self.c * self.d;
        let s = self.mean_scale();
        dot.abs() <= AFFINE_EPS * (s * s).max(1.0)
    }

    /// The scale of areas, as a length: `√|det|`.
    pub fn mean_scale(&self) -> f64 {
        self.determinant().abs().sqrt()
    }

    /// The rotation of the x axis, in radians (y down: clockwise on screen).
    pub fn rotation(&self) -> f64 {
        self.c.atan2(self.a)
    }
}

impl Default for Affine2 {
    fn default() -> Self {
        Affine2::IDENTITY
    }
}

/// The physical size of the units of an image's frame: what a viewer needs
/// to show lengths and areas in physical units. Isotropic and without lens
/// distortion; formal calibration with uncertainty is Milestone 7.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, serde::Deserialize)]
pub struct ImageCalibration {
    /// Identifies the calibration (a name, a serial, a file). Not empty.
    pub id: String,
    /// Incremented when the calibration with this id is redone.
    pub version: u32,
    /// Metres per unit of the image's frame. Positive and finite.
    pub metres_per_unit: f64,
    /// The length unit the calibration was given in (`mm`, `um`, …): the
    /// unit results are shown in unless the viewer chooses another.
    pub unit: String,
}

impl ImageCalibration {
    /// Why the calibration cannot be used, if it cannot.
    pub fn problem(&self) -> Option<&'static str> {
        if self.id.trim().is_empty() {
            Some("the calibration has no identity")
        } else if !(self.metres_per_unit.is_finite() && self.metres_per_unit > 0.0) {
            Some("the size of a frame unit is not a positive finite length")
        } else {
            None
        }
    }
}

/// Where an image's pixels are in space.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageSpatial {
    /// The coordinate frame the pixel coordinates are expressed in.
    pub frame: Arc<str>,
    /// Pixel coordinates to coordinates in `frame`. Pixel `(i, j)` covers
    /// the unit square at `(i, j)`, mapped. A translation for a full image
    /// (zero) or a crop (the crop offset); a scale for a resized image; a
    /// rotation for a rotated one or one placed in a fixture's frame.
    pub to_frame: Affine2,
    /// Pixel coordinates to pixel coordinates of the acquisition (the
    /// [`Image::source`]): what pixel operations (crop, resize, rotate) did
    /// to the grid, whatever frame the image was later placed in. Two images
    /// of one source are spatially related through it.
    pub to_source: Affine2,
    /// The physical size of the units of `frame`, if known.
    pub calibration: Option<Arc<ImageCalibration>>,
}

impl ImageSpatial {
    /// An image in `frame` whose pixel (0, 0) starts at `(x, y)`.
    pub fn at(frame: impl Into<Arc<str>>, x: f64, y: f64) -> ImageSpatial {
        ImageSpatial {
            frame: frame.into(),
            to_frame: Affine2::translation(x, y),
            ..ImageSpatial::default()
        }
    }

    /// The position, in `frame`, of the top-left corner of pixel (0, 0).
    pub fn origin(&self) -> (f64, f64) {
        (self.to_frame.tx, self.to_frame.ty)
    }

    /// The position in `frame` of pixel coordinates `(x, y)` (pixel
    /// centres are at `i + ½`).
    pub fn pixel_to_frame(&self, x: f64, y: f64) -> (f64, f64) {
        self.to_frame.apply(x, y)
    }

    /// The same image after a pixel operation that maps new pixel
    /// coordinates to old ones by `new_to_old` (a crop: a translation; a
    /// resize: a scale): both maps are composed with it.
    pub fn resampled(&self, new_to_old: &Affine2) -> ImageSpatial {
        ImageSpatial {
            frame: self.frame.clone(),
            to_frame: new_to_old.then(&self.to_frame),
            to_source: new_to_old.then(&self.to_source),
            calibration: self.calibration.clone(),
        }
    }
}

impl Default for ImageSpatial {
    fn default() -> Self {
        Self {
            frame: DEFAULT_IMAGE_FRAME.into(),
            to_frame: Affine2::IDENTITY,
            to_source: Affine2::IDENTITY,
            calibration: None,
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Meta {
    spatial: ImageSpatial,
    /// The source inherited from the image this one was derived from;
    /// `None` when the image is its own acquisition.
    source: Option<u64>,
}

/// An immutable, cheaply clonable image.
#[derive(Clone)]
pub struct Image(Arc<Buffer>, Arc<Meta>);

/// Largest integer that survives a round trip through a JavaScript number.
const SOURCE_MASK: u64 = (1 << 53) - 1;

/// A deterministic 64-bit hash of the layout and the pixel rows (padding
/// excluded), reduced to 53 bits. Not cryptographic: it tells acquisitions
/// apart, it does not protect against forgery.
fn content_hash(buffer: &Buffer) -> u64 {
    const K: u64 = 0x9E37_79B9_7F4A_7C15;
    let mix = |h: u64, v: u64| (h ^ v).wrapping_mul(K).rotate_left(29);
    let mut h = mix(
        mix(0x517C_C1B7_2722_0A95, u64::from(buffer.width)),
        (u64::from(buffer.height) << 8) | buffer.format.bytes_per_pixel() as u64,
    );
    for row in buffer.rows() {
        let mut chunks = row.chunks_exact(8);
        for chunk in &mut chunks {
            let mut word = [0u8; 8];
            word.copy_from_slice(chunk);
            h = mix(h, u64::from_le_bytes(word));
        }
        let rest = chunks.remainder();
        let mut word = [0u8; 8];
        word[..rest.len()].copy_from_slice(rest);
        h = mix(h, u64::from_le_bytes(word) ^ ((rest.len() as u64) << 56));
    }
    h ^= h >> 33;
    h = h.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    h ^= h >> 33;
    h & SOURCE_MASK
}

impl Image {
    /// Creates an image from tightly packed rows (stride = width × bytes per pixel).
    /// Takes ownership of `data` without copying.
    pub fn from_vec(
        width: u32,
        height: u32,
        format: PixelFormat,
        data: Vec<u8>,
    ) -> Result<Self, ImageError> {
        let stride = (width as usize)
            .checked_mul(format.bytes_per_pixel())
            .ok_or(ImageError::TooLarge { width, height })?;
        Self::from_vec_with_stride(width, height, format, stride, data)
    }

    /// Creates an image whose rows are `stride` bytes apart. `data` must hold
    /// exactly `stride × height` bytes; bytes past the row's pixels are padding.
    pub fn from_vec_with_stride(
        width: u32,
        height: u32,
        format: PixelFormat,
        stride: usize,
        data: Vec<u8>,
    ) -> Result<Self, ImageError> {
        if width == 0 || height == 0 {
            return Err(ImageError::EmptyDimensions { width, height });
        }
        let too_large = ImageError::TooLarge { width, height };
        let row_bytes = (width as usize)
            .checked_mul(format.bytes_per_pixel())
            .ok_or(too_large.clone())?;
        if stride < row_bytes {
            return Err(ImageError::StrideTooSmall { stride, row_bytes });
        }
        let required = stride.checked_mul(height as usize).ok_or(too_large)?;
        if data.len() != required {
            return Err(ImageError::BufferSizeMismatch {
                actual: data.len(),
                required,
            });
        }
        Ok(Self(
            Arc::new(Buffer {
                width,
                height,
                format,
                stride,
                offset: 0,
                data: Arc::new(data),
                content: OnceLock::new(),
                packed: OnceLock::new(),
            }),
            Arc::new(Meta::default()),
        ))
    }

    /// The part of `width` × `height` pixels whose top-left pixel is `(x, y)`,
    /// as an image of its own that shares this one's buffer: no pixel is
    /// copied. It keeps the frame, so its pixels are where they were, and the
    /// source. `None` when the part is empty or not inside the image.
    ///
    /// The whole buffer stays in memory as long as the part does; for a small
    /// part of a large picture that outlives it use [`Image::part`].
    pub fn view(&self, x: u32, y: u32, width: u32, height: u32) -> Option<Image> {
        let inside = |start: u32, size: u32, of: u32| {
            size > 0 && start.checked_add(size).is_some_and(|end| end <= of)
        };
        if !inside(x, width, self.width()) || !inside(y, height, self.height()) {
            return None;
        }
        let spatial = self
            .spatial()
            .resampled(&Affine2::translation(f64::from(x), f64::from(y)));
        let pixel = self.0.format.bytes_per_pixel();
        let buffer = Buffer {
            width,
            height,
            format: self.0.format,
            stride: self.0.stride,
            offset: self.0.offset + y as usize * self.0.stride + x as usize * pixel,
            data: Arc::clone(&self.0.data),
            content: OnceLock::new(),
            packed: OnceLock::new(),
        };
        let source = Some(self.source());
        Some(Image(Arc::new(buffer), Arc::new(Meta { spatial, source })))
    }

    /// Like [`Image::view`], but a part smaller than an eighth of the buffer
    /// is copied, so that it does not keep the buffer alive.
    pub fn part(&self, x: u32, y: u32, width: u32, height: u32) -> Option<Image> {
        let view = self.view(x, y, width, height)?;
        let bytes = view.row_bytes() * height as usize;
        Some(if bytes < self.0.data.len() / 8 {
            view.contiguous()
        } else {
            view
        })
    }

    /// The same pixels with nothing between the rows: this image when it is
    /// so already, else a copy, made once however often it is asked for.
    pub fn contiguous(&self) -> Image {
        if self.is_contiguous() {
            return self.clone();
        }
        let packed = self.0.packed.get_or_init(|| {
            let mut data = Vec::with_capacity(self.row_bytes() * self.height() as usize);
            for row in self.rows() {
                data.extend_from_slice(row);
            }
            crate::memory::copied(crate::memory::CopyKind::Materialized, data.len());
            Arc::new(Buffer {
                width: self.0.width,
                height: self.0.height,
                format: self.0.format,
                stride: self.row_bytes(),
                offset: 0,
                data: Arc::new(data),
                content: self.0.content.clone(),
                packed: OnceLock::new(),
            })
        });
        Image(Arc::clone(packed), Arc::clone(&self.1))
    }

    /// Whether the rows follow each other without anything between them.
    pub fn is_contiguous(&self) -> bool {
        self.0.stride == self.row_bytes()
    }

    /// An address that identifies the buffer, and how many bytes it has:
    /// equal for images that share it ([`crate::memory::MemoryReport`]).
    pub fn backing(&self) -> (usize, u64) {
        (Arc::as_ptr(&self.0.data) as usize, self.0.data.len() as u64)
    }

    pub fn width(&self) -> u32 {
        self.0.width
    }

    pub fn height(&self) -> u32 {
        self.0.height
    }

    pub fn format(&self) -> PixelFormat {
        self.0.format
    }

    /// Distance in bytes between the starts of consecutive rows.
    pub fn stride(&self) -> usize {
        self.0.stride
    }

    pub fn pixel_count(&self) -> usize {
        self.0.width as usize * self.0.height as usize
    }

    /// Number of bytes of pixel data in one row (excluding padding).
    pub fn row_bytes(&self) -> usize {
        self.0.row_bytes()
    }

    /// The bytes from the first pixel to the last, including what lies
    /// between rows: padding, or for a view the neighbours' pixels. Exactly
    /// the pixels only when [`Image::is_contiguous`]; use [`Image::rows`]
    /// otherwise.
    pub fn data(&self) -> &[u8] {
        self.0.bytes()
    }

    /// Iterates over rows, each exactly [`Image::row_bytes`] long (padding removed).
    /// The bytes of row `y` (without padding). Panics if `y` is not a row.
    pub fn row(&self, y: usize) -> &[u8] {
        assert!(y < self.0.height as usize, "row {y} is outside the image");
        let start = self.0.offset + y * self.0.stride;
        &self.0.data[start..start + self.row_bytes()]
    }

    /// The value of pixel `(x, y)` of a `Gray32F` image, `None` for another
    /// format or outside the image.
    pub fn float_at(&self, x: u32, y: u32) -> Option<f32> {
        if self.format() != PixelFormat::Gray32F || x >= self.width() || y >= self.height() {
            return None;
        }
        let at = x as usize * 4;
        let row = self.row(y as usize);
        let mut word = [0u8; 4];
        word.copy_from_slice(&row[at..at + 4]);
        Some(f32::from_le_bytes(word))
    }

    /// The value of pixel `(x, y)` of a `Gray16` image, `None` for another
    /// format or outside the image.
    pub fn u16_at(&self, x: u32, y: u32) -> Option<u16> {
        if self.format() != PixelFormat::Gray16 || x >= self.width() || y >= self.height() {
            return None;
        }
        let at = x as usize * 2;
        let row = self.row(y as usize);
        Some(u16::from_le_bytes([row[at], row[at + 1]]))
    }

    /// The value of pixel `(x, y)` of a `Gray32S` image, `None` for another
    /// format or outside the image.
    pub fn i32_at(&self, x: u32, y: u32) -> Option<i32> {
        if self.format() != PixelFormat::Gray32S || x >= self.width() || y >= self.height() {
            return None;
        }
        let at = x as usize * 4;
        let row = self.row(y as usize);
        let mut word = [0u8; 4];
        word.copy_from_slice(&row[at..at + 4]);
        Some(i32::from_le_bytes(word))
    }

    /// The scalar value of pixel `(x, y)` of a single-channel image of any
    /// depth, as a float: exact for `Gray8`, `Gray16` and `Gray32F`, and for
    /// `Gray32S` up to 2^24. `None` for colour images or outside the image.
    pub fn scalar_at(&self, x: u32, y: u32) -> Option<f64> {
        match self.format() {
            PixelFormat::Gray8 => (x < self.width() && y < self.height())
                .then(|| f64::from(self.row(y as usize)[x as usize])),
            PixelFormat::Gray16 => self.u16_at(x, y).map(f64::from),
            PixelFormat::Gray32S => self.i32_at(x, y).map(f64::from),
            PixelFormat::Gray32F => self.float_at(x, y).map(f64::from),
            PixelFormat::Rgb8 | PixelFormat::Rgba8 => None,
        }
    }

    pub fn rows(&self) -> impl Iterator<Item = &[u8]> {
        self.0.rows()
    }

    /// True if both images refer to the same underlying buffer, also when
    /// one shows only a part of it.
    pub fn shares_buffer_with(&self, other: &Image) -> bool {
        Arc::ptr_eq(&self.0.data, &other.0.data)
    }

    /// Where the pixels are in space.
    pub fn spatial(&self) -> &ImageSpatial {
        &self.1.spatial
    }

    /// The coordinate frame of the pixel coordinates.
    pub fn frame(&self) -> &str {
        &self.1.spatial.frame
    }

    /// The identity of the acquisition the pixels came from: a 53-bit hash
    /// of the pixels of that acquisition. Images derived with
    /// [`Image::derived_from`] share the source of their parent; any other
    /// image is its own source. Computed once per buffer, on first use.
    pub fn source(&self) -> u64 {
        self.1
            .source
            .unwrap_or_else(|| *self.0.content.get_or_init(|| content_hash(&self.0)))
    }

    /// The same pixels (shared, not copied) with other spatial metadata.
    /// The source is kept.
    pub fn with_spatial(&self, spatial: ImageSpatial) -> Image {
        Image(
            Arc::clone(&self.0),
            Arc::new(Meta {
                spatial,
                source: self.1.source,
            }),
        )
    }

    /// The same pixels with the acquisition identity `source` (as returned
    /// by [`Image::source`] of another image, reduced to 53 bits): for a
    /// value that carried an image's placement, such as a tensor, back to
    /// an image of the same acquisition.
    pub fn with_source(&self, source: u64) -> Image {
        Image(
            Arc::clone(&self.0),
            Arc::new(Meta {
                spatial: self.1.spatial.clone(),
                source: Some(source & SOURCE_MASK),
            }),
        )
    }

    /// The same pixels in another frame, with the same origin.
    pub fn with_frame(&self, frame: impl Into<Arc<str>>) -> Image {
        self.with_spatial(ImageSpatial {
            frame: frame.into(),
            ..self.spatial().clone()
        })
    }

    /// Marks `self` as computed from `parent` pixel for pixel (same size and
    /// placement): it takes the parent's frame, origin and source. For an
    /// operation that moves pixels (a crop), adjust the origin afterwards
    /// with [`Image::with_spatial`].
    pub fn derived_from(self, parent: &Image) -> Image {
        let source = parent.source();
        Image(
            self.0,
            Arc::new(Meta {
                spatial: parent.spatial().clone(),
                source: Some(source),
            }),
        )
    }
}

impl fmt::Debug for Image {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Image({}x{} {} in `{}`)",
            self.0.width,
            self.0.height,
            self.0.format,
            self.frame()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_buffer_size() {
        assert!(Image::from_vec(2, 2, PixelFormat::Rgb8, vec![0; 12]).is_ok());
        assert_eq!(
            Image::from_vec(2, 2, PixelFormat::Rgb8, vec![0; 11]).unwrap_err(),
            ImageError::BufferSizeMismatch {
                actual: 11,
                required: 12
            }
        );
        assert!(Image::from_vec(0, 2, PixelFormat::Gray8, vec![]).is_err());
        assert!(Image::from_vec_with_stride(4, 1, PixelFormat::Gray8, 3, vec![0; 3]).is_err());
    }

    #[test]
    fn rows_skip_padding() {
        let image =
            Image::from_vec_with_stride(2, 2, PixelFormat::Gray8, 4, vec![1, 2, 9, 9, 3, 4, 9, 9])
                .unwrap();
        let rows: Vec<&[u8]> = image.rows().collect();
        assert_eq!(rows, vec![&[1u8, 2][..], &[3, 4][..]]);
    }

    #[test]
    fn spatial_metadata_changes_without_copying_pixels() {
        let a = Image::from_vec(2, 1, PixelFormat::Gray8, vec![7, 8]).unwrap();
        assert_eq!(a.frame(), DEFAULT_IMAGE_FRAME);
        assert_eq!(a.spatial().origin(), (0.0, 0.0));
        let b = a.with_spatial(ImageSpatial::at("camera", 10.0, 20.0));
        assert_eq!(b.spatial().origin(), (10.0, 20.0));
        assert!(b.shares_buffer_with(&a));
        assert_eq!(b.frame(), "camera");
        assert_eq!(a.frame(), DEFAULT_IMAGE_FRAME, "the original is unchanged");
        assert_eq!(b.source(), a.source());
    }

    #[test]
    fn affine_maps_compose_invert_and_classify() {
        let crop = Affine2::translation(5.0, 7.0);
        let half = Affine2::scaling(2.0, 2.0);
        let turn = Affine2::similarity(1.0, std::f64::consts::FRAC_PI_2, 0.0, 0.0);
        // `then` applies the first map first.
        let both = half.then(&crop);
        assert_eq!(both.apply(1.0, 1.0), (7.0, 9.0));
        let back = both.inverse().unwrap();
        let (x, y) = back.apply(7.0, 9.0);
        assert!((x - 1.0).abs() < 1e-12 && (y - 1.0).abs() < 1e-12);
        assert!(crop.is_translation() && !half.is_translation());
        assert!(half.is_similarity() && turn.is_similarity());
        assert!(!Affine2::scaling(2.0, 1.0).is_similarity());
        assert!(Affine2::scaling(2.0, 1.0).keeps_right_angles());
        assert!(
            !Affine2 {
                b: 0.5,
                ..Affine2::IDENTITY
            }
            .keeps_right_angles()
        );
        assert!(Affine2::scaling(-1.0, 1.0).is_axis_aligned());
        assert!(!Affine2::scaling(-1.0, 1.0).is_similarity(), "a reflection");
        assert!(Affine2::scaling(0.0, 1.0).inverse().is_none());
        assert!(
            Affine2 {
                a: f64::NAN,
                ..Affine2::IDENTITY
            }
            .inverse()
            .is_none()
        );
        assert!((turn.rotation() - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        assert!((Affine2::scaling(4.0, 1.0).mean_scale() - 2.0).abs() < 1e-12);
    }

    #[test]
    fn a_resampled_image_maps_its_pixels_to_the_frame_and_the_acquisition() {
        let spatial = ImageSpatial::at("camera", 10.0, 20.0);
        // A crop at (4, 6), then resized to half.
        let crop = spatial.resampled(&Affine2::translation(4.0, 6.0));
        let half = crop.resampled(&Affine2::scaling(2.0, 2.0));
        assert_eq!(half.pixel_to_frame(1.0, 1.0), (16.0, 28.0));
        assert_eq!(half.to_source.apply(1.0, 1.0), (6.0, 8.0));
        assert_eq!(half.frame.as_ref(), "camera");
        let calibration = ImageCalibration {
            id: "c".into(),
            version: 1,
            metres_per_unit: 1e-3,
            unit: "mm".into(),
        };
        assert!(calibration.problem().is_none());
        assert!(
            ImageCalibration {
                id: " ".into(),
                ..calibration.clone()
            }
            .problem()
            .is_some()
        );
        assert!(
            ImageCalibration {
                metres_per_unit: 0.0,
                ..calibration
            }
            .problem()
            .is_some()
        );
    }

    #[test]
    fn a_float_field_keeps_its_values() {
        let data: Vec<u8> = [1.5f32, f32::NAN]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let field = Image::from_vec(2, 1, PixelFormat::Gray32F, data).unwrap();
        assert_eq!(field.float_at(0, 0), Some(1.5));
        assert!(field.float_at(1, 0).unwrap().is_nan());
        assert_eq!(field.float_at(2, 0), None);
        assert_eq!(field.format().to_string(), "gray32f");
    }

    #[test]
    fn the_source_identifies_the_acquisition_and_survives_derivation() {
        let a = Image::from_vec(3, 2, PixelFormat::Gray8, vec![1, 2, 3, 4, 5, 6]).unwrap();
        let same = Image::from_vec(3, 2, PixelFormat::Gray8, vec![1, 2, 3, 4, 5, 6]).unwrap();
        let other = Image::from_vec(3, 2, PixelFormat::Gray8, vec![1, 2, 3, 4, 5, 7]).unwrap();
        let transposed = Image::from_vec(2, 3, PixelFormat::Gray8, vec![1, 2, 3, 4, 5, 6]).unwrap();
        assert_eq!(a.source(), same.source(), "deterministic");
        assert_ne!(a.source(), other.source());
        assert_ne!(a.source(), transposed.source());
        assert!(a.source() <= SOURCE_MASK);
        // Padding does not count.
        let padded =
            Image::from_vec_with_stride(3, 2, PixelFormat::Gray8, 4, vec![1, 2, 3, 0, 4, 5, 6, 9])
                .unwrap();
        assert_eq!(padded.source(), a.source());
        // A derived image keeps the parent's frame and source.
        let parent = a.with_frame("camera");
        let derived = Image::from_vec(3, 2, PixelFormat::Gray8, vec![0; 6])
            .unwrap()
            .derived_from(&parent);
        assert_eq!(derived.source(), a.source());
        assert_eq!(derived.frame(), "camera");
        // One that is not derived is its own source.
        let fresh = Image::from_vec(3, 2, PixelFormat::Gray8, vec![0; 6]).unwrap();
        assert_ne!(fresh.source(), a.source());
    }

    #[test]
    fn a_view_shows_a_part_without_copying_it() {
        let data: Vec<u8> = (0..60).collect();
        let whole = Image::from_vec_with_stride(9, 6, PixelFormat::Gray8, 10, data)
            .unwrap()
            .with_spatial(ImageSpatial::at("camera", 100.0, 200.0));
        let view = whole.view(2, 1, 3, 4).unwrap();
        assert!(view.shares_buffer_with(&whole));
        assert_eq!((view.width(), view.height(), view.stride()), (3, 4, 10));
        let rows: Vec<&[u8]> = view.rows().collect();
        assert_eq!(rows[0], &[12, 13, 14]);
        assert_eq!(rows[3], &[42, 43, 44]);
        assert_eq!(view.row(3), rows[3]);
        assert_eq!(view.scalar_at(1, 2), Some(33.0));
        assert_eq!(view.data().len(), 33);
        assert_eq!(view.spatial().origin(), (102.0, 201.0));
        assert_eq!(view.source(), whole.source());
        // A view of a view is a view of the same buffer, to its last pixel.
        let inner = view.view(1, 3, 2, 1).unwrap();
        assert_eq!(inner.rows().collect::<Vec<_>>(), vec![&[43u8, 44][..]]);
        assert!(inner.shares_buffer_with(&whole));
        // Nothing outside the image, nothing empty.
        for (x, y, w, h) in [
            (7, 0, 3, 1),
            (0, 5, 1, 2),
            (0, 0, 0, 1),
            (u32::MAX, 0, 2, 1),
        ] {
            assert!(whole.view(x, y, w, h).is_none());
        }
        // Packed once, with the same pixels, place and content.
        let before = crate::memory::copies_of_thread();
        let packed = view.contiguous();
        assert!(packed.is_contiguous() && !packed.shares_buffer_with(&whole));
        assert!(packed.rows().eq(view.rows()));
        assert_eq!(packed.spatial(), view.spatial());
        assert!(packed.shares_buffer_with(&view.contiguous()));
        assert_eq!(crate::memory::copies_of_thread().since(&before).total(), 12);
        assert!(packed.contiguous().shares_buffer_with(&packed));
        let key = |i: &Image| crate::identity::content_key(&crate::Value::Image(i.clone()));
        assert_eq!(key(&packed), key(&view));
        // A small part does not keep a large buffer alive, a large one does.
        assert!(!whole.part(0, 0, 2, 2).unwrap().shares_buffer_with(&whole));
        assert!(whole.part(0, 0, 8, 2).unwrap().shares_buffer_with(&whole));
    }

    #[test]
    fn clone_shares_the_buffer() {
        let a = Image::from_vec(1, 1, PixelFormat::Gray8, vec![7]).unwrap();
        let b = a.clone();
        assert!(a.shares_buffer_with(&b));
        assert_eq!(a.data().as_ptr(), b.data().as_ptr());
    }
}
