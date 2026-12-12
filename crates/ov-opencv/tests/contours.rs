//! Connected components, contours and contour geometry through OpenCV
//! (custom adapters, `src/contours.rs`), on deterministic reference images
//! with known answers.

#![cfg(feature = "native")]
#![allow(clippy::bool_assert_comparison)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use ov_core::{
    CancellationToken, ExecContext, FieldId, Image, ImageSpatial, NodeError, NodeTypeId,
    PixelFormat, PortId, Registry, Type, TypeId, Value, VariantId,
};
use ov_opencv::OpenCvExtension;
use ov_std::segmentation::{Connectivity, analyze, label_components};

fn registry() -> Registry {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_calib::CalibrationExtension).unwrap();
    registry.load(&OpenCvExtension).unwrap();
    registry
}

/// Runs `node` with `inputs` (others take their defaults).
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

fn text(value: &Value) -> String {
    match value {
        Value::String(s) => s.to_string(),
        other => panic!("not text: {other:?}"),
    }
}

fn flag(value: &Value) -> bool {
    matches!(value, Value::Bool(true))
}

fn items(value: &Value) -> Vec<Value> {
    value.as_list().unwrap().items().to_vec()
}

fn mask(w: u32, h: u32, inside: impl Fn(u32, u32) -> bool) -> Image {
    let mut data = Vec::new();
    for y in 0..h {
        for x in 0..w {
            data.push(if inside(x, y) { 255 } else { 0 });
        }
    }
    Image::from_vec(w, h, PixelFormat::Gray8, data).unwrap()
}

fn variant(ty: &'static str, v: &'static str) -> Value {
    Value::enumeration(TypeId::from_static(ty), VariantId::from_static(v))
}

fn point(x: f64, y: f64, frame: &str) -> Value {
    Value::structure(
        TypeId::from_static("std.point2d"),
        vec![
            (FieldId::from_static("x"), Value::Float(x)),
            (FieldId::from_static("y"), Value::Float(y)),
            (FieldId::from_static("frame"), Value::String(frame.into())),
        ],
    )
}

fn polygon(points: &[(f64, f64)], frame: &str) -> Value {
    let vertices = points.iter().map(|&(x, y)| point(x, y, frame)).collect();
    Value::structure(
        TypeId::from_static("std.polygon"),
        vec![(
            FieldId::from_static("vertices"),
            Value::list(TypeId::from_static("std.point2d").into(), vertices).unwrap(),
        )],
    )
}

fn vertices(polygon: &Value) -> Vec<(f64, f64)> {
    items(&field(polygon, "vertices"))
        .iter()
        .map(|p| (num(&field(p, "x")), num(&field(p, "y"))))
        .collect()
}

fn scalars(image: &Image) -> Vec<f64> {
    let mut v = Vec::new();
    for y in 0..image.height() {
        for x in 0..image.width() {
            v.push(image.scalar_at(x, y).unwrap());
        }
    }
    v
}

/// A deterministic pseudo-random mask with many regions of varied shape.
fn speckle(w: u32, h: u32, seed: u64, density: u64) -> Image {
    let mut state = seed;
    let mut next = || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        state >> 33
    };
    let bits: Vec<bool> = (0..w * h).map(|_| next() % 100 < density).collect();
    mask(w, h, |x, y| bits[(y * w + x) as usize])
}

#[test]
fn opencv_labels_regions_exactly_as_the_standard_library_does() {
    for (seed, density) in [(1, 30), (2, 45), (3, 60), (4, 10)] {
        let m = speckle(97, 61, seed, density);
        for (variant_id, c) in [("four", Connectivity::Four), ("eight", Connectivity::Eight)] {
            let outputs = run(
                "opencv.imgproc.connected_components",
                &[
                    ("mask", Value::Image(m.clone())),
                    (
                        "connectivity",
                        variant("std.segment.connectivity", variant_id),
                    ),
                ],
            )
            .unwrap();
            let Value::Image(labels) = out(&outputs, "labels") else {
                panic!()
            };
            let ours = label_components(&m, c).unwrap();
            assert_eq!(labels.format(), PixelFormat::Gray32S);
            assert_eq!(
                scalars(&labels),
                scalars(&ours.to_image(&m).unwrap()),
                "seed {seed}, {variant_id}"
            );
            assert_eq!(num(&out(&outputs, "count")), f64::from(ours.count));
            // Statistics agree with blob analysis.
            let blobs = analyze(&ours, &m, None, c).unwrap();
            let areas = items(&out(&outputs, "areas"));
            let centroids = items(&out(&outputs, "centroids"));
            let bounds = items(&out(&outputs, "bounds"));
            for (i, blob) in blobs.iter().enumerate() {
                assert_eq!(num(&areas[i]), blob.pixel_count as f64);
                assert!((num(&field(&centroids[i], "x")) - blob.centroid.x).abs() < 1e-9);
                assert!((num(&field(&centroids[i], "y")) - blob.centroid.y).abs() < 1e-9);
                assert_eq!(num(&field(&bounds[i], "width")), blob.bounds.1);
            }
        }
    }
}

