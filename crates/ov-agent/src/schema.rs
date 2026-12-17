//! Request schemas derived from the services' own types (ADR 0092).
//!
//! Every `Request` of a service derives `schemars::JsonSchema` from the
//! same Rust types that deserialize it, so a schema cannot drift from what
//! is accepted. The complete schema of a service is too large to send with
//! every tool listing (the dataset service's is about 100 KB), so a tool
//! lists its operations and `*_operations` answers with the schema of one
//! operation, holding only the definitions it reaches. A request that does
//! not deserialize is checked against its operation's schema, and the
//! refusal names each property that is wrong, what was expected and what
//! was found.
//!
//! The schemas are JSON Schema 2020-12 with `$ref`, `oneOf` and `const`.
//! Some model providers accept only a subset in tool declarations;
//! [`portable`] projects a schema onto that subset (no references, `anyOf`
//! for `oneOf`, `enum` for `const`, `nullable` for a null type) without
//! changing what it accepts, except that a recursion is cut at a depth.

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde_json::{Map, Value, json};

/// The complete schema of a request type, with its `$defs`; made once.
pub fn full<T: JsonSchema + 'static>() -> Value {
    use std::any::TypeId;
    use std::sync::{Mutex, OnceLock};
    static MADE: OnceLock<Mutex<BTreeMap<TypeId, Value>>> = OnceLock::new();
    let made = MADE.get_or_init(Default::default);
    if let Some(v) = made
        .lock()
        .ok()
        .and_then(|m| m.get(&TypeId::of::<T>()).cloned())
    {
        return v;
    }
    let v = serde_json::to_value(schemars::schema_for!(T)).unwrap_or(Value::Null);
    if let Ok(mut m) = made.lock() {
        m.insert(TypeId::of::<T>(), v.clone());
    }
    v
}

/// The variants of a tagged request: each operation's name and schema.
fn variants<'a>(full: &'a Value, tag: &str) -> Vec<(&'a str, &'a Value)> {
    let mut found = Vec::new();
    for key in ["oneOf", "anyOf"] {
        for v in full
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(name) = v
                .pointer(&format!("/properties/{tag}/const"))
                .and_then(Value::as_str)
            {
                found.push((name, v));
            }
        }
    }
    found
}

/// The names of a tagged request's operations, in the schema's order.
pub fn operations(full: &Value, tag: &str) -> Vec<String> {
    variants(full, tag)
        .into_iter()
        .map(|(n, _)| n.to_owned())
        .collect()
}

/// The schema of one operation: its variant with the definitions it
/// reaches, so that it stands alone.
pub fn operation(full: &Value, tag: &str, op: &str) -> Option<Value> {
    let (_, variant) = variants(full, tag).into_iter().find(|(n, _)| *n == op)?;
    let mut schema = variant.clone();
    let defs = full.get("$defs").and_then(Value::as_object);
    let mut wanted = BTreeSet::new();
    if let Some(defs) = defs {
        reach(variant, defs, &mut wanted);
        if !wanted.is_empty() {
            let picked: Map<String, Value> = wanted
                .iter()
                .filter_map(|n| defs.get(n).map(|d| (n.clone(), d.clone())))
                .collect();
            if let Some(o) = schema.as_object_mut() {
                o.insert("$defs".into(), Value::Object(picked));
            }
        }
    }
    Some(schema)
}

fn reference(value: &Value) -> Option<&str> {
    value.get("$ref")?.as_str()?.strip_prefix("#/$defs/")
}

fn reach(value: &Value, defs: &Map<String, Value>, wanted: &mut BTreeSet<String>) {
    match value {
        Value::Object(o) => {
            if let Some(name) = reference(value)
                && wanted.insert(name.to_owned())
                && let Some(d) = defs.get(name)
            {
                reach(d, defs, wanted);
            }
            for v in o.values() {
                reach(v, defs, wanted);
            }
        }
        Value::Array(a) => a.iter().for_each(|v| reach(v, defs, wanted)),
        _ => {}
    }
}

