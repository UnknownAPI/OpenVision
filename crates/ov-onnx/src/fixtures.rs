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

/// A constructed brightness classifier — **not trained**: the image's mean
/// `m` (ReduceMean over the spatial axes; not GlobalAveragePool, which
/// returned the background value for a non-uniform image on macOS arm64
/// with ONNX Runtime 1.32.0, see `docs/onnxruntime.md`) gives the logits `(6 − 12m, 0, 12m − 6)` for the
/// classes dark, medium and bright (MatMul and Add with fixed weights).
/// Input `image` f32 `[1, 1, height, width]` (values 0 to 1), output
/// `logits` f32 `[1, 3]`. For `m = 0.9`: logits `(−4.8, 0, 4.8)`.
pub fn brightness_classifier() -> Vec<u8> {
    model(
        "brightness_classifier",
        &[
            node(
                "ReduceMean",
                &["image"],
                &["mean"],
                &[Attr::Ints("axes", vec![2, 3]), Attr::Int("keepdims", 1)],
            ),
            node("Reshape", &["mean", "flat"], &["m"], &[]),
            node("MatMul", &["m", "weights"], &["weighted"], &[]),
            node("Add", &["weighted", "bias"], &["logits"], &[]),
        ],
        &[value_info(
            "image",
            dtype::FLOAT,
            &[D::N(1), D::N(1), D::Sym("height"), D::Sym("width")],
        )],
        &[value_info("logits", dtype::FLOAT, &[D::N(1), D::N(3)])],
        &[
            initializer("flat", dtype::INT64, &[2], &i64s(&[1, 1])),
            initializer("weights", dtype::FLOAT, &[1, 3], &f32s(&[-12.0, 0.0, 12.0])),
            initializer("bias", dtype::FLOAT, &[3], &f32s(&[6.0, 0.0, -6.0])),
        ],
        17,
    )
}

/// [`brightness_classifier`] with 8-bit activations — **not trained**:
/// the image is quantised to `uint8` with scale 0.05 and zero point 0
/// (QuantizeLinear) and dequantised (DequantizeLinear) before the mean, so
/// every pixel takes one of 0, 0.05, …, 1. The scale and zero point are
/// initialisers of the model; nothing is quantised outside it. For the
/// precision evaluation in `docs/inference.md` (ADR 0055).
pub fn brightness_classifier_qdq() -> Vec<u8> {
    model(
        "brightness_classifier_qdq",
        &[
            node(
                "QuantizeLinear",
                &["image", "q_scale", "q_zero"],
                &["q"],
                &[],
            ),
            node(
                "DequantizeLinear",
                &["q", "q_scale", "q_zero"],
                &["dq"],
                &[],
            ),
            node(
                "ReduceMean",
                &["dq"],
                &["mean"],
                &[Attr::Ints("axes", vec![2, 3]), Attr::Int("keepdims", 1)],
            ),
            node("Reshape", &["mean", "flat"], &["m"], &[]),
            node("MatMul", &["m", "weights"], &["weighted"], &[]),
            node("Add", &["weighted", "bias"], &["logits"], &[]),
        ],
        &[value_info(
            "image",
            dtype::FLOAT,
            &[D::N(1), D::N(1), D::Sym("height"), D::Sym("width")],
        )],
        &[value_info("logits", dtype::FLOAT, &[D::N(1), D::N(3)])],
        &[
            initializer("q_scale", dtype::FLOAT, &[], &f32s(&[0.05])),
            initializer("q_zero", dtype::UINT8, &[], &[0u8]),
            initializer("flat", dtype::INT64, &[2], &i64s(&[1, 1])),
            initializer("weights", dtype::FLOAT, &[1, 3], &f32s(&[-12.0, 0.0, 12.0])),
            initializer("bias", dtype::FLOAT, &[3], &f32s(&[6.0, 0.0, -6.0])),
        ],
        17,
    )
}

