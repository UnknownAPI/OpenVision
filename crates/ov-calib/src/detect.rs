//! Finding calibration targets in images, without a native library.
//!
//! Features are found first (saddle points where four squares meet, or dark
//! discs), then grown into a lattice neighbour by neighbour, so that
//! perspective and lens distortion do not matter, and the lattice is laid
//! over the target. Identities come from the target: from the parity of the
//! squares, the shift of the rows or the codes of the markers. Where the
//! target looks the same after half a turn, the result says so.
//!
//! The same image gives the same result on every platform.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use ov_core::{CancellationToken, Image, NodeError, mapping::in_polygon};

use crate::calibration::through;
use crate::draw::Dictionary;
use crate::fit::{homography, hull, quantile};
use crate::gray::Gray;
use crate::observation::Observation;
use crate::solve::refuse;
use crate::target::{Target, TargetKind};

/// What a detection may be told.
#[derive(Clone, Debug, Default)]
pub struct DetectOptions {
    /// Only features in this polygon (in the image's frame) count.
    pub region: Vec<[f64; 2]>,
}

/// A lattice position of a feature.
type Cell = (i32, i32);

#[derive(Clone, Copy, Debug)]
struct Feature {
    p: [f64; 2],
    /// Of a saddle: the directions of its two edges, a quarter turn or so
    /// from the first to the second as x turns to y; and whether the sector
    /// between them is dark.
    e: [[f64; 2]; 2],
    dark: bool,
    contrast: f64,
    size: f64,
}

impl Feature {
    /// Whether the sector of a saddle in direction `d` is dark.
    fn dark_towards(&self, d: [f64; 2]) -> bool {
        let [a, b] = self.e;
        (cross(d, b) * cross(a, d) > 0.0) == self.dark
    }
    /// The sector beside the edge in direction `d`, on its x→y side: along
    /// one edge it changes from corner to corner.
    fn ahead(&self, d: [f64; 2]) -> bool {
        let (s, c) = 0.26f64.sin_cos();
        self.dark_towards([c * d[0] - s * d[1], s * d[0] + c * d[1]])
    }
}

/// The features of one lattice.
type Lattice = BTreeMap<Cell, usize>;

/// Finds `target`. A target that is not there is a result with
/// `detected` false and a status, not an error. Codes of errors:
/// `unsupported-target`, `unsupported-pixel-format`.
pub fn detect(
    image: &Image,
    target: &Target,
    options: &DetectOptions,
    cancel: &CancellationToken,
) -> Result<Observation, NodeError> {
    target.check().map_err(|e| {
        NodeError::invalid_input(format!("the target: {e}")).with_code("invalid-target")
    })?;
    let size = [image.width(), image.height()];
    let found = match target.kind {
        TargetKind::Checkerboard | TargetKind::Charuco => {
            saddle_target(&Gray::of(image)?, target, image, options, cancel)?
        }
        TargetKind::CircleGrid | TargetKind::AsymmetricCircleGrid => {
            disc_target(&Gray::of(image)?, target, image, options, cancel)?
        }
        TargetKind::Points | TargetKind::Custom => {
            return Err(refuse(
                "unsupported-target",
                format!(
                    "features of a target of kind `{}` are not found by this detector: give \
                     their positions, or use the detector of the extension that defines it",
                    target.kind.id()
                ),
            ));
        }
    };
    // Into the image's frame: a crop keeps the coordinates of its source.
    let spatial = image.spatial();
    let full = frame_size(image, size);
    let frame = image.frame().to_owned();
    let mut o = match found {
        Err(status) => Observation::missing(target, &frame, full, &status),
        Ok(found) => {
            let features: Vec<(i64, [f64; 2])> = found
                .features
                .iter()
                .map(|(id, p)| {
                    let (x, y) = spatial.pixel_to_frame(p[0], p[1]);
                    (*id, [x, y])
                })
                .collect();
            let mut o =
                Observation::found(target, &frame, full, &features).map_err(NodeError::internal)?;
            o.sharpness = Some(found.sharpness);
            o.contrast = Some(found.contrast);
            o.notes = found.note;
            o
        }
    };
    o.detector = format!("openvision.{}", target.kind.id());
    Ok(o)
}

/// The size of the image whose frame the positions are in: the image
/// itself, or at least as far as a crop of it reaches.
pub(crate) fn frame_size(image: &Image, size: [u32; 2]) -> [u32; 2] {
    let s = image.spatial();
    let (w, h) = (f64::from(size[0]), f64::from(size[1]));
    let corners = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)].map(|(x, y)| s.pixel_to_frame(x, y));
    let far = |v: f64| v.ceil().clamp(1.0, 1e6) as u32;
    if s.to_frame == ov_core::Affine2::IDENTITY {
        size
    } else {
        [
            far(corners.iter().map(|c| c.0).fold(0.0, f64::max)),
            far(corners.iter().map(|c| c.1).fold(0.0, f64::max)),
        ]
    }
}

struct Found {
    features: Vec<(i64, [f64; 2])>,
    sharpness: f64,
    contrast: f64,
    note: String,
}

/// Found, or why not.
type Outcome = Result<Found, String>;

