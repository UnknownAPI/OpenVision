//! Generic list and optional nodes.
//!
//! Every node here is generic in its element type `T`: the engine resolves
//! `T` per instance and tells the node which concrete types its outputs
//! have. Lists and optionals are immutable; a node that "changes" one
//! returns a new value that shares the untouched elements.
//!
//! These are data operations, not control flow: every input of a node is
//! computed before the node runs.

use ov_core::{
    Capability, ExecContext, InputDefinition, Literal, NodeDefinition, NodeError, NodeTypeId,
    OutputDefinition, PortId, Registrar, Type, TypeParameter, TypeVarId, Value, core_types,
    stateless,
};

const T: TypeVarId = TypeVarId::from_static("t");

const LIST: PortId = PortId::from_static("list");
const ITEM: PortId = PortId::from_static("item");
const A: PortId = PortId::from_static("a");
const B: PortId = PortId::from_static("b");
const INDEX: PortId = PortId::from_static("index");
const VALUE: PortId = PortId::from_static("value");
const OPTIONAL: PortId = PortId::from_static("optional");
const FALLBACK: PortId = PortId::from_static("fallback");
const RESULT: PortId = PortId::from_static("result");
const DESCENDING: PortId = PortId::from_static("descending");
const START: PortId = PortId::from_static("start");
const COUNT: PortId = PortId::from_static("count");

/// Largest list `std.list.range` creates.
pub const MAX_RANGE: i64 = 1_000_000;

fn t() -> Type {
    Type::var(T)
}

fn list_of_t() -> Type {
    Type::list(t())
}

fn optional_of_t() -> Type {
    Type::optional(t())
}

fn element() -> TypeParameter {
    TypeParameter::new(T, "Element").with_description("The type of the elements.")
}

fn generic(id: &'static str, name: &str, description: &str, category: &str) -> NodeDefinition {
    NodeDefinition::new(NodeTypeId::from_static(id), name)
        .with_description(description)
        .with_category(category)
}

fn list_node(id: &'static str, name: &str, description: &str) -> NodeDefinition {
    generic(id, name, description, "Collections/List")
}

fn optional_node(id: &'static str, name: &str, description: &str) -> NodeDefinition {
    generic(id, name, description, "Collections/Optional")
}

/// The items of a list input, cloned (cheaply: elements are shared).
fn items(ctx: &ExecContext<'_>, port: &str) -> Result<Vec<Value>, NodeError> {
    ctx.input_value(port)?
        .as_list()
        .map(|list| list.items().to_vec())
        .ok_or_else(|| NodeError::internal(format!("input `{port}` is not a list")))
}

/// The element type the engine resolved for a list output.
fn element_type(ctx: &ExecContext<'_>, port: &str) -> Result<Type, NodeError> {
    ctx.output_type(port)?
        .argument_of(&core_types::LIST)
        .cloned()
        .ok_or_else(|| NodeError::internal(format!("output `{port}` is not a list")))
}

/// The inner type the engine resolved for an optional output.
fn inner_type(ctx: &ExecContext<'_>, port: &str) -> Result<Type, NodeError> {
    ctx.output_type(port)?
        .argument_of(&core_types::OPTIONAL)
        .cloned()
        .ok_or_else(|| NodeError::internal(format!("output `{port}` is not an optional")))
}

fn set_list(ctx: &mut ExecContext<'_>, port: &str, items: Vec<Value>) -> Result<(), NodeError> {
    let element = element_type(ctx, port)?;
    let list = Value::list(element, items).map_err(|e| NodeError::internal(e.to_string()))?;
    ctx.set_output(port, list)
}

fn set_optional(
    ctx: &mut ExecContext<'_>,
    port: &str,
    value: Option<Value>,
) -> Result<(), NodeError> {
    let value = match value {
        Some(value) => Value::some(value),
        None => Value::none(inner_type(ctx, port)?),
    };
    ctx.set_output(port, value)
}

fn ordering(a: &Value, b: &Value) -> Result<std::cmp::Ordering, NodeError> {
    a.try_cmp(b)
        .ok_or_else(|| NodeError::internal("the elements cannot be ordered"))
}

