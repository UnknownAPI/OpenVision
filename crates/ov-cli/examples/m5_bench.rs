//! The Milestone 5 measurements of `docs/specifications/m5-vision-studio.md`
//! §26 that the backend can take: histograms and profiles, dataset
//! thumbnails (file read included), placing overlays of 10 to 10 000
//! primitives and the bytes they cost to send, the overhead of running under
//! the debugger, what a batch adds per sample over single runs, and raster
//! overlays (colour mapping, rendering into an image, the bytes of the
//! coloured preview, reading values) and linking views. Records
//! go to `docs/benchmark-results.md`.
//!
//! ```sh
//! cargo run --release -p ov-cli --example m5_bench
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ov_core::{
    CancellationToken, Image, InterfaceId, Overlay, PixelFormat, Placement, Registry, Shape,
};
use ov_session::{BatchRequest, Dataset, PixelRect, RunRequest, Session};

fn registry() -> Arc<Registry> {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_ext_example::ExampleExtension).unwrap();
    registry
        .load(&ov_ext_example::ExampleSpatialExtension)
        .unwrap();
    Arc::new(registry)
}

fn median(repetitions: usize, mut work: impl FnMut()) -> Duration {
    for _ in 0..(repetitions / 10).max(1) {
        work();
    }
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
    let nanos = duration.as_nanos() as f64;
    if nanos < 1_000_000.0 {
        format!("{:.1} µs", nanos / 1e3)
    } else {
        format!("{:.2} ms", nanos / 1e6)
    }
}

fn image(width: u32, height: u32, format: PixelFormat) -> Image {
    let channels = format.bytes_per_pixel();
    let data: Vec<u8> = (0..width as usize * height as usize * channels)
        .map(|i| (i * 31 % 251) as u8)
        .collect();
    Image::from_vec(width, height, format, data).unwrap()
}

fn pgm(path: &Path, width: u32, height: u32) {
    let mut bytes = format!("P5\n{width} {height}\n255\n").into_bytes();
    bytes.extend((0..width as usize * height as usize).map(|i| (i * 31 % 251) as u8));
    std::fs::write(path, bytes).unwrap();
}

