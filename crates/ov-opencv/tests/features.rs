//! Feature detection, matching and registration (`src/features.rs` with
//! the Rust matcher and estimator of ov-std) on scenes rendered under known
//! transforms: every expected value is ground truth by construction.

#![cfg(feature = "native")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use ov_core::{
    CancellationToken, ExecContext, Image, ImageSpatial, NodeError, NodeTypeId, PixelFormat,
    PortId, Registry, Type, TypeId, Value, VariantId,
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
        .unwrap_or_else(|| panic!("no output {port}"))
        .1
        .clone()
}

fn field(value: &Value, name: &str) -> Value {
    value
        .as_struct()
        .unwrap()
        .field(name)
        .unwrap_or_else(|| panic!("no field {name}"))
        .clone()
}

fn num(value: &Value) -> f64 {
    match value {
        Value::Float(v) => *v,
        Value::Int(v) => *v as f64,
        Value::Quantity(q) => q.magnitude(),
        other => panic!("not a number: {other:?}"),
    }
}

fn int(value: &Value) -> i64 {
    match value {
        Value::Int(v) => *v,
        other => panic!("not an int: {other:?}"),
    }
}

fn text(value: &Value) -> String {
    match value {
        Value::String(s) => s.to_string(),
        Value::Enum(e) => e.variant().as_str().to_owned(),
        other => panic!("not text: {other:?}"),
    }
}

fn boolean(value: &Value) -> bool {
    matches!(value, Value::Bool(true))
}

fn items(value: &Value) -> Vec<Value> {
    value.as_list().unwrap().items().to_vec()
}

type H = [f64; 9];

fn apply(h: &H, x: f64, y: f64) -> (f64, f64) {
    let w = h[6] * x + h[7] * y + h[8];
    (
        (h[0] * x + h[1] * y + h[2]) / w,
        (h[3] * x + h[4] * y + h[5]) / w,
    )
}

fn invert_affine(h: &H) -> H {
    let det = h[0] * h[4] - h[1] * h[3];
    let (a, b, c, d) = (h[4] / det, -h[1] / det, -h[3] / det, h[0] / det);
    [
        a,
        b,
        -(a * h[2] + b * h[5]),
        c,
        d,
        -(c * h[2] + d * h[5]),
        0.0,
        0.0,
        1.0,
    ]
}

fn similarity(scale: f64, degrees: f64, tx: f64, ty: f64) -> H {
    let (s, c) = degrees.to_radians().sin_cos();
    [
        scale * c,
        -scale * s,
        tx,
        scale * s,
        scale * c,
        ty,
        0.0,
        0.0,
        1.0,
    ]
}

/// A deterministic scene of discs and bars on a gradient, in continuous
/// coordinates.
struct Scene {
    discs: Vec<(f64, f64, f64, f64)>,
}

impl Scene {
    fn new(seed: u64, count: usize, extent: f64) -> Self {
        let mut state = seed;
        let mut next = move || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((state >> 33) as f64) / f64::from(1u32 << 31)
        };
        let discs = (0..count)
            .map(|_| {
                (
                    next() * extent,
                    next() * extent,
                    3.0 + next() * 11.0,
                    if next() < 0.5 {
                        40.0 + next() * 60.0
                    } else {
                        160.0 + next() * 80.0
                    },
                )
            })
            .collect();
        Scene { discs }
    }
    fn at(&self, x: f64, y: f64) -> f64 {
        let mut v = 110.0 + 0.1 * x - 0.05 * y;
        for &(cx, cy, r, g) in &self.discs {
            if (x - cx).hypot(y - cy) <= r {
                v = g;
            }
        }
        v
    }
    /// The scene seen through `to_scene` (pixel centre → scene point), 4×
    /// supersampled.
    fn render(&self, w: u32, h: u32, to_scene: &H) -> Image {
        let mut data = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            for x in 0..w {
                let mut sum = 0.0;
                for (sx, sy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                    let (u, v) = apply(to_scene, f64::from(x) + sx, f64::from(y) + sy);
                    sum += self.at(u, v);
                }
                data.push((sum / 4.0).round().clamp(0.0, 255.0) as u8);
            }
        }
        Image::from_vec(w, h, PixelFormat::Gray8, data).unwrap()
    }
}

const IDENTITY: H = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

fn h_of(transform: &Value) -> H {
    let names = [
        "h00", "h01", "h02", "h10", "h11", "h12", "h20", "h21", "h22",
    ];
    names.map(|n| num(&field(transform, n)))
}

