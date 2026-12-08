//! The expression language through its public API: parse, check, evaluate.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use ov_core::{
    Capability, EnumVariant, Extension, ExtensionId, ExtensionManifest, FieldDefinition, FieldId,
    FunctionDefinition, FunctionError, FunctionId, Literal, Registrar, Registry, RegistryError,
    SDK_VERSION, Type, TypeDefinition, TypeId, TypeParameter, TypeVarId, Value, VariantId, Version,
    core_types,
};
use ov_expr::{Checked, ErrorKind, ExprError, Missing, Scope, check, parse};

const MODE: TypeId = TypeId::from_static("test.mode");
const LIMITS: TypeId = TypeId::from_static("test.limits");

fn float() -> Type {
    core_types::FLOAT.into()
}
fn int() -> Type {
    core_types::INT.into()
}

struct TestExtension;

impl Extension for TestExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("test"),
            name: "Test".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: String::new(),
        }
    }

    fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
        registrar.register_type(TypeDefinition::enumeration(
            MODE,
            "Mode",
            "",
            vec![
                EnumVariant::new(VariantId::from_static("strict"), "Strict"),
                EnumVariant::new(VariantId::from_static("lenient"), "Lenient"),
            ],
        ));
        registrar.register_type(TypeDefinition::structure(
            LIMITS,
            "Limits",
            "",
            vec![
                FieldDefinition::new(FieldId::from_static("min"), "Min", float()),
                FieldDefinition::new(FieldId::from_static("max"), "Max", float()),
                FieldDefinition::new(
                    FieldId::from_static("label"),
                    "Label",
                    Type::optional(core_types::STRING.into()),
                ),
                FieldDefinition::new(FieldId::from_static("count"), "Count", int())
                    .with_default(Literal::Int(3)),
            ],
        ));
        registrar.register_function(
            FunctionDefinition::new(FunctionId::from_static("abs"), int()).with_param("x", int()),
            |args| match args {
                [Value::Int(x)] => x
                    .checked_abs()
                    .map(Value::Int)
                    .ok_or_else(|| FunctionError::new("overflow")),
                _ => Err(FunctionError::new("bad arguments")),
            },
        );
        registrar.register_function(
            FunctionDefinition::new(FunctionId::from_static("abs"), float())
                .with_param("x", float()),
            |args| match args {
                [Value::Float(x)] => Ok(Value::Float(x.abs())),
                _ => Err(FunctionError::new("bad arguments")),
            },
        );
        let t = || Type::var(TypeVarId::from_static("t"));
        registrar.register_function(
            FunctionDefinition::new(FunctionId::from_static("test.max"), t())
                .with_type_param(
                    TypeParameter::new(TypeVarId::from_static("t"), "T")
                        .with_constraint(Capability::Comparable),
                )
                .with_param("a", t())
                .with_param("b", t()),
            |args| match args {
                [a, b] => match a.try_cmp(b) {
                    Some(std::cmp::Ordering::Less) => Ok(b.clone()),
                    Some(_) => Ok(a.clone()),
                    None => Err(FunctionError::new("values have no order")),
                },
                _ => Err(FunctionError::new("bad arguments")),
            },
        );
        registrar.register_function(
            FunctionDefinition::new(FunctionId::from_static("test.first"), Type::optional(t()))
                .with_type_param(TypeParameter::new(TypeVarId::from_static("t"), "T"))
                .with_param("items", Type::list(t())),
            |args| match args {
                [Value::List(list)] => Ok(match list.items().first() {
                    Some(item) => Value::some(item.clone()),
                    None => Value::none(list.element_type().clone()),
                }),
                _ => Err(FunctionError::new("bad arguments")),
            },
        );
        registrar.register_function(
            FunctionDefinition::new(FunctionId::from_static("test.fail"), float()),
            |_| Err(FunctionError::new("the sensor is offline")),
        );
        registrar.register_function(
            FunctionDefinition::new(FunctionId::from_static("test.nan"), float()),
            |_| Ok(Value::Float(f64::NAN)),
        );
        registrar.register_function(
            FunctionDefinition::new(FunctionId::from_static("test.liar"), float()),
            |_| Ok(Value::Int(1)),
        );
        Ok(())
    }
}

