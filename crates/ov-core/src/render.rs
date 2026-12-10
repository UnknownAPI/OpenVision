//! Rendering overlays into an image: an explicit, deterministic operation
//! (ADR 0033). The result is a new RGB image of the same size and pixel
//! mapping; the input image and the overlays are not changed.
//!
//! What cannot be rendered without a text renderer (labels, axis names) or
//! cannot be placed on the image (another frame, another acquisition) is
//! reported in [`Rendered::omitted`], never dropped silently.

use crate::image::{Affine2, DEFAULT_IMAGE_FRAME, Image, PixelFormat};
use crate::overlay::{LineStyle, Overlay, Shape};
use crate::raster::{RasterInterpolation, RasterKind, RasterOverlay, Rgba, parse_color};

/// An image with overlays drawn into it.
#[derive(Debug)]
pub struct Rendered {
    pub image: Image,
    /// What was not drawn, and why.
    pub omitted: Vec<String>,
}

/// Fill opacity of closed shapes when a style asks for a fill.
const FILL_OPACITY: f64 = 0.25;

struct Canvas {
    width: usize,
    height: usize,
    rgb: Vec<u8>,
}

impl Canvas {
    fn blend(&mut self, x: i64, y: i64, color: Rgba, opacity: f64) {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let a = f64::from(color[3]) / 255.0 * opacity.clamp(0.0, 1.0);
        if a <= 0.0 {
            return;
        }
        let i = (y as usize * self.width + x as usize) * 3;
        for (channel, target) in self.rgb[i..i + 3].iter_mut().zip(color) {
            let old = f64::from(*channel);
            *channel = (old + (f64::from(target) - old) * a).round() as u8;
        }
    }
}

