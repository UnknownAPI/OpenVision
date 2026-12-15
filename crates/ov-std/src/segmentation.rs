//! Segmentation results shared by classical algorithms and learned models
//! (ADR 0038): binary masks (gray8, 0/255), label images (gray32s: 0
//! background, 1..n regions, negative ignored), continuous fields
//! (gray32f), and the typed results of analysing them: `std.blob` per region
//! and `std.contour` per boundary.
//!
//! Everything here is plain Rust: blob analysis works without OpenCV and on
//! label images from any source (connected components, an instance
//! segmentation model). Measurements are taken in the image's frame: pixel
//! positions are mapped through the image's spatial metadata first, so a
//! result computed on a crop or a resized copy is placed and measured
//! correctly in the original frame.

use ov_core::threads::{fill_rows, in_parts};

use ov_core::{
    EnumVariant, ExecContext, FieldDefinition, FieldId, Image, InputDefinition, Literal,
    NodeDefinition, NodeError, NodeTypeId, OutputDefinition, Overlay, OverlayDefinition,
    OverlayStyle, PixelFormat, PortId, Registrar, Shape, Type, TypeDefinition, TypeId,
    UnitDefinition, Value, VariantId, core_types, stateless,
};

use crate::geometry::{POINT, POLYGON, RECTANGLE, ROTATED_RECTANGLE};
use crate::quantities::{ANGLE, PIXEL_AREA, PIXEL_LENGTH};

/// One region of a label image, measured.
pub const BLOB: TypeId = TypeId::from_static("std.blob");
/// One boundary of a region, with its place in a hierarchy.
pub const CONTOUR: TypeId = TypeId::from_static("std.contour");
pub const DEFECT: TypeId = TypeId::from_static("std.convexity_defect");
/// 4- or 8-connectivity.
pub const CONNECTIVITY: TypeId = TypeId::from_static("std.segment.connectivity");
const ORDER: TypeId = TypeId::from_static("std.segment.blob_order");
const CATEGORY: &str = "Segmentation";

/// How pixels of a region touch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Connectivity {
    /// Pixels sharing an edge.
    Four,
    /// Pixels sharing an edge or a corner.
    Eight,
}

// ---------------------------------------------------------------------
// Labelling

/// A label image: one `i32` per pixel, row-major, 0 background.
#[derive(Clone, Debug, PartialEq)]
pub struct Labels {
    pub width: u32,
    pub height: u32,
    pub values: Vec<i32>,
    /// The largest label (labels are 1..=count).
    pub count: i32,
}

impl Labels {
    pub fn at(&self, x: u32, y: u32) -> i32 {
        self.values[y as usize * self.width as usize + x as usize]
    }

    /// As a gray32s image with the spatial metadata of `like`.
    pub fn to_image(&self, like: &Image) -> Result<Image, NodeError> {
        let w = self.width as usize;
        let data = fill_rows(self.height as usize, w * 4, 64, |y, row| {
            for (bytes, value) in row.chunks_exact_mut(4).zip(&self.values[y * w..]) {
                bytes.copy_from_slice(&value.to_le_bytes());
            }
            true
        })
        .unwrap_or_default();
        Image::from_vec(self.width, self.height, PixelFormat::Gray32S, data)
            .map(|image| image.derived_from(like))
            .map_err(|e| NodeError::internal(e.to_string()))
    }

    /// Reads a label image (gray32s, gray16 or gray8: values as labels).
    pub fn of_image(image: &Image) -> Result<Labels, NodeError> {
        if !matches!(
            image.format(),
            PixelFormat::Gray32S | PixelFormat::Gray16 | PixelFormat::Gray8
        ) {
            return Err(NodeError::invalid_input(format!(
                "a label image holds integers (gray32s, gray16 or gray8), not {}",
                image.format()
            ))
            .with_code("unsupported-format"));
        }
        let mut values = Vec::with_capacity(image.pixel_count());
        for row in image.rows() {
            match image.format() {
                PixelFormat::Gray8 => values.extend(row.iter().map(|&v| i32::from(v))),
                PixelFormat::Gray16 => values.extend(
                    row.chunks_exact(2)
                        .map(|v| i32::from(u16::from_le_bytes([v[0], v[1]]))),
                ),
                _ => values.extend(
                    row.chunks_exact(4)
                        .map(|v| i32::from_le_bytes([v[0], v[1], v[2], v[3]])),
                ),
            }
        }
        let count = values.iter().copied().max().unwrap_or(0).max(0);
        Ok(Labels {
            width: image.width(),
            height: image.height(),
            values,
            count,
        })
    }
}

/// Pixels `from..to` of a row that belong together.
struct Run {
    from: usize,
    to: usize,
    label: u32,
}

/// Calls `found(from, to)` for every run of non-zero pixels of a row.
fn runs_of(row: &[u8], mut found: impl FnMut(usize, usize)) {
    // Eight pixels at a time where all are alike, as most are.
    let skip = |mut at: usize, like: u64, alike: fn(u8) -> bool| {
        while let Some(eight) = row.get(at..at + 8) {
            let word = eight.iter().fold(0, |w, &p| w << 8 | u64::from(p));
            if word != like {
                break;
            }
            at += 8;
        }
        while at < row.len() && alike(row[at]) {
            at += 1;
        }
        at
    };
    let mut at = 0;
    loop {
        let from = skip(at, 0, |p| p == 0);
        if from == row.len() {
            return;
        }
        at = skip(from, u64::MAX, |p| p != 0);
        found(from, at);
    }
}

/// The connected regions of the non-zero pixels of a gray8 mask, numbered
/// 1, 2, … in the order their first pixel comes in a row-by-row scan (the
/// top-most, then left-most pixel). Deterministic: the same mask always
/// gives the same labels. A label numbers a region of this result only.
pub fn label_components(mask: &Image, connectivity: Connectivity) -> Result<Labels, NodeError> {
    if mask.format() != PixelFormat::Gray8 {
        return Err(NodeError::invalid_input(format!(
            "a mask has one 8-bit channel (0 outside, non-zero inside), not {}",
            mask.format()
        ))
        .with_code("unsupported-format"));
    }
    let (w, h) = (mask.width() as usize, mask.height() as usize);
    // Runs of pixels within a row, not pixels, are joined: an image has few of
    // them. The first run of a region in scan order touches nothing above it,
    // so it starts a label, and the root of a set is its smallest label.
    let mut runs: Vec<Run> = Vec::new();
    let mut parent: Vec<u32> = vec![0];
    fn find(parent: &mut [u32], mut a: u32) -> u32 {
        while parent[a as usize] != a {
            parent[a as usize] = parent[parent[a as usize] as usize];
            a = parent[a as usize];
        }
        a
    }
    // Runs that only touch at a corner are joined where eight count.
    let reach = usize::from(connectivity == Connectivity::Eight);
    let mut above = 0..0;
    // Where the runs of each row begin, and end.
    let mut begins = Vec::with_capacity(h + 1);
    begins.push(0);
    for y in 0..h {
        let start = runs.len();
        let mut near = above.start;
        runs_of(&mask.row(y)[..w], |from, to| {
            while near < above.end && runs[near].to + reach <= from {
                near += 1;
            }
            let mut label = 0;
            let mut other = near;
            while other < above.end && runs[other].from < to + reach {
                let root = find(&mut parent, runs[other].label);
                if label == 0 {
                    label = root;
                } else if root != label {
                    let (low, high) = (label.min(root), label.max(root));
                    parent[high as usize] = low;
                    label = low;
                }
                other += 1;
            }
            if label == 0 {
                label = parent.len() as u32;
                parent.push(label);
            }
            runs.push(Run { from, to, label });
        });
        above = start..runs.len();
        begins.push(runs.len());
    }
    // Final labels: roots in increasing order, i.e. in scan order of first
    // pixels.
    let mut final_of = vec![0i32; parent.len()];
    let mut count = 0i32;
    for label in 1..parent.len() as u32 {
        let root = find(&mut parent, label);
        if root == label {
            count += 1;
            final_of[label as usize] = count;
        } else {
            final_of[label as usize] = final_of[root as usize];
        }
    }
    let values = fill_rows(h, w, 64, |y, row| {
        for run in &runs[begins[y]..begins[y + 1]] {
            row[run.from..run.to].fill(final_of[run.label as usize]);
        }
        true
    })
    .unwrap_or_default();
    Ok(Labels {
        width: mask.width(),
        height: mask.height(),
        values,
        count,
    })
}

// ---------------------------------------------------------------------
// Geometry helpers

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
}

fn cross(o: Pt, a: Pt, b: Pt) -> f64 {
    (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x)
}

/// The convex hull, counter-clockwise for y up (Andrew's monotone chain).
pub fn convex_hull(points: &[Pt]) -> Vec<Pt> {
    let mut p: Vec<Pt> = points.to_vec();
    p.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    p.dedup();
    if p.len() < 3 {
        return p;
    }
    let mut hull: Vec<Pt> = Vec::with_capacity(p.len() + 1);
    for &pt in &p {
        while hull.len() >= 2 && cross(hull[hull.len() - 2], hull[hull.len() - 1], pt) <= 0.0 {
            hull.pop();
        }
        hull.push(pt);
    }
    // The upper chain never pops into the lower one.
    let lower = hull.len() + 1;
    for &pt in p.iter().rev().skip(1) {
        while hull.len() >= lower && cross(hull[hull.len() - 2], hull[hull.len() - 1], pt) <= 0.0 {
            hull.pop();
        }
        hull.push(pt);
    }
    hull.pop();
    hull
}

/// The area of a polygon (absolute value of the shoelace sum).
pub fn polygon_area(points: &[Pt]) -> f64 {
    if points.len() < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    for i in 0..points.len() {
        let (a, b) = (points[i], points[(i + 1) % points.len()]);
        sum += a.x * b.y - b.x * a.y;
    }
    (sum / 2.0).abs()
}

/// The length of a closed polygon (0 for one point).
pub fn closed_length(points: &[Pt]) -> f64 {
    if points.len() < 2 {
        return 0.0;
    }
    (0..points.len())
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % points.len()]);
            (b.x - a.x).hypot(b.y - a.y)
        })
        .sum()
}

/// The smallest rectangle around a convex polygon (rotating calipers over
/// its edges): centre, width (the longer side), height and the angle of the
/// width axis in radians, in (−π/2, π/2].
pub fn min_area_rectangle(hull: &[Pt]) -> (Pt, f64, f64, f64) {
    match hull.len() {
        0 => return (Pt { x: 0.0, y: 0.0 }, 0.0, 0.0, 0.0),
        1 => return (hull[0], 0.0, 0.0, 0.0),
        _ => {}
    }
    let mut best: Option<(f64, Pt, f64, f64, f64)> = None;
    for i in 0..hull.len() {
        let (a, b) = (hull[i], hull[(i + 1) % hull.len()]);
        let len = (b.x - a.x).hypot(b.y - a.y);
        if len == 0.0 {
            continue;
        }
        let (ux, uy) = ((b.x - a.x) / len, (b.y - a.y) / len);
        let (mut lo_u, mut hi_u, mut lo_v, mut hi_v) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for p in hull {
            let u = (p.x - a.x) * ux + (p.y - a.y) * uy;
            let v = -(p.x - a.x) * uy + (p.y - a.y) * ux;
            lo_u = lo_u.min(u);
            hi_u = hi_u.max(u);
            lo_v = lo_v.min(v);
            hi_v = hi_v.max(v);
        }
        let area = (hi_u - lo_u) * (hi_v - lo_v);
        if best.is_none_or(|b| area < b.0 - 1e-12) {
            let (cu, cv) = ((lo_u + hi_u) / 2.0, (lo_v + hi_v) / 2.0);
            let centre = Pt {
                x: a.x + cu * ux - cv * uy,
                y: a.y + cu * uy + cv * ux,
            };
            best = Some((area, centre, hi_u - lo_u, hi_v - lo_v, uy.atan2(ux)));
        }
    }
    let Some((_, centre, mut w, mut h, mut angle)) = best else {
        return (hull[0], 0.0, 0.0, 0.0);
    };
    if h > w {
        std::mem::swap(&mut w, &mut h);
        angle += std::f64::consts::FRAC_PI_2;
    }
    (centre, w, h, normalize_half_turn(angle))
}

