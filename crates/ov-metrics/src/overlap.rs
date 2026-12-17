//! Intersection over union of boxes and convex polygons.

use serde::{Deserialize, Serialize};

use crate::numeric::finite;
use crate::{Metric, MetricsError, reason};

/// A box with sides along the axes, `x` and `y` being its smallest
/// coordinates. A negative width or height counts as zero.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AxisBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl AxisBox {
    pub fn area(&self) -> f64 {
        self.width.max(0.0) * self.height.max(0.0)
    }

    /// The area two boxes share. Coordinates are continuous: there is no
    /// "+ 1" as in evaluations that take them as pixel indices.
    pub fn intersection(&self, other: &Self) -> f64 {
        let along = |a: f64, b: f64, c: f64, d: f64| {
            ((a + b.max(0.0)).min(c + d.max(0.0)) - a.max(c)).max(0.0)
        };
        along(self.x, self.width, other.x, other.width)
            * along(self.y, self.height, other.y, other.height)
    }
}

/// `|A ∩ B| / |A ∪ B|` from the three areas, whatever was measured: boxes,
/// masks in pixels, polygons. Undefined when both are empty.
pub fn iou_from_areas(intersection: f64, first: f64, second: f64) -> Metric {
    let union = first + second - intersection;
    Metric::divide(intersection, union, reason::EMPTY_UNION).map(|v| v.clamp(0.0, 1.0))
}

/// Intersection over union of two boxes.
pub fn box_iou(first: &AxisBox, second: &AxisBox) -> Result<Metric, MetricsError> {
    for b in [first, second] {
        finite("the boxes", [b.x, b.y, b.width, b.height])?;
    }
    let intersection = first.intersection(second);
    let (a, b) = (first.area(), second.area());
    Ok(iou_from_areas(intersection, a, b))
}

/// The corners of a box turned by `angle` (radians, from x towards y)
/// around its centre.
pub fn rotated_box(center: [f64; 2], width: f64, height: f64, angle: f64) -> [[f64; 2]; 4] {
    let (sin, cos) = angle.sin_cos();
    [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)].map(|(u, v)| {
        let (dx, dy) = (u * width, v * height);
        [
            center[0] + dx * cos - dy * sin,
            center[1] + dx * sin + dy * cos,
        ]
    })
}

