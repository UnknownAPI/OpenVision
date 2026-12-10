//! Subpixel accuracy of `std.caliper.find_edges` against edges of known
//! fractional position (roadmap M6 row 44; results in docs/calipers.md).
//!
//! ```sh
//! cargo run --release -p ov-std --example caliper_eval
//! ```
//!
//! Each edge is rendered by integrating the ideal (sharp or Gaussian-
//! blurred) step over the pixel (32 × 32 samples), then rounded to 8 bits.
//! 64 positions spread over one pixel give bias, mean absolute error, RMS
//! and worst error; repeatability is the standard deviation over 30 noise
//! draws at one position. Synthetic images: they show what the method can
//! do, not what a camera will.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::path::Path;

use ov_core::{
    CancellationToken, ExecContext, Image, Literal, NodeTypeId, PixelFormat, PortId, Registry,
    Type, TypeId, Value, VariantId,
};

const POSITIONS: usize = 64;
const DRAWS: usize = 30;

/// erf (Abramowitz and Stegun 7.1.26, |error| < 1.5e-7).
fn erf(x: f64) -> f64 {
    let t = 1.0 / (1.0 + 0.3275911 * x.abs());
    let y = 1.0
        - (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t
            + 0.254829592)
            * t
            * (-x * x).exp();
    if x >= 0.0 { y } else { -y }
}

struct Rng(u64);

impl Rng {
    fn uniform(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 11) as f64) / ((1u64 << 53) as f64)
    }

    fn normal(&mut self) -> f64 {
        (0..12).map(|_| self.uniform()).sum::<f64>() - 6.0
    }
}

#[derive(Clone, Copy)]
struct Scene {
    lo: f64,
    hi: f64,
    /// Blur of the edge, σ in pixels (0: sharp).
    blur: f64,
    /// Normal of the edge, degrees (the caliper follows it).
    angle: f64,
    noise: f64,
}

/// The fraction of "high" at signed distance `d` from the edge.
fn step(d: f64, blur: f64) -> f64 {
    if blur <= 0.0 {
        if d >= 0.0 { 1.0 } else { 0.0 }
    } else {
        0.5 * (1.0 + erf(d / (blur * std::f64::consts::SQRT_2)))
    }
}

/// An edge through (e, 40) with its normal at `angle`, in a 120 × 80 image.
fn render(scene: Scene, e: f64, rng: &mut Rng) -> (Image, f64, f64) {
    let (w, h) = (120u32, 80u32);
    let (s, c) = scene.angle.to_radians().sin_cos();
    let (ex, ey) = (e, 40.0);
    let mut data = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let mut sum = 0.0;
            for sy in 0..32 {
                for sx in 0..32 {
                    let px = f64::from(x) + (f64::from(sx) + 0.5) / 32.0;
                    let py = f64::from(y) + (f64::from(sy) + 0.5) / 32.0;
                    sum += step((px - ex) * c + (py - ey) * s, scene.blur);
                }
            }
            let v = scene.lo + (scene.hi - scene.lo) * sum / 1024.0 + scene.noise * rng.normal();
            data.push(v.round().clamp(0.0, 255.0) as u8);
        }
    }
    (
        Image::from_vec(w, h, PixelFormat::Gray8, data).unwrap(),
        ex,
        ey,
    )
}

fn run(registry: &Registry, inputs: &[(&str, Value)]) -> Vec<(PortId, Value)> {
    let registered = registry
        .node(&NodeTypeId::new("std.caliper.find_edges").unwrap())
        .unwrap();
    let mut node = registered.factory.create().unwrap();
    let mut values: Vec<(PortId, Value)> = inputs
        .iter()
        .map(|(p, v)| (PortId::new(*p).unwrap(), v.clone()))
        .collect();
    for input in &registered.definition.inputs {
        if !values.iter().any(|(p, _)| p == &input.id)
            && let Some(default) = &input.default
        {
            values.push((
                input.id.clone(),
                registry.value_from_literal(default, &input.ty).unwrap(),
            ));
        }
    }
    let types: Vec<(PortId, Type)> = registered
        .definition
        .outputs
        .iter()
        .map(|o| (o.id.clone(), o.ty.clone()))
        .collect();
    let mut outputs = Vec::new();
    let cancel = CancellationToken::new();
    let mut ctx =
        ExecContext::new(&values, &mut outputs, &cancel, Path::new(".")).with_output_types(&types);
    node.execute(&mut ctx).unwrap();
    outputs
}

fn num(v: &Value) -> f64 {
    match v {
        Value::Float(f) => *f,
        Value::Int(i) => *i as f64,
        other => panic!("{other:?}"),
    }
}

fn field<'a>(v: &'a Value, name: &str) -> &'a Value {
    v.as_struct().unwrap().field(name).unwrap()
}

