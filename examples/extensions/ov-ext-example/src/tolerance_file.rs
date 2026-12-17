//! Tolerances saved as files: the SDK's resource formats (ADR 0042) used by
//! a third-party extension with `ov-core` as its only dependency.
//!
//! `example.tolerance` values are written as `*.ovtolerance.json` and read
//! back by the node `example.tolerance.load`. The host does the file work
//! (`ov resource export`, the MCP tool, the desktop's Save as file); this
//! extension only turns values into bytes and back, and checks what it
//! reads.
//!
//! A tolerance can also be created from a drawing callout in a text file
//! (`12.5 +0.1 -0.05`, `12.5 ± 0.1`): a resource source (SDK 0.10,
//! ADR 0057) used by `ov resource create`, the MCP tool and the desktop.

use std::sync::Arc;

use ov_core::serde_json::{self, json};
use ov_core::{
    ExecContext, FieldId, InputDefinition, NodeDefinition, NodeError, NodeTypeId, OutputDefinition,
    PortId, Registrar, ResourceCodec, ResourceDifference, ResourceError, ResourceFile,
    ResourceFormatDefinition, ResourceSource, ResourceSourceDescription, ResourceSummary,
    SourceRequest, SummaryTable, Value, core_types, read_resource,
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
        let rows = [
            ("nominal", part(value, "nominal")),
            ("minus", part(value, "minus")),
            ("plus", part(value, "plus")),
        ]
        .into_iter()
        .filter_map(|(k, v)| v.map(|v| vec![k.to_owned(), v.to_string()]));
        ResourceSummary {
            tables: vec![SummaryTable::new("Tolerance", &["part", "value"], rows)],
            name: None,
            checksum: None,
            details,
        }
    }

    /// Says what a difference means for parts: another limit accepts more of
    /// them, or fewer (SDK 0.15).
    fn compare(&self, before: &Value, after: &Value) -> Option<Vec<ResourceDifference>> {
        let limits = |v: &Value| {
            let (nominal, minus, plus) = (part(v, "nominal")?, part(v, "minus")?, part(v, "plus")?);
            Some((nominal, minus, plus))
        };
        let ((n0, m0, p0), (n1, m1, p1)) = (limits(before)?, limits(after)?);
        let mut all = Vec::new();
        let mut note = |what: &str, a: f64, b: f64, meaning: Option<&str>| {
            if a.to_bits() != b.to_bits() {
                all.push(ResourceDifference {
                    what: what.to_owned(),
                    before: Some(a.to_string()),
                    after: Some(b.to_string()),
                    meaning: meaning.map(str::to_owned),
                });
            }
        };
        note("nominal", n0, n1, Some("other parts are right"));
        let wider = |wider: bool| {
            Some(if wider {
                "accepts more"
            } else {
                "accepts fewer"
            })
        };
        note("minus", m0, m1, wider(m1 > m0));
        note("plus", p0, p1, wider(p1 > p0));
        Some(all)
    }
}

/// Creates a tolerance from a drawing callout: `nominal +plus -minus` or
/// `nominal ± deviation` on line `line` (from 1) of a text file.
struct CalloutSource;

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

/// Parses `12.5 +0.1 -0.05` or `12.5 ± 0.1` (also `+/-`).
pub fn parse_callout(text: &str) -> Result<Value, ResourceError> {
    let bad = || {
        ResourceError::new(
            "invalid-callout",
            format!("`{text}` is not a callout like `12.5 +0.1 -0.05` or `12.5 ± 0.1`"),
        )
    };
    let number = |t: &str| {
        t.parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(bad)
    };
    let words: Vec<&str> = text.split_whitespace().collect();
    match words.as_slice() {
        [n, sym, d] if *sym == "±" || *sym == "+/-" => {
            let d = number(d)?;
            if d < 0.0 {
                return Err(bad());
            }
            Ok(tolerance(number(n)?, d, d))
        }
        [n, p, m] if p.starts_with('+') && m.starts_with('-') => {
            let plus = number(&p[1..])?;
            let minus = number(&m[1..])?;
            if plus < 0.0 || minus < 0.0 {
                return Err(bad());
            }
            Ok(tolerance(number(n)?, minus, plus))
        }
        _ => Err(bad()),
    }
}