/// What is wrong with one place of a request.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Problem {
    /// A JSON pointer into the request (`/query/condition/is`).
    pub path: String,
    /// `missing`, `not-allowed`, `wrong-type`, `unknown-value`,
    /// `out-of-range` or `too-long`.
    pub problem: &'static str,
    /// What is expected there: a type, the allowed values or a bound.
    pub expected: Value,
    /// What was found there (`null` when it is missing).
    pub found: Value,
}

/// The problems of `value` against `schema` (a schema with its `$defs`).
/// Empty when it conforms to the parts checked: types, required and
/// unknown properties, `const`, `enum`, the variant of a tagged union,
/// items, numeric bounds and lengths.
pub fn check(value: &Value, schema: &Value) -> Vec<Problem> {
    let empty = Map::new();
    let defs = schema
        .get("$defs")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let mut problems = Vec::new();
    walk(value, schema, defs, "", &mut problems, 0);
    problems
}

fn resolve<'a>(schema: &'a Value, defs: &'a Map<String, Value>) -> &'a Value {
    let mut s = schema;
    for _ in 0..16 {
        match reference(s).and_then(|n| defs.get(n)) {
            Some(d) => s = d,
            None => break,
        }
    }
    s
}

/// A schema with its reference resolved and the properties beside the
/// reference kept: a tagged newtype variant is `{"$ref": …, "properties":
/// {"op": …}}`.
fn merge(schema: &Value, defs: &Map<String, Value>) -> Value {
    let target = resolve(schema, defs);
    let Some(own) = schema
        .as_object()
        .filter(|o| o.contains_key("$ref") && o.len() > 1)
    else {
        return target.clone();
    };
    let mut out = merge(target, defs);
    let Some(o) = out.as_object_mut() else {
        return out;
    };
    for (k, v) in own {
        match (k.as_str(), v) {
            ("$ref", _) => {}
            ("properties", Value::Object(p)) => {
                let props = o.entry("properties").or_insert_with(|| json!({}));
                if let Some(props) = props.as_object_mut() {
                    props.extend(p.clone());
                }
            }
            ("required", Value::Array(r)) => {
                let req = o.entry("required").or_insert_with(|| json!([]));
                if let Some(req) = req.as_array_mut() {
                    req.extend(r.iter().cloned());
                }
            }
            _ => {
                o.entry(k.clone()).or_insert_with(|| v.clone());
            }
        }
    }
    out
}

fn type_of(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(n) if n.is_i64() || n.is_u64() => "integer",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn type_fits(v: &Value, wanted: &Value) -> bool {
    let fits = |t: &str| t == type_of(v) || (t == "number" && type_of(v) == "integer");
    match wanted {
        Value::String(t) => fits(t),
        Value::Array(ts) => ts.iter().filter_map(Value::as_str).any(fits),
        _ => true,
    }
}

/// The property that tells a union's variants apart, and each variant's
/// value of it: `is` for conditions, `op` for requests.
fn discriminator<'a>(
    options: &'a [Value],
    defs: &'a Map<String, Value>,
) -> Option<(String, Vec<(Value, &'a Value)>)> {
    let first = resolve(options.first()?, defs);
    let props = first.get("properties")?.as_object()?;
    'candidates: for (name, p) in props {
        if p.get("const").is_none() {
            continue;
        }
        let mut found = Vec::new();
        for o in options {
            let r = resolve(o, defs);
            match r.pointer(&format!("/properties/{name}/const")) {
                Some(c) => found.push((c.clone(), r)),
                None => continue 'candidates,
            }
        }
        return Some((name.clone(), found));
    }
    None
}