fn allowed(image: &Image, options: &DetectOptions, p: [f64; 2]) -> bool {
    options.region.is_empty() || {
        let (x, y) = image.spatial().pixel_to_frame(p[0], p[1]);
        in_polygon(&options.region, [x, y])
    }
}

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
fn add(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] + b[0], a[1] + b[1]]
}
fn norm(a: [f64; 2]) -> f64 {
    a[0].hypot(a[1])
}
fn cross(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

// ---------------------------------------------------------------- saddles

const RING: usize = 32;

/// Looks at the ring around a saddle candidate: four sectors, alternating,
/// opposite ones alike.
fn verify_saddle(g: &Gray, p: [f64; 2], radius: f64) -> Option<Feature> {
    let v: [f64; RING] = std::array::from_fn(|i| {
        let a = std::f64::consts::TAU * i as f64 / RING as f64;
        f64::from(g.sample(p[0] + radius * a.cos(), p[1] + radius * a.sin()))
    });
    let mut sorted = v;
    sorted.sort_by(f64::total_cmp);
    let (lo, hi) = (quantile(&sorted, 0.1), quantile(&sorted, 0.9));
    let contrast = hi - lo;
    if contrast < 0.04 {
        return None;
    }
    let mid = 0.5 * (lo + hi);
    let mut changes = Vec::with_capacity(4);
    for i in 0..RING {
        let (a, b) = (v[i] - mid, v[(i + 1) % RING] - mid);
        if (a > 0.0) != (b > 0.0) {
            changes.push((i as f64 + a / (a - b)) * std::f64::consts::TAU / RING as f64);
        }
    }
    let [a, b, c, d] = changes[..] else {
        return None;
    };
    // Opposite edges form lines.
    let half = std::f64::consts::PI;
    let off = |x: f64, y: f64| ((y - x) - half).abs();
    if off(a, c) > 0.5 || off(b, d) > 0.5 {
        return None;
    }
    let unlike: f64 = (0..RING / 2)
        .map(|i| (v[i] - v[i + RING / 2]).abs())
        .sum::<f64>()
        / (RING / 2) as f64;
    if unlike > 0.3 * contrast {
        return None;
    }
    let (a, b) = (0.5 * (a + c - half), 0.5 * (b + d - half));
    let between = b - a;
    if !(0.35..half - 0.35).contains(&between) {
        return None;
    }
    let m = 0.5 * (a + b);
    let sector = f64::from(g.sample(p[0] + radius * m.cos(), p[1] + radius * m.sin()));
    Some(Feature {
        p,
        e: [[a.cos(), a.sin()], [b.cos(), b.sin()]],
        dark: sector < mid,
        contrast,
        size: 0.0,
    })
}

/// Moves a saddle to where every gradient around it points past it at a
/// right angle: subpixel, and unbiased for blur and uneven light. Gradients
/// are taken at pixels, not between them: interpolated ones would pull the
/// result towards the grid. `g` is slightly blurred. Gives the steepest
/// change per pixel too.
fn refine(g: &Gray, start: [f64; 2], half: f64) -> Option<([f64; 2], f64)> {
    let mut p = start;
    let mut top = 0.0f64;
    for _ in 0..50 {
        let (x0, y0) = (
            (p[0] - half).floor().max(1.0),
            (p[1] - half).floor().max(1.0),
        );
        let x1 = (p[0] + half).ceil().min(g.w as f64 - 1.0);
        let y1 = (p[1] + half).ceil().min(g.h as f64 - 1.0);
        let (mut a, mut b, mut c, mut u, mut v) = (0.0, 0.0, 0.0, 0.0, 0.0);
        top = 0.0;
        for y in y0 as usize..y1.max(0.0) as usize {
            for x in x0 as usize..x1.max(0.0) as usize {
                let d = [x as f64 + 0.5 - p[0], y as f64 + 0.5 - p[1]];
                let far = dot(d, d) / (half * half);
                if far >= 1.0 {
                    continue;
                }
                let w = (1.0 - far) * (1.0 - far);
                let gx = 0.5 * f64::from(g.at(x + 1, y) - g.at(x - 1, y));
                let gy = 0.5 * f64::from(g.at(x, y + 1) - g.at(x, y - 1));
                top = top.max(gx.hypot(gy));
                let along = gx * d[0] + gy * d[1];
                a += w * gx * gx;
                b += w * gx * gy;
                c += w * gy * gy;
                u += w * gx * along;
                v += w * gy * along;
            }
        }
        let det = a * c - b * b;
        if det.is_nan() || det <= 1e-6 * (a + c) * (a + c) {
            return None;
        }
        let step = [(c * u - b * v) / det, (a * v - b * u) / det];
        p = add(p, step);
        if norm(sub(p, start)) > half + 1.0 {
            return None;
        }
        if norm(step) < 1e-4 {
            break;
        }
    }
    Some((p, top))
}

/// Every saddle point of an image.
fn saddles(g: &Gray, cancel: &CancellationToken) -> Result<Vec<Feature>, NodeError> {
    let s = g.blurred(1.5);
    let (w, h) = (g.w, g.h);
    if w < 16 || h < 16 {
        return Ok(Vec::new());
    }
    let mut d = vec![0f32; w * h];
    for y in 2..h - 2 {
        for x in 2..w - 2 {
            let c = 2.0 * s.at(x, y);
            let xx = s.at(x + 1, y) + s.at(x - 1, y) - c;
            let yy = s.at(x, y + 1) + s.at(x, y - 1) - c;
            let xy = 0.25
                * (s.at(x + 1, y + 1) + s.at(x - 1, y - 1)
                    - s.at(x + 1, y - 1)
                    - s.at(x - 1, y + 1));
            d[y * w + x] = xy * xy - xx * yy;
        }
    }
    if cancel.is_cancelled() {
        return Err(NodeError::cancelled());
    }
    let mut candidates: Vec<(f32, usize, usize)> = Vec::new();
    for y in 5..h - 5 {
        for x in 5..w - 5 {
            let v = d[y * w + x];
            // A step of a hundredth of the range, blurred.
            if v < 2e-7 {
                continue;
            }
            let top = (y - 2..=y + 2).all(|j| {
                (x - 2..=x + 2).all(|i| {
                    let o = d[j * w + i];
                    o < v || (o == v && (j, i) >= (y, x))
                })
            });
            if top {
                candidates.push((v, x, y));
            }
        }
    }
    candidates.sort_by(|a, b| b.0.total_cmp(&a.0).then((a.2, a.1).cmp(&(b.2, b.1))));
    candidates.truncate(40_000);
    let fine = g.blurred(0.7);
    let mut out: Vec<Feature> = Vec::new();
    for (k, (_, x, y)) in candidates.into_iter().enumerate() {
        if k % 1024 == 0 && cancel.is_cancelled() {
            return Err(NodeError::cancelled());
        }
        let p = [x as f64 + 0.5, y as f64 + 0.5];
        if verify_saddle(&fine, p, 4.0).is_none() && verify_saddle(&fine, p, 3.0).is_none() {
            continue;
        }
        let Some((p, _)) = refine(&fine, p, 4.0) else {
            continue;
        };
        let seen = verify_saddle(&fine, p, 4.0).or_else(|| verify_saddle(&fine, p, 3.0));
        if let Some(f) = seen
            && out.iter().all(|o| norm(sub(o.p, f.p)) > 2.0)
        {
            out.push(f);
        }
    }
    Ok(out)
}

/// Whether an edge runs from `a` to `b`: one side dark, the other light,
/// all along.
fn joined(g: &Gray, a: &Feature, b: [f64; 2]) -> bool {
    let d = sub(b, a.p);
    let length = norm(d);
    let n = [d[1] / length, -d[0] / length];
    let off = (0.08 * length).max(1.5);
    let mut sign = 0.0;
    for t in [0.25, 0.4, 0.5, 0.6, 0.75] {
        let m = add(a.p, [d[0] * t, d[1] * t]);
        // A long edge of a strongly distorted board bends: take the best
        // place across it.
        let step = f64::from(
            g.sample(m[0] + off * n[0], m[1] + off * n[1])
                - g.sample(m[0] - off * n[0], m[1] - off * n[1]),
        );
        if step.abs() < 0.3 * a.contrast || step * sign < 0.0 {
            return false;
        }
        sign = step;
    }
    true
}

/// Grows the lattice of squares a saddle belongs to.
fn grow_squares(g: &Gray, all: &[Feature], grid: &Buckets, seed: usize) -> Lattice {
    let mut lattice = Lattice::new();
    let mut taken = BTreeSet::new();
    let s = &all[seed];
    // The nearest neighbour along each of the four edges gives a step.
    let first = |from: &Feature, dir: [f64; 2]| -> Option<usize> {
        let mut near: Vec<(f64, usize)> = grid
            .around(from.p, 400.0)
            .filter_map(|i| {
                let d = sub(all[i].p, from.p);
                let along = dot(d, dir);
                let next = all[i].ahead(dir) != from.ahead(dir);
                (along > 4.0 && cross(d, dir).abs() < 0.12 * along && next).then_some((along, i))
            })
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        near.into_iter()
            .take(4)
            .map(|(_, i)| i)
            .find(|i| joined(g, from, all[*i].p))
    };
    let step = |k: usize| -> Option<[f64; 2]> {
        let d = s.e[k];
        first(s, d)
            .map(|i| sub(all[i].p, s.p))
            .or_else(|| first(s, [-d[0], -d[1]]).map(|i| sub(s.p, all[i].p)))
    };
    let (Some(u), Some(v)) = (step(0), step(1)) else {
        return lattice;
    };
    lattice.insert((0, 0), seed);
    taken.insert(seed);
    let mut queue = VecDeque::from([(0, 0)]);
    while let Some(at) = queue.pop_front() {
        let from = all[lattice[&at]];
        for (du, dv) in [(1, 0), (0, 1), (-1, 0), (0, -1)] {
            let to = (at.0 + du, at.1 + dv);
            if lattice.contains_key(&to) {
                continue;
            }
            let basis = if du != 0 { u } else { v };
            let sign = f64::from(du + dv);
            let Some(d) =
                predict(all, &lattice, at, (du, dv)).or(Some([basis[0] * sign, basis[1] * sign]))
            else {
                continue;
            };
            let want = add(from.p, d);
            let reach = 0.3 * norm(d);
            let best = grid
                .around(want, reach)
                .filter(|i| !taken.contains(i) && all[*i].ahead(d) != from.ahead(d))
                .map(|i| (norm(sub(all[i].p, want)), i))
                .filter(|(r, _)| *r < reach)
                .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            if let Some((_, i)) = best
                && joined(g, &from, all[i].p)
            {
                lattice.insert(to, i);
                taken.insert(i);
                queue.push_back(to);
            }
        }
    }
    lattice
}

/// The step from `at` in a lattice direction, from what is known nearby.
fn predict(all: &[Feature], lattice: &Lattice, at: Cell, d: Cell) -> Option<[f64; 2]> {
    let p = |c: Cell| lattice.get(&c).map(|i| all[*i].p);
    let here = p(at)?;
    let back = |k: i32| p((at.0 - k * d.0, at.1 - k * d.1));
    if let Some(one) = back(1) {
        let step = sub(here, one);
        // The steps themselves change evenly under perspective.
        if let Some(two) = back(2) {
            let before = sub(one, two);
            let ratio = (norm(step) / norm(before)).clamp(0.8, 1.25);
            let turn = sub(step, before);
            return Some(add(
                [step[0] * ratio.sqrt(), step[1] * ratio.sqrt()],
                [0.5 * turn[0], 0.5 * turn[1]],
            ));
        }
        return Some(step);
    }
    // The same step in a neighbouring row.
    let across = (d.1, d.0);
    for k in [1, -1] {
        let side = (at.0 + k * across.0, at.1 + k * across.1);
        if let (Some(a), Some(b)) = (p(side), p((side.0 + d.0, side.1 + d.1))) {
            return Some(sub(b, a));
        }
    }
    None
}

/// Features sorted into squares of the plane, for finding near ones.
struct Buckets {
    side: f64,
    cells: BTreeMap<(i32, i32), Vec<usize>>,
    points: Vec<[f64; 2]>,
}

impl Buckets {
    fn new(points: Vec<[f64; 2]>) -> Self {
        let side = 32.0;
        let mut cells: BTreeMap<_, Vec<usize>> = BTreeMap::new();
        for (i, p) in points.iter().enumerate() {
            cells.entry(Self::cell(side, *p)).or_default().push(i);
        }
        Self {
            side,
            cells,
            points,
        }
    }
    fn cell(side: f64, p: [f64; 2]) -> (i32, i32) {
        ((p[0] / side).floor() as i32, (p[1] / side).floor() as i32)
    }
    fn around(&self, p: [f64; 2], r: f64) -> impl Iterator<Item = usize> + '_ {
        let (a, b) = (
            Self::cell(self.side, [p[0] - r, p[1] - r]),
            Self::cell(self.side, [p[0] + r, p[1] + r]),
        );
        (a.0..=b.0)
            .flat_map(move |x| (a.1..=b.1).map(move |y| (x, y)))
            .filter_map(|c| self.cells.get(&c))
            .flatten()
            .copied()
            .filter(move |i| norm(sub(self.points[*i], p)) <= r)
    }
}

