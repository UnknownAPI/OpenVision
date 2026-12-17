//! Drawn pictures: a plate with a hole under uneven light. Synthetic, and
//! the same in every run.

use ov_core::{Image, PixelFormat};

const W: u32 = 320;
const H: u32 = 240;

/// A small generator of even numbers in −1 … 1 (xorshift).
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        f64::from(self.0 % 2001) / 1000.0 - 1.0
    }
}

/// How much of a pixel lies inside an edge at `distance` (negative: inside).
fn inside(distance: f64) -> f64 {
    (0.5 - distance).clamp(0.0, 1.0)
}

fn disc_at(x: f64, y: f64, (cx, cy, r): (f64, f64, f64)) -> f64 {
    inside((x - cx).hypot(y - cy) - r)
}

fn pixels(value: impl Fn(f64, f64) -> f64, noise: f64) -> Vec<u8> {
    let mut random = Noise(0x2545_F491);
    let mut data = Vec::with_capacity((W * H) as usize);
    for y in 0..H {
        for x in 0..W {
            let v = value(f64::from(x), f64::from(y)) + noise * random.next();
            data.push(v.round().clamp(0.0, 255.0) as u8);
        }
    }
    data
}

#[expect(clippy::expect_used, reason = "the size is written above and fits")]
fn image(data: Vec<u8>) -> Image {
    Image::from_vec(W, H, PixelFormat::Gray8, data).expect("as many bytes as pixels")
}

/// Dark places of a plate: centre and radius.
type Specks = &'static [(f64, f64, f64)];

fn plate(specks: Specks, light: f64, noise: f64) -> Vec<u8> {
    let on = |x: f64, y: f64| {
        let across = inside((x - 160.0).abs() - 135.0) * inside((y - 120.0).abs() - 92.0);
        let hole = disc_at(x, y, (215.0, 120.0, 34.0));
        let dirt = specks.iter().map(|s| disc_at(x, y, *s)).fold(0.0, f64::max);
        let surface = 205.0 - light * x / f64::from(W);
        let lit = surface * (1.0 - hole) + 35.0 * hole;
        let lit = lit * (1.0 - dirt) + (surface * 0.4) * dirt;
        across * lit + (1.0 - across) * 35.0
    };
    pixels(on, noise)
}

/// A plate with specks of many sizes; its light falls off to the right.
pub fn worn() -> Image {
    const SPECKS: Specks = &[
        (60.0, 60.0, 2.0),
        (95.0, 160.0, 3.5),
        (70.0, 110.0, 6.0),
        (130.0, 70.0, 9.0),
        (255.0, 60.0, 4.0),
        (265.0, 175.0, 7.0),
        (150.0, 185.0, 2.5),
    ];
    image(plate(SPECKS, 115.0, 9.0))
}

pub fn clean() -> Vec<u8> {
    pgm(&plate(&[], 20.0, 4.0))
}

pub fn dirty() -> Vec<u8> {
    const SPECKS: Specks = &[(85.0, 90.0, 8.0), (120.0, 150.0, 5.0), (100.0, 125.0, 3.0)];
    pgm(&plate(SPECKS, 20.0, 4.0))
}

/// A strong edge, a weak one, and noise.
pub fn steps() -> Image {
    let ramp = |x: f64, at: f64| ((x - at) / 3.0 + 0.5).clamp(0.0, 1.0);
    let on = |x: f64, _: f64| 50.0 + 130.0 * ramp(x, 100.0) + 30.0 * ramp(x, 215.0);
    image(pixels(on, 14.0))
}

/// A disc of radius 70 around (160, 120).
pub fn disc() -> Image {
    let on = |x: f64, y: f64| {
        let edge = (x - 160.0).hypot(y - 120.0) - 70.0;
        60.0 + 110.0 * (0.5 - edge / 4.0).clamp(0.0, 1.0)
    };
    image(pixels(on, 22.0))
}

/// A surface that gets darker to the right, with one large stain and three
/// specks.
pub fn stained() -> Image {
    const SPECKS: Specks = &[
        (105.0, 120.0, 30.0),
        (215.0, 60.0, 5.0),
        (265.0, 180.0, 4.0),
        (200.0, 195.0, 3.5),
    ];
    let on = |x: f64, y: f64| {
        let dark = |s: &(f64, f64, f64)| disc_at(x, y, *s);
        let dirt = SPECKS.iter().map(dark).fold(0.0, f64::max);
        190.0 - 60.0 * x / 320.0 - 38.0 * dirt
    };
    image(pixels(on, 4.0))
}

/// A wide bar and a thin line, with noise.
pub fn lines() -> Image {
    let on = |x: f64, _: f64| {
        let bar = inside((x - 95.0).abs() - 25.0);
        let thin = inside((x - 225.0).abs() - 2.5);
        60.0 + 100.0 * bar.max(thin)
    };
    image(pixels(on, 18.0))
}

/// Three angles with a hole: one clear, one partly covered, one of low
/// contrast; and another part.
pub fn brackets() -> Image {
    // Where a point lies on an angle at (x, y) turned by `degrees`.
    let angle = |x: f64, y: f64, (cx, cy, degrees): (f64, f64, f64)| {
        let (s, c) = f64::to_radians(degrees).sin_cos();
        let (u, v) = ((x - cx) * c + (y - cy) * s, (y - cy) * c - (x - cx) * s);
        let bar = |cu: f64, cv: f64, w: f64, h: f64| {
            inside((u - cu).abs() - w) * inside((v - cv).abs() - h)
        };
        let solid = bar(0.0, -18.0, 28.0, 10.0).max(bar(-18.0, 0.0, 10.0, 28.0));
        solid * (1.0 - disc_at(u, v, (-18.0, -18.0, 5.0)))
    };
    let on = |x: f64, y: f64| {
        let covered = inside((x - 262.0).abs() - 16.0) * inside((y - 62.0).abs() - 34.0);
        let other = disc_at(x, y, (245.0, 180.0, 26.0))
            .max(inside((x - 275.0).abs() - 22.0) * inside((y - 180.0).abs() - 8.0));
        let clear = angle(x, y, (70.0, 70.0, 0.0)).max(other);
        let hidden = angle(x, y, (235.0, 72.0, 25.0)) * (1.0 - covered);
        let weak = angle(x, y, (90.0, 175.0, -20.0));
        50.0 + 140.0 * clear.max(hidden) + 45.0 * weak + 70.0 * covered
    };
    image(pixels(on, 5.0))
}

/// As a file that `std.image.load` reads.
fn pgm(data: &[u8]) -> Vec<u8> {
    let mut file = format!("P5\n{W} {H}\n255\n").into_bytes();
    file.extend_from_slice(data);
    file
}