#[test]
fn components_are_placed_in_the_frame_of_a_crop() {
    let m = mask(8, 6, |x, y| (2..4).contains(&x) && (1..3).contains(&y))
        .with_spatial(ImageSpatial::at("cam", 100.0, 50.0));
    let outputs = run(
        "opencv.imgproc.connected_components",
        &[("mask", Value::Image(m))],
    )
    .unwrap();
    let Value::Image(labels) = out(&outputs, "labels") else {
        panic!()
    };
    assert_eq!(labels.frame(), "cam");
    assert_eq!(labels.spatial().origin(), (100.0, 50.0));
    let c = &items(&out(&outputs, "centroids"))[0];
    assert_eq!((num(&field(c, "x")), num(&field(c, "y"))), (103.0, 52.0));
    assert_eq!(text(&field(c, "frame")), "cam");
    let b = &items(&out(&outputs, "bounds"))[0];
    let centre = field(b, "center");
    assert_eq!(
        (num(&field(&centre, "x")), num(&field(&centre, "y"))),
        (103.0, 52.0)
    );
}

/// A filled square with a square hole holding an island, plus a dot.
fn nested() -> Image {
    mask(20, 20, |x, y| {
        let outer = (2..15).contains(&x) && (2..15).contains(&y);
        let hole = (5..12).contains(&x) && (5..12).contains(&y);
        let island = (7..10).contains(&x) && (7..10).contains(&y);
        (outer && !hole) || island || (x == 18 && y == 18)
    })
}

#[test]
fn contours_keep_their_nesting() {
    let contours = |retrieval: &'static str| {
        let outputs = run(
            "opencv.imgproc.find_contours",
            &[
                ("mask", Value::Image(nested())),
                ("retrieval", variant("opencv.contour_retrieval", retrieval)),
            ],
        )
        .unwrap();
        items(&out(&outputs, "contours"))
    };
    let tree = contours("tree");
    assert_eq!(tree.len(), 4);
    let depth = |c: &Value| num(&field(c, "depth")) as i64;
    let mut depths: Vec<i64> = tree.iter().map(depth).collect();
    depths.sort();
    assert_eq!(depths, vec![0, 0, 1, 2]);
    for c in &tree {
        let hole = flag(&field(c, "hole"));
        assert_eq!(hole, depth(c) == 1);
        let parent = field(c, "parent");
        let parent = parent.as_optional().unwrap().value().cloned();
        match parent {
            None => assert_eq!(depth(c), 0),
            Some(p) => assert_eq!(depth(&tree[num(&p) as usize]), depth(c) - 1),
        }
        assert_eq!(
            num(&field(c, "index")) as usize,
            tree.iter().position(|o| std::ptr::eq(o, c)).unwrap()
        );
    }
    // The hole's outline runs through the centres of the ring's inner
    // boundary pixels... OpenCV traces hole borders on the region's pixels
    // next to the hole: x and y 4.5 and 11.5 here.
    let hole = tree.iter().find(|c| depth(c) == 1).unwrap();
    let points = vertices(&field(hole, "outline"));
    let (lo, hi) = points
        .iter()
        .fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p.0), h.max(p.0)));
    assert_eq!((lo, hi), (4.5, 12.5));
    assert_eq!(contours("external").len(), 2);
    let two = contours("two_level");
    assert_eq!(two.len(), 4);
    assert!(
        two.iter().all(|c| depth(c) <= 1),
        "an island in a hole starts a new level"
    );
    // The dot: its outline is its cell (D1: no polygon of fewer than
    // three vertices), with no area and no length through the centre.
    let dot = tree
        .iter()
        .find(|c| {
            vertices(&field(c, "outline"))
                == vec![(18.0, 18.0), (19.0, 18.0), (19.0, 19.0), (18.0, 19.0)]
        })
        .unwrap();
    assert_eq!(
        (num(&field(dot, "area")), num(&field(dot, "length"))),
        (0.0, 0.0)
    );
}

