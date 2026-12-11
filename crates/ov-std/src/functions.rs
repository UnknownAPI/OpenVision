//! Functions for expressions. They are registered like the nodes are and
//! have no special standing: an extension adds its own in the same way.
//!
//! A function never returns a wrong value: what it cannot compute is an
//! error, which fails the evaluation of the expression that called it.

use std::cmp::Ordering;

use ov_core::{
    Capability, FunctionDefinition, FunctionError, FunctionId, Registrar, Type, TypeParameter,
    TypeVarId, Value, core_types,
};

type Outcome = Result<Value, FunctionError>;

fn float() -> Type {
    core_types::FLOAT.into()
}
fn int() -> Type {
    core_types::INT.into()
}
fn boolean() -> Type {
    core_types::BOOL.into()
}
fn string() -> Type {
    core_types::STRING.into()
}
fn t() -> Type {
    Type::var(TypeVarId::from_static("t"))
}
fn any() -> TypeParameter {
    TypeParameter::new(TypeVarId::from_static("t"), "Value")
}

fn function(id: &'static str, result: Type, description: &str) -> FunctionDefinition {
    FunctionDefinition::new(FunctionId::from_static(id), result).with_description(description)
}

/// The engine checks arguments against the signature before a call, so this
/// is reached only if a function is called by other means.
fn bad_arguments() -> FunctionError {
    FunctionError::new("called with arguments that do not match its signature")
}

fn order(a: &Value, b: &Value) -> Result<Ordering, FunctionError> {
    a.try_cmp(b)
        .ok_or_else(|| FunctionError::new("the values have no order"))
}

/// Converts a rounded float to an integer, refusing what does not fit.
fn to_int(value: f64) -> Outcome {
    // `i64::MAX as f64` rounds up to 2^63, which is itself out of range.
    const LIMIT: f64 = 9_223_372_036_854_775_808.0;
    if (-LIMIT..LIMIT).contains(&value) {
        #[allow(clippy::cast_possible_truncation)]
        Ok(Value::Int(value as i64))
    } else {
        Err(FunctionError::new(format!(
            "{value} does not fit an integer"
        )))
    }
}

fn float_unary(
    r: &mut Registrar,
    id: &'static str,
    description: &str,
    apply: impl Fn(f64) -> Result<f64, FunctionError> + Send + Sync + 'static,
) {
    r.register_function(
        function(id, float(), description).with_param("x", float()),
        move |args| match args {
            [Value::Float(x)] => apply(*x).map(Value::Float),
            _ => Err(bad_arguments()),
        },
    );
}

fn float_binary(
    r: &mut Registrar,
    id: &'static str,
    names: (&str, &str),
    description: &str,
    apply: impl Fn(f64, f64) -> f64 + Send + Sync + 'static,
) {
    r.register_function(
        function(id, float(), description)
            .with_param(names.0, float())
            .with_param(names.1, float()),
        move |args| match args {
            [Value::Float(a), Value::Float(b)] => Ok(Value::Float(apply(*a, *b))),
            _ => Err(bad_arguments()),
        },
    );
}

fn rounding(
    r: &mut Registrar,
    id: &'static str,
    description: &str,
    apply: impl Fn(f64) -> f64 + Send + Sync + 'static,
) {
    r.register_function(
        function(id, int(), description).with_param("x", float()),
        move |args| match args {
            [Value::Float(x)] => to_int(apply(*x)),
            _ => Err(bad_arguments()),
        },
    );
}

