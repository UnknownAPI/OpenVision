//! An agent calibrates a measurement plane over the real protocol: the
//! `ov-mcp` binary as a child process, from finding the methods to seeing
//! why a calibration does not fit an image. The pictures are simulated with
//! a known truth.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use ov_calib_studio::scenes::{SceneSet, Truth, write_scenes};
use ov_core::{CancellationToken, Registry};
use rmcp::model::{CallToolRequestParams, ContentBlock};
use rmcp::service::RunningService;
use rmcp::transport::TokioChildProcess;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{Value, json};

struct Agent {
    client: RunningService<RoleClient, ()>,
}

impl Agent {
    async fn new(root: &Path, profile: &str) -> Self {
        let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_ov-mcp"));
        command.arg("--root").arg(root).args(["--profile", profile]);
        command.env_clear();
        command.stderr(std::process::Stdio::null());
        let client = ().serve(TokioChildProcess::new(command).unwrap()).await;
        Self {
            client: client.unwrap(),
        }
    }

    /// Whether it worked, the structured result and how many images came.
    async fn ask(&self, tool: &str, args: Value) -> (bool, Value, usize) {
        let Value::Object(map) = args else {
            panic!("arguments are an object")
        };
        let request = CallToolRequestParams::new(tool.to_owned()).with_arguments(map);
        let r = self.client.call_tool(request).await.unwrap();
        let images = r
            .content
            .iter()
            .filter(|c| matches!(c, ContentBlock::Image(_)))
            .count();
        (
            !r.is_error.unwrap_or(false),
            r.structured_content.unwrap(),
            images,
        )
    }

    async fn yes(&self, tool: &str, args: Value) -> Value {
        let (ok, v, _) = self.ask(tool, args.clone()).await;
        assert!(ok, "{tool} {args}: {v:#}");
        assert_eq!(v["schema"], format!("openvision.mcp.{tool}"));
        v
    }

    async fn refused(&self, tool: &str, args: Value, code: &str) -> Value {
        let (ok, v, _) = self.ask(tool, args.clone()).await;
        assert!(!ok, "{tool} {args}: {v:#}");
        assert_eq!(v["code"], code, "{v:#}");
        v
    }
}

fn desk(name: &str) -> (PathBuf, Truth) {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ov-mcp-calibration-{name}"));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_calib::CalibrationExtension).unwrap();
    let cancel = CancellationToken::new();
    let (truth, _) = write_scenes(
        &registry,
        &root,
        SceneSet::Plane,
        [640, 480],
        0.005,
        &cancel,
    )
    .unwrap();
    (root, truth)
}

