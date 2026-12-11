//! Keypoints, embeddings and CTC decoding (ADR 0054) against values worked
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
fn f(v: &Value) -> f64 {
    match v {
        Value::Float(x) => *x,
        Value::Int(i) => *i as f64,
        o => panic!("{o:?}"),
    }
}
fn field(v: &Value, name: &str) -> Value {
    v.as_struct().unwrap().field(name).unwrap().clone()
}
fn items(v: &Value) -> Vec<Value> {
    match v {
        Value::List(l) => l.items().to_vec(),
        o => panic!("{o:?}"),
    }
}
fn xy(p: &Value) -> (f64, f64) {
    (f(&field(p, "x")), f(&field(p, "y")))
}
fn s(v: &Value) -> String {
    match v {
        Value::String(s) => s.to_string(),
        o => panic!("{o:?}"),
    }
}
fn texts(v: &[&str]) -> Value {
    Value::list(
        ov_core::core_types::STRING.into(),
        v.iter().map(|x| Value::from(*x)).collect(),
    )
    .unwrap()
}
fn reference() -> Value {
    Value::Image(
        Image::from_vec(6, 4, PixelFormat::Gray8, vec![0; 24])
            .unwrap()
            .with_spatial(ImageSpatial::at("part", 10.0, 20.0)),
    )
}
fn en(ty: &'static str, v: &'static str) -> Value {
    Value::enumeration(TypeId::from_static(ty), VariantId::from_static(v))
}

#[test]
fn keypoints_come_from_heatmaps_or_points_in_the_frame() {
    let r = registry();
    // Two 3 × 2 heatmaps over a 6 × 4 reference (cells of 2 × 2 pixels).
    // Map 0 peaks at cell (1, 1): centre (3, 3) → (13, 23) in `part`.
    // Map 1 ties at cells (0, 0) and (2, 0): the first wins, (1, 1) → (11, 21).
    let maps = t(
        &[1, 2, 2, 3],
        vec![0.1, 0.2, 0.0, 0.3, 0.9, 0.4, 0.7, 0.1, 0.7, 0.0, 0.2, 0.3],
    );
    let out = run(
        &r,
        "ai.keypoints.decode",
        &[
            ("tensor", maps),
            ("names", texts(&["hole", "notch"])),
            ("score_threshold", Value::Float(0.8)),
            ("reference", reference()),
        ],
    )
    .unwrap();
    let k = items(&out["keypoints"]);
    assert_eq!(s(&field(&k[0], "name")), "hole");
    assert_eq!(xy(&field(&k[0], "point")), (13.0, 23.0));
    assert!(matches!(field(&k[0], "visible"), Value::Bool(true)));
    assert_eq!(xy(&field(&k[1], "point")), (11.0, 21.0));
    assert!(
        matches!(field(&k[1], "visible"), Value::Bool(false)),
        "0.7 < 0.8"
    );
    // A keypoint under its threshold is still drawn, marked (ADR 0056).
    let overlays = r.overlays_of(&out["keypoints"]).unwrap();
    let o = ov_core::serde_json::to_value(&overlays).unwrap();
    assert_eq!(
        (o[0]["frame"].as_str(), o[0]["shapes"][0]["x"].as_f64()),
        (Some("part"), Some(13.0))
    );
    assert_eq!(o[0]["shapes"][1]["text"], "hole 0.90");
    assert_eq!(o[1]["shapes"][1]["text"], "notch 0.70 (not visible)");
    // Points with scores, in the reference's pixels.
    let pts = t(&[2, 3], vec![2.0, 1.0, 0.9, 5.0, 3.0, 0.2]);
    let out = run(
        &r,
        "ai.keypoints.decode",
        &[
            ("tensor", pts),
            ("format", en("ai.keypoint_format", "points")),
            ("score_threshold", Value::Float(0.5)),
            ("reference", reference()),
        ],
    )
    .unwrap();
    let k = items(&out["keypoints"]);
    assert_eq!(xy(&field(&k[0], "point")), (12.0, 21.0));
    assert_eq!(xy(&field(&k[1], "point")), (15.0, 23.0));
    assert!(matches!(field(&k[1], "visible"), Value::Bool(false)));
    let err = run(
        &r,
        "ai.keypoints.decode",
        &[
            ("tensor", t(&[2, 4], vec![0.0; 8])),
            ("format", en("ai.keypoint_format", "points")),
            ("reference", reference()),
        ],
    )
    .unwrap_err();
    assert_eq!(err.code.as_deref(), Some("invalid-shape"));
}

