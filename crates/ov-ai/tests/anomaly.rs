//! Anomaly results (ADR 0053) against values worked out by hand.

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
fn f(v: &Value) -> f64 {
    match v {
        Value::Float(x) => *x,
        Value::Int(i) => *i as f64,
        o => panic!("{o:?}"),
    }
}
fn bytes(v: &Value) -> Vec<u8> {
    let Value::Image(i) = v else { panic!() };
    (0..i.height() as usize)
        .flat_map(|y| i.row(y)[..i.width() as usize].to_vec())
        .collect()
}
fn xy(v: &Value) -> (f64, f64) {
    let s = v.as_struct().unwrap();
    (f(s.field("x").unwrap()), f(s.field("y").unwrap()))
}
/// (peak, mean, cells, pixels, bounds centre, width, height) of each region.
#[allow(clippy::type_complexity)]
fn region_list(v: &Value) -> Vec<(f64, f64, f64, f64, (f64, f64), f64, f64)> {
    let Value::List(l) = v else { panic!("{v:?}") };
    l.items()
        .iter()
        .map(|r| {
            let s = r.as_struct().unwrap();
            let g = |n: &str| f(s.field(n).unwrap());
            let b = s.field("bounds").unwrap().as_struct().unwrap();
            let round = |x: f64| (x * 1e9).round() / 1e9;
            (
                round(g("score")),
                round(g("mean_score")),
                g("cells"),
                g("pixels"),
                xy(b.field("center").unwrap()),
                f(b.field("width").unwrap()),
                f(b.field("height").unwrap()),
            )
        })
        .collect()
}
fn en(ty: &'static str, v: &'static str) -> Value {
    Value::enumeration(TypeId::from_static(ty), VariantId::from_static(v))
}
/// 6 × 4, pixel (x, y) at (x + 10, y + 20) in `part`.
fn reference() -> Value {
    Value::Image(
        Image::from_vec(6, 4, PixelFormat::Gray8, vec![0; 24])
            .unwrap()
            .with_spatial(ImageSpatial::at("part", 10.0, 20.0)),
    )
}

#[test]
fn the_standard_score_counts_reference_deviations() {
    let r = registry();
    // |[1, 4, 7] − [1, 2, 3]| / [0.5, 1, 2] = [0, 2, 2].
    let out = run(
        &r,
        "ai.anomaly.standard_score",
        &[
            ("features", t(&[3], vec![1.0, 4.0, 7.0])),
            ("mean", t(&[3], vec![1.0, 2.0, 3.0])),
            ("std", t(&[3], vec![0.5, 1.0, 2.0])),
            ("epsilon", Value::Float(0.0)),
        ],
    )
    .unwrap();
    let Value::Tensor(s) = &out["scores"] else {
        panic!()
    };
    let v: Vec<f64> = s.head(3).unwrap().into_iter().map(|e| e.as_f64()).collect();
    assert_eq!(v, [0.0, 2.0, 2.0]);
    // A scalar mean and deviation broadcast.
    let out = run(
        &r,
        "ai.anomaly.standard_score",
        &[
            ("features", t(&[2, 2], vec![1.0, 2.0, 3.0, 4.0])),
            ("mean", t(&[], vec![2.0])),
            ("std", t(&[], vec![1.0])),
            ("epsilon", Value::Float(0.0)),
        ],
    )
    .unwrap();
    let Value::Tensor(s) = &out["scores"] else {
        panic!()
    };
    assert_eq!(
        s.head(4)
            .unwrap()
            .into_iter()
            .map(|e| e.as_f64())
            .collect::<Vec<_>>(),
        [1.0, 0.0, 1.0, 2.0]
    );
    let err = run(
        &r,
        "ai.anomaly.standard_score",
        &[
            ("features", t(&[1], vec![1.0])),
            (
                "mean",
                Value::Tensor(Tensor::from_host(&[1], HostData::from(vec![1i32])).unwrap()),
            ),
            ("std", t(&[1], vec![1.0])),
        ],
    )
    .unwrap_err();
    assert_eq!(err.code.as_deref(), Some("unsupported-element-type"));
}

/// The map [[0, 1, 5], [2, 0, 3]] over the 6 × 4 reference (cells 2 × 2).
fn map() -> Value {
    t(&[1, 2, 3], vec![0.0, 1.0, 5.0, 2.0, 0.0, 3.0])
}

