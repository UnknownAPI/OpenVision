//! Files as other programs write them, read and written again. Positions
//! that are expected come from each format's definition, not from what this
//! crate writes.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use ov_core::data::{
    Annotation, ClassRole, FieldValue, Geometry, ImageStorage, ReviewState, Sample, SampleId,
    Shapes, Source, TextContent,
};
use serde_json::json;

use super::raster::LabelImage;
use super::{landmarks, marks_of, polygon, rectangle, rotated};
use crate::testing::{Folder, create, folder, me, png, registry};
use crate::{
    AnnotationChange, Condition, DataEdit, Dataset, Duplicates, ExportRequest, FreezeRequest,
    GroupRule, ImportReport, ImportRequest, NewAnnotation, NewDataset, Purpose, Query, unwatched,
};

fn put(root: &Path, path: &str, bytes: impl AsRef<[u8]>) {
    let file = root.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, bytes).unwrap();
}

/// Images of 100 × 80 pixels, all different.
fn images(root: &Path, paths: &[&str]) {
    for (i, path) in paths.iter().enumerate() {
        put(root, path, png(100, 80, 10 + i as u8));
    }
}

fn empty(root: &Path) -> Dataset {
    let new = NewDataset {
        name: "T".into(),
        ..NewDataset::default()
    };
    Dataset::create(root, new, registry()).unwrap()
}

fn request(source: &Path, format: &str) -> ImportRequest {
    ImportRequest {
        source: source.to_string_lossy().into_owned(),
        format: (!format.is_empty()).then(|| format!("openvision.format.{format}")),
        ..ImportRequest::default()
    }
}

fn import(
    source: &Path,
    format: &str,
    parameters: &[(&str, &str)],
) -> (Folder, Dataset, ImportReport) {
    let root = folder("import");
    let mut d = empty(&root);
    let mut request = request(source, format);
    for (k, v) in parameters {
        request.parameters.insert((*k).into(), FieldValue::from(*v));
    }
    let report = d.import_now(&request, &me()).unwrap();
    (root, d, report)
}

fn samples(d: &Dataset) -> Vec<Sample> {
    let mut all = Vec::new();
    unwatched(|w| {
        d.draft().for_each(w, |s| {
            all.push((**s).clone());
            Ok(())
        })
    })
    .unwrap();
    all
}

fn named(d: &Dataset, name: &str) -> Sample {
    samples(d).into_iter().find(|s| s.name == name).unwrap()
}

fn bounds(d: &Dataset, a: &Annotation) -> [f64; 4] {
    Shapes::new(d.registry())
        .bounds(a.geometry.as_ref().unwrap())
        .unwrap()
}

fn area(d: &Dataset, a: &Annotation) -> u64 {
    Shapes::new(d.registry())
        .mask(a.geometry.as_ref().unwrap(), 100, 80)
        .unwrap()
        .area()
}

fn close(a: &[f64], b: &[f64]) {
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(b) {
        assert!((x - y).abs() < 1e-6, "{a:?} {b:?}");
    }
}

fn export(d: &Dataset, format: &str, parameters: &[(&str, &str)]) -> (Folder, crate::Exported) {
    let target = folder("export");
    let mut request = ExportRequest::new(&format!("openvision.format.{format}"), &target);
    for (k, v) in parameters {
        request.parameters.insert((*k).into(), FieldValue::from(*v));
    }
    let done = unwatched(|w| d.export(&request, w)).unwrap();
    (target, done)
}

fn losses(done: &crate::Exported) -> Vec<&str> {
    let mut all: Vec<&str> = done.report.losses.iter().map(|l| l.code.as_str()).collect();
    all.sort_unstable();
    all
}

fn codes(report: &ImportReport) -> Vec<&str> {
    let mut all: Vec<&str> = report.problems.iter().map(|p| p.code.as_str()).collect();
    all.sort_unstable();
    all
}

