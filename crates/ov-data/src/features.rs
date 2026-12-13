//! Simple numbers about images: brightness, sharpness, where the
//! foreground is. They are not evidence of a defect; they show how images
//! were taken, which is what a model may learn instead of the defect.
//!
//! Values are kept by the image's checksum in `cache/features`, so a second
//! look costs nothing. The cache can be deleted at any time.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ov_core::data::{DataError, ImageRef};
use ov_core::{Image, PixelFormat};
use serde::{Deserialize, Serialize};

use crate::files::{Result, json, read, replace};
use crate::import::decode_image;
use crate::snapshot::{Reader, Snapshot, Watch, lock};

/// Changed with the definition of a value, so that old ones are made again.
const LAYOUT: u32 = 1;
/// Cells of the small picture near-duplicates are compared with, per side.
pub(crate) const GRID: usize = 16;
/// Pixels of the longer side the foreground is looked for in.
const COARSE: usize = 256;

/// What each value says: its id, name and definition.
pub const IMAGE_VALUES: &[(&str, &str, &str)] = &[
    (
        "brightness",
        "Brightness",
        "Mean luminance, 0 black to 1 white.",
    ),
    (
        "contrast",
        "Contrast",
        "Standard deviation of the luminance.",
    ),
    ("dark", "Black pixels", "Share of pixels of at most 2 %."),
    (
        "bright",
        "Saturated pixels",
        "Share of pixels of at least 98 %.",
    ),
    (
        "sharpness",
        "Sharpness",
        "Standard deviation of the Laplacian of the luminance; compare only images of the same \
         scene and size.",
    ),
    (
        "saturation",
        "Colour saturation",
        "Mean of (max − min) / max over the channels; 0 for gray images.",
    ),
    ("red", "Red", "Mean of the red channel."),
    ("green", "Green", "Mean of the green channel."),
    ("blue", "Blue", "Mean of the blue channel."),
    (
        "balance_x",
        "Brightness balance, horizontal",
        "Mean luminance of the right half minus that of the left half.",
    ),
    (
        "balance_y",
        "Brightness balance, vertical",
        "Mean luminance of the lower half minus that of the upper half; changes its sign when a \
         part is turned by half a turn.",
    ),
    (
        "border",
        "Background brightness",
        "Mean luminance of the outer twentieth of the image.",
    ),
    (
        "foreground",
        "Foreground share",
        "Share of pixels on the other side of Otsu's threshold than the border.",
    ),
    (
        "foreground_x",
        "Foreground position x",
        "Centre of the foreground, 0 left to 1 right.",
    ),
    (
        "foreground_y",
        "Foreground position y",
        "Centre of the foreground, 0 top to 1 bottom.",
    ),
    (
        "foreground_angle",
        "Foreground orientation",
        "Direction of the foreground's longest axis in degrees, 0 to 180, clockwise from x; only \
         where one axis is clearly longer.",
    ),
];

/// The values of one image.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ImageFeatures {
    pub values: BTreeMap<String, f64>,
    /// Signs of the differences between neighbouring cells: equal images
    /// have equal hashes, similar ones differ in few of the 128 bits.
    pub(crate) hash: [u64; 2],
    /// The picture in 16 × 16 cells, 0 to 255.
    pub(crate) cells: Vec<u8>,
}

/// Luminance from 0 to 1, row by row.
fn luminance(image: &Image) -> Vec<f32> {
    let mut all = Vec::with_capacity(image.pixel_count());
    for row in image.rows() {
        match image.format() {
            PixelFormat::Gray8 => all.extend(row.iter().map(|v| f32::from(*v) / 255.0)),
            PixelFormat::Rgb8 | PixelFormat::Rgba8 => {
                all.extend(row.chunks_exact(image.format().bytes_per_pixel()).map(|p| {
                    (0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2]))
                        / 255.0
                }));
            }
            PixelFormat::Gray16 => all.extend(
                row.chunks_exact(2)
                    .map(|p| f32::from(u16::from_le_bytes([p[0], p[1]])) / 65_535.0),
            ),
            _ => {}
        }
    }
    all
}