fn embed(r: &Registry, v: Vec<f32>, model: &str, normalize: bool) -> Value {
    let n = v.len();
    run(
        r,
        "ai.embedding.from_tensor",
        &[
            ("tensor", t(&[n], v)),
            ("model", Value::from(model)),
            ("normalize", Value::Bool(normalize)),
        ],
    )
    .unwrap()["embedding"]
        .clone()
}

#[test]
fn embeddings_compare_only_within_one_model() {
    let r = registry();
    // (3, 4) normalised is (0.6, 0.8).
    let unit = embed(&r, vec![3.0, 4.0], "m 1", true);
    let Value::Tensor(v) = field(&unit, "vector") else {
        panic!()
    };
    let v: Vec<f64> = v.head(2).unwrap().into_iter().map(|e| e.as_f64()).collect();
    assert!((v[0] - 0.6).abs() < 1e-6 && (v[1] - 0.8).abs() < 1e-6);
    let cmp = |a: Value, b: Value, m: &'static str| {
        run(
            &r,
            "ai.embedding.compare",
            &[("a", a), ("b", b), ("metric", en("ai.metric", m))],
        )
    };
    // cos((1, 0), (1, 1)) = 1 / √2; |(0, 0) − (3, 4)| = 5; (1, 2) · (3, 4) = 11.
    let c = f(&cmp(
        embed(&r, vec![1.0, 0.0], "m 1", false),
        embed(&r, vec![1.0, 1.0], "m 1", false),
        "cosine",
    )
    .unwrap()["value"]);
    assert!((c - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12);
    assert_eq!(
        f(&cmp(
            embed(&r, vec![0.0, 0.0], "m 1", false),
            embed(&r, vec![3.0, 4.0], "m 1", false),
            "euclidean"
        )
        .unwrap()["value"]),
        5.0
    );
    assert_eq!(
        f(&cmp(
            embed(&r, vec![1.0, 2.0], "m 1", false),
            embed(&r, vec![3.0, 4.0], "m 1", false),
            "dot"
        )
        .unwrap()["value"]),
        11.0
    );
    // Same length, other model: refused.
    let err = cmp(
        embed(&r, vec![1.0, 0.0], "m 1", false),
        embed(&r, vec![1.0, 0.0], "m 2", false),
        "cosine",
    )
    .unwrap_err();
    assert_eq!(err.code.as_deref(), Some("incompatible-embeddings"));
    let err = cmp(
        embed(&r, vec![1.0, 0.0], "m 1", false),
        embed(&r, vec![1.0, 0.0, 0.0], "m 1", false),
        "cosine",
    )
    .unwrap_err();
    assert_eq!(err.code.as_deref(), Some("incompatible-embeddings"));
}

#[test]
fn the_nearest_reference_follows_the_metric() {
    let r = registry();
    let refs = Value::list(
        TypeId::from_static("ai.embedding").into(),
        vec![
            embed(&r, vec![0.0, 1.0], "m", false),
            embed(&r, vec![1.0, 0.1], "m", false),
            embed(&r, vec![-1.0, 0.0], "m", false),
        ],
    )
    .unwrap();
    let query = embed(&r, vec![1.0, 0.0], "m", false);
    // Cosines 0, 1/√1.01, −1 → b; distances √2, 0.1, 2 → b.
    let out = run(
        &r,
        "ai.embedding.nearest",
        &[
            ("query", query.clone()),
            ("references", refs.clone()),
            ("labels", texts(&["a", "b", "c"])),
        ],
    )
    .unwrap();
    assert_eq!((f(&out["index"]), s(&out["label"])), (1.0, "b".into()));
    assert!((f(&out["value"]) - 1.0 / 1.01f64.sqrt()).abs() < 1e-6);
    let out = run(
        &r,
        "ai.embedding.nearest",
        &[
            ("query", query),
            ("references", refs),
            ("metric", en("ai.metric", "euclidean")),
        ],
    )
    .unwrap();
    assert_eq!(f(&out["index"]), 1.0);
    assert!((f(&out["value"]) - 0.1).abs() < 1e-6);
}

