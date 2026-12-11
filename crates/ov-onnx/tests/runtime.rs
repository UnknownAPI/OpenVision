//! ONNX Runtime through the backend contract, with real ONNX Runtime
//! (`--features runtime`, library from `native/onnxruntime/fetch.sh` and
//! `env.sh`). Expected values are worked out by hand in `fixtures.rs`.
#![cfg(feature = "runtime")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ov_core::{
    CancellationToken, Element, HostData, InferenceBackend, ModelArtifact, SessionOptions, Tensor,
};
use ov_onnx::backend::OnnxBackend;
use ov_onnx::fixtures;

fn folder(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ov-onnx-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Writes a model and reads it as `ai.model.load` does.
fn load(dir: &Path, name: &str, bytes: &[u8]) -> ModelArtifact {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    ov_ai::read_model(&path, "onnx", &ov_core::InferenceBackends::default()).unwrap()
}

fn cpu(threads: u32) -> SessionOptions {
    SessionOptions {
        device: "cpu".into(),
        threads,
        extra: BTreeMap::new(),
    }
}

fn values(t: &Tensor) -> Vec<f64> {
    t.head(usize::MAX)
        .unwrap()
        .into_iter()
        .map(Element::as_f64)
        .collect()
}

fn affine_inputs(rows: usize) -> BTreeMap<String, Tensor> {
    let x: Vec<f32> = (1..=rows * 3).map(|v| v as f32).collect();
    BTreeMap::from([
        (
            "x".into(),
            Tensor::from_host(&[rows, 3], HostData::from(x)).unwrap(),
        ),
        (
            "scale".into(),
            Tensor::from_host(&[3], HostData::from(vec![1.0f32, 10.0, 100.0])).unwrap(),
        ),
    ])
}

#[test]
fn onnx_runtime_is_loaded_from_an_explicit_path_and_reports_itself() {
    let backend = OnnxBackend;
    let availability = backend.availability();
    assert!(
        availability.is_available(),
        "{availability:?} (source native/onnxruntime/env.sh)"
    );
    let ov_core::Availability::Available { detail } = availability else {
        unreachable!()
    };
    assert!(detail.contains("ONNX Runtime ≥ 1.24 (commit "), "{detail}");
    let devices = backend.devices();
    assert_eq!(devices[0].id, "cpu");
    assert!(devices[0].available);
    // Besides the CPU, only devices of a plugin OpenVision registered
    // (ADR 0060) are available.
    let plugin = std::env::var_os("OV_ONNXRUNTIME_EP_WEBGPU").is_some();
    assert!(
        devices[1..].iter().all(|d| !d.available
            || (plugin && d.provider.as_deref() == Some("WebGpuExecutionProvider"))),
        "only the CPU and registered plugins are enabled: {devices:?}"
    );
}

#[test]
fn a_real_onnx_graph_gives_the_hand_computed_outputs() {
    let dir = folder("affine");
    let model = load(&dir, "affine_sum.onnx", &fixtures::affine_sum());
    let backend = OnnxBackend;
    let schema = backend.inspect(&model).unwrap();
    assert_eq!(schema.inputs.len(), 2);
    assert_eq!(schema.inputs[0].signature(), "f32 [batch, 3]");
    assert_eq!(schema.outputs[1].signature(), "f32 [batch]");
    assert_eq!(schema.metadata["opset:ai.onnx"], "17");
    let mut session = backend.prepare(&model, &cpu(1)).unwrap();
    let inputs = affine_inputs(2);
    let symbols = session.schema().check_inputs(&inputs).unwrap();
    let out = session.run(&inputs, &CancellationToken::new()).unwrap();
    session.schema().check_outputs(&out, symbols).unwrap();
    assert_eq!(values(&out["y"]), [1.5, 20.5, 300.5, 4.5, 50.5, 600.5]);
    assert_eq!(values(&out["total"]), [322.5, 655.5]);
    // Another batch size on the same session.
    let out = session
        .run(&affine_inputs(1), &CancellationToken::new())
        .unwrap();
    assert_eq!(values(&out["total"]), [322.5 - 0.0]);
    let notes = session.execution().notes;
    assert!(notes[0].starts_with("ONNX Runtime ≥ 1.24"), "{notes:?}");
    assert_eq!(notes[2], "inference 2 of this session");
}

#[test]
fn integer_bool_and_half_precision_tensors_pass_through() {
    let dir = folder("types");
    let backend = OnnxBackend;
    let model = load(&dir, "mixed.onnx", &fixtures::mixed_types());
    let mut session = backend.prepare(&model, &cpu(0)).unwrap();
    let inputs = BTreeMap::from([
        (
            "a".into(),
            Tensor::from_host(&[3], HostData::from(vec![1i64, 2, 3])).unwrap(),
        ),
        (
            "b".into(),
            Tensor::from_host(&[3], HostData::from(vec![10u8, 20, 250])).unwrap(),
        ),
    ]);
    let out = session.run(&inputs, &CancellationToken::new()).unwrap();
    assert_eq!(out["sum"].element(), ov_core::ElementType::I64);
    assert_eq!(values(&out["sum"]), [11.0, 22.0, 253.0]);
    assert_eq!(out["flag"].element(), ov_core::ElementType::Bool);
    assert_eq!(
        out["flag"].head(3).unwrap(),
        [
            Element::Bool(false),
            Element::Bool(true),
            Element::Bool(true)
        ]
    );

    let model = load(&dir, "half.onnx", &fixtures::half_double());
    let mut session = backend.prepare(&model, &cpu(0)).unwrap();
    let x = HostData::F16(std::sync::Arc::new(
        [1.5f32, -0.25]
            .iter()
            .map(|&v| ov_core::tensor::f32_to_f16(v))
            .collect(),
    ));
    let out = session
        .run(
            &BTreeMap::from([("x".into(), Tensor::from_host(&[2], x).unwrap())]),
            &CancellationToken::new(),
        )
        .unwrap();
    assert_eq!(out["y"].element(), ov_core::ElementType::F16);
    assert_eq!(values(&out["y"]), [3.0, -0.5]);
}

#[test]
fn external_data_is_read_only_beside_the_model_and_handed_over_in_memory() {
    let dir = folder("external");
    let (bytes, data) = fixtures::affine_sum_external();
    std::fs::write(dir.join("affine_bias.bin"), &data).unwrap();
    let backend = OnnxBackend;
    let model = load(&dir, "external.onnx", &bytes);
    let mut session = backend.prepare(&model, &cpu(1)).unwrap();
    let out = session
        .run(&affine_inputs(2), &CancellationToken::new())
        .unwrap();
    assert_eq!(values(&out["total"]), [322.5, 655.5]);
    // A model asking for files elsewhere is refused before ONNX Runtime
    // sees it, whatever exists there.
    std::fs::write(dir.parent().unwrap().join("outside.bin"), &data).unwrap();
    for location in [
        "../outside.bin",
        "/etc/passwd",
        "C:\\outside.bin",
        "sub/affine_bias.bin",
    ] {
        let model = load(
            &dir,
            "escape.onnx",
            &fixtures::affine_sum_external_at(location),
        );
        let err = backend.prepare(&model, &cpu(1)).err().unwrap();
        assert_eq!(
            err.code, "external-data-refused",
            "{location}: {}",
            err.message
        );
        let err = backend.inspect(&model).unwrap_err();
        assert_eq!(err.code, "external-data-refused", "{location}");
    }
    // A missing file beside the model is an error too, never a silent zero.
    std::fs::remove_file(dir.join("affine_bias.bin")).unwrap();
    let model = load(&dir, "external.onnx", &bytes);
    assert!(backend.prepare(&model, &cpu(1)).is_err());
}

#[test]
fn unsupported_models_are_refused_with_their_reason() {
    let dir = folder("refused");
    let backend = OnnxBackend;
    let custom = load(&dir, "custom.onnx", &fixtures::custom_operator());
    let err = backend.prepare(&custom, &cpu(1)).err().unwrap();
    assert_eq!(err.code, "unsupported-operator", "{}", err.message);
    let strings = load(&dir, "strings.onnx", &fixtures::string_input());
    let schema = backend.inspect(&strings).unwrap();
    assert_eq!(schema.inputs[0].element, None);
    assert!(
        schema.inputs[0].signature().contains("string"),
        "{}",
        schema.inputs[0].signature()
    );
    let err = backend.prepare(&strings, &cpu(1)).err().unwrap();
    assert_eq!(err.code, "unsupported-model");
    let junk = load(&dir, "junk.onnx", b"definitely not protobuf \xff\xff");
    assert_eq!(
        backend.prepare(&junk, &cpu(1)).err().unwrap().code,
        "invalid-model"
    );
    let mut gpu = cpu(1);
    gpu.device = "cuda:0".into();
    let affine = load(&dir, "affine.onnx", &fixtures::affine_sum());
    assert_eq!(
        backend.prepare(&affine, &gpu).err().unwrap().code,
        "device-unavailable"
    );
}

#[test]
fn a_run_in_progress_is_terminated_when_cancelled() {
    let dir = folder("cancel");
    let backend = OnnxBackend;
    let model = load(&dir, "slow.onnx", &fixtures::slow_products(400));
    let mut session = backend.prepare(&model, &cpu(1)).unwrap();
    let a = Tensor::from_host(&[512, 512], HostData::from(vec![0.001f32; 512 * 512])).unwrap();
    let inputs = BTreeMap::from([("a".into(), a)]);
    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    let canceller = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(150));
        trigger.cancel();
    });
    let started = Instant::now();
    let err = session.run(&inputs, &cancel).err().unwrap();
    let elapsed = started.elapsed();
    canceller.join().unwrap();
    assert_eq!(err.code, "cancelled", "{}", err.message);
    // 400 products of 0.27 GFLOP each take seconds on one thread; the
    // run stopped well before.
    assert!(
        elapsed < Duration::from_secs(3),
        "stopped after {elapsed:?}"
    );
}

