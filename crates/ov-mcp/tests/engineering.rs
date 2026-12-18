//! The engineering operations of M9.5 phase 1b (ADR 0092) through
//! `AgentService::call`: batch discovery, edit command schemas and
//! refusals that say where a request is wrong.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use ov_mcp::{AgentService, Config, Permission, ToolError};
use serde_json::{Value, json};

fn workspace(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ov-mcp-eng-{name}"));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

fn service(root: &Path, profile: Permission) -> AgentService {
    let config = Config::new(&[root.to_path_buf()], profile).unwrap();
    AgentService::new(ov_mcp::registry().unwrap(), config)
}

fn call(service: &mut AgentService, tool: &str, args: Value) -> Value {
    match service.call(tool, args, None) {
        Ok(output) => output.json,
        Err(error) => panic!("{tool} failed: {}", error.to_json()),
    }
}

fn fail(service: &mut AgentService, tool: &str, args: Value) -> ToolError {
    match service.call(tool, args, None) {
        Ok(output) => panic!("{tool} succeeded: {}", output.json),
        Err(error) => error,
    }
}

#[test]
fn several_nodes_are_described_in_one_call() {
    let root = workspace("describe");
    let mut s = service(&root, Permission::Read);
    let first: Vec<String> = call(
        &mut s,
        "search_catalog",
        json!({"kind": "nodes", "limit": 3}),
    )["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_owned())
        .collect();
    let mut ids: Vec<Value> = first.iter().map(|i| json!(i)).collect();
    ids.push(json!("std.no.such.node"));
    let out = call(&mut s, "describe", json!({"kind": "node", "ids": ids}));
    let entries = out["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 3);
    for (e, id) in entries.iter().zip(&first) {
        assert_eq!(e["id"], json!(id));
        assert_eq!(e["item"]["definition"]["id"], json!(id), "{e}");
    }
    assert_eq!(out["not_found"], json!(["std.no.such.node"]));
    let e = fail(
        &mut s,
        "describe",
        json!({"kind": "node", "ids": vec!["a"; 21]}),
    );
    assert_eq!(e.code, "invalid-arguments");
}

#[test]
fn nodes_are_found_by_the_types_of_their_ports() {
    let root = workspace("types");
    let mut s = service(&root, Permission::Read);
    let found = call(
        &mut s,
        "search_catalog",
        json!({"kind": "nodes", "input_type": "core.image", "output_type": "core.bool", "limit": 100}),
    );
    let items = found["items"].as_array().unwrap();
    assert!(!items.is_empty(), "{found}");
    let ids: Vec<Value> = items.iter().take(20).map(|i| i["id"].clone()).collect();
    let described = call(&mut s, "describe", json!({"kind": "node", "ids": ids}));
    for e in described["entries"].as_array().unwrap() {
        let d = &e["item"]["definition"];
        let mentions = |ports: &Value, ty: &str| {
            ports.as_array().unwrap().iter().any(|p| {
                let p = p.as_object().unwrap();
                let ty_of = p.get("type").or_else(|| p.get("ty")).unwrap();
                ty_of.to_string().contains(&format!("\"{ty}\""))
            })
        };
        assert!(mentions(&d["inputs"], "core.image"), "{}", d["id"]);
        assert!(mentions(&d["outputs"], "core.bool"), "{}", d["id"]);
    }
    let all = call(
        &mut s,
        "search_catalog",
        json!({"kind": "nodes", "limit": 1}),
    );
    assert!(found["total"].as_u64().unwrap() < all["total"].as_u64().unwrap());
    let e = fail(
        &mut s,
        "search_catalog",
        json!({"kind": "types", "input_type": "core.image"}),
    );
    assert_eq!(e.code, "invalid-arguments");
}

#[test]
fn edit_commands_have_schemas_and_a_wrong_shape_is_explained() {
    let root = workspace("edit");
    let mut s = service(&root, Permission::Edit);
    let list = call(&mut s, "describe", json!({"kind": "edit_command"}));
    let commands = list["commands"].as_array().unwrap();
    assert!(
        commands.contains(&json!("add_node")) && commands.contains(&json!("connect")),
        "{list}"
    );
    let add = call(
        &mut s,
        "describe",
        json!({"kind": "edit_command", "id": "add_node"}),
    );
    assert_eq!(
        add["item"]["schema"]["properties"]["op"]["const"],
        "add_node"
    );
    assert!(
        add["item"]["schema"]["required"]
            .as_array()
            .unwrap()
            .contains(&json!("node_type")),
        "{add}"
    );

    let doc = call(&mut s, "new_workflow", json!({"name": "probe"}))["document"]
        .as_str()
        .unwrap()
        .to_owned();
    // The baseline's stage 11 mistake: a command without `op`.
    let e = fail(
        &mut s,
        "edit_workflow",
        json!({"document": doc, "dry_run": true, "operations": [{"id": "blobs", "node_type": "std.segment.blobs"}]}),
    );
    let problems = e.details.as_ref().unwrap()["problems"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(problems[0]["path"], "/operations/0/op", "{}", e.to_json());
    assert_eq!(problems[0]["problem"], "missing");
    assert!(e.message.contains("/operations/0/op"));
    // A command that refers to an earlier one by `$ref` is not a problem.
    let fine = call(
        &mut s,
        "edit_workflow",
        json!({"document": doc, "dry_run": true, "operations": [
            {"op": "add_node", "ref": "a", "node_type": "std.image.load"},
            {"op": "remove_nodes", "nodes": [{"$ref": "a"}]}
        ]}),
    );
    assert!(fine["outcome"].is_object(), "{fine}");
}

fn declared(s: &AgentService) -> usize {
    s.tools()
        .iter()
        .map(|t| t.name.len() + t.description.len() + t.input_schema.to_string().len())
        .sum()
}

#[test]
fn the_listing_grows_as_needed_and_nothing_is_hidden_for_good() {
    let root = workspace("progressive");
    let mut config = Config::new(std::slice::from_ref(&root), Permission::Write).unwrap();
    config.allow_training = true;
    let full = AgentService::new(ov_mcp::registry().unwrap(), config.clone());
    config.progressive_tools = true;
    let mut s = AgentService::new(ov_mcp::registry().unwrap(), config);
    let (all, core) = (declared(&full), declared(&s));
    let names: Vec<String> = s.tools().into_iter().map(|t| t.name).collect();
    assert!(names.contains(&"capabilities".to_owned()) && names.contains(&"use_tools".to_owned()));
    assert!(!names.contains(&"data_ask".to_owned()));
    // The declarations a client receives first: at most a fifth of all.
    assert!(core * 5 < all, "core {core} bytes of {all}");

    let caps = call(&mut s, "capabilities", json!({}));
    let groups = caps["groups"].as_array().unwrap();
    assert!(
        groups
            .iter()
            .any(|g| g["group"] == "datasets" && g["listed"] == false),
        "{caps}"
    );
    assert!(caps["optional_components"]["opencv"].is_string());
    assert!(
        caps["training_backends"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["id"] == "example.training"),
        "{caps}"
    );

    // A tool that is not listed is still callable.
    call(&mut s, "data_operations", json!({"op": "page"}));
    let used = call(&mut s, "use_tools", json!({"groups": ["datasets"]}));
    assert!(
        used["tools"]
            .as_array()
            .unwrap()
            .contains(&json!("data_ask")),
        "{used}"
    );
    assert!(s.tools().iter().any(|t| t.name == "data_ask"));
    let e = fail(&mut s, "use_tools", json!({"groups": ["teleportation"]}));
    assert_eq!(e.code, "not-found");

    // Permissions still decide: a read profile lists what it withholds.
    let mut r = service(&root, Permission::Read);
    let caps = call(&mut r, "capabilities", json!({}));
    let withheld = caps["withheld_by_permissions"].as_array().unwrap();
    assert!(
        withheld
            .iter()
            .any(|w| w["tool"] == "edit_workflow" && w["needs"] == "edit"),
        "{caps}"
    );
    let e = fail(
        &mut r,
        "edit_workflow",
        json!({"document": "d1", "operations": []}),
    );
    assert_ne!(e.code, "unknown-tool");
}

#[test]
fn a_text_file_is_read_in_bounded_pieces_and_only_inside_the_roots() {
    let root = workspace("text");
    let lines: Vec<String> = (0..1000)
        .map(|i| format!("{i},image_{i}.png,normal"))
        .collect();
    std::fs::write(root.join("labels.csv"), lines.join("\n")).unwrap();
    std::fs::write(root.join("model.onnx"), b"\x08\x01").unwrap();
    let mut s = service(&root, Permission::Read);
    let first = call(&mut s, "read_text", json!({"path": "labels.csv"}));
    assert_eq!(
        (
            first["lines"].as_u64(),
            first["total_lines"].as_u64(),
            first["next_line"].as_u64()
        ),
        (Some(100), Some(1000), Some(100))
    );
    assert!(first["text"].as_str().unwrap().starts_with("0,image_0.png"));
    assert!(first["untrusted"].is_string());
    let last = call(
        &mut s,
        "read_text",
        json!({"path": "labels.csv", "line": 990, "lines": 500}),
    );
    assert_eq!(
        (last["lines"].as_u64(), last["next_line"].clone()),
        (Some(10), Value::Null)
    );
    assert_eq!(
        fail(&mut s, "read_text", json!({"path": "model.onnx"})).code,
        "invalid-arguments"
    );
    let outside = fail(&mut s, "read_text", json!({"path": "../../Cargo.toml"}));
    assert_ne!(outside.code, "invalid-arguments", "{}", outside.to_json());
}

#[test]
fn a_task_is_bounded_by_the_server_and_reports_what_happened() {
    let root = workspace("task");
    let mut s = service(&root, Permission::Edit);
    // Without a task nothing changes.
    let plain = call(
        &mut s,
        "search_catalog",
        json!({"kind": "nodes", "limit": 1}),
    );
    assert!(plain.get("task_status").is_none());

    let begun = call(
        &mut s,
        "begin_task",
        json!({"goal": "find nodes", "calls": 6, "reserve": 0, "success": ["a node is found"]}),
    );
    assert_eq!(begun["task"], "g1");
    let found = call(
        &mut s,
        "search_catalog",
        json!({"kind": "nodes", "limit": 1}),
    );
    assert_eq!(found["task_status"]["calls_used"], 1);
    assert_eq!(found["task_status"]["calls_left"], 5);

    // The same malformed request: refused twice, then not carried out.
    let wrong = json!({"kind": "nodes", "input_type": "core.image", "query": 5});
    for _ in 0..2 {
        assert_eq!(
            fail(&mut s, "search_catalog", wrong.clone()).code,
            "invalid-arguments"
        );
    }
    let third = fail(&mut s, "search_catalog", wrong.clone());
    assert_eq!(third.code, "repeated-request");
    assert_eq!(
        third.details.as_ref().unwrap()["task_status"]["calls_used"],
        4
    );
    // A changed request is carried out.
    call(
        &mut s,
        "search_catalog",
        json!({"kind": "nodes", "input_type": "core.image", "query": "threshold"}),
    );
    call(&mut s, "describe", json!({"kind": "edit_command"}));
    // Out of calls: only the task's own tools work.
    assert_eq!(
        fail(&mut s, "describe", json!({"kind": "edit_command"})).code,
        "budget-exhausted"
    );
    let status = call(&mut s, "task_status", json!({}));
    assert_eq!(status["budgets"]["calls"]["used"], 6);
    assert_eq!(status["calls"]["errors"]["invalid-arguments"], 2);
    assert_eq!(status["calls"]["errors"]["repeated-request"], 1);
    assert_eq!(status["images_examined"], 0);

    assert_eq!(
        fail(&mut s, "end_task", json!({"outcome": "great"})).code,
        "invalid-arguments"
    );
    let report = call(
        &mut s,
        "end_task",
        json!({"outcome": "achieved", "summary": "found it"}),
    );
    assert_eq!(report["claimed_outcome"], "achieved");
    assert_eq!(report["budgets"]["calls"]["refused_over_budget"], 1);
    assert_eq!(
        report["verified"],
        "no conditions were given, so the server cannot judge the outcome"
    );
    assert_eq!(fail(&mut s, "task_status", json!({})).code, "no-task");
    let after = call(
        &mut s,
        "search_catalog",
        json!({"kind": "nodes", "limit": 1}),
    );
    assert!(after.get("task_status").is_none());
}

#[test]
fn a_portable_schema_is_served_on_request() {
    let root = workspace("portable");
    let mut s = service(&root, Permission::Read);
    for (tool, args) in [
        (
            "describe",
            json!({"kind": "edit_command", "id": "set_binding", "form": "portable"}),
        ),
        ("data_operations", json!({"op": "page", "form": "portable"})),
        (
            "train_operations",
            json!({"op": "create", "form": "portable"}),
        ),
    ] {
        let out = call(&mut s, tool, args);
        let schema = if tool == "describe" {
            &out["item"]["schema"]
        } else {
            &out["operations"][0]["schema"]
        };
        let text = schema.to_string();
        assert!(
            !text.contains("\"$ref\"")
                && !text.contains("\"oneOf\"")
                && !text.contains("\"$defs\""),
            "{tool}: {text:.400}"
        );
        assert!(text.contains("\"properties\""), "{tool}");
        assert!(
            !text.contains("\"properties\":{\"enum\""),
            "{tool}: a property became a keyword"
        );
    }
    let e = fail(
        &mut s,
        "data_operations",
        json!({"op": "page", "form": "small"}),
    );
    assert_eq!(e.code, "invalid-arguments");
}

#[test]
fn an_enumeration_lists_all_its_values_and_portable_schemas_stay_small() {
    let root = workspace("enum");
    std::fs::create_dir_all(root.join("pcb")).unwrap();
    let mut s = service(&root, Permission::Write);
    call(
        &mut s,
        "data_change",
        json!({"dataset": "d", "request": {"op": "create", "name": "x"}}),
    );
    let e = fail(
        &mut s,
        "data_ask",
        json!({"dataset": "d", "request": {"op": "preview_import", "source": "pcb", "duplicates": ""}}),
    );
    let values = e.details.as_ref().unwrap()["problems"][0]["expected"]["one_of"].clone();
    assert_eq!(values, json!(["skip", "merge", "add"]), "{}", e.to_json());
    for (tool, args) in [
        ("data_operations", json!({"op": "page", "form": "portable"})),
        (
            "data_operations",
            json!({"op": "create_study", "form": "portable"}),
        ),
        (
            "describe",
            json!({"kind": "edit_command", "id": "set_binding", "form": "portable"}),
        ),
    ] {
        let size = call(&mut s, tool, args.clone()).to_string().len();
        assert!(size < 80_000, "{args}: {size} bytes");
    }
}

#[test]
fn a_task_is_judged_by_the_project_and_its_next_steps_list_their_tools() {
    let root = workspace("orchestration");
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/guarded-log");
    std::fs::create_dir_all(root.join("guarded-log")).unwrap();
    for entry in std::fs::read_dir(&examples).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_file() {
            std::fs::copy(
                entry.path(),
                root.join("guarded-log").join(entry.file_name()),
            )
            .unwrap();
        }
    }
    let mut config = Config::new(std::slice::from_ref(&root), Permission::Write).unwrap();
    config.progressive_tools = true;
    let mut s = AgentService::new(ov_mcp::registry().unwrap(), config);
    std::fs::create_dir_all(root.join("work")).unwrap();
    let path = "work/log.ovflow.json";
    let begun = call(
        &mut s,
        "begin_task",
        json!({"goal": "a working log inspection", "calls": 30, "plan": ["start from the guarded log"],
               "done_when": [{"kind": "workflow_saved", "path": path}, {"kind": "workflow_executed", "path": path}]}),
    );
    assert!(
        begun["project"]["workflows"]
            .as_array()
            .unwrap()
            .contains(&json!("guarded-log/guarded_log.ovflow.json")),
        "{begun}"
    );
    // No model here: the suggestion is to build, and its tools are listed.
    assert_eq!(begun["next"][0]["tool"], "new_workflow", "{begun}");
    assert!(s.take_listing_changed());
    assert!(s.tools().iter().any(|t| t.name == "new_workflow"));

    let made = call(
        &mut s,
        "new_from_template",
        json!({"template": "guarded-log/guarded_log.ovflow.json", "path": path}),
    );
    assert_eq!(made["task_status"]["done_when"], "1 of 2 met", "{made}");
    assert_eq!(made["task_status"]["next"]["tool"], "data_run", "{made}");
    assert_eq!(made["task_status"]["phase"], "construction", "{made}");
    let doc = call(&mut s, "open_workflow", json!({"path": path}))["document"].clone();
    let ran = call(&mut s, "run_workflow", json!({"document": doc}));
    assert_eq!(ran["task_status"]["done_when"], "2 of 2 met", "{ran}");
    assert_eq!(ran["task_status"]["phase"], "complete", "{ran}");

    // A condition names a partition the project has (none here, so any).
    // A revision needs its reason; the report keeps it.
    assert_eq!(
        fail(&mut s, "revise_plan", json!({"plan": ["other"]})).code,
        "invalid-arguments"
    );
    call(
        &mut s,
        "revise_plan",
        json!({"reason": "the template ran as it is", "plan": [{"step": "start from the guarded log", "status": "done"}]}),
    );
    let report = call(&mut s, "end_task", json!({"outcome": "achieved"}));
    assert_eq!(report["verified"]["outcome_supported"], true, "{report}");
    assert_eq!(
        report["revisions"][0]["reason"],
        "the template ran as it is"
    );
    assert_eq!(
        report["artifacts"]["runs"][0]["completed"], true,
        "{report}"
    );
}
