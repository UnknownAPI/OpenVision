//! Statistics of lists of numbers (ADR 0062, docs/matrices.md).
//!
//! Every node says which estimator it uses, refuses what it cannot
//! estimate (the sample deviation of one value) and never passes over an
//! invalid observation silently: `Skip Invalid` must be set, and then the
//! number left out is an output.

use ov_core::{
    ExecContext, FieldDefinition, FieldId, InputDefinition, Literal, NodeDefinition, NodeError,
    NodeTypeId, Registrar, RegistryError, TypeDefinition, TypeId, Value, core_types, stateless,
};

use crate::matrix::{
    check_weights, estimator_input, finite_numbers, floats, input, number_list, numbers,
    optional_number, output, refused, too_few, weights_input,
};

pub const STATISTICS: TypeId = TypeId::from_static("std.statistics");
pub const RESIDUALS: TypeId = TypeId::from_static("std.residual_statistics");

const CATEGORY: &str = "Statistics";

/// MAD × this estimates the standard deviation of normal data
/// (1 / Φ⁻¹(3/4)).
pub(crate) const MAD_TO_SIGMA: f64 = 1.482_602_218_505_602;

/// The values and weights that count, and how many were left out.
struct Sample {
    values: Vec<f64>,
    weights: Vec<f64>,
    skipped: usize,
}

fn sample(ctx: &ExecContext<'_>) -> Result<Sample, NodeError> {
    let values = numbers(ctx, "values")?;
    let weights = numbers(ctx, "weights")?;
    let skip: bool = ctx.input("skip_invalid")?;
    if !weights.is_empty() {
        check_weights(&weights, values.len())?;
    }
    let mut s = Sample {
        values: Vec::with_capacity(values.len()),
        weights: Vec::with_capacity(values.len()),
        skipped: 0,
    };
    for (i, v) in values.iter().enumerate() {
        if v.is_finite() {
            s.values.push(*v);
            s.weights.push(weights.get(i).copied().unwrap_or(1.0));
        } else if skip {
            s.skipped += 1;
        } else {
            return Err(refused("non-finite", format!("value {i} is {v}")));
        }
    }
    if s.values.is_empty() {
        return Err(too_few(0, 1));
    }
    // Skipping may have left only values of weight 0.
    check_weights(&s.weights, s.values.len())?;
    Ok(s)
}

/// The quantile `q` of sorted values by linear interpolation between order
/// statistics (Hyndman and Fan's type 7, the default of R and NumPy).
pub(crate) fn quantile(sorted: &[f64], q: f64) -> f64 {
    let position = q * (sorted.len() - 1) as f64;
    let low = position.floor() as usize;
    let high = (low + 1).min(sorted.len() - 1);
    sorted[low] + (sorted[high] - sorted[low]) * (position - low as f64)
}

pub(crate) fn sorted(mut values: Vec<f64>) -> Vec<f64> {
    values.sort_by(f64::total_cmp);
    values
}

/// The median and the median absolute deviation from it.
pub(crate) fn median_mad(values: &[f64]) -> (f64, f64) {
    let median = quantile(&sorted(values.to_vec()), 0.5);
    let deviations = sorted(values.iter().map(|v| (v - median).abs()).collect());
    (median, quantile(&deviations, 0.5))
}

fn field(
    id: &'static str,
    name: &str,
    ty: impl Into<ov_core::Type>,
    text: &str,
) -> FieldDefinition {
    FieldDefinition::new(FieldId::from_static(id), name, ty).with_description(text)
}

