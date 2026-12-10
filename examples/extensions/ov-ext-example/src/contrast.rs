//! A raster overlay from an extension (ADR 0033): `example.contrast_map`,
//! a float field of local contrast drawn through a colour map the
//! extension defines itself. It shows that a type of any extension can be
//! drawn as a raster — the values travel as an image of the run, never as
//! JSON — and that a node can resolve how any value is drawn
//! ([`ExecContext::overlays_of`]), with `ov-core` as its only dependency.

use std::any::Any;
use std::sync::Arc;

use ov_core::{
    ColorMap, CustomValue, ExecContext, GradientStop, Image, InputDefinition, Literal,
    NodeDefinition, NodeError, NodeTypeId, OutputDefinition, Overlay, OverlayDefinition,
    PixelFormat, PortId, RasterInterpolation, RasterKind, RasterOverlay, Registrar, Type,
    TypeDefinition, TypeId, TypeParameter, TypeVarId, Value, core_types, stateless,
};

pub const CONTRAST_MAP: TypeId = TypeId::from_static("example.contrast_map");

/// A colour map of this extension: transparent where flat, cyan to white
/// where the contrast is high.
pub fn ice() -> ColorMap {
    ColorMap::Gradient {
        name: "example.ice".into(),
        stops: vec![
            GradientStop {
                at: 0.0,
                color: [0, 0, 0, 0],
            },
            GradientStop {
                at: 0.3,
                color: [0, 160, 255, 160],
            },
            GradientStop {
                at: 1.0,
                color: [255, 255, 255, 255],
            },
        ],
    }
}

/// Local contrast of an image: a float field, one value per pixel.
#[derive(Debug)]
pub struct ContrastMap {
    pub field: Image,
}

impl CustomValue for ContrastMap {
    fn value_type(&self) -> Type {
        CONTRAST_MAP.into()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn display(&self) -> String {
        format!(
            "contrast map {}×{}",
            self.field.width(),
            self.field.height()
        )
    }
}

/// The largest absolute difference to the neighbours `reach` pixels to the
/// right and below (clamped at the border).
pub fn contrast(image: &Image, reach: usize) -> Result<Image, NodeError> {
    if image.format() != PixelFormat::Gray8 {
        return Err(NodeError::invalid_input(format!(
            "the contrast map needs an 8-bit gray image, not {}",
            image.format()
        ))
        .with_code("unsupported-format"));
    }
    let (w, h) = (image.width() as usize, image.height() as usize);
    let mut data = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let row = image.row(y);
        let below = image.row((y + reach).min(h - 1));
        for x in 0..w {
            let v = i16::from(row[x]);
            let right = i16::from(row[(x + reach).min(w - 1)]);
            let down = i16::from(below[x]);
            let value = f32::from((v - right).abs().max((v - down).abs()));
            data.extend_from_slice(&value.to_le_bytes());
        }
    }
    // The same pixels and mapping as the input: the field lines up with it.
    Ok(
        Image::from_vec(image.width(), image.height(), PixelFormat::Gray32F, data)
            .map_err(|e| NodeError::internal(e.to_string()))?
            .with_spatial(image.spatial().clone())
            .derived_from(image),
    )
}

fn contrast_map(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    let reach: i64 = ctx.input("reach")?;
    // The declared range covers constants; a connected value is checked here.
    let reach = usize::try_from(reach)
        .ok()
        .filter(|r| (1..=8).contains(r))
        .ok_or_else(|| {
            NodeError::invalid_input(format!("reach must be between 1 and 8, not {reach}"))
                .with_code("value-out-of-range")
        })?;
    let field = contrast(&image, reach)?;
    ctx.set_output("map", Value::Custom(Arc::new(ContrastMap { field })))
}

fn count_drawn(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let value = ctx.input_value("value")?.clone();
    let overlays = ctx.overlays_of(&value)?;
    let rasters = overlays.iter().map(|o| o.rasters.len()).sum::<usize>();
    let shapes = overlays.iter().map(|o| o.shapes.len()).sum::<usize>();
    ctx.set_output("shapes", Value::Int(shapes as i64))?;
    ctx.set_output("rasters", Value::Int(rasters as i64))
}

