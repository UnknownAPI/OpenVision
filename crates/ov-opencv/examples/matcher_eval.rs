//! Systematic evaluation of the edge-orientation matcher
//! `std.pattern.find_shape` against the intensity matcher
//! `opencv.imgproc.find_pattern` (masked NCC, pyramid) and OpenCV's
//! generalized Hough transform (Guil), on the bracket of
//! examples/industrial-localization rendered under controlled conditions.
//! Roadmap M6 row 38; results in docs/pattern-matching.md. Run with OpenCV:
//!
//! ```sh
//! . native/opencv/env.sh
//! cargo run --release -p ov-opencv --features native --example matcher_eval
//! ```
//!
//! Every condition is rendered at seeded random positions (subpixel) and
//! angles (full turn), so no method is tuned to one image. Synthetic images:
//! the numbers compare methods on one machine; they are not a claim about
//! any application.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::path::Path;
use std::time::Instant;

use opencv::core::{Mat, Point, Vec4f, Vector};
use opencv::imgproc;
use opencv::prelude::*;
use ov_core::{
    CancellationToken, ExecContext, Image, NodeTypeId, PixelFormat, PortId, Registry, Type, TypeId,
    Value, VariantId,
};
use ov_opencv::OpenCvExtension;
use ov_opencv::interop::lend;

/// Trials per condition at 640 × 480.
const TRIALS: usize = 8;
/// A detection is correct within this position (px) and angle (°) error.
const POSITION_OK: f64 = 2.0;
const ANGLE_OK: f64 = 2.0;

// ------------------------------------------------------------ plumbing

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

fn out(outputs: &[(PortId, Value)], port: &str) -> Value {
    outputs
        .iter()
        .find(|(p, _)| p.as_str() == port)
        .unwrap()
        .1
        .clone()
}

fn field(value: &Value, name: &str) -> Value {
    value.as_struct().unwrap().field(name).unwrap().clone()
}

fn num(value: &Value) -> f64 {
    match value {
        Value::Float(v) => *v,
        Value::Int(v) => *v as f64,
        Value::Quantity(q) => q.magnitude(),
        other => panic!("not a number: {other:?}"),
    }
}

fn timed<T>(work: impl FnOnce() -> T) -> (T, f64) {
    let start = Instant::now();
    let t = work();
    (t, start.elapsed().as_secs_f64() * 1000.0)
}

fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// A small deterministic generator (PCG-like), so every run renders the
/// same scenes.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 11) as f64) / ((1u64 << 53) as f64)
    }

    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.next()
    }

    /// Approximately normal (sum of 12 uniforms).
    fn normal(&mut self) -> f64 {
        (0..12).map(|_| self.next()).sum::<f64>() - 6.0
    }
}

// ------------------------------------------------------------- scenes

/// The bracket in its own frame: body 215, hole 35 (`None`: background).
fn bracket(u: f64, v: f64, hole: bool) -> Option<f64> {
    if hole && (u - 16.0).hypot(v) <= 4.5 {
        Some(35.0)
    } else if (u.abs() <= 32.0 && v.abs() <= 7.0)
        || ((-32.0..=-20.0).contains(&u) && v > 7.0 && v <= 28.0)
    {
        Some(215.0)
    } else {
        None
    }
}

/// A plain bar: the same after a half turn.
fn bar(u: f64, v: f64) -> Option<f64> {
    (u.abs() <= 30.0 && v.abs() <= 8.0).then_some(215.0)
}

#[derive(Clone, Copy, Debug)]
struct Truth {
    x: f64,
    y: f64,
    angle: f64,
    scale: f64,
}

