//! Writes the ONNX models the examples use (`examples/onnx-inference`),
//! deterministically, from `ov_onnx::fixtures`:
//!
//! ```sh
//! cargo run -p ov-onnx --example make_fixtures
//! ```
//!
//! The test `committed_models_are_the_generated_ones` checks the files
//! in the repository are these bytes.

#![allow(clippy::unwrap_used, clippy::print_stdout)]

use std::path::Path;

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/onnx-inference");
    std::fs::create_dir_all(&dir).unwrap();
    for (name, bytes) in ov_onnx::fixtures::example_files() {
        std::fs::write(dir.join(name), &bytes).unwrap();
        println!("{name}: {} bytes", bytes.len());
    }
}
