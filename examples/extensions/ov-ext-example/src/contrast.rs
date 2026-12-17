//! A raster overlay from an extension (ADR 0033): `example.contrast_map`,
//! a float field of local contrast drawn through a colour map the
//! extension defines itself. It shows that a type of any extension can be
//! drawn as a raster — the values travel as an image of the run, never as
//! JSON — and that a node can resolve how any value is drawn
//! ([`ExecContext::overlays_of`]), with `ov-core` as its only dependency.

use std::any::Any;
use std::sync::Arc;

use ov_core::{
    ColorMap, CustomValue, DiagnosticLevel, ExecContext, GradientStop, Image, InputDefinition,
    Literal, NodeDefinition, NodeError, NodeTypeId, OutputDefinition, Overlay, OverlayDefinition,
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
    /// The field is all there is to it, so results computed from a map can be
    /// used again, also when one enters a run from outside (SDK 0.15).
    fn content_key(&self) -> Option<ov_core::identity::ContentKey> {
        ov_core::identity::content_key(&Value::Image(self.field.clone()))
    }
    /// A profile says what a map holds, and counts shared pixels once.
    fn memory(&self, report: &mut ov_core::memory::MemoryReport) -> bool {
        report.add(&Value::Image(self.field.clone()));
        true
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

/// The field with every value above `ceiling` set to it.
pub fn limited(field: &Image, ceiling: f32) -> Result<Image, NodeError> {
    let data = field
        .data()
        .chunks_exact(4)
        .flat_map(|b| {
            f32::from_le_bytes([b[0], b[1], b[2], b[3]])
                .min(ceiling)
                .to_le_bytes()
        })
        .collect();
    Ok(
        Image::from_vec(field.width(), field.height(), PixelFormat::Gray32F, data)
            .map_err(|e| NodeError::internal(e.to_string()))?
            .with_spatial(field.spatial().clone())
            .derived_from(field),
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
    let mut field = contrast(&image, reach)?;
    // A ceiling only while `limit` is on: the input says so (`applies_when`),
    // and editors show it only then.
    if ctx.input::<bool>("limit")? {
        let ceiling: f64 = ctx.input("ceiling")?;
        field = limited(&field, ceiling as f32)?;
    }
    // A diagnostic output (ADR 0045): computed only when the run asks for
    // full diagnostics; the map never depends on it.
    let histogram = if ctx.diagnostics() >= DiagnosticLevel::Full {
        histogram(&field)
    } else {
        Vec::new()
    };
    ctx.set_output(
        "histogram",
        Value::list(
            core_types::INT.into(),
            histogram.into_iter().map(Value::Int).collect(),
        )
        .map_err(|e| NodeError::internal(e.to_string()))?,
    )?;
    ctx.set_output("map", Value::Custom(Arc::new(ContrastMap { field })))
}

/// Pixels per contrast band of 16 gray levels (16 bands).
pub fn histogram(field: &Image) -> Vec<i64> {
    let mut bins = vec![0i64; 16];
    for y in 0..field.height() {
        for x in 0..field.width() {
            if let Some(v) = field.float_at(x, y) {
                bins[((v.max(0.0) as usize) / 16).min(15)] += 1;
            }
        }
    }
    bins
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
                .in_group("Neighbourhood")
                .advanced()
                .with_description(
                    "How far away the compared neighbours are, in pixels: 1 for the \
                     adjacent ones, more for gradual edges.",
                ),
        )
        .with_input(
            InputDefinition::new(PortId::from_static("limit"), "Limit", core_types::BOOL)
                .with_default(Literal::Bool(false))
                .in_group("Display")
                .advanced()
                .with_description("Cut strong edges off at a ceiling, to see weak ones."),
        )
        .with_input(
            InputDefinition::new(PortId::from_static("ceiling"), "Ceiling", core_types::FLOAT)
                .with_default(Literal::Float(64.0))
                .with_range(Some(1.0), Some(255.0))
                .in_group("Display")
                .advanced()
                // Shown only while Limit is on: the SDK's conditional setting.
                .applies_when(PortId::from_static("limit"), vec![Literal::Bool(true)])
                .with_description("Largest contrast drawn; stronger edges are drawn at it."),
        )
        .with_output(OutputDefinition::new(
            PortId::from_static("map"),
            "Map",
            CONTRAST_MAP,
        ))
        .with_output(
            OutputDefinition::new(
                PortId::from_static("histogram"),
                "Histogram",
                Type::list(core_types::INT.into()),
            )
            .with_description("Pixels per band of 16 contrast levels; empty below Full.")
            .diagnostic(DiagnosticLevel::Full),
        ),
        stateless(contrast_map),
    );
    // Dragging `reach` on a large picture shows a smaller one: how far it
    // looks is a length and shrinks with it.
    r.register_reduced_preview(
        NodeTypeId::from_static("example.contrast_map"),
        Arc::new(ov_core::preview::ScaledInputs {
            lengths: vec![PortId::from_static("reach")],
            ..Default::default()
        }),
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

    /// The ceiling applies only while Limit is on, and cuts the field there.
    #[test]
    fn the_ceiling_is_a_setting_of_limit() {
        let registry = registry();
        let definition = &registry
            .node(&NodeTypeId::from_static("example.contrast_map"))
            .unwrap()
            .definition;
        let ceiling = definition
            .inputs
            .iter()
            .find(|i| i.id.as_str() == "ceiling")
            .unwrap();
        let applies = ceiling.applies_when.as_ref().unwrap();
        assert_eq!(applies.input.as_str(), "limit");
        assert_eq!(applies.is, vec![Literal::Bool(true)]);
        assert!(definition.inputs.iter().any(|i| i.id == applies.input));
        let image = Image::from_vec(3, 1, PixelFormat::Gray8, vec![0, 0, 200]).unwrap();
        let cut = limited(&contrast(&image, 1).unwrap(), 64.0).unwrap();
        assert_eq!(cut.float_at(1, 0), Some(64.0));
        assert_eq!(cut.float_at(0, 0), Some(0.0));
    }

    #[test]
    fn a_contrast_map_is_drawn_as_a_field_raster_and_renders() {
        let image = Image::from_vec(3, 1, PixelFormat::Gray8, vec![0, 0, 200]).unwrap();
        let field = contrast(&image, 1).unwrap();
        assert_eq!(field.float_at(1, 0), Some(200.0));
        assert_eq!(field.float_at(0, 0), Some(0.0));
        // Reach 2 compares pixel 0 with pixel 2 directly.
        assert_eq!(contrast(&image, 2).unwrap().float_at(0, 0), Some(200.0));
        // The reach is an advanced setting with a heading and a declared range.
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
        assert_eq!(reach.group, "Neighbourhood");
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

    /// The histogram is a diagnostic output: filled at Full, empty below,
    /// and the map is the same either way.
    #[test]
    fn the_histogram_is_filled_only_at_full_diagnostics() {
        let registry = registry();
        let registered = registry
            .node(&NodeTypeId::from_static("example.contrast_map"))
            .unwrap();
        let image = Image::from_vec(4, 1, PixelFormat::Gray8, vec![0, 0, 200, 200]).unwrap();
        let run = |level| {
            let inputs = vec![
                (PortId::from_static("image"), Value::Image(image.clone())),
                (PortId::from_static("reach"), Value::Int(1)),
                (PortId::from_static("limit"), Value::Bool(false)),
                (PortId::from_static("ceiling"), Value::Float(64.0)),
            ];
            let mut outputs = Vec::new();
            let cancel = CancellationToken::new();
            let mut ctx =
                ExecContext::new(&inputs, &mut outputs, &cancel, std::path::Path::new("."))
                    .with_diagnostics(level);
            registered
                .factory
                .create()
                .unwrap()
                .execute(&mut ctx)
                .unwrap();
            outputs
        };
        let full = run(DiagnosticLevel::Full);
        let off = run(DiagnosticLevel::Off);
        let histogram = |o: &[(PortId, Value)]| {
            o.iter()
                .find(|(p, _)| p.as_str() == "histogram")
                .unwrap()
                .1
                .as_list()
                .unwrap()
                .len()
        };
        assert_eq!(histogram(&full), 16);
        assert_eq!(histogram(&off), 0);
        let map = |o: &[(PortId, Value)]| {
            let Value::Custom(c) = &o.iter().find(|(p, _)| p.as_str() == "map").unwrap().1 else {
                panic!()
            };
            c.display()
        };
        assert_eq!(map(&full), map(&off));
        let output = registered
            .definition
            .outputs
            .iter()
            .find(|o| o.id.as_str() == "histogram")
            .unwrap();
        assert_eq!(output.diagnostic, Some(DiagnosticLevel::Full));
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
