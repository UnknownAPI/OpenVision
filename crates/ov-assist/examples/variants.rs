//! Robustness variants of real images for the generalization campaign
//! (docs/m9.5-real-model-campaign.md): `variants JOBS.json`, where each job
//! is `{"source", "mask"?, "out", "out_mask"?, "seed", "level"}`; writes the
//! images as PNG and, next to each, `<out>.json` with every parameter and the
//! exact affine map from source to variant pixels.
//!
//! The ground truth must survive: the class of a sample does not change, a
//! defect mask goes through the same geometry, an occluder never covers the
//! defect or the middle of the image where the part is, and blur and noise
//! stay below what would hide a subtle defect.
//!
//!     cargo run --release -p ov-assist --example variants -- jobs.json
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::print_stdout,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]

use image::{GrayImage, ImageBuffer, Luma, Rgb, RgbImage};
use serde_json::{Value, json};

/// A small deterministic generator (SplitMix64): the same seed, the same variant.
struct Rand(u64);
impl Rand {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.next()
    }
    fn gauss(&mut self) -> f64 {
        let (u, v) = (self.next().max(1e-12), self.next());
        (-2.0 * u.ln()).sqrt() * (2.0 * std::f64::consts::PI * v).cos()
    }
}

struct Level {
    rotation: f64,
    scale: f64,
    shift: f64,
    gradient: f64,
    contrast: f64,
    brightness: f64,
    blur: f64,
    noise: f64,
}

fn level(name: &str) -> Level {
    match name {
        // The part leaves the frame: no complete part to inspect (the expected
        // outcome is `unknown`); the background is filled, not mirrored.
        "out" => Level {
            rotation: 3.0,
            scale: 0.0,
            shift: 0.0,
            gradient: 0.1,
            contrast: 0.1,
            brightness: 8.0,
            blur: 0.5,
            noise: 4.0,
        },
        "mild" => Level {
            rotation: 5.0,
            scale: 0.05,
            shift: 0.05,
            gradient: 0.15,
            contrast: 0.15,
            brightness: 12.0,
            blur: 0.8,
            noise: 5.0,
        },
        _ => Level {
            rotation: 15.0,
            scale: 0.10,
            shift: 0.10,
            gradient: 0.30,
            contrast: 0.30,
            brightness: 25.0,
            blur: 1.2,
            noise: 8.0,
        },
    }
}

/// A coordinate mirrored back into `0..n` (the background continues as
/// texture instead of streaks of one border row).
fn mirror(v: f64, n: f64) -> f64 {
    let period = 2.0 * (n - 1.0);
    let m = v.rem_euclid(period);
    (if m > n - 1.0 { period - m } else { m }).clamp(0.0, n - 1.001)
}

/// Bilinear sample with the border mirrored.
fn sample(img: &RgbImage, x: f64, y: f64) -> [f64; 3] {
    let (w, h) = (img.width() as f64, img.height() as f64);
    let x = mirror(x, w);
    let y = mirror(y, h);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let p = |xx: f64, yy: f64| img.get_pixel(xx as u32, yy as u32).0;
    let (a, b, c, d) = (
        p(x0, y0),
        p(x0 + 1.0, y0),
        p(x0, y0 + 1.0),
        p(x0 + 1.0, y0 + 1.0),
    );
    let mut out = [0.0; 3];
    for i in 0..3 {
        let top = f64::from(a[i]) * (1.0 - fx) + f64::from(b[i]) * fx;
        let bottom = f64::from(c[i]) * (1.0 - fx) + f64::from(d[i]) * fx;
        out[i] = top * (1.0 - fy) + bottom * fy;
    }
    out
}

fn blur(img: &mut [[f64; 3]], w: usize, h: usize, sigma: f64) {
    if sigma < 0.3 {
        return;
    }
    let r = (sigma * 3.0).ceil() as i64;
    let k: Vec<f64> = (-r..=r)
        .map(|i| (-(i * i) as f64 / (2.0 * sigma * sigma)).exp())
        .collect();
    let sum: f64 = k.iter().sum();
    let k: Vec<f64> = k.iter().map(|v| v / sum).collect();
    for horizontal in [true, false] {
        let src = img.to_vec();
        for y in 0..h {
            for x in 0..w {
                let mut acc = [0.0; 3];
                for (j, kv) in k.iter().enumerate() {
                    let o = j as i64 - r;
                    let (xx, yy) = if horizontal {
                        ((x as i64 + o).clamp(0, w as i64 - 1), y as i64)
                    } else {
                        (x as i64, (y as i64 + o).clamp(0, h as i64 - 1))
                    };
                    let p = src[yy as usize * w + xx as usize];
                    for c in 0..3 {
                        acc[c] += p[c] * kv;
                    }
                }
                img[y * w + x] = acc;
            }
        }
    }
}