#[derive(Clone, Copy, PartialEq)]
enum Condition {
    Nominal,
    /// Brightness from 0.45 to 1.25 across the image.
    Uneven,
    /// Everything 60 gray levels brighter (clipped at 255).
    Brighter,
    /// The part darker than its background.
    Reversed,
    /// The part only 28 gray levels above the mean background.
    LowContrast,
    /// 5 × 5 box blur.
    Blur,
    /// Gaussian noise, σ 15.
    Noise,
    /// A flat block over the leg end: about 20 / 40 / 60 % of the edges.
    Occluded(u8),
    /// A flat block over the hole end (about 40 %).
    OccludedOtherEnd,
    /// Bars, a disc and a mirrored bracket (a near look-alike).
    Clutter,
    /// The part without its hole (a missing feature).
    MissingHole,
    /// The part 0.9 or 1.12 times the model's size.
    Scaled,
}

fn texture(x: f64, y: f64) -> f64 {
    92.0 + 16.0 * (x / 11.0).sin() * (y / 13.0).cos()
}

fn scene(
    w: u32,
    h: u32,
    parts: &[Truth],
    shape: fn(f64, f64, bool) -> Option<f64>,
    condition: Condition,
    rng: &mut Rng,
) -> Image {
    let mut data = vec![0f64; (w * h) as usize];
    let rotations: Vec<(f64, f64)> = parts
        .iter()
        .map(|p| p.angle.to_radians().sin_cos())
        .collect();
    for py in 0..h {
        for px in 0..w {
            let (cx, cy) = (f64::from(px) + 0.5, f64::from(py) + 0.5);
            let mut sum = 0.0;
            for (sx, sy) in [(-0.25, -0.25), (0.25, -0.25), (-0.25, 0.25), (0.25, 0.25)] {
                let (x, y) = (cx + sx, cy + sy);
                let mut v = texture(x, y);
                if condition == Condition::Clutter {
                    let (ax, ay) = (0.15 * f64::from(w), 0.2 * f64::from(h));
                    if (x - ax).abs() <= 30.0 && (y - ay).abs() <= 6.0 {
                        v = 200.0;
                    }
                    if (x - 0.85 * f64::from(w)).hypot(y - 0.8 * f64::from(h)) <= 14.0 {
                        v = 205.0;
                    }
                    if (x - 0.2 * f64::from(w)).abs() <= 6.0
                        && (y - 0.78 * f64::from(h)).abs() <= 28.0
                    {
                        v = 210.0;
                    }
                    // A mirrored bracket (leg on the other side), unturned.
                    let (mx, my) = (0.82 * f64::from(w), 0.18 * f64::from(h));
                    if let Some(g) = bracket(x - mx, -(y - my), true) {
                        v = g;
                    }
                }
                for (p, (s, c)) in parts.iter().zip(&rotations) {
                    let reach = 50.0 * p.scale;
                    if (x - p.x).abs() > reach || (y - p.y).abs() > reach {
                        continue;
                    }
                    let (dx, dy) = ((x - p.x) / p.scale, (y - p.y) / p.scale);
                    let (u, w2) = (c * dx + s * dy, -s * dx + c * dy);
                    let hole = condition != Condition::MissingHole;
                    if let Some(g) = shape(u, w2, hole) {
                        v = match condition {
                            Condition::Reversed => {
                                if g > 100.0 {
                                    20.0
                                } else {
                                    160.0
                                }
                            }
                            Condition::LowContrast => {
                                if g > 100.0 {
                                    120.0
                                } else {
                                    80.0
                                }
                            }
                            _ => g,
                        };
                    }
                    let block = match condition {
                        Condition::Occluded(20) => u < -22.0,
                        Condition::Occluded(40) => u < -8.0,
                        Condition::Occluded(_) => u < 8.0,
                        Condition::OccludedOtherEnd => u > 6.0,
                        _ => false,
                    };
                    if block && w2.abs() < 40.0 && u.abs() < 45.0 {
                        v = 128.0;
                    }
                }
                match condition {
                    Condition::Uneven => v *= 0.45 + 0.8 * x / f64::from(w),
                    Condition::Brighter => v += 60.0,
                    _ => {}
                }
                sum += v;
            }
            data[(py * w + px) as usize] = sum / 4.0;
        }
    }
    if condition == Condition::Blur {
        let (wu, hu) = (w as usize, h as usize);
        let mut blurred = data.clone();
        for y in 2..hu - 2 {
            for x in 2..wu - 2 {
                let mut s = 0.0;
                for dy in 0..5 {
                    for dx in 0..5 {
                        s += data[(y + dy - 2) * wu + x + dx - 2];
                    }
                }
                blurred[y * wu + x] = s / 25.0;
            }
        }
        data = blurred;
    }
    if condition == Condition::Noise {
        for v in &mut data {
            *v += 15.0 * rng.normal();
        }
    }
    let bytes = data
        .iter()
        .map(|v| v.round().clamp(0.0, 255.0) as u8)
        .collect();
    Image::from_vec(w, h, PixelFormat::Gray8, bytes).unwrap()
}

