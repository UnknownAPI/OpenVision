//! Operations that keep state between runs (`src/stateful.rs`), through the
//! engine: what they learn, when they forget, and that nothing is reused.

#![cfg(feature = "native")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::Arc;

use ov_core::{Image, PixelFormat, Registry, Value};
use ov_engine::{Cache, Executor, RunOptions, Workflow, compile};
use ov_opencv::OpenCvExtension;
use serde_json::json;

const SIDE: u32 = 40;

fn executor(registry: &Registry) -> Executor {
    let workflow = json!({
        "format": "openvision.workflow", "format_version": 5, "name": "Watch",
        "inputs": {
            "image": {"type": "core.image"},
            "reset": {"type": "core.bool"},
            "history": {"type": "core.int"}
        },
        "outputs": {
            "foreground": {"type": "core.image", "source": {"node": "watch", "port": "foreground"}},
            "frames": {"type": "core.int", "source": {"node": "watch", "port": "frames"}}
        },
        "nodes": {"watch": {"type": "opencv.video.background", "type_version": 1, "inputs": {
            "image": {"input": "image"}, "reset": {"input": "reset"}, "history": {"input": "history"}
        }}}
    });
    let workflow = Workflow::from_json(&workflow.to_string()).unwrap();
    let plan = compile(&workflow, registry).plan.expect("a valid workflow");
    Executor::new(plan).unwrap()
}

/// A dark scene, with a bright square of 100 pixels at `x` when given.
fn scene(x: Option<u32>) -> Image {
    let inside =
        |px: u32, py: u32| x.is_some_and(|x| (x..x + 10).contains(&px) && (5..15).contains(&py));
    let data = (0..SIDE * SIDE)
        .map(|i| if inside(i % SIDE, i / SIDE) { 220 } else { 40 })
        .collect();
    Image::from_vec(SIDE, SIDE, PixelFormat::Gray8, data).unwrap()
}

struct Watch {
    executor: Executor,
    options: RunOptions,
}

impl Watch {
    fn new() -> Watch {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&ov_std::StdExtension).unwrap();
        registry.load(&ov_calib::CalibrationExtension).unwrap();
        registry.load(&OpenCvExtension).unwrap();
        Watch {
            executor: executor(&registry),
            // Results are used again where that is allowed.
            options: RunOptions {
                cache: Some(Arc::new(Cache::new(1 << 26))),
                ..RunOptions::default()
            },
        }
    }

    /// Foreground pixels and images seen.
    fn see(&mut self, image: Image, reset: bool, history: i64) -> Result<(usize, i64), String> {
        let inputs = BTreeMap::from([
            ("image".parse().unwrap(), Value::Image(image)),
            ("reset".parse().unwrap(), Value::Bool(reset)),
            ("history".parse().unwrap(), Value::Int(history)),
        ]);
        let report = self.executor.run(&inputs, &self.options);
        if let Some(error) = report.nodes.iter().find_map(|n| n.error.as_ref()) {
            return Err(error.code.clone().unwrap_or_default());
        }
        let get = |id: &str| report.outputs[id].value.clone();
        let (Some(Value::Image(mask)), Some(Value::Int(frames))) =
            (get("foreground"), get("frames"))
        else {
            panic!("outputs");
        };
        Ok((mask.data().iter().filter(|&&v| v == 255).count(), frames))
    }
}

#[test]
fn it_learns_the_scene_and_marks_exactly_what_is_new() {
    let mut watch = Watch::new();
    for n in 1..=30 {
        assert_eq!(watch.see(scene(None), false, 500).unwrap().1, n);
    }
    // The same image thirty times, and each was seen: none came from the cache.
    assert_eq!(watch.see(scene(Some(20)), false, 500).unwrap(), (100, 31));
    assert_eq!(watch.see(scene(None), false, 500).unwrap(), (0, 32));
}

#[test]
fn it_forgets_when_asked_or_made_for_something_else_and_not_for_a_refused_image() {
    let mut watch = Watch::new();
    for _ in 0..10 {
        watch.see(scene(None), false, 500).unwrap();
    }
    let wrong = Image::from_vec(1, 1, PixelFormat::Gray16, vec![0, 0]).unwrap();
    assert_eq!(
        watch.see(wrong, false, 500).unwrap_err(),
        "unsupported-pixel-format"
    );
    assert_eq!(watch.see(scene(None), false, 500).unwrap().1, 11);
    assert_eq!(watch.see(scene(None), true, 500).unwrap().1, 1);
    assert_eq!(watch.see(scene(None), false, 500).unwrap().1, 2);
    assert_eq!(
        watch.see(scene(None), false, 400).unwrap().1,
        1,
        "another history"
    );
    let small = Image::from_vec(8, 8, PixelFormat::Gray8, vec![40; 64]).unwrap();
    assert_eq!(watch.see(small, false, 400).unwrap().1, 1, "another size");
}
