//! Raster overlays through the public session API (ADR 0033): stored with
//! the run as binary images, described in JSON by handles only, read back
//! as exact values, released with the run.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;

use ov_core::{NodeId, PixelFormat, RasterKind, Registry};
use ov_session::{ImageHandle, Session};

fn session() -> Session {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    Session::new(Arc::new(registry))
}

fn example() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("examples")
        .join("raster-overlays")
        .join("raster_overlays.ovflow.json")
}

fn rasters(run: &ov_session::RunView, node: &str) -> Vec<ov_core::RasterOverlay> {
    run.node_outputs[&NodeId::new(node).unwrap()]
        .iter()
        .flat_map(|o| o.overlays.iter().flat_map(|o| o.rasters.clone()))
        .collect()
}

#[test]
fn raster_overlays_are_stored_as_images_and_described_by_handles() {
    let mut s = session();
    s.open(&example()).unwrap();
    let run = s.run().unwrap();

    let mask = rasters(&run, "mask_overlay");
    assert_eq!(mask.len(), 1);
    let mask = &mask[0];
    assert_eq!(mask.kind, RasterKind::Mask);
    assert!(mask.problem.is_none(), "{:?}", mask.problem);
    // The pixels are not in the description: only handles.
    assert!(mask.image.is_none());
    let json = serde_json::to_string(&run).unwrap();
    assert!(json.len() < 200_000, "run view is {} bytes", json.len());
    let values = s.image(ImageHandle(mask.values.unwrap())).unwrap();
    let display = s.image(ImageHandle(mask.display.unwrap())).unwrap();
    assert_eq!(values.format(), PixelFormat::Gray8);
    assert_eq!(display.format(), PixelFormat::Rgba8);
    assert_eq!((display.width(), display.height()), (160, 120));

    // Exact values at the pointer: the mask holds 0 or 255.
    let probe = (0..160u32)
        .flat_map(|x| (0..120u32).map(move |y| (x, y)))
        .find(|&(x, y)| values.row(y as usize)[x as usize] == 255)
        .unwrap();
    let sampled = s
        .sample_values(ImageHandle(mask.values.unwrap()), probe.0, probe.1)
        .unwrap()
        .unwrap();
    assert_eq!(sampled, vec![255.0]);
    assert!(
        s.sample_values(ImageHandle(mask.values.unwrap()), 999, 0)
            .unwrap()
            .is_none()
    );

    // A mask computed at half resolution keeps its mapping: two image
    // pixels per raster pixel.
    let half = &rasters(&run, "half_overlay")[0];
    assert_eq!((half.width, half.height), (80, 60));
    assert_eq!(half.to_frame.a, 2.0);
    // Moved into the part frame: shifted, still the same pixels.
    let moved = &run.node_outputs[&NodeId::new("in_part").unwrap()][0].overlays[0];
    assert_eq!(moved.frame, "part");
    assert_eq!(moved.rasters[0].to_frame.tx, -80.0);

    // The heat map of the image keeps its values; categories keep classes.
    assert_eq!(rasters(&run, "heat")[0].kind, RasterKind::Field);
    assert_eq!(rasters(&run, "regions")[0].kind, RasterKind::Categories);

    // The next run releases the previous run's rasters: a stale handle is
    // refused, never answered with another run's pixels.
    let old = mask.values.unwrap();
    let again = s.run().unwrap();
    assert!(s.image(ImageHandle(old)).is_err());
    let fresh = &rasters(&again, "mask_overlay")[0];
    assert_ne!(fresh.values.unwrap(), old);
}

#[test]
fn a_run_keeps_a_bounded_number_of_raster_overlays_and_lists_the_rest() {
    // The example with one more node drawing the mask 40 times.
    let dir = std::env::temp_dir().join(format!("ov-raster-limit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = example();
    std::fs::copy(source.with_file_name("part.pgm"), dir.join("part.pgm")).unwrap();
    let mut workflow: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&source).unwrap()).unwrap();
    let many = vec!["$mask_overlay.drawing"; 40].join(", ");
    workflow["nodes"]["many"] = serde_json::json!({
        "type": "std.draw.merge",
        "type_version": 1,
        "inputs": { "values": { "expression": format!("[{many}]") } }
    });
    let path = dir.join("limit.ovflow.json");
    std::fs::write(&path, serde_json::to_string(&workflow).unwrap()).unwrap();

    let mut s = session();
    s.open(&path).unwrap();
    let run = s.run().unwrap();
    let all: Vec<_> = run
        .node_outputs
        .values()
        .flatten()
        .flat_map(|o| o.overlays.iter().flat_map(|o| o.rasters.iter()))
        .collect();
    let stored = all.iter().filter(|r| r.values.is_some()).count();
    let refused: Vec<_> = all.iter().filter_map(|r| r.problem.as_deref()).collect();
    assert_eq!(stored, ov_session::MAX_RASTER_OVERLAYS);
    assert!(!refused.is_empty());
    assert!(
        refused
            .iter()
            .all(|p| p.starts_with("raster-overlay-limit"))
    );
    // Every raster is listed, stored or not: none is dropped silently.
    assert_eq!(stored + refused.len(), all.len());
    std::fs::remove_dir_all(&dir).ok();
}
