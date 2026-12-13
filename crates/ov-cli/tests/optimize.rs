//! A search from the command line: from the settings a workflow has to a
//! patch applied with `ov patch` and a final test on locked samples.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../ov-optimize/tests/common/mod.rs"]
mod common;

use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

fn ov(args: &[&str]) -> (i32, Value) {
    let done = Command::new(env!("CARGO_BIN_EXE_ov"))
        .args(args)
        .arg("--json")
        .env("OV_AUTHOR", "Ada")
        .output()
        .unwrap();
    let text = String::from_utf8(done.stdout).unwrap();
    let answer = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{args:?}: {e}\n{text}"));
    (done.status.code().unwrap(), answer)
}

fn path(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

#[test]
fn a_workflow_is_improved_and_proven_from_the_command_line() {
    let root = common::folder();
    let data = path(common::plates(&root.0).root());
    let workflow = common::workflow(&root.0);
    let before = std::fs::read(&workflow).unwrap();

    let (code, all) = ov(&["optimize", "strategies"]);
    let ids: Vec<&str> = (all["answer"].as_array().unwrap().iter())
        .filter_map(|s| s["id"].as_str())
        .collect();
    assert!(code == 0 && ids.contains(&"openvision.search.bayesian"));
    assert!(ids.contains(&"example.search.bisect"), "{ids:?}");
    let (_, found) = ov(&["optimize", "parameters", &path(&workflow)]);
    let names: Vec<&str> = (found["answer"].as_array().unwrap().iter())
        .filter_map(|s| s["name"].as_str())
        .collect();
    assert!(
        names.contains(&"level") && names.contains(&"blobs: Max Count"),
        "{names:?}"
    );

    let asked = root.0.join("search.json");
    std::fs::write(&asked, common::asked(&workflow).to_string()).unwrap();
    let definition = format!("@{}", path(&asked));
    let (code, analysis) = ov(&["optimize", "run", &data, &definition]);
    assert_eq!(code, 0, "{analysis}");
    assert_eq!(analysis["schema"], "openvision.optimization.analyze");
    assert_eq!(analysis["trials"]["completed"], 16);
    let best = analysis["best"][0]["trial"].to_string();

    let (_, page) = ov(&[
        "optimize", "trials", &data, "o0001", "--usable", "--limit", "2",
    ]);
    assert_eq!(page["trials"].as_array().unwrap().len(), 2);
    let (_, one) = ov(&["optimize", "trials", &data, "o0001", &best]);
    assert!(
        one["summary"]["levels"][0]["metrics"]
            .as_array()
            .unwrap()
            .len()
            > 5
    );
    let (code, _) = ov(&["optimize", "compare", &data, "o0001", "1", &best]);
    assert_eq!(code, 0);

    let test = r#"{"is":"partition","partition":"test"}"#;
    let last = [
        "optimize", "evaluate", &data, "o0001", &best, "--where", test,
    ];
    let (code, refused) = ov(&last);
    assert_eq!(
        (code, &refused["error"]["code"]),
        (2, &json!("trial-not-chosen"))
    );
    let patch = path(&root.0.join("patch.json"));
    let choose = [
        "optimize", "select", &data, "o0001", &best, "no dust", "--patch", &patch,
    ];
    let (code, chosen) = ov(&choose);
    assert_eq!(
        (code, &chosen["selection"]["by"]["name"]),
        (0, &json!("Ada"))
    );
    assert_eq!(std::fs::read(&workflow).unwrap(), before);
    let (code, proven) = ov(&last);
    assert_eq!(code, 0, "{proven}");
    assert_eq!(proven["record"]["samples"], common::TEST);

    let (code, done) = ov(&["patch", &path(&workflow), &patch]);
    assert_eq!(code, 0, "{done}");
    assert_ne!(std::fs::read(&workflow).unwrap(), before);
    // The search was for the workflow as it was.
    let (code, _) = ov(&["optimize", "extend", &data, "o0001", "--trials", "2"]);
    assert_eq!(code, 0);
    let (code, refused) = ov(&["optimize", "run", &data, "o0001"]);
    assert_eq!(
        (code, &refused["error"]["code"]),
        (2, &json!("optimization-changed"))
    );
}

/// Nothing a program is asked to do makes the locked samples searchable.
#[test]
fn a_locked_partition_is_refused_whoever_asks() {
    let root = common::folder();
    let data = path(common::plates(&root.0).root());
    let mut asked = common::asked(&common::workflow(&root.0));
    asked["evaluation"]["query"]["condition"]["partition"] = json!("test");
    let request = json!({"op": "create", "definition": asked, "run": true}).to_string();
    for args in [
        vec!["optimize", "create", &data, &asked.to_string()],
        vec!["optimize", "do", &data, &request],
        vec!["optimize", "do", &data, &request, "--agent"],
    ] {
        let (code, refused) = ov(&args);
        assert_eq!(
            (code, &refused["error"]["code"]),
            (2, &json!("partition-locked"))
        );
    }
    let delete = r#"{"op":"delete","optimization":"o0001"}"#;
    let (_, refused) = ov(&["optimize", "do", &data, delete, "--agent"]);
    assert_eq!(refused["error"]["code"], "person-required");
}

#[test]
fn a_search_is_a_task_other_programs_see_and_can_stop() {
    let root = common::folder();
    let data = path(common::plates(&root.0).root());
    let workflow = common::workflow(&root.0);
    let mut asked = common::asked(&workflow);
    // Longer than this test looks at it.
    asked["budget"]["trials"] = 5000.into();
    asked["search"] = json!({"strategy": "openvision.search.random"});
    let definition = root.0.join("search.json");
    std::fs::write(&definition, asked.to_string()).unwrap();
    let definition = format!("@{}", path(&definition));
    let (code, made) = ov(&["optimize", "create", &data, &definition]);
    assert_eq!(code, 0, "{made}");

    let mut search = Command::new(env!("CARGO_BIN_EXE_ov"))
        .args(["optimize", "run", &data, "o0001", "--json"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut task = Value::Null;
    for _ in 0..200 {
        let (_, list) = ov(&["tasks", "list", &data, "--status", "running"]);
        task = list["tasks"][0].clone();
        if task["progress"]["done"].as_u64() > Some(0) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(task["kind"], "optimization.run", "{task}");
    assert_eq!(task["result"]["optimization"], "o0001");
    let id = task["id"].as_str().unwrap();
    let (code, asked) = ov(&["tasks", "cancel", &data, id]);
    assert_eq!(code, 0, "{asked}");
    search.wait().unwrap();
    let (_, over) = ov(&["tasks", "show", &data, id]);
    assert_eq!(over["status"], "cancelled", "{over}");
    // What it had done stays, and it can go on.
    let (_, kept) = ov(&["optimize", "show", &data, "o0001"]);
    assert!(kept["done"].as_u64().unwrap() > 0, "{kept}");
}