fn equal(a: &Value, b: &Value) -> Result<bool, NodeError> {
    a.try_eq(b)
        .ok_or_else(|| NodeError::internal("the values cannot be compared"))
}

fn register_lists(r: &mut Registrar) {
    r.register_node(
        list_node(
            "std.list.empty",
            "Empty List",
            "A list without elements. Choose the element type in the inspector.",
        )
        .with_type_param(element())
        .with_output(OutputDefinition::new(LIST, "List", list_of_t())),
        stateless(|ctx| set_list(ctx, "list", Vec::new())),
    );
    r.register_node(
        list_node("std.list.single", "List Of One", "A list holding one item.")
            .with_type_param(element())
            .with_input(InputDefinition::new(ITEM, "Item", t()))
            .with_output(OutputDefinition::new(LIST, "List", list_of_t())),
        stateless(|ctx| {
            let item = ctx.input_value("item")?.clone();
            set_list(ctx, "list", vec![item])
        }),
    );
    r.register_node(
        list_node(
            "std.list.append",
            "Append",
            "The list with one more item at its end.",
        )
        .with_type_param(element())
        .with_input(InputDefinition::new(LIST, "List", list_of_t()))
        .with_input(InputDefinition::new(ITEM, "Item", t()))
        .with_output(OutputDefinition::new(RESULT, "Result", list_of_t())),
        stateless(|ctx| {
            let mut all = items(ctx, "list")?;
            all.push(ctx.input_value("item")?.clone());
            set_list(ctx, "result", all)
        }),
    );
    r.register_node(
        list_node(
            "std.list.concat",
            "Concatenate",
            "The items of A followed by those of B.",
        )
        .with_type_param(element())
        .with_input(InputDefinition::new(A, "A", list_of_t()))
        .with_input(InputDefinition::new(B, "B", list_of_t()))
        .with_output(OutputDefinition::new(RESULT, "Result", list_of_t())),
        stateless(|ctx| {
            let mut all = items(ctx, "a")?;
            all.extend(items(ctx, "b")?);
            set_list(ctx, "result", all)
        }),
    );
    r.register_node(
        list_node(
            "std.list.length",
            "Length",
            "The number of items in a list.",
        )
        .with_type_param(element())
        .with_input(InputDefinition::new(LIST, "List", list_of_t()))
        .with_output(OutputDefinition::new(RESULT, "Length", core_types::INT)),
        stateless(|ctx| {
            let length = items(ctx, "list")?.len();
            let length = i64::try_from(length)
                .map_err(|_| NodeError::processing("the list is too long to count"))?;
            ctx.set_output("result", length)
        }),
    );
    r.register_node(
        list_node(
            "std.list.get",
            "Get Item",
            "The item at a zero-based index, or none when the index is outside the list.",
        )
        .with_type_param(element())
        .with_input(InputDefinition::new(LIST, "List", list_of_t()))
        .with_input(
            InputDefinition::new(INDEX, "Index", core_types::INT).with_default(Literal::Int(0)),
        )
        .with_output(OutputDefinition::new(ITEM, "Item", optional_of_t())),
        stateless(|ctx| {
            let all = items(ctx, "list")?;
            let index: i64 = ctx.input("index")?;
            let item = usize::try_from(index)
                .ok()
                .and_then(|i| all.get(i).cloned());
            set_optional(ctx, "item", item)
        }),
    );
    r.register_node(
        list_node(
            "std.list.first",
            "First",
            "The first item, or none for an empty list.",
        )
        .with_type_param(element())
        .with_input(InputDefinition::new(LIST, "List", list_of_t()))
        .with_output(OutputDefinition::new(ITEM, "Item", optional_of_t())),
        stateless(|ctx| {
            let item = items(ctx, "list")?.first().cloned();
            set_optional(ctx, "item", item)
        }),
    );
    r.register_node(
        list_node(
            "std.list.last",
            "Last",
            "The last item, or none for an empty list.",
        )
        .with_type_param(element())
        .with_input(InputDefinition::new(LIST, "List", list_of_t()))
        .with_output(OutputDefinition::new(ITEM, "Item", optional_of_t())),
        stateless(|ctx| {
            let item = items(ctx, "list")?.last().cloned();
            set_optional(ctx, "item", item)
        }),
    );
    r.register_node(
        list_node(
            "std.list.reverse",
            "Reverse",
            "The items in the opposite order.",
        )
        .with_type_param(element())
        .with_input(InputDefinition::new(LIST, "List", list_of_t()))
        .with_output(OutputDefinition::new(RESULT, "Result", list_of_t())),
        stateless(|ctx| {
            let mut all = items(ctx, "list")?;
            all.reverse();
            set_list(ctx, "result", all)
        }),
    );
    r.register_node(
        list_node(
            "std.list.sort",
            "Sort",
            "The items in ascending order (descending on request). Equal items keep their \
             relative order. Floats are ordered totally: NaN sorts after every number.",
        )
        .with_type_param(element().with_constraint(Capability::Comparable))
        .with_input(InputDefinition::new(LIST, "List", list_of_t()))
        .with_input(
            InputDefinition::new(DESCENDING, "Descending", core_types::BOOL)
                .with_default(Literal::Bool(false)),
        )
        .with_output(OutputDefinition::new(RESULT, "Result", list_of_t())),
        stateless(|ctx| {
            let mut all = items(ctx, "list")?;
            let descending: bool = ctx.input("descending")?;
            // Check once that the elements are comparable, then sort without
            // a fallible comparator.
            for pair in all.windows(2) {
                ordering(&pair[0], &pair[1])?;
            }
            all.sort_by(|a, b| {
                let order = a.try_cmp(b).unwrap_or(std::cmp::Ordering::Equal);
                if descending { order.reverse() } else { order }
            });
            set_list(ctx, "result", all)
        }),
    );
    r.register_node(
        list_node(
            "std.list.contains",
            "Contains",
            "True when an item of the list equals Item.",
        )
        .with_type_param(element().with_constraint(Capability::Equatable))
        .with_input(InputDefinition::new(LIST, "List", list_of_t()))
        .with_input(InputDefinition::new(ITEM, "Item", t()))
        .with_output(OutputDefinition::new(RESULT, "Result", core_types::BOOL)),
        stateless(|ctx| {
            let all = items(ctx, "list")?;
            let item = ctx.input_value("item")?.clone();
            let mut found = false;
            for candidate in &all {
                if equal(candidate, &item)? {
                    found = true;
                    break;
                }
            }
            ctx.set_output("result", found)
        }),
    );
    for (id, name, description, want) in [
        (
            "std.list.min",
            "Minimum",
            "The smallest item, or none for an empty list.",
            std::cmp::Ordering::Less,
        ),
        (
            "std.list.max",
            "Maximum",
            "The largest item, or none for an empty list.",
            std::cmp::Ordering::Greater,
        ),
    ] {
        r.register_node(
            list_node(id, name, description)
                .with_type_param(element().with_constraint(Capability::Comparable))
                .with_input(InputDefinition::new(LIST, "List", list_of_t()))
                .with_output(OutputDefinition::new(ITEM, "Item", optional_of_t())),
            stateless(move |ctx| {
                let all = items(ctx, "list")?;
                let mut best: Option<&Value> = None;
                for candidate in &all {
                    best = match best {
                        Some(current) if ordering(candidate, current)? != want => Some(current),
                        _ => Some(candidate),
                    };
                }
                let best = best.cloned();
                set_optional(ctx, "item", best)
            }),
        );
    }
    r.register_node(
        list_node(
            "std.list.sum",
            "Sum",
            "The sum of the items; zero for an empty list. Fails when an integer sum \
             overflows or a float sum is not finite.",
        )
        .with_type_param(element().with_constraint(Capability::Numeric))
        .with_input(InputDefinition::new(LIST, "List", list_of_t()))
        .with_output(OutputDefinition::new(RESULT, "Sum", t())),
        stateless(|ctx| {
            let all = items(ctx, "list")?;
            let ty = ctx.output_type("result")?.clone();
            if ty.is(&core_types::INT) {
                let mut sum = 0i64;
                for item in &all {
                    let Value::Int(value) = item else {
                        return Err(NodeError::internal("expected integers"));
                    };
                    sum = sum
                        .checked_add(*value)
                        .ok_or_else(|| NodeError::processing("integer overflow in the sum"))?;
                }
                ctx.set_output("result", sum)
            } else if ty.is(&core_types::FLOAT) {
                let mut sum = 0f64;
                for item in &all {
                    let Value::Float(value) = item else {
                        return Err(NodeError::internal("expected floats"));
                    };
                    sum += value;
                }
                if !sum.is_finite() {
                    return Err(NodeError::processing("the sum is not a finite number"));
                }
                ctx.set_output("result", sum)
            } else {
                Err(NodeError::invalid_input(format!(
                    "cannot add values of type {ty}"
                )))
            }
        }),
    );
    r.register_node(
        list_node(
            "std.list.range",
            "Range",
            "The integers Start, Start + 1, … — Count of them.",
        )
        .with_input(
            InputDefinition::new(START, "Start", core_types::INT).with_default(Literal::Int(0)),
        )
        .with_input(InputDefinition::new(COUNT, "Count", core_types::INT))
        .with_output(OutputDefinition::new(
            LIST,
            "List",
            Type::list(core_types::INT.into()),
        )),
        stateless(|ctx| {
            let start: i64 = ctx.input("start")?;
            let count: i64 = ctx.input("count")?;
            if !(0..=MAX_RANGE).contains(&count) {
                return Err(NodeError::invalid_input(format!(
                    "count must be between 0 and {MAX_RANGE}, got {count}"
                )));
            }
            let end = start
                .checked_add(count)
                .ok_or_else(|| NodeError::invalid_input("the range exceeds the integer range"))?;
            set_list(ctx, "list", (start..end).map(Value::Int).collect())
        }),
    );
    for (id, name, description, all_of) in [
        (
            "std.list.all",
            "All",
            "True when every item is true (also for an empty list).",
            true,
        ),
        (
            "std.list.any",
            "Any",
            "True when at least one item is true.",
            false,
        ),
    ] {
        r.register_node(
            list_node(id, name, description)
                .with_input(InputDefinition::new(
                    LIST,
                    "List",
                    Type::list(core_types::BOOL.into()),
                ))
                .with_output(OutputDefinition::new(RESULT, "Result", core_types::BOOL)),
            stateless(move |ctx| {
                let all = items(ctx, "list")?;
                let mut flags = all.iter().map(|item| matches!(item, Value::Bool(true)));
                let result = if all_of {
                    flags.all(|flag| flag)
                } else {
                    flags.any(|flag| flag)
                };
                ctx.set_output("result", result)
            }),
        );
    }
}

