//! Edge (gradient-orientation) matching: `std.pattern.find_shape`.
//!
//! A pattern model's template is reduced to a sparse set of edge features:
//! points on its strongest edges with the direction of the gradient there,
//! in the model's frame, at every level of a pyramid. A pose is scored by
//! comparing each feature's direction, turned with the pose, with the
//! direction of the image gradient where the feature lands:
//!
//! - `same` polarity: the mean of cos(angle between them), so a dark-on-light
//!   edge does not match a light-on-dark one;
//! - `any` polarity: the mean of |cos|, so contrast reversal still matches.
//!
//! An image gradient below Minimum Contrast counts 0: a missing (occluded)
//! edge lowers the score by its share and nothing else, uneven
//! illumination and reduced contrast change magnitudes, not directions,
//! and random clutter averages near 0 for `same` polarity. The score is
//! not a probability. How many features agree (`coverage`) is reported
//! separately as evidence.
//!
//! The search is coarse to fine: every translation, angle and scale on the
//! coarsest level (bounded by Maximum Poses, cancellation checked per row
//! of translations), with an exact early exit when a pose can no longer
//! reach the threshold; then each candidate is refined level by level in a
//! small neighbourhood, and on the full image to subpixel position and a
//! fraction of the angle step by parabolas over bilinear samples.
//! Features rotate and scale analytically: no template is resampled.

use std::f64::consts::PI;
use std::sync::{Arc, OnceLock};

use ov_core::{
    Affine2, EnumVariant, ExecContext, FieldDefinition, FieldId, Image, InputDefinition,
    KeyBuilder, Literal, Memo, NodeDefinition, NodeError, NodeTypeId, OutputDefinition, Overlay,
    OverlayDefinition, PixelFormat, PortId, Registrar, RegistryError, Shape, Type, TypeDefinition,
    TypeId, Value, VariantId, content_key, core_types, stateless,
};

use crate::frames::TRANSFORM;
use crate::geometry::{POINT, RECTANGLE};
use crate::pattern::{MATCH, MODEL, f, field, number, optional, text};
use crate::quantities::degrees_value;

pub const EVIDENCE: TypeId = TypeId::from_static("std.shape_evidence");
pub const OUTCOME: TypeId = TypeId::from_static("std.match_outcome");
pub const POLARITY: TypeId = TypeId::from_static("std.edge_polarity");

const NODE: &str = "Find Shape";
const CATEGORY: &str = "Pattern";
/// A feature counts as supporting a match when its alignment is at least
/// this (cos 30°).
const SUPPORT: f64 = 0.866;
/// Most hypotheses kept from the coarsest level.
const MAX_CANDIDATES: usize = 64;
/// Fewest features a level may have to be searched.
const MIN_FEATURES: usize = 8;

// ---------------------------------------------------------------- planes

/// A float image: row-major, `w × h`.
#[derive(Clone)]
struct Plane {
    w: usize,
    h: usize,
    v: Vec<f32>,
}

impl Plane {
    fn of(image: &Image) -> Plane {
        let (w, h) = (image.width() as usize, image.height() as usize);
        let mut v = Vec::with_capacity(w * h);
        for y in 0..h {
            v.extend(image.row(y)[..w].iter().map(|&p| f32::from(p)));
        }
        Plane { w, h, v }
    }

    fn filled(w: usize, h: usize, value: f32) -> Plane {
        Plane {
            w,
            h,
            v: vec![value; w * h],
        }
    }

    /// Half size, each pixel the mean of a 2 × 2 block.
    fn half(&self) -> Plane {
        let (w, h) = (self.w / 2, self.h / 2);
        let mut v = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let at = |dx: usize, dy: usize| self.v[(2 * y + dy) * self.w + 2 * x + dx];
                v.push((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) * 0.25);
            }
        }
        Plane { w, h, v }
    }
}

/// Gradients of a plane (Sobel / 8, so a step of height h gives h / 2 at
/// the edge); 0 on the border.
struct Gradient {
    w: usize,
    h: usize,
    gx: Vec<f32>,
    gy: Vec<f32>,
}

impl Gradient {
    fn of(p: &Plane) -> Gradient {
        let (w, h) = (p.w, p.h);
        let mut gx = vec![0.0; w * h];
        let mut gy = vec![0.0; w * h];
        for y in 1..h.saturating_sub(1) {
            for x in 1..w.saturating_sub(1) {
                let at = |dx: isize, dy: isize| {
                    p.v[(y as isize + dy) as usize * w + (x as isize + dx) as usize]
                };
                let sx = (at(1, -1) + 2.0 * at(1, 0) + at(1, 1))
                    - (at(-1, -1) + 2.0 * at(-1, 0) + at(-1, 1));
                let sy = (at(-1, 1) + 2.0 * at(0, 1) + at(1, 1))
                    - (at(-1, -1) + 2.0 * at(0, -1) + at(1, -1));
                gx[y * w + x] = sx / 8.0;
                gy[y * w + x] = sy / 8.0;
            }
        }
        Gradient { w, h, gx, gy }
    }

    fn magnitude(&self, i: usize) -> f32 {
        self.gx[i].hypot(self.gy[i])
    }

    /// The gradient interpolated bilinearly between pixel centres;
    /// (0, 0) outside.
    fn bilinear(&self, u: f64, v: f64) -> (f32, f32) {
        let (x, y) = (u - 0.5, v - 0.5);
        if x < 0.0 || y < 0.0 {
            return (0.0, 0.0);
        }
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        if x0 + 1 >= self.w || y0 + 1 >= self.h {
            return (0.0, 0.0);
        }
        let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
        let mix = |a: &[f32]| {
            let i = y0 * self.w + x0;
            let top = a[i] * (1.0 - fx) + a[i + 1] * fx;
            let bottom = a[i + self.w] * (1.0 - fx) + a[i + self.w + 1] * fx;
            top * (1.0 - fy) + bottom * fy
        };
        (mix(&self.gx), mix(&self.gy))
    }
}

/// Sobel / 8 at (x, y) of a sampled image (1 ≤ x < w − 1, same for y).
fn sobel(at: &impl Fn(usize, usize) -> f32, x: usize, y: usize) -> (f32, f32) {
    let sx = (at(x + 1, y - 1) + 2.0 * at(x + 1, y) + at(x + 1, y + 1))
        - (at(x - 1, y - 1) + 2.0 * at(x - 1, y) + at(x - 1, y + 1));
    let sy = (at(x - 1, y + 1) + 2.0 * at(x, y + 1) + at(x + 1, y + 1))
        - (at(x - 1, y - 1) + 2.0 * at(x, y - 1) + at(x + 1, y - 1));
    (sx / 8.0, sy / 8.0)
}

/// Fixed-point scale of stored directions.
const UNIT: f32 = 32767.0;

/// The unit gradient direction at a pixel that is not on the border, in fixed
/// point; (0, 0) where the contrast is below the minimum.
fn direction(
    at: &impl Fn(usize, usize) -> f32,
    x: usize,
    y: usize,
    min_magnitude: f32,
) -> (i16, i16) {
    let (gx, gy) = sobel(at, x, y);
    let m = gx.hypot(gy);
    if m >= min_magnitude && m > 0.0 {
        (
            (gx / m * UNIT).round() as i16,
            (gy / m * UNIT).round() as i16,
        )
    } else {
        (0, 0)
    }
}

/// What a level is computed from.
enum Source<'a> {
    Image(&'a Pixels<'a>),
    Plane(Plane),
}

impl Source<'_> {
    fn direction(&self, x: usize, y: usize, min_magnitude: f32) -> (i16, i16) {
        match self {
            Source::Image(pixels) => direction(&pixels.at(), x, y, min_magnitude),
            Source::Plane(plane) => {
                direction(&|x, y| plane.v[y * plane.w + x], x, y, min_magnitude)
            }
        }
    }
}

/// Edge length of the squares directions are computed in.
const TILE: usize = 32;

type Tile = Box<[(i16, i16)]>;

/// The image at one level: unit gradient directions where the contrast is
/// at least the minimum, (0, 0) elsewhere. Below the coarsest level only the
/// surroundings of a few hypotheses are looked at, so directions are computed
/// where they are first asked for and kept.
struct Directions<'a> {
    w: usize,
    h: usize,
    source: Source<'a>,
    min_magnitude: f32,
    tiles: Vec<OnceLock<Tile>>,
}

impl<'a> Directions<'a> {
    fn new(source: Source<'a>, min_magnitude: f32) -> Self {
        let (w, h) = match &source {
            Source::Image(pixels) => (pixels.w, pixels.h),
            Source::Plane(plane) => (plane.w, plane.h),
        };
        let count = w.div_ceil(TILE) * h.div_ceil(TILE);
        Directions {
            w,
            h,
            source,
            min_magnitude,
            tiles: (0..count).map(|_| OnceLock::new()).collect(),
        }
    }

    /// The direction at a pixel without keeping it; 0 on the border.
    fn compute(&self, x: usize, y: usize) -> (i16, i16) {
        if x == 0 || y == 0 || x + 1 >= self.w || y + 1 >= self.h {
            return (0, 0);
        }
        self.source.direction(x, y, self.min_magnitude)
    }

    /// The direction at a pixel of the image.
    fn pixel(&self, x: usize, y: usize) -> (i16, i16) {
        let (tx, ty) = (x / TILE, y / TILE);
        let tile = self.tiles[ty * self.w.div_ceil(TILE) + tx].get_or_init(|| {
            (0..TILE * TILE)
                .map(|i| {
                    let (x, y) = (tx * TILE + i % TILE, ty * TILE + i / TILE);
                    self.compute(x, y)
                })
                .collect()
        });
        tile[y % TILE * TILE + x % TILE]
    }

    /// The direction at the pixel containing (u, v) (continuous
    /// coordinates, pixel i covers [i, i + 1)); (0, 0) outside.
    fn nearest(&self, u: f64, v: f64) -> (f32, f32) {
        if u < 0.0 || v < 0.0 {
            return (0.0, 0.0);
        }
        let (x, y) = (u as usize, v as usize);
        if x >= self.w || y >= self.h {
            return (0.0, 0.0);
        }
        let (nx, ny) = self.pixel(x, y);
        (f32::from(nx) / UNIT, f32::from(ny) / UNIT)
    }

