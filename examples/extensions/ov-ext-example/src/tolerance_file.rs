//! Tolerances saved as files: the SDK's resource formats (ADR 0042) used by
//! a third-party extension with `ov-core` as its only dependency.
//!
//! `example.tolerance` values are written as `*.ovtolerance.json` and read
//! back by the node `example.tolerance.load`. The host does the file work
//! (`ov resource export`, the MCP tool, the desktop's Save as file); this
//! extension only turns values into bytes and back, and checks what it
//! reads.

use std::sync::Arc;

use ov_core::serde_json::{self, json};
use ov_core::{
    ExecContext, FieldId, InputDefinition, NodeDefinition, NodeError, NodeTypeId, OutputDefinition,
    PortId, Registrar, ResourceCodec, ResourceError, ResourceFile, ResourceFormatDefinition,
    ResourceSummary, Value, core_types, read_resource,
};

use crate::dimensions::TOLERANCE;

const FORMAT: &str = "example.tolerance";
const VERSION: u32 = 1;
const SUFFIX: &str = ".ovtolerance.json";

struct ToleranceCodec;

fn part(value: &Value, name: &str) -> Option<f64> {
    match value.as_struct()?.field(name)? {
        Value::Float(v) => Some(*v),
        _ => None,
    }
}

fn invalid(message: impl Into<String>) -> ResourceError {
    ResourceError::new("invalid-tolerance-file", message)
}

impl ResourceCodec for ToleranceCodec {
    fn encode(&self, value: &Value, stem: &str) -> Result<Vec<ResourceFile>, ResourceError> {
        let get = |name| {
            part(value, name).ok_or_else(|| {
                ResourceError::new("type-mismatch", "a tolerance is needed".to_owned())
            })
        };
        let document = json!({
            "format": FORMAT,
            "format_version": VERSION,
            "nominal": get("nominal")?,
            "minus": get("minus")?,
            "plus": get("plus")?,
        });
        let text = serde_json::to_string_pretty(&document)
            .map_err(|e| ResourceError::new("write-failed", e.to_string()))?;
        Ok(vec![ResourceFile {
            name: format!("{stem}{SUFFIX}"),
            bytes: (text + "\n").into_bytes(),
        }])
    }

    fn version_of(&self, main: &[u8]) -> Result<u32, ResourceError> {
        let doc: serde_json::Value =
            serde_json::from_slice(main).map_err(|e| invalid(format!("not JSON: {e}")))?;
        if doc.get("format").and_then(serde_json::Value::as_str) != Some(FORMAT) {
            return Err(invalid(format!("not an {FORMAT} file")));
        }
        doc.get("format_version")
            .and_then(serde_json::Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| invalid("no format version"))
    }

    fn decode(
        &self,
        main: &[u8],
        _companion: &mut dyn FnMut(&str) -> Result<Vec<u8>, ResourceError>,
    ) -> Result<Value, ResourceError> {
        let doc: serde_json::Value =
            serde_json::from_slice(main).map_err(|e| invalid(format!("not JSON: {e}")))?;
        let number = |name: &str| {
            doc.get(name)
                .and_then(serde_json::Value::as_f64)
                .filter(|v| v.is_finite())
                .ok_or_else(|| invalid(format!("`{name}` must be a finite number")))
        };
        let (nominal, minus, plus) = (number("nominal")?, number("minus")?, number("plus")?);
        if minus < 0.0 || plus < 0.0 {
            return Err(invalid("the permitted deviations must not be negative"));
        }
        Ok(Value::structure(
            TOLERANCE,
            vec![
                (FieldId::from_static("nominal"), Value::Float(nominal)),
                (FieldId::from_static("minus"), Value::Float(minus)),
                (FieldId::from_static("plus"), Value::Float(plus)),
            ],
        ))
    }

