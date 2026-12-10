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

/// The C++ function each `sys` symbol calls, from the binding's C++ glue
/// (`<module>.cpp` next to the bindings directory): the first
/// `cv::<name>(` in the symbol's body, without the `cv::` prefix. Exact
/// where the symbol is ambiguous (`cv_bitwise_and_const__…`).
fn glue_names(cpp: &str) -> BTreeMap<String, String> {
    let mut names = BTreeMap::new();
    let mut current: Option<String> = None;
    for line in cpp.lines() {
        if !line.starts_with(['\t', ' ', '}', '/', '#']) {
            current = line
                .split('(')
                .next()
                .and_then(|head| head.rsplit([' ', '*', '&']).next())
                .filter(|name| name.starts_with("cv_"))
                .map(str::to_owned);
            continue;
        }
        let Some(symbol) = &current else { continue };
        if names.contains_key(symbol) {
            continue;
        }
        let mut rest = line;
        while let Some(at) = rest.find("cv::") {
            let after = &rest[at + 4..];
            let end = after
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == ':'))
                .unwrap_or(after.len());
            if after[end..].starts_with('(') && end > 0 {
                names.insert(symbol.clone(), after[..end].to_owned());
                break;
            }
            rest = after;
        }
    }
    names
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

fn read_module(text: &str, glue: &BTreeMap<String, String>) -> Module {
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
            let name = symbol.as_deref().and_then(|s| {
                // The glue's name, when it extends what the symbol says
                // (operators construct a `cv::MatExpr` first).
                let guess = cpp_name(s)?;
                Some(
                    glue.get(s)
                        .filter(|g| g.starts_with(&guess))
                        .cloned()
                        .unwrap_or(guess),
                )
            });
            if let Some(name) = name {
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
        // The C++ glue of the module, when present, names functions exactly.
        let glue = bindings
            .parent()
            .map(|out| out.join(format!("{name}.cpp")))
            .and_then(|cpp| fs::read_to_string(cpp).ok())
            .map(|cpp| glue_names(&cpp))
            .unwrap_or_default();
        modules.insert(name, read_module(&text, &glue));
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
