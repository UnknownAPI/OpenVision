//! Raster overlays made in a workflow (ADR 0033): masks, class labels and
//! scalar fields drawn over an image through colour maps, and the nodes
//! that style, move, filter and render drawings.
//!
//! The values of a raster stay what the algorithm made; colour is chosen
//! here, in the workflow, and applied by whoever draws the overlay (a
//! frontend, or *Render Overlays into Image*). Nothing changes pixels of
//! the image underneath.

use std::any::Any;
use std::sync::Arc;

use ov_core::{
    ColorMap, CustomValue, EnumVariant, ExecContext, GradientStop, Image, InputDefinition, Literal,
    NodeDefinition, NodeError, NodeTypeId, OutputDefinition, Overlay, OverlayDefinition,
    OverlayStyle, PaletteEntry, PixelFormat, Placement, PortId, RasterInterpolation, RasterKind,
    RasterOverlay, Registrar, Type, TypeDefinition, TypeId, TypeParameter, TypeVarId, Value,
    VariantId, core_types, parse_color, render_overlays, stateless,
};

use crate::drawing::{DRAWING, Drawing};
use crate::resample::INTERPOLATION;

/// A colour map chosen in a workflow.
pub const COLOR_MAP: TypeId = TypeId::from_static("std.color_map");
/// An image of values drawn through a colour map.
pub const RASTER: TypeId = TypeId::from_static("std.raster");
const MAP_KIND: TypeId = TypeId::from_static("std.color_map.kind");
const RASTER_KIND: TypeId = TypeId::from_static("std.raster.kind");
const KEEP: TypeId = TypeId::from_static("std.draw.keep");

const T: TypeVarId = TypeVarId::from_static("t");
const CATEGORY: &str = "Overlays";
/// Most classes of a palette.
pub const MAX_CLASSES: usize = 256;

/// A colour map as a value.
#[derive(Debug)]
pub struct ColorMapValue(pub ColorMap);