/// An axis direction in (−π/2, π/2].
fn normalize_half_turn(mut angle: f64) -> f64 {
    use std::f64::consts::PI;
    while angle > PI / 2.0 + 1e-12 {
        angle -= PI;
    }
    while angle <= -PI / 2.0 + 1e-12 {
        angle += PI;
    }
    angle
}

// ---------------------------------------------------------------------
// Boundary tracing

const DIRS: [(i32, i32); 8] = [
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
    (0, -1),
    (1, -1),
];

/// The outline of the pixel cells of a component whose walk through
/// pixel centres (its boundary pixels, `pixels`, in order) is no simple
/// polygon because it visits a pixel twice: one pixel, two, a line one
/// pixel wide, straight, diagonal or bent, a spike or a one-pixel bridge
/// (D1). The boundary of the cells is the component's exact extent and
/// nothing is invented. In pixel-corner coordinates, clockwise on screen
/// from the top left corner; cells joined only at a corner (8-connected)
/// are walked round together, through that corner twice. `None` when the
/// walk is simple (it is then the outline).
pub fn cell_outline(pixels: &[(i64, i64)]) -> Option<Vec<(f64, f64)>> {
    use std::collections::{BTreeMap, BTreeSet};
    let mut cells: BTreeSet<(i64, i64)> = pixels.iter().copied().collect();
    // A walk that visits no pixel twice is a simple polygon through
    // centres: it is the outline. One that returns to a pixel goes out and
    // back somewhere (a line one pixel wide, a spike, a bridge).
    if cells.is_empty() || (cells.len() == pixels.len() && pixels.len() >= 3) {
        return None;
    }
    // The component's cells: the walk's, and those whose centre lies
    // inside it (even-odd: a stretch walked out and back is crossed twice
    // and encloses nothing). Pixel coordinates stand for centres; no
    // inner centre lies on the walk, whose steps join 8-neighbours.
    let (x0, x1) = (
        cells.iter().map(|c| c.0).min()?,
        cells.iter().map(|c| c.0).max()?,
    );
    let (y0, y1) = (
        cells.iter().map(|c| c.1).min()?,
        cells.iter().map(|c| c.1).max()?,
    );
    for y in y0 + 1..y1 {
        for x in x0 + 1..x1 {
            if cells.contains(&(x, y)) {
                continue;
            }
            let mut inside = false;
            for i in 0..pixels.len() {
                let (a, b) = (pixels[i], pixels[(i + 1) % pixels.len()]);
                if (a.1 > y) != (b.1 > y) {
                    // Where the step crosses the row, compared without
                    // division: x < a.x + (y − a.y)(b.x − a.x)/(b.y − a.y).
                    let (dy, t) = (b.1 - a.1, (y - a.1) * (b.0 - a.0));
                    let left = if dy > 0 {
                        (x - a.0) * dy < t
                    } else {
                        (x - a.0) * dy > t
                    };
                    if left {
                        inside = !inside;
                    }
                }
            }
            if inside {
                cells.insert((x, y));
            }
        }
    }
    // Directed cell sides with no cell across them, the cells on their
    // right on screen (y down): clockwise around each cell.
    let mut out: BTreeMap<(i64, i64), Vec<(i64, i64)>> = BTreeMap::new();
    for &(x, y) in &cells {
        let sides = [
            ((x, y - 1), (x, y), (x + 1, y)),
            ((x + 1, y), (x + 1, y), (x + 1, y + 1)),
            ((x, y + 1), (x + 1, y + 1), (x, y + 1)),
            ((x - 1, y), (x, y + 1), (x, y)),
        ];
        for (across, from, to) in sides {
            if !cells.contains(&across) {
                out.entry(from).or_default().push(to);
            }
        }
    }
    // From the top side of the first cell in scan order (always outer),
    // follow the sides; where two cells meet at a corner only, turn left:
    // the walk goes round both, through that corner twice.
    let &(sx, sy) = cells.iter().min_by_key(|&&(x, y)| (y, x))?;
    let start = ((sx, sy), (sx + 1, sy));
    let mut used: BTreeSet<((i64, i64), (i64, i64))> = BTreeSet::new();
    let mut corners = vec![start.0];
    let (mut from, mut to) = start;
    let limit = 4 * cells.len() + 4;
    for _ in 0..limit {
        used.insert((from, to));
        let heading = (to.0 - from.0, to.1 - from.1);
        let next = out.get(&to).and_then(|ends| {
            ends.iter()
                .filter(|&&e| !used.contains(&(to, e)) || (to, e) == start)
                .min_by_key(|&&e| {
                    let d = (e.0 - to.0, e.1 - to.1);
                    heading.0 * d.1 - heading.1 * d.0
                })
                .copied()
        })?;
        if (to, next) == start {
            break;
        }
        corners.push(to);
        (from, to) = (to, next);
    }
    // Straight runs become one side.
    let n = corners.len();
    let kept: Vec<(f64, f64)> = (0..n)
        .filter(|&i| {
            let (p, c, q) = (corners[(i + n - 1) % n], corners[i], corners[(i + 1) % n]);
            (c.0 - p.0) * (q.1 - c.1) - (c.1 - p.1) * (q.0 - c.0) != 0
        })
        .map(|i| (corners[i].0 as f64, corners[i].1 as f64))
        .collect();
    (kept.len() >= 3).then_some(kept)
}

/// The outer boundary of the region `label` that contains its first pixel
/// in scan order (`start`), as boundary pixels in order (Moore-neighbour
/// tracing with Jacob's stopping criterion), clockwise on screen.
fn trace_outer(labels: &Labels, label: i32, start: (u32, u32)) -> Vec<(u32, u32)> {
    let inside = |x: i32, y: i32| {
        x >= 0
            && y >= 0
            && (x as u32) < labels.width
            && (y as u32) < labels.height
            && labels.at(x as u32, y as u32) == label
    };
    let s = (start.0 as i32, start.1 as i32);
    let mut out = vec![start];
    // The first pixel in scan order has no region pixel above or to its
    // left: arrive as if coming from the west.
    let mut current = s;
    let mut backtrack_dir = 4usize; // west
    let first_step: Option<((i32, i32), usize)> = None;
    let mut first: Option<((i32, i32), usize)> = first_step;
    let limit = 4 * (labels.width as usize + 2) * (labels.height as usize + 2) + 8;
    for _ in 0..limit {
        let mut found = None;
        for k in 1..=8 {
            let d = (backtrack_dir + k) % 8;
            let (nx, ny) = (current.0 + DIRS[d].0, current.1 + DIRS[d].1);
            if inside(nx, ny) {
                found = Some(((nx, ny), d));
                break;
            }
        }
        let Some((next, d)) = found else {
            return out; // an isolated pixel
        };
        if let Some(f) = first {
            if current == s && (next, d) == f {
                break;
            }
        } else {
            first = Some((next, d));
        }
        // The pixel we came from, seen from `next`, is opposite `d`; start
        // the next search just after the last background neighbour.
        backtrack_dir = (d + 5) % 8;
        current = next;
        if current == s {
            // Back at the start: continue until the first step repeats.
            continue;
        }
        out.push((current.0 as u32, current.1 as u32));
    }
    // Remove a duplicated start at the end, if any.
    if out.len() > 1 && out.last() == out.first() {
        out.pop();
    }
    out
}

/// Holes of region `label` inside its bounding box: connected pieces of
/// other pixels that do not reach the box's margin (background 4-connected
/// for an 8-connected region and vice versa).
fn count_holes(
    labels: &Labels,
    label: i32,
    bounds: (u32, u32, u32, u32),
    region: Connectivity,
) -> u32 {
    let (x0, y0, x1, y1) = bounds;
    // Around the region's box a ring of background, and around that one no
    // search enters.
    let (w, h) = ((x1 - x0 + 5) as usize, (y1 - y0 + 5) as usize);
    const FREE: u8 = 0;
    const CLOSED: u8 = 1;
    let mut grid = vec![FREE; w * h];
    grid[..w].fill(CLOSED);
    grid[(h - 1) * w..].fill(CLOSED);
    for row in grid.chunks_exact_mut(w) {
        row[0] = CLOSED;
        row[w - 1] = CLOSED;
    }
    let width = labels.width as usize;
    for (y, row) in (y0 as usize..=y1 as usize).zip(grid[2 * w..].chunks_exact_mut(w)) {
        let source = &labels.values[y * width..][x0 as usize..=x1 as usize];
        for (cell, &l) in row[2..].iter_mut().zip(source) {
            if l == label {
                *cell = CLOSED;
            }
        }
    }
    // The background is joined the other way than the region.
    let around: &[usize] = match region {
        Connectivity::Four => &[0, 1, 2, w, w + 2, 2 * w, 2 * w + 1, 2 * w + 2],
        Connectivity::Eight => &[1, w, w + 2, 2 * w + 1],
    };
    let mut open = Vec::new();
    let mut fill = |grid: &mut [u8], start: usize| {
        grid[start] = CLOSED;
        open.push(start);
        while let Some(at) = open.pop() {
            for step in around {
                let next = at + step - w - 1;
                if grid[next] == FREE {
                    grid[next] = CLOSED;
                    open.push(next);
                }
            }
        }
    };
    fill(&mut grid, w + 1);
    let mut holes = 0;
    for at in 0..grid.len() {
        if grid[at] == FREE {
            holes += 1;
            fill(&mut grid, at);
        }
    }
    holes
}

// ---------------------------------------------------------------------
// Blob analysis

/// Intensity statistics of a region.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Intensity {
    pub mean: f64,
    pub min: f64,
    pub max: f64,
    pub stddev: f64,
}

/// One region of a label image, measured in the image's frame. See
/// docs/segmentation.md for every formula and its limits.
#[derive(Clone, Debug, PartialEq)]
pub struct Blob {
    pub label: i32,
    /// Pixels of the label image (not an area).
    pub pixel_count: u64,
    /// The area the pixels cover, in square frame units.
    pub area: f64,
    /// The area inside the outer boundary through boundary pixel centres
    /// (holes included; 0 for a one-pixel-wide region).
    pub contour_area: f64,
    /// The length of that boundary, closed.
    pub perimeter: f64,
    pub centroid: Pt,
    /// Axis-aligned bounds of the pixel squares: centre, width, height.
    pub bounds: (Pt, f64, f64),
    /// The smallest rectangle around the pixel squares: centre, width
    /// (longer side), height, angle of the width axis (radians).
    pub oriented: (Pt, f64, f64, f64),
    /// Direction of the principal axis of the pixel centres (radians).
    pub orientation: f64,
    pub convex_area: f64,
    pub holes: u32,
    pub touches_border: bool,
    /// The outer boundary: boundary pixel centres in the frame, in order;
    /// when that walk visits a pixel twice (a thin line, a spike) the
    /// boundary of the cells ([`cell_outline`]).
    pub outline: Vec<Pt>,
    pub intensity: Option<Intensity>,
}