/// Twice the signed area of the triangle `a b c`.
fn turn(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// The signed area of a polygon, positive when it goes from x towards y.
fn signed_area(polygon: &[[f64; 2]]) -> f64 {
    let Some(&origin) = polygon.first() else {
        return 0.0;
    };
    0.5 * polygon
        .windows(2)
        .map(|w| turn(origin, w[0], w[1]))
        .sum::<f64>()
}

/// The polygon in positive order, checked to be convex.
fn convex(polygon: &[[f64; 2]]) -> Result<Vec<[f64; 2]>, MetricsError> {
    finite("the polygon", polygon.iter().flatten().copied())?;
    if polygon.len() < 3 {
        return Err(MetricsError::argument(
            "a polygon needs at least three corners",
        ));
    }
    let mut corners = polygon.to_vec();
    if signed_area(&corners) < 0.0 {
        corners.reverse();
    }
    let n = corners.len();
    let origin = corners[0];
    let size = corners
        .iter()
        .map(|c| (c[0] - origin[0]).abs().max((c[1] - origin[1]).abs()))
        .fold(0.0, f64::max);
    let turns_back = |i: usize| {
        turn(corners[i], corners[(i + 1) % n], corners[(i + 2) % n]) < -1e-9 * size * size
    };
    // A star turns the same way at every corner, but goes round twice, so
    // that corners lie on the wrong side of some other edge.
    let crosses = || {
        (0..n).any(|i| {
            let (a, b) = (corners[i], corners[(i + 1) % n]);
            corners.iter().any(|&c| turn(a, b, c) < -1e-9 * size * size)
        })
    };
    if (0..n).any(turns_back) || crosses() {
        return Err(MetricsError::argument("the polygon is not convex"));
    }
    Ok(corners)
}

/// Intersection over union of two convex polygons, in any order of their
/// corners, by clipping one with every edge of the other (Sutherland and
/// Hodgman). Exact but for rounding.
pub fn convex_iou(first: &[[f64; 2]], second: &[[f64; 2]]) -> Result<Metric, MetricsError> {
    let (subject, window) = (convex(first)?, convex(second)?);
    let mut clipped = subject.clone();
    for (i, &a) in window.iter().enumerate() {
        let b = window[(i + 1) % window.len()];
        let mut kept = Vec::with_capacity(clipped.len() + 1);
        for (j, &to) in clipped.iter().enumerate() {
            let from = clipped[(j + clipped.len() - 1) % clipped.len()];
            let (d0, d1) = (turn(a, b, from), turn(a, b, to));
            if (d0 < 0.0) != (d1 < 0.0) {
                let t = d0 / (d0 - d1);
                kept.push([
                    from[0] + t * (to[0] - from[0]),
                    from[1] + t * (to[1] - from[1]),
                ]);
            }
            if d1 >= 0.0 {
                kept.push(to);
            }
        }
        clipped = kept;
    }
    let shared = signed_area(&clipped).max(0.0);
    Ok(iou_from_areas(
        shared,
        signed_area(&subject),
        signed_area(&window),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::statistics::Rng;

    fn close(metric: Metric, expected: f64, tolerance: f64) {
        let actual = metric.value().unwrap();
        assert!(
            (actual - expected).abs() <= tolerance,
            "{actual} is not {expected}"
        );
    }

    fn of(x: f64, y: f64, width: f64, height: f64) -> AxisBox {
        AxisBox {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn boxes_by_hand() {
        // 10×10 at (0,0) and (5,5): shared 25, union 175.
        let a = of(0.0, 0.0, 10.0, 10.0);
        close(
            box_iou(&a, &of(5.0, 5.0, 10.0, 10.0)).unwrap(),
            25.0 / 175.0,
            1e-15,
        );
        close(box_iou(&a, &a).unwrap(), 1.0, 0.0);
        close(box_iou(&a, &of(10.0, 0.0, 3.0, 3.0)).unwrap(), 0.0, 0.0);
        close(box_iou(&a, &of(2.0, 2.0, 0.0, 5.0)).unwrap(), 0.0, 0.0);
        let empty = of(1.0, 1.0, 0.0, 0.0);
        let none = box_iou(&empty, &empty).unwrap();
        assert_eq!(none.reason(), Some(reason::EMPTY_UNION));
        assert!(box_iou(&a, &of(0.0, f64::NAN, 1.0, f64::NAN)).is_err());
    }

    #[test]
    fn a_square_turned_by_an_eighth() {
        // The unit square and itself turned by 45 degrees share a regular
        // octagon of area 2(√2 - 1): 0.828427/(2 - 0.828427) = 1/√2.
        let square = rotated_box([7.0, -3.0], 1.0, 1.0, 0.0);
        let turned = rotated_box([7.0, -3.0], 1.0, 1.0, std::f64::consts::FRAC_PI_4);
        close(
            convex_iou(&square, &turned).unwrap(),
            std::f64::consts::FRAC_1_SQRT_2,
            1e-14,
        );
        // The order of the corners does not matter.
        let mut back = turned;
        back.reverse();
        close(
            convex_iou(&back, &square).unwrap(),
            std::f64::consts::FRAC_1_SQRT_2,
            1e-14,
        );
        // A triangle that is half the square.
        let triangle = [square[0], square[1], square[2]];
        close(convex_iou(&square, &triangle).unwrap(), 0.5, 1e-14);
    }

    #[test]
    fn polygons_agree_with_boxes_and_with_counting_points() {
        let mut rng = Rng::new(11);
        let side = |rng: &mut Rng| 1.0 + 3.0 * rng.uniform();
        for _ in 0..200 {
            let (w, h, u, v) = (
                side(&mut rng),
                side(&mut rng),
                side(&mut rng),
                side(&mut rng),
            );
            let (x, y) = (4.0 * rng.uniform(), 4.0 * rng.uniform());
            let expected = box_iou(&of(0.0, 0.0, w, h), &of(x, y, u, v)).unwrap();
            let a = rotated_box([w / 2.0, h / 2.0], w, h, 0.0);
            let b = rotated_box([x + u / 2.0, y + v / 2.0], u, v, 0.0);
            close(
                convex_iou(&a, &b).unwrap(),
                expected.value().unwrap(),
                1e-12,
            );
        }
        for _ in 0..10 {
            let a = rotated_box([0.0, 0.0], side(&mut rng), side(&mut rng), 1.0);
            let b = rotated_box([0.5, 0.3], side(&mut rng), side(&mut rng), 2.1);
            let inside = |p: [f64; 2], q: &[[f64; 2]; 4]| {
                (0..4).all(|i| turn(q[i], q[(i + 1) % 4], p) >= 0.0)
            };
            let (mut both, mut any) = (0.0, 0.0);
            for i in 0..1000 {
                for j in 0..1000 {
                    let p = [f64::from(i) * 0.01 - 5.0, f64::from(j) * 0.01 - 5.0];
                    let (m, n) = (inside(p, &a), inside(p, &b));
                    both += f64::from(u8::from(m && n));
                    any += f64::from(u8::from(m || n));
                }
            }
            close(convex_iou(&a, &b).unwrap(), both / any, 0.01);
        }
    }

    #[test]
    fn what_is_not_a_convex_polygon_is_refused() {
        let square = rotated_box([0.0, 0.0], 2.0, 2.0, 0.0);
        let dent = [[0.0, 0.0], [4.0, 0.0], [1.0, 1.0], [0.0, 4.0]];
        let bow = [[0.0, 0.0], [2.0, 2.0], [2.0, 0.0], [0.0, 2.0]];
        let star = [0.0, 4.0, 8.0, 12.0, 16.0].map(|k: f64| {
            let angle = k * std::f64::consts::PI / 5.0;
            [angle.cos(), angle.sin()]
        });
        assert!(convex_iou(&square, &dent).is_err());
        assert!(convex_iou(&square, &bow).is_err());
        assert!(convex_iou(&square, &star).is_err());
        assert!(convex_iou(&square, &square[..2]).is_err());
        // Three corners on a line are no polygon with an area, but harmless.
        let line = [[0.0, 0.0], [1.0, 1.0], [2.0, 2.0]];
        close(convex_iou(&square, &line).unwrap(), 0.0, 0.0);
    }
}
