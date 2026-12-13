//! Segmentation decoders (ADR 0052) against masks worked out by hand, and
//! their results consumed by the classical blob tools unchanged.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::Path;

use ov_core::{
    CancellationToken, ExecContext, HostData, Image, ImageSpatial, NodeTypeId, PixelFormat, PortId,
    Registry, Tensor, TypeId, Value, VariantId,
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
    let mut ctx = ExecContext::new(&values, &mut out, &cancel, Path::new("."));
    registered.factory.create().unwrap().execute(&mut ctx)?;
    Ok(out.into_iter().map(|(p, v)| (p.to_string(), v)).collect())
}

fn t(shape: &[usize], v: Vec<f32>) -> Value {
    Value::Tensor(Tensor::from_host(shape, HostData::from(v)).unwrap())
}
fn img(v: &Value) -> Image {
    match v {
        Value::Image(i) => i.clone(),
        o => panic!("{o:?}"),
    }
}
fn labels_of(i: &Image) -> Vec<i32> {
    (0..i.height() as usize)
        .flat_map(|y| {
            i.row(y)[..i.width() as usize * 4]
                .chunks(4)
                .map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                .collect::<Vec<_>>()
        })
        .collect()
}
fn bytes(i: &Image) -> Vec<u8> {
    (0..i.height() as usize)
        .flat_map(|y| i.row(y)[..i.width() as usize].to_vec())
        .collect()
}
fn ints(v: &Value) -> Vec<i64> {
    match v {
        Value::List(l) => l
            .items()
            .iter()
            .map(|x| if let Value::Int(i) = x { *i } else { panic!() })
            .collect(),
        o => panic!("{o:?}"),
    }
}
/// A 6 × 4 reference image whose pixel (x, y) is (x + 10, y + 20) in `part`.
fn reference() -> Value {
    Value::Image(
        Image::from_vec(6, 4, PixelFormat::Gray8, vec![0; 24])
            .unwrap()
            .with_spatial(ImageSpatial::at("part", 10.0, 20.0)),
    )
}

/// Three classes over a 3 × 2 grid. Per cell (x, y) the scores are:
/// (0,0) [5, 1, 0] → 0; (1,0) [0, 4, 1] → 1; (2,0) [0, 1, 6] → 2;
/// (0,1) [1, 1, 0] → 0 (tie, lower index); (1,1) [0, 0, 2] → 2;
/// (2,1) [0.2, 0.3, 0.1] → 1, below a minimum score of 0.5 → unassigned.
/// (class, cells, pixels, mean score rounded to 1e-6: the scores are f32) of a `classes` list.
fn class_areas(v: &Value) -> Vec<(i64, i64, f64, f64)> {
    let Value::List(l) = v else { panic!("{v:?}") };
    let num = |c: &Value, n: &str| match c.as_struct().unwrap().field(n).unwrap() {
        Value::Float(x) => *x,
        Value::Int(i) => *i as f64,
        o => panic!("{o:?}"),
    };
    l.items()
        .iter()
        .map(|c| {
            (
                num(c, "class_id") as i64,
                num(c, "cells") as i64,
                num(c, "pixels"),
                (num(c, "mean_score") * 1e6).round() / 1e6,
            )
        })
        .collect()
}

fn three_classes() -> Value {
    let c0 = [5.0, 0.0, 0.0, 1.0, 0.0, 0.2];
    let c1 = [1.0, 4.0, 1.0, 1.0, 0.0, 0.3];
    let c2 = [0.0, 1.0, 6.0, 0.0, 2.0, 0.1];
    t(
        &[1, 3, 2, 3],
        c0.iter().chain(&c1).chain(&c2).map(|&v| v as f32).collect(),
    )
}