/// The values of a union whose every variant is one constant.
fn constants(options: &[Value], defs: &Map<String, Value>) -> Option<Vec<Value>> {
    let mut values = Vec::new();
    for o in options {
        let o = merge(o, defs);
        match (o.get("const"), o.get("enum").and_then(Value::as_array)) {
            (Some(c), _) => values.push(c.clone()),
            (None, Some(e)) => values.extend(e.iter().cloned()),
            _ => return None,
        }
    }
    Some(values)
}

fn walk(
    value: &Value,
    schema: &Value,
    defs: &Map<String, Value>,
    path: &str,
    out: &mut Vec<Problem>,
    depth: usize,
) {
    if depth > 64 {
        return;
    }
    // A reference of a transaction (`{"$ref": name}`) stands for what an
    // earlier command created; the service resolves and checks it.
    if value
        .as_object()
        .is_some_and(|o| o.len() == 1 && o.contains_key("$ref"))
    {
        return;
    }
    let merged = merge(schema, defs);
    let schema = &merged;
    let at = |problem, expected: Value| Problem {
        path: if path.is_empty() {
            "/".into()
        } else {
            path.into()
        },
        problem,
        expected,
        found: value.clone(),
    };
    for key in ["allOf"] {
        for s in schema
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            walk(value, s, defs, path, out, depth + 1);
        }
    }
    if let Some(options) = schema
        .get("oneOf")
        .or_else(|| schema.get("anyOf"))
        .and_then(Value::as_array)
    {
        // A union: by its discriminator when it has one, else the first
        // variant that fits, else the one with the fewest problems.
        if let (Some((tag, cases)), Value::Object(o)) = (discriminator(options, defs), value) {
            match o.get(&tag) {
                Some(given) => match cases.iter().find(|(c, _)| c == given) {
                    Some((_, variant)) => walk(value, variant, defs, path, out, depth + 1),
                    None => out.push(Problem {
                        path: format!("{path}/{tag}"),
                        problem: "unknown-value",
                        expected: json!({"one_of": cases.iter().map(|(c, _)| c.clone()).collect::<Vec<_>>()}),
                        found: given.clone(),
                    }),
                },
                None => out.push(Problem {
                    path: format!("{path}/{tag}"),
                    problem: "missing",
                    expected: json!({"one_of": cases.iter().map(|(c, _)| c.clone()).collect::<Vec<_>>()}),
                    found: Value::Null,
                }),
            }
        } else if let Some(values) = constants(options, defs) {
            // An enumeration whose values each have their own description.
            if !values.contains(value) {
                out.push(at("unknown-value", json!({"one_of": values})));
            }
        } else {
            let mut best: Option<Vec<Problem>> = None;
            // A branch of the value's own kind explains better than `null`.
            let kinds: Vec<&Value> = options
                .iter()
                .filter(|o| {
                    merge(o, defs)
                        .get("type")
                        .is_none_or(|t| type_fits(value, t))
                })
                .collect();
            let options: Vec<&Value> = if kinds.is_empty() {
                options.iter().collect()
            } else {
                kinds
            };
            for o in options {
                let mut p = Vec::new();
                walk(value, o, defs, path, &mut p, depth + 1);
                if p.is_empty() {
                    best = Some(p);
                    break;
                }
                if best.as_ref().is_none_or(|b| p.len() < b.len()) {
                    best = Some(p);
                }
            }
            out.extend(best.unwrap_or_default());
        }
        return;
    }
    if let Some(c) = schema.get("const") {
        if c != value {
            out.push(at("unknown-value", json!({"one_of": [c]})));
        }
        return;
    }
    if let Some(e) = schema.get("enum").and_then(Value::as_array) {
        if !e.contains(value) {
            out.push(at("unknown-value", json!({"one_of": e})));
        }
        return;
    }
    if let Some(t) = schema.get("type")
        && !type_fits(value, t)
    {
        out.push(at("wrong-type", json!({"type": t})));
        return;
    }
    match value {
        Value::Object(o) => {
            let props = schema.get("properties").and_then(Value::as_object);
            for r in schema
                .get("required")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some(r) = r.as_str()
                    && !o.contains_key(r)
                {
                    out.push(Problem {
                        path: format!("{path}/{r}"),
                        problem: "missing",
                        expected: props
                            .and_then(|p| p.get(r))
                            .map(|s| summary(s, defs))
                            .unwrap_or(Value::Null),
                        found: Value::Null,
                    });
                }
            }
            for (k, v) in o {
                let here = format!("{path}/{}", k.replace('~', "~0").replace('/', "~1"));
                let patterned = schema
                    .get("patternProperties")
                    .and_then(Value::as_object)
                    .and_then(|p| p.iter().find(|(pattern, _)| key_fits(pattern, k)));
                if let Some(s) = props.and_then(|p| p.get(k)) {
                    walk(v, s, defs, &here, out, depth + 1);
                } else if let Some((_, s)) = patterned {
                    walk(v, s, defs, &here, out, depth + 1);
                } else {
                    match schema.get("additionalProperties") {
                        Some(Value::Bool(false)) => out.push(Problem {
                            path: here,
                            problem: "not-allowed",
                            expected: json!({"properties": props.map(|p| p.keys().cloned().collect::<Vec<_>>()).unwrap_or_default()}),
                            found: v.clone(),
                        }),
                        Some(s @ Value::Object(_)) => walk(v, s, defs, &here, out, depth + 1),
                        _ => {}
                    }
                }
            }
        }
        Value::Array(a) => {
            if let Some(items) = schema.get("items") {
                for (i, v) in a.iter().enumerate() {
                    walk(v, items, defs, &format!("{path}/{i}"), out, depth + 1);
                }
            }
            if let Some(n) = schema.get("minItems").and_then(Value::as_u64)
                && (a.len() as u64) < n
            {
                out.push(at("out-of-range", json!({"min_items": n})));
            }
        }
        Value::Number(n) => {
            let x = n.as_f64().unwrap_or(0.0);
            let lo = schema.get("minimum").and_then(Value::as_f64);
            let hi = schema.get("maximum").and_then(Value::as_f64);
            if lo.is_some_and(|lo| x < lo) || hi.is_some_and(|hi| x > hi) {
                out.push(at("out-of-range", json!({"minimum": lo, "maximum": hi})));
            }
        }
        Value::String(s) => {
            if let Some(m) = schema.get("maxLength").and_then(Value::as_u64)
                && s.len() as u64 > m
            {
                out.push(at("too-long", json!({"max_length": m})));
            }
        }
        _ => {}
    }
}