pub fn register(r: &mut Registrar) {
    // ---------------------------------------------------------- numbers
    r.register_function(
        function("abs", int(), "Absolute value.").with_param("x", int()),
        |args| match args {
            [Value::Int(x)] => x
                .checked_abs()
                .map(Value::Int)
                .ok_or_else(|| FunctionError::new("integer overflow")),
            _ => Err(bad_arguments()),
        },
    );
    float_unary(r, "abs", "Absolute value.", |x| Ok(x.abs()));

    let comparable = || any().with_constraint(Capability::Comparable);
    r.register_function(
        function("min", t(), "The smaller of two values.")
            .with_type_param(comparable())
            .with_param("a", t())
            .with_param("b", t()),
        |args| match args {
            [a, b] => Ok(if order(b, a)? == Ordering::Less { b } else { a }.clone()),
            _ => Err(bad_arguments()),
        },
    );
    r.register_function(
        function("max", t(), "The larger of two values.")
            .with_type_param(comparable())
            .with_param("a", t())
            .with_param("b", t()),
        |args| match args {
            [a, b] => Ok(if order(b, a)? == Ordering::Greater {
                b
            } else {
                a
            }
            .clone()),
            _ => Err(bad_arguments()),
        },
    );
    r.register_function(
        function(
            "clamp",
            t(),
            "`x` limited to the range from `low` to `high`. Fails if `low` is above `high`.",
        )
        .with_type_param(comparable())
        .with_param("x", t())
        .with_param("low", t())
        .with_param("high", t()),
        |args| match args {
            [x, low, high] => {
                if order(low, high)? == Ordering::Greater {
                    return Err(FunctionError::new(format!(
                        "the lower limit {low} is above the upper limit {high}"
                    )));
                }
                Ok(if order(x, low)? == Ordering::Less {
                    low
                } else if order(x, high)? == Ordering::Greater {
                    high
                } else {
                    x
                }
                .clone())
            }
            _ => Err(bad_arguments()),
        },
    );

    float_unary(
        r,
        "sqrt",
        "Square root. Fails for a negative number.",
        |x| {
            if x < 0.0 {
                Err(FunctionError::new(format!(
                    "{x} is negative and has no square root"
                )))
            } else {
                Ok(x.sqrt())
            }
        },
    );
    float_unary(r, "exp", "e raised to the power `x`.", |x| Ok(x.exp()));
    float_unary(
        r,
        "ln",
        "Natural logarithm. Fails unless `x` is above zero.",
        |x| {
            if x > 0.0 {
                Ok(x.ln())
            } else {
                Err(FunctionError::new(format!(
                    "{x} is not above zero and has no logarithm"
                )))
            }
        },
    );
    float_unary(r, "sin", "Sine of an angle in radians.", |x| Ok(x.sin()));
    float_unary(r, "cos", "Cosine of an angle in radians.", |x| Ok(x.cos()));
    float_binary(
        r,
        "pow",
        ("base", "exponent"),
        "`base` raised to the power `exponent`.",
        f64::powf,
    );
    float_binary(
        r,
        "atan2",
        ("y", "x"),
        "Angle in radians of the point (`x`, `y`), from -π to π.",
        f64::atan2,
    );
    float_binary(
        r,
        "hypot",
        ("x", "y"),
        "Length of the hypotenuse: the distance of (`x`, `y`) from the origin.",
        f64::hypot,
    );

    rounding(
        r,
        "round",
        "The nearest integer; halves round away from zero.",
        f64::round,
    );
    rounding(r, "floor", "The largest integer not above `x`.", f64::floor);
    rounding(r, "ceil", "The smallest integer not below `x`.", f64::ceil);

    // ------------------------------------------------------------ lists
    r.register_function(
        function("length", int(), "Number of elements.")
            .with_type_param(any())
            .with_param("items", Type::list(t())),
        |args| match args {
            [Value::List(list)] => i64::try_from(list.items().len())
                .map(Value::Int)
                .map_err(|_| FunctionError::new("the list is too long")),
            _ => Err(bad_arguments()),
        },
    );
    r.register_function(
        function("length", int(), "Number of characters.").with_param("text", string()),
        |args| match args {
            [Value::String(text)] => i64::try_from(text.chars().count())
                .map(Value::Int)
                .map_err(|_| FunctionError::new("the text is too long")),
            _ => Err(bad_arguments()),
        },
    );
    r.register_function(
        function("contains", boolean(), "Whether an element equals `value`.")
            .with_type_param(any().with_constraint(Capability::Equatable))
            .with_param("items", Type::list(t()))
            .with_param("value", t()),
        |args| match args {
            [Value::List(list), value] => {
                for item in list.items() {
                    match item.try_eq(value) {
                        Some(true) => return Ok(Value::Bool(true)),
                        Some(false) => {}
                        None => return Err(FunctionError::new("the values cannot be compared")),
                    }
                }
                Ok(Value::Bool(false))
            }
            _ => Err(bad_arguments()),
        },
    );
    r.register_function(
        function("contains", boolean(), "Whether `part` occurs in `text`.")
            .with_param("text", string())
            .with_param("part", string()),
        |args| match args {
            [Value::String(text), Value::String(part)] => {
                Ok(Value::Bool(text.contains(part.as_ref() as &str)))
            }
            _ => Err(bad_arguments()),
        },
    );
    r.register_function(
        function(
            "first",
            Type::optional(t()),
            "The first element; absent for an empty list.",
        )
        .with_type_param(any())
        .with_param("items", Type::list(t())),
        |args| match args {
            [Value::List(list)] => Ok(match list.items().first() {
                Some(item) => Value::some(item.clone()),
                None => Value::none(list.element_type().clone()),
            }),
            _ => Err(bad_arguments()),
        },
    );
    r.register_function(
        function(
            "last",
            Type::optional(t()),
            "The last element; absent for an empty list.",
        )
        .with_type_param(any())
        .with_param("items", Type::list(t())),
        |args| match args {
            [Value::List(list)] => Ok(match list.items().last() {
                Some(item) => Value::some(item.clone()),
                None => Value::none(list.element_type().clone()),
            }),
            _ => Err(bad_arguments()),
        },
    );
    for (id, wanted, description) in [
        (
            "smallest",
            Ordering::Less,
            "The smallest element; absent for an empty list.",
        ),
        (
            "largest",
            Ordering::Greater,
            "The largest element; absent for an empty list.",
        ),
    ] {
        r.register_function(
            function(id, Type::optional(t()), description)
                .with_type_param(comparable())
                .with_param("items", Type::list(t())),
            move |args| match args {
                [Value::List(list)] => {
                    let mut best: Option<&Value> = None;
                    for item in list.items() {
                        best = match best {
                            Some(current) if order(item, current)? != wanted => Some(current),
                            _ => Some(item),
                        };
                    }
                    Ok(match best {
                        Some(item) => Value::some(item.clone()),
                        None => Value::none(list.element_type().clone()),
                    })
                }
                _ => Err(bad_arguments()),
            },
        );
    }
    r.register_function(
        function("sum", int(), "Sum of the elements; 0 for an empty list.")
            .with_param("items", Type::list(int())),
        |args| match args {
            [Value::List(list)] => {
                let mut total = 0i64;
                for item in list.items() {
                    let Value::Int(item) = item else {
                        return Err(bad_arguments());
                    };
                    total = total
                        .checked_add(*item)
                        .ok_or_else(|| FunctionError::new("integer overflow"))?;
                }
                Ok(Value::Int(total))
            }
            _ => Err(bad_arguments()),
        },
    );
    r.register_function(
        function("sum", float(), "Sum of the elements; 0 for an empty list.")
            .with_param("items", Type::list(float())),
        |args| match args {
            [Value::List(list)] => floats(list.items()).map(|v| Value::Float(v.iter().sum())),
            _ => Err(bad_arguments()),
        },
    );
    r.register_function(
        function(
            "mean",
            float(),
            "Arithmetic mean of the elements. Fails for an empty list.",
        )
        .with_param("items", Type::list(float())),
        |args| match args {
            [Value::List(list)] => {
                let values = floats(list.items())?;
                if values.is_empty() {
                    return Err(FunctionError::new("an empty list has no mean"));
                }
                #[allow(clippy::cast_precision_loss)]
                let count = values.len() as f64;
                Ok(Value::Float(values.iter().sum::<f64>() / count))
            }
            _ => Err(bad_arguments()),
        },
    );

    // ------------------------------------------------- optionals, text
    r.register_function(
        function(
            "is_some",
            boolean(),
            "Whether an optional value is present.",
        )
        .with_type_param(any())
        .with_param("value", Type::optional(t())),
        |args| match args {
            [Value::Optional(optional)] => Ok(Value::Bool(optional.value().is_some())),
            _ => Err(bad_arguments()),
        },
    );
    for (ty, description) in [
        (int(), "The integer as text."),
        (
            float(),
            "The number as text, in the shortest form that reads back as the same number.",
        ),
        (boolean(), "`true` or `false`."),
    ] {
        r.register_function(
            function("to_string", string(), description).with_param("value", ty),
            |args| match args {
                [Value::Int(value)] => Ok(Value::from(value.to_string())),
                [Value::Float(value)] => Ok(Value::from(value.to_string())),
                [Value::Bool(value)] => Ok(Value::from(value.to_string())),
                _ => Err(bad_arguments()),
            },
        );
    }
    register_text_and_lists(r);
}