/// The image mean two ways, for diagnosing a runtime: `global` by
/// GlobalAveragePool and `reduced` by ReduceMean over the spatial axes,
/// both `[1, 1, 1, 1]`. Input `image` f32 `[1, 1, height, width]`.
pub fn mean_two_ways() -> Vec<u8> {
    model(
        "mean_two_ways",
        &[
            node("GlobalAveragePool", &["image"], &["global"], &[]),
            node(
                "ReduceMean",
                &["image"],
                &["reduced"],
                &[Attr::Ints("axes", vec![2, 3]), Attr::Int("keepdims", 1)],
            ),
        ],
        &[value_info(
            "image",
            dtype::FLOAT,
            &[D::N(1), D::N(1), D::Sym("height"), D::Sym("width")],
        )],
        &[
            value_info(
                "global",
                dtype::FLOAT,
                &[D::N(1), D::N(1), D::N(1), D::N(1)],
            ),
            value_info(
                "reduced",
                dtype::FLOAT,
                &[D::N(1), D::N(1), D::N(1), D::N(1)],
            ),
        ],
        &[],
        17,
    )
}

/// Three spatial reductions of any `[1, C, H, W]` f32 input, for
/// characterising a runtime (M6.5-M, macOS arm64): `global` by
/// GlobalAveragePool, `reduced` by ReduceMean over axes 2 and 3, and
/// `max` by GlobalMaxPool, each `[1, C, 1, 1]`.
pub fn pool_probe() -> Vec<u8> {
    let dims = [D::N(1), D::Sym("channels"), D::N(1), D::N(1)];
    model(
        "pool_probe",
        &[
            node("GlobalAveragePool", &["image"], &["global"], &[]),
            node(
                "ReduceMean",
                &["image"],
                &["reduced"],
                &[Attr::Ints("axes", vec![2, 3]), Attr::Int("keepdims", 1)],
            ),
            node("GlobalMaxPool", &["image"], &["max"], &[]),
        ],
        &[value_info(
            "image",
            dtype::FLOAT,
            &[
                D::N(1),
                D::Sym("channels"),
                D::Sym("height"),
                D::Sym("width"),
            ],
        )],
        &[
            value_info("global", dtype::FLOAT, &dims),
            value_info("reduced", dtype::FLOAT, &dims),
            value_info("max", dtype::FLOAT, &dims),
        ],
        &[],
        17,
    )
}

/// The pooling operators the backend checks when it loads a runtime
/// (docs/onnxruntime.md, known issues): GlobalAveragePool (`gap`),
/// GlobalMaxPool (`gmp`), AveragePool (`ap`) and MaxPool (`mp`), both
/// 3 × 3 with stride 2, of an f32 input `x` `[1, 2, 9, 9]`.
pub fn pooling_self_check() -> Vec<u8> {
    let pool = |op: &str, out: &str| {
        node(
            op,
            &["x"],
            &[out],
            &[
                Attr::Ints("kernel_shape", vec![3, 3]),
                Attr::Ints("strides", vec![2, 2]),
            ],
        )
    };
    model(
        "pooling_self_check",
        &[
            node("GlobalAveragePool", &["x"], &["gap"], &[]),
            node("GlobalMaxPool", &["x"], &["gmp"], &[]),
            pool("AveragePool", "ap"),
            pool("MaxPool", "mp"),
        ],
        &[value_info(
            "x",
            dtype::FLOAT,
            &[D::N(1), D::N(2), D::N(9), D::N(9)],
        )],
        &[
            value_info("gap", dtype::FLOAT, &[D::N(1), D::N(2), D::N(1), D::N(1)]),
            value_info("gmp", dtype::FLOAT, &[D::N(1), D::N(2), D::N(1), D::N(1)]),
            value_info("ap", dtype::FLOAT, &[D::N(1), D::N(2), D::N(4), D::N(4)]),
            value_info("mp", dtype::FLOAT, &[D::N(1), D::N(2), D::N(4), D::N(4)]),
        ],
        &[],
        17,
    )
}

