//! `ov calibration` from pictures to a judged measurement, as a script
//! uses it. The pictures are simulated with a known truth.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

struct Desk(PathBuf);

impl Desk {
    fn new(name: &str) -> Self {
        let p = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("calibration-{name}"));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }

    /// The exit code and the one JSON document.
    fn ov(&self, args: &[&str]) -> (i32, Value) {
        let o = Command::new(env!("CARGO_BIN_EXE_ov"))
            .current_dir(&self.0)
            .arg("calibration")
            .args(args)
            .arg("--json")
            .output()
            .unwrap();
        let v = serde_json::from_slice(&o.stdout).unwrap_or_else(|e| {
            panic!(
                "{args:?}: {e}\n{}\n{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            )
        });
        (o.status.code().unwrap(), v)
    }

    fn yes(&self, args: &[&str]) -> Value {
        let (code, v) = self.ov(args);
        assert_eq!(code, 0, "{args:?}: {v:#}");
        v
    }

    fn refused(&self, args: &[&str], why: &str) {
        let (code, v) = self.ov(args);
        assert_eq!(code, 2, "{args:?}: {v:#}");
        assert_eq!(v["error"]["code"], why, "{v:#}");
    }
}

/// Where the truth of a simulated scene puts a position of its plane.
fn project(truth: &Value, scene: usize, p: [f64; 2]) -> String {
    let n = |v: &Value| v.as_f64().unwrap();
    let s = &truth["scenes"][scene];
    let q: Vec<f64> = (0..3)
        .map(|i| {
            n(&s["rotation"][3 * i]) * p[0]
                + n(&s["rotation"][3 * i + 1]) * p[1]
                + n(&s["translation"][i])
        })
        .collect();
    let c = &truth["camera"];
    format!(
        "{},{}",
        n(&c[0]) * q[0] / q[2] + n(&c[2]),
        n(&c[1]) * q[1] / q[2] + n(&c[3])
    )
}

#[test]
fn a_plane_is_calibrated_validated_and_measured_on() {
    let d = Desk::new("plane");
    let truth = d.yes(&["simulate", "--to", "."])["truth"].clone();
    // An existing picture is never replaced.
    d.refused(&["simulate", "--to", "."], "resource-exists");
    let found = d.yes(&[
        "detect",
        "p.ovobservations.json",
        "plane.png",
        "--check",
        "plane_check.png",
        "--target",
        "board.ovtarget.json",
    ]);
    assert_eq!(found["views"].as_array().unwrap().len(), 2);
    // The target was moved and nobody said so: not accepted, not saved.
    let fit = ["fit", "p.ovobservations.json", "--to", "p.ovcalib.json"];
    let (code, v) = d.ov(&fit);
    assert_eq!((code, &v["accepted"]), (1, &Value::Bool(false)), "{v:#}");
    assert!(
        v.to_string().contains("Target Placement `moved`"),
        "the reason is named: {v:#}"
    );
    assert!(v["saved"].is_null() && !d.0.join("p.ovcalib.json").exists());
    d.yes(&[
        "edit",
        "p.ovobservations.json",
        r#"{"type":"set_validator","method":{"node":"calib.calibration.validate","inputs":{"placement":"moved"}}}"#,
    ]);
    let v = d.yes(&fit);
    assert!(v["fit"]["validation_rms"].as_f64().unwrap() < 0.05, "{v:#}");
    d.refused(&fit, "resource-exists");
    let (code, _) = d.ov(&["fit", "p.ovobservations.json", "--max-rms", "0.0001"]);
    assert_eq!(code, 1);

    // 30 and 40 mm apart: 50 mm, judged by limits.
    let (a, b) = (
        project(&truth, 0, [10.0, 5.0]),
        project(&truth, 0, [50.0, 35.0]),
    );
    let measure = |more: &[&str]| {
        let mut args = vec!["measure", "p.ovcalib.json", "--tool", "distance", &a, &b];
        args.extend(more);
        d.ov(&args)
    };
    let (code, m) = measure(&["--sigma", "0.1", "--lower", "49.9", "--upper", "50.1"]);
    assert_eq!((code, m["outcome"].as_str()), (0, Some("pass")), "{m:#}");
    assert!((m["value"].as_f64().unwrap() - 50.0).abs() < 0.01, "{m:#}");
    let (code, m) = measure(&["--sigma", "0.1", "--upper", "49.9"]);
    assert_eq!((code, m["outcome"].as_str()), (1, Some("fail")), "{m:#}");
    // Too near the limit for what is known of the positions.
    let (code, m) = measure(&["--sigma", "0.5", "--upper", "50.02"]);
    assert_eq!(
        (code, m["outcome"].as_str()),
        (1, Some("indeterminate")),
        "{m:#}"
    );

    let (code, t) = d.ov(&["transform", "p.ovcalib.json", &a, "1,1"]);
    assert_eq!(code, 1, "one position lies outside: {t:#}");
    assert!((t["points"][0]["to"][0].as_f64().unwrap() - 10.0).abs() < 0.01);
    assert!(t["points"][1]["to"].is_null());

    d.yes(&["inspect", "p.ovcalib.json", "--image", "part_good.png"]);
    let flat = d.yes(&[
        "correct",
        "p.ovcalib.json",
        "part_good.png",
        "--to",
        "flat.png",
    ]);
    assert_eq!(flat["frame"], "plane");
    // The corrected image is in another frame and of another size.
    let (code, v) = d.ov(&["inspect", "p.ovcalib.json", "--image", "flat.png"]);
    assert_eq!((code, &v["usable"]), (1, &Value::Bool(false)));

    // The same estimation as an ordinary workflow.
    d.yes(&[
        "workflow",
        "p.ovobservations.json",
        "--to",
        "again.ovflow.json",
    ]);
    let o = Command::new(env!("CARGO_BIN_EXE_ov"))
        .args(["run", "again.ovflow.json", "--json"])
        .current_dir(&d.0)
        .output()
        .unwrap();
    assert!(o.status.success());

    // Withdrawn: what reads it says so, what uses it refuses.
    d.yes(&[
        "status",
        "p.ovcalib.json",
        "invalidated",
        "--note",
        "the camera was moved",
    ]);
    let (code, v) = d.ov(&["inspect", "p.ovcalib.json"]);
    assert_eq!(code, 1, "{v:#}");
    d.refused(
        &["measure", "p.ovcalib.json", "--tool", "distance", &a, &b],
        "calibration-invalidated",
    );
    // A changed file is not read at all.
    let text = std::fs::read_to_string(d.0.join("p.ovcalib.json")).unwrap();
    std::fs::write(
        d.0.join("q.ovcalib.json"),
        text.replacen("\"image_width\": 640", "\"image_width\": 641", 1),
    )
    .unwrap();
    d.refused(&["inspect", "q.ovcalib.json"], "calibration-changed");
}

