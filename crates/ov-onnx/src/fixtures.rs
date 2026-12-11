//! Deterministic ONNX test models (ADR 0048): small graphs written by
//! [`crate::proto`], with expected outputs worked out by hand in their
//! documentation, never computed by ONNX Runtime. They verify the
//! integration numerically; they are not trained networks.
//!
//! `cargo run -p ov-onnx --example make_fixtures` writes the ones the
//! examples use; a test checks the committed files are these bytes.

use crate::proto::{Attr, D, dtype, external_initializer, initializer, model, node, value_info};

fn f32s(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}
fn i64s(v: &[i64]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn affine(bias: crate::proto::Message) -> Vec<u8> {
    model(
        "affine_sum",
        &[
            node("Mul", &["x", "scale"], &["scaled"], &[]),
            node("Add", &["scaled", "bias"], &["y"], &[]),
            node(
                "ReduceSum",
                &["y", "axes"],
                &["total"],
                &[Attr::Int("keepdims", 0)],
            ),
        ],
        &[
            value_info("x", dtype::FLOAT, &[D::Sym("batch"), D::N(3)]),
            value_info("scale", dtype::FLOAT, &[D::N(3)]),
        ],
        &[
            value_info("y", dtype::FLOAT, &[D::Sym("batch"), D::N(3)]),
            value_info("total", dtype::FLOAT, &[D::Sym("batch")]),
        ],
        &[bias, initializer("axes", dtype::INT64, &[1], &i64s(&[1]))],
        17,
    )
}

/// `y = x · scale + 0.5`, `total = Σ y` over the last axis, with `x` of
/// shape `[batch, 3]` and `scale` of shape `[3]`: the reference backend's
/// example as a real ONNX graph (Mul, Add, ReduceSum). For
/// `x = [[1, 2, 3], [4, 5, 6]]`, `scale = [1, 10, 100]`:
/// `y = [[1.5, 20.5, 300.5], [4.5, 50.5, 600.5]]`, `total = [322.5, 655.5]`.
pub fn affine_sum() -> Vec<u8> {
    affine(initializer("bias", dtype::FLOAT, &[3], &f32s(&[0.5; 3])))
}

/// [`affine_sum`] with its bias in the external file `affine_bias.bin`
/// (12 bytes: three f32 0.5). Returns the model and the file.
pub fn affine_sum_external() -> (Vec<u8>, Vec<u8>) {
    let data = f32s(&[0.5; 3]);
    (
        affine(external_initializer(
            "bias",
            dtype::FLOAT,
            &[3],
            "affine_bias.bin",
            data.len(),
        )),
        data,
    )
}

/// [`affine_sum`] whose external data is named `location` (a path that
/// must be refused, such as `../outside.bin`).
pub fn affine_sum_external_at(location: &str) -> Vec<u8> {
    affine(external_initializer(
        "bias",
        dtype::FLOAT,
        &[3],
        location,
        12,
    ))
}

/// Several element types: `sum = a + Cast(b, int64)` with `a` i64 `[n]`
/// and `b` u8 `[n]`, `flag = sum > 20` (bool). For `a = [1, 2, 3]`,
/// `b = [10, 20, 250]`: `sum = [11, 22, 253]`, `flag = [false, true, true]`.
pub fn mixed_types() -> Vec<u8> {
    model(
        "mixed_types",
        &[
            node("Cast", &["b"], &["b64"], &[Attr::Int("to", dtype::INT64)]),
            node("Add", &["a", "b64"], &["sum"], &[]),
            node("Greater", &["sum", "twenty"], &["flag"], &[]),
        ],
        &[
            value_info("a", dtype::INT64, &[D::Sym("n")]),
            value_info("b", dtype::UINT8, &[D::Sym("n")]),
        ],
        &[
            value_info("sum", dtype::INT64, &[D::Sym("n")]),
            value_info("flag", dtype::BOOL, &[D::Sym("n")]),
        ],
        &[initializer("twenty", dtype::INT64, &[], &i64s(&[20]))],
        17,
    )
}

/// Half precision through the runtime: `y = x + x` for f16 `x` of shape
/// `[2]`. For `x = [1.5, -0.25]`: `y = [3, -0.5]` (exact in f16).
pub fn half_double() -> Vec<u8> {
    model(
        "half_double",
        &[node("Add", &["x", "x"], &["y"], &[])],
        &[value_info("x", dtype::FLOAT16, &[D::N(2)])],
        &[value_info("y", dtype::FLOAT16, &[D::N(2)])],
        &[],
        17,
    )
}

/// A node of the domain `com.example`, which no registered library
/// implements: ONNX Runtime must refuse it, and OpenVision never loads a
/// custom-operator library to make it run.
pub fn custom_operator() -> Vec<u8> {
    let mut n = node("Secret", &["x"], &["y"], &[]);
    n = n.text(7, "com.example");
    let opset = crate::proto::Message::default()
        .text(1, "com.example")
        .int(2, 1);
    let mut bytes = model(
        "custom",
        &[n],
        &[value_info("x", dtype::FLOAT, &[D::N(1)])],
        &[value_info("y", dtype::FLOAT, &[D::N(1)])],
        &[],
        17,
    );
    bytes.extend(crate::proto::Message::default().msg(8, &opset).0);
    bytes
}

/// A model whose input is a string tensor, which OpenVision's tensors
/// cannot hold: refused before running.
pub fn string_input() -> Vec<u8> {
    model(
        "strings",
        &[node("Identity", &["text"], &["same"], &[])],
        &[value_info("text", dtype::STRING, &[D::N(1)])],
        &[value_info("same", dtype::STRING, &[D::N(1)])],
        &[],
        17,
    )
}

/// `count` chained 512 × 512 matrix products of `a` with itself (about
/// 0.27 GFLOP each): long enough that cancelling during the run is
/// observable.
pub fn slow_products(count: usize) -> Vec<u8> {
    let mut nodes = Vec::new();
    let mut previous = "a".to_string();
    let names: Vec<String> = (0..count).map(|i| format!("p{i}")).collect();
    for name in &names {
        nodes.push(node("MatMul", &[&previous, "a"], &[name], &[]));
        previous = name.clone();
    }
    nodes.push(node("Identity", &[&previous], &["out"], &[]));
    model(
        "slow_products",
        &nodes,
        &[value_info("a", dtype::FLOAT, &[D::N(512), D::N(512)])],
        &[value_info("out", dtype::FLOAT, &[D::N(512), D::N(512)])],
        &[],
        17,
    )
}

/// The files of `examples/onnx-inference`, by name.
pub fn example_files() -> Vec<(&'static str, Vec<u8>)> {
    let (external, bias) = affine_sum_external();
    vec![
        ("affine_sum.onnx", affine_sum()),
        ("affine_sum_external.onnx", external),
        ("affine_bias.bin", bias),
        ("mixed_types.onnx", mixed_types()),
    ]
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    #[test]
    fn committed_models_are_the_generated_ones() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/onnx-inference");
        for (name, bytes) in super::example_files() {
            let committed = std::fs::read(dir.join(name)).unwrap_or_default();
            assert!(
                committed == bytes,
                "{name} differs from the generator: run `cargo run -p ov-onnx --example make_fixtures`"
            );
        }
    }
}
