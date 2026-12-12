//! Pattern training (ov-std) and matching (`src/pattern.rs`) on images
//! rendered with the pattern at known poses.

#![cfg(feature = "native")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use ov_core::{
    CancellationToken, ExecContext, FieldId, Image, ImageSpatial, NodeError, NodeTypeId,
    PixelFormat, PortId, Registry, Type, TypeId, Value,
};
use ov_opencv::OpenCvExtension;

fn registry() -> Registry {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_calib::CalibrationExtension).unwrap();
    registry.load(&OpenCvExtension).unwrap();
    registry
}

fn run(node: &str, inputs: &[(&str, Value)]) -> Result<Vec<(PortId, Value)>, NodeError> {
    let registry = registry();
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
    instance.execute(&mut ctx)?;
    Ok(outputs)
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

fn f(id: &'static str, v: Value) -> (FieldId, Value) {
    (FieldId::from_static(id), v)
}

fn point(x: f64, y: f64, frame: &str) -> Value {
    Value::structure(
        TypeId::from_static("std.point2d"),
        vec![
            f("x", Value::Float(x)),
            f("y", Value::Float(y)),
            f("frame", Value::String(frame.into())),
        ],
    )
}

fn rectangle(cx: f64, cy: f64, w: f64, h: f64, frame: &str) -> Value {
    let registry = registry();
    let literal: ov_core::Literal = ov_core::serde_json::from_value(ov_core::serde_json::json!({
        "center": {"x": cx, "y": cy, "frame": frame}, "width": w, "height": h
    }))
    .unwrap();
    registry
        .value_from_literal(&literal, &TypeId::from_static("std.rectangle").into())
        .unwrap()
}

/// The pattern in model coordinates (origin at its centre): a bar, a disc
/// above its right end and a dark square below its left end, so that every
/// rotation looks different.
fn pattern(x: f64, y: f64) -> Option<f64> {
    if (x + 10.0).abs() <= 3.0 && (y - 10.0).abs() <= 3.0 {
        Some(30.0)
    } else if x.abs() <= 14.0 && y.abs() <= 4.0 {
        Some(225.0)
    } else if (x - 8.0).hypot(y + 10.0) <= 5.0 {
        Some(210.0)
    } else {
        None
    }
}

/// A pose: origin position, angle (degrees) and scale.
#[derive(Clone, Copy, Debug)]
struct Pose {
    x: f64,
    y: f64,
    angle: f64,
    scale: f64,
}

fn render(w: u32, h: u32, poses: &[Pose]) -> Image {
    let mut data = Vec::with_capacity((w * h) as usize);
    for py in 0..h {
        for px in 0..w {
            let mut sum = 0.0;
            for (sx, sy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let (x, y) = (f64::from(px) + sx, f64::from(py) + sy);
                let mut v = 100.0 + 25.0 * (x / 7.0).sin() * (y / 9.0).cos();
                for p in poses {
                    let (s, c) = p.angle.to_radians().sin_cos();
                    let (dx, dy) = (x - p.x, y - p.y);
                    // Inverse pose: image point → model point.
                    let (mx, my) = ((c * dx + s * dy) / p.scale, (-s * dx + c * dy) / p.scale);
                    if let Some(g) = pattern(mx, my) {
                        v = g;
                    }
                }
                sum += v;
            }
            data.push((sum / 4.0).round() as u8);
        }
    }
    Image::from_vec(w, h, PixelFormat::Gray8, data).unwrap()
}

fn train() -> Value {
    let reference = render(
        80,
        80,
        &[Pose {
            x: 40.0,
            y: 40.0,
            angle: 0.0,
            scale: 1.0,
        }],
    );
    let o = run(
        "std.pattern.train",
        &[
            ("image", Value::Image(reference)),
            ("region", rectangle(40.0, 40.0, 40.0, 40.0, "image")),
            ("origin", Value::some(point(40.0, 40.0, "image"))),
            ("name", Value::String("bracket".into())),
            ("frame", Value::String("bracket".into())),
        ],
    )
    .unwrap();
    out(&o, "model")
}

#[test]
fn find_pattern_recovers_rotated_and_scaled_instances() {
    let model = train();
    let truth = [
        Pose {
            x: 62.3,
            y: 58.6,
            angle: 0.0,
            scale: 1.0,
        },
        Pose {
            x: 181.7,
            y: 92.2,
            angle: 37.0,
            scale: 1.0,
        },
        Pose {
            x: 110.4,
            y: 171.9,
            angle: -21.5,
            scale: 1.0,
        },
    ];
    let image = render(260, 230, &truth).with_spatial(ImageSpatial::at("camera", 0.0, 0.0));
    let o = run(
        "opencv.imgproc.find_pattern",
        &[
            ("image", Value::Image(image)),
            ("model", model.clone()),
            ("min_angle", Value::Float(-45.0)),
            ("max_angle", Value::Float(45.0)),
            ("angle_step", Value::Float(2.0)),
            ("max_matches", Value::Int(5)),
        ],
    )
    .unwrap();
    let matches = out(&o, "matches").as_list().unwrap().items().to_vec();
    assert_eq!(matches.len(), 3, "exactly the three instances");
    let mut worst = (0.0f64, 0.0f64);
    for t in truth {
        let m = matches
            .iter()
            .min_by(|a, b| {
                let d = |m: &Value| {
                    let p = field(m, "position");
                    (num(&field(&p, "x")) - t.x).hypot(num(&field(&p, "y")) - t.y)
                };
                d(a).total_cmp(&d(b))
            })
            .unwrap();
        let p = field(m, "position");
        let error = (num(&field(&p, "x")) - t.x).hypot(num(&field(&p, "y")) - t.y);
        let angle_error = (num(&field(m, "angle")) - t.angle).abs();
        eprintln!(
            "truth {t:?}: position error {error:.3} px, angle error {angle_error:.3}°, score {:.4}",
            num(&field(m, "score"))
        );
        worst = (worst.0.max(error), worst.1.max(angle_error));
        assert!(num(&field(m, "score")) > 0.9);
        // The pose maps the model frame onto the image: a model point 10
        // units along x lands where the truth puts it.
        let pose = field(m, "pose");
        assert!(matches!(field(&pose, "from"), Value::String(s) if &*s == "bracket"));
        assert!(matches!(field(&pose, "to"), Value::String(s) if &*s == "camera"));
        let (s, c) = num(&field(&pose, "angle")).to_radians().sin_cos();
        let k = num(&field(&pose, "scale"));
        let (ts, tc) = t.angle.to_radians().sin_cos();
        let mapped = (
            num(&field(&pose, "x")) + k * c * 10.0,
            num(&field(&pose, "y")) + k * s * 10.0,
        );
        let expected = (t.x + tc * 10.0, t.y + ts * 10.0);
        assert!((mapped.0 - expected.0).hypot(mapped.1 - expected.1) < 0.6);
    }
    assert!(worst.0 < 0.5 && worst.1 < 0.75, "worst errors {worst:?}");
    // Best first, ranks in order.
    let scores: Vec<f64> = matches.iter().map(|m| num(&field(m, "score"))).collect();
    assert!(scores.windows(2).all(|w| w[0] >= w[1]));
    // A scaled instance with a scale search.
    let scaled = Pose {
        x: 90.0,
        y: 80.0,
        angle: 10.0,
        scale: 1.15,
    };
    let image = render(180, 160, &[scaled]);
    let o = run(
        "opencv.imgproc.find_pattern",
        &[
            ("image", Value::Image(image)),
            ("model", model),
            ("min_angle", Value::Float(0.0)),
            ("max_angle", Value::Float(20.0)),
            ("angle_step", Value::Float(2.0)),
            ("min_scale", Value::Float(0.9)),
            ("max_scale", Value::Float(1.25)),
            ("scale_step", Value::Float(0.05)),
        ],
    )
    .unwrap();
    let Value::Optional(best) = out(&o, "best") else {
        panic!()
    };
    let best = best.value().unwrap().clone();
    let p = field(&best, "position");
    let error = (num(&field(&p, "x")) - scaled.x).hypot(num(&field(&p, "y")) - scaled.y);
    let scale = num(&field(&best, "scale"));
    eprintln!(
        "scaled: position error {error:.3} px, scale {scale:.3}, angle {:.3}",
        num(&field(&best, "angle"))
    );
    assert!(
        error < 1.0 && (scale - 1.15).abs() <= 0.051,
        "{error} {scale}"
    );
    // Measured 8.64° for a true 10°: the angle refinement is weaker when
    // the scale is searched too (docs/pattern-matching.md).
    assert!((num(&field(&best, "angle")) - scaled.angle).abs() < 2.0);
}

#[test]
fn find_pattern_reports_nothing_found_as_a_result() {
    let model = train();
    let empty = render(120, 120, &[]);
    let o = run(
        "opencv.imgproc.find_pattern",
        &[("image", Value::Image(empty)), ("model", model.clone())],
    )
    .unwrap();
    assert!(matches!(out(&o, "found"), Value::Bool(false)));
    assert!(matches!(out(&o, "count"), Value::Int(0)));
    let error = run(
        "opencv.imgproc.find_pattern",
        &[
            ("image", Value::Image(render(120, 120, &[]))),
            ("model", model),
            ("min_angle", Value::Float(-180.0)),
            ("max_angle", Value::Float(180.0)),
            ("angle_step", Value::Float(0.05)),
        ],
    )
    .unwrap_err();
    assert_eq!(error.code.as_deref(), Some("too-many-poses"));
}

#[test]
fn pattern_matches_have_the_standard_layout() {
    let registry = registry();
    let fields_of = |id: &'static str| -> Vec<String> {
        match &registry.type_def(&TypeId::from_static(id)).unwrap().kind {
            ov_core::TypeKind::Struct { fields } => {
                fields.iter().map(|f| f.id.as_str().to_owned()).collect()
            }
            other => panic!("{other:?}"),
        }
    };
    let image = render(
        120,
        120,
        &[Pose {
            x: 60.0,
            y: 60.0,
            angle: 0.0,
            scale: 1.0,
        }],
    );
    let o = run(
        "opencv.imgproc.find_pattern",
        &[("image", Value::Image(image)), ("model", train())],
    )
    .unwrap();
    let m = out(&o, "matches").as_list().unwrap().items()[0].clone();
    let names = |v: &Value| -> Vec<String> {
        v.as_struct()
            .unwrap()
            .fields()
            .iter()
            .map(|(id, _)| id.as_str().to_owned())
            .collect()
    };
    assert_eq!(names(&m), fields_of("std.pattern_match"));
    assert_eq!(names(&field(&m, "pose")), fields_of("std.transform2d"));
    // The pose makes a fixture.
    let o = run(
        "std.fixture.make",
        &[
            ("pose", field(&m, "pose")),
            ("source", Value::none(ov_core::core_types::INT.into())),
        ],
    );
    assert!(o.is_ok(), "{o:?}");
}

