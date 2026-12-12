//! The OpenCV node generator (docs/opencv-node-generation.md).
//!
//! Inputs, all checked in:
//! - `nodes.json`: curated specifications of generated nodes (ports,
//!   parameters, ranges, enums, the OpenCV call, behaviour checks);
//! - `coverage.json`: curated statuses of everything else (custom adapters,
//!   excluded and planned operations, with reasons);
//! - `inventory/opencv-<version>.json`: what the bindings offer
//!   (`examples/inventory.rs`).
//!
//! Outputs, never edited by hand:
//! - `src/generated.rs`: enum types, node definitions, adapters,
//!   registration and the list of node types;
//! - `tests/generated_nodes.rs`: behaviour tests for every generated node;
//! - `coverage-report.json`: every inventoried operation with its status;
//! - `docs/opencv-coverage.md`: the same for people.
//!
//! Everything is a pure function of the inputs: maps are sorted, nothing
//! depends on time, paths or the machine. A test regenerates and compares
//! (`OV_UPDATE_GENERATED=1` writes instead).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde::Deserialize;
use serde_json::Value as Json;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Specs {
    pub format: String,
    pub format_version: u32,
    pub enums: Vec<EnumSpec>,
    pub nodes: Vec<NodeSpec>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnumSpec {
    pub id: String,
    pub name: String,
    pub description: String,
    pub variants: Vec<VariantSpec>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VariantSpec {
    pub id: String,
    pub name: String,
    pub value: String,
    pub description: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeSpec {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub module: String,
    pub operation: String,
    pub binding: String,
    pub formats: Vec<String>,
    pub output_format: String,
    pub params: Vec<ParamSpec>,
    #[serde(default)]
    pub validate: Vec<Rule>,
    #[serde(default)]
    pub prelude: Vec<String>,
    pub call: String,
    #[serde(default)]
    pub uniform: Option<Uniform>,
    /// The operation reads every pixel by itself and never extends borders:
    /// padded rows may be lent as a view (`lend_pointwise`).
    #[serde(default)]
    pub pointwise: bool,
    /// A second image combined pixel by pixel with the first (`src2` in
    /// the call): same format, size and placement (`require_aligned`).
    #[serde(default)]
    pub second_input: Option<PortSpec>,
    /// For operations that move pixels: an `Affine2` expression mapping
    /// output pixel coordinates to input ones (`w`, `h`, `ow`, `oh` are
    /// the sizes as f64); the output's placement is composed from it.
    #[serde(default)]
    pub geometry: Option<String>,
    /// `false` for operations that only measure (statistics).
    #[serde(default = "yes")]
    pub image_output: bool,
    /// Values computed after the call (`returned` is the call's result).
    #[serde(default)]
    pub results: Vec<ResultSpec>,
    /// What of the operation the node does not cover (the report lists
    /// the operation as partial with this note).
    #[serde(default)]
    pub limits: Option<String>,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortSpec {
    pub id: String,
    pub name: String,
    pub description: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResultSpec {
    pub id: String,
    pub name: String,
    pub description: String,
    /// `float`, `int` or `bool`.
    #[serde(rename = "type")]
    pub ty: String,
    /// A Rust expression of that type.
    pub value: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParamSpec {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub ty: String,
    #[serde(default, rename = "enum")]
    pub enumeration: Option<String>,
    pub default: Json,
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
    #[serde(default)]
    pub odd: bool,
    #[serde(default)]
    pub advanced: bool,
    pub description: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub when: String,
    pub code: String,
    pub message: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Uniform {
    #[serde(rename = "in")]
    pub input: f64,
    /// Every output pixel (image outputs).
    #[serde(default)]
    pub out: Option<f64>,
    /// Expected results, by id.
    #[serde(default)]
    pub results: BTreeMap<String, f64>,
}

/// Pixel formats by their serialized name, as Rust paths.
const FORMATS: &[(&str, &str)] = &[
    ("gray8", "PixelFormat::Gray8"),
    ("gray16", "PixelFormat::Gray16"),
    ("gray32s", "PixelFormat::Gray32S"),
    ("gray32f", "PixelFormat::Gray32F"),
    ("rgb8", "PixelFormat::Rgb8"),
    ("rgba8", "PixelFormat::Rgba8"),
];

fn format_path(name: &str) -> Result<&'static str, String> {
    FORMATS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, p)| *p)
        .ok_or_else(|| format!("`{name}` is not a pixel format"))
}

fn lit(text: &str) -> String {
    format!("{text:?}")
}

fn float_lit(value: f64) -> String {
    let text = format!("{value:?}");
    if text.contains('.') || text.contains('e') {
        text
    } else {
        format!("{text}.0")
    }
}

fn option_lit(value: Option<f64>) -> String {
    value.map_or("None".into(), |v| format!("Some({})", float_lit(v)))
}

fn fn_name(id: &str) -> String {
    id.replace(['.', '-'], "_")
}

/// `{param}` → the adapter's local variable of that parameter. Only a
/// lower-case identifier between braces is a placeholder; other braces are
/// Rust code.
fn substitute(template: &str, params: &[ParamSpec]) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let end = after.find('}');
        let name = end.map(|end| &after[..end]);
        match name {
            Some(name)
                if !name.is_empty()
                    && name
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') =>
            {
                if !params.iter().any(|p| p.id == name) {
                    return Err(format!("`{{{name}}}` in `{template}` is not a parameter"));
                }
                write!(out, "p_{name}").map_err(|e| e.to_string())?;
                rest = &after[name.len() + 1..];
            }
            _ => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    Ok(out)
}

fn check_id(id: &str, what: &str) -> Result<(), String> {
    let ok = !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.');
    if ok {
        Ok(())
    } else {
        Err(format!("{what} `{id}` is not a lower-case identifier"))
    }
}

/// The checks a specification must pass before anything is generated:
/// what is not checked here is not generated.
pub fn check(specs: &Specs, inventory: &Json) -> Result<(), String> {
    if specs.format != "openvision.opencv-nodes" || specs.format_version != 1 {
        return Err("nodes.json is not openvision.opencv-nodes version 1".into());
    }
    let enums: BTreeMap<&str, &EnumSpec> = specs.enums.iter().map(|e| (e.id.as_str(), e)).collect();
    if enums.len() != specs.enums.len() {
        return Err("two enums have the same id".into());
    }
    for e in &specs.enums {
        check_id(&e.id, "enum")?;
        if !e.id.starts_with("opencv.") {
            return Err(format!(
                "enum `{}` must be in the `opencv.` namespace",
                e.id
            ));
        }
        let ids: BTreeSet<&str> = e.variants.iter().map(|v| v.id.as_str()).collect();
        if ids.len() != e.variants.len() || e.variants.is_empty() {
            return Err(format!("enum `{}` has no or duplicate variants", e.id));
        }
        for v in &e.variants {
            check_id(&v.id, "variant")?;
        }
    }
    let mut seen = BTreeSet::new();
    for node in &specs.nodes {
        check_id(&node.id, "node")?;
        if !node.id.starts_with(&format!("opencv.{}.", node.module)) {
            return Err(format!(
                "node `{}` must be in `opencv.{}.`",
                node.id, node.module
            ));
        }
        if !seen.insert(node.id.as_str()) {
            return Err(format!("node `{}` is specified twice", node.id));
        }
        // The operation and its binding exist in the inventory.
        let function = &inventory["modules"][&node.module]["function_list"][&node.operation];
        let bound = function["rust"].as_array().is_some_and(|names| {
            names
                .iter()
                .any(|n| n == &Json::String(node.binding.clone()))
        });
        if !bound {
            return Err(format!(
                "node `{}`: `{}::{}` is not bound as `{}` in the inventory",
                node.id, node.module, node.operation, node.binding
            ));
        }
        if !node.call.contains(&format!("::{}(", node.binding)) {
            return Err(format!(
                "node `{}`: the call does not call `{}`",
                node.id, node.binding
            ));
        }
        if node.formats.is_empty() {
            return Err(format!("node `{}` accepts no format", node.id));
        }
        for f in &node.formats {
            format_path(f)?;
        }
        if node.output_format != "same" {
            format_path(&node.output_format)?;
        }
        let mut ids = BTreeSet::new();
        for p in &node.params {
            check_id(&p.id, "parameter")?;
            if p.id == "image" || !ids.insert(p.id.as_str()) {
                return Err(format!(
                    "node `{}`: parameter `{}` is repeated or reserved",
                    node.id, p.id
                ));
            }
            let fits = |v: f64| p.min.is_none_or(|m| v >= m) && p.max.is_none_or(|m| v <= m);
            match p.ty.as_str() {
                "int" => {
                    let d = p
                        .default
                        .as_i64()
                        .ok_or(format!("{}: integer default", p.id))?;
                    if !fits(d as f64) || (p.odd && d % 2 == 0) {
                        return Err(format!(
                            "node `{}`: default of `{}` is not allowed",
                            node.id, p.id
                        ));
                    }
                }
                "float" => {
                    let d = p
                        .default
                        .as_f64()
                        .ok_or(format!("{}: number default", p.id))?;
                    if !fits(d) {
                        return Err(format!(
                            "node `{}`: default of `{}` is out of range",
                            node.id, p.id
                        ));
                    }
                }
                "bool" => {
                    p.default
                        .as_bool()
                        .ok_or(format!("{}: boolean default", p.id))?;
                }
                "enum" => {
                    let e = p
                        .enumeration
                        .as_deref()
                        .and_then(|id| enums.get(id))
                        .ok_or(format!("node `{}`: `{}` names no enum", node.id, p.id))?;
                    let d = p
                        .default
                        .as_str()
                        .ok_or(format!("{}: variant default", p.id))?;
                    if !e.variants.iter().any(|v| v.id == d) {
                        return Err(format!(
                            "node `{}`: `{d}` is not a variant of `{}`",
                            node.id, e.id
                        ));
                    }
                }
                other => {
                    return Err(format!(
                        "node `{}`: unknown parameter type `{other}`",
                        node.id
                    ));
                }
            }
            if p.ty != "int" && p.odd {
                return Err(format!("node `{}`: only integers can be odd", node.id));
            }
        }
        for rule in &node.validate {
            substitute(&rule.when, &node.params)?;
            check_id(&rule.code.replace('-', "_"), "code")?;
        }
        let mut ports: BTreeSet<&str> = node.params.iter().map(|p| p.id.as_str()).collect();
        if let Some(second) = &node.second_input {
            check_id(&second.id, "input")?;
            if second.id == "image" || !ports.insert(second.id.as_str()) {
                return Err(format!(
                    "node `{}`: input `{}` clashes with a port",
                    node.id, second.id
                ));
            }
        }
        let mut outputs = BTreeSet::from(["image"]);
        for r in &node.results {
            check_id(&r.id, "output")?;
            if !outputs.insert(r.id.as_str()) {
                return Err(format!("node `{}`: output `{}` is repeated", node.id, r.id));
            }
            if !["float", "int", "bool", "point"].contains(&r.ty.as_str()) {
                return Err(format!(
                    "node `{}`: result `{}` has unknown type `{}`",
                    node.id, r.id, r.ty
                ));
            }
            substitute(&r.value, &node.params)?;
        }
        if !node.image_output && (node.results.is_empty() || node.geometry.is_some()) {
            return Err(format!(
                "node `{}`: without an image output it needs results and no geometry",
                node.id
            ));
        }
        if let Some(g) = &node.geometry {
            substitute(g, &node.params)?;
        }
        if let Some(u) = &node.uniform {
            if node.image_output != u.out.is_some() {
                return Err(format!(
                    "node `{}`: `uniform.out` is needed exactly when there is an image output",
                    node.id
                ));
            }
            for id in u.results.keys() {
                if !node.results.iter().any(|r| &r.id == id) {
                    return Err(format!(
                        "node `{}`: `uniform.results` names no result `{id}`",
                        node.id
                    ));
                }
            }
        }
        substitute(&node.call, &node.params)?;
        for line in &node.prelude {
            substitute(line, &node.params)?;
        }
    }
    Ok(())
}

const HEADER: &str = "// @generated by crates/ov-opencv/tools/codegen.rs from nodes.json.\n// Do not edit: change nodes.json and run\n//   OV_UPDATE_GENERATED=1 cargo test -p ov-opencv --test generation\n";

/// The node types of the extension: generated ones and those of
/// `coverage.json` with a custom adapter.
pub fn node_types(specs: &Specs, coverage: &Json) -> BTreeSet<String> {
    let mut ids: BTreeSet<String> = specs.nodes.iter().map(|n| n.id.clone()).collect();
    for op in coverage["operations"].as_array().into_iter().flatten() {
        ids.extend(coverage_nodes(op));
    }
    ids
}

/// The nodes of a `coverage.json` entry: `node` (one) or `nodes` (several,
/// when one operation backs a family of nodes).
fn coverage_nodes(op: &Json) -> Vec<String> {
    let mut nodes: Vec<String> = op["node"].as_str().map(str::to_owned).into_iter().collect();
    for node in op["nodes"].as_array().into_iter().flatten() {
        if let Some(node) = node.as_str() {
            nodes.push(node.to_owned());
        }
    }
    nodes
}

pub fn generate_rust(specs: &Specs, coverage: &Json) -> Result<String, String> {
    let mut o = String::from(HEADER);
    o.push_str("//\n// Node types, definitions and adapters of the generated OpenCV nodes.\n\n");
    o.push_str("/// Every node type of the extension (generated and custom adapters).\n");
    o.push_str("pub const NODE_TYPES: &[&str] = &[\n");
    for id in node_types(specs, coverage) {
        writeln!(o, "    {},", lit(&id)).map_err(|e| e.to_string())?;
    }
    o.push_str("];\n\n");
    o.push_str("#[cfg(feature = \"native\")]\npub use native::register;\n\n");
    o.push_str("#[cfg(feature = \"native\")]\nmod native {\n");
    o.push_str("    use opencv::core::{self, Mat};\n    use opencv::{imgproc, photo};\n");
    o.push_str("    use ov_core::{\n        Affine2, EnumVariant, ExecContext, Image, InputDefinition, Literal, NodeDefinition, NodeError, NodeTypeId,\n        OutputDefinition, PixelFormat, PortId, Registrar, TypeDefinition, TypeId, VariantId, core_types,\n        stateless,\n    };\n\n");
    o.push_str("    use crate::adapter::{float_param, int_param, invalid, require_aligned, require_odd, unknown_variant};\n");
    o.push_str("    use crate::interop::{image_from_mat, lend, lend_pointwise, opencv_error, require_format};\n\n");
    let enums: BTreeMap<&str, &EnumSpec> = specs.enums.iter().map(|e| (e.id.as_str(), e)).collect();
    for node in &specs.nodes {
        let f = fn_name(&node.id);
        writeln!(
            o,
            "    fn {f}(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {{"
        )
        .map_err(|e| e.to_string())?;
        o.push_str("        let input: Image = ctx.input(\"image\")?;\n");
        let formats: Result<Vec<&str>, String> =
            node.formats.iter().map(|f| format_path(f)).collect();
        writeln!(
            o,
            "        require_format(&input, &[{}], {})?;",
            formats?.join(", "),
            lit(&node.name)
        )
        .map_err(|e| e.to_string())?;
        if let Some(second) = &node.second_input {
            writeln!(o, "        let other: Image = ctx.input({})?;\n        require_aligned(&input, &other, {})?;", lit(&second.id), lit(&node.name)).map_err(|e| e.to_string())?;
        }
        for p in &node.params {
            let var = format!("p_{}", p.id);
            match p.ty.as_str() {
                "int" => {
                    writeln!(
                        o,
                        "        let {var} = int_param(ctx, {}, {}, {}, {})?;",
                        lit(&p.id),
                        lit(&p.name),
                        option_lit(p.min),
                        option_lit(p.max)
                    )
                    .map_err(|e| e.to_string())?;
                    if p.odd {
                        writeln!(o, "        require_odd({var}, {})?;", lit(&p.name))
                            .map_err(|e| e.to_string())?;
                    }
                }
                "float" => {
                    writeln!(
                        o,
                        "        let {var} = float_param(ctx, {}, {}, {}, {})?;",
                        lit(&p.id),
                        lit(&p.name),
                        option_lit(p.min),
                        option_lit(p.max)
                    )
                    .map_err(|e| e.to_string())?;
                }
                "bool" => {
                    writeln!(o, "        let {var}: bool = ctx.input({})?;", lit(&p.id))
                        .map_err(|e| e.to_string())?;
                }
                _ => {
                    let e = p
                        .enumeration
                        .as_deref()
                        .and_then(|id| enums.get(id))
                        .ok_or("enum")?;
                    writeln!(
                        o,
                        "        let {var} = match ctx.input_variant({})? {{",
                        lit(&p.id)
                    )
                    .map_err(|e| e.to_string())?;
                    for v in &e.variants {
                        writeln!(o, "            {} => {},", lit(&v.id), v.value)
                            .map_err(|e| e.to_string())?;
                    }
                    writeln!(
                        o,
                        "            other => return Err(unknown_variant({}, other)),",
                        lit(&p.id)
                    )
                    .map_err(|e| e.to_string())?;
                    o.push_str("        };\n");
                }
            }
        }
        for rule in &node.validate {
            writeln!(o, "        if {} {{", substitute(&rule.when, &node.params)?)
                .map_err(|e| e.to_string())?;
            writeln!(
                o,
                "            return Err(invalid({}, {}.to_owned()));",
                lit(&rule.code),
                lit(&rule.message)
            )
            .map_err(|e| e.to_string())?;
            o.push_str("        }\n");
        }
        if node.output_format == "same" {
            o.push_str("        let format = input.format();\n");
        } else {
            writeln!(
                o,
                "        let format = {};",
                format_path(&node.output_format)?
            )
            .map_err(|e| e.to_string())?;
        }
        if !node.image_output {
            o.push_str("        let _ = format;\n");
        }
        let lend = if node.pointwise {
            "lend_pointwise"
        } else {
            "lend"
        };
        let mut names: Vec<String> = Vec::new();
        if node.image_output {
            names.push("output".to_owned());
        }
        names.extend(node.results.iter().map(|r| format!("r_{}", r.id)));
        let pattern = if names.len() == 1 {
            names[0].clone()
        } else {
            format!("({})", names.join(", "))
        };
        writeln!(o, "        let {pattern} = {lend}(&input, |src, _| {{")
            .map_err(|e| e.to_string())?;
        let indent = if node.second_input.is_some() {
            writeln!(o, "            {lend}(&other, |src2, _| {{").map_err(|e| e.to_string())?;
            "                "
        } else {
            "            "
        };
        for line in &node.prelude {
            writeln!(o, "{indent}{}", substitute(line, &node.params)?)
                .map_err(|e| e.to_string())?;
        }
        if node.image_output {
            writeln!(o, "{indent}let mut dst = Mat::default();").map_err(|e| e.to_string())?;
        }
        let call = substitute(&node.call, &node.params)?;
        if node.results.iter().any(|r| r.value.contains("returned")) {
            writeln!(o, "{indent}let returned = {call}.map_err(opencv_error)?;")
                .map_err(|e| e.to_string())?;
        } else {
            writeln!(o, "{indent}{call}.map_err(opencv_error)?;").map_err(|e| e.to_string())?;
        }
        for r in &node.results {
            let ty = match r.ty.as_str() {
                "float" => "f64",
                "int" => "i64",
                "point" => "(f64, f64)",
                _ => "bool",
            };
            writeln!(
                o,
                "{indent}let r_{}: {ty} = {};",
                r.id,
                substitute(&r.value, &node.params)?
            )
            .map_err(|e| e.to_string())?;
        }
        let mut values: Vec<String> = Vec::new();
        if node.image_output {
            values.push("image_from_mat(&dst, format)?".to_owned());
        }
        values.extend(node.results.iter().map(|r| format!("r_{}", r.id)));
        let value = if values.len() == 1 {
            values[0].clone()
        } else {
            format!("({})", values.join(", "))
        };
        if node.image_output && values.len() == 1 {
            writeln!(o, "{indent}image_from_mat(&dst, format)").map_err(|e| e.to_string())?;
        } else {
            writeln!(o, "{indent}Ok({value})").map_err(|e| e.to_string())?;
        }
        if node.second_input.is_some() {
            o.push_str("            })\n");
        }
        o.push_str("        })?;\n");
        for r in &node.results {
            if r.ty == "point" {
                // A pixel index becomes the pixel's centre in the frame.
                writeln!(
                    o,
                    "        ctx.set_output({}, crate::adapter::pixel_point(&input, r_{}))?;",
                    lit(&r.id),
                    r.id
                )
                .map_err(|e| e.to_string())?;
            } else {
                writeln!(o, "        ctx.set_output({}, r_{})?;", lit(&r.id), r.id)
                    .map_err(|e| e.to_string())?;
            }
        }
        if node.image_output {
            if let Some(g) = &node.geometry {
                o.push_str("        // The pixels moved: the input's frame and source, placed by the map\n        // from output to input pixels.\n");
                o.push_str(
                    "        let (w, h) = (f64::from(input.width()), f64::from(input.height()));\n",
                );
                o.push_str("        let (ow, oh) = (f64::from(output.width()), f64::from(output.height()));\n");
                o.push_str("        let _ = (w, h, ow, oh);\n");
                writeln!(
                    o,
                    "        let new_to_old: Affine2 = {};",
                    substitute(g, &node.params)?
                )
                .map_err(|e| e.to_string())?;
                o.push_str("        let spatial = input.spatial().resampled(&new_to_old);\n");
                o.push_str("        ctx.set_output(\"image\", output.derived_from(&input).with_spatial(spatial))\n");
            } else {
                o.push_str(
                    "        // Pixel-preserving: the input's size, frame, origin and source.\n",
                );
                o.push_str("        ctx.set_output(\"image\", output.derived_from(&input))\n");
            }
        } else {
            o.push_str("        Ok(())\n");
        }
        o.push_str("    }\n\n");
    }
    // Registration.
    o.push_str("    pub fn register(registrar: &mut Registrar) {\n");
    for e in &specs.enums {
        writeln!(o, "        registrar.register_type(TypeDefinition::enumeration(\n            TypeId::from_static({}),\n            {},\n            {},\n            vec![", lit(&e.id), lit(&e.name), lit(&e.description)).map_err(|e| e.to_string())?;
        for v in &e.variants {
            writeln!(o, "                EnumVariant::new(VariantId::from_static({}), {}).with_description({}),", lit(&v.id), lit(&v.name), lit(&v.description)).map_err(|e| e.to_string())?;
        }
        o.push_str("            ],\n        ));\n");
    }
    for node in &specs.nodes {
        writeln!(o, "        registrar.register_node(\n            NodeDefinition::new(NodeTypeId::from_static({}), {})", lit(&node.id), lit(&node.name)).map_err(|e| e.to_string())?;
        writeln!(
            o,
            "                .with_description({})",
            lit(&node.description)
        )
        .map_err(|e| e.to_string())?;
        writeln!(o, "                .with_category({})", lit(&node.category))
            .map_err(|e| e.to_string())?;
        let accepted = node.formats.join(", ");
        writeln!(o, "                .with_input(InputDefinition::new(PortId::from_static(\"image\"), \"Image\", core_types::IMAGE).with_description({}))", lit(&format!("Accepted formats: {accepted}; others are refused (unsupported-pixel-format)."))).map_err(|e| e.to_string())?;
        if let Some(second) = &node.second_input {
            writeln!(o, "                .with_input(InputDefinition::new(PortId::from_static({}), {}, core_types::IMAGE).with_description({}))", lit(&second.id), lit(&second.name), lit(&format!("{} Same format, size and placement as Image (format-mismatch, size-mismatch, frame-mismatch).", second.description))).map_err(|e| e.to_string())?;
        }
        for p in &node.params {
            let (ty, default) = match p.ty.as_str() {
                "int" => (
                    "core_types::INT".to_owned(),
                    format!("Literal::Int({})", p.default.as_i64().unwrap_or_default()),
                ),
                "float" => (
                    "core_types::FLOAT".to_owned(),
                    format!(
                        "Literal::Float({})",
                        float_lit(p.default.as_f64().unwrap_or_default())
                    ),
                ),
                "bool" => (
                    "core_types::BOOL".to_owned(),
                    format!("Literal::Bool({})", p.default.as_bool().unwrap_or_default()),
                ),
                _ => (
                    format!(
                        "TypeId::from_static({})",
                        lit(p.enumeration.as_deref().unwrap_or_default())
                    ),
                    format!(
                        "Literal::String({}.into())",
                        lit(p.default.as_str().unwrap_or_default())
                    ),
                ),
            };
            write!(o, "                .with_input(\n                    InputDefinition::new(PortId::from_static({}), {}, {ty})\n                        .with_default({default})", lit(&p.id), lit(&p.name)).map_err(|e| e.to_string())?;
            if (p.ty == "int" || p.ty == "float") && (p.min.is_some() || p.max.is_some()) {
                write!(
                    o,
                    "\n                        .with_range({}, {})",
                    option_lit(p.min),
                    option_lit(p.max)
                )
                .map_err(|e| e.to_string())?;
            }
            if p.advanced {
                o.push_str("\n                        .advanced()");
            }
            writeln!(
                o,
                "\n                        .with_description({}),\n                )",
                lit(&p.description)
            )
            .map_err(|e| e.to_string())?;
        }
        if node.image_output {
            let format = if node.output_format == "same" {
                "Same format as the input".to_owned()
            } else {
                format!("A {} image", node.output_format)
            };
            let out_description = if node.geometry.is_some() {
                format!(
                    "{format}, in the input's frame with the input's source, placed where its pixels came from."
                )
            } else {
                format!("{format}, of the input's size, frame and source.")
            };
            writeln!(o, "                .with_output(OutputDefinition::new(PortId::from_static(\"image\"), \"Image\", core_types::IMAGE).with_description({}))", lit(&out_description)).map_err(|e| e.to_string())?;
        }
        for r in &node.results {
            let ty = match r.ty.as_str() {
                "float" => "core_types::FLOAT",
                "int" => "core_types::INT",
                "point" => "TypeId::from_static(\"std.point2d\")",
                _ => "core_types::BOOL",
            };
            writeln!(o, "                .with_output(OutputDefinition::new(PortId::from_static({}), {}, {ty}).with_description({}))", lit(&r.id), lit(&r.name), lit(&r.description)).map_err(|e| e.to_string())?;
        }
        o.push_str("                ,\n");
        writeln!(
            o,
            "            stateless({}),\n        );",
            fn_name(&node.id)
        )
        .map_err(|e| e.to_string())?;
    }
    o.push_str("    }\n}\n");
    Ok(o)
}

pub fn generate_tests(specs: &Specs) -> Result<String, String> {
    let mut o = String::from(HEADER);
    o.push_str("//\n// Behaviour tests of every generated node, in every accepted format, with\n// rows padded so that strided lending is exercised.\n\n");
    o.push_str("use ov_core::{PixelFormat, Value};\n\nuse super::support::*;\n\n");
    for node in &specs.nodes {
        let f = fn_name(&node.id);
        let id = lit(&node.id);
        let formats: Result<Vec<&str>, String> =
            node.formats.iter().map(|f| format_path(f)).collect();
        let formats = formats?.join(", ");
        let out = if node.output_format == "same" {
            "format".to_owned()
        } else {
            format_path(&node.output_format)?.to_owned()
        };
        // The second image, when there is one: a uniform 50 in the same place.
        let extra = |format: &str| match &node.second_input {
            Some(second) => format!(
                "&[({}, Value::Image(second_of({format}, 0, 0)))]",
                lit(&second.id)
            ),
            None => "&[]".to_owned(),
        };
        let second = match &node.second_input {
            Some(second) => format!("Some({})", lit(&second.id)),
            None => "None".to_owned(),
        };
        write!(o, "#[test]\nfn {f}_keeps_frame_source_and_input() {{\n    for format in [{formats}] {{\n        let input = image_of(format);\n        let before = input.data().to_vec();\n        let outputs = run_outputs({id}, &input, {}).unwrap();\n", extra("format")).map_err(|e| e.to_string())?;
        if node.image_output {
            o.push_str("        let output = image_in(&outputs);\n");
            if node.geometry.is_none() {
                o.push_str("        assert_eq!((output.width(), output.height()), (input.width(), input.height()), \"{format}\");\n");
            }
            write!(o, "        assert_eq!(output.format(), {out}, \"{{format}}\");\n        assert_eq!(output.frame(), input.frame());\n        assert_eq!(output.source(), input.source());\n").map_err(|e| e.to_string())?;
        }
        for r in &node.results {
            writeln!(o, "        result_in(&outputs, {});", lit(&r.id))
                .map_err(|e| e.to_string())?;
        }
        o.push_str("        assert_eq!(input.data(), before.as_slice(), \"the input was changed\");\n    }\n}\n\n");
        writeln!(o, "#[test]\nfn {f}_ignores_row_padding() {{\n    for format in [{formats}] {{\n        assert_padding_is_ignored({id}, format, {second});\n    }}\n}}\n").map_err(|e| e.to_string())?;
        if node.geometry.is_some() {
            writeln!(o, "#[test]\nfn {f}_places_its_result_where_the_pixels_came_from() {{\n    for format in [{formats}] {{\n        assert_square_in_place({id}, format);\n    }}\n}}\n").map_err(|e| e.to_string())?;
        }
        if let Some(u) = &node.uniform {
            write!(o, "#[test]\nfn {f}_maps_a_uniform_image_as_specified() {{\n    for format in [{formats}] {{\n        let outputs = run_outputs({id}, &uniform_of(format, {}), {}).unwrap();\n", float_lit(u.input), extra("format")).map_err(|e| e.to_string())?;
            if let Some(out) = u.out {
                writeln!(
                    o,
                    "        assert_uniform(&image_in(&outputs), {}, format);",
                    float_lit(out)
                )
                .map_err(|e| e.to_string())?;
            }
            for (r, v) in &u.results {
                writeln!(
                    o,
                    "        assert_result(&outputs, {}, {}, format);",
                    lit(r),
                    float_lit(*v)
                )
                .map_err(|e| e.to_string())?;
            }
            o.push_str("    }\n}\n\n");
        }
        let first = format_path(&node.formats[0])?;
        if let Some(p) = node
            .params
            .iter()
            .find(|p| (p.ty == "int" || p.ty == "float") && p.max.is_some())
        {
            let max = p.max.unwrap_or_default();
            let value = if p.ty == "int" {
                format!("Value::Int({})", max as i64 + 1)
            } else {
                format!("Value::Float({})", float_lit(max * 2.0 + 1.0))
            };
            let params = match &node.second_input {
                Some(second) => format!(
                    "&[({}, Value::Image(second_of({first}, 0, 0))), ({}, {value})]",
                    lit(&second.id),
                    lit(&p.id)
                ),
                None => format!("&[({}, {value})]", lit(&p.id)),
            };
            writeln!(o, "#[test]\nfn {f}_refuses_a_parameter_out_of_range() {{\n    let error = run_outputs({id}, &image_of({first}), {params}).unwrap_err();\n    assert_eq!(error.code.as_deref(), Some(\"value-out-of-range\"), \"{{error:?}}\");\n}}\n").map_err(|e| e.to_string())?;
        }
        if let Some(refused) = FORMATS
            .iter()
            .find(|(n, _)| !node.formats.iter().any(|f| f == n))
        {
            writeln!(o, "#[test]\nfn {f}_refuses_other_formats() {{\n    let error = run_outputs({id}, &image_of({}), {}).unwrap_err();\n    assert_eq!(error.code.as_deref(), Some(\"unsupported-pixel-format\"));\n}}\n", refused.1, extra(first)).map_err(|e| e.to_string())?;
        }
        if let Some(second) = &node.second_input {
            writeln!(o, "#[test]\nfn {f}_refuses_images_that_are_not_aligned() {{\n    assert_alignment_is_required({id}, {first}, {});\n}}\n", lit(&second.id)).map_err(|e| e.to_string())?;
        }
    }
    Ok(o)
}

/// Every inventoried function with its status: from `nodes.json`
/// (generated), `coverage.json` (curated), or not assessed yet.
pub fn generate_report(
    specs: &Specs,
    coverage: &Json,
    inventory: &Json,
) -> Result<(Json, String), String> {
    let mut assessed: BTreeMap<(String, String), Json> = BTreeMap::new();
    // One operation may back several nodes (e.g. a fixed and an automatic
    // threshold): `nodes` lists them all.
    for node in &specs.nodes {
        let entry = assessed
            .entry((node.module.clone(), node.operation.clone()))
            .or_insert_with(|| serde_json::json!({ "status": "generated", "nodes": [] }));
        if let Some(nodes) = entry["nodes"].as_array_mut() {
            nodes.push(Json::String(node.id.clone()));
        }
        if let Some(limits) = &node.limits {
            entry["status"] = "generated, partial".into();
            let reason = match entry["reason"].as_str() {
                Some(earlier) => format!("{earlier}; {limits}"),
                None => limits.clone(),
            };
            entry["reason"] = reason.into();
        }
    }
    for op in coverage["operations"].as_array().into_iter().flatten() {
        let module = op["module"]
            .as_str()
            .ok_or("coverage.json: operation without module")?;
        let operation = op["operation"]
            .as_str()
            .ok_or("coverage.json: operation without name")?;
        let key = (module.to_owned(), operation.to_owned());
        if let Some(generated) = assessed.get_mut(&key) {
            // A generated operation may also back custom adapters (a
            // conversion family, a general form of a generated special
            // case): the entry adds them, with a reason; it cannot change
            // the generated status.
            let extra = coverage_nodes(op);
            if extra.is_empty() || op["strategy"] != "custom adapter" {
                return Err(format!(
                    "{module}::{operation} is both generated and in coverage.json; an entry \
                     for a generated operation may only add custom adapters (`nodes`)"
                ));
            }
            if let Some(nodes) = generated["nodes"].as_array_mut() {
                nodes.extend(extra.into_iter().map(Json::String));
            }
            let note = op["parameters"]
                .as_str()
                .or(op["reason"].as_str())
                .unwrap_or("custom adapters");
            let reason = match generated["reason"].as_str() {
                Some(earlier) => format!("{earlier}; custom adapters: {note}"),
                None => format!("custom adapters: {note}"),
            };
            generated["reason"] = reason.into();
            continue;
        }
        let function = &inventory["modules"][module]["function_list"][operation];
        let class = &inventory["modules"][module]["class_list"][operation];
        if function.is_null() && class.is_null() && op["status"] != "unavailable" {
            return Err(format!(
                "coverage.json: {module}::{operation} is not in the inventory"
            ));
        }
        const STATUSES: &[&str] = &[
            "supported",
            "custom adapter",
            "partial",
            "excluded",
            "planned",
            "awaiting type",
            "platform-specific",
            "unavailable",
        ];
        if !op["status"].as_str().is_some_and(|s| STATUSES.contains(&s)) {
            return Err(format!(
                "coverage.json: {module}::{operation} has status {}, not one of {STATUSES:?}",
                op["status"]
            ));
        }
        if op["status"] != "supported" && op["reason"].as_str().is_none_or(str::is_empty) {
            return Err(format!(
                "coverage.json: {module}::{operation} needs a reason"
            ));
        }
        let mut entry = serde_json::json!({ "status": op["status"] });
        let nodes = coverage_nodes(op);
        if !nodes.is_empty() {
            entry["nodes"] = serde_json::json!(nodes);
        }
        for field in ["strategy", "reason", "parameters"] {
            if !op[field].is_null() {
                entry[field] = op[field].clone();
            }
        }
        assessed.insert(key, entry);
    }
    let modules = inventory["modules"]
        .as_object()
        .ok_or("inventory without modules")?;
    let mut report_modules = serde_json::Map::new();
    let mut md = String::from("# OpenCV coverage\n\n");
    md.push_str("Generated by `crates/ov-opencv/tools/codegen.rs` from `nodes.json`, `coverage.json` and the inventory of the bindings; do not edit. Unique operations are counted by C++ name: overloads and default-argument variants are not counted separately.\n\n");
    let _ = writeln!(
        md,
        "OpenCV {}; modules not bound in this build are listed in `crates/ov-opencv/coverage.json`.\n",
        coverage["opencv"].as_str().unwrap_or("?")
    );
    md.push_str("| Module | Functions | Overloads | Classes | Generated | Custom adapter | Awaiting type support | Planned | Excluded | Not assessed |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |\n");
    let mut rows = String::new();
    for (module, data) in modules {
        let list = data["function_list"].as_object().ok_or("function_list")?;
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        let mut functions = serde_json::Map::new();
        for name in list.keys() {
            let entry = assessed
                .get(&(module.clone(), name.clone()))
                .cloned()
                .unwrap_or_else(|| serde_json::json!({ "status": "not assessed" }));
            let status = entry["status"].as_str().unwrap_or("?").to_owned();
            *counts
                .entry(match status.as_str() {
                    "generated" | "generated, partial" => "generated",
                    "supported" | "custom adapter" | "partial" => "custom",
                    "awaiting type" => "awaiting type",
                    "excluded" => "excluded",
                    "planned" => "planned",
                    _ => "not assessed",
                })
                .or_default() += 1;
            if status != "not assessed" {
                let _ = writeln!(
                    rows,
                    "| `{module}::{name}` | {status} | {} | {} |",
                    entry["nodes"]
                        .as_array()
                        .map(|nodes| {
                            nodes
                                .iter()
                                .filter_map(Json::as_str)
                                .map(|n| format!("`{n}`"))
                                .collect::<Vec<_>>()
                                .join(", ")
                        })
                        .unwrap_or_default(),
                    entry["reason"]
                        .as_str()
                        .or(entry["parameters"].as_str())
                        .unwrap_or("")
                );
            }
            functions.insert(name.clone(), entry);
        }
        // Assessed classes (detectors, matchers): listed with their nodes,
        // not counted among the functions.
        let mut classes = serde_json::Map::new();
        if let Some(class_list) = data["class_list"].as_object() {
            for name in class_list.keys() {
                let Some(entry) = assessed.get(&(module.clone(), name.clone())) else {
                    continue;
                };
                let nodes = entry["nodes"]
                    .as_array()
                    .map(|nodes| {
                        nodes
                            .iter()
                            .filter_map(Json::as_str)
                            .map(|n| format!("`{n}`"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                    .unwrap_or_default();
                let _ = writeln!(
                    rows,
                    "| `{module}::{name}` (class) | {} | {nodes} | {} |",
                    entry["status"].as_str().unwrap_or("?"),
                    entry["reason"]
                        .as_str()
                        .or(entry["parameters"].as_str())
                        .unwrap_or("")
                );
                classes.insert(name.clone(), entry.clone());
            }
        }
        let _ = writeln!(
            md,
            "| {module} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            data["functions"],
            data["overloads"],
            data["classes"],
            counts.get("generated").unwrap_or(&0),
            counts.get("custom").unwrap_or(&0),
            counts.get("awaiting type").unwrap_or(&0),
            counts.get("planned").unwrap_or(&0),
            counts.get("excluded").unwrap_or(&0),
            counts.get("not assessed").unwrap_or(&0)
        );
        report_modules.insert(module.clone(), serde_json::json!({
            "functions": data["functions"], "overloads": data["overloads"], "classes": data["classes"],
            "function_status": functions,
            "class_status": classes,
        }));
    }
    md.push_str("\n## Modules awaiting binding\n\nModules in the OpenCV build that the `opencv` crate does not bind yet (their operations are not in the inventory), and modules not in the build:\n\n| Module | In the build | Note |\n| --- | --- | --- |\n");
    for m in coverage["modules"].as_array().into_iter().flatten() {
        if m["bound"].as_bool() != Some(true) {
            let _ = writeln!(
                md,
                "| {} | {} | {} |",
                m["module"].as_str().unwrap_or("?"),
                if m["in_build"].as_bool() == Some(true) {
                    "yes"
                } else {
                    "no"
                },
                m["note"].as_str().unwrap_or("awaiting binding")
            );
        }
    }
    md.push_str("\n## Assessed operations\n\n| Operation | Status | Node | Reason or parameters |\n| --- | --- | --- | --- |\n");
    md.push_str(&rows);
    let report = serde_json::json!({
        "format": "openvision.opencv-coverage-report",
        "format_version": 1,
        "opencv": coverage["opencv"],
        "modules": report_modules,
    });
    Ok((report, md))
}