#[test]
fn the_constructed_classifier_and_detector_compute_what_their_graphs_say() {
    let dir = folder("tasks");
    let backend = OnnxBackend;
    // Classifier: a uniform image of 0.9 has mean 0.9, logits (6 − 10.8, 0,
    // 10.8 − 6) = (−4.8, 0, 4.8); any size (symbolic height and width).
    let model = load(&dir, "classifier.onnx", &fixtures::brightness_classifier());
    let mut session = backend.prepare(&model, &cpu(1)).unwrap();
    let image = Tensor::from_host(&[1, 1, 6, 8], HostData::from(vec![0.9f32; 48])).unwrap();
    let out = session
        .run(
            &BTreeMap::from([("image".into(), image)]),
            &CancellationToken::new(),
        )
        .unwrap();
    let logits = values(&out["logits"]);
    for (got, want) in logits.iter().zip([-4.8, 0.0, 4.8]) {
        assert!((got - want).abs() < 1e-5, "{logits:?}");
    }
    // Detector: a 16 × 16 square of 1 at (24, 24) in a 64 × 64 image of 0.
    // Window (3, 3) covers it exactly (1); the windows shifted by 8 along
    // one axis cover half (0.5); diagonally a quarter (0.25).
    let model = load(&dir, "detector.onnx", &fixtures::window_detector());
    let mut session = backend.prepare(&model, &cpu(1)).unwrap();
    let mut px = vec![0f32; 64 * 64];
    for y in 24..40 {
        for x in 24..40 {
            px[y * 64 + x] = 1.0;
        }
    }
    let image = Tensor::from_host(&[1, 1, 64, 64], HostData::from(px)).unwrap();
    let out = session
        .run(
            &BTreeMap::from([("image".into(), image)]),
            &CancellationToken::new(),
        )
        .unwrap();
    let scores = values(&out["scores"]);
    assert_eq!(scores.len(), 49);
    assert_eq!(scores[3 * 7 + 3], 1.0);
    assert_eq!(
        (scores[3 * 7 + 2], scores[2 * 7 + 3], scores[4 * 7 + 3]),
        (0.5, 0.5, 0.5)
    );
    assert_eq!(scores[2 * 7 + 2], 0.25);
    assert_eq!(scores[0], 0.0);
    let boxes = values(&out["boxes"]);
    assert_eq!(boxes[24 * 4..25 * 4], [24.0, 24.0, 40.0, 40.0]);
}

