//! What showing an image costs on the backend side, for
//! `docs/benchmark-results.md` (Milestone 5 viewer work).
//!
//! ```sh
//! cargo run --release -p ov-cli --example viewer_bench
//! ```
//!
//! Prints one Markdown table: for each image size and pixel format, the
//! median time to encode the preview the desktop fetches when an image is
//! shown (`ov_session::encode_preview` at its default limit of 4096 pixels
//! and at 1024), and the bytes that cross to the web view. The time the web
//! view needs to receive, decode and draw those bytes is measured in the
//! desktop end-to-end scenario, not here.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::time::{Duration, Instant};

use ov_core::{Image, PixelFormat};
use ov_session::{DEFAULT_MAX_PREVIEW_DIMENSION, encode_preview};

const SIZES: [(u32, u32); 4] = [(1920, 1200), (4096, 3000), (6000, 4000), (8192, 8192)];

fn median(repetitions: usize, mut work: impl FnMut()) -> Duration {
    work();
    let mut samples: Vec<Duration> = (0..repetitions)
        .map(|_| {
            let started = Instant::now();
            work();
            started.elapsed()
        })
        .collect();
    samples.sort();
    samples[samples.len() / 2]
}

fn show(duration: Duration) -> String {
    format!("{:.1} ms", duration.as_secs_f64() * 1e3)
}

fn mib(bytes: usize) -> String {
    format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
}

fn image(width: u32, height: u32, format: PixelFormat) -> Image {
    let channels = format.bytes_per_pixel();
    let data: Vec<u8> = (0..width as usize * height as usize * channels)
        .map(|i| (i * 31 % 251) as u8)
        .collect();
    Image::from_vec(width, height, format, data).unwrap()
}

fn main() {
    println!(
        "| Image | Format | Source | Preview (max 4096) | Bytes | Preview (max 1024) | Bytes |"
    );
    println!("| --- | --- | ---: | ---: | ---: | ---: | ---: |");
    for (width, height) in SIZES {
        for format in [PixelFormat::Gray8, PixelFormat::Rgb8] {
            let source = image(width, height, format);
            let repetitions = if width * height > 20_000_000 { 5 } else { 15 };
            let full = encode_preview(&source, DEFAULT_MAX_PREVIEW_DIMENSION).len();
            let t_full = median(repetitions, || {
                std::hint::black_box(encode_preview(&source, DEFAULT_MAX_PREVIEW_DIMENSION));
            });
            let small = encode_preview(&source, 1024).len();
            let t_small = median(repetitions, || {
                std::hint::black_box(encode_preview(&source, 1024));
            });
            println!(
                "| {width}×{height} | {format:?} | {} | {} | {} | {} | {} |",
                mib(source.width() as usize * source.height() as usize * format.bytes_per_pixel()),
                show(t_full),
                mib(full),
                show(t_small),
                mib(small),
            );
        }
    }
}