#[test]
fn class_scores_become_a_label_image_a_mask_and_counts() {
    let r = registry();
    let out = run(
        &r,
        "ai.segment.semantic",
        &[("scores", three_classes()), ("reference", reference())],
    )
    .unwrap();
    let labels = img(&out["labels"]);
    assert_eq!(labels.format(), PixelFormat::Gray32S);
    assert_eq!(labels_of(&labels), [0, 1, 2, 0, 2, 1]);
    assert_eq!(ints(&out["cells"]), [2, 2, 2]);
    // The classes present with area and mean winning score: class 0 won
    // with 5 and 1, class 1 with 4 and 0.3, class 2 with 6 and 2; a cell
    // is 2 × 2 reference pixels.
    let areas = class_areas(&out["classes"]);
    assert_eq!(
        areas,
        [(0, 2, 8.0, 3.0), (1, 2, 8.0, 2.15), (2, 2, 8.0, 4.0)]
    );
    // Mask of everything but the background (class 0).
    assert_eq!(bytes(&img(&out["mask"])), [0, 255, 255, 0, 255, 255]);
    // The 3 × 2 grid is placed over the 6 × 4 reference: cell (1, 1) starts
    // at reference pixel (2, 2), which is (12, 22) in `part`.
    assert_eq!(labels.frame(), "part");
    assert_eq!(labels.spatial().pixel_to_frame(1.0, 1.0), (12.0, 22.0));
    // A minimum score leaves the weak cell unassigned (−1) and out of the mask.
    let out = run(
        &r,
        "ai.segment.semantic",
        &[
            ("scores", three_classes()),
            ("reference", reference()),
            ("min_score", Value::some(Value::Float(0.5))),
            ("class", Value::Int(2)),
        ],
    )
    .unwrap();
    assert_eq!(labels_of(&img(&out["labels"])), [0, 1, 2, 0, 2, -1]);
    assert_eq!(bytes(&img(&out["mask"])), [0, 0, 255, 0, 255, 0]);
    assert_eq!(ints(&out["cells"]), [2, 1, 2]);
    // Largest first, ties by index; the unassigned cell is in no class.
    let order: Vec<i64> = class_areas(&out["classes"]).iter().map(|a| a.0).collect();
    assert_eq!(order, [0, 2, 1]);
    // Names from the labels.
    let out = run(
        &r,
        "ai.segment.semantic",
        &[
            ("scores", three_classes()),
            ("reference", reference()),
            (
                "labels",
                Value::list(
                    ov_core::core_types::STRING.into(),
                    vec![
                        Value::from("ground"),
                        Value::from("part"),
                        Value::from("hole"),
                    ],
                )
                .unwrap(),
            ),
        ],
    )
    .unwrap();
    let Value::List(l) = &out["classes"] else {
        panic!()
    };
    let names: Vec<String> = l
        .items()
        .iter()
        .map(|c| match c.as_struct().unwrap().field("label").unwrap() {
            Value::String(s) => s.to_string(),
            o => panic!("{o:?}"),
        })
        .collect();
    assert_eq!(names, ["ground", "part", "hole"]);
    let err = run(
        &r,
        "ai.segment.semantic",
        &[
            ("scores", t(&[2, 2, 2, 2], vec![0.0; 16])),
            ("reference", reference()),
        ],
    )
    .unwrap_err();
    assert_eq!(err.code.as_deref(), Some("invalid-shape"));
}

#[test]
fn a_single_channel_with_sigmoid_is_a_binary_mask() {
    let r = registry();
    // sigmoid(2, −2, 0, 1) = 0.881, 0.119, 0.5, 0.731: foreground from 0.5.
    let out = run(
        &r,
        "ai.segment.semantic",
        &[
            ("scores", t(&[1, 1, 2, 2], vec![2.0, -2.0, 0.0, 1.0])),
            (
                "activation",
                Value::enumeration(
                    TypeId::from_static("ai.activation"),
                    VariantId::from_static("sigmoid"),
                ),
            ),
            ("reference", reference()),
        ],
    )
    .unwrap();
    assert_eq!(bytes(&img(&out["mask"])), [255, 0, 255, 255]);
    assert_eq!(ints(&out["cells"]), [1, 3]);
}