#[test]
fn a_camera_is_calibrated_and_compared() {
    let d = Desk::new("camera");
    let truth = d.yes(&["simulate", "--to", ".", "--scene", "camera"])["truth"].clone();
    let files: Vec<String> = (1..=10).map(|i| format!("view_{i:02}.png")).collect();
    let mut args = vec!["detect", "c.ovobservations.json"];
    args.extend(files.iter().map(String::as_str));
    for c in ["check_01.png", "check_02.png", "check_03.png"] {
        args.extend(["--check", c]);
    }
    args.extend(["--target", "board.ovtarget.json"]);
    d.yes(&args);
    d.yes(&[
        "fit",
        "c.ovobservations.json",
        "--method",
        "calib.camera.estimate",
        "--to",
        "c.ovcalib.json",
        "--max-validation-rms",
        "0.05",
    ]);
    // Another model of the same views, and how much the parameters differ.
    d.yes(&[
        "fit",
        "c.ovobservations.json",
        "--set",
        r#"fixed=["k3"]"#,
        "--to",
        "d.ovcalib.json",
    ]);
    let v = d.yes(&["compare", "c.ovcalib.json", "d.ovcalib.json"]);
    let p = v["parameters"].as_array().unwrap();
    assert_eq!(p[0]["name"], "fx");
    for (i, p) in p.iter().take(4).enumerate() {
        let (found, want) = (
            p["first"].as_f64().unwrap(),
            truth["camera"][i].as_f64().unwrap(),
        );
        assert!((found - want).abs() < 0.5, "{p} is not {want}");
    }
    // There is no plane to compare on.
    let (code, v) = d.ov(&["compare", "c.ovcalib.json", "d.ovcalib.json", "--max", "1"]);
    assert_eq!(code, 1, "{v:#}");
    d.refused(
        &[
            "measure",
            "c.ovcalib.json",
            "--tool",
            "distance",
            "1,1",
            "9,9",
        ],
        "no-measurement-plane",
    );
    d.yes(&[
        "correct",
        "c.ovcalib.json",
        "view_02.png",
        "--what",
        "undistorted",
        "--to",
        "flat.png",
    ]);

    // The plane one view shows, then the top of a part 8 mm thick on it.
    d.yes(&[
        "detect",
        "p.ovobservations.json",
        "view_02.png",
        "--target",
        "board.ovtarget.json",
    ]);
    let fit = [
        "fit",
        "p.ovobservations.json",
        "--method",
        "calib.planar.estimate",
    ];
    d.yes(&[&fit[..], &["--to", "flat.ovcalib.json"]].concat());
    let lens = "camera=c.ovcalib.json";
    d.yes(&[&fit[..], &["--file", lens, "--to", "p.ovcalib.json"]].concat());
    let up = |from: &str, to: &str, height: &str| {
        d.ov(&[
            "at-height",
            from,
            "--height",
            height,
            "--uncertainty",
            "0.1 mm",
            "--to",
            to,
        ])
    };
    let (code, v) = up("p.ovcalib.json", "top.ovcalib.json", "8 mm");
    assert_eq!(
        (code, v["reference"].as_str()),
        (0, Some("plane.up_8mm@1")),
        "{v:#}"
    );
    let ends = [[10.0, 8.0], [40.0, 8.0]].map(|p| above(&truth, 1, p, 8.0));
    let length = |c: &str| {
        let v = d.yes(&[
            "measure",
            c,
            "--tool",
            "distance",
            "--extrapolate",
            "--sigma",
            "0.05",
            &ends[0],
            &ends[1],
        ]);
        (
            v["value"].as_f64().unwrap(),
            v["uncertainty"].as_f64().unwrap(),
        )
    };
    let (table, top) = (length("p.ovcalib.json"), length("top.ovcalib.json"));
    assert!(table.0 > 30.8, "{table:?}");
    assert!((top.0 - 30.0).abs() < 0.03, "{top:?}");
    assert!(
        top.1 > table.1,
        "the height is uncertain: {top:?} {table:?}"
    );
    for (from, height, why) in [
        ("flat.ovcalib.json", "8 mm", "no-camera-model"),
        ("c.ovcalib.json", "8 mm", "no-measurement-plane"),
        ("p.ovcalib.json", "9 m", "plane-behind-camera"),
        ("p.ovcalib.json", "8 px", "invalid-argument"),
    ] {
        let (code, v) = up(from, "no.ovcalib.json", height);
        assert_eq!((code, v["error"]["code"].as_str()), (2, Some(why)), "{v:#}");
    }
}

