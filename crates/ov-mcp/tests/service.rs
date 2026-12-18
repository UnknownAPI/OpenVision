//! The tools through `AgentService::call`, the transport-independent
//! service the MCP adapter translates to. Each test works on a copy of the
//! examples in its own directory.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use ov_core::CancellationToken;
use ov_mcp::{AgentService, Config, Permission, ToolError};
use serde_json::{Value, json};

/// A fresh directory holding copies of the example workflows.
fn workspace(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ov-mcp-{name}"));
    let _ = std::fs::remove_dir_all(&root);
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    for example in [
        "fixtured-inspection",
        "guarded-log",
        "foreground-ratio",
        "vision-studio",
        "raster-overlays",
        "inspection-outcomes",
        "multi-component",
        "opencv-edges",
        "industrial-localization",
        "precision-measurement",
        "industrial-inspection",
        "tensors",
        "inference",
        "onnx-inference",
        "extension-decoder",
    ] {
        let to = root.join(example);
        std::fs::create_dir_all(&to).unwrap();
        for entry in std::fs::read_dir(examples.join(example)).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_file() {
                std::fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
            }
        }
    }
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

fn open(service: &mut AgentService, path: &str) -> String {
    let opened = call(service, "open_workflow", json!({"path": path}));
    opened["document"].as_str().unwrap().to_owned()
}

#[test]
fn every_result_carries_its_schema_and_version() {
    let root = workspace("schema");
    let mut s = service(&root, Permission::Run);
    for tool in [
        "server_info",
        "catalog_summary",
        "list_files",
        "list_documents",
    ] {
        let out = call(&mut s, tool, json!({}));
        assert_eq!(out["schema"], format!("openvision.mcp.{tool}"), "{tool}");
        assert_eq!(out["schema_version"], ov_mcp::SCHEMA_VERSION);
    }
    let info = call(&mut s, "server_info", json!({}));
    assert_eq!(info["profile"], "run");
    assert_eq!(info["permissions"], json!(["read", "edit", "run"]));
    // The error document has a stable code and its own schema.
    let error = fail(&mut s, "no_such_tool", json!({})).to_json();
    assert_eq!(error["schema"], "openvision.mcp.error");
    assert_eq!(error["code"], "unknown-tool");
}

#[test]
fn the_catalog_is_searched_filtered_and_paged() {
    let root = workspace("catalog");
    let mut s = service(&root, Permission::Read);
    let summary = call(&mut s, "catalog_summary", json!({}));
    let types = summary["counts"]["types"].as_u64().unwrap() as usize;
    assert!(types > 10);

    // Paging through every type visits each once.
    let mut seen = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let page = call(
            &mut s,
            "search_catalog",
            json!({"kind": "types", "limit": 7, "cursor": cursor}),
        );
        assert_eq!(page["total"].as_u64().unwrap() as usize, types);
        for item in page["items"].as_array().unwrap() {
            seen.push(item["id"].as_str().unwrap().to_owned());
        }
        match page["next_cursor"].as_str() {
            Some(next) => cursor = Some(next.to_owned()),
            None => break,
        }
    }
    let mut unique = seen.clone();
    unique.dedup();
    assert_eq!(seen.len(), types);
    assert_eq!(unique.len(), types);

    // A query ranks matches in the id first; every word must match.
    let found = call(
        &mut s,
        "search_catalog",
        json!({"kind": "nodes", "query": "threshold"}),
    );
    let first = found["items"][0]["id"].as_str().unwrap();
    assert!(first.contains("threshold"), "{first}");
    let none = call(
        &mut s,
        "search_catalog",
        json!({"kind": "nodes", "query": "threshold zzznotaword"}),
    );
    assert_eq!(none["total"], 0);

    // Filter by extension.
    let example = call(
        &mut s,
        "search_catalog",
        json!({"kind": "nodes", "extension": "example.spatial"}),
    );
    assert!(example["total"].as_u64().unwrap() > 0);
    for item in example["items"].as_array().unwrap() {
        assert_eq!(item["extension"], "example.spatial");
    }

    let described = call(&mut s, "describe", json!({"kind": "node", "id": first}));
    assert_eq!(described["item"]["definition"]["id"], first);
    let missing = fail(&mut s, "describe", json!({"kind": "node", "id": "no.such"}));
    assert_eq!(missing.code, "not-found");
    let bad_kind = fail(&mut s, "search_catalog", json!({"kind": "widgets"}));
    assert_eq!(bad_kind.code, "invalid-arguments");
    let bad_cursor = fail(
        &mut s,
        "search_catalog",
        json!({"kind": "types", "cursor": "x"}),
    );
    assert_eq!(bad_cursor.code, "invalid-cursor");
}

#[test]
fn the_profile_limits_what_is_listed_and_what_may_be_called() {
    let root = workspace("profile");
    let mut read = service(&root, Permission::Read);
    let names: Vec<String> = read.tools().into_iter().map(|t| t.name).collect();
    assert!(names.contains(&"inspect_workflow".to_owned()));
    assert!(names.contains(&"ext__example__annulus__describe".to_owned()));
    for absent in ["edit_workflow", "run_workflow", "save_workflow"] {
        assert!(!names.contains(&absent.to_owned()), "{absent}");
    }
    let doc = open(&mut read, "guarded-log/guarded_log.ovflow.json");
    let denied = fail(&mut read, "run_workflow", json!({"document": doc}));
    assert_eq!(denied.code, "permission-denied");
    let denied = fail(
        &mut read,
        "edit_workflow",
        json!({"document": doc, "operations": [], "expected_revision": 0}),
    );
    assert_eq!(denied.code, "permission-denied");

    // The tools added for datasets and batches follow the same profiles:
    // reading a dataset and drawing values are read-only, a batch runs,
    // editing a dataset writes a file.
    for absent in ["run_batch", "edit_dataset"] {
        assert!(!names.contains(&absent.to_owned()), "{absent}");
    }
    for present in [
        "read_dataset",
        "create_geometry",
        "image_histogram",
        "pin_image",
    ] {
        assert!(names.contains(&present.to_owned()), "{present}");
    }
    let dataset = "fixtured-inspection/parts.ovdata.json";
    let denied = fail(
        &mut read,
        "run_batch",
        json!({"document": doc, "dataset": dataset, "input": "image_path"}),
    );
    assert_eq!(denied.code, "permission-denied");
    let denied = fail(
        &mut read,
        "edit_dataset",
        json!({"dataset": dataset, "edits": []}),
    );
    assert_eq!(denied.code, "permission-denied");

    let mut run = service(&root, Permission::Run);
    let denied = fail(
        &mut run,
        "save_workflow",
        json!({"document": "d1", "path": "x.ovflow.json"}),
    );
    assert_eq!(denied.code, "permission-denied");
    let denied = fail(
        &mut run,
        "edit_dataset",
        json!({"dataset": dataset, "edits": []}),
    );
    assert_eq!(denied.code, "permission-denied");
}

#[test]
fn paths_outside_the_roots_are_refused() {
    let root = workspace("paths");
    let mut s = service(&root, Permission::Write);
    // A real workflow file just outside the root.
    let outside = root
        .parent()
        .unwrap()
        .join("ov-mcp-paths-outside.ovflow.json");
    std::fs::copy(root.join("guarded-log/guarded_log.ovflow.json"), &outside).unwrap();
    let absolute = outside.to_string_lossy().into_owned();
    for path in [
        absolute.as_str(),
        "../ov-mcp-paths-outside.ovflow.json",
        "guarded-log/../../ov-mcp-paths-outside.ovflow.json",
        "..",
    ] {
        let error = fail(&mut s, "open_workflow", json!({"path": path}));
        assert_eq!(
            error.code,
            "path-outside-roots",
            "{path}: {}",
            error.to_json()
        );
    }
    // A link inside the root that points outside it.
    #[cfg(unix)]
    {
        let link = root.join("link.ovflow.json");
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        let error = fail(&mut s, "open_workflow", json!({"path": "link.ovflow.json"}));
        assert_eq!(error.code, "path-outside-roots");
    }

    let doc = open(&mut s, "guarded-log/guarded_log.ovflow.json");
    let escaped = root.parent().unwrap().join("escaped.ovflow.json");
    for path in [
        escaped.to_string_lossy().into_owned(),
        "../escaped.ovflow.json".to_owned(),
    ] {
        let error = fail(
            &mut s,
            "save_workflow",
            json!({"document": doc, "path": path}),
        );
        assert_eq!(error.code, "path-outside-roots", "{path}");
    }
    assert!(!escaped.exists());
    // The person's own folder of the project: never written by a tool,
    // whether it exists or would be made, whatever its case.
    std::fs::create_dir_all(root.join(".openvision/conversations")).unwrap();
    for (path, create) in [
        (".openvision/conversations/c1.ovflow.json", false),
        (".OpenVision/x.ovflow.json", false),
        (".openvision/new/x.ovflow.json", true),
        ("fresh/.openvision/x.ovflow.json", true),
    ] {
        let error = fail(
            &mut s,
            "save_workflow",
            json!({"document": doc, "path": path, "create_folders": create}),
        );
        assert_eq!(error.code, "path-reserved", "{path}: {}", error.to_json());
    }
    assert!(!root.join(".openvision/new").exists() && !root.join("fresh").exists());
    // `list_files` reports paths relative to the root, and only workflow and
    // test files.
    let files = call(&mut s, "list_files", json!({"limit": 100}));
    let paths: Vec<&str> = files["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap())
        .collect();
    assert!(paths.contains(&"fixtured-inspection/fixtured_inspection.ovflow.json"));
    assert!(paths.contains(&"fixtured-inspection/fixtured_inspection.ovtest.json"));
    assert!(paths.iter().all(|p| !p.starts_with('/')));
}

#[test]
fn a_patch_is_checked_applied_and_guarded_by_the_revision() {
    let root = workspace("edit");
    let mut s = service(&root, Permission::Write);
    let opened = call(
        &mut s,
        "open_workflow",
        json!({"path": "guarded-log/guarded_log.ovflow.json"}),
    );
    let doc = opened["document"].as_str().unwrap().to_owned();
    let start = opened["revision"].as_u64().unwrap();
    let patch: Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("guarded-log/publish_doubled.ovpatch.json")).unwrap(),
    )
    .unwrap();
    let operations = patch["operations"].clone();

    // A dry run changes nothing.
    let dry = call(
        &mut s,
        "edit_workflow",
        json!({"document": doc, "operations": operations, "policy": "executable", "dry_run": true}),
    );
    assert_eq!(dry["outcome"]["applied"], false, "{dry}");
    let listed = call(&mut s, "list_documents", json!({}));
    assert_eq!(listed["items"][0]["revision"], start);
    assert_eq!(listed["items"][0]["dirty"], false);

    // A change needs the revision it was made against.
    let missing = fail(
        &mut s,
        "edit_workflow",
        json!({"document": doc, "operations": operations}),
    );
    assert_eq!(missing.code, "invalid-arguments");
    let stale = fail(
        &mut s,
        "edit_workflow",
        json!({"document": doc, "operations": operations, "expected_revision": start + 7}),
    );
    assert_eq!(stale.code, "stale-revision", "{}", stale.to_json());

    let applied = call(
        &mut s,
        "edit_workflow",
        json!({"document": doc, "operations": operations, "policy": "executable", "expected_revision": start}),
    );
    assert_eq!(applied["outcome"]["applied"], true, "{applied}");
    let revision = applied["outcome"]["revision"].as_u64().unwrap();
    assert!(revision > start);
    let interface = call(
        &mut s,
        "inspect_workflow",
        json!({"document": doc, "view": "interface"}),
    );
    assert!(
        interface["result"]["outputs"]["doubled"].is_object(),
        "{interface}"
    );

    // A patch that does not hold is refused as a whole.
    let broken = fail(
        &mut s,
        "edit_workflow",
        json!({
            "document": doc,
            "expected_revision": revision,
            "operations": [
                {"op": "add_node", "node_type": "std.math.multiply", "id": "m2", "position": null},
                {"op": "connect", "from_node": "nope", "from_port": "x", "to_node": "m2", "to_port": "a"}
            ]
        }),
    );
    assert!(!broken.code.is_empty());
    let after = call(&mut s, "list_documents", json!({}));
    assert_eq!(after["items"][0]["revision"], revision);

    // Undo needs the current revision too.
    let stale = fail(
        &mut s,
        "undo",
        json!({"document": doc, "expected_revision": start}),
    );
    assert_eq!(stale.code, "stale-revision");
    call(
        &mut s,
        "undo",
        json!({"document": doc, "expected_revision": revision}),
    );

    // Closing with unsaved changes needs consent.
    call(
        &mut s,
        "redo",
        json!({"document": doc, "expected_revision": revision + 1}),
    );
    let refused = fail(&mut s, "close_workflow", json!({"document": doc}));
    assert_eq!(refused.code, "unsaved-changes");

    // Saving under a new name in the root writes a file that reopens.
    let saved = call(
        &mut s,
        "save_workflow",
        json!({"document": doc, "path": "guarded-log/doubled.ovflow.json"}),
    );
    assert_eq!(saved["path"], "guarded-log/doubled.ovflow.json");
    let reopened = open(&mut s, "guarded-log/doubled.ovflow.json");
    let interface = call(
        &mut s,
        "inspect_workflow",
        json!({"document": reopened, "view": "interface"}),
    );
    assert!(interface["result"]["outputs"]["doubled"].is_object());
}