impl Blob {
    pub fn width(&self) -> f64 {
        self.oriented.1
    }
    pub fn height(&self) -> f64 {
        self.oriented.2
    }
    /// Width over height of the oriented bounds (1 for a degenerate one).
    pub fn aspect_ratio(&self) -> f64 {
        if self.oriented.2 > 0.0 {
            self.oriented.1 / self.oriented.2
        } else {
            1.0
        }
    }
    /// 4π · contour area / perimeter², both of the outer outline (the
    /// isoperimetric ratio of one polygon, so at most 1): about 0.9 for a
    /// digital disc, 0 for a line or a single pixel. Holes do not lower it.
    pub fn circularity(&self) -> f64 {
        if self.perimeter > 0.0 {
            (4.0 * std::f64::consts::PI * self.contour_area / (self.perimeter * self.perimeter))
                .min(1.0)
        } else {
            0.0
        }
    }
    /// Area over the area of the convex hull of the pixel squares: 1 for a
    /// convex region.
    pub fn solidity(&self) -> f64 {
        if self.convex_area > 0.0 {
            (self.area / self.convex_area).min(1.0)
        } else {
            1.0
        }
    }
    /// Area over the area of the axis-aligned bounds.
    pub fn extent(&self) -> f64 {
        let box_area = self.bounds.1 * self.bounds.2;
        if box_area > 0.0 {
            self.area / box_area
        } else {
            1.0
        }
    }
    /// The diameter of a disc of the same area.
    pub fn equivalent_diameter(&self) -> f64 {
        (4.0 * self.area / std::f64::consts::PI).sqrt()
    }
}

struct Accumulator {
    count: u64,
    sx: f64,
    sy: f64,
    sxx: f64,
    syy: f64,
    sxy: f64,
    min: (u32, u32),
    max: (u32, u32),
    first: (u32, u32),
    border: bool,
    isum: f64,
    isq: f64,
    imin: f64,
    imax: f64,
}

impl Accumulator {
    /// Adds what was found of the region further down.
    fn add(&mut self, below: &Accumulator) {
        self.count += below.count;
        self.sx += below.sx;
        self.sy += below.sy;
        self.sxx += below.sxx;
        self.syy += below.syy;
        self.sxy += below.sxy;
        self.min = (self.min.0.min(below.min.0), self.min.1.min(below.min.1));
        self.max = (self.max.0.max(below.max.0), self.max.1.max(below.max.1));
        self.border |= below.border;
        self.isum += below.isum;
        self.isq += below.isq;
        self.imin = self.imin.min(below.imin);
        self.imax = self.imax.max(below.imax);
    }
}

/// How many values at the start of a row are equal, at least one.
fn alike(row: &[i32]) -> usize {
    let first = row[0];
    let mut at = 0;
    // Sixteen at a time without a branch for each.
    while let Some(next) = row.get(at..at + 16) {
        if next.iter().fold(0, |d, &v| d | (v ^ first)) != 0 {
            break;
        }
        at += 16;
    }
    at + row[at..].iter().take_while(|&&v| v == first).count()
}

/// Measures every region of `labels` (an image with the label image's
/// spatial metadata in `like`), with intensity statistics from `intensity`
/// (a single-channel image of the same size and placement) when given.
pub fn analyze(
    labels: &Labels,
    like: &Image,
    intensity: Option<&Image>,
    connectivity: Connectivity,
) -> Result<Vec<Blob>, NodeError> {
    if let Some(image) = intensity {
        if (image.width(), image.height()) != (labels.width, labels.height) {
            return Err(NodeError::invalid_input(format!(
                "the intensity image is {}×{} but the labels are {}×{}",
                image.width(),
                image.height(),
                labels.width,
                labels.height
            ))
            .with_code("size-mismatch"));
        }
        if image.frame() != like.frame() {
            return Err(NodeError::invalid_input(format!(
                "the intensity image is in frame `{}` but the labels are in `{}`",
                image.frame(),
                like.frame()
            ))
            .with_code("frame-mismatch"));
        }
        if image.format().channels() != 1 {
            return Err(NodeError::invalid_input(format!(
                "intensity statistics need a single-channel image, not {}",
                image.format()
            ))
            .with_code("unsupported-format"));
        }
    }
    let n = labels.count.max(0) as usize;
    let w = labels.width.max(1) as usize;
    let sums = |rows: std::ops::Range<usize>| {
        let mut acc: Vec<Option<Accumulator>> = (0..=n).map(|_| None).collect();
        for (y, row) in
            (rows.start as u32..).zip(labels.values[rows.start * w..rows.end * w].chunks_exact(w))
        {
            let mut from = 0;
            while from < row.len() {
                let l = row[from];
                let to = from + alike(&row[from..]);
                let length = to - from;
                let (first, last) = (from as u32, to as u32 - 1);
                from = to;
                if l <= 0 {
                    continue;
                }
                let a = acc[l as usize].get_or_insert(Accumulator {
                    count: 0,
                    sx: 0.0,
                    sy: 0.0,
                    sxx: 0.0,
                    syy: 0.0,
                    sxy: 0.0,
                    min: (first, y),
                    max: (first, y),
                    first: (first, y),
                    border: false,
                    isum: 0.0,
                    isq: 0.0,
                    imin: f64::INFINITY,
                    imax: f64::NEG_INFINITY,
                });
                // Sums over the pixel centres of the run. All are multiples of ¼
                // and far below 2^53, so nothing is rounded.
                let n = length as u64;
                let squares = |n: u64| n * (n + 1) * (2 * n + 1) / 6;
                let x = u64::from(first + last) * n / 2;
                let xx =
                    squares(u64::from(last)) - squares(u64::from(first)) + u64::from(first).pow(2);
                let (n, x, xx, cy) = (n as f64, x as f64, xx as f64, f64::from(y) + 0.5);
                let cx = x + 0.5 * n;
                a.count += length as u64;
                a.sx += cx;
                a.sy += cy * n;
                a.sxx += xx + x + 0.25 * n;
                a.syy += cy * cy * n;
                a.sxy += cx * cy;
                a.min = (a.min.0.min(first), a.min.1.min(y));
                a.max = (a.max.0.max(last), a.max.1.max(y));
                a.border |=
                    first == 0 || y == 0 || last + 1 == labels.width || y + 1 == labels.height;
                for x in first..=last {
                    let Some(image) = intensity else { break };
                    let v = image.scalar_at(x, y).unwrap_or(0.0);
                    a.isum += v;
                    a.isq += v * v;
                    a.imin = a.imin.min(v);
                    a.imax = a.imax.max(v);
                }
            }
        }
        acc
    };
    let height = labels.values.len() / w;
    // Positions add up to the same in any order; intensities need not, so they
    // are added row after row.
    let most = if intensity.is_some() { 1 } else { 16 };
    // Every band keeps sums of every region: many small regions ask for few bands.
    let smallest = 128.max(n / 64);
    let mut bands = in_parts(height, smallest, most, sums).into_iter();
    let mut acc = bands.next().unwrap_or_default();
    for band in bands {
        for (whole, part) in acc.iter_mut().zip(band) {
            match (whole.as_mut(), part) {
                (Some(whole), Some(part)) => whole.add(&part),
                (None, part) => *whole = part,
                (_, None) => {}
            }
        }
    }
    let spatial = like.spatial();
    let to_frame = |x: f64, y: f64| {
        let (fx, fy) = spatial.pixel_to_frame(x, y);
        Pt { x: fx, y: fy }
    };
    // Area of one pixel in the frame (|det| of the pixel-to-frame map).
    let o = to_frame(0.0, 0.0);
    let ex = to_frame(1.0, 0.0);
    let ey = to_frame(0.0, 1.0);
    let pixel_area = ((ex.x - o.x) * (ey.y - o.y) - (ex.y - o.y) * (ey.x - o.x)).abs();
    let found: Vec<(i32, Accumulator)> = (0..)
        .zip(acc)
        .filter_map(|(label, a)| Some((label, a?)))
        .collect();
    let measure = |(label, a): &(i32, Accumulator)| {
        let label = *label;
        let count = a.count as f64;
        let centroid = to_frame(a.sx / count, a.sy / count);
        // Second central moments of the pixel centres, in the frame.
        let (mx, my) = (a.sx / count, a.sy / count);
        let (cxx, cyy, cxy) = (
            a.sxx / count - mx * mx,
            a.syy / count - my * my,
            a.sxy / count - mx * my,
        );
        // Map the covariance through the linear part of the pixel map.
        let (l11, l12, l21, l22) = (ex.x - o.x, ey.x - o.x, ex.y - o.y, ey.y - o.y);
        let fxx = l11 * l11 * cxx + 2.0 * l11 * l12 * cxy + l12 * l12 * cyy;
        let fyy = l21 * l21 * cxx + 2.0 * l21 * l22 * cxy + l22 * l22 * cyy;
        let fxy = l11 * l21 * cxx + (l11 * l22 + l12 * l21) * cxy + l12 * l22 * cyy;
        let orientation = normalize_half_turn(0.5 * (2.0 * fxy).atan2(fxx - fyy));
        // Bounds of the pixel squares, mapped.
        let corners = [
            to_frame(f64::from(a.min.0), f64::from(a.min.1)),
            to_frame(f64::from(a.max.0 + 1), f64::from(a.min.1)),
            to_frame(f64::from(a.min.0), f64::from(a.max.1 + 1)),
            to_frame(f64::from(a.max.0 + 1), f64::from(a.max.1 + 1)),
        ];
        let (lo_x, hi_x) = corners
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p.x), h.max(p.x)));
        let (lo_y, hi_y) = corners
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p.y), h.max(p.y)));
        let bounds = (
            Pt {
                x: (lo_x + hi_x) / 2.0,
                y: (lo_y + hi_y) / 2.0,
            },
            hi_x - lo_x,
            hi_y - lo_y,
        );
        let boundary = trace_outer(labels, label, a.first);
        // Through boundary pixel centres; contour area and perimeter are
        // those of this walk (0 for one or two pixels).
        let walk: Vec<Pt> = boundary
            .iter()
            .map(|&(x, y)| to_frame(f64::from(x) + 0.5, f64::from(y) + 0.5))
            .collect();
        // A walk that visits a pixel twice (a thin line, a spike) is no
        // simple polygon: the outline is the boundary of the cells (D1).
        let cells: Vec<(i64, i64)> = boundary
            .iter()
            .map(|&(x, y)| (i64::from(x), i64::from(y)))
            .collect();
        let outline = match cell_outline(&cells) {
            Some(corners) => corners.into_iter().map(|(x, y)| to_frame(x, y)).collect(),
            None => walk.clone(),
        };
        // The hull of the pixel squares: the corners of boundary pixels.
        let square_corners: Vec<Pt> = boundary
            .iter()
            .flat_map(|&(x, y)| {
                let (x, y) = (f64::from(x), f64::from(y));
                [
                    to_frame(x, y),
                    to_frame(x + 1.0, y),
                    to_frame(x, y + 1.0),
                    to_frame(x + 1.0, y + 1.0),
                ]
            })
            .collect();
        let hull = convex_hull(&square_corners);
        let oriented = min_area_rectangle(&hull);
        let intensity = intensity.map(|_| {
            let mean = a.isum / count;
            Intensity {
                mean,
                min: a.imin,
                max: a.imax,
                stddev: (a.isq / count - mean * mean).max(0.0).sqrt(),
            }
        });
        Blob {
            label,
            pixel_count: a.count,
            area: count * pixel_area,
            contour_area: polygon_area(&walk),
            perimeter: closed_length(&walk),
            centroid,
            bounds,
            oriented,
            orientation,
            convex_area: polygon_area(&hull),
            holes: count_holes(
                labels,
                label,
                (a.min.0, a.min.1, a.max.0, a.max.1),
                connectivity,
            ),
            touches_border: a.border,
            outline,
            intensity,
        }
    };
    // A region of some hundred pixels takes about 10 µs.
    let measured = in_parts(found.len(), 16, 16, |part| {
        found[part].iter().map(measure).collect::<Vec<_>>()
    });
    Ok(measured.concat())
}

