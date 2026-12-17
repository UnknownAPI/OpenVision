//! Raster overlays: an image of values (a mask, class labels, a scalar
//! field) drawn over an image of its frame through a colour map (ADR 0033).
//!
//! The values stay what they are: a heat map keeps its floats, a label image
//! its class numbers. Colour is presentation, given by a [`ColorMap`] that
//! a workflow chooses, never by the algorithm that made the values. Pixels
//! never pass through JSON: a [`RasterOverlay`] carries its image only in
//! memory (`image`, not serialized); a host stores it and fills in the
//! handles frontends fetch the values and the coloured raster with.

use serde::{Deserialize, Serialize};

use crate::image::{Affine2, Image, PixelFormat};

/// An RGBA colour, 8 bits per channel, straight (not premultiplied) alpha.
pub type Rgba = [u8; 4];

/// Parses `#rgb`, `#rrggbb`, `#rrggbbaa` or a few CSS names.
pub fn parse_color(text: &str) -> Result<Rgba, String> {
    let t = text.trim().to_ascii_lowercase();
    let named = match t.as_str() {
        "red" => Some("#ff0000"),
        "green" => Some("#008000"),
        "lime" => Some("#00ff00"),
        "blue" => Some("#0000ff"),
        "yellow" => Some("#ffff00"),
        "cyan" => Some("#00ffff"),
        "magenta" => Some("#ff00ff"),
        "orange" => Some("#ffa500"),
        "white" => Some("#ffffff"),
        "black" => Some("#000000"),
        "gray" | "grey" => Some("#808080"),
        "transparent" => Some("#00000000"),
        _ => None,
    };
    let hex = named.unwrap_or(t.as_str());
    let digits = hex
        .strip_prefix('#')
        .ok_or_else(|| format!("`{text}` is not a colour: use #rrggbb or a name"))?;
    let nibble = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let bytes: Vec<u8> = digits.bytes().collect();
    let parse_pair =
        |i: usize| -> Option<u8> { Some(nibble(bytes[i])? * 16 + nibble(bytes[i + 1])?) };
    let rgba = match bytes.len() {
        3 => (|| {
            Some([
                nibble(bytes[0])? * 17,
                nibble(bytes[1])? * 17,
                nibble(bytes[2])? * 17,
                255,
            ])
        })(),
        6 => (|| Some([parse_pair(0)?, parse_pair(2)?, parse_pair(4)?, 255]))(),
        8 => (|| {
            Some([
                parse_pair(0)?,
                parse_pair(2)?,
                parse_pair(4)?,
                parse_pair(6)?,
            ])
        })(),
        _ => None,
    };
    rgba.ok_or_else(|| format!("`{text}` is not a colour: use #rrggbb or a name"))
}

/// One class of a palette.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PaletteEntry {
    /// The label value of the class.
    pub value: u32,
    pub color: Rgba,
    /// What the class is called ("background", "scratch").
    pub name: String,
}

/// A colour at a position of a gradient, `at` in [0, 1].
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GradientStop {
    pub at: f64,
    pub color: Rgba,
}

/// How the values of a raster become colours.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ColorMap {
    /// Every non-zero value in one colour, zero transparent (a binary mask).
    Single { color: Rgba },
    /// Each listed label value in its colour; any other value in `other`
    /// (transparent when `None`). Never interpolated.
    Palette {
        entries: Vec<PaletteEntry>,
        other: Option<Rgba>,
    },
    /// Values between a range's ends along stops (a sequential or diverging
    /// map); `name` says which one, for people.
    Gradient {
        name: String,
        stops: Vec<GradientStop>,
    },
    /// Every positive value in its own colour, the same for the same value
    /// everywhere (instance labels, any number of them); 0 and negative
    /// values transparent. Never interpolated.
    Labels,
}

impl ColorMap {
    /// Gray from black to white.
    pub fn gray() -> ColorMap {
        Self::gradient(
            "gray",
            &[(0.0, [0, 0, 0, 255]), (1.0, [255, 255, 255, 255])],
        )
    }

    /// A sequential heat map: dark purple, red, orange, pale yellow (low to
    /// high), readable as gray.
    pub fn heat() -> ColorMap {
        Self::gradient(
            "heat",
            &[
                (0.0, [0, 0, 4, 255]),
                (0.25, [87, 16, 110, 255]),
                (0.5, [188, 55, 84, 255]),
                (0.75, [249, 142, 9, 255]),
                (1.0, [252, 255, 164, 255]),
            ],
        )
    }