    /// The direction interpolated bilinearly between pixel centres.
    fn bilinear(&self, u: f64, v: f64) -> (f32, f32) {
        let (x, y) = (u - 0.5, v - 0.5);
        if x < 0.0 || y < 0.0 {
            return self.nearest(u, v);
        }
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        if x0 + 1 >= self.w || y0 + 1 >= self.h {
            return self.nearest(u, v);
        }
        let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
        let corners = [
            self.pixel(x0, y0),
            self.pixel(x0 + 1, y0),
            self.pixel(x0, y0 + 1),
            self.pixel(x0 + 1, y0 + 1),
        ];
        let mix = |of: fn(&(i16, i16)) -> i16| {
            let v = |k: usize| f32::from(of(&corners[k]));
            let top = v(0) * (1.0 - fx) + v(1) * fx;
            let bottom = v(2) * (1.0 - fx) + v(3) * fx;
            (top * (1.0 - fy) + bottom * fy) / UNIT
        };
        (mix(|c| c.0), mix(|c| c.1))
    }
}

/// Where a feature of a turned model falls, seen from the centre of a pixel.
#[derive(Clone, Copy)]
struct Offset {
    /// How many pixels further in the [`Window`] it is.
    at: i32,
    dx: f64,
    dy: f64,
}

/// A model at one angle and scale, ready to be placed on every pixel.
struct Placed {
    angle: f64,
    scale: f64,
    features: Vec<Feature>,
    /// Absent when a feature falls so close to the boundary of two pixels
    /// that rounding decides, position by position, on which side it is.
    offsets: Option<Vec<Offset>>,
}

/// The directions around the positions searched at the coarsest level, with
/// enough zeros outside the image that no position has to be checked.
struct Window {
    /// The pixel of the image its first value is at.
    left: isize,
    top: isize,
    w: usize,
    values: Vec<[f32; 2]>,
}

impl Window {
    /// Every direction a model reaching `reach` pixels can meet from the
    /// pixels `xs` × `ys`.
    fn of(
        image: &Directions<'_>,
        xs: &std::ops::Range<usize>,
        ys: &std::ops::Range<usize>,
        reach: usize,
    ) -> Window {
        let (left, top) = (
            xs.start as isize - reach as isize,
            ys.start as isize - reach as isize,
        );
        let (w, h) = (xs.len() + 2 * reach, ys.len() + 2 * reach);
        let rows = ov_core::threads::in_parts(h, 16, 16, |rows| {
            let mut values = vec![[0.0f32; 2]; rows.len() * w];
            for (row, line) in rows.zip(values.chunks_exact_mut(w)) {
                let y = top + row as isize;
                if y < 0 || y >= image.h as isize {
                    continue;
                }
                // The part of the line that is inside the image.
                let first = (-left).clamp(0, w as isize) as usize;
                let last = (image.w as isize - left).clamp(0, w as isize) as usize;
                for (at, value) in line.iter_mut().enumerate().take(last).skip(first) {
                    let (nx, ny) = image.compute((left + at as isize) as usize, y as usize);
                    *value = [f32::from(nx) / UNIT, f32::from(ny) / UNIT];
                }
            }
            values
        });
        let values = match <[Vec<[f32; 2]>; 1]>::try_from(rows) {
            Ok([only]) => only,
            Err(rows) => rows.concat(),
        };
        Window {
            left,
            top,
            w,
            values,
        }
    }

    fn place(&self, features: Vec<Feature>, angle: f64, scale: f64) -> Placed {
        // Adding an offset to a position of up to 2^20 pixels rounds by less.
        const CLOSE: f64 = 1e-9;
        let whole = |offset: f64| {
            let shifted = 0.5 + offset;
            ((shifted - shifted.round()).abs() > CLOSE).then(|| shifted.floor() as i64)
        };
        let offsets = features
            .iter()
            .map(|f| {
                let at = whole(f.y)? * self.w as i64 + whole(f.x)?;
                Some(Offset {
                    at: i32::try_from(at).ok()?,
                    dx: f.dx,
                    dy: f.dy,
                })
            })
            .collect();
        Placed {
            angle,
            scale,
            features,
            offsets,
        }
    }

    /// [`score_at`] the centre of the pixel (u, v), with the same result to
    /// the last bit.
    fn score(
        &self,
        image: &Directions<'_>,
        placed: &Placed,
        (u, v): (usize, usize),
        polarity: Polarity,
        threshold: f64,
    ) -> Option<f64> {
        let Some(offsets) = &placed.offsets else {
            let (uc, vc) = (u as f64 + 0.5, v as f64 + 0.5);
            return score_at(image, &placed.features, uc, vc, polarity, threshold, false);
        };
        let here = (v as isize - self.top) * self.w as isize + (u as isize - self.left);
        let n = offsets.len() as f64;
        let needed = threshold * n;
        let mut left = n;
        let mut sum = 0.0;
        for offset in offsets {
            let [gx, gy] = self.values[(here + offset.at as isize) as usize];
            let dot = offset.dx * f64::from(gx) + offset.dy * f64::from(gy);
            sum += match polarity {
                Polarity::Same => dot,
                Polarity::Any => dot.abs(),
            };
            left -= 1.0;
            // Every feature left adds at most 1.
            if sum + left < needed {
                return None;
            }
        }
        Some(sum / n)
    }
}

/// The full-resolution image, for gradients where they are needed (the
/// subpixel fit) without storing them for every pixel.
struct Pixels<'a> {
    w: usize,
    h: usize,
    rows: Vec<&'a [u8]>,
}

impl<'a> Pixels<'a> {
    fn of(image: &'a Image) -> Pixels<'a> {
        let (w, h) = (image.width() as usize, image.height() as usize);
        Pixels {
            w,
            h,
            rows: (0..h).map(|y| image.row(y)).collect(),
        }
    }

    fn at(&self) -> impl Fn(usize, usize) -> f32 + '_ {
        |x, y| f32::from(self.rows[y][x])
    }

    /// The gradient interpolated bilinearly between pixel centres; (0, 0)
    /// outside or on the border.
    fn gradient(&self, u: f64, v: f64) -> (f32, f32) {
        let (x, y) = (u - 0.5, v - 0.5);
        if x < 1.0 || y < 1.0 {
            return (0.0, 0.0);
        }
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        if x0 + 2 >= self.w || y0 + 2 >= self.h {
            return (0.0, 0.0);
        }
        let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
        let at = self.at();
        let g = |dx: usize, dy: usize| sobel(&at, x0 + dx, y0 + dy);
        let (a, b, c, d) = (g(0, 0), g(1, 0), g(0, 1), g(1, 1));
        let mix = |a: f32, b: f32, c: f32, d: f32| {
            (a * (1.0 - fx) + b * fx) * (1.0 - fy) + (c * (1.0 - fx) + d * fx) * fy
        };
        (mix(a.0, b.0, c.0, d.0), mix(a.1, b.1, c.1, d.1))
    }

    /// Half size, each pixel the mean of a 2 × 2 block.
    fn half(&self) -> Plane {
        let (w, h) = (self.w / 2, self.h / 2);
        let mut v = Vec::with_capacity(w * h);
        for y in 0..h {
            let (top, bottom) = (self.rows[2 * y], self.rows[2 * y + 1]);
            for x in 0..w {
                let sum = u16::from(top[2 * x])
                    + u16::from(top[2 * x + 1])
                    + u16::from(bottom[2 * x])
                    + u16::from(bottom[2 * x + 1]);
                v.push(f32::from(sum) * 0.25);
            }
        }
        Plane { w, h, v }
    }
}

// --------------------------------------------------------------- features

/// An edge point of the model: position and unit gradient direction, in
/// the model's frame.
#[derive(Clone, Copy, Debug)]
struct Feature {
    x: f64,
    y: f64,
    dx: f64,
    dy: f64,
}

/// The features of one pyramid level; positions in model units.
struct Level {
    features: Vec<Feature>,
    /// The largest distance of a feature from the origin, in pixels of
    /// this level at scale 1.
    radius: f64,
}

/// Edge features of the template at one level: pixels inside the mask
/// (and its 3 × 3 neighbourhood), with at least `min_magnitude`, local
/// maxima across the edge, thinned to at most `max_features` by
/// increasing their spacing.
fn features(
    template: &Plane,
    mask: &Plane,
    to_model: &Affine2,
    factor: f64,
    min_magnitude: f32,
    max_features: usize,
) -> Level {
    let g = Gradient::of(template);
    let (w, h) = (g.w, g.h);
    let inside = |x: usize, y: usize| {
        (y.saturating_sub(1)..=(y + 1).min(h - 1)).all(|yy| {
            (x.saturating_sub(1)..=(x + 1).min(w - 1)).all(|xx| mask.v[yy * w + xx] >= 254.5)
        })
    };
    let mut candidates = Vec::new();
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let i = y * w + x;
            let m = g.magnitude(i);
            if m < min_magnitude || m <= 0.0 || !inside(x, y) {
                continue;
            }
            // Across the edge: the neighbour along the gradient, rounded to
            // one of the 8 directions, is not stronger.
            let (dx, dy) = (g.gx[i] / m, g.gy[i] / m);
            let (sx, sy) = (dx.round() as isize, dy.round() as isize);
            let along = |k: isize| {
                let (xx, yy) = (x as isize + k * sx, y as isize + k * sy);
                g.magnitude(yy as usize * w + xx as usize)
            };
            if along(1) > m || along(-1) > m {
                continue;
            }
            candidates.push((m, x, y));
        }
    }
    // Strongest first; ties in raster order, so the choice is
    // deterministic.
    candidates.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.2.cmp(&b.2)).then(a.1.cmp(&b.1)));
    let mut spacing = 1.5f64;
    let chosen = loop {
        if candidates.len() <= max_features {
            break candidates.iter().map(|&(_, x, y)| (x, y)).collect();
        }
        let mut chosen: Vec<(usize, usize)> = Vec::new();
        for &(_, x, y) in &candidates {
            let far = chosen.iter().all(|&(cx, cy)| {
                let (ddx, ddy) = (cx as f64 - x as f64, cy as f64 - y as f64);
                ddx * ddx + ddy * ddy >= spacing * spacing
            });
            if far {
                chosen.push((x, y));
                if chosen.len() > max_features {
                    break;
                }
            }
        }
        if chosen.len() <= max_features {
            break chosen;
        }
        spacing *= 1.4;
    };
    let linear = |x: f64, y: f64| {
        (
            to_model.a * x + to_model.b * y,
            to_model.c * x + to_model.d * y,
        )
    };
    let mut radius = 0.0f64;
    let features = chosen
        .into_iter()
        .map(|(x, y)| {
            let i = y * w + x;
            // The edge itself, not the pixel: the peak of the gradient across
            // it, to a fraction of a pixel.
            let m = f64::from(g.magnitude(i)).max(f64::MIN_POSITIVE);
            let (nx, ny) = (f64::from(g.gx[i]) / m, f64::from(g.gy[i]) / m);
            let (cx, cy) = (x as f64 + 0.5, y as f64 + 0.5);
            let across = |t: f64| {
                let (gx, gy) = g.bilinear(cx + t * nx, cy + t * ny);
                nx * f64::from(gx) + ny * f64::from(gy)
            };
            let t = 0.5 * vertex(across(-0.5), across(0.0), across(0.5));
            // Pixel centre of this level, moved onto the edge, in template
            // pixels of level 0.
            let (px, py) = ((cx + t * nx) * factor, (cy + t * ny) * factor);
            let (mx, my) = to_model.apply(px, py);
            let (gx, gy) = linear(f64::from(g.gx[i]), f64::from(g.gy[i]));
            let n = gx.hypot(gy).max(f64::MIN_POSITIVE);
            radius = radius.max(mx.hypot(my) / factor);
            Feature {
                x: mx,
                y: my,
                dx: gx / n,
                dy: gy / n,
            }
        })
        .collect();
    Level { features, radius }
}