// ---------------------------------------------------------------------
// Values

fn unit(id: &str, symbol: &str, name: &str, factor: f64) -> UnitDefinition {
    UnitDefinition::new(
        ov_core::UnitId::new(id).unwrap_or_else(|_| ov_core::UnitId::from_static("px")),
        symbol,
        name,
        factor,
    )
}

fn point_value(p: Pt, frame: &str) -> Value {
    Value::structure(
        POINT,
        vec![
            (FieldId::from_static("x"), Value::Float(p.x)),
            (FieldId::from_static("y"), Value::Float(p.y)),
            (FieldId::from_static("frame"), Value::String(frame.into())),
        ],
    )
}

fn polygon_value(points: &[Pt], frame: &str) -> Result<Value, NodeError> {
    // Packed (ADR 0039): an outline lists every boundary pixel.
    let list = crate::geometry::packed_xy(
        POINT,
        points.iter().flat_map(|p| [p.x, p.y]).collect(),
        frame,
    )?;
    Ok(Value::structure(
        POLYGON,
        vec![(FieldId::from_static("vertices"), list)],
    ))
}

fn length(v: f64) -> Value {
    Value::quantity(PIXEL_LENGTH, v, &unit("px", "px", "Pixel", 1.0))
}

fn area(v: f64) -> Value {
    Value::quantity(PIXEL_AREA, v, &unit("px2", "px²", "Square Pixel", 1.0))
}

fn degrees(radians: f64) -> Value {
    Value::quantity(
        ANGLE,
        radians.to_degrees(),
        &unit("deg", "°", "Degree", std::f64::consts::PI / 180.0),
    )
}

fn optional_float(v: Option<f64>) -> Value {
    match v {
        Some(v) => Value::some(Value::Float(v)),
        None => Value::none(core_types::FLOAT.into()),
    }
}

/// A blob as a `std.blob` value in `frame`.
pub fn blob_value(blob: &Blob, frame: &str) -> Result<Value, NodeError> {
    let f = |id: &'static str, v: Value| (FieldId::from_static(id), v);
    let (bc, bw, bh) = blob.bounds;
    let (oc, ow, oh, oa) = blob.oriented;
    Ok(Value::structure(
        BLOB,
        vec![
            f("label", Value::Int(i64::from(blob.label))),
            f("pixel_count", Value::Int(blob.pixel_count as i64)),
            f("area", area(blob.area)),
            f("contour_area", area(blob.contour_area)),
            f("perimeter", length(blob.perimeter)),
            f("centroid", point_value(blob.centroid, frame)),
            f(
                "bounds",
                Value::structure(
                    RECTANGLE,
                    vec![
                        f("center", point_value(bc, frame)),
                        f("width", Value::Float(bw)),
                        f("height", Value::Float(bh)),
                    ],
                ),
            ),
            f(
                "oriented_bounds",
                Value::structure(
                    ROTATED_RECTANGLE,
                    vec![
                        f("center", point_value(oc, frame)),
                        f("width", Value::Float(ow)),
                        f("height", Value::Float(oh)),
                        f("angle", degrees(oa)),
                    ],
                ),
            ),
            f("width", length(blob.width())),
            f("height", length(blob.height())),
            f("orientation", degrees(blob.orientation)),
            f("aspect_ratio", Value::Float(blob.aspect_ratio())),
            f("circularity", Value::Float(blob.circularity())),
            f("convex_area", area(blob.convex_area)),
            f("solidity", Value::Float(blob.solidity())),
            f("extent", Value::Float(blob.extent())),
            f("equivalent_diameter", length(blob.equivalent_diameter())),
            f("holes", Value::Int(i64::from(blob.holes))),
            f("touches_border", Value::Bool(blob.touches_border)),
            f("outline", polygon_value(&blob.outline, frame)?),
            f(
                "mean_intensity",
                optional_float(blob.intensity.map(|i| i.mean)),
            ),
            f(
                "min_intensity",
                optional_float(blob.intensity.map(|i| i.min)),
            ),
            f(
                "max_intensity",
                optional_float(blob.intensity.map(|i| i.max)),
            ),
            f(
                "intensity_stddev",
                optional_float(blob.intensity.map(|i| i.stddev)),
            ),
        ],
    ))
}

/// A boundary as a `std.contour` value.
pub fn contour_value(
    points: &[Pt],
    frame: &str,
    index: usize,
    parent: Option<usize>,
    depth: usize,
) -> Result<Value, NodeError> {
    let f = |id: &'static str, v: Value| (FieldId::from_static(id), v);
    Ok(Value::structure(
        CONTOUR,
        vec![
            f("index", Value::Int(index as i64)),
            f(
                "parent",
                match parent {
                    Some(p) => Value::some(Value::Int(p as i64)),
                    None => Value::none(core_types::INT.into()),
                },
            ),
            f("depth", Value::Int(depth as i64)),
            f("hole", Value::Bool(depth % 2 == 1)),
            f("outline", polygon_value(points, frame)?),
            f("area", area(polygon_area(points))),
            f("length", length(closed_length(points))),
        ],
    ))
}

// ---------------------------------------------------------------------
// Reading values back (overlays)

fn field<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    value.as_struct().and_then(|s| s.field(name))
}

fn float_of(value: &Value) -> Option<f64> {
    match value {
        Value::Float(v) => Some(*v),
        Value::Int(v) => Some(*v as f64),
        Value::Quantity(q) => Some(q.magnitude()),
        _ => None,
    }
}

fn point_of(value: &Value) -> Option<(f64, f64, String)> {
    let x = float_of(field(value, "x")?)?;
    let y = float_of(field(value, "y")?)?;
    let frame = match field(value, "frame")? {
        Value::String(f) => f.to_string(),
        _ => return None,
    };
    Some((x, y, frame))
}

fn polyline_of(polygon: &Value) -> Option<(Vec<[f64; 2]>, String)> {
    let vertices = field(polygon, "vertices")?.as_list()?;
    let mut frame = String::from(crate::geometry::DEFAULT_FRAME);
    let mut points = Vec::new();
    if let Some(packed) = vertices.packed()
        && let (Some(x), Some(y)) = (packed.number_index("x"), packed.number_index("y"))
        && let Some(Value::String(name)) = packed.constant("frame")
    {
        points.extend((0..packed.len()).map(|i| [packed.row(i)[x], packed.row(i)[y]]));
        if !points.is_empty() {
            frame = name.to_string();
        }
        return Some((points, frame));
    }
    for v in vertices.items() {
        let (x, y, f) = point_of(v)?;
        frame = f;
        points.push([x, y]);
    }
    Some((points, frame))
}

fn outline_shape(points: Vec<[f64; 2]>) -> Shape {
    if points.len() == 1 {
        Shape::Point {
            x: points[0][0],
            y: points[0][1],
        }
    } else {
        Shape::Polyline {
            points,
            closed: true,
        }
    }
}

/// The hull edge from Start to End, dashed, and a line to the deepest
/// point.
fn defect_overlay(value: &Value) -> Result<Overlay, String> {
    let get = |name: &str| field(value, name).and_then(point_of);
    let (Some(start), Some(end), Some(deep)) = (get("start"), get("end"), get("deepest")) else {
        return Err("a convexity defect without its points".into());
    };
    let mut overlay = Overlay::new(start.2.clone())
        .with_shape(Shape::Polyline {
            points: vec![[start.0, start.1], [end.0, end.1]],
            closed: false,
        })
        .with_shape(Shape::Polyline {
            points: vec![
                [(start.0 + end.0) / 2.0, (start.1 + end.1) / 2.0],
                [deep.0, deep.1],
            ],
            closed: false,
        })
        .with_shape(Shape::Point {
            x: deep.0,
            y: deep.1,
        });
    overlay.style = Some(OverlayStyle {
        line: Some(ov_core::LineStyle::Dashed),
        ..OverlayStyle::default()
    });
    Ok(overlay)
}

pub(crate) fn blob_overlay(value: &Value) -> Result<Overlay, String> {
    let (points, frame) = field(value, "outline")
        .and_then(polyline_of)
        .ok_or("a blob without an outline")?;
    let (cx, cy, _) = field(value, "centroid")
        .and_then(point_of)
        .ok_or("a blob without a centroid")?;
    let label = match field(value, "label") {
        Some(Value::Int(l)) => *l,
        _ => 0,
    };
    let angle = field(value, "orientation")
        .and_then(float_of)
        .map(f64::to_radians)
        .unwrap_or(0.0);
    let half = field(value, "width").and_then(float_of).unwrap_or(0.0) / 2.0;
    let (dx, dy) = (angle.cos() * half, angle.sin() * half);
    Ok(Overlay::new(frame)
        .with_shape(outline_shape(points))
        .with_shape(Shape::Point { x: cx, y: cy })
        .with_shape(Shape::Polyline {
            points: vec![[cx - dx, cy - dy], [cx + dx, cy + dy]],
            closed: false,
        })
        .with_shape(Shape::Label {
            x: cx,
            y: cy,
            text: format!("#{label}"),
        }))
}

fn contour_overlay(value: &Value) -> Result<Overlay, String> {
    let (points, frame) = field(value, "outline")
        .and_then(polyline_of)
        .ok_or("a contour without an outline")?;
    let hole = matches!(field(value, "hole"), Some(Value::Bool(true)));
    let mut overlay = Overlay::new(frame).with_shape(outline_shape(points));
    if hole {
        overlay.style = Some(OverlayStyle {
            line: Some(ov_core::LineStyle::Dashed),
            ..OverlayStyle::default()
        });
    }
    Ok(overlay)
}

// ---------------------------------------------------------------------
// Registration

fn def(id: &'static str, name: &str, ty: impl Into<Type>, description: &str) -> FieldDefinition {
    FieldDefinition::new(FieldId::from_static(id), name, ty).with_description(description)
}

fn variant(id: &'static str, name: &str, description: &str) -> EnumVariant {
    EnumVariant::new(VariantId::from_static(id), name).with_description(description)
}

