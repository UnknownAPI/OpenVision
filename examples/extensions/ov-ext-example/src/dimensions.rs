//! Tolerance checking for measured dimensions.
//!
//! This module exercises the parts of the SDK the imaging nodes do not: two
//! structure types with generated nodes, an enum that selects a strategy, an
//! opaque value with a declared capability and inspectable parts, a generic
//! node with a constrained type parameter, functions for expressions, and a
//! diagnostic plot (ADR 0043) that every frontend draws without knowing it.
//! Everything is registered through `Registrar`; the engine knows none of it.

use std::any::Any;

use ov_core::{
    Capability, CustomValue, EnumVariant, ExecContext, FieldDefinition, FieldId,
    FunctionDefinition, FunctionError, FunctionId, InputDefinition, Literal, NodeDefinition,
    NodeError, NodeTypeId, OutputDefinition, Plot, PlotAxis, PlotDefinition, PlotLevel, PlotSeries,
    PlotSide, PortId, Registrar, RegistryError, SeriesKind, Type, TypeCapabilities, TypeDefinition,
    TypeId, TypeParameter, TypeVarId, Value, VariantId, core_types, stateless,
};

/// A nominal dimension with its permitted deviations (structure).
pub const TOLERANCE: TypeId = TypeId::from_static("example.tolerance");
/// What a set of measurements came to (structure).
pub const DIMENSION_REPORT: TypeId = TypeId::from_static("example.dimension_report");
/// How a set of measurements is judged against its limits (enum).
pub const INSPECTION_MODE: TypeId = TypeId::from_static("example.inspection_mode");
/// The acceptance interval derived from a tolerance (opaque).
pub const LIMITS: TypeId = TypeId::from_static("example.limits");

const CATEGORY: &str = "Dimensions/Example";

/// The acceptance interval for a dimension, bounds included.
///
/// An opaque value: workflows cannot build one from a constant, only obtain
/// it from `example.limits(...)`, which guarantees `lower <= upper`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    lower: f64,
    upper: f64,
}

impl Limits {
    pub fn lower(&self) -> f64 {
        self.lower
    }
    pub fn upper(&self) -> f64 {
        self.upper
    }
    pub fn contains(&self, value: f64) -> bool {
        (self.lower..=self.upper).contains(&value)
    }
}

impl CustomValue for Limits {
    fn value_type(&self) -> Type {
        LIMITS.into()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn display(&self) -> String {
        format!("[{}, {}]", self.lower, self.upper)
    }
    fn inspect(&self) -> Vec<(String, Value)> {
        vec![
            ("lower".to_owned(), Value::Float(self.lower)),
            ("upper".to_owned(), Value::Float(self.upper)),
            ("width".to_owned(), Value::Float(self.upper - self.lower)),
        ]
    }
    // Required by the `equatable` capability the type declares.
    fn equals(&self, other: &dyn CustomValue) -> Option<bool> {
        other
            .as_any()
            .downcast_ref::<Limits>()
            .map(|other| self == other)
    }
}

fn float() -> Type {
    core_types::FLOAT.into()
}

fn field(id: &'static str, name: &str, ty: impl Into<Type>, description: &str) -> FieldDefinition {
    FieldDefinition::new(FieldId::from_static(id), name, ty).with_description(description)
}

fn tolerance_type() -> TypeDefinition {
    TypeDefinition::structure(
        TOLERANCE,
        "Tolerance",
        "A nominal dimension and how far a measurement may deviate from it.",
        vec![
            field("nominal", "Nominal", float(), "The intended dimension."),
            field(
                "minus",
                "Minus",
                float(),
                "Permitted deviation below the nominal (not negative).",
            )
            .with_default(Literal::Float(0.1)),
            field(
                "plus",
                "Plus",
                float(),
                "Permitted deviation above the nominal (not negative).",
            )
            .with_default(Literal::Float(0.1)),
        ],
    )
}

fn report_type() -> TypeDefinition {
    TypeDefinition::structure(
        DIMENSION_REPORT,
        "Dimension Report",
        "Summary of the measurements of one dimension.",
        vec![
            field("count", "Count", core_types::INT, "Number of measurements."),
            field("mean", "Mean", float(), "Their arithmetic mean."),
            field("smallest", "Smallest", float(), "The smallest measurement."),
            field("largest", "Largest", float(), "The largest measurement."),
            field(
                "worst_deviation",
                "Worst Deviation",
                float(),
                "The signed deviation from the nominal that is largest in magnitude.",
            ),
        ],
    )
}

/// The plot of a dimension report: its smallest, mean and largest
/// measurement as bars, with the mean as a level. Plain numbers from the
/// value; how they are drawn is the frontend's business.
fn report_plot(value: &Value) -> Result<Plot, String> {
    let get = |name: &str| struct_float(value, name).map_err(|e| e.to_string());
    let (smallest, mean, largest) = (get("smallest")?, get("mean")?, get("largest")?);
    let mut plot = Plot::new(
        "Dimension report",
        PlotAxis::new("statistic (0 smallest, 1 mean, 2 largest)", None),
        PlotAxis::new("measurement", None),
    );
    plot.series.push(
        PlotSeries::new(
            "statistics",
            "smallest · mean · largest",
            vec![0.0, 1.0, 2.0],
            vec![Some(smallest), Some(mean), Some(largest)],
        )
        .kind(SeriesKind::Bars),
    );
    plot.levels.push(PlotLevel {
        value: mean,
        side: PlotSide::Left,
        label: "mean".into(),
    });
    Ok(plot)
}

fn mode_type() -> TypeDefinition {
    let variant = |id: &'static str, name: &str, description: &str| {
        EnumVariant::new(VariantId::from_static(id), name).with_description(description)
    };
    TypeDefinition::enumeration(
        INSPECTION_MODE,
        "Inspection Mode",
        "How a set of measurements is judged against its limits.",
        vec![
            variant(
                "every",
                "Every Measurement",
                "Each measurement must lie within the limits.",
            ),
            variant(
                "mean",
                "Mean",
                "The mean of the measurements must lie within the limits.",
            ),
        ],
    )
    .with_default_variant(VariantId::from_static("every"))
}