/// Means of `columns` × `rows` cells that cover the image.
pub(crate) fn cells(
    gray: &[f32],
    (width, height): (usize, usize),
    columns: usize,
    rows: usize,
) -> Vec<f64> {
    // A cell of a smaller image than there are cells is one pixel.
    let part = |i: usize, n: usize, size: usize| {
        let from = i * size / n;
        (from, ((i + 1) * size / n).max(from + 1))
    };
    let mut all = Vec::with_capacity(columns * rows);
    for r in 0..rows {
        let (y0, y1) = part(r, rows, height);
        for c in 0..columns {
            let (x0, x1) = part(c, columns, width);
            let (mut sum, mut n) = (0.0, 0u32);
            for y in y0..y1 {
                for v in &gray[y * width + x0..y * width + x1] {
                    sum += f64::from(*v);
                    n += 1;
                }
            }
            all.push(sum / f64::from(n.max(1)));
        }
    }
    all
}

fn mean(values: impl Iterator<Item = f64>) -> f64 {
    let (mut sum, mut n) = (0.0, 0.0);
    for v in values {
        sum += v;
        n += 1.0;
    }
    if n > 0.0 { sum / n } else { 0.0 }
}

/// Otsu's threshold of values from 0 to 1.
fn otsu(values: &[f64]) -> f64 {
    let mut histogram = [0.0f64; 256];
    for v in values {
        histogram[(v * 255.0).round().clamp(0.0, 255.0) as usize] += 1.0;
    }
    let total = values.len() as f64;
    let sum: f64 = histogram
        .iter()
        .enumerate()
        .map(|(i, n)| i as f64 * n)
        .sum();
    let (mut below, mut weighted, mut best) = (0.0, 0.0, 0.0);
    // Between two separate peaks every threshold is as good: the middle.
    let mut at = (0, 0);
    for (i, n) in histogram.iter().enumerate() {
        below += n;
        weighted += i as f64 * n;
        let above = total - below;
        if below > 0.0 && above > 0.0 {
            let gap = weighted / below - (sum - weighted) / above;
            let between = below * above * gap * gap;
            if between > best * (1.0 + 1e-12) {
                (best, at) = (between, (i, i));
            } else if between >= best * (1.0 - 1e-12) {
                at.1 = i;
            }
        }
    }
    ((at.0 + at.1) as f64 / 2.0 + 0.5) / 255.0
}

