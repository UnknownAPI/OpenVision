//! Diagnostic plots through the session (ADR 0043): outputs list their
//! plots, each is computed when asked for from the run's own value, bounded
//! for display, and released with the run.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::Arc;

use ov_core::{MarkerState, NodeId, PortId, Registry};
use ov_session::{ErrorView, Session, SessionError};

fn session() -> Session {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    Session::new(Arc::new(registry))
}

fn code(error: &SessionError) -> String {
    ErrorView::from(error)
        .diagnostics
        .first()
        .map(|d| d.code.to_owned())
        .unwrap_or_default()
}

#[test]
fn the_profiles_of_a_find_tool_are_plotted_one_caliper_at_a_time() {
    let dir = std::env::temp_dir().join(format!("ov-session-plots-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let example =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/precision-measurement");
    for file in ["precision_measurement.ovflow.json", "burr.pgm"] {
        std::fs::copy(example.join(file), dir.join(file)).unwrap();
    }
    std::fs::copy(example.join("burr.pgm"), dir.join("nominal.pgm")).unwrap();
    let (hole, profiles) = (
        NodeId::new("hole").unwrap(),
        PortId::new("profiles").unwrap(),
    );

    let mut s = session();
    s.open(&dir.join("precision_measurement.ovflow.json"))
        .unwrap();
    let error = s.output_plot(hole.as_str(), &profiles, 0).unwrap_err();
    assert_eq!(code(&error), "plot-unavailable");

    let run = s.run().unwrap();
    let view = run.node_outputs[&hole]
        .iter()
        .find(|o| o.port == profiles)
        .unwrap();
    // One plot per caliper, named by its place in the list.
    assert_eq!(view.plots.len(), 32);
    assert_eq!(view.plots[5].label, "item 5");
    // Outputs without plots list none.
    let circle = run.node_outputs[&hole]
        .iter()
        .find(|o| o.port.as_str() == "circle")
        .unwrap();
    assert!(circle.plots.is_empty());

    let plot = s.output_plot(hole.as_str(), &profiles, 5).unwrap();
    assert_eq!(plot.series.len(), 4);
    assert!(plot.series.iter().all(|s| s.decimated_from.is_none()));
    // The hole's edge (dark to light, searching outward) is accepted near
    // the middle of the 16 px caliper, where it was expected.
    let accepted: Vec<_> = plot
        .markers
        .iter()
        .filter(|m| m.state == MarkerState::Accepted)
        .collect();
    assert_eq!(accepted.len(), 1, "{:?}", plot.markers);
    assert!((accepted[0].x - 8.0).abs() < 1.0, "{}", accepted[0].x);
    assert!(
        plot.markers
            .iter()
            .any(|m| m.state == MarkerState::Expected)
    );
    let along = plot.along.as_ref().unwrap();
    assert_eq!(along.frame, "image");
    let error = s.output_plot(hole.as_str(), &profiles, 32).unwrap_err();
    assert_eq!(code(&error), "plot-unavailable");

    // A new document releases them.
    s.open(&dir.join("precision_measurement.ovflow.json"))
        .unwrap();
    assert!(s.output_plot(hole.as_str(), &profiles, 5).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