fn limits_type() -> TypeDefinition {
    TypeDefinition::new(
        LIMITS,
        "Limits",
        "The acceptance interval of a dimension, bounds included.",
    )
    .with_capabilities(TypeCapabilities {
        equatable: true,
        ..TypeCapabilities::NONE
    })
}

fn struct_float(value: &Value, name: &str) -> Result<f64, FunctionError> {
    match value.as_struct().and_then(|s| s.field(name)) {
        Some(Value::Float(v)) => Ok(*v),
        _ => Err(bad_arguments()),
    }
}

/// The engine checks arguments against the signature before a call, so this
/// is reached only if a function is called by other means.
fn bad_arguments() -> FunctionError {
    FunctionError::new("called with arguments that do not match its signature")
}

/// The limits of `tolerance`, each bound moved inwards by `guard_band`.
fn limits(tolerance: &Value, guard_band: f64) -> Result<Limits, FunctionError> {
    let nominal = struct_float(tolerance, "nominal")?;
    let minus = struct_float(tolerance, "minus")?;
    let plus = struct_float(tolerance, "plus")?;
    if ![nominal, minus, plus, guard_band]
        .iter()
        .all(|v| v.is_finite())
    {
        return Err(FunctionError::new("the tolerance is not finite"));
    }
    if minus < 0.0 || plus < 0.0 {
        return Err(FunctionError::new(
            "the permitted deviations must not be negative",
        ));
    }
    if guard_band < 0.0 {
        return Err(FunctionError::new("the guard band must not be negative"));
    }
    let lower = nominal - minus + guard_band;
    let upper = nominal + plus - guard_band;
    if lower > upper {
        return Err(FunctionError::new(format!(
            "a guard band of {guard_band} leaves nothing of the tolerance"
        )));
    }
    Ok(Limits { lower, upper })
}

fn function(id: &'static str, result: impl Into<Type>, description: &str) -> FunctionDefinition {
    FunctionDefinition::new(FunctionId::from_static(id), result).with_description(description)
}