#[test]
fn inspection_views_are_derived_from_the_document() {
    let root = workspace("inspect");
    let mut s = service(&root, Permission::Read);
    let doc = open(
        &mut s,
        "fixtured-inspection/fixtured_inspection.ovflow.json",
    );
    let summary = call(&mut s, "inspect_workflow", json!({"document": doc}));
    assert_eq!(summary["view"], "summary");
    assert_eq!(summary["result"]["valid"], true, "{summary}");
    let nodes = summary["result"]["nodes"].as_array().unwrap();
    assert!(nodes.len() > 3);

    let compact = call(
        &mut s,
        "inspect_workflow",
        json!({"document": doc, "view": "compact"}),
    );
    assert!(
        compact["result"]["text"]
            .as_str()
            .unwrap()
            .contains("Fixtured inspection")
    );

    // A neighbourhood holds the node and its direct neighbours only.
    let center = summary["result"]["order"][1].as_str().unwrap().to_owned();
    let near = call(
        &mut s,
        "inspect_workflow",
        json!({"document": doc, "view": "neighbourhood", "node": center, "depth": 1}),
    );
    let kept = near["result"]["nodes"].as_object().unwrap();
    assert!(kept.contains_key(&center));
    assert!(kept.len() < nodes.len(), "{near}");
    assert_eq!(
        near["result"]["nodes_omitted"].as_u64().unwrap() as usize,
        nodes.len() - kept.len()
    );
    let only = call(
        &mut s,
        "inspect_workflow",
        json!({"document": doc, "view": "node", "node": center}),
    );
    assert_eq!(only["result"]["nodes"].as_object().unwrap().len(), 1);

    // Subgraphs as functions: who runs them and what they use.
    let functions = call(
        &mut s,
        "inspect_workflow",
        json!({"document": doc, "view": "functions"}),
    );
    let measure = &functions["result"]["functions"]["measure"];
    let users: Vec<&str> = measure["used_by"]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["node"].as_str().unwrap())
        .collect();
    assert_eq!(users, ["block", "ring"], "{functions}");
    assert!(measure["used_by"][0]["scope"].is_null());
    assert!(!measure["node_types"].as_array().unwrap().is_empty());

    let unknown = fail(
        &mut s,
        "inspect_workflow",
        json!({"document": doc, "view": "node", "node": "nope"}),
    );
    assert_eq!(unknown.code, "not-found");
    let unknown_doc = fail(&mut s, "inspect_workflow", json!({"document": "d99"}));
    assert_eq!(unknown_doc.code, "unknown-document");
}

#[allow(clippy::cast_possible_truncation)]
/// The RGBA pixels of a preview: Base64, then the PNG's stored (not
/// compressed) deflate blocks after the filter byte of each row.
fn png_pixels(base64: &str) -> Vec<u8> {
    let table = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bits = 0u32;
    let mut count = 0;
    let mut bytes = vec![];
    for c in base64.bytes().filter(|c| *c != b'=') {
        bits = (bits << 6) | table.iter().position(|t| *t == c).unwrap() as u32;
        count += 6;
        if count >= 8 {
            count -= 8;
            bytes.push((bits >> count) as u8);
        }
    }
    let be = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let (mut at, mut idat, mut width) = (8, vec![], 0);
    while at < bytes.len() {
        let (len, kind) = (be(at), &bytes[at + 4..at + 8]);
        if kind == b"IHDR" {
            width = be(at + 8);
        }
        if kind == b"IDAT" {
            idat.extend_from_slice(&bytes[at + 8..at + 8 + len]);
        }
        at += 12 + len;
    }
    let (mut raw, mut i) = (vec![], 2);
    loop {
        let last = idat[i] & 1 == 1;
        let n = u16::from_le_bytes([idat[i + 1], idat[i + 2]]) as usize;
        raw.extend_from_slice(&idat[i + 5..i + 5 + n]);
        i += 5 + n;
        if last {
            break;
        }
    }
    raw.chunks(width * 4 + 1)
        .flat_map(|row| row[1..].to_vec())
        .collect()
}

#[test]
fn a_run_reports_outputs_images_and_spatial_values() {
    let root = workspace("run");
    let mut s = service(&root, Permission::Run);
    let doc = open(
        &mut s,
        "fixtured-inspection/fixtured_inspection.ovflow.json",
    );
    let run = call(
        &mut s,
        "run_workflow",
        json!({"document": doc, "inputs": {"image_path": "rotated.pgm"}}),
    );
    assert_eq!(run["status"], "completed", "{run}");
    assert_eq!(run["valid_inspection"], true);
    assert_eq!(run["outputs"]["pass"]["value"], true, "{}", run["outputs"]);
    assert!(
        !run["spatial"]["placements"].as_array().unwrap().is_empty(),
        "{run}"
    );
    assert!(!run["spatial"]["overlays"].as_array().unwrap().is_empty());

    let image = run["images"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["frame"] == "image")
        .expect("an image in the image frame")
        .clone();
    let handle = image["image"].as_u64().unwrap();

    // The preview is a PNG; the mapping says which source pixels it shows.
    let preview = s
        .call(
            "get_image",
            json!({"document": doc, "image": handle, "max_dimension": 50}),
            None,
        )
        .unwrap();
    let mapping = &preview.json["mapping"];
    let (w, h) = (
        mapping["source_width"].as_u64().unwrap(),
        mapping["source_height"].as_u64().unwrap(),
    );
    let step = mapping["step"].as_u64().unwrap();
    assert_eq!(step, w.max(h).div_ceil(50));
    assert_eq!(mapping["preview_width"].as_u64().unwrap(), w.div_ceil(step));
    assert_eq!(
        mapping["preview_height"].as_u64().unwrap(),
        h.div_ceil(step)
    );
    assert_eq!(preview.images.len(), 1);
    let png = decode_base64(&preview.images[0].base64);
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(
        u32::from_be_bytes(png[16..20].try_into().unwrap()) as u64,
        w.div_ceil(step)
    );

    // A part of it at full resolution, with its place in the frame.
    let part = s
        .call(
            "get_image",
            json!({"document": doc, "image": handle, "region": {"x": 10, "y": 6, "width": 20, "height": 12}}),
            None,
        )
        .unwrap();
    let m = &part.json["mapping"];
    assert_eq!(
        (m["step"].as_u64(), m["full_resolution"].as_bool()),
        (Some(1), Some(true))
    );
    assert_eq!(
        (m["preview_width"].as_u64(), m["preview_height"].as_u64()),
        (Some(20), Some(12))
    );
    assert_eq!(
        m["region"],
        json!({"x": 10, "y": 6, "width": 20, "height": 12})
    );
    assert_eq!(
        m["origin_x"].as_f64().unwrap() - mapping["origin_x"].as_f64().unwrap(),
        10.0
    );
    let outside = s.call(
        "get_image",
        json!({"document": doc, "image": handle, "region": {"x": w, "y": 0, "width": 5, "height": 5}}),
        None,
    );
    assert_eq!(outside.unwrap_err().code, "invalid-arguments");

    // A full-resolution region shows the source pixels exactly where its
    // mapping says: each preview pixel against `sample_values`.
    let rgba = png_pixels(&part.images[0].base64);
    let reference = part.json["reference"].as_str().unwrap().to_owned();
    assert_eq!(preview.json["reference"], reference.as_str());
    let (pw, ox, oy) = (20usize, 10u64, 6u64);
    for (u, v) in [(0usize, 0usize), (3, 5), (19, 11), (7, 2)] {
        let at = call(
            &mut s,
            "sample_values",
            json!({"document": doc, "image": handle, "x": ox + u as u64, "y": oy + v as u64}),
        );
        let value = at["values"][0].as_f64().unwrap();
        let shown = f64::from(rgba[(v * pw + u) * 4]);
        assert!(
            (value - shown).abs() <= 1.0,
            "({u}, {v}): {value} against {shown}"
        );
    }

    // Placements of the part frame over that image come from the run.
    let placements = call(
        &mut s,
        "placements_for_image",
        json!({"document": doc, "image": handle, "frame": "part"}),
    );
    let candidates = placements["candidates"].as_array().unwrap();
    assert!(
        candidates.iter().any(|c| c["problem"].is_null()),
        "{placements}"
    );

    // Histogram and profile from the source pixels: every pixel counted
    // once; a profile across the image, one sample per pixel of length.
    let histogram = call(
        &mut s,
        "image_histogram",
        json!({"document": doc, "image": handle}),
    );
    let channel = &histogram["histogram"]["channels"][0];
    let total: u64 = channel["bins"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b.as_u64().unwrap())
        .sum();
    assert_eq!(total, w * h, "{histogram}");
    assert_eq!(histogram["histogram"]["pixels"].as_u64(), Some(w * h));
    let part = call(
        &mut s,
        "image_histogram",
        json!({"document": doc, "image": handle, "x": 10, "y": 10, "width": 4, "height": 5}),
    );
    assert_eq!(part["histogram"]["pixels"], 20, "{part}");
    let half = fail(
        &mut s,
        "image_histogram",
        json!({"document": doc, "image": handle, "x": 10}),
    );
    assert_eq!(half.code, "invalid-arguments", "{}", half.to_json());
    let profile = call(
        &mut s,
        "image_profile",
        json!({"document": doc, "image": handle, "x0": 0.5, "y0": 60.5, "x1": 100.5, "y1": 60.5}),
    );
    let samples = profile["profile"]["samples"].as_array().unwrap();
    assert_eq!(samples.len(), 101, "{profile}");
    assert_eq!(
        (samples[100]["x"].as_u64(), samples[100]["y"].as_u64()),
        (Some(100), Some(60))
    );
    let long = fail(
        &mut s,
        "image_profile",
        json!({"document": doc, "image": handle, "x0": 0, "y0": 0, "x1": 5000, "y1": 0}),
    );
    assert_eq!(long.code, "analysis-too-long", "{}", long.to_json());

    // A pinned image outlives the run it came from.
    let pinned = call(
        &mut s,
        "pin_image",
        json!({"document": doc, "image": handle, "label": "before"}),
    );
    let pin = pinned["pinned"]["info"]["handle"].as_u64().unwrap();
    assert_ne!(pin, handle);
    assert_eq!(pinned["pins"].as_array().unwrap().len(), 1, "{pinned}");

    // A node's outputs.
    let node = run["images"][0]["node"].as_str().unwrap().to_owned();
    let outputs = call(&mut s, "get_output", json!({"document": doc, "node": node}));
    assert!(!outputs["outputs"].as_array().unwrap().is_empty());

    // A rejected part is a valid inspection.
    let rejected = call(
        &mut s,
        "run_workflow",
        json!({"document": doc, "inputs": {"image_path": "short_block.pgm"}}),
    );
    assert_eq!(rejected["status"], "completed");
    assert_eq!(rejected["outputs"]["pass"]["value"], false);
    // A missing part is an invalid inspection.
    let invalid = call(
        &mut s,
        "run_workflow",
        json!({"document": doc, "inputs": {"image_path": "missing.pgm"}}),
    );
    assert_eq!(invalid["status"], "failed", "{invalid}");
    assert_eq!(invalid["valid_inspection"], false);
    assert!(!invalid["failed_nodes"].as_array().unwrap().is_empty());
    // The handles of the earlier run are gone.
    let stale = fail(
        &mut s,
        "get_image",
        json!({"document": doc, "image": handle}),
    );
    assert_eq!(stale.code, "stale-image", "{}", stale.to_json());
    let kept = call(
        &mut s,
        "image_histogram",
        json!({"document": doc, "image": pin}),
    );
    assert_eq!(kept["histogram"]["pixels"].as_u64(), Some(w * h));
    let preview = s
        .call("get_image", json!({"document": doc, "image": pin}), None)
        .unwrap();
    assert_eq!(preview.images.len(), 1, "a pinned image has a preview");
    let released = call(
        &mut s,
        "pin_image",
        json!({"document": doc, "image": pin, "unpin": true}),
    );
    assert!(released["pins"].as_array().unwrap().is_empty());
    let gone = fail(&mut s, "get_image", json!({"document": doc, "image": pin}));
    assert_eq!(gone.code, "stale-image");
    // The image stays reachable by its reference after another run; the
    // reference is the same for the same image.
    call(
        &mut s,
        "run_workflow",
        json!({"document": doc, "inputs": {"image_path": "rotated.pgm"}}),
    );
    let again = s
        .call(
            "get_image",
            json!({"reference": reference, "region": {"x": 10, "y": 6, "width": 20, "height": 12}}),
            None,
        )
        .unwrap();
    assert_eq!(png_pixels(&again.images[0].base64), rgba);
    assert_eq!(again.json["reference"], reference.as_str());
    let unknown = s
        .call("get_image", json!({"reference": "i999"}), None)
        .unwrap_err();
    assert_eq!(unknown.code, "unknown-image-reference");
}

#[test]
fn a_budget_and_cancellation_stop_a_run_as_invalid() {
    let root = workspace("limits");
    let mut s = service(&root, Permission::Run);
    let doc = open(
        &mut s,
        "fixtured-inspection/fixtured_inspection.ovflow.json",
    );
    let limited = call(
        &mut s,
        "run_workflow",
        json!({"document": doc, "budget": {"max_operations": 1}}),
    );
    assert_eq!(limited["status"], "failed", "{limited}");
    assert_eq!(limited["valid_inspection"], false);
    assert!(limited.to_string().contains("budget"), "{limited}");

    let cancel = CancellationToken::new();
    cancel.cancel();
    let cancelled = s
        .call("run_workflow", json!({"document": doc}), Some(cancel))
        .unwrap()
        .json;
    assert_eq!(cancelled["status"], "cancelled", "{cancelled}");
    assert_eq!(cancelled["valid_inspection"], false);
}

#[test]
fn test_suites_and_benchmarks_run_within_limits() {
    let root = workspace("tests");
    let mut s = service(&root, Permission::Run);
    let suite = call(
        &mut s,
        "run_tests",
        json!({"path": "fixtured-inspection/fixtured_inspection.ovtest.json"}),
    );
    assert_eq!(suite["passed"], true, "{suite}");
    assert_eq!(suite["cases_passed"], suite["cases"]);

    let doc = open(&mut s, "foreground-ratio/foreground_ratio.ovflow.json");
    let bench = call(
        &mut s,
        "benchmark_workflow",
        json!({"document": doc, "iterations": 3, "warmup": 1, "inputs": {"image_path": "sample.ppm"}}),
    );
    assert_eq!(bench["report"]["iterations"], 3, "{bench}");
    let too_many = fail(
        &mut s,
        "benchmark_workflow",
        json!({"document": doc, "iterations": 100000}),
    );
    assert_eq!(too_many.code, "invalid-arguments");

    let cancel = CancellationToken::new();
    cancel.cancel();
    let cancelled = s
        .call(
            "benchmark_workflow",
            json!({"document": doc, "iterations": 3, "inputs": {"image_path": "sample.ppm"}}),
            Some(cancel),
        )
        .unwrap_err();
    assert_eq!(cancelled.code, "run-failed", "{}", cancelled.to_json());
}