/// A constructed sliding-window detector — **not trained**: for a 64 × 64
/// image (values 0 to 1) the score of each 16 × 16 window at a stride of 8
/// is its mean intensity (AveragePool), and the boxes are the 49 windows
/// `[8x, 8y, 8x + 16, 8y + 16]` in row-major order (a constant). Input
/// `image` f32 `[1, 1, 64, 64]`; outputs `boxes` f32 `[49, 4]` and
/// `scores` f32 `[49]`.
pub fn window_detector() -> Vec<u8> {
    let mut anchors = Vec::new();
    for y in 0..7 {
        for x in 0..7 {
            let (x0, y0) = (8.0 * x as f32, 8.0 * y as f32);
            anchors.extend([x0, y0, x0 + 16.0, y0 + 16.0]);
        }
    }
    model(
        "window_detector",
        &[
            node(
                "AveragePool",
                &["image"],
                &["pooled"],
                &[
                    Attr::Ints("kernel_shape", vec![16, 16]),
                    Attr::Ints("strides", vec![8, 8]),
                ],
            ),
            node("Reshape", &["pooled", "flat"], &["scores"], &[]),
            node("Identity", &["anchors"], &["boxes"], &[]),
        ],
        &[value_info(
            "image",
            dtype::FLOAT,
            &[D::N(1), D::N(1), D::N(64), D::N(64)],
        )],
        &[
            value_info("boxes", dtype::FLOAT, &[D::N(49), D::N(4)]),
            value_info("scores", dtype::FLOAT, &[D::N(49)]),
        ],
        &[
            initializer("flat", dtype::INT64, &[1], &i64s(&[49])),
            initializer("anchors", dtype::FLOAT, &[49, 4], &f32s(&anchors)),
        ],
        17,
    )
}

/// A constructed segmenter — **not trained**: each 2 × 2 cell's mean `m`
/// (AveragePool, stride 2) gives the class logits `(6 − 12m, 0, 12m − 6)`
/// for dark, medium and bright through a 1 × 1 convolution. Input `image`
/// f32 `[1, 1, height, width]` (values 0 to 1, even sizes); output
/// `logits` f32 `[1, 3, height / 2, width / 2]`.
pub fn brightness_segmenter() -> Vec<u8> {
    model(
        "brightness_segmenter",
        &[
            node(
                "AveragePool",
                &["image"],
                &["cells"],
                &[
                    Attr::Ints("kernel_shape", vec![2, 2]),
                    Attr::Ints("strides", vec![2, 2]),
                ],
            ),
            node("Conv", &["cells", "weights", "bias"], &["logits"], &[]),
        ],
        &[value_info(
            "image",
            dtype::FLOAT,
            &[D::N(1), D::N(1), D::Sym("height"), D::Sym("width")],
        )],
        &[value_info(
            "logits",
            dtype::FLOAT,
            &[
                D::N(1),
                D::N(3),
                D::Sym("grid_height"),
                D::Sym("grid_width"),
            ],
        )],
        &[
            initializer(
                "weights",
                dtype::FLOAT,
                &[3, 1, 1, 1],
                &f32s(&[-12.0, 0.0, 12.0]),
            ),
            initializer("bias", dtype::FLOAT, &[3], &f32s(&[6.0, 0.0, -6.0])),
        ],
        17,
    )
}

/// A 128 × 96 gray8 PGM: background 20, two 32 × 32 squares of 230 at
/// (48, 32)–(80, 64) and (0, 64)–(32, 96).
pub fn parts_image() -> Vec<u8> {
    parts(20, 230, None)
}

/// [`parts_image`] with other background and square values and an
/// optional 16 × 16 spot `(x0, y0, value)`.
pub fn parts(background: u8, square: u8, spot: Option<(usize, usize, u8)>) -> Vec<u8> {
    let (w, h) = (128usize, 96usize);
    let mut px = vec![background; w * h];
    for (x0, y0) in [(48, 32), (0, 64)] {
        for y in y0..y0 + 32 {
            for x in x0..x0 + 32 {
                px[y * w + x] = square;
            }
        }
    }
    if let Some((x0, y0, v)) = spot {
        for y in y0..y0 + 16 {
            for x in x0..x0 + 16 {
                px[y * w + x] = v;
            }
        }
    }
    let mut out = format!("P5\n{w} {h}\n255\n").into_bytes();
    out.extend(px);
    out
}