pub(crate) fn register(r: &mut Registrar) {
    r.register_type(TypeDefinition::new(
        CONTRAST_MAP,
        "Contrast Map",
        "Local contrast of an image as a float field, drawn as a raster through the \
         extension's own colour map (transparent where flat).",
    ));
    r.register_overlay(OverlayDefinition::new(CONTRAST_MAP, |value| {
        let Value::Custom(custom) = value else {
            return Err("not a contrast map".into());
        };
        let map = custom
            .as_any()
            .downcast_ref::<ContrastMap>()
            .ok_or("not a contrast map")?;
        let mut raster = RasterOverlay::new(map.field.clone(), RasterKind::Field, ice());
        raster.interpolation = RasterInterpolation::Bilinear;
        raster.opacity = 0.8;
        let mut overlay = Overlay::new(map.field.frame());
        overlay.rasters.push(raster);
        Ok(overlay)
    }));
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("example.contrast_map"),
            "Contrast Map",
        )
        .with_description(
            "Local contrast of an 8-bit gray image (largest difference to the right and \
                 lower neighbour), drawn as a raster overlay.",
        )
        .with_category("Image/Example")
        .with_input(InputDefinition::new(
            PortId::from_static("image"),
            "Image",
            core_types::IMAGE,
        ))
        .with_input(
            InputDefinition::new(PortId::from_static("reach"), "Reach", core_types::INT)
                .with_default(Literal::Int(1))
                .with_range(Some(1.0), Some(8.0))
                .advanced()
                .with_description(
                    "How far away the compared neighbours are, in pixels: 1 for the \
                     adjacent ones, more for gradual edges.",
                ),
        )
        .with_output(OutputDefinition::new(
            PortId::from_static("map"),
            "Map",
            CONTRAST_MAP,
        )),
        stateless(contrast_map),
    );
    let t = TypeVarId::from_static("t");
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("example.count_drawn"),
            "Count Drawn",
        )
        .with_description(
            "How many shapes and raster overlays a value is drawn with: resolved through \
                 the overlay definitions of every loaded extension.",
        )
        .with_category("Image/Example")
        .with_type_param(
            TypeParameter::new(t.clone(), "Value")
                .with_description("The type of the value counted."),
        )
        .with_input(InputDefinition::new(
            PortId::from_static("value"),
            "Value",
            Type::var(t),
        ))
        .with_output(OutputDefinition::new(
            PortId::from_static("shapes"),
            "Shapes",
            core_types::INT,
        ))
        .with_output(OutputDefinition::new(
            PortId::from_static("rasters"),
            "Rasters",
            core_types::INT,
        )),
        stateless(count_drawn),
    );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use std::path::Path;

    use ov_core::{CancellationToken, Registry, render_overlays};

    use super::*;

    fn registry() -> Registry {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&crate::ExampleExtension).unwrap();
        registry
    }

    #[test]
    fn a_contrast_map_is_drawn_as_a_field_raster_and_renders() {
        let image = Image::from_vec(3, 1, PixelFormat::Gray8, vec![0, 0, 200]).unwrap();
        let field = contrast(&image, 1).unwrap();
        assert_eq!(field.float_at(1, 0), Some(200.0));
        assert_eq!(field.float_at(0, 0), Some(0.0));
        // Reach 2 compares pixel 0 with pixel 2 directly.
        assert_eq!(contrast(&image, 2).unwrap().float_at(0, 0), Some(200.0));
        // The reach is an advanced setting with a declared range.
        let registry = registry();
        let definition = &registry
            .node(&NodeTypeId::from_static("example.contrast_map"))
            .unwrap()
            .definition;
        let reach = definition
            .inputs
            .iter()
            .find(|i| i.id.as_str() == "reach")
            .unwrap();
        assert!(reach.advanced);
        assert_eq!(reach.range.unwrap().max, Some(8.0));
        let value = Value::Custom(Arc::new(ContrastMap { field }));
        let overlays = registry.overlays_of(&value).unwrap();
        let raster = &overlays[0].rasters[0];
        assert_eq!(raster.kind, RasterKind::Field);
        assert!(raster.problem().is_none());
        // Flat is transparent; the edge is drawn.
        let rendered = render_overlays(&image, &overlays, [0, 0, 0, 255]).unwrap();
        assert_eq!(&rendered.image.row(0)[0..3], &[0, 0, 0]);
        assert_ne!(&rendered.image.row(0)[3..6], &[0, 0, 0]);
        assert!(rendered.omitted.is_empty());
    }

    #[test]
    fn a_node_resolves_how_any_value_is_drawn() {
        let registry = registry();
        let registered = registry
            .node(&NodeTypeId::from_static("example.count_drawn"))
            .unwrap();
        let mut node = registered.factory.create().unwrap();
        let image = Image::from_vec(2, 1, PixelFormat::Gray8, vec![0, 9]).unwrap();
        let value = Value::Custom(Arc::new(ContrastMap {
            field: contrast(&image, 1).unwrap(),
        }));
        let inputs = vec![(PortId::from_static("value"), value)];
        let mut outputs = Vec::new();
        let cancel = CancellationToken::new();
        let resolver = registry.overlay_resolver();
        let mut ctx = ExecContext::new(&inputs, &mut outputs, &cancel, Path::new("."))
            .with_overlays(&resolver);
        node.execute(&mut ctx).unwrap();
        assert_eq!(outputs[1].0.as_str(), "rasters");
        assert!(matches!(outputs[1].1, Value::Int(1)));
        // Without overlay definitions from the host, the node says so.
        let mut outputs = Vec::new();
        let mut ctx = ExecContext::new(&inputs, &mut outputs, &cancel, Path::new("."));
        assert!(node.execute(&mut ctx).is_err());
    }
}
