//! Spatial correctness of preprocessing and postprocessing (ADR 0050).
//!
//! A bright rectangle is drawn at known coordinates in a non-square source
//! image; the image is preprocessed in several ways; the rectangle is found
//! again in the preprocessed pixels by thresholding (no spatial metadata
//! used), and mapped back with `ai.boxes.to_frame`. The result must land on
//! the drawn rectangle: numerically right but spatially wrong is caught.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::Path;

use ov_core::{
    CancellationToken, ExecContext, FieldId, HostData, Image, NodeTypeId, PixelFormat, PortId,
    Registry, Tensor, TypeId, Value,
};

fn registry() -> Registry {
    let mut r = Registry::with_core().unwrap();
    r.load(&ov_std::StdExtension).unwrap();
    r.load(&ov_ai::AiExtension).unwrap();
    r
}

fn run(
    r: &Registry,
    id: &str,
    inputs: &[(&str, Value)],
) -> Result<BTreeMap<String, Value>, ov_core::NodeError> {
    let registered = r.node(&NodeTypeId::new(id).unwrap()).unwrap();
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
                r.value_from_literal(default, &input.ty).unwrap(),
            ));
        }
    }
    let mut out = Vec::new();
    let cancel = CancellationToken::new();
    let backends = r.inference_backends();
    let mut ctx = ExecContext::new(&values, &mut out, &cancel, Path::new("."))
        .with_inference_backends(&backends);
    registered.factory.create().unwrap().execute(&mut ctx)?;
    Ok(out.into_iter().map(|(p, v)| (p.to_string(), v)).collect())
}

fn image(v: &Value) -> Image {
    match v {
        Value::Image(i) => i.clone(),
        other => panic!("{other:?}"),
    }
}

/// A `w × h` gray8 image, 20 everywhere except 230 inside `[x0, x1) × [y0, y1)`.
fn source(w: u32, h: u32, rect: (u32, u32, u32, u32)) -> Image {
    let (x0, y0, x1, y1) = rect;
    let data = (0..h)
        .flat_map(|y| {
            (0..w).map(move |x| {
                if x >= x0 && x < x1 && y >= y0 && y < y1 {
                    230
                } else {
                    20
                }
            })
        })
        .collect();
    Image::from_vec(w, h, PixelFormat::Gray8, data).unwrap()
}

