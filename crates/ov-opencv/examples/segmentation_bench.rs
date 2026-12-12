//! Measures segmentation and contour processing (docs/segmentation.md):
//! direct OpenCV calls against the same work through OpenVision nodes, so
//! native time and adapter overhead (lending, renumbering, typed results)
//! are told apart. Run with OpenCV:
//!
//! ```sh
//! . native/opencv/env.sh
//! cargo run --release -p ov-opencv --features native --example segmentation_bench
//! ```
//!
//! Prints the median of the runs per case, in milliseconds. Synthetic
//! images: the numbers compare paths on one machine; they are not a claim
//! about any application.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::path::Path;
use std::time::Instant;

use opencv::core::{Mat, Point, Point2f, Vec4i, Vector};
use opencv::imgproc;
use ov_core::{
    CancellationToken, ColorMap, ExecContext, FieldId, Image, NodeTypeId, PixelFormat, PortId,
    RasterKind, RasterOverlay, Registry, Type, TypeId, Value,
};
use ov_opencv::OpenCvExtension;
use ov_std::segmentation::{Connectivity, analyze, label_components};

fn median_ms(runs: usize, mut work: impl FnMut()) -> f64 {
    let mut times: Vec<f64> = (0..runs)
        .map(|_| {
            let start = Instant::now();
            work();
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    times.sort_by(f64::total_cmp);
    times[runs / 2]
}

struct Runner {
    registry: Registry,
}

impl Runner {
    fn run(&self, node: &str, inputs: &[(&str, Value)]) -> Vec<(PortId, Value)> {
        let registered = self
            .registry
            .node(&NodeTypeId::new(node).expect("id"))
            .expect("registered");
        let mut instance = registered.factory.create().expect("instance");
        let mut values: Vec<(PortId, Value)> = inputs
            .iter()
            .map(|(p, v)| (PortId::new(*p).expect("port"), v.clone()))
            .collect();
        for input in &registered.definition.inputs {
            if !values.iter().any(|(p, _)| p == &input.id)
                && let Some(default) = &input.default
            {
                let value = self
                    .registry
                    .value_from_literal(default, &input.ty)
                    .expect("default");
                values.push((input.id.clone(), value));
            }
        }
        let types: Vec<(PortId, Type)> = registered
            .definition
            .outputs
            .iter()
            .map(|o| (o.id.clone(), o.ty.clone()))
            .collect();
        let mut outputs = Vec::new();
        let cancel = CancellationToken::new();
        let mut ctx = ExecContext::new(&values, &mut outputs, &cancel, Path::new("."))
            .with_output_types(&types);
        instance.execute(&mut ctx).expect("run");
        outputs
    }
}

fn mask(w: u32, h: u32, inside: impl Fn(u32, u32) -> bool) -> Image {
    let mut data = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            data.push(if inside(x, y) { 255 } else { 0 });
        }
    }
    Image::from_vec(w, h, PixelFormat::Gray8, data).expect("mask")
}

fn mat_of(image: &Image) -> Mat {
    let rows: Vec<&[u8]> = (0..image.height() as usize)
        .map(|y| &image.row(y)[..image.width() as usize])
        .collect();
    Mat::from_slice_2d(&rows).expect("mat")
}

fn point(x: f64, y: f64) -> Value {
    Value::structure(
        TypeId::from_static("std.point2d"),
        vec![
            (FieldId::from_static("x"), Value::Float(x)),
            (FieldId::from_static("y"), Value::Float(y)),
            (FieldId::from_static("frame"), Value::String("image".into())),
        ],
    )
}

fn polygon(points: &[(f64, f64)]) -> Value {
    let vertices = points.iter().map(|&(x, y)| point(x, y)).collect();
    Value::structure(
        TypeId::from_static("std.polygon"),
        vec![(
            FieldId::from_static("vertices"),
            Value::list(TypeId::from_static("std.point2d").into(), vertices).expect("list"),
        )],
    )
}