fn optional_float_type() -> Type {
    Type::optional(core_types::FLOAT.into())
}

pub(crate) fn register(r: &mut Registrar) -> Result<(), ov_core::RegistryError> {
    r.register_type(TypeDefinition::enumeration(
        CONNECTIVITY,
        "Connectivity",
        "Which pixels of a region touch.",
        vec![
            variant(
                "eight",
                "8-connected",
                "Pixels that share an edge or a corner.",
            ),
            variant("four", "4-connected", "Pixels that share an edge."),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        ORDER,
        "Blob Order",
        "The order blobs are listed in.",
        vec![
            variant(
                "label",
                "Label",
                "By label: the scan order of each region's first pixel.",
            ),
            variant(
                "area_descending",
                "Largest first",
                "By area, largest first.",
            ),
            variant(
                "area_ascending",
                "Smallest first",
                "By area, smallest first.",
            ),
            variant(
                "left_to_right",
                "Left to right",
                "By the x of the centroid in the frame.",
            ),
            variant(
                "top_to_bottom",
                "Top to bottom",
                "By the y of the centroid in the frame.",
            ),
        ],
    ));
    let len = || Type::from(PIXEL_LENGTH);
    let ar = || Type::from(PIXEL_AREA);
    let blob = TypeDefinition::structure(
        BLOB,
        "Blob",
        "One region of a label image or mask, measured in the image's frame (frame units: \
         pixels for an image frame). Computed from pixels: see docs/segmentation.md for each \
         formula. The label numbers the region within one result; it is not an identity across \
         runs or images.",
        vec![
            def(
                "label",
                "Label",
                core_types::INT,
                "The region's value in its label image.",
            ),
            def(
                "pixel_count",
                "Pixel Count",
                core_types::INT,
                "Pixels of the region in its label image: a count, not an area.",
            ),
            def(
                "area",
                "Area",
                ar(),
                "The area the region's pixels cover in the frame (pixel count × the area of one \
                 pixel).",
            ),
            def(
                "contour_area",
                "Contour Area",
                ar(),
                "The area inside the walk through the outer boundary pixel centres (holes \
                 included): smaller than Area by about half the perimeter, 0 for a straight \
                 line one pixel wide. Not the area of Outline where that is the boundary of \
                 the pixel cells.",
            ),
            def(
                "perimeter",
                "Perimeter",
                len(),
                "The length of the closed walk through the outer boundary pixel centres.",
            ),
            def(
                "centroid",
                "Centroid",
                POINT,
                "The mean of the pixel centres.",
            ),
            def(
                "bounds",
                "Bounds",
                RECTANGLE,
                "The axis-aligned box around the pixel squares.",
            ),
            def(
                "oriented_bounds",
                "Oriented Bounds",
                ROTATED_RECTANGLE,
                "The smallest rectangle around the pixel squares; its width is the longer side.",
            ),
            def(
                "width",
                "Width",
                len(),
                "The longer side of the oriented bounds.",
            ),
            def(
                "height",
                "Height",
                len(),
                "The shorter side of the oriented bounds.",
            ),
            def(
                "orientation",
                "Orientation",
                ANGLE,
                "The direction of the principal axis of the pixel centres (second moments), \
                 between −90° and 90°.",
            ),
            def(
                "aspect_ratio",
                "Aspect Ratio",
                core_types::FLOAT,
                "Width over height (1 for a single point).",
            ),
            def(
                "circularity",
                "Circularity",
                core_types::FLOAT,
                "4π · Contour Area / Perimeter² of the walk through boundary pixel centres, at most 1: about 0.9 for a \
                 digital disc, lower for elongated or ragged regions, 0 for a line or a pixel.",
            ),
            def(
                "convex_area",
                "Convex Area",
                ar(),
                "The area of the convex hull of the pixel squares.",
            ),
            def(
                "solidity",
                "Solidity",
                core_types::FLOAT,
                "Area over Convex Area: 1 if convex.",
            ),
            def(
                "extent",
                "Extent",
                core_types::FLOAT,
                "Area over the area of Bounds.",
            ),
            def(
                "equivalent_diameter",
                "Equivalent Diameter",
                len(),
                "The diameter of a disc of the same Area.",
            ),
            def(
                "holes",
                "Holes",
                core_types::INT,
                "Enclosed pieces of other pixels (background or other labels).",
            ),
            def(
                "touches_border",
                "Touches Border",
                core_types::BOOL,
                "Whether a pixel lies on the edge of the label image: the region may be cut off.",
            ),
            def(
                "outline",
                "Outline",
                POLYGON,
                "The outer boundary through boundary pixel centres, in order. A region whose walk \
                 through centres visits a pixel twice (one or two pixels, a line one pixel wide, \
                 a spike) has no simple polygon there: its outline is the boundary of its pixel \
                 cells (cells joined at a corner share that vertex twice).",
            ),
            def(
                "mean_intensity",
                "Mean Intensity",
                optional_float_type(),
                "Mean of the intensity image over the region (none without one).",
            ),
            def(
                "min_intensity",
                "Min Intensity",
                optional_float_type(),
                "Smallest intensity.",
            ),
            def(
                "max_intensity",
                "Max Intensity",
                optional_float_type(),
                "Largest intensity.",
            ),
            def(
                "intensity_stddev",
                "Intensity Std. Dev.",
                optional_float_type(),
                "Standard deviation of the intensity.",
            ),
        ],
    );
    r.register_type(blob.clone());
    r.register_struct_nodes(&blob, CATEGORY)?;
    let contour = TypeDefinition::structure(
        CONTOUR,
        "Contour",
        "A boundary of a region, closed, with its place in the hierarchy of boundaries: outer \
         boundaries have even depth, holes odd depth; a hole's parent is the boundary around it.",
        vec![
            def(
                "index",
                "Index",
                core_types::INT,
                "The contour's position in its collection.",
            ),
            def(
                "parent",
                "Parent",
                Type::optional(core_types::INT.into()),
                "The index of the boundary around it (none at depth 0).",
            ),
            def(
                "depth",
                "Depth",
                core_types::INT,
                "0 for outermost boundaries.",
            ),
            def(
                "hole",
                "Hole",
                core_types::BOOL,
                "Whether it bounds a hole (odd depth).",
            ),
            def(
                "outline",
                "Outline",
                POLYGON,
                "The boundary through boundary pixel centres, in order.",
            ),
            def(
                "area",
                "Area",
                ar(),
                "The area inside the outline (shoelace).",
            ),
            def(
                "length",
                "Length",
                len(),
                "The length of the closed outline.",
            ),
        ],
    );
    r.register_type(contour.clone());
    r.register_struct_nodes(&contour, CATEGORY)?;
    let defect = TypeDefinition::structure(
        DEFECT,
        "Convexity Defect",
        "A dent in a closed outline: where the outline leaves its convex hull (Start) and \
         comes back (End), and the outline point farthest from the hull edge between them \
         (Deepest) with that distance (Depth). Indices refer to the outline's vertices.",
        vec![
            def(
                "start",
                "Start",
                POINT,
                "Where the outline leaves the hull edge.",
            ),
            def("end", "End", POINT, "Where it comes back to the hull."),
            def(
                "deepest",
                "Deepest",
                POINT,
                "The outline point farthest from the hull edge.",
            ),
            def(
                "depth",
                "Depth",
                len(),
                "Distance from Deepest to the hull edge Start–End, in frame units.",
            ),
            def(
                "start_index",
                "Start Index",
                core_types::INT,
                "Vertex index of Start.",
            ),
            def(
                "end_index",
                "End Index",
                core_types::INT,
                "Vertex index of End.",
            ),
            def(
                "deepest_index",
                "Deepest Index",
                core_types::INT,
                "Vertex index of Deepest.",
            ),
        ],
    );
    r.register_type(defect.clone());
    r.register_struct_nodes(&defect, CATEGORY)?;
    r.register_overlay(OverlayDefinition::new(DEFECT, defect_overlay));
    r.register_overlay(OverlayDefinition::new(BLOB, blob_overlay));
    r.register_overlay(OverlayDefinition::new(CONTOUR, contour_overlay));
    // A contour or a blob is usable wherever a polygon is: its outline.
    let outline = |value: &Value| {
        field(value, "outline")
            .cloned()
            .ok_or_else(|| NodeError::internal("no outline"))
    };
    r.register_conversion(CONTOUR, POLYGON, true, outline);
    r.register_conversion(BLOB, POLYGON, true, outline);

    let blob_list = || Type::list(BLOB.into());
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.segment.label"),
            "Label Components",
        )
        .with_description(
            "Gives every connected region of a mask (non-zero pixels) its own \
            number, 1, 2, …, in the order in which its first pixel is met in a \
            row-by-row scan. The result is a gray32s label image (0 for the \
            background) with the size, frame and source of the mask. \
            Deterministic, for any number of regions.",
        )
        .with_category(CATEGORY)
        .with_input(InputDefinition::new(
            PortId::from_static("mask"),
            "Mask",
            core_types::IMAGE,
        ))
        .with_input(
            InputDefinition::new(
                PortId::from_static("connectivity"),
                "Connectivity",
                CONNECTIVITY,
            )
            .with_default(Literal::String("eight".into())),
        )
        .with_output(OutputDefinition::new(
            PortId::from_static("labels"),
            "Labels",
            core_types::IMAGE,
        ))
        .with_output(OutputDefinition::new(
            PortId::from_static("count"),
            "Count",
            core_types::INT,
        )),
        stateless(label_node),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.segment.blobs"),
            "Blob Analysis",
        )
        .with_description(
            "Measures connected regions and keeps those that pass the filters, \
            in the chosen order. Takes a label image (gray32s, gray16), or a \
            mask (gray8) which is first divided into regions with the chosen \
            Connectivity. Measurements are in the image's frame (see \
            docs/segmentation.md). Rejected regions are listed only when Keep \
            Rejected is on, for diagnosis.",
        )
        .with_category(CATEGORY)
        .with_input(InputDefinition::new(
            PortId::from_static("labels"),
            "Labels or Mask",
            core_types::IMAGE,
        ))
        .with_input(
            InputDefinition::new(
                PortId::from_static("intensity"),
                "Intensity",
                Type::optional(core_types::IMAGE.into()),
            )
            .with_description(
                "A single-channel image of the same size and frame for intensity statistics.",
            )
            .with_default(Literal::Null),
        )
        .with_input(
            InputDefinition::new(
                PortId::from_static("connectivity"),
                "Connectivity",
                CONNECTIVITY,
            )
            .with_default(Literal::String("eight".into())),
        )
        .with_input(range_input(
            "min_area",
            "Min Area",
            0.0,
            "Smallest Area kept (frame units²).",
        ))
        .with_input(range_input(
            "max_area",
            "Max Area",
            f64::MAX,
            "Largest Area kept.",
        ))
        .with_input(
            range_input(
                "min_circularity",
                "Min Circularity",
                0.0,
                "Smallest circularity kept.",
            )
            .advanced(),
        )
        .with_input(
            range_input(
                "max_circularity",
                "Max Circularity",
                1.0,
                "Largest circularity kept.",
            )
            .advanced(),
        )
        .with_input(
            range_input(
                "min_aspect",
                "Min Aspect Ratio",
                1.0,
                "Smallest aspect ratio kept.",
            )
            .advanced(),
        )
        .with_input(
            range_input(
                "max_aspect",
                "Max Aspect Ratio",
                f64::MAX,
                "Largest aspect ratio kept.",
            )
            .advanced(),
        )
        .with_input(
            range_input(
                "min_orientation",
                "Min Orientation (°)",
                -90.0,
                "Smallest orientation kept, degrees.",
            )
            .advanced(),
        )
        .with_input(
            range_input(
                "max_orientation",
                "Max Orientation (°)",
                90.0,
                "Largest orientation kept, degrees.",
            )
            .advanced(),
        )
        .with_input(
            range_input(
                "min_mean",
                "Min Mean Intensity",
                f64::MIN,
                "Smallest mean intensity kept (needs Intensity).",
            )
            .advanced(),
        )
        .with_input(
            range_input(
                "max_mean",
                "Max Mean Intensity",
                f64::MAX,
                "Largest mean intensity kept (needs Intensity).",
            )
            .advanced(),
        )
        .with_input(
            InputDefinition::new(
                PortId::from_static("exclude_border"),
                "Exclude Border",
                core_types::BOOL,
            )
            .with_description("Reject regions touching the image edge (possibly cut off).")
            .with_default(Literal::Bool(false)),
        )
        .with_input(
            InputDefinition::new(PortId::from_static("order"), "Order", ORDER)
                .with_default(Literal::String("label".into())),
        )
        .with_input(
            InputDefinition::new(
                PortId::from_static("max_count"),
                "Max Count",
                core_types::INT,
            )
            .with_description("Keep at most this many (after ordering); 0 keeps all.")
            .with_default(Literal::Int(0))
            .with_range(Some(0.0), None),
        )
        .with_input(
            InputDefinition::new(
                PortId::from_static("keep_rejected"),
                "Keep Rejected",
                core_types::BOOL,
            )
            .with_description("List rejected regions too (diagnostics; off in production).")
            .with_default(Literal::Bool(false))
            .advanced(),
        )
        .with_output(OutputDefinition::new(
            PortId::from_static("blobs"),
            "Blobs",
            blob_list(),
        ))
        .with_output(OutputDefinition::new(
            PortId::from_static("count"),
            "Count",
            core_types::INT,
        ))
        .with_output(
            OutputDefinition::new(PortId::from_static("labels"), "Labels", core_types::IMAGE)
                .with_description(
                    "The label image measured (gray32s, the input's frame and source): the input \
                     itself when it was one, else the mask labelled.",
                ),
        )
        .with_output(
            OutputDefinition::new(PortId::from_static("rejected"), "Rejected", blob_list())
                .with_description("Regions that failed a filter (empty unless Keep Rejected)."),
        ),
        stateless(blobs_node),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.segment.select"),
            "Select Labels",
        )
        .with_description(
            "A gray8 mask (255 inside) of the regions of a label image whose labels are \
                 those of the given blobs: the mask of what Blob Analysis kept.",
        )
        .with_category(CATEGORY)
        .with_input(InputDefinition::new(
            PortId::from_static("labels"),
            "Labels",
            core_types::IMAGE,
        ))
        .with_input(InputDefinition::new(
            PortId::from_static("blobs"),
            "Blobs",
            blob_list(),
        ))
        .with_output(OutputDefinition::new(
            PortId::from_static("mask"),
            "Mask",
            core_types::IMAGE,
        )),
        stateless(select_node),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.segment.label_mask"),
            "Label to Mask",
        )
        .with_description(
            "A gray8 mask (255 inside) of one region of a label image, of its size, frame and \
                 source.",
        )
        .with_category(CATEGORY)
        .with_input(InputDefinition::new(
            PortId::from_static("labels"),
            "Labels",
            core_types::IMAGE,
        ))
        .with_input(
            InputDefinition::new(PortId::from_static("label"), "Label", core_types::INT)
                .with_default(Literal::Int(1))
                .with_range(Some(1.0), None),
        )
        .with_output(OutputDefinition::new(
            PortId::from_static("mask"),
            "Mask",
            core_types::IMAGE,
        )),
        stateless(label_mask_node),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.segment.markers"),
            "Make Markers",
        )
        .with_description(
            "Markers for marker-based segmentation (watershed): a gray32s image whose seed \
             regions keep their labels (1…n from Seeds), whose sure background is one more \
             label (Background Label, n + 1), and whose other pixels are 0, to be decided. \
             Seeds is a label image (or a mask, labelled first with 8-connectivity); a pixel \
             both seed and background fails with `invalid-markers`. Same size and placement \
             required.",
        )
        .with_category(CATEGORY)
        .with_input(
            InputDefinition::new(PortId::from_static("seeds"), "Seeds", core_types::IMAGE)
                .with_description("Sure foreground: a label image, or a gray8 mask."),
        )
        .with_input(
            InputDefinition::new(
                PortId::from_static("background"),
                "Background",
                Type::optional(core_types::IMAGE.into()),
            )
            .with_default(Literal::Null)
            .with_description(
                "Sure background, a gray8 mask (non-zero); none for no background seed.",
            ),
        )
        .with_output(OutputDefinition::new(
            PortId::from_static("markers"),
            "Markers",
            core_types::IMAGE,
        ))
        .with_output(
            OutputDefinition::new(
                PortId::from_static("background_label"),
                "Background Label",
                core_types::INT,
            )
            .with_description("The label of the background seed (0 without one)."),
        )
        .with_output(OutputDefinition::new(
            PortId::from_static("count"),
            "Seed Count",
            core_types::INT,
        )),
        stateless(markers_node),
    );
    Ok(())
}