fn train(registry: &Registry, shape: fn(f64, f64, bool) -> Option<f64>, name: &str) -> Value {
    let truth = Truth {
        x: 120.0,
        y: 100.0,
        angle: 0.0,
        scale: 1.0,
    };
    let reference = scene(260, 220, &[truth], shape, Condition::Nominal, &mut Rng(1));
    let literal: ov_core::Literal = ov_core::serde_json::from_value(ov_core::serde_json::json!({
        "center": {"x": 120.0, "y": 100.0, "frame": "image"}, "width": 76.0, "height": 76.0
    }))
    .unwrap();
    let region = registry
        .value_from_literal(&literal, &TypeId::from_static("std.rectangle").into())
        .unwrap();
    let o = run(
        registry,
        "std.pattern.train",
        &[
            ("image", Value::Image(reference)),
            ("region", region),
            ("name", Value::String(name.into())),
            ("frame", Value::String(name.into())),
        ],
    );
    out(&o, "model")
}

// ------------------------------------------------------------ methods

/// One reported pose: position, angle (°), score.
#[derive(Clone, Copy, Debug)]
struct Hit {
    x: f64,
    y: f64,
    angle: f64,
    score: f64,
}

struct Answer {
    hits: Vec<Hit>,
    ms: f64,
    /// find_shape only: coverage of the best match and the outcome.
    coverage: Option<f64>,
    outcome: Option<String>,
}

fn hits(matches: &Value) -> Vec<Hit> {
    matches
        .as_list()
        .unwrap()
        .items()
        .iter()
        .map(|m| {
            let p = field(m, "position");
            Hit {
                x: num(&field(&p, "x")),
                y: num(&field(&p, "y")),
                angle: num(&field(m, "angle")),
                score: num(&field(m, "score")),
            }
        })
        .collect()
}

#[derive(Clone, Copy)]
struct Search {
    scale: (f64, f64),
    max_matches: i64,
    any_polarity: bool,
}

fn find_shape(registry: &Registry, image: &Image, model: &Value, s: Search) -> Answer {
    let mut inputs = vec![
        ("image", Value::Image(image.clone())),
        ("model", model.clone()),
        ("min_angle", Value::Float(-180.0)),
        ("max_angle", Value::Float(180.0)),
        ("min_scale", Value::Float(s.scale.0)),
        ("max_scale", Value::Float(s.scale.1)),
        ("max_matches", Value::Int(s.max_matches)),
        // The same threshold as find_pattern's below (the scores differ in
        // meaning: mean edge alignment against correlation).
        // OV_EVAL_SHAPE_MIN_SCORE overrides it for a supplementary run.
        (
            "min_score",
            Value::Float(
                std::env::var("OV_EVAL_SHAPE_MIN_SCORE")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0.5),
            ),
        ),
    ];
    if s.any_polarity {
        inputs.push((
            "polarity",
            Value::enumeration(
                TypeId::from_static("std.edge_polarity"),
                VariantId::from_static("any"),
            ),
        ));
    }
    let (o, ms) = timed(|| run(registry, "std.pattern.find_shape", &inputs));
    let evidence = out(&o, "evidence");
    let coverage = evidence
        .as_list()
        .unwrap()
        .items()
        .first()
        .map(|e| num(&field(e, "coverage")));
    let outcome = out(&o, "outcome")
        .as_enum()
        .map(|e| e.variant().as_str().to_owned());
    Answer {
        hits: hits(&out(&o, "matches")),
        ms,
        coverage,
        outcome,
    }
}