fn coco_file() -> serde_json::Value {
    json!({
        "info": {"description": "Plates"},
        "licenses": [{"id": 1, "name": "CC BY 4.0", "url": ""}],
        "images": [
            {"id": 7, "file_name": "a.png", "width": 100, "height": 80},
            {"id": 9, "file_name": "b.png", "width": 100, "height": 80},
            {"id": 11, "file_name": "gone.png", "width": 100, "height": 80}
        ],
        "categories": [
            {"id": 3, "name": "Scratch", "supercategory": "defect"},
            {"id": 18, "name": "clip", "keypoints": ["tip", "heel"], "skeleton": [[1, 2]]}
        ],
        "annotations": [
            {"id": 1, "image_id": 7, "category_id": 3, "bbox": [10, 20, 30, 5], "area": 150,
             "iscrowd": 0, "segmentation": [], "attributes": {"depth": 0.5}},
            {"id": 2, "image_id": 7, "category_id": 3, "bbox": [0, 0, 10, 10], "iscrowd": 0,
             "segmentation": [[0, 0, 10, 0, 10, 10, 0, 10]]},
            {"id": 3, "image_id": 9, "category_id": 3, "iscrowd": 1, "bbox": [0, 0, 2, 80],
             "segmentation": {"size": [80, 100], "counts": [0, 160, 7840]}},
            {"id": 4, "image_id": 9, "category_id": 3, "bbox": [0, 0, 30, 10], "iscrowd": 0,
             "segmentation": [[0, 0, 10, 0, 10, 10, 0, 10], [20, 0, 30, 0, 30, 10, 20, 10]]},
            {"id": 5, "image_id": 9, "category_id": 18, "bbox": [5, 6, 20, 30], "iscrowd": 0,
             "num_keypoints": 1, "keypoints": [12, 40, 2, 0, 0, 0]},
            {"id": 6, "image_id": 99, "category_id": 3, "bbox": [0, 0, 1, 1]},
            {"id": 8, "image_id": 7, "category_id": 5, "bbox": [0, 0, 1, 1]},
            {"id": 10, "image_id": 7, "category_id": 3, "bbox": [0, 0, -1, 1]}
        ]
    })
}

#[test]
fn coco_is_read_as_it_is_defined() {
    let source = folder("coco");
    images(&source, &["images/a.png", "images/b.png"]);
    put(
        &source,
        "annotations/instances_val2017.json",
        coco_file().to_string(),
    );
    let (_root, d, report) = import(&source, "", &[]);
    assert_eq!(report.format, "openvision.format.coco");
    assert_eq!((report.added, report.annotations), (2, 5));
    assert_eq!(
        codes(&report),
        [
            "invalid-annotation",
            "missing-image",
            "missing-image",
            "unknown-class"
        ]
    );
    let header = d.draft().header().clone();
    assert_eq!(header.license, "CC BY 4.0");
    assert_eq!(
        header.schema.class("scratch").unwrap().parent.as_deref(),
        Some("defect")
    );
    let (a, b) = (named(&d, "a"), named(&d, "b"));
    assert_eq!(a.partition.as_deref(), Some("validation"));
    close(&bounds(&d, &a.annotations[0]), &[10., 20., 40., 25.]);
    assert_eq!(a.annotations[0].attributes["depth"], 0.5.into());
    assert_eq!(area(&d, &a.annotations[1]), 100);
    assert_eq!(a.annotations[0].state, ReviewState::AwaitingReview);
    assert!(a.annotations[0].is_truth());
    // Column by column: the first 160 pixels are the first two columns.
    close(&bounds(&d, &b.annotations[0]), &[0., 0., 2., 80.]);
    assert_eq!(b.annotations[0].attributes["crowd"], true.into());
    assert_eq!(area(&d, &b.annotations[1]), 200);
    // Keypoint 12, 40 is the pixel whose centre is at 12.5, 40.5.
    let marks = marks_of(b.annotations[2].geometry.as_ref().unwrap());
    assert_eq!(marks[0], ("tip".into(), [12.5, 40.5], "visible"));
    assert_eq!(marks[1].2, "missing");
    assert_eq!(b.annotations[2].attributes["box_width"], 20.0.into());
}

/// Annotations without what a dataset adds to them.
fn essence(s: &Sample) -> Vec<(String, Option<Geometry>, String, bool)> {
    s.annotations
        .iter()
        .map(|a| {
            (
                a.class.clone(),
                a.geometry.clone(),
                format!("{:?} {:?}", a.attributes, a.text),
                a.difficult,
            )
        })
        .collect()
}

#[test]
fn coco_comes_back_as_it_went() {
    let source = folder("coco2");
    images(&source, &["images/a.png", "images/b.png"]);
    put(
        &source,
        "annotations/instances_val.json",
        coco_file().to_string(),
    );
    let (_root, d, _) = import(&source, "coco", &[]);
    let (target, done) = export(&d, "coco", &[]);
    assert_eq!(losses(&done), [""; 0]);
    let written: serde_json::Value = serde_json::from_slice(
        &std::fs::read(target.join("annotations/instances_validation.json")).unwrap(),
    )
    .unwrap();
    let first = &written["annotations"][0];
    assert_eq!(first["bbox"], json!([10.0, 20.0, 30.0, 5.0]));
    assert_eq!(written["annotations"][4]["keypoints"][0], json!(12.0));
    let (_root, again, report) = import(&target, "", &[]);
    assert_eq!(report.problem_count, 0, "{:?}", report.problems);
    for name in ["a", "b"] {
        assert_eq!(essence(&named(&again, name)), essence(&named(&d, name)));
    }
    let kinds = |d: &Dataset| d.draft().header().schema.clone().classes;
    assert_eq!(kinds(&again)[0].id, kinds(&d)[0].id);
    assert_eq!(
        again
            .draft()
            .header()
            .schema
            .class("clip")
            .unwrap()
            .skeleton,
        d.draft().header().schema.class("clip").unwrap().skeleton
    );
}

