//! An extension that depends on `ov-core` alone takes part in a dataset and
//! in its evaluation: its field, its annotation type, its check, analysis,
//! metric, transformation, study analysis and report, found by their ids
//! and kept in files. Neither service knows about it.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ov_core::Registry;
use ov_core::data::{SampleId, Shapes};
use ov_data::{
    Author, CheckRequest, DataEdit, DataExtension, Dataset, FreezeRequest, ImportRequest,
    NewDataset, RunHost, unwatched,
};
use ov_eval::{EvalExtension, MeasurementAnalysis, MeasurementTable, ReportRequest, Study};
use serde_json::json;

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn registry() -> Arc<Registry> {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&DataExtension).unwrap();
    registry.load(&EvalExtension).unwrap();
    for e in [
        &ov_ext_example::ExampleExtension as &dyn ov_core::Extension,
        &ov_ext_example::ExampleSpatialExtension,
        &ov_ext_example::ExampleDataExtension,
    ] {
        registry.load(e).unwrap();
    }
    Arc::new(registry)
}

fn me() -> Author {
    Author::person("Ada")
}

/// Two pictures of a ring; `dirt` gray inside the hole or on the ring.
fn pictures(folder: &Path) {
    std::fs::create_dir_all(folder).unwrap();
    for (name, at) in [("a.png", 50.0), ("b.png", 70.0)] {
        let image = image::GrayImage::from_fn(100, 100, |x, y| {
            let (x, y) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
            let r = (x - 50.0).hypot(y - 50.0);
            let dirt = (x - at).hypot(y - 50.0) < 4.0;
            image::Luma([if dirt {
                250
            } else if (10.0..30.0).contains(&r) {
                120
            } else {
                20
            }])
        });
        image.save(folder.join(name)).unwrap();
    }
}

fn dataset(root: &Path) -> Dataset {
    pictures(&root.join("pictures"));
    let new = NewDataset {
        name: "Rings".into(),
        ..NewDataset::default()
    };
    let mut d = Dataset::create(&root.join("rings"), new, registry()).unwrap();
    let request = ImportRequest {
        source: root.join("pictures").to_string_lossy().into_owned(),
        ..ImportRequest::default()
    };
    d.import_now(&request, &me()).unwrap();

    // The field as the extension describes it, and a class that is drawn
    // with the extension's type.
    let field = d
        .registry()
        .data()
        .find("metadata_field", "example.tool_hours")
        .unwrap()
        .as_field()
        .unwrap()
        .clone();
    let schema = json!({"version": 1, "single_label": true, "classes": [
        {"id": "good", "name": "Good", "role": "label", "acceptance": "accept"},
        {"id": "dirty", "name": "Dirty", "role": "label", "acceptance": "reject"},
        {"id": "ring", "name": "Ring", "role": "region"},
        {"id": "dirt", "name": "Dirt", "role": "object"},
    ]});
    let mut edits = vec![
        DataEdit::SetFields {
            fields: vec![field],
            drop: Default::default(),
        },
        DataEdit::SetSchema {
            schema: serde_json::from_value(schema).unwrap(),
            migrate: Default::default(),
        },
    ];
    for (n, x, hours) in [(1, 50.0, 20.0), (2, 70.0, 990.0)] {
        let annotations = json!([
            {"class": "dirty"},
            {"class": "ring", "geometry": {"type": "example.annulus", "value": {
                "center": {"x": 50.0, "y": 50.0}, "inner_radius": 10.0, "outer_radius": 30.0,
            }}},
            {"class": "dirt", "geometry": {"type": "std.rectangle", "value": {
                "center": {"x": x, "y": 50.0}, "width": 8.0, "height": 8.0,
            }}},
        ]);
        edits.push(DataEdit::Annotate {
            sample: SampleId::numbered(n),
            annotations: serde_json::from_value(annotations).unwrap(),
        });
        edits.push(DataEdit::SetField {
            samples: (&SampleId::numbered(n)).into(),
            field: "example.tool_hours".into(),
            value: Some(hours.into()),
        });
    }
    let all = DataEdit::Batch {
        summary: "annotate".into(),
        edits,
    };
    d.apply(&all, &me(), None).unwrap();
    d
}

