//! Plates whose best level is known without running anything; shared with
//! the tests of the command line and of MCP.
#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use ov_core::Registry;
use ov_core::data::SampleId;
use ov_data::{
    Author, DataEdit, DataExtension, Dataset, FreezeRequest, ImportRequest, NewDataset, unwatched,
};
use ov_eval::EvalExtension;
use ov_optimize::OptimizeExtension;
use serde_json::{Value, json};

pub struct Folder(pub PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn folder() -> Folder {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("ov-optimize-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    Folder(path)
}

pub fn registry() -> Arc<Registry> {
    let mut registry = Registry::with_core().unwrap();
    for e in [
        &ov_std::StdExtension as &dyn ov_core::Extension,
        &DataExtension,
        &EvalExtension,
        &OptimizeExtension,
    ] {
        registry.load(e).unwrap();
    }
    Arc::new(registry)
}

pub fn me() -> Author {
    Author::person("Ada")
}

/// Parts to develop with, then parts of the final test.
pub const VAL: u32 = 20;
pub const TEST: u32 = 8;

/// Every second plate is bad. Good ones have dust of gray 40 to 78, bad
/// ones a scratch of gray 100 to 138: a level from 78 to 99 separates them.
pub fn plate(n: u32) -> image::GrayImage {
    let gray = if n % 2 == 1 { 100 } else { 40 } + 2 * (n % 20) as u8;
    image::GrayImage::from_fn(64, 48, |x, y| {
        let marked = (10..20).contains(&x) && (10..20).contains(&y);
        // No two plates are the same file.
        let corner = (x == 0 && y == 0).then_some((n % 30) as u8);
        image::Luma([corner.unwrap_or(if marked { gray } else { 10 })])
    })
}

pub fn plates(root: &Path) -> Dataset {
    let pictures = root.join("pictures");
    std::fs::create_dir_all(&pictures).unwrap();
    for n in 0..VAL + TEST {
        plate(n)
            .save(pictures.join(format!("p{n:03}.png")))
            .unwrap();
    }
    let new = NewDataset {
        name: "Plates".into(),
        ..NewDataset::default()
    };
    let mut d = Dataset::create(&root.join("plates"), new, registry()).unwrap();
    let request = ImportRequest {
        source: pictures.to_string_lossy().into_owned(),
        duplicates: ov_data::Duplicates::Add,
        ..ImportRequest::default()
    };
    d.import_now(&request, &me()).unwrap();
    let mut edits = vec![
        json!({"edit": "set_schema", "schema": {"version": 1, "single_label": true, "classes": [
            {"id": "good", "name": "Good", "role": "label", "acceptance": "accept"},
            {"id": "bad", "name": "Bad", "role": "label", "acceptance": "reject"},
        ]}}),
    ];
    for (id, role) in [("val", "validation"), ("test", "test")] {
        edits.push(
            json!({"edit": "define_partition", "partition": {"id": id, "name": id, "role": role}}),
        );
    }
    for n in 0..VAL + TEST {
        let sample = json!([SampleId::numbered(u64::from(n) + 1)]);
        let class = if n % 2 == 1 { "bad" } else { "good" };
        let part = if n < VAL { "val" } else { "test" };
        edits.push(json!({"edit": "label", "samples": sample, "class": class, "present": true}));
        edits.push(json!({"edit": "set_partition", "samples": sample, "partition": part}));
    }
    edits.push(
        json!({"edit": "lock_partition", "partition": "test", "locked": true, "reason": "final"}),
    );
    for e in edits {
        let edit: DataEdit =
            serde_json::from_value(e.clone()).unwrap_or_else(|x| panic!("{e}: {x}"));
        d.apply(&edit, &me(), None).unwrap();
    }
    let request = FreezeRequest {
        message: "test".into(),
        allow_errors: true,
        manage_images: false,
    };
    unwatched(|w| d.freeze(&request, &me(), w)).unwrap();
    d
}

/// Counts things brighter than `level`, at most as many as a constant of a
/// node says; 0: all.
pub fn workflow(root: &Path) -> PathBuf {
    let path = root.join("finder.ovwf.json");
    let text = json!({
        "format": "openvision.workflow", "format_version": 5, "name": "Finder",
        "inputs": {
            "image": {"type": "core.image"},
            "level": {"type": "core.int", "default": 30},
        },
        "outputs": {"count": {"type": "core.int", "source": {"node": "blobs", "port": "count"}}},
        "nodes": {
            "mask": {"type": "std.image.threshold", "type_version": 1, "inputs": {"image": {"input": "image"}, "threshold": {"input": "level"}}},
            "label": {"type": "std.segment.label", "type_version": 1, "inputs": {"mask": {"connection": {"node": "mask", "port": "image"}}}},
            "blobs": {"type": "std.segment.blobs", "type_version": 1, "inputs": {"labels": {"connection": {"node": "label", "port": "labels"}}, "max_count": {"const": 0}}},
        },
    });
    std::fs::write(&path, serde_json::to_string_pretty(&text).unwrap()).unwrap();
    path
}

pub fn asked(workflow: &Path) -> Value {
    json!({
        "name": "Dust is no scratch",
        "evaluation": {
            "name": "trial", "version": "v0001",
            "query": {"condition": {"is": "partition", "partition": "val"}},
            "predictions": {"from": "workflow", "path": workflow, "outputs": [
                {"output": "count", "becomes": {"as": "annotations", "classes": {"0": "good", "1": "bad"}}},
            ]},
        },
        "parameters": [{"id": "level", "at": {"is": "input", "input": "level"},
            "values": {"are": "integer", "minimum": 20, "maximum": 220}}],
        "objectives": [{"metric": "acceptance.false_rejection"}],
        "requirements": [{"gate": {"metric": "acceptance.false_acceptance", "maximum": 0.0}}],
        "budget": {"trials": 16},
    })
}