/// A constructed feature extractor — **not trained**: the mean of each
/// 8 × 8 cell (AveragePool, stride 8). Input `image` f32
/// `[1, 1, height, width]`; output `features` f32 `[1, 1, height / 8,
/// width / 8]`. With per-cell statistics of good images it makes a
/// diagonal Gaussian anomaly model (ADR 0053).
pub fn cell_means() -> Vec<u8> {
    model(
        "cell_means",
        &[node(
            "AveragePool",
            &["image"],
            &["features"],
            &[
                Attr::Ints("kernel_shape", vec![8, 8]),
                Attr::Ints("strides", vec![8, 8]),
            ],
        )],
        &[value_info(
            "image",
            dtype::FLOAT,
            &[D::N(1), D::N(1), D::Sym("height"), D::Sym("width")],
        )],
        &[value_info(
            "features",
            dtype::FLOAT,
            &[D::N(1), D::N(1), D::Sym("rows"), D::Sym("columns")],
        )],
        &[],
        17,
    )
}

/// A 128 × 96 gray8 PGM: background 20 and an 8 × 8 mark of 230 on each
/// given cell `(column, row)` of the 16 × 12 grid of 8 × 8 cells.
pub fn marks(cells: &[(usize, usize)]) -> Vec<u8> {
    let (w, h) = (128usize, 96usize);
    let mut px = vec![20u8; w * h];
    for &(c, r) in cells {
        for y in 8 * r..8 * r + 8 {
            for x in 8 * c..8 * c + 8 {
                px[y * w + x] = 230;
            }
        }
    }
    let mut out = format!("P5\n{w} {h}\n255\n").into_bytes();
    out.extend(px);
    out
}

/// A constructed keypoint model — **not trained**: two heatmaps
/// `[1, 2, 12, 16]`, each the 8 × 8 cell means (AveragePool, stride 8)
/// times a constant mask: keypoint 0 sees the left half of the grid
/// (columns 0–7), keypoint 1 the right half (columns 8–15). Input `image`
/// f32 `[1, 1, 96, 128]` (values 0 to 1); output `heatmaps`.
pub fn keypoint_heatmaps() -> Vec<u8> {
    let mut mask = Vec::with_capacity(2 * 12 * 16);
    for k in 0..2 {
        for _ in 0..12 {
            for c in 0..16 {
                mask.push(if (c < 8) == (k == 0) { 1.0f32 } else { 0.0 });
            }
        }
    }
    model(
        "keypoint_heatmaps",
        &[
            node(
                "AveragePool",
                &["image"],
                &["cells"],
                &[
                    Attr::Ints("kernel_shape", vec![8, 8]),
                    Attr::Ints("strides", vec![8, 8]),
                ],
            ),
            node("Mul", &["cells", "halves"], &["heatmaps"], &[]),
        ],
        &[value_info(
            "image",
            dtype::FLOAT,
            &[D::N(1), D::N(1), D::N(96), D::N(128)],
        )],
        &[value_info(
            "heatmaps",
            dtype::FLOAT,
            &[D::N(1), D::N(2), D::N(12), D::N(16)],
        )],
        &[initializer(
            "halves",
            dtype::FLOAT,
            &[1, 2, 12, 16],
            &f32s(&mask),
        )],
        17,
    )
}