    /// A diverging map: blue below the middle, white at it, red above.
    pub fn diverging() -> ColorMap {
        Self::gradient(
            "diverging",
            &[
                (0.0, [33, 102, 172, 255]),
                (0.5, [247, 247, 247, 255]),
                (1.0, [178, 24, 43, 255]),
            ],
        )
    }

    fn gradient(name: &str, stops: &[(f64, Rgba)]) -> ColorMap {
        ColorMap::Gradient {
            name: name.into(),
            stops: stops
                .iter()
                .map(|&(at, color)| GradientStop { at, color })
                .collect(),
        }
    }

    /// What is wrong with the map, if anything.
    pub fn problem(&self) -> Option<String> {
        match self {
            ColorMap::Single { .. } => None,
            ColorMap::Palette { entries, .. } if entries.is_empty() => {
                Some("a palette needs at least one class".into())
            }
            ColorMap::Palette { .. } | ColorMap::Labels => None,
            ColorMap::Gradient { stops, .. } => {
                if stops.len() < 2 {
                    return Some("a gradient needs at least two stops".into());
                }
                let ordered = stops.windows(2).all(|w| w[0].at <= w[1].at);
                let inside = stops.iter().all(|s| (0.0..=1.0).contains(&s.at));
                (!(ordered && inside))
                    .then(|| "gradient stops must be ordered positions in [0, 1]".into())
            }
        }
    }

    /// The colour of instance label `label` (> 0): hues a golden angle
    /// apart, so neighbouring labels differ clearly; two lightness levels.
    /// Deterministic: the same label has the same colour everywhere.
    pub fn label_color(label: i64) -> Rgba {
        let hue = (label as f64 * 0.618_033_988_749_895).fract();
        let light = if label % 2 == 0 { 0.62 } else { 0.48 };
        let (s, l) = (0.85, light);
        let c = (1.0 - (2.0 * l - 1.0f64).abs()) * s;
        let h = hue * 6.0;
        let x = c * (1.0 - (h % 2.0 - 1.0).abs());
        let (r, g, b) = match h as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = l - c / 2.0;
        let byte = |v: f64| ((v + m).clamp(0.0, 1.0) * 255.0).round() as u8;
        [byte(r), byte(g), byte(b), 255]
    }

    /// The colour of position `t` in [0, 1] of a gradient.
    fn along(stops: &[GradientStop], t: f64) -> Rgba {
        let t = t.clamp(0.0, 1.0);
        let Some(first) = stops.first() else {
            return [0, 0, 0, 0];
        };
        if t <= first.at {
            return first.color;
        }
        for w in stops.windows(2) {
            let (a, b) = (&w[0], &w[1]);
            if t <= b.at {
                let span = b.at - a.at;
                let f = if span > 0.0 { (t - a.at) / span } else { 1.0 };
                let mix =
                    |x: u8, y: u8| (f64::from(x) + (f64::from(y) - f64::from(x)) * f).round() as u8;
                return [
                    mix(a.color[0], b.color[0]),
                    mix(a.color[1], b.color[1]),
                    mix(a.color[2], b.color[2]),
                    mix(a.color[3], b.color[3]),
                ];
            }
        }
        stops.last().map_or([0, 0, 0, 0], |s| s.color)
    }
}

/// Steps of the colour table a float field is coloured through.
const FIELD_STEPS: usize = 4096;

/// What the values of a raster are.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RasterKind {
    /// Non-zero is inside (binary segmentation, an annotation mask).
    Mask,
    /// Each value is a class (semantic labels: the same value means the
    /// same class in every image).
    Categories,
    /// Each positive value is one region (connected components, instance
    /// segmentation): 0 is background, negative values are ignored pixels.
    /// A label numbers a region within one result; it is not an identity
    /// that persists across runs or images.
    Labels,
    /// A continuous quantity (anomaly, confidence, distance, depth).
    Field,
}

/// How a raster is sampled when shown larger or smaller than its pixels.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RasterInterpolation {
    Nearest,
    /// Only for fields: a mask or label image never gains values that are
    /// not in it.
    Bilinear,
}

