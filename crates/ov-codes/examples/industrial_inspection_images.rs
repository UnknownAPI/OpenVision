//! Renders the images of `examples/industrial-inspection` (M6 demonstration).
//!
//! ```sh
//! cargo run -p ov-codes --example industrial_inspection_images
//! ```
//!
//! A machined plate (400 × 260 px, gray 190) on a dark, textured background
//! with a bored hole, a slot, a glue bead, three screws and a label holding
//! a Data Matrix code (encoded by rxing). Every image is integrated over
//! 4 × 4 samples per pixel; the values here are the ground truth that the
//! README lists and the test suite checks. The workflow never sees them.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use rxing::{BarcodeFormat, EncodeHints, MultiFormatWriter, Writer};

/// What one image shows. Part coordinates: origin at the plate's centre,
/// x to the right, y down; `angle_deg` turns the part from x towards y.
struct Scene {
    name: &'static str,
    part: bool,
    cx: f64,
    cy: f64,
    angle_deg: f64,
    hole_radius: f64,
    slot_width: f64,
    /// A stretch of the bead's first leg that is missing (x from, to).
    bead_gap: Option<(f64, f64)>,
    screws: [bool; 3],
    scratch: bool,
    smudge: bool,
    code: &'static str,
    smeared: bool,
}

const NOMINAL: Scene = Scene {
    name: "",
    part: true,
    cx: 320.0,
    cy: 240.0,
    angle_deg: 0.0,
    hole_radius: 22.0,
    slot_width: 18.0,
    bead_gap: None,
    screws: [true; 3],
    scratch: false,
    smudge: false,
    code: "4006381333931",
    smeared: false,
};

const BEAD: [(f64, f64); 3] = [(-80.0, -100.0), (170.0, -100.0), (170.0, -30.0)];
const SCREWS: [(f64, f64); 3] = [(-40.0, 95.0), (0.0, 95.0), (40.0, 95.0)];
const MODULE: f64 = 4.0;
/// The label: x from, y from, x to, y to.
const LABEL: (f64, f64, f64, f64) = (95.0, -15.0, 185.0, 75.0);

fn segment_distance(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    ((p.0 - a.0 - t * dx).powi(2) + (p.1 - a.1 - t * dy).powi(2)).sqrt()
}

struct Code {
    modules: Vec<bool>,
    size: usize,
}

fn code(text: &str) -> Code {
    let hints = EncodeHints {
        Margin: Some("0".into()),
        ..EncodeHints::default()
    };
    let m = MultiFormatWriter
        .encode_with_hints(text, &BarcodeFormat::DATA_MATRIX, 1, 1, &hints)
        .unwrap();
    let size = m.getWidth() as usize;
    assert_eq!(size, m.getHeight() as usize);
    let mut modules = Vec::with_capacity(size * size);
    for j in 0..size {
        for i in 0..size {
            modules.push(m.get(i as u32, j as u32));
        }
    }
    Code { modules, size }
}

/// Gray level of the scene at part coordinates `p` (no noise); `None` off
/// the plate.
fn part_gray(s: &Scene, code: &Code, p: (f64, f64)) -> Option<f64> {
    let (x, y) = p;
    if x.abs() > 200.0 || y.abs() > 130.0 {
        return None;
    }
    if ((x + 140.0).powi(2) + (y + 70.0).powi(2)).sqrt() <= s.hole_radius {
        return Some(40.0);
    }
    if (-180.0..=-80.0).contains(&x) && (y - 55.0).abs() <= s.slot_width / 2.0 {
        return Some(40.0);
    }
    for (k, &(sx, sy)) in SCREWS.iter().enumerate() {
        if s.screws[k] && ((x - sx).powi(2) + (y - sy).powi(2)).sqrt() <= 11.0 {
            return Some(55.0);
        }
    }
    let on_bead = BEAD
        .windows(2)
        .any(|w| segment_distance(p, w[0], w[1]) <= 4.0);
    let in_gap = s
        .bead_gap
        .is_some_and(|(a, b)| (a..=b).contains(&x) && (y + 100.0).abs() <= 5.0);
    if on_bead && !in_gap {
        return Some(100.0);
    }
    if (LABEL.0..=LABEL.2).contains(&x) && (LABEL.1..=LABEL.3).contains(&y) {
        let side = code.size as f64 * MODULE;
        let (ox, oy) = (140.0 - side / 2.0, 30.0 - side / 2.0);
        if s.smeared && x >= 136.0 && (oy - 4.0..=oy + side + 4.0).contains(&y) {
            return Some(160.0);
        }
        let (u, v) = ((x - ox) / MODULE, (y - oy) / MODULE);
        if u >= 0.0
            && v >= 0.0
            && (u as usize) < code.size
            && (v as usize) < code.size
            && code.modules[v as usize * code.size + u as usize]
        {
            return Some(25.0);
        }
        return Some(245.0);
    }
    if s.smudge && ((x + 30.0).powi(2) + (y + 30.0).powi(2)).sqrt() <= 7.0 {
        return Some(140.0);
    }
    if s.scratch && segment_distance(p, (0.0, -50.0), (50.0, -5.0)) <= 1.25 {
        return Some(130.0);
    }
    Some(190.0)
}

