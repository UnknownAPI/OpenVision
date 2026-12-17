//! A calibration method contributed by an extension that knows `ov-core`
//! only (criterion 91 of Milestone 7): the headless studio finds its target,
//! its detector and its estimator by what they take and give, calibrates
//! with them, and a workflow measures with its measurement, judged by the
//! built-in conformance node. The pictures are drawn here, so that the
//! truth is exact.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::Arc;

use ov_calib_studio::{
    About, MeasureRequest, MethodChoice, MethodKind, Runner, Studio, StudioCommand, Task,
    measure_on, save_png,
};
use ov_core::{CancellationToken, Image, Literal, PixelFormat, Registry};
use ov_ext_example::calibration::discs;
use ov_session::Session;

const SIZE: [u32; 2] = [640, 480];
/// Pixels per millimetre, turn and shift of the simulated camera.
const SCALE: f64 = 10.0;
const TURN: f64 = 0.2;
const SHIFT: [f64; 2] = [130.0, 70.0];

fn registry() -> Arc<Registry> {
    let mut r = Registry::with_core().unwrap();
    r.load(&ov_std::StdExtension).unwrap();
    r.load(&ov_calib::CalibrationExtension).unwrap();
    r.load(&ov_ext_example::ExampleCalibrationExtension)
        .unwrap();
    Arc::new(r)
}

fn see(p: [f64; 2]) -> [f64; 2] {
    let (s, c) = TURN.sin_cos();
    [
        SCALE * (c * p[0] - s * p[1]) + SHIFT[0],
        SCALE * (s * p[0] + c * p[1]) + SHIFT[1],
    ]
}

/// Dark discs on a light ground, 8 × 8 samples per pixel.
fn draw(list: &[([f64; 2], f64)]) -> Image {
    let mut data = Vec::new();
    for y in 0..SIZE[1] {
        for x in 0..SIZE[0] {
            let mut dark = 0;
            for k in 0..64 {
                let p = [
                    f64::from(x) + (f64::from(k % 8) + 0.5) / 8.0,
                    f64::from(y) + (f64::from(k / 8) + 0.5) / 8.0,
                ];
                let inside = |(c, d): &([f64; 2], f64)| {
                    let c = see(*c);
                    (p[0] - c[0]).hypot(p[1] - c[1]) < 0.5 * d * SCALE
                };
                dark += i32::from(list.iter().any(inside));
            }
            data.push((230 - 200 * dark / 64) as u8);
        }
    }
    Image::from_vec(SIZE[0], SIZE[1], PixelFormat::Gray8, data).unwrap()
}

fn mm(v: f64) -> Literal {
    Literal::Map(
        [
            ("value".to_owned(), Literal::Float(v)),
            ("unit".to_owned(), Literal::String("mm".into())),
        ]
        .into(),
    )
}