fn register_functions(r: &mut Registrar) {
    r.register_function(
        function(
            "example.limits",
            LIMITS,
            "The acceptance interval of a tolerance, narrowed on both sides by a guard band.",
        )
        .with_param("tolerance", TOLERANCE)
        .with_param("guard_band", float()),
        |args| match args {
            [tolerance, Value::Float(guard_band)] => {
                limits(tolerance, *guard_band).map(Value::custom)
            }
            _ => Err(bad_arguments()),
        },
    );
    r.register_function(
        function(
            "example.within",
            core_types::BOOL,
            "Whether a value lies within the limits, bounds included.",
        )
        .with_param("value", float())
        .with_param("limits", LIMITS),
        |args| match args {
            [Value::Float(value), interval] => interval
                .downcast_ref::<Limits>()
                .map(|interval| Value::Bool(interval.contains(*value)))
                .ok_or_else(bad_arguments),
            _ => Err(bad_arguments()),
        },
    );
    r.register_function(
        function(
            "example.deviation",
            float(),
            "The signed deviation of a value from the nominal of a tolerance.",
        )
        .with_param("value", float())
        .with_param("tolerance", TOLERANCE),
        |args| match args {
            [Value::Float(value), tolerance] => {
                Ok(Value::Float(value - struct_float(tolerance, "nominal")?))
            }
            _ => Err(bad_arguments()),
        },
    );
}

fn distinct(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let input = ctx.input_value("list")?.clone();
    let list = input
        .as_list()
        .ok_or_else(|| NodeError::internal("input `list` is not a list"))?;
    let mut kept: Vec<Value> = Vec::new();
    for item in list.items() {
        let mut seen = false;
        for other in &kept {
            // The `equatable` constraint guarantees an answer.
            if item
                .try_eq(other)
                .ok_or_else(|| NodeError::internal("the items cannot be compared"))?
            {
                seen = true;
                break;
            }
        }
        if !seen {
            kept.push(item.clone());
        }
    }
    let result = Value::list(list.element_type().clone(), kept)
        .map_err(|e| NodeError::internal(e.to_string()))?;
    ctx.set_output("result", result)
}

fn bounds(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let limits = *ctx
        .input_value("limits")?
        .downcast_ref::<Limits>()
        .ok_or_else(|| NodeError::internal("input `limits` is not a limits value"))?;
    ctx.set_output("lower", limits.lower)?;
    ctx.set_output("upper", limits.upper)
}

fn register_nodes(r: &mut Registrar) {
    let t = TypeVarId::from_static("t");
    r.register_node(
        NodeDefinition::new(NodeTypeId::from_static("example.list.distinct"), "Distinct")
            .with_description("The list without repeated items; the first occurrence is kept.")
            .with_category("Collections/Example")
            .with_type_param(
                TypeParameter::new(t.clone(), "Element")
                    .with_description("The type of the items.")
                    .with_constraint(Capability::Equatable),
            )
            .with_input(InputDefinition::new(
                PortId::from_static("list"),
                "List",
                Type::list(Type::var(t.clone())),
            ))
            .with_output(OutputDefinition::new(
                PortId::from_static("result"),
                "Result",
                Type::list(Type::var(t)),
            )),
        stateless(distinct),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("example.limits.bounds"),
            "Limit Bounds",
        )
        .with_description("The lower and upper bound of an acceptance interval.")
        .with_category(CATEGORY)
        .with_input(InputDefinition::new(
            PortId::from_static("limits"),
            "Limits",
            LIMITS,
        ))
        .with_output(OutputDefinition::new(
            PortId::from_static("lower"),
            "Lower",
            float(),
        ))
        .with_output(OutputDefinition::new(
            PortId::from_static("upper"),
            "Upper",
            float(),
        )),
        stateless(bounds),
    );
}

