//! The generic inference node against the example extension's reference
//! backend (not a neural network), through public contracts only:
//! discovery, model reading, inspection, input and output checks, session
//! reuse, devices, cancellation and external data.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ov_ai::{AiExtension, TensorMap};
use ov_core::{
    CancellationToken, ExecContext, HostData, InferenceBackends, Node, NodeError, NodeTypeId,
    PortId, Registry, Tensor, Value,
};

fn registry() -> Registry {
    let mut r = Registry::with_core().unwrap();
    r.load(&ov_ext_example::ExampleExtension).unwrap();
    r.load(&AiExtension).unwrap();
    r
}

const PROGRAM: &str = r#"{
  "format": "example.program", "version": 1,
  "description": "y = x * scale + bias; total = sum of y over the last axis",
  "inputs":  [{"name": "x", "element": "f32", "shape": ["batch", 3]},
              {"name": "scale", "element": "f32", "shape": [3]}],
  "outputs": [{"name": "y", "element": "f32", "shape": ["batch", 3]},
              {"name": "total", "element": "f32", "shape": ["batch"]}],
  "constants": {"bias": "bias.npy"},
  "steps": [{"op": "multiply", "inputs": ["x", "scale"], "output": "scaled"},
            {"op": "add", "inputs": ["scaled", "bias"], "output": "y"},
            {"op": "sum_last", "inputs": ["y"], "output": "total"}]
}"#;

fn folder(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ov-ai-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("affine.exmodel.json"), PROGRAM).unwrap();
    let bias = Tensor::from_host(&[3], HostData::from(vec![0.5f32; 3])).unwrap();
    std::fs::write(dir.join("bias.npy"), bias.to_npy().unwrap()).unwrap();
    dir
}

struct Harness {
    registry: Registry,
    backends: InferenceBackends,
    base: PathBuf,
}

impl Harness {
    fn new(base: PathBuf) -> Self {
        let registry = registry();
        let backends = registry.inference_backends();
        Self {
            registry,
            backends,
            base,
        }
    }

    fn node(&self, id: &'static str) -> Box<dyn Node> {
        self.registry
            .node(&NodeTypeId::from_static(id))
            .unwrap()
            .factory
            .create()
            .unwrap()
    }