#[test]
fn a_method_of_an_extension_calibrates_and_measures_like_a_built_in_one() {
    let dir = std::env::temp_dir().join(format!("ov-calib-extension-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let registry = registry();
    let cancel = CancellationToken::new();
    let picture = dir.join("discs.png");
    save_png(&draw(&discs(36.0, 24.0, 2.0)), &picture).unwrap();

    let mut studio = Studio::new(Arc::clone(&registry));
    for (kind, node) in [
        (MethodKind::Target, "example.target.size_coded_discs"),
        (MethodKind::Detector, "example.target.find_discs"),
        (MethodKind::Estimator, "example.calibration.median_scale"),
    ] {
        assert!(
            studio
                .methods()
                .iter()
                .any(|m| m.kind == kind && m.node == node),
            "{node}"
        );
    }
    let method = |node: &str, inputs: &[(&str, Literal)]| MethodChoice {
        node: node.into(),
        inputs: inputs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect::<BTreeMap<_, _>>(),
        ..MethodChoice::default()
    };
    let commands = [
        StudioCommand::MakeTarget {
            method: method(
                "example.target.size_coded_discs",
                &[
                    ("width", mm(36.0)),
                    ("height", mm(24.0)),
                    ("smallest", mm(2.0)),
                ],
            ),
        },
        StudioCommand::SetDetector {
            method: method("example.target.find_discs", &[]),
        },
        StudioCommand::SetEstimator {
            method: method("example.calibration.median_scale", &[]),
        },
    ];
    studio.apply_all(&commands, 0, false).unwrap();
    let add = Task::AddViews {
        images: vec![picture],
        validation: false,
    };
    studio.run(add, &cancel).unwrap();
    let view = studio.view();
    assert!(view.views[0].detected, "{}", view.views[0].status);
    for (seen, (truth, _)) in view.views[0].positions.iter().zip(discs(36.0, 24.0, 2.0)) {
        let t = see(truth);
        assert!(
            (seen[0] - t[0]).hypot(seen[1] - t[1]) < 0.03,
            "{seen:?} {t:?}"
        );
    }
    studio.run(Task::Estimate, &cancel).unwrap();
    let fit = studio.view().fit.unwrap();
    assert_eq!(fit.method, "example.median_scale");
    assert!(fit.has_plane && fit.rms < 0.05, "{}", fit.rms);

    // The studio measures with it, and says what nobody knows.
    let (a, b) = (see([2.0, 3.0]), see([32.0, 3.0]));
    let request: MeasureRequest =
        serde_json::from_value(serde_json::json!({ "tool": "distance", "points": [a, b] }))
            .unwrap();
    let m = measure_on(studio.calibration().unwrap(), &request, &cancel).unwrap();
    assert!((m.value.unwrap() - 30.0).abs() < 0.01, "{:?}", m.value);
    assert_eq!(m.uncertainty, None);
    assert!(
        m.not_evaluated
            .contains(&"calibration parameters".to_owned())
            && m.not_evaluated
                .contains(&"dimensions of the calibration target".to_owned()),
        "{:?}",
        m.not_evaluated
    );

    // A saved file is an ordinary calibration, and a workflow names it.
    let file = dir.join("discs.ovcalib.json");
    studio
        .save_calibration(&file, &About::default(), ov_engine::Overwrite::Refuse)
        .unwrap();
    // An edge with a bow of 0.4 mm in the middle.
    let edge: Vec<String> = (0..=10)
        .map(|i| {
            let t = f64::from(i) / 10.0;
            let p = see([4.0 + 28.0 * t, 5.0 + 1.6 * t * (1.0 - t)]);
            format!(
                r#"{{ "x": {:?}, "y": {:?}, "frame": "image" }}"#,
                p[0], p[1]
            )
        })
        .collect();
    let workflow = |upper: f64, rule: &str| {
        format!(
            r#"{{ "format": "openvision.workflow", "format_version": 3, "name": "Edge", "inputs": {{}},
              "outputs": {{
                "outcome": {{ "type": "calib.outcome", "source": {{ "node": "judge", "port": "outcome" }} }},
                "straightness": {{ "type": "calib.length_result", "source": {{ "node": "edge", "port": "measurement" }} }} }},
              "nodes": {{
                "bench": {{ "type": "calib.calibration.load", "type_version": 1, "inputs": {{ "path": {{ "const": "discs.ovcalib.json" }} }} }},
                "edge": {{ "type": "example.measure.straightness", "type_version": 1, "inputs": {{
                  "points": {{ "const": [{}] }}, "sigma": {{ "const": 0.05 }},
                  "mapping": {{ "connection": {{ "node": "bench", "port": "calibration" }} }} }} }},
                "judge": {{ "type": "calib.conform.length", "type_version": 1, "inputs": {{
                  "measurement": {{ "connection": {{ "node": "edge", "port": "measurement" }} }},
                  "rule": {{ "const": "{rule}" }},
                  "upper": {{ "const": {{ "value": {upper:?}, "unit": "mm" }} }} }} }} }} }}"#,
            edge.join(", ")
        )
    };
    let path = dir.join("edge.ovflow.json");
    let run = |upper: f64, rule: &str| {
        std::fs::write(&path, workflow(upper, rule)).unwrap();
        let mut session = Session::new(Arc::clone(&registry));
        session.open(&path).unwrap();
        let run = session.run().unwrap();
        serde_json::to_value(&run).unwrap()["report"]["outputs"].to_string()
    };
    let good = run(0.5, "uncertainty_interval");
    assert!(good.contains(r#""variant":"pass""#), "{good}");
    // Exactly the bow, to 3 µm: the scale's error is in it.
    let value: f64 = good
        .split(r#""symbol":"mm","type":"std.length","unit":"mm","value":"#)
        .nth(1)
        .and_then(|t| t.split('}').next())
        .unwrap()
        .parse()
        .unwrap();
    assert!((value - 0.4).abs() < 0.003, "{value}");
    assert!(run(0.3, "uncertainty_interval").contains(r#""variant":"fail""#));
    assert!(run(0.4, "uncertainty_interval").contains(r#""variant":"indeterminate""#));

    // Its views are judged by the built-in validator and its file by the
    // ordinary file commands.
    ov_calib_studio::mark_calibration(
        &Runner::new(Arc::clone(&registry), &dir),
        &file,
        "approved",
        "bench",
        ov_calib_studio::Decider::Person,
    )
    .unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}
