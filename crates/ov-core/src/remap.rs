//! Resampling an image through any [`PlaneMapping`](crate::PlaneMapping)
//! (SDK 0.12, docs/mappings.md): undistortion, rectification of a plane,
//! polar unwrapping.
//!
//! The direction is always the same: for every pixel of the *result* the
//! position in the *source* is computed once and kept in a [`RemapTable`];
//! applying a table to an image is then a lookup. A table states the grid
//! it fills, the size and placement of the images it applies to, and which
//! result pixels have a source at all: a pixel without one is marked in the
//! mask and never valid because its fill value looks like data.

use std::sync::{Arc, Mutex, PoisonError};

use crate::imaging::Interpolation;
use crate::mapping::{MappingInfo, MappingValue};
use crate::{
    Affine2, CancellationToken, Image, ImageCalibration, ImageSpatial, NodeError, PixelFormat,
    checksum::sha256_text,
};

/// The pixels of a result: which part of the mapping's `to` frame they
/// show and how finely. Sampling finer than the source adds no detail.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RemapGrid {
    /// The position in `to` of the top-left corner of pixel (0, 0).
    pub origin: [f64; 2],
    /// Units of `to` per result pixel along x and y. Positive.
    pub step: [f64; 2],
    pub width: u32,
    pub height: u32,
}

impl RemapGrid {
    /// The most result pixels: 256 megapixels.
    const MAX_PIXELS: u64 = 1 << 28;

    /// Why the grid cannot be filled, if it cannot.
    pub fn problem(&self) -> Option<String> {
        if self.width == 0
            || self.height == 0
            || u64::from(self.width) * u64::from(self.height) > Self::MAX_PIXELS
        {
            Some(format!(
                "the result would have {} × {} pixels",
                self.width, self.height
            ))
        } else if !self.origin.iter().all(|v| v.is_finite())
            || !self.step.iter().all(|v| v.is_finite() && *v > 0.0)
        {
            Some("the origin must be finite and the step per pixel positive".into())
        } else {
            None
        }
    }

    /// Result pixel coordinates to the frame.
    pub fn to_frame(&self) -> Affine2 {
        Affine2 {
            a: self.step[0],
            b: 0.0,
            c: 0.0,
            d: self.step[1],
            tx: self.origin[0],
            ty: self.origin[1],
        }
    }
}

/// Where every pixel of a result comes from.
#[derive(Debug)]
pub struct RemapTable {
    grid: RemapGrid,
    info: MappingInfo,
    source_size: [u32; 2],
    source_to_frame: Affine2,
    /// Source pixel coordinates per result pixel; NaN without a source.
    map: Vec<[f32; 2]>,
    key: Option<String>,
}

/// Rows are shared among threads in contiguous bands, as many as the process
/// has free: the result does not depend on their number.
fn bands(rows: usize, work: usize) -> crate::threads::Lease {
    // A thread costs more than a small image.
    let wanted = (work / 65_536).clamp(1, 16).min(rows).max(1);
    crate::threads::lease(wanted - 1)
}