    fn summarize(&self, value: &Value) -> ResourceSummary {
        let mut details = std::collections::BTreeMap::new();
        if let (Some(n), Some(m), Some(p)) = (
            part(value, "nominal"),
            part(value, "minus"),
            part(value, "plus"),
        ) {
            details.insert("interval".to_owned(), format!("[{}, {}]", n - m, n + p));
        }
        ResourceSummary {
            name: None,
            checksum: None,
            details,
        }
    }
}

fn format() -> ResourceFormatDefinition {
    ResourceFormatDefinition::new(
        TOLERANCE,
        FORMAT,
        VERSION,
        SUFFIX,
        "A tolerance as JSON: nominal, minus and plus.",
        Arc::new(ToleranceCodec),
    )
    .with_max_bytes(64 * 1024)
    .with_loader(
        NodeTypeId::from_static("example.tolerance.load"),
        PortId::from_static("path"),
    )
}

fn load(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let path: Arc<str> = ctx.input("path")?;
    let full = ctx.resolve_path(&path);
    let read = read_resource(&format(), &full)
        .map_err(|e| NodeError::invalid_input(e.message).with_code(e.code))?;
    ctx.set_output("tolerance", read.value)
}

pub(crate) fn register(r: &mut Registrar) {
    r.register_resource_format(format());
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("example.tolerance.load"),
            "Load Tolerance",
        )
        .with_description(
            "Reads a tolerance saved as `*.ovtolerance.json` (relative paths from the workflow's \
             folder). Fails with `resource-not-found` or `invalid-tolerance-file`.",
        )
        .with_category("Dimensions/Example")
        .with_input(InputDefinition::new(
            PortId::from_static("path"),
            "Path",
            core_types::STRING,
        ))
        .with_output(OutputDefinition::new(
            PortId::from_static("tolerance"),
            "Tolerance",
            TOLERANCE,
        ))
        // Reads the file system: results depend on external state.
        .with_capabilities(ov_core::Capabilities {
            stateful: false,
            deterministic: false,
            side_effects: false,
        }),
        ov_core::stateless(load),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use ov_core::Registry;

    fn tolerance(nominal: f64, minus: f64, plus: f64) -> Value {
        Value::structure(
            TOLERANCE,
            vec![
                (FieldId::from_static("nominal"), Value::Float(nominal)),
                (FieldId::from_static("minus"), Value::Float(minus)),
                (FieldId::from_static("plus"), Value::Float(plus)),
            ],
        )
    }

    #[test]
    fn a_tolerance_round_trips_through_its_files() {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&crate::ExampleExtension).unwrap();
        let format = registry.resource_format(&TOLERANCE).unwrap();
        assert_eq!(format.format.suffix, SUFFIX);
        let loader = format.format.loader.clone().unwrap();
        assert_eq!(loader.node.as_str(), "example.tolerance.load");
        let described = registry.type_def(&TOLERANCE).unwrap();
        assert_eq!(described.resource.as_ref().unwrap().format, FORMAT);

        let dir = std::env::temp_dir().join(format!("ov-ext-tolerance-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let files = ToleranceCodec
            .encode(&tolerance(10.0, 0.1, 0.2), "width")
            .unwrap();
        assert_eq!(files.len(), 1);
        let path = dir.join(&files[0].name);
        std::fs::write(&path, &files[0].bytes).unwrap();
        let read = read_resource(format, &path).unwrap();
        assert_eq!(
            format!("{:?}", read.value),
            format!("{:?}", tolerance(10.0, 0.1, 0.2))
        );
        assert_eq!(read.version, 1);
        // A negative deviation is refused when read.
        std::fs::write(&path, r#"{"format": "example.tolerance", "format_version": 1, "nominal": 1, "minus": -1, "plus": 0}"#).unwrap();
        assert_eq!(
            read_resource(format, &path).unwrap_err().code,
            "invalid-tolerance-file"
        );
        // A newer version is refused before it is decoded.
        std::fs::write(
            &path,
            r#"{"format": "example.tolerance", "format_version": 9}"#,
        )
        .unwrap();
        assert_eq!(
            read_resource(format, &path).unwrap_err().code,
            "incompatible-resource-version"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