#[test]
fn contour_outlines_are_pixel_centres_in_the_frame() {
    let m = mask(10, 8, |x, y| (2..6).contains(&x) && (1..4).contains(&y))
        .with_spatial(ImageSpatial::at("cam", 10.0, 20.0));
    let outputs = run(
        "opencv.imgproc.find_contours",
        &[
            ("mask", Value::Image(m)),
            (
                "approximation",
                variant("opencv.contour_approximation", "simple"),
            ),
        ],
    )
    .unwrap();
    let c = &items(&out(&outputs, "contours"))[0];
    let mut points = vertices(&field(c, "outline"));
    points.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(
        points,
        vec![(12.5, 21.5), (12.5, 23.5), (15.5, 21.5), (15.5, 23.5)]
    );
    assert_eq!(num(&field(c, "area")), 6.0);
    assert_eq!(num(&field(c, "length")), 10.0);
    // Touching the image edge: still a closed boundary.
    let edge = mask(4, 4, |_, _| true);
    let outputs = run(
        "opencv.imgproc.find_contours",
        &[("mask", Value::Image(edge))],
    )
    .unwrap();
    let c = &items(&out(&outputs, "contours"))[0];
    assert_eq!(num(&field(c, "area")), 9.0);
}

/// D1: contours of one or two pixels, and pairs in every direction, are
/// valid polygons — the boundary of their cells — and keep area and length
/// through the centres.
#[test]
#[allow(clippy::type_complexity)]
fn tiny_contours_have_the_outline_of_their_cells() {
    let cases: [(&[(u32, u32)], Vec<(f64, f64)>); 4] = [
        (
            &[(2, 1)],
            vec![(2.0, 1.0), (3.0, 1.0), (3.0, 2.0), (2.0, 2.0)],
        ),
        (
            &[(2, 1), (3, 1)],
            vec![(2.0, 1.0), (4.0, 1.0), (4.0, 2.0), (2.0, 2.0)],
        ),
        (
            &[(2, 1), (2, 2)],
            vec![(2.0, 1.0), (3.0, 1.0), (3.0, 3.0), (2.0, 3.0)],
        ),
        (
            &[(2, 1), (3, 2)],
            vec![
                (2.0, 1.0),
                (3.0, 1.0),
                (3.0, 2.0),
                (4.0, 2.0),
                (4.0, 3.0),
                (3.0, 3.0),
                (3.0, 2.0),
                (2.0, 2.0),
            ],
        ),
    ];
    for (pixels, want) in cases {
        let m = mask(6, 5, |x, y| pixels.contains(&(x, y)));
        let outputs = run("opencv.imgproc.find_contours", &[("mask", Value::Image(m))]).unwrap();
        let c = &items(&out(&outputs, "contours"))[0];
        assert_eq!(vertices(&field(c, "outline")), want, "{pixels:?}");
        assert_eq!(num(&field(c, "area")), 0.0);
    }
}

