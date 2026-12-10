//! Parameter checks shared by the generated adapters (`generated.rs`) and
//! the custom ones. A value is checked before OpenCV sees it, so an invalid
//! parameter is an invalid input with a stable code, never an OpenCV
//! assertion.

use ov_core::{ExecContext, NodeError};

fn out_of_range(name: &str, value: f64, min: Option<f64>, max: Option<f64>) -> NodeError {
    let range = ov_core::NumberRange { min, max };
    NodeError::invalid_input(format!("{name} must be {range}, not {value}"))
        .with_code("value-out-of-range")
}

/// An `Int` input within `min..=max`, as the `i32` OpenCV takes.
pub fn int_param(
    ctx: &ExecContext<'_>,
    port: &str,
    name: &str,
    min: Option<f64>,
    max: Option<f64>,
) -> Result<i32, NodeError> {
    let value: i64 = ctx.input(port)?;
    let range = ov_core::NumberRange { min, max };
    let fits = i32::try_from(value)
        .ok()
        .filter(|_| range.contains(value as f64));
    fits.ok_or_else(|| out_of_range(name, value as f64, min, max))
}

/// A finite `Float` input within `min..=max`.
pub fn float_param(
    ctx: &ExecContext<'_>,
    port: &str,
    name: &str,
    min: Option<f64>,
    max: Option<f64>,
) -> Result<f64, NodeError> {
    let value: f64 = ctx.input(port)?;
    if !value.is_finite() {
        return Err(NodeError::invalid_input(format!(
            "{name} must be a finite number, not {value}"
        ))
        .with_code("value-out-of-range"));
    }
    if !(ov_core::NumberRange { min, max }).contains(value) {
        return Err(out_of_range(name, value, min, max));
    }
    Ok(value)
}

/// Refuses an even kernel size: OpenCV needs a centre pixel.
pub fn require_odd(value: i32, name: &str) -> Result<(), NodeError> {
    if value % 2 == 1 {
        Ok(())
    } else {
        Err(
            NodeError::invalid_input(format!("{name} must be odd, not {value}"))
                .with_code("invalid-kernel-size"),
        )
    }
}

/// A variant an enum input cannot have (the engine checks variants, so this
/// means the definition and the adapter disagree).
pub fn unknown_variant(port: &str, variant: &str) -> NodeError {
    NodeError::internal(format!("`{variant}` is not a variant of input `{port}`"))
}

/// A refused parameter combination, with the code and message of the spec.
pub fn invalid(code: &str, message: String) -> NodeError {
    NodeError::invalid_input(message).with_code(code.to_owned())
}