/// Turns a lattice cell by quarter turns from u to v.
fn turned(c: Cell, quarter: u8) -> Cell {
    match quarter % 4 {
        0 => c,
        1 => (-c.1, c.0),
        2 => (-c.0, -c.1),
        _ => (c.1, -c.0),
    }
}

/// The sizes to look at: about 1200 pixels first, then finer, then coarser.
fn levels(g: &Gray) -> Vec<(usize, Gray)> {
    let mut pyramid = vec![g.clone()];
    while pyramid.len() < 6 {
        let last = &pyramid[pyramid.len() - 1];
        if last.w.max(last.h) < 300 {
            break;
        }
        pyramid.push(last.half());
    }
    let start = pyramid
        .iter()
        .position(|p| p.w.max(p.h) <= 1400)
        .unwrap_or(pyramid.len() - 1);
    let mut out: Vec<(usize, Gray)> = pyramid.into_iter().enumerate().collect();
    out.sort_by_key(|(i, _)| if *i <= start { start - i } else { 100 + i });
    out
}

fn saddle_target(
    g: &Gray,
    target: &Target,
    image: &Image,
    options: &DetectOptions,
    cancel: &CancellationToken,
) -> Result<Outcome, NodeError> {
    let mut best_status = (0usize, "target-not-found".to_owned());
    for (level, small) in levels(g) {
        let scale = (1u32 << level) as f64;
        let mut all = saddles(&small, cancel)?;
        all.retain(|f| allowed(image, options, f.p.map(|v| v * scale)));
        let fine = small.blurred(0.7);
        let grid = Buckets::new(all.iter().map(|f| f.p).collect());
        let mut used = BTreeSet::new();
        for seed in 0..all.len() {
            if used.contains(&seed) {
                continue;
            }
            if cancel.is_cancelled() {
                return Err(NodeError::cancelled());
            }
            let lattice = grow_squares(&fine, &all, &grid, seed);
            if lattice.len() < 4 {
                continue;
            }
            used.extend(lattice.values().copied());
            let laid = if target.kind == TargetKind::Charuco {
                lay_charuco(&small, &all, &lattice, target)
            } else {
                lay_checkerboard(&all, &lattice, target)
            };
            match laid {
                Err(status) => {
                    if lattice.len() > best_status.0 {
                        best_status = (lattice.len(), status);
                    }
                }
                Ok((identified, note)) => {
                    if let Some(found) = finish_saddles(g, &all, &identified, scale, note) {
                        return Ok(Ok(found));
                    }
                }
            }
        }
    }
    Ok(Err(best_status.1))
}