#[test]
fn yolo_lines_are_shares_of_the_image() {
    let source = folder("yolo");
    images(
        &source,
        &[
            "images/train/a.png",
            "images/train/b.png",
            "images/val/c.png",
        ],
    );
    put(
        &source,
        "data.yaml",
        "path: ../somewhere\ntrain: images/train\nval: images/val\nnames:\n  0: scratch\n  1: dent\n",
    );
    put(
        &source,
        "labels/train/a.txt",
        "1 0.5 0.5 0.2 0.25\n0 0.1 0.1 0.2 0.2\n",
    );
    put(&source, "labels/val/c.txt", "2 0.5 0.5 0.1 0.1\n0 x\n");
    put(&source, "labels/val/lost.txt", "0 0.5 0.5 0.1 0.1\n");
    let (_root, d, report) = import(&source, "", &[]);
    assert_eq!(report.format, "openvision.format.yolo");
    assert_eq!(
        codes(&report),
        [
            "invalid-annotation",
            "missing-annotation",
            "missing-image",
            "unknown-class"
        ]
    );
    let a = named(&d, "a");
    assert_eq!(a.annotations[0].class, "dent");
    close(&bounds(&d, &a.annotations[0]), &[40., 30., 60., 50.]);
    assert_eq!(a.partition.as_deref(), Some("train"));
    assert_eq!(named(&d, "c").partition.as_deref(), Some("validation"));
    let (target, _) = export(&d, "yolo", &[]);
    let lines = std::fs::read_to_string(target.join("labels/train/a.txt")).unwrap();
    assert_eq!(lines, "1 0.5 0.5 0.2 0.25\n0 0.1 0.1 0.2 0.2\n");
}

#[test]
fn yolo_kinds_that_look_alike_are_asked_for() {
    let source = folder("yolo2");
    images(&source, &["images/a.png"]);
    put(&source, "data.yaml", "names: [part]\n");
    put(
        &source,
        "labels/a.txt",
        "0 0.1 0.1 0.5 0.1 0.5 0.5 0.1 0.5\n",
    );
    let root = folder("ask");
    let mut d = empty(&root);
    let asked = d.import_now(&request(&source, "yolo"), &me());
    assert_eq!(asked.unwrap_err().code, "ambiguous-format");
    let (_r, boxes, _) = import(&source, "yolo", &[("task", "rotated")]);
    let a = named(&boxes, "a").annotations.remove(0);
    assert_eq!(
        a.geometry.as_ref().unwrap().ty.as_str(),
        "std.rotated_rectangle"
    );
    close(&bounds(&boxes, &a), &[10., 8., 50., 40.]);
    let (_r, outlines, _) = import(&source, "yolo", &[("task", "segmentation")]);
    let a = named(&outlines, "a").annotations.remove(0);
    assert_eq!(a.geometry.unwrap().ty.as_str(), "std.polygon");
}

fn draw(d: &mut Dataset, sample: &SampleId, class: &str, geometry: Geometry) {
    let edit = DataEdit::Annotate {
        sample: sample.clone(),
        annotations: vec![NewAnnotation {
            class: class.into(),
            geometry: Some(geometry),
            ..NewAnnotation::default()
        }],
    };
    d.apply(&edit, &me(), None).unwrap();
}

#[test]
fn a_rotated_box_keeps_its_angle() {
    // 20 × 10 about (50, 40), turned by 30° from x towards y.
    let (s, c) = 30f64.to_radians().sin_cos();
    let corner = |x: f64, y: f64| [50. + c * x - s * y, 40. + s * x + c * y];
    let corners = [
        corner(-10., -5.),
        corner(10., -5.),
        corner(10., 5.),
        corner(-10., 5.),
    ];
    let g = rotated(&corners).unwrap();
    let root = folder("turned");
    let mut d = create(&root);
    let id = crate::testing::add(&mut d, 1).remove(0);
    draw(&mut d, &id, "scratch", g);
    let outline = {
        let s = d.draft().get(&id).unwrap();
        let shapes = Shapes::new(d.registry());
        shapes
            .outlines(s.annotations[0].geometry.as_ref().unwrap())
            .unwrap()
            .remove(0)
    };
    for (a, b) in outline.iter().zip(corners) {
        close(a, &b);
    }
    let (target, done) = export(&d, "yolo", &[("task", "rotated")]);
    assert_eq!(losses(&done), ["partition-assumed"]);
    let (_r, again, _) = import(&target, "yolo", &[("task", "rotated")]);
    let a = samples(&again).remove(0).annotations.remove(0);
    let shapes = Shapes::new(again.registry());
    let outline = shapes
        .outlines(a.geometry.as_ref().unwrap())
        .unwrap()
        .remove(0);
    for (a, b) in outline.iter().zip(corners) {
        close(a, &b);
    }
    // A skewed quadrangle is no rotated box.
    assert!(rotated(&[[0., 0.], [10., 0.], [14., 5.], [4., 5.]]).is_none());
}

