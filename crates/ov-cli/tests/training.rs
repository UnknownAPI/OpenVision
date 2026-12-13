//! The PyTorch worker as a person uses it: for every task a dataset drawn
//! here, a training, the ONNX file proven in OpenVision, its variants, and
//! a study of parts nobody trained with. Needs `--features onnx`, ONNX
//! Runtime and the worker's environment (`ov train setup openvision.torch
//! --yes`); without them it says so and does nothing, unless
//! `OV_REQUIRE_TRAINING` is set.
#![cfg(feature = "onnx")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

struct Desk(PathBuf);

impl Desk {
    fn new(name: &str) -> Self {
        let p = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("training-{name}"));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(p.join("pictures")).unwrap();
        Self(p)
    }

    fn ov(&self, args: &[&str]) -> (i32, Value) {
        let o = Command::new(env!("CARGO_BIN_EXE_ov"))
            .current_dir(&self.0)
            .env("OV_AUTHOR", "Ada")
            .args(args)
            .arg("--json")
            .output()
            .unwrap();
        let v = serde_json::from_slice(&o.stdout)
            .unwrap_or_else(|e| panic!("{args:?}: {e}\n{}", String::from_utf8_lossy(&o.stderr)));
        (o.status.code().unwrap(), v)
    }

    fn yes(&self, args: &[&str]) -> Value {
        let (code, v) = self.ov(args);
        assert_eq!(code, 0, "{args:?}: {v:#}");
        v
    }
}

/// Whether this computer can train; refuses to pass silently where it must.
fn ready() -> bool {
    let d = Desk::new("ready");
    let (code, v) = d.ov(&["train", "environment", "openvision.torch"]);
    let runs = std::env::var_os("ORT_DYLIB_PATH").is_some();
    if code == 0 && runs {
        return true;
    }
    assert!(
        std::env::var_os("OV_REQUIRE_TRAINING").is_none(),
        "the training worker is needed here: {v:#}"
    );
    eprintln!("skipped: there is no training worker or no ONNX Runtime");
    false
}

/// Numbers that look random and are the same everywhere.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.next()
    }

    fn one_of(&mut self, n: usize) -> usize {
        ((self.next() * n as f64) as usize).min(n - 1)
    }
}

struct Picture {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

impl Picture {
    fn new(width: usize, height: usize, dice: &mut Dice) -> Self {
        let n = width * height * 3;
        let pixels = (0..n).map(|_| dice.between(70.0, 110.0) as u8).collect();
        Self {
            width,
            height,
            pixels,
        }
    }

    /// Colours every pixel whose centre is inside.
    fn fill(&mut self, colour: [u8; 3], inside: impl Fn(f64, f64) -> bool) {
        for y in 0..self.height {
            for x in 0..self.width {
                if inside(x as f64 + 0.5, y as f64 + 0.5) {
                    let at = (y * self.width + x) * 3;
                    self.pixels[at..at + 3].copy_from_slice(&colour);
                }
            }
        }
    }

    /// A bar, lying along an angle.
    fn bar(&mut self, colour: [u8; 3], [cx, cy, w, h, a]: [f64; 5]) {
        let (s, c) = a.sin_cos();
        self.fill(colour, |x, y| {
            let (dx, dy) = (x - cx, y - cy);
            (dx * c + dy * s).abs() <= w / 2.0 && (dy * c - dx * s).abs() <= h / 2.0
        });
    }

    fn disc(&mut self, colour: [u8; 3], [cx, cy, r]: [f64; 3]) {
        self.fill(colour, |x, y| (x - cx).hypot(y - cy) <= r);
    }

