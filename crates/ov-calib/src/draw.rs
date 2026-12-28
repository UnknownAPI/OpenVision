//! Drawing targets: as a vector file for a printer, as an image, and as a
//! camera with a known lens would see one (for tests and demonstrations,
//! where the truth is known).
//!
//! A drawing has the nominal size. What a printer, paper and mounting make
//! of it is only known after measuring it.

use ov_core::{CancellationToken, Image, NodeError, PixelFormat};

use crate::camera::{Camera, Pose3d};
use crate::dictionaries::{CODES_4X4, CODES_5X5, CODES_6X6};
use crate::gray::Gray;
use crate::solve::Random;
use crate::target::{Target, TargetKind};

/// A set of square markers: `bits` × `bits` cells within a black border of
/// one cell.
#[derive(Clone, Copy, Debug)]
pub struct Dictionary {
    pub name: &'static str,
    pub bits: usize,
    pub codes: &'static [u64],
    /// Wrong cells that can still be corrected.
    pub correctable: u32,
}

/// The dictionaries targets can name.
pub const DICTIONARIES: [Dictionary; 6] = [
    Dictionary {
        name: "DICT_4X4_50",
        bits: 4,
        codes: CODES_4X4.split_at(50).0,
        correctable: 1,
    },
    Dictionary {
        name: "DICT_4X4_100",
        bits: 4,
        codes: CODES_4X4.split_at(100).0,
        correctable: 1,
    },
    Dictionary {
        name: "DICT_4X4_250",
        bits: 4,
        codes: &CODES_4X4,
        correctable: 1,
    },
    Dictionary {
        name: "DICT_5X5_100",
        bits: 5,
        codes: CODES_5X5.split_at(100).0,
        correctable: 3,
    },
    Dictionary {
        name: "DICT_5X5_250",
        bits: 5,
        codes: &CODES_5X5,
        correctable: 2,
    },
    Dictionary {
        name: "DICT_6X6_250",
        bits: 6,
        codes: &CODES_6X6,
        correctable: 5,
    },
];

impl Dictionary {
    pub fn named(name: &str) -> Option<&'static Dictionary> {
        DICTIONARIES.iter().find(|d| d.name == name)
    }
    /// Whether the cell (row, column) of marker `id` is white.
    pub fn white(&self, id: usize, row: usize, column: usize) -> bool {
        let n = self.bits;
        self.codes[id] >> (n * n - 1 - (row * n + column)) & 1 == 1
    }
    /// The marker and the quarter turns it was read with: reading `code`
    /// row after row in a frame turned by `turns` quarter turns from x to
    /// y against the marker's own.
    pub fn identify(&self, code: u64) -> Option<(usize, u8, u32)> {
        let n = self.bits;
        let mut best: Option<(usize, u8, u32)> = None;
        let mut turned = code;
        for turns in 0..4u8 {
            for (id, c) in self.codes.iter().enumerate() {
                let wrong = (turned ^ c).count_ones();
                if wrong <= self.correctable && best.is_none_or(|b| wrong < b.2) {
                    best = Some((id, turns, wrong));
                }
            }
            // The next reading of the same cells, its x axis the old y.
            let mut next = 0u64;
            for r in 0..n {
                for c in 0..n {
                    // Cell (r, c) of the new frame lies at row c, column
                    // n−1−r of the old.
                    let bit = turned >> (n * n - 1 - (c * n + (n - 1 - r))) & 1;
                    next = next << 1 | bit;
                }
            }
            turned = next;
        }
        best
    }
}

/// What is printed, as a function of the position on the target.
pub(crate) struct Pattern<'a> {
    target: &'a Target,
    spacing: f64,
    size: f64,
    markers: Option<&'static Dictionary>,
}