fn markers_node(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let seeds_image: Image = ctx.input("seeds")?;
    let seeds = if seeds_image.format() == PixelFormat::Gray8 {
        label_components(&seeds_image, Connectivity::Eight)?
    } else {
        Labels::of_image(&seeds_image)?
    };
    let background = match ctx.input_value("background")? {
        Value::Optional(o) => match o.value() {
            Some(Value::Image(i)) => Some(i.clone()),
            _ => None,
        },
        Value::Image(i) => Some(i.clone()),
        _ => None,
    };
    let mut values = seeds.values.clone();
    for v in &mut values {
        // Negative (ignored) pixels are left to be decided.
        if *v < 0 {
            *v = 0;
        }
    }
    let mut background_label = 0;
    if let Some(bg) = &background {
        if bg.format() != PixelFormat::Gray8 {
            return Err(NodeError::invalid_input(format!(
                "Make Markers: the background is a gray8 mask, not {}",
                bg.format()
            ))
            .with_code("unsupported-format"));
        }
        if (bg.width(), bg.height()) != (seeds.width, seeds.height) {
            return Err(NodeError::invalid_input(
                "Make Markers: the background mask and the seeds differ in size",
            )
            .with_code("size-mismatch"));
        }
        if bg.frame() != seeds_image.frame()
            || bg.spatial().to_frame != seeds_image.spatial().to_frame
        {
            return Err(NodeError::invalid_input(
                "Make Markers: the background mask is placed differently from the seeds",
            )
            .with_code("frame-mismatch"));
        }
        background_label = seeds.count + 1;
        for y in 0..bg.height() {
            for (x, &b) in bg.row(y as usize)[..bg.width() as usize].iter().enumerate() {
                if b == 0 {
                    continue;
                }
                let i = y as usize * seeds.width as usize + x;
                if values[i] > 0 {
                    return Err(NodeError::invalid_input(format!(
                        "Make Markers: pixel ({x}, {y}) is both a seed (label {}) and background",
                        values[i]
                    ))
                    .with_code("invalid-markers"));
                }
                values[i] = background_label;
            }
        }
    }
    let markers = Labels {
        width: seeds.width,
        height: seeds.height,
        values,
        count: seeds.count.max(background_label),
    };
    ctx.set_output("markers", markers.to_image(&seeds_image)?)?;
    ctx.set_output("background_label", Value::Int(i64::from(background_label)))?;
    ctx.set_output("count", Value::Int(i64::from(seeds.count)))
}

fn range_input(id: &'static str, name: &str, default: f64, description: &str) -> InputDefinition {
    InputDefinition::new(PortId::from_static(id), name, core_types::FLOAT)
        .with_description(description)
        .with_default(Literal::Float(default))
}

pub(crate) fn connectivity_input(ctx: &ExecContext<'_>) -> Result<Connectivity, NodeError> {
    Ok(match ctx.input_variant("connectivity")? {
        "four" => Connectivity::Four,
        _ => Connectivity::Eight,
    })
}

fn label_node(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let mask: Image = ctx.input("mask")?;
    let labels = label_components(&mask, connectivity_input(ctx)?)?;
    ctx.set_output("count", Value::Int(i64::from(labels.count)))?;
    ctx.set_output("labels", labels.to_image(&mask)?)
}

/// Labels of an input that is a label image or a mask.
fn labels_of(image: &Image, connectivity: Connectivity) -> Result<Labels, NodeError> {
    if image.format() == PixelFormat::Gray8 {
        label_components(image, connectivity)
    } else {
        Labels::of_image(image)
    }
}

fn blobs_node(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("labels")?;
    let connectivity = connectivity_input(ctx)?;
    let intensity = match ctx.input_value("intensity")? {
        Value::Optional(o) => match o.value() {
            Some(Value::Image(i)) => Some(i.clone()),
            _ => None,
        },
        Value::Image(i) => Some(i.clone()),
        _ => None,
    };
    let num = |id: &str| -> Result<f64, NodeError> {
        let v: f64 = ctx.input(id)?;
        if v.is_nan() {
            return Err(NodeError::invalid_input(format!("{id} is not a number"))
                .with_code("value-out-of-range"));
        }
        Ok(v)
    };
    let limits = [
        (num("min_area")?, num("max_area")?, "area"),
        (
            num("min_circularity")?,
            num("max_circularity")?,
            "circularity",
        ),
        (num("min_aspect")?, num("max_aspect")?, "aspect ratio"),
        (
            num("min_orientation")?,
            num("max_orientation")?,
            "orientation",
        ),
        (num("min_mean")?, num("max_mean")?, "mean intensity"),
    ];
    for (lo, hi, what) in limits {
        if lo > hi {
            return Err(NodeError::invalid_input(format!(
                "the minimum {what} {lo} is above the maximum {hi}"
            ))
            .with_code("invalid-range"));
        }
    }
    let exclude_border: bool = ctx.input("exclude_border")?;
    let keep_rejected: bool = ctx.input("keep_rejected")?;
    let max_count: i64 = ctx.input("max_count")?;
    let labels = labels_of(&image, connectivity)?;
    let all = analyze(&labels, &image, intensity.as_ref(), connectivity)?;
    let passes = |b: &Blob| {
        let values = [
            Some(b.area),
            Some(b.circularity()),
            Some(b.aspect_ratio()),
            Some(b.orientation.to_degrees()),
            b.intensity.map(|i| i.mean),
        ];
        values
            .iter()
            .zip(limits.iter())
            .all(|(v, (lo, hi, _))| match v {
                Some(v) => *v >= *lo && *v <= *hi,
                // No intensity: only the default (unbounded) range passes.
                None => *lo == f64::MIN && *hi == f64::MAX,
            })
            && !(exclude_border && b.touches_border)
    };
    let (mut kept, rejected): (Vec<Blob>, Vec<Blob>) = all.into_iter().partition(passes);
    match ctx.input_variant("order")? {
        "area_descending" => {
            kept.sort_by(|a, b| b.area.total_cmp(&a.area).then(a.label.cmp(&b.label)))
        }
        "area_ascending" => {
            kept.sort_by(|a, b| a.area.total_cmp(&b.area).then(a.label.cmp(&b.label)))
        }
        "left_to_right" => kept.sort_by(|a, b| {
            a.centroid
                .x
                .total_cmp(&b.centroid.x)
                .then(a.label.cmp(&b.label))
        }),
        "top_to_bottom" => kept.sort_by(|a, b| {
            a.centroid
                .y
                .total_cmp(&b.centroid.y)
                .then(a.label.cmp(&b.label))
        }),
        _ => {}
    }
    let mut rejected = rejected;
    if max_count > 0 && kept.len() > max_count as usize {
        let extra = kept.split_off(max_count as usize);
        rejected.extend(extra);
        rejected.sort_by_key(|b| b.label);
    }
    let frame = image.frame().to_owned();
    let to_list = |blobs: &[Blob]| -> Result<Value, NodeError> {
        let values = blobs
            .iter()
            .map(|b| blob_value(b, &frame))
            .collect::<Result<Vec<_>, _>>()?;
        Value::list(BLOB.into(), values).map_err(|e| NodeError::internal(e.to_string()))
    };
    ctx.set_output("count", Value::Int(kept.len() as i64))?;
    ctx.set_output("blobs", to_list(&kept)?)?;
    let label_image = if image.format() == PixelFormat::Gray8 {
        labels.to_image(&image)?
    } else {
        image.clone()
    };
    ctx.set_output("labels", label_image)?;
    ctx.set_output(
        "rejected",
        to_list(if keep_rejected { &rejected } else { &[] })?,
    )
}