#[test]
fn a_map_is_decoded_into_mask_scores_decision_and_peak() {
    let r = registry();
    let out = run(
        &r,
        "ai.anomaly.decode",
        &[
            ("map", map()),
            ("reference", reference()),
            ("pixel_threshold", Value::Float(2.5)),
            ("image_threshold", Value::Float(4.0)),
        ],
    )
    .unwrap();
    assert_eq!(bytes(&out["mask"]), [0, 0, 255, 0, 0, 255]);
    assert_eq!(f(&out["cells"]), 2.0);
    assert_eq!((f(&out["raw_score"]), f(&out["score"])), (5.0, 5.0));
    assert!(matches!(out["anomalous"], Value::Bool(true)));
    // Cell (2, 0) covers reference pixels 4–6 × 0–2: centre (5, 1) → (15, 21).
    assert_eq!(xy(&out["peak"]), (15.0, 21.0));
    // One region: cells (2, 0) and (2, 1), values 5 and 3; reference pixels
    // 4–6 × 0–4, so (14, 20)–(16, 24) in the frame, 8 pixels.
    let regions = region_list(&out["regions"]);
    assert_eq!(regions, [(5.0, 4.0, 2.0, 8.0, (15.0, 22.0), 2.0, 4.0)]);
    // min_max with low 0 and high 10: score 0.5; cells from 0.15 are those
    // ≥ 1.5 raw (2, 5, 3).
    let out = run(
        &r,
        "ai.anomaly.decode",
        &[
            ("map", map()),
            ("reference", reference()),
            ("normalization", en("ai.anomaly_normalization", "min_max")),
            ("high", Value::Float(10.0)),
            ("pixel_threshold", Value::Float(0.15)),
            ("image_threshold", Value::Float(0.6)),
        ],
    )
    .unwrap();
    assert_eq!(f(&out["score"]), 0.5);
    assert!(
        matches!(out["anomalous"], Value::Bool(false)),
        "a decision on the normalised score"
    );
    assert_eq!(bytes(&out["mask"]), [0, 0, 255, 255, 0, 255]);
    // Cell (0, 1) touches neither of the others (8-connectivity): two
    // regions, the higher peak first (normalised 0.5 and 0.3, then 0.2).
    let regions = region_list(&out["regions"]);
    assert_eq!(regions.len(), 2);
    assert_eq!((regions[0].0, regions[0].2), (0.5, 2.0));
    assert_eq!(
        (regions[1].0, regions[1].2, regions[1].4),
        (0.2, 1.0, (11.0, 23.0))
    );
    // The image score as the mean: (0 + 1 + 5 + 2 + 0 + 3) / 6.
    let out = run(
        &r,
        "ai.anomaly.decode",
        &[
            ("map", map()),
            ("reference", reference()),
            ("image_score", en("ai.anomaly_image_score", "mean")),
        ],
    )
    .unwrap();
    assert!((f(&out["raw_score"]) - 11.0 / 6.0).abs() < 1e-12);
}

#[test]
fn a_score_the_model_gives_itself_decides_instead_of_the_map() {
    let r = registry();
    let decode = |score: Value| {
        run(
            &r,
            "ai.anomaly.decode",
            &[
                ("map", map()),
                ("reference", reference()),
                ("image_threshold", Value::Float(4.0)),
                ("model_score", Value::some(score)),
            ],
        )
    };
    // The map's highest value is 5, the model's own score 3.5.
    let out = decode(t(&[1], vec![3.5])).unwrap();
    assert_eq!((f(&out["raw_score"]), f(&out["score"])), (3.5, 3.5));
    assert!(matches!(out["anomalous"], Value::Bool(false)));
    assert_eq!(xy(&out["peak"]), (15.0, 21.0), "the peak stays the map's");
    for wrong in [t(&[2], vec![1.0, 2.0]), t(&[1], vec![f32::NAN])] {
        assert_eq!(
            decode(wrong).unwrap_err().code.as_deref(),
            Some("invalid-shape")
        );
    }
}

#[test]
fn only_inspected_cells_count() {
    let r = registry();
    // A map-sized mask that excludes cell (2, 0): the peak moves to (2, 1),
    // value 3, centre (5, 3) → (15, 23).
    let mask = Image::from_vec(3, 2, PixelFormat::Gray8, vec![255, 255, 0, 255, 255, 255]).unwrap();
    let out = run(
        &r,
        "ai.anomaly.decode",
        &[
            ("map", map()),
            ("reference", reference()),
            ("inspection", Value::some(Value::Image(mask))),
            ("pixel_threshold", Value::Float(2.5)),
        ],
    )
    .unwrap();
    assert_eq!(f(&out["raw_score"]), 3.0);
    assert_eq!(xy(&out["peak"]), (15.0, 23.0));
    assert_eq!(bytes(&out["mask"]), [0, 0, 0, 0, 0, 255]);
    // A reference-sized mask is sampled at cell centres: only the left column.
    let mut big = vec![0u8; 24];
    for y in 0..4 {
        big[y * 6] = 255;
        big[y * 6 + 1] = 255;
    }
    let mask = Image::from_vec(6, 4, PixelFormat::Gray8, big).unwrap();
    let out = run(
        &r,
        "ai.anomaly.decode",
        &[
            ("map", map()),
            ("reference", reference()),
            ("inspection", Value::some(Value::Image(mask))),
        ],
    )
    .unwrap();
    assert_eq!(f(&out["raw_score"]), 2.0);
    let none = Image::from_vec(3, 2, PixelFormat::Gray8, vec![0; 6]).unwrap();
    let err = run(
        &r,
        "ai.anomaly.decode",
        &[
            ("map", map()),
            ("reference", reference()),
            ("inspection", Value::some(Value::Image(none))),
        ],
    )
    .unwrap_err();
    assert_eq!(err.code.as_deref(), Some("empty-inspection"));
}