impl CustomValue for ColorMapValue {
    fn value_type(&self) -> Type {
        COLOR_MAP.into()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn display(&self) -> String {
        match &self.0 {
            ColorMap::Single { .. } => "single colour".into(),
            ColorMap::Palette { entries, .. } => format!("palette of {} class(es)", entries.len()),
            ColorMap::Gradient { name, .. } => format!("{name} gradient"),
            ColorMap::Labels => "a colour per label".into(),
        }
    }
}

/// A raster overlay as a value.
#[derive(Debug)]
pub struct RasterValue {
    pub frame: String,
    pub raster: RasterOverlay,
}

impl CustomValue for RasterValue {
    fn value_type(&self) -> Type {
        RASTER.into()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn display(&self) -> String {
        format!(
            "{:?} raster {}×{} in frame {}",
            self.raster.kind, self.raster.width, self.raster.height, self.frame
        )
        .to_lowercase()
    }
}

fn invalid(message: impl Into<String>) -> NodeError {
    NodeError::invalid_input(message).with_code("invalid-raster-overlay")
}

fn color_input(ctx: &ExecContext<'_>, port: &str) -> Result<ov_core::Rgba, NodeError> {
    parse_color(&ctx.input::<Arc<str>>(port)?).map_err(NodeError::invalid_input)
}

fn opacity_input(ctx: &ExecContext<'_>) -> Result<f64, NodeError> {
    let opacity: f64 = ctx.input("opacity")?;
    if !(0.0..=1.0).contains(&opacity) {
        return Err(NodeError::invalid_input(format!(
            "opacity must be between 0 and 1, got {opacity}"
        )));
    }
    Ok(opacity)
}

/// Parses classes written `value colour name; value colour name`.
pub fn parse_classes(text: &str) -> Result<Vec<PaletteEntry>, String> {
    let mut entries: Vec<PaletteEntry> = Vec::new();
    for item in text.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let mut words = item.split_whitespace();
        let (Some(value), Some(color)) = (words.next(), words.next()) else {
            return Err(format!("`{item}`: write a class as `value colour name`"));
        };
        let value: u32 = value
            .parse()
            .ok()
            .filter(|v| *v <= 255)
            .ok_or_else(|| format!("`{value}` is not a class value from 0 to 255"))?;
        if entries.iter().any(|e| e.value == value) {
            return Err(format!("class {value} is listed twice"));
        }
        let color = parse_color(color)?;
        let name = words.collect::<Vec<_>>().join(" ");
        entries.push(PaletteEntry {
            value,
            color,
            name: if name.is_empty() {
                format!("class {value}")
            } else {
                name
            },
        });
        if entries.len() > MAX_CLASSES {
            return Err(format!("a palette has at most {MAX_CLASSES} classes"));
        }
    }
    Ok(entries)
}

fn named_gradient(name: &str) -> ColorMap {
    match name {
        "gray" => ColorMap::gray(),
        "diverging" => ColorMap::diverging(),
        _ => ColorMap::heat(),
    }
}

fn drawing(parts: Vec<Value>, style: OverlayStyle) -> Value {
    Value::Custom(Arc::new(Drawing {
        parts,
        style,
        ..Drawing::default()
    }))
}

fn raster_drawing(image: &Image, raster: RasterOverlay) -> Result<Value, NodeError> {
    if let Some(problem) = raster.problem() {
        return Err(invalid(problem));
    }
    Ok(drawing(
        vec![Value::Custom(Arc::new(RasterValue {
            frame: image.frame().to_owned(),
            raster,
        }))],
        OverlayStyle::default(),
    ))
}

/// The value range of a field: automatic, or the given min and max.
fn range_input(ctx: &ExecContext<'_>) -> Result<Option<[f64; 2]>, NodeError> {
    if ctx.input::<bool>("auto_range")? {
        return Ok(None);
    }
    let (lo, hi): (f64, f64) = (ctx.input("min")?, ctx.input("max")?);
    if !(lo.is_finite() && hi.is_finite() && lo < hi) {
        return Err(invalid(format!(
            "the value range must have min below max, got {lo} to {hi}"
        )));
    }
    Ok(Some([lo, hi]))
}

fn interpolation_input(ctx: &ExecContext<'_>) -> Result<RasterInterpolation, NodeError> {
    Ok(match ctx.input_variant("interpolation")? {
        "nearest" => RasterInterpolation::Nearest,
        _ => RasterInterpolation::Bilinear,
    })
}

fn draw_mask(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let mask: Image = ctx.input("mask")?;
    if mask.format() != PixelFormat::Gray8 {
        return Err(invalid(format!(
            "a mask has one 8-bit channel, not {}",
            mask.format()
        )));
    }
    let mut raster = RasterOverlay::new(
        mask.clone(),
        RasterKind::Mask,
        ColorMap::Single {
            color: color_input(ctx, "color")?,
        },
    );
    raster.opacity = opacity_input(ctx)?;
    let out = raster_drawing(&mask, raster)?;
    ctx.set_output("drawing", out)
}

fn draw_heatmap(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let field: Image = ctx.input("field")?;
    let map = named_gradient(ctx.input_variant("map")?);
    let mut raster = RasterOverlay::new(field.clone(), RasterKind::Field, map);
    raster.opacity = opacity_input(ctx)?;
    raster.range = range_input(ctx)?;
    raster.interpolation = interpolation_input(ctx)?;
    let out = raster_drawing(&field, raster)?;
    ctx.set_output("drawing", out)
}

fn draw_raster(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    let kind = match ctx.input_variant("kind")? {
        "mask" => RasterKind::Mask,
        "categories" => RasterKind::Categories,
        "labels" => RasterKind::Labels,
        _ => RasterKind::Field,
    };
    let map = color_map_of(ctx.input_value("color_map")?)?;
    let mut raster = RasterOverlay::new(image.clone(), kind, map);
    raster.opacity = opacity_input(ctx)?;
    raster.interpolation = interpolation_input(ctx)?;
    if kind == RasterKind::Field {
        raster.range = range_input(ctx)?;
    }
    let out = raster_drawing(&image, raster)?;
    ctx.set_output("drawing", out)
}

fn draw_labels(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let labels: Image = ctx.input("labels")?;
    if !matches!(
        labels.format(),
        PixelFormat::Gray8 | PixelFormat::Gray16 | PixelFormat::Gray32S
    ) {
        return Err(invalid(format!(
            "a label image holds integers (gray32s, gray16 or gray8), not {}",
            labels.format()
        )));
    }
    let mut raster = RasterOverlay::new(labels.clone(), RasterKind::Labels, ColorMap::Labels);
    raster.opacity = opacity_input(ctx)?;
    let out = raster_drawing(&labels, raster)?;
    ctx.set_output("drawing", out)
}

fn color_map_of(value: &Value) -> Result<ColorMap, NodeError> {
    let Value::Custom(custom) = value else {
        return Err(NodeError::internal("not a colour map"));
    };
    custom
        .as_any()
        .downcast_ref::<ColorMapValue>()
        .map(|m| m.0.clone())
        .ok_or_else(|| NodeError::internal("not a colour map"))
}

fn make_color_map(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let map = match ctx.input_variant("kind")? {
        "single" => ColorMap::Single {
            color: color_input(ctx, "color")?,
        },
        "labels" => ColorMap::Labels,
        "palette" => {
            let entries = parse_classes(&ctx.input::<Arc<str>>("classes")?)
                .map_err(NodeError::invalid_input)?;
            let other = ctx.input::<Arc<str>>("other")?;
            let other = if other.trim().is_empty() {
                None
            } else {
                Some(parse_color(&other).map_err(NodeError::invalid_input)?)
            };
            ColorMap::Palette { entries, other }
        }
        "two_colors" => ColorMap::Gradient {
            name: "two colours".into(),
            stops: vec![
                GradientStop {
                    at: 0.0,
                    color: color_input(ctx, "low")?,
                },
                GradientStop {
                    at: 1.0,
                    color: color_input(ctx, "color")?,
                },
            ],
        },
        name => named_gradient(name),
    };
    if let Some(problem) = map.problem() {
        return Err(invalid(problem));
    }
    ctx.set_output("color_map", Value::Custom(Arc::new(ColorMapValue(map))))
}

fn set_opacity(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let value = ctx.input_value("value")?.clone();
    let opacity = opacity_input(ctx)?;
    let out = drawing(
        vec![value],
        OverlayStyle {
            opacity: Some(opacity),
            ..OverlayStyle::default()
        },
    );
    ctx.set_output("drawing", out)
}

fn transform(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let value = ctx.input_value("value")?.clone();
    let from = ctx.input::<Arc<str>>("from")?.trim().to_owned();
    let to = ctx.input::<Arc<str>>("to")?.trim().to_owned();
    if from.is_empty() || to.is_empty() {
        return Err(NodeError::invalid_input(
            "name the frames it maps from and to",
        ));
    }
    let placement = Placement {
        from,
        to,
        x: ctx.input("x")?,
        y: ctx.input("y")?,
        angle: ctx.input::<f64>("angle")?.to_radians(),
        scale: ctx.input("scale")?,
        source: None,
    };
    placement.check().map_err(NodeError::invalid_input)?;
    let out = Value::Custom(Arc::new(Drawing {
        parts: vec![value],
        placement: Some(placement),
        ..Drawing::default()
    }));
    ctx.set_output("drawing", out)
}

fn filter(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let value = ctx.input_value("value")?.clone();
    let keep = ctx.input_variant("keep")?;
    let out = Value::Custom(Arc::new(Drawing {
        parts: vec![value],
        without_shapes: keep == "rasters",
        without_rasters: keep == "shapes",
        ..Drawing::default()
    }));
    ctx.set_output("drawing", out)
}

fn render(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    let value = ctx.input_value("value")?.clone();
    let color = color_input(ctx, "color")?;
    let omit_text: bool = ctx.input("omit_text")?;
    let overlays = ctx.overlays_of(&value)?;
    let rendered = render_overlays(&image, &overlays, color)
        .map_err(|e| NodeError::invalid_input(e).with_code("overlay-not-renderable"))?;
    let text_only = rendered
        .omitted
        .iter()
        .all(|o| o.contains("text is not rendered"));
    if !rendered.omitted.is_empty() && !(omit_text && text_only) {
        return Err(NodeError::invalid_input(format!(
            "not everything can be rendered into the image: {}",
            rendered.omitted.join("; ")
        ))
        .with_code("overlay-not-renderable"));
    }
    let omitted = Value::list(
        core_types::STRING.into(),
        rendered
            .omitted
            .iter()
            .map(|o| Value::from(o.as_str()))
            .collect(),
    )
    .map_err(|e| NodeError::internal(e.to_string()))?;
    ctx.set_output("image", rendered.image)?;
    ctx.set_output("omitted", omitted)
}

fn variant(id: &'static str, name: &str, description: &str) -> EnumVariant {
    EnumVariant::new(VariantId::from_static(id), name).with_description(description)
}

fn opacity(default: f64) -> InputDefinition {
    InputDefinition::new(PortId::from_static("opacity"), "Opacity", core_types::FLOAT)
        .with_description("0 (invisible) to 1 (opaque).")
        .with_default(Literal::Float(default))
}

fn range_inputs(definition: NodeDefinition) -> NodeDefinition {
    definition
        .with_input(
            InputDefinition::new(
                PortId::from_static("auto_range"),
                "Automatic range",
                core_types::BOOL,
            )
            .with_description(
                "Colours over the field's own finite minimum and maximum; off uses Min and Max.",
            )
            .with_default(Literal::Bool(true)),
        )
        .with_input(
            InputDefinition::new(PortId::from_static("min"), "Min", core_types::FLOAT)
                .with_description("The value given the first colour (values below take it too).")
                .with_default(Literal::Float(0.0)),
        )
        .with_input(
            InputDefinition::new(PortId::from_static("max"), "Max", core_types::FLOAT)
                .with_description("The value given the last colour (values above take it too).")
                .with_default(Literal::Float(1.0)),
        )
}

fn interpolation(default: &str) -> InputDefinition {
    InputDefinition::new(
        PortId::from_static("interpolation"),
        "Interpolation",
        INTERPOLATION,
    )
    .with_description(
        "How the raster is sampled when shown larger or smaller. Bilinear only for fields: \
             a mask or label image is always shown nearest, so no class is invented.",
    )
    .with_default(Literal::String(default.into()))
}

fn drawing_out(definition: NodeDefinition) -> NodeDefinition {
    definition.with_output(OutputDefinition::new(
        PortId::from_static("drawing"),
        "Drawing",
        DRAWING,
    ))
}

fn generic_value(definition: NodeDefinition) -> NodeDefinition {
    definition
        .with_type_param(
            TypeParameter::new(T, "Value").with_description("The type of the value drawn."),
        )
        .with_input(InputDefinition::new(
            PortId::from_static("value"),
            "Value",
            Type::var(T),
        ))
}

pub(crate) fn register(r: &mut Registrar) {
    r.register_type(TypeDefinition::new(
        COLOR_MAP,
        "Colour Map",
        "How the values of a raster become colours: one colour, a palette of classes or a \
         gradient over a value range. Made with Create Color Map.",
    ));
    r.register_type(TypeDefinition::new(
        RASTER,
        "Raster Overlay",
        "An image of values (a mask, class labels, a scalar field) drawn over images of its \
         frame through a colour map. Its values stay what they are; held by a drawing.",
    ));
    r.register_type(TypeDefinition::enumeration(
        MAP_KIND,
        "Colour Map Kind",
        "Which colour map to make.",
        vec![
            variant(
                "single",
                "Single colour",
                "Non-zero values in one colour (a binary mask).",
            ),
            variant(
                "palette",
                "Palette",
                "Each class value in its own colour (labels).",
            ),
            variant(
                "labels",
                "Labels",
                "Every positive value in its own colour (instance labels, any number); 0 and \
                 negative values transparent.",
            ),
            variant("gray", "Gray", "Black to white over the value range."),
            variant(
                "heat",
                "Heat",
                "Sequential: dark purple through red and orange to pale yellow.",
            ),
            variant(
                "diverging",
                "Diverging",
                "Blue below the middle of the range, white at it, red above.",
            ),
            variant(
                "two_colors",
                "Two colours",
                "From the Low colour to the Colour over the range.",
            ),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        RASTER_KIND,
        "Raster Kind",
        "What the values of a raster are.",
        vec![
            variant("mask", "Mask", "Non-zero is inside."),
            variant("categories", "Categories", "Each value is a class."),
            variant(
                "labels",
                "Labels",
                "Each positive value is one region of one result (0 background, negative \
                 ignored); not an identity across runs.",
            ),
            variant(
                "field",
                "Field",
                "A continuous quantity (anomaly, confidence, distance).",
            ),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        KEEP,
        "Overlay Kind",
        "Which part of a drawing to keep.",
        vec![
            variant("shapes", "Shapes", "Vector shapes only."),
            variant("rasters", "Rasters", "Raster overlays only."),
        ],
    ));
    r.register_overlay(OverlayDefinition::new(RASTER, |value| {
        let Value::Custom(custom) = value else {
            return Err("not a raster overlay".into());
        };
        let raster = custom
            .as_any()
            .downcast_ref::<RasterValue>()
            .ok_or("not a raster overlay")?;
        let mut overlay = Overlay::new(raster.frame.clone());
        overlay.rasters.push(raster.raster.clone());
        Ok(overlay)
    }));

    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.color_map.make"),
            "Create Color Map",
        )
        .with_description(
            "A colour map for Draw Raster: one colour, a palette of classes \
                 (`1 #e41a1c scratch; 2 #377eb8 dent`) or a gradient.",
        )
        .with_category(CATEGORY)
        .with_input(
            InputDefinition::new(PortId::from_static("kind"), "Kind", MAP_KIND)
                .with_default(Literal::String("heat".into())),
        )
        .with_input(
            InputDefinition::new(PortId::from_static("color"), "Colour", core_types::STRING)
                .with_description("The single colour, or the high end of two colours.")
                .with_default(Literal::String("#ff0000".into())),
        )
        .with_input(
            InputDefinition::new(PortId::from_static("low"), "Low colour", core_types::STRING)
                .with_description("The low end of two colours.")
                .with_default(Literal::String("#00000000".into())),
        )
        .with_input(
            InputDefinition::new(
                PortId::from_static("classes"),
                "Classes",
                core_types::STRING,
            )
            .with_description("For a palette: `value colour name` per class, separated by `;`.")
            .with_default(Literal::String(String::new())),
        )
        .with_input(
            InputDefinition::new(
                PortId::from_static("other"),
                "Other classes",
                core_types::STRING,
            )
            .with_description("Colour of values not listed; empty leaves them transparent.")
            .with_default(Literal::String(String::new())),
        )
        .with_output(OutputDefinition::new(
            PortId::from_static("color_map"),
            "Colour map",
            COLOR_MAP,
        )),
        stateless(make_color_map),
    );
    r.register_node(
        drawing_out(
            NodeDefinition::new(NodeTypeId::from_static("std.draw.mask"), "Draw Mask")
                .with_description(
                    "Draws a binary mask (non-zero inside) in one translucent colour over images \
                     of its frame. The mask is placed by its own pixel mapping, so a mask at \
                     another resolution or of a crop lines up.",
                )
                .with_category(CATEGORY)
                .with_input(InputDefinition::new(
                    PortId::from_static("mask"),
                    "Mask",
                    core_types::IMAGE,
                ))
                .with_input(
                    InputDefinition::new(
                        PortId::from_static("color"),
                        "Colour",
                        core_types::STRING,
                    )
                    .with_default(Literal::String("#ff0000".into())),
                )
                .with_input(opacity(0.5)),
        ),
        stateless(draw_mask),
    );
    r.register_node(
        drawing_out(range_inputs(
            NodeDefinition::new(NodeTypeId::from_static("std.draw.heatmap"), "Draw Heatmap")
                .with_description(
                    "Draws a scalar field (8-bit or float; NaN is no value, drawn transparent) \
                     through a gradient over a value range. The values stay readable at the \
                     pointer.",
                )
                .with_category(CATEGORY)
                .with_input(InputDefinition::new(
                    PortId::from_static("field"),
                    "Field",
                    core_types::IMAGE,
                ))
                .with_input(
                    InputDefinition::new(PortId::from_static("map"), "Map", MAP_KIND)
                        .with_description("heat, gray or diverging.")
                        .with_default(Literal::String("heat".into())),
                )
                .with_input(opacity(0.6))
                .with_input(interpolation("bilinear")),
        )),
        stateless(draw_heatmap),
    );
    r.register_node(
        drawing_out(
            NodeDefinition::new(NodeTypeId::from_static("std.draw.labels"), "Draw Labels")
                .with_description(
                    "Draws a label image (connected components, instance segmentation: 0 \
                     background, each positive value one region, negative ignored) with a \
                     distinct colour per label. The labels stay readable at the pointer and are \
                     never interpolated; the image is placed by its own pixel mapping.",
                )
                .with_category(CATEGORY)
                .with_input(InputDefinition::new(
                    PortId::from_static("labels"),
                    "Labels",
                    core_types::IMAGE,
                ))
                .with_input(opacity(0.5)),
        ),
        stateless(draw_labels),
    );
    r.register_node(
        drawing_out(range_inputs(
            NodeDefinition::new(NodeTypeId::from_static("std.draw.raster"), "Draw Raster")
                .with_description(
                    "Draws an image of values through a colour map made with Create Color Map: \
                     a mask, class labels (never interpolated) or a field.",
                )
                .with_category(CATEGORY)
                .with_input(InputDefinition::new(
                    PortId::from_static("image"),
                    "Values",
                    core_types::IMAGE,
                ))
                .with_input(
                    InputDefinition::new(PortId::from_static("kind"), "Kind", RASTER_KIND)
                        .with_default(Literal::String("categories".into())),
                )
                .with_input(InputDefinition::new(
                    PortId::from_static("color_map"),
                    "Colour map",
                    COLOR_MAP,
                ))
                .with_input(opacity(0.6))
                .with_input(interpolation("nearest")),
        )),
        stateless(draw_raster),
    );
    r.register_node(
        drawing_out(
            generic_value(
                NodeDefinition::new(
                    NodeTypeId::from_static("std.draw.opacity"),
                    "Set Overlay Opacity",
                )
                .with_description(
                    "Sets the opacity of a drawing's rasters and fills. Draw sets the \
                         other style properties (colour, label, line, fill).",
                )
                .with_category(CATEGORY),
            )
            .with_input(opacity(0.5)),
        ),
        stateless(set_opacity),
    );
    let number = |id: &'static str, name: &str, default: f64, description: &str| {
        InputDefinition::new(PortId::from_static(id), name, core_types::FLOAT)
            .with_description(description)
            .with_default(Literal::Float(default))
    };
    let text = |id: &'static str, name: &str, description: &str| {
        InputDefinition::new(PortId::from_static(id), name, core_types::STRING)
            .with_description(description)
            .with_default(Literal::String(String::new()))
    };
    r.register_node(
        drawing_out(
            generic_value(
                NodeDefinition::new(
                    NodeTypeId::from_static("std.draw.transform"),
                    "Transform Overlay",
                )
                .with_description(
                    "Moves a drawing from one frame into another by a similarity (shift, \
                         rotation, scale): shapes and rasters alike. A raster keeps its \
                         pixels; only its mapping changes.",
                )
                .with_category(CATEGORY),
            )
            .with_input(text("from", "From frame", "The frame the drawing is in."))
            .with_input(text("to", "To frame", "The frame it is drawn in."))
            .with_input(number(
                "x",
                "X",
                0.0,
                "Where the origin of From lies in To.",
            ))
            .with_input(number(
                "y",
                "Y",
                0.0,
                "Where the origin of From lies in To.",
            ))
            .with_input(number(
                "angle",
                "Angle (°)",
                0.0,
                "Rotation of From in To, degrees.",
            ))
            .with_input(number(
                "scale",
                "Scale",
                1.0,
                "Units of To per unit of From.",
            )),
        ),
        stateless(transform),
    );
    r.register_node(
        drawing_out(
            generic_value(
                NodeDefinition::new(
                    NodeTypeId::from_static("std.draw.filter"),
                    "Filter Overlays",
                )
                .with_description("Keeps only the shapes or only the rasters of a drawing.")
                .with_category(CATEGORY),
            )
            .with_input(
                InputDefinition::new(PortId::from_static("keep"), "Keep", KEEP)
                    .with_default(Literal::String("shapes".into())),
            ),
        ),
        stateless(filter),
    );
    r.register_node(
        generic_value(
            NodeDefinition::new(
                NodeTypeId::from_static("std.draw.render"),
                "Render Overlays into Image",
            )
            .with_description(
                "Draws a value's overlays (shapes and rasters) into a new RGB image of the same \
                 size and pixel mapping: explicit and deterministic, the input image is not \
                 changed. Text cannot be rendered: it fails with `overlay-not-renderable` \
                 unless Omit text is on, and an overlay of another frame or acquisition always \
                 fails.",
            )
            .with_category(CATEGORY)
            .with_input(InputDefinition::new(
                PortId::from_static("image"),
                "Image",
                core_types::IMAGE,
            )),
        )
        .with_input(
            InputDefinition::new(PortId::from_static("color"), "Colour", core_types::STRING)
                .with_description("For shapes whose drawing gives no colour.")
                .with_default(Literal::String("#00ff00".into())),
        )
        .with_input(
            InputDefinition::new(
                PortId::from_static("omit_text"),
                "Omit text",
                core_types::BOOL,
            )
            .with_description(
                "Renders without labels instead of failing; they are listed in Omitted.",
            )
            .with_default(Literal::Bool(false)),
        )
        .with_output(OutputDefinition::new(
            PortId::from_static("image"),
            "Image",
            core_types::IMAGE,
        ))
        .with_output(OutputDefinition::new(
            PortId::from_static("omitted"),
            "Omitted",
            Type::list(core_types::STRING.into()),
        )),
        stateless(render),
    );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::test_support::{output, run_node, run_node_typed};

    fn registry() -> ov_core::Registry {
        let mut registry = ov_core::Registry::with_core().unwrap();
        registry.load(&crate::StdExtension).unwrap();
        registry
    }

    fn gray(w: u32, h: u32, data: Vec<u8>) -> Image {
        Image::from_vec(w, h, PixelFormat::Gray8, data).unwrap()
    }

    fn variant_value(ty: TypeId, id: &'static str) -> Value {
        Value::enumeration(ty, VariantId::from_static(id))
    }

    #[test]
    fn a_mask_is_drawn_as_a_raster_overlay_that_keeps_its_values() {
        let mask = gray(2, 2, vec![0, 255, 0, 255]);
        let out = run_node("std.draw.mask", &[("mask", Value::Image(mask.clone()))]).unwrap();
        let overlays = registry().overlays_of(&output(&out, "drawing")).unwrap();
        assert_eq!(overlays.len(), 1);
        let raster = &overlays[0].rasters[0];
        assert_eq!(raster.kind, RasterKind::Mask);
        assert_eq!(raster.opacity, 0.5);
        assert!(raster.image.as_ref().unwrap().shares_buffer_with(&mask));
        // A float image is not a mask.
        let field =
            Image::from_vec(1, 1, PixelFormat::Gray32F, 1.0f32.to_le_bytes().to_vec()).unwrap();
        let error = run_node("std.draw.mask", &[("mask", Value::Image(field))]).unwrap_err();
        assert_eq!(error.code.as_deref(), Some("invalid-raster-overlay"));
    }

    #[test]
    fn a_palette_is_parsed_and_used_for_categories() {
        let entries = parse_classes("1 #ff0000 scratch; 2 blue").unwrap();
        assert_eq!(entries[1].name, "class 2");
        assert!(parse_classes("1 #ff0000; 1 blue").is_err());
        assert!(parse_classes("300 red").is_err());
        let map = run_node(
            "std.color_map.make",
            &[
                ("kind", variant_value(MAP_KIND, "palette")),
                ("classes", Value::from("1 #ff0000 scratch; 2 #0000ff dent")),
            ],
        )
        .unwrap();
        let labels = gray(3, 1, vec![0, 1, 2]);
        let out = run_node(
            "std.draw.raster",
            &[
                ("image", Value::Image(labels)),
                ("color_map", output(&map, "color_map")),
                ("opacity", Value::Float(1.0)),
            ],
        )
        .unwrap();
        let overlays = registry().overlays_of(&output(&out, "drawing")).unwrap();
        let colored = overlays[0].rasters[0].colorize().unwrap();
        assert_eq!(
            colored.data(),
            &[0, 0, 0, 0, 255, 0, 0, 255, 0, 0, 255, 255]
        );
        // Categories are never interpolated.
        let error = run_node(
            "std.draw.raster",
            &[
                ("image", Value::Image(gray(1, 1, vec![1]))),
                ("color_map", output(&map, "color_map")),
                ("interpolation", variant_value(INTERPOLATION, "bilinear")),
            ],
        )
        .unwrap_err();
        assert!(error.message.contains("never interpolated"));
    }

    #[test]
    fn opacity_transform_and_filter_act_on_drawings() {
        let mask = gray(2, 2, vec![0, 255, 0, 255]);
        let drawn = run_node("std.draw.mask", &[("mask", Value::Image(mask))]).unwrap();
        let drawn = output(&drawn, "drawing");
        let t: (&str, Type) = ("drawing", DRAWING.into());
        let faint = run_node_typed(
            "std.draw.opacity",
            &[("value", drawn.clone()), ("opacity", Value::Float(0.2))],
            std::slice::from_ref(&t),
        )
        .unwrap();
        let overlays = registry().overlays_of(&output(&faint, "drawing")).unwrap();
        assert_eq!(overlays[0].rasters[0].opacity, 0.2);
        let moved = run_node_typed(
            "std.draw.transform",
            &[
                ("value", drawn.clone()),
                ("from", Value::from("image")),
                ("to", Value::from("part")),
                ("x", Value::Float(10.0)),
                ("scale", Value::Float(2.0)),
            ],
            std::slice::from_ref(&t),
        )
        .unwrap();
        let overlays = registry().overlays_of(&output(&moved, "drawing")).unwrap();
        assert_eq!(overlays[0].frame, "part");
        let to_frame = overlays[0].rasters[0].to_frame;
        assert_eq!(to_frame.apply(1.0, 1.0), (12.0, 2.0));
        let shapes_only = run_node_typed(
            "std.draw.filter",
            &[("value", drawn), ("keep", variant_value(KEEP, "shapes"))],
            &[t],
        )
        .unwrap();
        assert!(
            registry()
                .overlays_of(&output(&shapes_only, "drawing"))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn render_draws_into_a_new_image_and_refuses_text_unless_told() {
        let image = gray(4, 4, vec![10; 16]);
        let mask =
            gray(4, 4, (0..16).map(|i| if i == 5 { 1 } else { 0 }).collect()).derived_from(&image);
        let drawn = run_node(
            "std.draw.mask",
            &[("mask", Value::Image(mask)), ("opacity", Value::Float(1.0))],
        )
        .unwrap();
        let t: (&str, Type) = ("image", core_types::IMAGE.into());
        let out = run_node_typed(
            "std.draw.render",
            &[
                ("image", Value::Image(image.clone())),
                ("value", output(&drawn, "drawing")),
            ],
            std::slice::from_ref(&t),
        )
        .unwrap();
        let Value::Image(rendered) = output(&out, "image") else {
            panic!()
        };
        assert_eq!(rendered.format(), PixelFormat::Rgb8);
        assert_eq!(&rendered.row(1)[3..6], &[255, 0, 0]);
        assert_eq!(&rendered.row(0)[0..3], &[10, 10, 10]);
        // A label cannot be rendered headlessly.
        let labelled = run_node_typed(
            "std.draw",
            &[
                ("value", output(&drawn, "drawing")),
                ("label", Value::from("defect")),
            ],
            &[("drawing", DRAWING.into())],
        )
        .map(|out| output(&out, "drawing"))
        .unwrap();
        let error = run_node_typed(
            "std.draw.render",
            &[
                ("image", Value::Image(image.clone())),
                ("value", labelled.clone()),
            ],
            std::slice::from_ref(&t),
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("overlay-not-renderable"));
        let out = run_node_typed(
            "std.draw.render",
            &[
                ("image", Value::Image(image)),
                ("value", labelled),
                ("omit_text", Value::Bool(true)),
            ],
            &[t],
        )
        .unwrap();
        assert_eq!(output(&out, "omitted").as_list().unwrap().items().len(), 1);
    }

    #[test]
    fn a_label_image_is_drawn_with_a_colour_per_label() {
        let mut data = Vec::new();
        for v in [0i32, 1, 2, 300, -1, 1] {
            data.extend_from_slice(&v.to_le_bytes());
        }
        let labels = Image::from_vec(3, 2, PixelFormat::Gray32S, data).unwrap();
        let mut raster = RasterOverlay::new(labels, RasterKind::Labels, ColorMap::Labels);
        raster.opacity = 1.0;
        assert_eq!(raster.problem(), None);
        let colours = raster.colorize().unwrap();
        let at = |i: usize| <[u8; 4]>::try_from(&colours.data()[i * 4..i * 4 + 4]).unwrap();
        assert_eq!(at(0)[3], 0, "background transparent");
        assert_eq!(at(4)[3], 0, "ignored transparent");
        assert_eq!(at(1), at(5), "the same label, the same colour");
        assert_ne!(at(1), at(2));
        assert_ne!(at(2), at(3));
        assert_eq!(at(3), ColorMap::label_color(300));
        // Labels are never interpolated; categories stay 8-bit.
        raster.interpolation = RasterInterpolation::Bilinear;
        assert!(raster.problem().is_some());
        let wide = Image::from_vec(1, 1, PixelFormat::Gray32S, vec![0; 4]).unwrap();
        assert!(
            RasterOverlay::new(wide, RasterKind::Categories, ColorMap::Labels)
                .problem()
                .is_some()
        );
    }
}