fn rotated(cx: f64, cy: f64, w: f64, h: f64, degrees: f64) -> Vec<(f64, f64)> {
    let (s, c) = degrees.to_radians().sin_cos();
    [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .iter()
        .map(|(u, v)| {
            let (x, y) = (u * w / 2.0, v * h / 2.0);
            (cx + x * c - y * s, cy + x * s + y * c)
        })
        .collect()
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

#[test]
fn rectangles_circles_and_ellipses_are_recovered() {
    for angle in [-60.0, -10.0, 0.0, 30.0, 89.0] {
        let p = polygon(&rotated(50.0, 40.0, 30.0, 12.0, angle), "part");
        let r = out(
            &run("opencv.imgproc.min_area_rectangle", &[("polygon", p)]).unwrap(),
            "rectangle",
        );
        assert!(close(num(&field(&r, "width")), 30.0, 1e-3), "{r:?}");
        assert!(close(num(&field(&r, "height")), 12.0, 1e-3));
        assert!(
            close(num(&field(&r, "angle")), angle, 1e-3),
            "{angle}: {r:?}"
        );
        let centre = field(&r, "center");
        assert!(close(num(&field(&centre, "x")), 50.0, 1e-3));
        assert_eq!(text(&field(&centre, "frame")), "part");
    }
    let square = polygon(&[(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)], "image");
    let c = out(
        &run(
            "opencv.imgproc.min_enclosing_circle",
            &[("polygon", square.clone())],
        )
        .unwrap(),
        "circle",
    );
    assert!(close(num(&field(&c, "radius")), 8f64.sqrt(), 1e-3));
    // An ellipse sampled at 36 points: axes 40 and 16, rotated 25°.
    let ellipse: Vec<(f64, f64)> = (0..36)
        .map(|i| {
            let t = f64::from(i) * std::f64::consts::TAU / 36.0;
            let (x, y) = (20.0 * t.cos(), 8.0 * t.sin());
            let (s, c) = 25f64.to_radians().sin_cos();
            (100.0 + x * c - y * s, 60.0 + x * s + y * c)
        })
        .collect();
    let e = out(
        &run(
            "opencv.imgproc.fit_ellipse",
            &[("polygon", polygon(&ellipse, "image"))],
        )
        .unwrap(),
        "ellipse",
    );
    assert!(close(num(&field(&e, "width")), 40.0, 0.01), "{e:?}");
    assert!(close(num(&field(&e, "height")), 16.0, 0.01));
    assert!(close(num(&field(&e, "angle")), 25.0, 0.01));
    let error = run("opencv.imgproc.fit_ellipse", &[("polygon", square)]).unwrap_err();
    assert_eq!(error.code.as_deref(), Some("too-few-points"));
}

#[test]
fn lines_are_fitted_with_a_canonical_direction_and_robustly() {
    let mut points: Vec<(f64, f64)> = (0..20)
        .map(|i| (f64::from(i), 2.0 * f64::from(i) + 1.0))
        .collect();
    points.reverse();
    let l = out(
        &run(
            "opencv.imgproc.fit_line",
            &[("polygon", polygon(&points, "image"))],
        )
        .unwrap(),
        "line",
    );
    let d = field(&l, "direction");
    let (dx, dy) = (num(&field(&d, "x")), num(&field(&d, "y")));
    assert!(dx > 0.0 && close(dy / dx, 2.0, 1e-4), "{dx} {dy}");
    let o = field(&l, "origin");
    assert!(close(
        num(&field(&o, "y")),
        2.0 * num(&field(&o, "x")) + 1.0,
        1e-3
    ));
    // One far outlier: Huber stays on the line, least squares does not.
    points.push((10.0, 100.0));
    let slope = |metric: &'static str| {
        let l = out(
            &run(
                "opencv.imgproc.fit_line",
                &[
                    ("polygon", polygon(&points, "image")),
                    ("metric", variant("opencv.line_fit_metric", metric)),
                ],
            )
            .unwrap(),
            "line",
        );
        let d = field(&l, "direction");
        num(&field(&d, "y")) / num(&field(&d, "x"))
    };
    assert!((slope("huber") - 2.0).abs() < (slope("l2") - 2.0).abs());
    assert!((slope("huber") - 2.0).abs() < 0.05);
}

#[test]
fn moments_areas_and_lengths_of_a_polygon() {
    let rect = polygon(
        &[(10.0, 20.0), (16.0, 20.0), (16.0, 24.0), (10.0, 24.0)],
        "image",
    );
    let outputs = run(
        "opencv.imgproc.contour_moments",
        &[("polygon", rect.clone())],
    )
    .unwrap();
    assert!(close(num(&out(&outputs, "area")), 24.0, 1e-3));
    let c = out(&outputs, "centroid");
    let c = c.as_optional().unwrap().value().unwrap().clone();
    assert!(close(num(&field(&c, "x")), 13.0, 1e-3) && close(num(&field(&c, "y")), 22.0, 1e-3));
    // μ20 = w³h/12, μ02 = wh³/12 for an axis-aligned rectangle.
    assert!(close(num(&out(&outputs, "mu20")), 72.0, 1e-2));
    assert!(close(num(&out(&outputs, "mu02")), 32.0, 1e-2));
    assert!(close(num(&out(&outputs, "mu11")), 0.0, 1e-2));
    assert_eq!(items(&out(&outputs, "hu")).len(), 7);
    let a = out(
        &run("opencv.imgproc.contour_area", &[("polygon", rect.clone())]).unwrap(),
        "area",
    );
    assert!(close(num(&a), 24.0, 1e-3));
    let l = out(
        &run("opencv.imgproc.arc_length", &[("polygon", rect.clone())]).unwrap(),
        "length",
    );
    assert!(close(num(&l), 20.0, 1e-3));
    let open = out(
        &run(
            "opencv.imgproc.arc_length",
            &[("polygon", rect), ("closed", Value::Bool(false))],
        )
        .unwrap(),
        "length",
    );
    assert!(close(num(&open), 16.0, 1e-3));
    // Degenerate polygons have no area and no length.
    let dot = polygon(&[(1.0, 1.0)], "image");
    assert_eq!(
        num(&out(
            &run("opencv.imgproc.contour_area", &[("polygon", dot.clone())]).unwrap(),
            "area"
        )),
        0.0
    );
    assert_eq!(
        num(&out(
            &run("opencv.imgproc.arc_length", &[("polygon", dot)]).unwrap(),
            "length"
        )),
        0.0
    );
}

#[test]
fn shapes_match_whatever_their_position_scale_and_rotation() {
    let l_shape = [
        (0.0, 0.0),
        (6.0, 0.0),
        (6.0, 2.0),
        (2.0, 2.0),
        (2.0, 8.0),
        (0.0, 8.0),
    ];
    let moved: Vec<(f64, f64)> = l_shape
        .iter()
        .map(|&(x, y)| {
            let (s, c) = 40f64.to_radians().sin_cos();
            (300.0 + 3.0 * (x * c - y * s), 200.0 + 3.0 * (x * s + y * c))
        })
        .collect();
    let distance = |b: &[(f64, f64)]| {
        num(&out(
            &run(
                "opencv.imgproc.match_shapes",
                &[
                    ("a", polygon(&l_shape, "image")),
                    ("b", polygon(b, "other")),
                ],
            )
            .unwrap(),
            "distance",
        ))
    };
    let same = distance(&moved);
    let other = distance(&rotated(0.0, 0.0, 10.0, 10.0, 0.0));
    assert!(same < 1e-3, "{same}");
    assert!(other > 100.0 * same.max(1e-6), "{other} vs {same}");
}

#[test]
fn points_are_tested_against_polygons_of_their_frame() {
    let square = polygon(
        &[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)],
        "part",
    );
    let test = |x: f64, y: f64, frame: &str| {
        run(
            "opencv.imgproc.point_in_polygon",
            &[("polygon", square.clone()), ("point", point(x, y, frame))],
        )
    };
    let inside = test(3.0, 5.0, "part").unwrap();
    assert_eq!(flag(&out(&inside, "inside")), true);
    assert!(close(num(&out(&inside, "distance")), 3.0, 1e-5));
    let outside = test(13.0, 5.0, "part").unwrap();
    assert_eq!(flag(&out(&outside, "inside")), false);
    assert!(close(num(&out(&outside, "distance")), -3.0, 1e-5));
    assert_eq!(
        flag(&out(&test(10.0, 5.0, "part").unwrap(), "inside")),
        true,
        "the edge is inside"
    );
    assert_eq!(
        test(3.0, 5.0, "image").unwrap_err().code.as_deref(),
        Some("frame-mismatch")
    );
}