/// The pattern of identifiers (`ov_core::id`), the only key pattern the
/// derived schemas have.
const ID_PATTERN: &str = "^[a-z0-9][a-z0-9_.-]*$";

/// Whether a key fits a key pattern. Identifiers are checked exactly;
/// another pattern is assumed to fit (the service still refuses a wrong
/// one), so that no regular-expression engine is needed here.
fn key_fits(pattern: &str, key: &str) -> bool {
    if pattern == ID_PATTERN {
        ov_core::NodeId::new(key).is_ok()
    } else {
        true
    }
}

/// A short description of what a schema wants, for a missing property.
fn summary(schema: &Value, defs: &Map<String, Value>) -> Value {
    let name = reference(schema).map(str::to_owned);
    let s = resolve(schema, defs);
    let mut o = Map::new();
    if let Some(n) = name {
        o.insert("definition".into(), n.into());
    }
    for key in ["type", "enum", "const", "description"] {
        if let Some(v) = s.get(key) {
            o.insert(key.into(), v.clone());
        }
    }
    if let Some((tag, cases)) = s
        .get("oneOf")
        .or_else(|| s.get("anyOf"))
        .and_then(Value::as_array)
        .and_then(|options| discriminator(options, defs))
    {
        o.insert("tagged_by".into(), tag.into());
        o.insert("one_of".into(), cases.into_iter().map(|(c, _)| c).collect());
    }
    Value::Object(o)
}

