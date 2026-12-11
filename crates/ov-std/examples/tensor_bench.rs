//! Tensor conversion and operation costs, for `docs/benchmark-results.md`
//! (M6.5-A, criterion 25): RGB images of 640 × 480, 1920 × 1200 and
//! 4096 × 3000 through the usual preprocessing steps, each timed on its
//! own, plus the memory each result holds.
//!
//! ```sh
//! cargo run --release -p ov-std --example tensor_bench
//! ```
//!
//! Every figure is the median of the repetitions after one unmeasured run.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::time::{Duration, Instant};

use ov_core::tensor::{HostData, Tensor};
use ov_core::{CancellationToken, Image, PixelFormat};
use ov_std::tensor::{image_from_tensor, tensor_from_image};
use ov_std::tensor_kernels::{self as k, BinaryOp, Reduction};

fn median<T>(repetitions: usize, mut work: impl FnMut() -> T) -> (Duration, T) {
    let mut last = work();
    let mut samples = Vec::with_capacity(repetitions);
    for _ in 0..repetitions {
        let started = Instant::now();
        last = work();
        samples.push(started.elapsed());
    }
    samples.sort();
    (samples[samples.len() / 2], last)
}

fn ms(d: Duration) -> String {
    format!("{:.2} ms", d.as_secs_f64() * 1e3)
}

fn mib(bytes: u64) -> String {
    format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
}

fn main() {
    let cancel = CancellationToken::new();
    println!("| Image | Step | Time | Result | Result memory |");
    println!("| --- | --- | ---: | --- | ---: |");
    for (w, h, reps) in [(640u32, 480u32, 21), (1920, 1200, 11), (4096, 3000, 5)] {
        let data: Vec<u8> = (0..w as usize * h as usize * 3)
            .map(|i| (i * 7 % 251) as u8)
            .collect();
        let image = Image::from_vec(w, h, PixelFormat::Rgb8, data).unwrap();
        let size = format!("{w}×{h}");
        let row = |step: &str, d: Duration, t: &Tensor| {
            println!(
                "| {size} | {step} | {} | {} {:?} | {} |",
                ms(d),
                t.element(),
                t.shape(),
                mib(t.byte_len())
            );
        };
        let (d, hwc) = median(reps, || tensor_from_image(&image, false, false).unwrap());
        row("image → tensor, HWC (one copy)", d, &hwc);
        let (d, chw) = median(reps, || tensor_from_image(&image, true, true).unwrap());
        row("image → tensor, NCHW (copy and transpose)", d, &chw);
        let (d, f) = median(reps, || {
            k::cast(&chw, ov_core::ElementType::F32, false, &cancel).unwrap()
        });
        row("cast u8 → f32 (contiguous fast path)", d, &f);
        let strided = hwc.permute(&[2, 0, 1]).unwrap();
        let (d, _) = median(reps, || {
            k::cast(&strided, ov_core::ElementType::F32, false, &cancel).unwrap()
        });
        row("cast u8 → f32 of a permuted view (general path)", d, &f);
        let (d, unit) = median(reps, || {
            k::map_float("scale", &f, &cancel, |x| x * (1.0 / 255.0), |x| x / 255.0).unwrap()
        });
        row("scale and offset (× 1/255)", d, &unit);
        let mean =
            Tensor::from_host(&[1, 3, 1, 1], HostData::from(vec![0.485f32, 0.456, 0.406])).unwrap();
        let std =
            Tensor::from_host(&[1, 3, 1, 1], HostData::from(vec![0.229f32, 0.224, 0.225])).unwrap();
        let (d, norm) = median(reps, || {
            let centred = k::binary(BinaryOp::Subtract, &unit, &mean, &cancel).unwrap();
            k::binary(BinaryOp::Divide, &centred, &std, &cancel).unwrap()
        });
        row("normalise per channel (two broadcast passes)", d, &norm);
        let (d, means) = median(reps, || {
            k::reduce(&norm, Reduction::Mean, &[0, 2, 3], false, &cancel).unwrap()
        });
        row("mean per channel (reduce 3 axes)", d, &means);
        let (d, contiguous) = median(reps, || strided.contiguous().unwrap());
        row("permuted view → contiguous copy", d, &contiguous);
        let (d, npy) = median(reps, || norm.to_npy().unwrap());
        println!(
            "| {size} | f32 tensor → .npy bytes | {} | {} bytes | {} |",
            ms(d),
            npy.len(),
            mib(npy.len() as u64)
        );
        let (d, back) = median(reps, || Tensor::from_npy(&npy).unwrap());
        row(".npy bytes → tensor", d, &back);
        let (d, img) = median(reps, || image_from_tensor(&hwc, false).unwrap());
        println!(
            "| {size} | HWC u8 tensor → image | {} | {}×{} rgb8 | {} |",
            ms(d),
            img.width(),
            img.height(),
            mib(u64::from(img.width()) * u64::from(img.height()) * 3)
        );
    }
    // Inference-sized outputs.
    let logits = Tensor::from_host(
        &[32, 1000],
        HostData::from(
            (0..32_000)
                .map(|i| (i % 97) as f32 * 0.1)
                .collect::<Vec<_>>(),
        ),
    )
    .unwrap();
    let (d, sm) = median(21, || k::softmax(&logits, -1).unwrap());
    println!(
        "| logits [32, 1000] | softmax over 1000 classes | {} | {} {:?} | {} |",
        ms(d),
        sm.element(),
        sm.shape(),
        mib(sm.byte_len())
    );
    let (d, (top, _)) = median(21, || k::top_k(&logits, -1, 5, true).unwrap());
    println!(
        "| logits [32, 1000] | top 5 per row | {} | {} {:?} | {} |",
        ms(d),
        top.element(),
        top.shape(),
        mib(top.byte_len())
    );
    let (d, am) = median(21, || k::arg_extreme(&logits, -1, true, false).unwrap());
    println!(
        "| logits [32, 1000] | argmax per row | {} | {} {:?} | {} |",
        ms(d),
        am.element(),
        am.shape(),
        mib(am.byte_len())
    );
}