/// The bounding box `[x0, y0, x1, y1)` of pixels brighter than 125 (the
/// stand-in for a detector: it reads pixels only).
fn find(img: &Image) -> [f64; 4] {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for y in 0..img.height() {
        for x in 0..img.width() {
            if img.row(y as usize)[x as usize] > 125 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    assert!(x1 > x0, "the rectangle was not found");
    [f64::from(x0), f64::from(y0), f64::from(x1), f64::from(y1)]
}

fn boxes(b: &[[f64; 4]]) -> Value {
    Value::Tensor(
        Tensor::from_host(
            &[b.len(), 4],
            HostData::from(b.iter().flatten().copied().collect::<Vec<_>>()),
        )
        .unwrap(),
    )
}

fn xy(p: &Value) -> (f64, f64) {
    let s = p.as_struct().unwrap();
    let f = |n: &str| match s.field(n).unwrap() {
        Value::Float(v) => *v,
        other => panic!("{other:?}"),
    };
    (f("x"), f("y"))
}

fn items(v: &Value) -> Vec<Value> {
    match v {
        Value::List(l) => l.items().to_vec(),
        other => panic!("{other:?}"),
    }
}

/// Maps the box found in `pre` back and checks it against `truth`
/// (left, top, right, bottom in the source frame) within `tolerance`.
fn back(r: &Registry, pre: &Image, truth: [f64; 4], tolerance: f64, corners: bool) {
    let found = find(pre);
    let out = run(
        r,
        "ai.boxes.to_frame",
        &[
            ("boxes", boxes(&[found])),
            ("reference", Value::Image(pre.clone())),
        ],
    )
    .unwrap();
    let (cx, cy) = xy(&items(&out["centers"])[0]);
    let (tx, ty) = ((truth[0] + truth[2]) / 2.0, (truth[1] + truth[3]) / 2.0);
    assert!(
        (cx - tx).abs() <= tolerance && (cy - ty).abs() <= tolerance,
        "centre ({cx}, {cy}) vs ({tx}, {ty})"
    );
    if corners {
        let polygon = &items(&out["polygons"])[0];
        let vertices = items(polygon.as_struct().unwrap().field("vertices").unwrap());
        let (lx, ty0) = xy(&vertices[0]);
        let (rx, by) = xy(&vertices[2]);
        for (got, want) in [
            (lx, truth[0]),
            (ty0, truth[1]),
            (rx, truth[2]),
            (by, truth[3]),
        ] {
            assert!(
                (got - want).abs() <= tolerance,
                "corner {got} vs {want} (found {found:?})"
            );
        }
    }
}

const TRUTH: [f64; 4] = [200.0, 150.0, 300.0, 210.0];

fn original() -> Image {
    source(640, 480, (200, 150, 300, 210))
}

fn int(v: i64) -> Value {
    Value::Int(v)
}

#[test]
fn letterbox_with_asymmetric_padding_maps_back() {
    let r = registry();
    // 640 × 480 into 300 × 300: scale 0.46875, content 300 × 225, padding
    // 37 at the top and 38 at the bottom (the odd pixel goes down).
    let out = run(
        &r,
        "std.image.letterbox",
        &[
            ("image", Value::Image(original())),
            ("width", int(300)),
            ("height", int(300)),
            ("fill", Value::Float(114.0)),
        ],
    )
    .unwrap();
    let pre = image(&out["image"]);
    assert_eq!((pre.width(), pre.height()), (300, 300));
    assert!(matches!(out["top"], Value::Int(37)));
    assert!(matches!(out["left"], Value::Int(0)));
    assert_eq!(pre.row(0)[0], 114, "padding is the fill value");
    assert_eq!(pre.row(299)[0], 114);
    assert_eq!(pre.row(37)[0], 20, "content starts at row 37");
    // Pixel (0, 37) of the letterbox is the source's (0, 0); (150, 37 + 112.5)
    // is the source centre (320, 240).
    assert_eq!(pre.spatial().pixel_to_frame(0.0, 37.0), (0.0, 0.0));
    let (x, y) = pre.spatial().pixel_to_frame(150.0, 149.5);
    assert!(
        (x - 320.0).abs() < 1e-9 && (y - 240.0).abs() < 1e-9,
        "({x}, {y})"
    );
    assert_eq!(pre.source(), original().source(), "same acquisition");
    // One letterbox pixel is 2.13 source pixels; bilinear edges add one.
    back(&r, &pre, TRUTH, 2.0 / 0.46875, true);
}

#[test]
fn odd_sizes_and_a_centre_crop_then_letterbox_map_back() {
    let r = registry();
    let odd = source(641, 479, (200, 150, 300, 210));
    let crop = image(
        &run(
            &r,
            "std.image.center_crop",
            &[
                ("image", Value::Image(odd.clone())),
                ("width", int(401)),
                ("height", int(301)),
            ],
        )
        .unwrap()["image"],
    );
    // (641 − 401) / 2 = 120 cut on the left, (479 − 301) / 2 = 89 at the top.
    assert_eq!(crop.spatial().pixel_to_frame(0.0, 0.0), (120.0, 89.0));
    back(&r, &crop, TRUTH, 0.0, true);
    let boxed = image(
        &run(
            &r,
            "std.image.letterbox",
            &[
                ("image", Value::Image(crop)),
                ("width", int(257)),
                ("height", int(255)),
            ],
        )
        .unwrap()["image"],
    );
    back(&r, &boxed, TRUTH, 2.0 * 401.0 / 257.0, true);
    let err = run(
        &r,
        "std.image.center_crop",
        &[
            ("image", Value::Image(odd)),
            ("width", int(700)),
            ("height", int(10)),
        ],
    )
    .unwrap_err();
    assert_eq!(err.code.as_deref(), Some("invalid-size"));
}

#[test]
fn a_region_of_interest_and_a_non_uniform_resize_map_back() {
    let r = registry();
    let rect = Value::structure(
        TypeId::from_static("std.rectangle"),
        vec![
            (
                FieldId::from_static("center"),
                Value::structure(
                    TypeId::from_static("std.point2d"),
                    vec![
                        (FieldId::from_static("x"), Value::Float(260.0)),
                        (FieldId::from_static("y"), Value::Float(190.0)),
                        (FieldId::from_static("frame"), Value::from("image")),
                    ],
                ),
            ),
            (FieldId::from_static("width"), Value::Float(200.0)),
            (FieldId::from_static("height"), Value::Float(120.0)),
        ],
    );
    let roi = image(
        &run(
            &r,
            "std.image.crop",
            &[("image", Value::Image(original())), ("rectangle", rect)],
        )
        .unwrap()["image"],
    );
    assert_eq!(roi.spatial().pixel_to_frame(0.0, 0.0), (160.0, 130.0));
    // 200 × 120 → 160 × 90: x scaled by 0.8, y by 0.75.
    let small = image(
        &run(
            &r,
            "std.image.resize",
            &[
                ("image", Value::Image(roi)),
                ("width", int(160)),
                ("height", int(90)),
                (
                    "interpolation",
                    Value::enumeration(
                        TypeId::from_static("std.image.interpolation"),
                        ov_core::VariantId::from_static("nearest"),
                    ),
                ),
            ],
        )
        .unwrap()["image"],
    );
    back(&r, &small, TRUTH, 1.0 / 0.75, true);
}

#[test]
fn a_rotated_image_maps_its_box_centre_back() {
    let r = registry();
    let literal = ov_core::Literal::Map(BTreeMap::from([
        ("value".to_owned(), ov_core::Literal::Float(30.0)),
        ("unit".to_owned(), ov_core::Literal::String("deg".into())),
    ]));
    let angle = r
        .value_from_literal(&literal, &TypeId::from_static("std.angle").into())
        .unwrap();
    let turned = image(
        &run(
            &r,
            "std.image.rotate",
            &[("image", Value::Image(original())), ("angle", angle)],
        )
        .unwrap()["image"],
    );
    // The found box is the turned rectangle's bounding box: its corners do
    // not land on the rectangle's, its centre does.
    back(&r, &turned, TRUTH, 1.5, false);
}

#[test]
fn an_output_grid_is_placed_over_the_image_the_model_saw() {
    let r = registry();
    let pre = image(
        &run(
            &r,
            "std.image.letterbox",
            &[
                ("image", Value::Image(original())),
                ("width", int(320)),
                ("height", int(320)),
            ],
        )
        .unwrap()["image"],
    );
    // A stride-8 output map: 40 × 40 cells, one hot cell where the
    // rectangle's centre is in the letterbox: (250 · 0.5, 180 · 0.5 + 40) =
    // (125, 130) → cell (15, 16).
    let mut grid = vec![0f32; 1600];
    grid[16 * 40 + 15] = 1.0;
    let t = Value::Tensor(Tensor::from_host(&[1, 1, 40, 40], HostData::from(grid)).unwrap());
    let placed = image(
        &run(
            &r,
            "ai.grid.to_image",
            &[("grid", t), ("reference", Value::Image(pre.clone()))],
        )
        .unwrap()["image"],
    );
    assert_eq!(placed.format(), PixelFormat::Gray32F);
    assert_eq!(
        placed.spatial().pixel_to_frame(15.0, 16.0),
        pre.spatial().pixel_to_frame(120.0, 128.0)
    );
    // The hot cell's centre lands on the rectangle in the source frame.
    let (x, y) = placed.spatial().pixel_to_frame(15.5, 16.5);
    assert!(
        (TRUTH[0]..=TRUTH[2]).contains(&x) && (TRUTH[1]..=TRUTH[3]).contains(&y),
        "({x}, {y})"
    );
    assert_eq!(placed.source(), original().source());
    let err = run(
        &r,
        "ai.grid.to_image",
        &[
            (
                "grid",
                Value::Tensor(
                    Tensor::from_host(&[2, 2, 2], HostData::from(vec![0f32; 8])).unwrap(),
                ),
            ),
            ("reference", Value::Image(pre)),
        ],
    )
    .unwrap_err();
    assert_eq!(err.code.as_deref(), Some("invalid-shape"));
}

#[test]
fn padding_keeps_the_original_pixels_in_place() {
    let r = registry();
    let small = source(3, 2, (0, 0, 1, 1));
    let padded = image(
        &run(
            &r,
            "std.image.pad",
            &[
                ("image", Value::Image(small)),
                ("left", int(2)),
                ("top", int(1)),
                ("fill", Value::Float(7.0)),
            ],
        )
        .unwrap()["image"],
    );
    assert_eq!((padded.width(), padded.height()), (5, 3));
    assert_eq!(padded.row(0), [7, 7, 7, 7, 7]);
    assert_eq!(padded.row(1), [7, 7, 230, 20, 20]);
    assert_eq!(padded.spatial().pixel_to_frame(2.0, 1.0), (0.0, 0.0));
}

#[test]
fn boxes_are_converted_and_suppressed_as_computed_by_hand() {
    let r = registry();
    let fmt = |f: &'static str| {
        Value::enumeration(
            TypeId::from_static("ai.box_format"),
            ov_core::VariantId::from_static(f),
        )
    };
    let t = |v: Value| match v {
        Value::Tensor(t) => t
            .head(usize::MAX)
            .unwrap()
            .into_iter()
            .map(|e| e.as_f64())
            .collect::<Vec<_>>(),
        o => panic!("{o:?}"),
    };
    // Centre (5, 5), 10 × 10 → (0, 0, 10, 10); normalised (0.5, 0.25, 0.2,
    // 0.1) on a 200 × 100 input → (80, 20, 120, 30).
    let out = run(
        &r,
        "ai.boxes.convert",
        &[
            ("boxes", boxes(&[[5.0, 5.0, 10.0, 10.0]])),
            ("format", fmt("cxcywh")),
        ],
    )
    .unwrap();
    assert_eq!(t(out["boxes"].clone()), [0.0, 0.0, 10.0, 10.0]);
    let out = run(
        &r,
        "ai.boxes.convert",
        &[
            ("boxes", boxes(&[[0.5, 0.25, 0.2, 0.1]])),
            ("format", fmt("cxcywh")),
            ("scale_x", Value::Float(200.0)),
            ("scale_y", Value::Float(100.0)),
        ],
    )
    .unwrap();
    let b = t(out["boxes"].clone());
    for (got, want) in b.iter().zip([80.0, 20.0, 120.0, 30.0]) {
        assert!((got - want).abs() < 1e-4, "{b:?}");
    }
    // A = (0, 0, 10, 10), B = (1, 1, 11, 11): IoU = 81 / 119 = 0.6807;
    // C = (20, 20, 30, 30) overlaps nothing.
    assert!(
        (ov_ai::post::iou(&[0.0, 0.0, 10.0, 10.0], &[1.0, 1.0, 11.0, 11.0]) - 81.0 / 119.0).abs()
            < 1e-12
    );
    let abc = boxes(&[
        [0.0, 0.0, 10.0, 10.0],
        [1.0, 1.0, 11.0, 11.0],
        [20.0, 20.0, 30.0, 30.0],
    ]);
    let scores =
        |s: Vec<f32>| Value::Tensor(Tensor::from_host(&[s.len()], HostData::from(s)).unwrap());
    let kept = |extra: &[(&str, Value)]| {
        let mut inputs = vec![
            ("boxes", abc.clone()),
            ("scores", scores(vec![0.9, 0.8, 0.7])),
        ];
        inputs.extend_from_slice(extra);
        t(run(&r, "ai.nms", &inputs).unwrap()["indices"].clone())
    };
    assert_eq!(kept(&[("iou_threshold", Value::Float(0.5))]), [0.0, 2.0]);
    assert_eq!(
        kept(&[("iou_threshold", Value::Float(0.7))]),
        [0.0, 1.0, 2.0]
    );
    let classes = Value::some(Value::Tensor(
        Tensor::from_host(&[3], HostData::from(vec![0i64, 1, 0])).unwrap(),
    ));
    assert_eq!(
        kept(&[("classes", classes)]),
        [0.0, 1.0, 2.0],
        "class-aware"
    );
    assert_eq!(kept(&[("score_threshold", Value::Float(0.75))]), [0.0]);
    assert_eq!(kept(&[("max_count", int(1))]), [0.0]);
    // Equal scores keep the lower index; NaN is never kept.
    let out = run(
        &r,
        "ai.nms",
        &[
            ("boxes", abc.clone()),
            ("scores", scores(vec![0.5, 0.5, f32::NAN])),
        ],
    )
    .unwrap();
    assert_eq!(t(out["indices"].clone()), [0.0]);
    let err = run(
        &r,
        "ai.nms",
        &[("boxes", abc), ("scores", scores(vec![0.5]))],
    )
    .unwrap_err();
    assert_eq!(err.code.as_deref(), Some("shape-mismatch"));
}

/// Points and a box given on a 100 × 50 image reach the model in the pixels
/// of its 200 × 200 letterbox: twice as large, 50 rows down, and half a
/// pixel less, as whole numbers are the centres of pixels there.
#[test]
fn prompts_reach_the_model_where_they_were_given() {
    let r = registry();
    let source = Value::Image(Image::from_vec(100, 50, PixelFormat::Gray8, vec![9; 5000]).unwrap());
    let seen = run(
        &r,
        "std.image.letterbox",
        &[
            ("image", source),
            ("width", Value::Int(200)),
            ("height", Value::Int(200)),
        ],
    )
    .unwrap()["image"]
        .clone();
    let point = |x: f64, y: f64, frame: &str| {
        run(
            &r,
            "std.point2d.make",
            &[
                ("x", Value::Float(x)),
                ("y", Value::Float(y)),
                ("frame", Value::from(frame)),
            ],
        )
        .unwrap()["value"]
            .clone()
    };
    let points =
        |p: Vec<Value>| Value::list(TypeId::new("std.point2d").unwrap().into(), p).unwrap();
    let encode = |inputs: &[(&str, Value)]| {
        let mut all = vec![("reference", seen.clone())];
        all.extend(inputs.iter().cloned());
        run(&r, "ai.prompts.to_tensors", &all)
    };
    let numbers = |v: &Value| match v {
        Value::Tensor(t) => (
            t.shape().to_vec(),
            t.head(t.len())
                .unwrap()
                .iter()
                .map(|e| e.as_f64())
                .collect::<Vec<_>>(),
        ),
        other => panic!("{other:?}"),
    };
    let none = points(vec![]);
    let one = points(vec![point(10.0, 20.0, "image")]);
    let out = encode(&[
        ("positive", one.clone()),
        ("negative", points(vec![point(0.25, 0.0, "image")])),
    ])
    .unwrap();
    assert_eq!(
        numbers(&out["points"]),
        (vec![1, 2, 2], vec![19.5, 89.5, 0.0, 49.5])
    );
    assert_eq!(numbers(&out["labels"]), (vec![1, 2], vec![1.0, 0.0]));

    // With padding, and counted from the corner.
    let padded = Value::some(Value::Int(-1));
    let out = encode(&[
        ("positive", one.clone()),
        ("padding", padded.clone()),
        ("offset", Value::Float(0.0)),
    ])
    .unwrap();
    assert_eq!(numbers(&out["points"]).1, [20.0, 90.0, 0.0, 0.0]);
    assert_eq!(numbers(&out["labels"]).1, [1.0, -1.0]);

    let rectangle = run(
        &r,
        "std.rectangle.make",
        &[
            ("center", point(50.0, 25.0, "image")),
            ("width", Value::Float(20.0)),
            ("height", Value::Float(10.0)),
        ],
    )
    .unwrap()["value"]
        .clone();
    // A box takes the place of the padding.
    let out = encode(&[
        ("positive", none.clone()),
        ("box", Value::some(rectangle)),
        ("padding", padded),
    ])
    .unwrap();
    assert_eq!(numbers(&out["points"]).1, [79.5, 89.5, 119.5, 109.5]);
    assert_eq!(numbers(&out["labels"]).1, [2.0, 3.0]);

    let code = |e: ov_core::NodeError| e.code.unwrap().to_string();
    assert_eq!(
        code(encode(&[("positive", none)]).unwrap_err()),
        "no-prompt"
    );
    let elsewhere = points(vec![point(1.0, 1.0, "table")]);
    assert_eq!(
        code(encode(&[("positive", elsewhere)]).unwrap_err()),
        "frame-mismatch"
    );
}