/// Where the truth of the first picture puts a position of the plane.
fn at(t: &Truth, p: [f64; 2]) -> [f64; 2] {
    let s = &t.scenes[0];
    let q: [f64; 3] = std::array::from_fn(|i| {
        s.rotation[3 * i] * p[0] + s.rotation[3 * i + 1] * p[1] + s.translation[i]
    });
    [
        t.camera[0] * q[0] / q[2] + t.camera[2],
        t.camera[1] * q[1] / q[2] + t.camera[3],
    ]
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_calibrates_a_plane_measures_on_it_and_diagnoses_a_misfit() {
    let (root, truth) = desk("plane");
    let a = Agent::new(&root, "write").await;

    let all = a.yes("calibration_methods", json!({})).await;
    let estimators: Vec<_> = all["methods"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["kind"] == "estimator")
        .map(|m| m["node"].as_str().unwrap().to_owned())
        .collect();
    assert!(estimators.contains(&"calib.planar.estimate".to_owned()));
    let one = a
        .yes(
            "calibration_methods",
            json!({"node": "calib.calibration.validate"}),
        )
        .await;
    assert!(
        one["method"]["inputs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["definition"]["id"] == "placement")
    );

    let p = a.yes("calibration_open", json!({})).await;
    let id = p["calibration"].clone();
    // Looking for nothing in particular finds nothing.
    let add = |image: &str, validation: bool| {
        json!({"calibration": id, "task":
            {"type": "add_views", "images": [image], "validation": validation}})
    };
    a.refused("calibration_run", add("plane.png", false), "no-target")
        .await;
    let load = json!({"type": "load_target", "path": "board.ovtarget.json"});
    // Tried first, then done.
    let dry = a
        .yes(
            "calibration_edit",
            json!({"calibration": id, "commands": [load], "dry_run": true}),
        )
        .await;
    assert_eq!(
        (&dry["revision"], &dry["applied"]),
        (&json!(0), &json!(false))
    );
    assert_eq!(dry["target"]["features"], 63);
    let done = a
        .yes(
            "calibration_edit",
            json!({"calibration": id, "commands": [load], "expected_revision": 0}),
        )
        .await;
    assert_eq!(done["revision"], 1);
    a.refused(
        "calibration_edit",
        json!({"calibration": id, "commands": [load], "expected_revision": 0}),
        "stale-revision",
    )
    .await;
    // One bad command, and none of them is applied.
    a.refused(
        "calibration_edit",
        json!({"calibration": id, "commands": [
            {"type": "describe", "name": "bench", "notes": ""},
            {"type": "use_view", "view": "nobody", "used": false}]}),
        "unknown-view",
    )
    .await;
    let s = a.yes("calibration_state", json!({"calibration": id})).await;
    assert_eq!((&s["revision"], &s["name"]), (&json!(1), &json!("")));

    a.yes("calibration_run", add("plane.png", false)).await;
    let r = a.yes("calibration_run", add("plane_check.png", true)).await;
    assert_eq!(r["views"][1]["features"], 63);
    let estimate = json!({"calibration": id, "task": {"type": "estimate"}});
    // The target was moved for the second picture: the validation says so.
    let r = a.yes("calibration_run", estimate.clone()).await;
    assert_eq!(r["fit"]["status"], "fitted", "{r:#}");
    assert!(r["fit"]["validation_rms"].as_f64().unwrap() > 1.0);
    a.yes(
        "calibration_edit",
        json!({"calibration": id, "commands": [{"type": "set_validator", "method":
            {"node": "calib.calibration.validate", "inputs": {"placement": "moved"}}}]}),
    )
    .await;
    a.refused(
        "calibration_edit",
        json!({"calibration": id, "commands": [
            {"type": "set_status", "status": "approved", "note": "looks fine"}]}),
        "person-required",
    )
    .await;
    let save = json!({"calibration": id, "what": "calibration", "path": "bench.ovcalib.json",
        "about": {"author": "an agent", "created": "2026-12-12"}});
    a.refused("calibration_save", save.clone(), "calibration-out-of-date")
        .await;
    let r = a.yes("calibration_run", estimate).await;
    assert_eq!(r["fit"]["status"], "validated");
    assert!(r["fit"]["validation_rms"].as_f64().unwrap() < 0.05);
    // A part's height cannot be taken into account without a camera model.
    let mut top = save.clone();
    top["about"]["height"] = json!("5 mm");
    a.refused("calibration_save", top.clone(), "incomplete-height")
        .await;
    top["about"]["height_uncertainty"] = json!("0.1 mm");
    a.refused("calibration_save", top, "no-camera-model").await;
    let saved = a.yes("calibration_save", save.clone()).await;
    assert!(saved["checksum"].as_str().unwrap().starts_with("sha256:"));
    a.refused("calibration_save", save, "resource-exists").await;

    // One view in detail, the plots, and pictures.
    let v = a
        .yes(
            "calibration_state",
            json!({"calibration": id, "view": "plane"}),
        )
        .await;
    assert_eq!(v["view"]["positions"].as_array().unwrap().len(), 63);
    let v = a
        .yes(
            "calibration_state",
            json!({"calibration": id, "plots": true}),
        )
        .await;
    assert!(v["plots"].as_array().unwrap().len() >= 3);
    let (ok, v, images) = a
        .ask(
            "calibration_image",
            json!({"calibration": id, "view": "plane", "what": "plane"}),
        )
        .await;
    assert!(ok && images == 1 && v["frame"] == "plane", "{v:#}");

    // 50 mm by the truth, on the saved file.
    let points = [at(&truth, [10.0, 5.0]), at(&truth, [50.0, 35.0])];
    let m = a
        .yes(
            "measure_calibrated",
            json!({"calibration": "bench.ovcalib.json", "tool": "distance", "points": points,
                "sigma": 0.1, "lower": 49.9, "upper": 50.1}),
        )
        .await;
    assert!((m["value"].as_f64().unwrap() - 50.0).abs() < 0.01, "{m:#}");
    assert_eq!((&m["unit"], &m["outcome"]), (&json!("mm"), &json!("pass")));
    let t = a
        .yes(
            "transform_points",
            json!({"calibration": id, "points": [points[0], [1.0, 1.0]]}),
        )
        .await;
    assert!((t["points"][0]["to"][0].as_f64().unwrap() - 10.0).abs() < 0.01);
    assert!(t["points"][1]["problem"]["code"].is_string(), "{t:#}");
    let d = a
        .yes(
            "compare_calibrations",
            json!({"first": id, "second": "bench.ovcalib.json"}),
        )
        .await;
    assert_eq!(d["plane_max"], 0.0);

    // An ordinary workflow names exactly this calibration.
    let w = a.yes("new_workflow", json!({"name": "measure"})).await;
    let r = a
        .yes(
            "reference_resource",
            json!({"document": w["document"], "expected_revision": w["revision"], "path": "bench.ovcalib.json"}),
        )
        .await;
    assert!(
        r.to_string().contains(saved["checksum"].as_str().unwrap()),
        "{r:#}"
    );

    // An image of another size cannot belong to it.
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_calib::CalibrationExtension).unwrap();
    write_scenes(
        &registry,
        &root.join("small"),
        SceneSet::Plane,
        [480, 360],
        0.0,
        &CancellationToken::new(),
    )
    .unwrap();
    let check = |image: &str| json!({"calibration": "bench.ovcalib.json", "image": image});
    let c = a.yes("check_calibration", check("part_good.png")).await;
    assert_eq!(c["usable"], true, "{c:#}");
    let c = a
        .yes("check_calibration", check("small/part_good.png"))
        .await;
    assert_eq!(c["usable"], false);
    assert!(c["reasons"][0].as_str().unwrap().contains("480"), "{c:#}");

    // Approval is a person's: refused to an agent by the service, through
    // the file and through a project alike.
    for status in ["approved", "validated", "fitted"] {
        a.refused(
            "set_calibration_status",
            json!({"path": "bench.ovcalib.json", "status": status, "note": "looks fine"}),
            "person-required",
        )
        .await;
    }

    // Withdrawn, and everything that would measure with it refuses.
    a.yes(
        "set_calibration_status",
        json!({"path": "bench.ovcalib.json", "status": "invalidated", "note": "camera moved"}),
    )
    .await;
    a.refused(
        "measure_calibrated",
        json!({"calibration": "bench.ovcalib.json", "tool": "distance", "points": points}),
        "calibration-invalidated",
    )
    .await;

    a.refused(
        "calibration_close",
        json!({"calibration": id}),
        "unsaved-changes",
    )
    .await;
    a.yes(
        "calibration_save",
        json!({"calibration": id, "what": "project", "path": "bench.ovobservations.json"}),
    )
    .await;
    a.yes("calibration_close", json!({"calibration": id})).await;
    let again = a
        .yes(
            "calibration_open",
            json!({"project": "bench.ovobservations.json"}),
        )
        .await;
    assert_eq!(again["views"][0]["image"], "plane.png");
    let again = again["calibration"].clone();
    let r = a
        .yes(
            "calibration_run",
            json!({"calibration": again, "task": {"type": "estimate"}}),
        )
        .await;
    assert_eq!(r["fit"]["status"], "validated");
    a.client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn permissions_and_roots_hold_for_calibrations() {
    let (root, _) = desk("limits");
    let read = Agent::new(&root, "read").await;
    let names: Vec<String> = read
        .client
        .list_all_tools()
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.name.to_string())
        .collect();
    assert!(names.contains(&"calibration_open".to_owned()));
    for absent in ["calibration_edit", "calibration_run", "calibration_save"] {
        assert!(!names.contains(&absent.to_owned()), "{absent}");
    }
    read.refused(
        "calibration_run",
        json!({"calibration": "c1", "task": {"type": "estimate"}}),
        "permission-denied",
    )
    .await;
    read.client.cancel().await.unwrap();

    let run = Agent::new(&root, "run").await;
    let id = run.yes("calibration_open", json!({})).await["calibration"].clone();
    let outside = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    for path in [outside.to_string_lossy().into_owned(), "../x".to_owned()] {
        let (ok, v, _) = run
            .ask(
                "calibration_edit",
                json!({"calibration": id, "commands": [{"type": "load_target", "path": path}]}),
            )
            .await;
        assert!(!ok, "{v:#}");
        assert!(
            ["path-outside-roots", "not-found"].contains(&v["code"].as_str().unwrap()),
            "{v:#}"
        );
    }
    run.refused(
        "calibration_save",
        json!({"calibration": id, "what": "project", "path": "x.ovobservations.json"}),
        "permission-denied",
    )
    .await;
    // A project that names an image elsewhere is not opened.
    run.yes(
        "calibration_edit",
        json!({"calibration": id, "commands": [{"type": "load_target", "path": "board.ovtarget.json"}]}),
    )
    .await;
    run.client.cancel().await.unwrap();
    let write = Agent::new(&root, "write").await;
    let id = write.yes("calibration_open", json!({})).await["calibration"].clone();
    write
        .yes(
            "calibration_edit",
            json!({"calibration": id, "commands": [{"type": "load_target", "path": "board.ovtarget.json"}]}),
        )
        .await;
    write
        .yes(
            "calibration_run",
            json!({"calibration": id, "task": {"type": "add_views", "images": ["plane.png"]}}),
        )
        .await;
    write
        .yes(
            "calibration_save",
            json!({"calibration": id, "what": "project", "path": "p.ovobservations.json"}),
        )
        .await;
    let file = root.join("p.ovobservations.json");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("\"plane.png\""));
    std::fs::write(
        &file,
        text.replace("\"plane.png\"", "\"../../elsewhere.png\""),
    )
    .unwrap();
    write
        .refused(
            "calibration_open",
            json!({"project": "p.ovobservations.json"}),
            "path-outside-roots",
        )
        .await;
    write.client.cancel().await.unwrap();
}