/// A raster drawn over an image of its frame.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RasterOverlay {
    /// The values, in memory only. Its spatial metadata places it: frame
    /// (the overlay's), pixel mapping, source.
    #[serde(skip)]
    #[cfg_attr(feature = "ts", ts(skip))]
    pub image: Option<Image>,
    /// Handle of the stored values (set by the host that stores them):
    /// what a frontend reads exact values from.
    pub values: Option<u64>,
    /// Handle of the stored coloured raster (RGBA, set by the host): what a
    /// frontend draws.
    pub display: Option<u64>,
    pub kind: RasterKind,
    pub width: u32,
    pub height: u32,
    pub format: PixelFormat,
    /// Raster pixel coordinates to the overlay's frame.
    pub to_frame: Affine2,
    /// The acquisition the values were computed from: a raster is only
    /// drawn over images of the same acquisition unless its frame is a
    /// named one shared by both.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub source: u64,
    pub color_map: ColorMap,
    /// Values mapped to the ends of a gradient (a field); values outside
    /// take the end colours. `None`: the field's own finite range.
    pub range: Option<[f64; 2]>,
    /// 0 (invisible) to 1.
    pub opacity: f64,
    pub interpolation: RasterInterpolation,
    /// Why the host did not store it (a limit), if it did not: the overlay
    /// is then listed, not drawn.
    pub problem: Option<String>,
}

/// Equal descriptions of the same pixels (the image compared by identity).
impl PartialEq for RasterOverlay {
    fn eq(&self, other: &Self) -> bool {
        let same_image = match (&self.image, &other.image) {
            (Some(a), Some(b)) => a.shares_buffer_with(b),
            (None, None) => true,
            _ => false,
        };
        same_image
            && self.values == other.values
            && self.display == other.display
            && self.kind == other.kind
            && (self.width, self.height, self.format) == (other.width, other.height, other.format)
            && self.to_frame == other.to_frame
            && self.source == other.source
            && self.color_map == other.color_map
            && self.range == other.range
            && self.opacity == other.opacity
            && self.interpolation == other.interpolation
            && self.problem == other.problem
    }
}

impl RasterOverlay {
    /// A raster overlay of `image`: values as `kind`, coloured by `map`.
    /// Masks and categories are never interpolated.
    pub fn new(image: Image, kind: RasterKind, color_map: ColorMap) -> RasterOverlay {
        let spatial = image.spatial().clone();
        RasterOverlay {
            values: None,
            display: None,
            kind,
            width: image.width(),
            height: image.height(),
            format: image.format(),
            to_frame: spatial.to_frame,
            source: image.source(),
            color_map,
            range: None,
            opacity: 0.6,
            interpolation: RasterInterpolation::Nearest,
            problem: None,
            image: Some(image),
        }
    }

    /// What is wrong with it, if anything.
    pub fn problem(&self) -> Option<String> {
        if let Some(problem) = self.color_map.problem() {
            return Some(problem);
        }
        if !(0.0..=1.0).contains(&self.opacity) {
            return Some("opacity must be between 0 and 1".into());
        }
        if self.kind != RasterKind::Field && self.interpolation == RasterInterpolation::Bilinear {
            return Some(
                "a mask or label image is never interpolated (it would invent classes)".into(),
            );
        }
        match (self.kind, self.format) {
            (RasterKind::Mask | RasterKind::Categories, PixelFormat::Gray8) => {}
            (
                RasterKind::Labels,
                PixelFormat::Gray8 | PixelFormat::Gray16 | PixelFormat::Gray32S,
            ) => {}
            (RasterKind::Field, PixelFormat::Gray8 | PixelFormat::Gray32F) => {}
            (kind, format) => {
                return Some(format!("a {kind:?} raster needs one channel, not {format}"));
            }
        }
        if let Some([lo, hi]) = self.range
            && !(lo.is_finite() && hi.is_finite() && lo < hi)
        {
            return Some("the value range must be finite with min below max".into());
        }
        None
    }

    /// The value of raster pixel `(x, y)`; `None` outside, NaN for no value.
    pub fn value_at(image: &Image, x: u32, y: u32) -> Option<f64> {
        if x >= image.width() || y >= image.height() {
            return None;
        }
        match image.format() {
            PixelFormat::Gray32F => image.float_at(x, y).map(f64::from),
            PixelFormat::Gray8 => Some(f64::from(image.row(y as usize)[x as usize])),
            PixelFormat::Gray16 | PixelFormat::Gray32S => image.scalar_at(x, y),
            _ => None,
        }
    }

