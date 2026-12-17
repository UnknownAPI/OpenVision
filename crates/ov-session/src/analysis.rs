//! Exploratory analysis of the images of the last run: histograms and
//! intensity profiles, computed from the source pixels (never from a
//! preview or a reduced view).
//!
//! Coordinates are the image's pixel coordinates: pixel `(i, j)` covers
//! `[i, i + 1) × [j, j + 1)`, its centre is `(i + 0.5, j + 0.5)`. A frontend
//! that works in the image's frame subtracts the image's origin first.

use ov_core::{Image, PixelFormat};
use serde::{Deserialize, Serialize};

/// Longest profile, in samples: one per pixel of length.
pub const MAX_PROFILE_SAMPLES: usize = 100_000;

/// A rectangle of whole pixels.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// The distribution of one channel's values.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ChannelHistogram {
    /// `I` for grey, `R`, `G`, `B`, `A` otherwise.
    pub name: String,
    /// 256 bins, one per value; `bins[v]` pixels have value `v`.
    #[cfg_attr(feature = "ts", ts(type = "Array<number>"))]
    pub bins: Vec<u64>,
    pub min: u8,
    pub max: u8,
    pub mean: f64,
    /// Population standard deviation.
    pub std_dev: f64,
}

/// Histograms of every channel over a rectangle of an image.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Histogram {
    /// The rectangle counted, after clipping to the image.
    pub region: PixelRect,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub pixels: u64,
    pub channels: Vec<ChannelHistogram>,
}

/// One sample of a profile.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProfileSample {
    /// Distance from the start, in pixels.
    pub distance: f64,
    /// The pixel the sample point falls in.
    pub x: u32,
    pub y: u32,
    /// Its values, one per channel.
    pub values: Vec<u8>,
}

/// Values along a line segment, one sample per pixel of length.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Profile {
    pub from: [f64; 2],
    pub to: [f64; 2],
    /// Length of the segment in pixels.
    pub length: f64,
    /// Direction from `from` to `to` in degrees, counter-clockwise from
    /// the image's +x axis as people read an image (y down), in (−180, 180];
    /// 0 for a segment of no length. An exploratory measurement in pixels of
    /// the image's frame, not a calibrated one.
    pub angle: f64,
    /// Channel names, as in [`ChannelHistogram::name`].
    pub channels: Vec<String>,
    /// Samples at distances 0, 1, 2, … up to the length, and the end
    /// point; those outside the image are left out.
    pub samples: Vec<ProfileSample>,
}

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum AnalysisError {
    #[error("the rectangle lies outside the {width}×{height} image or is empty")]
    EmptyRegion { width: u32, height: u32 },
    #[error("the profile has a non-finite end point")]
    NotFinite,
    #[error("the profile would have {0} samples, more than {MAX_PROFILE_SAMPLES}")]
    TooLong(usize),
    #[error(
        "{0} images are scalar fields, not 8-bit channels; read their values with `sample_values`"
    )]
    UnsupportedFormat(PixelFormat),
}

impl AnalysisError {
    /// A stable kebab-case code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::EmptyRegion { .. } => "analysis-empty-region",
            Self::NotFinite => "analysis-not-finite",
            Self::TooLong(_) => "analysis-too-long",
            Self::UnsupportedFormat(_) => "analysis-unsupported-format",
        }
    }
}

fn channel_names(format: PixelFormat) -> Vec<String> {
    let names: &[&str] = match format {
        PixelFormat::Gray8 => &["I"],
        PixelFormat::Rgb8 => &["R", "G", "B"],
        PixelFormat::Rgba8 => &["R", "G", "B", "A"],
        PixelFormat::Gray16 | PixelFormat::Gray32S | PixelFormat::Gray32F => &["V"],
    };
    names.iter().map(|n| (*n).to_owned()).collect()
}

/// The histograms of `image` over `region` (the whole image when `None`),
/// clipped to the image.
pub fn histogram(image: &Image, region: Option<PixelRect>) -> Result<Histogram, AnalysisError> {
    if !image.format().is_8bit() {
        return Err(AnalysisError::UnsupportedFormat(image.format()));
    }
    let (iw, ih) = (image.width(), image.height());
    let region = region.unwrap_or(PixelRect {
        x: 0,
        y: 0,
        width: iw,
        height: ih,
    });
    let empty = AnalysisError::EmptyRegion {
        width: iw,
        height: ih,
    };
    if region.x >= iw || region.y >= ih {
        return Err(empty);
    }
    let width = region.width.min(iw - region.x);
    let height = region.height.min(ih - region.y);
    if width == 0 || height == 0 {
        return Err(empty);
    }
    let names = channel_names(image.format());
    let channels = names.len();
    let mut bins = vec![[0u64; 256]; channels];
    let (x0, x1) = (
        region.x as usize * channels,
        (region.x + width) as usize * channels,
    );
    for row in image.rows().skip(region.y as usize).take(height as usize) {
        for pixel in row[x0..x1].chunks_exact(channels) {
            for (channel, value) in pixel.iter().enumerate() {
                bins[channel][usize::from(*value)] += 1;
            }
        }
    }
    let pixels = u64::from(width) * u64::from(height);
    let channels = names
        .into_iter()
        .zip(bins)
        .map(|(name, bins)| summarize(name, &bins, pixels))
        .collect();
    Ok(Histogram {
        region: PixelRect {
            x: region.x,
            y: region.y,
            width,
            height,
        },
        pixels,
        channels,
    })
}