/// The signed error along the edge normal, or `None` when nothing was
/// found.
fn measure(
    registry: &Registry,
    scene: Scene,
    e: f64,
    method: &'static str,
    rng: &mut Rng,
) -> Option<f64> {
    let (image, ex, ey) = render(scene, e, rng);
    let (s, c) = scene.angle.to_radians().sin_cos();
    // The caliper: 30 px along the normal, 10 px wide, centred 0.37 px off
    // the edge (so its samples do not sit symmetric to it), clipped where
    // it leaves the image.
    let (cx, cy) = (ex - 0.37 * c - 4.0 * s, ey - 0.37 * s + 4.0 * c);
    let literal: Literal = ov_core::serde_json::from_value(ov_core::serde_json::json!({
        "center": {"x": cx, "y": cy, "frame": "image"},
        "width": 30.0, "height": 10.0,
        "angle": {"value": scene.angle, "unit": "deg"}
    }))
    .unwrap();
    let region = registry
        .value_from_literal(
            &literal,
            &TypeId::from_static("std.rotated_rectangle").into(),
        )
        .unwrap();
    let o = run(
        registry,
        &[
            ("image", Value::Image(image)),
            ("region", region),
            (
                "subpixel",
                Value::enumeration(
                    TypeId::from_static("std.subpixel_method"),
                    VariantId::from_static(method),
                ),
            ),
            ("min_contrast", Value::Float(3.0)),
        ],
    );
    let edge = o
        .iter()
        .find(|(p, _)| p.as_str() == "edge")
        .unwrap()
        .1
        .clone();
    let Value::Optional(edge) = edge else {
        unreachable!()
    };
    let edge = edge.value()?.clone();
    let p = field(&edge, "position");
    let (x, y) = (num(field(p, "x")), num(field(p, "y")));
    Some((x - ex) * c + (y - ey) * s)
}

fn main() {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    let nominal = Scene {
        lo: 40.0,
        hi: 210.0,
        blur: 0.0,
        angle: 0.0,
        noise: 0.0,
    };
    let scenes: Vec<(&str, Scene)> = vec![
        ("sharp step, 170 levels", nominal),
        (
            "blurred σ 1 px",
            Scene {
                blur: 1.0,
                ..nominal
            },
        ),
        (
            "blurred σ 2.5 px",
            Scene {
                blur: 2.5,
                ..nominal
            },
        ),
        (
            "low contrast, 20 levels",
            Scene {
                lo: 100.0,
                hi: 120.0,
                ..nominal
            },
        ),
        (
            "edge at 23°",
            Scene {
                angle: 23.0,
                ..nominal
            },
        ),
        (
            "edge at 45°",
            Scene {
                angle: 45.0,
                ..nominal
            },
        ),
        (
            "noise σ 2",
            Scene {
                noise: 2.0,
                blur: 1.0,
                ..nominal
            },
        ),
        (
            "noise σ 8",
            Scene {
                noise: 8.0,
                blur: 1.0,
                ..nominal
            },
        ),
        (
            "noise σ 8, 20 levels",
            Scene {
                noise: 8.0,
                blur: 1.0,
                lo: 100.0,
                hi: 120.0,
                ..nominal
            },
        ),
    ];
    println!("Default caliper: smoothing σ 1 px, sample step 0.5 px, 10 px projection.\n");
    println!(
        "| Edge | Method | Found | Bias (px) | MAE (px) | RMS (px) | Worst (px) | Repeatability σ (px) |"
    );
    println!("| --- | --- | --- | --- | --- | --- | --- | --- |");
    for (label, scene) in scenes {
        for method in ["centroid", "parabola", "gaussian"] {
            let mut rng = Rng(7);
            let errors: Vec<f64> = (0..POSITIONS)
                .filter_map(|k| {
                    let e = 50.0 + k as f64 / POSITIONS as f64;
                    measure(&registry, scene, e, method, &mut rng)
                })
                .collect();
            let n = errors.len() as f64;
            let bias = errors.iter().sum::<f64>() / n;
            let mae = errors.iter().map(|e| e.abs()).sum::<f64>() / n;
            let rms = (errors.iter().map(|e| e * e).sum::<f64>() / n).sqrt();
            let worst = errors.iter().fold(0.0f64, |m, e| m.max(e.abs()));
            let repeat = if scene.noise > 0.0 {
                let draws: Vec<f64> = (0..DRAWS)
                    .filter_map(|_| measure(&registry, scene, 50.3, method, &mut rng))
                    .collect();
                let mean = draws.iter().sum::<f64>() / draws.len() as f64;
                let var = draws.iter().map(|d| (d - mean).powi(2)).sum::<f64>()
                    / (draws.len() as f64 - 1.0);
                format!("{:.4} ({} of {DRAWS})", var.sqrt(), draws.len())
            } else {
                "— (no noise)".to_owned()
            };
            println!(
                "| {label} | {method} | {}/{POSITIONS} | {bias:+.4} | {mae:.4} | {rms:.4} | {worst:.4} | {repeat} |",
                errors.len()
            );
        }
    }
}
