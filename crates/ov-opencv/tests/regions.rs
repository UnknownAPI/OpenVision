//! Watershed, flood fill, GrabCut and convexity defects (`src/regions.rs`)
//! on synthetic images whose answer is known by construction.

#![cfg(feature = "native")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use ov_core::{
    CancellationToken, ExecContext, FieldId, Image, ImageSpatial, NodeError, NodeTypeId,
    PixelFormat, PortId, Registry, Type, TypeId, Value, VariantId,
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

fn img(outputs: &[(PortId, Value)], port: &str) -> Image {
    match out(outputs, port) {
        Value::Image(i) => i,
        other => panic!("{port} is not an image: {other:?}"),
    }
}

fn int(value: &Value) -> i64 {
    match value {
        Value::Int(v) => *v,
        other => panic!("not an int: {other:?}"),
    }
}

fn num(value: &Value) -> f64 {
    match value {
        Value::Float(v) => *v,
        Value::Int(v) => *v as f64,
        Value::Quantity(q) => q.magnitude(),
        other => panic!("not a number: {other:?}"),
    }
}

fn at(image: &Image, x: u32, y: u32) -> f64 {
    image.scalar_at(x, y).unwrap()
}

fn gray8(width: u32, height: u32, f: impl Fn(u32, u32) -> u8) -> Image {
    let data = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .map(|(x, y)| f(x, y))
        .collect();
    Image::from_vec(width, height, PixelFormat::Gray8, data).unwrap()
}

