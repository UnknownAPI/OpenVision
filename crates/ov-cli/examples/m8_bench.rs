//! Measurements for `docs/benchmark-results.md` (Milestone 8: datasets,
//! annotation and evaluation).
//!
//! ```sh
//! cargo run --release -p ov-cli --example m8_bench -- samples 1000     # records with tiny images
//! cargo run --release -p ov-cli --example m8_bench -- samples 100000
//! cargo run --release -p ov-cli --example m8_bench -- images 1920x1200 # real image sizes
//! ```
//!
//! `samples` is about the number of records: the images have 8 × 6 pixels and
//! say nothing about reading pictures. `images` is about pictures: a few
//! synthetic scenes of one size. Everything goes through the service the
//! desktop, the command line and MCP use, requests and answers as JSON
//! values. One process per row of sizes, so that the peak memory is its own.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use ov_core::Registry;
use ov_data::{Author, RunHost, unwatched};
use ov_eval::service::Desk;
use serde_json::{Value, json};

fn millis(work: impl FnOnce()) -> f64 {
    let start = Instant::now();
    work();
    start.elapsed().as_secs_f64() * 1e3
}

fn shown(x: f64) -> String {
    match x {
        x if x < 0.1 => format!("{x:.3}"),
        x if x < 10.0 => format!("{x:.2}"),
        x if x < 1000.0 => format!("{x:.1}"),
        x => format!("{x:.0}"),
    }
}

/// A row: the first run and, when repeated, median and 95th percentile
/// (nearest rank).
fn row(what: &str, runs: usize, mut work: impl FnMut(usize)) {
    let first = millis(|| work(0));
    let mut t: Vec<f64> = (1..runs).map(|i| millis(|| work(i))).collect();
    t.sort_by(f64::total_cmp);
    if t.is_empty() {
        println!("| {what} | {} | — | — | 1 |", shown(first));
        return;
    }
    let n = t.len();
    let p95 = t[((0.95 * n as f64).ceil() as usize).clamp(1, n) - 1];
    println!(
        "| {what} | {} | {} | {} | {runs} |",
        shown(first),
        shown(t[n / 2]),
        shown(p95)
    );
}

fn head() {
    println!("| Operation | First (ms) | Median (ms) | p95 (ms) | Runs |");
    println!("| --- | ---: | ---: | ---: | ---: |");
}

/// Bytes and files below a folder.
fn size_of(folder: &Path) -> (u64, u64) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return (0, 0);
    };
    entries.flatten().fold((0, 0), |(b, f), e| {
        let m = e.metadata().unwrap();
        let (x, y) = if m.is_dir() {
            size_of(&e.path())
        } else {
            (m.len(), 1)
        };
        (b + x, f + y)
    })
}

/// The most memory this process has held, in MiB, as the system says.
fn peak() -> Option<f64> {
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        let line = status.lines().find(|l| l.starts_with("VmHWM"))?;
        return line
            .split_whitespace()
            .nth(1)?
            .parse::<f64>()
            .ok()
            .map(|k| k / 1024.0);
    }
    let ask = format!("(Get-Process -Id {}).PeakWorkingSet64", std::process::id());
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &ask])
        .output()
        .ok()?;
    let bytes: f64 = String::from_utf8_lossy(&out.stdout).trim().parse().ok()?;
    Some(bytes / 1024.0 / 1024.0)
}

struct Bench {
    registry: Arc<Registry>,
    desk: Desk,
    path: PathBuf,
}

impl Bench {
    fn new(path: PathBuf) -> Self {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&ov_std::StdExtension).unwrap();
        registry.load(&ov_data::DataExtension).unwrap();
        registry.load(&ov_eval::EvalExtension).unwrap();
        let registry = Arc::new(registry);
        Self {
            desk: Desk::new(registry.clone(), RunHost::default()),
            registry,
            path,
        }
    }

    fn ask_at(&self, version: Option<&str>, request: Value) -> Value {
        let name = request["op"].to_string();
        let request = serde_json::from_value(request).unwrap_or_else(|e| panic!("{name}: {e}"));
        let by = Author::person("bench");
        unwatched(|w| self.desk.ask(&self.path, version, request, &by, w))
            .unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    fn ask(&self, request: Value) -> Value {
        self.ask_at(None, request)
    }

    /// Every file read again, as a program just started would.
    fn fresh(&self) -> Desk {
        Desk::new(self.registry.clone(), RunHost::default())
    }

    fn end(&self, samples: u64) {
        println!();
        println!("| On disk | Files | MiB | Bytes a sample |");
        println!("| --- | ---: | ---: | ---: |");
        for part in [
            "objects", "versions", "draft", "history", "cache", "studies",
        ] {
            let (bytes, files) = size_of(&self.path.join(part));
            println!(
                "| `{part}` | {files} | {:.1} | {} |",
                bytes as f64 / 1048576.0,
                bytes / samples
            );
        }
        println!();
        match peak() {
            Some(m) => println!("Peak memory of the process: {m:.0} MiB."),
            None => println!("Peak memory: not known on this system."),
        }
    }
}