impl<'a> Pattern<'a> {
    pub fn of(target: &'a Target) -> Result<Self, NodeError> {
        let bad = |m: String| NodeError::invalid_input(m).with_code("target-not-drawable");
        target.check().map_err(bad)?;
        let units = |l: &Option<crate::record::Length>| {
            l.as_ref().map(|l| l.in_units_of(&target.unit)).transpose()
        };
        let spacing = units(&target.spacing).map_err(bad)?.unwrap_or(0.0);
        let size = units(&target.feature_size).map_err(bad)?.unwrap_or(0.0);
        let mut markers = None;
        match target.kind {
            TargetKind::Custom => {
                return Err(bad(
                    "a custom target is drawn by the extension that defines it".into(),
                ));
            }
            TargetKind::Points if size <= 0.0 => {
                return Err(bad(
                    "free points need a feature size: the diameter of the discs to draw".into(),
                ));
            }
            TargetKind::CircleGrid | TargetKind::AsymmetricCircleGrid
                if size <= 0.0
                    || size
                        >= spacing
                            * if target.kind == TargetKind::CircleGrid {
                                1.0
                            } else {
                                1.4
                            } =>
            {
                return Err(bad(format!(
                    "discs of diameter {size} do not fit a grid of spacing {spacing}"
                )));
            }
            TargetKind::Charuco => {
                let d = Dictionary::named(&target.dictionary).ok_or_else(|| {
                    bad(format!(
                        "`{}` is not a known marker dictionary",
                        target.dictionary
                    ))
                })?;
                let count = ((target.columns + 1) * (target.rows + 1)) / 2;
                if count as usize > d.codes.len() {
                    return Err(bad(format!(
                        "the board needs {count} markers, {} has {}",
                        d.name,
                        d.codes.len()
                    )));
                }
                if !(size > 0.0 && size < spacing) {
                    return Err(bad("the marker must be smaller than its square".into()));
                }
                markers = Some(d);
            }
            _ => {}
        }
        Ok(Self {
            target,
            spacing,
            size,
            markers,
        })
    }

    /// The corners of what is printed.
    pub fn extent(&self) -> [[f64; 2]; 2] {
        if matches!(
            self.target.kind,
            TargetKind::Checkerboard | TargetKind::Charuco
        ) {
            let s = self.spacing;
            return [
                [-s, -s],
                [self.target.columns as f64 * s, self.target.rows as f64 * s],
            ];
        }
        let r = 0.5 * self.size;
        let mut e = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
        for p in &self.target.points.xy {
            for k in 0..2 {
                e[0][k] = e[0][k].min(p[k] - r);
                e[1][k] = e[1][k].max(p[k] + r);
            }
        }
        e
    }

    /// The marker in the light square (column, row) counted from the top
    /// left one.
    fn marker(&self, column: i64, row: i64) -> usize {
        // Light squares are numbered row after row; the top left is dark.
        let per_two = self.target.columns + 1;
        let before = (row / 2) * per_two + if row % 2 == 1 { per_two / 2 } else { 0 };
        (before + column / 2) as usize
    }