impl RemapTable {
    /// Computes the table for images like `source`. `mapping` goes from the
    /// source's frame to the frame of the result. `frame-mismatch` for an
    /// image of another frame, `image-size-mismatch` for one the mapping
    /// was not made for.
    pub fn new(
        mapping: &MappingValue,
        grid: RemapGrid,
        source: &Image,
        cancel: &CancellationToken,
    ) -> Result<Self, NodeError> {
        if let Some(problem) = grid.problem() {
            return Err(NodeError::invalid_input(problem).with_code("invalid-size"));
        }
        let info = mapping.info();
        if source.frame() != info.from {
            return Err(NodeError::invalid_input(format!(
                "the mapping starts in frame `{}` but the image is in `{}`",
                info.from,
                source.frame()
            ))
            .with_code("frame-mismatch"));
        }
        let source_to_frame = source.spatial().to_frame;
        let from_frame = source_to_frame.inverse().ok_or_else(|| {
            NodeError::invalid_input("the image's placement is degenerate")
                .with_code("degenerate-transform")
        })?;
        let (width, height) = (grid.width as usize, grid.height as usize);
        let (w, h) = (f64::from(source.width()), f64::from(source.height()));
        let mut map = vec![[f32::NAN; 2]; width * height];
        let lease = bands(height, width * height);
        let threads = lease.threads();
        let band = height.div_ceil(threads);
        let to_frame = grid.to_frame();
        std::thread::scope(|scope| {
            for (t, rows) in map.chunks_mut(band * width).enumerate() {
                scope.spawn(move || {
                    for (j, row) in rows.chunks_exact_mut(width).enumerate() {
                        if cancel.is_cancelled() {
                            return;
                        }
                        let y = (t * band + j) as f64 + 0.5;
                        for (i, slot) in row.iter_mut().enumerate() {
                            let (px, py) = to_frame.apply(i as f64 + 0.5, y);
                            let Ok(q) = mapping.0.unmap([px, py]) else {
                                continue;
                            };
                            if !info.contains(q) {
                                continue;
                            }
                            let (sx, sy) = from_frame.apply(q[0], q[1]);
                            if sx >= 0.0 && sy >= 0.0 && sx < w && sy < h {
                                *slot = [sx as f32, sy as f32];
                            }
                        }
                    }
                });
            }
        });
        if cancel.is_cancelled() {
            return Err(NodeError::cancelled());
        }
        Ok(Self {
            grid,
            info: info.clone(),
            source_size: [source.width(), source.height()],
            source_to_frame,
            map,
            key: None,
        })
    }

    pub fn grid(&self) -> &RemapGrid {
        &self.grid
    }
    /// The mapping the table was made from.
    pub fn info(&self) -> &MappingInfo {
        &self.info
    }
    pub fn source_size(&self) -> [u32; 2] {
        self.source_size
    }
    /// The bytes the table holds.
    pub fn bytes(&self) -> usize {
        self.map.len() * size_of::<[f32; 2]>()
    }
    /// The share of result pixels that have a source.
    pub fn coverage(&self) -> f64 {
        let n = self.map.iter().filter(|p| p[0].is_finite()).count();
        n as f64 / self.map.len() as f64
    }
    /// The source pixel position of result pixel (i, j).
    pub fn source_of(&self, i: u32, j: u32) -> Option<[f32; 2]> {
        if i >= self.grid.width || j >= self.grid.height {
            return None;
        }
        self.map
            .get(j as usize * self.grid.width as usize + i as usize)
            .filter(|p| p[0].is_finite())
            .copied()
    }