/// How a schema is projected for a model provider's tool declarations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Projection {
    /// JSON Schema 2020-12 as derived: `$ref`, `$defs`, `oneOf`, `const`.
    Full,
    /// No references (inlined, a recursion cut at `depth`), `anyOf` for
    /// `oneOf`, `enum` for `const`, `nullable` for a type that may be null
    /// and no `$schema`, `format` or `pattern`: what the more restricted
    /// providers accept.
    Portable { depth: usize },
}

/// `schema` as a provider of the given kind accepts it.
/// A schema in the form a request's `form` asks for (`full` when absent).
pub fn shaped(
    schema: Option<Value>,
    args: &serde_json::Map<String, Value>,
) -> Result<Value, crate::ToolError> {
    let Some(schema) = schema else {
        return Ok(Value::Null);
    };
    match args.get("form").and_then(Value::as_str) {
        None | Some("full") => Ok(schema),
        // A recursive definition (a query's conditions, a literal's items)
        // is written out twice on a path (a provider gives an object without properties no shape); deeper, a description says it has the same shapes.
        // Providers refuse recursive references, and inlining several
        // levels multiplies the size.
        Some("portable") => Ok(project(&schema, Projection::Portable { depth: 2 })),
        Some(other) => Err(crate::ToolError::invalid_arguments(format!(
            "`form` is `full` or `portable`, not `{other}`"
        ))),
    }
}

pub fn project(schema: &Value, projection: Projection) -> Value {
    match projection {
        Projection::Full => schema.clone(),
        Projection::Portable { depth } => {
            let empty = Map::new();
            let defs = schema
                .get("$defs")
                .and_then(Value::as_object)
                .unwrap_or(&empty);
            portable(schema, defs, depth, &mut BTreeMap::new())
        }
    }
}