pub(crate) fn register(r: &mut Registrar) -> Result<(), RegistryError> {
    let tolerance = tolerance_type();
    let report = report_type();
    // Before the generated nodes, so that `example.tolerance.make` checks it.
    r.register_invariant(
        TOLERANCE,
        "The permitted deviations are finite and not negative.",
        |value| {
            for part in ["nominal", "minus", "plus"] {
                let v = struct_float(value, part).map_err(|e| e.to_string())?;
                if !v.is_finite() || (part != "nominal" && v < 0.0) {
                    return Err(format!("{part} is {v}"));
                }
            }
            Ok(())
        },
    );
    r.register_struct_nodes(&tolerance, CATEGORY)?;
    r.register_struct_nodes(&report, CATEGORY)?;
    r.register_type(tolerance);
    r.register_type(report);
    r.register_plot(PlotDefinition::new(DIMENSION_REPORT, report_plot));
    r.register_type(mode_type());
    r.register_type(limits_type());
    register_functions(r);
    register_nodes(r);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use ov_core::{CancellationToken, Registry};

    use super::*;
    use crate::ExampleExtension;

    fn registry() -> Registry {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&ExampleExtension).unwrap();
        registry
    }

    fn tolerance(registry: &Registry, nominal: f64, minus: f64, plus: f64) -> Value {
        let literal = Literal::Map(
            [
                ("nominal".to_owned(), Literal::Float(nominal)),
                ("minus".to_owned(), Literal::Float(minus)),
                ("plus".to_owned(), Literal::Float(plus)),
            ]
            .into(),
        );
        registry
            .value_from_literal(&literal, &TOLERANCE.into())
            .unwrap()
    }

    fn call(registry: &Registry, name: &str, args: &[Value]) -> Result<Value, FunctionError> {
        let overloads = registry.function(name);
        assert_eq!(overloads.len(), 1, "{name}");
        (overloads[0].implementation)(args)
    }

    fn execute(
        registry: &Registry,
        node: &'static str,
        inputs: Vec<(PortId, Value)>,
    ) -> Vec<(PortId, Value)> {
        let registered = registry.node(&NodeTypeId::from_static(node)).unwrap();
        let mut instance = registered.factory.create().unwrap();
        let mut outputs = Vec::new();
        let cancel = CancellationToken::new();
        let mut ctx = ExecContext::new(&inputs, &mut outputs, &cancel, Path::new("."));
        instance.execute(&mut ctx).unwrap();
        outputs
    }

    #[test]
    fn the_tolerance_structure_fills_in_its_defaults() {
        let registry = registry();
        let literal = Literal::Map([("nominal".to_owned(), Literal::Float(25.0))].into());
        let value = registry
            .value_from_literal(&literal, &TOLERANCE.into())
            .unwrap();
        let fields = value.as_struct().unwrap();
        assert_eq!(
            fields
                .field("minus")
                .and_then(|v| v.try_eq(&Value::Float(0.1))),
            Some(true)
        );
        assert!(
            registry
                .node(&NodeTypeId::from_static("example.tolerance.make"))
                .is_some()
        );
        assert!(
            registry
                .node(&NodeTypeId::from_static("example.dimension_report.fields"))
                .is_some()
        );
    }

    /// The SDK's plot contract from outside the standard library: the
    /// registry finds the report and plots it, also inside a list.
    #[test]
    fn a_dimension_report_has_a_plot() {
        let registry = registry();
        assert!(registry.type_def(&DIMENSION_REPORT).unwrap().plot);
        let report = registry
            .value_from_literal(
                &Literal::Map(
                    [
                        ("count".to_owned(), Literal::Int(3)),
                        ("mean".to_owned(), Literal::Float(10.0)),
                        ("smallest".to_owned(), Literal::Float(9.5)),
                        ("largest".to_owned(), Literal::Float(10.75)),
                        ("worst_deviation".to_owned(), Literal::Float(0.75)),
                    ]
                    .into(),
                ),
                &DIMENSION_REPORT.into(),
            )
            .unwrap();
        let plot = registry.plot_of(&report, 0).unwrap();
        assert_eq!(plot.series[0].y, vec![Some(9.5), Some(10.0), Some(10.75)]);
        assert_eq!(plot.levels[0].value, 10.0);
        let list = Value::list(DIMENSION_REPORT.into(), vec![report.clone(), report]).unwrap();
        let entries = registry.plot_entries(&list);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].label, "item 1");
    }

    #[test]
    fn limits_come_from_a_tolerance_and_a_guard_band() {
        let registry = registry();
        let spec = tolerance(&registry, 10.0, 0.5, 0.25);
        let value = call(
            &registry,
            "example.limits",
            &[spec.clone(), Value::Float(0.125)],
        )
        .unwrap();
        let limits = value.downcast_ref::<Limits>().unwrap();
        assert_eq!((limits.lower(), limits.upper()), (9.625, 10.125));

        let within = |x: f64| {
            call(
                &registry,
                "example.within",
                &[Value::Float(x), value.clone()],
            )
            .unwrap()
        };
        assert_eq!(within(9.625).try_eq(&Value::Bool(true)), Some(true));
        assert_eq!(within(10.126).try_eq(&Value::Bool(true)), Some(false));

        let deviation = call(&registry, "example.deviation", &[Value::Float(9.75), spec]).unwrap();
        assert_eq!(deviation.try_eq(&Value::Float(-0.25)), Some(true));
    }

    #[test]
    fn an_impossible_tolerance_is_an_error_not_an_empty_interval() {
        let registry = registry();
        let spec = tolerance(&registry, 10.0, 0.1, 0.1);
        let error = call(&registry, "example.limits", &[spec, Value::Float(0.2)]).unwrap_err();
        assert!(error.to_string().contains("guard band"), "{error}");
        // A negative deviation cannot even be written: the invariant of the
        // type rejects the constant, and `example.tolerance.make` fails.
        let literal = Literal::Map(
            [
                ("nominal".to_owned(), Literal::Float(10.0)),
                ("minus".to_owned(), Literal::Float(-0.1)),
            ]
            .into(),
        );
        let error = registry
            .value_from_literal(&literal, &TOLERANCE.into())
            .unwrap_err();
        assert!(error.to_string().contains("not negative"), "{error}");
        assert_eq!(
            registry.type_def(&TOLERANCE).unwrap().invariants,
            ["The permitted deviations are finite and not negative."]
        );
        // The function still refuses one built by other means.
        let forged = Value::structure(
            TOLERANCE,
            vec![
                (FieldId::from_static("nominal"), Value::Float(10.0)),
                (FieldId::from_static("minus"), Value::Float(-0.1)),
                (FieldId::from_static("plus"), Value::Float(0.1)),
            ],
        );
        assert!(call(&registry, "example.limits", &[forged, Value::Float(0.0)]).is_err());
    }

    #[test]
    fn limits_are_opaque_equatable_and_inspectable() {
        let registry = registry();
        let capabilities = registry.capabilities(&LIMITS.into());
        assert!(capabilities.has(Capability::Equatable));
        assert!(!capabilities.has(Capability::Comparable));
        // No constant can be written for an opaque type.
        assert!(
            registry
                .value_from_literal(&Literal::Float(1.0), &LIMITS.into())
                .is_err()
        );

        let a = Value::custom(Limits {
            lower: 1.0,
            upper: 2.0,
        });
        let b = Value::custom(Limits {
            lower: 1.0,
            upper: 2.0,
        });
        let c = Value::custom(Limits {
            lower: 1.0,
            upper: 3.0,
        });
        assert_eq!(a.try_eq(&b), Some(true));
        assert_eq!(a.try_eq(&c), Some(false));
        assert_eq!(a.try_cmp(&c), None);
        assert_eq!(a.to_string(), "[1, 2]");
        match a.summary() {
            ov_core::ValueSummary::Opaque {
                display, fields, ..
            } => {
                assert_eq!(display, "[1, 2]");
                let names: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
                assert_eq!(names, ["lower", "upper", "width"]);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn limit_bounds_reads_the_opaque_value() {
        let registry = registry();
        let outputs = execute(
            &registry,
            "example.limits.bounds",
            vec![(
                PortId::from_static("limits"),
                Value::custom(Limits {
                    lower: 1.5,
                    upper: 2.5,
                }),
            )],
        );
        assert_eq!(outputs.len(), 2);
        assert_eq!(outputs[0].1.try_eq(&Value::Float(1.5)), Some(true));
        assert_eq!(outputs[1].1.try_eq(&Value::Float(2.5)), Some(true));
    }

    #[test]
    fn distinct_is_generic_over_equatable_items() {
        let registry = registry();
        let definition = &registry
            .node(&NodeTypeId::from_static("example.list.distinct"))
            .unwrap()
            .definition;
        assert!(definition.is_generic());
        assert_eq!(
            definition.type_params[0].constraints,
            [Capability::Equatable]
        );

        let ints = Value::list(
            core_types::INT.into(),
            vec![Value::Int(3), Value::Int(1), Value::Int(3), Value::Int(1)],
        )
        .unwrap();
        let outputs = execute(
            &registry,
            "example.list.distinct",
            vec![(PortId::from_static("list"), ints)],
        );
        let expected =
            Value::list(core_types::INT.into(), vec![Value::Int(3), Value::Int(1)]).unwrap();
        assert_eq!(outputs[0].1.try_eq(&expected), Some(true));

        // The same node works on a list of extension values.
        let limits = |upper: f64| Value::custom(Limits { lower: 0.0, upper });
        let list = Value::list(LIMITS.into(), vec![limits(1.0), limits(1.0), limits(2.0)]).unwrap();
        let outputs = execute(
            &registry,
            "example.list.distinct",
            vec![(PortId::from_static("list"), list)],
        );
        assert_eq!(outputs[0].1.as_list().unwrap().items().len(), 2);
    }
}
