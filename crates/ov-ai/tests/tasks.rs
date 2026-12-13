//! Classification and detection decoders (ADR 0051) against values worked
//! out by hand.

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
fn e(ty: &'static str, v: &'static str) -> Value {
    Value::enumeration(TypeId::from_static(ty), VariantId::from_static(v))
}
fn texts(v: &[&str]) -> Value {
    Value::list(
        ov_core::core_types::STRING.into(),
        v.iter().map(|s| Value::from(*s)).collect(),
    )
    .unwrap()
}
fn floats(v: &[f64]) -> Value {
    Value::list(
        ov_core::core_types::FLOAT.into(),
        v.iter().map(|f| Value::Float(*f)).collect(),
    )
    .unwrap()
}
fn items(v: &Value) -> Vec<Value> {
    match v {
        Value::List(l) => l.items().to_vec(),
        o => panic!("{o:?}"),
    }
}
fn field<'a>(v: &'a Value, f: &str) -> &'a Value {
    v.as_struct().unwrap().field(f).unwrap()
}
fn f(v: &Value) -> f64 {
    match v {
        Value::Float(x) => *x,
        Value::Int(i) => *i as f64,
        o => panic!("{o:?}"),
    }
}
fn s(v: &Value) -> String {
    v.to_string().trim_matches('"').to_string()
}
fn b(v: &Value) -> bool {
    matches!(v, Value::Bool(true))
}

#[test]
fn a_multiclass_decision_is_accepted_or_unknown() {
    let r = registry();
    // softmax([2, 1, 0.1]) = e^k / (e² + e + e^0.1) = 0.659001, 0.242433, 0.098566.
    let base = |threshold: f64| {
        run(
            &r,
            "ai.classify",
            &[
                ("scores", t(&[1, 3], vec![2.0, 1.0, 0.1])),
                ("labels", texts(&["ok", "scratch", "dent"])),
                ("activation", e("ai.activation", "softmax")),
                ("threshold", Value::Float(threshold)),
            ],
        )
        .unwrap()
    };
    let out = base(0.5);
    let classes = items(&out["classes"]);
    for (c, want) in classes
        .iter()
        .zip([0.659_001_138, 0.242_432_95, 0.098_565_91])
    {
        assert!(
            (f(field(c, "score")) - want).abs() < 1e-6,
            "{}",
            f(field(c, "score"))
        );
    }
    assert_eq!(s(&out["label"]), "ok");
    assert_eq!(f(&out["class_id"]), 0.0);
    assert!(!b(&out["unknown"]));
    assert_eq!(s(&out["score_kind"]), "softmax");
    assert!(b(field(&classes[0], "accepted")) && !b(field(&classes[1], "accepted")));
    // The best class below the threshold: unknown, a valid answer.
    let out = base(0.7);
    assert!(b(&out["unknown"]));
    assert_eq!(
        (f(&out["class_id"]), s(&out["label"])),
        (-1.0, String::new())
    );
    assert!((f(&out["score"]) - 0.659_001_138).abs() < 1e-6);
    // Without an activation the raw scores keep their declared kind.
    let raw = run(
        &r,
        "ai.classify",
        &[
            ("scores", t(&[3], vec![2.0, 1.0, 0.1])),
            ("score_kind", e("ai.score_kind", "logit")),
            ("top_k", Value::Int(2)),
        ],
    )
    .unwrap();
    assert_eq!(s(&raw["score_kind"]), "logit");
    assert_eq!(items(&raw["classes"]).len(), 2);
    // Ties keep the lower index first.
    let tie = run(&r, "ai.classify", &[("scores", t(&[2], vec![0.5, 0.5]))]).unwrap();
    assert_eq!(f(&tie["class_id"]), 0.0);
    let err = run(
        &r,
        "ai.classify",
        &[
            ("scores", t(&[3], vec![1.0; 3])),
            ("labels", texts(&["a", "b"])),
        ],
    )
    .unwrap_err();
    assert_eq!(err.code.as_deref(), Some("label-mismatch"));
}

#[test]
fn multilabel_accepts_every_class_over_its_threshold() {
    let r = registry();
    // sigmoid([2, −1, 0.5]) = 0.880797, 0.268941, 0.622459.
    let run_with = |thresholds: &[f64]| {
        run(
            &r,
            "ai.classify",
            &[
                ("scores", t(&[3], vec![2.0, -1.0, 0.5])),
                ("activation", e("ai.activation", "sigmoid")),
                ("mode", e("ai.classification_mode", "multilabel")),
                ("threshold", Value::Float(0.5)),
                ("thresholds", floats(thresholds)),
            ],
        )
        .unwrap()
    };
    let out = run_with(&[]);
    let accepted: Vec<f64> = items(&out["classes"])
        .iter()
        .filter(|c| b(field(c, "accepted")))
        .map(|c| f(field(c, "class_id")))
        .collect();
    assert_eq!(accepted, [0.0, 2.0]);
    // Per class: 0.9 rejects class 0, 0.1 accepts class 1.
    let out = run_with(&[0.9, 0.1, 0.5]);
    let accepted: Vec<f64> = items(&out["classes"])
        .iter()
        .filter(|c| b(field(c, "accepted")))
        .map(|c| f(field(c, "class_id")))
        .collect();
    assert_eq!(accepted, [2.0, 1.0], "listed best first");
    assert_eq!(f(&out["class_id"]), 2.0, "the best accepted class");
}

