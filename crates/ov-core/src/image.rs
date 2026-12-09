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

use serde::Serialize;

/// Pixel layout of an [`Image`]. All formats are interleaved, 8 bits per channel.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PixelFormat {
    Gray8,
    Rgb8,
    Rgba8,
}

impl PixelFormat {
    pub const fn bytes_per_pixel(self) -> usize {
        match self {
            PixelFormat::Gray8 => 1,
            PixelFormat::Rgb8 => 3,
            PixelFormat::Rgba8 => 4,
        }
    }
}

impl fmt::Display for PixelFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            PixelFormat::Gray8 => "gray8",
            PixelFormat::Rgb8 => "rgb8",
            PixelFormat::Rgba8 => "rgba8",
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
    data: Vec<u8>,
    /// Hash of the pixels, computed on first use.
    content: OnceLock<u64>,
}

/// The frame of an image that was given none: the pixel frame of the
/// inspected image.
pub const DEFAULT_IMAGE_FRAME: &str = "image";

/// Where an image's pixels are in space.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageSpatial {
    /// The coordinate frame the pixel coordinates are expressed in.
    pub frame: Arc<str>,
    /// The position, in `frame`, of the top-left corner of pixel (0, 0):
    /// pixel (i, j) covers `[x + i, x + i + 1) × [y + j, y + j + 1)`. Zero
    /// for a full image, the crop offset for a crop.
    pub origin_x: f64,
    pub origin_y: f64,
}

impl Default for ImageSpatial {
    fn default() -> Self {
        Self {
            frame: DEFAULT_IMAGE_FRAME.into(),
            origin_x: 0.0,
            origin_y: 0.0,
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
    let row_bytes = buffer.width as usize * buffer.format.bytes_per_pixel();
    for row in buffer.data.chunks_exact(buffer.stride) {
        let row = &row[..row_bytes];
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
                data,
                content: OnceLock::new(),
            }),
            Arc::new(Meta::default()),
        ))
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
        self.0.width as usize * self.0.format.bytes_per_pixel()
    }

    /// The raw buffer including any row padding.
    pub fn data(&self) -> &[u8] {
        &self.0.data
    }

    /// Iterates over rows, each exactly [`Image::row_bytes`] long (padding removed).
    pub fn rows(&self) -> impl Iterator<Item = &[u8]> {
        let row_bytes = self.row_bytes();
        self.0
            .data
            .chunks_exact(self.0.stride)
            .map(move |row| &row[..row_bytes])
    }

    /// True if both images refer to the same underlying buffer.
    pub fn shares_buffer_with(&self, other: &Image) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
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
        assert_eq!(a.spatial().origin_x, 0.0);
        let b = a.with_spatial(ImageSpatial {
            frame: "camera".into(),
            origin_x: 10.0,
            origin_y: 20.0,
        });
        assert!(b.shares_buffer_with(&a));
        assert_eq!(b.frame(), "camera");
        assert_eq!(a.frame(), DEFAULT_IMAGE_FRAME, "the original is unchanged");
        assert_eq!(b.source(), a.source());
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
    fn clone_shares_the_buffer() {
        let a = Image::from_vec(1, 1, PixelFormat::Gray8, vec![7]).unwrap();
        let b = a.clone();
        assert!(a.shares_buffer_with(&b));
        assert_eq!(a.data().as_ptr(), b.data().as_ptr());
    }
}
