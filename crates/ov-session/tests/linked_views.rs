//! Spatial relations of images (linked views), calibration queries and
//! measurements, through the public session API (ADR 0032).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use ov_core::{Affine2, Image, ImageCalibration, ImageSpatial, PixelFormat, Registry};
use ov_session::{
    CalibrationStatus, ImageInfo, ImageStore, MappingKind, MeasureShape, RelationKind,
    calibration_of, measure, relate,
};

fn registry() -> Registry {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry
}

/// An acquisition: a w × h gray image whose pixels depend on `seed` (so
/// different seeds are different sources).
fn acquisition(w: u32, h: u32, seed: u8) -> Image {
    let data = (0..w * h)
        .map(|i| (i as u8).wrapping_mul(7).wrapping_add(seed))
        .collect();
    Image::from_vec(w, h, PixelFormat::Gray8, data).unwrap()
}

/// `image` after a pixel operation mapping new pixels to old by `map`,
/// recorded as the std nodes record it.
fn derived(image: &Image, w: u32, h: u32, map: Affine2) -> Image {
    Image::from_vec(w, h, PixelFormat::Gray8, vec![0; (w * h) as usize])
        .unwrap()
        .derived_from(image)
        .with_spatial(image.spatial().resampled(&map))
}

fn info(store: &mut ImageStore, image: Image) -> ImageInfo {
    store.insert(image)
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} != {b}");
}

fn maps(relation: &ov_session::ImageRelation, from: (f64, f64), to: (f64, f64)) {
    let m = relation.a_to_b.unwrap();
    let (x, y) = m.apply(from.0, from.1);
    close(x, to.0);
    close(y, to.1);
}

#[test]
fn views_link_through_the_acquisition_for_crops_resizes_and_rotations() {
    let mut store = ImageStore::default();
    let original = acquisition(200, 100, 1);
    let a = info(&mut store, original.clone());

    // Identical geometry: identity, exact, same zoom.
    let same = info(&mut store, original.clone());
    let r = relate(&a, &same);
    assert_eq!(r.kind, RelationKind::SameAcquisition);
    maps(&r, (10.0, 20.0), (10.0, 20.0));
    let view = r.view.unwrap();
    assert!(view.exact);
    close(view.scale, 1.0);

    // A crop starting at (50, 30): a translation.
    let crop = info(
        &mut store,
        derived(&original, 60, 40, Affine2::translation(50.0, 30.0)),
    );
    let r = relate(&a, &crop);
    maps(&r, (60.0, 35.0), (10.0, 5.0));
    assert!(r.view.as_ref().unwrap().exact);

    // Resized to half: the follower zooms twice as far into its pixels.
    let half = info(
        &mut store,
        derived(&original, 100, 50, Affine2::scaling(2.0, 2.0)),
    );
    let r = relate(&a, &half);
    maps(&r, (100.0, 50.0), (50.0, 25.0));
    let view = r.view.unwrap();
    assert!(view.exact);
    close(view.scale, 0.5);

    // Resized differently along x and y: centre and mean scale follow.
    let squashed = info(
        &mut store,
        derived(&original, 100, 100, Affine2::scaling(2.0, 1.0)),
    );
    let view = relate(&a, &squashed).view.unwrap();
    assert!(!view.exact);
    assert!(
        view.approximation
            .unwrap()
            .contains("differently along x and y")
    );

    // Rotated by 90° (std.image.rotate): points map exactly, the view
    // follows centre and scale and reports the turn.
    let (w, h, map) = ov_std::resample::rotation(200, 100, std::f64::consts::FRAC_PI_2);
    assert_eq!((w, h), (100, 200));
    let turned = info(&mut store, derived(&original, w, h, map));
    let r = relate(&a, &turned);
    assert_eq!(r.kind, RelationKind::SameAcquisition);
    // The centre stays the centre.
    maps(&r, (100.0, 50.0), (50.0, 100.0));
    let view = r.view.unwrap();
    assert!(!view.exact);
    close(view.rotation_degrees.abs(), 90.0);
    close(view.scale, 1.0);

    // Relations compose both ways.
    let back = relate(&turned, &a);
    maps(&back, (50.0, 100.0), (100.0, 50.0));
}

