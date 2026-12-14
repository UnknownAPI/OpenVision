//! What an extension contributes to engineering work, shown with the example
//! extension, whose only dependency is `ov-core`: work prepared once, previews
//! on a smaller picture, what its values hold, and what a difference between
//! two of its resources means.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;

use ov_core::Registry;
use ov_data::unwatched;
use ov_workbench::{Request, Workbench};
use serde_json::{Value, json};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("ov-bench-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    fn file(&self, name: &str, content: &[u8]) -> String {
        let path = self.0.join(name);
        std::fs::write(&path, content).unwrap();
        path.to_string_lossy().into_owned()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn bench() -> Workbench {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_ext_example::ExampleExtension).unwrap();
    Workbench::new(Arc::new(registry))
}

fn ask(request: Value) -> Value {
    let request: Request = serde_json::from_value(request).unwrap();
    unwatched(|watch| bench().ask(request, watch)).unwrap()
}

fn picture(width: usize, height: usize) -> Vec<u8> {
    let mut data = format!("P5\n{width} {height}\n255\n").into_bytes();
    data.extend((0..width * height).map(|i| ((i % width) / 8 * 16 % 256) as u8));
    data
}

fn workflow() -> Vec<u8> {
    json!({
        "format": "openvision.workflow", "format_version": 5, "name": "Tone",
        "inputs": {"path": {"type": "core.string"}}, "outputs": {},
        "nodes": {
            "load": {"type": "std.image.load", "type_version": 1, "inputs": {"path": {"input": "path"}}},
            "tone": {"type": "example.image.tone", "type_version": 1, "inputs": {
                "image": {"connection": {"node": "load", "port": "image"}}, "gamma": {"const": 0.5}}},
            "map": {"type": "example.contrast_map", "type_version": 1, "inputs": {
                "image": {"connection": {"node": "tone", "port": "image"}}, "reach": {"const": 4}}}
        }
    })
    .to_string()
    .into_bytes()
}

#[test]
fn a_node_prepares_once_previews_smaller_and_says_what_it_holds() {
    let at = Folder::new("tone");
    let flow = at.file("tone.ovflow.json", &workflow());
    let image = at.file("wide.pgm", &picture(2560, 1920));
    let values = json!({"inputs": {"path": image}});

    let before = ov_ext_example::tone::tables_made();
    let profile = ask(json!({"op": "profile", "workflow": flow, "values": values, "warmup": 3}));
    assert_eq!(profile["profile"]["status"], "completed", "{profile}");
    // Five runs, one gamma, one table.
    assert_eq!(ov_ext_example::tone::tables_made() - before, 1);
    let nodes = profile["profile"]["nodes"].as_array().unwrap();
    let map = nodes.iter().find(|n| n["node"] == "map").unwrap();
    let held = map["output_memory"]["backing_bytes"].as_u64().unwrap();
    // The field, and a short list beside it.
    let field = 2560 * 1920 * 4;
    assert!((field..field + 1024).contains(&held), "{map}");

    let preview = |reach: i64, level: &str| {
        let request = json!({"op": "preview", "workflow": flow, "preview": {
            "revision": 0, "level": level, "node": "map", "inputs": values["inputs"], "max_side": 1280,
            "changes": [{"op": "set_binding", "node": "map", "port": "reach", "binding": {"const": reach}}],
        }});
        ask(request)
    };
    let small = preview(6, "approximate");
    assert_eq!(small["level"], "approximate", "{small}");
    assert_eq!(small["reduction"]["factor"], 2.0);
    // Six pixels of the picture are three of the smaller one.
    assert_eq!(small["reduction"]["adjusted"]["reach"], "3", "{small}");
    assert_eq!(small["authoritative"], false);
}

#[test]
fn a_resource_of_an_extension_says_what_a_difference_means() {
    let at = Folder::new("tolerance");
    let tolerance = |name: &str, minus: f64, plus: f64| {
        let content = json!({
            "format": "example.tolerance", "format_version": 1,
            "nominal": 12.5, "minus": minus, "plus": plus,
        });
        at.file(name, content.to_string().as_bytes())
    };
    let first = tolerance("old.ovtolerance.json", 0.05, 0.1);
    let second = tolerance("new.ovtolerance.json", 0.02, 0.2);
    let compared = ask(json!({"op": "compare_resources", "before": first, "after": second}));
    assert_eq!(compared["by_format"], true);
    assert_eq!(
        compared["differences"],
        json!([
            {"what": "minus", "before": "0.05", "after": "0.02", "meaning": "accepts fewer"},
            {"what": "plus", "before": "0.1", "after": "0.2", "meaning": "accepts more"},
        ])
    );
    let same = ask(json!({"op": "compare_resources", "before": first, "after": first}));
    assert_eq!(same["differences"], json!([]));
}
