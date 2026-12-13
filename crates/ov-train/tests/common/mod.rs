//! A small dataset and its way to a model, for every test.
#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use ov_core::Registry;
use ov_core::data::{Acceptance, AnnotationSchema, ClassDefinition, ClassRole, SampleId};
use ov_core::training::TrainingBackends;
use ov_data::{
    Author, Condition, DataEdit, DataExtension, Dataset, FreezeRequest, ImportRequest, NewDataset,
    Partition, PartitionRole, Selection, unwatched,
};
use ov_train::experiment::{Definition, Trial};
use ov_train::models::{Candidate, EvaluateRequest, ExportRequest};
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
    let path = std::env::temp_dir().join(format!("ov-train-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    Folder(path)
}

pub fn registry() -> Arc<Registry> {
    registry_with(&[])
}

pub fn registry_with(more: &[&dyn ov_core::Extension]) -> Arc<Registry> {
    let mut registry = Registry::with_core().unwrap();
    for e in [
        &ov_std::StdExtension as &dyn ov_core::Extension,
        &DataExtension,
        &ov_eval::EvalExtension,
        &ov_ai::AiExtension,
        &ov_train::TrainExtension,
        &ov_ext_example::ExampleExtension,
    ] {
        registry.load(e).unwrap();
    }
    for e in more {
        registry.load(*e).unwrap();
    }
    Arc::new(registry)
}

pub fn me() -> Author {
    Author::person("Ada")
}

/// Pictures of 40 × 24, bright on the left for `left` and on the right for
/// `right`, each with its own noise; every third one of each part.
pub fn pictures(folder: &Path) {
    std::fs::create_dir_all(folder).unwrap();
    for i in 0..60u32 {
        let left = i % 2 == 0;
        let image = image::RgbImage::from_fn(40, 24, |x, y| {
            let lit = (x < 20) == left;
            let noise = (x * 7 + y * 13 + i * 29) % 37;
            let v = (if lit { 170 } else { 60 } + noise) as u8;
            image::Rgb([v, v / 2 + 20, 255 - v])
        });
        let name = if left { "left" } else { "right" };
        image
            .save(folder.join(format!("{i:03}-{name}.png")))
            .unwrap();
    }
}

/// Samples 0–35 to learn from, 36–47 to validate with, 48–59 to test with.
pub fn dataset(root: &Path) -> Dataset {
    dataset_in(root, registry())
}

pub fn dataset_in(root: &Path, registry: Arc<Registry>) -> Dataset {
    pictures(&root.join("pictures"));
    let new = NewDataset {
        name: "Sides 2".into(),
        ..NewDataset::default()
    };
    let mut d = Dataset::create(&root.join("sides"), new, registry).unwrap();
    let request = ImportRequest {
        source: root.join("pictures").to_string_lossy().into_owned(),
        ..ImportRequest::default()
    };
    d.import_now(&request, &me()).unwrap();
    let mut left = ClassDefinition::new("left", "Left", ClassRole::Label);
    left.acceptance = Acceptance::Accept;
    let mut right = ClassDefinition::new("right", "Right", ClassRole::Label);
    right.acceptance = Acceptance::Reject;
    let schema = AnnotationSchema {
        version: 1,
        classes: vec![left, right],
        single_label: true,
    };
    let mut edits = vec![DataEdit::SetSchema {
        schema,
        migrate: Default::default(),
    }];
    for (id, role) in [
        ("training", PartitionRole::Training),
        ("validation", PartitionRole::Validation),
        ("test", PartitionRole::Test),
    ] {
        edits.push(DataEdit::DefinePartition {
            partition: Partition::new(id, id, role),
        });
    }
    let ids: Vec<SampleId> = unwatched(|w| d.draft().select(&Default::default(), w)).unwrap();
    assert_eq!(ids.len(), 60);
    for (i, id) in ids.iter().enumerate() {
        edits.push(DataEdit::Label {
            samples: Selection::from(id),
            class: if i % 2 == 0 { "left" } else { "right" }.into(),
            present: true,
        });
        let partition = match i {
            0..36 => "training",
            36..48 => "validation",
            _ => "test",
        };
        edits.push(DataEdit::SetPartition {
            samples: Selection::from(id),
            partition: Some(partition.into()),
        });
    }
    let all = DataEdit::Batch {
        summary: "annotate".into(),
        edits,
    };
    d.apply(&all, &me(), None).unwrap();
    let lock = DataEdit::LockPartition {
        partition: "test".into(),
        locked: true,
        reason: "for the last test".into(),
    };
    d.apply(&lock, &me(), None).unwrap();
    let request = FreezeRequest {
        message: "first".into(),
        allow_errors: true,
        manage_images: false,
    };
    unwatched(|w| d.freeze(&request, &me(), w)).unwrap();
    d
}

pub fn definition(parameters: Value) -> Definition {
    let partition = |p: &str| serde_json::to_value(Condition::partition(p)).unwrap();
    serde_json::from_value(json!({
        "name": "Sides", "backend": "example.training", "architecture": "example.linear",
        "data": {
            "task": "classification", "version": "v0001",
            "training": {"condition": partition("training")},
            "validation": {"condition": partition("validation")},
            "test": ["test"],
        },
        "picture": {"width": 10, "height": 8, "fit": "stretch"},
        "parameters": parameters,
    }))
    .unwrap()
}

pub fn backends(d: &Dataset) -> TrainingBackends {
    d.registry().training_backends().clone()
}

pub fn trained(d: &mut Dataset, definition: Definition) -> Trial {
    let backends = backends(d);
    let trial = Trial::create(d, definition, Default::default(), &backends, &me()).unwrap();
    unwatched(|w| trial.run(d, &backends, &me(), w)).unwrap();
    trial
}

pub fn export(d: &Dataset, trial: &Trial) -> ov_data::Result<Candidate> {
    let request = ExportRequest {
        experiment: trial.id().into(),
        checkpoint: None,
        model: None,
        version: None,
    };
    unwatched(|w| Candidate::export(d, d.registry(), &request, &me(), w))
}

pub fn evaluation(model: &Candidate, partition: &str) -> EvaluateRequest {
    EvaluateRequest {
        model: model.id().into(),
        version: None,
        query: Condition::partition(partition).into(),
        levels: Vec::new(),
        options: Default::default(),
    }
}
