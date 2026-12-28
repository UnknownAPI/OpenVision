//! Small datasets for tests.
#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ov_core::Registry;
use ov_core::data::{
    AnnotationSchema, ClassDefinition, ClassRole, FieldKind, Geometry, ImageRef, ImageStorage,
    MetadataField, Sample, SampleId,
};

use crate::files::unique;
use crate::{Author, DataEdit, DataExtension, Dataset, NewAnnotation, NewDataset, digest};

/// A new empty folder, deleted when it is dropped.
pub struct Folder(PathBuf);

impl std::ops::Deref for Folder {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn folder(name: &str) -> Folder {
    let path = std::env::temp_dir().join(format!(
        "ov-data-{name}-{}-{}",
        std::process::id(),
        unique()
    ));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    Folder(path)
}

pub fn registry() -> Arc<Registry> {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&DataExtension).unwrap();
    Arc::new(registry)
}

pub fn me() -> Author {
    Author::person("Ada")
}

pub fn bot() -> Author {
    Author::agent("bot")
}

/// A gray PNG of one shade.
pub fn png(width: u32, height: u32, shade: u8) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::GrayImage::from_pixel(width, height, image::Luma([shade]))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

pub fn schema() -> AnnotationSchema {
    use ov_core::data::Acceptance::{Accept, Reject};
    let mut good = ClassDefinition::new("good", "Good", ClassRole::Label);
    good.acceptance = Accept;
    let mut bad = ClassDefinition::new("bad", "Bad", ClassRole::Label);
    bad.acceptance = Reject;
    let mut scratch = ClassDefinition::new("scratch", "Scratch", ClassRole::Object);
    scratch.parent = Some("defect".into());
    scratch.attributes =
        vec![MetadataField::new("depth", "Depth", FieldKind::Number).between(0.0, 10.0)];
    AnnotationSchema {
        version: 1,
        classes: vec![
            good,
            bad,
            ClassDefinition::new("defect", "Defect", ClassRole::Object),
            scratch,
            ClassDefinition::new("solder", "Solder", ClassRole::Region),
            ClassDefinition::new("board", "Board", ClassRole::Region),
        ],
        single_label: true,
    }
}

pub fn create(root: &Path) -> Dataset {
    let mut dataset = Dataset::create(
        root,
        NewDataset {
            name: "Plates".into(),
            license: "CC0-1.0".into(),
            ..NewDataset::default()
        },
        registry(),
    )
    .unwrap();
    dataset
        .apply(
            &DataEdit::Batch {
                summary: "set up".into(),
                edits: vec![
                    DataEdit::SetSchema {
                        schema: schema(),
                        migrate: Default::default(),
                    },
                    DataEdit::SetFields {
                        fields: vec![
                            MetadataField::new("exposure", "Exposure", FieldKind::Number)
                                .in_unit("ms")
                                .between(0.0, 1000.0),
                            MetadataField::new("camera", "Camera", FieldKind::Choice)
                                .one_of(&["left", "right"]),
                            MetadataField::new("taken", "Taken", FieldKind::Timestamp),
                        ],
                        drop: Default::default(),
                    },
                ],
            },
            &me(),
            None,
        )
        .unwrap();
    dataset
}

/// Adds samples with a 100 × 80 image each, without an import.
pub fn add(dataset: &mut Dataset, count: u32) -> Vec<SampleId> {
    let shades: Vec<u8> = (0..count).map(|i| i as u8).collect();
    add_shades(dataset, &shades)
}

/// A dataset with one picture per shade.
pub fn shades(root: &Path, shades: &[u8]) -> Dataset {
    let mut dataset = create(root);
    add_shades(&mut dataset, shades);
    dataset
}

fn add_shades(dataset: &mut Dataset, shades: &[u8]) -> Vec<SampleId> {
    let mut tx = dataset.begin(&me());
    let store = dataset.draft().reader().objects().clone();
    let ids = (shades.iter().enumerate())
        .map(|(i, shade)| {
            let bytes = png(100, 80, *shade);
            let sha256 = digest(&bytes);
            store.write(&sha256, "png", &bytes).unwrap();
            tx.add(Sample {
                name: format!("plate {i}"),
                images: vec![ImageRef {
                    role: "main".into(),
                    sha256,
                    extension: "png".into(),
                    bytes: bytes.len() as u64,
                    width: 100,
                    height: 80,
                    format: "gray8".into(),
                    storage: ImageStorage::Managed,
                    original: None,
                    calibration: None,
                }],
                ..Sample::default()
            })
        })
        .collect();
    tx.check().unwrap();
    dataset.commit(tx, "add samples".into()).unwrap();
    ids
}

pub fn rectangle(x: f64, y: f64, w: f64, h: f64) -> Geometry {
    serde_json::from_value(serde_json::json!({
        "type": "std.rectangle",
        "value": {"center": {"x": x, "y": y}, "width": w, "height": h},
    }))
    .unwrap()
}

pub fn scratch(geometry: Geometry) -> NewAnnotation {
    NewAnnotation {
        class: "scratch".into(),
        geometry: Some(geometry),
        ..NewAnnotation::default()
    }
}
