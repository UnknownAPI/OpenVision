//! FLANN matching (`src/flann.rs`) against exact matching
//! (`std.features.match`) on descriptor sets with known partners.

#![cfg(feature = "native")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use ov_core::{
    CancellationToken, ExecContext, FieldId, Image, NodeError, NodeTypeId, PixelFormat, PortId,
    Registry, Type, TypeId, Value, VariantId,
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

fn int(value: &Value, name: &str) -> i64 {
    match value.as_struct().unwrap().field(name).unwrap() {
        Value::Int(v) => *v,
        other => panic!("{other:?}"),
    }
}

fn float(value: &Value, name: &str) -> f64 {
    match value.as_struct().unwrap().field(name).unwrap() {
        Value::Float(v) => *v,
        other => panic!("{other:?}"),
    }
}

/// A deterministic generator (SplitMix64).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
}

fn descriptors(
    algorithm: &str,
    binary: bool,
    metric: &'static str,
    dimension: usize,
    rows: &[Vec<u8>],
) -> Value {
    let f = |id: &'static str, v: Value| (FieldId::from_static(id), v);
    let width = rows.first().map_or(0, Vec::len) / if binary { 1 } else { 4 };
    let matrix = if rows.is_empty() {
        Value::none(ov_core::core_types::IMAGE.into())
    } else {
        Value::some(Value::Image(
            Image::from_vec(
                width as u32,
                rows.len() as u32,
                if binary {
                    PixelFormat::Gray8
                } else {
                    PixelFormat::Gray32F
                },
                rows.concat(),
            )
            .unwrap(),
        ))
    };
    Value::structure(
        TypeId::from_static("std.descriptors"),
        vec![
            f("algorithm", Value::String(algorithm.into())),
            f(
                "element",
                Value::enumeration(
                    TypeId::from_static("std.descriptor_element"),
                    VariantId::from_static(if binary { "binary" } else { "float32" }),
                ),
            ),
            f(
                "metric",
                Value::enumeration(
                    TypeId::from_static("std.descriptor_metric"),
                    VariantId::from_static(metric),
                ),
            ),
            f("dimension", Value::Int(dimension as i64)),
            f("count", Value::Int(rows.len() as i64)),
            f("matrix", matrix),
        ],
    )
}

/// Train descriptors at random and queries that are noisy copies of the
/// first `n` of them in reverse order: query i's partner is train n−1−i.
fn float_sets(seed: u64, n: usize, extra: usize, noise: f32) -> (Value, Value) {
    let mut rng = Rng(seed);
    let train: Vec<Vec<f32>> = (0..n + extra)
        .map(|_| (0..64).map(|_| rng.unit()).collect())
        .collect();
    let query: Vec<Vec<f32>> = (0..n)
        .map(|i| {
            train[n - 1 - i]
                .iter()
                .map(|v| v + noise * (rng.unit() - 0.5))
                .collect()
        })
        .collect();
    let bytes = |rows: &[Vec<f32>]| -> Vec<Vec<u8>> {
        rows.iter()
            .map(|r| r.iter().flat_map(|v| v.to_le_bytes()).collect())
            .collect()
    };
    (
        descriptors("test.float", false, "l2", 64, &bytes(&query)),
        descriptors("test.float", false, "l2", 64, &bytes(&train)),
    )
}

fn binary_sets(n: usize, extra: usize, flips: usize) -> (Value, Value) {
    let mut rng = Rng(11);
    let train: Vec<Vec<u8>> = (0..n + extra)
        .map(|_| (0..32).map(|_| rng.next() as u8).collect())
        .collect();
    let query: Vec<Vec<u8>> = (0..n)
        .map(|i| {
            let mut row = train[n - 1 - i].clone();
            for _ in 0..flips {
                let bit = (rng.next() % 256) as usize;
                row[bit / 8] ^= 1 << (bit % 8);
            }
            row
        })
        .collect();
    (
        descriptors("test.binary", true, "hamming", 256, &query),
        descriptors("test.binary", true, "hamming", 256, &train),
    )
}

/// (query, train, distance) of each rank-0 match.
fn nearest(matches: &Value) -> Vec<(i64, i64, f64)> {
    matches
        .as_list()
        .unwrap()
        .items()
        .iter()
        .filter(|m| int(m, "rank") == 0)
        .map(|m| {
            (
                int(m, "query_index"),
                int(m, "train_index"),
                float(m, "distance"),
            )
        })
        .collect()
}