fn find_pattern(registry: &Registry, image: &Image, model: &Value, s: Search) -> Answer {
    let inputs = [
        ("image", Value::Image(image.clone())),
        ("model", model.clone()),
        ("min_angle", Value::Float(-180.0)),
        ("max_angle", Value::Float(180.0)),
        ("angle_step", Value::Float(1.0)),
        ("min_scale", Value::Float(s.scale.0)),
        ("max_scale", Value::Float(s.scale.1)),
        ("scale_step", Value::Float(0.04)),
        ("min_score", Value::Float(0.5)),
        ("max_matches", Value::Int(s.max_matches)),
        ("max_poses", Value::Int(100_000)),
    ];
    let (o, ms) = timed(|| run(registry, "opencv.imgproc.find_pattern", &inputs));
    Answer {
        hits: hits(&out(&o, "matches")),
        ms,
        coverage: None,
        outcome: None,
    }
}

fn mat(image: &Image) -> Mat {
    lend(image, |m, _| Ok(m.try_clone().unwrap())).unwrap()
}

/// Guil with Canny 30/90, position threshold 40, angle threshold 400 (the
/// best setting of the earlier sweep, docs/pattern-matching.md). Hits
/// ordered by position votes.
fn guil(image: &Image, template: &Image, s: Search) -> Answer {
    let src = mat(image);
    let tmpl = mat(template);
    let (hits, ms) = timed(|| {
        let mut g = imgproc::create_generalized_hough_guil().unwrap();
        g.set_min_angle(0.0).unwrap();
        g.set_max_angle(360.0).unwrap();
        g.set_angle_step(1.0).unwrap();
        g.set_min_scale(s.scale.0.min(0.95)).unwrap();
        g.set_max_scale(s.scale.1.max(1.05)).unwrap();
        g.set_scale_step(0.05).unwrap();
        g.set_scale_thresh(100).unwrap();
        g.set_canny_low_thresh(30).unwrap();
        g.set_canny_high_thresh(90).unwrap();
        g.set_pos_thresh(40).unwrap();
        g.set_angle_thresh(400).unwrap();
        g.set_template(&tmpl, Point::new(38, 38)).unwrap();
        let mut found: Vector<Vec4f> = Vector::new();
        let mut votes = Mat::default();
        g.detect(&src, &mut found, &mut votes).unwrap();
        let mut hits: Vec<Hit> = (0..found.len())
            .map(|i| {
                let f = found.get(i).unwrap();
                let v = votes
                    .at_2d::<opencv::core::Vec3i>(0, i as i32)
                    .map(|v| v[0])
                    .unwrap_or(0);
                // OpenCV pixel centres are ours − 0.5.
                Hit {
                    x: f64::from(f[0]) + 0.5,
                    y: f64::from(f[1]) + 0.5,
                    angle: f64::from(f[3]),
                    score: f64::from(v),
                }
            })
            .collect();
        hits.sort_by(|a, b| b.score.total_cmp(&a.score));
        hits.truncate(s.max_matches as usize);
        hits
    });
    Answer {
        hits,
        ms,
        coverage: None,
        outcome: None,
    }
}

// ------------------------------------------------------------- scoring

fn angle_error(a: f64, b: f64, period: f64) -> f64 {
    let d = (a - b).rem_euclid(period);
    d.min(period - d)
}

#[derive(Default)]
struct Tally {
    trials: usize,
    instances: usize,
    correct: usize,
    false_hits: usize,
    position_errors: Vec<f64>,
    angle_errors: Vec<f64>,
    scores: Vec<f64>,
    coverages: Vec<f64>,
    times: Vec<f64>,
    outcomes: std::collections::BTreeMap<String, usize>,
}