    fn run_with(
        &self,
        node: &mut Box<dyn Node>,
        id: &'static str,
        inputs: &[(&'static str, Value)],
        cancel: &CancellationToken,
    ) -> Result<BTreeMap<String, Value>, NodeError> {
        let definition = &self
            .registry
            .node(&NodeTypeId::from_static(id))
            .unwrap()
            .definition;
        let mut values: Vec<(PortId, Value)> = inputs
            .iter()
            .map(|(p, v)| (PortId::from_static(p), v.clone()))
            .collect();
        for input in &definition.inputs {
            if !values.iter().any(|(p, _)| p == &input.id)
                && let Some(default) = &input.default
            {
                values.push((
                    input.id.clone(),
                    self.registry
                        .value_from_literal(default, &input.ty)
                        .unwrap(),
                ));
            }
        }
        let mut out = Vec::new();
        let mut ctx = ExecContext::new(&values, &mut out, cancel, &self.base)
            .with_inference_backends(&self.backends);
        node.execute(&mut ctx)?;
        Ok(out.into_iter().map(|(p, v)| (p.to_string(), v)).collect())
    }

    fn run(
        &self,
        id: &'static str,
        inputs: &[(&'static str, Value)],
    ) -> Result<BTreeMap<String, Value>, NodeError> {
        let mut node = self.node(id);
        self.run_with(&mut node, id, inputs, &CancellationToken::new())
    }

    fn model(&self, file: &str) -> Value {
        self.run("ai.model.load", &[("path", Value::from(file))])
            .unwrap()["model"]
            .clone()
    }
}

fn floats(shape: &[usize], v: Vec<f32>) -> Tensor {
    Tensor::from_host(shape, HostData::from(v)).unwrap()
}

fn inputs(x: Tensor, scale: Tensor) -> Value {
    Value::custom(TensorMap(BTreeMap::from([
        ("x".into(), x),
        ("scale".into(), scale),
    ])))
}

fn tensor_of(map: &Value, name: &str) -> Vec<f64> {
    let t = &map.downcast_ref::<TensorMap>().unwrap().0[name];
    t.head(usize::MAX)
        .unwrap()
        .into_iter()
        .map(|e| e.as_f64())
        .collect()
}

fn text_list(v: &Value) -> Vec<String> {
    match v {
        Value::List(l) => l
            .items()
            .iter()
            .map(|i| i.to_string().trim_matches('"').to_string())
            .collect(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn backends_are_discovered_with_devices_and_honest_descriptions() {
    let reports = registry().inference_backends().reports();
    let r = reports
        .iter()
        .find(|r| r.description.id == "example.reference")
        .unwrap();
    assert!(r.availability.is_available());
    assert_eq!(r.devices.len(), 2);
    assert!(r.devices[0].available && !r.devices[1].available);
    assert!(
        r.description
            .description
            .contains("not neural-network inference")
    );
    let json = ov_core::serde_json::to_value(r).unwrap();
    assert_eq!(json["formats"][0]["format"], "example.program");
    assert_eq!(json["availability"]["state"], "available");
}

#[test]
fn a_model_is_inspected_and_run_with_checked_inputs_and_reused_sessions() {
    let h = Harness::new(folder("run"));
    let model = h.model("affine.exmodel.json");
    let inspected = h
        .run("ai.model.inspect", &[("model", model.clone())])
        .unwrap();
    let Value::List(ins) = &inspected["inputs"] else {
        panic!()
    };
    assert_eq!(ins.len(), 2);
    assert!(
        ins.items()[0].to_string().contains("batch"),
        "{}",
        ins.items()[0]
    );
    assert_eq!(
        inspected["backend"].to_string().trim_matches('"'),
        "example.reference"
    );

    let mut infer = h.node("ai.infer");
    let cancel = CancellationToken::new();
    let x = floats(&[2, 3], vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    let scale = floats(&[3], vec![1.0, 10.0, 100.0]);
    let out = h
        .run_with(
            &mut infer,
            "ai.infer",
            &[
                ("model", model.clone()),
                ("inputs", inputs(x.clone(), scale.clone())),
            ],
            &cancel,
        )
        .unwrap();
    // y = x · scale + 0.5; total = Σ y per row (worked out by hand).
    assert_eq!(
        tensor_of(&out["outputs"], "y"),
        [1.5, 20.5, 300.5, 4.5, 50.5, 600.5]
    );
    assert_eq!(tensor_of(&out["outputs"], "total"), [322.5, 655.5]);
    assert_eq!(out["device"].to_string().trim_matches('"'), "cpu");
    let notes = text_list(&out["notes"]);
    assert!(notes[0].contains("not neural-network inference"));
    assert_eq!(notes[1], "inference 1 of this session");
    // A different batch size binds `batch` anew; the session is reused.
    let x1 = floats(&[1, 3], vec![1.0, 1.0, 1.0]);
    let out = h
        .run_with(
            &mut infer,
            "ai.infer",
            &[
                ("model", model.clone()),
                ("inputs", inputs(x1, scale.clone())),
            ],
            &cancel,
        )
        .unwrap();
    assert_eq!(tensor_of(&out["outputs"], "total"), [112.5]);
    assert_eq!(
        text_list(&out["notes"])[1],
        "inference 2 of this session",
        "reused"
    );
    // After reset the node prepares a new session.
    infer.reset();
    let out = h
        .run_with(
            &mut infer,
            "ai.infer",
            &[
                ("model", model.clone()),
                ("inputs", inputs(x.clone(), scale.clone())),
            ],
            &cancel,
        )
        .unwrap();
    assert_eq!(text_list(&out["notes"])[1], "inference 1 of this session");

    let code = |inputs_value: Value, extra: &[(&'static str, Value)]| {
        let mut all = vec![("model", model.clone()), ("inputs", inputs_value)];
        all.extend_from_slice(extra);
        h.run("ai.infer", &all)
            .unwrap_err()
            .code
            .unwrap_or_default()
    };
    let only_x = Value::custom(TensorMap(BTreeMap::from([("x".into(), x.clone())])));
    assert_eq!(code(only_x, &[]), "missing-model-input");
    let wrong = floats(&[2, 4], vec![0.0; 8]);
    assert_eq!(code(inputs(wrong, scale.clone()), &[]), "input-mismatch");
    let ints = Tensor::from_host(&[3], HostData::from(vec![1i32, 2, 3])).unwrap();
    assert_eq!(code(inputs(x.clone(), ints), &[]), "input-mismatch");
    assert_eq!(
        code(
            inputs(x.clone(), scale.clone()),
            &[("device", Value::from("example-accelerator:0"))]
        ),
        "device-unavailable",
        "an unavailable device fails, it does not fall back to the CPU"
    );
    assert_eq!(
        code(
            inputs(x.clone(), scale.clone()),
            &[("device", Value::from("gpu:7"))]
        ),
        "device-unavailable"
    );
    assert_eq!(
        code(
            inputs(x.clone(), scale.clone()),
            &[("backend", Value::from("example.none"))]
        ),
        "unknown-backend"
    );

    // A cancelled run publishes nothing.
    let stopped = CancellationToken::new();
    stopped.cancel();
    let err = h
        .run_with(
            &mut infer,
            "ai.infer",
            &[("model", model), ("inputs", inputs(x, scale))],
            &stopped,
        )
        .unwrap_err();
    assert_eq!(err.kind, ov_core::NodeErrorKind::Cancelled);
}

#[test]
fn models_are_read_safely() {
    let dir = folder("safety");
    let h = Harness::new(dir.clone());
    let code = |file: &str| {
        h.run("ai.model.load", &[("path", Value::from(file))])
            .unwrap_err()
            .code
            .unwrap_or_default()
    };
    assert_eq!(code("missing.exmodel.json"), "model-not-found");
    std::fs::write(dir.join("weights.unknown"), b"x").unwrap();
    assert_eq!(code("weights.unknown"), "no-backend-for-format");
    // External data outside the model's folder is refused, whatever the
    // model file asks for.
    for (name, constant) in [
        ("escape", "../outside.npy"),
        ("absolute", "/etc/passwd"),
        ("windows", "C:\\\\x.npy"),
    ] {
        let file = format!("{name}.exmodel.json");
        std::fs::write(dir.join(&file), PROGRAM.replace("bias.npy", constant)).unwrap();
        let model = h.model(&file);
        let x = floats(&[1, 3], vec![1.0; 3]);
        let err = h
            .run(
                "ai.infer",
                &[
                    ("model", model),
                    ("inputs", inputs(x, floats(&[3], vec![1.0; 3]))),
                ],
            )
            .unwrap_err();
        assert_eq!(
            err.code.as_deref(),
            Some("external-data-refused"),
            "{constant}: {}",
            err.message
        );
    }
    // Malformed and unsupported models are diagnosed before running.
    std::fs::write(dir.join("broken.exmodel.json"), b"{ not json").unwrap();
    let model = h.model("broken.exmodel.json");
    let err = h.run("ai.model.inspect", &[("model", model)]).unwrap_err();
    assert_eq!(err.code.as_deref(), Some("invalid-model"));
    std::fs::write(
        dir.join("conv.exmodel.json"),
        PROGRAM.replace("\"sum_last\"", "\"conv2d\""),
    )
    .unwrap();
    let model = h.model("conv.exmodel.json");
    let err = h.run("ai.model.inspect", &[("model", model)]).unwrap_err();
    assert_eq!(err.code.as_deref(), Some("unsupported-operator"));
}

#[test]
fn tensor_maps_are_built_and_read_by_name() {
    let h = Harness::new(folder("maps"));
    let t = floats(&[1], vec![2.0]);
    let names = Value::list(
        ov_core::core_types::STRING.into(),
        vec![Value::from("a"), Value::from("a")],
    )
    .unwrap();
    let tensors = Value::list(
        ov_core::core_types::TENSOR.into(),
        vec![Value::Tensor(t.clone()), Value::Tensor(t.clone())],
    )
    .unwrap();
    let err = h
        .run(
            "ai.tensor_map.make",
            &[("names", names), ("tensors", tensors)],
        )
        .unwrap_err();
    assert_eq!(err.code.as_deref(), Some("duplicate-name"));
    let map = h
        .run(
            "ai.tensor_map.single",
            &[("name", Value::from("x")), ("tensor", Value::Tensor(t))],
        )
        .unwrap()["map"]
        .clone();
    let got = h
        .run(
            "ai.tensor_map.get",
            &[("map", map.clone()), ("name", Value::from("x"))],
        )
        .unwrap();
    assert!(matches!(&got["tensor"], Value::Tensor(_)));
    let err = h
        .run(
            "ai.tensor_map.get",
            &[("map", map.clone()), ("name", Value::from("y"))],
        )
        .unwrap_err();
    assert_eq!(err.code.as_deref(), Some("missing-tensor"));
    // A map's summary shows its tensors' metadata, not their elements.
    let summary = ov_core::serde_json::to_string(&map.summary()).unwrap();
    assert!(summary.contains("\"shape\":[1]"), "{summary}");
}