#[test]
fn voc_boxes_name_their_first_and_last_pixel() {
    let source = folder("voc");
    images(&source, &["JPEGImages/a.png", "JPEGImages/b.png"]);
    let xml = |file: &str, objects: &str| {
        format!(
            "<annotation><filename>{file}</filename><size><width>100</width><height>80</height>\
             <depth>3</depth></size>{objects}</annotation>"
        )
    };
    // The whole image: pixels 1 to 100 and 1 to 80.
    let whole = "<object><name>Scratch</name><pose>Left</pose><truncated>1</truncated>\
                 <difficult>1</difficult><bndbox><xmin>1</xmin><ymin>1</ymin><xmax>100</xmax>\
                 <ymax>80</ymax></bndbox></object>";
    put(&source, "Annotations/a.xml", xml("a.png", whole));
    put(
        &source,
        "Annotations/b.xml",
        xml("b.png", "<object><name>Dent</name></object>"),
    );
    put(&source, "ImageSets/Main/train.txt", "a\n");
    // Object 1 is a scratch (class value 2), the void around it 255.
    let mut classes = LabelImage::empty(100, 80);
    let mut objects = LabelImage::empty(100, 80);
    for x in 10..20 {
        classes.values[5 * 100 + x] = 2;
        objects.values[5 * 100 + x] = 1;
    }
    classes.values[5 * 100 + 20] = 255;
    put(
        &source,
        "SegmentationClass/a.png",
        classes.palette_png().unwrap(),
    );
    put(
        &source,
        "SegmentationObject/a.png",
        objects.palette_png().unwrap(),
    );
    let (_root, d, report) = import(&source, "", &[("segmentation_classes", "Dent,Scratch")]);
    assert_eq!(report.format, "openvision.format.voc");
    assert_eq!(codes(&report), ["missing-geometry"]);
    let a = named(&d, "a");
    close(&bounds(&d, &a.annotations[0]), &[0., 0., 100., 80.]);
    assert!(a.annotations[0].difficult);
    assert_eq!(a.annotations[0].attributes["pose"], "Left".into());
    assert_eq!(a.partition.as_deref(), Some("train"));
    assert_eq!(a.annotations[1].class, "scratch");
    assert_eq!(area(&d, &a.annotations[1]), 10);
    let void = &a.annotations[2];
    assert_eq!(
        d.draft().header().schema.class(&void.class).unwrap().role,
        ClassRole::Ignore
    );

    let (target, done) = export(&d, "voc", &[]);
    assert_eq!(
        losses(&done),
        ["geometry-converted", "ignored-areas-not-kept"]
    );
    let written = std::fs::read_to_string(target.join("Annotations/a.xml")).unwrap();
    assert!(written.contains("<xmin>1</xmin>") && written.contains("<xmax>100</xmax>"));
    let (_r, again, _) = import(&target, "voc", &[]);
    assert_eq!(essence(&named(&again, "a"))[0], essence(&a)[0]);
}

#[test]
fn masks_are_paired_with_their_images() {
    let source = folder("masks");
    images(
        &source,
        &["images/good/1.png", "images/bad/1.png", "images/bad/2.png"],
    );
    let mut map = LabelImage::empty(100, 80);
    map.values[..30].fill(1);
    map.values[200..250].fill(7);
    put(&source, "masks/bad/1.png", map.png().unwrap());
    put(&source, "masks/bad/3.png", map.png().unwrap());
    let (_r, d, report) = import(&source, "", &[("class", "crack")]);
    assert_eq!(report.format, "openvision.format.masks");
    assert_eq!(
        codes(&report),
        ["missing-annotation", "missing-annotation", "missing-image"]
    );
    let hit: Vec<Sample> = samples(&d)
        .into_iter()
        .filter(|s| !s.annotations.is_empty())
        .collect();
    assert_eq!(hit.len(), 1);
    assert_eq!(
        hit[0].images[0].original.as_deref(),
        Some("images/bad/1.png")
    );
    assert_eq!(hit[0].annotations[0].class, "crack");
    assert_eq!(area(&d, &hit[0].annotations[0]), 80);
    let (_r, d, _) = import(
        &source,
        "masks",
        &[("mode", "semantic"), ("values", "1=scratch")],
    );
    let areas: Vec<(String, u64)> = samples(&d)
        .iter()
        .flat_map(|s| &s.annotations)
        .map(|a| (a.class.clone(), area(&d, a)))
        .collect();
    assert_eq!(areas, [("scratch".into(), 30), ("value_7".into(), 50)]);
}