#[test]
fn the_constructed_segmenter_computes_logits_per_cell() {
    let dir = folder("segmenter");
    let backend = OnnxBackend;
    let model = load(&dir, "segmenter.onnx", &fixtures::brightness_segmenter());
    let mut session = backend.prepare(&model, &cpu(1)).unwrap();
    // A 4 × 2 image: left 2 × 2 cell all 1 (mean 1), right cell 0, 0, 1, 1
    // (mean 0.5). Logits per cell: (6 − 12m, 0, 12m − 6) = (−6, 0, 6) and
    // (0, 0, 0).
    let image = Tensor::from_host(
        &[1, 1, 2, 4],
        HostData::from(vec![1.0f32, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0]),
    )
    .unwrap();
    let out = session
        .run(
            &BTreeMap::from([("image".into(), image)]),
            &CancellationToken::new(),
        )
        .unwrap();
    assert_eq!(out["logits"].shape(), &[1, 3, 1, 2]);
    let v = values(&out["logits"]);
    let want = [-6.0, 0.0, 0.0, 0.0, 6.0, 0.0];
    for (got, want) in v.iter().zip(want) {
        assert!((got - want).abs() < 1e-5, "{v:?}");
    }
}

/// The mean of a non-uniform image by GlobalAveragePool and by ReduceMean
/// (opset 17: axes as an attribute) against the value worked out by hand.
/// Added after the classifier example gave 20/255 instead of 55/255 for
/// `parts.pgm` on macOS arm64 in CI (run on ba80045), while Linux and
/// Windows gave 55/255. CI on f00d935 showed it: on macOS arm64
/// GlobalAveragePool returned 20/255 (the background) and ReduceMean the
/// right value. The defect is in the official osx-arm64 builds of 1.31.1
/// and 1.32.0 (not 1.30.1, not Linux aarch64): macOS arm64 now pins 1.30.1
/// and the backend refuses models using a pooling operator that fails its
/// self-check (`docs/onnxruntime.md`, known issues). Asserted everywhere.
#[test]
fn image_means_agree_with_the_hand_value_on_a_non_uniform_image() {
    let dir = folder("means");
    let backend = OnnxBackend;
    let model = load(&dir, "means.onnx", &fixtures::mean_two_ways());
    let mut session = backend.prepare(&model, &cpu(1)).unwrap();
    // parts.pgm: 128 × 96, background 20, two 32 × 32 squares of 230:
    // mean (20 · 10240 + 230 · 2048) / 12288 / 255 = 55 / 255.
    let (w, h) = (128usize, 96usize);
    let mut px = vec![20.0f32 / 255.0; w * h];
    for (x0, y0) in [(48usize, 32usize), (0, 64)] {
        for y in y0..y0 + 32 {
            for x in x0..x0 + 32 {
                px[y * w + x] = 230.0 / 255.0;
            }
        }
    }
    let image = Tensor::from_host(&[1, 1, h, w], HostData::from(px)).unwrap();
    let out = session
        .run(
            &BTreeMap::from([("image".into(), image)]),
            &CancellationToken::new(),
        )
        .unwrap();
    let (global, reduced) = (values(&out["global"])[0], values(&out["reduced"])[0]);
    let want = 55.0 / 255.0;
    assert!(
        (reduced - want).abs() < 1e-5,
        "ReduceMean {reduced}, expected {want}"
    );
    assert!(
        (global - want).abs() < 1e-5,
        "GlobalAveragePool {global}, expected {want}"
    );
}

