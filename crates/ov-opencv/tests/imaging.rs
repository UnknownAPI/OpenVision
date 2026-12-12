//! Channels, colour spaces, the Fourier transform, frequency filtering,
//! general warps and the generated gradient and statistics nodes of M6-D,
//! against values known in closed form.

#![cfg(feature = "native")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use ov_core::{
    Affine2, CancellationToken, ExecContext, FieldId, Image, ImageSpatial, NodeError, NodeTypeId,
    PixelFormat, PortId, Registry, Type, TypeId, Value, VariantId,
};
use ov_opencv::OpenCvExtension;

fn registry() -> Registry {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_calib::CalibrationExtension).unwrap();
    registry.load(&OpenCvExtension).unwrap();
    registry
}

fn run(node: &str, inputs: &[(&str, Value)]) -> Result<Vec<(PortId, Value)>, NodeError> {
    let registry = registry();
    let registered = registry.node(&NodeTypeId::new(node).unwrap()).unwrap();
    let mut instance = registered.factory.create().unwrap();
    let mut values: Vec<(PortId, Value)> = inputs
        .iter()
        .map(|(p, v)| (PortId::new(*p).unwrap(), v.clone()))
        .collect();
    for input in &registered.definition.inputs {
        if !values.iter().any(|(p, _)| p == &input.id)
            && let Some(default) = &input.default
        {
            values.push((
                input.id.clone(),
                registry.value_from_literal(default, &input.ty).unwrap(),
            ));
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
    let mut ctx =
        ExecContext::new(&values, &mut outputs, &cancel, Path::new(".")).with_output_types(&types);
    instance.execute(&mut ctx)?;
    Ok(outputs)
}

fn out(outputs: &[(PortId, Value)], port: &str) -> Value {
    outputs
        .iter()
        .find(|(p, _)| p.as_str() == port)
        .unwrap_or_else(|| panic!("no output {port}"))
        .1
        .clone()
}

fn img(outputs: &[(PortId, Value)], port: &str) -> Image {
    match out(outputs, port) {
        Value::Image(i) => i,
        other => panic!("{port} is not an image: {other:?}"),
    }
}

fn num(value: &Value) -> f64 {
    match value {
        Value::Float(v) => *v,
        Value::Int(v) => *v as f64,
        other => panic!("not a number: {other:?}"),
    }
}

fn gray8(width: u32, height: u32, f: impl Fn(u32, u32) -> u8) -> Image {
    let data = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .map(|(x, y)| f(x, y))
        .collect();
    Image::from_vec(width, height, PixelFormat::Gray8, data).unwrap()
}

fn gray32f(width: u32, height: u32, f: impl Fn(u32, u32) -> f32) -> Image {
    let data = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .flat_map(|(x, y)| f(x, y).to_ne_bytes())
        .collect();
    Image::from_vec(width, height, PixelFormat::Gray32F, data).unwrap()
}

fn rgb(width: u32, height: u32, pixels: &[[u8; 3]]) -> Image {
    Image::from_vec(width, height, PixelFormat::Rgb8, pixels.concat()).unwrap()
}

fn at(image: &Image, x: u32, y: u32) -> f64 {
    image.scalar_at(x, y).unwrap()
}

fn placed(image: Image, frame: &str, x: f64, y: f64) -> Image {
    image.with_spatial(ImageSpatial::at(frame, x, y))
}

fn variant(ty: &'static str, v: &'static str) -> Value {
    Value::enumeration(TypeId::from_static(ty), VariantId::from_static(v))
}

fn f(id: &'static str, v: Value) -> (FieldId, Value) {
    (FieldId::from_static(id), v)
}

fn affine(from: &str, to: &str, m: [f64; 6]) -> Value {
    let mut fields = vec![
        f("from", Value::String(from.into())),
        f("to", Value::String(to.into())),
    ];
    for (name, v) in ["a", "b", "c", "d", "tx", "ty"].into_iter().zip(m) {
        fields.push(f(name, Value::Float(v)));
    }
    Value::structure(TypeId::from_static("std.affine2d"), fields)
}

fn polygon(points: &[(f64, f64)], frame: &str) -> Value {
    let vertices = points
        .iter()
        .map(|&(x, y)| {
            Value::structure(
                TypeId::from_static("std.point2d"),
                vec![
                    f("x", Value::Float(x)),
                    f("y", Value::Float(y)),
                    f("frame", Value::String(frame.into())),
                ],
            )
        })
        .collect();
    Value::structure(
        TypeId::from_static("std.polygon"),
        vec![f(
            "vertices",
            Value::list(TypeId::from_static("std.point2d").into(), vertices).unwrap(),
        )],
    )
}

#[test]
fn channels_split_and_merge_in_port_order() {
    let image = placed(rgb(2, 1, &[[10, 20, 30], [40, 50, 60]]), "camera", 5.0, 7.0);
    let o = run(
        "opencv.core.split_channels",
        &[("image", Value::Image(image.clone()))],
    )
    .unwrap();
    let (r, g, b) = (img(&o, "red"), img(&o, "green"), img(&o, "blue"));
    assert_eq!((at(&r, 0, 0), at(&r, 1, 0)), (10.0, 40.0));
    assert_eq!((at(&g, 0, 0), at(&g, 1, 0)), (20.0, 50.0));
    assert_eq!((at(&b, 0, 0), at(&b, 1, 0)), (30.0, 60.0));
    assert_eq!(r.frame(), "camera");
    assert_eq!(r.spatial().origin(), (5.0, 7.0));
    assert_eq!(
        r.source(),
        image.source(),
        "a plane is of the image's acquisition"
    );
    assert!(matches!(out(&o, "alpha"), Value::Optional(a) if a.value().is_none()));
    // Merged in another order: channels go where the ports say.
    let o = run(
        "opencv.core.merge_channels",
        &[
            ("red", Value::Image(b.clone())),
            ("green", Value::Image(g.clone())),
            ("blue", Value::Image(r.clone())),
        ],
    )
    .unwrap();
    let merged = img(&o, "image");
    assert_eq!(merged.format(), PixelFormat::Rgb8);
    assert_eq!(merged.data(), &[30, 20, 10, 60, 50, 40]);
    assert_eq!(merged.frame(), "camera");
    // Planes of different sizes or placements are refused.
    let small = gray8(1, 1, |_, _| 0);
    let error = run(
        "opencv.core.merge_channels",
        &[
            ("red", Value::Image(r.clone())),
            ("green", Value::Image(small)),
            ("blue", Value::Image(b.clone())),
        ],
    )
    .unwrap_err();
    assert_eq!(error.code.as_deref(), Some("size-mismatch"));
    let elsewhere = placed(g, "camera", 6.0, 7.0);
    let error = run(
        "opencv.core.merge_channels",
        &[
            ("red", Value::Image(r)),
            ("green", Value::Image(elsewhere)),
            ("blue", Value::Image(b)),
        ],
    )
    .unwrap_err();
    assert_eq!(error.code.as_deref(), Some("frame-mismatch"));
}

#[test]
fn colour_spaces_have_documented_ranges_and_round_trip() {
    let colours = [
        [255, 0, 0],
        [0, 255, 0],
        [0, 0, 255],
        [128, 128, 128],
        [255, 255, 255],
        [200, 120, 40],
        [13, 77, 201],
    ];
    let image = rgb(colours.len() as u32, 1, &colours);
    let o = run(
        "opencv.imgproc.rgb_to_hsv",
        &[("image", Value::Image(image.clone()))],
    )
    .unwrap();
    let (hue, sat, val) = (img(&o, "hue"), img(&o, "saturation"), img(&o, "value"));
    assert_eq!(hue.format(), PixelFormat::Gray32F);
    // Red, green and blue at 0°, 120°, 240°: full degrees, not OpenCV's
    // halved 8-bit hue.
    for (x, expected) in [(0, 0.0), (1, 120.0), (2, 240.0)] {
        assert!((at(&hue, x, 0) - expected).abs() < 1e-3, "hue {x}");
        assert!((at(&sat, x, 0) - 1.0).abs() < 1e-6 && (at(&val, x, 0) - 1.0).abs() < 1e-6);
    }
    assert!(at(&sat, 3, 0).abs() < 1e-6, "a gray has no saturation");
    assert!((at(&val, 3, 0) - 128.0 / 255.0).abs() < 1e-6);
    let back = run(
        "opencv.imgproc.hsv_to_rgb",
        &[
            ("hue", Value::Image(hue)),
            ("saturation", Value::Image(sat)),
            ("value", Value::Image(val)),
        ],
    )
    .unwrap();
    assert_eq!(img(&back, "image").data(), image.data(), "HSV round trip");

    let o = run(
        "opencv.imgproc.rgb_to_lab",
        &[("image", Value::Image(image.clone()))],
    )
    .unwrap();
    let (l, a, b) = (img(&o, "lightness"), img(&o, "a"), img(&o, "b"));
    // White: L* 100, a* = b* = 0; red: a* strongly positive.
    assert!((at(&l, 4, 0) - 100.0).abs() < 0.01, "{}", at(&l, 4, 0));
    assert!(at(&a, 4, 0).abs() < 0.01 && at(&b, 4, 0).abs() < 0.01);
    assert!(at(&a, 0, 0) > 70.0, "red a* = {}", at(&a, 0, 0));
    assert!(at(&b, 2, 0) < -100.0, "blue b* = {}", at(&b, 2, 0));
    let back = run(
        "opencv.imgproc.lab_to_rgb",
        &[
            ("lightness", Value::Image(l)),
            ("a", Value::Image(a)),
            ("b", Value::Image(b)),
        ],
    )
    .unwrap();
    let round = img(&back, "image");
    for (x, y) in round.data().iter().zip(image.data()) {
        assert!((i32::from(*x) - i32::from(*y)).abs() <= 1, "Lab round trip");
    }
    // Reference values (sRGB, D65): white in XYZ, red in Luv, white in YUV.
    let o = run(
        "opencv.imgproc.rgb_to_xyz",
        &[("image", Value::Image(image.clone()))],
    )
    .unwrap();
    assert!((at(&img(&o, "x"), 4, 0) - 0.9505).abs() < 1e-3);
    assert!((at(&img(&o, "y"), 4, 0) - 1.0).abs() < 1e-3);
    assert!((at(&img(&o, "z"), 4, 0) - 1.0888).abs() < 1e-3);
    assert!(
        (at(&img(&o, "y"), 0, 0) - 0.2127).abs() < 1e-3,
        "red luminance"
    );
    let o = run(
        "opencv.imgproc.rgb_to_luv",
        &[("image", Value::Image(image.clone()))],
    )
    .unwrap();
    assert!((at(&img(&o, "lightness"), 0, 0) - 53.24).abs() < 0.05);
    assert!((at(&img(&o, "u"), 0, 0) - 175.0).abs() < 0.5);
    assert!((at(&img(&o, "v"), 0, 0) - 37.76).abs() < 0.5);
    let o = run(
        "opencv.imgproc.rgb_to_yuv",
        &[("image", Value::Image(image.clone()))],
    )
    .unwrap();
    assert!((at(&img(&o, "luma"), 4, 0) - 1.0).abs() < 1e-3);
    assert!(
        (at(&img(&o, "u"), 4, 0) - 0.5).abs() < 1e-3
            && (at(&img(&o, "v"), 4, 0) - 0.5).abs() < 1e-3
    );
    for space in ["hls", "ycrcb", "luv", "xyz", "yuv"] {
        let o = run(
            &format!("opencv.imgproc.rgb_to_{space}"),
            &[("image", Value::Image(image.clone()))],
        )
        .unwrap();
        let ports: Vec<(&str, Value)> = o.iter().map(|(p, v)| (p.as_str(), v.clone())).collect();
        let back = run(&format!("opencv.imgproc.{space}_to_rgb"), &ports).unwrap();
        for (x, y) in img(&back, "image").data().iter().zip(image.data()) {
            assert!(
                (i32::from(*x) - i32::from(*y)).abs() <= 1,
                "{space} round trip"
            );
        }
    }
}

#[test]
fn the_fourier_transform_round_trips_and_finds_a_frequency() {
    let (w, h) = (32u32, 16u32);
    let wave =
        |x: u32, _y: u32| 1.0 + (2.0 * std::f32::consts::PI * 3.0 * x as f32 / w as f32).cos();
    let image = placed(gray32f(w, h, wave), "camera", 10.0, 20.0);
    let o = run("opencv.core.dft", &[("image", Value::Image(image.clone()))]).unwrap();
    let (re, im) = (img(&o, "real"), img(&o, "imaginary"));
    assert_eq!(
        re.frame(),
        "frequency",
        "a spectrum is not in the image's frame"
    );
    assert_ne!(re.source(), image.source());
    assert_eq!(
        re.source(),
        im.source(),
        "real and imaginary parts are linked"
    );
    let n = f64::from(w * h);
    // Centred: zero frequency at (16, 8), the wave at ±3 cycles.
    assert!((at(&re, 16, 8) - n).abs() < 1e-2, "DC {}", at(&re, 16, 8));
    assert!((at(&re, 19, 8) - n / 2.0).abs() < 1e-2);
    assert!((at(&re, 13, 8) - n / 2.0).abs() < 1e-2);
    assert!(at(&re, 20, 8).abs() < 1e-2 && at(&im, 19, 8).abs() < 1e-2);
    // Pixel (19, 8) is frequency (3, 0) in the frequency frame.
    let (u, v) = re.spatial().pixel_to_frame(19.5, 8.5);
    assert!((u - 3.0).abs() < 1e-12 && v.abs() < 1e-12);
    // Back to the image, placed like it.
    let back = run(
        "opencv.core.inverse_dft",
        &[
            ("real", Value::Image(re.clone())),
            ("imaginary", Value::Image(im.clone())),
            ("like", Value::some(Value::Image(image.clone()))),
        ],
    )
    .unwrap();
    let result = img(&back, "image");
    assert_eq!(result.frame(), "camera");
    assert_eq!(result.spatial().origin(), (10.0, 20.0));
    for y in 0..h {
        for x in 0..w {
            assert!((at(&result, x, y) - f64::from(wave(x, y))).abs() < 1e-4);
        }
    }
    let residual = img(&back, "imaginary");
    assert!((0..w).all(|x| at(&residual, x, 0).abs() < 1e-4));
    // Normalized: the zero frequency is the mean.
    let o = run(
        "opencv.core.dft",
        &[
            ("image", Value::Image(image)),
            ("normalized", Value::Bool(true)),
            ("centred", Value::Bool(false)),
        ],
    )
    .unwrap();
    assert!((at(&img(&o, "real"), 0, 0) - 1.0).abs() < 1e-5);
    // The magnitude, explicitly computed for display.
    let o = run(
        "opencv.core.spectrum_magnitude",
        &[
            ("real", Value::Image(re)),
            ("imaginary", Value::Image(im)),
            ("logarithmic", Value::Bool(false)),
        ],
    )
    .unwrap();
    assert!((at(&img(&o, "magnitude"), 19, 8) - n / 2.0).abs() < 1e-2);
}

#[test]
fn a_frequency_filter_keeps_the_mean_or_removes_it() {
    let flat = gray8(24, 16, |_, _| 100);
    let low = run(
        "opencv.core.frequency_filter",
        &[("image", Value::Image(flat.clone()))],
    )
    .unwrap();
    let low = img(&low, "image");
    assert_eq!(low.format(), PixelFormat::Gray32F);
    assert_eq!(low.source(), flat.source());
    assert!((at(&low, 5, 5) - 100.0).abs() < 1e-3);
    let high = run(
        "opencv.core.frequency_filter",
        &[
            ("image", Value::Image(flat)),
            ("kind", variant("opencv.frequency_filter_kind", "high_pass")),
        ],
    )
    .unwrap();
    assert!(at(&img(&high, "image"), 5, 5).abs() < 1e-3);
    // A checkerboard is the finest detail: a narrow low pass leaves its mean.
    let checker = gray8(24, 16, |x, y| if (x + y) % 2 == 0 { 0 } else { 255 });
    let smooth = run(
        "opencv.core.frequency_filter",
        &[("image", Value::Image(checker))],
    )
    .unwrap();
    let smooth = img(&smooth, "image");
    assert!((at(&smooth, 3, 3) - 127.5).abs() < 0.01 && (at(&smooth, 4, 3) - 127.5).abs() < 0.01);
}

fn bright_spot(width: u32, height: u32, sx: u32, sy: u32) -> Image {
    gray8(
        width,
        height,
        |x, y| if (x, y) == (sx, sy) { 255 } else { 0 },
    )
}

fn brightest(image: &Image) -> (u32, u32) {
    let mut best = (0, 0, f64::MIN);
    for y in 0..image.height() {
        for x in 0..image.width() {
            let v = at(image, x, y);
            if v > best.2 {
                best = (x, y, v);
            }
        }
    }
    (best.0, best.1)
}

#[test]
fn an_affine_warp_moves_pixels_where_the_transform_says() {
    let image = bright_spot(20, 10, 5, 3);
    let warp = |t: Value, origin_x: f64| {
        run(
            "opencv.imgproc.warp_affine",
            &[
                ("image", Value::Image(image.clone())),
                ("transform", t),
                ("width", Value::Int(40)),
                ("height", Value::Int(20)),
                ("origin_x", Value::Float(origin_x)),
                (
                    "interpolation",
                    variant("opencv.warp_interpolation", "nearest"),
                ),
            ],
        )
        .unwrap()
    };
    // A translation by (10, 2).
    let o = warp(
        affine("image", "moved", [1.0, 0.0, 0.0, 1.0, 10.0, 2.0]),
        0.0,
    );
    let moved = img(&o, "image");
    assert_eq!(brightest(&moved), (15, 5));
    assert_eq!(moved.frame(), "moved");
    assert_eq!(
        moved.source(),
        image.source(),
        "an affine warp keeps the acquisition"
    );
    let (sx, sy) = moved.spatial().to_source.apply(15.5, 5.5);
    assert!((sx - 5.5).abs() < 1e-12 && (sy - 3.5).abs() < 1e-12);
    assert!(matches!(out(&o, "affine_mapping"), Value::Bool(true)));
    // A quarter turn, x' = −y, y' = x: (5.5, 3.5) → (−3.5, 5.5); origin −10.
    let o = warp(
        affine("image", "turned", [0.0, -1.0, 1.0, 0.0, 0.0, 0.0]),
        -10.0,
    );
    assert_eq!(brightest(&img(&o, "image")), (6, 5));
    // A transform from another frame is refused.
    let error = run(
        "opencv.imgproc.warp_affine",
        &[
            ("image", Value::Image(image)),
            (
                "transform",
                affine("part", "x", [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
            ),
        ],
    )
    .unwrap_err();
    assert_eq!(error.code.as_deref(), Some("frame-mismatch"));
}

#[test]
fn a_perspective_warp_rectifies_a_quadrilateral() {
    // The homography from four image points to an 100 × 80 rectangle.
    let quad = [(10.0, 15.0), (90.0, 5.0), (95.0, 95.0), (5.0, 85.0)];
    let rect = [(0.0, 0.0), (100.0, 0.0), (100.0, 80.0), (0.0, 80.0)];
    let o = run(
        "std.homography.from_points",
        &[
            ("source", polygon(&quad, "image")),
            ("target", polygon(&rect, "plane")),
        ],
    )
    .unwrap();
    let h = out(&o, "homography");
    let coefficient = |name: &str| num(h.as_struct().unwrap().field(name).unwrap());
    let hm: Vec<f64> = [
        "h00", "h01", "h02", "h10", "h11", "h12", "h20", "h21", "h22",
    ]
    .iter()
    .map(|n| coefficient(n))
    .collect();
    let to_plane = |x: f64, y: f64| {
        let w = hm[6] * x + hm[7] * y + hm[8];
        (
            (hm[0] * x + hm[1] * y + hm[2]) / w,
            (hm[3] * x + hm[4] * y + hm[5]) / w,
        )
    };
    // The image shows the plane's rectangle [30, 70] × [20, 60] in bright.
    let image = gray8(100, 100, |x, y| {
        let (u, v) = to_plane(f64::from(x) + 0.5, f64::from(y) + 0.5);
        if (30.0..70.0).contains(&u) && (20.0..60.0).contains(&v) {
            255
        } else {
            0
        }
    });
    let o = run(
        "opencv.imgproc.warp_perspective",
        &[
            ("image", Value::Image(image.clone())),
            ("transform", h),
            ("width", Value::Int(100)),
            ("height", Value::Int(80)),
            (
                "interpolation",
                variant("opencv.warp_interpolation", "nearest"),
            ),
        ],
    )
    .unwrap();
    let rectified = img(&o, "image");
    assert_eq!(rectified.frame(), "plane");
    assert_ne!(
        rectified.source(),
        image.source(),
        "projective: a new acquisition"
    );
    assert!(matches!(out(&o, "affine_mapping"), Value::Bool(false)));
    // Inside, outside and near the rectangle's edges (one pixel of slack
    // for sampling): the rectangle is axis-aligned again.
    let mut wrong = 0;
    for v in 0..80u32 {
        for u in 0..100u32 {
            let (cu, cv) = (f64::from(u) + 0.5, f64::from(v) + 0.5);
            let inside = (31.0..69.0).contains(&cu) && (21.0..59.0).contains(&cv);
            let outside = !(29.0..71.0).contains(&cu) || !(19.0..61.0).contains(&cv);
            let value = at(&rectified, u, v);
            if (inside && value != 255.0) || (outside && value != 0.0) {
                wrong += 1;
            }
        }
    }
    assert_eq!(wrong, 0);
    let _ = Affine2::IDENTITY;
}

#[test]
fn gradients_of_a_ramp_have_the_kernel_gain_and_the_right_direction() {
    // A horizontal ramp of slope 2 and a vertical one.
    let across = gray32f(16, 16, |x, _| 2.0 * x as f32);
    let down = gray32f(16, 16, |_, y| 2.0 * y as f32);
    let magnitude = |image: &Image, kernel: &'static str| {
        let o = run(
            "opencv.core.gradient_magnitude",
            &[
                ("image", Value::Image(image.clone())),
                ("kernel", variant("opencv.gradient_kernel", kernel)),
            ],
        )
        .unwrap();
        at(&img(&o, "image"), 8, 8)
    };
    // Sobel 3×3 gains 8, Scharr 32 (documented, not divided out).
    assert!((magnitude(&across, "sobel_3") - 16.0).abs() < 1e-4);
    assert!((magnitude(&across, "scharr") - 64.0).abs() < 1e-3);
    let direction = |image: &Image| {
        let o = run(
            "opencv.core.gradient_direction",
            &[("image", Value::Image(image.clone()))],
        )
        .unwrap();
        at(&img(&o, "image"), 8, 8)
    };
    assert!(direction(&across).abs() < 0.5 || (direction(&across) - 360.0).abs() < 0.5);
    assert!(
        (direction(&down) - 90.0).abs() < 0.5,
        "+y is 90° (clockwise on screen)"
    );
}

#[test]
fn statistics_thresholds_and_division_have_their_documented_values() {
    let image = gray8(4, 1, |x, _| if x < 2 { 0 } else { 10 });
    let o = run(
        "opencv.core.mean_std_dev",
        &[("image", Value::Image(image))],
    )
    .unwrap();
    assert!((num(&out(&o, "mean")) - 5.0).abs() < 1e-12);
    assert!(
        (num(&out(&o, "std_dev")) - 5.0).abs() < 1e-12,
        "population deviation"
    );
    // The triangle method on a dark background with a small bright object.
    let scene = gray8(40, 40, |x, y| {
        if (15..20).contains(&x) && (15..20).contains(&y) {
            200
        } else {
            20 + ((x * 7 + y * 3) % 5) as u8
        }
    });
    let o = run(
        "opencv.imgproc.triangle_threshold",
        &[("image", Value::Image(scene))],
    )
    .unwrap();
    let level = num(&out(&o, "threshold"));
    assert!((24.0..200.0).contains(&level), "level {level}");
    let mask = img(&o, "image");
    assert_eq!(at(&mask, 17, 17), 255.0);
    assert_eq!(at(&mask, 2, 2), 0.0);
    // A float division by zero is not finite, never a silent number.
    let one = gray32f(2, 1, |_, _| 1.0);
    let divisor = gray32f(2, 1, |x, _| x as f32);
    let o = run(
        "opencv.core.divide",
        &[
            ("image", Value::Image(one)),
            ("other", Value::Image(divisor)),
        ],
    )
    .unwrap();
    let quotient = img(&o, "image");
    assert!(!quotient.float_at(0, 0).unwrap().is_finite());
    assert_eq!(quotient.float_at(1, 0), Some(1.0));
}

#[test]
fn the_cosine_transform_round_trips_and_concentrates_a_smooth_image() {
    let (w, h) = (16u32, 8u32);
    let ramp = |x: u32, y: u32| 50.0 + 2.0 * x as f32 + y as f32;
    let image = placed(gray32f(w, h, ramp), "camera", 4.0, 6.0);
    let o = run("opencv.core.dct", &[("image", Value::Image(image.clone()))]).unwrap();
    let c = img(&o, "coefficients");
    assert_eq!(
        c.frame(),
        "frequency",
        "coefficients are not places on the part"
    );
    // Orthonormal DCT-II: coefficient (0, 0) is the mean times √(w h).
    let mean = (0..h)
        .flat_map(|y| (0..w).map(move |x| f64::from(ramp(x, y))))
        .sum::<f64>()
        / f64::from(w * h);
    assert!((at(&c, 0, 0) - mean * f64::from(w * h).sqrt()).abs() < 1e-2);
    // A ramp keeps its energy in the lowest frequencies.
    let energy = |x0: u32, y0: u32| {
        (y0..h)
            .flat_map(|y| (x0..w).map(move |x| (x, y)))
            .map(|(x, y)| at(&c, x, y).powi(2))
            .sum::<f64>()
    };
    assert!(energy(4, 2) < 1e-3 * energy(0, 0));
    let back = run(
        "opencv.core.inverse_dct",
        &[
            ("coefficients", Value::Image(c)),
            ("like", Value::some(Value::Image(image.clone()))),
        ],
    )
    .unwrap();
    let result = img(&back, "image");
    assert_eq!(result.frame(), "camera");
    assert_eq!(result.spatial().origin(), (4.0, 6.0));
    for y in 0..h {
        for x in 0..w {
            assert!((at(&result, x, y) - f64::from(ramp(x, y))).abs() < 1e-3);
        }
    }
    let odd = gray32f(15, 8, ramp);
    let error = run("opencv.core.dct", &[("image", Value::Image(odd))]).unwrap_err();
    assert_eq!(error.code.as_deref(), Some("odd-size"));
}

#[test]
fn min_max_reports_where_the_extremes_are_in_the_frame() {
    let image = placed(
        gray32f(8, 6, |x, y| {
            if (x, y) == (5, 2) {
                9.0
            } else if (x, y) == (1, 4) {
                -3.0
            } else {
                0.0
            }
        }),
        "camera",
        10.0,
        20.0,
    );
    let o = run("opencv.core.min_max", &[("image", Value::Image(image))]).unwrap();
    let point = |id: &str| {
        let value = &o.iter().find(|(p, _)| p.as_str() == id).unwrap().1;
        let s = value.as_struct().unwrap();
        let num = |n: &str| match s.field(n) {
            Some(Value::Float(v)) => *v,
            other => panic!("{other:?}"),
        };
        assert!(matches!(s.field("frame"), Some(Value::String(f)) if &**f == "camera"));
        (num("x"), num("y"))
    };
    // Pixel centres, placed in the frame (origin at (10, 20)).
    assert_eq!(point("max_location"), (15.5, 22.5));
    assert_eq!(point("min_location"), (11.5, 24.5));
}

#[test]
fn a_border_keeps_the_pixels_where_they_were() {
    let image = placed(
        gray32f(8, 6, |x, y| (x + 10 * y) as f32),
        "camera",
        10.0,
        20.0,
    );
    let o = run(
        "opencv.core.make_border",
        &[
            ("image", Value::Image(image.clone())),
            ("top", Value::Int(2)),
            ("left", Value::Int(3)),
            ("bottom", Value::Int(0)),
            ("right", Value::Int(1)),
            (
                "border",
                Value::enumeration(
                    ov_core::TypeId::from_static("opencv.border"),
                    ov_core::VariantId::from_static("constant"),
                ),
            ),
            ("value", Value::Float(-1.0)),
        ],
    )
    .unwrap();
    let out = img(&o, "image");
    assert_eq!((out.width(), out.height()), (12, 8));
    assert_eq!(at(&out, 0, 0), -1.0);
    // Pixel (3, 2) of the result is pixel (0, 0) of the input, at the same place.
    assert_eq!(at(&out, 3 + 4, 2 + 3), at(&image, 4, 3));
    assert_eq!(
        out.spatial().pixel_to_frame(3.5 + 4.0, 2.5 + 3.0),
        image.spatial().pixel_to_frame(4.5, 3.5)
    );
}

/// Spatial metadata through a chain of OpenCV nodes: border, rotation,
/// flip, resize and blur move the pixels, the maximum found at the end is
/// still where the bright pixel is in the original frame.
#[test]
fn a_chain_of_opencv_nodes_keeps_results_in_the_original_frame() {
    let enumeration = |ty: &'static str, v: &'static str| {
        Value::enumeration(
            ov_core::TypeId::from_static(ty),
            ov_core::VariantId::from_static(v),
        )
    };
    let image = placed(
        gray32f(20, 12, |x, y| if (x, y) == (13, 4) { 100.0 } else { 0.0 }),
        "camera",
        -7.0,
        3.0,
    );
    let truth = image.spatial().pixel_to_frame(13.5, 4.5);
    let step = |node: &str, image: Image, more: Vec<(&str, Value)>| {
        let mut inputs = vec![("image", Value::Image(image))];
        inputs.extend(more);
        img(&run(node, &inputs).unwrap(), "image")
    };
    let a = step(
        "opencv.core.make_border",
        image,
        vec![("left", Value::Int(5)), ("top", Value::Int(3))],
    );
    let b = step("opencv.core.rotate_90", a, vec![]);
    let c = step(
        "opencv.core.flip",
        b,
        vec![("axis", enumeration("opencv.flip_axis", "vertical"))],
    );
    let (w, h) = (c.width(), c.height());
    let d = step(
        "opencv.imgproc.resize",
        c,
        vec![
            ("width", Value::Int(i64::from(w * 3))),
            ("height", Value::Int(i64::from(h * 3))),
            (
                "interpolation",
                enumeration("opencv.interpolation", "nearest"),
            ),
        ],
    );
    let e = step(
        "opencv.imgproc.gaussian_blur",
        d,
        vec![("kernel_size", Value::Int(3))],
    );
    assert_eq!(e.frame(), "camera");
    let o = run("opencv.core.min_max", &[("image", Value::Image(e))]).unwrap();
    let found = o
        .iter()
        .find(|(p, _)| p.as_str() == "max_location")
        .unwrap()
        .1
        .clone();
    let s = found.as_struct().unwrap();
    let num = |n: &str| match s.field(n) {
        Some(Value::Float(v)) => *v,
        other => panic!("{other:?}"),
    };
    // The bright pixel became a 3 × 3 block; its centre pixel's centre is
    // the original pixel's centre, its first pixel within a third of one.
    assert!(
        (num("x") - truth.0).abs() <= 0.34 && (num("y") - truth.1).abs() <= 0.34,
        "found ({}, {}), truth {truth:?}",
        num("x"),
        num("y")
    );
}

fn rgb8_image(width: u32, height: u32, f: impl Fn(u32, u32) -> [u8; 3]) -> Image {
    let data = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .flat_map(|(x, y)| f(x, y))
        .collect();
    Image::from_vec(width, height, PixelFormat::Rgb8, data).unwrap()
}

fn float_list(value: &Value) -> Vec<f64> {
    match value {
        Value::List(l) => l
            .items()
            .iter()
            .map(|v| match v {
                Value::Float(f) => *f,
                other => panic!("{other:?}"),
            })
            .collect(),
        other => panic!("{other:?}"),
    }
}

fn some(value: Value) -> Value {
    Value::some(value)
}

#[test]
fn channel_statistics_measure_each_channel_inside_a_mask() {
    // Left half (10, 20, 30), right half (50, 100, 200); the mask is the
    // right half.
    let image = rgb8_image(
        8,
        4,
        |x, _| if x < 4 { [10, 20, 30] } else { [50, 100, 200] },
    );
    let mask = gray8(8, 4, |x, _| if x < 4 { 0 } else { 255 });
    let whole = run(
        "opencv.core.channel_statistics",
        &[("image", Value::Image(image.clone()))],
    )
    .unwrap();
    assert_eq!(float_list(&out(&whole, "means")), [30.0, 60.0, 115.0]);
    assert_eq!(float_list(&out(&whole, "std_devs")), [20.0, 40.0, 85.0]);
    assert!(matches!(out(&whole, "count"), Value::Int(32)));
    let inside = run(
        "opencv.core.channel_statistics",
        &[
            ("image", Value::Image(image.clone())),
            ("mask", some(Value::Image(mask))),
        ],
    )
    .unwrap();
    assert_eq!(float_list(&out(&inside, "means")), [50.0, 100.0, 200.0]);
    assert_eq!(float_list(&out(&inside, "std_devs")), [0.0, 0.0, 0.0]);
    assert!(matches!(out(&inside, "count"), Value::Int(16)));
    let none = run(
        "opencv.core.channel_statistics",
        &[
            ("image", Value::Image(image)),
            ("mask", some(Value::Image(gray8(8, 4, |_, _| 0)))),
        ],
    )
    .unwrap_err();
    assert_eq!(none.code.as_deref(), Some("empty-mask"));
}

#[test]
fn otsu_inside_a_mask_ignores_the_background_outside() {
    // A dark background (0) outside the part; inside, a 100-level part
    // with a 160-level defect. Otsu over the whole image would separate
    // background from part; inside the mask it separates part from defect.
    let image = gray8(20, 20, |x, y| {
        let inside = (5..15).contains(&x) && (5..15).contains(&y);
        if !inside {
            0
        } else if (8..11).contains(&x) && (8..11).contains(&y) {
            160
        } else {
            100
        }
    });
    let mask = gray8(20, 20, |x, y| {
        if (5..15).contains(&x) && (5..15).contains(&y) {
            255
        } else {
            0
        }
    });
    let o = run(
        "opencv.imgproc.masked_threshold",
        &[
            ("image", Value::Image(image.clone())),
            ("mask", Value::Image(mask.clone())),
        ],
    )
    .unwrap();
    let level = match out(&o, "threshold") {
        Value::Float(v) => v,
        other => panic!("{other:?}"),
    };
    assert!((100.0..160.0).contains(&level), "{level}");
    let defects = img(&o, "mask");
    let set: usize = defects.data().iter().filter(|&&v| v == 255).count();
    assert_eq!(set, 9, "only the defect inside the mask");
    assert_eq!(defects.row(9)[9], 255);
    // Inverted: the part without the defect, nothing outside the mask.
    let inverted = run(
        "opencv.imgproc.masked_threshold",
        &[
            ("image", Value::Image(image.clone())),
            ("mask", Value::Image(mask)),
            ("invert", Value::Bool(true)),
        ],
    )
    .unwrap();
    let part = img(&inverted, "mask");
    assert_eq!(part.data().iter().filter(|&&v| v == 255).count(), 91);
    assert_eq!(part.row(0)[0], 0);
}

#[test]
fn a_lookup_table_maps_every_channel_and_checks_its_table() {
    let image = rgb8_image(3, 1, |x, _| [x as u8, 10, 255]);
    let inverse: Vec<Value> = (0..256).rev().map(Value::Int).collect();
    let table = Value::list(ov_core::core_types::INT.into(), inverse).unwrap();
    let o = run(
        "opencv.core.lut",
        &[("image", Value::Image(image.clone())), ("table", table)],
    )
    .unwrap();
    assert_eq!(
        img(&o, "image").row(0),
        [255, 245, 0, 254, 245, 0, 253, 245, 0]
    );
    let short = Value::list(ov_core::core_types::INT.into(), vec![Value::Int(0); 10]).unwrap();
    let error = run(
        "opencv.core.lut",
        &[("image", Value::Image(image)), ("table", short)],
    )
    .unwrap_err();
    assert_eq!(error.code.as_deref(), Some("invalid-table"));
}

#[test]
fn white_balance_makes_the_reference_neutral() {
    // A bluish cast: the grey patch (left) is (90, 100, 130); the right
    // half is a coloured part.
    let image = rgb8_image(
        10,
        4,
        |x, _| if x < 5 { [90, 100, 130] } else { [180, 60, 40] },
    );
    let patch = gray8(10, 4, |x, _| if x < 5 { 255 } else { 0 });
    let o = run(
        "opencv.imgproc.white_balance",
        &[
            ("image", Value::Image(image.clone())),
            ("reference", some(Value::Image(patch))),
        ],
    )
    .unwrap();
    let balanced = img(&o, "image");
    // The patch becomes grey at its mean brightness, 106.67 → 107.
    assert_eq!(&balanced.row(0)[..3], [107, 107, 107]);
    let gains = float_list(&out(&o, "gains"));
    assert!((gains[0] - 320.0 / 270.0).abs() < 1e-9, "{gains:?}");
    // Gray world over the whole image: the channel means become equal.
    let world = run(
        "opencv.imgproc.white_balance",
        &[("image", Value::Image(image))],
    )
    .unwrap();
    let stats = run(
        "opencv.core.channel_statistics",
        &[("image", out(&world, "image"))],
    )
    .unwrap();
    let means = float_list(&out(&stats, "means"));
    assert!(
        means.iter().all(|m| (m - means[0]).abs() < 1.0),
        "{means:?}"
    );
}

#[test]
fn colour_distance_is_delta_e_in_lab_and_euclidean_in_rgb() {
    let image = rgb8_image(3, 1, |x, _| {
        [[255, 0, 0], [255, 255, 255], [250, 0, 0]][x as usize]
    });
    let field = |space: &'static str| {
        let o = run(
            "opencv.imgproc.colour_distance",
            &[
                ("image", Value::Image(image.clone())),
                ("colour", Value::String("#ff0000".into())),
                ("space", variant("opencv.colour_distance_space", space)),
            ],
        )
        .unwrap();
        let d = img(&o, "distance");
        assert_eq!(d.format(), PixelFormat::Gray32F);
        d.data()
            .chunks(4)
            .map(|c| f32::from_ne_bytes([c[0], c[1], c[2], c[3]]))
            .collect::<Vec<_>>()
    };
    let rgb = field("rgb");
    assert_eq!(rgb[0], 0.0);
    assert!((rgb[1] - (2.0f32 * 255.0 * 255.0).sqrt()).abs() < 1e-3);
    assert!((rgb[2] - 5.0).abs() < 1e-4);
    let lab = field("lab");
    // Red is L 53.24, a 80.09, b 67.20; white L 100, a 0, b 0: ΔE 114.6.
    assert!(lab[0].abs() < 0.01, "{lab:?}");
    assert!((lab[1] - 114.6).abs() < 0.3, "{lab:?}");
    assert!(
        lab[2] > 0.5 && lab[2] < 3.0,
        "a slightly darker red is close: {lab:?}"
    );
    let error = run(
        "opencv.imgproc.colour_distance",
        &[
            ("image", Value::Image(image)),
            ("colour", Value::String("reddish".into())),
        ],
    )
    .unwrap_err();
    assert_eq!(error.code.as_deref(), Some("invalid-colour"));
}

#[test]
fn channel_statistics_cover_every_accepted_format_in_channel_order() {
    // rgba8: red, green, blue, alpha in that order.
    let rgba = Image::from_vec(
        2,
        1,
        PixelFormat::Rgba8,
        vec![10, 20, 30, 255, 30, 40, 50, 255],
    )
    .unwrap();
    let o = run(
        "opencv.core.channel_statistics",
        &[("image", Value::Image(rgba))],
    )
    .unwrap();
    assert_eq!(float_list(&out(&o, "means")), [20.0, 30.0, 40.0, 255.0]);
    let wide = Image::from_vec(
        2,
        1,
        PixelFormat::Gray16,
        [1000u16, 3000]
            .iter()
            .flat_map(|v| v.to_ne_bytes())
            .collect(),
    )
    .unwrap();
    let o = run(
        "opencv.core.channel_statistics",
        &[("image", Value::Image(wide))],
    )
    .unwrap();
    assert_eq!(float_list(&out(&o, "means")), [2000.0]);
    assert_eq!(float_list(&out(&o, "std_devs")), [1000.0]);
    let field = gray32f(2, 1, |x, _| if x == 0 { -1.5 } else { 2.5 });
    let o = run(
        "opencv.core.channel_statistics",
        &[("image", Value::Image(field))],
    )
    .unwrap();
    assert_eq!(float_list(&out(&o, "means")), [0.5]);
    let signed = Image::from_vec(1, 1, PixelFormat::Gray32S, 7i32.to_ne_bytes().to_vec()).unwrap();
    let refused = run(
        "opencv.core.channel_statistics",
        &[("image", Value::Image(signed))],
    )
    .unwrap_err();
    assert_eq!(refused.code.as_deref(), Some("unsupported-pixel-format"));
}

#[test]
fn colour_nodes_keep_the_frame_and_refuse_misplaced_masks() {
    let image = placed(
        rgb8_image(6, 4, |x, _| [40 * x as u8, 100, 120]),
        "camera",
        5.0,
        7.0,
    );
    let gray = placed(gray8(6, 4, |x, _| 40 * x as u8), "camera", 5.0, 7.0);
    let mask = placed(gray8(6, 4, |_, _| 255), "camera", 5.0, 7.0);
    let table = Value::list(
        ov_core::core_types::INT.into(),
        (0..256).map(Value::Int).collect(),
    )
    .unwrap();
    for (node, inputs, port) in [
        (
            "opencv.imgproc.masked_threshold",
            vec![
                ("image", Value::Image(gray.clone())),
                ("mask", Value::Image(mask.clone())),
            ],
            "mask",
        ),
        (
            "opencv.core.lut",
            vec![("image", Value::Image(image.clone())), ("table", table)],
            "image",
        ),
        (
            "opencv.imgproc.white_balance",
            vec![("image", Value::Image(image.clone()))],
            "image",
        ),
        (
            "opencv.imgproc.colour_distance",
            vec![("image", Value::Image(image.clone()))],
            "distance",
        ),
    ] {
        let o = run(node, &inputs).unwrap();
        let result = img(&o, port);
        assert_eq!((result.width(), result.height()), (6, 4), "{node}");
        assert_eq!(result.frame(), "camera", "{node}");
        assert_eq!(
            result.spatial().to_frame,
            image.spatial().to_frame,
            "{node}: placed like the input"
        );
    }
    // The identity table leaves the image as it was.
    let same = run(
        "opencv.core.lut",
        &[
            ("image", Value::Image(image.clone())),
            (
                "table",
                Value::list(
                    ov_core::core_types::INT.into(),
                    (0..256).map(Value::Int).collect(),
                )
                .unwrap(),
            ),
        ],
    )
    .unwrap();
    assert_eq!(img(&same, "image").data(), image.data());
    // A mask of another size or placement is refused, with a code.
    let small = placed(gray8(3, 4, |_, _| 255), "camera", 5.0, 7.0);
    let elsewhere = placed(gray8(6, 4, |_, _| 255), "camera", 0.0, 0.0);
    for (wrong, code) in [(small, "size-mismatch"), (elsewhere, "frame-mismatch")] {
        let refused = run(
            "opencv.core.channel_statistics",
            &[
                ("image", Value::Image(image.clone())),
                ("mask", Value::some(Value::Image(wrong.clone()))),
            ],
        )
        .unwrap_err();
        assert_eq!(refused.code.as_deref(), Some(code));
        let refused = run(
            "opencv.imgproc.masked_threshold",
            &[
                ("image", Value::Image(gray.clone())),
                ("mask", Value::Image(wrong)),
            ],
        )
        .unwrap_err();
        assert_eq!(refused.code.as_deref(), Some(code));
    }
    let not_finite = run(
        "opencv.imgproc.masked_threshold",
        &[
            ("image", Value::Image(gray)),
            ("mask", Value::Image(mask)),
            ("method", variant("opencv.mask_threshold_method", "fixed")),
            ("threshold", Value::Float(f64::NAN)),
        ],
    )
    .unwrap_err();
    assert_eq!(not_finite.code.as_deref(), Some("invalid-threshold"));
    // White balance and colour distance take rgb8 only.
    let rgba = Image::from_vec(1, 1, PixelFormat::Rgba8, vec![1, 2, 3, 4]).unwrap();
    for node in [
        "opencv.imgproc.white_balance",
        "opencv.imgproc.colour_distance",
    ] {
        let refused = run(node, &[("image", Value::Image(rgba.clone()))]).unwrap_err();
        assert_eq!(
            refused.code.as_deref(),
            Some("unsupported-pixel-format"),
            "{node}"
        );
    }
}