fn optional_input(ctx: &ExecContext<'_>, port: &str) -> Result<Option<Value>, NodeError> {
    ctx.input_value(port)?
        .as_optional()
        .map(|optional| optional.value().cloned())
        .ok_or_else(|| NodeError::internal(format!("input `{port}` is not an optional")))
}

fn register_optionals(r: &mut Registrar) {
    let value = || TypeParameter::new(T, "Value").with_description("The type of the value.");
    r.register_node(
        optional_node(
            "std.optional.some",
            "Some",
            "An optional that holds the value.",
        )
        .with_type_param(value())
        .with_input(InputDefinition::new(VALUE, "Value", t()))
        .with_output(OutputDefinition::new(OPTIONAL, "Optional", optional_of_t())),
        stateless(|ctx| {
            let value = ctx.input_value("value")?.clone();
            ctx.set_output("optional", Value::some(value))
        }),
    );
    r.register_node(
        optional_node(
            "std.optional.none",
            "None",
            "An optional that holds nothing. Choose the value type in the inspector.",
        )
        .with_type_param(value())
        .with_output(OutputDefinition::new(OPTIONAL, "Optional", optional_of_t())),
        stateless(|ctx| set_optional(ctx, "optional", None)),
    );
    r.register_node(
        optional_node(
            "std.optional.is_present",
            "Is Present",
            "True when the optional holds a value.",
        )
        .with_type_param(value())
        .with_input(InputDefinition::new(OPTIONAL, "Optional", optional_of_t()))
        .with_output(OutputDefinition::new(RESULT, "Result", core_types::BOOL)),
        stateless(|ctx| {
            let present = optional_input(ctx, "optional")?.is_some();
            ctx.set_output("result", present)
        }),
    );
    r.register_node(
        optional_node(
            "std.optional.unwrap_or",
            "Value Or",
            "The held value, or Fallback when there is none.",
        )
        .with_type_param(value())
        .with_input(InputDefinition::new(OPTIONAL, "Optional", optional_of_t()))
        .with_input(InputDefinition::new(FALLBACK, "Fallback", t()))
        .with_output(OutputDefinition::new(VALUE, "Value", t())),
        stateless(|ctx| {
            let value = match optional_input(ctx, "optional")? {
                Some(value) => value,
                None => ctx.input_value("fallback")?.clone(),
            };
            ctx.set_output("value", value)
        }),
    );
    r.register_node(
        optional_node(
            "std.optional.require",
            "Require",
            "The held value. Fails when there is none, which makes everything that depends \
             on it invalid rather than rejected.",
        )
        .with_type_param(value())
        .with_input(InputDefinition::new(OPTIONAL, "Optional", optional_of_t()))
        .with_output(OutputDefinition::new(VALUE, "Value", t())),
        stateless(|ctx| match optional_input(ctx, "optional")? {
            Some(value) => ctx.set_output("value", value),
            None => Err(NodeError::processing("a required value is absent")),
        }),
    );
}

