//! Reduce, Convolve and Inpaint (`src/arrays.rs`) against sums written out
//! here.

#![cfg(feature = "native")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use ov_core::{
    CancellationToken, ExecContext, FieldId, HostData, Image, NodeError, NodeTypeId, PixelFormat,
    PortId, Registry, Tensor, Type, TypeId, Value, VariantId,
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
    let structures = registry.structure_defaults();
    let mut ctx = ExecContext::new(&values, &mut outputs, &cancel, Path::new("."))
        .with_output_types(&types)
        .with_structures(&structures);
    instance.execute(&mut ctx)?;
    Ok(outputs)
}

const W: usize = 17;
const H: usize = 11;

fn pixel(x: usize, y: usize) -> u8 {
    ((x * 37 + y * 91 + x * y * 5) % 251) as u8
}

fn picture() -> Image {
    let data = (0..H * W).map(|i| pixel(i % W, i / W)).collect();
    Image::from_vec(W as u32, H as u32, PixelFormat::Gray8, data).unwrap()
}

fn variant(ty: &'static str, id: &'static str) -> Value {
    Value::enumeration(TypeId::from_static(ty), VariantId::from_static(id))
}

fn matrix(rows: usize, columns: usize, numbers: Vec<f64>) -> Value {
    let elements = Tensor::from_host(&[rows, columns], HostData::from(numbers)).unwrap();
    Value::structure(
        TypeId::from_static("std.matrix"),
        vec![(FieldId::from_static("elements"), Value::Tensor(elements))],
    )
}

