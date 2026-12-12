//! A single-channel float image for detection: 0 is black, 1 the largest
//! value of the source's depth. Positions are continuous, pixel (i, j)
//! covering `[i, i+1) × [j, j+1)`.

use ov_core::{Image, NodeError, PixelFormat};

#[derive(Clone, Debug)]
pub struct Gray {
    pub w: usize,
    pub h: usize,
    pub v: Vec<f32>,
}

impl Gray {
    pub fn new(w: usize, h: usize, v: Vec<f32>) -> Self {
        debug_assert_eq!(v.len(), w * h);
        Self { w, h, v }
    }

    /// Luminance of any image; a float image is taken from its own range.
    pub fn of(image: &Image) -> Result<Self, NodeError> {
        let (w, h) = (image.width() as usize, image.height() as usize);
        let mut v = Vec::with_capacity(w * h);
        match image.format() {
            PixelFormat::Gray8 => {
                for row in image.rows() {
                    v.extend(row.iter().map(|p| f32::from(*p) / 255.0));
                }
            }
            PixelFormat::Rgb8 | PixelFormat::Rgba8 => {
                let n = image.format().bytes_per_pixel();
                for row in image.rows() {
                    v.extend(row.chunks_exact(n).map(|p| {
                        (0.299 * f32::from(p[0])
                            + 0.587 * f32::from(p[1])
                            + 0.114 * f32::from(p[2]))
                            / 255.0
                    }));
                }
            }
            PixelFormat::Gray16 | PixelFormat::Gray32F => {
                let sixteen = image.format() == PixelFormat::Gray16;
                for y in 0..image.height() {
                    for x in 0..image.width() {
                        v.push(image.scalar_at(x, y).unwrap_or(0.0) as f32);
                    }
                }
                if sixteen {
                    // Cameras use 10 or 12 of the 16 bits: take the range
                    // that occurs.
                    let top = v.iter().copied().fold(1.0, f32::max);
                    v.iter_mut().for_each(|p| *p /= top);
                } else {
                    let ok = |p: &&f32| p.is_finite();
                    let lo = v.iter().filter(ok).copied().fold(f32::INFINITY, f32::min);
                    let hi = v
                        .iter()
                        .filter(ok)
                        .copied()
                        .fold(f32::NEG_INFINITY, f32::max);
                    let span = if hi > lo { hi - lo } else { 1.0 };
                    v.iter_mut().for_each(|p| {
                        *p = if p.is_finite() { (*p - lo) / span } else { 0.0 };
                    });
                }
            }
            PixelFormat::Gray32S => {
                return Err(NodeError::invalid_input(
                    "a label map or integer result does not show a calibration target",
                )
                .with_code("unsupported-pixel-format"));
            }
        }
        Ok(Self { w, h, v })
    }

    #[inline]
    pub fn at(&self, x: usize, y: usize) -> f32 {
        self.v[y * self.w + x]
    }

    /// Bilinear between pixel centres; the border repeats.
    #[inline]
    pub fn sample(&self, x: f64, y: f64) -> f32 {
        let (fx, fy) = (x - 0.5, y - 0.5);
        let (mx, my) = ((self.w - 1) as f64, (self.h - 1) as f64);
        let (fx, fy) = (fx.clamp(0.0, mx), fy.clamp(0.0, my));
        let (x0, y0) = (fx as usize, fy as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (tx, ty) = ((fx - x0 as f64) as f32, (fy - y0 as f64) as f32);
        let top = self.at(x0, y0) * (1.0 - tx) + self.at(x1, y0) * tx;
        let bottom = self.at(x0, y1) * (1.0 - tx) + self.at(x1, y1) * tx;
        top * (1.0 - ty) + bottom * ty
    }

    /// Half the size, every pixel the mean of four.
    pub fn half(&self) -> Gray {
        let (w, h) = (self.w / 2, self.h / 2);
        let mut v = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let (a, b) = (2 * x, 2 * y);
                v.push(
                    0.25 * (self.at(a, b)
                        + self.at(a + 1, b)
                        + self.at(a, b + 1)
                        + self.at(a + 1, b + 1)),
                );
            }
        }
        Gray { w, h, v }
    }

    /// A Gaussian of the given deviation in pixels, the border repeated.
    pub fn blurred(&self, sigma: f64) -> Gray {
        if sigma.is_nan() || sigma <= 0.0 {
            return self.clone();
        }
        let r = (3.0 * sigma).ceil() as usize;
        let mut k: Vec<f32> = (0..=r)
            .map(|i| (-0.5 * (i as f64 / sigma).powi(2)).exp() as f32)
            .collect();
        let sum = k[0] + 2.0 * k[1..].iter().sum::<f32>();
        k.iter_mut().for_each(|v| *v /= sum);
        let (w, h) = (self.w, self.h);
        let mut across = vec![0f32; w * h];
        for (row, out) in self.v.chunks_exact(w).zip(across.chunks_exact_mut(w)) {
            for (x, o) in out.iter_mut().enumerate() {
                let mut s = k[0] * row[x];
                for (i, c) in k.iter().enumerate().skip(1) {
                    s += c * (row[x.saturating_sub(i)] + row[(x + i).min(w - 1)]);
                }
                *o = s;
            }
        }
        let mut v = vec![0f32; w * h];
        for (y, out) in v.chunks_exact_mut(w).enumerate() {
            let row = |j: usize| &across[j * w..(j + 1) * w];
            for (o, p) in out.iter_mut().zip(row(y)) {
                *o = k[0] * p;
            }
            for (i, c) in k.iter().enumerate().skip(1) {
                let (a, b) = (row(y.saturating_sub(i)), row((y + i).min(h - 1)));
                for ((o, p), q) in out.iter_mut().zip(a).zip(b) {
                    *o += c * (p + q);
                }
            }
        }
        Gray { w, h, v }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampling_and_blurring_keep_a_ramp() {
        let g = Gray::new(
            40,
            30,
            (0..1200)
                .map(|i| (i % 40) as f32 / 40.0 + (i / 40) as f32 / 60.0)
                .collect(),
        );
        let want = |x: f64, y: f64| ((x - 0.5) / 40.0 + (y - 0.5) / 60.0) as f32;
        assert!((g.sample(20.3, 11.8) - want(20.3, 11.8)).abs() < 1e-6);
        let b = g.blurred(2.0);
        assert!((b.sample(20.3, 14.8) - want(20.3, 14.8)).abs() < 1e-5);
        let h = g.half();
        assert!((h.sample(10.0, 7.0) - want(20.0, 14.0)).abs() < 1e-5);
    }
}