#[test]
fn overlapping_instances_survive_only_where_the_format_lets_them() {
    let root = folder("instances");
    let mut d = create(&root);
    let id = crate::testing::add(&mut d, 1).remove(0);
    for x in [20., 30.] {
        draw(&mut d, &id, "scratch", rectangle(x, 10., x + 20., 20.));
        let a = d
            .draft()
            .get(&id)
            .unwrap()
            .annotations
            .last()
            .unwrap()
            .id
            .clone();
        let to_mask = DataEdit::Change {
            sample: id.clone(),
            annotations: vec![a],
            change: AnnotationChange::ToMask,
        };
        d.apply(&to_mask, &me(), None).unwrap();
    }
    let before = d.draft().get(&id).unwrap();
    let (target, done) = export(&d, "masks", &[("mode", "objects")]);
    assert_eq!(losses(&done), [""; 0]);
    let (_r, again, _) = import(&target, "masks", &[("mode", "objects")]);
    let after = samples(&again).remove(0);
    assert_eq!(essence(&after), essence(&before));
    // COCO's run lengths keep both as well; one label image does not.
    let (target, _) = export(&d, "coco", &[]);
    let (_r, again, _) = import(&target, "coco", &[]);
    assert_eq!(essence(&samples(&again)[0]), essence(&before));
    let (_t, done) = export(&d, "masks", &[("mode", "instance")]);
    assert!(losses(&done).contains(&"overlap-not-kept"));
}

#[test]
fn a_table_says_labels_measurements_and_text() {
    let source = folder("table");
    images(&source, &["shots/a.png", "shots/b.png"]);
    put(
        &source,
        "labels.csv",
        "filename;label;split;exposure;serial;note\r\nshots/a.png;OK;test;2.5;007;\"a;b\"\r\n\
         b.png;NG;test;;12;\r\nc.png;OK;test;1;1;\r\nb.png;OK\r\n",
    );
    let (_r, d, report) = import(&source, "table", &[]);
    assert_eq!(codes(&report), ["invalid-record", "missing-image"]);
    let a = named(&d, "a");
    assert_eq!(a.metadata["exposure"], 2.5.into());
    // Leading zeros make a name, so the column is text.
    assert_eq!(a.metadata["serial"], "007".into());
    assert_eq!(a.metadata["note"], "a;b".into());
    assert!(!named(&d, "b").metadata.contains_key("exposure"));
    assert_eq!(a.annotations[0].class, "ok");
    use ov_core::data::Acceptance::{Accept, Reject};
    let header = d.draft().header().clone();
    let of = |c: &str| header.schema.class(c).unwrap().acceptance;
    assert_eq!((of("ok"), of("ng")), (Accept, Reject));

    put(
        &source,
        "parts.csv",
        "image,class,left,top,right,bottom,text,quantity,unit,value,uncertainty,instrument\n\
         a.png,serial,10,10,50,20,AB-12 é,,,,,\n\
         a.png,bore,10,30,20,40,,diameter,mm,9.98,0.004,micrometer\n\
         a.png,bore,10,30,,40,,,,,,\n",
    );
    let (_r, d, report) = import(&source, "table", &[("file", "parts.csv")]);
    assert_eq!(codes(&report), ["invalid-annotation"]);
    let a = named(&d, "a");
    assert_eq!(a.annotations[0].text.as_ref().unwrap().text, "AB-12 é");
    let m = a.annotations[1].measurement.as_ref().unwrap();
    assert_eq!((m.value, m.uncertainty), (Some(9.98), Some(0.004)));
    let (target, _) = export(&d, "table", &[("rows", "annotations")]);
    let (_r, again, _) = import(&target, "table", &[]);
    assert_eq!(essence(&named(&again, "a")), essence(&a));
    assert_eq!(
        named(&again, "a").annotations[1].measurement.as_ref(),
        Some(m)
    );
}