impl ResourceSource for CalloutSource {
    /// SDK 0.11: a workflow that checks a measured value against the
    /// tolerance, to try a tolerance file on its own. Output types are left
    /// to the host, which reads them from the nodes' definitions.
    fn starter(
        &self,
        request: &ov_core::StarterRequest<'_>,
    ) -> Option<Result<serde_json::Value, ResourceError>> {
        Some(Ok(json!({
            "format": "openvision.workflow",
            "format_version": 5,
            "name": "Check a value against a tolerance",
            "description": "Whether a measured value lies within the tolerance file's limits.",
            "inputs": {"measured": {"type": "core.float", "description": "The measured value.", "default": 0.0}},
            "outputs": {
                "within": {"description": "The value lies within the limits.", "source": {"node": "check", "port": "result"}},
                "deviation": {"description": "Signed deviation from the nominal.", "source": {"node": "deviation", "port": "result"}}
            },
            "nodes": {
                "load": {"type": "example.tolerance.load", "type_version": 1, "inputs": {"path": {"const": request.path}}},
                "check": {"type": "std.value.identity", "type_version": 1, "inputs": {"value": {"expression": "example.within(@measured, example.limits($load.tolerance, 0.0))"}}},
                "deviation": {"type": "std.value.identity", "type_version": 1, "inputs": {"value": {"expression": "example.deviation(@measured, $load.tolerance)"}}}
            }
        })))
    }

    fn create(&self, request: &mut SourceRequest<'_>) -> Result<Value, ResourceError> {
        let line = match request.options.get("line") {
            None | Some(serde_json::Value::Null) => 1,
            Some(v) => v.as_u64().filter(|l| *l >= 1).ok_or_else(|| {
                ResourceError::new("invalid-resource-options", "`line` counts from 1")
            })?,
        };
        let text = std::str::from_utf8(&request.bytes)
            .map_err(|_| ResourceError::new("invalid-callout", "the file is not UTF-8 text"))?;
        let chosen = text
            .lines()
            .nth(usize::try_from(line - 1).unwrap_or(usize::MAX))
            .ok_or_else(|| {
                ResourceError::new(
                    "invalid-callout",
                    format!("`{}` has no line {line}", request.file_name),
                )
            })?;
        parse_callout(chosen.trim())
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
    .with_source(
        ResourceSourceDescription {
            suffixes: vec![".txt".into()],
            description: "A drawing callout in a text file: `12.5 +0.1 -0.05` or `12.5 ± 0.1`."
                .into(),
            options: json!({
                "type": "object",
                "properties": {
                    "line": {"type": "integer", "minimum": 1, "default": 1,
                             "description": "The line of the file holding the callout."}
                }
            }),
            // SDK 0.11: named option sets, shown in full where a resource
            // is created.
            presets: vec![ov_core::SourcePreset::new(
                "second_line",
                "Callout under a title",
                "A drawing note whose first line is a title and whose second holds the callout.",
                json!({"line": 2}),
            )],
        },
        Arc::new(CalloutSource),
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
        .with_input(
            InputDefinition::new(PortId::from_static("path"), "Path", core_types::STRING)
                .naming_file(&[".ovtolerance.json"]),
        )
        .with_output(OutputDefinition::new(
            PortId::from_static("tolerance"),
            "Tolerance",
            TOLERANCE,
        ))
        // The result depends on the file, which `resolve_path` names: it may
        // be kept for as long as the file stays what it was.
        .with_capabilities(ov_core::Capabilities::READS_FILES),
        ov_core::stateless(load),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use ov_core::Registry;

    #[test]
    fn a_tolerance_is_created_from_a_drawing_callout() {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&crate::ExampleExtension).unwrap();
        let format = registry.resource_format(&TOLERANCE).unwrap();
        let description = format.format.source.clone().unwrap();
        assert_eq!(description.suffixes, vec![".txt".to_owned()]);
        let source = format.source.clone().unwrap();
        let backends = registry.inference_backends();
        let create = |text: &str, options: serde_json::Value| {
            let mut request = SourceRequest {
                file_name: "callouts.txt",
                bytes: text.as_bytes().to_vec(),
                options: &options,
                companion: Arc::new(|_: &str| Err(ResourceError::new("none", "none"))),
                backends: &backends,
            };
            source.create(&mut request)
        };
        let value = create("width: see below\n12.5 +0.1 -0.05\n", json!({"line": 2})).unwrap();
        assert_eq!(
            format!("{value:?}"),
            format!("{:?}", tolerance(12.5, 0.05, 0.1))
        );
        let value = create("3 ± 0.2", json!({})).unwrap();
        assert_eq!(
            format!("{value:?}"),
            format!("{:?}", tolerance(3.0, 0.2, 0.2))
        );
        assert_eq!(
            create("12.5", json!({})).unwrap_err().code,
            "invalid-callout"
        );
        assert_eq!(
            create("1 +-1 -1", json!({})).unwrap_err().code,
            "invalid-callout"
        );
        assert_eq!(
            create("1 ± 1", json!({"line": 4})).unwrap_err().code,
            "invalid-callout"
        );
        assert_eq!(
            create("1 ± 1", json!({"line": 0})).unwrap_err().code,
            "invalid-resource-options"
        );
        let summary = format.codec.summarize(&tolerance(3.0, 0.2, 0.1));
        assert_eq!(
            summary.tables[0].rows[0],
            vec!["nominal".to_owned(), "3".to_owned()]
        );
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