/// Identities with the features they belong to; a note about ambiguity.
type Laid = Result<(Vec<(i64, usize)>, String), String>;

fn extent(lattice: &Lattice) -> (i32, i32, i32, i32) {
    let us = lattice.keys().map(|c| c.0);
    let vs = lattice.keys().map(|c| c.1);
    (
        us.clone().min().unwrap_or(0),
        us.max().unwrap_or(0),
        vs.clone().min().unwrap_or(0),
        vs.max().unwrap_or(0),
    )
}

const HALF_TURN: &str = "the target looks the same after half a turn: its first feature was taken \
                         to be the one that makes its x axis point right in the image";

/// Lays a whole board over the lattice; the dark top left square decides
/// between a board and its half turn.
fn lay_checkerboard(all: &[Feature], lattice: &Lattice, target: &Target) -> Laid {
    let (columns, rows) = (target.columns as i32, target.rows as i32);
    let mut fits: Vec<(f64, Vec<(i64, usize)>)> = Vec::new();
    let mut several = false;
    for quarter in 0..4 {
        let turned: BTreeMap<Cell, usize> = lattice
            .iter()
            .map(|(c, i)| (turned(*c, quarter), *i))
            .collect();
        let (u0, u1, v0, v1) = extent(&turned);
        let mut placements = 0;
        for v in v0..=v1 - rows + 1 {
            for u in u0..=u1 - columns + 1 {
                let cells: Option<Vec<usize>> = (0..rows)
                    .flat_map(|r| (0..columns).map(move |c| (u + c, v + r)))
                    .map(|c| turned.get(&c).copied())
                    .collect();
                let Some(cells) = cells else { continue };
                placements += 1;
                // The square between +x and +y of the first corner is dark.
                let here = &all[cells[0]];
                let beyond = all[cells[columns as usize + 1]].p;
                if !here.dark_towards(sub(beyond, here.p)) {
                    continue;
                }
                let x = sub(all[cells[columns as usize - 1]].p, all[cells[0]].p);
                let features = cells
                    .iter()
                    .enumerate()
                    .map(|(i, f)| (target.feature_id(i), *f))
                    .collect();
                fits.push((x[0] / norm(x), features));
            }
        }
        several |= placements > 1;
    }
    let (u0, u1, v0, v1) = extent(lattice);
    let seen = [(u1 - u0 + 1), (v1 - v0 + 1)];
    if several {
        return Err(format!(
            "wrong-dimensions: a lattice of {} × {} corners is larger than the board's {columns} \
             × {rows}",
            seen[0], seen[1]
        ));
    }
    fits.sort_by(|a, b| b.0.total_cmp(&a.0));
    let ambiguous = fits.len() > 1;
    match fits.into_iter().next() {
        Some((_, f)) => Ok((
            f,
            if ambiguous {
                HALF_TURN.into()
            } else {
                String::new()
            },
        )),
        None => {
            let full = (seen[0] * seen[1]) as usize == lattice.len();
            Err(if full && seen[0] >= 2 && seen[1] >= 2 {
                format!(
                    "wrong-dimensions: {} × {} corners were found, the board has {columns} × \
                     {rows}; count the inner corners",
                    seen[0], seen[1]
                )
            } else {
                format!(
                    "incomplete-target: {} of {} corners were found, and a checkerboard seen in \
                     part does not say which part it is",
                    lattice.len(),
                    columns * rows
                )
            })
        }
    }
}

/// Reads the markers in the light squares; they say where the lattice is.
fn lay_charuco(g: &Gray, all: &[Feature], lattice: &Lattice, target: &Target) -> Laid {
    let Some(d) = Dictionary::named(&target.dictionary) else {
        return Err(format!("unknown-dictionary: `{}`", target.dictionary));
    };
    let share = match (&target.feature_size, &target.spacing) {
        (Some(m), Some(s)) => m.in_units_of(s).unwrap_or(0.0),
        _ => 0.0,
    };
    if !(share > 0.0 && share < 1.0) {
        return Err("invalid-target: the marker size is missing".into());
    }
    let (squares_x, squares_y) = (target.columns as i32 + 1, target.rows as i32 + 1);
    // (quarter turns, offset) → markers that say so.
    let mut votes: BTreeMap<(u8, Cell), (u32, u32)> = BTreeMap::new();
    let mut read = 0;
    for c in lattice.keys() {
        let corners = [(0, 0), (1, 0), (1, 1), (0, 1)].map(|o| (c.0 + o.0, c.1 + o.1));
        let found: Vec<[f64; 2]> = corners
            .iter()
            .filter_map(|c| lattice.get(c).map(|i| all[*i].p))
            .collect();
        if found.len() != 4 || all[lattice[c]].dark_towards(sub(found[2], found[0])) {
            continue;
        }
        let square = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let Ok(h) = homography(&square, &found, &[]) else {
            continue;
        };
        let Some((id, turns, wrong)) = read_marker(g, &h, d, share) else {
            continue;
        };
        read += 1;
        // The square of that marker on the board.
        let Some(place) = (0..squares_y)
            .flat_map(|r| (0..squares_x).map(move |c| (c, r)))
            .filter(|(c, r)| (c + r) % 2 == 1)
            .nth(id)
        else {
            continue;
        };
        // Board axes are the lattice's turned: a board cell (x, y) is the
        // lattice cell turned by `quarter`, shifted.
        let quarter = (4 - turns) % 4;
        // Turning swaps which corner of the square comes first.
        let t = corners.map(|c| turned(c, quarter));
        let low = (
            t.iter().map(|c| c.0).min().unwrap_or(0),
            t.iter().map(|c| c.1).min().unwrap_or(0),
        );
        let offset = (place.0 - 1 - low.0, place.1 - 1 - low.1);
        let v = votes.entry((quarter, offset)).or_default();
        v.0 += 1;
        v.1 += wrong;
    }
    let mut ranked: Vec<_> = votes.into_iter().collect();
    ranked.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(a.1.1.cmp(&b.1.1)));
    let Some(((quarter, offset), (count, wrong))) = ranked.first().copied() else {
        return Err(if read == 0 {
            format!(
                "no-markers: {} corners, but no marker of {} between them",
                lattice.len(),
                d.name
            )
        } else {
            "target-not-found".into()
        });
    };
    // One marker read with mistakes could be another board's.
    let second = ranked.get(1).map_or(0, |r| r.1.0);
    if count <= second || (count == 1 && wrong > 0) {
        return Err("ambiguous-markers: the markers contradict one another".into());
    }
    let mut out = Vec::new();
    for (c, i) in lattice {
        let t = turned(*c, quarter);
        let (x, y) = (t.0 + offset.0, t.1 + offset.1);
        if (0..squares_x - 1).contains(&x) && (0..squares_y - 1).contains(&y) {
            let k = y * (squares_x - 1) + x;
            out.push((target.feature_id(k as usize), *i));
        }
    }
    out.sort_unstable();
    if out.len() < 4 {
        return Err("incomplete-target: fewer than four corners of the board are visible".into());
    }
    let total = (squares_x - 1) * (squares_y - 1);
    let note = if out.len() < total as usize {
        format!("{} of {total} corners, {count} markers read", out.len())
    } else {
        String::new()
    };
    Ok((out, note))
}