fn image_out(outputs: &[(PortId, Value)]) -> Image {
    match &outputs[0].1 {
        Value::Image(i) => i.clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn reduced_lines_are_the_sums_of_their_pixels() {
    let lines = |columns: bool| -> Vec<Vec<f64>> {
        let (n, m) = if columns { (W, H) } else { (H, W) };
        let at = |i, k| if columns { pixel(i, k) } else { pixel(k, i) };
        (0..n)
            .map(|i| (0..m).map(|k| f64::from(at(i, k))).collect())
            .collect()
    };
    for along in ["columns", "rows"] {
        for reduction in ["mean", "sum", "minimum", "maximum"] {
            let o = run(
                "opencv.core.reduce",
                &[
                    ("image", Value::Image(picture())),
                    ("along", variant("opencv.profile", along)),
                    ("reduction", variant("opencv.reduction", reduction)),
                ],
            )
            .unwrap();
            let got = o[0].1.as_list().unwrap().items();
            let expected = lines(along == "columns");
            assert_eq!(got.len(), expected.len());
            for (g, line) in got.iter().zip(expected) {
                let sum: f64 = line.iter().sum();
                let e = match reduction {
                    "mean" => sum / line.len() as f64,
                    "sum" => sum,
                    "minimum" => line.iter().copied().fold(f64::MAX, f64::min),
                    _ => line.iter().copied().fold(f64::MIN, f64::max),
                };
                let Value::Float(g) = g else { panic!("{g:?}") };
                assert!((g - e).abs() < 1e-9, "{along} {reduction}: {g} {e}");
            }
        }
    }
}

#[test]
fn a_kernel_of_any_odd_size_is_a_matrix() {
    let (rows, columns) = (5, 3);
    // Not symmetric and with a negative sum: order, flip and sign matter.
    let weights: Vec<f64> = (0..rows * columns).map(|i| i as f64 * 0.1 - 1.0).collect();
    let mirrored = |i: i64, n: usize| {
        let n = n as i64;
        (if i < 0 {
            -i
        } else if i >= n {
            2 * n - 2 - i
        } else {
            i
        }) as usize
    };
    for flip in [false, true] {
        let o = run(
            "opencv.imgproc.convolve",
            &[
                ("image", Value::Image(picture())),
                ("kernel", matrix(rows, columns, weights.clone())),
                ("signed", Value::Bool(true)),
                ("flip", Value::Bool(flip)),
            ],
        )
        .unwrap();
        let image = image_out(&o);
        assert_eq!(image.format(), PixelFormat::Gray32F);
        for (y, row) in image.rows().enumerate() {
            for (x, bytes) in row.as_chunks::<4>().0.iter().enumerate() {
                let mut e = 0.0;
                for r in 0..rows {
                    for c in 0..columns {
                        let i = r * columns + c;
                        let w = weights[if flip { weights.len() - 1 - i } else { i }];
                        let px = mirrored(x as i64 + c as i64 - 1, W);
                        let py = mirrored(y as i64 + r as i64 - 2, H);
                        e += w * f64::from(pixel(px, py));
                    }
                }
                let g = f32::from_le_bytes(*bytes);
                assert!((f64::from(g) - e).abs() < 1e-2, "({x}, {y}): {g} {e}");
            }
        }
    }
    let even = run(
        "opencv.imgproc.convolve",
        &[
            ("image", Value::Image(picture())),
            ("kernel", matrix(2, 3, vec![1.0; 6])),
        ],
    );
    assert_eq!(
        even.unwrap_err().code.as_deref(),
        Some("invalid-kernel-size")
    );
}

#[test]
fn inpainting_changes_the_masked_pixels_only() {
    // A ramp with a scratch across it.
    let (w, h) = (40usize, 30usize);
    let ramp = |x: usize| 40 + 4 * x as u8;
    let scratched = |x: usize, y: usize| (14..17).contains(&y) && (5..35).contains(&x);
    let data = |f: &dyn Fn(usize, usize) -> u8| {
        let v = (0..w * h).map(|i| f(i % w, i / w)).collect();
        Image::from_vec(w as u32, h as u32, PixelFormat::Gray8, v).unwrap()
    };
    let image = data(&|x, y| if scratched(x, y) { 255 } else { ramp(x) });
    let mask = data(&|x, y| if scratched(x, y) { 255 } else { 0 });
    for method in ["telea", "navier_stokes"] {
        let o = run(
            "opencv.photo.inpaint",
            &[
                ("image", Value::Image(image.clone())),
                ("mask", Value::Image(mask.clone())),
                ("method", variant("opencv.inpainting", method)),
            ],
        )
        .unwrap();
        for (y, row) in image_out(&o).rows().enumerate() {
            for (x, v) in row.iter().enumerate() {
                let off = i32::from(*v) - i32::from(ramp(x));
                let allowed = if scratched(x, y) { 12 } else { 0 };
                assert!(off.abs() <= allowed, "{method} ({x}, {y}): {off}");
            }
        }
    }
    let small = Image::from_vec(4, 4, PixelFormat::Gray8, vec![0; 16]).unwrap();
    let e = run(
        "opencv.photo.inpaint",
        &[
            ("image", Value::Image(image)),
            ("mask", Value::Image(small)),
        ],
    );
    assert_eq!(e.unwrap_err().code.as_deref(), Some("size-mismatch"));
}

#[test]
fn a_gabor_kernel_is_the_formula_and_answers_to_its_direction() {
    let (n, sigma, wavelength, aspect) = (21usize, 3.0, 6.0, 0.5);
    let make = |degrees: f64, zero: bool| {
        let out = run(
            "opencv.imgproc.gabor_kernel",
            &[
                ("size", Value::Int(n as i64)),
                ("direction", Value::Float(degrees)),
                ("wavelength", Value::Float(wavelength)),
                ("sigma", Value::Float(sigma)),
                ("aspect", Value::Float(aspect)),
                ("phase", Value::Float(30.0)),
                ("zero_mean", Value::Bool(zero)),
            ],
        )
        .unwrap();
        out[0].1.clone()
    };
    let numbers = |v: &Value| -> Vec<f64> {
        let Some(Value::Tensor(t)) = v.as_struct().and_then(|s| s.field("elements")) else {
            panic!("{v:?}")
        };
        t.head(t.len())
            .unwrap()
            .into_iter()
            .map(ov_core::Element::as_f64)
            .collect()
    };
    // The published formula; row i lies i - 10 below the middle.
    let k = numbers(&make(25.0, false));
    let (s, c) = 25f64.to_radians().sin_cos();
    for (i, v) in k.iter().enumerate() {
        let (x, y) = ((i % n) as f64 - 10.0, (i / n) as f64 - 10.0);
        let (along, across) = (x * c + y * s, -x * s + y * c);
        let g = (-(along.powi(2) + (aspect * across).powi(2)) / (2.0 * sigma * sigma)).exp();
        let wave = (std::f64::consts::TAU * along / wavelength + 30f64.to_radians()).cos();
        assert!((v - g * wave).abs() < 1e-12, "{i}: {v} {}", g * wave);
    }
    assert!(numbers(&make(25.0, true)).iter().sum::<f64>().abs() < 1e-12);

    // Stripes that change along x: strong at 0°, weak at 90°.
    let side = 64u32;
    let stripes = (0..side * side)
        .map(|i| {
            let x = f64::from(i % side);
            (128.0 + 100.0 * (std::f64::consts::TAU * x / wavelength).cos()) as u8
        })
        .collect();
    let image = Image::from_vec(side, side, PixelFormat::Gray8, stripes).unwrap();
    let strength = |degrees: f64| -> f32 {
        let out = run(
            "opencv.imgproc.convolve",
            &[
                ("image", Value::Image(image.clone())),
                ("kernel", make(degrees, true)),
                ("signed", Value::Bool(true)),
            ],
        )
        .unwrap();
        image_out(&out)
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b).abs())
            .fold(0.0, f32::max)
    };
    let (along, across) = (strength(0.0), strength(90.0));
    assert!(along > 20.0 * across, "{along} {across}");

    let even = run("opencv.imgproc.gabor_kernel", &[("size", Value::Int(8))]);
    assert_eq!(
        even.unwrap_err().code.as_deref(),
        Some("invalid-kernel-size")
    );
}