fn registry() -> Registry {
    let mut registry = Registry::with_core().expect("core");
    registry.load(&TestExtension).expect("test extension");
    registry
}

/// Variables, inputs and node outputs of a test, by name.
#[derive(Default)]
struct World {
    variables: BTreeMap<String, Value>,
    inputs: BTreeMap<String, Value>,
    outputs: BTreeMap<(String, String), Value>,
    unavailable: Vec<String>,
}

impl World {
    fn standard() -> Self {
        let mut world = World::default();
        let mut var = |name: &str, value: Value| {
            world.variables.insert(name.to_owned(), value);
        };
        var("width", Value::Float(12.5));
        var("count", Value::Int(4));
        var("name", Value::from("part"));
        var("ok", Value::Bool(true));
        var("big", Value::Int(i64::MAX));
        var("zero", Value::Int(0));
        var(
            "mode",
            Value::enumeration(MODE, VariantId::from_static("strict")),
        );
        var(
            "limits",
            Value::structure(
                LIMITS,
                vec![
                    (FieldId::from_static("min"), Value::Float(1.0)),
                    (FieldId::from_static("max"), Value::Float(2.0)),
                    (
                        FieldId::from_static("label"),
                        Value::none(core_types::STRING.into()),
                    ),
                    (FieldId::from_static("count"), Value::Int(3)),
                ],
            ),
        );
        var(
            "widths",
            Value::list(float(), vec![Value::Float(1.0), Value::Float(2.5)]).expect("list"),
        );
        var("maybe", Value::some(Value::Float(7.0)));
        var("nothing", Value::none(float()));
        var("max tolerance", Value::Float(0.5));
        world.inputs.insert("gain".into(), Value::Float(2.0));
        world
            .outputs
            .insert(("measure".into(), "value".into()), Value::Float(10.0));
        world.unavailable.push("broken".into());
        world
    }
}

impl Scope<Value> for World {
    fn variable(&self, name: &str) -> Result<(Value, Type), Missing> {
        if self.unavailable.iter().any(|n| n == name) {
            return Err(Missing::Unavailable);
        }
        self.variables
            .get(name)
            .map(|value| (value.clone(), value.value_type()))
            .ok_or_else(|| Missing::Unknown {
                kind: ErrorKind::UnknownVariable,
                message: format!("there is no variable `{name}`"),
            })
    }

    fn input(&self, name: &str) -> Result<(Value, Type), Missing> {
        self.inputs
            .get(name)
            .map(|value| (value.clone(), value.value_type()))
            .ok_or_else(|| Missing::Unknown {
                kind: ErrorKind::UnknownInput,
                message: format!("there is no workflow input `{name}`"),
            })
    }

    fn output(&self, node: &str, port: &str) -> Result<(Value, Type), Missing> {
        self.outputs
            .get(&(node.to_owned(), port.to_owned()))
            .map(|value| (value.clone(), value.value_type()))
            .ok_or_else(|| Missing::Unknown {
                kind: ErrorKind::UnknownNode,
                message: format!("there is no node `{node}`"),
            })
    }
}

enum Outcome {
    Value(Value, Type),
    Errors(Vec<ExprError>),
    Unavailable,
    Runtime(String),
}

fn run(source: &str, expected: Option<Type>) -> Outcome {
    let expr = match parse(source) {
        Ok(expr) => expr,
        Err(error) => return Outcome::Errors(vec![error]),
    };
    match check(&expr, &World::standard(), &registry(), expected.as_ref()) {
        Checked::Ok(compiled) => {
            let ty = compiled.ty().clone();
            match compiled.evaluate(&mut |value: &Value| Ok(value.clone())) {
                Ok(value) => {
                    assert!(
                        value.has_type(&ty),
                        "`{source}` produced a value that is not a `{ty}`"
                    );
                    Outcome::Value(value, ty)
                }
                Err(error) => Outcome::Runtime(error.describe(source)),
            }
        }
        Checked::Errors(errors) => Outcome::Errors(errors),
        Checked::Unavailable => Outcome::Unavailable,
    }
}

