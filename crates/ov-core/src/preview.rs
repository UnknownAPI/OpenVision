//! What a node says about being shown on a smaller picture (ADR 0079).
//!
//! While a person drags a slider, a filter that takes half a second on the
//! whole picture can be shown on a quarter of its width in no time — if the
//! numbers that are lengths in pixels shrink with it. Only whoever wrote the
//! node knows which those are. A node without this is never approximated: it
//! is shown as it is, or not.
//!
//! Such a picture is for looking. It is never the result of an inspection.

use std::collections::BTreeMap;

use crate::{PortId, Value};

/// Makes the inputs of a node fit a smaller picture.
pub trait ReducedPreview: Send + Sync {
    /// Inputs that are pictures of which the pixels are kept as they are,
    /// because they are no amounts: masks and labels. The others are averaged.
    fn kept_pixels(&self) -> Vec<PortId> {
        Vec::new()
    }

    /// Changes `inputs`, whose pictures are smaller already: one of their
    /// pixels stands for `factor` by `factor` of the original. An error when
    /// what would be seen says nothing about the whole.
    fn reduce(&self, inputs: &mut BTreeMap<PortId, Value>, factor: f64) -> Result<(), String>;
}

/// The usual [`ReducedPreview`]: which inputs are lengths and which are areas.
#[derive(Clone, Debug, Default)]
pub struct ScaledInputs {
    /// In pixels: a radius, a kernel, a standard deviation.
    pub lengths: Vec<PortId>,
    /// In pixels of area: the smallest region.
    pub areas: Vec<PortId>,
    /// Masks and label images.
    pub masks: Vec<PortId>,
}

/// Below this a length in pixels has no room to act on a picture.
const SMALLEST: f64 = 0.5;

impl ReducedPreview for ScaledInputs {
    fn kept_pixels(&self) -> Vec<PortId> {
        self.masks.clone()
    }

    fn reduce(&self, inputs: &mut BTreeMap<PortId, Value>, factor: f64) -> Result<(), String> {
        let lengths = self.lengths.iter().map(|port| (port, factor));
        let areas = self.areas.iter().map(|port| (port, factor * factor));
        for (port, by) in lengths.chain(areas) {
            let Some(value) = inputs.get_mut(port) else {
                continue;
            };
            let too_small = |v: f64| {
                format!("`{port}` is {v}: too small to be seen on a picture {factor} times smaller")
            };
            match value {
                Value::Float(v) => {
                    if *v != 0.0 && (*v / by).abs() < SMALLEST {
                        return Err(too_small(*v));
                    }
                    *v /= by;
                }
                Value::Int(v) => {
                    let small = *v as f64 / by;
                    if *v != 0 && small.abs() < SMALLEST {
                        return Err(too_small(*v as f64));
                    }
                    let mut whole = small.round() as i64;
                    // The size of a window with a middle keeps one.
                    if *v % 2 != 0 && whole % 2 == 0 {
                        whole += if small > whole as f64 { 1 } else { -1 };
                        whole = whole.max(1);
                    }
                    *v = whole;
                }
                _ => return Err(format!("`{port}` is no number")),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reduce(value: Value, factor: f64) -> Result<Value, String> {
        let port = PortId::from_static("size");
        let scaled = ScaledInputs {
            lengths: vec![port.clone()],
            ..ScaledInputs::default()
        };
        let mut inputs = BTreeMap::from([(port.clone(), value)]);
        scaled.reduce(&mut inputs, factor)?;
        Ok(inputs.remove(&port).unwrap())
    }

    #[test]
    fn lengths_shrink_with_the_picture_or_are_refused() {
        let int = |v, f| match reduce(Value::Int(v), f) {
            Ok(Value::Int(v)) => Some(v),
            _ => None,
        };
        assert_eq!(int(20, 4.0), Some(5));
        // Odd sizes stay odd.
        assert_eq!(
            (int(9, 4.0), int(15, 4.0), int(31, 4.0)),
            (Some(3), Some(3), Some(7))
        );
        assert_eq!(int(3, 4.0), Some(1));
        assert_eq!(int(1, 4.0), None);
        assert_eq!(int(0, 4.0), Some(0));
        assert!(matches!(reduce(Value::Float(6.0), 4.0), Ok(Value::Float(v)) if v == 1.5));
        assert!(reduce(Value::Float(1.0), 4.0).unwrap_err().contains("size"));
        assert!(reduce(Value::Bool(true), 4.0).is_err());
    }
}