pub fn register(registrar: &mut Registrar) {
    register_lists(registrar);
    register_optionals(registrar);
}

#[cfg(test)]
mod tests {
    use ov_core::{Image, NodeErrorKind, PixelFormat, Type, Value, core_types};

    use crate::test_support::{output, run_node, run_node_typed};

    fn int() -> Type {
        core_types::INT.into()
    }

    fn float() -> Type {
        core_types::FLOAT.into()
    }

    fn ints(values: &[i64]) -> Value {
        Value::list(int(), values.iter().copied().map(Value::Int).collect()).unwrap()
    }

    fn floats(values: &[f64]) -> Value {
        Value::list(float(), values.iter().copied().map(Value::Float).collect()).unwrap()
    }

    fn as_ints(value: &Value) -> Vec<i64> {
        value
            .as_list()
            .unwrap()
            .items()
            .iter()
            .map(|item| match item {
                Value::Int(value) => *value,
                other => panic!("not an int: {other:?}"),
            })
            .collect()
    }

    /// Runs a node whose `port` output is `List<Int>`.
    fn int_list(
        node: &'static str,
        inputs: &[(&'static str, Value)],
        port: &'static str,
    ) -> Vec<i64> {
        let outputs = run_node_typed(node, inputs, &[(port, Type::list(int()))]).unwrap();
        as_ints(&output(&outputs, port))
    }

    /// Runs a node whose `item` output is `Optional<Int>`.
    fn optional_int(node: &'static str, inputs: &[(&'static str, Value)]) -> Option<i64> {
        let outputs = run_node_typed(node, inputs, &[("item", Type::optional(int()))]).unwrap();
        let value = output(&outputs, "item");
        assert_eq!(value.value_type(), Type::optional(int()));
        value
            .as_optional()
            .unwrap()
            .value()
            .map(|value| match value {
                Value::Int(value) => *value,
                other => panic!("not an int: {other:?}"),
            })
    }