fn main() {
    let sizes = [(1920u32, 1200u32), (6000, 4000)];

    println!("### Histograms and profiles\n");
    println!("| Image | Format | Histogram, whole | Histogram, 256×256 | Profile, 1000 px |");
    println!("| --- | --- | ---: | ---: | ---: |");
    for (w, h) in sizes {
        for format in [PixelFormat::Gray8, PixelFormat::Rgb8] {
            let img = image(w, h, format);
            let whole = median(11, || {
                ov_session::histogram(&img, None).unwrap();
            });
            let rect = PixelRect {
                x: 100,
                y: 100,
                width: 256,
                height: 256,
            };
            let part = median(101, || {
                ov_session::histogram(&img, Some(rect)).unwrap();
            });
            let line = median(101, || {
                ov_session::profile(&img, [0.5, 10.5], [1000.5, 10.5]).unwrap();
            });
            println!(
                "| {w}×{h} | {format:?} | {} | {} | {} |",
                show(whole),
                show(part),
                show(line)
            );
        }
    }

    println!("\n### Dataset thumbnails (256 px, reading and decoding the PGM file included)\n");
    println!("| Image | File | Thumbnail |");
    println!("| --- | ---: | ---: |");
    let scratch = std::env::temp_dir().join("ov-m5-bench");
    std::fs::create_dir_all(&scratch).unwrap();
    let read = |path: &Path| ov_std::read_image(path).map_err(|e| e.to_string());
    for (w, h) in sizes {
        let path = scratch.join(format!("{w}x{h}.pgm"));
        pgm(&path, w, h);
        let size = std::fs::metadata(&path).unwrap().len();
        let time = median(11, || {
            ov_session::thumbnail(&path, ov_session::MAX_THUMBNAIL, &read).unwrap();
        });
        println!(
            "| {w}×{h} Gray8 | {:.1} MiB | {} |",
            size as f64 / 1048576.0,
            show(time)
        );
    }

    println!("\n### Overlays: placing into another frame and the bytes sent\n");
    println!("| Primitives | Place (`place_overlays`) | Serialize | JSON bytes |");
    println!("| ---: | ---: | ---: | ---: |");
    let placement = Placement {
        from: "part".into(),
        to: "image".into(),
        x: 12.0,
        y: -4.0,
        angle: 0.3,
        scale: 1.0,
        source: None,
    };
    for n in [10usize, 100, 1_000, 10_000] {
        let shapes = (0..n)
            .map(|i| {
                let (x, y) = ((i % 100) as f64 * 7.0, (i / 100) as f64 * 7.0);
                Shape::Polyline {
                    points: vec![[x, y], [x + 5.0, y], [x + 5.0, y + 5.0], [x, y + 5.0]],
                    closed: true,
                }
            })
            .collect();
        let overlays = vec![Overlay {
            frame: "part".into(),
            shapes,
            handles: Vec::new(),
            style: None,
            rasters: Vec::new(),
        }];
        let place = median(31, || {
            ov_session::place_overlays(&overlays, &placement).unwrap();
        });
        let mut bytes = 0;
        let serialize = median(31, || {
            bytes = serde_json::to_string(&overlays).unwrap().len()
        });
        println!(
            "| {n} | {} | {} | {:.1} KiB |",
            show(place),
            show(serialize),
            bytes as f64 / 1024.0
        );
    }

    // The demonstration: one run, under the debugger without breakpoints,
    // and a batch over its nine-sample dataset.
    let example = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/vision-studio");
    let mut session = Session::new(registry());
    session
        .open(&example.join("part_check.ovflow.json"))
        .unwrap();
    let nominal: ov_core::Literal = serde_json::from_value(serde_json::json!(
        example.join("nominal.pgm").to_string_lossy()
    ))
    .unwrap();
    let inputs = BTreeMap::from([(InterfaceId::new("image_path").unwrap(), nominal)]);
    let mut run = |debug: bool| {
        let request = RunRequest {
            inputs: inputs.clone(),
            debug: debug.then(|| ov_engine::DebugControl::new([], false)),
            ..RunRequest::default()
        };
        let outcome = session.begin_run_with(&request).unwrap().execute();
        session.finish_run(outcome).unwrap();
    };
    let plain = median(2001, || run(false));
    let debugged = median(2001, || run(true));
    println!("\n### Debugger overhead (`part_check`, nominal part, session run and result)\n");
    println!("| Run | Median |");
    println!("| --- | ---: |");
    println!("| without debugger | {} |", show(plain));
    println!(
        "| with `DebugControl`, no breakpoints | {} |",
        show(debugged)
    );

    let dataset_path = example.join("parts.ovdata.json");
    let dataset = Dataset::load(&dataset_path).unwrap();
    let request = BatchRequest {
        input: InterfaceId::new("image_path").unwrap(),
        verdict: Some(InterfaceId::new("pass").unwrap()),
        outcome: None,
        samples: Vec::new(),
        inputs: Default::default(),
        variables: Default::default(),
    };
    let folder = ov_session::dataset_folder(&dataset_path);
    let samples = dataset.samples.len();
    let batch = median(51, || {
        session
            .begin_batch(&dataset, &folder, &request, ov_engine::Budget::default())
            .unwrap()
            .execute(&CancellationToken::new(), |_| {});
    });
    let mut singles = Duration::ZERO;
    for sample in &dataset.samples {
        let path: ov_core::Literal = serde_json::from_value(serde_json::json!(
            ov_session::Dataset::resolve(&folder, sample).to_string_lossy()
        ))
        .unwrap();
        let inputs = BTreeMap::from([(InterfaceId::new("image_path").unwrap(), path)]);
        singles += median(101, || {
            let request = RunRequest {
                inputs: inputs.clone(),
                ..RunRequest::default()
            };
            let outcome = session.begin_run_with(&request).unwrap().execute();
            let _ = session.finish_run(outcome);
        });
    }
    println!("\n### Batch overhead (`parts.ovdata.json`, {samples} samples, in process)\n");
    println!("| | Median |");
    println!("| --- | ---: |");
    println!(
        "| whole batch (`begin_batch` + `execute`) | {} |",
        show(batch)
    );
    println!(
        "| per sample in the batch | {} |",
        show(batch / samples as u32)
    );
    println!(
        "| sum of single runs of the same samples (medians) | {} |",
        show(singles)
    );
    let _ = std::fs::remove_dir_all(&scratch);
    rasters();
}