fn pgm(width: usize, height: usize, pixels: &[u8]) -> Vec<u8> {
    let mut bytes = format!("P5\n{width} {height}\n255\n").into_bytes();
    bytes.extend_from_slice(pixels);
    bytes
}

fn schema() -> Value {
    json!({"version": 1, "single_label": true, "classes": [
        {"id": "good", "name": "Good", "role": "label", "acceptance": "accept"},
        {"id": "bad", "name": "Bad", "role": "label", "acceptance": "reject"},
        {"id": "dirt", "name": "Dirt", "role": "object"},
        {"id": "stain", "name": "Stain", "role": "region"},
    ]})
}

fn samples(root: &Path, n: usize) {
    println!("### M8: {n} samples\n");
    // Pictures, and a list that says what is known of each.
    let source = root.join("source");
    std::fs::create_dir_all(&source).unwrap();
    let mut records = String::new();
    for i in 0..n {
        let mut pixels = [90u8; 48];
        pixels[..4].copy_from_slice(&(i as u32).to_le_bytes());
        let name = format!("{i:06}.pgm");
        std::fs::write(source.join(&name), pgm(8, 6, &pixels)).unwrap();
        let part = ["train", "train", "train", "validation", "test"][i % 5];
        let record = json!({
            "image": name,
            "label": if i % 10 == 0 { "bad" } else { "good" },
            "partition": part,
            "group": format!("part {}", i / 4),
            "metadata": {"camera": format!("cam {}", i % 3), "shift": i % 7, "temperature": 20.0 + (i % 100) as f64 / 10.0},
            "annotations": [{"class": "dirt", "geometry": {"type": "std.rectangle", "value": {
                "center": {"x": 4.0, "y": 3.0}, "width": 2.0, "height": 2.0}}}],
        });
        records.push_str(&format!("{record}\n"));
    }
    std::fs::write(source.join("records.jsonl"), records).unwrap();

    let b = Bench::new(root.join("set"));
    head();
    b.ask(json!({"op": "create", "name": "Bench"}));
    b.ask(json!({"op": "edit", "edit": {"edit": "set_schema", "schema": schema()}}));
    row("import with labels, metadata and boxes", 1, |_| {
        let made = b.ask(json!({"op": "import", "source": source, "format": "openvision.format.records", "state": "accepted"}));
        assert_eq!(made["report"]["added"], json!(n));
    });
    row("freeze a version", 1, |_| {
        b.ask(json!({"op": "freeze", "message": "first"}));
    });
    row("open the dataset and read it whole", 5, |_| {
        let desk = b.fresh();
        let page: ov_eval::service::Request =
            serde_json::from_value(json!({"op": "page", "limit": 1})).unwrap();
        let by = Author::person("bench");
        unwatched(|w| desk.ask(&b.path, None, page, &by, w)).unwrap();
    });
    let page = |extra: Value| {
        let mut request = json!({"op": "page", "limit": 100});
        request
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        b.ask(request)
    };
    row("the first hundred", 50, |_| {
        page(json!({}));
    });
    row("a hundred somewhere in the middle", 50, |i| {
        page(json!({"offset": (i * 7919) % n}));
    });
    row("filter: partition, camera and label", 50, |i| {
        let found = page(json!({"query": {"condition": {"is": "all", "of": [
            {"is": "partition", "partition": "train"},
            {"is": "field", "field": "camera", "value": {"test": "one_of", "values": [format!("cam {}", i % 3)]}},
            {"is": "annotations", "filter": {"class": "bad"}},
        ]}}}));
        assert!(found["total"].as_u64().unwrap() > 0);
    });
    row("sort by a number", 50, |_| {
        page(json!({"sort": [{"by": "field:temperature", "descending": true}]}));
    });
    row("count by camera", 50, |_| {
        page(json!({"group_by": "field:camera"}));
    });
    let id = |i: usize| format!("s{:06}", 1 + (i * 7919) % n);
    row("one sample with its annotations", 100, |i| {
        b.ask(json!({"op": "sample", "sample": id(i)}));
    });
    row("change one label", 50, |i| {
        b.ask(json!({"op": "edit", "edit": {"edit": "label", "samples": [id(i)], "class": "bad", "present": true}}));
    });
    row("draw a rectangle", 50, |i| {
        b.ask(json!({"op": "edit", "edit": {"edit": "draw", "sample": id(i), "class": "dirt", "type": "std.rectangle", "points": [[1, 1], [3, 3]]}}));
    });
    row("undo", 50, |_| {
        b.ask(json!({"op": "undo"}));
    });
    row("tag a tenth of them at once", 5, |i| {
        b.ask(json!({"op": "edit", "edit": {"edit": "tag", "samples": {"query": {"condition": {"is": "annotations", "filter": {"class": "bad"}}}}, "add": [format!("round {i}")]}}));
    });
    row("freeze after these changes", 1, |_| {
        b.ask(json!({"op": "freeze", "message": "second"}));
    });
    row("compare the two versions", 5, |_| {
        b.ask(json!({"op": "compare_versions", "from": "v0001", "to": "v0002"}));
    });
    row("check every annotation", 3, |_| {
        b.ask(json!({"op": "check"}));
    });
    row("find identical images", 3, |_| {
        b.ask(json!({"op": "duplicates"}));
    });
    row("divide into three partitions (preview)", 3, |_| {
        b.ask(json!({"op": "preview_split", "reassign": true, "shares": [{"partition": "train", "share": 0.6}, {"partition": "validation", "share": 0.2}, {"partition": "test", "share": 0.2}], "method": {"method": "stratified", "seed": 1, "by": ["class"]}}));
    });
    row("export as COCO without images", 1, |_| {
        b.ask(json!({"op": "export", "format": "openvision.format.coco", "target": root.join("coco"), "version": "v0002", "images": false}));
    });

    // Predictions from a file: the numbers without any inspection.
    let found = root.join("found.jsonl");
    let mut lines = String::new();
    for i in 0..n {
        let score = if i % 10 == 0 { 0.4 } else { 0.1 } + (i * 37 % 100) as f64 / 200.0;
        let label = if score > 0.45 { "bad" } else { "good" };
        let line = json!({"sample": format!("s{:06}", i + 1), "score": score, "predicted": [
            {"id": "a000001", "revision": 1, "class": label, "state": "proposed", "source": "model"},
            {"id": "a000002", "revision": 1, "class": "dirt", "state": "proposed", "source": "model", "score": score, "geometry": {"type": "std.rectangle", "value": {
                "center": {"x": 4.0 + (i % 3) as f64, "y": 3.0}, "width": 2.0, "height": 2.0}}},
        ]});
        lines.push_str(&format!("{line}\n"));
    }
    std::fs::write(&found, lines).unwrap();
    row("study: compare, 30 metrics, intervals", 1, |_| {
        let made = b.ask(json!({"op": "create_study", "run": true, "definition": {
            "name": "bench", "version": "v0001", "query": {}, "predictions": {"from": "file", "path": found}}}));
        assert_eq!(made["record"]["status"], "completed");
    });
    row(
        "show the study: metrics, confusion matrix, curves",
        20,
        |_| {
            b.ask(json!({"op": "study", "study": "e0001"}));
        },
    );
    row("results: the wrong labels", 20, |_| {
        b.ask(json!({"op": "results", "study": "e0001", "request": {"filters": [{"is": "wrong_label"}], "limit": 100}}));
    });
    row("one result with both annotations", 20, |i| {
        b.ask(json!({"op": "result", "study": "e0001", "sample": id(i)}));
    });
    row("every threshold on the score", 5, |_| {
        b.ask(
            json!({"op": "thresholds", "study": "e0001", "request": {"subject": {"on": "score"}}}),
        );
    });
    b.end(n as u64);
}