#[test]
fn an_extension_takes_part_in_datasets_and_studies() {
    let root =
        Folder(std::env::temp_dir().join(format!("ov-eval-extension-{}", std::process::id())));
    let mut d = dataset(&root.0);

    // Its check finds the dirt that lies in the hole.
    let found = unwatched(|w| {
        d.draft()
            .check(&CheckRequest::default(), Shapes::new(d.registry()), w)
    })
    .unwrap();
    let off: Vec<_> = found
        .findings
        .iter()
        .filter(|f| f.code == "example-off-ring")
        .collect();
    assert_eq!(off.len(), 1);
    assert_eq!(off[0].samples, [SampleId::numbered(1)]);

    // A value its field does not allow is refused like any other.
    let wrong = DataEdit::SetField {
        samples: (&SampleId::numbered(1)).into(),
        field: "example.tool_hours".into(),
        value: Some((-1.0).into()),
    };
    assert!(d.apply(&wrong, &me(), None).is_err());

    let freeze = FreezeRequest {
        message: "rings".into(),
        ..FreezeRequest::default()
    };
    unwatched(|w| d.freeze(&freeze, &me(), w)).unwrap();

    // Read again by another process: the ring is still one.
    let path = d.root().to_path_buf();
    drop(d);
    let d = Dataset::open(&path, registry()).unwrap();
    let sample = d
        .version("v0001")
        .unwrap()
        .get(&SampleId::numbered(2))
        .unwrap();
    assert!(
        sample
            .annotations
            .iter()
            .filter_map(|a| a.geometry.as_ref())
            .any(|g| g.ty.as_str() == "example.annulus")
    );

    // A study with its metric under its light: whatever is brighter than
    // 200 is dirt.
    let workflow = json!({
        "format": "openvision.workflow", "format_version": 5, "name": "Dirt",
        "inputs": {"image": {"type": "core.image"}},
        "outputs": {"blobs": {
            "type": {"type": "core.list", "args": ["std.blob"]},
            "source": {"node": "blobs", "port": "blobs"},
        }},
        "nodes": {
            "mask": {"type": "std.image.threshold", "type_version": 1, "inputs": {
                "image": {"input": "image"}, "threshold": {"const": 200}}},
            "label": {"type": "std.segment.label", "type_version": 1, "inputs": {
                "mask": {"connection": {"node": "mask", "port": "image"}}}},
            "blobs": {"type": "std.segment.blobs", "type_version": 1, "inputs": {
                "labels": {"connection": {"node": "label", "port": "labels"}}}},
        },
    });
    let file = root.0.join("dirt.ovwf.json");
    std::fs::write(&file, workflow.to_string()).unwrap();
    let definition = json!({
        "name": "Rings",
        "version": "v0001",
        "predictions": {"from": "workflow", "path": file.to_string_lossy(), "outputs": [
            {"output": "blobs", "becomes": {"as": "annotations", "class": "dirt"}}]},
        "levels": [{"name": "as it is"}, {"name": "side light", "recipe": {"steps": [
            {"transformation": "example.transform.side_light", "parameters": {"loss": 0.5}}]}}],
        "options": {"contributed": [{"metric": "example.metric.cost"}]},
    });
    let definition = serde_json::from_value(definition).unwrap();
    let host = RunHost::default();
    let mut study =
        unwatched(|w| Study::create(&d, definition, Path::new("."), &host, &me(), w)).unwrap();
    let summary = unwatched(|w| study.run(&d, &host, w)).unwrap();
    // Nobody reports the label and the ring: two classes missed at 100
    // each. At x = 50 the side light leaves 250 · 0.75, at 70 250 · 0.65:
    // the dirt is missed, too.
    for (level, cost) in summary.levels.iter().zip([200.0, 300.0]) {
        let found = level.metric("example.metric.cost.per_part").unwrap();
        assert_eq!(found.value.value(), Some(cost), "{}", level.name);
        assert_eq!(found.unit.as_deref(), Some("EUR"));
    }

    // Its report is written from the same document as every other.
    let document = study.report(&d, &ReportRequest::default()).unwrap();
    let text = ov_eval::write_report(d.registry(), "example.report.verdict", &document).unwrap();
    assert_eq!(text, "Rings: 2 samples, 0 of 0 criteria met\n");

    // And its analysis of a measurement study.
    let table = MeasurementTable::from_csv(
        "part,measured,reference,example.tool_hours\na,10,10,20\na,10.5,10,900\n",
        "width",
        "mm",
    )
    .unwrap();
    let analysis = MeasurementAnalysis {
        contributed: serde_json::from_value(json!([{"analyzer": "example.study.tool_wear"}]))
            .unwrap(),
        ..MeasurementAnalysis::default()
    };
    let report = ov_eval::analyse_measurements(table, &analysis, d.registry()).unwrap();
    let wear = &report.contributed["example.study.tool_wear"];
    assert_eq!(wear.values["worn"], Some(0.5));
}