#[test]
fn polygons_are_simplified_and_hulled() {
    let circle: Vec<(f64, f64)> = (0..400)
        .map(|i| {
            let t = f64::from(i) * std::f64::consts::TAU / 400.0;
            (50.0 + 30.0 * t.cos(), 50.0 + 30.0 * t.sin())
        })
        .collect();
    let simplified = |epsilon: f64| {
        vertices(&out(
            &run(
                "opencv.imgproc.approximate_polygon",
                &[
                    ("polygon", polygon(&circle, "image")),
                    ("epsilon", Value::Float(epsilon)),
                ],
            )
            .unwrap(),
            "polygon",
        ))
        .len()
    };
    let (fine, coarse) = (simplified(0.1), simplified(2.0));
    assert!(
        fine < 400 && coarse < fine && coarse >= 4,
        "{fine} {coarse}"
    );
    // A star's hull is its five tips.
    let star: Vec<(f64, f64)> = (0..10)
        .map(|i| {
            let t = f64::from(i) * std::f64::consts::PI / 5.0;
            let r = if i % 2 == 0 { 10.0 } else { 4.0 };
            (r * t.cos(), r * t.sin())
        })
        .collect();
    let hull = vertices(&out(
        &run(
            "opencv.imgproc.convex_hull",
            &[("polygon", polygon(&star, "image"))],
        )
        .unwrap(),
        "hull",
    ));
    assert_eq!(hull.len(), 5);
    let error = run(
        "opencv.imgproc.convex_hull",
        &[("polygon", polygon(&[], "image"))],
    )
    .unwrap_err();
    assert_eq!(error.code.as_deref(), Some("too-few-points"));
    let mixed = Value::structure(
        TypeId::from_static("std.polygon"),
        vec![(
            FieldId::from_static("vertices"),
            Value::list(
                TypeId::from_static("std.point2d").into(),
                vec![
                    point(0.0, 0.0, "a"),
                    point(1.0, 0.0, "b"),
                    point(0.0, 1.0, "a"),
                ],
            )
            .unwrap(),
        )],
    );
    let error = run("opencv.imgproc.convex_hull", &[("polygon", mixed)]).unwrap_err();
    assert_eq!(error.code.as_deref(), Some("frame-mismatch"));
}