#[test]
fn different_acquisitions_link_only_through_a_shared_named_frame() {
    let mut store = ImageStore::default();
    let first = acquisition(100, 100, 1);
    let second = acquisition(100, 100, 2);
    let a = info(&mut store, first.clone());
    let b = info(&mut store, second.clone());

    // Same size, both in the default pixel frame: not registered.
    let r = relate(&a, &b);
    assert_eq!(r.kind, RelationKind::Unrelated);
    assert!(r.a_to_b.is_none());
    assert_eq!(r.problem.unwrap().code, "images-not-registered");

    // Each placed in the part's frame by its own pose (as
    // std.image.map_frame does with a fixture's inverse pose): one part
    // lies at (10, 20), the other at (30, 20) turned by 90°.
    let place = |image: &Image, map: Affine2| {
        image.with_spatial(ImageSpatial {
            frame: "part".into(),
            to_frame: image.spatial().to_frame.then(&map),
            ..image.spatial().clone()
        })
    };
    let pa = info(
        &mut store,
        place(&first, Affine2::translation(-10.0, -20.0)),
    );
    let pb = info(
        &mut store,
        place(
            &second,
            Affine2::translation(-30.0, -20.0).then(&Affine2::similarity(
                1.0,
                -std::f64::consts::FRAC_PI_2,
                0.0,
                0.0,
            )),
        ),
    );
    let r = relate(&pa, &pb);
    assert_eq!(r.kind, RelationKind::SharedFrame);
    // The part's origin: pixel (10, 20) of the first, (30, 20) of the second.
    maps(&r, (10.0, 20.0), (30.0, 20.0));
    // One unit along the part's x: (11, 20) in the first; in the second the
    // part's x axis points along the pixel −y.
    maps(&r, (11.0, 20.0), (30.0, 21.0));

    // Different frames, different acquisitions: no known relation.
    let other = info(&mut store, second.with_frame("fixture"));
    assert_eq!(
        relate(&pa, &other).problem.unwrap().code,
        "no-frame-relationship"
    );

    // A collapsed mapping is rejected, not used.
    let broken = info(
        &mut store,
        first.with_spatial(ImageSpatial {
            to_frame: Affine2::scaling(0.0, 1.0),
            ..first.spatial().clone()
        }),
    );
    let r = relate(&a, &broken);
    assert_eq!(r.problem.unwrap().code, "invalid-pixel-mapping");
}

fn calibrated(image: &Image, metres_per_unit: f64, unit: &str) -> Image {
    image.with_spatial(ImageSpatial {
        calibration: Some(Arc::new(ImageCalibration {
            id: "station-1".into(),
            version: 3,
            metres_per_unit,
            unit: unit.into(),
        })),
        ..image.spatial().clone()
    })
}

fn value(m: &ov_session::Measurement, name: &str) -> (f64, Option<f64>) {
    let v = m.values.iter().find(|v| v.name == name).unwrap();
    (v.pixels, v.physical)
}

