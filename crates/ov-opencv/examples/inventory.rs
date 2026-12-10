//! Writes the machine-readable inventory of the OpenCV API bound in this
//! build (docs/opencv-coverage.md), from the binding sources the `opencv`
//! crate generated: every free function, grouped by its C++ name with its
//! overloads, and every class with its methods, per module.
//!
//! ```sh
//! . native/opencv/env.sh && cargo build -p ov-opencv --features native
//! cargo run -p ov-opencv --example inventory -- \
//!     target/debug/build/opencv-<hash>/out/opencv crates/ov-opencv/inventory/opencv-4.14.0.json
//! ```
//!
//! The output is sorted and contains no paths or times, so the same
//! bindings always give the same file.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

/// C++ namespaces inside `cv` whose functions are bound as
/// `cv_<namespace>_<function>_<signature>`.
const NAMESPACES: &[&str] = &[
    "cuda", "detail", "directx", "fisheye", "hal", "instr", "internal", "ipp", "ocl", "ogl",
    "samples", "utils", "va_intel", "parallel", "details", "fs", "traits",
];

#[derive(Default)]
struct Function {
    /// Rust functions binding one overload each (without the `_def`
    /// variants, which bind the same overload with defaults).
    overloads: BTreeSet<String>,
    /// `_def` variants: the same overloads with C++ default arguments.
    defaults: BTreeSet<String>,
}

/// The C++ name of a bound function from its `sys` symbol, e.g.
/// `cv_Canny_const__InputArrayR…` → `Canny`, `cv_utils_dumpInt_int` →
/// `utils::dumpInt`.
fn cpp_name(symbol: &str) -> Option<String> {
    let rest = symbol.strip_prefix("cv_")?;
    let mut parts = rest.split('_');
    let first = parts.next()?;
    if NAMESPACES.contains(&first) {
        let second = parts.next()?;
        return Some(format!("{first}::{second}"));
    }
    Some(first.to_owned())
}

fn json_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn json_list(items: &BTreeSet<String>) -> String {
    let items: Vec<String> = items.iter().map(|i| json_string(i)).collect();
    format!("[{}]", items.join(", "))
}

struct Module {
    functions: BTreeMap<String, Function>,
    classes: BTreeMap<String, BTreeSet<String>>,
}

fn read_module(text: &str) -> Module {
    let mut functions: BTreeMap<String, Function> = BTreeMap::new();
    let mut classes: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    let mut current_trait: Option<String> = None;
    while i < lines.len() {
        let line = lines[i];
        // A free function of the module (one tab of indentation).
        if let Some(rest) = line.strip_prefix("\tpub fn ") {
            let rust = rest.split('(').next().unwrap_or_default().to_owned();
            // Its body calls exactly one `sys::cv_…` symbol.
            let symbol = lines[i + 1..]
                .iter()
                .take_while(|l| **l != "\t}")
                .find_map(|l| {
                    l.find("sys::cv_")
                        .map(|at| l[at + 5..].split('(').next().unwrap_or_default().to_owned())
                });
            if let Some(name) = symbol.as_deref().and_then(cpp_name) {
                let entry = functions.entry(name).or_default();
                if rust.ends_with("_def") {
                    entry.defaults.insert(rust);
                } else {
                    entry.overloads.insert(rust);
                }
            }
        }
        // A class: its methods are the `fn`s of `<Class>TraitConst` and
        // `<Class>Trait`.
        if let Some(rest) = line.strip_prefix("\tpub trait ") {
            let name = rest.split([':', ' ', '<']).next().unwrap_or_default();
            let class = name
                .strip_suffix("TraitConst")
                .or_else(|| name.strip_suffix("Trait"))
                .map(str::to_owned);
            if let Some(class) = &class {
                classes.entry(class.clone()).or_default();
            }
            current_trait = class;
        } else if line == "\t}" {
            current_trait = None;
        } else if let Some(class) = &current_trait {
            let method = line
                .trim_start()
                .strip_prefix("fn ")
                .and_then(|rest| rest.split(['(', '<']).next());
            if let (Some(method), Some(methods)) = (method, classes.get_mut(class)) {
                // Accessors of the binding itself are not OpenCV methods.
                if !method.starts_with("as_raw") {
                    methods.insert(method.to_owned());
                }
            }
        }
        i += 1;
    }
    Module { functions, classes }
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [bindings, output] = args.as_slice() else {
        return Err("usage: inventory <opencv bindings dir> <output.json>".into());
    };
    let bindings = Path::new(bindings);
    let mut modules = BTreeMap::new();
    for entry in fs::read_dir(bindings).map_err(|e| format!("{}: {e}", bindings.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_owned();
        // Binding infrastructure, not OpenCV modules.
        if ["cond_macros", "hub", "sys", "types"].contains(&name.as_str())
            || path.extension().and_then(|e| e.to_str()) != Some("rs")
        {
            continue;
        }
        let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        modules.insert(name, read_module(&text));
    }
    if modules.is_empty() {
        return Err(format!("no module bindings in {}", bindings.display()));
    }
    let mut out = String::new();
    out.push_str("{\n  \"format\": \"openvision.opencv-inventory\",\n  \"format_version\": 1,\n");
    out.push_str("  \"source\": \"bindings generated by the opencv crate 0.102 for the modules enabled in ov-opencv\",\n");
    out.push_str("  \"modules\": {\n");
    let module_count = modules.len();
    for (m, (name, module)) in modules.iter().enumerate() {
        let overloads: usize = module.functions.values().map(|f| f.overloads.len()).sum();
        out.push_str(&format!(
            "    {}: {{\n      \"functions\": {},\n      \"overloads\": {},\n      \"classes\": {},\n",
            json_string(name),
            module.functions.len(),
            overloads,
            module.classes.len()
        ));
        out.push_str("      \"function_list\": {\n");
        let n = module.functions.len();
        for (k, (cpp, f)) in module.functions.iter().enumerate() {
            out.push_str(&format!(
                "        {}: {{ \"rust\": {}, \"with_defaults\": {} }}{}\n",
                json_string(cpp),
                json_list(&f.overloads),
                json_list(&f.defaults),
                if k + 1 < n { "," } else { "" }
            ));
        }
        out.push_str("      },\n      \"class_list\": {\n");
        let n = module.classes.len();
        for (k, (class, methods)) in module.classes.iter().enumerate() {
            out.push_str(&format!(
                "        {}: {}{}\n",
                json_string(class),
                json_list(methods),
                if k + 1 < n { "," } else { "" }
            ));
        }
        out.push_str(&format!(
            "      }}\n    }}{}\n",
            if m + 1 < module_count { "," } else { "" }
        ));
    }
    out.push_str("  }\n}\n");
    fs::write(output, out).map_err(|e| format!("{output}: {e}"))?;
    for (name, module) in &modules {
        let overloads: usize = module.functions.values().map(|f| f.overloads.len()).sum();
        eprintln!(
            "{name}: {} functions ({overloads} overloads), {} classes",
            module.functions.len(),
            module.classes.len()
        );
    }
    Ok(())
}