/// Draws `overlays` over `image`. Shapes without a colour take
/// `default_color`.
pub fn render_overlays(
    image: &Image,
    overlays: &[Overlay],
    default_color: Rgba,
) -> Result<Rendered, String> {
    let (width, height) = (image.width() as usize, image.height() as usize);
    let mut rgb = Vec::with_capacity(width * height * 3);
    for y in 0..height {
        let row = image.row(y);
        for x in 0..width {
            match image.format() {
                PixelFormat::Gray8 => rgb.extend_from_slice(&[row[x]; 3]),
                PixelFormat::Rgb8 => rgb.extend_from_slice(&row[x * 3..x * 3 + 3]),
                PixelFormat::Rgba8 => rgb.extend_from_slice(&row[x * 4..x * 4 + 3]),
                PixelFormat::Gray16 | PixelFormat::Gray32S | PixelFormat::Gray32F => {
                    return Err(format!(
                        "a {} image is rendered after converting it to 8 bits",
                        image.format()
                    ));
                }
            }
        }
    }
    let mut canvas = Canvas { width, height, rgb };
    let to_frame = image.spatial().to_frame;
    let to_pixel = to_frame
        .inverse()
        .ok_or("the image's pixel mapping cannot be inverted")?;
    let mut omitted = Vec::new();
    for overlay in overlays {
        if overlay.frame != image.frame() {
            omitted.push(format!(
                "an overlay in frame `{}` (the image is in `{}`)",
                overlay.frame,
                image.frame()
            ));
            continue;
        }
        let style = overlay.style.clone().unwrap_or_default();
        // Rasters first: shapes are drawn over them.
        for raster in &overlay.rasters {
            if raster.source != image.source() && overlay.frame == DEFAULT_IMAGE_FRAME {
                omitted.push("a raster computed from another acquisition".into());
                continue;
            }
            draw_raster(&mut canvas, &to_frame, raster, &mut omitted);
        }
        let color = match &style.color {
            Some(text) => parse_color(text)?,
            None => default_color,
        };
        let line = style.line.unwrap_or(LineStyle::Solid);
        let fill = style.fill.unwrap_or(false);
        let fill_opacity = style.opacity.unwrap_or(FILL_OPACITY);
        let px = |x: f64, y: f64| to_pixel.apply(x, y);
        for shape in &overlay.shapes {
            match shape {
                Shape::Point { x, y } => {
                    let (cx, cy) = px(*x, *y);
                    segment(
                        &mut canvas,
                        (cx - 3.0, cy),
                        (cx + 3.0, cy),
                        color,
                        LineStyle::Solid,
                    );
                    segment(
                        &mut canvas,
                        (cx, cy - 3.0),
                        (cx, cy + 3.0),
                        color,
                        LineStyle::Solid,
                    );
                }
                Shape::Polyline { points, closed } => {
                    let pts: Vec<(f64, f64)> = points.iter().map(|p| px(p[0], p[1])).collect();
                    if *closed && fill {
                        fill_polygon(&mut canvas, &pts, color, fill_opacity);
                    }
                    polyline(&mut canvas, &pts, *closed, color, line);
                }
                Shape::Circle { x, y, radius } => {
                    let n = 96;
                    let pts: Vec<(f64, f64)> = (0..n)
                        .map(|i| {
                            let t = std::f64::consts::TAU * f64::from(i) / f64::from(n);
                            px(x + radius * t.cos(), y + radius * t.sin())
                        })
                        .collect();
                    if fill {
                        fill_polygon(&mut canvas, &pts, color, fill_opacity);
                    }
                    polyline(&mut canvas, &pts, true, color, line);
                }
                Shape::Line { x, y, dx, dy } => {
                    let (ax, ay) = px(*x, *y);
                    let (vx, vy) = to_pixel.apply_vector(*dx, *dy);
                    let norm = vx.hypot(vy);
                    if norm > 0.0 && norm.is_finite() {
                        let reach = (width as f64).hypot(height as f64) + ax.abs().max(ay.abs());
                        let (ux, uy) = (vx / norm * reach, vy / norm * reach);
                        segment(
                            &mut canvas,
                            (ax - ux, ay - uy),
                            (ax + ux, ay + uy),
                            color,
                            line,
                        );
                    }
                }
                Shape::Axes {
                    x,
                    y,
                    angle,
                    length,
                    name,
                } => {
                    let (sin, cos) = angle.sin_cos();
                    let o = px(*x, *y);
                    let ex = px(x + length * cos, y + length * sin);
                    let ey = px(x - length * sin, y + length * cos);
                    segment(&mut canvas, o, ex, color, LineStyle::Solid);
                    segment(&mut canvas, o, ey, color, LineStyle::Solid);
                    if !name.is_empty() {
                        omitted.push(format!("the name of axes “{name}” (text is not rendered)"));
                    }
                }
                Shape::Label { text, .. } => {
                    omitted.push(format!("the label “{text}” (text is not rendered)"));
                }
            }
        }
        if let Some(label) = &style.label {
            omitted.push(format!("the label “{label}” (text is not rendered)"));
        }
    }
    let out = Image::from_vec(image.width(), image.height(), PixelFormat::Rgb8, canvas.rgb)
        .map_err(|e| e.to_string())?
        .with_spatial(image.spatial().clone())
        .derived_from(image);
    Ok(Rendered {
        image: out,
        omitted,
    })
}

fn draw_raster(
    canvas: &mut Canvas,
    to_frame: &Affine2,
    raster: &RasterOverlay,
    omitted: &mut Vec<String>,
) {
    let Some(values) = raster.image.as_ref() else {
        omitted.push("a raster overlay whose values are not in memory".into());
        return;
    };
    if let Some(problem) = raster.problem() {
        omitted.push(format!("a raster overlay that is invalid: {problem}"));
        return;
    }
    let Some(frame_to_raster) = raster.to_frame.inverse() else {
        omitted.push("a raster overlay whose pixel mapping cannot be inverted".into());
        return;
    };
    let map = to_frame.then(&frame_to_raster);
    let range = (raster.kind == RasterKind::Field)
        .then(|| raster.effective_range(values))
        .flatten();
    let (w, h) = (values.width() as f64, values.height() as f64);
    for y in 0..canvas.height {
        for x in 0..canvas.width {
            let (rx, ry) = map.apply(x as f64 + 0.5, y as f64 + 0.5);
            if rx < 0.0 || ry < 0.0 || rx >= w || ry >= h {
                continue;
            }
            let value = match raster.interpolation {
                RasterInterpolation::Bilinear => bilinear(values, rx - 0.5, ry - 0.5),
                RasterInterpolation::Nearest => {
                    RasterOverlay::value_at(values, rx as u32, ry as u32).unwrap_or(f64::NAN)
                }
            };
            let color = raster.color_of(value, range);
            canvas.blend(x as i64, y as i64, color, raster.opacity);
        }
    }
}

