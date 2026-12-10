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

/// Two images an operation combines pixel by pixel must be the same pixels
/// of the same place: the same format (`format-mismatch`), the same size
/// (`size-mismatch`), and the same frame with the same pixel-to-frame map
/// (`frame-mismatch`). Nothing is resampled or converted to make them fit.
pub fn require_aligned(
    a: &ov_core::Image,
    b: &ov_core::Image,
    node: &str,
) -> Result<(), NodeError> {
    if a.format() != b.format() {
        return Err(NodeError::invalid_input(format!(
            "{node} combines images of one format, not {} and {}",
            a.format(),
            b.format()
        ))
        .with_code("format-mismatch"));
    }
    if (a.width(), a.height()) != (b.width(), b.height()) {
        return Err(NodeError::invalid_input(format!(
            "{node} combines images of one size, not {}×{} and {}×{}",
            a.width(),
            a.height(),
            b.width(),
            b.height()
        ))
        .with_code("size-mismatch"));
    }
    let same_place = a.frame() == b.frame()
        && [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)].iter().all(|&(x, y)| {
            let (p, q) = (
                a.spatial().pixel_to_frame(x, y),
                b.spatial().pixel_to_frame(x, y),
            );
            (p.0 - q.0).abs() <= 1e-9 && (p.1 - q.1).abs() <= 1e-9
        });
    if !same_place {
        return Err(NodeError::invalid_input(format!(
            "{node} combines images whose pixels are the same places, but one is in frame `{}` and \
             the other in `{}` (or they are placed differently); resample one onto the other first",
            a.frame(),
            b.frame()
        ))
        .with_code("frame-mismatch"));
    }
    Ok(())
}

/// The centre of pixel `(x, y)` of `image` as a `std.point2d` in the image's
/// frame (a generated result of type `point`): never a bare pixel index.
pub fn pixel_point(image: &ov_core::Image, (x, y): (f64, f64)) -> ov_core::Value {
    let (fx, fy) = image.spatial().pixel_to_frame(x + 0.5, y + 0.5);
    ov_core::Value::structure(
        ov_core::TypeId::from_static("std.point2d"),
        vec![
            (
                ov_core::FieldId::from_static("x"),
                ov_core::Value::Float(fx),
            ),
            (
                ov_core::FieldId::from_static("y"),
                ov_core::Value::Float(fy),
            ),
            (
                ov_core::FieldId::from_static("frame"),
                ov_core::Value::String(image.frame().into()),
            ),
        ],
    )
}