/// Where the truth's lens shows a position `height` above a scene's plane.
fn above(truth: &Value, scene: usize, p: [f64; 2], height: f64) -> String {
    let n = |v: &Value| v.as_f64().unwrap();
    let s = &truth["scenes"][scene];
    let r = |i: usize| n(&s["rotation"][i]);
    assert!(r(8) > 0.0, "the plane's z axis leads away from the camera");
    let q = [0, 1, 2].map(|i| {
        r(3 * i) * p[0] + r(3 * i + 1) * p[1] - r(3 * i + 2) * height + n(&s["translation"][i])
    });
    let c: Vec<f64> = truth["camera"].as_array().unwrap().iter().map(n).collect();
    let [x, y] = [q[0] / q[2], q[1] / q[2]];
    let (k1, k2, p1, p2) = (c[4], c[5], c[6], c[7]);
    let r2 = x * x + y * y;
    let k = 1.0 + r2 * (k1 + r2 * k2);
    let u = x * k + 2.0 * p1 * x * y + p2 * (r2 + 2.0 * x * x);
    let v = y * k + p1 * (r2 + 2.0 * y * y) + 2.0 * p2 * x * y;
    format!("{},{}", c[0] * u + c[2], c[1] * v + c[3])
}

#[test]
fn what_cannot_be_done_says_why() {
    let d = Desk::new("errors");
    let t = d.yes(&[
        "target",
        "--to",
        "b.ovtarget.json",
        "--set",
        "id=7",
        "--set",
        "columns=7",
        "--set",
        "spacing=5 mm",
        "--draw",
        "b.svg",
    ]);
    assert_eq!(t["summary"]["details"]["id"], "7", "{t:#}");
    assert!(
        std::fs::read_to_string(d.0.join("b.svg"))
            .unwrap()
            .contains("mm")
    );
    d.refused(
        &["detect", "p.ovobservations.json", "none.png"],
        "no-target",
    );
    let (code, v) = d.ov(&[
        "detect",
        "p.ovobservations.json",
        "none.png",
        "--target",
        "b.ovtarget.json",
    ]);
    assert_eq!(code, 1);
    assert_eq!(v["problems"][0]["error"]["code"], "resource-unreadable");
    d.refused(&["fit", "p.ovobservations.json"], "too-few-observations");
    d.refused(
        &["edit", "p.ovobservations.json", r#"{"type":"nothing"}"#],
        "invalid-argument",
    );
    d.refused(
        &["fit", "p.ovobservations.json", "--method", "std.image.load"],
        "unknown-method",
    );
    let all = d.yes(&["methods"]);
    assert!(all["methods"].as_array().unwrap().len() >= 6);
}