impl Tally {
    fn add(&mut self, truths: &[Truth], answer: &Answer, period: f64) {
        self.trials += 1;
        self.instances += truths.len();
        self.times.push(answer.ms);
        if let Some(c) = answer.coverage {
            self.coverages.push(c);
        }
        if let Some(o) = &answer.outcome {
            *self.outcomes.entry(o.clone()).or_default() += 1;
        }
        let mut used = vec![false; answer.hits.len()];
        for t in truths {
            let best = answer
                .hits
                .iter()
                .enumerate()
                .filter(|(i, _)| !used[*i])
                .map(|(i, h)| {
                    (
                        i,
                        (h.x - t.x).hypot(h.y - t.y),
                        angle_error(h.angle, t.angle, period),
                    )
                })
                .filter(|(_, e, a)| *e < POSITION_OK && *a < ANGLE_OK)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((i, e, a)) = best {
                used[i] = true;
                self.correct += 1;
                self.position_errors.push(e);
                self.angle_errors.push(a);
                self.scores.push(answer.hits[i].score);
            }
        }
        self.false_hits += used.iter().filter(|u| !**u).count();
    }

    fn row(&self, condition: &str, method: &str) -> String {
        let mean = |v: &[f64]| {
            if v.is_empty() {
                f64::NAN
            } else {
                v.iter().sum::<f64>() / v.len() as f64
            }
        };
        let max = |v: &[f64]| v.iter().copied().fold(f64::NAN, f64::max);
        let rms = |v: &[f64]| {
            if v.is_empty() {
                f64::NAN
            } else {
                (v.iter().map(|e| e * e).sum::<f64>() / v.len() as f64).sqrt()
            }
        };
        let dash = |x: f64, digits: usize| {
            if x.is_nan() {
                "—".to_owned()
            } else {
                format!("{x:.digits$}")
            }
        };
        let outcomes = if self.outcomes.is_empty() {
            String::new()
        } else {
            let parts: Vec<String> = self
                .outcomes
                .iter()
                .map(|(k, v)| format!("{k} {v}"))
                .collect();
            format!(" ({})", parts.join(", "))
        };
        format!(
            "| {condition} | {method} | {}/{} | {} | {} | {} | {} | {} | {} | {}{} |",
            self.correct,
            self.instances,
            self.false_hits,
            dash(rms(&self.position_errors), 3),
            dash(max(&self.position_errors), 3),
            dash(mean(&self.angle_errors), 3),
            dash(mean(&self.scores), 3),
            dash(median(self.times.clone()), 1),
            dash(mean(&self.coverages), 2),
            outcomes
        )
    }
}

// ---------------------------------------------------------------- main

/// Random poses away from the border (and from each other when several).
fn poses(rng: &mut Rng, w: u32, h: u32, n: usize, scale: (f64, f64)) -> Vec<Truth> {
    let margin = 60.0;
    let mut out: Vec<Truth> = Vec::new();
    while out.len() < n {
        let t = Truth {
            x: rng.range(margin, f64::from(w) - margin),
            y: rng.range(margin, f64::from(h) - margin),
            angle: rng.range(-180.0, 180.0),
            scale: rng.range(scale.0, scale.1),
        };
        // Clear of each other and of the clutter's mirrored bracket.
        let clear = out.iter().all(|o| (o.x - t.x).hypot(o.y - t.y) > 110.0)
            && (t.x - 0.82 * f64::from(w)).hypot(t.y - 0.18 * f64::from(h)) > 100.0
            && (t.x - 0.15 * f64::from(w)).hypot(t.y - 0.2 * f64::from(h)) > 90.0
            && (t.x - 0.85 * f64::from(w)).hypot(t.y - 0.8 * f64::from(h)) > 80.0
            && (t.x - 0.2 * f64::from(w)).hypot(t.y - 0.78 * f64::from(h)) > 80.0;
        if clear {
            out.push(t);
        }
    }
    out
}

const HEADER: &str = "| Condition | Method | Correct | False | RMS position error (px) | Worst position error (px) | Mean angle error (°) | Mean score | Median ms | Coverage (outcomes) |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |";