#[test]
fn detections_are_filtered_suppressed_and_placed_in_the_frame() {
    let r = registry();
    // The model saw a 64 × 64 image whose pixel (x, y) is (x + 100, y + 50)
    // in frame `part`.
    let reference = Image::from_vec(64, 64, PixelFormat::Gray8, vec![0; 64 * 64])
        .unwrap()
        .with_spatial(ImageSpatial::at("part", 100.0, 50.0));
    // Centre-size boxes: A (20, 20, 10, 10), B (21, 21, 10, 10) overlapping A
    // (IoU 81/119), C (50, 10, 8, 4).
    let boxes = t(
        &[3, 4],
        vec![
            20.0, 20.0, 10.0, 10.0, 21.0, 21.0, 10.0, 10.0, 50.0, 10.0, 8.0, 4.0,
        ],
    );
    // Class logits [N, 2]; softmax per row: A (0.9526 class 0), B (0.8808
    // class 1), C (0.5 class 0, a tie keeps class 0).
    let scores = t(&[3, 2], vec![3.0, 0.0, 0.0, 2.0, 1.0, 1.0]);
    let detect = |extra: &[(&str, Value)]| {
        let mut inputs = vec![
            ("boxes", boxes.clone()),
            ("format", e("ai.box_format", "cxcywh")),
            ("scores", scores.clone()),
            ("activation", e("ai.activation", "softmax")),
            ("labels", texts(&["part", "defect"])),
            ("reference", Value::Image(reference.clone())),
        ];
        inputs.extend_from_slice(extra);
        run(&r, "ai.detect", &inputs).unwrap()
    };
    let out = detect(&[]);
    let d = items(&out["detections"]);
    assert_eq!(
        f(&out["count"]),
        3.0,
        "A and B are of different classes: both kept"
    );
    assert_eq!(s(field(&d[0], "label")), "part");
    assert!((f(field(&d[0], "score")) - 0.952_574_127).abs() < 1e-6);
    assert_eq!(s(field(&d[1], "label")), "defect");
    assert_eq!(f(field(&d[0], "index")), 0.0);
    // A's centre (20, 20) is (120, 70) in `part`; its bounds 10 × 10.
    let c = field(&d[0], "center");
    assert_eq!(
        (f(field(c, "x")), f(field(c, "y")), s(field(c, "frame"))),
        (120.0, 70.0, "part".into())
    );
    let bounds = field(&d[0], "bounds");
    assert_eq!(
        (f(field(bounds, "width")), f(field(bounds, "height"))),
        (10.0, 10.0)
    );
    let first = &items(field(field(&d[0], "polygon"), "vertices"))[0];
    assert_eq!((f(field(first, "x")), f(field(first, "y"))), (115.0, 65.0));
    // Drawn through the overlay contract: the closed box in `part` and
    // its caption at the top-left corner (ADR 0056).
    let overlays = r.overlays_of(&out["detections"]).unwrap();
    assert_eq!(overlays.len(), 3);
    let o = ov_core::serde_json::to_value(&overlays[0]).unwrap();
    assert_eq!(o["frame"], "part");
    assert_eq!(o["shapes"][0]["kind"], "polyline");
    assert_eq!(o["shapes"][0]["closed"], true);
    assert_eq!(
        o["shapes"][0]["points"][0],
        ov_core::serde_json::json!([115.0, 65.0])
    );
    assert_eq!(o["shapes"][1]["text"], "part 0.95");
    // Across classes B is suppressed by A.
    let out = detect(&[("class_aware", Value::Bool(false))]);
    assert_eq!(f(&out["count"]), 2.0);
    // A threshold of 0.6 drops C (0.5); class 1 only keeps B.
    assert_eq!(
        f(&detect(&[("score_threshold", Value::Float(0.6))])["count"]),
        2.0
    );
    let ints = Value::list(ov_core::core_types::INT.into(), vec![Value::Int(1)]).unwrap();
    let only = detect(&[("keep_classes", ints)]);
    assert_eq!(f(&only["count"]), 1.0);
    assert_eq!(s(field(&items(&only["detections"])[0], "label")), "defect");
    assert_eq!(f(&detect(&[("max_count", Value::Int(1))])["count"]), 1.0);
    // Nothing above the threshold: an empty list, a valid answer.
    let none = detect(&[("score_threshold", Value::Float(0.99))]);
    assert_eq!(f(&none["count"]), 0.0);
    assert!(items(&none["detections"]).is_empty());
    // One score per box with classes.
    let classes = Value::some(t(&[3], vec![0.0, 0.0, 1.0]));
    let out = run(
        &r,
        "ai.detect",
        &[
            ("boxes", boxes.clone()),
            ("format", e("ai.box_format", "cxcywh")),
            ("scores", t(&[3], vec![0.9, 0.8, 0.7])),
            ("classes", classes),
            ("reference", Value::Image(reference.clone())),
        ],
    )
    .unwrap();
    assert_eq!(f(&out["count"]), 2.0, "B suppressed within class 0");
    let err = run(
        &r,
        "ai.detect",
        &[
            ("boxes", boxes),
            ("scores", t(&[2], vec![1.0, 1.0])),
            ("reference", Value::Image(reference)),
        ],
    )
    .unwrap_err();
    assert_eq!(err.code.as_deref(), Some("shape-mismatch"));
}