/// Largest distance between where `estimate` and `truth` put the corners
/// and centre of a `w`×`h` image.
fn corner_error(estimate: &H, truth: &H, w: f64, h: f64) -> f64 {
    [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h), (w / 2.0, h / 2.0)]
        .iter()
        .map(|&(x, y)| {
            let (a, b) = (apply(estimate, x, y), apply(truth, x, y));
            (a.0 - b.0).hypot(a.1 - b.1)
        })
        .fold(0.0, f64::max)
}

fn detect(node: &str, image: &Image) -> (Vec<Value>, Value) {
    let o = run(node, &[("image", Value::Image(image.clone()))]).unwrap();
    (items(&out(&o, "keypoints")), out(&o, "descriptors"))
}

#[test]
fn detectors_describe_features_that_match_across_a_known_similarity() {
    let scene = Scene::new(7, 90, 320.0);
    let (w, h) = (320u32, 320u32);
    let model = scene
        .render(w, h, &IDENTITY)
        .with_spatial(ImageSpatial::at("model", 0.0, 0.0));
    // The camera sees the scene rotated by 12°, scaled by 0.9 and shifted:
    // truth maps model coordinates to camera coordinates.
    let truth = similarity(0.9, 12.0, 40.0, -10.0);
    let camera = scene
        .render(w, h, &invert_affine(&truth))
        .with_spatial(ImageSpatial::at("camera", 0.0, 0.0));
    for (node, algorithm, element, dimension) in [
        ("opencv.features2d.orb", "opencv.orb", "binary", 256),
        ("opencv.features2d.sift", "opencv.sift", "float32", 128),
        ("opencv.features2d.akaze", "opencv.akaze", "binary", 486),
        ("opencv.features2d.brisk", "opencv.brisk", "binary", 512),
    ] {
        let (kq, dq) = detect(node, &model);
        let (kt, dt) = detect(node, &camera);
        assert!(
            kq.len() >= 30 && kt.len() >= 30,
            "{node}: {} and {} keypoints",
            kq.len(),
            kt.len()
        );
        assert_eq!(text(&field(&dq, "algorithm")), algorithm);
        assert_eq!(text(&field(&dq, "element")), element);
        assert_eq!(int(&field(&dq, "dimension")), dimension, "{node}");
        assert_eq!(int(&field(&dq, "count")) as usize, kq.len());
        // Strongest first.
        let responses: Vec<f64> = kq.iter().map(|k| num(&field(k, "response"))).collect();
        assert!(responses.windows(2).all(|p| p[0] >= p[1]), "{node}");
        let position = field(&kq[0], "position");
        assert_eq!(text(&field(&position, "frame")), "model");
        let o = run("std.features.match", &[("query", dq), ("train", dt)]).unwrap();
        let matches = out(&o, "matches");
        let o = run(
            "std.features.matched_points",
            &[
                ("matches", matches.clone()),
                (
                    "query_keypoints",
                    out(
                        &run(node, &[("image", Value::Image(model.clone()))]).unwrap(),
                        "keypoints",
                    ),
                ),
                (
                    "train_keypoints",
                    out(
                        &run(node, &[("image", Value::Image(camera.clone()))]).unwrap(),
                        "keypoints",
                    ),
                ),
            ],
        )
        .unwrap();
        let o = run(
            "std.features.estimate_transform",
            &[
                ("from_points", out(&o, "query_points")),
                ("to_points", out(&o, "train_points")),
                ("threshold", Value::Float(2.0)),
            ],
        )
        .unwrap();
        let registration = out(&o, "registration");
        assert!(
            boolean(&field(&registration, "valid")),
            "{node}: {registration:?}"
        );
        let transform = out(&o, "transform");
        assert_eq!(text(&field(&transform, "from")), "model");
        assert_eq!(text(&field(&transform, "to")), "camera");
        let error = corner_error(&h_of(&transform), &truth, f64::from(w), f64::from(h));
        let inliers = int(&field(&registration, "inliers"));
        let rms = num(&field(&registration, "rms_residual"));
        eprintln!(
            "{node}: {} / {} keypoints, {} matches, {inliers} inliers, rms {rms:.3} px, corner error {error:.3} px",
            kq.len(),
            kt.len(),
            items(&matches).len()
        );
        assert!(inliers >= 15, "{node}: {inliers} inliers");
        assert!(error < 1.5, "{node}: corner error {error}");
    }
}

