//! An inference decoder from a third-party extension (ADR 0058):
//! `example.decode.margin` decides a class from a score vector by the
//! margin between the best and the second-best score, and answers
//! "ambiguous" (no label, a valid answer) when the margin is too small.
//! `ov-core` is its only dependency; a model resource names it as its
//! decoder (`postprocessing.decoder`), and the starter workflow, the
//! desktop, the CLI and MCP use it like `ai.classify`. Nothing in the
//! engine or in `openvision.ai` knows it.

use ov_core::{
    Element, ExecContext, InputDefinition, Literal, NodeDefinition, NodeError, NodeTypeId,
    OutputDefinition, PortId, Registrar, Tensor, Type, Value, core_types, stateless,
};

/// The decision of [`decide`].
#[derive(Clone, Debug, PartialEq)]
pub struct Decision {
    /// Index of the best score.
    pub best: usize,
    /// Best score minus the second best (the best alone: itself).
    pub margin: f64,
    pub ambiguous: bool,
}

/// Decides from `scores`: the best class unless its margin over the
/// second is below `min_margin`.
pub fn decide(scores: &[f64], min_margin: f64) -> Result<Decision, NodeError> {
    if scores.is_empty() {
        return Err(
            NodeError::invalid_input("the score vector is empty").with_code("invalid-shape")
        );
    }
    if scores.iter().any(|s| !s.is_finite()) {
        return Err(NodeError::invalid_input("a score is not finite").with_code("invalid-scores"));
    }
    let mut order: Vec<usize> = (0..scores.len()).collect();
    order.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]).then(a.cmp(&b)));
    let best = order[0];
    let margin = match order.get(1) {
        Some(&second) => scores[best] - scores[second],
        None => scores[best],
    };
    Ok(Decision {
        best,
        margin,
        ambiguous: margin < min_margin,
    })
}

/// The elements of a `[N]` or `[1, N]` tensor.
fn vector(t: &Tensor) -> Result<Vec<f64>, NodeError> {
    let n = match t.shape() {
        [n] | [1, n] => *n,
        other => {
            return Err(NodeError::invalid_input(format!(
                "scores must be a tensor of shape [N] or [1, N], not {other:?}"
            ))
            .with_code("invalid-shape"));
        }
    };
    Ok(t.head(n)
        .map_err(|e| NodeError::invalid_input(e.to_string()).with_code(e.code()))?
        .into_iter()
        .map(Element::as_f64)
        .collect())
}

pub fn register(registrar: &mut Registrar) {
    let port = PortId::from_static;
    registrar.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("example.decode.margin"),
            "Margin Decoder",
        )
        .with_description(
            "Decides a class from a score vector by the margin between the best and the \
                 second-best score: below `min_margin` the answer is ambiguous (no label), a \
                 valid answer, not a failure. Scores are used as given (no activation). An \
                 inference decoder of the example extension: a model resource names it in its \
                 postprocessing.",
        )
        .with_category("AI/Example")
        .with_input(
            InputDefinition::new(port("scores"), "Scores", core_types::TENSOR)
                .with_description("A [N] or [1, N] score vector."),
        )
        .with_input(
            InputDefinition::new(
                port("labels"),
                "Labels",
                Type::list(core_types::STRING.into()),
            )
            .with_default(Literal::List(Vec::new()))
            .with_description("Class names in order; empty: the index is the label."),
        )
        .with_input(
            InputDefinition::new(port("min_margin"), "Minimum Margin", core_types::FLOAT)
                .with_default(Literal::Float(0.1))
                .with_description("Smallest margin that decides."),
        )
        .with_output(
            OutputDefinition::new(port("label"), "Label", core_types::STRING)
                .with_description("The decided class; empty when ambiguous."),
        )
        .with_output(
            OutputDefinition::new(port("best"), "Best", core_types::INT)
                .with_description("Index of the best score, ambiguous or not."),
        )
        .with_output(
            OutputDefinition::new(port("margin"), "Margin", core_types::FLOAT)
                .with_description("Best score minus the second best."),
        )
        .with_output(
            OutputDefinition::new(port("ambiguous"), "Ambiguous", core_types::BOOL)
                .with_description("The margin is below the minimum."),
        ),
        stateless(|ctx: &mut ExecContext<'_>| {
            let scores: Tensor = ctx.input("scores")?;
            let scores = vector(&scores)?;
            let labels: Vec<String> = match ctx.input_value("labels")? {
                Value::List(list) => list
                    .items()
                    .iter()
                    .map(|v| match v {
                        Value::String(s) => Ok(s.to_string()),
                        _ => Err(NodeError::invalid_input("`labels` holds non-text items")),
                    })
                    .collect::<Result<_, _>>()?,
                _ => Vec::new(),
            };
            if !labels.is_empty() && labels.len() != scores.len() {
                return Err(NodeError::invalid_input(format!(
                    "{} labels for {} scores",
                    labels.len(),
                    scores.len()
                ))
                .with_code("label-mismatch"));
            }
            let min_margin: f64 = ctx.input("min_margin")?;
            let d = decide(&scores, min_margin)?;
            let name = labels
                .get(d.best)
                .cloned()
                .unwrap_or_else(|| d.best.to_string());
            ctx.set_output("label", if d.ambiguous { String::new() } else { name })?;
            ctx.set_output("best", Value::Int(d.best as i64))?;
            ctx.set_output("margin", d.margin)?;
            ctx.set_output("ambiguous", d.ambiguous)
        }),
    );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn the_margin_decides_or_answers_ambiguous() {
        let d = decide(&[0.1, 0.7, 0.2], 0.3).unwrap();
        assert_eq!((d.best, d.ambiguous), (1, false));
        assert!((d.margin - 0.5).abs() < 1e-12);
        let d = decide(&[0.45, 0.4, 0.15], 0.1).unwrap();
        assert_eq!((d.best, d.ambiguous), (0, true));
        // Ties go to the lower index; one class: its own score.
        assert_eq!(decide(&[0.5, 0.5], 0.0).unwrap().best, 0);
        assert_eq!(decide(&[0.8], 0.5).unwrap().margin, 0.8);
        assert_eq!(
            decide(&[], 0.1).unwrap_err().code.as_deref(),
            Some("invalid-shape")
        );
        assert_eq!(
            decide(&[f64::NAN], 0.1).unwrap_err().code.as_deref(),
            Some("invalid-scores")
        );
    }
}