#[test]
fn turned_boxes_become_rotated_rectangles_in_the_frame() {
    let r = registry();
    // One pixel of what the model saw is 2 × 1 of frame `part`.
    let mut spatial = ImageSpatial::at("part", 100.0, 50.0);
    spatial.to_frame.a = 2.0;
    let reference = |spatial: &ImageSpatial| {
        Value::Image(
            Image::from_vec(64, 64, PixelFormat::Gray8, vec![0; 64 * 64])
                .unwrap()
                .with_spatial(spatial.clone()),
        )
    };
    let quarter = std::f32::consts::FRAC_PI_2;
    // A, nearly A again, and B turned by 90°.
    let boxes = t(
        &[3, 5],
        vec![
            20.0, 20.0, 10.0, 4.0, 0.0, 20.5, 20.0, 10.0, 4.0, 0.0, 40.0, 30.0, 10.0, 4.0, quarter,
        ],
    );
    let detect = |scores: Vec<f32>, classes: Vec<f32>, spatial: &ImageSpatial| {
        let inputs = [
            ("boxes", boxes.clone()),
            ("scores", t(&[scores.len()], scores)),
            ("classes", Value::some(t(&[classes.len()], classes))),
            ("labels", texts(&["pin"])),
            ("reference", reference(spatial)),
        ];
        run(&r, "ai.detect.rotated", &inputs)
    };
    let out = detect(vec![0.9, 0.8, 0.7], vec![0.0, 0.0, 1.0], &spatial).unwrap();
    assert_eq!(f(&out["count"]), 2.0, "the second is the first again");
    let found = items(&out["detections"]);
    assert_eq!(s(field(&found[0], "label")), "pin");
    assert_eq!(s(field(&found[1], "label")), "1", "a class without a name");
    let rectangles = items(&out["rectangles"]);
    let shape = |v: &Value| {
        let c = field(v, "center");
        let angle = field(v, "angle").as_quantity().unwrap().magnitude();
        [
            f(field(c, "x")),
            f(field(c, "y")),
            f(field(v, "width")),
            f(field(v, "height")),
            angle,
        ]
    };
    let near = |v: &Value, expected: [f64; 5]| {
        for (a, b) in shape(v).iter().zip(expected) {
            assert!((a - b).abs() < 1e-4, "{:?} is not {expected:?}", shape(v));
        }
    };
    near(&rectangles[0], [140.0, 70.0, 20.0, 4.0, 0.0]);
    near(&rectangles[1], [180.0, 80.0, 10.0, 8.0, 90.0]);
    // The same things with what they are and where, for a dataset.
    let turned = items(&out["turned"]);
    assert_eq!(turned.len(), 2);
    assert_eq!(s(field(&turned[0], "label")), "pin");
    assert_eq!(f(field(&turned[1], "class_id")), 1.0);
    assert!((f(field(&turned[1], "score")) - 0.7).abs() < 1e-6);
    near(
        field(&turned[1], "rectangle"),
        [180.0, 80.0, 10.0, 8.0, 90.0],
    );
    // Another class is another thing.
    let out = detect(vec![0.9, 0.8, 0.7], vec![0.0, 1.0, 1.0], &spatial).unwrap();
    assert_eq!(f(&out["count"]), 3.0);
    // Nothing found is an answer; a wrong count of scores is none.
    let out = detect(vec![0.1; 3], vec![0.0; 3], &spatial).unwrap();
    assert_eq!(f(&out["count"]), 0.0);
    let err = detect(vec![0.9; 2], vec![0.0; 2], &spatial).unwrap_err();
    assert_eq!(err.code.as_deref(), Some("shape-mismatch"));
}