/// A text function: identifier, description, implementation.
type TextFunction = (&'static str, &'static str, fn(&str) -> String);

/// Text and list functions asked for by the real-world showcase (G6).
/// There are no lambdas in the language, so a predicate `filter` or a
/// comprehension is not offered here (docs/expressions.md).
fn register_text_and_lists(r: &mut Registrar) {
    r.register_function(
        function("count", int(), "Number of elements equal to `value`.")
            .with_type_param(any().with_constraint(Capability::Equatable))
            .with_param("items", Type::list(t()))
            .with_param("value", t()),
        |args| match args {
            [Value::List(list), value] => {
                let mut n = 0i64;
                for item in list.items() {
                    match item.try_eq(value) {
                        Some(true) => n += 1,
                        Some(false) => {}
                        None => return Err(FunctionError::new("the values cannot be compared")),
                    }
                }
                Ok(Value::Int(n))
            }
            _ => Err(bad_arguments()),
        },
    );
    r.register_function(
        function(
            "concat",
            Type::list(t()),
            "The elements of `a` followed by those of `b`.",
        )
        .with_type_param(any())
        .with_param("a", Type::list(t()))
        .with_param("b", Type::list(t())),
        |args| match args {
            [Value::List(a), Value::List(b)] => {
                let items: Vec<Value> = a.items().iter().chain(b.items()).cloned().collect();
                Value::list(a.element_type().clone(), items)
                    .map_err(|e| FunctionError::new(e.to_string()))
            }
            _ => Err(bad_arguments()),
        },
    );
    r.register_function(
        function(
            "replace",
            string(),
            "`text` with every occurrence of `from` replaced by `to`, exactly as written \
             (case-sensitive, left to right, without overlaps). `from` must not be empty. \
             Only the characters named are touched: nothing is treated as equivalent \
             unless an expression says so.",
        )
        .with_param("text", string())
        .with_param("from", string())
        .with_param("to", string()),
        |args| match args {
            [Value::String(text), Value::String(from), Value::String(to)] => {
                if from.is_empty() {
                    return Err(FunctionError::new("`from` is empty"));
                }
                Ok(Value::from(text.replace(from.as_ref() as &str, to)))
            }
            _ => Err(bad_arguments()),
        },
    );
    let text_functions: [TextFunction; 3] = [
        (
            "upper",
            "`text` in upper case (Unicode rules; e.g. ß becomes SS).",
            str::to_uppercase,
        ),
        (
            "lower",
            "`text` in lower case (Unicode rules).",
            str::to_lowercase,
        ),
        (
            "trim",
            "`text` without white space at its start and end.",
            |text| text.trim().to_owned(),
        ),
    ];
    for (id, description, apply) in text_functions {
        r.register_function(
            function(id, string(), description).with_param("text", string()),
            move |args| match args {
                [Value::String(text)] => Ok(Value::from(apply(text))),
                _ => Err(bad_arguments()),
            },
        );
    }
    r.register_function(
        function(
            "to_string",
            string(),
            "The identifier of an enum's variant, e.g. `good` for #good.",
        )
        .with_type_param(any().with_constraint(Capability::Enumeration))
        .with_param("value", t()),
        |args| match args {
            [Value::Enum(value)] => Ok(Value::from(value.variant().as_str())),
            _ => Err(bad_arguments()),
        },
    );
    r.register_function(
        function(
            "magnitude",
            float(),
            "The number of a quantity in the unit it is written in (5 mm gives 5.0, \
             0.5 cm gives 0.5); see `unit`.",
        )
        .with_type_param(any().with_constraint(Capability::Quantity))
        .with_param("value", t()),
        |args| match args {
            [Value::Quantity(q)] => Ok(Value::Float(q.magnitude())),
            _ => Err(bad_arguments()),
        },
    );
    r.register_function(
        function(
            "unit",
            string(),
            "The identifier of the unit a quantity is written in, e.g. `mm`.",
        )
        .with_type_param(any().with_constraint(Capability::Quantity))
        .with_param("value", t()),
        |args| match args {
            [Value::Quantity(q)] => Ok(Value::from(q.unit_id().as_str())),
            _ => Err(bad_arguments()),
        },
    );
}

