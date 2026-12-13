//! Tests of `grow.rs`. Expected values are counted by hand or published.

use ov_core::{FieldId, Image, ImageSpatial, NodeError, PixelFormat, PortId, Value};

use super::*;
use crate::geometry::{P, point};
use crate::test_support::run_node;

fn gray(w: u32, h: u32, data: &[u8]) -> Image {
    Image::from_vec(w, h, PixelFormat::Gray8, data.to_vec()).unwrap()
}

fn floats(w: u32, h: u32, values: &[f32]) -> Image {
    let data = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    Image::from_vec(w, h, PixelFormat::Gray32F, data).unwrap()
}

fn how(criterion: Criterion, tolerance: f64) -> Growth {
    Growth {
        criterion,
        connectivity: Connectivity::Four,
        tolerance,
        at_most: 0,
    }
}

fn grown(image: &Image, seeds: &[(i64, i64)], how: Growth) -> (Vec<i32>, Vec<usize>) {
    let (labels, areas) = grow(image, None, seeds, how, &|| false).unwrap();
    (labels.values, areas)
}

fn get(outputs: &[(PortId, Value)], port: &str) -> Value {
    let found = outputs.iter().find(|(p, _)| p.as_str() == port);
    found.unwrap().1.clone()
}

fn image_of(value: Value) -> Image {
    match value {
        Value::Image(image) => image,
        _ => panic!("no image"),
    }
}

fn ints(value: &Value) -> Vec<i64> {
    let items = value.as_list().unwrap().items();
    items
        .iter()
        .map(|v| match v {
            Value::Int(i) => *i,
            _ => panic!("no integer"),
        })
        .collect()
}

#[test]
fn the_three_criteria_differ_on_a_ramp() {
    // From the seed 10 with tolerance 4: 10 and 13. With the mean: 10, 13 (from
    // 10), 15 (from 11.5), then 18 is 5.33 from 12.67. Beside each other all
    // are within 3 until the step to 40.
    let ramp = gray(6, 1, &[10, 13, 15, 18, 21, 40]);
    assert_eq!(grown(&ramp, &[(0, 0)], how(Criterion::Seed, 4.0)).1, [2]);
    assert_eq!(grown(&ramp, &[(0, 0)], how(Criterion::Mean, 4.0)).1, [3]);
    assert_eq!(
        grown(&ramp, &[(0, 0)], how(Criterion::Neighbour, 4.0)).1,
        [5]
    );
}

#[test]
fn regions_take_no_pixels_of_each_other_and_corners_count_when_asked() {
    let image = gray(4, 2, &[0, 0, 9, 9, 9, 9, 0, 0]);
    let seeds = [(0, 0), (1, 0), (2, 0), (-1, 0)];
    let (labels, areas) = grown(&image, &seeds, how(Criterion::Seed, 1.0));
    assert_eq!(labels, [1, 1, 3, 3, 0, 0, 0, 0]);
    assert_eq!(areas, [2, 0, 2, 0]);
    let mut eight = how(Criterion::Seed, 1.0);
    eight.connectivity = Connectivity::Eight;
    assert_eq!(grown(&image, &[(0, 0)], eight).1, [4]);
    let mut few = how(Criterion::Seed, 255.0);
    few.at_most = 3;
    assert_eq!(grown(&image, &[(0, 0)], few).1, [3]);
}

#[test]
fn a_value_that_is_no_number_joins_nothing() {
    let image = floats(3, 1, &[1.0, f32::NAN, 1.0]);
    assert_eq!(
        grown(&image, &[(0, 0)], how(Criterion::Neighbour, 1e9)).1,
        [1]
    );
}

#[test]
fn growing_stops_when_the_run_is_cancelled() {
    let image = gray(400, 400, &vec![5; 160_000]);
    let seed = how(Criterion::Seed, 0.0);
    let error = grow(&image, None, &[(0, 0)], seed, &|| true).unwrap_err();
    assert_eq!(error.kind, NodeError::cancelled().kind);
}

#[test]
fn seeds_are_places_in_the_frame_of_the_image_and_the_mask_holds() {
    let place = || ImageSpatial::at("cam", 100.0, 50.0);
    let image = gray(4, 1, &[7, 7, 7, 7]).with_spatial(place());
    let mask = gray(4, 1, &[0, 255, 255, 0]).with_spatial(place());
    let run = |frame: &str, mask: &Image| {
        let seed = point(P { x: 101.5, y: 50.5 }, frame).unwrap();
        run_node(
            "std.segment.grow",
            &[
                ("image", Value::Image(image.clone())),
                ("seeds", Value::list(POINT.into(), vec![seed]).unwrap()),
                ("within", Value::Image(mask.clone())),
            ],
        )
    };
    let out = run("cam", &mask).unwrap();
    assert_eq!(ints(&get(&out, "areas")), [2]);
    let labels = image_of(get(&out, "labels"));
    assert_eq!(labels.format(), PixelFormat::Gray32S);
    assert_eq!(labels.frame(), "cam");
    assert_eq!(Labels::of_image(&labels).unwrap().values, [0, 1, 1, 0]);
    for (frame, mask, code) in [
        ("other", mask.clone(), "frame-mismatch"),
        ("cam", gray(4, 1, &[0; 4]), "frame-mismatch"),
        ("cam", gray(1, 1, &[0]), "size-mismatch"),
    ] {
        assert_eq!(run(frame, &mask).unwrap_err().code.as_deref(), Some(code));
    }
}