fn types() -> [TypeDefinition; 2] {
    let float = || core_types::FLOAT;
    let maybe = || ov_core::Type::optional(core_types::FLOAT.into());
    [
        TypeDefinition::structure(
            STATISTICS,
            "Statistics",
            "Location and spread of a list of numbers. Median, MAD, minimum and maximum do not \
             use weights.",
            vec![
                field("count", "Count", core_types::INT, "How many values count."),
                field(
                    "skipped",
                    "Skipped",
                    core_types::INT,
                    "Values left out as invalid.",
                ),
                field("sum", "Sum", float(), "The sum (weighted)."),
                field("mean", "Mean", float(), "The mean (weighted)."),
                field(
                    "variance",
                    "Variance",
                    maybe(),
                    "The variance by the chosen estimator; none for the sample variance of one \
                     value.",
                ),
                field(
                    "standard_deviation",
                    "Standard Deviation",
                    maybe(),
                    "The square root of the variance.",
                ),
                field(
                    "degrees_of_freedom",
                    "Degrees of Freedom",
                    float(),
                    "What the sum of squares is divided by, for unit weights: n − 1 or n.",
                ),
                field("minimum", "Minimum", float(), "The least value."),
                field("maximum", "Maximum", float(), "The greatest value."),
                field("median", "Median", float(), "Half the values lie below."),
                field(
                    "mad",
                    "MAD",
                    float(),
                    "Median absolute deviation from the median, not scaled.",
                ),
                field(
                    "robust_deviation",
                    "Robust Deviation",
                    float(),
                    "1.4826 × MAD: the standard deviation if the data are normal, whatever the \
                     outliers.",
                ),
                field(
                    "rms",
                    "RMS",
                    float(),
                    "The root mean square (weighted), about zero.",
                ),
                field(
                    "mean_absolute",
                    "Mean Absolute",
                    float(),
                    "The mean magnitude (weighted), about zero.",
                ),
            ],
        ),
        TypeDefinition::structure(
            RESIDUALS,
            "Residual Statistics",
            "How values differ from their references: value minus reference.",
            vec![
                field("count", "Count", core_types::INT, "How many pairs."),
                field(
                    "bias",
                    "Bias",
                    float(),
                    "The mean difference: a systematic error.",
                ),
                field(
                    "standard_deviation",
                    "Standard Deviation",
                    maybe(),
                    "The sample deviation of the differences (n − 1), about the bias; none for \
                     one pair.",
                ),
                field(
                    "rms",
                    "RMS Error",
                    float(),
                    "Root mean square, bias included.",
                ),
                field(
                    "mean_absolute",
                    "Mean Absolute Error",
                    float(),
                    "The mean magnitude.",
                ),
                field(
                    "maximum_absolute",
                    "Maximum Error",
                    float(),
                    "The largest magnitude.",
                ),
            ],
        ),
    ]
}

fn skip_input() -> InputDefinition {
    input(
        "skip_invalid",
        "Skip Invalid",
        core_types::BOOL,
        "Leave out NaN and infinite values and count them, instead of failing.",
    )
    .with_default(Literal::Bool(false))
}

fn node(id: &'static str, name: &str, text: &str) -> NodeDefinition {
    NodeDefinition::new(NodeTypeId::from_static(id), name)
        .with_description(text)
        .with_category(CATEGORY)
}

fn summary(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let s = sample(ctx)?;
    let of_sample = ctx.input_variant("estimator")? == "sample";
    let n = s.values.len();
    let total: f64 = s.weights.iter().sum();
    let weighted = |f: &dyn Fn(f64) -> f64| -> f64 {
        s.values
            .iter()
            .zip(&s.weights)
            .map(|(v, w)| w * f(*v))
            .sum()
    };
    let sum = weighted(&|v| v);
    let mean = sum / total;
    let counted = s.weights.iter().filter(|w| **w > 0.0).count();
    let squares: f64 = s.weights.iter().map(|w| w * w).sum();
    let divisor = if of_sample {
        total - squares / total
    } else {
        total
    };
    let variance =
        (!of_sample || counted >= 2).then(|| weighted(&|v| (v - mean) * (v - mean)) / divisor);
    let order = sorted(s.values.clone());
    let (median, mad) = median_mad(&s.values);
    let fields: Vec<(&'static str, Value)> = vec![
        ("count", Value::Int(n as i64)),
        ("skipped", Value::Int(s.skipped as i64)),
        ("sum", Value::Float(sum)),
        ("mean", Value::Float(mean)),
        ("variance", optional_number(variance)),
        (
            "standard_deviation",
            optional_number(variance.map(f64::sqrt)),
        ),
        (
            "degrees_of_freedom",
            Value::Float(if of_sample {
                counted as f64 - 1.0
            } else {
                counted as f64
            }),
        ),
        ("minimum", Value::Float(order[0])),
        ("maximum", Value::Float(order[n - 1])),
        ("median", Value::Float(median)),
        ("mad", Value::Float(mad)),
        ("robust_deviation", Value::Float(MAD_TO_SIGMA * mad)),
        ("rms", Value::Float((weighted(&|v| v * v) / total).sqrt())),
        ("mean_absolute", Value::Float(weighted(&f64::abs) / total)),
    ];
    if !(sum.is_finite() && variance.is_none_or(f64::is_finite)) {
        return Err(NodeError::processing("the statistics overflow").with_code("non-finite"));
    }
    ctx.set_output("statistics", structure(STATISTICS, fields))?;
    ctx.set_output("mean", mean)?;
    ctx.set_output(
        "standard_deviation",
        optional_number(variance.map(f64::sqrt)),
    )
}

