//! Example third-party extension.
//!
//! Depends only on `ov-core` (the public SDK). Nothing in the engine, the
//! standard library or the CLI's command logic knows about the node defined
//! here; the host application merely loads the extension into its registry.

use ov_core::{
    ExecContext, Extension, ExtensionId, ExtensionManifest, Image, InputDefinition, NodeDefinition,
    NodeError, NodeTypeId, OutputDefinition, PixelFormat, PortId, Registrar, RegistryError,
    SDK_VERSION, Version, core_types, stateless,
};

pub struct ExampleExtension;

impl Extension for ExampleExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("example.imaging"),
            name: "Example Imaging Extension".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: "Demonstrates contributing a node through the public SDK.".into(),
        }
    }

    fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
        let image = PortId::from_static("image");
        registrar.register_node(
            NodeDefinition::new(NodeTypeId::from_static("example.image.invert"), "Invert")
                .with_description("Inverts every colour channel (255 − value). Alpha is preserved.")
                .with_category("Image/Example")
                .with_input(InputDefinition::new(
                    image.clone(),
                    "Image",
                    core_types::IMAGE,
                ))
                .with_output(OutputDefinition::new(image, "Image", core_types::IMAGE)),
            stateless(invert),
        );
        Ok(())
    }
}

fn invert(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let input: Image = ctx.input("image")?;
    let channels = input.format().bytes_per_pixel();
    let has_alpha = input.format() == PixelFormat::Rgba8;
    let mut data = Vec::with_capacity(input.pixel_count() * channels);
    for row in input.rows() {
        for pixel in row.chunks_exact(channels) {
            for (channel, &value) in pixel.iter().enumerate() {
                let is_alpha = has_alpha && channel == channels - 1;
                data.push(if is_alpha { value } else { 255 - value });
            }
        }
    }
    let output = Image::from_vec(input.width(), input.height(), input.format(), data)
        .map_err(|e| NodeError::internal(e.to_string()))?;
    ctx.set_output("image", output)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use ov_core::{CancellationToken, Registry, Value};

    use super::*;

    fn run(input: Image) -> Image {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&ExampleExtension).unwrap();
        let registered = registry
            .node(&NodeTypeId::from_static("example.image.invert"))
            .unwrap();
        let mut node = registered.factory.create().unwrap();
        let inputs = vec![(PortId::from_static("image"), Value::Image(input))];
        let mut outputs = Vec::new();
        let cancel = CancellationToken::new();
        let mut ctx = ExecContext::new(&inputs, &mut outputs, &cancel, Path::new("."));
        node.execute(&mut ctx).unwrap();
        match outputs.pop() {
            Some((_, Value::Image(image))) => image,
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn inverts_gray() {
        let input = Image::from_vec(3, 1, PixelFormat::Gray8, vec![0, 100, 255]).unwrap();
        assert_eq!(run(input).data(), &[255, 155, 0]);
    }

    #[test]
    fn preserves_alpha() {
        let input = Image::from_vec(1, 1, PixelFormat::Rgba8, vec![10, 20, 30, 40]).unwrap();
        assert_eq!(run(input).data(), &[245, 235, 225, 40]);
    }
}
