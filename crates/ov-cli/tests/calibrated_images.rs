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
        ov_calib_studio::Decider::Person,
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

/// A preview of a measurement through a calibration is the measurement: the
/// same value, unit and uncertainty as a run with the same change, never one
/// taken from a smaller picture, and never the workflow's result.
#[test]
fn a_calibrated_measurement_is_previewed_as_it_is_measured() {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_calib::CalibrationExtension).unwrap();
    let registry = Arc::new(registry);
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/calibration/thick_part.ovflow.json");
    let mut session = Session::new(Arc::clone(&registry));
    session.open(&file).unwrap();
    let measured = |outputs: &std::collections::BTreeMap<ov_core::NodeId, Vec<_>>, of: &str| {
        let all: &Vec<ov_session::OutputView> = &outputs[&ov_core::NodeId::new(of).unwrap()];
        all.iter()
            .map(|o| (o.port.clone(), serde_json::to_value(&o.value).unwrap()))
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let before = session.run().unwrap();
    // The plane of the table instead of the top of the part: 10.6 for 10 mm.
    let change = ov_session::EditCommand::SetBinding {
        node: ov_core::NodeId::new("height").unwrap(),
        port: ov_core::PortId::new("number").unwrap(),
        binding: Some(ov_engine::Binding::Const(
            serde_json::from_value(0.0.into()).unwrap(),
        )),
    };
    for of in ["hole_a", "width", "parallel"] {
        let request = |level| ov_session::PreviewRequest {
            node: Some(ov_core::NodeId::new(of).unwrap()),
            changes: vec![change.clone()],
            ..ov_session::PreviewRequest::new(session.revision(), level)
        };
        let exact = request(ov_session::PreviewLevel::Exact);
        let approximate = request(ov_session::PreviewLevel::Approximate);
        let seen = session.preview(&exact).unwrap();
        assert!(seen.reduction.is_none() && seen.temporary && !seen.authoritative);
        let refused = session.preview(&approximate).unwrap_err();
        assert_eq!(
            ov_session::ErrorView::from(&refused).diagnostics[0]
                .code
                .to_string(),
            "preview-not-approximable"
        );
        let mut other = Session::new(Arc::clone(&registry));
        other.open(&file).unwrap();
        other.apply(change.clone()).unwrap();
        let run = other.run().unwrap();
        let shown = measured(&seen.node_outputs, of);
        assert_eq!(shown, measured(&run.node_outputs, of), "{of}");
        assert_ne!(shown, measured(&before.node_outputs, of), "{of}");
    }
}