    #[test]
    fn lists_are_built_from_nothing_one_item_or_other_lists() {
        let empty =
            run_node_typed("std.list.empty", &[], &[("list", Type::list(float()))]).unwrap();
        let empty = output(&empty, "list");
        // An empty list still knows its element type.
        assert_eq!(empty.value_type(), Type::list(float()));
        assert!(empty.as_list().unwrap().is_empty());

        assert_eq!(
            int_list("std.list.single", &[("item", Value::Int(4))], "list"),
            [4]
        );
        assert_eq!(
            int_list(
                "std.list.append",
                &[("list", ints(&[1, 2])), ("item", Value::Int(3))],
                "result"
            ),
            [1, 2, 3]
        );
        assert_eq!(
            int_list(
                "std.list.concat",
                &[("a", ints(&[1])), ("b", ints(&[2, 3]))],
                "result"
            ),
            [1, 2, 3]
        );
        assert_eq!(
            int_list(
                "std.list.range",
                &[("start", Value::Int(-1)), ("count", Value::Int(3))],
                "list"
            ),
            [-1, 0, 1]
        );
    }

    #[test]
    fn appending_does_not_change_the_input_or_copy_images() {
        let image = Image::from_vec(1, 1, PixelFormat::Gray8, vec![7]).unwrap();
        let image_type: Type = core_types::IMAGE.into();
        let list = Value::list(image_type.clone(), vec![Value::Image(image.clone())]).unwrap();
        let outputs = run_node_typed(
            "std.list.append",
            &[
                ("list", list.clone()),
                ("item", Value::Image(image.clone())),
            ],
            &[("result", Type::list(image_type))],
        )
        .unwrap();
        assert_eq!(list.as_list().unwrap().len(), 1);
        let result = output(&outputs, "result");
        let items = result.as_list().unwrap().items();
        assert_eq!(items.len(), 2);
        for item in items {
            let Value::Image(item) = item else {
                panic!("not an image")
            };
            assert!(item.shares_buffer_with(&image));
        }
    }