/// The marker in a square (`h` takes the unit square to the image).
fn read_marker(g: &Gray, h: &[f64; 9], d: &Dictionary, share: f64) -> Option<(usize, u8, u32)> {
    let n = d.bits + 2;
    let mut cells = Vec::with_capacity(n * n);
    for r in 0..n {
        for c in 0..n {
            let mut sum = 0.0;
            for (i, j) in [
                (0.35, 0.35),
                (0.65, 0.35),
                (0.5, 0.5),
                (0.35, 0.65),
                (0.65, 0.65),
            ] {
                let at = |k: usize, f: f64| 0.5 + share * ((k as f64 + f) / n as f64 - 0.5);
                let p = through(h, [at(c, i), at(r, j)]).ok()?;
                sum += f64::from(g.sample(p[0], p[1]));
            }
            cells.push(sum / 5.0);
        }
    }
    let mut sorted = cells.clone();
    sorted.sort_by(f64::total_cmp);
    let (lo, hi) = (sorted[0], sorted[sorted.len() - 1]);
    if hi - lo < 0.04 {
        return None;
    }
    let mid = 0.5 * (lo + hi);
    let mut code = 0u64;
    let mut border = 0;
    for r in 0..n {
        for c in 0..n {
            let white = cells[r * n + c] > mid;
            if r == 0 || c == 0 || r == n - 1 || c == n - 1 {
                border += usize::from(white);
            } else {
                code = code << 1 | u64::from(white);
            }
        }
    }
    (border <= 1).then(|| d.identify(code))?
}

/// Subpixel positions at full resolution.
fn finish_saddles(
    g: &Gray,
    all: &[Feature],
    identified: &[(i64, usize)],
    scale: f64,
    note: String,
) -> Option<Found> {
    let points: Vec<[f64; 2]> = identified.iter().map(|(_, i)| all[*i].p).collect();
    let mut features = Vec::with_capacity(points.len());
    let smooth = g.blurred(0.8);
    let (mut sharp, mut contrasts) = (Vec::new(), Vec::new());
    for ((id, i), p) in identified.iter().zip(&points) {
        let nearest = points
            .iter()
            .map(|q| norm(sub(*q, *p)))
            .filter(|d| *d > 0.0)
            .fold(f64::INFINITY, f64::min)
            * scale;
        let half = (0.45 * nearest).clamp(3.0, 15.0);
        let (q, steepest) = refine(&smooth, p.map(|v| v * scale), half)?;
        if norm(sub(q, p.map(|v| v * scale))) > 1.5 * scale + 1.0 {
            return None;
        }
        features.push((*id, q));
        sharp.push(steepest / all[*i].contrast);
        contrasts.push(all[*i].contrast);
    }
    Some(Found {
        features,
        sharpness: median(sharp).min(1.0),
        contrast: median(contrasts),
        note,
    })
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    quantile(&v, 0.5)
}

// ------------------------------------------------------------------ discs

/// Dark elliptical spots against the mean of a window.
fn discs(g: &Gray, window: usize, cancel: &CancellationToken) -> Result<Vec<Feature>, NodeError> {
    let (w, h) = (g.w, g.h);
    let mut sum = vec![0f64; (w + 1) * (h + 1)];
    for y in 0..h {
        let mut row = 0.0;
        for x in 0..w {
            row += f64::from(g.at(x, y));
            sum[(y + 1) * (w + 1) + x + 1] = sum[y * (w + 1) + x + 1] + row;
        }
    }
    let half = window / 2;
    let mut dark = vec![false; w * h];
    for y in 0..h {
        let (y0, y1) = (y.saturating_sub(half), (y + half + 1).min(h));
        for x in 0..w {
            let (x0, x1) = (x.saturating_sub(half), (x + half + 1).min(w));
            let s = sum[y1 * (w + 1) + x1] + sum[y0 * (w + 1) + x0]
                - sum[y0 * (w + 1) + x1]
                - sum[y1 * (w + 1) + x0];
            let mean = s / ((x1 - x0) * (y1 - y0)) as f64;
            dark[y * w + x] = f64::from(g.at(x, y)) < 0.85 * mean - 0.01;
        }
    }
    if cancel.is_cancelled() {
        return Err(NodeError::cancelled());
    }
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for start in 0..w * h {
        if !dark[start] {
            continue;
        }
        dark[start] = false;
        stack.push(start);
        let (mut n, mut sx, mut sy, mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        let mut b = [w, h, 0, 0];
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
            let (fx, fy) = (x as f64 + 0.5, y as f64 + 0.5);
            n += 1.0;
            sx += fx;
            sy += fy;
            xx += fx * fx;
            xy += fx * fy;
            yy += fy * fy;
            let mut visit = |j: usize| {
                if dark[j] {
                    dark[j] = false;
                    stack.push(j);
                }
            };
            if x > 0 {
                visit(i - 1);
            }
            if x + 1 < w {
                visit(i + 1);
            }
            if y > 0 {
                visit(i - w);
            }
            if y + 1 < h {
                visit(i + w);
            }
        }
        let border = b[0] == 0 || b[1] == 0 || b[2] + 1 == w || b[3] + 1 == h;
        if n < 12.0 || border {
            continue;
        }
        let c = [sx / n, sy / n];
        let (a, m, d) = (
            xx / n - c[0] * c[0] + 1.0 / 12.0,
            xy / n - c[0] * c[1],
            yy / n - c[1] * c[1] + 1.0 / 12.0,
        );
        let root = ((a - d).powi(2) + 4.0 * m * m).sqrt();
        let (long, short) = (0.5 * (a + d + root), 0.5 * (a + d - root));
        // A filled ellipse has the area 4π·√det of its second moments.
        let ellipse = 4.0 * std::f64::consts::PI * (long * short).max(0.0).sqrt();
        if !(0.85..1.15).contains(&(n / ellipse)) || long > 25.0 * short {
            continue;
        }
        if let Some(f) = refine_disc(g, c, [a, m, d], 2.0 * short.sqrt(), b) {
            out.push(f);
        }
    }
    Ok(out)
}