impl ImageFeatures {
    pub(crate) fn of(image: &Image) -> Self {
        let (width, height) = (image.width() as usize, image.height() as usize);
        let gray = luminance(image);
        let mut this = Self::default();
        if gray.is_empty() || width == 0 {
            return this;
        }
        let size = (width, height);
        let values = &mut this.values;
        let mut put = |id: &str, v: f64| {
            if v.is_finite() {
                values.insert(id.into(), v);
            }
        };
        let n = gray.len() as f64;
        let brightness = mean(gray.iter().map(|v| f64::from(*v)));
        put("brightness", brightness);
        put(
            "contrast",
            mean(gray.iter().map(|v| (f64::from(*v) - brightness).powi(2))).sqrt(),
        );
        let share =
            |test: &dyn Fn(f32) -> bool| gray.iter().filter(|v| test(**v)).count() as f64 / n;
        put("dark", share(&|v| v <= 0.02));
        put("bright", share(&|v| v >= 0.98));
        if width > 2 && height > 2 {
            let (mut sum, mut square, mut count) = (0.0, 0.0, 0.0);
            for y in 1..height - 1 {
                for x in 1..width - 1 {
                    let i = y * width + x;
                    let l = f64::from(
                        gray[i - 1] + gray[i + 1] + gray[i - width] + gray[i + width]
                            - 4.0 * gray[i],
                    );
                    sum += l;
                    square += l * l;
                    count += 1.0;
                }
            }
            let m: f64 = sum / count;
            put("sharpness", (square / count - m * m).max(0.0).sqrt());
        }
        if matches!(image.format(), PixelFormat::Rgb8 | PixelFormat::Rgba8) {
            let (mut saturation, mut sums) = (0.0, [0.0f64; 3]);
            for row in image.rows() {
                for p in row.chunks_exact(image.format().bytes_per_pixel()) {
                    let high = p[0].max(p[1]).max(p[2]);
                    let low = p[0].min(p[1]).min(p[2]);
                    if high > 0 {
                        saturation += f64::from(high - low) / f64::from(high);
                    }
                    for (s, v) in sums.iter_mut().zip(p) {
                        *s += f64::from(*v) / 255.0;
                    }
                }
            }
            put("saturation", saturation / n);
            for (id, sum) in ["red", "green", "blue"].into_iter().zip(sums) {
                put(id, sum / n);
            }
        } else {
            put("saturation", 0.0);
        }
        let halves = cells(&gray, size, 2, 2);
        put(
            "balance_x",
            (halves[1] + halves[3] - halves[0] - halves[2]) / 2.0,
        );
        put(
            "balance_y",
            (halves[2] + halves[3] - halves[0] - halves[1]) / 2.0,
        );

        // The foreground on a coarse picture: cheap, and noise is gone.
        let scale = (width.max(height) as f64 / COARSE as f64).max(1.0);
        let (cw, ch) = (
            ((width as f64 / scale) as usize).max(1),
            ((height as f64 / scale) as usize).max(1),
        );
        let coarse = cells(&gray, size, cw, ch);
        let rim = (cw.min(ch) / 20).max(1);
        let outside = |i: &usize| {
            let (x, y) = (i % cw, i / cw);
            x < rim || y < rim || x + rim >= cw || y + rim >= ch
        };
        let border = mean((0..coarse.len()).filter(outside).map(|i| coarse[i]));
        put("border", border);
        let threshold = otsu(&coarse);
        let spread = mean(coarse.iter().map(|v| (v - brightness).powi(2))).sqrt();
        if spread > 0.02 {
            // What most of the rim is on is the background.
            let rims: Vec<f64> = (0..coarse.len())
                .filter(outside)
                .map(|i| coarse[i])
                .collect();
            let light = 2 * rims.iter().filter(|v| **v > threshold).count() > rims.len();
            let front: Vec<(f64, f64)> = coarse
                .iter()
                .enumerate()
                .filter(|(_, v)| (**v > threshold) != light)
                .map(|(i, _)| ((i % cw) as f64 + 0.5, (i / cw) as f64 + 0.5))
                .collect();
            put("foreground", front.len() as f64 / coarse.len() as f64);
            if !front.is_empty() {
                let mx = mean(front.iter().map(|p| p.0));
                let my = mean(front.iter().map(|p| p.1));
                put("foreground_x", mx / cw as f64);
                put("foreground_y", my / ch as f64);
                let xx = mean(front.iter().map(|p| (p.0 - mx).powi(2)));
                let yy = mean(front.iter().map(|p| (p.1 - my).powi(2)));
                let xy = mean(front.iter().map(|p| (p.0 - mx) * (p.1 - my)));
                let root = ((xx - yy).powi(2) + 4.0 * xy * xy).sqrt();
                let (long, short) = ((xx + yy + root) / 2.0, (xx + yy - root) / 2.0);
                // Of something round the longest axis is chance.
                if long > 1.5 * short.max(1e-9) {
                    let angle = 0.5 * (2.0 * xy).atan2(xx - yy).to_degrees();
                    put("foreground_angle", angle.rem_euclid(180.0));
                }
            }
        }

        let across = cells(&gray, size, 9, 8);
        let down = cells(&gray, size, 8, 9);
        for i in 0..64 {
            let (r, c) = (i / 8, i % 8);
            this.hash[0] |= u64::from(across[r * 9 + c] < across[r * 9 + c + 1]) << i;
            this.hash[1] |= u64::from(down[r * 8 + c] < down[(r + 1) * 8 + c]) << i;
        }
        this.cells = cells(&gray, size, GRID, GRID)
            .into_iter()
            .map(|v| (v * 255.0).round() as u8)
            .collect();
        this
    }

