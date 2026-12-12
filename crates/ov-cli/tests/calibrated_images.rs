//! An image of a workflow that loads a calibration is measured through it,
//! as the viewer and agents do (`Session::measure_image`). The truth is the
//! simulated board's spacing.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use ov_calib_studio::scenes::{SceneSet, write_scenes};
use ov_calib_studio::{About, Studio, StudioCommand, Task};
use ov_core::{CancellationToken, Registry};
use ov_session::{MeasureShape, OutputRef, Session};

#[test]
fn an_image_is_measured_through_the_calibration_its_workflow_loads() {
    let dir = std::env::temp_dir().join(format!("ov-calibrated-images-{}", std::process::id()));
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_calib::CalibrationExtension).unwrap();
    let registry = Arc::new(registry);
    let cancel = CancellationToken::new();
    write_scenes(&registry, &dir, SceneSet::Plane, [640, 480], 0.005, &cancel).unwrap();
    let mut studio = Studio::new(Arc::clone(&registry));
    let path = dir.join("board.ovtarget.json");
    studio
        .apply_all(&[StudioCommand::LoadTarget { path }], 0, false)
        .unwrap();
    let images = vec![dir.join("plane.png")];
    let add = Task::AddViews {
        images,
        validation: false,
    };
    studio.run(add, &cancel).unwrap();
    studio.run(Task::Estimate, &cancel).unwrap();
    let file = dir.join("plane.ovcalib.json");
    studio
        .save_calibration(&file, &About::default(), ov_engine::Overwrite::Refuse)
        .unwrap();
    let view = studio.view();
    let seen = &view.views[0];
    let at = |id: i64| {
        let i = seen.features.iter().position(|f| *f == id).unwrap();
        seen.positions[i]
    };

    let workflow = dir.join("measure.ovflow.json");
    std::fs::write(
        &workflow,
        r#"{ "format": "openvision.workflow", "format_version": 3, "name": "Look",
             "inputs": {}, "outputs": {},
             "nodes": {
               "image": { "type": "std.image.load", "type_version": 1, "inputs": { "path": { "const": "plane.png" } } },
               "bench": { "type": "calib.calibration.load", "type_version": 1, "inputs": { "path": { "const": "plane.ovcalib.json" } } } } }"#,
    )
    .unwrap();
    let mut session = Session::new(Arc::clone(&registry));
    session.open(&workflow).unwrap();
    let run = session.run().unwrap();
    let image = run
        .node_outputs
        .values()
        .flatten()
        .find_map(|o| o.image.as_ref())
        .unwrap()
        .handle;
    let query = session.image_calibration(image).unwrap();
    let [through] = &query.mappings[..] else {
        panic!("one calibration: {:?}", query.mappings);
    };
    assert_eq!(
        (
            through.node.as_str(),
            through.unit.as_str(),
            &through.problem
        ),
        ("bench", "mm", &None)
    );
    let through = OutputRef {
        node: through.node.clone(),
        port: through.port.clone(),
    };
    // The top row of the 9 × 7 corners, 8 mm apart.
    let top = MeasureShape::Segment {
        from: at(0),
        to: at(8),
    };
    let m = session
        .measure_image(image, &top, None, Some(&through))
        .unwrap();
    let length = m.values[0].physical.unwrap();
    assert!((length - 64.0).abs() < 0.03, "{length}");
    // Without it there are pixels only.
    let m = session.measure_image(image, &top, None, None).unwrap();
    assert_eq!(m.values[0].physical, None);

    // Withdrawn since: the workflow fails and nothing is offered.
    ov_calib_studio::mark_calibration(
        &ov_calib_studio::Runner::new(Arc::clone(&registry), &dir),
        &file,
        "invalidated",
        "dropped",
    )
    .unwrap();
    let run = session.run().unwrap();
    let image = run
        .node_outputs
        .values()
        .flatten()
        .find_map(|o| o.image.as_ref())
        .unwrap()
        .handle;
    assert!(
        session
            .image_calibration(image)
            .unwrap()
            .mappings
            .is_empty()
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