    fn save(&self, file: &Path) {
        let mut bytes = format!("P6\n{} {}\n255\n", self.width, self.height).into_bytes();
        bytes.extend(&self.pixels);
        std::fs::write(file, bytes).unwrap();
    }
}

const LIGHT: [u8; 3] = [220, 220, 200];

fn at(x: f64, y: f64) -> Value {
    json!({"x": x, "y": y})
}

fn shape(ty: &str, value: &Value) -> Value {
    json!({"type": ty, "value": value})
}

fn turned([x, y, w, h, a]: [f64; 5]) -> Value {
    let value = json!({"center": at(x, y), "width": w, "height": h,
                       "angle": {"value": a, "unit": "rad"}});
    shape("std.rotated_rectangle", &value)
}

/// One picture of a task, with what a person would say about it. `good` is
/// for the task that learns from good ones only.
fn draw(task: &str, i: usize, good: bool, dice: &mut Dice) -> (Picture, Vec<Value>) {
    let side = 96;
    let mut p = Picture::new(side, side, dice);
    // Four places that do not touch.
    let first = dice.one_of(4);
    let place = |k: usize, dice: &mut Dice| {
        let q = (first + k) % 4;
        let off = |d: &mut Dice| d.between(-4.0, 4.0);
        let (x, y) = (26.0 + 44.0 * (q % 2) as f64, 26.0 + 44.0 * (q / 2) as f64);
        [x + off(dice), y + off(dice)]
    };
    let mut said = Vec::new();
    match task {
        "classification" | "embedding" => {
            let [x, y] = [dice.between(30.0, 66.0), dice.between(30.0, 66.0)];
            let r = dice.between(13.0, 20.0);
            if i % 2 == 0 {
                p.disc(LIGHT, [x, y, r]);
            } else {
                p.bar(LIGHT, [x, y, r * 1.8, r * 1.8, 0.0]);
            }
            said.push(json!({"class": (["disc", "square"][i % 2])}));
        }
        "multi_label" => {
            let on = [i % 2 == 0, i % 4 < 2];
            if on[0] {
                let [x, y] = place(0, dice);
                p.disc(LIGHT, [x, y, 13.0]);
                said.push(json!({"class": "disc"}));
            }
            if on[1] {
                let [x, y] = place(1, dice);
                p.bar([90, 160, 240], [x, y, 24.0, 24.0, 0.0]);
                said.push(json!({"class": "square"}));
            }
        }
        "detection" | "instance_segmentation" | "semantic_segmentation" => {
            for k in 0..1 + dice.one_of(3) {
                let ([x, y], r) = (place(k, dice), dice.between(9.0, 14.0));
                if dice.one_of(2) == 0 {
                    p.disc(LIGHT, [x, y, r]);
                    let value = json!({"center": at(x, y), "radius": r});
                    said.push(json!({"class": "disc", "geometry": shape("std.circle", &value)}));
                } else {
                    p.bar([90, 160, 240], [x, y, 2.0 * r, 2.0 * r, 0.0]);
                    let value = json!({"center": at(x, y), "width": 2.0 * r, "height": 2.0 * r});
                    said.push(
                        json!({"class": "square", "geometry": shape("std.rectangle", &value)}),
                    );
                }
            }
        }
        "rotated_detection" | "pose" => {
            let whole = task == "pose";
            for k in 0..1 + dice.one_of(2) {
                let [x, y] = place(k, dice);
                let turn = std::f64::consts::PI * if whole { 2.0 } else { 1.0 };
                let a = dice.between(0.0, turn);
                let b = [x, y, 32.0, 13.0, a];
                p.bar(LIGHT, b);
                if whole {
                    // Which end is the front.
                    p.disc([240, 40, 40], [x + 10.0 * a.cos(), y + 10.0 * a.sin(), 5.0]);
                }
                said.push(json!({"class": "bar", "geometry": turned(b)}));
            }
        }
        "keypoints" => {
            let a = dice.between(-0.6, 0.6);
            let [x, y] = [dice.between(42.0, 54.0), dice.between(42.0, 54.0)];
            p.bar([60, 120, 200], [x, y, 48.0, 26.0, a]);
            let [dx, dy] = [15.0 * a.cos(), 15.0 * a.sin()];
            p.disc([250, 250, 250], [x - dx, y - dy, 5.0]);
            p.bar([250, 220, 0], [x + dx, y + dy, 8.0, 8.0, a]);
            let mark = |name: &str, x: f64, y: f64| json!({"name": name, "position": at(x, y)});
            let value =
                json!({"points": [mark("hole", x - dx, y - dy), mark("slot", x + dx, y + dy)]});
            said.push(json!({"class": "plate", "geometry": shape("std.landmarks", &value)}));
        }
        "anomaly" => {
            p.bar([160, 150, 140], [48.0, 48.0, 60.0, 60.0, 0.0]);
            p.disc([40, 40, 60], [48.0, 48.0, 10.0]);
            if good {
                said.push(json!({"class": "good"}));
            } else {
                let [x, y] = [dice.between(26.0, 66.0), dice.between(24.0, 32.0)];
                p.bar([250, 250, 250], [x, y, 12.0, 4.0, 0.6]);
                said.push(json!({"class": "bad"}));
            }
        }
        _ => {
            p = Picture::new(120, 40, dice);
            let mut text = String::new();
            for k in 0..4 {
                let digit = dice.one_of(10);
                text.push(char::from(b'0' + digit as u8));
                seven(&mut p, digit, 10.0 + 26.0 * k as f64, 6.0);
            }
            said.push(json!({"class": "code", "text": {"text": text}}));
        }
    }
    (p, said)
}

/// A digit of seven segments, 16 wide and 28 high.
fn seven(p: &mut Picture, digit: usize, x: f64, y: f64) {
    let lit = [
        0b111_0111, 0b010_0100, 0b101_1101, 0b110_1101, 0b010_1110, 0b110_1011, 0b111_1011,
        0b010_0101, 0b111_1111, 0b110_1111,
    ][digit];
    let segments = [
        [8.0, 2.0, 12.0, 4.0],
        [2.0, 8.0, 4.0, 12.0],
        [14.0, 8.0, 4.0, 12.0],
        [8.0, 14.0, 12.0, 4.0],
        [2.0, 20.0, 4.0, 12.0],
        [14.0, 20.0, 4.0, 12.0],
        [8.0, 26.0, 12.0, 4.0],
    ];
    for (k, [cx, cy, w, h]) in segments.into_iter().enumerate() {
        if lit >> k & 1 == 1 {
            p.bar([240, 240, 240], [x + cx, y + cy, w, h, 0.0]);
        }
    }
}

fn classes(task: &str) -> Value {
    let class = |id: &str, role: &str| json!({"id": id, "name": id, "role": role});
    match task {
        "classification" | "embedding" | "multi_label" => {
            json!([class("disc", "label"), class("square", "label")])
        }
        "semantic_segmentation" => json!([class("disc", "region"), class("square", "region")]),
        "keypoints" => {
            let mut plate = class("plate", "object");
            plate["skeleton"] = json!({"points": [
                {"id": "hole", "name": "Hole"}, {"id": "slot", "name": "Slot"}
            ]});
            json!([plate])
        }
        "rotated_detection" | "pose" => json!([class("bar", "object")]),
        "anomaly" => {
            let (mut good, mut bad) = (class("good", "label"), class("bad", "label"));
            good["acceptance"] = "accept".into();
            bad["acceptance"] = "reject".into();
            json!([good, bad])
        }
        "text" => json!([class("code", "object")]),
        _ => json!([class("disc", "object"), class("square", "object")]),
    }
}

/// A frozen dataset of a task: three parts, the last one locked.
fn dataset(task: &str, parts: [usize; 3]) -> Desk {
    let d = Desk::new(task);
    let mut dice = Dice(task.bytes().map(u64::from).sum());
    let single = ["classification", "embedding", "anomaly"].contains(&task);
    let mut edits = vec![json!({"edit": "set_schema", "schema": {
        "version": 1, "classes": classes(task), "single_label": single,
    }})];
    let names = ["training", "validation", "test"];
    for name in names {
        let partition = json!({"id": name, "name": name, "role": name});
        edits.push(json!({"edit": "define_partition", "partition": partition}));
    }
    let all: usize = parts.iter().sum();
    for i in 0..all {
        let part = match i {
            _ if i < parts[0] => 0,
            _ if i < parts[0] + parts[1] => 1,
            _ => 2,
        };
        let (picture, said) = draw(task, i, part == 0 || i % 2 == 0, &mut dice);
        picture.save(&d.0.join(format!("pictures/{i:04}.ppm")));
        let id = format!("s{:06}", i + 1);
        edits.push(json!({"edit": "annotate", "sample": id, "annotations": said}));
        edits.push(json!({"edit": "set_partition", "samples": [id], "partition": names[part]}));
    }
    edits.push(
        json!({"edit": "lock_partition", "partition": "test", "locked": true,
                      "reason": "for the last test"}),
    );
    let edits = json!({"edit": "batch", "summary": "drawn", "edits": edits});
    std::fs::write(d.0.join("edits.json"), edits.to_string()).unwrap();
    d.yes(&["data", "create", "set", "--name", task]);
    d.yes(&["data", "import", "set", "pictures"]);
    d.yes(&["data", "edit", "set", "@edits.json"]);
    d.yes(&["data", "freeze", "set", "-m", "first", "--allow-errors"]);
    d
}

/// Trains, proves, makes the variants and evaluates; the numbers of the
/// study of the test part, for the model and each variant.
fn through(
    d: &Desk,
    task: &str,
    architecture: &str,
    settings: &[&str],
    variants: &[&str],
) -> Vec<Value> {
    let fits = d.yes(&["train", "tasks", "set"]);
    let fit = |f: &&Value| f["task"] == task;
    let fit = fits["answer"].as_array().unwrap().iter().find(fit).unwrap();
    assert!(fit["problem"].is_null(), "{fit}");

    let mut outline = vec![
        "train",
        "outline",
        "set",
        task,
        "--architecture",
        architecture,
    ];
    for s in settings {
        outline.extend(["--set", s]);
    }
    let definition = d.yes(&outline);
    std::fs::write(d.0.join("definition.json"), definition.to_string()).unwrap();
    let review = d.yes(&["train", "check", "set", "@definition.json", "--thorough"]);
    assert!(review["check"].is_object());
    let made = d.yes(&["train", "run", "set", "@definition.json"]);
    assert_eq!(made["state"]["status"], "completed");
    let id = made["experiment"]["id"].as_str().unwrap();

    let mut models = vec![d.yes(&["train", "export", "set", id])];
    let first = models[0]["id"].as_str().unwrap().to_owned();
    for v in variants {
        models.push(d.yes(&["train", "variant", "set", &first, v]));
    }
    let mut found = Vec::new();
    for m in models {
        assert_eq!(m["stage"], "compatible", "{m:#}");
        let proof = &m["verification"];
        assert_eq!(proof["passed"], true, "{proof:#}");
        assert!(proof["from_files"].as_u64().unwrap() > 0);
        let id = m["id"].as_str().unwrap();
        let test = r#"{"is":"partition","partition":"test"}"#;
        let evidence = d.yes(&["train", "evaluate", "set", id, "--where", test]);
        assert_eq!(
            (&evidence["trained_with"], &evidence["chosen_with"]),
            (&json!(0), &json!(0))
        );
        let study = evidence["study"].as_str().unwrap();
        let shown = d.yes(&["eval", "show", "set", study]);
        let mut numbers = serde_json::Map::new();
        for level in shown["summary"]["levels"].as_array().unwrap() {
            for m in level["metrics"].as_array().unwrap() {
                let value = &m["value"]["value"];
                numbers.insert(m["id"].as_str().unwrap().to_owned(), value.clone());
            }
        }
        let numbers = Value::Object(numbers);
        let name = m["variant"].as_str().unwrap_or("fp32");
        eprintln!("{task} {architecture} {name}: {numbers}");
        found.push(numbers);
    }
    found
}

#[test]
fn look() {
    if !ready() {
        return;
    }
    let only = std::env::var("ONLY").unwrap_or_default();
    for (task, architecture, settings, variants) in [
        (
            "classification",
            "classifier",
            vec!["parameters.epochs=12"],
            vec!["fp16", "int8"],
        ),
        (
            "multi_label",
            "classifier",
            vec!["parameters.epochs=20"],
            vec!["int8"],
        ),
        (
            "embedding",
            "embedding",
            vec!["parameters.epochs=8"],
            vec!["int8"],
        ),
        (
            "detection",
            "detector",
            vec!["parameters.epochs=40"],
            vec!["fp16", "int8"],
        ),
        (
            "rotated_detection",
            "rotated_detector",
            vec!["parameters.epochs=40"],
            vec!["int8"],
        ),
        (
            "pose",
            "rotated_detector",
            vec!["parameters.epochs=50"],
            vec!["int8"],
        ),
        (
            "instance_segmentation",
            "instances",
            vec!["parameters.epochs=40"],
            vec!["int8"],
        ),
        (
            "semantic_segmentation",
            "segmenter",
            vec!["parameters.epochs=20"],
            vec!["int8"],
        ),
        (
            "keypoints",
            "points",
            vec!["parameters.epochs=30"],
            vec!["int8"],
        ),
        (
            "anomaly",
            "autoencoder",
            vec!["parameters.epochs=40"],
            vec!["int8"],
        ),
        ("text", "reader", vec!["parameters.epochs=40"], vec!["fp16"]),
    ] {
        if !only.is_empty() && !only.split(',').any(|o| o == task) {
            continue;
        }
        let d = dataset(task, [60, 20, 20]);
        let small = ["picture.width=96", "picture.height=96"];
        let mut all: Vec<&str> = settings;
        if task != "text" {
            all.extend(small);
        }
        let begun = std::time::Instant::now();
        through(
            &d,
            task,
            &format!("openvision.torch.{architecture}"),
            &all,
            &variants,
        );
        eprintln!("{task}: {:.0} s", begun.elapsed().as_secs_f64());
    }
}