fn main() {
    let mut registry = Registry::with_core().expect("core");
    registry.load(&ov_std::StdExtension).expect("std");
    registry.load(&ov_calib::CalibrationExtension).expect("std");
    registry.load(&OpenCvExtension).expect("opencv");
    let runner = Runner { registry };
    println!(
        "OpenCV {}; median of the runs, ms",
        ov_opencv::backend().unwrap_or_default()
    );
    println!("{:<62} {:>10}", "case", "ms");
    let row = |name: String, ms: f64| println!("{name:<62} {ms:>10.3}");

    // 4K masks: a few large regions, and many small ones.
    let (w, h) = (3840u32, 2160u32);
    let discs = mask(w, h, |x, y| {
        let (cx, cy) = ((x % 640) as i64 - 320, (y % 540) as i64 - 270);
        cx * cx + cy * cy < 200 * 200
    });
    let speckle = mask(w, h, |x, y| {
        (x / 3 + y / 3) % 7 == 0 && x % 3 != 2 && y % 3 != 2
    });
    for (name, m) in [
        ("4K, 24 discs", &discs),
        ("4K, many small regions", &speckle),
    ] {
        let mat = mat_of(m);
        let mut count = 0;
        let direct = median_ms(7, || {
            let (mut l, mut s, mut c) = (Mat::default(), Mat::default(), Mat::default());
            count = imgproc::connected_components_with_stats(
                &mat,
                &mut l,
                &mut s,
                &mut c,
                8,
                opencv::core::CV_32S,
            )
            .expect("cc")
                - 1;
        });
        row(
            format!("{name} ({count} regions): OpenCV CC with stats, direct"),
            direct,
        );
        let node = median_ms(7, || {
            std::hint::black_box(runner.run(
                "opencv.imgproc.connected_components",
                &[("mask", Value::Image(m.clone()))],
            ));
        });
        row(
            format!("{name}: opencv.imgproc.connected_components node"),
            node,
        );
        let mut labels = None;
        let std_label = median_ms(7, || {
            labels = Some(label_components(m, Connectivity::Eight).expect("labels"));
        });
        row(format!("{name}: std.segment.label (Rust)"), std_label);
        let labels = labels.expect("labels");
        let blobs = median_ms(5, || {
            std::hint::black_box(analyze(&labels, m, None, Connectivity::Eight).expect("analyze"));
        });
        row(
            format!("{name}: blob measurements (Rust, no values)"),
            blobs,
        );
        let blobs_node = median_ms(5, || {
            std::hint::black_box(
                runner.run("std.segment.blobs", &[("labels", Value::Image(m.clone()))]),
            );
        });
        row(
            format!("{name}: std.segment.blobs node (label + measure + values)"),
            blobs_node,
        );
        let label_image = labels.to_image(m).expect("image");
        let raster = RasterOverlay::new(label_image, RasterKind::Labels, ColorMap::Labels);
        let colour = median_ms(5, || {
            std::hint::black_box(raster.colorize());
        });
        row(
            format!("{name}: label raster overlay coloured (RGBA)"),
            colour,
        );
        let contours_direct = median_ms(5, || {
            let mut contours = Vector::<Vector<Point>>::new();
            let mut hierarchy = Vector::<Vec4i>::new();
            imgproc::find_contours_with_hierarchy(
                &mat,
                &mut contours,
                &mut hierarchy,
                imgproc::RETR_TREE,
                imgproc::CHAIN_APPROX_NONE,
                Point::new(0, 0),
            )
            .expect("contours");
        });
        row(
            format!("{name}: OpenCV findContours (tree, all points), direct"),
            contours_direct,
        );
        let contours_node = median_ms(5, || {
            std::hint::black_box(runner.run(
                "opencv.imgproc.find_contours",
                &[("mask", Value::Image(m.clone()))],
            ));
        });
        row(
            format!("{name}: opencv.imgproc.find_contours node (typed contours)"),
            contours_node,
        );
    }

    // Contours of 100 to 100 000 points (a circle).
    for n in [100usize, 1_000, 10_000, 100_000] {
        let points: Vec<(f64, f64)> = (0..n)
            .map(|i| {
                let t = i as f64 * std::f64::consts::TAU / n as f64;
                (2000.0 + 1500.0 * t.cos(), 2000.0 + 1500.0 * t.sin())
            })
            .collect();
        let native: Vector<Point2f> = points
            .iter()
            .map(|&(x, y)| Point2f::new(x as f32, y as f32))
            .collect();
        let runs = if n >= 100_000 { 7 } else { 21 };
        let build = median_ms(runs, || {
            std::hint::black_box(polygon(&points));
        });
        row(format!("{n} points: build a std.polygon value"), build);
        let value = polygon(&points);
        for (node, label) in [
            ("opencv.imgproc.approximate_polygon", "approxPolyDP (ε 1)"),
            ("opencv.imgproc.convex_hull", "convexHull"),
            ("opencv.imgproc.min_area_rectangle", "minAreaRect"),
            ("opencv.imgproc.fit_ellipse", "fitEllipse"),
            ("opencv.imgproc.contour_moments", "moments + Hu"),
        ] {
            let direct = median_ms(runs, || match node {
                "opencv.imgproc.approximate_polygon" => {
                    let mut out = Vector::<Point2f>::new();
                    imgproc::approx_poly_dp(&native, &mut out, 1.0, true).expect("approx");
                }
                "opencv.imgproc.convex_hull" => {
                    let mut out = Vector::<Point2f>::new();
                    imgproc::convex_hull(&native, &mut out, false, true).expect("hull");
                }
                "opencv.imgproc.min_area_rectangle" => {
                    std::hint::black_box(imgproc::min_area_rect(&native).expect("rect"));
                }
                "opencv.imgproc.fit_ellipse" => {
                    std::hint::black_box(imgproc::fit_ellipse(&native).expect("ellipse"));
                }
                _ => {
                    let m = imgproc::moments(&native, false).expect("moments");
                    let mut hu = [0f64; 7];
                    imgproc::hu_moments(m, &mut hu).expect("hu");
                }
            });
            let through = median_ms(runs, || {
                std::hint::black_box(runner.run(node, &[("polygon", value.clone())]));
            });
            row(format!("{n} points: {label}, direct"), direct);
            row(format!("{n} points: {label}, node"), through);
        }
    }
}