fn mask_of(labels: &Labels, like: &Image, keep: impl Fn(i32) -> bool) -> Result<Image, NodeError> {
    let data: Vec<u8> = labels
        .values
        .iter()
        .map(|&l| if l > 0 && keep(l) { 255 } else { 0 })
        .collect();
    Image::from_vec(labels.width, labels.height, PixelFormat::Gray8, data)
        .map(|m| m.derived_from(like))
        .map_err(|e| NodeError::internal(e.to_string()))
}

fn select_node(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("labels")?;
    let labels = Labels::of_image(&image)?;
    let blobs = ctx.input_value("blobs")?;
    let mut wanted = std::collections::BTreeSet::new();
    for blob in blobs.as_list().map(|l| l.items()).into_iter().flatten() {
        if let Some(Value::Int(l)) = field(blob, "label") {
            wanted.insert(*l as i32);
        }
    }
    let mask = mask_of(&labels, &image, |l| wanted.contains(&l))?;
    ctx.set_output("mask", mask)
}

fn label_mask_node(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("labels")?;
    let label: i64 = ctx.input("label")?;
    let labels = Labels::of_image(&image)?;
    let mask = mask_of(&labels, &image, |l| i64::from(l) == label)?;
    ctx.set_output("mask", mask)
}

#[cfg(test)]
mod tests {
    use ov_core::{Affine2, ImageSpatial, PortId, VariantId};

    use super::*;
    use crate::test_support::run_node;

    /// A gray8 mask of `w`×`h` with the pixels where `inside` holds at 255.
    fn mask(w: u32, h: u32, inside: impl Fn(u32, u32) -> bool) -> Image {
        let mut data = Vec::new();
        for y in 0..h {
            for x in 0..w {
                data.push(if inside(x, y) { 255 } else { 0 });
            }
        }
        Image::from_vec(w, h, PixelFormat::Gray8, data).unwrap()
    }

    fn one(image: &Image, c: Connectivity) -> Blob {
        let labels = label_components(image, c).unwrap();
        let blobs = analyze(&labels, image, None, c).unwrap();
        assert_eq!(blobs.len(), 1, "one region expected");
        blobs.into_iter().next().unwrap()
    }

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn diagonal_pixels_are_one_region_with_eight_and_two_with_four_neighbours() {
        let m = mask(3, 3, |x, y| x == y);
        assert_eq!(label_components(&m, Connectivity::Eight).unwrap().count, 1);
        assert_eq!(label_components(&m, Connectivity::Four).unwrap().count, 3);
    }

    #[test]
    fn labels_follow_the_scan_order_of_first_pixels() {
        // A U whose arms start first (labels merged), then a dot further down
        // but further left, then a dot right of the U's top.
        let m = mask(12, 8, |x, y| {
            ((x == 3 || x == 6) && y <= 4)
                || (y == 4 && (3..=6).contains(&x))
                || (x == 0 && y == 6)
                || (x == 10 && y == 0)
        });
        let labels = label_components(&m, Connectivity::Four).unwrap();
        assert_eq!(labels.count, 3);
        assert_eq!(labels.at(3, 0), 1);
        assert_eq!(labels.at(6, 0), 1, "the arms are one region");
        assert_eq!(labels.at(10, 0), 2);
        assert_eq!(labels.at(0, 6), 3);
        assert_eq!(labels.at(0, 0), 0);
        // Deterministic.
        assert_eq!(labels, label_components(&m, Connectivity::Four).unwrap());
    }

    #[test]
    fn more_than_255_labels_keep_their_values() {
        let m = mask(40, 40, |x, y| x % 2 == 0 && y % 2 == 0);
        let labels = label_components(&m, Connectivity::Eight).unwrap();
        assert_eq!(labels.count, 400);
        let image = labels.to_image(&m).unwrap();
        assert_eq!(image.format(), PixelFormat::Gray32S);
        assert_eq!(image.scalar_at(38, 38), Some(400.0));
        assert_eq!(Labels::of_image(&image).unwrap(), labels);
        assert_eq!(
            analyze(&labels, &image, None, Connectivity::Eight)
                .unwrap()
                .len(),
            400
        );
    }

    #[test]
    fn a_rectangle_is_measured_exactly() {
        let b = one(
            &mask(10, 8, |x, y| (2..6).contains(&x) && (1..4).contains(&y)),
            Connectivity::Eight,
        );
        assert_eq!(b.pixel_count, 12);
        assert_eq!(b.area, 12.0);
        assert!(close(b.contour_area, 6.0, 1e-9), "{}", b.contour_area);
        assert!(close(b.perimeter, 10.0, 1e-9), "{}", b.perimeter);
        assert_eq!(b.centroid, Pt { x: 4.0, y: 2.5 });
        assert_eq!(b.bounds, (Pt { x: 4.0, y: 2.5 }, 4.0, 3.0));
        let (c, w, h, a) = b.oriented;
        assert!(close(c.x, 4.0, 1e-9) && close(c.y, 2.5, 1e-9));
        assert!(
            close(w, 4.0, 1e-9) && close(h, 3.0, 1e-9) && close(a, 0.0, 1e-9),
            "{:?}",
            b.oriented
        );
        assert!(close(b.convex_area, 12.0, 1e-9));
        assert!(close(b.solidity(), 1.0, 1e-9) && close(b.extent(), 1.0, 1e-9));
        assert!(close(b.orientation, 0.0, 1e-9));
        assert_eq!(b.holes, 0);
        assert!(!b.touches_border);
        assert_eq!(b.outline.len(), 10, "every boundary pixel once");
    }

    #[test]
    fn holes_are_counted() {
        let ring = mask(9, 9, |x, y| {
            (1..8).contains(&x)
                && (1..8).contains(&y)
                && !((3..6).contains(&x) && (3..6).contains(&y))
        });
        let b = one(&ring, Connectivity::Eight);
        assert_eq!(b.holes, 1);
        assert!(b.solidity() < 1.0);
        assert!(
            close(b.contour_area, 36.0, 1e-9),
            "holes are inside the outer outline"
        );
        // Two holes, one of them a single pixel.
        let two = mask(9, 5, |x, y| {
            (1..8).contains(&x) && (1..4).contains(&y) && !(y == 2 && (x == 2 || x == 5))
        });
        assert_eq!(one(&two, Connectivity::Eight).holes, 2);
        // A diagonal gap: closed for an 8-connected region, background
        // 4-connected through it? No: the hole's pixels touch only by a
        // corner, so with 8-connectivity they are two holes.
        let corner = mask(6, 6, |x, y| {
            (0..6).contains(&x)
                && (0..6).contains(&y)
                && !((x == 2 && y == 2) || (x == 3 && y == 3))
        });
        assert_eq!(one(&corner, Connectivity::Eight).holes, 2);
    }

    /// Components whose centre walk visits a pixel twice get the boundary of
    /// their cells: a simple polygon (or, for cells joined at a corner,
    /// one pinched there), never a walk out and back.
    #[test]
    fn thin_components_have_the_outline_of_their_cells() {
        let f = |v: &[(i64, i64)]| -> Vec<(f64, f64)> {
            v.iter().map(|&(x, y)| (x as f64, y as f64)).collect()
        };
        // The boundary walks Moore tracing gives: out and back.
        assert_eq!(
            cell_outline(&[(2, 1)]),
            Some(f(&[(2, 1), (3, 1), (3, 2), (2, 2)]))
        );
        assert_eq!(
            cell_outline(&[(1, 1), (2, 1), (3, 1), (2, 1)]),
            Some(f(&[(1, 1), (4, 1), (4, 2), (1, 2)]))
        );
        assert_eq!(
            cell_outline(&[(5, 0), (5, 1), (5, 2), (5, 3), (5, 2), (5, 1)]),
            Some(f(&[(5, 0), (6, 0), (6, 4), (5, 4)]))
        );
        assert_eq!(
            cell_outline(&[(0, 0), (1, 1), (2, 2), (1, 1)]),
            Some(f(&[
                (0, 0),
                (1, 0),
                (1, 1),
                (2, 1),
                (2, 2),
                (3, 2),
                (3, 3),
                (2, 3),
                (2, 2),
                (1, 2),
                (1, 1),
                (0, 1)
            ]))
        );
        assert_eq!(
            cell_outline(&[(2, 0), (1, 1), (0, 2), (1, 1)]),
            Some(f(&[
                (2, 0),
                (3, 0),
                (3, 1),
                (2, 1),
                (2, 2),
                (1, 2),
                (1, 3),
                (0, 3),
                (0, 2),
                (1, 2),
                (1, 1),
                (2, 1)
            ]))
        );
        // A bent line (the showcase's L): the walk cuts the inner corner
        // and encloses half a pixel, but it visits pixels twice.
        assert_eq!(
            cell_outline(&[(1, 1), (1, 2), (2, 3), (3, 3), (2, 3), (1, 3), (1, 2)]),
            Some(f(&[(1, 1), (2, 1), (2, 3), (4, 3), (4, 4), (1, 4)]))
        );
        // A simple walk is the outline itself.
        assert_eq!(cell_outline(&[(0, 0), (1, 0), (1, 1)]), None);
        assert_eq!(cell_outline(&[(0, 0), (1, 0), (1, 1), (0, 1)]), None);
    }