#[test]
fn a_package_keeps_everything_and_every_identity() {
    let root = folder("whole");
    let mut d = create(&root);
    let ids = crate::testing::add(&mut d, 3);
    draw(
        &mut d,
        &ids[2],
        "scratch",
        polygon(&[[1., 1.], [20., 1.], [9., 30.]]),
    );
    let marks = [("tip".to_owned(), [3., 4.], "occluded")];
    draw(&mut d, &ids[2], "defect", landmarks(&marks));
    let mut more = NewAnnotation {
        class: "good".into(),
        source: Some(Source::Model),
        score: Some(0.7),
        ..NewAnnotation::default()
    };
    more.text = Some(TextContent {
        text: "L7".into(),
        ..TextContent::default()
    });
    for edit in [
        DataEdit::Annotate {
            sample: ids[2].clone(),
            annotations: vec![more],
        },
        DataEdit::RemoveSamples {
            samples: (&ids[0]).into(),
        },
        DataEdit::SetGroup {
            samples: (&ids[1]).into(),
            group: Some("plate 7".into()),
        },
        DataEdit::SetField {
            samples: (&ids[1]).into(),
            field: "camera".into(),
            value: Some(FieldValue::Unknown {
                unknown: "no log".into(),
            }),
        },
    ] {
        d.apply(&edit, &me(), None).unwrap();
    }
    let target = folder("package");
    let mut request = ExportRequest::new("openvision.format.package", &target);
    request.unconfirmed = true;
    let done = unwatched(|w| d.export(&request, w)).unwrap();
    assert_eq!(losses(&done), [""; 0]);
    let (_r, again, report) = import(&target, "", &[]);
    assert_eq!(report.format, "openvision.format.package");
    assert_eq!(report.problem_count, 0, "{:?}", report.problems);
    let (before, after) = (samples(&d), samples(&again));
    let ids = |all: &[Sample]| -> Vec<(String, Vec<String>)> {
        all.iter()
            .map(|s| {
                let a = s.annotations.iter().map(|a| a.id.0.clone()).collect();
                (s.id.0.clone(), a)
            })
            .collect()
    };
    assert_eq!(ids(&before), ids(&after));
    for (b, a) in before.iter().zip(&after) {
        assert_eq!(essence(b), essence(a));
        assert_eq!((&b.metadata, &b.group), (&a.metadata, &a.group));
        for (x, y) in b.annotations.iter().zip(&a.annotations) {
            assert_eq!((x.source, x.state, x.score), (y.source, y.state, y.score));
        }
    }
    assert_eq!(
        again.draft().header().schema.classes,
        d.draft().header().schema.classes
    );
    // Not into a dataset that has samples: those numbers are taken.
    let other = folder("other");
    let mut o = create(&other);
    crate::testing::add(&mut o, 1);
    let mut r = self::request(&target, "package");
    r.duplicates = Duplicates::Add;
    o.import_now(&r, &me()).unwrap();
    assert_eq!(samples(&o).len(), 3);
}

#[test]
fn a_batch_manifest_brings_outcomes_and_masks() {
    let source = folder("manifest");
    images(&source, &["a.png", "b.png"]);
    let mut map = LabelImage::empty(100, 80);
    map.values[..30].fill(1);
    put(&source, "m/b.png", map.png().unwrap());
    let file = json!({
        "format": "openvision.dataset", "format_version": 2, "name": "x", "next_id": 3,
        "outcomes": [{"id": "to_clean", "name": "To clean", "acceptance": "rework"}],
        "samples": [
            {"id": "s000001", "path": "a.png", "name": "A", "expected": "good",
             "tags": ["test"], "metadata": {"lot": "12"}, "checksum": "fnv1a64:0000000000000000"},
            {"id": "s000002", "path": "b.png", "name": "B", "expected": "defective",
             "expected_outcome": "to_clean", "metadata": {"ground_truth_mask": "m/b.png"}}
        ]
    });
    put(&source, "x.ovdata.json", file.to_string());
    let (_r, d, report) = import(&source.join("x.ovdata.json"), "", &[]);
    assert_eq!(report.format, "openvision.format.ovdata");
    assert_eq!(codes(&report), ["resource-changed"]);
    let (a, b) = (named(&d, "A"), named(&d, "B"));
    assert_eq!(a.id.as_str(), "s000001");
    assert_eq!(a.annotations[0].class, "good");
    assert_eq!(a.metadata["lot"], 12i64.into());
    let classes: Vec<&str> = b.annotations.iter().map(|a| a.class.as_str()).collect();
    assert_eq!(classes, ["to_clean", "defect"]);
    assert_eq!(area(&d, &b.annotations[1]), 30);
    let (target, _) = export(&d, "ovdata", &[]);
    let text = std::fs::read_to_string(target.join("dataset.ovdata.json")).unwrap();
    let read = ov_session::Dataset::from_json(&text).unwrap();
    assert_eq!(
        read.samples[1].expected_outcome.as_deref(),
        Some("to_clean")
    );
    assert_eq!(read.samples[0].expected, ov_session::Expected::Good);
}