#[test]
fn measurements_are_physical_only_where_calibration_and_mapping_allow() {
    let registry = registry();
    let mut store = ImageStore::default();
    let plain = acquisition(100, 100, 1);
    let seg = MeasureShape::Segment {
        from: [0.0, 0.0],
        to: [30.0, 40.0],
    };

    // Uncalibrated: pixels, no physical value, the limitation said.
    let a = info(&mut store, plain.clone());
    let q = calibration_of(&a, &registry);
    assert_eq!(q.status, CalibrationStatus::Uncalibrated);
    assert_eq!(q.problem.as_ref().unwrap().code, "uncalibrated");
    let m = measure(&a, &registry, &seg, None).unwrap();
    assert_eq!(value(&m, "length"), (50.0, None));
    assert!(m.limitation.unwrap().contains("pixels"));
    assert!(m.calibration.is_none());

    // 0.1 mm per pixel.
    let c = info(&mut store, calibrated(&plain, 1e-4, "mm"));
    let q = calibration_of(&c, &registry);
    assert_eq!(q.status, CalibrationStatus::Calibrated);
    assert_eq!(q.mapping, MappingKind::Translation);
    assert!(q.physical.circle && q.physical.area);
    assert!(q.units.iter().any(|u| u.id == "um"));
    let m = measure(&c, &registry, &seg, None).unwrap();
    close(value(&m, "length").1.unwrap(), 5.0);
    assert_eq!(m.calibration.as_deref(), Some("station-1@3"));
    // Unit conversion.
    let m = measure(&c, &registry, &seg, Some("um")).unwrap();
    close(value(&m, "length").1.unwrap(), 5000.0);
    assert!(measure(&c, &registry, &seg, Some("kg")).is_err());

    let circle = MeasureShape::Circle {
        center: [50.0, 50.0],
        radius: 10.0,
    };
    let m = measure(&c, &registry, &circle, None).unwrap();
    close(value(&m, "radius").1.unwrap(), 1.0);
    close(value(&m, "diameter").1.unwrap(), 2.0);
    close(value(&m, "circumference").1.unwrap(), std::f64::consts::TAU);
    close(value(&m, "area").1.unwrap(), std::f64::consts::PI);

    let rect = MeasureShape::Rectangle {
        x: 0.0,
        y: 0.0,
        width: 20.0,
        height: 10.0,
    };
    let m = measure(&c, &registry, &rect, None).unwrap();
    close(value(&m, "width").1.unwrap(), 2.0);
    close(value(&m, "height").1.unwrap(), 1.0);
    close(value(&m, "area").1.unwrap(), 2.0);
    assert_eq!(
        m.values
            .iter()
            .find(|v| v.name == "area")
            .unwrap()
            .unit
            .as_deref(),
        Some("mm²")
    );

    let poly = MeasureShape::Polygon {
        points: vec![[0.0, 0.0], [30.0, 0.0], [30.0, 40.0]],
    };
    let m = measure(&c, &registry, &poly, None).unwrap();
    assert_eq!(value(&m, "area").0, 600.0);
    close(value(&m, "area").1.unwrap(), 6.0);
    close(value(&m, "perimeter").1.unwrap(), 12.0);

    // Resized to half: a pixel is 0.2 mm, measurements stay physical.
    let half = info(
        &mut store,
        derived(
            &calibrated(&plain, 1e-4, "mm"),
            50,
            50,
            Affine2::scaling(2.0, 2.0),
        ),
    );
    let half = ImageInfo {
        calibration: c.calibration.clone(),
        ..half
    };
    let m = measure(
        &half,
        &registry,
        &MeasureShape::Segment {
            from: [0.0, 0.0],
            to: [15.0, 20.0],
        },
        None,
    )
    .unwrap();
    close(value(&m, "length").1.unwrap(), 5.0);

    // Squashed (different x and y scales): distances and areas are exact,
    // circles are not converted, and the reason is given.
    let squashed = ImageInfo {
        to_frame: Affine2::scaling(2.0, 1.0),
        ..c.clone()
    };
    let q = calibration_of(&squashed, &registry);
    assert_eq!(q.mapping, MappingKind::Orthogonal);
    assert!(!q.physical.circle && q.physical.rectangle);
    let m = measure(&squashed, &registry, &circle, None).unwrap();
    assert_eq!(value(&m, "radius").1, None);
    assert!(m.limitation.as_ref().unwrap().contains("ellipse"));
    // Area of the ellipse is still exact: π·r²·|det|.
    close(value(&m, "area").1.unwrap(), 2.0 * std::f64::consts::PI);
    let m = measure(&squashed, &registry, &rect, None).unwrap();
    close(value(&m, "width").1.unwrap(), 4.0);

    // Sheared: rectangles are not converted.
    let sheared = ImageInfo {
        to_frame: Affine2 {
            b: 0.5,
            ..Affine2::IDENTITY
        },
        ..c.clone()
    };
    assert_eq!(
        calibration_of(&sheared, &registry).mapping,
        MappingKind::Affine
    );
    let m = measure(&sheared, &registry, &rect, None).unwrap();
    assert_eq!(value(&m, "width").1, None);
    close(value(&m, "area").1.unwrap(), 2.0);

    // An invalid calibration is reported and never used.
    let invalid = info(&mut store, calibrated(&plain, -1.0, "mm"));
    let q = calibration_of(&invalid, &registry);
    assert_eq!(q.status, CalibrationStatus::Invalid);
    assert_eq!(q.problem.unwrap().code, "invalid-calibration");
    assert_eq!(
        value(&measure(&invalid, &registry, &seg, None).unwrap(), "length").1,
        None
    );

    // Malformed shapes are errors with codes.
    let bad = MeasureShape::Circle {
        center: [f64::NAN, 0.0],
        radius: 1.0,
    };
    assert_eq!(
        measure(&c, &registry, &bad, None).unwrap_err().code(),
        "measure-invalid-shape"
    );
    let two = MeasureShape::Polygon {
        points: vec![[0.0, 0.0], [1.0, 1.0]],
    };
    assert_eq!(
        measure(&c, &registry, &two, None).unwrap_err().code(),
        "measure-too-few-points"
    );
}

/// A plane seen at an angle: 100 px per unit at the origin, and a
/// perspective term along x. The unit is a millimetre.
fn tilted(domain: Option<[f64; 4]>) -> ov_core::mapping::MappingValue {
    use ov_core::mapping::{MappingClass, MappingInfo, MappingValue, MatrixMapping};
    let mut info = MappingInfo::new("image", "plane", MappingClass::Projective);
    info.metres_per_unit = Some(1e-3);
    info.unit = "mm".into();
    info.image_size = Some([400, 400]);
    info.domain = domain.map(|[x0, y0, x1, y1]| [[x0, y0], [x1, y0], [x1, y1], [x0, y1]].into());
    // (x, y) px → (0.01 x, 0.01 y) / (1 + 0.001 x) mm.
    let h = [0.01, 0.0, 0.0, 0.0, 0.01, 0.0, 0.001, 0.0, 1.0];
    MappingValue::new(MatrixMapping::new(info, h).unwrap())
}

