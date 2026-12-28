//! Binary masks: which pixels of an image belong to one thing.
//!
//! A [`Mask`] covers a raster of a known size and holds the set pixels as
//! horizontal spans, so a small region of a large image is small, and an
//! edit costs what it changes rather than what the image measures. A pixel
//! (x, y) covers the square from (x, y) to (x + 1, y + 1); geometry selects
//! the pixels whose centres it contains, by the even-odd rule, as
//! everywhere in OpenVision.
//!
//! A mask says nothing about classes: one mask per region or instance, so
//! overlapping instances stay apart. Its text form ([`Mask::encode`]) is the
//! lengths of alternating runs of unset and set pixels, row by row, in the
//! printable base-32 digits COCO uses for its run lengths (without COCO's
//! differences, and by rows where COCO goes by columns; see
//! [`Mask::to_coco`] for the exchange form).

use std::collections::BTreeMap;

use crate::image::{Image, PixelFormat};

/// Largest side of a mask, in pixels.
pub const MAX_MASK_SIDE: u32 = 65_535;

/// Set pixels `start..end` of one row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Span {
    pub row: u32,
    pub start: u32,
    pub end: u32,
}

/// Why a mask could not be made.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MaskError {
    #[error("a mask of {0} × {1} pixels: each side is 1 to {MAX_MASK_SIDE}")]
    Size(u32, u32),
    #[error("the masks cover rasters of {0} × {1} and {2} × {3} pixels")]
    Mismatch(u32, u32, u32, u32),
    #[error("the run lengths are damaged: {0}")]
    Runs(&'static str),
    #[error("{0}")]
    Image(String),
    #[error("a coordinate is not finite")]
    NotFinite,
}

/// How two masks combine ([`Mask::combine`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskOp {
    Union,
    Intersection,
    /// The pixels of the first that are not in the second.
    Difference,
}

/// A set of pixels of a `width` × `height` raster.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mask {
    width: u32,
    height: u32,
    /// Sorted by row and start; spans of a row neither touch nor overlap.
    spans: Vec<Span>,
}

impl Mask {
    /// No pixel set.
    pub fn empty(width: u32, height: u32) -> Result<Self, MaskError> {
        if !(1..=MAX_MASK_SIDE).contains(&width) || !(1..=MAX_MASK_SIDE).contains(&height) {
            return Err(MaskError::Size(width, height));
        }
        Ok(Self {
            width,
            height,
            spans: Vec::new(),
        })
    }

    /// The pixels of `spans` (in any order, overlapping or not) that lie in
    /// the raster.
    pub fn from_spans(width: u32, height: u32, mut spans: Vec<Span>) -> Result<Self, MaskError> {
        let mut mask = Self::empty(width, height)?;
        spans.sort_unstable();
        for span in spans {
            if span.row >= height {
                continue;
            }
            let (start, end) = (span.start.min(width), span.end.min(width));
            if start >= end {
                continue;
            }
            match mask.spans.last_mut() {
                Some(last) if last.row == span.row && start <= last.end => {
                    last.end = last.end.max(end);
                }
                _ => mask.spans.push(Span {
                    row: span.row,
                    start,
                    end,
                }),
            }
        }
        Ok(mask)
    }

    /// The non-zero pixels of a one-channel 8-bit image.
    pub fn from_image(image: &Image) -> Result<Self, MaskError> {
        Self::from_pixels(image, |v| v != 0)
    }

    /// The pixels of a one-channel 8-bit image `selected` says yes to: a
    /// class of a label map, for example.
    pub fn from_pixels(image: &Image, selected: impl Fn(u8) -> bool) -> Result<Self, MaskError> {
        if image.format() != PixelFormat::Gray8 {
            return Err(MaskError::Image(format!(
                "a mask image is gray8, not {}",
                image.format()
            )));
        }
        let mut mask = Self::empty(image.width(), image.height())?;
        for (row, pixels) in image.rows().enumerate() {
            let mut x = 0;
            while x < pixels.len() {
                if !selected(pixels[x]) {
                    x += 1;
                    continue;
                }
                let start = x;
                while x < pixels.len() && selected(pixels[x]) {
                    x += 1;
                }
                mask.spans.push(Span {
                    row: row as u32,
                    start: start as u32,
                    end: x as u32,
                });
            }
        }
        Ok(mask)
    }