const FINDER: &str = r#"{
  "format": "openvision.workflow", "format_version": 5, "name": "Bright things",
  "inputs": { "image": { "type": "core.image" } },
  "outputs": {
    "blobs": { "type": { "type": "core.list", "args": ["std.blob"] }, "source": { "node": "blobs", "port": "blobs" } },
    "mask": { "type": "core.image", "source": { "node": "mask", "port": "image" } }
  },
  "nodes": {
    "mask": { "type": "std.image.threshold", "type_version": 1, "inputs": { "image": { "input": "image" }, "threshold": { "const": 180 } } },
    "label": { "type": "std.segment.label", "type_version": 1, "inputs": { "mask": { "connection": { "node": "mask", "port": "image" } } } },
    "blobs": { "type": "std.segment.blobs", "type_version": 1, "inputs": { "labels": { "connection": { "node": "label", "port": "labels" } } } }
  }
}"#;

/// Looks inside the box a person draws.
const ASSISTANT: &str = r#"{
  "format": "openvision.workflow", "format_version": 5, "name": "Bright in the box",
  "inputs": {
    "image": { "type": "core.image" },
    "box": { "type": { "type": "core.optional", "args": ["std.rectangle"] } }
  },
  "outputs": { "mask": { "type": "core.image", "source": { "node": "mask", "port": "image" } } },
  "nodes": {
    "box": { "type": "std.optional.require", "type_version": 1, "inputs": { "optional": { "input": "box" } } },
    "crop": { "type": "std.image.crop", "type_version": 1, "inputs": { "image": { "input": "image" }, "rectangle": { "connection": { "node": "box", "port": "value" } } } },
    "mask": { "type": "std.image.threshold", "type_version": 1, "inputs": { "image": { "connection": { "node": "crop", "port": "image" } }, "threshold": { "const": 180 } } }
  }
}"#;