#[test]
fn keypoints_are_placed_in_the_frame_and_respect_the_mask() {
    let scene = Scene::new(3, 60, 200.0);
    let image = scene.render(200, 200, &IDENTITY);
    let placed = image
        .clone()
        .with_spatial(ImageSpatial::at("table", 1000.0, 500.0));
    let (plain, _) = detect("opencv.features2d.orb", &image);
    let (moved, _) = detect("opencv.features2d.orb", &placed);
    assert_eq!(plain.len(), moved.len());
    let xy = |k: &Value| {
        let p = field(k, "position");
        (num(&field(&p, "x")), num(&field(&p, "y")))
    };
    let (a, b) = (xy(&plain[0]), xy(&moved[0]));
    assert!((b.0 - a.0 - 1000.0).abs() < 1e-9 && (b.1 - a.1 - 500.0).abs() < 1e-9);
    // Only the left half may hold features.
    let mask = Image::from_vec(
        200,
        200,
        PixelFormat::Gray8,
        (0..200 * 200)
            .map(|i| if i % 200 < 100 { 255 } else { 0 })
            .collect(),
    )
    .unwrap();
    let o = run(
        "opencv.features2d.sift",
        &[
            ("image", Value::Image(image.clone())),
            ("mask", Value::some(Value::Image(mask))),
        ],
    )
    .unwrap();
    let kept = items(&out(&o, "keypoints"));
    assert!(!kept.is_empty());
    assert!(
        kept.iter().all(|k| xy(k).0 <= 101.0),
        "a keypoint outside the mask"
    );
    // A blank image has no features and an empty descriptor matrix.
    let blank = Image::from_vec(64, 64, PixelFormat::Gray8, vec![128; 64 * 64]).unwrap();
    let (none, d) = detect("opencv.features2d.orb", &blank);
    assert!(none.is_empty());
    assert_eq!(int(&field(&d, "count")), 0);
    assert!(matches!(field(&d, "matrix"), Value::Optional(o) if o.value().is_none()));
}

#[test]
fn corner_detectors_find_the_corners_of_rectangles() {
    // Two rectangles: eight corners at known pixel-boundary positions.
    let inside = |x: u32, y: u32| {
        ((20..60).contains(&x) && (20..50).contains(&y))
            || ((80..110).contains(&x) && (30..90).contains(&y))
    };
    let data = (0..120 * 120)
        .map(|i| if inside(i % 120, i / 120) { 220 } else { 30 })
        .collect();
    let image = Image::from_vec(120, 120, PixelFormat::Gray8, data).unwrap();
    let corners = [
        (20.0, 20.0),
        (60.0, 20.0),
        (60.0, 50.0),
        (20.0, 50.0),
        (80.0, 30.0),
        (110.0, 30.0),
        (110.0, 90.0),
        (80.0, 90.0),
    ];
    for response in ["shi_tomasi", "harris"] {
        let o = run(
            "opencv.features2d.corners",
            &[
                ("image", Value::Image(image.clone())),
                (
                    "response",
                    Value::enumeration(
                        TypeId::from_static("opencv.corner_response"),
                        VariantId::from_static(response),
                    ),
                ),
                ("max_corners", Value::Int(8)),
            ],
        )
        .unwrap();
        let found = items(&out(&o, "keypoints"));
        assert_eq!(found.len(), 8, "{response}");
        for (cx, cy) in corners {
            let nearest = found
                .iter()
                .map(|k| {
                    let p = field(k, "position");
                    (num(&field(&p, "x")) - cx).hypot(num(&field(&p, "y")) - cy)
                })
                .fold(f64::MAX, f64::min);
            assert!(
                nearest <= 2.0,
                "{response}: corner ({cx}, {cy}) off by {nearest}"
            );
        }
    }
    // FAST: on perfectly sharp corners neighbouring pixels score the same,
    // and OpenCV's non-maximum suppression (strictly greater than every
    // neighbour) removes the whole plateau; without it the corners are found.
    let fast = |image: &Image, nonmax: bool| {
        let o = run(
            "opencv.features2d.fast",
            &[
                ("image", Value::Image(image.clone())),
                ("nonmax_suppression", Value::Bool(nonmax)),
            ],
        )
        .unwrap();
        items(&out(&o, "keypoints"))
    };
    let found = fast(&image, false);
    assert!(found.iter().all(|k| !boolean(&field(k, "oriented"))));
    for (cx, cy) in corners {
        assert!(
            found.iter().any(|k| {
                let p = field(k, "position");
                (num(&field(&p, "x")) - cx).hypot(num(&field(&p, "y")) - cy) <= 2.5
            }),
            "FAST missed ({cx}, {cy})"
        );
    }
    assert!(fast(&image, true).is_empty());
    assert!(fast(&Scene::new(3, 60, 200.0).render(200, 200, &IDENTITY), true).len() > 50);
}