    /// The pixels whose centres closed `contours` contain, by the even-odd
    /// rule: a contour inside another cuts a hole.
    pub fn from_contours(
        width: u32,
        height: u32,
        contours: &[Vec<[f64; 2]>],
    ) -> Result<Self, MaskError> {
        Self::empty(width, height)?;
        let mut crossings: BTreeMap<u32, Vec<f64>> = BTreeMap::new();
        for contour in contours {
            if contour.iter().flatten().any(|v| !v.is_finite()) {
                return Err(MaskError::NotFinite);
            }
            for (i, a) in contour.iter().enumerate() {
                let b = contour[(i + 1) % contour.len()];
                let (top, bottom) = if a[1] <= b[1] { (*a, b) } else { (b, *a) };
                // Rows whose centre lies in [top, bottom).
                let first = (top[1] - 0.5).ceil().max(0.0);
                let last = (bottom[1] - 0.5).ceil().min(f64::from(height));
                let mut row = first;
                while row < last {
                    let t = (row + 0.5 - top[1]) / (bottom[1] - top[1]);
                    crossings
                        .entry(row as u32)
                        .or_default()
                        .push(top[0] + t * (bottom[0] - top[0]));
                    row += 1.0;
                }
            }
        }
        let column = |x: f64| (x - 0.5).ceil().clamp(0.0, f64::from(width)) as u32;
        let mut spans = Vec::new();
        for (row, mut xs) in crossings {
            xs.sort_by(f64::total_cmp);
            for pair in xs.chunks_exact(2) {
                spans.push(Span {
                    row,
                    start: column(pair[0]),
                    end: column(pair[1]),
                });
            }
        }
        Self::from_spans(width, height, spans)
    }

    /// What a round brush of `radius` pixels covers along `path`: the
    /// pixels whose centres are within `radius` of it, and always the
    /// pixels the path itself goes through, however small the brush.
    pub fn from_stroke(
        width: u32,
        height: u32,
        path: &[[f64; 2]],
        radius: f64,
    ) -> Result<Self, MaskError> {
        if !radius.is_finite() || path.iter().flatten().any(|v| !v.is_finite()) {
            return Err(MaskError::NotFinite);
        }
        Self::empty(width, height)?;
        let radius = radius.max(0.0);
        let mut spans = Vec::new();
        let single = [path.first().copied().unwrap_or_default(); 2];
        let segments: Vec<&[[f64; 2]]> = match path.len() {
            0 => Vec::new(),
            1 => vec![&single],
            _ => path.windows(2).collect(),
        };
        for segment in segments {
            let ([ax, ay], [bx, by]) = (segment[0], segment[1]);
            trace(segment, width, height, &mut spans);
            let first = (ay.min(by) - radius - 0.5).ceil().max(0.0);
            let last = (ay.max(by) + radius - 0.5)
                .floor()
                .min(f64::from(height) - 1.0);
            let n = (bx - ax).hypot(by - ay);
            let mut row = first;
            while row <= last {
                // The capsule around the segment is convex, so a row of it
                // is one interval: of the two end discs and the band between.
                let y = row + 0.5;
                let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
                for (cx, cy) in [(ax, ay), (bx, by)] {
                    let d = radius * radius - (y - cy) * (y - cy);
                    if d >= 0.0 {
                        low = low.min(cx - d.sqrt());
                        high = high.max(cx + d.sqrt());
                    }
                }
                if n > 0.0 {
                    let (nx, ny) = ((ay - by) / n * radius, (bx - ax) / n * radius);
                    let corners = [
                        (ax + nx, ay + ny),
                        (bx + nx, by + ny),
                        (bx - nx, by - ny),
                        (ax - nx, ay - ny),
                    ];
                    for (i, (px, py)) in corners.iter().enumerate() {
                        let (qx, qy) = corners[(i + 1) % 4];
                        if (qy - py).abs() > 1e-12 && (py.min(qy)..=py.max(qy)).contains(&y) {
                            let x = px + (y - py) / (qy - py) * (qx - px);
                            low = low.min(x);
                            high = high.max(x);
                        }
                    }
                }
                if low <= high {
                    let limit = f64::from(width);
                    spans.push(Span {
                        row: row as u32,
                        start: (low - 0.5).ceil().clamp(0.0, limit) as u32,
                        end: ((high - 0.5).floor() + 1.0).clamp(0.0, limit) as u32,
                    });
                }
                row += 1.0;
            }
        }
        Self::from_spans(width, height, spans)
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn spans(&self) -> &[Span] {
        &self.spans
    }

    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }

    /// Set pixels.
    pub fn area(&self) -> u64 {
        self.spans.iter().map(|s| u64::from(s.end - s.start)).sum()
    }

    /// Left, top, right and bottom of the set pixels (right and bottom
    /// exclusive); `None` when there are none.
    pub fn bounds(&self) -> Option<[u32; 4]> {
        let (first, last) = (self.spans.first()?, self.spans.last()?);
        let left = self.spans.iter().map(|s| s.start).min()?;
        let right = self.spans.iter().map(|s| s.end).max()?;
        Some([left, first.row, right, last.row + 1])
    }