#[test]
fn ctc_collapses_repeats_and_removes_blanks() {
    let r = registry();
    // Classes: blank (0), 'a' (1), 'b' (2). Best per step: a a _ a b b _ →
    // "aab" at steps 0, 3, 4. Chosen values 0.9 0.8 _ 0.7 0.6 0.5 _: the
    // emitted ones are steps 0, 3 and 4 → mean (0.9 + 0.7 + 0.6) / 3.
    let rows: [[f32; 3]; 7] = [
        [0.05, 0.9, 0.05],
        [0.1, 0.8, 0.1],
        [0.9, 0.05, 0.05],
        [0.2, 0.7, 0.1],
        [0.2, 0.2, 0.6],
        [0.3, 0.2, 0.5],
        [0.8, 0.1, 0.1],
    ];
    let scores = t(&[1, 7, 3], rows.iter().flatten().copied().collect());
    let out = run(
        &r,
        "ai.ocr.ctc_decode",
        &[
            ("scores", scores.clone()),
            ("alphabet", Value::from("ab")),
            ("softmax", Value::Bool(false)),
        ],
    )
    .unwrap();
    assert_eq!(s(&out["text"]), "aab");
    assert!((f(&out["score"]) - (0.9 + 0.7 + 0.6) / 3.0).abs() < 1e-6);
    assert_eq!(
        items(&out["steps"]).iter().map(f).collect::<Vec<_>>(),
        [0.0, 3.0, 4.0]
    );
    // The characters with their class, step, position (step + ½) / 7 and
    // the value of their step.
    let chars = items(&out["characters"]);
    let got: Vec<(String, f64, f64, f64, f64)> = chars
        .iter()
        .map(|c| {
            (
                s(&field(c, "text")),
                f(&field(c, "class_id")),
                f(&field(c, "step")),
                f(&field(c, "position")),
                f(&field(c, "score")),
            )
        })
        .collect();
    let close = |a: f64, b: f64| (a - b).abs() < 1e-6;
    let want = [
        ("a", 1.0, 0.0, 0.5 / 7.0, 0.9),
        ("a", 1.0, 3.0, 3.5 / 7.0, 0.7),
        ("b", 2.0, 4.0, 4.5 / 7.0, 0.6),
    ];
    assert_eq!(got.len(), 3);
    for (g, w) in got.iter().zip(want) {
        assert!(
            g.0 == w.0 && g.1 == w.1 && g.2 == w.2 && close(g.3, w.3) && close(g.4, w.4),
            "{g:?} vs {w:?}"
        );
    }
    // The blank last: class 0 is 'a', 1 is 'b', 2 the blank.
    let out = run(
        &r,
        "ai.ocr.ctc_decode",
        &[
            ("scores", scores.clone()),
            ("alphabet", Value::from("ab")),
            ("blank", Value::Int(2)),
            ("softmax", Value::Bool(false)),
        ],
    )
    .unwrap();
    // Best per step: b b a b _ _ a → collapse b b → "b a b a".
    assert_eq!(s(&out["text"]), "baba");
    let err = run(
        &r,
        "ai.ocr.ctc_decode",
        &[("scores", scores), ("alphabet", Value::from("abc"))],
    )
    .unwrap_err();
    assert_eq!(err.code.as_deref(), Some("label-mismatch"));
}