#[test]
fn phase_correlation_measures_a_subpixel_shift() {
    let scene = Scene::new(11, 120, 300.0);
    let (w, h) = (128u32, 128u32);
    let base = [1.0, 0.0, 60.0, 0.0, 1.0, 70.0, 0.0, 0.0, 1.0];
    let reference = scene.render(w, h, &base);
    // The image sees the scene 6.5 px further left and 3.25 px further up,
    // so content moves by (+6.5, +3.25) from reference to image.
    let shifted = [1.0, 0.0, 60.0 - 6.5, 0.0, 1.0, 70.0 - 3.25, 0.0, 0.0, 1.0];
    let image = scene
        .render(w, h, &shifted)
        .with_spatial(ImageSpatial::at("camera", 0.0, 0.0));
    let o = run(
        "opencv.imgproc.phase_correlate",
        &[
            ("reference", Value::Image(reference.clone())),
            ("image", Value::Image(image)),
        ],
    )
    .unwrap();
    assert!(boolean(&out(&o, "valid")));
    let t = h_of(&out(&o, "transform"));
    eprintln!("phase correlation: ({:.3}, {:.3})", t[2], t[5]);
    assert!(
        (t[2] - 6.5).abs() < 0.25 && (t[5] - 3.25).abs() < 0.25,
        "{t:?}"
    );
    let registration = out(&o, "registration");
    assert_eq!(text(&field(&registration, "model")), "translation");
    assert!(num(&field(&registration, "score")) > 0.1);
    // An unrelated image: a low peak, so the result is invalid, not an error.
    let other = Scene::new(99, 120, 300.0).render(w, h, &base);
    let o = run(
        "opencv.imgproc.phase_correlate",
        &[
            ("reference", Value::Image(reference)),
            ("image", Value::Image(other)),
            ("min_response", Value::Float(0.3)),
        ],
    )
    .unwrap();
    assert!(!boolean(&out(&o, "valid")));
    assert_eq!(
        text(&field(&out(&o, "registration"), "failure")),
        "low-score"
    );
}

#[test]
fn ecc_aligns_a_small_affine_misalignment() {
    let scene = Scene::new(5, 70, 200.0);
    let (w, h) = (160u32, 160u32);
    let template = scene
        .render(w, h, &IDENTITY)
        .with_spatial(ImageSpatial::at("model", 0.0, 0.0));
    let truth = similarity(1.02, 2.0, 3.0, -2.0);
    let image = scene
        .render(w, h, &invert_affine(&truth))
        .with_spatial(ImageSpatial::at("camera", 0.0, 0.0));
    for model in ["affine", "rigid", "homography"] {
        let o = run(
            "opencv.video.find_transform_ecc",
            &[
                ("template", Value::Image(template.clone())),
                ("image", Value::Image(image.clone())),
                (
                    "model",
                    Value::enumeration(
                        TypeId::from_static("std.registration_model"),
                        VariantId::from_static(model),
                    ),
                ),
                ("max_iterations", Value::Int(200)),
            ],
        )
        .unwrap();
        let registration = out(&o, "registration");
        assert!(boolean(&out(&o, "valid")), "{model}: {registration:?}");
        let error = corner_error(
            &h_of(&out(&o, "transform")),
            &truth,
            f64::from(w),
            f64::from(h),
        );
        eprintln!(
            "ECC {model}: corner error {error:.3} px, correlation {:.4}",
            num(&field(&registration, "score"))
        );
        // Rigid cannot represent the 2 % scale: up to about 0.02 × 113 px.
        let bound = if model == "rigid" { 3.0 } else { 0.5 };
        assert!(error < bound, "{model}: corner error {error}");
    }
    let error = run(
        "opencv.video.find_transform_ecc",
        &[
            ("template", Value::Image(template)),
            ("image", Value::Image(image)),
            (
                "model",
                Value::enumeration(
                    TypeId::from_static("std.registration_model"),
                    VariantId::from_static("similarity"),
                ),
            ),
        ],
    )
    .unwrap_err();
    assert_eq!(error.code.as_deref(), Some("unsupported-model"));
}

#[test]
fn dense_registrations_have_the_standard_layout() {
    // The OpenCV extension builds std.registration by id: its fields must
    // be those ov-std registers, in order.
    let registry = registry();
    let definition = registry
        .type_def(&TypeId::from_static("std.registration"))
        .unwrap();
    let expected: Vec<String> = match &definition.kind {
        ov_core::TypeKind::Struct { fields } => {
            fields.iter().map(|f| f.id.as_str().to_owned()).collect()
        }
        other => panic!("not a structure: {other:?}"),
    };
    let image = Scene::new(1, 40, 64.0).render(64, 64, &IDENTITY);
    let o = run(
        "opencv.imgproc.phase_correlate",
        &[
            ("reference", Value::Image(image.clone())),
            ("image", Value::Image(image)),
        ],
    )
    .unwrap();
    let value = out(&o, "registration");
    let got: Vec<String> = value
        .as_struct()
        .unwrap()
        .fields()
        .iter()
        .map(|(id, _)| id.as_str().to_owned())
        .collect();
    assert_eq!(got, expected);
}
