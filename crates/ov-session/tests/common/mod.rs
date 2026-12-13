//! What the tests of previews and experiments share: a picture, a node that
//! counts how often it ran (it stands for a model), a filter with a window,
//! and the example extension's journal for effects.

#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ov_core::preview::ScaledInputs;
use ov_core::{
    Extension, ExtensionId, ExtensionManifest, Image, InputDefinition, InterfaceId, NodeDefinition,
    NodeId, NodeTypeId, OutputDefinition, PortId, Registrar, Registry, RegistryError, SDK_VERSION,
    SubgraphId, Version, core_types, stateless,
};
use ov_engine::{Binding, Workflow};
use ov_session::{EditCommand, Session};
use serde_json::json;

struct Counting(Arc<AtomicUsize>);

impl Extension for Counting {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("test.counting"),
            name: "Counting".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: String::new(),
        }
    }

    fn register(&self, r: &mut Registrar) -> Result<(), RegistryError> {
        let image = || PortId::from_static("image");
        let ran = Arc::clone(&self.0);
        r.register_node(
            NodeDefinition::new(NodeTypeId::from_static("test.model"), "Model")
                .with_description("Passes a picture on and counts.")
                .with_input(InputDefinition::new(image(), "Image", core_types::IMAGE))
                .with_output(OutputDefinition::new(image(), "Image", core_types::IMAGE)),
            stateless(move |ctx| {
                ran.fetch_add(1, Ordering::SeqCst);
                // Long enough to be worth keeping.
                std::thread::sleep(std::time::Duration::from_millis(2));
                let picture: Image = ctx.input("image")?;
                ctx.set_output("image", picture)
            }),
        );
        // Says what it was given, so that a test sees how it was adjusted.
        r.register_node(
            NodeDefinition::new(NodeTypeId::from_static("test.window"), "Window")
                .with_description("Passes a picture on and tells the size of its window.")
                .with_input(InputDefinition::new(image(), "Image", core_types::IMAGE))
                .with_input(InputDefinition::new(
                    PortId::from_static("size"),
                    "Size",
                    core_types::INT,
                ))
                .with_output(OutputDefinition::new(image(), "Image", core_types::IMAGE))
                .with_output(OutputDefinition::new(
                    PortId::from_static("size"),
                    "Size",
                    core_types::INT,
                )),
            stateless(|ctx| {
                let (picture, size): (Image, i64) = (ctx.input("image")?, ctx.input("size")?);
                ctx.set_output("image", picture)?;
                ctx.set_output("size", size)
            }),
        );
        r.register_reduced_preview(
            NodeTypeId::from_static("test.window"),
            Arc::new(ScaledInputs {
                lengths: vec![PortId::from_static("size")],
                ..ScaledInputs::default()
            }),
        );
        Ok(())
    }
}

/// A folder with a picture of 64 by 48 pixels, removed when dropped.
pub struct Project {
    pub folder: PathBuf,
    pub session: Session,
    ran: Arc<AtomicUsize>,
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

pub fn registry(ran: &Arc<AtomicUsize>) -> Arc<Registry> {
    let mut registry = Registry::with_core().unwrap();
    registry.load(&ov_std::StdExtension).unwrap();
    registry.load(&ov_ext_example::ExampleExtension).unwrap();
    registry.load(&Counting(Arc::clone(ran))).unwrap();
    Arc::new(registry)
}

/// `load` → `gray` → `model` → `threshold` → `count` → `half` (a function),
/// and `window` beside it.
pub fn document() -> Workflow {
    let image = |from: &str| json!({"connection": {"node": from, "port": "image"}});
    let body = json!({
        "format": "openvision.workflow",
        "format_version": ov_engine::WORKFLOW_FORMAT_VERSION,
        "name": "Bright pixels",
        "inputs": {"level": {"type": "core.int", "default": 100}},
        "outputs": {
            "bright": {"type": "core.int", "source": {"node": "count", "port": "count"}},
            "half": {"type": "core.float", "source": {"node": "half", "port": "half"}}
        },
        "subgraphs": {"halve": {
            "inputs": {"x": {"type": "core.float"}},
            "outputs": {"half": {"type": "core.float",
                                 "source": {"node": "divide", "port": "result"}}},
            "nodes": {"divide": {"type": "std.math.divide", "type_version": 1,
                                 "inputs": {"a": {"input": "x"}, "b": {"const": 2.0}}}}
        }},
        "nodes": {
            "load": {"type": "std.image.load", "type_version": 1,
                     "inputs": {"path": {"const": "picture.ppm"}}},
            "gray": {"type": "std.image.to_grayscale", "type_version": 1,
                     "inputs": {"image": image("load")}},
            "model": {"type": "test.model", "type_version": 1, "inputs": {"image": image("gray")}},
            "threshold": {"type": "std.image.threshold", "type_version": 1,
                          "inputs": {"image": image("model"), "threshold": {"input": "level"}}},
            "window": {"type": "test.window", "type_version": 1,
                       "inputs": {"image": image("model"), "size": {"const": 9}}},
            "count": {"type": "std.image.count_nonzero", "type_version": 1,
                      "inputs": {"image": image("threshold")}},
            "half": {"call": "halve",
                     "inputs": {"x": {"connection": {"node": "count", "port": "count"}}}}
        }
    });
    Workflow::from_json(&body.to_string()).unwrap()
}

impl Project {
    pub fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("ov-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        // Columns from dark to bright.
        let mut pixels = b"P6\n64 48\n255\n".to_vec();
        for _ in 0..48 {
            pixels.extend((0..64u8).flat_map(|x| [x * 4; 3]));
        }
        std::fs::write(folder.join("picture.ppm"), pixels).unwrap();
        let file = folder.join("bright.ovflow.json");
        std::fs::write(&file, document().to_json().unwrap()).unwrap();
        let ran = Arc::default();
        let mut session = Session::new(registry(&ran));
        session.open(&file).unwrap();
        Self {
            folder,
            session,
            ran,
        }
    }

    pub fn file(&self) -> PathBuf {
        self.folder.join("bright.ovflow.json")
    }

    /// What reads a file that was written just now is not kept: waits until
    /// it was some time ago.
    pub fn settle(&self) {
        std::thread::sleep(std::time::Duration::from_millis(2100));
    }

    /// How often the model ran, since it was last asked.
    pub fn ran(&self) -> usize {
        self.ran.swap(0, Ordering::SeqCst)
    }

    pub fn registry(&self) -> Arc<Registry> {
        registry(&self.ran)
    }
}

pub fn node(id: &str) -> NodeId {
    NodeId::new(id).unwrap()
}
pub fn port(id: &str) -> PortId {
    PortId::new(id).unwrap()
}
pub fn interface(id: &str) -> InterfaceId {
    InterfaceId::new(id).unwrap()
}
pub fn function(id: &str) -> SubgraphId {
    SubgraphId::new(id).unwrap()
}

/// Writes a constant at an input.
pub fn set(at: &str, input: &str, value: serde_json::Value) -> EditCommand {
    EditCommand::SetBinding {
        node: node(at),
        port: port(input),
        binding: Some(Binding::Const(serde_json::from_value(value).unwrap())),
    }
}

pub fn insert(id: &str, instance: serde_json::Value) -> EditCommand {
    serde_json::from_value(json!({"op": "insert_node", "id": id, "node": instance})).unwrap()
}