    /// The mean of the set pixels' centres.
    pub fn centroid(&self) -> Option<[f64; 2]> {
        let (mut x, mut y, mut n) = (0.0, 0.0, 0.0);
        for s in &self.spans {
            let length = f64::from(s.end - s.start);
            x += length * (f64::from(s.start) + f64::from(s.end)) / 2.0;
            y += length * (f64::from(s.row) + 0.5);
            n += length;
        }
        (n > 0.0).then_some([x / n, y / n])
    }

    pub fn contains(&self, x: u32, y: u32) -> bool {
        let after = self.spans.partition_point(|s| (s.row, s.start) <= (y, x));
        after > 0 && {
            let s = self.spans[after - 1];
            s.row == y && x < s.end
        }
    }

    fn row_ranges(&self) -> impl Iterator<Item = (u32, &[Span])> {
        self.spans
            .chunk_by(|a, b| a.row == b.row)
            .map(|row| (row[0].row, row))
    }

    fn rows(&self) -> BTreeMap<u32, &[Span]> {
        self.row_ranges().collect()
    }

    /// The same raster with other spans, which must be sorted and apart.
    fn with(&self, spans: Vec<Span>) -> Mask {
        Mask {
            width: self.width,
            height: self.height,
            spans,
        }
    }

    /// Both masks combined; they cover rasters of the same size.
    pub fn combine(&self, other: &Mask, op: MaskOp) -> Result<Mask, MaskError> {
        self.check_size(other)?;
        Ok(match op {
            MaskOp::Union => {
                let mut all = self.spans.clone();
                all.extend_from_slice(&other.spans);
                Self::from_spans(self.width, self.height, all)?
            }
            MaskOp::Intersection => self.with(self.overlaps(other).collect()),
            MaskOp::Difference => {
                let cut = other.rows();
                let mut left = Vec::with_capacity(self.spans.len());
                for (row, spans) in self.row_ranges() {
                    let others = cut.get(&row).copied().unwrap_or_default();
                    left.extend(
                        uncovered(spans, others)
                            .into_iter()
                            .map(|(start, end)| Span { row, start, end }),
                    );
                }
                self.with(left)
            }
        })
    }

    fn check_size(&self, other: &Mask) -> Result<(), MaskError> {
        if (self.width, self.height) == (other.width, other.height) {
            Ok(())
        } else {
            Err(MaskError::Mismatch(
                self.width,
                self.height,
                other.width,
                other.height,
            ))
        }
    }

    /// The spans two masks share, in order.
    fn overlaps<'a>(&'a self, other: &'a Mask) -> impl Iterator<Item = Span> + 'a {
        let (mut i, mut j) = (0, 0);
        std::iter::from_fn(move || {
            while let (Some(a), Some(b)) = (self.spans.get(i), other.spans.get(j)) {
                let (start, end) = (a.start.max(b.start), a.end.min(b.end));
                let found = a.row == b.row && start < end;
                let row = a.row;
                if (a.row, a.end) <= (b.row, b.end) {
                    i += 1;
                } else {
                    j += 1;
                }
                if found {
                    return Some(Span { row, start, end });
                }
            }
            None
        })
    }

    /// Pixels set in both.
    pub fn intersection_area(&self, other: &Mask) -> Result<u64, MaskError> {
        self.check_size(other)?;
        Ok(self
            .overlaps(other)
            .map(|s| u64::from(s.end - s.start))
            .sum())
    }

    /// Intersection over union; `None` when both are empty.
    pub fn iou(&self, other: &Mask) -> Result<Option<f64>, MaskError> {
        let shared = self.intersection_area(other)?;
        let union = self.area() + other.area() - shared;
        Ok((union > 0).then_some(shared as f64 / union as f64))
    }

    /// The set pixels as a gray8 image, `value` on 0.
    pub fn to_image(&self, value: u8) -> Result<Image, MaskError> {
        let mut data = vec![0u8; self.width as usize * self.height as usize];
        self.paint(&mut data, value);
        Image::from_vec(self.width, self.height, PixelFormat::Gray8, data)
            .map_err(|e| MaskError::Image(e.to_string()))
    }

    /// Writes `value` at the set pixels of a tightly packed raster of the
    /// mask's size: label maps are built this way.
    pub fn paint(&self, raster: &mut [u8], value: u8) {
        for s in &self.spans {
            let row = s.row as usize * self.width as usize;
            if let Some(pixels) = raster.get_mut(row + s.start as usize..row + s.end as usize) {
                pixels.fill(value);
            }
        }
    }