/// A plugin execution provider (ADR 0060), when its library is supplied
/// (`OV_ONNXRUNTIME_EP_WEBGPU`, set by `env.sh` after
/// `fetch-ep.mjs webgpu`) and the machine has a GPU: a session on the GPU
/// runs every node there or is refused; it never runs on the CPU. Skipped
/// (and says so) otherwise.
#[test]
fn a_gpu_session_runs_every_node_on_the_gpu_or_is_refused() {
    if std::env::var_os("OV_ONNXRUNTIME_EP_WEBGPU").is_none() {
        eprintln!("skipped: OV_ONNXRUNTIME_EP_WEBGPU is not set");
        return;
    }
    let backend = OnnxBackend;
    let devices = backend.devices();
    let Some(gpu) = devices.iter().find(|d| d.id == "webgpu:0" && d.available) else {
        eprintln!("skipped: no available webgpu device ({devices:?})");
        return;
    };
    assert_eq!(gpu.provider.as_deref(), Some("WebGpuExecutionProvider"));
    let on = |device: &str| SessionOptions {
        device: device.into(),
        threads: 1,
        extra: BTreeMap::new(),
    };
    // An unknown device is refused, never replaced by the CPU.
    let err = backend
        .prepare(
            &load(&folder("gpu-none"), "a.onnx", &fixtures::affine_sum()),
            &on("webgpu:9"),
        )
        .err()
        .unwrap();
    assert_eq!(err.code, "device-unavailable");
    let dir = folder("gpu");
    let image = Tensor::from_host(
        &[1, 1, 8, 8],
        HostData::from(
            (0..64)
                .map(|v| (v % 13) as f32 / 13.0)
                .collect::<Vec<f32>>(),
        ),
    )
    .unwrap();
    let mut ran = Vec::new();
    for (name, bytes) in [
        (
            "brightness_classifier.onnx",
            fixtures::brightness_classifier(),
        ),
        (
            "brightness_classifier_qdq.onnx",
            fixtures::brightness_classifier_qdq(),
        ),
        ("affine_sum.onnx", fixtures::affine_sum()),
    ] {
        let model = load(&dir, name, &bytes);
        let schema = backend.inspect(&model).unwrap();
        let inputs: BTreeMap<String, Tensor> = if name.starts_with("affine") {
            affine_inputs(2)
        } else {
            BTreeMap::from([(schema.inputs[0].name.clone(), image.clone())])
        };
        match backend.prepare(&model, &on("webgpu:0")) {
            Ok(mut session) => {
                let execution = session.execution();
                assert_eq!(execution.device, "webgpu:0");
                assert_eq!(
                    execution.provider.as_deref(),
                    Some("WebGpuExecutionProvider")
                );
                let gpu_out = session.run(&inputs, &CancellationToken::new()).unwrap();
                let mut cpu_session = backend.prepare(&model, &cpu(1)).unwrap();
                let cpu_out = cpu_session.run(&inputs, &CancellationToken::new()).unwrap();
                for (port, t) in &cpu_out {
                    let (a, b) = (values(t), values(&gpu_out[port]));
                    assert_eq!(a.len(), b.len());
                    for (x, y) in a.iter().zip(&b) {
                        assert!(
                            (x - y).abs() <= 1e-4 * x.abs().max(1.0),
                            "{name} {port}: {x} vs {y}"
                        );
                    }
                }
                ran.push(name);
            }
            Err(e) => assert_eq!(e.code, "device-unsupported-model", "{name}: {e:?}"),
        }
    }
    eprintln!("ran on webgpu:0: {ran:?}");
}