/// The centre of a disc weighted by how dark each pixel is between the
/// disc and what surrounds it. `m` are its second moments, `minor` its
/// shorter half axis.
fn refine_disc(g: &Gray, c: [f64; 2], m: [f64; 3], minor: f64, b: [usize; 4]) -> Option<Feature> {
    let pad = 4;
    let (x0, y0) = (b[0].checked_sub(pad)?, b[1].checked_sub(pad)?);
    let (x1, y1) = (b[2] + pad, b[3] + pad);
    if x1 >= g.w || y1 >= g.h {
        return None;
    }
    let det = m[0] * m[2] - m[1] * m[1];
    // How far out a pixel is: 1 on the outline of the ellipse.
    let out = |x: usize, y: usize| {
        let d = [x as f64 + 0.5 - c[0], y as f64 + 0.5 - c[1]];
        0.5 * ((m[2] * d[0] * d[0] - 2.0 * m[1] * d[0] * d[1] + m[0] * d[1] * d[1]) / det).sqrt()
    };
    // A ring just outside is light; further out may be a neighbour.
    let (inner, outer) = (1.0 + 1.5 / minor, 1.0 + 3.0 / minor);
    let (mut rim, mut core) = (Vec::new(), Vec::new());
    for y in y0..=y1 {
        for x in x0..=x1 {
            let r = out(x, y);
            if r > inner && r < outer {
                rim.push(f64::from(g.at(x, y)));
            } else if r < 0.6 {
                core.push(f64::from(g.at(x, y)));
            }
        }
    }
    let (light, dark) = (median(rim), median(core));
    if light - dark < 0.04 {
        return None;
    }
    let (mut sx, mut sy, mut n, mut top) = (0.0, 0.0, 0.0, 0.0f64);
    for y in y0..=y1 {
        for x in x0..=x1 {
            if out(x, y) > inner {
                continue;
            }
            let v = f64::from(g.at(x, y));
            let t = (light - v) / (light - dark);
            n += t;
            sx += t * (x as f64 + 0.5);
            sy += t * (y as f64 + 0.5);
            let dx = 0.5 * f64::from(g.at(x + 1, y) - g.at(x - 1, y));
            let dy = 0.5 * f64::from(g.at(x, y + 1) - g.at(x, y - 1));
            top = top.max(dx.hypot(dy));
        }
    }
    Some(Feature {
        p: [sx / n, sy / n],
        e: [[1.0, 0.0], [0.0, 1.0]],
        dark: true,
        contrast: light - dark,
        size: top / (light - dark),
    })
}

/// Grows the lattice spanned by two steps from a seed.
fn grow_discs(
    all: &[Feature],
    grid: &Buckets,
    seed: usize,
    u: [f64; 2],
    v: [f64; 2],
    most: usize,
) -> Lattice {
    let mut lattice = Lattice::from([((0, 0), seed)]);
    let mut taken = BTreeSet::from([seed]);
    let mut queue = VecDeque::from([(0, 0)]);
    while let Some(at) = queue.pop_front() {
        let from = all[lattice[&at]].p;
        for (du, dv) in [(1, 0), (0, 1), (-1, 0), (0, -1)] {
            let to = (at.0 + du, at.1 + dv);
            if lattice.contains_key(&to) || lattice.len() > most {
                continue;
            }
            let basis = if du != 0 { u } else { v };
            let sign = f64::from(du + dv);
            let d =
                predict(all, &lattice, at, (du, dv)).unwrap_or([basis[0] * sign, basis[1] * sign]);
            let want = add(from, d);
            let reach = 0.25 * norm(d);
            let best = grid
                .around(want, reach)
                .filter(|i| !taken.contains(i))
                .map(|i| (norm(sub(all[i].p, want)), i))
                .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            if let Some((_, i)) = best {
                lattice.insert(to, i);
                taken.insert(i);
                queue.push_back(to);
            }
        }
    }
    lattice
}

fn disc_target(
    g: &Gray,
    target: &Target,
    image: &Image,
    options: &DetectOptions,
    cancel: &CancellationToken,
) -> Result<Outcome, NodeError> {
    let count = (target.columns * target.rows) as usize;
    let mut best = (0usize, "target-not-found".to_owned());
    let mut g = g.clone();
    let mut scale = 1.0;
    // Far larger images only cost time: discs have enough pixels.
    while g.w.max(g.h) > 5000 {
        g = g.half();
        scale *= 2.0;
    }
    let long = g.w.max(g.h);
    for share in [6, 12, 3, 24] {
        let mut all = discs(&g, (long / share).max(15), cancel)?;
        all.retain(|f| allowed(image, options, f.p.map(|v| v * scale)));
        if all.len() < count || all.len() > 50_000 {
            if all.len() > best.0 && all.len() < count {
                best = (
                    all.len(),
                    format!(
                        "incomplete-target: {} discs were found, the grid has {count}",
                        all.len()
                    ),
                );
            }
            continue;
        }
        let grid = Buckets::new(all.iter().map(|f| f.p).collect());
        // Seeds from the middle outwards, where neighbours are complete.
        let n = all.len() as f64;
        let centre = [0, 1].map(|k| all.iter().map(|f| f.p[k]).sum::<f64>() / n);
        let mut seeds: Vec<usize> = (0..all.len()).collect();
        seeds.sort_by(|a, b| norm(sub(all[*a].p, centre)).total_cmp(&norm(sub(all[*b].p, centre))));
        for seed in seeds.into_iter().take(12) {
            if cancel.is_cancelled() {
                return Err(NodeError::cancelled());
            }
            let mut near: Vec<(f64, usize)> = (0..all.len())
                .filter(|i| *i != seed)
                .map(|i| (norm(sub(all[i].p, all[seed].p)), i))
                .collect();
            near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            near.truncate(8);
            for (a, (_, i)) in near.iter().enumerate() {
                for (_, j) in &near[a + 1..] {
                    let (mut u, mut v) = (sub(all[*i].p, all[seed].p), sub(all[*j].p, all[seed].p));
                    // Right-handed like the image, and no thin cells.
                    let c = cross(u, v);
                    if c.abs() < 0.2 * norm(u) * norm(v) {
                        continue;
                    }
                    if c < 0.0 {
                        std::mem::swap(&mut u, &mut v);
                    }
                    let lattice = grow_discs(&all, &grid, seed, u, v, 4 * count);
                    if lattice.len() < count {
                        if lattice.len() > best.0 {
                            best = (
                                lattice.len(),
                                format!(
                                    "incomplete-target: {} of {count} discs form a grid",
                                    lattice.len()
                                ),
                            );
                        }
                        continue;
                    }
                    match lay_discs(&all, &lattice, target) {
                        Err(status) => {
                            if lattice.len() > best.0 {
                                best = (lattice.len(), status);
                            }
                        }
                        Ok((features, note)) => {
                            return Ok(Ok(Found {
                                sharpness: median(
                                    features.iter().map(|(_, i)| all[*i].size).collect(),
                                )
                                .min(1.0),
                                contrast: median(
                                    features.iter().map(|(_, i)| all[*i].contrast).collect(),
                                ),
                                features: features
                                    .into_iter()
                                    .map(|(id, i)| (id, all[i].p.map(|v| v * scale)))
                                    .collect(),
                                note,
                            }));
                        }
                    }
                }
            }
        }
    }
    Ok(Err(best.1))
}