    #[test]
    fn access_outside_a_list_is_none_not_an_error() {
        let list = ints(&[10, 20, 30]);
        let get = |index: i64| {
            optional_int(
                "std.list.get",
                &[("list", list.clone()), ("index", Value::Int(index))],
            )
        };
        assert_eq!(get(0), Some(10));
        assert_eq!(get(2), Some(30));
        assert_eq!(get(3), None);
        assert_eq!(get(-1), None);
        assert_eq!(
            optional_int("std.list.first", &[("list", list.clone())]),
            Some(10)
        );
        assert_eq!(
            optional_int("std.list.last", &[("list", list.clone())]),
            Some(30)
        );
        assert_eq!(optional_int("std.list.first", &[("list", ints(&[]))]), None);
        assert_eq!(
            optional_int("std.list.min", &[("list", ints(&[3, -2, 8]))]),
            Some(-2)
        );
        assert_eq!(
            optional_int("std.list.max", &[("list", ints(&[3, -2, 8]))]),
            Some(8)
        );
        assert_eq!(optional_int("std.list.max", &[("list", ints(&[]))]), None);

        let outputs = run_node("std.list.length", &[("list", list)]).unwrap();
        assert!(matches!(output(&outputs, "result"), Value::Int(3)));
    }

    #[test]
    fn sorting_is_stable_total_and_reversible() {
        assert_eq!(
            int_list("std.list.sort", &[("list", ints(&[3, 1, 2]))], "result"),
            [1, 2, 3]
        );
        assert_eq!(
            int_list(
                "std.list.sort",
                &[
                    ("list", ints(&[3, 1, 2])),
                    ("descending", Value::Bool(true))
                ],
                "result"
            ),
            [3, 2, 1]
        );
        assert_eq!(
            int_list("std.list.reverse", &[("list", ints(&[3, 1, 2]))], "result"),
            [2, 1, 3]
        );
        // NaN has a defined place: after every number.
        let outputs = run_node_typed(
            "std.list.sort",
            &[("list", floats(&[f64::NAN, 2.0, -1.0]))],
            &[("result", Type::list(float()))],
        )
        .unwrap();
        let sorted = output(&outputs, "result");
        let sorted: Vec<f64> = sorted
            .as_list()
            .unwrap()
            .items()
            .iter()
            .map(|item| match item {
                Value::Float(value) => *value,
                _ => panic!("not a float"),
            })
            .collect();
        assert_eq!(sorted[..2], [-1.0, 2.0]);
        assert!(sorted[2].is_nan());
    }