    /// Fills the grid from `image`, with `fill` where there is no source
    /// (NaN in a float field), and the mask of the pixels that have one
    /// (gray8, 255 or 0). `remap-mismatch` unless the image has the size and
    /// placement the table was made for. A label map (gray32s) is resampled
    /// with nearest only.
    ///
    /// The result is an image of the frame the mapping leads to, carrying
    /// its sampling as calibration when that frame is physical. It is an
    /// acquisition of its own: no affine map relates its pixels to the
    /// source's.
    pub fn apply(
        &self,
        image: &Image,
        interpolation: Interpolation,
        fill: f64,
        cancel: &CancellationToken,
    ) -> Result<(Image, Image), NodeError> {
        if [image.width(), image.height()] != self.source_size
            || image.spatial().to_frame != self.source_to_frame
            || image.frame() != self.info.from
        {
            return Err(NodeError::invalid_input(format!(
                "the remap table is for {} × {} images of frame `{}`; this one is {} × {} in \
                 `{}`, or placed differently",
                self.source_size[0],
                self.source_size[1],
                self.info.from,
                image.width(),
                image.height(),
                image.frame()
            ))
            .with_code("remap-mismatch"));
        }
        let format = image.format();
        match interpolation {
            Interpolation::Area => {
                return Err(NodeError::invalid_input(
                    "area interpolation is for resizing; use bilinear or nearest",
                )
                .with_code("unsupported-interpolation"));
            }
            Interpolation::Bilinear if format == PixelFormat::Gray32S => {
                return Err(NodeError::invalid_input(
                    "a gray32s image (a label map or integer result) is resampled with nearest \
                     interpolation only: interpolating labels would invent ones that do not \
                     exist",
                )
                .with_code("unsupported-interpolation"));
            }
            _ => {}
        }
        let nearest = interpolation == Interpolation::Nearest;
        let (width, height) = (self.grid.width as usize, self.grid.height as usize);
        let bpp = format.bytes_per_pixel();
        let mut data = vec![0u8; width * height * bpp];
        let mut mask = vec![0u8; width * height];
        let empty = crate::imaging::fill_pixel(
            format,
            if format == PixelFormat::Gray32F {
                f64::NAN
            } else {
                fill
            },
        );
        let lease = bands(height, width * height);
        let threads = lease.threads();
        let band = height.div_ceil(threads);
        std::thread::scope(|scope| {
            for ((out, valid), map) in data
                .chunks_mut(band * width * bpp)
                .zip(mask.chunks_mut(band * width))
                .zip(self.map.chunks(band * width))
            {
                let empty = &empty;
                scope.spawn(move || {
                    for (j, ((px, v), q)) in out
                        .chunks_exact_mut(bpp)
                        .zip(valid.iter_mut())
                        .zip(map)
                        .enumerate()
                    {
                        if j % (64 * width) == 0 && cancel.is_cancelled() {
                            return;
                        }
                        if q[0].is_nan() {
                            px.copy_from_slice(empty);
                            continue;
                        }
                        *v = 255;
                        if nearest {
                            let at = q[0] as usize * bpp;
                            px.copy_from_slice(&image.row(q[1] as usize)[at..at + bpp]);
                        } else {
                            bilinear(image, format, *q, px);
                        }
                    }
                });
            }
        });
        if cancel.is_cancelled() {
            return Err(NodeError::cancelled());
        }
        let spatial = ImageSpatial {
            frame: self.info.to.as_str().into(),
            to_frame: self.grid.to_frame(),
            to_source: Affine2::IDENTITY,
            calibration: self.info.metres_per_unit.map(|metres_per_unit| {
                let reference = self.info.reference.clone().unwrap_or_default();
                Arc::new(ImageCalibration {
                    id: if reference.id.is_empty() {
                        self.info.model.clone()
                    } else {
                        reference.id
                    },
                    version: reference.version.max(1),
                    metres_per_unit,
                    unit: self.info.unit.clone(),
                })
            }),
        };
        let make = |format, data| {
            Image::from_vec(self.grid.width, self.grid.height, format, data)
                .map_err(|e| NodeError::internal(e.to_string()))
        };
        let result = make(format, data)?.with_spatial(spatial.clone());
        let mask = make(PixelFormat::Gray8, mask)?
            .with_source(result.source())
            .with_spatial(spatial);
        Ok((result, mask))
    }
}

/// The bilinear value at source position `q`, inside the image; neighbours
/// beyond the border are the border's.
fn bilinear(image: &Image, format: PixelFormat, q: [f32; 2], out: &mut [u8]) {
    let (fx, fy) = (q[0] - 0.5, q[1] - 0.5);
    let (x0, y0) = (fx.floor(), fy.floor());
    let (tx, ty) = (fx - x0, fy - y0);
    let clamp = |v: f32, n: u32| (v.max(0.0) as usize).min(n as usize - 1);
    let (xa, xb) = (clamp(x0, image.width()), clamp(x0 + 1.0, image.width()));
    let (top, bottom) = (
        image.row(clamp(y0, image.height())),
        image.row(clamp(y0 + 1.0, image.height())),
    );
    let mix = |a: f32, b: f32, c: f32, d: f32| {
        let t = a + (b - a) * tx;
        let u = c + (d - c) * tx;
        t + (u - t) * ty
    };
    match format {
        PixelFormat::Gray8 | PixelFormat::Rgb8 | PixelFormat::Rgba8 => {
            let n = out.len();
            for (k, slot) in out.iter_mut().enumerate() {
                let v = mix(
                    f32::from(top[xa * n + k]),
                    f32::from(top[xb * n + k]),
                    f32::from(bottom[xa * n + k]),
                    f32::from(bottom[xb * n + k]),
                );
                *slot = (v + 0.5) as u8;
            }
        }
        PixelFormat::Gray16 => {
            let at =
                |row: &[u8], x: usize| f32::from(u16::from_le_bytes([row[2 * x], row[2 * x + 1]]));
            let v = mix(at(top, xa), at(top, xb), at(bottom, xa), at(bottom, xb));
            out.copy_from_slice(&((v + 0.5) as u16).to_le_bytes());
        }
        PixelFormat::Gray32F => {
            let at = |row: &[u8], x: usize| {
                f32::from_le_bytes([row[4 * x], row[4 * x + 1], row[4 * x + 2], row[4 * x + 3]])
            };
            let v = mix(at(top, xa), at(top, xb), at(bottom, xa), at(bottom, xb));
            out.copy_from_slice(&v.to_le_bytes());
        }
        // Refused before.
        PixelFormat::Gray32S => {}
    }
}