/// The value at continuous pixel coordinates (pixel centres at integers),
/// NaN where a neighbour has no value.
fn bilinear(image: &Image, x: f64, y: f64) -> f64 {
    let (max_x, max_y) = (f64::from(image.width() - 1), f64::from(image.height() - 1));
    let (x, y) = (x.clamp(0.0, max_x), y.clamp(0.0, max_y));
    let (x0, y0) = (x.floor(), y.floor());
    let (x1, y1) = ((x0 + 1.0).min(max_x), (y0 + 1.0).min(max_y));
    let (fx, fy) = (x - x0, y - y0);
    let v = |x: f64, y: f64| RasterOverlay::value_at(image, x as u32, y as u32).unwrap_or(f64::NAN);
    let top = v(x0, y0) * (1.0 - fx) + v(x1, y0) * fx;
    let bottom = v(x0, y1) * (1.0 - fx) + v(x1, y1) * fx;
    top * (1.0 - fy) + bottom * fy
}

fn polyline(
    canvas: &mut Canvas,
    points: &[(f64, f64)],
    closed: bool,
    color: Rgba,
    line: LineStyle,
) {
    for pair in points.windows(2) {
        segment(canvas, pair[0], pair[1], color, line);
    }
    if closed && points.len() > 2 {
        if let (Some(&last), Some(&first)) = (points.last(), points.first()) {
            segment(canvas, last, first, color, line);
        }
    }
}

/// A one-pixel line from `a` to `b` (continuous pixel coordinates).
fn segment(canvas: &mut Canvas, a: (f64, f64), b: (f64, f64), color: Rgba, line: LineStyle) {
    let length = (b.0 - a.0).hypot(b.1 - a.1);
    if !length.is_finite() {
        return;
    }
    // Clip the parameter range to the canvas, so an unbounded line costs
    // what the image does.
    let steps = (length * 2.0).ceil().clamp(1.0, 1e7) as u64;
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let along = t * length;
        let on = match line {
            LineStyle::Solid => true,
            LineStyle::Dashed => along % 10.0 < 6.0,
            LineStyle::Dotted => along % 4.0 < 1.5,
        };
        if on {
            let x = a.0 + (b.0 - a.0) * t;
            let y = a.1 + (b.1 - a.1) * t;
            canvas.blend(x.floor() as i64, y.floor() as i64, color, 1.0);
        }
    }
}