    /// The 4-connected pixels around (x, y) that have the same state as it:
    /// what a fill tool changes. Empty outside the raster.
    pub fn connected(&self, x: u32, y: u32) -> Mask {
        if x >= self.width || y >= self.height {
            return self.with(Vec::new());
        }
        if self.contains(x, y) {
            self.component(x, y)
        } else {
            self.inverted().component(x, y)
        }
    }

    /// The 4-connected set pixels around a set pixel.
    fn component(&self, x: u32, y: u32) -> Mask {
        let mut offsets: BTreeMap<u32, usize> = BTreeMap::new();
        for (i, s) in self.spans.iter().enumerate() {
            offsets.entry(s.row).or_insert(i);
        }
        let mut taken = vec![false; self.spans.len()];
        let mut open = vec![(y, x, x + 1)];
        while let Some((row, start, end)) = open.pop() {
            let Some(&first) = offsets.get(&row) else {
                continue;
            };
            for (i, s) in self.spans.iter().enumerate().skip(first) {
                if s.row != row || s.start >= end {
                    break;
                }
                if s.end > start && !taken[i] {
                    taken[i] = true;
                    open.push((row + 1, s.start, s.end));
                    if let Some(above) = row.checked_sub(1) {
                        open.push((above, s.start, s.end));
                    }
                }
            }
        }
        let spans = self.spans.iter().zip(&taken);
        self.with(spans.filter(|(_, t)| **t).map(|(s, _)| *s).collect())
    }

    /// The set pixels with every enclosed unset area filled.
    pub fn filled(&self) -> Mask {
        let outside = self.inverted();
        let mut open = self.with(Vec::new());
        for s in &outside.spans {
            let border =
                s.row == 0 || s.row + 1 == self.height || s.start == 0 || s.end == self.width;
            if border && !open.contains(s.start, s.row) {
                let mut spans = open.spans;
                spans.extend(outside.component(s.start, s.row).spans);
                spans.sort_unstable();
                open = self.with(spans);
            }
        }
        open.inverted()
    }

    /// The unset pixels.
    pub fn inverted(&self) -> Mask {
        let rows = self.rows();
        let mut spans = Vec::with_capacity(self.spans.len() + self.height as usize);
        for row in 0..self.height {
            let whole = [Span {
                row,
                start: 0,
                end: self.width,
            }];
            let set = rows.get(&row).copied().unwrap_or_default();
            spans.extend(uncovered(&whole, set).into_iter().map(|(start, end)| Span {
                row,
                start,
                end,
            }));
        }
        self.with(spans)
    }

    /// The set pixels moved by whole pixels; what leaves the raster is
    /// dropped.
    pub fn shifted(&self, dx: i64, dy: i64) -> Mask {
        let clamp = |v: i64| v.clamp(0, i64::from(self.width)) as u32;
        let moved = self.spans.iter().filter_map(|s| {
            let row = i64::from(s.row).saturating_add(dy);
            let start = clamp(i64::from(s.start).saturating_add(dx));
            let end = clamp(i64::from(s.end).saturating_add(dx));
            let inside = (0..i64::from(self.height)).contains(&row) && start < end;
            inside.then_some(Span {
                row: row as u32,
                start,
                end,
            })
        });
        self.with(moved.collect())
    }

    /// The mask on another raster: a pixel of the result is set when the
    /// point `old` gives for its centre falls on a set pixel (nearest
    /// neighbour: no half-set pixels are invented).
    pub fn resampled(
        &self,
        width: u32,
        height: u32,
        old: impl Fn(f64, f64) -> Option<(f64, f64)>,
    ) -> Result<Mask, MaskError> {
        let mut result = Self::empty(width, height)?;
        let set = |x: u32, y: u32| {
            old(f64::from(x) + 0.5, f64::from(y) + 0.5).is_some_and(|(u, v)| {
                u >= 0.0
                    && v >= 0.0
                    && u < f64::from(self.width)
                    && v < f64::from(self.height)
                    && self.contains(u as u32, v as u32)
            })
        };
        for row in 0..height {
            let mut start = None;
            for x in 0..=width {
                match (x < width && set(x, row), start) {
                    (true, None) => start = Some(x),
                    (false, Some(from)) => {
                        result.spans.push(Span {
                            row,
                            start: from,
                            end: x,
                        });
                        start = None;
                    }
                    _ => {}
                }
            }
        }
        Ok(result)
    }