/// Lays a grid over a lattice. The lattice of an asymmetric grid runs along
/// its diagonals.
fn lay_discs(all: &[Feature], lattice: &Lattice, target: &Target) -> Laid {
    let asymmetric = target.kind == TargetKind::AsymmetricCircleGrid;
    let wanted: Vec<Cell> = (0..target.rows as i32)
        .flat_map(|r| {
            (0..target.columns as i32).map(move |c| {
                if asymmetric {
                    (2 * c + r % 2, r)
                } else {
                    (c, r)
                }
            })
        })
        .collect();
    let mut fits: Vec<(f64, Vec<(i64, usize)>)> = Vec::new();
    let mut placements = [0; 4];
    for quarter in 0..4u8 {
        let cells: BTreeMap<Cell, usize> = lattice
            .iter()
            .map(|(c, i)| {
                let c = if asymmetric {
                    (c.0 + c.1, c.1 - c.0)
                } else {
                    *c
                };
                (turned(c, quarter), *i)
            })
            .collect();
        for first in cells.keys() {
            let found: Option<Vec<usize>> = wanted
                .iter()
                .map(|w| cells.get(&(first.0 + w.0, first.1 + w.1)).copied())
                .collect();
            let Some(found) = found else { continue };
            placements[usize::from(quarter)] += 1;
            let x = sub(all[found[target.columns as usize - 1]].p, all[found[0]].p);
            let features = found
                .iter()
                .enumerate()
                .map(|(i, f)| (target.feature_id(i), *f))
                .collect();
            fits.push((x[0] / norm(x), features));
        }
    }
    if placements.iter().any(|p| *p > 1) {
        return Err(format!(
            "wrong-dimensions: a grid of {} discs is larger than the target's {}",
            lattice.len(),
            wanted.len()
        ));
    }
    // The discs must fill their outline: a wrong lattice skips some.
    fits.retain(|(_, f)| {
        let inside = hull(&f.iter().map(|(_, i)| all[*i].p).collect::<Vec<_>>());
        all.iter().filter(|d| in_polygon(&inside, d.p)).count() == f.len()
    });
    fits.sort_by(|a, b| b.0.total_cmp(&a.0));
    let ambiguous = fits.len() > 1;
    match fits.into_iter().next() {
        Some((_, f)) => Ok((
            f,
            if ambiguous {
                HALF_TURN.into()
            } else {
                String::new()
            },
        )),
        None => Err(format!(
            "wrong-dimensions: {} discs form a grid, but not one of {} × {}",
            lattice.len(),
            target.columns,
            target.rows
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{Camera, CameraModel, Pose3d, Vector3, rotation};
    use crate::draw::{Exposure, printable, simulate};
    use crate::pose::predict;
    use crate::record::Length;

    const SIZE: [u32; 2] = [800, 600];

    fn camera() -> Camera {
        Camera::pinhole(SIZE, 900.0, 900.0, 405.0, 296.0)
            .with_distortion(CameraModel::Brown, &[-0.2, 0.05, 0.0, 0.0, 0.0])
    }

    /// The board's centre at `at` (mm), turned by a rotation vector.
    fn pose(t: &Target, at: [f64; 3], tilt: [f64; 2], turn: f64) -> Pose3d {
        let r = rotation([tilt[0], tilt[1], 0.0]) * rotation([0.0, 0.0, turn]);
        let n = t.points.xy.len() as f64;
        let c = [0, 1].map(|k| t.points.xy.iter().map(|p| p[k]).sum::<f64>() / n);
        let move_by = Vector3::from(at) - r * Vector3::new(c[0], c[1], 0.0);
        Pose3d::new("target", "camera", &r, &move_by, Length::mm(1.0))
    }

    fn look(image: &Image, t: &Target) -> Observation {
        detect(
            image,
            t,
            &DetectOptions::default(),
            &CancellationToken::new(),
        )
        .unwrap()
    }

    /// Root mean square distance of the found positions from the truth, all
    /// identities right.
    fn error(o: &Observation, t: &Target, p: &Pose3d) -> f64 {
        let radius = match t.kind {
            TargetKind::CircleGrid | TargetKind::AsymmetricCircleGrid => {
                t.feature_size.as_ref().unwrap().value / 2.0
            }
            _ => 0.0,
        };
        let mut sum = 0.0;
        for (id, q) in o.ids.iter().zip(&o.image_points.xy) {
            let truth =
                predict(&camera(), &p.r(), &p.t(), t.position(*id).unwrap(), radius).unwrap();
            let d = norm(sub(*q, truth));
            assert!(d < 1.5, "feature {id}: {q:?} is not at {truth:?}");
            sum += d * d;
        }
        (sum / o.ids.len() as f64).sqrt()
    }

    fn shoot(t: &Target, p: &Pose3d, e: &Exposure) -> Image {
        simulate(t, &camera(), p, e, &CancellationToken::new()).unwrap()
    }

    fn checkerboard() -> Target {
        printable(
            "cb",
            TargetKind::Checkerboard,
            9,
            6,
            Length::mm(10.0),
            None,
            "",
        )
        .unwrap()
    }

    #[test]
    fn checkerboards_are_found_in_any_position() {
        let t = checkerboard();
        let e = Exposure {
            noise: 0.01,
            ..Exposure::default()
        };
        for (k, (at, tilt, turn)) in [
            ([0.0, 0.0, 180.0], [0.0, 0.0], 0.0),
            ([5.0, -4.0, 200.0], [0.5, 0.2], 0.4),
            ([0.0, 5.0, 220.0], [-0.3, 0.7], 1.7),
            ([10.0, 5.0, 260.0], [0.2, -0.6], 3.0),
            ([-20.0, 10.0, 300.0], [0.8, 0.0], -1.2),
            ([0.0, 0.0, 500.0], [0.1, 0.1], 0.2),
        ]
        .into_iter()
        .enumerate()
        {
            let p = pose(&t, at, tilt, turn);
            let o = look(&shoot(&t, &p, &e), &t);
            assert!(o.detected, "view {k}: {}", o.status);
            assert_eq!(o.ids, (0..54).collect::<Vec<i64>>());
            let rms = error(&o, &t, &p);
            // The last has squares of 18 pixels: little edge against the noise.
            let most = if k == 5 { 0.05 } else { 0.035 };
            assert!(rms < most, "view {k}: {rms}");
        }
    }

    #[test]
    fn blur_noise_and_light_cost_accuracy_not_identity() {
        let t = checkerboard();
        let p = pose(&t, [5.0, -4.0, 200.0], [0.4, 0.2], 0.4);
        let mut sharp = Vec::new();
        for (e, most) in [
            (Exposure::default(), 0.02),
            (
                Exposure {
                    blur: 3.0,
                    ..Exposure::default()
                },
                0.05,
            ),
            (
                Exposure {
                    noise: 0.05,
                    ..Exposure::default()
                },
                0.12,
            ),
            (
                Exposure {
                    falloff: 0.7,
                    noise: 0.005,
                    ..Exposure::default()
                },
                0.06,
            ),
            (
                Exposure {
                    dark: 0.4,
                    light: 0.55,
                    noise: 0.005,
                    ..Exposure::default()
                },
                0.12,
            ),
        ] {
            let o = look(&shoot(&t, &p, &e), &t);
            assert!(o.detected, "{e:?}: {}", o.status);
            let rms = error(&o, &t, &p);
            assert!(rms < most, "{e:?}: {rms}");
            sharp.push(o.sharpness.unwrap());
        }
        assert!(sharp[0] > 2.0 * sharp[1], "{sharp:?}");
    }

    #[test]
    fn what_is_not_the_target_says_so() {
        let t = checkerboard();
        let p = pose(&t, [0.0, 0.0, 180.0], [0.2, 0.1], 0.1);
        let image = shoot(&t, &p, &Exposure::default());
        let other = printable(
            "cb",
            TargetKind::Checkerboard,
            8,
            6,
            Length::mm(10.0),
            None,
            "",
        )
        .unwrap();
        let o = look(&image, &other);
        assert!(!o.detected && o.ids.is_empty());
        assert!(o.status.starts_with("wrong-dimensions"), "{}", o.status);
        // Half out of the picture.
        let p = pose(&t, [60.0, 0.0, 180.0], [0.0, 0.0], 0.0);
        let o = look(&shoot(&t, &p, &Exposure::default()), &t);
        assert!(o.status.starts_with("incomplete-target") || o.status.starts_with("wrong-dim"));
        assert!(!o.detected);
        let empty = Image::from_vec(80, 60, ov_core::PixelFormat::Gray8, vec![9; 4800]).unwrap();
        assert_eq!(look(&empty, &t).status, "target-not-found");
        let mut random = crate::solve::Random::new(4);
        let noise = (0..480_000).map(|_| random.next_u64() as u8).collect();
        let noise = Image::from_vec(800, 600, ov_core::PixelFormat::Gray8, noise).unwrap();
        assert!(!look(&noise, &t).detected);
        let free = Target::points("p", Length::mm(1.0), vec![[0.0, 0.0]]);
        let e = detect(
            &empty,
            &free,
            &DetectOptions::default(),
            &CancellationToken::new(),
        );
        assert_eq!(e.unwrap_err().code.as_deref(), Some("unsupported-target"));
    }

    #[test]
    fn a_board_that_looks_alike_after_half_a_turn_is_named() {
        // 7 × 5 inner corners: both ends of the diagonal are dark.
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
        let p = pose(&t, [0.0, 0.0, 180.0], [0.1, 0.0], 0.3);
        let o = look(&shoot(&t, &p, &Exposure::default()), &t);
        assert!(o.detected && o.notes.contains("half a turn"), "{}", o.notes);
        error(&o, &t, &p);
    }

    #[test]
    fn circle_grids_are_found_with_the_centres_of_their_images() {
        for (kind, columns, rows, size, distance) in [
            (TargetKind::CircleGrid, 9, 7, 5.0, 200.0),
            (TargetKind::AsymmetricCircleGrid, 4, 11, 6.0, 260.0),
        ] {
            let t = printable(
                "dots",
                kind,
                columns,
                rows,
                Length::mm(10.0),
                Some(Length::mm(size)),
                "",
            )
            .unwrap();
            for (tilt, turn) in [([0.0, 0.0], 0.1), ([0.5, 0.2], 1.4), ([-0.3, 0.6], 3.4)] {
                let p = pose(&t, [2.0, 3.0, distance], tilt, turn);
                let e = Exposure {
                    noise: 0.01,
                    ..Exposure::default()
                };
                let o = look(&shoot(&t, &p, &e), &t);
                assert!(o.detected, "{kind:?} {tilt:?}: {}", o.status);
                if kind == TargetKind::AsymmetricCircleGrid {
                    let rms = error(&o, &t, &p);
                    assert!(rms < 0.05, "{tilt:?}: {rms}");
                    assert!(o.notes.is_empty());
                } else {
                    assert!(o.notes.contains("half a turn"));
                }
            }
        }
    }

    #[test]
    fn the_bias_of_circle_centres_is_real_and_predicted() {
        let t = printable(
            "dots",
            TargetKind::AsymmetricCircleGrid,
            4,
            11,
            Length::mm(10.0),
            Some(Length::mm(12.0)),
            "",
        )
        .unwrap();
        let p = pose(&t, [0.0, 0.0, 200.0], [0.7, 0.0], 1.5);
        let o = look(&shoot(&t, &p, &Exposure::default()), &t);
        assert!(o.detected, "{}", o.status);
        let against = |radius: f64| {
            let s: f64 = o
                .ids
                .iter()
                .zip(&o.image_points.xy)
                .map(|(id, q)| {
                    let at = t.position(*id).unwrap();
                    let c = predict(&camera(), &p.r(), &p.t(), at, radius).unwrap();
                    norm(sub(*q, c)).powi(2)
                })
                .sum();
            (s / o.ids.len() as f64).sqrt()
        };
        let (plain, corrected) = (against(0.0), against(6.0));
        assert!(
            plain > 0.2 && corrected < 0.05 * plain,
            "{plain} {corrected}"
        );
    }

    #[test]
    fn charuco_boards_keep_their_identities_when_seen_in_part() {
        let t = printable(
            "ch",
            TargetKind::Charuco,
            8,
            6,
            Length::mm(10.0),
            Some(Length::mm(7.5)),
            "DICT_4X4_50",
        )
        .unwrap();
        let mut partial = 0;
        for (at, tilt, turn) in [
            ([0.0, 0.0, 130.0], [0.1, 0.0], 0.0),
            ([0.0, 0.0, 130.0], [0.3, 0.2], 1.6),
            ([0.0, 0.0, 130.0], [0.1, -0.4], 3.1),
            ([0.0, 0.0, 130.0], [0.1, 0.1], -1.5),
            ([40.0, 20.0, 120.0], [0.2, 0.1], 0.3),
        ] {
            let p = pose(&t, at, tilt, turn);
            let e = Exposure {
                noise: 0.01,
                ..Exposure::default()
            };
            let o = look(&shoot(&t, &p, &e), &t);
            assert!(o.detected, "{at:?} {turn}: {}", o.status);
            let rms = error(&o, &t, &p);
            assert!(rms < 0.08, "{rms}");
            partial += usize::from(o.ids.len() < 48);
        }
        assert!(partial >= 1);
        // Another dictionary's markers say nothing.
        let mut other = t.clone();
        other.dictionary = "DICT_6X6_250".into();
        let p = pose(&t, [0.0, 0.0, 130.0], [0.1, 0.0], 0.0);
        assert!(!look(&shoot(&t, &p, &Exposure::default()), &other).detected);
    }

    #[test]
    fn a_crop_keeps_the_coordinates_of_its_source() {
        let t = checkerboard();
        let p = pose(&t, [0.0, 0.0, 250.0], [0.2, 0.1], 0.1);
        let image = shoot(&t, &p, &Exposure::default());
        let (x0, y0, w, h) = (150u32, 120u32, 500u32, 360u32);
        let data = (y0..y0 + h)
            .flat_map(|y| image.row(y as usize)[x0 as usize..(x0 + w) as usize].to_vec())
            .collect();
        let crop = Image::from_vec(w, h, ov_core::PixelFormat::Gray8, data)
            .unwrap()
            .with_spatial(ov_core::ImageSpatial::at("image", 150.0, 120.0));
        let o = look(&crop, &t);
        assert!(o.detected, "{}", o.status);
        assert!(error(&o, &t, &p) < 0.03);
    }
}