fn floats(items: &[Value]) -> Result<Vec<f64>, FunctionError> {
    items
        .iter()
        .map(|item| match item {
            Value::Float(value) => Ok(*value),
            _ => Err(bad_arguments()),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use ov_core::{Registry, Value};

    use super::*;
    use crate::StdExtension;

    fn registry() -> Registry {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&StdExtension).unwrap();
        registry
    }

    /// Calls the overload whose parameter count and first parameter accept
    /// the arguments, the way the expression checker would have chosen it.
    fn call(name: &str, args: &[Value]) -> Outcome {
        let registry = registry();
        let overloads = registry.function(name);
        assert!(!overloads.is_empty(), "no function `{name}`");
        let mut last = Err(bad_arguments());
        for overload in overloads {
            if overload.definition.params.len() != args.len() {
                continue;
            }
            last = (overload.implementation)(args);
            if !matches!(&last, Err(e) if e.message == bad_arguments().message) {
                break;
            }
        }
        last
    }

    #[track_caller]
    fn same(actual: Outcome, expected: impl Into<Value>) {
        let (actual, expected) = (actual.unwrap(), expected.into());
        assert_eq!(
            actual.try_eq(&expected),
            Some(true),
            "{actual} != {expected}"
        );
    }

    fn list(values: &[f64]) -> Value {
        Value::list(float(), values.iter().map(|v| Value::Float(*v)).collect()).unwrap()
    }

    #[test]
    fn numbers() {
        same(call("abs", &[Value::Int(-3)]), 3i64);
        same(call("abs", &[Value::Float(-3.5)]), 3.5);
        assert!(call("abs", &[Value::Int(i64::MIN)]).is_err());
        same(call("min", &[Value::Int(2), Value::Int(1)]), 1i64);
        same(call("max", &[Value::Float(2.0), Value::Float(1.0)]), 2.0);
        same(call("max", &[Value::from("a"), Value::from("b")]), "b");
        let clamp = |x: f64, low: f64, high: f64| {
            call(
                "clamp",
                &[Value::Float(x), Value::Float(low), Value::Float(high)],
            )
        };
        same(clamp(5.0, 0.0, 1.0), 1.0);
        same(clamp(-5.0, 0.0, 1.0), 0.0);
        same(clamp(0.5, 0.0, 1.0), 0.5);
        assert!(clamp(0.5, 1.0, 0.0).unwrap_err().message.contains("above"));
        same(call("sqrt", &[Value::Float(9.0)]), 3.0);
        assert!(call("sqrt", &[Value::Float(-1.0)]).is_err());
        assert!(call("ln", &[Value::Float(0.0)]).is_err());
        same(
            call("pow", &[Value::Float(2.0), Value::Float(10.0)]),
            1024.0,
        );
        same(call("hypot", &[Value::Float(3.0), Value::Float(4.0)]), 5.0);
        same(call("round", &[Value::Float(2.5)]), 3i64);
        same(call("round", &[Value::Float(-2.5)]), -3i64);
        same(call("floor", &[Value::Float(-0.5)]), -1i64);
        same(call("ceil", &[Value::Float(0.1)]), 1i64);
        assert!(call("round", &[Value::Float(1e30)]).is_err());
        assert!(call("round", &[Value::Float(f64::NAN)]).is_err());
    }

    #[test]
    fn lists() {
        let values = list(&[2.0, 0.5, 4.0]);
        let empty = list(&[]);
        same(call("length", std::slice::from_ref(&values)), 3i64);
        same(call("length", &[Value::from("héllo")]), 5i64);
        same(call("contains", &[values.clone(), Value::Float(0.5)]), true);
        same(
            call("contains", &[values.clone(), Value::Float(9.0)]),
            false,
        );
        same(
            call("contains", &[Value::from("height"), Value::from("eig")]),
            true,
        );
        same(
            call("first", std::slice::from_ref(&values)),
            Value::some(2.0.into()),
        );
        same(
            call("last", std::slice::from_ref(&values)),
            Value::some(4.0.into()),
        );
        same(
            call("first", std::slice::from_ref(&empty)),
            Value::none(float()),
        );
        same(
            call("smallest", std::slice::from_ref(&values)),
            Value::some(0.5.into()),
        );
        same(
            call("largest", std::slice::from_ref(&values)),
            Value::some(4.0.into()),
        );
        same(
            call("largest", std::slice::from_ref(&empty)),
            Value::none(float()),
        );
        same(call("sum", std::slice::from_ref(&values)), 6.5);
        same(call("mean", &[list(&[1.0, 2.0])]), 1.5);
        assert!(call("mean", &[empty]).is_err());
        let ints = Value::list(int(), vec![Value::Int(i64::MAX), Value::Int(1)]).unwrap();
        assert!(
            call("sum", &[ints])
                .unwrap_err()
                .message
                .contains("overflow")
        );
    }

    #[test]
    fn optionals_and_text() {
        same(call("is_some", &[Value::some(1.0.into())]), true);
        same(call("is_some", &[Value::none(float())]), false);
        same(call("to_string", &[Value::Int(-4)]), "-4");
        same(call("to_string", &[Value::Float(0.1)]), "0.1");
        same(call("to_string", &[Value::Bool(true)]), "true");
    }

    #[test]
    fn every_function_is_described() {
        let registry = registry();
        for function in registry.functions() {
            assert!(
                !function.definition.description.is_empty(),
                "`{}` has no description",
                function.definition.id
            );
        }
    }
}