    /// The outlines of the set pixels, along pixel edges: closed contours
    /// that, filled by the even-odd rule, give the mask back exactly.
    pub fn contours(&self) -> Vec<Vec<[f64; 2]>> {
        // Directed edges with the set pixels on the right, by start corner.
        let mut edges: BTreeMap<(u32, u32), Vec<(u32, u32)>> = BTreeMap::new();
        let mut edge = |from: (u32, u32), to: (u32, u32)| {
            edges.entry(from).or_default().push(to);
        };
        let rows = self.rows();
        for (&row, &spans) in &rows {
            for s in spans {
                edge((s.start, row + 1), (s.start, row));
                edge((s.end, row), (s.end, row + 1));
            }
            let above = row.checked_sub(1).and_then(|r| rows.get(&r)).copied();
            for (a, b) in uncovered(spans, above.unwrap_or_default()) {
                edge((a, row), (b, row));
            }
            let below = rows.get(&(row + 1)).copied();
            for (a, b) in uncovered(spans, below.unwrap_or_default()) {
                edge((b, row + 1), (a, row + 1));
            }
        }
        let mut contours = Vec::new();
        while let Some((&begin, _)) = edges.iter().next() {
            let mut corners: Vec<(u32, u32)> = vec![begin];
            let (mut at, mut from) = (begin, None);
            while let Some(next) = edges.get_mut(&at) {
                // Where two set pixels touch at a corner only, turning right
                // keeps them apart (4-connected).
                let pick = from
                    .and_then(|previous| next.iter().position(|to| turns_right(previous, at, *to)))
                    .unwrap_or(0);
                let to = next.swap_remove(pick);
                if next.is_empty() {
                    edges.remove(&at);
                }
                from = Some(at);
                at = to;
                if at == begin {
                    break;
                }
                corners.push(at);
            }
            contours.push(straightened(&corners));
        }
        contours
    }

    /// The text form: see the module description.
    pub fn encode(&self) -> String {
        let mut text = String::new();
        let mut position = 0u64;
        for s in &self.spans {
            let start = u64::from(s.row) * u64::from(self.width) + u64::from(s.start);
            let length = u64::from(s.end - s.start);
            push_digits(&mut text, (start - position) as i64);
            push_digits(&mut text, length as i64);
            position = start + length;
        }
        text
    }

    /// Reads what [`Mask::encode`] wrote.
    pub fn decode(width: u32, height: u32, text: &str) -> Result<Self, MaskError> {
        let counts = digits(text)?;
        if counts.len() % 2 != 0 {
            return Err(MaskError::Runs("a run of set pixels is missing"));
        }
        Self::from_counts(width, height, &counts)
    }

    /// Row-major alternating counts, beginning with unset pixels.
    fn from_counts(width: u32, height: u32, counts: &[i64]) -> Result<Self, MaskError> {
        Self::empty(width, height)?;
        let (w, total) = (u64::from(width), u64::from(width) * u64::from(height));
        let mut spans = Vec::new();
        let mut position = 0u64;
        for (i, count) in counts.iter().enumerate() {
            let count =
                u64::try_from(*count).map_err(|_| MaskError::Runs("a run length is negative"))?;
            let end = position
                .checked_add(count)
                .filter(|end| *end <= total)
                .ok_or(MaskError::Runs("the runs are longer than the raster"))?;
            let mut at = position;
            while i % 2 == 1 && at < end {
                let row = at / w;
                let stop = end.min((row + 1) * w);
                spans.push(Span {
                    row: row as u32,
                    start: (at - row * w) as u32,
                    end: (stop - row * w) as u32,
                });
                at = stop;
            }
            position = end;
        }
        Self::from_spans(width, height, spans)
    }

    /// Rows and columns exchanged.
    fn transposed(&self) -> Mask {
        let mut spans = Vec::new();
        // The columns set in the row before, each with the row it began.
        let mut open: BTreeMap<u32, u32> = BTreeMap::new();
        let mut before: (Option<u32>, &[Span]) = (None, &[]);
        let mut close = |open: &mut BTreeMap<u32, u32>, gone: Vec<(u32, u32)>, end: u32| {
            for x in gone.into_iter().flat_map(|(a, b)| a..b) {
                if let Some(start) = open.remove(&x) {
                    spans.push(Span { row: x, start, end });
                }
            }
        };
        for (row, current) in self.row_ranges() {
            let (previous_row, mut previous) = before;
            if let Some(last) = previous_row.filter(|r| r + 1 != row) {
                close(&mut open, uncovered(previous, &[]), last + 1);
                previous = &[];
            }
            close(&mut open, uncovered(previous, current), row);
            for x in uncovered(current, previous)
                .into_iter()
                .flat_map(|(a, b)| a..b)
            {
                open.insert(x, row);
            }
            before = (Some(row), current);
        }
        if let (Some(last), previous) = before {
            close(&mut open, uncovered(previous, &[]), last + 1);
        }
        spans.sort_unstable();
        Mask {
            width: self.height,
            height: self.width,
            spans,
        }
    }