// ------------------------------------------------------------------ cache

/// A bounded store of remap tables, least recently used first out.
pub struct RemapCache {
    limit: usize,
    entries: Mutex<Vec<Arc<RemapTable>>>,
}

impl RemapCache {
    /// A cache holding at most `limit` bytes of tables.
    pub const fn new(limit: usize) -> Self {
        Self {
            limit,
            entries: Mutex::new(Vec::new()),
        }
    }

    /// The cache every node of this process shares: 256 MiB, two tables of
    /// 12 megapixels and some.
    pub fn shared() -> &'static RemapCache {
        static SHARED: RemapCache = RemapCache::new(256 << 20);
        &SHARED
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Arc<RemapTable>>> {
        // A table is complete before it enters: a panic elsewhere leaves
        // nothing half done.
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The bytes held now.
    pub fn bytes(&self) -> usize {
        self.lock().iter().map(|t| t.bytes()).sum()
    }

    pub fn clear(&self) {
        self.lock().clear();
    }

    /// The table for `source`, reused when one was made for the same
    /// mapping (every parameter bit for bit, with its domain and the
    /// calibration's identity), grid, image size and placement. Also says
    /// whether it was reused. A mapping without a fingerprint is not cached.
    pub fn table(
        &self,
        mapping: &MappingValue,
        grid: RemapGrid,
        source: &Image,
        cancel: &CancellationToken,
    ) -> Result<(Arc<RemapTable>, bool), NodeError> {
        let t = &source.spatial().to_frame;
        let key = mapping.0.fingerprint().map(|f| {
            let reference = mapping.info().reference.clone().unwrap_or_default();
            let text = format!(
                "{f}|{}@{}:{}|{:?}|{:?}|{}|{}x{}|{}",
                reference.id,
                reference.version,
                reference.checksum,
                mapping.info().metres_per_unit.map(f64::to_bits),
                (
                    grid.origin.map(f64::to_bits),
                    grid.step.map(f64::to_bits),
                    grid.width,
                    grid.height
                ),
                mapping.info().to,
                source.width(),
                source.height(),
                crate::mapping::bits([t.a, t.b, t.c, t.d, t.tx, t.ty]),
            );
            sha256_text(text.as_bytes())
        });
        if let Some(key) = &key {
            let mut entries = self.lock();
            if let Some(i) = entries.iter().position(|e| e.key.as_ref() == Some(key)) {
                let table = entries.remove(i);
                entries.push(Arc::clone(&table));
                return Ok((table, true));
            }
        }
        let mut table = RemapTable::new(mapping, grid, source, cancel)?;
        table.key = key;
        let table = Arc::new(table);
        if table.key.is_some() && table.bytes() <= self.limit {
            let mut entries = self.lock();
            // Another thread may have made the same one meanwhile.
            entries.retain(|e| e.key != table.key);
            entries.push(Arc::clone(&table));
            let mut held: usize = entries.iter().map(|t| t.bytes()).sum();
            while held > self.limit {
                held -= entries.remove(0).bytes();
            }
        }
        Ok((table, false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mapping::{MappingClass, MatrixMapping};

    fn ramp(w: u32, h: u32) -> Image {
        let data = (0..w * h).map(|i| (i % w * 2 + i / w * 3) as u8).collect();
        Image::from_vec(w, h, PixelFormat::Gray8, data).unwrap()
    }
    fn scaled(by: f64) -> MappingValue {
        let mut info = MappingInfo::new("image", "plane", MappingClass::Similarity);
        info.metres_per_unit = Some(1e-3);
        info.unit = "mm".into();
        MappingValue::new(MatrixMapping::new(info, [by, 0., 0., 0., by, 0., 0., 0., 1.]).unwrap())
    }
    fn grid(width: u32, height: u32) -> RemapGrid {
        RemapGrid {
            origin: [0.0, 0.0],
            step: [0.1, 0.1],
            width,
            height,
        }
    }
    const NEVER: fn() -> CancellationToken = CancellationToken::new;

    #[test]
    fn an_identity_grid_copies_and_marks_what_lies_outside() {
        let image = ramp(20, 10);
        let table = RemapTable::new(&scaled(0.1), grid(25, 10), &image, &NEVER()).unwrap();
        assert!((table.coverage() - 0.8).abs() < 1e-9);
        for how in [Interpolation::Nearest, Interpolation::Bilinear] {
            let (out, mask) = table.apply(&image, how, 7.0, &NEVER()).unwrap();
            for j in 0..10 {
                assert_eq!(&out.row(j)[..20], image.row(j));
                assert_eq!(&out.row(j)[20..], [7; 5]);
                assert_eq!(&mask.row(j)[19..21], [255, 0]);
            }
            assert_eq!(out.frame(), "plane");
            let calibration = out.spatial().calibration.as_ref().unwrap();
            assert_eq!((calibration.unit.as_str(), calibration.version), ("mm", 1));
            assert_eq!(out.spatial().pixel_to_frame(10.0, 0.0).0, 1.0);
        }
    }

    #[test]
    fn bilinear_halfway_is_the_mean_and_labels_are_never_mixed() {
        let image = ramp(20, 10);
        let mut g = grid(18, 8);
        g.origin = [0.05, 0.0];
        let table = RemapTable::new(&scaled(0.1), g, &image, &NEVER()).unwrap();
        let (out, _) = table
            .apply(&image, Interpolation::Bilinear, 0.0, &NEVER())
            .unwrap();
        assert_eq!(out.row(2)[3], image.row(2)[3] + 1);
        let labels: Vec<u8> = (0..200i32)
            .flat_map(|i| (if i % 20 < 10 { 1i32 } else { 100_000 }).to_le_bytes())
            .collect();
        let labels = Image::from_vec(20, 10, PixelFormat::Gray32S, labels).unwrap();
        let e = table
            .apply(&labels, Interpolation::Bilinear, 0.0, &NEVER())
            .unwrap_err();
        assert_eq!(e.code.as_deref(), Some("unsupported-interpolation"));
        let (out, _) = table
            .apply(&labels, Interpolation::Nearest, 0.0, &NEVER())
            .unwrap();
        assert!((0..18).all(|x| matches!(out.i32_at(x, 3), Some(1 | 100_000))));
    }

    #[test]
    fn a_table_refuses_an_image_it_was_not_made_for() {
        let image = ramp(20, 10);
        let table = RemapTable::new(&scaled(0.1), grid(20, 10), &image, &NEVER()).unwrap();
        let moved = image.with_spatial(ImageSpatial::at("image", 1.0, 0.0));
        for other in [ramp(21, 10), moved, image.with_frame("other")] {
            let e = table
                .apply(&other, Interpolation::Nearest, 0.0, &NEVER())
                .unwrap_err();
            assert_eq!(e.code.as_deref(), Some("remap-mismatch"));
        }
    }

    #[test]
    fn the_cache_is_bounded_and_keyed_by_everything_that_matters() {
        let image = ramp(20, 10);
        // Room for two tables of 20 × 10 × 8 bytes.
        let cache = RemapCache::new(3_300);
        let get =
            |m: &MappingValue, g: RemapGrid, i: &Image| cache.table(m, g, i, &NEVER()).unwrap().1;
        assert!(!get(&scaled(0.1), grid(20, 10), &image));
        assert!(get(&scaled(0.1), grid(20, 10), &image), "the same again");
        // One bit of a parameter makes another table.
        let next = f64::from_bits(0.1f64.to_bits() + 1);
        assert!(!get(&scaled(next), grid(20, 10), &image));
        // A crop of the same size is placed elsewhere.
        let crop = image.with_spatial(ImageSpatial::at("image", 1.0, 0.0));
        assert!(!get(&scaled(0.1), grid(20, 10), &crop));
        assert!(cache.bytes() <= 3_300);
        let get =
            |m: &MappingValue, g: RemapGrid, i: &Image| cache.table(m, g, i, &NEVER()).unwrap().1;
        assert!(!get(&scaled(0.1), grid(20, 10), &image), "was evicted");
        // Too large to keep: made, not stored.
        assert!(!get(&scaled(0.1), grid(200, 100), &image));
        assert!(!get(&scaled(0.1), grid(200, 100), &image));
    }
}
