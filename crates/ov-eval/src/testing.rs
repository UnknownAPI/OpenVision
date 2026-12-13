//! Small datasets whose pictures are drawn here, so that what an
//! inspection has to find is known without running one.
#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use ov_core::Registry;
use ov_core::data::{
    Acceptance, AnnotationSchema, ClassDefinition, ClassRole, FieldKind, Geometry, MetadataField,
    SampleId,
};
use ov_data::{
    Author, DataEdit, DataExtension, Dataset, FreezeRequest, ImportRequest, NewAnnotation,
    NewDataset, Selection, unwatched,
};
use serde_json::json;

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

pub fn folder() -> Folder {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("ov-eval-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    Folder(path)
}

pub fn registry() -> Arc<Registry> {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&DataExtension).unwrap();
    registry.load(&crate::EvalExtension).unwrap();
    Arc::new(registry)
}

pub fn me() -> Author {
    Author::person("Ada")
}

/// A dark picture of 120 × 90 with bright squares (x, y, side).
pub type Squares = &'static [(u32, u32, u32)];

pub fn picture(squares: Squares) -> Vec<u8> {
    let mut image = image::GrayImage::from_pixel(120, 90, image::Luma([10]));
    for (x, y, side) in squares {
        for v in *y..(y + side).min(90) {
            for u in *x..(x + side).min(120) {
                image.put_pixel(u, v, image::Luma([200]));
            }
        }
    }
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

/// A sample: what is seen, what is there, the label and the part.
pub struct Plate {
    pub seen: Squares,
    pub there: Squares,
    pub label: &'static str,
    pub part: &'static str,
}

pub fn schema() -> AnnotationSchema {
    let mut good = ClassDefinition::new("good", "Good", ClassRole::Label);
    good.acceptance = Acceptance::Accept;
    let mut bad = ClassDefinition::new("bad", "Bad", ClassRole::Label);
    bad.acceptance = Acceptance::Reject;
    AnnotationSchema {
        version: 1,
        classes: vec![
            good,
            bad,
            ClassDefinition::new("unsure", "Unsure", ClassRole::Label),
            ClassDefinition::new("scratch", "Scratch", ClassRole::Object),
            ClassDefinition::new("stain", "Stain", ClassRole::Region),
            ClassDefinition::new("edge", "Edge", ClassRole::Ignore),
            ClassDefinition::new("width", "Width", ClassRole::Object),
        ],
        single_label: true,
    }
}

pub fn square(x: u32, y: u32, side: u32) -> Geometry {
    let (x, y, side) = (f64::from(x), f64::from(y), f64::from(side));
    serde_json::from_value(json!({
        "type": "std.rectangle",
        "value": {"center": {"x": x + side / 2.0, "y": y + side / 2.0}, "width": side, "height": side},
    }))
    .unwrap()
}

pub fn annotation(class: &str, geometry: Geometry) -> NewAnnotation {
    NewAnnotation {
        class: class.into(),
        geometry: Some(geometry),
        ..NewAnnotation::default()
    }
}

/// A dataset in `root/plates` with these samples, frozen as `v0001`.
pub fn dataset(root: &Path, plates: &[Plate]) -> Dataset {
    let mut d = empty(root, plates.iter().map(|p| p.seen));
    let ids: Vec<SampleId> = unwatched(|w| d.draft().select(&Default::default(), w)).unwrap();
    let mut edits = Vec::new();
    for (id, plate) in ids.iter().zip(plates) {
        let samples = Selection::from(id);
        edits.push(DataEdit::Label {
            samples: samples.clone(),
            class: plate.label.into(),
            present: true,
        });
        if !plate.part.is_empty() {
            edits.push(DataEdit::SetGroup {
                samples,
                group: Some(plate.part.into()),
            });
        }
        if !plate.there.is_empty() {
            let there = plate.there.iter();
            edits.push(DataEdit::Annotate {
                sample: id.clone(),
                annotations: there
                    .map(|(x, y, side)| annotation("scratch", square(*x, *y, *side)))
                    .collect(),
            });
        }
    }
    let all = DataEdit::Batch {
        summary: "annotate".into(),
        edits,
    };
    d.apply(&all, &me(), None).unwrap();
    freeze(&mut d);
    d
}

/// The samples alone, in the draft.
pub fn empty(root: &Path, pictures: impl Iterator<Item = Squares>) -> Dataset {
    let images = root.join("pictures");
    std::fs::create_dir_all(&images).unwrap();
    for (i, squares) in pictures.enumerate() {
        std::fs::write(images.join(format!("plate{i:03}.png")), picture(squares)).unwrap();
    }
    let new = NewDataset {
        name: "Plates".into(),
        ..NewDataset::default()
    };
    let mut d = Dataset::create(&root.join("plates"), new, registry()).unwrap();
    let request = ImportRequest {
        source: images.to_string_lossy().into_owned(),
        duplicates: ov_data::Duplicates::Add,
        ..ImportRequest::default()
    };
    d.import_now(&request, &me()).unwrap();
    let fields = vec![
        MetadataField::new("operator", "Operator", FieldKind::Text),
        MetadataField::new("trial", "Trial", FieldKind::Integer),
        MetadataField::new("taken", "Taken", FieldKind::Timestamp),
        MetadataField::new("height", "Height", FieldKind::Number).in_unit("mm"),
    ];
    let setup = DataEdit::Batch {
        summary: "set up".into(),
        edits: vec![
            DataEdit::SetSchema {
                schema: schema(),
                migrate: Default::default(),
            },
            DataEdit::SetFields {
                fields,
                drop: Default::default(),
            },
        ],
    };
    d.apply(&setup, &me(), None).unwrap();
    d
}

pub fn freeze(d: &mut Dataset) -> String {
    let request = FreezeRequest {
        message: "test".into(),
        allow_errors: true,
        manage_images: false,
    };
    unwatched(|w| d.freeze(&request, &me(), w)).unwrap().id
}

/// Writes the workflow that finds bright things: their blobs, how many
/// there are, the picture as scores and the width of the first.
pub fn finder(root: &Path, level: i64) -> String {
    let text = serde_json::to_string_pretty(&json!({
        "format": "openvision.workflow", "format_version": 5, "name": "Finder",
        "inputs": {
            "image": {"type": "core.image"},
            "level": {"type": "core.int", "default": level},
        },
        "outputs": {
            "blobs": {"type": {"type": "core.list", "args": ["std.blob"]}, "source": {"node": "blobs", "port": "blobs"}},
            "count": {"type": "core.int", "source": {"node": "blobs", "port": "count"}},
            "pixels": {"type": "core.image", "source": {"node": "mask", "port": "image"}},
        },
        "nodes": {
            "mask": {"type": "std.image.threshold", "type_version": 1, "inputs": {"image": {"input": "image"}, "threshold": {"input": "level"}}},
            "label": {"type": "std.segment.label", "type_version": 1, "inputs": {"mask": {"connection": {"node": "mask", "port": "image"}}}},
            "blobs": {"type": "std.segment.blobs", "type_version": 1, "inputs": {"labels": {"connection": {"node": "label", "port": "labels"}}}},
        },
    }))
    .unwrap();
    let path = root.join("finder.ovwf.json");
    std::fs::write(&path, text).unwrap();
    path.to_string_lossy().into_owned()
}