    pub fn is_dark(&self, p: [f64; 2]) -> bool {
        match self.target.kind {
            TargetKind::Checkerboard | TargetKind::Charuco => {
                let s = self.spacing;
                let (x, y) = (p[0] / s + 1.0, p[1] / s + 1.0);
                let (c, r) = (x.floor(), y.floor());
                let (columns, rows) = (self.target.columns + 1, self.target.rows + 1);
                if c < 0.0 || r < 0.0 || c >= columns as f64 || r >= rows as f64 {
                    return false;
                }
                let (ci, ri) = (c as i64, r as i64);
                if (ci + ri) % 2 == 0 {
                    return true;
                }
                let Some(d) = self.markers else {
                    return false;
                };
                let n = d.bits as f64 + 2.0;
                let inner = |v: f64| ((v - 0.5) * s / self.size + 0.5) * n;
                let (mx, my) = (inner(x - c).floor(), inner(y - r).floor());
                if mx < 0.0 || my < 0.0 || mx >= n || my >= n {
                    return false;
                }
                if mx == 0.0 || my == 0.0 || mx == n - 1.0 || my == n - 1.0 {
                    return true;
                }
                !d.white(self.marker(ci, ri), my as usize - 1, mx as usize - 1)
            }
            TargetKind::CircleGrid | TargetKind::AsymmetricCircleGrid => {
                let (s, r) = (self.spacing, 0.5 * self.size);
                let row = (p[1] / s).round();
                // A disc can reach over the line between two rows.
                [row - 1.0, row, row + 1.0].iter().any(|row| {
                    if *row < 0.0 || *row >= self.target.rows as f64 {
                        return false;
                    }
                    let (step, shift) = if self.target.kind == TargetKind::CircleGrid {
                        (s, 0.0)
                    } else {
                        (2.0 * s, s * (row % 2.0))
                    };
                    let c = ((p[0] - shift) / step).round();
                    c >= 0.0
                        && c < self.target.columns as f64
                        && (p[0] - shift - c * step).hypot(p[1] - row * s) <= r
                })
            }
            TargetKind::Points | TargetKind::Custom => {
                let r = 0.5 * self.size;
                self.target
                    .points
                    .xy
                    .iter()
                    .any(|q| (p[0] - q[0]).hypot(p[1] - q[1]) <= r)
            }
        }
    }
}

/// A grid target with nominal coordinates and everything needed to draw it.
pub fn printable(
    id: &str,
    kind: TargetKind,
    columns: i64,
    rows: i64,
    spacing: crate::record::Length,
    feature_size: Option<crate::record::Length>,
    dictionary: &str,
) -> Result<Target, NodeError> {
    let mut t = Target::grid(id, kind, columns, rows, spacing)
        .map_err(|e| NodeError::invalid_input(e).with_code("invalid-target"))?;
    t.feature_size = feature_size;
    t.dictionary = dictionary.to_owned();
    t.source = "generated: nominal dimensions, not measured".into();
    Pattern::of(&t)?;
    Ok(t)
}

