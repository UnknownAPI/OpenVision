//! What a node prepares once (SDK 0.15): `example.image.tone` turns a gamma
//! into a table of 256 values. The table is kept by what it was made from, so
//! the thousandth image of a line does not compute it again, and a run with
//! another gamma does. Nothing else of the node is kept, and its result is the
//! same with and without.

use std::sync::atomic::{AtomicU64, Ordering};

use ov_core::identity::KeyBuilder;
use ov_core::memo::Memo;
use ov_core::{
    ExecContext, Image, InputDefinition, Literal, NodeDefinition, NodeError, NodeTypeId,
    OutputDefinition, PixelFormat, PortId, Registrar, core_types, stateless,
};

static TABLES: Memo<[u8; 256]> = Memo::new(8);
static MADE: AtomicU64 = AtomicU64::new(0);

/// How many tables were computed so far.
pub fn tables_made() -> u64 {
    MADE.load(Ordering::Relaxed)
}

fn table(gamma: f64) -> [u8; 256] {
    MADE.fetch_add(1, Ordering::Relaxed);
    std::array::from_fn(|v| ((v as f64 / 255.0).powf(gamma) * 255.0).round() as u8)
}

fn tone(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    let gamma: f64 = ctx.input("gamma")?;
    if image.format() != PixelFormat::Gray8 {
        let message = format!(
            "the tone curve needs an 8-bit gray image, not {}",
            image.format()
        );
        return Err(NodeError::invalid_input(message).with_code("unsupported-format"));
    }
    if !(gamma.is_finite() && (0.1..=10.0).contains(&gamma)) {
        let message = format!("gamma must be between 0.1 and 10, not {gamma}");
        return Err(NodeError::invalid_input(message).with_code("value-out-of-range"));
    }
    // The key holds everything the table depends on, the gamma bit by bit.
    let key = KeyBuilder::new("example.image.tone 1")
        .number(gamma.to_bits())
        .finish();
    let table = TABLES.get_or(key, || Ok::<_, NodeError>(table(gamma)))?;
    let data = (image.rows().flatten())
        .map(|v| table[usize::from(*v)])
        .collect();
    let output = Image::from_vec(image.width(), image.height(), PixelFormat::Gray8, data)
        .map_err(|e| NodeError::internal(e.to_string()))?
        .derived_from(&image);
    ctx.set_output("image", output)
}

pub(crate) fn register(r: &mut Registrar) {
    let image = || PortId::from_static("image");
    let node = NodeTypeId::from_static("example.image.tone");
    r.register_node(
        NodeDefinition::new(node.clone(), "Tone Curve")
            .with_description(
                "Brightens or darkens the middle tones of an 8-bit gray image: \
                 255 · (value / 255)^gamma.",
            )
            .with_category("Image/Example")
            .with_input(InputDefinition::new(image(), "Image", core_types::IMAGE))
            .with_input(
                InputDefinition::new(PortId::from_static("gamma"), "Gamma", core_types::FLOAT)
                    .with_default(Literal::Float(1.0))
                    .with_range(Some(0.1), Some(10.0))
                    .with_description("Below 1 brighter, above 1 darker."),
            )
            .with_output(OutputDefinition::new(image(), "Image", core_types::IMAGE)),
        stateless(tone),
    );
    r.register_reduced_preview(
        node,
        std::sync::Arc::new(ov_core::preview::ScaledInputs::default()),
    );
}