fn portable(
    schema: &Value,
    defs: &Map<String, Value>,
    depth: usize,
    open: &mut BTreeMap<String, usize>,
) -> Value {
    match schema {
        Value::Object(o) => {
            if let Some(name) = reference(schema) {
                let seen = open.get(name).copied().unwrap_or(0);
                let Some(d) = defs.get(name) else {
                    return json!({});
                };
                if seen >= depth {
                    let about = d.get("description").and_then(Value::as_str).unwrap_or("");
                    return json!({
                        "type": "object",
                        "description": format!("A `{name}`: the same shapes as the `{name}` this one is nested in, written out above. {about}").trim().to_owned()
                    });
                }
                *open.entry(name.to_owned()).or_default() += 1;
                let inlined = portable(d, defs, depth, open);
                if let Some(n) = open.get_mut(name) {
                    *n -= 1;
                }
                return inlined;
            }
            let mut out = Map::new();
            for (k, v) in o {
                match k.as_str() {
                    "$defs" | "$schema" | "$id" | "format" | "pattern" | "title" => {}
                    // Names of properties are names, never keywords (a
                    // binding has a property `const`).
                    "properties" => {
                        let named = v.as_object().map(|p| {
                            p.iter()
                                .map(|(name, s)| (name.clone(), portable(s, defs, depth, open)))
                                .collect::<Map<_, _>>()
                        });
                        out.insert(k.clone(), named.map_or_else(|| v.clone(), Value::Object));
                    }
                    // Values, not schemas.
                    "default" | "examples" | "enum" => {
                        out.insert(k.clone(), v.clone());
                    }
                    // Keys of a map: what their values are, without the
                    // key pattern.
                    "patternProperties" => {
                        if let Some((_, s)) = v.as_object().and_then(|p| p.iter().next()) {
                            out.insert(
                                "additionalProperties".into(),
                                portable(s, defs, depth, open),
                            );
                        }
                    }
                    "additionalProperties" if o.contains_key("patternProperties") => {}
                    "oneOf" => {
                        out.insert("anyOf".into(), portable(v, defs, depth, open));
                    }
                    "const" => {
                        out.insert("enum".into(), json!([v]));
                    }
                    "type" => match v {
                        Value::Array(ts) => {
                            let kinds: Vec<&Value> = ts.iter().filter(|t| *t != "null").collect();
                            if kinds.len() < ts.len() {
                                out.insert("nullable".into(), true.into());
                            }
                            out.insert(
                                "type".into(),
                                kinds.first().map_or(json!("string"), |t| (*t).clone()),
                            );
                        }
                        _ => {
                            out.insert(k.clone(), v.clone());
                        }
                    },
                    _ => {
                        out.insert(k.clone(), portable(v, defs, depth, open));
                    }
                }
            }
            Value::Object(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(|v| portable(v, defs, depth, open)).collect()),
        other => other.clone(),
    }
}

impl Problem {
    /// One line for a message: the place, the problem, what was found and,
    /// when it is short, what was expected (the details keep all of it).
    pub fn line(&self) -> String {
        let expected = self.expected.to_string();
        let expected = if expected.len() > 160 {
            match self.expected.get("one_of").and_then(Value::as_array) {
                Some(values) => format!("one of {} values, listed in the details", values.len()),
                None => "see the details".to_owned(),
            }
        } else {
            expected
        };
        let found = self.found.to_string();
        let found = if found.len() > 80 {
            format!("{}…", &found[..found.floor_char_boundary(80)])
        } else {
            found
        };
        format!(
            "at `{}`: {}, found {found}, expected {expected}",
            self.path, self.problem
        )
    }
}

/// A request of a service, or a refusal that says what is wrong in it.
pub fn parse<T: JsonSchema + serde::de::DeserializeOwned + 'static>(
    asked: Value,
    catalog: &str,
) -> Result<T, crate::ToolError> {
    match serde_json::from_value::<T>(asked.clone()) {
        Ok(r) => Ok(r),
        Err(e) => {
            let schema = full::<T>();
            let op = asked.get("op").and_then(Value::as_str);
            let problems = match op.and_then(|op| operation(&schema, "op", op)) {
                Some(s) => check(&asked, &s),
                None => check(&asked, &schema),
            };
            // The checker's account when it has one; serde's otherwise.
            let what = match problems.first() {
                Some(p) => p.line(),
                None => e.to_string(),
            };
            let more = match problems.len() {
                0 | 1 => String::new(),
                n => format!(" (and {} more)", n - 1),
            };
            Err(crate::ToolError::invalid_arguments(format!(
                "`request` {what}{more}; `{catalog}` with `op` gives the operation's complete schema"
            ))
            .with_details(json!({"op": op, "problems": problems, "schema_from": catalog})))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> Value {
        full::<ov_eval::service::Request>()
    }

    #[test]
    fn every_operation_has_a_standalone_schema() {
        let full = data();
        let ops = operations(&full, "op");
        assert!(ops.len() > 40, "{ops:?}");
        for op in ops {
            let s = operation(&full, "op", &op).unwrap();
            let text = s.to_string();
            // Every reference resolves inside it.
            for (i, _) in text.match_indices("\"$ref\":\"#/$defs/") {
                let name: String = text[i + 16..].chars().take_while(|c| *c != '"').collect();
                assert!(s["$defs"].get(&name).is_some(), "{op}: {name}");
            }
        }
    }

    #[test]
    fn every_example_of_the_catalog_conforms() {
        let full = data();
        for o in ov_eval::service::OPERATIONS {
            let example: Value = serde_json::from_str(o.example).unwrap();
            let s = operation(&full, "op", o.name).unwrap();
            assert_eq!(check(&example, &s), vec![], "{}", o.name);
        }
    }

    #[test]
    fn a_wrong_query_is_explained_where_it_is_wrong() {
        let full = data();
        let page = operation(&full, "op", "page").unwrap();
        // The baseline's most frequent mistake: a class condition that the
        // query language does not have.
        let asked =
            json!({"op": "page", "query": {"condition": {"is": "class", "class": "anomaly"}}});
        let problems = check(&asked, &page);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0].path, "/query/condition/is");
        assert_eq!(problems[0].problem, "unknown-value");
        assert!(
            problems[0].expected["one_of"]
                .as_array()
                .unwrap()
                .contains(&json!("annotations"))
        );
        // And a field that does not exist.
        let asked = json!({"op": "page", "partition": "train"});
        let problems = check(&asked, &page);
        assert_eq!(problems[0].path, "/partition");
        assert_eq!(problems[0].problem, "not-allowed");
        // A missing discriminator.
        let asked = json!({"op": "page", "query": {"condition": {"partition": "train"}}});
        assert_eq!(check(&asked, &page)[0].path, "/query/condition/is");
    }

    #[test]
    fn a_refusal_carries_the_problems() {
        let e = parse::<ov_eval::service::Request>(
            json!({"op": "page", "query": {"condition": {"is": "class", "class": "x"}}}),
            "data_operations",
        )
        .unwrap_err();
        assert_eq!(e.code, "invalid-arguments");
        assert!(e.message.contains("/query/condition/is"), "{}", e.message);
        let d = e.details.unwrap();
        assert_eq!(d["problems"][0]["problem"], "unknown-value");
    }

    #[test]
    fn the_portable_projection_has_no_references_and_accepts_the_same() {
        let full = data();
        let page = operation(&full, "op", "page").unwrap();
        let p = project(&page, Projection::Portable { depth: 3 });
        let text = p.to_string();
        for banned in [
            "\"$ref\"",
            "\"$defs\"",
            "\"oneOf\"",
            "\"const\"",
            "\"$schema\"",
        ] {
            assert!(!text.contains(banned), "{banned}");
        }
        // Without references the checker still reads it.
        let good = json!({"op": "page", "query": {"condition": {"is": "partition", "partition": "test"}}, "limit": 20});
        assert_eq!(check(&good, &page), vec![]);
        assert!(serde_json::from_value::<Value>(p).is_ok());
    }

    #[test]
    fn the_examples_of_every_service_conform_to_its_derived_schema() {
        type Examples<'a> = &'a [(&'a str, &'a str)];
        let services: [(&str, Value, Examples); 3] = [
            (
                "train",
                full::<ov_train::service::Request>(),
                &ov_train::service::OPERATIONS
                    .iter()
                    .map(|o| (o.name, o.example))
                    .collect::<Vec<_>>(),
            ),
            (
                "optimize",
                full::<ov_optimize::service::Request>(),
                &ov_optimize::service::OPERATIONS
                    .iter()
                    .map(|o| (o.name, o.example))
                    .collect::<Vec<_>>(),
            ),
            (
                "workbench",
                full::<ov_workbench::Request>(),
                &ov_workbench::OPERATIONS
                    .iter()
                    .map(|o| (o.name, o.example))
                    .collect::<Vec<_>>(),
            ),
        ];
        for (service, full, examples) in services {
            for (name, example) in examples {
                let example: Value = serde_json::from_str(example).unwrap();
                let s = operation(&full, "op", name).unwrap_or_else(|| panic!("{service}: {name}"));
                assert_eq!(check(&example, &s), vec![], "{service}: {name}");
            }
        }
    }

    #[test]
    fn the_other_services_derive_their_requests_too() {
        for (name, full) in [
            ("train", full::<ov_train::service::Request>()),
            ("optimize", full::<ov_optimize::service::Request>()),
            ("workbench", full::<ov_workbench::Request>()),
        ] {
            assert!(operations(&full, "op").len() > 5, "{name}");
        }
    }
}
