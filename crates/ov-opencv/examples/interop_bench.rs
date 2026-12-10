//! Measures how images are lent to OpenCV and copied back
//! (docs/image-interoperability.md). Run with OpenCV:
//!
//! ```sh
//! . native/opencv/env.sh
//! cargo run --release -p ov-opencv --features native --example interop_bench
//! ```
//!
//! Prints the median of 21 runs per case, in milliseconds.

use std::time::Instant;

use opencv::prelude::*;
use ov_core::{Image, PixelFormat};
use ov_opencv::interop::{Lending, image_from_mat, lend, lend_pointwise};

const RUNS: usize = 21;

fn median_ms(mut work: impl FnMut()) -> f64 {
    let mut times: Vec<f64> = (0..RUNS)
        .map(|_| {
            let start = Instant::now();
            work();
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    times.sort_by(f64::total_cmp);
    times[RUNS / 2]
}

fn image(format: PixelFormat, width: u32, height: u32, padding: usize) -> Result<Image, String> {
    let stride = width as usize * format.bytes_per_pixel() + padding;
    let data = (0..stride * height as usize)
        .map(|i| (i % 251) as u8)
        .collect();
    Image::from_vec_with_stride(width, height, format, stride, data).map_err(|e| e.to_string())
}

fn main() -> Result<(), String> {
    let (width, height) = (4096, 3000);
    println!(
        "OpenCV {}; {width}×{height} pixels; median of {RUNS} runs",
        ov_opencv::backend().unwrap_or_default()
    );
    println!("{:<50} {:>10} {:>10}", "case", "path", "ms");
    let cases = [
        ("gray8, contiguous", PixelFormat::Gray8, 0),
        ("gray8, rows padded by 64 bytes", PixelFormat::Gray8, 64),
        ("gray16, contiguous", PixelFormat::Gray16, 0),
        ("gray32f, rows padded by 64 bytes", PixelFormat::Gray32F, 64),
        ("rgb8, contiguous", PixelFormat::Rgb8, 0),
        ("rgb8, rows padded by 1 byte", PixelFormat::Rgb8, 1),
    ];
    for (name, format, padding) in cases {
        let input = image(format, width, height, padding)?;
        for pointwise in [false, true] {
            let mut path = None;
            let lend_ms = median_ms(|| {
                let probe = |mat: &opencv::boxed_ref::BoxedRef<'_, opencv::core::Mat>, lending| {
                    std::hint::black_box(mat.rows());
                    Ok(lending)
                };
                let lending = if pointwise {
                    lend_pointwise(&input, probe)
                } else {
                    lend(&input, probe)
                };
                path = lending.ok();
            });
            let path = match path {
                Some(Lending::Contiguous) => "view",
                Some(Lending::Strided) => "view (ROI)",
                Some(Lending::Copied) => "copy",
                None => return Err(format!("{name}: lending failed")),
            };
            let how = if pointwise { "lend_pointwise" } else { "lend" };
            println!(
                "{:<50} {:>10} {:>10.4}",
                format!("{how} {name}"),
                path,
                lend_ms
            );
        }
        let back_ms = median_ms(|| {
            let back = lend(&input, |mat, _| image_from_mat(mat, format));
            std::hint::black_box(back.ok());
        });
        println!(
            "{:<50} {:>10} {:>10.4}",
            format!("lend + copy back {name}"),
            "copy",
            back_ms
        );
    }
    Ok(())
}