#[test]
fn the_pyramid_search_agrees_with_the_exhaustive_search() {
    let model = train();
    let truth = [
        Pose {
            x: 62.3,
            y: 58.6,
            angle: 0.0,
            scale: 1.0,
        },
        Pose {
            x: 181.7,
            y: 92.2,
            angle: 37.0,
            scale: 1.0,
        },
        Pose {
            x: 110.4,
            y: 171.9,
            angle: -21.5,
            scale: 1.0,
        },
    ];
    let search = |levels: i64| {
        let o = run(
            "opencv.imgproc.find_pattern",
            &[
                ("image", Value::Image(render(260, 230, &truth))),
                ("model", model.clone()),
                ("min_angle", Value::Float(-45.0)),
                ("max_angle", Value::Float(45.0)),
                ("angle_step", Value::Float(2.0)),
                ("max_matches", Value::Int(5)),
                ("levels", Value::Int(levels)),
            ],
        )
        .unwrap();
        let mut found: Vec<(f64, f64, f64)> = out(&o, "matches")
            .as_list()
            .unwrap()
            .items()
            .iter()
            .map(|m| {
                let p = field(m, "position");
                (
                    num(&field(&p, "x")),
                    num(&field(&p, "y")),
                    num(&field(m, "angle")),
                )
            })
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found
    };
    let (exhaustive, pyramid) = (search(0), search(-1));
    assert_eq!(exhaustive.len(), 3);
    assert_eq!(pyramid.len(), 3);
    for (e, p) in exhaustive.iter().zip(&pyramid) {
        assert!((e.0 - p.0).hypot(e.1 - p.1) < 0.3, "{e:?} {p:?}");
        assert!((e.2 - p.2).abs() < 0.75, "{e:?} {p:?}");
    }
    // Two levels by hand give the same instances.
    assert_eq!(search(2).len(), 3);
}
