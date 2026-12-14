//! `ov plan`, `ov profile`, `ov bench --record`, `ov bench-compare`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn ov(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ov"))
        .args(args)
        .output()
        .unwrap()
}

fn json(output: &Output) -> serde_json::Value {
    serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&output.stderr)))
}

fn example(path: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    root.join(path).to_str().unwrap().to_owned()
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("ov-performance-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

const WORKFLOW: &str = "foreground-ratio/foreground_ratio.ovflow.json";

#[test]
fn a_plan_is_shown_without_inputs() {
    let output = ov(&["plan", &example(WORKFLOW), "--json"]);
    assert!(output.status.success());
    let plan = json(&output);
    assert_eq!(plan["schema"], "openvision.plan");
    assert_eq!(plan["steps"].as_array().unwrap().len(), 7);
    assert_eq!(plan["steps"][0]["capabilities"]["reads_files"], true);
    assert_eq!(plan["identity"].as_str().unwrap().len(), 32);
}

#[test]
fn a_profile_says_where_the_time_went_and_writes_a_trace() {
    let folder = folder("profile");
    let trace = folder.join("run.trace.json");
    let args = [
        "profile",
        &example(WORKFLOW),
        "-i",
        "image_path=sample.ppm",
        "--trace-file",
        trace.to_str().unwrap(),
        "--json",
    ];
    let output = ov(&args);
    assert!(output.status.success());
    let profile = json(&output);
    assert_eq!(profile["nodes"].as_array().unwrap().len(), 7);
    assert!(profile["total_ns"].as_u64() >= profile["busy_ns"].as_u64());
    assert!(!profile["critical_path"].as_array().unwrap().is_empty());
    assert!(
        profile["memory"]["images"]["backing_bytes"]
            .as_u64()
            .unwrap()
            > 0
    );
    let events: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&trace).unwrap()).unwrap();
    assert!(events["traceEvents"].as_array().unwrap().len() >= 7);
    // A file that is there is not replaced.
    let again = ov(&args);
    assert_eq!(again.status.code(), Some(2));
    assert_eq!(json(&again)["error"]["code"], "resource-exists");
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn records_are_numbered_and_say_when_they_cannot_be_compared() {
    let folder = folder("records");
    let directory = folder.to_str().unwrap();
    let workflow = example(WORKFLOW);
    let bench = |threads: &str| {
        let output = ov(&[
            "bench",
            &workflow,
            "-i",
            "image_path=sample.ppm",
            "--iterations",
            "12",
            "--warmup",
            "1",
            "--threads",
            threads,
            "--record",
            directory,
            "--label",
            "a change",
            "--json",
        ]);
        assert!(output.status.success());
        assert_eq!(json(&output)["samples_ns"].as_array().unwrap().len(), 12);
    };
    bench("1");
    bench("2");
    let file = |name: &str| folder.join(name).to_str().unwrap().to_owned();
    let (one, two) = (file("b0001.json"), file("b0002.json"));
    let same = json(&ov(&["bench-compare", &one, &one, "--json"]));
    assert_eq!(same["verdict"], "no_difference_shown");
    assert_eq!(same["warnings"].as_array().unwrap().len(), 0);
    let other = json(&ov(&["bench-compare", &one, &two, "--json"]));
    assert_eq!(other["warnings"][0]["what"], "method");
    assert_eq!(other["warnings"].as_array().unwrap().len(), 1);
    // A record holds no path of this computer.
    let text = std::fs::read_to_string(&one).unwrap();
    assert!(!text.contains("foreground_ratio.ovflow") && !text.contains("sample.ppm"));

    // Twice as long at every run is slower: exit code 1.
    let mut record: serde_json::Value = serde_json::from_str(&text).unwrap();
    for time in record["total_ns"].as_array_mut().unwrap() {
        *time = (time.as_u64().unwrap() * 20).into();
    }
    std::fs::write(&two, record.to_string()).unwrap();
    let slower = ov(&["bench-compare", &one, &two, "--json"]);
    assert_eq!(slower.status.code(), Some(1));
    assert_eq!(json(&slower)["verdict"], "slower");
    let not_one = ov(&["bench-compare", &one, &workflow, "--json"]);
    assert_eq!(not_one.status.code(), Some(2));
    assert_eq!(json(&not_one)["error"]["code"], "not-a-benchmark-record");
    std::fs::remove_dir_all(folder).unwrap();
}