fn gray32s(width: u32, height: u32, f: impl Fn(u32, u32) -> i32) -> Image {
    let data = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .flat_map(|(x, y)| f(x, y).to_le_bytes())
        .collect();
    Image::from_vec(width, height, PixelFormat::Gray32S, data).unwrap()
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

fn variant(ty: &'static str, v: &'static str) -> Value {
    Value::enumeration(TypeId::from_static(ty), VariantId::from_static(v))
}

/// A small deterministic noise in −k..=k.
fn noise(x: u32, y: u32, k: i32) -> i32 {
    ((x * 73 + y * 151 + x * y * 7) % (2 * k as u32 + 1)) as i32 - k
}

#[test]
fn watershed_splits_touching_discs_between_their_seeds() {
    let (w, h) = (60u32, 50u32);
    let disc = |x: u32, y: u32, cx: f64, r: f64| {
        (f64::from(x) + 0.5 - cx).hypot(f64::from(y) + 0.5 - 25.0) <= r
    };
    let image = gray8(w, h, |x, y| {
        if disc(x, y, 20.0, 12.0) || disc(x, y, 38.0, 12.0) {
            200
        } else {
            30
        }
    })
    .with_spatial(ImageSpatial::at("camera", 100.0, 50.0));
    // Seeds: a small disc in each, labels 1 and 2; background: far from both.
    let seeds = gray32s(w, h, |x, y| {
        if disc(x, y, 20.0, 3.0) {
            1
        } else if disc(x, y, 38.0, 3.0) {
            2
        } else {
            0
        }
    })
    .with_spatial(image.spatial().clone());
    let background = gray8(w, h, |x, y| {
        if !disc(x, y, 20.0, 16.0) && !disc(x, y, 38.0, 16.0) {
            255
        } else {
            0
        }
    })
    .with_spatial(image.spatial().clone());
    let o = run(
        "std.segment.markers",
        &[
            ("seeds", Value::Image(seeds.clone())),
            ("background", Value::some(Value::Image(background.clone()))),
        ],
    )
    .unwrap();
    assert_eq!(int(&out(&o, "background_label")), 3);
    assert_eq!(int(&out(&o, "count")), 2);
    let markers = img(&o, "markers");
    let o = run(
        "opencv.imgproc.watershed",
        &[
            ("image", Value::Image(image.clone())),
            ("markers", Value::Image(markers.clone())),
        ],
    )
    .unwrap();
    let labels = img(&o, "labels");
    assert_eq!(labels.format(), PixelFormat::Gray32S);
    assert_eq!(labels.frame(), "camera");
    assert_eq!(labels.spatial().origin(), (100.0, 50.0));
    assert_eq!(int(&out(&o, "count")), 3);
    // Each disc keeps the label of its seed; the background its own.
    assert_eq!(at(&labels, 12, 25), 1.0);
    assert_eq!(at(&labels, 46, 25), 2.0);
    assert_eq!(at(&labels, 2, 2), 3.0);
    assert_eq!(
        at(&labels, 0, 0),
        3.0,
        "the outer border is relabelled from inside"
    );
    // Lines separate the regions: at each disc's outer edge (x = 8 and 49,
    // against the background) and once through the neck between them.
    let boundary: Vec<u32> = (0..w).filter(|&x| at(&labels, x, 25) < 0.0).collect();
    let neck: Vec<u32> = boundary
        .iter()
        .copied()
        .filter(|x| (12..46).contains(x))
        .collect();
    assert!(
        neck.len() == 1 && (26..=32).contains(&neck[0]),
        "{boundary:?}"
    );
    assert!(
        boundary
            .iter()
            .all(|x| (6..=10).contains(x) || (47..=51).contains(x) || *x == neck[0]),
        "{boundary:?}"
    );
    let lines = img(&o, "boundaries");
    assert_eq!(at(&lines, boundary[0], 25), 255.0);
    // Markers must not be negative and must contain a seed.
    let error = run(
        "opencv.imgproc.watershed",
        &[
            ("image", Value::Image(image.clone())),
            (
                "markers",
                Value::Image(gray32s(w, h, |_, _| 0).with_spatial(image.spatial().clone())),
            ),
        ],
    )
    .unwrap_err();
    assert_eq!(error.code.as_deref(), Some("invalid-markers"));
    let error = run(
        "std.segment.markers",
        &[
            ("seeds", Value::Image(seeds)),
            (
                "background",
                Value::some(Value::Image(
                    gray8(w, h, |_, _| 255).with_spatial(image.spatial().clone()),
                )),
            ),
        ],
    )
    .unwrap_err();
    assert_eq!(error.code.as_deref(), Some("invalid-markers"));
}

#[test]
fn flood_fill_takes_the_region_within_range_and_never_writes_the_image() {
    let image = gray8(40, 20, |x, y| {
        if x < 20 {
            (50 + noise(x, y, 3)) as u8
        } else {
            120
        }
    })
    .with_spatial(ImageSpatial::at("camera", 10.0, 0.0));
    let before = image.data().to_vec();
    let o = run(
        "opencv.imgproc.flood_fill",
        &[
            ("image", Value::Image(image.clone())),
            ("seed", point(15.5, 10.5, "camera")),
        ],
    )
    .unwrap();
    let mask = img(&o, "mask");
    assert_eq!(image.data(), &before[..], "the input is unchanged");
    assert_eq!(int(&out(&o, "area")), 20 * 20, "the left half");
    assert_eq!(at(&mask, 0, 0), 255.0);
    assert_eq!(at(&mask, 19, 19), 255.0);
    assert_eq!(at(&mask, 20, 0), 0.0);
    assert_eq!(mask.frame(), "camera");
    // Fixed against floating on a ramp of slope 1.
    let ramp = gray8(100, 3, |x, _| x as u8);
    let fill = |range: &'static str, diff: f64| {
        let o = run(
            "opencv.imgproc.flood_fill",
            &[
                ("image", Value::Image(ramp.clone())),
                ("seed", point(50.5, 1.5, "image")),
                ("lower", Value::Float(diff)),
                ("upper", Value::Float(diff)),
                ("range", variant("opencv.flood_fill_range", range)),
            ],
        )
        .unwrap();
        int(&out(&o, "area"))
    };
    assert_eq!(fill("fixed", 10.0), 21 * 3, "values 40 to 60");
    assert_eq!(
        fill("floating", 1.0),
        100 * 3,
        "each step is within 1 of the last"
    );
    let error = run(
        "opencv.imgproc.flood_fill",
        &[
            ("image", Value::Image(ramp.clone())),
            ("seed", point(150.0, 1.0, "image")),
        ],
    )
    .unwrap_err();
    assert_eq!(error.code.as_deref(), Some("seed-outside-image"));
    let error = run(
        "opencv.imgproc.flood_fill",
        &[
            ("image", Value::Image(ramp)),
            ("seed", point(5.0, 1.0, "part")),
        ],
    )
    .unwrap_err();
    assert_eq!(error.code.as_deref(), Some("frame-mismatch"));
}