#[test]
fn prototype_masks_and_overlapping_instances() {
    let r = registry();
    // Prototypes p0 = [1, 0], p1 = [0, 1]; coefficients (2, −1) and (0, 3)
    // give masks (2, −1) and (0, 3).
    let out = run(
        &r,
        "ai.segment.prototypes",
        &[
            ("prototypes", t(&[2, 1, 2], vec![1.0, 0.0, 0.0, 1.0])),
            ("coefficients", t(&[2, 2], vec![2.0, -1.0, 0.0, 3.0])),
            ("sigmoid", Value::Bool(false)),
        ],
    )
    .unwrap();
    let Value::Tensor(m) = &out["masks"] else {
        panic!()
    };
    assert_eq!(m.shape(), &[2, 1, 2]);
    let v: Vec<f64> = m.head(4).unwrap().into_iter().map(|e| e.as_f64()).collect();
    assert_eq!(v, [2.0, -1.0, 0.0, 3.0]);
    // Two 3 × 2 instance masks overlapping in the middle column: A covers
    // columns 0–1 (score 0.6), B columns 1–2 (score 0.9).
    let a = [1.0, 1.0, 0.0, 1.0, 1.0, 0.0];
    let b = [0.0, 1.0, 1.0, 0.0, 1.0, 1.0];
    let masks = t(&[2, 2, 3], a.iter().chain(&b).map(|&v| v as f32).collect());
    let out = run(
        &r,
        "ai.segment.instances",
        &[
            ("masks", masks),
            ("scores", t(&[2], vec![0.6, 0.9])),
            ("reference", reference()),
        ],
    )
    .unwrap();
    let Value::List(list) = &out["instances"] else {
        panic!()
    };
    let items = list.items().to_vec();
    let field = |v: &Value, f: &str| v.as_struct().unwrap().field(f).unwrap().clone();
    assert!(
        matches!(field(&items[0], "score"), Value::Float(s) if (s - 0.9).abs() < 1e-6),
        "best first"
    );
    assert!(matches!(field(&items[0], "cells"), Value::Int(4)));
    assert_eq!(
        bytes(&img(&field(&items[0], "mask"))),
        [0, 255, 255, 0, 255, 255]
    );
    assert_eq!(
        bytes(&img(&field(&items[1], "mask"))),
        [255, 255, 0, 255, 255, 0],
        "each keeps its mask"
    );
    assert!(matches!(out["empty"], Value::Int(0)));
    // A mask without a cell is nowhere: left out when asked to, and counted
    // either way.
    let blank = t(
        &[2, 2, 3],
        a.iter().map(|&v| v as f32).chain([0.2; 6]).collect(),
    );
    for (drop, count) in [(false, 2), (true, 1)] {
        let inputs = [
            ("masks", blank.clone()),
            ("scores", t(&[2], vec![0.6, 0.9])),
            ("drop_empty", Value::Bool(drop)),
            ("reference", reference()),
        ];
        let out = run(&r, "ai.segment.instances", &inputs).unwrap();
        assert!(matches!(out["count"], Value::Int(n) if n == count));
        assert!(matches!(out["empty"], Value::Int(1)));
        let Value::List(left) = &out["instances"] else {
            panic!()
        };
        let first = field(&left.items()[0], "cells");
        assert!(matches!(first, Value::Int(n) if n == if drop { 4 } else { 0 }));
        assert!(matches!(field(&left.items()[0], "index"), Value::Int(0)));
    }
    // B's cells are columns 1–2 of the grid: reference pixels 2–6, frame 12–16.
    let bounds = field(&items[0], "bounds");
    assert!(matches!(field(&bounds, "width"), Value::Float(w) if w == 4.0));
    // Each instance draws its own mask as a raster below its box (ADR 0056).
    let overlays = r.overlays_of(&out["instances"]).unwrap();
    assert_eq!(overlays.len(), 2);
    assert_eq!(overlays[0].rasters.len(), 1);
    assert_eq!(
        overlays[0].rasters[0].kind,
        ov_core::raster::RasterKind::Mask
    );
    let o = ov_core::serde_json::to_value(&overlays[0]).unwrap();
    assert_eq!(o["shapes"][1]["text"], "class 0 0.90");
    let flatten = |list: Vec<Value>, policy: &'static str| {
        let instances = Value::list(TypeId::from_static("ai.instance").into(), list).unwrap();
        run(
            &r,
            "ai.instances.flatten",
            &[
                ("instances", instances),
                (
                    "policy",
                    Value::enumeration(
                        TypeId::from_static("ai.overlap_policy"),
                        VariantId::from_static(policy),
                    ),
                ),
            ],
        )
    };
    let err = flatten(items.clone(), "reject").unwrap_err();
    assert_eq!(err.code.as_deref(), Some("overlapping-instances"));
    // Listed A, B: "order" gives the middle column to A (label 1), "score"
    // to B (label 2).
    let reversed = vec![items[1].clone(), items[0].clone()];
    assert_eq!(
        labels_of(&img(&flatten(reversed.clone(), "order").unwrap()["labels"])),
        [1, 1, 2, 1, 1, 2]
    );
    assert_eq!(
        labels_of(&img(&flatten(reversed, "score").unwrap()["labels"])),
        [1, 2, 2, 1, 2, 2]
    );
}

