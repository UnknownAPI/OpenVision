//! The generated files are what the generator makes of the checked-in
//! specifications. `OV_UPDATE_GENERATED=1` writes them instead of checking.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../tools/codegen.rs"]
mod codegen;

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read_json(path: &Path) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn compare_or_write(path: &Path, expected: &str, stale: &mut Vec<String>) {
    // Line endings as checked out on Windows do not count.
    let actual = std::fs::read_to_string(path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    if actual == expected {
        return;
    }
    if std::env::var_os("OV_UPDATE_GENERATED").is_some() {
        std::fs::write(path, expected).unwrap();
    } else {
        stale.push(path.display().to_string());
    }
}

#[test]
fn generated_files_match_the_specifications() {
    let root = root();
    let specs: codegen::Specs =
        serde_json::from_str(&std::fs::read_to_string(root.join("nodes.json")).unwrap()).unwrap();
    let coverage = read_json(&root.join("coverage.json"));
    let version = coverage["opencv"].as_str().unwrap();
    let inventory = read_json(&root.join(format!("inventory/opencv-{version}.json")));
    codegen::check(&specs, &inventory).unwrap();
    let mut stale = Vec::new();
    compare_or_write(
        &root.join("src/generated.rs"),
        &codegen::generate_rust(&specs, &coverage).unwrap(),
        &mut stale,
    );
    compare_or_write(
        &root.join("tests/generated_nodes/cases.rs"),
        &codegen::generate_tests(&specs).unwrap(),
        &mut stale,
    );
    let (report, markdown) = codegen::generate_report(&specs, &coverage, &inventory).unwrap();
    compare_or_write(
        &root.join("coverage-report.json"),
        &(serde_json::to_string_pretty(&report).unwrap() + "\n"),
        &mut stale,
    );
    compare_or_write(
        &root.join("../../docs/opencv-coverage.md"),
        &markdown,
        &mut stale,
    );
    assert!(
        stale.is_empty(),
        "stale generated files {stale:?}: OV_UPDATE_GENERATED=1 cargo test -p ov-opencv --test generation"
    );
}

/// Generating twice gives the same text (no maps in hash order, no time).
#[test]
fn generation_is_deterministic() {
    let root = root();
    let text = std::fs::read_to_string(root.join("nodes.json")).unwrap();
    let coverage = read_json(&root.join("coverage.json"));
    let a: codegen::Specs = serde_json::from_str(&text).unwrap();
    let b: codegen::Specs = serde_json::from_str(&text).unwrap();
    assert_eq!(
        codegen::generate_rust(&a, &coverage).unwrap(),
        codegen::generate_rust(&b, &coverage).unwrap()
    );
    assert_eq!(
        codegen::generate_tests(&a).unwrap(),
        codegen::generate_tests(&b).unwrap()
    );
}

/// A specification the generator cannot vouch for is refused, not generated.
#[test]
fn unchecked_specifications_are_refused() {
    let root = root();
    let coverage = read_json(&root.join("coverage.json"));
    let inventory = read_json(&root.join(format!(
        "inventory/opencv-{}.json",
        coverage["opencv"].as_str().unwrap()
    )));
    let text = std::fs::read_to_string(root.join("nodes.json")).unwrap();
    // Changes the first node (Gaussian blur) and returns the refusal.
    let broken = |change: &dyn Fn(&mut serde_json::Value)| {
        let mut specs: serde_json::Value = serde_json::from_str(&text).unwrap();
        let node = &mut specs["nodes"][0];
        assert_eq!(node["id"], "opencv.imgproc.gaussian_blur");
        change(node);
        let specs: codegen::Specs = serde_json::from_value(specs).unwrap();
        codegen::check(&specs, &inventory).unwrap_err()
    };
    // A binding the inventory does not have.
    assert!(broken(&|n| n["binding"] = "gaussian_blurr".into()).contains("not bound"));
    // An even default of an odd parameter.
    assert!(broken(&|n| n["params"][0]["default"] = 4.into()).contains("not allowed"));
    // A default outside the range.
    assert!(broken(&|n| n["params"][1]["default"] = (-1.0).into()).contains("out of range"));
    // A call that names an unknown parameter.
    assert!(
        broken(&|n| n["call"] = "imgproc::gaussian_blur(src, &mut dst, {sigma_y})".into())
            .contains("not a parameter")
    );
    // An unknown pixel format.
    assert!(broken(&|n| n["formats"][0] = "bgr8".into()).contains("not a pixel format"));
}
