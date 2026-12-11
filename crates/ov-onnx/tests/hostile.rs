//! Malformed models against the real ONNX Runtime (`--features runtime`):
//! truncations and byte corruptions of a valid model are refused with a
//! structured error or, when the corruption leaves a valid model, run; the
//! process never panics. Deterministic (a fixed generator). In-process
//! native inference is not an isolation boundary: this checks the
//! failures OpenVision can see, not that ONNX Runtime is safe against
//! every hostile file (docs/security-review.md).
#![cfg(feature = "runtime")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::Path;

use ov_core::{CancellationToken, HostData, InferenceBackend, SessionOptions, Tensor};
use ov_onnx::backend::OnnxBackend;
use ov_onnx::fixtures;

fn options() -> SessionOptions {
    SessionOptions {
        device: "cpu".into(),
        threads: 1,
        extra: BTreeMap::new(),
    }
}

/// xorshift64*: a fixed sequence, no dependency.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

/// What one malformed model did: refused (with its code), or ran.
fn attempt(dir: &Path, n: usize, bytes: &[u8]) -> Result<(), String> {
    let path = dir.join(format!("m{n}.onnx"));
    std::fs::write(&path, bytes).unwrap();
    let model = ov_ai::read_model(&path, "onnx", &ov_core::InferenceBackends::default())
        .map_err(|e| e.code.to_string())?;
    let backend = OnnxBackend;
    let mut session = backend
        .prepare(&model, &options())
        .map_err(|e| e.code.to_string())?;
    let inputs: BTreeMap<String, Tensor> = session
        .schema()
        .inputs
        .iter()
        .map(|i| {
            let t = Tensor::from_host(&[1, 1, 8, 8], HostData::from(vec![0.5f32; 64])).unwrap();
            (i.name.clone(), t)
        })
        .collect();
    session
        .run(&inputs, &CancellationToken::new())
        .map(|_| ())
        .map_err(|e| e.code.to_string())
}

#[test]
fn malformed_models_are_refused_with_a_code_and_never_panic() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("ov-onnx-hostile");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let valid = fixtures::brightness_classifier();
    let mut codes: BTreeMap<String, usize> = BTreeMap::new();
    let mut ran = 0;
    let mut n = 0;
    let mut record = |r: Result<(), String>| match r {
        Ok(()) => ran += 1,
        Err(code) => *codes.entry(code).or_default() += 1,
    };
    // Every truncation point of the first 64 bytes, then every 7th.
    for cut in (0..valid.len()).filter(|&c| c < 64 || c % 7 == 0) {
        n += 1;
        record(attempt(&dir, n, &valid[..cut]));
    }
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for _ in 0..300 {
        let mut bytes = valid.clone();
        for _ in 0..1 + rng.next() % 4 {
            let at = (rng.next() % bytes.len() as u64) as usize;
            bytes[at] = (rng.next() & 0xff) as u8;
        }
        n += 1;
        record(attempt(&dir, n, &bytes));
    }
    // Random bytes of a few sizes, and a valid header followed by junk.
    for size in [0usize, 1, 16, 4096] {
        let junk: Vec<u8> = (0..size).map(|_| (rng.next() & 0xff) as u8).collect();
        n += 1;
        record(attempt(&dir, n, &junk));
    }
    eprintln!("{n} malformed models: {ran} still valid and ran, refused by code {codes:?}");
    let allowed = [
        "invalid-model",
        "unsupported-model",
        "unsupported-operator",
        "inference-failed",
        "backend-error",
        "external-data-refused",
        "model-unreadable",
        "shape-mismatch",
    ];
    for code in codes.keys() {
        assert!(allowed.contains(&code.as_str()), "unexpected code {code}");
    }
    assert!(
        codes.values().sum::<usize>() > n / 2,
        "most malformed models are refused"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