#[test]
fn images_there_already_are_recognised() {
    let source = folder("again");
    images(
        &source,
        &["p-1-left.png", "p-1-right.png", "x/p-2-left.png"],
    );
    put(&source, "broken.png", b"no image");
    put(&source, "scan.tif", b"II");
    let root = folder("twice");
    let mut d = empty(&root);
    let mut r = request(&source, "images");
    r.group = Some(GroupRule::Name {
        separator: "-".into(),
        parts: 2,
    });
    r.tags = vec!["first".into()];
    let tried = unwatched(|w| d.preview_import(&r, &me(), w)).unwrap();
    assert!(!tried.done && d.draft().is_empty());
    assert_eq!((tried.added, tried.failed, tried.examples.len()), (3, 1, 3));
    // The preview stored nothing.
    let stored = std::fs::read_dir(root.join("objects")).unwrap();
    let pictures = stored
        .flat_map(|d| std::fs::read_dir(d.unwrap().path()).unwrap())
        .filter(|f| f.as_ref().unwrap().path().extension().unwrap() == "png");
    assert_eq!(pictures.count(), 0);
    let done = d.import_now(&r, &me()).unwrap();
    assert_eq!(codes(&done), ["unsupported-image", "unsupported-image"]);
    let group = Condition::Group {
        group: Some("p-1".into()),
    };
    let pair = unwatched(|w| d.draft().select(&group.into(), w)).unwrap();
    assert_eq!(pair.len(), 2);
    let again = d.import_now(&r, &me()).unwrap();
    assert_eq!(
        (again.added, again.skipped, again.duplicate_count),
        (0, 3, 3)
    );
    r.duplicates = Duplicates::Merge;
    r.tags = vec!["second".into()];
    let merged = d.import_now(&r, &me()).unwrap();
    assert_eq!((merged.added, merged.merged), (0, 3));
    assert_eq!(samples(&d)[0].tags.len(), 2);
    d.undo(&me()).unwrap();
    assert_eq!(samples(&d)[0].tags.len(), 1);
    r.include = vec!["*left.png".into()];
    r.duplicates = Duplicates::Add;
    assert_eq!(d.import_now(&r, &me()).unwrap().added, 1);
}

#[test]
fn a_linked_image_that_changes_is_not_the_version_any_more() {
    let source = folder("linked");
    images(&source, &["a.png", "b.png"]);
    let root = folder("links");
    let mut d = empty(&root);
    let mut r = request(&source, "images");
    r.link = true;
    d.import_now(&r, &me()).unwrap();
    let first = samples(&d).remove(0);
    assert!(matches!(
        first.images[0].storage,
        ImageStorage::Linked { .. }
    ));
    let freeze = |manage| FreezeRequest {
        message: "v".into(),
        manage_images: manage,
        ..FreezeRequest::default()
    };
    let v1 = unwatched(|w| d.freeze(&freeze(false), &me(), w)).unwrap();
    assert_eq!(v1.linked, 2);
    let good = unwatched(|w| d.version("v0001").unwrap().verify(w)).unwrap();
    assert_eq!((good.images, good.linked, good.problem_count), (2, 2, 0));
    // Same size, another picture.
    let old = std::fs::read(source.join("a.png")).unwrap();
    let mut bytes = old.clone();
    let last = bytes.len() - 20;
    bytes[last] ^= 1;
    put(&source, "a.png", &bytes);
    std::fs::remove_file(source.join("b.png")).unwrap();
    let bad = unwatched(|w| d.version("v0001").unwrap().verify(w)).unwrap();
    let kinds: Vec<&str> = bad.problems.iter().map(|p| p.code.as_str()).collect();
    assert_eq!(kinds, ["resource-changed", "resource-missing"]);
    let rename = DataEdit::Rename {
        sample: first.id.clone(),
        name: "new".into(),
    };
    d.apply(&rename, &me(), None).unwrap();
    let refused = unwatched(|w| d.freeze(&freeze(false), &me(), w));
    assert_eq!(refused.unwrap_err().code, "resource-changed");
    put(&source, "a.png", &old);
    images(&source, &["c.png", "b.png"]);
    unwatched(|w| d.freeze(&freeze(true), &me(), w)).unwrap();
    std::fs::remove_dir_all(&*source).unwrap();
    let v2 = unwatched(|w| d.version("v0002").unwrap().verify(w)).unwrap();
    assert_eq!((v2.linked, v2.problem_count), (0, 0));
}

#[test]
fn images_linked_beside_the_dataset_follow_the_project_when_it_is_copied() {
    let project = folder("linked-project");
    images(&project.join("images"), &["a.png", "b.png"]);
    let mut d = empty(&project.join("set"));
    let mut r = request(&project.join("images"), "images");
    r.link = true;
    d.import_now(&r, &me()).unwrap();
    let first = samples(&d).remove(0);
    let ImageStorage::Linked { path } = &first.images[0].storage else {
        panic!("not linked")
    };
    assert!(path.starts_with("../images/"), "{path}");
    // The project copied elsewhere, and the original gone: the copy reads its own images.
    let copy = folder("linked-project-copy");
    for sub in ["images", "set"] {
        let mut pending = vec![project.join(sub)];
        while let Some(dir) = pending.pop() {
            for e in std::fs::read_dir(&dir).unwrap() {
                let p = e.unwrap().path();
                let to = copy.join(p.strip_prefix(&*project).unwrap());
                if p.is_dir() {
                    std::fs::create_dir_all(&to).unwrap();
                    pending.push(p);
                } else {
                    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
                    std::fs::copy(&p, &to).unwrap();
                }
            }
        }
    }
    drop(d);
    std::fs::remove_dir_all(project.join("images")).unwrap();
    let moved = Dataset::open(&copy.join("set"), registry()).unwrap();
    let file = moved.draft().reader().image_file(&first.images[0]).unwrap();
    assert!(
        file.starts_with(&*copy)
            || file
                .canonicalize()
                .unwrap()
                .starts_with(copy.canonicalize().unwrap()),
        "{}",
        file.display()
    );
}