fn summarize(name: String, bins: &[u64; 256], pixels: u64) -> ChannelHistogram {
    let first = |mut values: Box<dyn Iterator<Item = usize>>| {
        values.find(|&v| bins[v] > 0).unwrap_or_default() as u8
    };
    let min = first(Box::new(0..256));
    let max = first(Box::new((0..256).rev()));
    let count = pixels as f64;
    let sum: f64 = bins
        .iter()
        .enumerate()
        .map(|(v, &n)| v as f64 * n as f64)
        .sum();
    let mean = sum / count;
    let variance: f64 = bins
        .iter()
        .enumerate()
        .map(|(v, &n)| (v as f64 - mean).powi(2) * n as f64)
        .sum::<f64>()
        / count;
    ChannelHistogram {
        name,
        bins: bins.to_vec(),
        min,
        max,
        mean,
        std_dev: variance.sqrt(),
    }
}

/// The values of `image` along the segment from `from` to `to`, in pixel
/// coordinates: one sample per pixel of length (nearest pixel, no
/// interpolation, so every value shown is a value of the image).
pub fn profile(image: &Image, from: [f64; 2], to: [f64; 2]) -> Result<Profile, AnalysisError> {
    if !image.format().is_8bit() {
        return Err(AnalysisError::UnsupportedFormat(image.format()));
    }
    if !from.iter().chain(to.iter()).all(|v| v.is_finite()) {
        return Err(AnalysisError::NotFinite);
    }
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    let length = dx.hypot(dy);
    let steps = length.floor();
    if steps >= MAX_PROFILE_SAMPLES as f64 {
        return Err(AnalysisError::TooLong(steps as usize + 1));
    }
    let mut distances: Vec<f64> = (0..=steps as usize).map(|i| i as f64).collect();
    if length > steps {
        distances.push(length);
    }
    let names = channel_names(image.format());
    let channels = names.len();
    let (iw, ih) = (image.width(), image.height());
    let samples = distances
        .into_iter()
        .filter_map(|distance| {
            let t = if length > 0.0 { distance / length } else { 0.0 };
            let (px, py) = (from[0] + dx * t, from[1] + dy * t);
            let (fx, fy) = (px.floor(), py.floor());
            if fx < 0.0 || fy < 0.0 || fx >= f64::from(iw) || fy >= f64::from(ih) {
                return None;
            }
            let (x, y) = (fx as u32, fy as u32);
            let row = image.rows().nth(y as usize)?;
            let start = x as usize * channels;
            Some(ProfileSample {
                distance,
                x,
                y,
                values: row[start..start + channels].to_vec(),
            })
        })
        .collect();
    let angle = if length > 0.0 {
        (-dy).atan2(dx).to_degrees()
    } else {
        0.0
    };
    Ok(Profile {
        from,
        to,
        length,
        angle: if angle <= -180.0 { 180.0 } else { angle },
        channels: names,
        samples,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gray(width: u32, height: u32, value: impl Fn(u32, u32) -> u8) -> Image {
        let data = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| value(x, y))
            .collect();
        Image::from_vec(width, height, PixelFormat::Gray8, data).unwrap()
    }

    #[test]
    fn a_histogram_counts_every_pixel_of_the_region_once() {
        let image = gray(10, 4, |x, _| if x < 5 { 10 } else { 200 });
        let all = histogram(&image, None).unwrap();
        assert_eq!(all.pixels, 40);
        let i = &all.channels[0];
        assert_eq!(
            (i.name.as_str(), i.bins[10], i.bins[200], i.min, i.max),
            ("I", 20, 20, 10, 200)
        );
        assert_eq!(i.bins.iter().sum::<u64>(), 40);
        assert!((i.mean - 105.0).abs() < 1e-12);
        assert!((i.std_dev - 95.0).abs() < 1e-12);

        let left = histogram(
            &image,
            Some(PixelRect {
                x: 1,
                y: 1,
                width: 3,
                height: 2,
            }),
        )
        .unwrap();
        assert_eq!(
            (
                left.pixels,
                left.channels[0].bins[10],
                left.channels[0].std_dev
            ),
            (6, 6, 0.0)
        );
    }

    #[test]
    fn a_histogram_region_is_clipped_and_an_empty_one_refused() {
        let image = gray(8, 8, |x, y| (x + y) as u8);
        let clipped = histogram(
            &image,
            Some(PixelRect {
                x: 6,
                y: 6,
                width: 100,
                height: 100,
            }),
        )
        .unwrap();
        assert_eq!(
            clipped.region,
            PixelRect {
                x: 6,
                y: 6,
                width: 2,
                height: 2
            }
        );
        assert_eq!(clipped.pixels, 4);
        let outside = histogram(
            &image,
            Some(PixelRect {
                x: 8,
                y: 0,
                width: 1,
                height: 1,
            }),
        );
        assert_eq!(outside.unwrap_err().code(), "analysis-empty-region");
        let empty = histogram(
            &image,
            Some(PixelRect {
                x: 0,
                y: 0,
                width: 0,
                height: 3,
            }),
        );
        assert!(empty.is_err());
    }

    #[test]
    fn a_colour_histogram_has_one_distribution_per_channel() {
        let data = [1u8, 2, 3, 1, 2, 4].to_vec();
        let image = Image::from_vec(2, 1, PixelFormat::Rgb8, data).unwrap();
        let h = histogram(&image, None).unwrap();
        let names: Vec<_> = h.channels.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["R", "G", "B"]);
        assert_eq!(
            (
                h.channels[0].bins[1],
                h.channels[2].bins[3],
                h.channels[2].bins[4]
            ),
            (2, 1, 1)
        );
        assert_eq!((h.channels[2].min, h.channels[2].max), (3, 4));
    }

    #[test]
    fn a_profile_samples_the_pixels_along_the_segment() {
        let image = gray(20, 10, |x, y| (x * 10 + y) as u8);
        // Along row 2 through pixel centres, from pixel 1 to pixel 5.
        let p = profile(&image, [1.5, 2.5], [5.5, 2.5]).unwrap();
        assert_eq!(p.length, 4.0);
        let values: Vec<u8> = p.samples.iter().map(|s| s.values[0]).collect();
        assert_eq!(values, [12, 22, 32, 42, 52]);
        let distances: Vec<f64> = p.samples.iter().map(|s| s.distance).collect();
        assert_eq!(distances, [0.0, 1.0, 2.0, 3.0, 4.0]);
        // A diagonal of length 5 (3-4-5) and the end point of a fractional one.
        let d = profile(&image, [0.5, 0.5], [3.5, 4.5]).unwrap();
        assert_eq!((d.samples.len(), d.samples[5].x, d.samples[5].y), (6, 3, 4));
        let f = profile(&image, [0.5, 0.5], [3.0, 0.5]).unwrap();
        assert_eq!(f.samples.last().map(|s| (s.distance, s.x)), Some((2.5, 3)));
    }

    #[test]
    fn a_profile_measures_length_and_angle_as_people_read_the_image() {
        let image = Image::from_vec(4, 4, PixelFormat::Gray8, vec![0; 16]).unwrap();
        let at = |to: [f64; 2]| {
            let p = profile(&image, [1.0, 1.0], to).unwrap();
            (p.length, p.angle)
        };
        assert_eq!(at([4.0, 1.0]), (3.0, 0.0), "to the right");
        assert_eq!(at([1.0, -2.0]), (3.0, 90.0), "up (y decreases)");
        assert_eq!(at([-2.0, 1.0]), (3.0, 180.0), "to the left");
        assert_eq!(at([1.0, 4.0]), (3.0, -90.0), "down");
        let (length, angle) = at([4.0, -2.0]);
        assert!((length - 18f64.sqrt()).abs() < 1e-12 && (angle - 45.0).abs() < 1e-12);
        assert_eq!(at([1.0, 1.0]), (0.0, 0.0), "no length, no direction");
    }

    #[test]
    fn a_profile_leaves_out_points_outside_the_image_and_refuses_bad_input() {
        let image = gray(4, 4, |_, _| 7);
        let p = profile(&image, [-1.5, 0.5], [2.5, 0.5]).unwrap();
        assert_eq!(p.samples.iter().map(|s| s.x).collect::<Vec<_>>(), [0, 1, 2]);
        assert_eq!(p.samples[0].distance, 2.0);
        let point = profile(&image, [1.2, 1.2], [1.2, 1.2]).unwrap();
        assert_eq!((point.length, point.samples.len()), (0.0, 1));
        assert_eq!(
            profile(&image, [f64::NAN, 0.0], [1.0, 1.0])
                .unwrap_err()
                .code(),
            "analysis-not-finite"
        );
        assert_eq!(
            profile(&image, [0.0, 0.0], [1e6, 0.0]).unwrap_err().code(),
            "analysis-too-long"
        );
    }
}