/// Fills a polygon (even-odd, pixel centres inside).
fn fill_polygon(canvas: &mut Canvas, points: &[(f64, f64)], color: Rgba, opacity: f64) {
    if points.len() < 3 {
        return;
    }
    let (lo, hi) = points
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
            (lo.min(p.1), hi.max(p.1))
        });
    let first = lo.floor().max(0.0) as usize;
    let last = (hi.ceil().max(0.0) as usize).min(canvas.height);
    for y in first..last {
        let cy = y as f64 + 0.5;
        let mut crossings = Vec::new();
        for i in 0..points.len() {
            let (a, b) = (points[i], points[(i + 1) % points.len()]);
            if (a.1 <= cy) != (b.1 <= cy) {
                crossings.push(a.0 + (cy - a.1) / (b.1 - a.1) * (b.0 - a.0));
            }
        }
        crossings.sort_by(f64::total_cmp);
        for pair in crossings.chunks(2) {
            if let [from, to] = pair {
                let start = (from - 0.5).ceil().max(0.0) as i64;
                let end = (to - 0.5).floor() as i64;
                for x in start..=end.min(canvas.width as i64 - 1) {
                    canvas.blend(x, y as i64, color, opacity);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::image::ImageSpatial;
    use crate::overlay::OverlayStyle;
    use crate::raster::ColorMap;

    fn blank(w: u32, h: u32) -> Image {
        Image::from_vec(w, h, PixelFormat::Gray8, vec![0; (w * h) as usize]).unwrap()
    }

    fn at(image: &Image, x: usize, y: usize) -> [u8; 3] {
        let row = image.row(y);
        [row[x * 3], row[x * 3 + 1], row[x * 3 + 2]]
    }

    #[test]
    fn shapes_and_rasters_are_drawn_into_a_new_image() {
        let image = blank(10, 10);
        let mut mask = Image::from_vec(10, 10, PixelFormat::Gray8, vec![0; 100]).unwrap();
        mask = {
            let mut data = mask.data().to_vec();
            data[5 * 10 + 5] = 255;
            Image::from_vec(10, 10, PixelFormat::Gray8, data)
                .unwrap()
                .derived_from(&image)
        };
        let mut raster = RasterOverlay::new(
            mask,
            RasterKind::Mask,
            ColorMap::Single {
                color: [0, 0, 255, 255],
            },
        );
        raster.opacity = 1.0;
        let mut overlay = Overlay::new("image");
        overlay.rasters.push(raster);
        overlay.shapes.push(Shape::Polyline {
            points: vec![[0.0, 0.5], [10.0, 0.5]],
            closed: false,
        });
        overlay.shapes.push(Shape::Label {
            x: 1.0,
            y: 1.0,
            text: "hi".into(),
        });
        overlay.style = Some(OverlayStyle {
            color: Some("red".into()),
            ..OverlayStyle::default()
        });
        let rendered = render_overlays(&image, &[overlay.clone()], [0, 255, 0, 255]).unwrap();
        assert_eq!(at(&rendered.image, 3, 0), [255, 0, 0]);
        assert_eq!(at(&rendered.image, 5, 5), [0, 0, 255]);
        assert_eq!(at(&rendered.image, 3, 3), [0, 0, 0]);
        assert_eq!(rendered.omitted.len(), 1);
        assert!(rendered.omitted[0].contains("hi"));
        // The input is unchanged, and rendering again gives the same pixels.
        assert!(image.data().iter().all(|v| *v == 0));
        let again = render_overlays(&image, &[overlay], [0, 255, 0, 255]).unwrap();
        assert_eq!(again.image.data(), rendered.image.data());
    }

    #[test]
    fn a_raster_at_another_resolution_is_placed_by_its_mapping() {
        // A half-resolution mask of a 4x4 image: raster pixel (1, 1) covers
        // image pixels (2..4, 2..4).
        let image = blank(4, 4);
        let half = Image::from_vec(2, 2, PixelFormat::Gray8, vec![0, 0, 0, 1])
            .unwrap()
            .derived_from(&image);
        let half = half.with_spatial(ImageSpatial {
            to_frame: Affine2 {
                a: 2.0,
                b: 0.0,
                c: 0.0,
                d: 2.0,
                tx: 0.0,
                ty: 0.0,
            },
            ..half.spatial().clone()
        });
        let mut raster = RasterOverlay::new(
            half,
            RasterKind::Mask,
            ColorMap::Single {
                color: [255, 255, 255, 255],
            },
        );
        raster.opacity = 1.0;
        let mut overlay = Overlay::new("image");
        overlay.rasters.push(raster);
        let rendered = render_overlays(&image, &[overlay], [0, 0, 0, 255]).unwrap();
        assert_eq!(at(&rendered.image, 1, 1), [0, 0, 0]);
        assert_eq!(at(&rendered.image, 2, 2), [255, 255, 255]);
        assert_eq!(at(&rendered.image, 3, 3), [255, 255, 255]);
        assert!(rendered.omitted.is_empty());
    }

    #[test]
    fn overlays_that_cannot_be_placed_are_reported() {
        let image = blank(4, 4);
        // Another acquisition: other pixels (sources are content hashes).
        let other = Image::from_vec(4, 4, PixelFormat::Gray8, vec![1; 16]).unwrap();
        let mut raster = RasterOverlay::new(
            other,
            RasterKind::Mask,
            ColorMap::Single {
                color: [255, 0, 0, 255],
            },
        );
        raster.opacity = 1.0;
        let mut same_frame = Overlay::new("image");
        same_frame.rasters.push(raster);
        let elsewhere = Overlay::new("part");
        let rendered = render_overlays(&image, &[same_frame, elsewhere], [0, 0, 0, 255]).unwrap();
        assert_eq!(rendered.omitted.len(), 2);
        assert!(rendered.omitted[0].contains("another acquisition"));
        assert!(rendered.omitted[1].contains("frame `part`"));
    }
}