/// A constructed promptable segmenter — **not trained**, and no Segment
/// Anything model: a pixel belongs to the object when its grey value is
/// nearer to that under a point labelled 1 than to any under a point
/// labelled 0, and at most 0.15 away. Its interface is that of promptable
/// models: `image` f32 `[1, 1, H, W]`, `point_coords` f32 `[1, N, 2]` (x, y;
/// whole numbers are pixel centres), `point_labels` f32 `[1, N]` (others
/// than 0 and 1 are ignored) → `masks` f32 `[1, 1, H, W]`, positive inside.
pub fn point_segmenter() -> Vec<u8> {
    let axes = |v: &[i64]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let first = || vec![Attr::Ints("axes", vec![0]), Attr::Int("keepdims", 0)];
    model(
        "point_segmenter",
        &[
            node("Squeeze", &["image", "a01"], &["plane"], &[]),
            // The value under each point: rows first.
            node("Add", &["point_coords", "half"], &["corner"], &[]),
            node("Floor", &["corner"], &["whole"], &[]),
            node(
                "Cast",
                &["whole"],
                &["xy"],
                &[Attr::Int("to", dtype::INT64)],
            ),
            node("Gather", &["xy", "swap"], &["yx"], &[Attr::Int("axis", 2)]),
            node("Squeeze", &["yx", "a0"], &["index"], &[]),
            node("GatherND", &["plane", "index"], &["values"], &[]),
            node("Unsqueeze", &["values", "a12"], &["spread"], &[]),
            node("Sub", &["plane", "spread"], &["difference"], &[]),
            node("Abs", &["difference"], &["distance"], &[]),
            node("Neg", &["distance"], &["likeness"], &[]),
            node("Squeeze", &["point_labels", "a0"], &["label"], &[]),
            node("Unsqueeze", &["label", "a12"], &["labels"], &[]),
            node("Equal", &["labels", "one"], &["is_object"], &[]),
            node("Equal", &["labels", "zero"], &["is_background"], &[]),
            node("Where", &["is_object", "likeness", "far"], &["object"], &[]),
            node(
                "Where",
                &["is_background", "likeness", "limit"],
                &["background"],
                &[],
            ),
            node("ReduceMax", &["object"], &["most_object"], &first()),
            node("ReduceMax", &["background"], &["most_background"], &first()),
            node("Sub", &["most_object", "most_background"], &["logits"], &[]),
            node("Unsqueeze", &["logits", "a01"], &["masks"], &[]),
        ],
        &[
            value_info(
                "image",
                dtype::FLOAT,
                &[D::N(1), D::N(1), D::Sym("height"), D::Sym("width")],
            ),
            value_info(
                "point_coords",
                dtype::FLOAT,
                &[D::N(1), D::Sym("points"), D::N(2)],
            ),
            value_info("point_labels", dtype::FLOAT, &[D::N(1), D::Sym("points")]),
        ],
        &[value_info(
            "masks",
            dtype::FLOAT,
            &[D::N(1), D::N(1), D::Sym("height"), D::Sym("width")],
        )],
        &[
            initializer("a0", dtype::INT64, &[1], &axes(&[0])),
            initializer("a01", dtype::INT64, &[2], &axes(&[0, 1])),
            initializer("a12", dtype::INT64, &[2], &axes(&[1, 2])),
            initializer("swap", dtype::INT64, &[2], &axes(&[1, 0])),
            initializer("half", dtype::FLOAT, &[], &f32s(&[0.5])),
            initializer("one", dtype::FLOAT, &[], &f32s(&[1.0])),
            initializer("zero", dtype::FLOAT, &[], &f32s(&[0.0])),
            initializer("far", dtype::FLOAT, &[], &f32s(&[-1000.0])),
            initializer("limit", dtype::FLOAT, &[], &f32s(&[-0.15])),
        ],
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
        ("brightness_classifier.onnx", brightness_classifier()),
        (
            "brightness_classifier_qdq.onnx",
            brightness_classifier_qdq(),
        ),
        ("window_detector.onnx", window_detector()),
        ("brightness_segmenter.onnx", brightness_segmenter()),
        ("cell_means.onnx", cell_means()),
        ("good_a.pgm", parts(18, 228, None)),
        ("good_b.pgm", parts(20, 230, None)),
        ("good_c.pgm", parts(22, 232, None)),
        ("defect.pgm", parts(20, 230, Some((96, 16, 150)))),
        ("parts.pgm", parts_image()),
        ("keypoint_heatmaps.onnx", keypoint_heatmaps()),
        ("point_segmenter.onnx", point_segmenter()),
        ("marks_tilted.pgm", marks(&[(3, 8), (11, 2)])),
        ("marks_level.pgm", marks(&[(2, 6), (10, 6)])),
        ("marks_one.pgm", marks(&[(3, 8)])),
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