#[test]
fn the_classical_blob_tools_measure_an_ai_mask_in_the_frame() {
    let r = registry();
    let out = run(
        &r,
        "ai.segment.semantic",
        &[
            ("scores", three_classes()),
            ("reference", reference()),
            ("class", Value::Int(2)),
        ],
    )
    .unwrap();
    // Class 2 cells (2, 0) and (1, 1) touch diagonally: one region with
    // eight-connectivity, two cells of 2 × 2 reference pixels each.
    let labelled = run(&r, "std.segment.label", &[("mask", out["mask"].clone())]).unwrap();
    assert!(matches!(labelled["count"], Value::Int(1)));
    let blobs = run(
        &r,
        "std.segment.blobs",
        &[("labels", labelled["labels"].clone())],
    )
    .unwrap();
    let Value::List(list) = &blobs["blobs"] else {
        panic!()
    };
    let blob = list.items()[0].as_struct().unwrap();
    assert!(
        matches!(blob.field("pixel_count"), Some(Value::Int(2))),
        "cells"
    );
    let area = blob.field("area").unwrap().to_string();
    assert!(area.starts_with("8 "), "2 cells of 4 frame px²: {area}");
}

/// Mask R-CNN-style box masks, pasted as its model card does with OpenCV.
#[test]
fn box_masks_are_resized_into_their_boxes_and_pasted() {
    let r = registry();
    let floats = |v: &Value| -> Vec<f64> {
        let Value::Tensor(t) = v else { panic!("{v:?}") };
        t.head(t.len())
            .unwrap()
            .into_iter()
            .map(|e| e.as_f64())
            .collect()
    };
    // A 2 × 2 mask [[0, 1], [0, 1]] resized to 4 × 1 with INTER_LINEAR is
    // [0, 0.25, 0.75, 1] (cv2.resize, worked out by hand).
    assert_eq!(
        ov_ai::segment::resize_box_mask(&[0.0, 1.0, 0.0, 1.0], 2, 4, 1),
        [0.0, 0.25, 0.75, 1.0]
    );
    // On the 6 × 4 reference: detection 0 (score 0.9) box (1.7, 0.2, 3.9,
    // 1.0) → whole pixels (1, 0)–(3, 1), a 3 × 2 box of an all-ones mask;
    // detection 1 (0.3) is below the threshold; detection 2 (0.8) box
    // (4, 2, 7, 5) is clipped at the image's edge.
    let out = run(
        &r,
        "ai.segment.box_masks",
        &[
            (
                "boxes",
                t(
                    &[3, 4],
                    vec![1.7, 0.2, 3.9, 1.0, 0.0, 0.0, 2.0, 2.0, 4.0, 2.0, 7.0, 5.0],
                ),
            ),
            ("masks", t(&[3, 1, 2, 2], vec![1.0; 12])),
            ("scores", t(&[3], vec![0.9, 0.3, 0.8])),
            ("classes", Value::some(t(&[3], vec![17.0, 1.0, 3.0]))),
            ("reference", reference()),
        ],
    )
    .unwrap();
    let masks = floats(&out["masks"]);
    let Value::Tensor(m) = &out["masks"] else {
        panic!()
    };
    assert_eq!(m.shape(), &[2, 4, 6]);
    let first: Vec<u8> = masks[..24].iter().map(|&v| v as u8).collect();
    #[rustfmt::skip]
    assert_eq!(first, [
        0, 1, 1, 1, 0, 0,
        0, 1, 1, 1, 0, 0,
        0, 0, 0, 0, 0, 0,
        0, 0, 0, 0, 0, 0,
    ]);
    let second: Vec<u8> = masks[24..].iter().map(|&v| v as u8).collect();
    #[rustfmt::skip]
    assert_eq!(second, [
        0, 0, 0, 0, 0, 0,
        0, 0, 0, 0, 0, 0,
        0, 0, 0, 0, 1, 1,
        0, 0, 0, 0, 1, 1,
    ]);
    assert_eq!(floats(&out["classes"]), [17.0, 3.0]);
    assert_eq!(floats(&out["scores"])[0] as f32, 0.9);
    // The pasted masks feed the instance decoder like any others.
    let instances = run(
        &r,
        "ai.segment.instances",
        &[
            ("masks", out["masks"].clone()),
            ("scores", out["scores"].clone()),
            ("reference", reference()),
        ],
    )
    .unwrap();
    assert!(matches!(instances["count"], Value::Int(2)));
    // Mismatched inputs are refused with a code.
    let wrong = run(
        &r,
        "ai.segment.box_masks",
        &[
            ("boxes", t(&[1, 4], vec![0.0, 0.0, 1.0, 1.0])),
            ("masks", t(&[2, 1, 2, 2], vec![1.0; 8])),
            ("scores", t(&[1], vec![0.9])),
            ("reference", reference()),
        ],
    )
    .unwrap_err();
    assert_eq!(wrong.code.as_deref(), Some("shape-mismatch"));
}
