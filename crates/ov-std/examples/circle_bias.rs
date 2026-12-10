//! Where the diameter bias of `std.find.circle` comes from (roadmap M6 row
//! 50; results in docs/fitting.md, "Diameter bias").
//!
//! ```sh
//! cargo run --release -p ov-std --example circle_bias
//! ```
//!
//! Disks are rendered by integrating the ideal outline over each pixel
//! (32 × 32 samples; a blurred outline uses the erf of the signed radial
//! distance, which is close to, not exactly, a Gaussian-blurred disk), then
//! rounded to 8 bits. Every configuration is measured at 16 fractional
//! centres. For each it reports, in pixels:
//!
//! - `points`: the mean distance of the calipers' edge points from the true
//!   centre, minus the radius: the caliper stage (profile, projection,
//!   interpolation, peak estimation);
//! - `fit`: the fitted radius minus the mean point distance: the fit stage;
//! - `diameter`: the fitted diameter minus the true one, mean and spread
//!   over the centres.
//!
//! Synthetic images: they show what the method does, not what a camera
//! will.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::path::Path;

use ov_core::{
    CancellationToken, ExecContext, Image, Literal, NodeTypeId, PixelFormat, PortId, Registry,
    Type, TypeId, Value, VariantId,
};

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
    radius: f64,
    /// Inside and outside intensity (a dark hole: inside < outside).
    inside: f64,
    outside: f64,
    blur: f64,
    noise: f64,
}

#[derive(Clone, Copy)]
struct Probe {
    calipers: i64,
    /// 0: the node's default (curvature-limited).
    width: f64,
    search: f64,
    sample_step: f64,
    smoothing: f64,
    subpixel: &'static str,
    sweep: f64,
    /// The expected radius minus the true one.
    offset: f64,
    fit: &'static str,
}

fn render(scene: Scene, cx: f64, cy: f64, rng: &mut Rng) -> Image {
    let size = (2.0 * scene.radius + 40.0).ceil() as u32;
    let mut data = Vec::with_capacity((size * size) as usize);
    for y in 0..size {
        for x in 0..size {
            let mut sum = 0.0;
            for sy in 0..32 {
                for sx in 0..32 {
                    let px = f64::from(x) + (f64::from(sx) + 0.5) / 32.0;
                    let py = f64::from(y) + (f64::from(sy) + 0.5) / 32.0;
                    // Signed distance outward from the outline.
                    let d = (px - cx).hypot(py - cy) - scene.radius;
                    sum += if scene.blur <= 0.0 {
                        if d >= 0.0 { 1.0 } else { 0.0 }
                    } else {
                        0.5 * (1.0 + erf(d / (scene.blur * std::f64::consts::SQRT_2)))
                    };
                }
            }
            let outside = sum / 1024.0;
            let v = scene.inside
                + (scene.outside - scene.inside) * outside
                + scene.noise * rng.normal();
            data.push(v.round().clamp(0.0, 255.0) as u8);
        }
    }
    Image::from_vec(size, size, PixelFormat::Gray8, data).unwrap()
}

fn run(registry: &Registry, node: &str, inputs: &[(&str, Value)]) -> Vec<(PortId, Value)> {
    let registered = registry.node(&NodeTypeId::new(node).unwrap()).unwrap();
    let mut instance = registered.factory.create().unwrap();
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
    instance.execute(&mut ctx).unwrap();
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

fn out<'a>(o: &'a [(PortId, Value)], name: &str) -> &'a Value {
    &o.iter().find(|(p, _)| p.as_str() == name).unwrap().1
}

fn variant(ty: &'static str, v: &'static str) -> Value {
    Value::enumeration(TypeId::from_static(ty), VariantId::from_static(v))
}

/// (points stage, fit stage, diameter error) at one centre.
fn measure(
    registry: &Registry,
    scene: Scene,
    probe: Probe,
    cx: f64,
    cy: f64,
    rng: &mut Rng,
) -> Option<(f64, f64, f64)> {
    let image = render(scene, cx, cy, rng);
    let literal: Literal = ov_core::serde_json::from_value(ov_core::serde_json::json!({
        "center": {"x": cx.round() + 0.25, "y": cy.round() - 0.25, "frame": "image"},
        "radius": scene.radius + probe.offset,
    }))
    .unwrap();
    let region = registry
        .value_from_literal(&literal, &TypeId::from_static("std.circle").into())
        .unwrap();
    let polarity = if scene.inside < scene.outside {
        "dark_to_light"
    } else {
        "light_to_dark"
    };
    let o = run(
        registry,
        "std.find.circle",
        &[
            ("image", Value::Image(image)),
            ("region", region),
            ("calipers", Value::Int(probe.calipers)),
            ("caliper_width", Value::Float(probe.width)),
            ("search_length", Value::Float(probe.search)),
            ("sample_step", Value::Float(probe.sample_step)),
            ("smoothing", Value::Float(probe.smoothing)),
            ("sweep", Value::Float(probe.sweep)),
            ("min_contrast", Value::Float(5.0)),
            ("subpixel", variant("std.subpixel_method", probe.subpixel)),
            ("transition", variant("std.edge_transition", polarity)),
            ("method", variant("std.fit_method", probe.fit)),
        ],
    );
    let Value::Optional(circle) = out(&o, "circle") else {
        unreachable!()
    };
    let circle = circle.value()?;
    let r_fit = num(field(circle, "radius"));
    let points = out(&o, "points").as_list().unwrap().items();
    let radii: Vec<f64> = points
        .iter()
        .map(|p| (num(field(p, "x")) - cx).hypot(num(field(p, "y")) - cy))
        .collect();
    let mean = radii.iter().sum::<f64>() / radii.len() as f64;
    Some((
        mean - scene.radius,
        r_fit - mean,
        2.0 * (r_fit - scene.radius),
    ))
}

