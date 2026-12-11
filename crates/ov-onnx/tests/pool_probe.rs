//! Characterisation of spatial reductions in ONNX Runtime across graph
//! optimisation levels, thread counts, channel counts and image sizes
//! (M6.5-M). Added to find out exactly which configurations give the wrong
//! GlobalAveragePool mean observed on macOS arm64 (docs/onnxruntime.md,
//! known issues). Expected values are computed here in f64 from the input,
//! independently of ONNX Runtime.
#![cfg(feature = "runtime")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::Path;

use ov_core::{CancellationToken, HostData, InferenceBackend, SessionOptions, Tensor};
use ov_onnx::backend::{OnnxBackend, Optimization};
use ov_onnx::fixtures;

/// A deterministic non-uniform image: channel `c`, pixel `(x, y)`.
fn pixel(c: usize, x: usize, y: usize, w: usize, h: usize) -> f32 {
    // Background 20/255 with a bright square in the lower right quarter and
    // a per-channel offset, so that no single pixel equals the mean.
    let bright = x >= w / 2 && y >= h / 2;
    let v = if bright { 230.0 } else { 20.0 } + (c % 7) as f32 + ((x + 3 * y) % 5) as f32;
    v / 255.0
}

struct Case {
    optimization: &'static str,
    threads: u32,
    channels: usize,
    height: usize,
    width: usize,
}

/// Runs one case; returns the largest error of each output against the
/// value computed here, or the error code when the backend refuses it.
fn run(
    backend: &OnnxBackend,
    model: &ov_core::ModelArtifact,
    case: &Case,
) -> Result<[f64; 3], String> {
    let (c, h, w) = (case.channels, case.height, case.width);
    let mut px = Vec::with_capacity(c * h * w);
    for ch in 0..c {
        for y in 0..h {
            for x in 0..w {
                px.push(pixel(ch, x, y, w, h));
            }
        }
    }
    let mut mean = vec![0f64; c];
    let mut max = vec![f64::MIN; c];
    for ch in 0..c {
        let plane = &px[ch * h * w..(ch + 1) * h * w];
        mean[ch] = plane.iter().map(|&v| f64::from(v)).sum::<f64>() / (h * w) as f64;
        max[ch] = plane.iter().map(|&v| f64::from(v)).fold(f64::MIN, f64::max);
    }
    let options = SessionOptions {
        device: "cpu".into(),
        threads: case.threads,
        extra: BTreeMap::from([("optimization".into(), case.optimization.into())]),
    };
    let mut session = backend.prepare(model, &options).map_err(|e| e.code)?;
    let image = Tensor::from_host(&[1, c, h, w], HostData::from(px)).unwrap();
    let out = session
        .run(
            &BTreeMap::from([("image".into(), image)]),
            &CancellationToken::new(),
        )
        .unwrap();
    let err = |name: &str, want: &[f64]| {
        let got: Vec<f64> = out[name]
            .head(usize::MAX)
            .unwrap()
            .into_iter()
            .map(ov_core::Element::as_f64)
            .collect();
        assert_eq!(got.len(), want.len(), "{name}");
        got.iter()
            .zip(want)
            .map(|(g, w)| (g - w).abs())
            .fold(0.0, f64::max)
    };
    Ok([
        err("global", &mean),
        err("reduced", &mean),
        err("max", &max),
    ])
}

/// Every optimisation level OpenVision can select, with one and with the
/// default number of threads, over channel counts that do and do not fill
/// an NCHWc block and over small and camera-like sizes. All must agree
/// with the f64 reference within f32 accumulation error.
#[test]
fn spatial_reductions_agree_with_the_reference_in_every_configuration() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("ov-onnx-pool-probe");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("pool_probe.onnx");
    std::fs::write(&path, fixtures::pool_probe()).unwrap();
    let model = ov_ai::read_model(&path, "onnx", &ov_core::InferenceBackends::default()).unwrap();
    let backend = OnnxBackend;
    let mut failures = Vec::new();
    let mut table = String::from("optimization threads channels size | global reduced max\n");
    for optimization in Optimization::NAMES {
        for threads in [1u32, 0] {
            for channels in [1usize, 3, 4, 8, 16, 64] {
                for (height, width) in [(1, 1), (7, 7), (8, 8), (96, 128), (224, 224)] {
                    let case = Case {
                        optimization,
                        threads,
                        channels,
                        height,
                        width,
                    };
                    let (line, wrong) = match run(&backend, &model, &case) {
                        Ok([g, r, m]) => (
                            format!(
                                "{optimization:9} {threads} {channels:3} {height}x{width} | {g:.2e} {r:.2e} {m:.2e}"
                            ),
                            // f32 accumulation over up to 50 176 pixels:
                            // errors up to 2e-5 were measured on Windows;
                            // the defect looked for was 0.137 (20/255 for
                            // 55/255).
                            g > 1e-4 || r > 1e-4 || m > 1e-6,
                        ),
                        // A runtime that fails the backend's self-check is
                        // refused as a whole (`runtime-defect`): safe, and
                        // what the policy asks for. Any other refusal is a
                        // failure.
                        Err(code) => (
                            format!(
                                "{optimization:9} {threads} {channels:3} {height}x{width} | refused: {code}"
                            ),
                            code != "runtime-defect",
                        ),
                    };
                    table.push_str(&line);
                    table.push('\n');
                    if wrong {
                        failures.push(line);
                    }
                }
            }
        }
    }
    println!(
        "{} {}\n{table}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    assert!(
        failures.is_empty(),
        "{} configurations disagree with the reference:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Whatever the runtime, a model using GlobalAveragePool either gives the
/// right mean or is refused with `runtime-defect` (the backend's self-check
/// policy): never a wrong value that looks valid. The diagnostics workflow
/// also runs this against the defective runtimes.
#[test]
fn a_global_average_pool_model_is_right_or_refused() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("ov-onnx-pool-policy");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("pool_probe.onnx");
    std::fs::write(&path, fixtures::pool_probe()).unwrap();
    let model = ov_ai::read_model(&path, "onnx", &ov_core::InferenceBackends::default()).unwrap();
    let case = Case {
        optimization: "layout",
        threads: 0,
        channels: 3,
        height: 96,
        width: 128,
    };
    match run(&OnnxBackend, &model, &case) {
        Ok([g, r, m]) => {
            println!("ran: errors {g:.2e} {r:.2e} {m:.2e}");
            assert!(g < 1e-4 && r < 1e-4 && m < 1e-6, "{g} {r} {m}");
        }
        Err(code) => {
            println!("refused: {code}");
            assert_eq!(code, "runtime-defect");
        }
    }
}