    /// Bits in which the hashes differ, of 128.
    pub(crate) fn distance(&self, other: &Self) -> u32 {
        (self.hash[0] ^ other.hash[0]).count_ones() + (self.hash[1] ^ other.hash[1]).count_ones()
    }

    /// Correlation of the small pictures: 1 for the same one, also when one
    /// is brighter. `None`: one of them has no structure.
    pub(crate) fn likeness(&self, other: &Self) -> Option<f64> {
        let numbers = |c: &[u8]| c.iter().map(|v| f64::from(*v)).collect::<Vec<_>>();
        ov_metrics::statistics::pearson(&numbers(&self.cells), &numbers(&other.cells))
            .ok()?
            .value()
    }
}

/// Does `work` for every item on several threads; the results keep the
/// order of the items.
pub fn parallel<T: Sync, R: Send>(
    items: &[T],
    watch: &Watch<'_>,
    work: impl Fn(&T) -> R + Sync,
) -> Result<Vec<R>> {
    let workers = ov_core::threads::capacity().min(16);
    parallel_with(items, workers, watch, || (), |(), item| work(item))
}

/// [`parallel`] on at most `workers` threads, each with something of its
/// own that `begin` makes, and on no more than the process has free.
pub(crate) fn parallel_with<T: Sync, R: Send, S>(
    items: &[T],
    workers: usize,
    watch: &Watch<'_>,
    begin: impl Fn() -> S + Sync,
    work: impl Fn(&mut S, &T) -> R + Sync,
) -> Result<Vec<R>> {
    let lease = ov_core::threads::lease(workers.min(items.len()).max(1) - 1);
    let workers = lease.threads();
    let (next, done) = (AtomicUsize::new(0), AtomicU64::new(0));
    let total = items.len() as u64;
    let parts: Vec<_> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    let mut own = begin();
                    while let Some((i, item)) = {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        items.get(i).map(|item| (i, item))
                    } {
                        if watch.cancel.is_cancelled() {
                            break;
                        }
                        mine.push((i, work(&mut own, item)));
                        let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                        (watch.progress)(n, total);
                    }
                    mine
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join()).collect()
    });
    let mut all = Vec::with_capacity(items.len());
    for part in parts {
        all.extend(part.map_err(|_| DataError::new("internal", "a worker thread panicked"))?);
    }
    watch.step(all.len() as u64, total)?;
    all.sort_by_key(|(i, _)| *i);
    Ok(all.into_iter().map(|(_, r)| r).collect())
}

type Known = BTreeMap<String, Arc<ImageFeatures>>;

/// What was found about images, by checksum.
pub(crate) struct Features {
    pub all: Known,
    /// Images that could not be read, and why.
    pub failed: Vec<(String, DataError)>,
}

fn bucket(reader: &Reader, prefix: &str) -> std::path::PathBuf {
    reader
        .root()
        .join("cache")
        .join("features")
        .join(format!("{prefix}.{LAYOUT}.json"))
}