fn report(registry: &Registry, label: &str, scene: Scene, probe: Probe) {
    let mut rng = Rng(7);
    let mut rows = Vec::new();
    for k in 0..16 {
        let cx = 40.0 + scene.radius + f64::from(k % 4) * 0.25 + 0.03;
        let cy = 40.0 + scene.radius + f64::from(k / 4) * 0.25 + 0.11;
        if let Some(m) = measure(registry, scene, probe, cx - 20.0, cy - 20.0, &mut rng) {
            rows.push(m);
        }
    }
    let n = rows.len() as f64;
    let mean = |f: fn(&(f64, f64, f64)) -> f64| rows.iter().map(f).sum::<f64>() / n;
    let (p, f, d) = (mean(|r| r.0), mean(|r| r.1), mean(|r| r.2));
    let spread = (rows.iter().map(|r| (r.2 - d).powi(2)).sum::<f64>() / n).sqrt();
    println!(
        "| {label} | {:+.4} | {:+.4} | {:+.4} | {:.4} | {}/16 |",
        p,
        f,
        d,
        spread,
        rows.len()
    );
}

fn main() {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    let base = Scene {
        radius: 20.0,
        inside: 40.0,
        outside: 200.0,
        blur: 0.0,
        noise: 0.0,
    };
    let probe = Probe {
        calipers: 32,
        width: 0.0,
        search: 16.0,
        sample_step: 0.5,
        smoothing: 1.0,
        subpixel: "centroid",
        sweep: 360.0,
        offset: 0.0,
        fit: "ransac",
    };
    println!("| Configuration | points − r | fit − points | diameter error | spread | found |");
    println!("| --- | --- | --- | --- | --- | --- |");
    let rows: Vec<(String, Scene, Probe)> = vec![
        (
            "baseline: dark hole r 20, sharp, defaults".into(),
            base,
            probe,
        ),
        (
            "r 5".into(),
            Scene {
                radius: 5.0,
                ..base
            },
            Probe {
                search: 6.0,
                ..probe
            },
        ),
        (
            "r 10".into(),
            Scene {
                radius: 10.0,
                ..base
            },
            probe,
        ),
        (
            "r 40".into(),
            Scene {
                radius: 40.0,
                ..base
            },
            probe,
        ),
        (
            "r 80".into(),
            Scene {
                radius: 80.0,
                ..base
            },
            probe,
        ),
        (
            "bright disk on dark".into(),
            Scene {
                inside: 200.0,
                outside: 40.0,
                ..base
            },
            probe,
        ),
        (
            "low contrast (20 levels)".into(),
            Scene {
                inside: 100.0,
                outside: 120.0,
                ..base
            },
            probe,
        ),
        ("blur σ 1".into(), Scene { blur: 1.0, ..base }, probe),
        ("blur σ 2".into(), Scene { blur: 2.0, ..base }, probe),
        ("noise σ 4".into(), Scene { noise: 4.0, ..base }, probe),
        (
            "expected radius +0.7".into(),
            base,
            Probe {
                offset: 0.7,
                ..probe
            },
        ),
        (
            "expected radius −0.7".into(),
            base,
            Probe {
                offset: -0.7,
                ..probe
            },
        ),
        (
            "caliper width 1".into(),
            base,
            Probe {
                width: 1.0,
                ..probe
            },
        ),
        (
            "caliper width 4".into(),
            base,
            Probe {
                width: 4.0,
                ..probe
            },
        ),
        (
            "caliper width 8".into(),
            base,
            Probe {
                width: 8.0,
                ..probe
            },
        ),
        (
            "sample step 0.25".into(),
            base,
            Probe {
                sample_step: 0.25,
                ..probe
            },
        ),
        (
            "sample step 1".into(),
            base,
            Probe {
                sample_step: 1.0,
                ..probe
            },
        ),
        (
            "smoothing 0".into(),
            base,
            Probe {
                smoothing: 0.0,
                ..probe
            },
        ),
        (
            "smoothing 2".into(),
            base,
            Probe {
                smoothing: 2.0,
                ..probe
            },
        ),
        (
            "subpixel parabola".into(),
            base,
            Probe {
                subpixel: "parabola",
                ..probe
            },
        ),
        (
            "subpixel gaussian".into(),
            base,
            Probe {
                subpixel: "gaussian",
                ..probe
            },
        ),
        (
            "8 calipers".into(),
            base,
            Probe {
                calipers: 8,
                ..probe
            },
        ),
        (
            "128 calipers".into(),
            base,
            Probe {
                calipers: 128,
                ..probe
            },
        ),
        (
            "half arc (180°)".into(),
            base,
            Probe {
                sweep: 180.0,
                ..probe
            },
        ),
        (
            "quarter arc (90°)".into(),
            base,
            Probe {
                sweep: 90.0,
                ..probe
            },
        ),
        (
            "least squares fit".into(),
            base,
            Probe {
                fit: "least_squares",
                ..probe
            },
        ),
    ];
    for (label, scene, probe) in rows {
        report(&registry, &label, scene, probe);
    }
}
