//! The `openvision.tensor` resource format (ADR 0042, ADR 0046): a JSON
//! description with the elements in a NumPy `.npy` file beside it. It
//! belongs to `core.tensor`, so the core registers it; the loader node,
//! `core.tensor.load`, too.

use std::sync::Arc;

use crate::core_types;
use crate::id::{NodeTypeId, PortId};
use crate::node::{
    ExecContext, InputDefinition, NodeDefinition, NodeError, OutputDefinition, stateless,
};
use crate::registry::Registrar;

/// The node that loads a saved tensor.
pub const LOAD_NODE: NodeTypeId = NodeTypeId::from_static("core.tensor.load");
use crate::persistence::{
    ResourceCodec, ResourceError, ResourceFile, ResourceFormatDefinition, ResourceSummary,
};
use crate::tensor::Tensor;
use crate::value::Value;

/// The file format of saved tensors.
pub const FILE_FORMAT: &str = "openvision.tensor";
pub const FILE_FORMAT_VERSION: u32 = 1;
pub const SUFFIX: &str = ".ovtensor.json";

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(FNV_OFFSET, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

fn invalid_file(message: String) -> ResourceError {
    ResourceError::new("invalid-tensor-file", message)
}

struct TensorCodec;

impl ResourceCodec for TensorCodec {
    fn encode(&self, value: &Value, stem: &str) -> Result<Vec<ResourceFile>, ResourceError> {
        let Value::Tensor(t) = value else {
            return Err(ResourceError::new(
                "type-mismatch",
                format!("`{}` is not a tensor", value.value_type()),
            ));
        };
        let npy = t
            .to_npy()
            .map_err(|e| ResourceError::new(e.code(), e.to_string()))?;
        let data_name = format!("{stem}.npy");
        let doc = crate::serde_json::json!({
            "format": FILE_FORMAT,
            "format_version": FILE_FORMAT_VERSION,
            "element": t.element().name(),
            "shape": t.shape(),
            "data": data_name,
            "checksum": format!("fnv1a64:{:016x}", fnv(&npy)),
            "axes": t.axis_names().map(|n| n.iter().map(|s| s.to_string()).collect::<Vec<_>>()),
        });
        let main =
            crate::serde_json::to_vec_pretty(&doc).map_err(|e| invalid_file(e.to_string()))?;
        Ok(vec![
            ResourceFile {
                name: format!("{stem}{SUFFIX}"),
                bytes: main,
            },
            ResourceFile {
                name: data_name,
                bytes: npy,
            },
        ])
    }

    fn version_of(&self, main: &[u8]) -> Result<u32, ResourceError> {
        let doc: crate::serde_json::Value = crate::serde_json::from_slice(main)
            .map_err(|e| invalid_file(format!("not JSON: {e}")))?;
        if doc.get("format").and_then(|f| f.as_str()) != Some(FILE_FORMAT) {
            return Err(invalid_file(format!("not an {FILE_FORMAT} file")));
        }
        doc.get("format_version")
            .and_then(crate::serde_json::Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .filter(|v| *v > 0)
            .ok_or_else(|| invalid_file("`format_version` must be a positive integer".into()))
    }

    fn decode(
        &self,
        main: &[u8],
        companion: &mut dyn FnMut(&str) -> Result<Vec<u8>, ResourceError>,
    ) -> Result<Value, ResourceError> {
        let doc: crate::serde_json::Value = crate::serde_json::from_slice(main)
            .map_err(|e| invalid_file(format!("not JSON: {e}")))?;
        let text = |key: &str| {
            doc.get(key)
                .and_then(|v| v.as_str())
                .ok_or_else(|| invalid_file(format!("`{key}` is missing")))
        };
        let npy = companion(text("data")?)?;
        let expected = text("checksum")?;
        let actual = format!("fnv1a64:{:016x}", fnv(&npy));
        if expected != actual {
            return Err(ResourceError::new(
                "checksum-mismatch",
                format!("the data file's checksum is {actual}, the file records {expected}"),
            ));
        }
        let mut t =
            Tensor::from_npy(&npy).map_err(|e| ResourceError::new(e.code(), e.to_string()))?;
        let element = text("element")?;
        if t.element().name() != element {
            return Err(invalid_file(format!(
                "the file says {element}, the data is {}",
                t.element()
            )));
        }
        let shape: Option<Vec<usize>> = doc.get("shape").and_then(|s| {
            s.as_array()?
                .iter()
                .map(|d| d.as_u64().map(|d| d as usize))
                .collect()
        });
        if shape.as_deref() != Some(t.shape()) {
            return Err(invalid_file(
                "the recorded shape differs from the data".into(),
            ));
        }
        if let Some(axes) = doc.get("axes").and_then(|a| a.as_array()) {
            let names: Vec<Arc<str>> = axes
                .iter()
                .map(|a| a.as_str().map(Arc::from))
                .collect::<Option<_>>()
                .ok_or_else(|| invalid_file("`axes` must be names".into()))?;
            t = t
                .with_axis_names(names)
                .map_err(|e| invalid_file(e.to_string()))?;
        }
        Ok(Value::Tensor(t))
    }

    fn summarize(&self, value: &Value) -> ResourceSummary {
        let mut details = std::collections::BTreeMap::new();
        if let Value::Tensor(t) = value {
            details.insert("element".to_owned(), t.element().name().to_owned());
            details.insert("shape".to_owned(), format!("{:?}", t.shape()));
            details.insert("bytes".to_owned(), t.byte_len().to_string());
            // Inspecting a file reads it completely anyway: its statistics
            // cost one more pass and spare a run to learn the value range.
            if let Ok(s) = t.statistics() {
                let mut put = |k: &str, v: Option<f64>| {
                    if let Some(v) = v {
                        details.insert(k.to_owned(), v.to_string());
                    }
                };
                put("min", s.min);
                put("max", s.max);
                put("mean", s.mean);
                put("std_dev", s.std_dev);
                details.insert("nan".to_owned(), s.nan.to_string());
                details.insert("infinite".to_owned(), s.infinite.to_string());
            }
        }
        ResourceSummary {
            tables: Vec::new(),
            name: None,
            checksum: None,
            details,
        }
    }
}

/// The resource format of `core.tensor`, loaded in a workflow by
/// `core.tensor.load`.
pub fn resource_format() -> ResourceFormatDefinition {
    ResourceFormatDefinition::new(
        core_types::TENSOR,
        FILE_FORMAT,
        FILE_FORMAT_VERSION,
        SUFFIX,
        "A tensor: a JSON description (element type, shape, axis names, checksum) with the \
         elements in a NumPy `.npy` file beside it.",
        Arc::new(TensorCodec),
    )
    .with_max_bytes(1024 * 1024 * 1024)
    .with_loader(LOAD_NODE, PortId::from_static("path"))
}

fn load(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let path: Arc<str> = ctx.input("path")?;
    let full = ctx.resolve_path(&path);
    let read = crate::persistence::read_resource(&resource_format(), &full).map_err(|e| {
        let code = match e.code {
            "resource-not-found" => "tensor-not-found",
            other => other,
        };
        NodeError::invalid_input(format!("tensor `{}`: {}", full.display(), e.message))
            .with_code(code)
    })?;
    for file in read.files {
        ctx.depends_on(file);
    }
    ctx.set_output("tensor", read.value)
}

/// Registers the format and its loader (called by the core extension).
pub(crate) fn register(r: &mut Registrar) {
    r.register_resource_format(resource_format());
    r.register_node(
        NodeDefinition::new(LOAD_NODE, "Load Tensor")
            .with_description(
                "Loads a tensor saved as a `*.ovtensor.json` file with its `.npy` data beside \
                 it (`ov resource export`). Relative paths resolve against the run's base \
                 directory. The data is checked against the recorded checksum \
                 (`checksum-mismatch`); a missing file is `tensor-not-found`.",
            )
            .with_category("Tensor")
            .with_input(
                InputDefinition::new(PortId::from_static("path"), "Path", core_types::STRING)
                    .with_description("The `*.ovtensor.json` file."),
            )
            .with_output(
                OutputDefinition::new(PortId::from_static("tensor"), "Tensor", core_types::TENSOR)
                    .with_description("The tensor."),
            ),
        stateless(load),
    );
}