#[test]
fn flann_finds_the_partners_that_exact_matching_finds() {
    for (label, (query, train), n) in [
        ("float", float_sets(7, 400, 1600, 0.05), 400),
        ("binary", binary_sets(400, 1600, 8), 400),
    ] {
        let inputs = [
            ("query", query.clone()),
            ("train", train.clone()),
            ("ratio", Value::Float(1.0)),
        ];
        let flann = nearest(&out(
            &run("opencv.flann.match", &inputs).unwrap(),
            "matches",
        ));
        let exact = nearest(&out(
            &run(
                "std.features.match",
                &[
                    ("query", query),
                    ("train", train),
                    ("k", Value::Int(2)),
                    ("ratio", Value::Float(1.0)),
                ],
            )
            .unwrap(),
            "matches",
        ));
        assert_eq!(exact.len(), n);
        let true_partner = |(q, t, _): &(i64, i64, f64)| *t == n as i64 - 1 - *q;
        assert!(
            exact.iter().all(true_partner),
            "{label}: exact matching misses"
        );
        let right = flann.iter().filter(|m| true_partner(m)).count();
        eprintln!("{label}: FLANN found {right} of {n} partners");
        assert!(right * 100 >= n * 95, "{label}: {right} of {n}");
        // Where both found the partner, the distances agree.
        for (q, t, d) in flann.iter().filter(|m| true_partner(m)) {
            let (_, _, e) = exact.iter().find(|(eq, _, _)| eq == q).unwrap();
            assert!(
                (d - e).abs() < 1e-3 * e.max(1.0),
                "{label} {q}->{t}: {d} vs {e}"
            );
        }
    }
}

#[test]
fn flann_repeats_exactly_and_applies_the_ratio_test() {
    let (query, train) = float_sets(7, 200, 800, 0.05);
    let inputs = [("query", query.clone()), ("train", train.clone())];
    let first = format!("{:?}", run("opencv.flann.match", &inputs).unwrap());
    let second = format!("{:?}", run("opencv.flann.match", &inputs).unwrap());
    assert_eq!(first, second);
    // With partners far closer than anything else, Lowe's test keeps them;
    // with every query a fresh random vector, it drops most.
    let kept = run("opencv.flann.match", &inputs).unwrap();
    let Value::Int(kept) = out(&kept, "count") else {
        panic!()
    };
    let (random, _) = float_sets(19, 200, 0, 0.0);
    let (_, other) = float_sets(23, 1, 999, 0.0);
    let dropped = run(
        "opencv.flann.match",
        &[
            ("query", random),
            ("train", other),
            ("ratio", Value::Float(0.6)),
        ],
    )
    .unwrap();
    let Value::Int(dropped) = out(&dropped, "count") else {
        panic!()
    };
    assert!(kept >= 190, "{kept}");
    assert!(dropped < 20, "{dropped}");
}

#[test]
fn flann_refuses_what_it_cannot_compare() {
    let (float_query, _) = float_sets(7, 10, 0, 0.0);
    let (_, binary_train) = binary_sets(10, 0, 0);
    let error = run(
        "opencv.flann.match",
        &[("query", float_query.clone()), ("train", binary_train)],
    )
    .unwrap_err();
    assert_eq!(error.code.as_deref(), Some("incompatible-descriptors"));
    // Cosine float descriptors: not L2.
    let cosine = descriptors("test.float", false, "cosine", 1, &[vec![0, 0, 128, 63]]);
    let error = run(
        "opencv.flann.match",
        &[("query", cosine.clone()), ("train", cosine)],
    )
    .unwrap_err();
    assert_eq!(error.code.as_deref(), Some("unsupported-metric"));
    // Empty sets match nothing.
    let empty = descriptors("test.float", false, "l2", 64, &[]);
    let o = run(
        "opencv.flann.match",
        &[("query", empty), ("train", float_query)],
    )
    .unwrap();
    assert!(matches!(out(&o, "count"), Value::Int(0)));
}

/// With few checks on noisy data the result depends on the trees: the seed
/// decides them, so the same seed repeats and another seed differs.
#[test]
fn the_seed_decides_the_index() {
    let (query, train) = float_sets(31, 300, 1200, 0.6);
    let go = |seed: i64| {
        format!(
            "{:?}",
            out(
                &run(
                    "opencv.flann.match",
                    &[
                        ("query", query.clone()),
                        ("train", train.clone()),
                        ("checks", Value::Int(1)),
                        ("ratio", Value::Float(1.0)),
                        ("seed", Value::Int(seed)),
                    ],
                )
                .unwrap(),
                "matches"
            )
        )
    };
    let (a, b, c) = (go(0), go(0), go(5));
    assert_eq!(a, b);
    assert_ne!(a, c);
}