fn images(root: &Path, w: usize, h: usize) {
    let n = 24usize;
    println!("### M8: {n} images of {w} × {h}\n");
    let source = root.join("source");
    std::fs::create_dir_all(&source).unwrap();
    for i in 0..n {
        // Noise that does not compress, and twelve bright discs.
        let mut state = i as u32 + 1;
        let mut pixels: Vec<u8> = (0..w * h)
            .map(|_| {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                60 + (state >> 28) as u8
            })
            .collect();
        for k in 0..12 {
            let (x, y) = ((k % 4 * 2 + 1) * w / 8, (k / 4 * 2 + 1) * h / 6);
            let r = h / 20 + i % 5;
            for v in y - r..y + r {
                for u in x - r..x + r {
                    if (u as f64 - x as f64).hypot(v as f64 - y as f64) < r as f64 {
                        pixels[v * w + u] = 220;
                    }
                }
            }
        }
        std::fs::write(source.join(format!("{i:03}.pgm")), pgm(w, h, &pixels)).unwrap();
    }
    let workflow = root.join("find.ovflow.json");
    std::fs::write(&workflow, FINDER).unwrap();
    let assistant = root.join("assist.ovflow.json");
    std::fs::write(&assistant, ASSISTANT).unwrap();
    let b = Bench::new(root.join("set"));
    head();
    b.ask(json!({"op": "create", "name": "Bench"}));
    b.ask(json!({"op": "edit", "edit": {"edit": "set_schema", "schema": schema()}}));
    let before = Instant::now();
    row(&format!("import {n} images"), 1, |_| {
        b.ask(json!({"op": "import", "source": source}));
    });
    let seconds = before.elapsed().as_secs_f64();
    let mib = (n * w * h) as f64 / 1048576.0;
    let of = |i: usize| format!("s{:06}", 1 + i % n);
    for (what, side) in [("made", 256), ("from the cache", 256)] {
        row(&format!("thumbnail, {what}"), n, |i| {
            b.desk
                .thumbnail(
                    &b.path,
                    None,
                    &ov_core::data::SampleId::numbered(1 + (i % n) as u64),
                    side,
                )
                .unwrap();
        });
    }
    let found = json!({"path": workflow});
    let rules = json!([{"output": "blobs", "becomes": {"as": "annotations", "class": "dirt", "type": "std.polygon"}}]);
    row("proposals for one image, stored", n, |i| {
        b.ask(json!({"op": "propose", "workflow": found, "request": {"query": {"condition": {"is": "listed", "samples": [of(i)]}}, "rules": rules}, "apply": true}));
    });
    // A box around the first disc.
    let (x, y, r) = (w as f64 / 8.0, h as f64 / 6.0, h as f64 / 15.0);
    let corners = json!([[x - r, y - r], [x + r, y + r]]);
    let area_rule = json!([{"output": "mask", "becomes": {"as": "annotations", "class": "stain", "type": "std.mask"}}]);
    row("assisted annotation: the area in a box", n, |i| {
        b.ask(json!({"op": "assist", "workflow": {"path": assistant, "setup": {"inputs": {"image": {"from": "image"}, "box": {"from": "box"}}}}, "request": {"sample": of(i), "prompts": {"corners": corners}, "rules": area_rule}}));
    });
    // A large area painted, then worked on.
    let (fw, fh) = (w as f64, h as f64);
    let painted = b.ask(json!({"op": "edit", "edit": {"edit": "draw_mask", "sample": of(0), "class": "stain", "path": [[fw * 0.2, fh * 0.5], [fw * 0.8, fh * 0.5]], "radius": fh * 0.2, "exclusive": false}}));
    let area = painted["annotations"][0].clone();
    let change = |change: Value| {
        b.ask(json!({"op": "edit", "edit": {"edit": "change", "sample": of(0), "annotations": [area], "change": change}}));
    };
    row("one stroke of the brush on an area", 30, |i| {
        let x = fw * (0.2 + 0.02 * i as f64);
        change(
            json!({"set": "paint", "path": [[x, fh * 0.3], [x + fw * 0.05, fh * 0.35]], "radius": 8.0, "erase": i % 2 == 1, "exclusive": true}),
        );
    });
    let dirt = b.ask(json!({"op": "sample", "sample": of(0)}));
    let polygon = dirt["annotations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["geometry"]["type"] == "std.polygon")
        .unwrap()["id"]
        .clone();
    let vertices = dirt["annotations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == polygon)
        .unwrap()["geometry"]["value"]["vertices"]
        .as_array()
        .map_or(0, Vec::len);
    let drawing = b.ask(json!({"op": "draw", "of": "sample", "sample": of(0)}));
    let handle = drawing["annotations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == polygon)
        .and_then(|a| {
            a["overlay"]["handles"]
                .as_array()?
                .iter()
                .find(|h| h["role"] == "vertex")
                .cloned()
        });
    if let Some(handle) = handle {
        row(
            &format!("move a corner of a polygon with {vertices}"),
            30,
            |i| {
                let to = [
                    handle["x"].as_f64().unwrap() + 0.1 * (1 + i % 3) as f64,
                    handle["y"].as_f64().unwrap(),
                ];
                b.ask(json!({"op": "edit", "edit": {"edit": "change", "sample": of(0), "annotations": [polygon], "change": {"set": "handle", "handle": handle["id"], "to": to}}}));
            },
        );
    }
    row("what the editor draws over it", 30, |_| {
        b.ask(json!({"op": "draw", "of": "sample", "sample": of(0)}));
    });
    let whole = b.ask(json!({"op": "sample", "sample": of(0)}));
    let mask = whole["annotations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == area)
        .unwrap()["geometry"]
        .clone();
    let text = serde_json::to_string(&mask).unwrap();
    row("write the area as JSON", 30, |_| {
        serde_json::to_string(&mask).unwrap();
    });
    row("near duplicates: every image looked at", 1, |_| {
        b.ask(json!({"op": "duplicates", "near": {}}));
    });
    b.ask(json!({"op": "edit", "edit": {"edit": "review_proposals", "samples": {"query": {}}, "state": "accepted"}}));
    b.ask(json!({"op": "freeze", "message": "first"}));
    let study = |name: &str, levels: Value| {
        let made = b.ask(json!({"op": "create_study", "run": true, "definition": {
            "name": name, "version": "v0001", "query": {}, "levels": levels, "predictions": {
                "from": "workflow", "path": workflow, "outputs": [
                    {"output": "blobs", "becomes": {"as": "annotations", "class": "dirt", "type": "std.polygon"}},
                ]}}}));
        assert_eq!(made["record"]["status"], "completed");
    };
    let start = Instant::now();
    row("study of all images: run, compare, metrics", 1, |_| {
        study("plain", json!([]));
    });
    let plain = start.elapsed().as_secs_f64();
    let turned: Vec<Value> = [1.0, 2.0, 4.0]
        .map(|angle| json!({"name": format!("{angle}°"), "value": angle, "recipe": {"steps": [{"transformation": "openvision.rotate", "parameters": {"angle": angle}}]}}))
        .into();
    row("the same under three rotations", 1, |_| {
        study("turned", json!(turned));
    });
    println!();
    println!(
        "Import {:.0} MiB/s, study {:.1} images a second. The area is {} bytes of JSON for {} pixels.",
        mib / seconds,
        n as f64 / plain,
        text.len(),
        w * h
    );
    b.end(n as u64);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = std::env::temp_dir().join(format!("ov-m8-bench-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["samples", n] => samples(&root, n.parse().unwrap()),
        ["images", size] => {
            let (w, h) = size.split_once('x').unwrap();
            images(&root, w.parse().unwrap(), h.parse().unwrap());
        }
        _ => println!("samples <number> | images <width>x<height>"),
    }
    let _ = std::fs::remove_dir_all(&root);
}
