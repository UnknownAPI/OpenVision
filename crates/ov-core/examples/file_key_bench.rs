//! How long it takes to recognise a file by what it holds.
//!
//!     cargo run --release -p ov-core --example file_key_bench -- file...
fn main() {
    for name in std::env::args().skip(1) {
        let path = std::path::Path::new(&name);
        let bytes = std::fs::metadata(path).map_or(0, |m| m.len());
        let mut times: Vec<f64> = (0..21)
            .map(|_| {
                let start = std::time::Instant::now();
                std::hint::black_box(ov_core::file_key(path));
                start.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        times.sort_by(f64::total_cmp);
        println!("{name}: {:.1} MB, {:.2} ms", bytes as f64 / 1e6, times[10]);
    }
}