/// A field of floats rising along x, a mask with a centred block.
fn field(width: u32, height: u32) -> Image {
    let data: Vec<u8> = (0..height)
        .flat_map(|_| (0..width).flat_map(move |x| (x as f32 / width as f32).to_le_bytes()))
        .collect();
    Image::from_vec(width, height, PixelFormat::Gray32F, data).unwrap()
}

fn mask(width: u32, height: u32) -> Image {
    let data: Vec<u8> = (0..height)
        .flat_map(|y| {
            (0..width).map(move |x| {
                let inside =
                    x > width / 4 && x < 3 * width / 4 && y > height / 4 && y < 3 * height / 4;
                if inside { 255 } else { 0 }
            })
        })
        .collect();
    Image::from_vec(width, height, PixelFormat::Gray8, data).unwrap()
}

fn rasters() {
    use ov_core::raster::{ColorMap, RasterKind, RasterOverlay};
    println!(
        "
### Raster overlays
"
    );
    println!(
        "| Image | Colour a mask | Colour a heat-map field | Render a mask into the image | Coloured preview, 2048 px (bytes) | Read one value |"
    );
    println!("| --- | ---: | ---: | ---: | ---: | ---: |");
    for (width, height) in [(640, 480), (1920, 1200), (4096, 3000), (6000, 4000)] {
        let reps = if width > 2000 { 11 } else { 51 };
        let m = RasterOverlay::new(
            mask(width, height),
            RasterKind::Mask,
            ColorMap::Single {
                color: [255, 48, 48, 255],
            },
        );
        let f = RasterOverlay::new(field(width, height), RasterKind::Field, ColorMap::heat());
        let colour_mask = median(reps, || {
            m.colorize().unwrap();
        });
        let colour_field = median(reps, || {
            f.colorize().unwrap();
        });
        let base = image(width, height, PixelFormat::Gray8);
        let mut overlay = Overlay::new("image");
        overlay.rasters.push(m.clone());
        let render = median(reps, || {
            ov_core::render::render_overlays(
                &base,
                std::slice::from_ref(&overlay),
                [255, 0, 0, 255],
            )
            .unwrap();
        });
        let coloured = f.colorize().unwrap();
        let mut bytes = 0;
        let preview = median(reps, || {
            bytes = ov_session::encode_preview(&coloured, 2048).len();
        });
        let values = field(width, height);
        let read = median(2001, || {
            ov_session::sample_values(&values, width / 2, height / 2).unwrap();
        });
        println!(
            "| {width}×{height} | {} | {} | {} | {} ({:.1} MiB) | {} |",
            show(colour_mask),
            show(colour_field),
            show(render),
            show(preview),
            bytes as f64 / (1024.0 * 1024.0),
            show(read)
        );
    }

    // Linking two views: the relation of an image and a half-resolution copy.
    let mut store = ov_session::ImageStore::default();
    let original = image(4096, 3000, PixelFormat::Gray8);
    let half = image(2048, 1500, PixelFormat::Gray8)
        .derived_from(&original)
        .with_spatial(
            original
                .spatial()
                .resampled(&ov_core::Affine2::scaling(2.0, 2.0)),
        );
    let a = store.insert(original);
    let b = store.insert(half);
    let relate = median(2001, || {
        ov_session::relate(&a, &b);
    });
    println!(
        "
| Linking views | Median |
| --- | ---: |
| `relate` (same acquisition, half resolution) | {} |",
        show(relate)
    );

    // The example workflow end to end, warm: 15 nodes, three rasters stored.
    let mut session = Session::new(registry());
    let example = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/raster-overlays/raster_overlays.ovflow.json");
    session.open(&example).unwrap();
    let run = median(51, || {
        let outcome = session
            .begin_run_with(&RunRequest::default())
            .unwrap()
            .execute();
        let _ = session.finish_run(outcome);
    });
    println!(
        "| `raster_overlays` example run, warm (160×120, rasters stored) | {} |",
        show(run)
    );
}