/// An SVG drawing in millimetres with a white margin. Prints at its true
/// size when the printer does not scale it.
pub fn svg(target: &Target, margin: f64) -> Result<String, NodeError> {
    let pattern = Pattern::of(target)?;
    let mm = target
        .unit
        .metres()
        .map_err(|e| NodeError::invalid_input(e).with_code("invalid-target"))?
        * 1000.0;
    let [lo, hi] = pattern.extent();
    let (w, h) = (
        (hi[0] - lo[0]) * mm + 2.0 * margin,
        (hi[1] - lo[1]) * mm + 2.0 * margin,
    );
    if !(margin >= 0.0 && w.is_finite() && h.is_finite() && w < 1e5 && h < 1e5) {
        return Err(
            NodeError::invalid_input(format!("the drawing would be {w} × {h} mm"))
                .with_code("target-not-drawable"),
        );
    }
    let x = |v: f64| round((v - lo[0]) * mm + margin);
    let y = |v: f64| round((v - lo[1]) * mm + margin);
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{0}mm\" height=\"{1}mm\" \
         viewBox=\"0 0 {0} {1}\" shape-rendering=\"crispEdges\">\n<title>{2}</title>\n\
         <desc>Nominal dimensions. Print without scaling and measure the result.</desc>\n\
         <rect width=\"{0}\" height=\"{1}\" fill=\"#fff\"/>\n<g fill=\"#000\">\n",
        round(w),
        round(h),
        escape(&target.reference()),
    );
    let s = pattern.spacing;
    match target.kind {
        TargetKind::Checkerboard | TargetKind::Charuco => {
            let mut rect = |a: f64, b: f64, side: f64| {
                out += &format!(
                    "<rect x=\"{}\" y=\"{}\" width=\"{2}\" height=\"{2}\"/>\n",
                    x(a),
                    y(b),
                    round(side * mm)
                );
            };
            for r in 0..=target.rows {
                for c in 0..=target.columns {
                    let (a, b) = ((c - 1) as f64 * s, (r - 1) as f64 * s);
                    if (c + r) % 2 == 0 {
                        rect(a, b, s);
                    } else if let Some(d) = pattern.markers {
                        let n = d.bits + 2;
                        let cell = pattern.size / n as f64;
                        let inset = 0.5 * (s - pattern.size);
                        let id = pattern.marker(c, r);
                        for i in 0..n {
                            for j in 0..n {
                                let border = i == 0 || j == 0 || i == n - 1 || j == n - 1;
                                if border || !d.white(id, i - 1, j - 1) {
                                    rect(
                                        a + inset + j as f64 * cell,
                                        b + inset + i as f64 * cell,
                                        cell,
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
        _ => {
            for p in &target.points.xy {
                out += &format!(
                    "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" shape-rendering=\"auto\"/>\n",
                    x(p[0]),
                    y(p[1]),
                    round(0.5 * pattern.size * mm)
                );
            }
        }
    }
    out += "</g>\n</svg>\n";
    Ok(out)
}

/// Ten nanometres are enough for a printer.
fn round(v: f64) -> f64 {
    (v * 1e5).round() / 1e5
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// How a simulated camera records a target.
#[derive(Clone, Copy, Debug)]
pub struct Exposure {
    /// Grey of the dark and light parts, 0 to 1.
    pub dark: f64,
    pub light: f64,
    /// How much darker the right border is lit than the left, 0 to 1.
    pub falloff: f64,
    /// Deviation of a Gaussian blur and of the noise: pixels, and shares of
    /// the full range.
    pub blur: f64,
    pub noise: f64,
    pub seed: u64,
}

impl Default for Exposure {
    fn default() -> Self {
        Self {
            dark: 0.1,
            light: 0.9,
            falloff: 0.0,
            blur: 0.7,
            noise: 0.0,
            seed: 1,
        }
    }
}

/// Samples in a pixel. They lie on a low-discrepancy sequence (Roberts'
/// R2): on a regular grid an edge along the pixels would jump by a whole
/// step of the grid.
const SAMPLES: usize = 64;

/// How light a pattern is at a position, with the sheet it is printed on
/// and the ground around.
fn sheet<'a>(
    pattern: &'a Pattern<'_>,
    exposure: &'a Exposure,
    margin: f64,
) -> impl Fn([f64; 2]) -> f64 + 'a {
    let [lo, hi] = pattern.extent();
    move |p| {
        if (0..2).any(|k| p[k] <= lo[k] - margin || p[k] >= hi[k] + margin) {
            0.5 * (exposure.dark + exposure.light)
        } else if pattern.is_dark(p) {
            exposure.dark
        } else {
            exposure.light
        }
    }
}

/// A flat scene as `position of a pixel → position on it` shows it, the
/// light averaged over each pixel.
fn expose(
    surface: &dyn Fn([f64; 2]) -> f64,
    size: [u32; 2],
    exposure: &Exposure,
    at: &dyn Fn([f64; 2]) -> Option<[f64; 2]>,
    cancel: &CancellationToken,
) -> Result<Image, NodeError> {
    let (w, h) = (size[0] as usize, size[1] as usize);
    // Positions at the pixels' corners; between them they are linear to
    // far below a sample.
    let row =
        |y: usize| -> Vec<Option<[f64; 2]>> { (0..=w).map(|x| at([x as f64, y as f64])).collect() };
    let mut above = row(0);
    let mut v = Vec::with_capacity(w * h);
    let samples: [[f64; 2]; SAMPLES] = std::array::from_fn(|i| {
        let i = i as f64 + 0.5;
        [
            (i * 0.754_877_666_246_692_7).fract(),
            (i * 0.569_840_290_998_053_2).fract(),
        ]
    });
    let ground = 0.5 * (exposure.dark + exposure.light);
    for y in 0..h {
        if cancel.is_cancelled() {
            return Err(NodeError::cancelled());
        }
        let below = row(y + 1);
        for x in 0..w {
            let corners = (above[x], above[x + 1], below[x], below[x + 1]);
            let (Some(a), Some(b), Some(c), Some(d)) = corners else {
                v.push(ground as f32);
                continue;
            };
            let mut sum = 0.0;
            for [s, t] in &samples {
                let p = [0, 1].map(|k| {
                    (a[k] * (1.0 - s) + b[k] * s) * (1.0 - t) + (c[k] * (1.0 - s) + d[k] * s) * t
                });
                sum += surface(p);
            }
            let lit = 1.0 - exposure.falloff * (x as f64 + 0.5) / w as f64;
            v.push((sum * lit / SAMPLES as f64) as f32);
        }
        above = below;
    }
    let blurred = Gray::new(w, h, v).blurred(exposure.blur);
    let mut random = Random::new(exposure.seed);
    let data = blurred
        .v
        .iter()
        .map(|p| {
            let noise = if exposure.noise > 0.0 {
                exposure.noise * random.normal()
            } else {
                0.0
            };
            ((f64::from(*p) + noise).clamp(0.0, 1.0) * 255.0).round() as u8
        })
        .collect();
    Image::from_vec(size[0], size[1], PixelFormat::Gray8, data)
        .map_err(|e| NodeError::invalid_input(e.to_string()))
}

/// The target as an image, `resolution` pixels per millimetre, with a
/// margin in millimetres.
pub fn image(
    target: &Target,
    resolution: f64,
    margin: f64,
    cancel: &CancellationToken,
) -> Result<Image, NodeError> {
    let pattern = Pattern::of(target)?;
    let mm = target
        .unit
        .metres()
        .map_err(|e| NodeError::invalid_input(e).with_code("invalid-target"))?
        * 1000.0;
    let scale = resolution * mm;
    let [lo, hi] = pattern.extent();
    let m = margin / mm;
    let size = [0, 1].map(|k| ((hi[k] - lo[k] + 2.0 * m) * scale).round());
    if !(resolution > 0.0 && margin >= 0.0 && size.iter().all(|s| (1.0..=20_000.0).contains(s))) {
        return Err(NodeError::invalid_input(format!(
            "the image would have {} × {} pixels",
            size[0], size[1]
        ))
        .with_code("target-not-drawable"));
    }
    let plain = Exposure {
        dark: 0.0,
        light: 1.0,
        blur: 0.0,
        ..Exposure::default()
    };
    expose(
        &sheet(&pattern, &plain, f64::INFINITY),
        size.map(|s| s as u32),
        &plain,
        &|p| Some([p[0] / scale + lo[0] - m, p[1] / scale + lo[1] - m]),
        cancel,
    )
}

/// What a camera sees of a target at a pose (`target` to `camera`).
pub fn simulate(
    target: &Target,
    camera: &Camera,
    pose: &Pose3d,
    exposure: &Exposure,
    cancel: &CancellationToken,
) -> Result<Image, NodeError> {
    let bad = |m: String| NodeError::invalid_input(m);
    let pattern = Pattern::of(target)?;
    if pose.unit.metres() != target.unit.metres() {
        return Err(bad("the pose and the target have different units".into()));
    }
    let margin = pattern.spacing.max(pattern.size);
    simulate_surface(
        &sheet(&pattern, exposure, margin),
        camera,
        pose,
        exposure,
        cancel,
    )
}

/// What a camera sees of a flat scene: `surface` gives how light it is, 0
/// to 1, at a position of the pose's plane.
pub fn simulate_surface(
    surface: &dyn Fn([f64; 2]) -> f64,
    camera: &Camera,
    pose: &Pose3d,
    exposure: &Exposure,
    cancel: &CancellationToken,
) -> Result<Image, NodeError> {
    let bad = |m: String| NodeError::invalid_input(m);
    camera.check().map_err(bad)?;
    pose.check().map_err(bad)?;
    let size = [camera.image_width, camera.image_height].map(|v| u32::try_from(v).unwrap_or(0));
    if u64::from(size[0]) * u64::from(size[1]) > 1 << 26 {
        return Err(bad("a simulated image has at most 64 megapixels".into()));
    }
    let back = pose.inverse();
    let undo = camera.inverter();
    let (r, eye) = (back.r(), back.t());
    let at = |p: [f64; 2]| {
        let q = undo(camera.normalise(p)).ok()?;
        let d = r * nalgebra::Vector3::new(q[0], q[1], 1.0);
        let t = -eye[2] / d[2];
        (t > 0.0).then_some([eye[0] + t * d[0], eye[1] + t * d[1]])
    };
    expose(surface, size, exposure, &at, cancel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::Length;

    #[test]
    fn markers_are_identified_in_any_orientation() {
        for d in DICTIONARIES {
            for id in [0, 17, d.codes.len() - 1] {
                let mut code = 0u64;
                for r in 0..d.bits {
                    for c in 0..d.bits {
                        code = code << 1 | u64::from(d.white(id, r, c));
                    }
                }
                assert_eq!(code, d.codes[id]);
                assert_eq!(d.identify(code), Some((id, 0, 0)), "{}", d.name);
                assert_eq!(d.identify(code ^ 4).unwrap().0, id, "one wrong cell");
            }
        }
        // Cells read in a frame turned back by a quarter: turning it by one
        // gives the marker's own.
        let d = Dictionary::named("DICT_4X4_50").unwrap();
        let n = 4;
        let mut read = 0u64;
        for r in 0..n {
            for c in 0..n {
                // New (r, c) came from row c, column n−1−r: undo that.
                read = read << 1 | u64::from(d.white(3, n - 1 - c, r));
            }
        }
        assert_eq!(d.identify(read), Some((3, 1, 0)));
        assert_eq!(d.identify(0), None);
    }

    #[test]
    fn a_drawing_has_the_nominal_size() {
        let t = printable(
            "cb",
            TargetKind::Checkerboard,
            7,
            5,
            Length::mm(10.0),
            None,
            "",
        )
        .unwrap();
        let s = svg(&t, 10.0).unwrap();
        assert!(s.contains("width=\"100mm\" height=\"80mm\""), "{s}");
        assert_eq!(s.matches("<rect x=").count(), 24);
        let i = image(&t, 2.0, 10.0, &CancellationToken::new()).unwrap();
        assert_eq!((i.width(), i.height()), (200, 160));
        // The dark top left square, its light neighbour, the margin.
        assert_eq!(i.scalar_at(25, 25), Some(0.0));
        assert_eq!(i.scalar_at(45, 25), Some(255.0));
        assert_eq!(i.scalar_at(5, 5), Some(255.0));
    }

    #[test]
    fn boards_that_cannot_be_drawn_are_refused() {
        let make = |kind, size: Option<f64>, dictionary| {
            printable(
                "x",
                kind,
                7,
                5,
                Length::mm(10.0),
                size.map(Length::mm),
                dictionary,
            )
        };
        assert!(make(TargetKind::CircleGrid, Some(12.0), "").is_err());
        assert!(make(TargetKind::CircleGrid, None, "").is_err());
        assert!(make(TargetKind::Charuco, Some(7.0), "DICT_9X9").is_err());
        assert!(make(TargetKind::Charuco, Some(10.0), "DICT_4X4_50").is_err());
        assert!(make(TargetKind::Charuco, Some(7.0), "DICT_4X4_50").is_ok());
        assert!(make(TargetKind::AsymmetricCircleGrid, Some(8.0), "").is_ok());
    }
}