#[test]
fn files_outside_the_source_need_permission() {
    let outer = folder("outer");
    images(&outer, &["secret.png", "in/a.png"]);
    let list = json!([{"image": "a.png"}]);
    put(&outer, "in/list.json", list.to_string());
    let file = json!({
        "format": "openvision.dataset", "format_version": 1, "name": "x", "next_id": 2,
        "samples": [{"id": "s000001", "path": "../secret.png", "name": "A"}]
    });
    put(&outer, "in/x.ovdata.json", file.to_string());
    let root = folder("inner");
    let mut d = empty(&root);
    let mut r = request(&outer.join("in").join("x.ovdata.json"), "");
    let report = d.import_now(&r, &me()).unwrap();
    assert_eq!((report.added, codes(&report)), (0, vec!["outside-source"]));
    r.outside = true;
    assert_eq!(d.import_now(&r, &me()).unwrap().added, 1);
}

#[test]
fn an_export_is_repeatable_and_respects_locks() {
    let root = folder("repeat");
    let mut d = create(&root);
    let ids = crate::testing::add(&mut d, 3);
    draw(&mut d, &ids[0], "scratch", rectangle(10., 10., 20., 20.));
    let mut proposal = crate::testing::scratch(rectangle(1., 1., 5., 5.));
    proposal.source = Some(Source::Model);
    for edit in [
        DataEdit::Annotate {
            sample: ids[0].clone(),
            annotations: vec![proposal],
        },
        DataEdit::SetPartition {
            samples: (&ids[2]).into(),
            partition: Some("test".into()),
        },
        DataEdit::LockPartition {
            partition: "test".into(),
            locked: true,
            reason: "final".into(),
        },
    ] {
        d.apply(&edit, &me(), None).unwrap();
    }
    let allow = FreezeRequest {
        message: "v".into(),
        ..FreezeRequest::default()
    };
    unwatched(|w| d.freeze(&allow, &me(), w)).unwrap();
    let (one, two) = (folder("one"), folder("two"));
    let run = |target: &Path, purpose, query: Query| {
        let mut r = ExportRequest::new("openvision.format.coco", target);
        r.version = Some("v0001".into());
        (r.purpose, r.query) = (purpose, query);
        unwatched(|w| d.export(&r, w))
    };
    let training = run(&one, Some(Purpose::Training), Query::default());
    assert_eq!(training.unwrap_err().code, "partition-locked");
    let open = Condition::Not {
        of: Box::new(Condition::partition("test")),
    };
    let a = run(&one, Some(Purpose::Training), open.clone().into()).unwrap();
    let b = run(&two, Some(Purpose::Training), open.into()).unwrap();
    assert_eq!((a.report.samples, &a.checksum), (2, &b.checksum));
    assert_eq!(losses(&a), ["unconfirmed-left-out"]);
    assert_eq!(
        std::fs::read(one.join(crate::EXPORT_FILE)).unwrap(),
        std::fs::read(two.join(crate::EXPORT_FILE)).unwrap()
    );
    // Nothing is overwritten.
    let again = run(&one, None, Query::default());
    assert_eq!(again.unwrap_err().code, "target-not-empty");
}

#[test]
fn versions_are_compared_by_what_changed() {
    let root = folder("compare");
    let mut d = create(&root);
    let ids = crate::testing::add(&mut d, 600);
    let freeze = FreezeRequest {
        message: "v".into(),
        ..FreezeRequest::default()
    };
    unwatched(|w| d.freeze(&freeze, &me(), w)).unwrap();
    draw(&mut d, &ids[4], "scratch", rectangle(1., 1., 5., 5.));
    for edit in [
        DataEdit::RemoveSamples {
            samples: (&ids[1]).into(),
        },
        DataEdit::SetPartition {
            samples: (&ids[2]).into(),
            partition: Some("train".into()),
        },
    ] {
        d.apply(&edit, &me(), None).unwrap();
    }
    let (from, to) = (d.version("v0001").unwrap(), d.draft());
    let c = unwatched(|w| from.compare(&to, w)).unwrap();
    assert_eq!((c.unchanged, c.changed_count), (597, 2));
    assert_eq!(c.removed, [ids[1].clone()]);
    assert_eq!(c.changed[0].changed, ["partition"]);
    assert_eq!(c.changed[1].annotations_added.len(), 1);
    assert_eq!(c.partitions["train"], (0, 1));
    assert_eq!(c.partitions[""], (600, 598));
    assert_eq!(c.classes["scratch"], (0, 1));
    // The checks keep errors out of a version unless somebody insists.
    draw(&mut d, &ids[5], "scratch", rectangle(200., 1., 205., 5.));
    let refused = unwatched(|w| d.freeze(&freeze, &me(), w)).unwrap_err();
    assert_eq!(refused.code, "invalid-annotations");
}