    /// COCO's run lengths: alternating counts of unset and set pixels,
    /// column by column, beginning with the unset ones.
    pub fn to_coco_counts(&self) -> Vec<u64> {
        let columns = self.transposed();
        let total = u64::from(self.width) * u64::from(self.height);
        let mut counts: Vec<u64> = Vec::new();
        let mut position = 0u64;
        for s in &columns.spans {
            let start = u64::from(s.row) * u64::from(self.height) + u64::from(s.start);
            let length = u64::from(s.end - s.start);
            match counts.last_mut() {
                // Set to the end of one column and from the top of the next.
                Some(last) if start == position => *last += length,
                _ => counts.extend([start - position, length]),
            }
            position = start + length;
        }
        if position < total {
            counts.push(total - position);
        }
        counts
    }

    /// COCO's compressed run-length string (`rleToString` of its mask API).
    pub fn to_coco(&self) -> String {
        let counts = self.to_coco_counts();
        let mut text = String::new();
        for (i, count) in counts.iter().enumerate() {
            let before = if i > 2 { counts[i - 2] as i64 } else { 0 };
            push_digits(&mut text, *count as i64 - before);
        }
        text
    }

    /// Reads COCO's compressed run-length string.
    pub fn from_coco(width: u32, height: u32, text: &str) -> Result<Self, MaskError> {
        let mut counts = digits(text)?;
        for i in 3..counts.len() {
            counts[i] = counts[i].saturating_add(counts[i - 2]);
        }
        Self::from_coco_counts(width, height, &counts)
    }

    /// Reads COCO's uncompressed run lengths.
    pub fn from_coco_counts(width: u32, height: u32, counts: &[i64]) -> Result<Self, MaskError> {
        let total = counts.iter().fold(0i64, |sum, c| sum.saturating_add(*c));
        if total != i64::from(width) * i64::from(height) {
            return Err(MaskError::Runs("the runs do not add up to the raster"));
        }
        Ok(Self::from_counts(height, width, counts)?.transposed())
    }
}

/// The pixels a segment goes through, found by stepping finer than a pixel.
fn trace(segment: &[[f64; 2]], width: u32, height: u32, spans: &mut Vec<Span>) {
    let ([ax, ay], [bx, by]) = (segment[0], segment[1]);
    let steps = ((bx - ax).abs().max((by - ay).abs()) * 2.0)
        .ceil()
        .clamp(1.0, 4.0 * f64::from(MAX_MASK_SIDE)) as u32;
    for i in 0..=steps {
        let t = f64::from(i) / f64::from(steps);
        let (x, y) = (ax + (bx - ax) * t, ay + (by - ay) * t);
        if x >= 0.0 && y >= 0.0 && x < f64::from(width) && y < f64::from(height) {
            spans.push(Span {
                row: y as u32,
                start: x as u32,
                end: x as u32 + 1,
            });
        }
    }
}

/// The parts of `spans` no span of `others` covers, both of one row.
fn uncovered(spans: &[Span], others: &[Span]) -> Vec<(u32, u32)> {
    let mut parts = Vec::new();
    let mut first = 0;
    for s in spans {
        let mut start = s.start;
        while others.get(first).is_some_and(|o| o.end <= start) {
            first += 1;
        }
        for o in &others[first..] {
            if o.start >= s.end {
                break;
            }
            if o.start > start {
                parts.push((start, o.start));
            }
            start = start.max(o.end);
        }
        if start < s.end {
            parts.push((start, s.end));
        }
    }
    parts
}

fn turns_right(a: (u32, u32), b: (u32, u32), c: (u32, u32)) -> bool {
    let d = |p: u32, q: u32| i64::from(q) - i64::from(p);
    d(a.0, b.0) * d(b.1, c.1) - d(a.1, b.1) * d(b.0, c.0) > 0
}

/// A closed chain of corners without those in the middle of an edge.
fn straightened(corners: &[(u32, u32)]) -> Vec<[f64; 2]> {
    let n = corners.len();
    (0..n)
        .filter(|&i| {
            let (a, b, c) = (corners[(i + n - 1) % n], corners[i], corners[(i + 1) % n]);
            !(a.0 == b.0 && b.0 == c.0 || a.1 == b.1 && b.1 == c.1)
        })
        .map(|i| [f64::from(corners[i].0), f64::from(corners[i].1)])
        .collect()
}