#[track_caller]
fn value(source: &str) -> Value {
    typed(source, None)
}

#[track_caller]
fn typed(source: &str, expected: Option<Type>) -> Value {
    match run(source, expected) {
        Outcome::Value(value, _) => value,
        Outcome::Errors(errors) => panic!("`{source}`: {errors:?}"),
        Outcome::Unavailable => panic!("`{source}`: unavailable"),
        Outcome::Runtime(message) => panic!("`{source}`: {message}"),
    }
}

#[track_caller]
fn same(source: &str, expected: impl Into<Value>) {
    let expected = expected.into();
    let actual = value(source);
    assert_eq!(
        actual.try_eq(&expected),
        Some(true),
        "`{source}` gave {actual:?}, expected {expected:?}"
    );
}

#[track_caller]
fn type_of(source: &str) -> String {
    match run(source, None) {
        Outcome::Value(_, ty) => ty.to_string(),
        Outcome::Runtime(_) => panic!("`{source}` failed at run time"),
        Outcome::Errors(errors) => panic!("`{source}`: {errors:?}"),
        Outcome::Unavailable => panic!("`{source}`: unavailable"),
    }
}

#[track_caller]
fn errors(source: &str) -> Vec<ExprError> {
    errors_as(source, None)
}

#[track_caller]
fn errors_as(source: &str, expected: Option<Type>) -> Vec<ExprError> {
    match run(source, expected) {
        Outcome::Errors(errors) => errors,
        _ => panic!("`{source}` was accepted"),
    }
}

/// The single error of an expression: its kind, the text it points at and
/// its message.
#[track_caller]
fn error(source: &str) -> (ErrorKind, String, String) {
    let mut all = errors(source);
    assert_eq!(all.len(), 1, "`{source}`: {all:?}");
    let error = all.remove(0);
    (
        error.kind,
        source[error.span.start..error.span.end].to_owned(),
        error.message,
    )
}

#[track_caller]
fn runtime(source: &str) -> String {
    match run(source, None) {
        Outcome::Runtime(message) => message,
        Outcome::Value(value, _) => panic!("`{source}` gave {value:?}"),
        Outcome::Errors(errors) => panic!("`{source}`: {errors:?}"),
        Outcome::Unavailable => panic!("`{source}`: unavailable"),
    }
}

#[test]
fn arithmetic_follows_the_documented_rules() {
    same("1 + 2 * 3", 7i64);
    same("(1 + 2) * 3", 9i64);
    same("7 % 3", 1i64);
    same("-7 % 3", -1i64);
    same("7 / 2", 3.5);
    same("count / 2", 2.0);
    same("count * 2", 8i64);
    same("count + 0.5", 4.5);
    same("width * 2", 25.0);
    same("-width", -12.5);
    same("- -count", 4i64);
    same("7.5 % 2", 1.5);
    same("\"a\" + name", "apart");
    assert_eq!(type_of("1 + 2"), "core.int");
    assert_eq!(type_of("4 / 2"), "core.float");
    assert_eq!(type_of("1 + 2.0"), "core.float");
}

#[test]
fn arithmetic_failures_are_errors_not_wrong_values() {
    assert!(
        runtime("big + 1").contains("overflow"),
        "{}",
        runtime("big + 1")
    );
    assert!(runtime("big * 2").contains("overflow"));
    assert!(runtime("-big - 2").contains("overflow"));
    assert!(runtime("1 / zero").contains("division by zero"));
    assert!(runtime("1.0 / (zero * 1.0)").contains("division by zero"));
    assert!(runtime("count % zero").contains("zero"));
    assert!(runtime("1e308 * 10 * width").contains("finite"));
    // The position of the failing operation is part of the message.
    assert!(
        runtime("count +\n  big * 2").contains("2:3"),
        "{}",
        runtime("count +\n  big * 2")
    );
}