// ------------------------------------------------------------------ poses

/// A pose of the model in level-0 image pixels (continuous coordinates):
/// a model point m lands at (x, y) + scale · R(angle) · m / units.
#[derive(Clone, Copy, Debug)]
struct Pose {
    x: f64,
    y: f64,
    /// Radians.
    angle: f64,
    scale: f64,
}

/// Features turned and scaled for one angle and scale at one level:
/// offsets in pixels of that level, directions turned.
fn turned(level: &Level, angle: f64, scale: f64, units: f64, factor: f64) -> Vec<Feature> {
    let (s, c) = angle.sin_cos();
    let k = scale * units / factor;
    level
        .features
        .iter()
        .map(|f| Feature {
            x: k * (c * f.x - s * f.y),
            y: k * (s * f.x + c * f.y),
            dx: c * f.dx - s * f.dy,
            dy: s * f.dx + c * f.dy,
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Polarity {
    Same,
    Any,
}

/// The mean alignment of `features` placed at (u, v) of `image` (level
/// pixels), or `None` as soon as it can no longer reach `threshold`.
fn score_at(
    image: &Directions<'_>,
    features: &[Feature],
    u: f64,
    v: f64,
    polarity: Polarity,
    threshold: f64,
    bilinear: bool,
) -> Option<f64> {
    let n = features.len() as f64;
    let needed = threshold * n;
    let mut sum = 0.0;
    for (k, f) in features.iter().enumerate() {
        let (gx, gy) = if bilinear {
            image.bilinear(u + f.x, v + f.y)
        } else {
            image.nearest(u + f.x, v + f.y)
        };
        let dot = f.dx * f64::from(gx) + f.dy * f64::from(gy);
        sum += match polarity {
            Polarity::Same => dot,
            Polarity::Any => dot.abs(),
        };
        // Every feature left adds at most 1.
        if sum + ((features.len() - k - 1) as f64) < needed {
            return None;
        }
    }
    Some(sum / n)
}

/// Per feature alignment at a pose (level 0, bilinear), for evidence.
fn alignments(
    image: &Directions<'_>,
    features: &[Feature],
    u: f64,
    v: f64,
    polarity: Polarity,
) -> Vec<f64> {
    features
        .iter()
        .map(|f| {
            let (gx, gy) = image.bilinear(u + f.x, v + f.y);
            let dot = f.dx * f64::from(gx) + f.dy * f64::from(gy);
            match polarity {
                Polarity::Same => dot,
                Polarity::Any => dot.abs(),
            }
        })
        .collect()
}

/// Steps from `min` to `max` (both included when the range is a multiple
/// of the step), centred when the range is shorter than a step.
fn grid(min: f64, max: f64, step: f64) -> Vec<f64> {
    if max - min < 1e-12 || step <= 0.0 {
        return vec![(min + max) / 2.0];
    }
    let n = ((max - min) / step + 1e-9).floor() as usize;
    let used = n as f64 * step;
    let start = min + (max - min - used) / 2.0;
    (0..=n).map(|i| start + i as f64 * step).collect()
}

/// A hypothesis: a pose and its score, and the best score of a clearly
/// different orientation at the same place (a symmetric part).
#[derive(Clone, Copy, Debug)]
struct Hypothesis {
    pose: Pose,
    score: f64,
    rival: f64,
}

/// Keeps the best of hypotheses closer than `distance` (level-0 pixels);
/// at most `limit`. A suppressed one at the same place with a clearly
/// different angle raises the kept one's rival.
fn suppress(
    mut all: Vec<Hypothesis>,
    distance: f64,
    limit: usize,
    angle_gap: f64,
) -> Vec<Hypothesis> {
    all.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut kept: Vec<Hypothesis> = Vec::new();
    for h in all {
        let near = kept
            .iter()
            .position(|k| (k.pose.x - h.pose.x).hypot(k.pose.y - h.pose.y) < distance);
        match near {
            Some(i) => {
                let k = &mut kept[i];
                if angle_difference(k.pose.angle, h.pose.angle) > angle_gap {
                    k.rival = k.rival.max(h.score);
                }
            }
            None if kept.len() < limit => kept.push(h),
            None => {}
        }
    }
    kept
}

/// |a − b| on the circle, radians in [0, π].
fn angle_difference(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(2.0 * PI);
    d.min(2.0 * PI - d)
}

/// The vertex of a parabola through (−1, a), (0, b), (1, c), in [−0.5, 0.5].
fn vertex(a: f64, b: f64, c: f64) -> f64 {
    let d = a - 2.0 * b + c;
    if d >= 0.0 {
        return 0.0;
    }
    (0.5 * (a - c) / d).clamp(-0.5, 0.5)
}

// ----------------------------------------------------------------- search

struct Settings {
    min_angle: f64,
    max_angle: f64,
    /// Radians; 0 for automatic.
    angle_step: f64,
    min_scale: f64,
    max_scale: f64,
    scale_step: f64,
    min_score: f64,
    min_coverage: f64,
    max_matches: usize,
    min_distance: f64,
    max_poses: usize,
    polarity: Polarity,
    min_contrast: f64,
    /// Image pixels per model unit at scale 1.
    units: f64,
    /// The search area for the origin, level-0 pixels: x0, y0, x1, y1.
    area: (f64, f64, f64, f64),
}

struct Found {
    hypothesis: Hypothesis,
    /// Per feature alignment at the final pose.
    alignment: Vec<f64>,
    /// Feature positions at the final pose, level-0 pixels.
    points: Vec<(f64, f64)>,
}

struct Outcome {
    found: Vec<Found>,
    /// Hypotheses that reached the score but not Minimum Coverage.
    weak: usize,
}

fn search(
    ctx: &ExecContext<'_>,
    pixels: &Pixels<'_>,
    images: &[Directions<'_>],
    levels: &[Level],
    set: &Settings,
) -> Result<Outcome, NodeError> {
    let top = levels.len() - 1;
    let factor = |l: usize| f64::from(1u32 << l);
    let auto_step = |l: usize| (1.0 / levels[l].radius.max(1.0)).atan();
    let angle_step = |l: usize| {
        let wanted = if set.angle_step > 0.0 {
            set.angle_step
        } else {
            auto_step(0)
        };
        wanted.max(auto_step(l))
    };
    let scale_step = |l: usize| set.scale_step.max(1.0 / levels[l].radius.max(1.0));
    let angles = grid(set.min_angle, set.max_angle, angle_step(top));
    let scales = grid(set.min_scale, set.max_scale, scale_step(top));
    if angles.len() * scales.len() > set.max_poses {
        return Err(NodeError::invalid_input(format!(
            "{NODE}: {} angles × {} scales on the coarsest level are {} poses, more than \
             Maximum Poses ({})",
            angles.len(),
            scales.len(),
            angles.len() * scales.len(),
            set.max_poses
        ))
        .with_code("too-many-poses"));
    }
    // A coarse level blurs edges: accept a little less there.
    let coarse = |l: usize| (set.min_score - 0.1 * l as f64).max(set.min_score * 0.5);

    // Coarsest level: every position, angle and scale; per position the
    // best pose and the best of a clearly different angle.
    let image = &images[top];
    let k = factor(top);
    let (x0, y0, x1, y1) = set.area;
    let (ux0, uy0) = (
        (x0 / k).floor().max(0.0) as usize,
        (y0 / k).floor().max(0.0) as usize,
    );
    let (ux1, uy1) = (
        ((x1 / k).ceil() as usize).min(image.w),
        ((y1 / k).ceil() as usize).min(image.h),
    );
    let gap = 3.0 * angle_step(top);
    let mut all = Vec::new();
    let threshold = coarse(top);
    let turned_models: Vec<(f64, f64, Vec<Feature>)> = angles
        .iter()
        .flat_map(|&a| scales.iter().map(move |&s| (a, s)))
        .map(|(a, s)| (a, s, turned(&levels[top], a, s, set.units, k)))
        .collect();
    let reach = (turned_models.iter().flat_map(|(_, _, features)| features))
        .map(|f| f.x.abs().max(f.y.abs()))
        .fold(0.0, f64::max);
    let (across, down) = (ux0..ux1.max(ux0), uy0..uy1.max(uy0));
    let window = Window::of(image, &across, &down, reach.ceil() as usize + 1);
    let poses: Vec<Placed> = turned_models
        .into_iter()
        .map(|(a, s, features)| window.place(features, a, s))
        .collect();
    // Rows are shared among threads in contiguous bands and the results
    // joined in row order, so the outcome does not depend on the number of
    // threads. A panic on a band thread is raised again here (and contained
    // as the node's).
    let cancel = ctx.cancellation();
    let rows = uy1.saturating_sub(uy0);
    let scan = |part: std::ops::Range<usize>| -> Option<Vec<Hypothesis>> {
        let mut found = Vec::new();
        for v in uy0 + part.start..uy0 + part.end {
            if cancel.is_cancelled() {
                return None;
            }
            for u in ux0..ux1 {
                let (uc, vc) = (u as f64 + 0.5, v as f64 + 0.5);
                let mut best: Option<Hypothesis> = None;
                let mut by_angle: Vec<(f64, f64)> = Vec::new();
                for placed in &poses {
                    let Some(score) = window.score(image, placed, (u, v), set.polarity, threshold)
                    else {
                        continue;
                    };
                    by_angle.push((placed.angle, score));
                    if best.is_none_or(|b| score > b.score) {
                        best = Some(Hypothesis {
                            pose: Pose {
                                x: uc * k,
                                y: vc * k,
                                angle: placed.angle,
                                scale: placed.scale,
                            },
                            score,
                            rival: 0.0,
                        });
                    }
                }
                if let Some(mut b) = best {
                    b.rival = by_angle
                        .iter()
                        .filter(|(a, _)| angle_difference(*a, b.pose.angle) > gap)
                        .map(|(_, s)| *s)
                        .fold(0.0, f64::max);
                    found.push(b);
                }
            }
        }
        Some(found)
    };
    let bands = ov_core::threads::in_parts(rows, 1, 16, scan);
    for found in bands {
        all.extend(found.ok_or_else(NodeError::cancelled)?);
    }
    let radius0 = levels[0].radius * set.units * set.max_scale;
    let mut hypotheses = suppress(
        all,
        (set.min_distance / 2.0).max(k * 1.5),
        MAX_CANDIDATES.max(set.max_matches * 4),
        gap,
    );

    // Down the pyramid: a small neighbourhood of each hypothesis.
    for l in (0..top).rev() {
        let image = &images[l];
        let k = factor(l);
        let a_step = angle_step(l);
        let s_step = scale_step(l);
        let a_span = angle_step(l + 1);
        let s_span = scale_step(l + 1);
        let refine = |h: &Hypothesis| -> Option<Hypothesis> {
            let angles = grid(
                (h.pose.angle - a_span).max(set.min_angle.min(set.max_angle)),
                (h.pose.angle + a_span).min(set.max_angle.max(set.min_angle)),
                a_step,
            );
            let scales = grid(
                (h.pose.scale - s_span).max(set.min_scale),
                (h.pose.scale + s_span).min(set.max_scale),
                s_step,
            );
            let (cu, cv) = ((h.pose.x / k).floor(), (h.pose.y / k).floor());
            let mut best: Option<Hypothesis> = None;
            let rival = h.rival;
            for &a in &angles {
                for &s in &scales {
                    let features = turned(&levels[l], a, s, set.units, k);
                    for dv in -2..=2 {
                        for du in -2..=2 {
                            let (uc, vc) = (cu + du as f64 + 0.5, cv + dv as f64 + 0.5);
                            if let Some(score) =
                                score_at(image, &features, uc, vc, set.polarity, 0.0, l == 0)
                            {
                                if best.is_none_or(|b| score > b.score) {
                                    best = Some(Hypothesis {
                                        pose: Pose {
                                            x: uc * k,
                                            y: vc * k,
                                            angle: a,
                                            scale: s,
                                        },
                                        score,
                                        rival: 0.0,
                                    });
                                }
                            }
                        }
                    }
                }
            }
            let mut b = best?;
            b.rival = rival;
            (b.score >= if l == 0 { set.min_score } else { coarse(l) }).then_some(b)
        };
        // In the order of the hypotheses, whoever refines them.
        let refined = ov_core::threads::in_parts(hypotheses.len(), 1, 16, |part| {
            let mut refined = Vec::with_capacity(part.len());
            for h in &hypotheses[part] {
                if cancel.is_cancelled() {
                    return None;
                }
                refined.extend(refine(h));
            }
            Some(refined)
        });
        let refined = refined
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or_else(NodeError::cancelled)?
            .concat();
        hypotheses = suppress(
            refined,
            (set.min_distance / 2.0).max(k * 1.5),
            MAX_CANDIDATES.max(set.max_matches * 4),
            gap,
        );
    }

    // Subpixel: the edges themselves, by least squares.
    let image = &images[0];
    let mut found = Vec::new();
    let mut weak = 0;
    for mut h in hypotheses {
        let fitted = fit_edges(pixels, &levels[0], h.pose, set);
        let features = turned(&levels[0], fitted.angle, fitted.scale, set.units, 1.0);
        let score = score_at(
            image,
            &features,
            fitted.x,
            fitted.y,
            set.polarity,
            -1.0,
            true,
        )
        .unwrap_or(-1.0);
        let moved = (fitted.x - h.pose.x).hypot(fitted.y - h.pose.y);
        if score >= h.score - 0.05 && moved < 3.0 {
            h.pose = fitted;
            h.score = score;
        }
        let features = turned(&levels[0], h.pose.angle, h.pose.scale, set.units, 1.0);
        let alignment = alignments(image, &features, h.pose.x, h.pose.y, set.polarity);
        let supported = alignment.iter().filter(|&&a| a >= SUPPORT).count();
        if (supported as f64) < set.min_coverage * alignment.len() as f64 {
            weak += 1;
            continue;
        }
        let points = features
            .iter()
            .map(|f| (h.pose.x + f.x, h.pose.y + f.y))
            .collect();
        found.push(Found {
            hypothesis: h,
            alignment,
            points,
        });
    }
    found.sort_by(|a, b| b.hypothesis.score.total_cmp(&a.hypothesis.score));
    // The final non-maximum suppression, with the person's distance.
    let mut kept: Vec<Found> = Vec::new();
    let distance = if set.min_distance > 0.0 {
        set.min_distance
    } else {
        radius0
    };
    for f in found {
        let p = f.hypothesis.pose;
        if kept
            .iter()
            .all(|k| (k.hypothesis.pose.x - p.x).hypot(k.hypothesis.pose.y - p.y) >= distance)
        {
            kept.push(f);
        }
    }
    // The rival of each reported match, re-scored on the full image at its
    // final place (only where the coarse search saw one).
    for f in kept.iter_mut().take(set.max_matches) {
        if f.hypothesis.rival > 0.0 {
            if ctx.is_cancelled() {
                return Err(NodeError::cancelled());
            }
            f.hypothesis.rival = rival_at(&images[0], &levels[0], &f.hypothesis, set, gap);
        }
    }
    Ok(Outcome { found: kept, weak })
}

/// Refines a pose to the image's edges: each edge point looks along its
/// normal (±2 px) for the peak of the image gradient across it (with the
/// right polarity), and the shift, rotation and, when a scale range is
/// searched, scale that best remove those offsets are solved by weighted
/// least squares, a few times. Points without a clear peak (occluded,
/// missing) take no part.
fn fit_edges(pixels: &Pixels<'_>, level: &Level, start: Pose, set: &Settings) -> Pose {
    let with_scale = set.max_scale - set.min_scale > 1e-9;
    let unknowns = if with_scale { 4 } else { 3 };
    let min_magnitude = (set.min_contrast / 2.0).max(1.0);
    let mut pose = start;
    for _ in 0..6 {
        let features = turned(level, pose.angle, pose.scale, set.units, 1.0);
        let mut ata = [[0.0f64; 4]; 4];
        let mut atb = [0.0f64; 4];
        let mut used = 0;
        for f in &features {
            let (qx, qy) = (pose.x + f.x, pose.y + f.y);
            let across = |t: f64| {
                let (gx, gy) = pixels.gradient(qx + t * f.dx, qy + t * f.dy);
                let dot = f.dx * f64::from(gx) + f.dy * f64::from(gy);
                match set.polarity {
                    Polarity::Same => dot,
                    Polarity::Any => dot.abs(),
                }
            };
            let samples: Vec<f64> = (0..9).map(|i| across(-2.0 + 0.5 * i as f64)).collect();
            let (peak, &value) = samples
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .unwrap_or((0, &0.0));
            if peak == 0 || peak == 8 || value < min_magnitude {
                continue;
            }
            let t =
                -2.0 + 0.5 * (peak as f64 + vertex(samples[peak - 1], value, samples[peak + 1]));
            // How the normal offset changes with x, y, angle and scale.
            let row = [
                f.dx,
                f.dy,
                f.dx * -f.y + f.dy * f.x,
                f.dx * f.x + f.dy * f.y,
            ];
            let weight = if t.abs() < 0.5 { 1.0 } else { 0.5 / t.abs() };
            for i in 0..unknowns {
                for j in 0..unknowns {
                    ata[i][j] += weight * row[i] * row[j];
                }
                atb[i] += weight * row[i] * t;
            }
            used += 1;
        }
        if used < 2 * unknowns {
            break;
        }
        let Some(step) = solve(&ata, &atb, unknowns) else {
            break;
        };
        pose.x += step[0];
        pose.y += step[1];
        pose.angle += step[2];
        if with_scale {
            pose.scale = (pose.scale * (1.0 + step[3])).clamp(set.min_scale, set.max_scale);
        }
        if step[0].hypot(step[1]) < 1e-3 && step[2].abs() < 1e-5 {
            break;
        }
    }
    pose
}

/// Solves the first `n` equations of a·x = b (Gaussian elimination with
/// partial pivoting); `None` when singular.
fn solve(a: &[[f64; 4]; 4], b: &[f64; 4], n: usize) -> Option<[f64; 4]> {
    let mut m = [[0.0f64; 5]; 4];
    for i in 0..n {
        m[i][..n].copy_from_slice(&a[i][..n]);
        m[i][4] = b[i];
    }
    for c in 0..n {
        let pivot = (c..n).max_by(|&i, &j| m[i][c].abs().total_cmp(&m[j][c].abs()))?;
        if m[pivot][c].abs() < 1e-12 {
            return None;
        }
        m.swap(c, pivot);
        for r in 0..n {
            if r != c {
                let k = m[r][c] / m[c][c];
                let pivot_row = m[c];
                for (cell, p) in m[r].iter_mut().zip(pivot_row).skip(c) {
                    *cell -= k * p;
                }
            }
        }
    }
    let mut x = [0.0f64; 4];
    for i in 0..n {
        x[i] = m[i][4] / m[i][i];
    }
    Some(x)
}

/// The best score at the hypothesis' place of an orientation at least
/// `gap` away from its own, over the whole angle range (level 0).
fn rival_at(
    image: &Directions<'_>,
    level: &Level,
    h: &Hypothesis,
    set: &Settings,
    gap: f64,
) -> f64 {
    let step = (1.0 / level.radius.max(1.0)).atan();
    let angles: Vec<f64> = grid(set.min_angle, set.max_angle, step)
        .into_iter()
        .filter(|a| angle_difference(*a, h.pose.angle) > gap)
        .collect();
    let best_of = |part: std::ops::Range<usize>| {
        let mut best = 0.0f64;
        for a in &angles[part] {
            let features = turned(level, *a, h.pose.scale, set.units, 1.0);
            for (du, dv) in [(0.0, 0.0), (-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                // Only a better one matters; the margin is for rounding.
                let threshold = (best - 1e-9).max(0.0);
                let (u, v) = (h.pose.x + du, h.pose.y + dv);
                if let Some(s) = score_at(image, &features, u, v, set.polarity, threshold, true) {
                    best = best.max(s);
                }
            }
        }
        best
    };
    ov_core::threads::in_parts(angles.len(), 32, 16, best_of)
        .into_iter()
        .fold(0.0, f64::max)
}

// ------------------------------------------------------------------- node

fn float_input(ctx: &ExecContext<'_>, port: &str, min: f64, max: f64) -> Result<f64, NodeError> {
    let v: f64 = ctx.input(port)?;
    if !(min..=max).contains(&v) {
        return Err(NodeError::invalid_input(format!(
            "{NODE}: `{port}` is {v}, outside {min} to {max}"
        ))
        .with_code("value-out-of-range"));
    }
    Ok(v)
}

/// A model made ready to be searched.
struct PreparedModel {
    /// The full resolution first. As many as the template allows; how many are
    /// used depends on the image, too.
    levels: Vec<Level>,
    /// The edge points of the level after the last, where there are too few.
    poor: Option<usize>,
}

/// The models searched last. One takes about 40 bytes for each edge point of
/// each level, some ten kilobytes.
static PREPARED: Memo<PreparedModel> = Memo::new(64);

fn prepare(
    template: &Image,
    mask: Option<&Image>,
    min_contrast: f64,
    max_features: usize,
    levels_wanted: i64,
) -> Result<PreparedModel, NodeError> {
    let to_model = template.spatial().to_frame;
    let mut t = Plane::of(template);
    let mut m = match mask {
        Some(m) => Plane::of(m),
        None => Plane::filled(t.w, t.h, 255.0),
    };
    // Template contrast for features: the stronger of Minimum Contrast and
    // a fifth of the template's strongest edge.
    let strongest = {
        let g = Gradient::of(&t);
        (0..g.w * g.h)
            .map(|i| g.magnitude(i))
            .fold(0.0f32, f32::max)
    };
    let feature_magnitude = (min_contrast as f32 / 2.0).max(strongest / 5.0);
    if strongest <= 0.0 || feature_magnitude <= 0.0 {
        return Err(NodeError::invalid_input(format!(
            "{NODE}: the template has no edges to match"
        ))
        .with_code("pattern-without-edges"));
    }
    let first = features(&t, &m, &to_model, 1.0, feature_magnitude, max_features);
    if first.features.len() < MIN_FEATURES {
        return Err(NodeError::invalid_input(format!(
            "{NODE}: the template has {} edge points; at least {MIN_FEATURES} are needed",
            first.features.len()
        ))
        .with_code("pattern-without-edges"));
    }
    let mut prepared = PreparedModel {
        levels: vec![first],
        poor: None,
    };
    // Halve while the template stays large enough and keeps enough features.
    let max_levels = if levels_wanted >= 0 { levels_wanted } else { 4 };
    for l in 1..=max_levels {
        if t.w / 2 < 12 || t.h / 2 < 12 {
            break;
        }
        t = t.half();
        m = m.half();
        let level = features(
            &t,
            &m,
            &to_model,
            f64::from(1u32 << l),
            feature_magnitude * 0.8,
            max_features,
        );
        if level.features.len() < MIN_FEATURES {
            prepared.poor = Some(level.features.len());
            break;
        }
        prepared.levels.push(level);
    }
    Ok(prepared)
}

fn find_shape(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    if image.format() != PixelFormat::Gray8 {
        return Err(NodeError::invalid_input(format!(
            "{NODE}: the image is {:?}; gray8 is searched",
            image.format()
        ))
        .with_code("unsupported-format"));
    }
    let model = ctx.input_value("model")?.clone();
    let name = text(field(&model, "name")?)?;
    let Value::Image(template) = field(&model, "template")? else {
        return Err(NodeError::internal("a template that is not an image"));
    };
    let mask = match optional(field(&model, "mask")?) {
        Some(Value::Image(m)) => Some(m.clone()),
        _ => None,
    };
    let min_angle = float_input(ctx, "min_angle", -360.0, 360.0)?.to_radians();
    let max_angle = float_input(ctx, "max_angle", -360.0, 360.0)?.to_radians();
    let angle_step = float_input(ctx, "angle_step", 0.0, 90.0)?.to_radians();
    let min_scale = float_input(ctx, "min_scale", 0.1, 10.0)?;
    let max_scale = float_input(ctx, "max_scale", 0.1, 10.0)?;
    let scale_step = float_input(ctx, "scale_step", 0.001, 1.0)?;
    let min_score = float_input(ctx, "min_score", 0.05, 1.0)?;
    let min_coverage = float_input(ctx, "min_coverage", 0.0, 1.0)?;
    let min_contrast = float_input(ctx, "min_contrast", 0.0, 255.0)?;
    let min_distance = float_input(ctx, "min_distance", 0.0, 1e6)?;
    let ambiguity = float_input(ctx, "ambiguity_margin", 0.0, 1.0)?;
    let max_matches: i64 = ctx.input("max_matches")?;
    let max_poses: i64 = ctx.input("max_poses")?;
    let max_features: i64 = ctx.input("max_features")?;
    let levels_wanted: i64 = ctx.input("levels")?;
    if !(1..=1000).contains(&max_matches)
        || !(1..=1_000_000).contains(&max_poses)
        || !(8..=4096).contains(&max_features)
        || !(-1..=6).contains(&levels_wanted)
    {
        return Err(NodeError::invalid_input(format!(
            "{NODE}: Maximum Matches (1–1000), Maximum Poses (1–10⁶), Maximum Features \
             (8–4096) or Pyramid Levels (−1–6) is out of range"
        ))
        .with_code("value-out-of-range"));
    }
    if max_angle < min_angle || max_scale < min_scale {
        return Err(
            NodeError::invalid_input(format!("{NODE}: a maximum is below its minimum"))
                .with_code("invalid-range"),
        );
    }
    let polarity = match ctx.input_variant("polarity")? {
        "any" => Polarity::Any,
        _ => Polarity::Same,
    };

    // Model units → template pixels, and the model's scale in image
    // pixels per unit (from the template's placement: 1 for a model
    // trained at the image's own scale).
    let to_model = template.spatial().to_frame;
    let units = 1.0 / to_model.determinant().abs().sqrt().max(f64::MIN_POSITIVE);
    // What the model becomes depends on nothing but the model and three
    // settings, and takes longer than most searches.
    let mut key = KeyBuilder::new(NODE);
    let known = |key: &mut KeyBuilder, image: &Image| {
        content_key(&Value::Image(image.clone())).map(|of| {
            key.key(&of);
        })
    };
    let keyed = known(&mut key, template).is_some()
        && mask.as_ref().is_none_or(|m| known(&mut key, m).is_some());
    key.number(u64::from(mask.is_some()))
        .number(min_contrast.to_bits())
        .number(max_features as u64)
        .number(levels_wanted as u64);
    let make = || {
        prepare(
            template,
            mask.as_ref(),
            min_contrast,
            max_features as usize,
            levels_wanted,
        )
    };
    let prepared = if keyed {
        PREPARED.get_or(key.finish(), make)?
    } else {
        Arc::new(make()?)
    };
    let pixels = Pixels::of(&image);
    let (mut iw, mut ih) = (pixels.w, pixels.h);
    let mut used = 1;
    // Coarser levels as long as the image stays large enough.
    while iw / 2 >= 16 && ih / 2 >= 16 {
        match prepared.levels.get(used) {
            Some(_) => used += 1,
            None => {
                if let Some(left) = prepared.poor.filter(|_| levels_wanted >= 0) {
                    return Err(NodeError::invalid_input(format!(
                        "{NODE}: level {used} of the template keeps {left} edge points; use fewer \
                         levels"
                    ))
                    .with_code("too-many-levels"));
                }
                break;
            }
        }
        (iw, ih) = (iw / 2, ih / 2);
    }
    let model_levels = &prepared.levels[..used];
    let contrast = min_contrast as f32 / 2.0;
    let mut directions = vec![Directions::new(Source::Image(&pixels), contrast)];
    for _ in 1..model_levels.len() {
        if ctx.is_cancelled() {
            return Err(NodeError::cancelled());
        }
        let half = match directions.last().map(|level| &level.source) {
            Some(Source::Plane(plane)) => plane.half(),
            _ => pixels.half(),
        };
        directions.push(Directions::new(Source::Plane(half), contrast * 0.8));
    }

    // The search area: the whole image, or a region of the image's frame.
    let (w, h) = (f64::from(image.width()), f64::from(image.height()));
    let area = match optional(ctx.input_value("region")?) {
        None => (0.0, 0.0, w, h),
        Some(region) => {
            let center = field(region, "center")?;
            let frame = text(field(center, "frame")?)?;
            if frame != image.frame() {
                return Err(NodeError::invalid_input(format!(
                    "{NODE}: the search region is in frame `{frame}`, the image in `{}`",
                    image.frame()
                ))
                .with_code("frame-mismatch"));
            }
            let (cx, cy) = (number(field(center, "x")?)?, number(field(center, "y")?)?);
            let (rw, rh) = (
                number(field(region, "width")?)?,
                number(field(region, "height")?)?,
            );
            let back = image.spatial().to_frame.inverse().ok_or_else(|| {
                NodeError::invalid_input(format!("{NODE}: the image's pixel mapping is degenerate"))
            })?;
            let corners = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)]
                .map(|(sx, sy)| back.apply(cx + sx * rw, cy + sy * rh));
            let xs = corners.map(|c| c.0);
            let ys = corners.map(|c| c.1);
            let lo = |v: [f64; 4]| v.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = |v: [f64; 4]| v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            (
                lo(xs).max(0.0),
                lo(ys).max(0.0),
                hi(xs).min(w),
                hi(ys).min(h),
            )
        }
    };

    let settings = Settings {
        min_angle,
        max_angle,
        angle_step,
        min_scale,
        max_scale,
        scale_step,
        min_score,
        min_coverage,
        max_matches: max_matches as usize,
        min_distance,
        max_poses: max_poses as usize,
        polarity,
        min_contrast,
        units,
        area,
    };
    let outcome = search(ctx, &pixels, &directions, model_levels, &settings)?;
    let found: Vec<&Found> = outcome.found.iter().take(max_matches as usize).collect();

    // Outputs: matches as `std.pattern_match` (pose from the model's
    // frame to the image's), evidence in the same order, and the outcome.
    let to_image = image.spatial().to_frame;
    let frame = image.frame().to_owned();
    let model_frame = template.frame().to_owned();
    let source = image.source() as i64;
    let mut matches = Vec::with_capacity(found.len());
    let mut evidence = Vec::with_capacity(found.len());
    for (rank, hit) in found.iter().enumerate() {
        let p = hit.hypothesis.pose;
        let (s, c) = p.angle.sin_cos();
        let k = p.scale * units;
        let pixel = Affine2 {
            a: k * c,
            b: -k * s,
            c: k * s,
            d: k * c,
            tx: p.x,
            ty: p.y,
        };
        let full = pixel.then(&to_image);
        let (px, py) = full.apply(0.0, 0.0);
        let theta = full.c.atan2(full.a);
        let scale = (full.a * full.d - full.b * full.c).abs().sqrt();
        let pose = Value::structure(
            TRANSFORM,
            vec![
                f("from", Value::String(model_frame.as_str().into())),
                f("to", Value::String(frame.as_str().into())),
                f("x", Value::Float(px)),
                f("y", Value::Float(py)),
                f("angle", degrees_value(theta)),
                f("scale", Value::Float(scale)),
            ],
        );
        let point = |x: f64, y: f64| {
            let (x, y) = to_image.apply(x, y);
            Value::structure(
                POINT,
                vec![
                    f("x", Value::Float(x)),
                    f("y", Value::Float(y)),
                    f("frame", Value::String(frame.as_str().into())),
                ],
            )
        };
        matches.push(Value::structure(
            MATCH,
            vec![
                f("model", Value::String(name.as_str().into())),
                f("position", point(p.x, p.y)),
                f("angle", degrees_value(theta)),
                f("scale", Value::Float(scale)),
                f("score", Value::Float(hit.hypothesis.score)),
                f("pose", pose),
                f("rank", Value::Int(rank as i64)),
                f("source", Value::Int(source)),
            ],
        ));
        let supported: Vec<usize> = (0..hit.alignment.len())
            .filter(|&i| hit.alignment[i] >= SUPPORT)
            .collect();
        let mean = if supported.is_empty() {
            0.0
        } else {
            supported.iter().map(|&i| hit.alignment[i]).sum::<f64>() / supported.len() as f64
        };
        let list = |pick: bool| -> Result<Value, NodeError> {
            Value::list(
                POINT.into(),
                hit.points
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| (hit.alignment[*i] >= SUPPORT) == pick)
                    .map(|(_, &(x, y))| point(x, y))
                    .collect(),
            )
            .map_err(|e| NodeError::internal(e.to_string()))
        };
        evidence.push(Value::structure(
            EVIDENCE,
            vec![
                f("rank", Value::Int(rank as i64)),
                f("features", Value::Int(hit.alignment.len() as i64)),
                f("supported", Value::Int(supported.len() as i64)),
                f(
                    "coverage",
                    Value::Float(supported.len() as f64 / hit.alignment.len().max(1) as f64),
                ),
                f("alignment", Value::Float(mean)),
                f("rival", Value::Float(hit.hypothesis.rival)),
                f("supported_points", list(true)?),
                f("missing_points", list(false)?),
            ],
        ));
    }

    // What the search means for a fixture: one clear match, or why not.
    let best = found.first().map(|f| f.hypothesis);
    let outcome_id = match best {
        None if outcome.weak > 0 => "insufficient_evidence",
        None => "none",
        Some(b) if b.rival >= b.score - ambiguity => "ambiguous_orientation",
        Some(b) => {
            let second = outcome.found.get(1).map(|f| f.hypothesis.score);
            match second {
                Some(s) if max_matches == 1 && s >= b.score - ambiguity => "competing",
                Some(_) if found.len() > 1 => "multiple",
                _ => "found",
            }
        }
    };
    let pose_out = match (outcome_id, matches.first()) {
        ("found", Some(m)) => Value::some(field(m, "pose")?.clone()),
        _ => Value::none(TRANSFORM.into()),
    };
    let count = matches.len() as i64;
    let best_value = match matches.first() {
        Some(m) => Value::some(m.clone()),
        None => Value::none(MATCH.into()),
    };
    ctx.set_output(
        "matches",
        Value::list(MATCH.into(), matches).map_err(|e| NodeError::internal(e.to_string()))?,
    )?;
    ctx.set_output("best", best_value)?;
    ctx.set_output("found", Value::Bool(count > 0))?;
    ctx.set_output("count", Value::Int(count))?;
    ctx.set_output(
        "evidence",
        Value::list(EVIDENCE.into(), evidence).map_err(|e| NodeError::internal(e.to_string()))?,
    )?;
    ctx.set_output(
        "outcome",
        Value::enumeration(OUTCOME, VariantId::from_static(outcome_id)),
    )?;
    ctx.set_output("pose", pose_out)
}

/// `std.pattern.assess`: the outcome of any matcher's list of matches.
fn assess(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let matches = ctx.input_value("matches")?.clone();
    let expected: i64 = ctx.input("expected")?;
    let margin = float_input(ctx, "margin", 0.0, 1.0)?;
    if expected < 1 {
        return Err(
            NodeError::invalid_input("Assess Matches: Expected is at least 1")
                .with_code("value-out-of-range"),
        );
    }
    let items = matches
        .as_list()
        .ok_or_else(|| NodeError::internal("matches that are not a list"))?
        .items();
    let mut scored = Vec::with_capacity(items.len());
    for m in items {
        scored.push((number(field(m, "score")?)?, m));
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    let outcome = match scored.as_slice() {
        [] => "none",
        [_] if expected == 1 => "found",
        [(best, _), (second, _), ..] if expected == 1 => {
            if *second >= best - margin {
                "competing"
            } else {
                "found"
            }
        }
        _ => "multiple",
    };
    let pose = match (outcome, scored.first()) {
        ("found", Some((_, m))) => Value::some(field(m, "pose")?.clone()),
        _ => Value::none(TRANSFORM.into()),
    };
    ctx.set_output(
        "outcome",
        Value::enumeration(OUTCOME, VariantId::from_static(outcome)),
    )?;
    ctx.set_output("pose", pose)
}

// ------------------------------------------------------------- overlays

fn evidence_overlay(value: &Value) -> Result<Overlay, String> {
    let points = |name: &str| -> Result<Vec<(f64, f64, String)>, String> {
        let list = field(value, name).map_err(|e| e.message)?;
        let items = list.as_list().ok_or("not a list")?.items();
        items
            .iter()
            .map(|p| {
                let x = number(field(p, "x").map_err(|e| e.message)?).map_err(|e| e.message)?;
                let y = number(field(p, "y").map_err(|e| e.message)?).map_err(|e| e.message)?;
                let frame =
                    text(field(p, "frame").map_err(|e| e.message)?).map_err(|e| e.message)?;
                Ok((x, y, frame))
            })
            .collect()
    };
    let supported = points("supported_points")?;
    let missing = points("missing_points")?;
    let frame = supported
        .first()
        .or(missing.first())
        .map(|p| p.2.clone())
        .unwrap_or_else(|| ov_core::DEFAULT_IMAGE_FRAME.to_owned());
    let mut overlay = Overlay::new(frame);
    // Supported edge points as points; missing ones as small circles.
    for (x, y, _) in supported {
        overlay = overlay.with_shape(Shape::Point { x, y });
    }
    for (x, y, _) in missing {
        overlay = overlay.with_shape(Shape::Circle { x, y, radius: 1.5 });
    }
    Ok(overlay)
}

// ---------------------------------------------------------- registration

fn def(id: &'static str, name: &str, ty: impl Into<Type>, description: &str) -> FieldDefinition {
    FieldDefinition::new(FieldId::from_static(id), name, ty).with_description(description)
}

fn input(id: &'static str, name: &str, ty: impl Into<Type>) -> InputDefinition {
    InputDefinition::new(PortId::from_static(id), name, ty)
}

fn float_in(id: &'static str, name: &str, default: f64) -> InputDefinition {
    input(id, name, core_types::FLOAT).with_default(Literal::Float(default))
}

fn int_in(id: &'static str, name: &str, default: i64) -> InputDefinition {
    input(id, name, core_types::INT).with_default(Literal::Int(default))
}

fn output(id: &'static str, name: &str, ty: impl Into<Type>) -> OutputDefinition {
    OutputDefinition::new(PortId::from_static(id), name, ty)
}

fn variant(id: &'static str, name: &str, description: &str) -> EnumVariant {
    EnumVariant::new(VariantId::from_static(id), name).with_description(description)
}

pub fn register(r: &mut Registrar) -> Result<(), RegistryError> {
    r.register_type(TypeDefinition::enumeration(
        POLARITY,
        "Edge Polarity",
        "Whether an edge must keep its direction from dark to light.",
        vec![
            variant(
                "same",
                "Same",
                "Dark-to-light edges match only dark-to-light edges.",
            ),
            variant(
                "any",
                "Any",
                "An edge matches whichever way its contrast goes (contrast reversal).",
            ),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        OUTCOME,
        "Match Outcome",
        "What a search means for using its pose: one clear match, or why not. A failed \
         search is an invalid run, not an outcome.",
        vec![
            variant(
                "found",
                "Found",
                "One match, clearly better than any other hypothesis.",
            ),
            variant("none", "None", "Nothing reaches the minimum score."),
            variant(
                "multiple",
                "Multiple",
                "Several instances, each at its own place (all listed).",
            ),
            variant(
                "competing",
                "Competing",
                "Only one match was asked for, but another place scores within the \
                 ambiguity margin: which one is meant is undecided.",
            ),
            variant(
                "ambiguous_orientation",
                "Ambiguous Orientation",
                "Another orientation at the same place scores within the ambiguity margin \
                 (a symmetric part): the position is known, the angle is not.",
            ),
            variant(
                "insufficient_evidence",
                "Insufficient Evidence",
                "Poses reach the score but too few edge points support them (Minimum \
                 Coverage).",
            ),
        ],
    ));
    r.register_type(TypeDefinition::structure(
        EVIDENCE,
        "Shape Match Evidence",
        "What supports a shape match, apart from its score: how many of the model's edge \
         points agree in direction with the image (alignment at least cos 30°), their mean \
         alignment, and the best score of a clearly different orientation at the same place \
         (Rival). Supported and missing points are drawn over the image.",
        vec![
            def("rank", "Rank", core_types::INT, "The match it belongs to."),
            def(
                "features",
                "Features",
                core_types::INT,
                "Edge points of the model.",
            ),
            def(
                "supported",
                "Supported",
                core_types::INT,
                "Edge points the image supports.",
            ),
            def(
                "coverage",
                "Coverage",
                core_types::FLOAT,
                "Supported / Features.",
            ),
            def(
                "alignment",
                "Alignment",
                core_types::FLOAT,
                "Mean alignment (cos) of the supported points.",
            ),
            def(
                "rival",
                "Rival",
                core_types::FLOAT,
                "Best score of another orientation at the same place (0: none).",
            ),
            def(
                "supported_points",
                "Supported Points",
                Type::list(POINT.into()),
                "Where supported edge points lie.",
            ),
            def(
                "missing_points",
                "Missing Points",
                Type::list(POINT.into()),
                "Where unsupported edge points lie (occluded, missing or different).",
            ),
        ],
    ));
    r.register_overlay(OverlayDefinition::new(EVIDENCE, evidence_overlay));
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.pattern.assess"),
            "Assess Matches",
        )
        .with_description(
            "What a list of pattern matches (from any matcher) means for using a pose: \
                 `none`; `found` when one match is expected and the best is more than \
                 Margin above the next; `competing` when another is within Margin; \
                 `multiple` when several are expected and more than one was found. Pose is \
                 present only for `found`. Ambiguous orientation and insufficient evidence \
                 need the matcher's own evidence (`std.pattern.find_shape`).",
        )
        .with_category(CATEGORY)
        .with_input(input("matches", "Matches", Type::list(MATCH.into())))
        .with_input(
            int_in("expected", "Expected", 1)
                .with_description("How many instances the scene should hold."),
        )
        .with_input(
            float_in("margin", "Margin", 0.05)
                .with_description("A second match within this much of the best competes."),
        )
        .with_output(output("outcome", "Outcome", OUTCOME))
        .with_output(output("pose", "Pose", Type::optional(TRANSFORM.into()))),
        stateless(assess),
    );
    r.register_node(
        NodeDefinition::new(NodeTypeId::from_static("std.pattern.find_shape"), NODE)
            .with_description(
                "Locates a trained pattern by the direction of its edges rather \
                than by its gray values. This makes it robust to uneven \
                illumination and reduced contrast, to inverted contrast with \
                Polarity set to Any, and to partial occlusion, since missing \
                edges lower the score only by their share. The pattern is \
                reduced to at most Maximum Features edge points per pyramid \
                level; positions, angles from Minimum to Maximum Angle and \
                scales from Minimum to Maximum Scale are searched from coarse \
                to fine (limited by Maximum Poses: `too-many-poses`) and \
                refined to subpixel precision. The score is the mean agreement \
                of the edge directions: from −1 to 1 with Polarity Same, from \
                0 to 1 with Any; it is not a probability. Image gradients \
                below Minimum Contrast count as 0. A match needs Minimum Score \
                and Minimum Coverage (the share of edge points that agree); \
                Evidence reports the coverage and the best other orientation. \
                Outcome says whether the pose can be used: Pose is present \
                only for one clear match (`found`), not for ambiguous \
                orientations, competing positions or insufficient evidence. \
                Matches can serve as fixtures.",
            )
            .with_category(CATEGORY)
            .with_input(input("image", "Image", core_types::IMAGE))
            .with_input(input("model", "Model", MODEL))
            .with_input(
                input("region", "Search Region", Type::optional(RECTANGLE.into()))
                    .with_default(Literal::Null)
                    .with_description("Where the model's origin may lie, in the image's frame."),
            )
            .with_input(float_in("min_angle", "Minimum Angle", 0.0).with_description("Degrees."))
            .with_input(float_in("max_angle", "Maximum Angle", 0.0).with_description("Degrees."))
            .with_input(
                float_in("angle_step", "Angle Step", 0.0)
                    .with_description("Degrees; 0: automatic (one pixel at the model's edge).")
                    .advanced(),
            )
            .with_input(float_in("min_scale", "Minimum Scale", 1.0).advanced())
            .with_input(float_in("max_scale", "Maximum Scale", 1.0).advanced())
            .with_input(float_in("scale_step", "Scale Step", 0.02).advanced())
            .with_input(float_in("min_score", "Minimum Score", 0.6))
            .with_input(
                float_in("min_coverage", "Minimum Coverage", 0.3)
                    .with_description("Least share of edge points that must agree with the image."),
            )
            .with_input(
                input("polarity", "Polarity", POLARITY)
                    .with_default(Literal::String("same".into())),
            )
            .with_input(
                float_in("min_contrast", "Minimum Contrast", 10.0).with_description(
                    "Least gray-level step counted as an edge, in the image and the template.",
                ),
            )
            .with_input(
                int_in("max_matches", "Maximum Matches", 1).with_range(Some(1.0), Some(1000.0)),
            )
            .with_input(
                float_in("min_distance", "Minimum Distance", 0.0)
                    .with_description("Pixels between matches; 0: the model's radius.")
                    .advanced(),
            )
            .with_input(
                float_in("ambiguity_margin", "Ambiguity Margin", 0.05)
                    .with_description(
                        "A rival within this much of the best score makes the outcome \
                         ambiguous or competing.",
                    )
                    .advanced(),
            )
            .with_input(int_in("max_features", "Maximum Features", 128).advanced())
            .with_input(int_in("max_poses", "Maximum Poses", 20_000).advanced())
            .with_input(
                int_in("levels", "Pyramid Levels", -1)
                    .with_range(Some(-1.0), Some(6.0))
                    .with_description("-1: automatic (up to 4); 0: full resolution only.")
                    .advanced(),
            )
            .with_output(output("matches", "Matches", Type::list(MATCH.into())))
            .with_output(output("best", "Best", Type::optional(MATCH.into())))
            .with_output(output("found", "Found", core_types::BOOL))
            .with_output(output("count", "Count", core_types::INT))
            .with_output(output("evidence", "Evidence", Type::list(EVIDENCE.into())))
            .with_output(output("outcome", "Outcome", OUTCOME))
            .with_output(output("pose", "Pose", Type::optional(TRANSFORM.into()))),
        stateless(find_shape),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::run_node;
    use ov_core::ImageSpatial;

    /// The bracket of examples/industrial-localization: a bar, a leg and a
    /// hole, so no rotation maps it onto itself.
    fn bracket(u: f64, v: f64) -> bool {
        let bar = u.abs() <= 32.0 && v.abs() <= 7.0;
        let leg = (-32.0..=-20.0).contains(&u) && v > 7.0 && v <= 28.0;
        let hole = (u - 16.0).hypot(v) <= 4.5;
        (bar || leg) && !hole
    }

    /// A plain bar, the same after a half turn.
    fn bar(u: f64, v: f64) -> bool {
        u.abs() <= 30.0 && v.abs() <= 8.0
    }

    struct Part {
        x: f64,
        y: f64,
        degrees: f64,
        scale: f64,
    }

    fn part(x: f64, y: f64, degrees: f64) -> Part {
        Part {
            x,
            y,
            degrees,
            scale: 1.0,
        }
    }

    /// Renders parts (value `fg`) over `bg(x, y)`, 4 × 4 supersampled.
    fn render(
        w: u32,
        h: u32,
        shape: fn(f64, f64) -> bool,
        parts: &[Part],
        fg: f64,
        bg: impl Fn(f64, f64) -> f64,
    ) -> Image {
        let mut data = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            for x in 0..w {
                let mut sum = 0.0;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let (px, py) = (
                            f64::from(x) + (f64::from(sx) + 0.5) / 4.0,
                            f64::from(y) + (f64::from(sy) + 0.5) / 4.0,
                        );
                        let inside = parts.iter().any(|p| {
                            let (s, c) = p.degrees.to_radians().sin_cos();
                            let (dx, dy) = ((px - p.x) / p.scale, (py - p.y) / p.scale);
                            shape(c * dx + s * dy, -s * dx + c * dy)
                        });
                        sum += if inside { fg } else { bg(px, py) };
                    }
                }
                data.push((sum / 16.0).round().clamp(0.0, 255.0) as u8);
            }
        }
        Image::from_vec(w, h, PixelFormat::Gray8, data).unwrap()
    }

    fn flat(_: f64, _: f64) -> f64 {
        60.0
    }

    fn rectangle(cx: f64, cy: f64, w: f64, h: f64) -> Value {
        Value::structure(
            RECTANGLE,
            vec![
                f(
                    "center",
                    Value::structure(
                        POINT,
                        vec![
                            f("x", Value::Float(cx)),
                            f("y", Value::Float(cy)),
                            f("frame", Value::String("image".into())),
                        ],
                    ),
                ),
                f("width", Value::Float(w)),
                f("height", Value::Float(h)),
            ],
        )
    }

    /// A model trained on `shape` at (100, 90), 0°, in a 200 × 180 image.
    fn model(shape: fn(f64, f64) -> bool) -> Value {
        let image = render(200, 180, shape, &[part(100.0, 90.0, 0.0)], 200.0, flat)
            .with_spatial(ImageSpatial::default());
        let out = run_node(
            "std.pattern.train",
            &[
                ("image", Value::Image(image)),
                ("region", rectangle(100.0, 90.0, 84.0, 72.0)),
                ("name", Value::String("bracket".into())),
                (
                    "origin",
                    Value::some(Value::structure(
                        POINT,
                        vec![
                            f("x", Value::Float(100.0)),
                            f("y", Value::Float(90.0)),
                            f("frame", Value::String("image".into())),
                        ],
                    )),
                ),
            ],
        )
        .unwrap();
        out.into_iter()
            .find(|(p, _)| p.as_str() == "model")
            .unwrap()
            .1
    }

    fn find(image: &Image, model: &Value, extra: &[(&'static str, Value)]) -> Vec<(PortId, Value)> {
        let mut inputs = vec![
            ("image", Value::Image(image.clone())),
            ("model", model.clone()),
            ("min_angle", Value::Float(-180.0)),
            ("max_angle", Value::Float(180.0)),
        ];
        for (k, v) in extra {
            inputs.retain(|(p, _)| p != k);
            inputs.push((k, v.clone()));
        }
        run_node("std.pattern.find_shape", &inputs).unwrap()
    }

    fn out<'a>(outputs: &'a [(PortId, Value)], port: &str) -> &'a Value {
        &outputs.iter().find(|(p, _)| p.as_str() == port).unwrap().1
    }

    fn outcome(outputs: &[(PortId, Value)]) -> String {
        out(outputs, "outcome")
            .as_enum()
            .unwrap()
            .variant()
            .as_str()
            .to_owned()
    }

    /// (x, y, degrees, score) of each match.
    fn poses(outputs: &[(PortId, Value)]) -> Vec<(f64, f64, f64, f64)> {
        out(outputs, "matches")
            .as_list()
            .unwrap()
            .items()
            .iter()
            .map(|m| {
                let p = field(m, "position").unwrap();
                (
                    number(field(p, "x").unwrap()).unwrap(),
                    number(field(p, "y").unwrap()).unwrap(),
                    number(field(m, "angle").unwrap()).unwrap(),
                    number(field(m, "score").unwrap()).unwrap(),
                )
            })
            .collect()
    }

    fn evidence(outputs: &[(PortId, Value)], name: &str) -> f64 {
        let first = &out(outputs, "evidence").as_list().unwrap().items()[0];
        number(field(first, name).unwrap()).unwrap()
    }

    fn angle_error(a: f64, b: f64) -> f64 {
        let d = (a - b).rem_euclid(360.0);
        d.min(360.0 - d)
    }

    #[test]
    fn a_turned_part_is_found_at_its_pose_with_one_clear_outcome() {
        let model = model(bracket);
        for (x, y, deg) in [
            (150.3, 120.7, 0.0),
            (171.6, 102.2, 33.0),
            (128.4, 140.9, -71.0),
            (160.0, 118.0, 145.0),
        ] {
            let image = render(320, 240, bracket, &[part(x, y, deg)], 200.0, flat);
            let o = find(&image, &model, &[]);
            let found = poses(&o);
            assert_eq!(found.len(), 1, "{x} {y} {deg}: {found:?}");
            let (fx, fy, fa, score) = found[0];
            assert!(
                (fx - x).abs() < 0.3 && (fy - y).abs() < 0.3,
                "({fx}, {fy}) for ({x}, {y})"
            );
            assert!(angle_error(fa, deg) < 0.5, "{fa}° for {deg}°");
            assert!(score > 0.85, "{score}");
            assert_eq!(outcome(&o), "found");
            assert!(
                optional(out(&o, "pose")).is_some(),
                "one clear match gives a pose"
            );
            assert!(evidence(&o, "coverage") > 0.8);
        }
    }

    #[test]
    fn contrast_reversal_matches_only_with_any_polarity() {
        let model = model(bracket);
        // Dark part on a light background: every edge reversed.
        let image = render(
            320,
            240,
            bracket,
            &[part(160.0, 120.0, 20.0)],
            40.0,
            |_, _| 210.0,
        );
        let same = find(&image, &model, &[]);
        assert_eq!(outcome(&same), "none", "{:?}", poses(&same));
        let any = find(
            &image,
            &model,
            &[(
                "polarity",
                Value::enumeration(POLARITY, VariantId::from_static("any")),
            )],
        );
        let found = poses(&any);
        assert_eq!(found.len(), 1);
        assert!(
            (found[0].0 - 160.0).abs() < 0.3 && angle_error(found[0].2, 20.0) < 0.5,
            "{found:?}"
        );
    }

    #[test]
    fn uneven_light_and_low_contrast_change_magnitudes_not_directions() {
        let model = model(bracket);
        // A ramp from 20 to 120 under the part: the edges' contrast differs
        // from one end of the part to the other.
        let lit = render(
            320,
            240,
            bracket,
            &[part(150.0, 110.0, -15.0)],
            160.0,
            |x, _| 20.0 + x / 3.2,
        );
        let o = find(&lit, &model, &[]);
        let found = poses(&o);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            (found[0].0 - 150.0).abs() < 0.3 && (found[0].1 - 110.0).abs() < 0.3,
            "{found:?}"
        );
    }

    #[test]
    fn occlusion_lowers_the_score_and_the_coverage_not_the_pose() {
        let model = model(bracket);
        let clean = render(320, 240, bracket, &[part(160.0, 120.0, 10.0)], 200.0, flat);
        let full = find(&clean, &model, &[]);
        // A block hides the leg end of the bar (about a third of its edges).
        let mut data = clean.data().to_vec();
        for y in 95..150 {
            for x in 115..148 {
                data[y * 320 + x] = 60;
            }
        }
        let hidden = Image::from_vec(320, 240, PixelFormat::Gray8, data).unwrap();
        let o = find(&hidden, &model, &[("min_score", Value::Float(0.4))]);
        let found = poses(&o);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            (found[0].0 - 160.0).abs() < 0.5 && angle_error(found[0].2, 10.0) < 0.7,
            "{found:?}"
        );
        assert!(
            found[0].3 < poses(&full)[0].3 - 0.1,
            "the score drops with the hidden edges"
        );
        assert!(evidence(&o, "coverage") < evidence(&full, "coverage") - 0.1);
        // Asking for more coverage than is visible: insufficient evidence,
        // not a match.
        let strict = find(
            &hidden,
            &model,
            &[
                ("min_score", Value::Float(0.4)),
                ("min_coverage", Value::Float(0.95)),
            ],
        );
        assert_eq!(outcome(&strict), "insufficient_evidence");
        assert!(optional(out(&strict, "pose")).is_none());
    }

    #[test]
    fn a_symmetric_part_has_an_ambiguous_orientation_and_no_pose() {
        let model = model(bar);
        let image = render(320, 240, bar, &[part(160.0, 120.0, 25.0)], 200.0, flat);
        let o = find(&image, &model, &[]);
        assert_eq!(outcome(&o), "ambiguous_orientation");
        assert!(
            optional(out(&o, "pose")).is_none(),
            "the angle is not known: no pose for a fixture"
        );
        let found = poses(&o);
        assert!((found[0].0 - 160.0).abs() < 0.3, "the position still is");
        assert!(evidence(&o, "rival") > 0.85);
        // Over half a turn the orientation is unique again.
        let half = find(
            &image,
            &model,
            &[
                ("min_angle", Value::Float(-90.0)),
                ("max_angle", Value::Float(90.0)),
            ],
        );
        assert_eq!(outcome(&half), "found");
    }

    #[test]
    fn two_instances_are_multiple_or_competing() {
        let model = model(bracket);
        let image = render(
            400,
            240,
            bracket,
            &[part(110.0, 110.0, 0.0), part(290.0, 140.0, 25.0)],
            200.0,
            flat,
        );
        let two = find(&image, &model, &[("max_matches", Value::Int(4))]);
        assert_eq!(outcome(&two), "multiple");
        let found = poses(&two);
        assert_eq!(found.len(), 2, "{found:?}");
        let one = find(&image, &model, &[]);
        assert_eq!(outcome(&one), "competing");
        assert!(optional(out(&one, "pose")).is_none());
        // The search region decides.
        let region = find(
            &image,
            &model,
            &[("region", Value::some(rectangle(290.0, 140.0, 60.0, 60.0)))],
        );
        assert_eq!(outcome(&region), "found");
        assert!((poses(&region)[0].0 - 290.0).abs() < 0.3);
    }

    #[test]
    fn clutter_and_noise_are_not_the_part() {
        let model = model(bracket);
        // Bars and a disc that are not brackets, plus noise.
        let mut seed = 12345u64;
        let mut noise = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((seed >> 33) % 21) as f64 - 10.0
        };
        let clutter = render(
            320,
            240,
            bar,
            &[part(70.0, 60.0, 40.0), part(250.0, 190.0, -10.0)],
            200.0,
            flat,
        );
        let mut data = clutter.data().to_vec();
        let with_part = render(320, 240, bracket, &[part(200.0, 80.0, -20.0)], 200.0, flat);
        for (i, p) in with_part.data().iter().enumerate() {
            if *p != 60 {
                data[i] = *p;
            }
        }
        for p in &mut data {
            *p = (f64::from(*p) + noise()).clamp(0.0, 255.0) as u8;
        }
        let image = Image::from_vec(320, 240, PixelFormat::Gray8, data).unwrap();
        let o = find(&image, &model, &[("max_matches", Value::Int(4))]);
        let found = poses(&o);
        assert_eq!(found.len(), 1, "only the bracket: {found:?}");
        assert!(
            (found[0].0 - 200.0).abs() < 0.4 && angle_error(found[0].2, -20.0) < 0.7,
            "{found:?}"
        );
    }

    #[test]
    fn a_clear_match_gives_a_pose_a_fixture_is_made_from() {
        let model = model(bracket);
        let image = render(320, 240, bracket, &[part(171.6, 102.2, 33.0)], 200.0, flat);
        let o = find(&image, &model, &[]);
        let pose = optional(out(&o, "pose")).unwrap().clone();
        let fixture = run_node(
            "std.fixture.found_in",
            &[("pose", pose.clone()), ("image", Value::Image(image))],
        )
        .unwrap();
        let fixture = &fixture[0].1;
        let placed = field(fixture, "pose").unwrap();
        assert_eq!(text(field(placed, "from").unwrap()).unwrap(), "pattern");
        assert_eq!(text(field(placed, "to").unwrap()).unwrap(), "image");
        assert!((number(field(placed, "x").unwrap()).unwrap() - 171.6).abs() < 0.3);
        assert!((number(field(placed, "angle").unwrap()).unwrap() - 33.0).abs() < 0.5);
    }

    #[test]
    fn any_matcher_s_matches_are_assessed() {
        let model = model(bracket);
        let image = render(
            400,
            240,
            bracket,
            &[part(110.0, 110.0, 0.0), part(290.0, 140.0, 25.0)],
            200.0,
            flat,
        );
        let two = out(
            &find(&image, &model, &[("max_matches", Value::Int(4))]),
            "matches",
        )
        .clone();
        let assess = |matches: Value, expected: i64| {
            let o = run_node(
                "std.pattern.assess",
                &[("matches", matches), ("expected", Value::Int(expected))],
            )
            .unwrap();
            (outcome(&o), optional(out(&o, "pose")).is_some())
        };
        assert_eq!(assess(two.clone(), 1), ("competing".to_owned(), false));
        assert_eq!(assess(two.clone(), 2), ("multiple".to_owned(), false));
        let first = two.as_list().unwrap().items()[0].clone();
        let one = Value::list(MATCH.into(), vec![first]).unwrap();
        assert_eq!(assess(one, 1), ("found".to_owned(), true));
        let empty = Value::list(MATCH.into(), vec![]).unwrap();
        assert_eq!(assess(empty, 1), ("none".to_owned(), false));
    }

    #[test]
    fn a_cancelled_search_stops_as_cancelled() {
        let model = model(bracket);
        let image = render(320, 240, bracket, &[part(160.0, 120.0, 0.0)], 200.0, flat);
        let error = crate::test_support::run_node_cancelled(
            "std.pattern.find_shape",
            &[("image", Value::Image(image)), ("model", model)],
        )
        .unwrap_err();
        assert_eq!(error.kind, ov_core::NodeErrorKind::Cancelled);
    }

    #[test]
    fn the_search_is_bounded() {
        let model = model(bracket);
        let image = render(160, 120, bracket, &[part(80.0, 60.0, 0.0)], 200.0, flat);
        let error = run_node(
            "std.pattern.find_shape",
            &[
                ("image", Value::Image(image)),
                ("model", model),
                ("min_angle", Value::Float(-180.0)),
                ("max_angle", Value::Float(180.0)),
                ("max_poses", Value::Int(5)),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("too-many-poses"));
    }
}