fn scene() -> (Image, impl Fn(u32, u32) -> bool) {
    let (w, h) = (80u32, 60u32);
    let inside = |x: u32, y: u32| (25..55).contains(&x) && (20..40).contains(&y);
    let mut data = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let n = noise(x, y, 12);
            let px = if inside(x, y) {
                [(200 + n) as u8, (40 + n) as u8, (40 - n / 2) as u8]
            } else {
                [(40 + n) as u8, (70 - n / 2) as u8, (180 + n) as u8]
            };
            data.extend_from_slice(&px);
        }
    }
    (
        Image::from_vec(w, h, PixelFormat::Rgb8, data).unwrap(),
        inside,
    )
}

fn rectangle(cx: f64, cy: f64, w: f64, h: f64, frame: &str) -> Value {
    Value::structure(
        TypeId::from_static("std.rectangle"),
        vec![
            f("center", point(cx, cy, frame)),
            f("width", Value::Float(w)),
            f("height", Value::Float(h)),
        ],
    )
}

#[test]
fn grab_cut_separates_an_object_from_a_rectangle_deterministically() {
    let (image, inside) = scene();
    let cut = |extra: &[(&str, Value)]| {
        let mut inputs = vec![("image", Value::Image(image.clone()))];
        inputs.extend(extra.iter().cloned());
        run("opencv.imgproc.grab_cut", &inputs)
    };
    let rect = (
        "rectangle",
        Value::some(rectangle(40.0, 30.0, 44.0, 34.0, "image")),
    );
    let o = cut(std::slice::from_ref(&rect)).unwrap();
    let mask = img(&o, "mask");
    let total = image.pixel_count();
    let correct = (0..image.height())
        .flat_map(|y| (0..image.width()).map(move |x| (x, y)))
        .filter(|&(x, y)| (at(&mask, x, y) == 255.0) == inside(x, y))
        .count();
    assert!(
        correct * 100 >= total * 98,
        "{correct} of {total} pixels right"
    );
    assert_eq!(mask.source(), image.source());
    // The same inputs give the same mask.
    let again = cut(std::slice::from_ref(&rect)).unwrap();
    assert_eq!(img(&again, "mask").data(), mask.data());
    // The trimap it returns uses the documented values.
    let trimap = img(&o, "trimap");
    assert!(trimap.data().iter().all(|v| [0, 64, 192, 255].contains(v)));
    // Refusals.
    let error = cut(&[]).unwrap_err();
    assert_eq!(error.code.as_deref(), Some("invalid-initialization"));
    let bad = gray8(80, 60, |_, _| 100);
    let error = cut(&[("trimap", Value::some(Value::Image(bad)))]).unwrap_err();
    assert_eq!(error.code.as_deref(), Some("invalid-markers"));
    let error = cut(&[rect, ("max_pixels", Value::Int(100))]).unwrap_err();
    assert_eq!(error.code.as_deref(), Some("image-too-large"));
}

fn polygon(points: &[(f64, f64)], frame: &str) -> Value {
    let vertices = points.iter().map(|&(x, y)| point(x, y, frame)).collect();
    Value::structure(
        TypeId::from_static("std.polygon"),
        vec![f(
            "vertices",
            Value::list(TypeId::from_static("std.point2d").into(), vertices).unwrap(),
        )],
    )
}