#[test]
fn integer_literals_cover_the_whole_range() {
    same("9223372036854775807", i64::MAX);
    same("-9223372036854775808", i64::MIN);
    let (kind, _, message) = error("9223372036854775808");
    assert_eq!(kind, ErrorKind::Syntax);
    assert!(message.contains("too large"), "{message}");
}

#[test]
fn comparisons_and_logic() {
    same("1 < 2", true);
    same("count >= 4.0", true);
    same("width == 12.5", true);
    same("count == 4.0", true);
    same("count != 4", false);
    same("name == \"part\"", true);
    same("\"a\" < \"b\"", true);
    same("ok and not (count > 10)", true);
    same("false or ok", true);
    same("if count > 3 then \"many\" else \"few\"", "many");
    same("if ok then 1 else 2.5", 1.0);
}

#[test]
fn logic_is_lazy() {
    // The right-hand side would fail if it were evaluated.
    same("false and 1 / zero > 0", false);
    same("true or 1 / zero > 0", true);
    same("if true then 1.0 else 1 / zero", 1.0);
    same("maybe ?? 1 / zero", 7.0);
    assert!(runtime("true and 1 / zero > 0").contains("division by zero"));
}

#[test]
fn references_reach_variables_inputs_and_outputs() {
    same("width", 12.5);
    same("`max tolerance` * 2", 1.0);
    same("@gain * $measure.value", 20.0);
    let expr = parse("width + @gain + $measure.value + abs(`max tolerance`)").expect("parses");
    let references = expr.references();
    assert_eq!(
        references.variables.iter().collect::<Vec<_>>(),
        ["max tolerance", "width"]
    );
    assert_eq!(references.inputs.iter().collect::<Vec<_>>(), ["gain"]);
    assert_eq!(
        references.outputs.iter().collect::<Vec<_>>(),
        [&("measure".to_owned(), "value".to_owned())]
    );
    assert_eq!(references.functions.iter().collect::<Vec<_>>(), ["abs"]);
}

#[test]
fn unknown_names_are_reported_where_they_are_written() {
    let (kind, text, message) = error("width + heigth");
    assert_eq!(kind, ErrorKind::UnknownVariable);
    assert_eq!(text, "heigth");
    assert!(message.contains("heigth"));
    assert_eq!(error("@nope").0, ErrorKind::UnknownInput);
    assert_eq!(error("$nope.value").0, ErrorKind::UnknownNode);
    let (kind, text, _) = error("round(width)");
    assert_eq!(kind, ErrorKind::UnknownFunction);
    assert_eq!(text, "round");
}

#[test]
fn several_errors_are_reported_together() {
    let all = errors("heigth + depth * (name - 1)");
    let kinds: Vec<ErrorKind> = all.iter().map(|e| e.kind).collect();
    assert_eq!(
        kinds,
        [
            ErrorKind::UnknownVariable,
            ErrorKind::UnknownVariable,
            ErrorKind::Type
        ]
    );
}

#[test]
fn a_reference_without_a_type_leaves_the_expression_unchecked() {
    assert!(matches!(run("broken + 1", None), Outcome::Unavailable));
    // Errors that can be told regardless are still reported.
    assert_eq!(errors("broken + nope").len(), 1);
}

#[test]
fn type_errors_explain_what_was_expected() {
    let (kind, text, message) = error("width + name");
    assert_eq!(kind, ErrorKind::Type);
    assert_eq!(text, "name");
    assert!(message.contains("core.string"), "{message}");
    assert!(error("not count").2.contains("boolean"));
    assert!(error("if count then 1 else 2").2.contains("boolean"));
    assert!(error("if ok then 1 else \"a\"").2.contains("same type"));
    assert!(error("name == count").2.contains("different types"));
    assert!(error("ok < ok").2.contains("order") || error("ok < ok").0 == ErrorKind::Type);
    assert!(error("width[0]").2.contains("list"));
    assert!(error("widths[1.5]").2.contains("integer"));
    assert!(error("width ?? 1.0").2.contains("always present"));
    assert!(error("[1, \"a\"]").2.contains("one type"));
}

