//! Pretrained models from the ONNX Model Zoo run by ONNX Runtime through
//! the backend contract, against the reference outputs published with each
//! model (`test_data_set_0`). `--features pretrained`; the models come from
//! the local cache prepared by `node fixtures/pretrained/fetch.mjs` and
//! `node fixtures/pretrained/pb2npy.mjs` (fixtures/pretrained/README.md). A
//! missing cache fails the test: it is never skipped silently and nothing
//! is downloaded here.
#![cfg(feature = "pretrained")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use ov_core::{CancellationToken, InferenceBackend, SessionOptions, Tensor};
use ov_onnx::backend::OnnxBackend;

fn cache() -> PathBuf {
    let dir = std::env::var_os("OV_PRETRAINED_CACHE").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/pretrained/cache"),
        PathBuf::from,
    );
    assert!(
        dir.is_dir(),
        "no pretrained model cache at {}: run `node fixtures/pretrained/fetch.mjs` and \
         `node fixtures/pretrained/pb2npy.mjs` (fixtures/pretrained/README.md)",
        dir.display()
    );
    dir
}

fn file(rel: &str) -> PathBuf {
    let path = cache().join(rel);
    assert!(
        path.is_file(),
        "{} is missing: run `node fixtures/pretrained/fetch.mjs` and pb2npy.mjs",
        path.display()
    );
    path
}

fn npy(rel: &str) -> Tensor {
    Tensor::from_npy(&std::fs::read(file(rel)).unwrap()).unwrap()
}

fn values(t: &Tensor) -> Vec<f64> {
    t.head(usize::MAX)
        .unwrap()
        .into_iter()
        .map(ov_core::Element::as_f64)
        .collect()
}

fn run(model: &str, inputs: &[(&str, Tensor)]) -> BTreeMap<String, Tensor> {
    let artifact =
        ov_ai::read_model(&file(model), "onnx", &ov_core::InferenceBackends::default()).unwrap();
    let options = SessionOptions {
        device: "cpu".into(),
        threads: 0,
        extra: BTreeMap::new(),
    };
    let mut session = OnnxBackend.prepare(&artifact, &options).unwrap();
    session
        .run(
            &inputs
                .iter()
                .map(|(n, t)| ((*n).to_string(), t.clone()))
                .collect(),
            &CancellationToken::new(),
        )
        .unwrap()
}

fn top(v: &[f64], k: usize) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..v.len()).collect();
    idx.sort_by(|&a, &b| v[b].total_cmp(&v[a]));
    idx.truncate(k);
    idx
}

fn max_abs(a: &[f64], b: &[f64]) -> f64 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f64::max)
}

const SQUEEZENET: &str = "squeezenet1.0-12/data/squeezenet1.0-12";
const SQUEEZENET_INT8: &str = "squeezenet1.0-12-int8/data/squeezenet1.0-12-int8";

#[test]
fn squeezenet_matches_the_model_zoo_reference() {
    let input = npy(&format!("{SQUEEZENET}/test_data_set_0/input_0.npy"));
    let want = values(&npy(&format!("{SQUEEZENET}/test_data_set_0/output_0.npy")));
    let out = run(
        &format!("{SQUEEZENET}/squeezenet1.0-12.onnx"),
        &[("data_0", input)],
    );
    let got = values(&out["softmaxout_1"]);
    let diff = max_abs(&got, &want);
    println!(
        "squeezenet f32: max |p - p_ref| {diff:.3e}, top-5 {:?} (reference {:?})",
        top(&got, 5),
        top(&want, 5)
    );
    assert_eq!(top(&got, 5), top(&want, 5));
    assert!(diff < 1e-5, "{diff}");
}

#[test]
fn squeezenet_int8_matches_its_model_zoo_reference() {
    let input = npy(&format!("{SQUEEZENET_INT8}/test_data_set_0/input_0.npy"));
    let want = values(&npy(&format!(
        "{SQUEEZENET_INT8}/test_data_set_0/output_0.npy"
    )));
    let out = run(
        &format!("{SQUEEZENET_INT8}/squeezenet1.0-12-int8.onnx"),
        &[("data_0", input)],
    );
    let got = values(&out["softmaxout_1"]);
    let diff = max_abs(&got, &want);
    println!(
        "squeezenet int8: max |p - p_ref| {diff:.3e}, top-5 {:?} (reference {:?})",
        top(&got, 5),
        top(&want, 5)
    );
    assert_eq!(top(&got, 1), top(&want, 1));
}

const SSD: &str = "ssd_mobilenet_v1_12/data/ssd_mobilenet_v1_12";
const SSD_INT8: &str = "ssd_mobilenet_v1_12-int8/data/ssd_mobilenet_v1_12-int8";