    /// The range a field is coloured over: the given one, or the finite
    /// minimum and maximum of the values.
    pub fn effective_range(&self, image: &Image) -> Option<[f64; 2]> {
        if let Some(range) = self.range {
            return Some(range);
        }
        let width = image.width() as usize;
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        let mut take = |v: f64| {
            if v.is_finite() {
                lo = lo.min(v);
                hi = hi.max(v);
            }
        };
        for y in 0..image.height() as usize {
            match image.format() {
                PixelFormat::Gray8 => image.row(y)[..width]
                    .iter()
                    .for_each(|&v| take(f64::from(v))),
                PixelFormat::Gray32F => image.row(y)[..width * 4]
                    .chunks_exact(4)
                    .for_each(|b| take(f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]])))),
                _ => {}
            }
        }
        (lo <= hi).then_some([lo, hi])
    }

    /// The colour of one value (opacity not applied).
    pub fn color_of(&self, value: f64, range: Option<[f64; 2]>) -> Rgba {
        if !value.is_finite() {
            return [0, 0, 0, 0];
        }
        match (&self.color_map, self.kind) {
            (ColorMap::Single { color }, _) => {
                if value != 0.0 {
                    *color
                } else {
                    [0, 0, 0, 0]
                }
            }
            (ColorMap::Palette { entries, other }, _) => entries
                .iter()
                .find(|e| f64::from(e.value) == value)
                .map(|e| e.color)
                .or(*other)
                .unwrap_or([0, 0, 0, 0]),
            (ColorMap::Labels, _) => {
                if value >= 1.0 {
                    ColorMap::label_color(value as i64)
                } else {
                    [0, 0, 0, 0]
                }
            }
            (ColorMap::Gradient { stops, .. }, _) => {
                let t = match range {
                    Some([lo, hi]) if hi > lo => (value - lo) / (hi - lo),
                    _ => 0.5,
                };
                ColorMap::along(stops, t)
            }
        }
    }

    /// The raster coloured, RGBA, opacity applied to alpha: what is drawn.
    /// Deterministic. `None` if the overlay holds no image.
    pub fn colorize(&self) -> Option<Image> {
        let image = self.image.as_ref()?;
        let range = if self.kind == RasterKind::Field {
            self.effective_range(image)
        } else {
            None
        };
        let opacity = self.opacity.clamp(0.0, 1.0);
        let shown = |v: f64| {
            let [r, g, b, a] = self.color_of(v, range);
            [r, g, b, (f64::from(a) * opacity).round() as u8]
        };
        let width = image.width() as usize;
        let mut data = Vec::with_capacity(image.pixel_count() * 4);
        match image.format() {
            // Every 8-bit value coloured once: the same colours, per pixel a lookup.
            PixelFormat::Gray8 => {
                let table: Vec<Rgba> = (0..=255u8).map(|v| shown(f64::from(v))).collect();
                for y in 0..image.height() as usize {
                    for &v in &image.row(y)[..width] {
                        data.extend_from_slice(&table[usize::from(v)]);
                    }
                }
            }
            PixelFormat::Gray32F => {
                // A gradient over a range: 4096 steps across it, coloured
                // once (display only; a colour differs from the exact one
                // by at most one level of 8 bits). Other maps per value.
                let steps = match (&self.color_map, range) {
                    (ColorMap::Gradient { .. }, Some([lo, hi])) if hi > lo => {
                        let table: Vec<Rgba> = (0..FIELD_STEPS)
                            .map(|i| shown(lo + (hi - lo) * i as f64 / (FIELD_STEPS - 1) as f64))
                            .collect();
                        Some((table, lo, hi))
                    }
                    _ => None,
                };
                for y in 0..image.height() as usize {
                    for bytes in image.row(y)[..width * 4].chunks_exact(4) {
                        let v =
                            f64::from(f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]));
                        match &steps {
                            Some((table, lo, hi)) if v.is_finite() => {
                                let t = ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
                                let i = (t * (FIELD_STEPS - 1) as f64).round() as usize;
                                data.extend_from_slice(&table[i]);
                            }
                            _ => data.extend_from_slice(&shown(v)),
                        }
                    }
                }
            }
            // Integer labels: each value coloured once per run of equal
            // values (labels come in runs).
            PixelFormat::Gray16 | PixelFormat::Gray32S => {
                let mut last: Option<(f64, Rgba)> = None;
                for y in 0..image.height() {
                    for x in 0..image.width() {
                        let v = image.scalar_at(x, y).unwrap_or(f64::NAN);
                        let colour = match last {
                            Some((value, colour)) if value == v => colour,
                            _ => {
                                let colour = shown(v);
                                last = Some((v, colour));
                                colour
                            }
                        };
                        data.extend_from_slice(&colour);
                    }
                }
            }
            // Other formats hold no values a raster colours.
            _ => data.resize(image.pixel_count() * 4, 0),
        }
        Image::from_vec(image.width(), image.height(), PixelFormat::Rgba8, data)
            .ok()
            .map(|c| c.derived_from(image))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn gray(values: &[u8], w: u32) -> Image {
        Image::from_vec(
            w,
            values.len() as u32 / w,
            PixelFormat::Gray8,
            values.to_vec(),
        )
        .unwrap()
    }

    #[test]
    fn a_field_is_coloured_within_one_level_of_its_exact_colour() {
        let values: Vec<f32> = (0..1000)
            .map(|i| (i as f32 * 0.731).sin() * 40.0 + 3.0)
            .collect();
        let mut bytes = Vec::new();
        for v in &values {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        bytes.extend_from_slice(&f32::NAN.to_le_bytes());
        let image = Image::from_vec(1001, 1, PixelFormat::Gray32F, bytes).unwrap();
        let mut o = RasterOverlay::new(image.clone(), RasterKind::Field, ColorMap::heat());
        o.opacity = 1.0;
        let range = o.effective_range(&image);
        let coloured = o.colorize().unwrap();
        for (i, v) in values.iter().enumerate() {
            let exact = o.color_of(f64::from(*v), range);
            let shown = &coloured.data()[i * 4..i * 4 + 4];
            for c in 0..4 {
                assert!(
                    (i16::from(shown[c]) - i16::from(exact[c])).abs() <= 1,
                    "{v}: {shown:?} {exact:?}"
                );
            }
        }
        // No value: transparent.
        assert_eq!(&coloured.data()[4000..4004], &[0, 0, 0, 0]);
    }

    #[test]
    fn colours_parse() {
        assert_eq!(parse_color("#f00").unwrap(), [255, 0, 0, 255]);
        assert_eq!(parse_color("#00ff0080").unwrap(), [0, 255, 0, 128]);
        assert_eq!(parse_color("orange").unwrap(), [255, 165, 0, 255]);
        assert!(parse_color("#12").is_err());
        assert!(parse_color("nope").is_err());
    }

    #[test]
    fn a_mask_is_coloured_where_it_is_set_and_transparent_elsewhere() {
        let mut o = RasterOverlay::new(
            gray(&[0, 255, 7, 0], 2),
            RasterKind::Mask,
            ColorMap::Single {
                color: [255, 0, 0, 255],
            },
        );
        o.opacity = 0.5;
        assert!(o.problem().is_none());
        let c = o.colorize().unwrap();
        assert_eq!(c.format(), PixelFormat::Rgba8);
        assert_eq!(&c.data()[..8], &[0, 0, 0, 0, 255, 0, 0, 128]);
        assert_eq!(&c.data()[8..12], &[255, 0, 0, 128]);
        // The values stay what they were.
        assert_eq!(o.image.as_ref().unwrap().data(), &[0, 255, 7, 0]);
        // A mask never interpolates.
        o.interpolation = RasterInterpolation::Bilinear;
        assert!(o.problem().unwrap().contains("never interpolated"));
    }

    #[test]
    fn categories_take_their_palette_colour_and_unlisted_values_none() {
        let palette = ColorMap::Palette {
            entries: vec![
                PaletteEntry {
                    value: 1,
                    color: [0, 0, 255, 255],
                    name: "a".into(),
                },
                PaletteEntry {
                    value: 2,
                    color: [0, 255, 0, 255],
                    name: "b".into(),
                },
            ],
            other: None,
        };
        let mut o = RasterOverlay::new(gray(&[1, 2, 3, 0], 4), RasterKind::Categories, palette);
        o.opacity = 1.0;
        let c = o.colorize().unwrap();
        assert_eq!(
            c.data(),
            &[0, 0, 255, 255, 0, 255, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0]
        );
    }

    #[test]
    fn a_field_keeps_its_values_and_is_coloured_over_its_range() {
        let data: Vec<u8> = [0.0f32, 0.5, 1.0, f32::NAN]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let field = Image::from_vec(4, 1, PixelFormat::Gray32F, data).unwrap();
        let mut o = RasterOverlay::new(field.clone(), RasterKind::Field, ColorMap::gray());
        o.opacity = 1.0;
        o.interpolation = RasterInterpolation::Bilinear;
        assert!(o.problem().is_none());
        assert_eq!(o.effective_range(&field), Some([0.0, 1.0]));
        let c = o.colorize().unwrap();
        assert_eq!(
            c.data(),
            &[
                0, 0, 0, 255, 128, 128, 128, 255, 255, 255, 255, 255, 0, 0, 0, 0
            ]
        );
        assert_eq!(RasterOverlay::value_at(&field, 1, 0), Some(0.5));
        // A given range: values beyond it take the end colours.
        o.range = Some([0.0, 0.5]);
        let c = o.colorize().unwrap();
        assert_eq!(&c.data()[8..12], &[255, 255, 255, 255]);
        o.range = Some([1.0, 1.0]);
        assert!(o.problem().is_some());
        // A diverging map is white at the middle.
        o.range = None;
        o.color_map = ColorMap::diverging();
        assert_eq!(&o.colorize().unwrap().data()[4..8], &[247, 247, 247, 255]);
    }
}