    #[test]
    fn a_disc_is_nearly_circular_and_a_line_is_not() {
        let r = 20.0f64;
        let disc = one(
            &mask(50, 50, |x, y| {
                ((f64::from(x) + 0.5 - 25.0).powi(2) + (f64::from(y) + 0.5 - 25.0).powi(2)) <= r * r
            }),
            Connectivity::Eight,
        );
        assert!(
            close(disc.area, std::f64::consts::PI * r * r, 15.0),
            "{}",
            disc.area
        );
        assert!(disc.circularity() > 0.85, "{}", disc.circularity());
        assert!(close(disc.equivalent_diameter(), 2.0 * r, 0.5));
        assert!(close(disc.aspect_ratio(), 1.0, 0.06));
        // The hull of the pixel squares spans the staircase: about 0.96.
        assert!(
            disc.solidity() > 0.95,
            "solidity {} area {} convex {}",
            disc.solidity(),
            disc.area,
            disc.convex_area
        );
        let line = one(&mask(10, 10, |x, y| x == y && x < 5), Connectivity::Eight);
        assert!(close(line.contour_area, 0.0, 1e-9));
        assert!(
            close(line.perimeter, 8.0 * 2f64.sqrt(), 1e-9),
            "{}",
            line.perimeter
        );
        assert!(
            close(line.orientation.to_degrees(), 45.0, 1e-6),
            "{}",
            line.orientation.to_degrees()
        );
        assert!(line.circularity() < 0.3);
        let dot = one(&mask(3, 3, |x, y| x == 1 && y == 1), Connectivity::Eight);
        assert_eq!(
            (dot.perimeter, dot.circularity(), dot.outline.len()),
            (0.0, 0.0, 4),
            "a single pixel: no perimeter through its centre, its cell as outline (ADR 0061)"
        );
        assert_eq!(dot.area, 1.0);
    }

    #[test]
    fn border_contact_is_reported() {
        let m = mask(6, 6, |x, y| (x <= 1 && y <= 1) || (x == 3 && y == 3));
        let labels = label_components(&m, Connectivity::Eight).unwrap();
        let blobs = analyze(&labels, &m, None, Connectivity::Eight).unwrap();
        assert!(blobs[0].touches_border);
        assert!(!blobs[1].touches_border);
    }

    #[test]
    fn measurements_are_in_the_frame_of_a_crop_or_a_resized_image() {
        let base = mask(10, 8, |x, y| (2..6).contains(&x) && (1..4).contains(&y));
        let crop = base.with_spatial(ImageSpatial::at("cam", 100.0, 50.0));
        let b = one(&crop, Connectivity::Eight);
        assert_eq!(b.centroid, Pt { x: 104.0, y: 52.5 });
        assert_eq!(b.area, 12.0);
        // Half resolution: one pixel covers 2×2 units of the frame.
        let half = base.with_spatial(ImageSpatial::default().resampled(&Affine2 {
            a: 2.0,
            b: 0.0,
            c: 0.0,
            d: 2.0,
            tx: 0.0,
            ty: 0.0,
        }));
        let b = one(&half, Connectivity::Eight);
        assert_eq!(b.centroid, Pt { x: 8.0, y: 5.0 });
        assert_eq!(b.area, 48.0);
        assert!(close(b.perimeter, 20.0, 1e-9));
        assert!(close(b.width(), 8.0, 1e-9) && close(b.height(), 6.0, 1e-9));
    }

    #[test]
    fn intensity_statistics_use_the_region_only() {
        let m = mask(4, 1, |x, _| x >= 2);
        let gray = Image::from_vec(4, 1, PixelFormat::Gray8, vec![200, 200, 10, 30]).unwrap();
        let labels = label_components(&m, Connectivity::Eight).unwrap();
        let b = &analyze(&labels, &m, Some(&gray), Connectivity::Eight).unwrap()[0];
        assert_eq!(
            b.intensity,
            Some(Intensity {
                mean: 20.0,
                min: 10.0,
                max: 30.0,
                stddev: 10.0
            })
        );
        let other = gray.with_frame("elsewhere");
        let error = analyze(&labels, &m, Some(&other), Connectivity::Eight).unwrap_err();
        assert_eq!(error.code.as_deref(), Some("frame-mismatch"));
    }

    fn output(outputs: &[(PortId, Value)], port: &str) -> Value {
        outputs
            .iter()
            .find(|(p, _)| p.as_str() == port)
            .unwrap()
            .1
            .clone()
    }

    fn labels_of_list(list: &Value) -> Vec<i64> {
        list.as_list()
            .unwrap()
            .items()
            .iter()
            .map(|b| match field(b, "label") {
                Some(Value::Int(l)) => *l,
                _ => panic!("no label"),
            })
            .collect()
    }

    #[test]
    fn blob_analysis_filters_orders_and_keeps_rejected_only_on_request() {
        // Three squares of 1, 4 and 9 pixels, and one touching the border.
        let m = mask(20, 6, |x, y| {
            (x == 1 && y == 2)
                || ((4..6).contains(&x) && (2..4).contains(&y))
                || ((8..11).contains(&x) && (1..4).contains(&y))
                || (x == 19 && y == 5)
        });
        let order = |id: &'static str| Value::enumeration(ORDER, VariantId::from_static(id));
        let out = run_node(
            "std.segment.blobs",
            &[
                ("labels", Value::Image(m.clone())),
                ("min_area", Value::Float(2.0)),
                ("order", order("area_descending")),
            ],
        )
        .unwrap();
        // Scan order: the 9-pixel square (y 1) is 1, the dot 2, the 4-pixel
        // square 3, the border pixel 4.
        assert_eq!(labels_of_list(&output(&out, "blobs")), vec![1, 3]);
        assert!(matches!(output(&out, "count"), Value::Int(2)));
        assert!(labels_of_list(&output(&out, "rejected")).is_empty());
        let out = run_node(
            "std.segment.blobs",
            &[
                ("labels", Value::Image(m.clone())),
                ("exclude_border", Value::Bool(true)),
                ("max_count", Value::Int(1)),
                ("order", order("area_ascending")),
                ("keep_rejected", Value::Bool(true)),
            ],
        )
        .unwrap();
        assert_eq!(labels_of_list(&output(&out, "blobs")), vec![2]);
        assert_eq!(labels_of_list(&output(&out, "rejected")), vec![1, 3, 4]);
        let blob = &output(&out, "blobs").as_list().unwrap().items()[0].clone();
        assert!(
            matches!(field(blob, "mean_intensity"), Some(Value::Optional(o)) if o.value().is_none())
        );
        let error = run_node(
            "std.segment.blobs",
            &[
                ("labels", Value::Image(m.clone())),
                ("min_area", Value::Float(5.0)),
                ("max_area", Value::Float(1.0)),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("invalid-range"));
    }

    #[test]
    fn a_blob_is_a_polygon_where_one_is_expected() {
        let m = mask(5, 5, |x, y| (1..4).contains(&x) && (1..4).contains(&y));
        let out = run_node("std.segment.blobs", &[("labels", Value::Image(m))]).unwrap();
        let blob = output(&out, "blobs").as_list().unwrap().items()[0].clone();
        let mut registry = ov_core::Registry::with_core().unwrap();
        registry.load(&crate::StdExtension).unwrap();
        let polygon = registry
            .conversion(&BLOB, &POLYGON)
            .unwrap()
            .apply(&blob)
            .unwrap();
        assert_eq!(polygon.value_type(), Type::from(POLYGON));
        assert_eq!(
            field(&polygon, "vertices")
                .unwrap()
                .as_list()
                .unwrap()
                .items()
                .len(),
            8
        );
    }

    #[test]
    fn labels_become_masks() {
        let m = mask(6, 1, |x, _| x != 2);
        let out = run_node(
            "std.segment.label",
            &[("mask", Value::Image(m.with_frame("cam")))],
        )
        .unwrap();
        assert!(matches!(output(&out, "count"), Value::Int(2)));
        let Value::Image(labels) = output(&out, "labels") else {
            panic!()
        };
        assert_eq!(labels.frame(), "cam");
        let out = run_node(
            "std.segment.label_mask",
            &[
                ("labels", Value::Image(labels.clone())),
                ("label", Value::Int(2)),
            ],
        )
        .unwrap();
        let Value::Image(one) = output(&out, "mask") else {
            panic!()
        };
        assert_eq!(one.data(), &[0, 0, 0, 255, 255, 255]);
        assert_eq!(one.frame(), "cam");
    }

    #[test]
    fn markers_keep_seed_labels_and_add_one_background_label() {
        // Two seed blobs in a mask; background on the right edge column.
        let seeds = mask(6, 3, |x, y| (x == 0 && y == 0) || (x == 3 && y == 1));
        let background = mask(6, 3, |x, _| x == 5);
        let out = run_node(
            "std.segment.markers",
            &[
                ("seeds", Value::Image(seeds.clone())),
                ("background", Value::some(Value::Image(background))),
            ],
        )
        .unwrap();
        let get = |port: &str| {
            out.iter()
                .find(|(p, _)| p.as_str() == port)
                .unwrap()
                .1
                .clone()
        };
        let Value::Image(markers) = get("markers") else {
            panic!()
        };
        let labels = Labels::of_image(&markers).unwrap();
        assert_eq!(labels.at(0, 0), 1);
        assert_eq!(labels.at(3, 1), 2);
        assert_eq!(labels.at(5, 2), 3);
        assert_eq!(labels.at(1, 1), 0, "undecided");
        assert!(matches!(get("background_label"), Value::Int(3)));
        assert_eq!(markers.source(), seeds.source());
        // A pixel that is both is refused.
        let overlap = mask(6, 3, |x, _| x == 0);
        let error = run_node(
            "std.segment.markers",
            &[
                ("seeds", Value::Image(seeds)),
                ("background", Value::some(Value::Image(overlap))),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("invalid-markers"));
    }

    #[test]
    fn regions_across_bands_are_measured_as_one() {
        // Columns, a frame around all and specks: 700 rows are several bands.
        let (w, h) = (97usize, 700usize);
        let pixels: Vec<u8> = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                let frame = x == 1 || x == w - 2 || y == 1 || y == h - 2;
                let column = (10..80).contains(&x) && x % 20 < 9 && (30..h - 40).contains(&y);
                let speck = x == 85 && y % 13 == 5;
                u8::from(frame || column || speck) * 255
            })
            .collect();
        let mask = Image::from_vec(w as u32, h as u32, PixelFormat::Gray8, pixels).unwrap();
        let labels = label_components(&mask, Connectivity::Eight).unwrap();
        // With intensities rows are added one after the other, without in bands.
        let in_turn = analyze(&labels, &mask, Some(&mask), Connectivity::Eight).unwrap();
        let in_bands = analyze(&labels, &mask, None, Connectivity::Eight).unwrap();
        assert!(in_bands.len() > 50, "{}", in_bands.len());
        let without: Vec<Blob> = in_turn
            .into_iter()
            .map(|b| Blob {
                intensity: None,
                ..b
            })
            .collect();
        assert_eq!(in_bands, without);
        // By hand: one column of nine by h − 70 pixels.
        let column = in_bands.iter().find(|b| b.bounds.1 == 9.0).unwrap();
        assert_eq!(column.pixel_count, 9 * (h as u64 - 70));
        assert_eq!(column.centroid.y, (30.0 + (h as f64 - 40.0)) / 2.0);
    }

    #[test]
    fn values_alike_are_counted_to_the_first_other() {
        for n in [1usize, 2, 15, 16, 17, 40] {
            let mut row = vec![7; n];
            assert_eq!(alike(&row), n);
            row.extend([0; 20]);
            assert_eq!(alike(&row), n);
        }
    }
}
