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
    // openvision.ai uses the standard library's geometry types.
    r.load(&ov_std::StdExtension).unwrap();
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

    /// The files a node says its result depends on, by name.
    fn files(&self, id: &'static str, path: &str) -> Vec<String> {
        let values = [
            ("path", path),
            ("format", ""),
            ("version", ""),
            ("sha256", ""),
        ]
        .map(|(port, text)| (PortId::from_static(port), Value::from(text)));
        let (mut out, cancel) = (Vec::new(), CancellationToken::new());
        let mut ctx = ExecContext::new(&values, &mut out, &cancel, &self.base)
            .with_inference_backends(&self.backends);
        self.node(id).execute(&mut ctx).unwrap();
        let mut names: Vec<String> = (ctx.named_files().iter())
            .map(|file| file.file_name().unwrap().to_str().unwrap().to_owned())
            .collect();
        names.sort();
        names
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
    assert_eq!(r.devices.len(), 3);
    assert!(r.devices[0].available && !r.devices[1].available && r.devices[2].available);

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

// ------------------------------------------------------- model resources

fn list(items: &[&str]) -> Value {
    Value::list(
        ov_core::core_types::STRING.into(),
        items.iter().map(|s| Value::from(*s)).collect(),
    )
    .unwrap()
}

/// Writes a described model as a resource, as `ov resource export` does.
fn save(model: &Value, dir: &Path, stem: &str) -> Vec<String> {
    let format = ov_ai::resource::format();
    std::fs::create_dir_all(dir).unwrap();
    format
        .codec
        .encode(model, stem)
        .unwrap()
        .into_iter()
        .map(|f| {
            std::fs::write(dir.join(&f.name), &f.bytes).unwrap();
            f.name
        })
        .collect()
}

#[test]
fn a_described_model_is_saved_reopened_pinned_and_verified() {
    let source = folder("describe");
    let h = Harness::new(source.clone());
    let loaded = h.model("affine.exmodel.json");
    // An undescribed model has no identity to save.
    let err = ov_ai::resource::format()
        .codec
        .encode(&loaded, "x")
        .unwrap_err();
    assert_eq!(err.code, "model-not-described");
    let described = h
        .run(
            "ai.model.describe",
            &[
                ("model", loaded),
                ("id", Value::from("example.affine")),
                ("version", Value::from("1.0.0")),
                ("name", Value::from("Affine sum")),
                ("labels", list(&["low", "high"])),
                ("licence", Value::from("Apache-2.0")),
                ("source", Value::from("examples/inference")),
                ("preprocessing", Value::from("{}")),
            ],
        )
        .unwrap()["model"]
        .clone();
    let store = source.join("models");
    let files = save(&described, &store, "affine");
    assert_eq!(
        files,
        ["affine.ovmodel.json", "affine.exmodel.json", "bias.npy"]
    );
    let main: ov_core::serde_json::Value =
        ov_core::serde_json::from_slice(&std::fs::read(store.join("affine.ovmodel.json")).unwrap())
            .unwrap();
    assert_eq!(main["id"], "example.affine");
    assert_eq!(main["external_data"][0]["file"], "bias.npy");
    assert!(
        main["artifact"]["sha256"]
            .as_str()
            .unwrap()
            .starts_with("sha256:")
    );
    assert_eq!(main["schema"]["inputs"][0]["name"], "x");
    assert_eq!(main["provenance"]["licence"], "Apache-2.0");
    assert_eq!(main["provenance"]["imported_from"], "affine.exmodel.json");
    let sha = main["artifact"]["sha256"].as_str().unwrap().to_string();

    let open = |extra: &[(&'static str, Value)]| {
        let mut inputs = vec![("path", Value::from("models/affine.ovmodel.json"))];
        inputs.extend_from_slice(extra);
        h.run("ai.model.open", &inputs)
    };
    let opened = open(&[
        ("version", Value::from("1.0.0")),
        ("sha256", Value::from(sha.as_str())),
    ])
    .unwrap()["model"]
        .clone();
    let info = h
        .run("ai.model.info", &[("model", opened.clone())])
        .unwrap();
    assert_eq!(info["id"].to_string(), "\"example.affine\"");
    assert_eq!(text_list(&info["labels"]), ["low", "high"]);
    // The reopened model runs, with its constant from the verified copy.
    let x = floats(&[2, 3], vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    let scale = floats(&[3], vec![1.0, 10.0, 100.0]);
    let out = h
        .run(
            "ai.infer",
            &[
                ("model", opened.clone()),
                ("inputs", inputs(x.clone(), scale.clone())),
            ],
        )
        .unwrap();
    assert_eq!(tensor_of(&out["outputs"], "total"), [322.5, 655.5]);

    let code =
        |r: Result<BTreeMap<String, Value>, NodeError>| r.unwrap_err().code.unwrap_or_default();
    assert_eq!(
        code(open(&[("version", Value::from("2.0.0"))])),
        "model-version-mismatch"
    );
    assert_eq!(
        code(open(&[("sha256", Value::from("sha256:00"))])),
        "model-version-mismatch"
    );
    // A changed byte in the artefact or in its external data is caught.
    let artefact = store.join("affine.exmodel.json");
    let original = std::fs::read(&artefact).unwrap();
    std::fs::write(
        &artefact,
        String::from_utf8_lossy(&original).replace("y = x", "y = X"),
    )
    .unwrap();
    assert_eq!(code(open(&[])), "checksum-mismatch");
    std::fs::write(&artefact, &original).unwrap();
    let bias = store.join("bias.npy");
    let data = std::fs::read(&bias).unwrap();
    let mut changed = data.clone();
    let last = changed.len() - 1;
    changed[last] ^= 1;
    std::fs::write(&bias, &changed).unwrap();
    assert_eq!(code(open(&[])), "checksum-mismatch");
    std::fs::write(&bias, &data).unwrap();
    // Opened once, an unchanged resource gives the verified model again
    // without reading its files. A change that keeps every file's size and
    // times is not noticed: the documented limit of the cache of opened
    // models (docs/security-review.md); any other change is verified again,
    // as above.
    assert!(open(&[]).is_ok());
    let before = std::fs::metadata(&bias).unwrap().modified().unwrap();
    std::fs::write(&bias, &changed).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&bias)
        .unwrap()
        .set_modified(before)
        .unwrap();
    assert!(open(&[]).is_ok(), "same size and times: the opened model");
    std::fs::write(&bias, &data).unwrap();
    // A reopened model reads only its recorded files, from memory.
    std::fs::remove_file(&bias).unwrap();
    let out = h
        .run(
            "ai.infer",
            &[
                ("model", opened),
                ("inputs", inputs(x.clone(), scale.clone())),
            ],
        )
        .unwrap();
    assert_eq!(
        tensor_of(&out["outputs"], "total"),
        [322.5, 655.5],
        "served from the verified copy"
    );
    std::fs::write(&bias, &data).unwrap();
    assert_eq!(
        code(h.run(
            "ai.model.open",
            &[("path", Value::from("models/gone.ovmodel.json"))]
        )),
        "model-not-found"
    );
    // A description whose recorded schema no longer matches is refused.
    let mut edited = main.clone();
    edited["schema"]["inputs"][1]["name"] = "factor".into();
    std::fs::write(
        store.join("affine.ovmodel.json"),
        ov_core::serde_json::to_vec(&edited).unwrap(),
    )
    .unwrap();
    let reopened = open(&[]).unwrap()["model"].clone();
    let err = h
        .run(
            "ai.infer",
            &[("model", reopened), ("inputs", inputs(x, scale))],
        )
        .unwrap_err();
    assert_eq!(
        err.code.as_deref(),
        Some("model-schema-changed"),
        "{}",
        err.message
    );
}

#[test]
fn describing_needs_a_valid_identity_and_configuration() {
    let h = Harness::new(folder("identity"));
    let loaded = h.model("affine.exmodel.json");
    let code = |extra: &[(&'static str, Value)]| {
        let mut inputs = vec![("model", loaded.clone())];
        inputs.extend_from_slice(extra);
        h.run("ai.model.describe", &inputs)
            .unwrap_err()
            .code
            .unwrap_or_default()
    };
    assert_eq!(
        code(&[
            ("id", Value::from("Not An Id")),
            ("version", Value::from("1"))
        ]),
        "invalid-model-id"
    );
    assert_eq!(
        code(&[("id", Value::from("a.b")), ("version", Value::from(""))]),
        "invalid-model-version"
    );
    assert_eq!(
        code(&[
            ("id", Value::from("a.b")),
            ("version", Value::from("1")),
            ("preprocessing", Value::from("[1]"))
        ]),
        "invalid-configuration"
    );
    // A recorded preprocessing is a checked specification (ADR 0058), not
    // free JSON: it names a model input, and the layout fits its rank.
    for spec in [
        r#"{"scale": 1}"#,
        r#"{"input": "nope", "element": "f32", "layout": "nchw", "channels": "rgb"}"#,
        r#"{"input": "x", "element": "f32", "layout": "nchw", "channels": "rgb"}"#,
    ] {
        assert_eq!(
            code(&[
                ("id", Value::from("a.b")),
                ("version", Value::from("1")),
                ("preprocessing", Value::from(spec))
            ]),
            "invalid-preprocessing",
            "{spec}"
        );
    }
}

#[test]
fn the_model_function_tool_writes_one_port_per_tensor() {
    let schema = ov_core::serde_json::json!({
        "inputs": [
            {"name": "x", "element": "f32", "shape": [{"symbolic": "batch"}, {"fixed": 3}]},
            {"name": "Scale 2", "element": "f32", "shape": [{"fixed": 3}]}
        ],
        "outputs": [{"name": "total", "element": "f32", "shape": [{"symbolic": "batch"}]}]
    });
    let result = ov_ai::resource::model_function(&ov_core::serde_json::json!({
        "path": "models/affine.ovmodel.json", "id": "example.affine", "version": "1.0.0",
        "sha256": "sha256:ab", "schema": schema.to_string()
    }))
    .unwrap();
    assert_eq!(result["subgraph"], "model_example_affine_v1_0_0");
    let text = result["operations"].to_string();
    assert!(
        text.contains("\"id\":\"scale_2\""),
        "port ids are sanitised: {text}"
    );
    assert!(text.contains("f32 [batch, 3]"), "{text}");
    assert!(
        text.contains("\"sha256\":{\"const\":\"sha256:ab\"}"),
        "pinned: {text}"
    );
    assert!(ov_ai::resource::model_function(&ov_core::serde_json::json!({"path": "p"})).is_err());
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.to_string(),
        other => panic!("{other:?}"),
    }
}

fn policy(p: &'static str) -> Value {
    Value::enumeration(
        ov_core::TypeId::from_static("ai.device_policy"),
        ov_core::VariantId::from_static(p),
    )
}

#[test]
fn device_policies_fall_back_only_where_allowed_and_say_why() {
    let h = Harness::new(folder("policies"));
    let model = h.model("affine.exmodel.json");
    let x = floats(&[1, 3], vec![1.0, 2.0, 3.0]);
    let scale = floats(&[3], vec![1.0, 1.0, 1.0]);
    let run = |extra: &[(&'static str, Value)]| {
        let mut all = vec![
            ("model", model.clone()),
            ("inputs", inputs(x.clone(), scale.clone())),
        ];
        all.extend_from_slice(extra);
        h.run("ai.infer", &all)
    };
    // The default is the exact device, with nothing to report.
    let out = run(&[]).unwrap();
    assert_eq!(text(&out["requested"]), "exact cpu");
    assert_eq!(text(&out["fallback"]), "");
    // Preferring an unavailable device runs on the CPU and says why.
    let out = run(&[
        ("policy", policy("prefer")),
        ("device", Value::from("example-accelerator:0")),
    ])
    .unwrap();
    assert_eq!(text(&out["device"]), "cpu");
    assert_eq!(text(&out["requested"]), "prefer example-accelerator:0");
    assert!(text(&out["fallback"]).contains("`example-accelerator:0` is not available"));
    // Automatic picks the available GPU; preparing on it fails, so the CPU
    // runs it and the preparation error is the fallback.
    let out = run(&[("policy", policy("automatic"))]).unwrap();
    assert_eq!(text(&out["device"]), "cpu");
    let fallback = text(&out["fallback"]);
    assert!(
        fallback.starts_with("preparing on `example-gpu:0` failed (prepare-failed)"),
        "{fallback}"
    );
    assert_eq!(tensor_of(&out["outputs"], "total"), [7.5]);
    // Strict policies never fall back.
    let code = |extra: &[(&'static str, Value)]| run(extra).unwrap_err().code.unwrap_or_default();
    assert_eq!(
        code(&[("device", Value::from("example-gpu:0"))]),
        "prepare-failed",
        "exact: the preparation error, not a CPU run"
    );
    assert_eq!(
        code(&[
            ("policy", policy("provider")),
            ("provider", Value::from("CUDAExecutionProvider"))
        ]),
        "device-unavailable"
    );
    let out = run(&[("policy", policy("cpu_only"))]).unwrap();
    assert_eq!(
        (text(&out["device"]), text(&out["fallback"])),
        ("cpu".into(), "".into())
    );
}

#[test]
fn a_remote_backend_runs_a_referenced_model_through_the_contract() {
    // Read the model as a local run would, then give a loopback server
    // that same artifact: the client references it by checksum only.
    let local = Harness::new(folder("remote"));
    let model = local.model("affine.exmodel.json");
    let artifact = model
        .downcast_ref::<ov_ai::ModelValue>()
        .unwrap()
        .artifact
        .clone();
    let mut registry = registry();
    registry
        .load(&ov_ext_example::remote_loopback::RemoteLoopbackExtension {
            models: vec![artifact],
        })
        .unwrap();
    let h = Harness {
        backends: registry.inference_backends(),
        registry,
        base: local.base.clone(),
    };
    let report = h
        .backends
        .reports()
        .into_iter()
        .find(|r| r.description.id == "example.remote_loopback")
        .unwrap();
    assert!(report.description.remote && report.availability.is_available());
    assert_eq!(report.devices.len(), 3);
    assert!(
        report
            .devices
            .iter()
            .all(|d| d.kind == ov_core::DeviceKind::Remote)
    );
    let x = floats(&[2, 3], vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    let scale = floats(&[3], vec![1.0, 10.0, 100.0]);
    let run = |backend: &str, extra: &[(&'static str, Value)]| {
        let mut all = vec![
            ("model", model.clone()),
            ("inputs", inputs(x.clone(), scale.clone())),
            ("backend", Value::from(backend)),
        ];
        all.extend_from_slice(extra);
        h.run("ai.infer", &all)
    };
    let remote = run("example.remote_loopback", &[]).unwrap();
    let here = run("example.reference", &[]).unwrap();
    // The same numbers as the local run, worked out by hand.
    assert_eq!(tensor_of(&remote["outputs"], "total"), [322.5, 655.5]);
    assert_eq!(
        tensor_of(&remote["outputs"], "y"),
        tensor_of(&here["outputs"], "y")
    );
    assert_eq!(text(&remote["backend"]), "example.remote_loopback");
    assert!(text_list(&remote["notes"])[0].contains("ran remotely"));
    // Automatic never chooses a remote device: with only remote devices
    // there is no local device to run on.
    assert_eq!(
        run(
            "example.remote_loopback",
            &[("policy", policy("automatic"))]
        )
        .unwrap_err()
        .code
        .as_deref(),
        Some("device-unavailable")
    );
}

/// A kept answer is given only to the same question.
#[test]
fn an_answer_is_kept_for_the_same_inputs_only() {
    let dir = folder("kept");
    let h = Harness::new(dir.clone());
    let cancel = CancellationToken::new();
    let mut load = h.node("ai.model.load");
    let mut infer = h.node("ai.infer");
    let mut ask = |x: [f32; 3], keep: i64| {
        let model = h
            .run_with(
                &mut load,
                "ai.model.load",
                &[("path", Value::from("affine.exmodel.json"))],
                &cancel,
            )
            .unwrap()["model"]
            .clone();
        let x = Tensor::from_host(&[1, 3], HostData::from(x.to_vec())).unwrap();
        let scale = Tensor::from_host(&[3], HostData::from(vec![2.0f32; 3])).unwrap();
        let out = h
            .run_with(
                &mut infer,
                "ai.infer",
                &[
                    ("model", model),
                    ("inputs", inputs(x, scale)),
                    ("keep", Value::Int(keep)),
                ],
                &cancel,
            )
            .unwrap();
        let Value::Bool(reused) = out["reused"] else {
            panic!()
        };
        assert_eq!(text(&out["device"]), "cpu");
        (reused, tensor_of(&out["outputs"], "y"))
    };
    let (a, b, c) = ([1.0, 2.0, 3.0], [1.0, 2.0, 4.0], [0.0, 2.0, 3.0]);
    // Nothing is kept unless it is asked for.
    assert_eq!(ask(a, 0), (false, vec![2.5, 4.5, 6.5]));
    assert_eq!(ask(a, 0), (false, vec![2.5, 4.5, 6.5]));
    assert_eq!(ask(a, 2), (false, vec![2.5, 4.5, 6.5]));
    assert_eq!(ask(a, 2), (true, vec![2.5, 4.5, 6.5]));
    assert_eq!(ask(b, 2), (false, vec![2.5, 4.5, 8.5]));
    assert_eq!(ask(a, 2), (true, vec![2.5, 4.5, 6.5]));
    // The least recently used one goes: b.
    assert_eq!(ask(c, 2), (false, vec![0.5, 4.5, 6.5]));
    assert_eq!(ask(a, 2), (true, vec![2.5, 4.5, 6.5]));
    assert_eq!(ask(b, 2), (false, vec![2.5, 4.5, 8.5]));
    // Equal as numbers, different as bits.
    assert!(!ask([-0.0, 2.0, 3.0], 2).0);
    assert!(ask([-0.0, 2.0, 3.0], 2).0);
    // Another model under the same name.
    let other = PROGRAM.replace("[\"scaled\", \"bias\"]", "[\"scaled\", \"scaled\"]");
    std::fs::write(dir.join("affine.exmodel.json"), other).unwrap();
    assert_eq!(ask(a, 2), (false, vec![4.0, 8.0, 12.0]));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn constant_inputs_travel_with_the_model_and_reach_it() {
    let source = folder("constants");
    let h = Harness::new(source.clone());
    let artifact = h
        .model("affine.exmodel.json")
        .downcast_ref::<ov_ai::ModelValue>()
        .unwrap()
        .artifact
        .clone();
    let describe = |input: &str, value: Tensor| {
        ov_ai::resource::describe_artifact(
            artifact.clone(),
            &h.backends,
            ov_ai::resource::Description {
                id: "example.affine".into(),
                version: "1".into(),
                task: "custom".into(),
                preprocessing: ov_core::serde_json::json!({}),
                postprocessing: ov_core::serde_json::json!({}),
                constants: BTreeMap::from([(input.to_string(), value)]),
                ..Default::default()
            },
        )
    };
    let scale = floats(&[3], vec![1.0, 10.0, 100.0]);
    let model = Value::custom(describe("scale", scale.clone()).unwrap());
    let store = source.join("models");
    assert_eq!(
        save(&model, &store, "affine-1"),
        [
            "affine-1.ovmodel.json",
            "affine-1.exmodel.json",
            "bias.npy",
            "affine-1.scale.npy"
        ]
    );
    let open = || {
        h.run(
            "ai.model.open",
            &[("path", Value::from("models/affine-1.ovmodel.json"))],
        )
    };
    let opened = open().unwrap()["model"].clone();
    let x = floats(&[2, 3], vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    let only = Value::custom(TensorMap(BTreeMap::from([("x".into(), x.clone())])));
    let total = |inputs: Value| {
        let out = h
            .run("ai.infer", &[("model", opened.clone()), ("inputs", inputs)])
            .unwrap();
        tensor_of(&out["outputs"], "total")
    };
    assert_eq!(total(only), [322.5, 655.5]);
    // A tensor of the workflow goes before the model's own.
    let ones = floats(&[3], vec![1.0; 3]);
    assert_eq!(total(inputs(x, ones)), [7.5, 16.5]);
    // Verified like every file of a resource.
    let file = store.join("affine-1.scale.npy");
    let mut bytes = std::fs::read(&file).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    std::fs::write(&file, bytes).unwrap();
    let err = open().unwrap_err();
    assert_eq!(err.code.as_deref(), Some("checksum-mismatch"));
    // Not an unknown input, not another shape.
    let err = describe("gain", scale).err().unwrap();
    assert_eq!(err.code, "invalid-constant-input");
    let err = describe("scale", floats(&[2], vec![1.0; 2])).err().unwrap();
    assert_eq!(err.code, "input-mismatch");
}

#[test]
fn every_file_of_a_model_is_named_so_that_a_replaced_one_is_noticed() {
    let h = Harness::new(folder("named-files"));
    std::fs::write(h.base.join("unrelated.txt"), "not part of it").unwrap();
    assert_eq!(
        h.files("ai.model.load", "affine.exmodel.json"),
        ["affine.exmodel.json", "bias.npy"]
    );
    let models = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/inference/models");
    let h = Harness::new(models);
    assert_eq!(
        h.files("ai.model.open", "affine.ovmodel.json"),
        ["affine.exmodel.json", "affine.ovmodel.json", "bias.npy"]
    );
}
