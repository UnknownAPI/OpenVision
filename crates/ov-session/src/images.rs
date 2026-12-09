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

use ov_core::{Image, PixelFormat};
use serde::{Deserialize, Serialize};

/// Refers to an image held by a session's [`ImageStore`].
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
    /// The acquisition the pixels came from (`Image::source`, below 2^53):
    /// a placement found in an image fits only images of the same source.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub source: u64,
}

/// The images of the most recent run.
#[derive(Default)]
pub struct ImageStore {
    next: u64,
    images: BTreeMap<ImageHandle, Image>,
}

impl ImageStore {
    /// Keeps `image` alive and returns a new handle for it.
    pub fn insert(&mut self, image: Image) -> ImageInfo {
        self.next += 1;
        let handle = ImageHandle(self.next);
        let info = ImageInfo {
            handle,
            width: image.width(),
            height: image.height(),
            format: image.format(),
            frame: image.frame().to_owned(),
            origin_x: image.spatial().origin_x,
            origin_y: image.spatial().origin_y,
            source: image.source(),
        };
        self.images.insert(handle, image);
        info
    }

    /// The image for a handle, or `None` if the handle is stale or unknown.
    pub fn get(&self, handle: ImageHandle) -> Option<&Image> {
        self.images.get(&handle)
    }

    /// Releases every image. All outstanding handles become stale.
    pub fn clear(&mut self) {
        self.images.clear();
    }

    pub fn len(&self) -> usize {
        self.images.len()
    }

    pub fn is_empty(&self) -> bool {
        self.images.is_empty()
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
    for row in image.rows().step_by(step as usize) {
        for pixel in row.chunks_exact(channels).step_by(step as usize) {
            match image.format() {
                PixelFormat::Gray8 => out.extend_from_slice(&[pixel[0], pixel[0], pixel[0], 255]),
                PixelFormat::Rgb8 => out.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]),
                PixelFormat::Rgba8 => out.extend_from_slice(pixel),
            }
        }
    }
    out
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
}