#[test]
fn convexity_defects_find_the_notch_and_its_depth() {
    // A square with a V notch from the top edge down to (5, 5).
    let notched = [
        (0.0, 0.0),
        (10.0, 0.0),
        (10.0, 10.0),
        (6.0, 10.0),
        (5.0, 5.0),
        (4.0, 10.0),
        (0.0, 10.0),
    ];
    let o = run(
        "opencv.imgproc.convexity_defects",
        &[("polygon", polygon(&notched, "part"))],
    )
    .unwrap();
    assert_eq!(int(&out(&o, "count")), 1);
    let defects = out(&o, "defects");
    let d = &defects.as_list().unwrap().items()[0];
    let get = |n: &str| d.as_struct().unwrap().field(n).unwrap().clone();
    assert!((num(&get("depth")) - 5.0).abs() < 1e-9);
    assert_eq!(int(&get("deepest_index")), 4);
    assert_eq!((int(&get("start_index")), int(&get("end_index"))), (2, 6));
    let deepest = get("deepest");
    let x = num(deepest.as_struct().unwrap().field("x").unwrap());
    assert_eq!(x, 5.0);
    // Shallower than the minimum: left out. A convex polygon has none.
    let o = run(
        "opencv.imgproc.convexity_defects",
        &[
            ("polygon", polygon(&notched, "part")),
            ("min_depth", Value::Float(6.0)),
        ],
    )
    .unwrap();
    assert_eq!(int(&out(&o, "count")), 0);
    let square = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
    let o = run(
        "opencv.imgproc.convexity_defects",
        &[("polygon", polygon(&square, "part"))],
    )
    .unwrap();
    assert_eq!(int(&out(&o, "count")), 0);
}

#[test]
fn segmentation_results_draw_in_place_with_the_shared_overlays() {
    use ov_core::{ColorMap, RasterKind, RasterOverlay, Shape};
    // A crop placed at (200, 120) in the camera frame: the label image of a
    // watershed keeps that placement, so its raster overlay lands where the
    // crop was taken from.
    let (w, h) = (30u32, 20u32);
    let placed = ImageSpatial::at("camera", 200.0, 120.0);
    let image = gray8(w, h, |x, _| if x < 15 { 40 } else { 200 }).with_spatial(placed.clone());
    let markers = gray32s(w, h, |x, y| match (x, y) {
        (2, 10) => 1,
        (27, 10) => 2,
        _ => 0,
    })
    .with_spatial(placed.clone());
    let o = run(
        "opencv.imgproc.watershed",
        &[
            ("image", Value::Image(image)),
            ("markers", Value::Image(markers)),
        ],
    )
    .unwrap();
    let labels = img(&o, "labels");
    assert_eq!(labels.spatial(), &placed);
    let mut raster = RasterOverlay::new(labels.clone(), RasterKind::Labels, ColorMap::Labels);
    raster.opacity = 1.0;
    assert_eq!(raster.problem(), None);
    let colours = raster.colorize().unwrap();
    let alpha = |x: u32, y: u32| colours.data()[((y * w + x) * 4 + 3) as usize];
    let line = (0..w)
        .find(|&x| at(&labels, x, 10) < 0.0)
        .expect("a watershed line");
    assert_eq!(
        alpha(line, 10),
        0,
        "watershed lines are ignored, so transparent"
    );
    assert_ne!(alpha(2, 10), 0);
    // A convexity defect draws as the hull edge, the depth and the point.
    let notched = [
        (0.0, 0.0),
        (10.0, 0.0),
        (10.0, 10.0),
        (6.0, 10.0),
        (5.0, 5.0),
        (4.0, 10.0),
        (0.0, 10.0),
    ];
    let o = run(
        "opencv.imgproc.convexity_defects",
        &[("polygon", polygon(&notched, "camera"))],
    )
    .unwrap();
    let defect = out(&o, "defects").as_list().unwrap().items()[0].clone();
    let overlays = registry().overlays_of(&defect).unwrap();
    assert_eq!(overlays.len(), 1);
    assert_eq!(overlays[0].frame, "camera");
    assert!(
        overlays[0]
            .shapes
            .iter()
            .any(|s| matches!(s, Shape::Point { x, y } if *x == 5.0 && *y == 5.0))
    );
}