fn structure(ty: TypeId, fields: Vec<(&'static str, Value)>) -> Value {
    Value::structure(
        ty,
        fields
            .into_iter()
            .map(|(id, v)| (FieldId::from_static(id), v))
            .collect(),
    )
}

fn pairs(ctx: &ExecContext<'_>, a: &str, b: &str) -> Result<(Vec<f64>, Vec<f64>), NodeError> {
    let (x, y) = (finite_numbers(ctx, a)?, finite_numbers(ctx, b)?);
    if x.len() != y.len() {
        return Err(refused(
            "length-mismatch",
            format!("`{a}` has {} values and `{b}` {}", x.len(), y.len()),
        ));
    }
    Ok((x, y))
}

pub(crate) fn register(r: &mut Registrar) -> Result<(), RegistryError> {
    for definition in types() {
        r.register_struct_nodes(&definition, CATEGORY)?;
        r.register_type(definition);
    }
    r.register_node(
        node(
            "std.statistics.summary",
            "Statistics",
            "Count, mean, deviation, median, MAD, extremes, RMS and mean magnitude of a list of \
             numbers, optionally weighted.",
        )
        .with_input(input("values", "Values", floats(), "The observations."))
        .with_input(estimator_input())
        .with_input(
            weights_input(
                "One per value, not negative; empty: equal. A weight of 0 leaves a value out of \
                 the mean and the deviation.",
            )
            .advanced(),
        )
        .with_input(skip_input())
        .with_output(output(
            "statistics",
            "Statistics",
            STATISTICS,
            "All the statistics.",
        ))
        .with_output(output(
            "mean",
            "Mean",
            core_types::FLOAT,
            "The (weighted) mean.",
        ))
        .with_output(output(
            "standard_deviation",
            "Standard Deviation",
            ov_core::Type::optional(core_types::FLOAT.into()),
            "None for the sample deviation of one value.",
        )),
        stateless(summary),
    );
    r.register_node(
        node(
            "std.statistics.quantiles",
            "Quantiles",
            "The values below which the given shares of the observations lie, interpolated \
             linearly between neighbours (type 7).",
        )
        .with_input(input("values", "Values", floats(), "The observations."))
        .with_input(
            input(
                "shares",
                "Shares",
                floats(),
                "Between 0 and 1; 0.5 is the median.",
            )
            .with_default(Literal::List(
                [0.25, 0.5, 0.75].map(Literal::Float).to_vec(),
            )),
        )
        .with_output(output("quantiles", "Quantiles", floats(), "One per share.")),
        stateless(|ctx| {
            let values = finite_numbers(ctx, "values")?;
            if values.is_empty() {
                return Err(too_few(0, 1));
            }
            let shares = finite_numbers(ctx, "shares")?;
            if let Some(q) = shares.iter().find(|q| !(0.0..=1.0).contains(*q)) {
                return Err(refused("out-of-range", format!("{q} is not a share of 1")));
            }
            let order = sorted(values);
            ctx.set_output(
                "quantiles",
                number_list(shares.iter().map(|q| quantile(&order, *q)))?,
            )
        }),
    );
    r.register_node(
        node(
            "std.statistics.correlation",
            "Correlation",
            "The covariance and Pearson's correlation of two lists of equal length.",
        )
        .with_input(input("x", "X", floats(), "The first variable."))
        .with_input(input("y", "Y", floats(), "The second variable."))
        .with_input(estimator_input())
        .with_output(output(
            "covariance",
            "Covariance",
            core_types::FLOAT,
            "By the chosen estimator.",
        ))
        .with_output(output(
            "correlation",
            "Correlation",
            ov_core::Type::optional(core_types::FLOAT.into()),
            "Between −1 and 1; none when one variable does not vary.",
        )),
        stateless(|ctx| {
            let (x, y) = pairs(ctx, "x", "y")?;
            let of_sample = ctx.input_variant("estimator")? == "sample";
            let m = nalgebra::DMatrix::from_fn(x.len(), 2, |r, c| if c == 0 { x[r] } else { y[r] });
            if x.is_empty() {
                return Err(too_few(0, 2));
            }
            let (c, _) = crate::matrix::covariance(&m, &[], of_sample)?;
            let spread = (c[(0, 0)] * c[(1, 1)]).sqrt();
            ctx.set_output("covariance", c[(0, 1)])?;
            ctx.set_output(
                "correlation",
                optional_number((spread > 0.0).then(|| (c[(0, 1)] / spread).clamp(-1.0, 1.0))),
            )
        }),
    );
    r.register_node(
        node(
            "std.statistics.residuals",
            "Residual Statistics",
            "Compares values with references of the same length: bias, deviation, RMS, mean \
             absolute and maximum error. The bias and the spread are kept apart.",
        )
        .with_input(input("values", "Values", floats(), "What was found."))
        .with_input(input(
            "references",
            "References",
            floats(),
            "What it should be.",
        ))
        .with_output(output(
            "statistics",
            "Statistics",
            RESIDUALS,
            "The comparison.",
        ))
        .with_output(output(
            "residuals",
            "Residuals",
            floats(),
            "Value minus reference.",
        )),
        stateless(|ctx| {
            let (values, references) = pairs(ctx, "values", "references")?;
            if values.is_empty() {
                return Err(too_few(0, 1));
            }
            let d: Vec<f64> = values.iter().zip(&references).map(|(a, b)| a - b).collect();
            let n = d.len() as f64;
            let bias = d.iter().sum::<f64>() / n;
            let spread = (d.len() > 1).then(|| {
                (d.iter().map(|v| (v - bias) * (v - bias)).sum::<f64>() / (n - 1.0)).sqrt()
            });
            let fields = vec![
                ("count", Value::Int(d.len() as i64)),
                ("bias", Value::Float(bias)),
                ("standard_deviation", optional_number(spread)),
                (
                    "rms",
                    Value::Float((d.iter().map(|v| v * v).sum::<f64>() / n).sqrt()),
                ),
                (
                    "mean_absolute",
                    Value::Float(d.iter().map(|v| v.abs()).sum::<f64>() / n),
                ),
                (
                    "maximum_absolute",
                    Value::Float(d.iter().fold(0.0, |m, v| v.abs().max(m))),
                ),
            ];
            ctx.set_output("statistics", structure(RESIDUALS, fields))?;
            ctx.set_output("residuals", number_list(d)?)
        }),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matrix::ESTIMATOR;
    use crate::test_support::{output as out, run_node};
    use ov_core::VariantId;

    fn list(values: &[f64]) -> Value {
        number_list(values.iter().copied()).unwrap()
    }
    fn get(v: &Value, name: &str) -> f64 {
        match v.as_struct().unwrap().field(name).unwrap() {
            Value::Float(f) => *f,
            Value::Int(i) => *i as f64,
            Value::Optional(o) => match o.value() {
                Some(Value::Float(f)) => *f,
                _ => f64::NAN,
            },
            other => panic!("{other:?}"),
        }
    }
    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-12, "{a} is not {b}");
    }

    #[test]
    fn the_textbook_sample_has_its_known_statistics() {
        // 2, 4, 4, 4, 5, 5, 7, 9: mean 5, population deviation exactly 2.
        let values = list(&[2., 4., 4., 4., 5., 5., 7., 9.]);
        let population = Value::enumeration(ESTIMATOR, VariantId::from_static("population"));
        let o = run_node(
            "std.statistics.summary",
            &[("values", values.clone()), ("estimator", population)],
        )
        .unwrap();
        let s = out(&o, "statistics");
        close(get(&s, "mean"), 5.0);
        close(get(&s, "standard_deviation"), 2.0);
        close(get(&s, "degrees_of_freedom"), 8.0);
        let o = run_node("std.statistics.summary", &[("values", values)]).unwrap();
        let s = out(&o, "statistics");
        close(get(&s, "variance"), 32.0 / 7.0);
        close(get(&s, "median"), 4.5);
        close(get(&s, "mad"), 0.5);
        close(get(&s, "rms"), 29f64.sqrt());
        close(get(&s, "sum"), 40.0);
    }

    #[test]
    fn one_value_has_no_sample_deviation() {
        let o = run_node("std.statistics.summary", &[("values", list(&[3.0]))]).unwrap();
        let s = out(&o, "statistics");
        assert!(get(&s, "standard_deviation").is_nan(), "none, not 0");
        close(get(&s, "mean"), 3.0);
        let e = run_node("std.statistics.summary", &[("values", list(&[]))]).unwrap_err();
        assert_eq!(e.code.as_deref(), Some("too-few-observations"));
    }

    #[test]
    fn invalid_observations_fail_or_are_counted() {
        let values = list(&[1.0, f64::NAN, 3.0, f64::INFINITY]);
        let e = run_node("std.statistics.summary", &[("values", values.clone())]).unwrap_err();
        assert_eq!(e.code.as_deref(), Some("non-finite"));
        let o = run_node(
            "std.statistics.summary",
            &[("values", values), ("skip_invalid", Value::Bool(true))],
        )
        .unwrap();
        let s = out(&o, "statistics");
        close(get(&s, "mean"), 2.0);
        close(get(&s, "skipped"), 2.0);
        for weights in [[1.0, -1.0], [0.0, 0.0], [1.0, f64::NAN]] {
            let e = run_node(
                "std.statistics.summary",
                &[("values", list(&[1., 2.])), ("weights", list(&weights))],
            )
            .unwrap_err();
            assert_eq!(e.code.as_deref(), Some("invalid-weights"));
        }
    }

    #[test]
    fn weights_act_as_weights_and_equal_ones_change_nothing() {
        let o = run_node(
            "std.statistics.summary",
            &[
                ("values", list(&[1., 2., 9.])),
                ("weights", list(&[2., 2., 0.])),
            ],
        )
        .unwrap();
        let s = out(&o, "statistics");
        close(get(&s, "mean"), 1.5);
        // As 1 and 2 with equal weights: 2 · 0.25 / (n − 1) = 0.5.
        close(get(&s, "variance"), 0.5);
        close(get(&s, "degrees_of_freedom"), 1.0);
    }

    #[test]
    fn quantiles_correlation_and_residuals_match_hand_values() {
        let o = run_node(
            "std.statistics.quantiles",
            &[("values", list(&[4., 1., 3., 2.]))],
        )
        .unwrap();
        // NumPy: quantile([1, 2, 3, 4], [.25, .5, .75]) = [1.75, 2.5, 3.25].
        assert_eq!(
            format!("{:?}", out(&o, "quantiles").as_list().unwrap().items()),
            format!("{:?}", [1.75, 2.5, 3.25].map(Value::Float))
        );
        let o = run_node(
            "std.statistics.correlation",
            &[("x", list(&[1., 2., 3.])), ("y", list(&[2., 4., 6.]))],
        )
        .unwrap();
        assert!(matches!(out(&o, "covariance"), Value::Float(v) if (v - 2.0).abs() < 1e-12));
        let o = run_node(
            "std.statistics.residuals",
            &[
                ("values", list(&[11., 9.])),
                ("references", list(&[10., 10.])),
            ],
        )
        .unwrap();
        let s = out(&o, "statistics");
        close(get(&s, "bias"), 0.0);
        close(get(&s, "rms"), 1.0);
        close(get(&s, "standard_deviation"), 2f64.sqrt());
        close(get(&s, "maximum_absolute"), 1.0);
    }
}
