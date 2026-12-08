//! Image buffers.
//!
//! Ownership model (see `docs/adr/0005-image-ownership.md`): an [`Image`] is an
//! immutable, reference-counted pixel buffer. Cloning an `Image` clones a
//! pointer, never pixels. Nodes never mutate their inputs; a node that changes
//! pixels allocates a new buffer. A buffer is freed when the last `Image`
//! referring to it is dropped.

use std::fmt;
use std::sync::Arc;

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
}

/// An immutable, cheaply clonable image.
#[derive(Clone)]
pub struct Image(Arc<Buffer>);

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
        Ok(Self(Arc::new(Buffer {
            width,
            height,
            format,
            stride,
            data,
        })))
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
}

impl fmt::Debug for Image {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Image({}x{} {})",
            self.0.width, self.0.height, self.0.format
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
    fn clone_shares_the_buffer() {
        let a = Image::from_vec(1, 1, PixelFormat::Gray8, vec![7]).unwrap();
        let b = a.clone();
        assert!(a.shares_buffer_with(&b));
        assert_eq!(a.data().as_ptr(), b.data().as_ptr());
    }
}
