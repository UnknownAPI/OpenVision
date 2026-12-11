//! Tensors from an extension (ADR 0046, SDK 0.6): `example.tensor.histogram`
//! makes a `u32` tensor of 256 counts from a gray8 image, and
//! `example.tensor.dominant_level` reads such a tensor back through a
//! borrowed slice, without copying. `ov-core` is the only dependency: a
//! third-party extension produces and consumes the same tensors as the
//! standard library and, later, inference backends.

use std::sync::Arc;

use ov_core::{
    ExecContext, HostData, HostSlice, Image, InputDefinition, NodeDefinition, NodeError,
    NodeTypeId, OutputDefinition, PixelFormat, PortId, Registrar, Tensor, core_types, stateless,
};

/// The 256 gray-level counts of a gray8 image, as a `u32` tensor `[256]`
/// with its axis named `level`.
pub fn histogram(image: &Image) -> Result<Tensor, NodeError> {
    if image.format() != PixelFormat::Gray8 {
        return Err(NodeError::invalid_input(format!(
            "a histogram needs a gray8 image, not {}",
            image.format()
        ))
        .with_code("unsupported-format"));
    }
    let mut counts = vec![0u32; 256];
    for y in 0..image.height() as usize {
        for &v in &image.row(y)[..image.width() as usize] {
            counts[usize::from(v)] += 1;
        }
    }
    Tensor::from_host(&[256], HostData::from(counts))
        .and_then(|t| t.with_axis_names(vec![Arc::from("level")]))
        .map_err(|e| NodeError::invalid_input(e.to_string()).with_code(e.code()))
}

/// The most frequent level of a histogram (the lowest on ties).
pub fn dominant_level(histogram: &Tensor) -> Result<i64, NodeError> {
    // A contiguous u32 tensor on the host is lent, never copied.
    let Some(HostSlice::U32(counts)) = histogram.as_host_slice() else {
        return Err(NodeError::invalid_input(format!(
            "a histogram is a contiguous u32 tensor on the host, not {}",
            histogram
        ))
        .with_code("unsupported-element-type"));
    };
    let mut best = 0;
    for (level, &n) in counts.iter().enumerate() {
        if n > counts[best] {
            best = level;
        }
    }
    Ok(best as i64)
}

pub fn register(registrar: &mut Registrar) {
    registrar.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("example.tensor.histogram"),
            "Histogram Tensor",
        )
        .with_description(
            "The number of pixels at each of the 256 gray levels of a gray8 image, as a \
                 u32 tensor [256] with its axis named `level`.",
        )
        .with_category("Tensor/Example")
        .with_input(
            InputDefinition::new(PortId::from_static("image"), "Image", core_types::IMAGE)
                .with_description("A gray8 image."),
        )
        .with_output(
            OutputDefinition::new(
                PortId::from_static("histogram"),
                "Histogram",
                core_types::TENSOR,
            )
            .with_description("Counts per level."),
        ),
        stateless(|ctx: &mut ExecContext<'_>| {
            let image: Image = ctx.input("image")?;
            ctx.set_output("histogram", histogram(&image)?)
        }),
    );
    registrar.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("example.tensor.dominant_level"),
            "Dominant Level",
        )
        .with_description(
            "The most frequent gray level of a histogram tensor (the lowest on ties). Reads \
                 the tensor's elements in place.",
        )
        .with_category("Tensor/Example")
        .with_input(
            InputDefinition::new(
                PortId::from_static("histogram"),
                "Histogram",
                core_types::TENSOR,
            )
            .with_description("A u32 tensor of counts."),
        )
        .with_output(
            OutputDefinition::new(PortId::from_static("level"), "Level", core_types::INT)
                .with_description("The level with the most pixels."),
        ),
        stateless(|ctx: &mut ExecContext<'_>| {
            let t: Tensor = ctx.input("histogram")?;
            ctx.set_output("level", ov_core::Value::Int(dominant_level(&t)?))
        }),
    );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn a_histogram_tensor_counts_levels_and_is_read_in_place() {
        // 2 × 3 pixels: 10 three times, 200 twice, 0 once.
        let image =
            Image::from_vec(3, 2, PixelFormat::Gray8, vec![10, 200, 10, 0, 10, 200]).unwrap();
        let h = histogram(&image).unwrap();
        assert_eq!(h.shape(), &[256]);
        assert_eq!(h.element(), ov_core::ElementType::U32);
        assert_eq!(h.get(&[10]).unwrap(), ov_core::Element::Int(3));
        assert_eq!(h.get(&[200]).unwrap(), ov_core::Element::Int(2));
        assert_eq!(h.axis_names().unwrap()[0].as_ref(), "level");
        assert_eq!(dominant_level(&h).unwrap(), 10);
        let rgb = Image::from_vec(1, 1, PixelFormat::Rgb8, vec![1, 2, 3]).unwrap();
        assert_eq!(
            histogram(&rgb).unwrap_err().code.as_deref(),
            Some("unsupported-format")
        );
        let floats = Tensor::from_host(&[2], HostData::from(vec![1.0f32, 2.0])).unwrap();
        assert_eq!(
            dominant_level(&floats).unwrap_err().code.as_deref(),
            Some("unsupported-element-type")
        );
    }

    #[test]
    fn the_extension_registers_its_tensor_nodes() {
        let mut registry = ov_core::Registry::with_core().unwrap();
        registry.load(&crate::ExampleExtension).unwrap();
        for id in ["example.tensor.histogram", "example.tensor.dominant_level"] {
            assert!(
                registry.node(&NodeTypeId::new(id).unwrap()).is_some(),
                "{id}"
            );
        }
    }
}