impl Snapshot {
    /// The values of the images, computed where they are not known.
    pub(crate) fn features(&self, images: &[ImageRef], watch: &Watch<'_>) -> Result<Features> {
        let reader = self.reader();
        let wanted: BTreeMap<&str, &ImageRef> =
            images.iter().map(|i| (i.sha256.as_str(), i)).collect();
        let prefix = |sha: &str| sha.get(..2).unwrap_or("xx").to_owned();
        let prefixes: BTreeSet<String> = wanted.keys().map(|s| prefix(s)).collect();
        let mut stored: BTreeMap<String, Known> = BTreeMap::new();
        for p in prefixes {
            let known = read(&bucket(reader, &p))
                .ok()
                .and_then(|b| serde_json::from_slice::<BTreeMap<String, ImageFeatures>>(&b).ok())
                .unwrap_or_default()
                .into_iter()
                .map(|(k, v)| (k, Arc::new(v)))
                .collect();
            stored.insert(p, known);
        }
        let missing: Vec<&ImageRef> = wanted
            .iter()
            .filter(|(sha, _)| {
                stored
                    .get(&prefix(sha))
                    .is_none_or(|k| !k.contains_key(**sha))
            })
            .map(|(_, image)| *image)
            .collect();
        let failed = Mutex::new(Vec::new());
        let made = parallel(&missing, watch, |image| {
            let values = reader
                .image_file(image)
                .and_then(|file| read(&file).map(|b| (b, file)))
                .and_then(|(bytes, file)| decode_image(&bytes, &file.to_string_lossy()));
            match values {
                Ok(pixels) => Some(Arc::new(ImageFeatures::of(&pixels))),
                Err(e) => {
                    lock(&failed).push((image.sha256.clone(), e));
                    None
                }
            }
        })?;
        let mut touched = BTreeSet::new();
        for (image, features) in missing.iter().zip(made) {
            if let Some(f) = features {
                let p = prefix(&image.sha256);
                stored
                    .entry(p.clone())
                    .or_default()
                    .insert(image.sha256.clone(), f);
                touched.insert(p);
            }
        }
        for p in touched {
            if let Some(known) = stored.get(&p) {
                let plain: BTreeMap<&String, &ImageFeatures> =
                    known.iter().map(|(k, v)| (k, v.as_ref())).collect();
                // A folder that cannot be written still can be analysed.
                let _ = replace(&bucket(reader, &p), &json(&plain)?);
            }
        }
        let mut failed = failed.into_inner().unwrap_or_default();
        failed.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(Features {
            all: stored
                .into_values()
                .flatten()
                .filter(|(sha, _)| wanted.contains_key(sha.as_str()))
                .collect(),
            failed,
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use crate::testing::{add, create, folder};
    use crate::unwatched;

    fn image(width: u32, height: u32, at: impl Fn(u32, u32) -> u8) -> Image {
        let data = (0..width * height)
            .map(|i| at(i % width, i / width))
            .collect();
        Image::from_vec(width, height, PixelFormat::Gray8, data).unwrap()
    }

    fn near(f: &ImageFeatures, id: &str, wanted: f64, tolerance: f64) {
        let v = f.values[id];
        assert!((v - wanted).abs() < tolerance, "{id}: {v}, not {wanted}");
    }

    #[test]
    fn values_are_what_they_are_called() {
        // A bright bar on black, 120 × 20 pixels about (150, 60).
        let bar = image(200, 100, |x, y| {
            if (90..210).contains(&x) && (50..70).contains(&y) {
                255
            } else {
                0
            }
        });
        let f = ImageFeatures::of(&bar);
        // 110 × 20 of it are inside the image.
        near(&f, "brightness", 0.11, 1e-6);
        near(&f, "contrast", (0.11f64 * 0.89).sqrt(), 1e-4);
        near(&f, "dark", 0.89, 1e-9);
        near(&f, "bright", 0.11, 1e-9);
        near(&f, "foreground", 0.11, 0.01);
        near(&f, "foreground_x", 145.0 / 200.0, 0.01);
        near(&f, "foreground_y", 0.6, 0.01);
        near(&f, "foreground_angle", 0.0, 0.5);
        near(&f, "balance_x", 0.2 * (1.0 - 0.1), 0.001);
        assert!(f.values["balance_y"] > 0.0);
    }

    #[test]
    fn orientation_is_that_of_the_part() {
        let turned = |degrees: f64| {
            let (s, c) = degrees.to_radians().sin_cos();
            image(200, 200, |x, y| {
                let (x, y) = (f64::from(x) - 99.5, f64::from(y) - 99.5);
                let (u, v) = (c * x + s * y, -s * x + c * y);
                // Brighter towards one end, which half a turn moves.
                if u.abs() < 70.0 && v.abs() < 12.0 {
                    (190.0 + 60.0 * u / 70.0) as u8
                } else {
                    20
                }
            })
        };
        for degrees in [0.0, 30.0, 90.0, 150.0] {
            let f = ImageFeatures::of(&turned(degrees));
            let off = (f.values["foreground_angle"] - degrees).rem_euclid(180.0);
            assert!(off.min(180.0 - off) < 1.0, "{degrees}: {:?}", f.values);
        }
        let (up, down) = (
            ImageFeatures::of(&turned(90.0)),
            ImageFeatures::of(&turned(270.0)),
        );
        near(
            &down,
            "foreground_angle",
            up.values["foreground_angle"],
            0.5,
        );
        assert!(up.values["balance_y"] > 0.005 && down.values["balance_y"] < -0.005);
        // A disc has no orientation.
        let disc = image(200, 200, |x, y| {
            if (x as i32 - 100).pow(2) + (y as i32 - 100).pow(2) < 900 {
                250
            } else {
                10
            }
        });
        assert!(
            !ImageFeatures::of(&disc)
                .values
                .contains_key("foreground_angle")
        );
    }

    #[test]
    fn blur_lowers_sharpness_and_light_keeps_the_hash() {
        let scene = |x: u32, y: u32| ((x * x / 7 + y * 3 + (x * y) % 31) % 120) as u8 + 40;
        let sharp = ImageFeatures::of(&image(160, 120, scene));
        let soft = ImageFeatures::of(&image(160, 120, |x, y| {
            let (mut sum, mut n) = (0u32, 0);
            for j in y.saturating_sub(1)..(y + 2).min(120) {
                for i in x.saturating_sub(1)..(x + 2).min(160) {
                    sum += u32::from(scene(i, j));
                    n += 1;
                }
            }
            (sum / n) as u8
        }));
        assert!(soft.values["sharpness"] < 0.5 * sharp.values["sharpness"]);
        let lighter = ImageFeatures::of(&image(160, 120, |x, y| scene(x, y) + 30));
        assert!(sharp.distance(&lighter) <= 2);
        assert!(sharp.likeness(&lighter).unwrap() > 0.999);
        let other = ImageFeatures::of(&image(160, 120, |x, y| scene(159 - x, 119 - y)));
        assert!(sharp.distance(&other) > 20);
    }

    #[test]
    fn values_are_kept_and_made_again_when_they_are_lost() {
        let root = folder("features");
        let mut d = create(&root);
        let ids = add(&mut d, 3);
        let images: Vec<ImageRef> = ids
            .iter()
            .map(|id| d.draft().get(id).unwrap().images[0].clone())
            .collect();
        let first = unwatched(|w| d.draft().features(&images, w)).unwrap();
        near(
            &first.all[&images[2].sha256],
            "brightness",
            2.0 / 255.0,
            1e-6,
        );
        // From the cache: the images are not read any more.
        std::fs::rename(root.join("objects"), root.join("gone")).unwrap();
        let again = unwatched(|w| d.draft().features(&images, w)).unwrap();
        assert_eq!(again.all, first.all);
        std::fs::remove_dir_all(root.join("cache").join("features")).unwrap();
        let lost = unwatched(|w| d.draft().features(&images, w)).unwrap();
        assert_eq!((lost.all.len(), lost.failed.len()), (0, 3));
    }
}