#[test]
fn shapes_are_measured_through_a_perspective_mapping() {
    use ov_session::{mapping_use, measure_through};
    let registry = registry();
    let image = Image::from_vec(400, 400, PixelFormat::Gray8, vec![0; 160_000]).unwrap();
    let info = ImageStore::default().insert(image);
    let m = tilted(None);
    let get = |shape: &MeasureShape, unit| {
        let r = measure_through(&info, &registry, shape, unit, &m).unwrap();
        move |name: &str| r.values.iter().find(|v| v.name == name).unwrap().clone()
    };
    // By hand: (0, 0) → (0, 0) and (250, 0) → (2.5 / 1.25, 0) = (2, 0).
    let segment = MeasureShape::Segment {
        from: [0.0, 0.0],
        to: [250.0, 0.0],
    };
    let v = get(&segment, None)("length");
    assert_eq!(v.pixels, 250.0);
    assert!((v.physical.unwrap() - 2.0).abs() < 1e-12);
    assert_eq!(v.unit.as_deref(), Some("mm"));
    let v = get(&segment, Some("um"))("length");
    assert!((v.physical.unwrap() - 2000.0).abs() < 1e-9);
    // There and back again along the same points: twice the length.
    let path = MeasureShape::Polyline {
        points: vec![[0.0, 0.0], [250.0, 0.0], [0.0, 0.0]],
    };
    assert!((get(&path, None)("length").physical.unwrap() - 4.0).abs() < 1e-12);
    // (0, 0), (2, 0), (2, 2), (0, 2.5): the area of a trapezoid, 4.5 mm².
    let quad = MeasureShape::Rectangle {
        x: 0.0,
        y: 0.0,
        width: 250.0,
        height: 250.0,
    };
    let r = measure_through(&info, &registry, &quad, None, &m).unwrap();
    let area = r.values.iter().find(|v| v.name == "area").unwrap();
    assert!((area.physical.unwrap() - 4.5).abs() < 1e-12);
    assert_eq!(area.unit.as_deref(), Some("mm²"));
    let width = r.values.iter().find(|v| v.name == "width").unwrap();
    assert_eq!((width.pixels, width.physical), (250.0, None));
    assert!(
        r.limitation
            .unwrap()
            .contains("not one on the calibrated plane")
    );
    // The corner at (0, 250) between the top edge and the x = 0 edge:
    // directions (2, −0.5) and (0, −2.5).
    let corner = MeasureShape::Angle {
        vertex: [0.0, 250.0],
        from: [250.0, 250.0],
        to: [0.0, 0.0],
    };
    let v = get(&corner, None)("angle");
    assert!((v.pixels - 90.0).abs() < 1e-12);
    let wanted = (2.5f64).atan2(0.0).to_degrees() - (0.5f64).atan2(2.0).to_degrees();
    assert!((v.physical.unwrap() - wanted).abs() < 1e-9);
    // A small circle stays one, a large one does not.
    let circle = |radius| MeasureShape::Circle {
        center: [0.0, 100.0],
        radius,
    };
    assert!(get(&circle(100.0), None)("diameter").physical.is_none());
    assert!(get(&circle(100.0), None)("area").physical.is_some());

    // Outside the region nothing physical is said.
    let m = tilted(Some([0.0, 0.0, 200.0, 200.0]));
    let r = measure_through(&info, &registry, &segment, None, &m).unwrap();
    assert_eq!(r.values[0].physical, None);
    assert!(r.limitation.unwrap().contains("outside-calibration"));

    // Another image size, or another frame.
    let port = ov_core::PortId::new("mapping").unwrap();
    assert!(
        mapping_use(&info, "load", &port, &m)
            .unwrap()
            .problem
            .is_none()
    );
    let small = Image::from_vec(200, 200, PixelFormat::Gray8, vec![0; 40_000]).unwrap();
    let mut small = ImageStore::default().insert(small);
    let p = mapping_use(&small, "load", &port, &m).unwrap().problem;
    assert_eq!(p.unwrap().code, "incompatible-calibration");
    small.frame = "elsewhere".into();
    assert!(mapping_use(&small, "load", &port, &m).is_none());
}