/// Deterministic noise in [-1, 1].
fn noise(i: u64, j: u64, seed: u64) -> f64 {
    let mut z = ((i << 32) ^ j ^ seed.wrapping_mul(0x9E37_79B9_7F4A_7C15))
        .wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
}

fn render(s: &Scene, seed: u64) -> Vec<u8> {
    const W: usize = 640;
    const H: usize = 480;
    const N: usize = 4;
    let code = code(s.code);
    let (sin, cos) = s.angle_deg.to_radians().sin_cos();
    let mut pixels = Vec::with_capacity(W * H);
    for j in 0..H {
        for i in 0..W {
            let mut sum = 0.0;
            let mut on_part = false;
            for b in 0..N {
                for a in 0..N {
                    let gx = i as f64 + (a as f64 + 0.5) / N as f64;
                    let gy = j as f64 + (b as f64 + 0.5) / N as f64;
                    let (dx, dy) = (gx - s.cx, gy - s.cy);
                    let p = (cos * dx + sin * dy, -sin * dx + cos * dy);
                    match s.part.then(|| part_gray(s, &code, p)).flatten() {
                        Some(g) => {
                            sum += g;
                            on_part = true;
                        }
                        None => sum += 35.0 + 6.0 * noise(i as u64 / 3, j as u64 / 3, seed + 1),
                    }
                }
            }
            let mut v = sum / (N * N) as f64;
            // Fine texture on the plate, sensor noise everywhere.
            v += noise(i as u64, j as u64, seed) * if on_part { 2.0 } else { 1.0 };
            pixels.push(v.round().clamp(0.0, 255.0) as u8);
        }
    }
    pixels
}

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/industrial-inspection");
    let scenes = [
        Scene {
            name: "reference",
            ..NOMINAL
        },
        Scene {
            name: "nominal",
            cx: 321.3,
            cy: 238.6,
            angle_deg: 0.4,
            ..NOMINAL
        },
        Scene {
            name: "moved",
            cx: 331.5,
            cy: 228.2,
            angle_deg: 3.5,
            ..NOMINAL
        },
        Scene {
            name: "contaminated",
            cx: 314.2,
            cy: 246.1,
            angle_deg: -1.8,
            smudge: true,
            ..NOMINAL
        },
        Scene {
            name: "scratched",
            cx: 326.7,
            cy: 236.4,
            angle_deg: 2.2,
            scratch: true,
            ..NOMINAL
        },
        Scene {
            name: "missing_screw",
            cx: 317.9,
            cy: 243.3,
            angle_deg: -2.9,
            screws: [true, false, true],
            ..NOMINAL
        },
        Scene {
            name: "broken_bead",
            cx: 323.1,
            cy: 241.7,
            angle_deg: 1.1,
            bead_gap: Some((20.0, 45.0)),
            ..NOMINAL
        },
        Scene {
            name: "wide_slot",
            cx: 318.4,
            cy: 237.5,
            angle_deg: -0.7,
            slot_width: 21.0,
            ..NOMINAL
        },
        Scene {
            name: "small_hole",
            cx: 325.6,
            cy: 244.9,
            angle_deg: 2.8,
            hole_radius: 21.0,
            ..NOMINAL
        },
        Scene {
            name: "bad_check_digit",
            cx: 321.9,
            cy: 239.2,
            angle_deg: -1.4,
            code: "4006381333932",
            ..NOMINAL
        },
        Scene {
            name: "unreadable_code",
            cx: 316.3,
            cy: 242.8,
            angle_deg: 0.9,
            smeared: true,
            ..NOMINAL
        },
        Scene {
            name: "empty",
            part: false,
            ..NOMINAL
        },
    ];
    for (k, scene) in scenes.iter().enumerate() {
        let pixels = render(scene, 1000 + k as u64);
        let mut file = b"P5\n640 480\n255\n".to_vec();
        file.extend_from_slice(&pixels);
        std::fs::write(dir.join(format!("{}.pgm", scene.name)), file).unwrap();
        println!("{}.pgm", scene.name);
    }
}