#[test]
fn an_extension_agent_tool_is_a_tool_of_the_server() {
    let root = workspace("agent-tool");
    let mut s = service(&root, Permission::Read);
    let described = call(
        &mut s,
        "ext__example__annulus__describe",
        json!({"x": 10.0, "y": 20.0, "inner_radius": 3.0, "outer_radius": 5.0}),
    );
    assert_eq!(described["schema"], "openvision.mcp.agent_tool");
    assert_eq!(described["tool"], "example.annulus.describe");
    assert_eq!(described["extension"], "example.spatial");
    assert!(described["result"].is_object(), "{described}");

    // A ring that breaks the type's rules is reported as data...
    let invalid = call(
        &mut s,
        "ext__example__annulus__describe",
        json!({"x": 0.0, "y": 0.0, "inner_radius": 5.0, "outer_radius": 3.0}),
    );
    assert_eq!(invalid["result"]["valid"], false);
    // ...arguments the tool cannot read are its error.
    let refused = fail(
        &mut s,
        "ext__example__annulus__describe",
        json!({"x": "left", "y": 0.0, "inner_radius": 1.0, "outer_radius": 3.0}),
    );
    assert_eq!(refused.code, "agent-tool-failed");

    let listed = call(&mut s, "search_catalog", json!({"kind": "agent_tools"}));
    assert_eq!(
        listed["items"][0]["mcp_tool"],
        "ext__example__annulus__describe"
    );
}

#[test]
fn overlays_of_a_literal_are_computed_and_a_handle_moves_without_editing() {
    let root = workspace("overlays");
    let mut s = service(&root, Permission::Read);
    let doc = open(
        &mut s,
        "fixtured-inspection/fixtured_inspection.ovflow.json",
    );
    let ty = json!("std.rectangle");
    let literal = json!({"center": {"x": 10, "y": 10}, "width": 4, "height": 2});
    let overlays = call(
        &mut s,
        "literal_overlays",
        json!({"document": doc, "type": ty, "literal": literal}),
    );
    let drawn = overlays["overlays"].as_array().unwrap();
    assert_eq!(drawn.len(), 1, "{overlays}");
    let before = call(&mut s, "list_documents", json!({}))["items"][0]["revision"].clone();
    let moved = call(
        &mut s,
        "move_handle",
        json!({"document": doc, "type": ty, "literal": literal, "handle": "corner", "x": 15.0, "y": 13.0}),
    );
    assert_eq!(moved["literal"]["width"], 10.0, "{moved}");
    assert_eq!(moved["literal"]["height"], 6.0);
    let shifted = call(
        &mut s,
        "move_shape",
        json!({"document": doc, "type": ty, "literal": literal, "from": [9.0, 9.0], "to": [12.0, 8.0]}),
    );
    assert_eq!(shifted["literal"]["center"]["x"], 13.0, "{shifted}");
    assert_eq!(shifted["literal"]["center"]["y"], 9.0);
    let corners = json!({"vertices": [{"x": 0, "y": 0}, {"x": 4, "y": 0}, {"x": 4, "y": 4}, {"x": 0, "y": 4}]});
    let left = call(
        &mut s,
        "remove_handle",
        json!({"document": doc, "type": "std.polygon", "literal": corners, "handle": "v2"}),
    );
    assert_eq!(
        left["literal"]["vertices"].as_array().unwrap().len(),
        3,
        "{left}"
    );
    // A rectangle drawn corner to corner, the way the catalog says.
    let catalog = call(
        &mut s,
        "search_catalog",
        json!({"kind": "types", "query": "std.rectangle"}),
    );
    let creation = catalog["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == "std.rectangle")
        .map(|t| t["creation"].clone());
    assert_eq!(creation, Some(json!({"kind": "drag"})), "{catalog}");
    let created = call(
        &mut s,
        "create_geometry",
        json!({"document": doc, "type": ty, "frame": "image", "points": [[2.0, 3.0], [12.0, 9.0]]}),
    );
    assert_eq!(created["literal"]["width"], 10.0, "{created}");
    assert_eq!(created["literal"]["center"]["x"], 7.0);
    assert_eq!(created["overlays"].as_array().unwrap().len(), 1);
    let listed = call(&mut s, "list_documents", json!({}));
    assert_eq!(listed["items"][0]["revision"], before);
}

fn decode_base64(text: &str) -> Vec<u8> {
    let value = |c: u8| -> u32 {
        match c {
            b'A'..=b'Z' => u32::from(c - b'A'),
            b'a'..=b'z' => u32::from(c - b'a') + 26,
            b'0'..=b'9' => u32::from(c - b'0') + 52,
            b'+' => 62,
            b'/' => 63,
            _ => panic!("not base64: {c}"),
        }
    };
    let mut out = Vec::new();
    for group in text.as_bytes().chunks(4) {
        let digits: Vec<u8> = group.iter().copied().filter(|&c| c != b'=').collect();
        let mut n = 0u32;
        for (i, &c) in digits.iter().enumerate() {
            n |= value(c) << (18 - 6 * i);
        }
        for i in 0..digits.len().saturating_sub(1) {
            out.push((n >> (16 - 8 * i)) as u8);
        }
    }
    out
}

#[test]
fn a_workflow_with_an_effect_runs_as_with_ov_run() {
    // guarded-log writes to the example extension's journal: the server
    // provides the same in-memory resource as `ov run` and the desktop.
    let root = workspace("effect");
    let mut s = service(&root, Permission::Run);
    let doc = open(&mut s, "guarded-log/guarded_log.ovflow.json");
    let run = call(&mut s, "run_workflow", json!({"document": doc}));
    assert_eq!(run["status"], "completed", "{run}");
    let result = run["outputs"]["result"]["value"].as_f64().unwrap();
    assert!((result - 3f64.sqrt()).abs() < 1e-12);
    let bench = call(
        &mut s,
        "benchmark_workflow",
        json!({"document": doc, "iterations": 2, "warmup": 0}),
    );
    assert_eq!(bench["report"]["iterations"], 2, "{bench}");
}

#[test]
fn a_test_suite_cannot_name_a_workflow_outside_the_roots() {
    let root = workspace("suite-escape");
    let inner = root.join("inner");
    std::fs::create_dir_all(&inner).unwrap();
    std::fs::write(
        inner.join("escape.ovtest.json"),
        r#"{"format": "openvision.test", "format_version": 1,
            "workflow": "../guarded-log/guarded_log.ovflow.json", "cases": []}"#,
    )
    .unwrap();
    // Allowed when the workflow is inside a root...
    let mut wide = service(&root, Permission::Run);
    call(
        &mut wide,
        "run_tests",
        json!({"path": "inner/escape.ovtest.json"}),
    );
    // ...refused when only the suite's directory is a root.
    let mut narrow = service(&inner, Permission::Run);
    let refused = fail(
        &mut narrow,
        "run_tests",
        json!({"path": "escape.ovtest.json"}),
    );
    assert_eq!(refused.code, "path-outside-roots");
}