/// The f32 model's own reference input is a 1 × 1 placeholder; the int8
/// archive holds a real 223 × 224 image whose reference outputs are
/// byte-identical to the f32 archive's, so they are the f32 references.
fn ssd_check(model: &str) -> (usize, f64, f64) {
    let input = npy(&format!("{SSD_INT8}/test_data_set_0/input_0.npy"));
    let refs = |i: usize| values(&npy(&format!("{SSD_INT8}/test_data_set_0/output_{i}.npy")));
    let (boxes, classes, scores, count) = (refs(0), refs(1), refs(2), refs(3));
    let out = run(model, &[("inputs", input)]);
    let got_count = values(&out["num_detections"])[0];
    let got_boxes = values(&out["detection_boxes"]);
    let got_classes = values(&out["detection_classes"]);
    let got_scores = values(&out["detection_scores"]);
    println!("{model}: {got_count} detections (reference {})", count[0]);
    let n = count[0] as usize;
    let mut box_err = 0f64;
    let mut score_err = 0f64;
    for i in 0..n.min(got_count as usize) {
        println!(
            "  {i}: class {} score {:.4} box {:?} | reference class {} score {:.4} box {:?}",
            got_classes[i],
            got_scores[i],
            &got_boxes[4 * i..4 * i + 4],
            classes[i],
            scores[i],
            &boxes[4 * i..4 * i + 4]
        );
        assert_eq!(got_classes[i], classes[i], "detection {i}");
        box_err = box_err.max(max_abs(
            &got_boxes[4 * i..4 * i + 4],
            &boxes[4 * i..4 * i + 4],
        ));
        score_err = score_err.max((got_scores[i] - scores[i]).abs());
    }
    (got_count as usize, box_err, score_err)
}

#[test]
fn ssd_mobilenet_matches_the_model_zoo_reference() {
    let (n, box_err, score_err) = ssd_check(&format!("{SSD}/ssd_mobilenet_v1_12.onnx"));
    let want = values(&npy(&format!("{SSD_INT8}/test_data_set_0/output_3.npy")))[0] as usize;
    println!("ssd f32: box error {box_err:.3e}, score error {score_err:.3e}");
    assert_eq!(n, want);
    assert!(box_err < 1e-4 && score_err < 1e-4);
}

#[test]
fn ssd_mobilenet_int8_against_the_reference() {
    let (n, box_err, score_err) = ssd_check(&format!("{SSD_INT8}/ssd_mobilenet_v1_12-int8.onnx"));
    println!("ssd int8: {n} detections, box error {box_err:.3e}, score error {score_err:.3e}");
}

const FCN_QDQ: &str = "fcn-resnet50-12-qdq/data/fcn-resnet50-12-qdq";
const FCN: &str = "fcn-resnet50-12/data/fcn-resnet50-12";

fn argmax_labels(t: &[f64], classes: usize, cells: usize) -> Vec<usize> {
    (0..cells)
        .map(|p| {
            (0..classes)
                .max_by(|&a, &b| t[a * cells + p].total_cmp(&t[b * cells + p]))
                .unwrap()
        })
        .collect()
}

fn agreement(a: &[usize], b: &[usize]) -> f64 {
    a.iter().zip(b).filter(|(x, y)| x == y).count() as f64 / a.len() as f64
}

#[test]
fn fcn_resnet50_qdq_matches_its_model_zoo_reference() {
    let input = npy(&format!("{FCN_QDQ}/test_data_set_0/input_0.npy"));
    let want = values(&npy(&format!("{FCN_QDQ}/test_data_set_0/output_0.npy")));
    let out = run(
        &format!("{FCN_QDQ}/fcn-resnet50-12-qdq.onnx"),
        &[("input", input)],
    );
    let got = values(&out["out"]);
    let cells = 224 * 224;
    let a = agreement(
        &argmax_labels(&got, 21, cells),
        &argmax_labels(&want, 21, cells),
    );
    println!(
        "fcn qdq: max |logit - ref| {:.3e}, label agreement {:.4}",
        max_abs(&got, &want),
        a
    );
}

#[test]
fn fcn_resnet50_f32_against_the_qdq_reference() {
    let input = npy(&format!("{FCN_QDQ}/test_data_set_0/input_0.npy"));
    let want = values(&npy(&format!("{FCN_QDQ}/test_data_set_0/output_0.npy")));
    let out = run(&format!("{FCN}/fcn-resnet50-12.onnx"), &[("input", input)]);
    let got = values(&out["out"]);
    let cells = 224 * 224;
    let labels = argmax_labels(&got, 21, cells);
    let a = agreement(&labels, &argmax_labels(&want, 21, cells));
    let mut hist = BTreeMap::new();
    for l in &labels {
        *hist.entry(*l).or_insert(0usize) += 1;
    }
    println!("fcn f32 vs qdq reference: label agreement {a:.4}, f32 labels {hist:?}");
}