    #[test]
    fn membership_and_boolean_reductions() {
        let contains = |item: i64| {
            let outputs = run_node(
                "std.list.contains",
                &[("list", ints(&[1, 2])), ("item", Value::Int(item))],
            )
            .unwrap();
            matches!(output(&outputs, "result"), Value::Bool(true))
        };
        assert!(contains(2));
        assert!(!contains(5));

        let bools = |values: &[bool]| {
            Value::list(
                core_types::BOOL.into(),
                values.iter().copied().map(Value::Bool).collect(),
            )
            .unwrap()
        };
        let reduce = |node: &'static str, values: &[bool]| {
            let outputs = run_node(node, &[("list", bools(values))]).unwrap();
            matches!(output(&outputs, "result"), Value::Bool(true))
        };
        assert!(reduce("std.list.all", &[true, true]));
        assert!(!reduce("std.list.all", &[true, false]));
        assert!(reduce("std.list.all", &[]));
        assert!(reduce("std.list.any", &[false, true]));
        assert!(!reduce("std.list.any", &[]));
    }

    #[test]
    fn sums_keep_their_type_and_report_overflow() {
        let sum = |list: Value, ty: Type| {
            run_node_typed("std.list.sum", &[("list", list)], &[("result", ty)])
        };
        let outputs = sum(ints(&[1, 2, 3]), int()).unwrap();
        assert!(matches!(output(&outputs, "result"), Value::Int(6)));
        let outputs = sum(floats(&[0.5, 0.25]), float()).unwrap();
        assert!(matches!(output(&outputs, "result"), Value::Float(v) if v == 0.75));
        let outputs = sum(ints(&[]), int()).unwrap();
        assert!(matches!(output(&outputs, "result"), Value::Int(0)));

        let error = sum(ints(&[i64::MAX, 1]), int()).unwrap_err();
        assert_eq!(error.kind, NodeErrorKind::Processing);
        assert!(error.message.contains("overflow"));
        let error = sum(floats(&[f64::MAX, f64::MAX]), float()).unwrap_err();
        assert!(error.message.contains("finite"));
    }

    #[test]
    fn range_refuses_absurd_sizes() {
        let range = |start: i64, count: i64| {
            run_node_typed(
                "std.list.range",
                &[("start", Value::Int(start)), ("count", Value::Int(count))],
                &[],
            )
        };
        assert_eq!(range(0, -1).unwrap_err().kind, NodeErrorKind::InvalidInput);
        assert_eq!(
            range(0, super::MAX_RANGE + 1).unwrap_err().kind,
            NodeErrorKind::InvalidInput
        );
        assert_eq!(
            range(i64::MAX, 2).unwrap_err().kind,
            NodeErrorKind::InvalidInput
        );
        assert!(range(5, 0).is_ok());
    }

    #[test]
    fn optionals_are_explicit_about_absence() {
        let some = run_node("std.optional.some", &[("value", Value::Int(4))]).unwrap();
        let some = output(&some, "optional");
        assert_eq!(some.value_type(), Type::optional(int()));

        let none = run_node_typed(
            "std.optional.none",
            &[],
            &[("optional", Type::optional(int()))],
        )
        .unwrap();
        let none = output(&none, "optional");
        assert_eq!(none.value_type(), Type::optional(int()));
        assert!(none.as_optional().unwrap().value().is_none());

        let present = |optional: &Value| {
            let outputs =
                run_node("std.optional.is_present", &[("optional", optional.clone())]).unwrap();
            matches!(output(&outputs, "result"), Value::Bool(true))
        };
        assert!(present(&some));
        assert!(!present(&none));

        let or = |optional: &Value| {
            let outputs = run_node_typed(
                "std.optional.unwrap_or",
                &[("optional", optional.clone()), ("fallback", Value::Int(-1))],
                &[("value", int())],
            )
            .unwrap();
            output(&outputs, "value")
        };
        assert!(matches!(or(&some), Value::Int(4)));
        assert!(matches!(or(&none), Value::Int(-1)));

        let require = |optional: &Value| {
            run_node_typed(
                "std.optional.require",
                &[("optional", optional.clone())],
                &[("value", int())],
            )
        };
        assert!(matches!(
            output(&require(&some).unwrap(), "value"),
            Value::Int(4)
        ));
        let error = require(&none).unwrap_err();
        assert_eq!(error.kind, NodeErrorKind::Processing);
    }
}