#[test]
fn datasets_are_read_and_edited_and_a_batch_keeps_invalid_inspections_apart() {
    let root = workspace("datasets");
    let mut s = service(&root, Permission::Write);
    let doc = open(
        &mut s,
        "fixtured-inspection/fixtured_inspection.ovflow.json",
    );
    let read = call(
        &mut s,
        "read_dataset",
        json!({"dataset": "fixtured-inspection/parts.ovdata.json", "filter": {"expected": "good"}}),
    );
    assert_eq!(read["schema"], "openvision.mcp.read_dataset");
    assert_eq!(read["total"], 7);
    assert_eq!(read["listed"], 3, "{read}");

    let report = call(
        &mut s,
        "run_batch",
        json!({"document": doc, "dataset": "fixtured-inspection/parts.ovdata.json",
               "input": "image_path", "verdict": "pass"}),
    )["report"]
        .clone();
    assert_eq!(
        report["counts"],
        json!({"accepted": 3, "rejected": 2, "classified": 0, "invalid": 2, "cancelled": 0, "by_outcome": {}}),
        "{report}"
    );
    assert_eq!(report["agreement"]["defective_rejected"], 2);
    // Every labelled result against its label (D6); the invalid samples
    // here have no label, so they are only counted as invalid.
    assert_eq!(
        report["by_expected"],
        json!({"defective": {"rejected": 2}, "good": {"accepted": 3}})
    );
    // An input for every sample (G8), echoed in the report; never the
    // sample input.
    let overridden = call(
        &mut s,
        "run_batch",
        json!({"document": doc, "dataset": "fixtured-inspection/parts.ovdata.json",
               "input": "image_path", "verdict": "pass", "inputs": {"threshold": 128}}),
    )["report"]
        .clone();
    assert_eq!(overridden["inputs"]["threshold"], 128, "{overridden}");
    assert_eq!(overridden["counts"], report["counts"]);
    let refused = fail(
        &mut s,
        "run_batch",
        json!({"document": doc, "dataset": "fixtured-inspection/parts.ovdata.json",
               "input": "image_path", "verdict": "pass", "inputs": {"image_path": "nominal.pgm"}}),
    );
    assert!(
        refused.to_string().contains("cannot be overridden"),
        "{refused}"
    );
    let missing = report["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "missing")
        .unwrap();
    assert_eq!(missing["outcome"], "invalid");
    assert!(
        missing["reason"]
            .as_str()
            .unwrap()
            .contains("localization-failed")
    );

    // A new dataset: created, filled, classified in one call.
    let created = call(
        &mut s,
        "edit_dataset",
        json!({"dataset": "fixtured-inspection/two.ovdata.json", "create": "Two",
        "edits": [
            {"op": "import_files", "files": ["nominal.pgm", "debris.pgm"]},
            {"op": "set_expected", "sample": "s000002", "expected": "defective"}
        ]}),
    );
    assert_eq!(created["total"], 2, "{created}");
    assert_eq!(created["added"], json!(["s000001", "s000002"]));
    // Never over an existing file; a failing edit writes nothing.
    let again = fail(
        &mut s,
        "edit_dataset",
        json!({"dataset": "fixtured-inspection/two.ovdata.json", "create": "Two"}),
    );
    assert_eq!(again.code, "already-exists");
    let before = std::fs::read_to_string(root.join("fixtured-inspection/two.ovdata.json")).unwrap();
    let unknown = fail(
        &mut s,
        "edit_dataset",
        json!({"dataset": "fixtured-inspection/two.ovdata.json",
               "edits": [{"op": "rename", "sample": "s000001", "name": "first"},
                         {"op": "remove", "samples": ["s000009"]}]}),
    );
    assert_eq!(unknown.code, "unknown-sample", "{}", unknown.to_json());
    assert_eq!(
        std::fs::read_to_string(root.join("fixtured-inspection/two.ovdata.json")).unwrap(),
        before
    );

    // Files outside the roots are neither imported nor run.
    let outside = std::env::temp_dir().join("ov-mcp-outside.pgm");
    std::fs::write(&outside, "P5").unwrap();
    let refused = fail(
        &mut s,
        "edit_dataset",
        json!({"dataset": "fixtured-inspection/two.ovdata.json",
               "edits": [{"op": "import_files", "files": [outside.to_string_lossy()]}]}),
    );
    assert_eq!(refused.code, "path-outside-roots");
    let mut linked = ov_session::Dataset::new("linked");
    linked
        .import_files(
            &root.join("fixtured-inspection"),
            std::slice::from_ref(&outside),
        )
        .unwrap();
    linked
        .save(&root.join("fixtured-inspection/linked.ovdata.json"))
        .unwrap();
    let refused = fail(
        &mut s,
        "run_batch",
        json!({"document": doc, "dataset": "fixtured-inspection/linked.ovdata.json", "input": "image_path", "verdict": "pass"}),
    );
    assert_eq!(refused.code, "path-outside-roots");
    let _ = std::fs::remove_file(outside);

    // A run profile runs batches but does not write datasets.
    let mut runner = service(&root, Permission::Run);
    let denied = fail(
        &mut runner,
        "edit_dataset",
        json!({"dataset": "fixtured-inspection/two.ovdata.json", "edits": []}),
    );
    assert_eq!(denied.code, "permission-denied");
}

/// The vision-studio demonstration through MCP, as an agent works: find the
/// reusable function, read the dataset, run the batch, look at one sample's
/// result, its overlays and its pixels, and try a region change without
/// editing the workflow.
#[test]
fn the_vision_studio_demonstration_is_inspected_and_run_by_an_agent() {
    let root = workspace("vision-studio");
    let mut s = service(&root, Permission::Run);
    let doc = open(&mut s, "vision-studio/part_check.ovflow.json");

    let functions = call(
        &mut s,
        "inspect_workflow",
        json!({"document": doc, "view": "functions"}),
    );
    assert_eq!(
        functions["result"]["functions"]["measure"]["used_by"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    let dataset = "vision-studio/parts.ovdata.json";
    let read = call(
        &mut s,
        "read_dataset",
        json!({"dataset": dataset, "filter": {"tag": "invalid"}}),
    );
    assert_eq!(read["total"], 9, "{read}");
    assert_eq!(read["listed"], 4, "{read}");

    let report = call(
        &mut s,
        "run_batch",
        json!({"document": doc, "dataset": dataset, "input": "image_path", "verdict": "pass"}),
    )["report"]
        .clone();
    assert_eq!(
        report["counts"],
        json!({"accepted": 3, "rejected": 2, "classified": 0, "invalid": 4, "cancelled": 0, "by_outcome": {}}),
        "{report}"
    );

    // One rejected sample, run on its own: a valid inspection whose layers
    // are overlays in the image frame.
    let run = call(
        &mut s,
        "run_workflow",
        json!({"document": doc, "inputs": {"image_path": "debris.pgm"}}),
    );
    assert_eq!(run["status"], "completed", "{run}");
    assert_eq!(run["valid_inspection"], true);
    assert_eq!(run["outputs"]["pass"]["value"], false);
    assert_eq!(run["outputs"]["ring_ok"]["value"], false);
    let overlays = run["spatial"]["overlays"].as_array().unwrap();
    for node in ["draw_part", "draw_block", "draw_ring"] {
        assert!(
            overlays.iter().any(|o| o["node"] == node
                && o["frames"] == json!(["image"])
                && o["error"].is_null()),
            "{node}: {overlays:?}"
        );
    }
    let image = run["images"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["frame"] == "image")
        .expect("an image in the image frame")["image"]
        .as_u64()
        .unwrap();
    let histogram = call(
        &mut s,
        "image_histogram",
        json!({"document": doc, "image": image}),
    );
    assert_eq!(histogram["histogram"]["pixels"], 160 * 120);

    // An invalid sample stays invalid and says why.
    let run = call(
        &mut s,
        "run_workflow",
        json!({"document": doc, "inputs": {"image_path": "round.pgm"}}),
    );
    assert_eq!(run["valid_inspection"], false, "{run}");
    assert!(run.to_string().contains("localization-ambiguous"), "{run}");
}

#[test]
fn a_workflow_from_a_template_is_written_under_a_root_and_the_template_is_kept() {
    let root = workspace("template");
    let template = root.join("vision-studio/part_check.ovflow.json");
    let original = std::fs::read(&template).unwrap();
    // Writing a file needs the write profile.
    let mut edit = service(&root, Permission::Edit);
    let denied = fail(
        &mut edit,
        "new_from_template",
        json!({"template": "vision-studio/part_check.ovflow.json", "path": "line7.ovflow.json"}),
    );
    assert_eq!(denied.code, "permission-denied");

    let mut write = service(&root, Permission::Write);
    let created = call(
        &mut write,
        "new_from_template",
        json!({"template": "vision-studio/part_check.ovflow.json", "path": "line7.ovflow.json"}),
    );
    assert_eq!(created["schema"], "openvision.mcp.new_from_template");
    assert!(root.join("line7.ovflow.json").exists());
    assert_eq!(
        std::fs::read(&template).unwrap(),
        original,
        "the template is not written"
    );
    // An existing file is never replaced; outside the roots is refused.
    let exists = fail(
        &mut write,
        "new_from_template",
        json!({"template": "vision-studio/part_check.ovflow.json", "path": "line7.ovflow.json"}),
    );
    assert_eq!(exists.code, "file-exists");
    let outside = fail(
        &mut write,
        "new_from_template",
        json!({"template": "vision-studio/part_check.ovflow.json", "path": "../escape.ovflow.json"}),
    );
    assert_ne!(outside.code, "file-exists");
    assert!(!root.join("../escape.ovflow.json").exists());
}

#[test]
fn raster_overlays_are_described_and_read_through_handles() {
    let root = workspace("rasters");
    let mut s = service(&root, Permission::Run);
    let doc = open(&mut s, "raster-overlays/raster_overlays.ovflow.json");
    let run = call(&mut s, "run_workflow", json!({"document": doc}));
    assert_eq!(run["status"], "completed", "{run}");
    let overlays = run["spatial"]["overlays"].as_array().unwrap();
    let mask = overlays
        .iter()
        .find(|o| o["node"] == "mask_overlay")
        .expect("the mask overlay");
    let raster = &mask["rasters"][0];
    assert_eq!(raster["kind"], "mask");
    assert_eq!(raster["color_map"]["kind"], "single");
    assert!(raster.get("image").is_none(), "no pixels in JSON: {raster}");
    let values = raster["values"].as_u64().unwrap();
    let display = raster["display"].as_u64().unwrap();

    // The value at a point, without the raster.
    let sampled = call(
        &mut s,
        "sample_values",
        json!({"document": doc, "image": values, "x": 0, "y": 0}),
    );
    assert_eq!(sampled["values"].as_array().unwrap().len(), 1);
    let outside = call(
        &mut s,
        "sample_values",
        json!({"document": doc, "image": values, "x": 5000, "y": 0}),
    );
    assert!(outside["values"].is_null());

    // The coloured raster as a bounded preview.
    let preview = s
        .call(
            "get_image",
            json!({"document": doc, "image": display, "max_dimension": 40}),
            None,
        )
        .unwrap();
    assert_eq!(preview.images.len(), 1);
    assert!(preview.json["mapping"]["preview_width"].as_u64().unwrap() <= 40);

    // The raster's values relate to the image they were computed from, and
    // the mask at half resolution at half scale.
    let image = run["images"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["node"] == "load")
        .expect("the loaded image")["image"]
        .as_u64()
        .unwrap();
    let relation = call(
        &mut s,
        "relate_images",
        json!({"document": doc, "a": image, "b": values}),
    );
    assert_eq!(
        relation["relation"]["kind"], "same_acquisition",
        "{relation}"
    );
    let half = overlays
        .iter()
        .find(|o| o["node"] == "half_overlay")
        .unwrap()["rasters"][0]["values"]
        .as_u64()
        .unwrap();
    let relation = call(
        &mut s,
        "relate_images",
        json!({"document": doc, "a": image, "b": half}),
    );
    let scale = relation["relation"]["view"]["scale"].as_f64().unwrap();
    assert!(
        (scale - 0.5).abs() < 1e-9 || (scale - 2.0).abs() < 1e-9,
        "{relation}"
    );

    // Uncalibrated: measurements are in pixels, and say so.
    let calibration = call(
        &mut s,
        "image_calibration",
        json!({"document": doc, "image": image}),
    );
    assert_eq!(calibration["calibration"]["status"], "uncalibrated");
    let measured = call(
        &mut s,
        "measure_image",
        json!({"document": doc, "image": image,
               "shape": {"shape": "segment", "from": [0.0, 0.0], "to": [3.0, 4.0]}}),
    );
    assert_eq!(
        measured["measurement"]["values"][0]["pixels"], 5.0,
        "{measured}"
    );
}

#[test]
fn an_agent_classifies_a_dataset_into_outcomes_with_invalid_runs_apart() {
    let root = workspace("outcomes");
    let mut s = service(&root, Permission::Run);
    let doc = open(
        &mut s,
        "inspection-outcomes/inspection_outcomes.ovflow.json",
    );
    let dataset = call(
        &mut s,
        "read_dataset",
        json!({"dataset": "inspection-outcomes/parts.ovdata.json"}),
    );
    assert_eq!(dataset["outcomes"][2]["id"], "unknown", "{dataset}");
    let report = call(
        &mut s,
        "run_batch",
        json!({"document": doc, "dataset": "inspection-outcomes/parts.ovdata.json",
               "input": "image_path", "outcome": "outcome"}),
    )["report"]
        .clone();
    assert_eq!(
        report["counts"]["by_outcome"],
        json!({"good": 3, "to_clean": 1, "unknown": 1, "bad": 1}),
        "{report}"
    );
    assert_eq!(report["counts"]["invalid"], 2);
    assert_eq!(report["confusion"]["unknown"]["unknown"], 1);
    assert!(report.get("verdict").is_none());
    let both = fail(
        &mut s,
        "run_batch",
        json!({"document": doc, "dataset": "inspection-outcomes/parts.ovdata.json",
               "input": "image_path", "outcome": "outcome", "verdict": "pass"}),
    );
    assert!(both.message.contains("not both"), "{}", both.message);
}

/// The OpenCV extension is listed whether or not the build has OpenCV, and
/// says which; with OpenCV an agent runs its node through the same tools,
/// without it the workflow is reported, not run, and never changed.
#[test]
fn an_agent_sees_whether_opencv_is_available_and_runs_its_nodes() {
    let root = workspace("opencv");
    let mut s = service(&root, Permission::Run);
    let listed = call(
        &mut s,
        "search_catalog",
        json!({"kind": "extensions", "query": "opencv"}),
    );
    let extension = &listed["items"][0];
    assert_eq!(extension["id"], "openvision.opencv", "{listed}");
    let description = extension["description"].as_str().unwrap();
    let nodes = call(
        &mut s,
        "search_catalog",
        json!({"kind": "nodes", "extension": "openvision.opencv"}),
    );
    let capabilities = call(
        &mut s,
        "search_catalog",
        json!({"kind": "capabilities", "extension": "openvision.opencv"}),
    );
    let opencv = &capabilities["items"][0];
    assert_eq!(opencv["id"], "opencv", "{capabilities}");
    let path = "opencv-edges/opencv_edges.ovflow.json";
    let before = std::fs::read(root.join(path)).unwrap();
    let doc = open(&mut s, path);
    if cfg!(feature = "opencv") {
        assert!(description.contains("Calls OpenCV 4."), "{description}");
        // More nodes than one page: found by query.
        assert!(nodes["total"].as_u64().unwrap() > 20, "{nodes}");
        for (query, id) in [
            ("canny", "opencv.imgproc.canny"),
            ("gaussian blur", "opencv.imgproc.gaussian_blur"),
        ] {
            let found = call(
                &mut s,
                "search_catalog",
                json!({"kind": "nodes", "extension": "openvision.opencv", "query": query}),
            );
            assert_eq!(found["items"][0]["id"], id, "{found}");
        }
        let run = call(
            &mut s,
            "run_workflow",
            json!({"document": doc, "inputs": {"image_path": "part.pgm"}}),
        );
        assert_eq!(run["status"], "completed", "{run}");
        assert_eq!(
            run["outputs"]["edge_pixels"]["value"], 122,
            "{}",
            run["outputs"]
        );
        let refused = call(
            &mut s,
            "run_workflow",
            json!({"document": doc, "inputs": {"image_path": "part.pgm", "aperture": 4}}),
        );
        assert_eq!(refused["status"], "failed", "{refused}");
        assert!(
            refused.to_string().contains("invalid-aperture"),
            "{refused}"
        );
    } else {
        assert!(description.contains("registers no nodes"), "{description}");
        assert_eq!(nodes["total"], 0, "{nodes}");
        let inspected = call(&mut s, "inspect_workflow", json!({"document": doc}));
        // The diagnostic says what is missing, in fields as well as words.
        let text = inspected.to_string();
        assert!(text.contains("\"capability\":\"opencv\""), "{inspected}");
        assert!(
            text.contains("\"extension\":\"openvision.opencv\""),
            "{inspected}"
        );
        assert!(
            inspected.to_string().contains("capability-unavailable"),
            "{inspected}"
        );
    }
    assert_eq!(std::fs::read(root.join(path)).unwrap(), before);
}

#[test]
fn an_agent_finds_blob_analysis_and_reads_one_result_per_component() {
    let root = workspace("components");
    let mut s = service(&root, Permission::Run);
    // Discoverable by what it does, with its types described.
    let found = call(
        &mut s,
        "search_catalog",
        json!({"kind": "nodes", "query": "blob"}),
    );
    let ids: Vec<&str> = found["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&"std.segment.blobs"), "{ids:?}");
    let types = call(
        &mut s,
        "search_catalog",
        json!({"kind": "types", "query": "blob"}),
    );
    assert!(types.to_string().contains("std.blob"), "{types}");

    let doc = open(&mut s, "multi-component/multi_component.ovflow.json");
    let run = call(
        &mut s,
        "run_workflow",
        json!({"document": doc, "inputs": {"image_path": "defects.pgm"}}),
    );
    assert_eq!(run["status"], "completed", "{run}");
    assert_eq!(run["valid_inspection"], true);
    assert_eq!(
        run["outputs"]["outcomes"]["value"]["items"],
        json!(["good", "bad", "to_clean", "unknown"]),
        "{}",
        run["outputs"]
    );
    assert_eq!(run["outputs"]["part_outcome"]["value"], "bad");
    // Each component result is a structure an agent can read field by field.
    let components = run["outputs"]["components"]["value"].to_string();
    assert!(components.contains("hole_centred"), "{components}");
    assert!(!run["spatial"]["overlays"].as_array().unwrap().is_empty());

    let suite = call(
        &mut s,
        "run_tests",
        json!({"path": "multi-component/multi_component.ovtest.json"}),
    );
    assert_eq!(suite["passed"], true, "{suite}");
    let report = call(
        &mut s,
        "run_batch",
        json!({"document": doc, "dataset": "multi-component/carriers.ovdata.json",
               "input": "image_path", "outcome": "part_outcome"}),
    )["report"]
        .clone();
    assert_eq!(report["counts"]["invalid"], 1, "{report}");
    assert_eq!(report["counts"]["by_outcome"]["bad"], 3, "{report}");
    assert_eq!(report["counts"]["by_outcome"]["good"], 1, "{report}");
}

/// The localisation example through the agent tools: the pattern nodes are
/// discoverable, the bracket is found at its true pose, and its match is
/// drawn. Without OpenCV the workflow is reported as needing it.
#[test]
fn an_agent_locates_a_part_by_pattern_matching() {
    let root = workspace("localization");
    let mut s = service(&root, Permission::Run);
    let found = call(
        &mut s,
        "search_catalog",
        json!({"kind": "nodes", "query": "pattern"}),
    );
    assert!(found.to_string().contains("std.pattern.train"), "{found}");
    let doc = open(
        &mut s,
        "industrial-localization/industrial_localization.ovflow.json",
    );
    if cfg!(feature = "opencv") {
        assert!(
            found.to_string().contains("opencv.imgproc.find_pattern"),
            "{found}"
        );
        let run = call(
            &mut s,
            "run_workflow",
            json!({"document": doc, "inputs": {"image_path": "rotated.pgm"}}),
        );
        assert_eq!(run["status"], "completed", "{run}");
        let outputs = &run["outputs"];
        assert_eq!(outputs["outcome"]["value"], "good", "{outputs}");
        let x = outputs["x"]["value"].as_f64().unwrap();
        let angle = outputs["angle"]["value"].as_f64().unwrap();
        assert!(
            (x - 241.6).abs() < 0.5 && (angle - 33.0).abs() < 1.0,
            "{outputs}"
        );
        assert!(
            !run["spatial"]["overlays"].as_array().unwrap().is_empty(),
            "{run}"
        );
        let missing = call(
            &mut s,
            "run_workflow",
            json!({"document": doc, "inputs": {"image_path": "empty.pgm"}}),
        );
        assert_eq!(missing["valid_inspection"], true, "{missing}");
        assert_eq!(missing["outputs"]["outcome"]["value"], "not_found");
        let suite = call(
            &mut s,
            "run_tests",
            json!({"path": "industrial-localization/industrial_localization.ovtest.json"}),
        );
        assert_eq!(suite["passed"], true, "{suite}");
    } else {
        let inspected = call(&mut s, "inspect_workflow", json!({"document": doc}));
        assert!(
            inspected.to_string().contains("capability-unavailable"),
            "{inspected}"
        );
    }
}

/// The precision-measurement example through the agent tools: the find
/// tools are discoverable, a plate is measured to its true dimensions with
/// the calipers drawn, a part without a plate is `not_found` (a valid
/// inspection, no dimension), and the suite passes. Core-only.
#[test]
fn an_agent_measures_a_part_with_find_tools() {
    let root = workspace("measurement");
    let mut s = service(&root, Permission::Run);
    let found = call(
        &mut s,
        "search_catalog",
        json!({"kind": "nodes", "query": "find"}),
    );
    for id in ["std.find.line", "std.find.circle", "std.find.rectangle"] {
        assert!(found.to_string().contains(id), "{id}: {found}");
    }
    let doc = open(
        &mut s,
        "precision-measurement/precision_measurement.ovflow.json",
    );
    let run = call(
        &mut s,
        "run_workflow",
        json!({"document": doc, "inputs": {"image_path": "moved.pgm"}}),
    );
    assert_eq!(run["status"], "completed", "{run}");
    let outputs = &run["outputs"];
    assert_eq!(outputs["outcome"]["value"], "good", "{outputs}");
    let width = outputs["plate_width"]["value"].as_f64().unwrap();
    let hole = outputs["hole_diameter"]["value"].as_f64().unwrap();
    assert!(
        (width - 220.0).abs() < 0.1 && (hole - 40.0).abs() < 0.1,
        "{outputs}"
    );
    assert!(
        !run["spatial"]["overlays"].as_array().unwrap().is_empty(),
        "{run}"
    );
    // The profiles of the hole's calipers are listed and plotted one by one.
    let plots = run["spatial"]["plots"].as_array().unwrap();
    let hole_plots = plots
        .iter()
        .find(|p| p["node"] == "hole" && p["port"] == "profiles")
        .unwrap_or_else(|| panic!("{plots:?}"));
    assert_eq!(hole_plots["count"], 32, "{hole_plots}");
    let plot = call(
        &mut s,
        "plot_output",
        json!({"document": doc, "node": "hole", "port": "profiles", "index": 3}),
    );
    let markers = plot["plot"]["markers"].as_array().unwrap();
    assert!(markers.iter().any(|m| m["state"] == "accepted"), "{plot}");
    assert_eq!(plot["plot"]["along"]["frame"], "image", "{plot}");
    let missing = s
        .call(
            "plot_output",
            json!({"document": doc, "node": "hole", "port": "circle"}),
            None,
        )
        .unwrap_err();
    assert!(
        missing.to_string().contains("plot-unavailable"),
        "{missing}"
    );
    let empty = call(
        &mut s,
        "run_workflow",
        json!({"document": doc, "inputs": {"image_path": "empty.pgm"}}),
    );
    assert_eq!(empty["valid_inspection"], true, "{empty}");
    assert_eq!(empty["outputs"]["outcome"]["value"], "not_found");
    let suite = call(
        &mut s,
        "run_tests",
        json!({"path": "precision-measurement/precision_measurement.ovtest.json"}),
    );
    assert_eq!(suite["passed"], true, "{suite}");
}

/// An agent trains a pattern model, saves it with the generic resource
/// tools, checks the file and references it from a document; the loaded
/// model is the one trained (ADR 0042). Core-only: no OpenCV needed.
#[test]
fn an_agent_saves_a_trained_model_and_references_it() {
    let root = workspace("resources");
    let mut s = service(&root, Permission::Write);
    let doc = open(&mut s, "industrial-localization/train_bracket.ovflow.json");
    let early = s
        .call(
            "export_resource",
            json!({"document": doc, "node": "train", "port": "model", "path": "industrial-localization/saved.ovpattern.json"}),
            None,
        )
        .unwrap_err();
    assert_eq!(early.code, "resource-unavailable");
    let run = call(&mut s, "run_workflow", json!({"document": doc}));
    assert_eq!(run["status"], "completed", "{run}");
    let saved = call(
        &mut s,
        "export_resource",
        json!({"document": doc, "node": "train", "port": "model", "path": "industrial-localization/saved.ovpattern.json"}),
    );
    assert_eq!(saved["format"]["format"], "openvision.pattern", "{saved}");
    assert_eq!(saved["summary"]["checksum"], "925fccbb83c882f6", "{saved}");
    assert_eq!(
        saved["files"][0],
        "industrial-localization/saved.ovpattern.json"
    );
    let again = s
        .call(
            "export_resource",
            json!({"document": doc, "node": "train", "port": "model", "path": "industrial-localization/saved.ovpattern.json"}),
            None,
        )
        .unwrap_err();
    assert_eq!(again.code, "resource-exists");
    // Outside the roots is refused before anything is written.
    let outside = s
        .call(
            "export_resource",
            json!({"document": doc, "node": "train", "port": "model", "path": "../outside.ovpattern.json"}),
            None,
        )
        .unwrap_err();
    assert_ne!(outside.code, "resource-exists");
    assert!(!root.join("../outside.ovpattern.json").exists());

    let inspected = call(
        &mut s,
        "inspect_resource",
        json!({"path": "industrial-localization/saved.ovpattern.json"}),
    );
    assert_eq!(inspected["summary"]["name"], "bracket", "{inspected}");

    let revision = run["revision"].as_u64().unwrap();
    let referenced = call(
        &mut s,
        "reference_resource",
        json!({"document": doc, "path": "industrial-localization/saved.ovpattern.json", "expected_revision": revision}),
    );
    assert_eq!(referenced["node"], "bracket_model", "{referenced}");
    assert_eq!(referenced["path"], "saved.ovpattern.json");
    assert_eq!(referenced["revision"], revision + 1);
    let run = call(&mut s, "run_workflow", json!({"document": doc}));
    assert_eq!(run["status"], "completed", "{run}");
    let output = call(
        &mut s,
        "get_output",
        json!({"document": doc, "node": "bracket_model", "port": "model"}),
    );
    assert!(output.to_string().contains("925fccbb83c882f6"), "{output}");
}

/// A pattern's template and the searched image are different acquisitions
/// in different frames: they relate only through a match, found in the
/// searched image. With one bracket every pose of the run agrees; with two
/// the relation is ambiguous until the agent picks a match.
#[cfg(feature = "opencv")]
#[test]
fn the_template_and_the_searched_image_relate_through_a_chosen_match() {
    let root = workspace("pattern-views");
    let dir = root.join("industrial-localization");
    // Two copies of the reference image side by side: two brackets.
    let reference = std::fs::read(dir.join("reference.pgm")).unwrap();
    let header = b"P5\n260 220\n255\n";
    assert!(reference.starts_with(header));
    let pixels = &reference[header.len()..];
    let mut two = b"P5\n520 220\n255\n".to_vec();
    for row in pixels.as_chunks::<260>().0 {
        two.extend_from_slice(row);
        two.extend_from_slice(row);
    }
    std::fs::write(dir.join("two.pgm"), two).unwrap();

    let mut s = service(&root, Permission::Run);
    let doc = open(
        &mut s,
        "industrial-localization/industrial_localization.ovflow.json",
    );
    let revision = call(
        &mut s,
        "run_workflow",
        json!({"document": doc, "inputs": {"image_path": "rotated.pgm"}}),
    )["revision"]
        .as_u64()
        .unwrap();
    let edited = call(
        &mut s,
        "edit_workflow",
        json!({"document": doc, "expected_revision": revision, "operations": [
            {"op": "add_node", "node_type": "std.pattern_model.fields", "id": "parts", "position": null},
            {"op": "connect", "from_node": "model", "from_port": "model", "to_node": "parts", "to_port": "value"},
            {"op": "set_binding", "node": "find", "port": "max_matches", "binding": {"const": 4}}
        ]}),
    );
    assert_eq!(edited["outcome"]["applied"], true, "{edited}");
    let handles = |run: &Value| -> (u64, u64) {
        let images = run["images"].as_array().unwrap();
        let of = |node: &str| {
            images
                .iter()
                .find(|i| i["node"] == node)
                .unwrap_or_else(|| panic!("{node} in {run}"))["image"]
                .as_u64()
                .unwrap()
        };
        (of("parts"), of("load"))
    };

    let one = call(
        &mut s,
        "run_workflow",
        json!({"document": doc, "inputs": {"image_path": "rotated.pgm"}}),
    );
    assert_eq!(one["outputs"]["outcome"]["value"], "good", "{one}");
    assert!(
        one["spatial"]["placements"]
            .to_string()
            .contains("\"index\":0"),
        "a match is a placement"
    );
    let (template, searched) = handles(&one);
    let relation = call(
        &mut s,
        "relate_images",
        json!({"document": doc, "a": template, "b": searched}),
    )["relation"]
        .clone();
    assert_eq!(relation["kind"], "placed", "{relation}");
    // The template's origin pixel (its centre) lands on the match.
    let m = &relation["a_to_b"];
    let f = |k: &str| m[k].as_f64().unwrap();
    // The template's origin is its centre: half its size.
    let size = one["images"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["node"] == "parts")
        .unwrap()["width"]
        .as_f64()
        .unwrap();
    let (cx, cy) = (size / 2.0, size / 2.0);
    let (x, y) = (
        f("a") * cx + f("b") * cy + f("tx"),
        f("c") * cx + f("d") * cy + f("ty"),
    );
    let (mx, my) = (
        one["outputs"]["x"]["value"].as_f64().unwrap(),
        one["outputs"]["y"]["value"].as_f64().unwrap(),
    );
    assert!(
        (x - mx).abs() < 0.5 && (y - my).abs() < 0.5,
        "({x}, {y}) vs the match ({mx}, {my})"
    );
    assert_eq!(
        relation["view"]["exact"], false,
        "the bracket is turned: views follow centre and scale only"
    );

    let two = call(
        &mut s,
        "run_workflow",
        json!({"document": doc, "inputs": {"image_path": "two.pgm"}}),
    );
    let matches = two["spatial"]["placements"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["node"] == "find" && p["port"] == "matches")
        .count();
    assert!(
        matches >= 2,
        "both brackets are found: {}",
        two["outputs"]["matches"]
    );
    let (template, searched) = handles(&two);
    let relation = call(
        &mut s,
        "relate_images",
        json!({"document": doc, "a": template, "b": searched}),
    )["relation"]
        .clone();
    assert_eq!(relation["kind"], "unrelated", "{relation}");
    assert_eq!(relation["problem"]["code"], "ambiguous-placement");
    let candidates = relation["candidates"].as_array().unwrap();
    assert!(
        candidates
            .iter()
            .any(|c| c["node"] == "find" && c["index"] == 1),
        "{relation}"
    );
    let chosen = call(
        &mut s,
        "relate_images",
        json!({"document": doc, "a": template, "b": searched, "through": {"node": "find", "port": "matches", "index": 1}}),
    )["relation"]
        .clone();
    assert_eq!(chosen["kind"], "placed", "{chosen}");
    assert_eq!(chosen["via"]["index"], 1);
    // Through match 1, the template's origin lands on that match.
    let placement = two["spatial"]["placements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["node"] == "find" && p["index"] == 1)
        .unwrap()["placement"]
        .clone();
    let m = &chosen["a_to_b"];
    let f = |k: &str| m[k].as_f64().unwrap();
    let (x, y) = (
        f("a") * cx + f("b") * cy + f("tx"),
        f("c") * cx + f("d") * cy + f("ty"),
    );
    let (px, py) = (
        placement["x"].as_f64().unwrap(),
        placement["y"].as_f64().unwrap(),
    );
    assert!(
        (x - px).abs() < 1e-6 && (y - py).abs() < 1e-6,
        "({x}, {y}) vs ({px}, {py})"
    );
}

/// The M6 demonstration through the agent tools: the code extension is
/// discoverable, an agent runs the inspection, changes a tolerance through
/// an edit command and sees the outcome follow, benchmarks it without
/// diagnostics and runs the dataset.
#[test]
fn an_agent_inspects_edits_and_benchmarks_the_industrial_demonstration() {
    let root = workspace("industrial");
    let mut s = service(&root, Permission::Run);
    let found = call(
        &mut s,
        "search_catalog",
        json!({"kind": "nodes", "query": "code"}),
    );
    assert!(found.to_string().contains("codes.read"), "{found}");

    let doc = open(
        &mut s,
        "industrial-inspection/industrial_inspection.ovflow.json",
    );
    let run = call(
        &mut s,
        "run_workflow",
        json!({"document": doc, "inputs": {"image_path": "small_hole.pgm"}}),
    );
    assert_eq!(run["status"], "completed", "{run}");
    assert_eq!(run["outputs"]["outcome"]["value"], "bad");
    assert_eq!(run["outputs"]["hole_ok"]["value"], false);
    let diameter = run["outputs"]["hole_diameter"]["value"].as_f64().unwrap();
    assert!((diameter - 42.0).abs() < 0.1, "{diameter}");
    // The label is read by the extension: text and raw bytes.
    let codes = run["outputs"]["codes"]["value"].to_string();
    assert!(
        codes.contains("4006381333931") && codes.contains("raw_bytes"),
        "{codes}"
    );
    assert!(!run["spatial"]["overlays"].as_array().unwrap().is_empty());

    // A nominal of 42 px makes the same part good: an edit command, not a
    // new file.
    let revision = call(&mut s, "list_documents", json!({}))["items"][0]["revision"].clone();
    let applied = call(
        &mut s,
        "edit_workflow",
        json!({"document": doc, "expected_revision": revision, "operations": [{
            "op": "set_variable",
            "id": "hole_nominal",
            "variable": {"name": "Hole Diameter", "type": "core.float",
                         "scope": "configuration", "value": 42.0,
                         "description": "Nominal hole diameter (px)."}
        }]}),
    );
    assert_eq!(applied["outcome"]["applied"], true, "{applied}");
    let run = call(
        &mut s,
        "run_workflow",
        json!({"document": doc, "inputs": {"image_path": "small_hole.pgm"}, "diagnostics": "off"}),
    );
    assert_eq!(
        run["outputs"]["outcome"]["value"], "good",
        "{}",
        run["outputs"]
    );
    // At `off` the caliper profiles of the find tools, which nothing reads,
    // are not computed, and the agent is told so.
    let omitted = run["omitted_diagnostics"].to_string();
    assert!(
        omitted.contains("\"hole\"") && omitted.contains("profiles"),
        "{omitted}"
    );
    let hole = call(
        &mut s,
        "get_output",
        json!({"document": doc, "node": "hole", "port": "profiles"}),
    );
    assert_eq!(hole["omitted_diagnostics"], json!(["profiles"]), "{hole}");
    let full = call(
        &mut s,
        "run_workflow",
        json!({"document": doc, "inputs": {"image_path": "small_hole.pgm"}}),
    );
    assert_eq!(full["omitted_diagnostics"], json!([]));
    assert_eq!(
        full["outputs"], run["outputs"],
        "results do not depend on the level"
    );

    let bench = call(
        &mut s,
        "benchmark_workflow",
        json!({"document": doc, "iterations": 2, "warmup": 1, "diagnostics": "off",
               "inputs": {"image_path": "nominal.pgm"}}),
    );
    assert!(bench.to_string().contains("median"), "{bench}");
    let wrong = fail(
        &mut s,
        "run_workflow",
        json!({"document": doc, "diagnostics": "everything"}),
    );
    assert_eq!(wrong.code, "invalid-arguments");

    let report = call(
        &mut s,
        "run_batch",
        json!({"document": doc, "dataset": "industrial-inspection/parts.ovdata.json",
               "input": "image_path", "outcome": "outcome"}),
    )["report"]
        .clone();
    assert_eq!(report["counts"]["invalid"], 1, "{report}");
    // The edited nominal (42) turns every 44 px hole bad except the small one.
    assert_eq!(report["counts"]["by_outcome"]["good"], 1, "{report}");
}

/// An agent builds a vision inspection from nothing: it finds the tool in
/// the catalog, creates an empty document, adds an input, nodes, bindings,
/// a variable and outputs in one edit transaction, runs it on a part with
/// known ground truth, sees the overlays and saves the file.
#[test]
fn an_agent_builds_a_vision_inspection_from_an_empty_document() {
    let root = workspace("from-empty");
    let mut s = service(&root, Permission::Write);
    let found = call(
        &mut s,
        "search_catalog",
        json!({"kind": "nodes", "query": "find circle"}),
    );
    assert!(found.to_string().contains("std.find.circle"), "{found}");
    let created = call(&mut s, "new_workflow", json!({"name": "Hole check"}));
    let doc = created["document"].as_str().unwrap().to_owned();
    let revision = created["revision"].clone();
    let image = root.join("industrial-inspection").join("small_hole.pgm");
    let edited = call(
        &mut s,
        "edit_workflow",
        json!({"document": doc, "expected_revision": revision, "operations": [
            {"op": "set_workflow_input", "id": "image_path",
             "input": {"type": "core.string", "description": "The part image."}},
            {"op": "set_variable", "id": "expected", "variable": {
                "name": "Expected Hole", "type": "std.circle", "scope": "configuration",
                "value": {"center": {"frame": "image", "x": 180, "y": 170}, "radius": 22},
                "description": "Where the hole should be."}},
            {"op": "add_node", "node_type": "std.image.load", "id": "load", "position": null},
            {"op": "set_binding", "node": "load", "port": "path", "binding": {"input": "image_path"}},
            {"op": "add_node", "node_type": "std.find.circle", "id": "hole", "position": null},
            {"op": "connect", "from_node": "load", "from_port": "image", "to_node": "hole", "to_port": "image"},
            {"op": "set_binding", "node": "hole", "port": "region", "binding": {"variable": "expected"}},
            {"op": "set_binding", "node": "hole", "port": "calipers", "binding": {"const": 24}},
            {"op": "set_binding", "node": "hole", "port": "search_length", "binding": {"const": 12}},
            {"op": "set_binding", "node": "hole", "port": "transition", "binding": {"const": "dark_to_light"}},
            {"op": "add_node", "node_type": "std.value.identity", "id": "diameter", "position": null},
            {"op": "set_binding", "node": "diameter", "port": "value", "binding": {
                "expression": "if $hole.valid then ($hole.circle ?? expected).radius * 2.0 else -1.0"}},
            {"op": "set_workflow_output", "id": "diameter", "output": {
                "type": "core.float", "source": {"node": "diameter", "port": "result"}}},
            {"op": "set_workflow_output", "id": "circle", "output": {
                "type": {"type": "core.optional", "args": ["std.circle"]},
                "source": {"node": "hole", "port": "circle"}}}
        ]}),
    );
    assert_eq!(edited["outcome"]["applied"], true, "{edited}");
    let run = call(
        &mut s,
        "run_workflow",
        json!({"document": doc, "inputs": {"image_path": image.to_string_lossy()}}),
    );
    assert_eq!(run["status"], "completed", "{run}");
    // small_hole.pgm: a hole of 42 px (the nominal plate is unmoved).
    let diameter = run["outputs"]["diameter"]["value"].as_f64().unwrap();
    assert!((diameter - 42.0).abs() < 0.1, "{diameter}");
    assert!(!run["spatial"]["overlays"].as_array().unwrap().is_empty());
    let saved = call(
        &mut s,
        "save_workflow",
        json!({"document": doc, "path": "industrial-inspection/hole_check.ovflow.json"}),
    );
    assert!(saved.to_string().contains("hole_check"), "{saved}");
    let written = std::fs::read_to_string(
        root.join("industrial-inspection")
            .join("hole_check.ovflow.json"),
    )
    .unwrap();
    assert!(written.contains("std.find.circle") && !written.contains("position"));
}

/// Features through the agent tools: an agent builds detection, matching
/// and registration between a part and the same part turned by 25° about
/// its centre. Turning keeps the frame, so the keypoints of both are where
/// the features are on the part and the registration in the frame is the
/// identity: a wrong placement anywhere along the way would show here.
#[cfg(feature = "opencv")]
#[test]
fn an_agent_registers_a_turned_part_by_features() {
    let root = workspace("features");
    let mut s = service(&root, Permission::Run);
    let found = call(
        &mut s,
        "search_catalog",
        json!({"kind": "nodes", "extension": "openvision.opencv", "query": "orb"}),
    );
    assert_eq!(found["items"][0]["id"], "opencv.features2d.orb", "{found}");
    let created = call(&mut s, "new_workflow", json!({"name": "Registration"}));
    let doc = created["document"].as_str().unwrap().to_owned();
    let image = root.join("industrial-inspection").join("nominal.pgm");
    let detect = |id: &str, source: &str| {
        vec![
            json!({"op": "add_node", "node_type": "opencv.features2d.orb", "id": id, "position": null}),
            json!({"op": "connect", "from_node": source, "from_port": "image", "to_node": id, "to_port": "image"}),
            json!({"op": "set_binding", "node": id, "port": "max_features", "binding": {"const": 800}}),
        ]
    };
    let mut operations = vec![
        json!({"op": "add_node", "node_type": "std.image.load", "id": "load", "position": null}),
        json!({"op": "set_binding", "node": "load", "port": "path", "binding": {"const": image.to_string_lossy()}}),
        json!({"op": "add_node", "node_type": "std.image.rotate", "id": "turned", "position": null}),
        json!({"op": "connect", "from_node": "load", "from_port": "image", "to_node": "turned", "to_port": "image"}),
        json!({"op": "set_binding", "node": "turned", "port": "angle", "binding": {"const": {"value": 25, "unit": "deg"}}}),
    ];
    operations.extend(detect("a", "load"));
    operations.extend(detect("b", "turned"));
    operations.extend([
        json!({"op": "add_node", "node_type": "std.features.match", "id": "match", "position": null}),
        json!({"op": "connect", "from_node": "a", "from_port": "descriptors", "to_node": "match", "to_port": "query"}),
        json!({"op": "connect", "from_node": "b", "from_port": "descriptors", "to_node": "match", "to_port": "train"}),
        json!({"op": "set_binding", "node": "match", "port": "cross_check", "binding": {"const": true}}),
        json!({"op": "add_node", "node_type": "std.features.matched_points", "id": "pairs", "position": null}),
        json!({"op": "connect", "from_node": "match", "from_port": "matches", "to_node": "pairs", "to_port": "matches"}),
        json!({"op": "connect", "from_node": "a", "from_port": "keypoints", "to_node": "pairs", "to_port": "query_keypoints"}),
        json!({"op": "connect", "from_node": "b", "from_port": "keypoints", "to_node": "pairs", "to_port": "train_keypoints"}),
        json!({"op": "add_node", "node_type": "std.features.estimate_transform", "id": "register", "position": null}),
        json!({"op": "connect", "from_node": "pairs", "from_port": "query_points", "to_node": "register", "to_port": "from_points"}),
        json!({"op": "connect", "from_node": "pairs", "from_port": "train_points", "to_node": "register", "to_port": "to_points"}),
        json!({"op": "set_workflow_output", "id": "valid", "output": {
            "type": "core.bool", "source": {"node": "register", "port": "valid"}}}),
        json!({"op": "set_workflow_output", "id": "affine", "output": {
            "type": {"type": "core.optional", "args": ["std.affine2d"]},
            "source": {"node": "register", "port": "affine"}}}),
    ]);
    let edited = call(
        &mut s,
        "edit_workflow",
        json!({"document": doc, "expected_revision": created["revision"], "operations": operations}),
    );
    assert_eq!(edited["outcome"]["applied"], true, "{edited}");
    let run = call(&mut s, "run_workflow", json!({"document": doc}));
    assert_eq!(run["status"], "completed", "{run}");
    assert_eq!(run["outputs"]["valid"]["value"], true, "{}", run["outputs"]);
    let affine = &run["outputs"]["affine"]["value"]["value"];
    let field = |name: &str| {
        affine["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["name"] == name)
            .and_then(|f| f["value"].as_f64())
            .unwrap_or_else(|| panic!("{affine}"))
    };
    let [a, b, c, d, tx, ty] = ["a", "b", "c", "d", "tx", "ty"].map(field);
    // The identity up to ORB's accuracy (docs/features.md: 1.22 px corner
    // error on a known similarity): every corner of the 640 × 480 image and
    // its centre move by less than 2 px.
    for (x, y) in [
        (0.0, 0.0),
        (640.0, 0.0),
        (0.0, 480.0),
        (640.0, 480.0),
        (320.0, 240.0),
    ] {
        let moved = (a * x + b * y + tx - x).hypot(c * x + d * y + ty - y);
        assert!(moved < 2.0, "({x}, {y}) moves {moved} px: {affine}");
    }
}

/// A fixture from a registration (criterion 33): an agent registers the
/// reference plate to a moved one by ORB features, maps two points of the
/// reference through the registration, makes the part frame from them and
/// a fixture in the moved image. The plate in `moved.pgm` is drawn at
/// (331.5, 228.2), turned 3.5°; in the reference at (320, 240), 0°.
#[cfg(feature = "opencv")]
#[test]
fn an_agent_builds_a_fixture_from_a_feature_registration() {
    let root = workspace("registration-fixture");
    let mut s = service(&root, Permission::Run);
    let created = call(
        &mut s,
        "new_workflow",
        json!({"name": "Fixture by registration"}),
    );
    let doc = created["document"].as_str().unwrap().to_owned();
    let dir = root.join("industrial-inspection");
    let point = |x: f64, y: f64| json!({"const": {"frame": "image", "x": x, "y": y}});
    let mut operations = Vec::new();
    for (id, file) in [("reference", "reference.pgm"), ("moved", "moved.pgm")] {
        let detector = format!("{id}_orb");
        operations.extend([
            json!({"op": "add_node", "node_type": "std.image.load", "id": id, "position": null}),
            json!({"op": "set_binding", "node": id, "port": "path", "binding": {"const": dir.join(file).to_string_lossy()}}),
            json!({"op": "add_node", "node_type": "opencv.features2d.orb", "id": detector, "position": null}),
            json!({"op": "connect", "from_node": id, "from_port": "image", "to_node": detector, "to_port": "image"}),
            json!({"op": "set_binding", "node": detector, "port": "max_features", "binding": {"const": 1000}}),
        ]);
    }
    operations.extend([
        json!({"op": "add_node", "node_type": "std.features.match", "id": "match", "position": null}),
        json!({"op": "connect", "from_node": "reference_orb", "from_port": "descriptors", "to_node": "match", "to_port": "query"}),
        json!({"op": "connect", "from_node": "moved_orb", "from_port": "descriptors", "to_node": "match", "to_port": "train"}),
        json!({"op": "set_binding", "node": "match", "port": "cross_check", "binding": {"const": true}}),
        json!({"op": "add_node", "node_type": "std.features.matched_points", "id": "pairs", "position": null}),
        json!({"op": "connect", "from_node": "match", "from_port": "matches", "to_node": "pairs", "to_port": "matches"}),
        json!({"op": "connect", "from_node": "reference_orb", "from_port": "keypoints", "to_node": "pairs", "to_port": "query_keypoints"}),
        json!({"op": "connect", "from_node": "moved_orb", "from_port": "keypoints", "to_node": "pairs", "to_port": "train_keypoints"}),
        json!({"op": "add_node", "node_type": "std.features.estimate_transform", "id": "register", "position": null}),
        json!({"op": "connect", "from_node": "pairs", "from_port": "query_points", "to_node": "register", "to_port": "from_points"}),
        json!({"op": "connect", "from_node": "pairs", "from_port": "train_points", "to_node": "register", "to_port": "to_points"}),
    ]);
    // The plate's centre and a point on its x axis in the reference.
    for (id, x, y) in [("origin", 320.0, 240.0), ("axis", 420.0, 240.0)] {
        operations.extend([
            json!({"op": "add_node", "node_type": "std.homography.map_point", "id": id, "position": null}),
            json!({"op": "connect", "from_node": "register", "from_port": "transform", "to_node": id, "to_port": "homography"}),
            json!({"op": "set_binding", "node": id, "port": "point", "binding": point(x, y)}),
        ]);
    }
    operations.extend([
        json!({"op": "add_node", "node_type": "std.transform.from_points", "id": "pose", "position": null}),
        json!({"op": "connect", "from_node": "origin", "from_port": "point", "to_node": "pose", "to_port": "origin"}),
        json!({"op": "connect", "from_node": "axis", "from_port": "point", "to_node": "pose", "to_port": "x_axis"}),
        json!({"op": "set_binding", "node": "pose", "port": "frame", "binding": {"const": "part"}}),
        json!({"op": "add_node", "node_type": "std.fixture.found_in", "id": "fixture", "position": null}),
        json!({"op": "connect", "from_node": "pose", "from_port": "transform", "to_node": "fixture", "to_port": "pose"}),
        json!({"op": "connect", "from_node": "moved", "from_port": "image", "to_node": "fixture", "to_port": "image"}),
        json!({"op": "add_node", "node_type": "std.fixture.pose_for", "id": "placed", "position": null}),
        json!({"op": "connect", "from_node": "fixture", "from_port": "fixture", "to_node": "placed", "to_port": "fixture"}),
        json!({"op": "connect", "from_node": "moved", "from_port": "image", "to_node": "placed", "to_port": "image"}),
        json!({"op": "set_workflow_output", "id": "valid", "output": {
            "type": "core.bool", "source": {"node": "register", "port": "valid"}}}),
        json!({"op": "set_workflow_output", "id": "part", "output": {
            "type": "std.transform2d", "source": {"node": "placed", "port": "transform"}}}),
    ]);
    let edited = call(
        &mut s,
        "edit_workflow",
        json!({"document": doc, "expected_revision": created["revision"], "operations": operations}),
    );
    assert_eq!(edited["outcome"]["applied"], true, "{edited}");
    let run = call(&mut s, "run_workflow", json!({"document": doc}));
    assert_eq!(run["status"], "completed", "{run}");
    assert_eq!(run["outputs"]["valid"]["value"], true, "{}", run["outputs"]);
    let part = &run["outputs"]["part"]["value"];
    let field = |name: &str| {
        part["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["name"] == name)
            .map(|f| f["value"].clone())
            .unwrap_or_else(|| panic!("{name}: {part}"))
    };
    assert_eq!(field("from"), "part", "{part}");
    assert_eq!(field("to"), "image", "{part}");
    let (x, y) = (field("x").as_f64().unwrap(), field("y").as_f64().unwrap());
    let angle = field("angle");
    assert_eq!(angle["unit"], "deg", "{part}");
    let angle = angle["value"].as_f64().unwrap();
    // ORB features on a synthetic plate: within 1 px and 0.3° of the drawn pose.
    assert!((x - 331.5).hypot(y - 228.2) < 1.0, "({x}, {y}): {part}");
    assert!((angle - 3.5).abs() < 0.3, "{angle}: {part}");
}

/// An agent runs a tensor workflow, reads the tensor as a bounded summary
/// (never its elements), saves it as a resource, inspects its statistics
/// and references it from the workflow, which then loads it.
#[test]
fn an_agent_inspects_saves_and_reloads_a_tensor() {
    let root = workspace("tensors");
    let mut s = service(&root, Permission::Write);
    let doc = open(&mut s, "tensors/tensor_preprocessing.ovflow.json");
    let run = call(
        &mut s,
        "run_workflow",
        json!({"document": doc, "inputs": {"image_path": "sample.ppm"}}),
    );
    assert_eq!(run["status"], "completed", "{run}");
    let output = call(
        &mut s,
        "get_output",
        json!({"document": doc, "node": "normalized", "port": "tensor"}),
    );
    let text = output.to_string();
    assert!(text.contains("\"shape\":[1,3,4,4]"), "{text}");
    assert!(text.contains("\"element\":\"f32\""), "{text}");
    assert!(
        text.len() < 2000,
        "a bounded summary, not 48 elements: {text}"
    );
    // A bounded window: batch 0, the red channel (4 × 4), four elements;
    // its mean is the workflow's own `red_mean` (ADR 0056).
    let window = call(
        &mut s,
        "inspect_tensor",
        json!({"document": doc, "node": "normalized", "port": "tensor", "index": [0, 0], "limit": 4}),
    );
    let w = &window["window"];
    assert_eq!(w["shape"], json!([4, 4]), "{window}");
    assert_eq!(
        (w["values"].as_array().unwrap().len(), w["total"].as_u64()),
        (4, Some(16))
    );
    assert_eq!(w["truncated"], true);
    let red = run["outputs"]["red_mean"]
        .as_f64()
        .or_else(|| run["outputs"]["red_mean"]["value"].as_f64())
        .unwrap_or_else(|| panic!("{}", run["outputs"]["red_mean"]));
    assert!(
        (w["statistics"]["mean"].as_f64().unwrap() - red).abs() < 1e-6,
        "{window} {red}"
    );
    // Histogram, strides and storage come with the window; a feature map
    // when asked (ADR 0059): the 4 × 4 red channel as 2 × 2 block means.
    assert_eq!(w["strides"], json!([48, 16, 4, 1]), "{window}");
    assert_eq!(w["storage"], "host", "{window}");
    assert_eq!(
        w["histogram"]["counts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c.as_u64().unwrap())
            .sum::<u64>(),
        16
    );
    let mapped = call(
        &mut s,
        "inspect_tensor",
        json!({"document": doc, "node": "normalized", "port": "tensor", "index": [0, 0], "limit": 0, "map": 2}),
    );
    let map = &mapped["feature_map"];
    assert_eq!(
        (
            map["rows"].as_u64(),
            map["cols"].as_u64(),
            map["block"].as_u64()
        ),
        (Some(2), Some(2), Some(2)),
        "{mapped}"
    );
    let cells: f64 = map["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .sum();
    assert!((cells / 4.0 - red).abs() < 1e-6, "{mapped}");
    let flat = fail(
        &mut s,
        "inspect_tensor",
        json!({"document": doc, "node": "normalized", "port": "tensor", "index": [0], "map": 2}),
    );
    assert!(
        flat.to_json().to_string().contains("invalid-index"),
        "{}",
        flat.to_json()
    );
    let missing = fail(
        &mut s,
        "inspect_tensor",
        json!({"document": doc, "node": "red", "port": "value"}),
    );
    assert!(
        missing.to_json().to_string().contains("tensor-unavailable"),
        "{}",
        missing.to_json()
    );
    let saved = call(
        &mut s,
        "export_resource",
        json!({"document": doc, "node": "normalized", "port": "tensor", "path": "tensors/pixels.ovtensor.json"}),
    );
    assert_eq!(saved["format"]["format"], "openvision.tensor", "{saved}");
    let inspected = call(
        &mut s,
        "inspect_resource",
        json!({"path": "tensors/pixels.ovtensor.json"}),
    );
    assert_eq!(inspected["summary"]["details"]["max"], "1", "{inspected}");
    assert_eq!(inspected["summary"]["details"]["nan"], "0", "{inspected}");
    let revision = run["revision"].as_u64().unwrap();
    let referenced = call(
        &mut s,
        "reference_resource",
        json!({"document": doc, "path": "tensors/pixels.ovtensor.json", "expected_revision": revision}),
    );
    let node = referenced["node"].as_str().unwrap().to_owned();
    let run = call(
        &mut s,
        "run_workflow",
        json!({"document": doc, "inputs": {"image_path": "sample.ppm"}}),
    );
    assert_eq!(run["status"], "completed", "{run}");
    let loaded = call(
        &mut s,
        "get_output",
        json!({"document": doc, "node": node, "port": "tensor"}),
    );
    assert!(
        loaded.to_string().contains("\"shape\":[1,3,4,4]"),
        "{loaded}"
    );
}

/// An agent discovers the inference backends and their devices, runs a
/// model through the generic node, and learns why an unavailable device
/// fails instead of falling back.
#[test]
fn an_agent_discovers_backends_and_runs_a_model() {
    let root = workspace("inference");
    let mut s = service(&root, Permission::Write);
    let found = call(&mut s, "search_catalog", json!({"kind": "backends"}));
    let text = found.to_string();
    assert!(text.contains("example.reference"), "{text}");
    assert!(text.contains("example-accelerator:0"), "{text}");
    let doc = open(&mut s, "inference/reference_inference.ovflow.json");
    let run = call(&mut s, "run_workflow", json!({"document": doc}));
    assert_eq!(run["status"], "completed", "{run}");
    let totals = run["outputs"]["totals"].to_string();
    assert!(
        totals.contains("322.5") && totals.contains("655.5"),
        "{totals}"
    );
    let run = call(
        &mut s,
        "run_workflow",
        json!({"document": doc, "inputs": {"device": "example-accelerator:0"}}),
    );
    assert_eq!(run["status"], "failed", "{run}");
    assert!(run.to_string().contains("device-unavailable"), "{run}");
}

/// With ONNX Runtime (`--features onnx`, library from env.sh): an agent
/// finds the backend available, inspects the model's schema and runs it.
#[cfg(feature = "onnx")]
#[test]
fn an_agent_runs_an_onnx_model_with_onnx_runtime() {
    let root = workspace("onnx");
    let mut s = service(&root, Permission::Write);
    let found = call(
        &mut s,
        "search_catalog",
        json!({"kind": "backends", "query": "onnx"}),
    );
    let text = found.to_string();
    assert!(
        text.contains("openvision.onnx") && text.contains("\"available\""),
        "{text}"
    );
    let doc = open(&mut s, "onnx-inference/onnx_inference.ovflow.json");
    let run = call(&mut s, "run_workflow", json!({"document": doc}));
    assert_eq!(run["status"], "completed", "{run}");
    let totals = run["outputs"]["totals"].to_string();
    assert!(
        totals.contains("322.5") && totals.contains("655.5"),
        "{totals}"
    );
    assert!(
        run["outputs"]["provider"]
            .to_string()
            .contains("CPUExecutionProvider"),
        "{run}"
    );
}

/// A model resource whose decoder an extension registers (ADR 0058): an
/// agent writes its starter workflow, opens and runs it; the extension's
/// decoder answers like a built-in one.
#[cfg(feature = "onnx")]
#[test]
fn an_agent_tries_a_model_decoded_by_an_extension() {
    let root = workspace("extension-decoder");
    let mut s = service(&root, Permission::Write);
    let written = call(
        &mut s,
        "create_starter_workflow",
        json!({"resource": "extension-decoder/brightness_margin.ovmodel.json", "path": "extension-decoder/try_margin.ovflow.json"}),
    );
    assert!(written.to_string().contains("try_margin"), "{written}");
    let doc = open(&mut s, "extension-decoder/try_margin.ovflow.json");
    let run = call(
        &mut s,
        "run_workflow",
        json!({"document": doc, "inputs": {"image_path": "parts.pgm"}}),
    );
    assert_eq!(run["status"], "completed", "{run}");
    assert_eq!(run["outputs"]["label"]["value"], "dark", "{run}");
    assert_eq!(run["outputs"]["ambiguous"]["value"], false, "{run}");
    let margin = run["outputs"]["margin"]["value"].as_f64().unwrap();
    assert!(
        (margin - 12.0 * (0.5 - 55.0 / 255.0)).abs() < 1e-4,
        "{margin}"
    );
}

/// The whole model lifecycle through MCP: import (describe and export a
/// model resource), inspect it, generate a typed function with the
/// `openvision.ai.model_function` tool, apply it to a workflow as edit
/// commands, call it, run.
#[test]
fn an_agent_imports_a_model_and_uses_it_through_a_typed_function() {
    let root = workspace("model-lifecycle");
    std::fs::create_dir_all(root.join("inference/store")).unwrap();
    let mut s = service(&root, Permission::Write);
    let import = open(&mut s, "inference/import_model.ovflow.json");
    let run = call(&mut s, "run_workflow", json!({"document": import}));
    assert_eq!(run["status"], "completed", "{run}");
    let saved = call(
        &mut s,
        "export_resource",
        json!({"document": import, "node": "describe", "port": "model", "path": "inference/store/affine_v1.ovmodel.json"}),
    );
    assert_eq!(saved["format"]["format"], "openvision.model", "{saved}");
    let inspected = call(
        &mut s,
        "inspect_resource",
        json!({"path": "inference/store/affine_v1.ovmodel.json"}),
    );
    let details = &inspected["summary"]["details"];
    assert_eq!(details["id"], "example.affine", "{inspected}");
    let sha = inspected["summary"]["checksum"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(sha.starts_with("sha256:"), "{sha}");

    let tool = ov_mcp::tools::agent_tool_name("openvision.ai.model_function");
    let function = call(
        &mut s,
        &tool,
        json!({"path": "store/affine_v1.ovmodel.json", "id": details["id"], "version": details["version"],
               "sha256": sha, "schema": details["schema"]}),
    );
    let function = &function["result"];
    let subgraph = function["subgraph"].as_str().unwrap().to_string();
    let opened = call(
        &mut s,
        "open_workflow",
        json!({"path": "inference/reference_inference.ovflow.json"}),
    );
    let doc = opened["document"].as_str().unwrap().to_owned();
    let revision = opened["revision"].as_u64().unwrap();
    let mut operations = function["operations"].as_array().unwrap().clone();
    operations.push(json!({"op": "insert_node", "id": "run_model",
        "node": {"call": subgraph, "inputs": {
            "x": {"connection": {"node": "x", "port": "tensor"}},
            "scale": {"connection": {"node": "scale", "port": "tensor"}}}}}));
    operations.push(json!({"op": "set_workflow_output", "id": "model_total",
        "output": {"type": "core.tensor", "source": {"node": "run_model", "port": "total"}}}));
    let edited = call(
        &mut s,
        "edit_workflow",
        json!({"document": doc, "operations": operations, "expected_revision": revision, "policy": "executable"}),
    );
    assert_eq!(edited["outcome"]["applied"], true, "{edited}");
    assert_eq!(edited["outcome"]["executable"], true, "{edited}");
    let run = call(&mut s, "run_workflow", json!({"document": doc}));
    assert_eq!(run["status"], "completed", "{run}");
    let total = run["outputs"]["model_total"].to_string();
    assert!(
        total.contains("322.5") && total.contains("655.5"),
        "{total}"
    );
}

/// The Model Manager's operation through MCP (ADR 0057): the options'
/// schema is listed, creating is previewed without writing, a model file
/// becomes a verified model resource, an invalid id is refused with its
/// code, existing files are not replaced, and a read profile may preview
/// but not create.
#[test]
fn an_agent_creates_a_model_resource_from_a_model_file() {
    let root = workspace("model-create");
    std::fs::create_dir_all(root.join("inference/store")).unwrap();
    let mut s = service(&root, Permission::Write);
    let formats = call(&mut s, "list_resource_formats", json!({}));
    let model = formats["formats"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["format"]["format"] == "openvision.model")
        .cloned()
        .unwrap();
    assert_eq!(
        model["format"]["source"]["options"]["required"],
        json!(["id", "version"]),
        "{model}"
    );
    let options = json!({"id": "example.affine", "version": "2.0.0", "task": "embedding",
        "labels": ["first", "second", "third"], "licence": "Apache-2.0", "source": "examples/inference"});
    let preview = call(
        &mut s,
        "preview_resource",
        json!({"format": "openvision.model", "source": "inference/affine.exmodel.json", "options": options}),
    );
    let tables = preview["summary"]["tables"].as_array().unwrap();
    let inputs = tables.iter().find(|t| t["title"] == "Inputs").unwrap();
    assert_eq!(
        inputs["rows"][0],
        json!(["x", "f32", "[batch × 3]"]),
        "{preview}"
    );
    assert!(!root.join("inference/store/affine.ovmodel.json").exists());
    let created = call(
        &mut s,
        "create_resource",
        json!({"source": "inference/affine.exmodel.json", "path": "inference/store/affine.ovmodel.json", "options": options}),
    );
    assert_eq!(
        created["summary"]["details"]["version"], "2.0.0",
        "{created}"
    );
    assert_eq!(created["files"].as_array().unwrap().len(), 3, "{created}");
    let inspected = call(
        &mut s,
        "inspect_resource",
        json!({"path": "inference/store/affine.ovmodel.json"}),
    );
    assert_eq!(inspected["summary"]["details"]["task"], "embedding");
    assert_eq!(
        inspected["summary"]["checksum"],
        created["summary"]["checksum"]
    );
    let again = fail(
        &mut s,
        "create_resource",
        json!({"source": "inference/affine.exmodel.json", "path": "inference/store/affine.ovmodel.json", "options": options}),
    );
    assert_eq!(again.code, "resource-exists");
    let bad = fail(
        &mut s,
        "preview_resource",
        json!({"format": "openvision.model", "source": "inference/affine.exmodel.json", "options": {"id": "Not An Id", "version": "1"}}),
    );
    assert_eq!(bad.code, "invalid-model-id");
    // Presets are listed with the source (SDK 0.11); a model resource with
    // no postprocessing has no decoder for a starter workflow.
    let presets: Vec<&str> = model["format"]["source"]["presets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].as_str().unwrap())
        .collect();
    assert!(
        presets.contains(&"imagenet_caffe") && presets.contains(&"ppocr_recognition"),
        "{presets:?}"
    );
    let starter = fail(
        &mut s,
        "create_starter_workflow",
        json!({"resource": "inference/store/affine.ovmodel.json", "path": "inference/store/try.ovflow.json"}),
    );
    assert_eq!(starter.code, "no-postprocessing");
    let mut reader = service(&root, Permission::Read);
    call(
        &mut reader,
        "preview_resource",
        json!({"format": "openvision.model", "source": "inference/affine.exmodel.json", "options": options}),
    );
    let refused = fail(
        &mut reader,
        "create_resource",
        json!({"source": "inference/affine.exmodel.json", "path": "inference/store/other.ovmodel.json", "options": options}),
    );
    assert_ne!(refused.code, "resource-exists", "{}", refused.code);
}

/// D2 and D3 of the real-world showcase (`scripts/plot-probe.mjs`,
/// `scripts/mcp-preview.mjs`): the same find tool at the top level and
/// inside a called subgraph lists its plots under both paths and each is
/// plotted; an image inside an optional output is listed with its path
/// and previewed through `get_image`.
#[test]
fn nested_plots_and_images_inside_values_reach_an_agent() {
    let root = workspace("nested-results");
    let dir = root.join("probe");
    std::fs::create_dir_all(&dir).unwrap();
    let mut pgm = b"P5\n60 60\n255\n".to_vec();
    for y in 0..60 {
        for x in 0..60 {
            let d =
                ((f64::from(x) + 0.5 - 30.0).powi(2) + (f64::from(y) + 0.5 - 30.0).powi(2)).sqrt();
            pgm.push(if d < 10.0 { 30 } else { 220 });
        }
    }
    std::fs::write(dir.join("disc.pgm"), pgm).unwrap();
    let region = json!({"center": {"x": 30, "y": 30, "frame": "image"}, "radius": 10});
    let workflow = json!({
      "format": "openvision.workflow", "format_version": 3, "name": "Plot probe",
      "inputs": {},
      "outputs": {
        "valid": {"type": "core.bool", "source": {"node": "hole", "port": "valid"}},
        "inner_valid": {"type": "core.bool", "source": {"node": "inner", "port": "valid"}},
        "difference": {"type": {"type": "core.optional", "args": [{"type": "core.image"}]},
                       "source": {"node": "some", "port": "optional"}}
      },
      "subgraphs": {"nested": {
        "inputs": {"image": {"type": "core.image"}},
        "outputs": {"valid": {"type": "core.bool", "source": {"node": "hole", "port": "valid"}}},
        "nodes": {"hole": {"type": "std.find.circle", "type_version": 1, "inputs": {
          "image": {"input": "image"}, "region": {"const": region}}}}
      }},
      "nodes": {
        "load": {"type": "std.image.load", "type_version": 1, "inputs": {"path": {"const": "disc.pgm"}}},
        "hole": {"type": "std.find.circle", "type_version": 1, "inputs": {
          "image": {"connection": {"node": "load", "port": "image"}}, "region": {"const": region}}},
        "inner": {"call": "nested", "inputs": {"image": {"connection": {"node": "load", "port": "image"}}}},
        "some": {"type": "std.optional.some", "type_version": 1,
                 "inputs": {"value": {"connection": {"node": "load", "port": "image"}}}}
      }
    });
    std::fs::write(dir.join("probe.ovflow.json"), workflow.to_string()).unwrap();
    let mut s = service(&root, Permission::Run);
    let doc = open(&mut s, "probe/probe.ovflow.json");
    let run = call(&mut s, "run_workflow", json!({"document": doc}));
    assert_eq!(run["status"], "completed", "{run}");
    let plots = run["spatial"]["plots"].as_array().unwrap();
    let listed: Vec<&str> = plots
        .iter()
        .filter(|p| p["port"] == "profiles")
        .map(|p| p["node"].as_str().unwrap())
        .collect();
    assert_eq!(listed, ["hole", "inner/0/hole"], "{plots:?}");
    let top = call(
        &mut s,
        "plot_output",
        json!({"document": doc, "node": "hole", "port": "profiles", "index": 2}),
    );
    let nested = call(
        &mut s,
        "plot_output",
        json!({"document": doc, "node": "inner/0/hole", "port": "profiles", "index": 2}),
    );
    assert_eq!(top["plot"], nested["plot"]);
    assert_eq!(nested["node"], "inner/0/hole");
    let bad = fail(
        &mut s,
        "plot_output",
        json!({"document": doc, "node": "inner/x/hole", "port": "profiles"}),
    );
    assert!(bad.to_string().contains("node path"), "{bad}");
    // The optional image is listed with its path in the value and previewed.
    let images = run["images"].as_array().unwrap();
    let difference = images
        .iter()
        .find(|i| i["node"] == "some" && i["path"] == "?")
        .unwrap_or_else(|| panic!("{images:?}"));
    let handle = difference["image"].as_u64().unwrap();
    let preview = s
        .call(
            "get_image",
            json!({"document": doc, "image": handle, "max_dimension": 30}),
            None,
        )
        .unwrap();
    assert_eq!(preview.json["mapping"]["source_width"], 60);
    assert_eq!(preview.images.len(), 1);
}

/// G12 of the real-world showcase: a workflow is saved into folders that do
/// not exist yet when the agent asks for them, and only inside a root.
#[test]
fn save_workflow_creates_missing_folders_on_request_and_only_inside_a_root() {
    let root = workspace("create-folders");
    let mut s = service(&root, Permission::Write);
    let doc = open(&mut s, "guarded-log/guarded_log.ovflow.json");
    let target = "new/deeper/copy.ovflow.json";
    // Without the option the missing folder is refused, as before.
    let error = fail(
        &mut s,
        "save_workflow",
        json!({"document": doc, "path": target}),
    );
    assert_eq!(error.code, "not-found", "{}", error.to_json());
    assert!(!root.join("new").exists());
    // With it, the folders are created and the file is written.
    call(
        &mut s,
        "save_workflow",
        json!({"document": doc, "path": target, "create_folders": true}),
    );
    assert!(root.join(target).is_file());
    // Nothing is created outside the root, with `..` or an absolute path.
    let outside = root.parent().unwrap().join("ov-mcp-create-folders-outside");
    let _ = std::fs::remove_dir_all(&outside);
    for path in [
        "../ov-mcp-create-folders-outside/x/copy.ovflow.json".to_owned(),
        "new/../../ov-mcp-create-folders-outside/copy.ovflow.json".to_owned(),
        "missing/../../ov-mcp-create-folders-outside/copy.ovflow.json".to_owned(),
        // Inside the root, but not plain names (found by the showcase:
        // Windows resolves `x/..` without `x`).
        "new/x/../../escape/copy.ovflow.json".to_owned(),
        "new/./dot/copy.ovflow.json".to_owned(),
        outside
            .join("x/copy.ovflow.json")
            .to_string_lossy()
            .into_owned(),
    ] {
        let error = fail(
            &mut s,
            "save_workflow",
            json!({"document": doc, "path": path, "create_folders": true}),
        );
        assert!(
            matches!(
                error.code.as_str(),
                "path-outside-roots" | "invalid-arguments"
            ),
            "{path}: {}",
            error.to_json()
        );
    }
    assert!(!outside.exists());
    assert!(!root.join("missing").exists());
    assert!(!root.join("escape").exists() && !root.join("new/dot").exists());
}

#[test]
fn an_agent_finds_how_a_task_is_solved_and_starts_from_a_working_example() {
    let root = workspace("learning");
    let mut s = service(&root, Permission::Write);
    let examples = call(&mut s, "find_learning", json!({"kind": "example"}));
    assert!(examples["total"].as_u64().unwrap() >= 5, "{examples}");
    let methods = call(&mut s, "find_learning", json!({"query": "golden template"}));
    assert!(
        methods["found"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["kind"] == "node"),
        "{methods}"
    );
    let precision = call(
        &mut s,
        "read_learning",
        json!({"id": "openvision.example.precision"}),
    );
    assert!(
        !precision["files"].as_array().unwrap().is_empty(),
        "{precision}"
    );
    assert!(precision["entry"].get("figure").is_none());
    let copied = call(
        &mut s,
        "copy_example",
        json!({"id": "openvision.example.precision", "folder": "start/precision"}),
    );
    let written = copied["written"].as_array().unwrap();
    assert!(
        written
            .iter()
            .any(|w| w.as_str().unwrap().ends_with(".ovflow.json")),
        "{copied}"
    );
    let opened = copied["open"].as_str().unwrap().to_owned();
    assert!(opened.starts_with("start/precision/"), "{opened}");
    let doc = open(&mut s, &opened);
    let checked = call(
        &mut s,
        "inspect_workflow",
        json!({"document": doc, "view": "compact"}),
    );
    assert!(
        !checked.to_string().contains("\"severity\":\"error\""),
        "{checked}"
    );
    // Again: nothing overwritten.
    let again = call(
        &mut s,
        "copy_example",
        json!({"id": "openvision.example.precision", "folder": "start/precision"}),
    );
    assert!(again["written"].as_array().unwrap().is_empty(), "{again}");
    // Into the project itself, named as `.`.
    let here = call(
        &mut s,
        "copy_example",
        json!({"id": "openvision.example.precision", "folder": "."}),
    );
    assert!(!here["written"].as_array().unwrap().is_empty(), "{here}");
    // Never into the person's folder; and copying needs the write grant.
    let reserved = fail(
        &mut s,
        "copy_example",
        json!({"id": "openvision.example.precision", "folder": ".openvision/x"}),
    );
    assert_eq!(reserved.code, "path-reserved");
    let mut reader = service(&root, Permission::Read);
    let denied = fail(
        &mut reader,
        "copy_example",
        json!({"id": "openvision.example.precision"}),
    );
    assert_eq!(denied.code, "permission-denied");
    // A category that does not exist says which do.
    let none = call(
        &mut s,
        "search_catalog",
        json!({"kind": "nodes", "category": "Masks"}),
    );
    assert_eq!(none["total"], 0);
    assert!(none["categories"].as_array().unwrap().len() > 3, "{none}");
    // Node lists carry one sentence per node.
    let masks = call(
        &mut s,
        "search_catalog",
        json!({"kind": "nodes", "query": "mask", "limit": 50}),
    );
    assert!(
        masks.to_string().len() < 16_000,
        "{} bytes",
        masks.to_string().len()
    );
}

#[test]
fn no_answer_tells_the_folders_above_the_project() {
    let root = workspace("relative");
    let mut s = service(&root, Permission::Run);
    let full = root.canonicalize().unwrap().display().to_string();
    let plain = full.trim_start_matches(r"\\?\").to_owned();
    let parent = root.parent().unwrap().display().to_string();
    let info = call(&mut s, "server_info", json!({}));
    let doc = open(&mut s, "guarded-log/guarded_log.ovflow.json");
    let inspected = call(&mut s, "inspect_workflow", json!({"document": doc}));
    // A failure that a service words with a full path.
    let missing = s
        .call(
            "open_workflow",
            json!({"path": "nothing/here.ovflow.json"}),
            None,
        )
        .unwrap_err();
    // A path in the project is said relative to it, never through `~`, so
    // that it can be given back as an argument (the project may lie under
    // the home folder, as a temporary folder does).
    let listed = call(&mut s, "list_files", json!({}));
    assert!(!listed.to_string().contains('~'), "{listed}");
    assert!(!missing.message.contains('~'), "{}", missing.message);
    // A path under the home folder elsewhere (an installation) is said as `~`.
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        let home = home.to_string_lossy().into_owned();
        let far = s
            .call(
                "open_workflow",
                json!({"path": format!("{home}/nothing-here.ovflow.json")}),
                None,
            )
            .unwrap_err();
        assert!(!far.message.contains(&home), "{}", far.message);
    }
    for text in [
        info.to_string(),
        inspected.to_string(),
        missing.message.clone(),
    ] {
        for p in [&full, &plain, &parent] {
            assert!(!text.contains(p.as_str()), "{p} in {text}");
            assert!(!text.contains(&p.replace('\\', "\\\\")), "{p} in {text}");
        }
    }
}