/// Base-32 digits, least significant first, with a continuation bit and
/// sign extension, offset into printable ASCII: COCO's coding of a number.
fn push_digits(text: &mut String, mut value: i64) {
    loop {
        let digit = (value & 0x1f) as u8;
        value >>= 5;
        let done = value == if digit & 0x10 != 0 { -1 } else { 0 };
        text.push(char::from((digit | if done { 0 } else { 0x20 }) + 48));
        if done {
            return;
        }
    }
}

fn digits(text: &str) -> Result<Vec<i64>, MaskError> {
    let mut values = Vec::new();
    let (mut value, mut shift) = (0i64, 0u32);
    for byte in text.bytes() {
        let Some(digit) = byte.checked_sub(48).filter(|d| *d < 64) else {
            return Err(MaskError::Runs("a character is not a digit"));
        };
        if shift > 55 {
            return Err(MaskError::Runs("a run length is too long"));
        }
        value |= i64::from(digit & 0x1f) << shift;
        shift += 5;
        if digit & 0x20 == 0 {
            if digit & 0x10 != 0 {
                value |= -1 << shift;
            }
            values.push(value);
            (value, shift) = (0, 0);
        }
    }
    if shift != 0 {
        return Err(MaskError::Runs("the last run length is cut off"));
    }
    Ok(values)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn picture(rows: &[&str]) -> Mask {
        let data = rows
            .iter()
            .flat_map(|r| r.bytes().map(|b| u8::from(b == b'#') * 255))
            .collect();
        let (w, h) = (rows[0].len() as u32, rows.len() as u32);
        Mask::from_image(&Image::from_vec(w, h, PixelFormat::Gray8, data).unwrap()).unwrap()
    }

    /// A small generator: the tests need variety, not quality.
    fn random(width: u32, height: u32, seed: u64) -> Mask {
        let mut state = seed;
        let data = (0..width * height)
            .map(|_| {
                state = state
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1);
                u8::from(state >> 63 == 0)
            })
            .collect();
        let image = Image::from_vec(width, height, PixelFormat::Gray8, data).unwrap();
        Mask::from_image(&image).unwrap()
    }

    #[test]
    fn a_mask_knows_its_pixels() {
        let m = picture(&["..##.", ".###.", "....."]);
        assert_eq!(m.area(), 5);
        assert_eq!(m.bounds(), Some([1, 0, 4, 2]));
        assert!(m.contains(2, 0) && m.contains(1, 1) && !m.contains(1, 0) && !m.contains(4, 1));
        // Centres: row 0 at x 2.5, 3.5; row 1 at x 1.5, 2.5, 3.5.
        assert_eq!(m.centroid(), Some([13.5 / 5.0, 5.5 / 5.0]));
        assert_eq!(Mask::from_image(&m.to_image(7).unwrap()).unwrap(), m);
        assert!(Mask::empty(0, 4).is_err());
    }

    #[test]
    fn coco_run_lengths_are_column_by_column() {
        // The middle column set: 3 unset, 3 set, 3 unset. The difference to
        // two counts before starts at the fourth count.
        let m = picture(&[".#.", ".#.", ".#."]);
        assert_eq!(m.to_coco_counts(), [3, 3, 3]);
        assert_eq!(m.to_coco(), "333");
        // Columns: `.#`, `##`, `..`.
        assert_eq!(picture(&[".#.", "##."]).to_coco_counts(), [1, 3, 2]);
        // 100 = 4 + 3 · 32: digit 4 with continuation (36 + 48, `T`), then 3.
        let mut text = String::new();
        push_digits(&mut text, 100);
        assert_eq!(text, "T3");
        // −1 is one digit of all ones: 31 + 48.
        text.clear();
        push_digits(&mut text, -1);
        assert_eq!(text, "O");
        // A mask that begins set begins with a count of zero.
        assert_eq!(picture(&["#."]).to_coco_counts(), [0, 1, 1]);
        assert_eq!(picture(&[".."]).to_coco_counts(), [2]);
        assert_eq!(picture(&["##", "##"]).to_coco_counts(), [0, 4]);
    }

    #[test]
    fn every_form_gives_the_mask_back() {
        for seed in 0..40 {
            let m = random(7 + (seed % 23) as u32, 5 + (seed % 11) as u32, seed + 1);
            let (w, h) = (m.width(), m.height());
            assert_eq!(Mask::decode(w, h, &m.encode()).unwrap(), m);
            assert_eq!(Mask::from_coco(w, h, &m.to_coco()).unwrap(), m);
            assert_eq!(Mask::from_contours(w, h, &m.contours()).unwrap(), m);
            assert_eq!(m.inverted().inverted(), m);
            assert_eq!(m.transposed().transposed(), m);
        }
        assert!(Mask::decode(4, 4, "é").is_err());
        assert!(Mask::decode(4, 4, "0").is_err());
        assert!(Mask::decode(2, 2, "0T3").is_err());
        assert!(Mask::from_coco_counts(2, 2, &[1, 1]).is_err());
    }

    #[test]
    fn set_operations_agree_with_pixels() {
        for seed in 0..20 {
            let (a, b) = (random(19, 13, seed + 100), random(19, 13, seed + 500));
            let test = |m: &Mask, f: &dyn Fn(bool, bool) -> bool| {
                for (x, y) in (0..13).flat_map(|y| (0..19).map(move |x| (x, y))) {
                    assert_eq!(m.contains(x, y), f(a.contains(x, y), b.contains(x, y)));
                }
            };
            test(&a.combine(&b, MaskOp::Union).unwrap(), &|p, q| p || q);
            test(&a.combine(&b, MaskOp::Difference).unwrap(), &|p, q| p && !q);
            let both = a.combine(&b, MaskOp::Intersection).unwrap();
            test(&both, &|p, q| p && q);
            assert_eq!(both.area(), a.intersection_area(&b).unwrap());
        }
        let a = picture(&["##.."]);
        assert_eq!(a.iou(&picture(&[".##."])).unwrap(), Some(1.0 / 3.0));
        assert_eq!(a.shifted(3, 0), picture(&["...#"]));
        assert!(a.iou(&picture(&["#"])).is_err());
    }

    #[test]
    fn outlines_cut_holes_and_keep_corner_neighbours_apart() {
        let ring = picture(&["####", "#..#", "####"]);
        assert_eq!(ring.contours().len(), 2);
        assert_eq!(ring.contours()[0].len(), 4);
        assert_eq!(picture(&["#.", ".#"]).contours().len(), 2);
        assert_eq!(ring.filled(), picture(&["####", "####", "####"]));
        // An unset area that reaches the border is not a hole.
        let open = picture(&["###", "#..", "###"]);
        assert_eq!(open.filled(), open);
    }

    #[test]
    fn a_fill_stops_at_the_other_state() {
        let m = picture(&["#.#", "#.#", "..."]);
        assert_eq!(m.connected(0, 0), picture(&["#..", "#..", "..."]));
        assert_eq!(m.connected(1, 0), picture(&[".#.", ".#.", "###"]));
        assert!(m.connected(9, 9).is_empty());
    }

    #[test]
    fn a_brush_covers_what_is_near_its_path() {
        let path = [[3.0, 4.0], [12.5, 9.25], [12.5, 2.0], [17.0, 2.0]];
        let distance = |px: f64, py: f64| {
            path.windows(2)
                .map(|s| {
                    let (dx, dy) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
                    let along = (px - s[0][0]) * dx + (py - s[0][1]) * dy;
                    let t = (along / (dx * dx + dy * dy)).clamp(0.0, 1.0);
                    (px - s[0][0] - t * dx).hypot(py - s[0][1] - t * dy)
                })
                .fold(f64::INFINITY, f64::min)
        };
        for radius in [0.8, 1.0, 2.5, 4.0] {
            let m = Mask::from_stroke(20, 15, &path, radius).unwrap();
            for (x, y) in (0..15).flat_map(|y| (0..20).map(move |x| (x, y))) {
                let d = distance(f64::from(x) + 0.5, f64::from(y) + 0.5);
                // A pixel the path crosses has its centre within √½.
                if d < radius - 1e-9 {
                    assert!(m.contains(x, y), "({x}, {y}) at {d} for {radius}");
                } else if d > radius + 1e-9 {
                    assert!(!m.contains(x, y), "({x}, {y}) at {d} for {radius}");
                }
            }
        }
        let dot = Mask::from_stroke(5, 5, &[[2.2, 3.7]], 0.0).unwrap();
        assert_eq!((dot.area(), dot.contains(2, 3)), (1, true));
    }

    #[test]
    fn resampling_takes_the_nearest_pixel() {
        let m = picture(&["#.", ".#"]);
        let double = m.resampled(4, 4, |x, y| Some((x / 2.0, y / 2.0))).unwrap();
        assert_eq!(double, picture(&["##..", "##..", "..##", "..##"]));
    }

    #[test]
    fn polygons_select_pixel_centres() {
        let square = vec![[1.0, 1.0], [3.0, 1.0], [3.0, 3.0], [1.0, 3.0]];
        assert_eq!(
            Mask::from_contours(5, 4, &[square]).unwrap(),
            picture(&[".....", ".##..", ".##..", "....."])
        );
        assert!(Mask::from_contours(5, 4, &[vec![[f64::NAN, 0.0]]]).is_err());
    }
}