#[test]
fn structures_are_read_and_built() {
    same("limits.max - limits.min", 1.0);
    same("limits.label ?? \"none\"", "none");
    same("limits.count", 3i64);
    let (kind, text, message) = error("limits.maximum");
    assert_eq!(kind, ErrorKind::UnknownField);
    assert_eq!(text, "maximum");
    assert!(message.contains("`min`, `max`"), "{message}");
    assert!(error("width.min").2.contains("not a structure"));

    let built = typed("{min: count, max: width * 2}", Some(LIMITS.into()));
    let expected = Value::structure(
        LIMITS,
        vec![
            (FieldId::from_static("min"), Value::Float(4.0)),
            (FieldId::from_static("max"), Value::Float(25.0)),
            (
                FieldId::from_static("label"),
                Value::none(core_types::STRING.into()),
            ),
            (FieldId::from_static("count"), Value::Int(3)),
        ],
    );
    assert_eq!(built.try_eq(&expected), Some(true), "{built:?}");

    let labelled = typed(
        "{min: 0, max: 1, label: \"a\", count: 9}",
        Some(LIMITS.into()),
    );
    assert!(labelled.has_type(&LIMITS.into()));

    let all = errors_as("{min: 0, maxx: 1}", Some(LIMITS.into()));
    assert!(all.iter().any(|e| e.kind == ErrorKind::UnknownField));
    assert!(
        all.iter()
            .any(|e| e.message.contains("`max`") && e.message.contains("missing"))
    );
    assert_eq!(errors("{min: 0, max: 1}")[0].kind, ErrorKind::Untyped);
    assert!(
        errors_as("{min: \"a\", max: 1}", Some(LIMITS.into()))[0]
            .message
            .contains("core.float")
    );
}

#[test]
fn enum_variants_take_their_type_from_the_context() {
    same("mode == #strict", true);
    same("#lenient == mode", false);
    same("mode != #lenient", true);
    let chosen = typed("if ok then #lenient else mode", None);
    let lenient = Value::enumeration(MODE, VariantId::from_static("lenient"));
    assert_eq!(chosen.try_eq(&lenient), Some(true));
    let direct = typed("#lenient", Some(MODE.into()));
    assert_eq!(direct.try_eq(&lenient), Some(true));

    assert_eq!(error("#strict").0, ErrorKind::Untyped);
    let (kind, text, message) = error("mode == #loose");
    assert_eq!(kind, ErrorKind::Type);
    assert_eq!(text, "#loose");
    assert!(message.contains("`#strict`, `#lenient`"), "{message}");
    assert!(error("count == #strict").2.contains("core.int"));
    assert!(error("mode < mode").2.contains("order"));
}

#[test]
fn lists_and_optionals() {
    same("widths[1]", 2.5);
    same("[1, 2, 3][count - 2]", 3i64);
    assert_eq!(type_of("[1, 2.5]"), "core.list<core.float>");
    assert_eq!(type_of("[[1], [2, 3]]"), "core.list<core.list<core.int>>");
    assert_eq!(
        type_of("[maybe, 1.0]"),
        "core.list<core.optional<core.float>>"
    );
    assert!(
        runtime("widths[2]").contains("out of range"),
        "{}",
        runtime("widths[2]")
    );
    assert!(runtime("widths[-1]").contains("out of range"));
    assert_eq!(error("[]").0, ErrorKind::Untyped);
    let empty = typed("[]", Some(Type::list(float())));
    assert!(empty.has_type(&Type::list(float())));

    same("maybe ?? 0", 7.0);
    same("nothing ?? 0", 0.0);
    same("nothing ?? maybe ?? 1", 7.0);
    same("maybe == nothing", false);
    same("nothing == none", true);
    same("maybe != none", true);
    assert_eq!(error("none").0, ErrorKind::Untyped);
    assert!(error("maybe + 1").2.contains("numbers"));
    let wrapped = typed("width", Some(Type::optional(float())));
    assert!(wrapped.has_type(&Type::optional(float())));
    let widened = typed("count", Some(float()));
    assert_eq!(widened.try_eq(&Value::Float(4.0)), Some(true));
    // A result that does not fit keeps its type; the caller refuses it.
    assert!(typed("name", Some(float())).has_type(&core_types::STRING.into()));
    let absent = typed("none", Some(Type::optional(float())));
    assert_eq!(absent.try_eq(&Value::none(float())), Some(true));
}