fn main() {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_calib::CalibrationExtension).unwrap();
    registry.load(&OpenCvExtension).unwrap();
    let model = train(&registry, bracket, "bracket");
    let bar_model = train(&registry, |u, v, _| bar(u, v), "bar");
    let template = match field(&model, "template") {
        Value::Image(t) => t,
        _ => unreachable!(),
    };
    let single = Search {
        scale: (1.0, 1.0),
        max_matches: 1,
        any_polarity: false,
    };

    println!("## Conditions at 640 × 480 ({TRIALS} random poses each)\n");
    println!("{HEADER}");
    let conditions: Vec<(&str, Condition)> = vec![
        ("nominal", Condition::Nominal),
        ("uneven illumination", Condition::Uneven),
        ("brighter (+60)", Condition::Brighter),
        ("contrast reversed", Condition::Reversed),
        ("reduced contrast", Condition::LowContrast),
        ("blur (5 × 5 box)", Condition::Blur),
        ("noise (σ 15)", Condition::Noise),
        ("occluded about 20 %", Condition::Occluded(20)),
        ("occluded about 40 %", Condition::Occluded(40)),
        ("occluded about 60 %", Condition::Occluded(60)),
        ("occluded 40 %, other end", Condition::OccludedOtherEnd),
        ("clutter and a mirrored look-alike", Condition::Clutter),
        ("missing hole", Condition::MissingHole),
        ("scale 0.9–1.12 (searched 0.85–1.15)", Condition::Scaled),
    ];
    // OV_EVAL_ONLY=<text>: only the conditions whose label contains it.
    let only = std::env::var("OV_EVAL_ONLY").ok();
    for (label, condition) in conditions {
        if only.as_deref().is_some_and(|o| !label.contains(o)) {
            continue;
        }
        let mut rng = Rng(0x5eed ^ label.len() as u64);
        let scale = if condition == Condition::Scaled {
            (0.9, 1.12)
        } else {
            (1.0, 1.0)
        };
        let search = Search {
            scale: if condition == Condition::Scaled {
                (0.85, 1.15)
            } else {
                (1.0, 1.0)
            },
            ..single
        };
        let (mut shape, mut shape_any, mut ncc, mut hough) = (
            Tally::default(),
            Tally::default(),
            Tally::default(),
            Tally::default(),
        );
        for _ in 0..TRIALS {
            let truth = poses(&mut rng, 640, 480, 1, scale);
            let image = scene(640, 480, &truth, bracket, condition, &mut rng);
            shape.add(
                &truth,
                &find_shape(&registry, &image, &model, search),
                360.0,
            );
            if condition == Condition::Reversed {
                let any = Search {
                    any_polarity: true,
                    ..search
                };
                shape_any.add(&truth, &find_shape(&registry, &image, &model, any), 360.0);
            }
            ncc.add(
                &truth,
                &find_pattern(&registry, &image, &model, search),
                360.0,
            );
            eprintln!(
                "{label}: shape {:.0} ms, ncc {:.0} ms",
                shape.times.last().unwrap(),
                ncc.times.last().unwrap()
            );
            // Canny on noise gives so many edge points that one Guil
            // detection ran for over three minutes: not run there.
            if condition != Condition::Noise {
                hough.add(&truth, &guil(&image, &template, search), 360.0);
                eprintln!("{label}: guil {:.0} ms", hough.times.last().unwrap());
            }
        }
        println!("{}", shape.row(label, "find_shape (same polarity)"));
        if condition == Condition::Reversed {
            println!("{}", shape_any.row(label, "find_shape (any polarity)"));
        }
        println!("{}", ncc.row(label, "find_pattern (NCC)"));
        if condition == Condition::Noise {
            println!(
                "| {label} | generalized Hough (Guil) | not run: one detection took over 3 minutes | | | | | | | |"
            );
        } else {
            println!("{}", hough.row(label, "generalized Hough (Guil)"));
        }
    }

    // Several instances: three brackets, up to five matches asked for.
    {
        let label = "three instances (5 asked for)";
        let mut rng = Rng(0x3);
        let search = Search {
            max_matches: 5,
            ..single
        };
        let (mut shape, mut ncc, mut hough) =
            (Tally::default(), Tally::default(), Tally::default());
        for _ in 0..TRIALS {
            let truth = poses(&mut rng, 640, 480, 3, (1.0, 1.0));
            let image = scene(640, 480, &truth, bracket, Condition::Nominal, &mut rng);
            shape.add(
                &truth,
                &find_shape(&registry, &image, &model, search),
                360.0,
            );
            ncc.add(
                &truth,
                &find_pattern(&registry, &image, &model, search),
                360.0,
            );
            hough.add(&truth, &guil(&image, &template, search), 360.0);
        }
        println!("{}", shape.row(label, "find_shape"));
        println!("{}", ncc.row(label, "find_pattern (NCC)"));
        println!("{}", hough.row(label, "generalized Hough (Guil)"));
    }

    // A symmetric part: its angle is defined modulo 180°. find_shape should
    // say so (ambiguous_orientation) rather than pick one.
    {
        let label = "symmetric bar (angle mod 180°)";
        let mut rng = Rng(0x5);
        let (mut shape, mut ncc) = (Tally::default(), Tally::default());
        for _ in 0..TRIALS {
            let truth = poses(&mut rng, 640, 480, 1, (1.0, 1.0));
            let image = scene(
                640,
                480,
                &truth,
                |u, v, _| bar(u, v),
                Condition::Nominal,
                &mut rng,
            );
            shape.add(
                &truth,
                &find_shape(&registry, &image, &bar_model, single),
                180.0,
            );
            ncc.add(
                &truth,
                &find_pattern(&registry, &image, &bar_model, single),
                180.0,
            );
        }
        println!("{}", shape.row(label, "find_shape"));
        println!("{}", ncc.row(label, "find_pattern (NCC)"));
    }

    // Image size: nominal scenes, 3 random poses each.
    println!("\n## Image size (nominal, 3 random poses each)\n");
    println!("{HEADER}");
    for (w, h) in [(640u32, 480u32), (1920, 1200), (4096, 3000)] {
        let mut rng = Rng(u64::from(w));
        let label = format!("{w} × {h}");
        let (mut shape, mut ncc, mut hough) =
            (Tally::default(), Tally::default(), Tally::default());
        for _ in 0..3 {
            let truth = poses(&mut rng, w, h, 1, (1.0, 1.0));
            let image = scene(w, h, &truth, bracket, Condition::Nominal, &mut rng);
            shape.add(
                &truth,
                &find_shape(&registry, &image, &model, single),
                360.0,
            );
            ncc.add(
                &truth,
                &find_pattern(&registry, &image, &model, single),
                360.0,
            );
            hough.add(&truth, &guil(&image, &template, single), 360.0);
        }
        println!("{}", shape.row(&label, "find_shape"));
        println!("{}", ncc.row(&label, "find_pattern (NCC)"));
        println!("{}", hough.row(&label, "generalized Hough (Guil)"));
    }

    // Fixed cost: one call on an image barely larger than the template
    // (model preparation dominates).
    let small = scene(
        96,
        96,
        &[Truth {
            x: 48.0,
            y: 48.0,
            angle: 0.0,
            scale: 1.0,
        }],
        bracket,
        Condition::Nominal,
        &mut Rng(9),
    );
    let fixed_shape = median(
        (0..5)
            .map(|_| find_shape(&registry, &small, &model, single).ms)
            .collect(),
    );
    let fixed_ncc = median(
        (0..5)
            .map(|_| find_pattern(&registry, &small, &model, single).ms)
            .collect(),
    );
    println!(
        "\nFixed cost (96 × 96 image, model preparation included): find_shape {fixed_shape:.1} ms, \
         find_pattern {fixed_ncc:.1} ms."
    );
}