fn job(j: &Value) -> Value {
    let source = image::open(j["source"].as_str().unwrap())
        .unwrap()
        .to_rgb8();
    let mask: Option<GrayImage> = j["mask"]
        .as_str()
        .map(|m| image::open(m).unwrap().to_luma8());
    let (w, h) = (source.width() as usize, source.height() as usize);
    let mut rng = Rand(j["seed"].as_u64().unwrap());
    let lv = level(j["level"].as_str().unwrap_or("mild"));
    let (cx, cy) = (w as f64 / 2.0, h as f64 / 2.0);
    let angle = rng.range(-lv.rotation, lv.rotation);
    let scale = 1.0 + rng.range(-lv.scale, lv.scale);
    let out_of_frame = j["level"].as_str() == Some("out");
    let (mut tx, mut ty) = (
        rng.range(-lv.shift, lv.shift) * w as f64,
        rng.range(-lv.shift, lv.shift) * h as f64,
    );
    if out_of_frame {
        // Most of the part beyond one edge.
        let side = (rng.next() * 4.0) as u32;
        let f = rng.range(0.42, 0.55);
        (tx, ty) = match side {
            0 => (f * w as f64, 0.0),
            1 => (-f * w as f64, 0.0),
            2 => (0.0, f * h as f64),
            _ => (0.0, -f * h as f64),
        };
    }
    // The background: the median of the border pixels.
    let border: [f64; 3] = {
        let mut v: Vec<[u8; 3]> = (0..w as u32)
            .flat_map(|x| {
                [
                    source.get_pixel(x, 0).0,
                    source.get_pixel(x, h as u32 - 1).0,
                ]
            })
            .collect();
        v.sort_by_key(|p| u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]));
        let m = v[v.len() / 2];
        [f64::from(m[0]), f64::from(m[1]), f64::from(m[2])]
    };
    // Variant pixel = A · (source pixel − centre) + centre + t.
    let (s, c) = angle.to_radians().sin_cos();
    let (a, b, d, e) = (scale * c, -scale * s, scale * s, scale * c);
    let det = a * e - b * d;
    let inverse = |x: f64, y: f64| {
        let (u, v) = (x - cx - tx, y - cy - ty);
        ((e * u - b * v) / det + cx, (-d * u + a * v) / det + cy)
    };
    let mut px: Vec<[f64; 3]> = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let (sx, sy) = inverse(x as f64 + 0.5, y as f64 + 0.5);
            let outside = sx < 0.0 || sy < 0.0 || sx >= w as f64 || sy >= h as f64;
            px.push(if out_of_frame && outside {
                border
            } else {
                sample(&source, sx - 0.5, sy - 0.5)
            });
        }
    }
    // The mask, nearest neighbour, outside: nothing.
    let out_mask: Option<GrayImage> = mask.as_ref().map(|m| {
        ImageBuffer::from_fn(w as u32, h as u32, |x, y| {
            let (sx, sy) = inverse(f64::from(x) + 0.5, f64::from(y) + 0.5);
            let (ix, iy) = (sx.floor() as i64, sy.floor() as i64);
            if ix >= 0 && iy >= 0 && (ix as u32) < m.width() && (iy as u32) < m.height() {
                // VisA marks a defect with any value above 0.
                Luma([if m.get_pixel(ix as u32, iy as u32).0[0] > 0 {
                    255
                } else {
                    0
                }])
            } else {
                Luma([0])
            }
        })
    });
    // Uneven light: a linear gradient across the image.
    let g = rng.range(0.5, 1.0) * lv.gradient;
    let dir = rng.range(0.0, 2.0 * std::f64::consts::PI);
    let (gx, gy) = (dir.cos(), dir.sin());
    let radius = (cx * cx + cy * cy).sqrt();
    let contrast = 1.0 + rng.range(-lv.contrast, lv.contrast);
    let brightness = rng.range(-lv.brightness, lv.brightness);
    let mean: f64 = px.iter().map(|p| (p[0] + p[1] + p[2]) / 3.0).sum::<f64>() / px.len() as f64;
    for y in 0..h {
        for x in 0..w {
            let f = 1.0 + g * ((x as f64 - cx) * gx + (y as f64 - cy) * gy) / radius;
            let p = &mut px[y * w + x];
            for v in p.iter_mut() {
                *v = ((*v - mean) * contrast + mean + brightness) * f;
            }
        }
    }
    let sigma = rng.range(0.0, lv.blur);
    blur(&mut px, w, h, sigma);
    let noise = rng.range(lv.noise * 0.4, lv.noise);
    for p in &mut px {
        for v in p.iter_mut() {
            *v += noise * rng.gauss();
        }
    }
    // An occluder (a gripper, a cable) coming in from one edge, half the time:
    // never over the defect, never over the middle 60 % of the image.
    let mut occluder = Value::Null;
    if !out_of_frame && rng.next() < 0.5 {
        let edge = (rng.next() * 4.0) as u32;
        let depth = rng.range(0.08, 0.18);
        let span = rng.range(0.10, 0.25);
        let along = rng.range(0.0, 1.0 - span);
        let (x0, y0, x1, y1) = match edge {
            0 => (
                along * w as f64,
                0.0,
                (along + span) * w as f64,
                depth * h as f64,
            ),
            1 => (
                along * w as f64,
                (1.0 - depth) * h as f64,
                (along + span) * w as f64,
                h as f64,
            ),
            2 => (
                0.0,
                along * h as f64,
                depth * w as f64,
                (along + span) * h as f64,
            ),
            _ => (
                (1.0 - depth) * w as f64,
                along * h as f64,
                w as f64,
                (along + span) * h as f64,
            ),
        };
        let inner = |x: f64, y: f64| {
            x > 0.2 * w as f64 && x < 0.8 * w as f64 && y > 0.2 * h as f64 && y < 0.8 * h as f64
        };
        let hits_defect = out_mask.as_ref().is_some_and(|m| {
            (y0 as u32..(y1 as u32).min(h as u32))
                .any(|y| (x0 as u32..(x1 as u32).min(w as u32)).any(|x| m.get_pixel(x, y).0[0] > 0))
        });
        let hits_middle = inner(x0, y0)
            || inner(x1 - 1.0, y1 - 1.0)
            || inner(x0, y1 - 1.0)
            || inner(x1 - 1.0, y0);
        if !hits_defect && !hits_middle {
            let shade = rng.range(30.0, 90.0);
            for y in y0 as usize..(y1 as usize).min(h) {
                for x in x0 as usize..(x1 as usize).min(w) {
                    px[y * w + x] = [shade, shade, shade];
                }
            }
            occluder = json!({"x": x0, "y": y0, "width": x1 - x0, "height": y1 - y0, "edge": edge});
        }
    }
    let out: RgbImage = ImageBuffer::from_fn(w as u32, h as u32, |x, y| {
        let p = px[y as usize * w + x as usize];
        Rgb([
            p[0].round().clamp(0.0, 255.0) as u8,
            p[1].round().clamp(0.0, 255.0) as u8,
            p[2].round().clamp(0.0, 255.0) as u8,
        ])
    });
    let path = j["out"].as_str().unwrap();
    out.save(path).unwrap();
    if let (Some(m), Some(p)) = (&out_mask, j["out_mask"].as_str()) {
        m.save(p).unwrap();
    }
    let record = json!({
        "source": j["source"], "seed": j["seed"], "level": j["level"],
        "out_of_frame": out_of_frame,
        "rotation_degrees": angle, "scale": scale, "translation": [tx, ty],
        "affine": {"about": [cx, cy], "matrix": [[a, b], [d, e]], "then_add": [cx + tx, cy + ty],
                   "meaning": "variant = matrix · (source − about) + then_add, in pixels"},
        "light_gradient": g, "light_direction_degrees": dir.to_degrees(), "contrast": contrast,
        "brightness": brightness, "blur_sigma": sigma, "noise_sigma": noise, "occluder": occluder,
    });
    std::fs::write(
        format!("{path}.json"),
        serde_json::to_string_pretty(&record).unwrap(),
    )
    .unwrap();
    record
}

fn main() {
    let file = std::env::args().nth(1).expect("variants JOBS.json");
    let jobs: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let total = jobs.len();
    let done: Vec<Value> = std::thread::scope(|s| {
        let chunks: Vec<&[Value]> = jobs.chunks(total.div_ceil(8).max(1)).collect();
        let handles: Vec<_> = chunks
            .into_iter()
            .map(|c| s.spawn(move || c.iter().map(job).collect::<Vec<_>>()))
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect()
    });
    println!("{} variants written", done.len());
}