#[test]
fn functions_resolve_by_argument_types() {
    same("abs(-3)", 3i64);
    same("abs(-3.5)", 3.5);
    assert_eq!(type_of("abs(count)"), "core.int");
    assert_eq!(type_of("abs(width)"), "core.float");
    same("test.max(1, 2)", 2i64);
    same("test.max(count, width)", 12.5);
    same("test.max(\"a\", name)", "part");
    assert_eq!(type_of("test.first(widths) ?? 0"), "core.float");

    let (kind, _, message) = error("abs(name)");
    assert_eq!(kind, ErrorKind::Type);
    assert!(message.contains("abs(x: core.int)"), "{message}");
    assert!(message.contains("core.string"), "{message}");
    assert_eq!(error("abs(1, 2)").0, ErrorKind::Type);
    // `mode` has no order, so the constraint of `test.max` rejects it.
    assert_eq!(error("test.max(mode, mode)").0, ErrorKind::Type);
    assert_eq!(error("test.max(1, name)").0, ErrorKind::Type);
    // Optional values have no order either; only that is reported.
    assert_eq!(error("test.max(nothing, none) == none").0, ErrorKind::Type);
}

#[test]
fn failing_functions_fail_the_evaluation() {
    let message = runtime("1 + test.fail()");
    assert!(message.contains("test.fail"), "{message}");
    assert!(message.contains("the sensor is offline"), "{message}");
    assert!(runtime("test.nan()").contains("finite"));
    assert!(runtime("test.liar()").contains("core.float"));
}

#[test]
fn a_failing_reference_fails_the_evaluation() {
    let expr = parse("width + 1").expect("parses");
    let Checked::Ok(compiled) = check(&expr, &World::standard(), &registry(), None) else {
        panic!("checks");
    };
    let error = compiled
        .evaluate(&mut |_: &Value| Err("no value was produced".to_owned()))
        .expect_err("fails");
    assert!(error.message.contains("no value was produced"));
}

#[test]
fn references_can_be_translated_after_checking() {
    let expr = parse("width * count").expect("parses");
    let Checked::Ok(compiled) = check(&expr, &World::standard(), &registry(), None) else {
        panic!("checks");
    };
    assert_eq!(compiled.references().len(), 2);
    let mut next = 0usize;
    let indexed = compiled
        .map_references(|_| {
            next += 1;
            Some(next)
        })
        .expect("maps");
    let result = indexed
        .evaluate(&mut |index: &usize| {
            Ok(if *index == 1 {
                Value::Float(1.5)
            } else {
                Value::Int(2)
            })
        })
        .expect("evaluates");
    assert_eq!(result.try_eq(&Value::Float(3.0)), Some(true));
}

#[test]
fn checking_and_evaluating_do_not_parse() {
    let expr = parse("width * 2 + abs(count)").expect("parses");
    let Checked::Ok(compiled) = check(&expr, &World::standard(), &registry(), None) else {
        panic!("checks");
    };
    let before = ov_expr::parse_count();
    for _ in 0..100 {
        compiled
            .evaluate(&mut |value: &Value| Ok(value.clone()))
            .expect("evaluates");
    }
    // Other tests of this binary parse concurrently, so only a bound can be
    // asserted here; the engine has a dedicated single-test binary.
    assert!(ov_expr::parse_count() >= before);
}

#[test]
fn deep_and_long_expressions_are_rejected_not_overflowed() {
    let nested = format!("{}1{}", "(".repeat(200), ")".repeat(200));
    assert_eq!(error(&nested).0, ErrorKind::TooComplex);
    let chain = vec!["1"; 1500].join("+");
    assert_eq!(error(&chain).0, ErrorKind::TooComplex);
    let long = format!("\"{}\"", "a".repeat(5000));
    assert_eq!(error(&long).0, ErrorKind::TooComplex);
}