#[test]
fn colours_have_the_published_coordinates() {
    // The sRGB primaries in CIE L*a*b* (D65) as commonly published, to one
    // decimal.
    for (rgb, wanted) in [
        ([255.0, 255.0, 255.0], [100.0, 0.0, 0.0]),
        ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
        ([255.0, 0.0, 0.0], [53.2, 80.1, 67.2]),
        ([0.0, 255.0, 0.0], [87.7, -86.2, 83.2]),
        ([0.0, 0.0, 255.0], [32.3, 79.2, -107.9]),
    ] {
        for (a, b) in lab(rgb).iter().zip(wanted) {
            assert!((a - b).abs() < 0.1, "{rgb:?}: {:?}", lab(rgb));
        }
    }
}

fn class(red: i64, green: i64, blue: i64, tolerance: f64) -> Value {
    let f = FieldId::from_static;
    Value::structure(
        COLOUR_CLASS,
        vec![
            (f("name"), Value::from(String::new())),
            (f("red"), Value::Int(red)),
            (f("green"), Value::Int(green)),
            (f("blue"), Value::Int(blue)),
            (f("tolerance"), Value::Float(tolerance)),
        ],
    )
}

#[test]
fn a_pixel_belongs_to_the_nearest_colour_within_reach() {
    let pixels = vec![255, 0, 0, 250, 5, 5, 0, 0, 255, 255, 140, 0];
    let image = Image::from_vec(4, 1, PixelFormat::Rgb8, pixels).unwrap();
    let run = |classes: Vec<Value>| {
        let classes = Value::list(COLOUR_CLASS.into(), classes).unwrap();
        run_node(
            "std.segment.colours",
            &[("image", Value::Image(image.clone())), ("classes", classes)],
        )
    };
    // Red is also within reach of the wide orange class, yet nearer its own.
    let out = run(vec![
        class(255, 0, 0, 20.0),
        class(0, 255, 0, 20.0),
        class(255, 165, 0, 100.0),
    ])
    .unwrap();
    let labels = Labels::of_image(&image_of(get(&out, "labels"))).unwrap();
    assert_eq!(labels.values, [1, 1, 0, 3]);
    assert_eq!(ints(&get(&out, "areas")), [2, 0, 1]);
    for bad in [class(256, 0, 0, 1.0), class(0, 0, 0, -1.0)] {
        let error = run(vec![bad]).unwrap_err();
        assert_eq!(error.code.as_deref(), Some("value-out-of-range"));
    }
}

#[test]
fn a_wide_edge_becomes_one_pixel_wide() {
    // A vertical edge three pixels wide, its middle the strongest.
    let row = [0., 1., 4., 1., 0.];
    let dx = floats(5, 3, &[row, row, row].concat());
    let dy = floats(5, 3, &[0.0; 15]);
    let line = [0., 0., 4., 0., 0.];
    assert_eq!(thin(&dx, &dy).unwrap(), [line, line, line].concat());
    // Two equal ones: the first along the gradient, whichever way it points.
    let zero = floats(4, 1, &[0.0; 4]);
    let up = floats(4, 1, &[0., 3., 3., 0.]);
    assert_eq!(thin(&up, &zero).unwrap(), [0., 3., 0., 0.]);
    let down = floats(4, 1, &[0., -3., -3., 0.]);
    assert_eq!(thin(&down, &zero).unwrap(), [0., 0., 3., 0.]);
    // What is no number is no edge and hides none.
    let hole = floats(3, 1, &[f32::NAN, 2., 1.]);
    assert_eq!(thin(&hole, &floats(3, 1, &[0.0; 3])).unwrap(), [0., 2., 0.]);
}

#[test]
fn a_slanted_edge_is_compared_across_itself() {
    // The magnitude falls with the distance from the line x + 2y = 12 and the
    // gradient points across it: what is kept lies within a pixel of the line.
    let (w, h) = (12u32, 8u32);
    let root = 5f64.sqrt();
    let (mut gx, mut gy) = (Vec::new(), Vec::new());
    for (x, y) in (0..h).flat_map(|y| (0..w).map(move |x| (x, y))) {
        let d = (f64::from(x) + 2.0 * f64::from(y) - 12.0) / root;
        let m = (-d * d / 2.0).exp();
        gx.push((m / root) as f32);
        gy.push((m * 2.0 / root) as f32);
    }
    let out = run_node(
        "std.segment.thin_edges",
        &[
            ("horizontal", Value::Image(floats(w, h, &gx))),
            ("vertical", Value::Image(floats(w, h, &gy))),
            ("minimum", Value::Float(0.5)),
        ],
    )
    .unwrap();
    let edges = image_of(get(&out, "edges"));
    let on: Vec<(i32, i32)> = (0..h as i32)
        .flat_map(|y| (0..w as i32).map(move |x| (x, y)))
        .filter(|&(x, y)| edges.row(y as usize)[x as usize] == 255)
        .collect();
    assert!(on.len() >= 6, "{on:?}");
    for (x, y) in on {
        let away = f64::from((x + 2 * y - 12).abs()) / root;
        assert!(away < 0.71, "({x}, {y})");
    }
}
