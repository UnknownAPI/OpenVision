//! The OpenVision standard node library.
//!
//! A regular extension: it depends only on `ov-core` and registers its nodes
//! through the same [`Extension`] contract available to third parties.

pub mod caliper;
mod collections;
mod control;
pub mod drawing;
pub mod features;
pub mod fitting;
pub mod fixtures;
pub mod frames;
mod functions;
pub mod geometry;
mod image;
pub mod pattern;
pub mod shape_match;
pub use image::{read_image, read_image_with};
mod logic;
mod math;
pub mod measure;
mod overlays;
#[cfg(test)]
mod ownership_tests;
pub mod projective;
pub mod quantities;
pub mod raster_overlays;
pub mod regions;
pub mod resample;
pub mod segmentation;

use ov_core::{
    Extension, ExtensionId, ExtensionManifest, Registrar, RegistryError, SDK_VERSION, Version,
};

pub struct StdExtension;

impl Extension for StdExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("openvision.std"),
            name: "OpenVision Standard Library".into(),
            version: Version::new(0, 3, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description:
                "Arithmetic, logic, collections, quantities and units, planar geometry and basic \
                 image-processing nodes."
                    .into(),
        }
    }

    fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
        math::register(registrar);
        logic::register(registrar);
        image::register(registrar);
        resample::register(registrar);
        collections::register(registrar);
        control::register(registrar);
        functions::register(registrar);
        quantities::register(registrar)?;
        geometry::register(registrar)?;
        frames::register(registrar)?;
        projective::register(registrar)?;
        fixtures::register(registrar)?;
        regions::register(registrar)?;
        measure::register(registrar)?;
        overlays::register(registrar);
        drawing::register(registrar);
        raster_overlays::register(registrar);
        segmentation::register(registrar)?;
        features::register(registrar)?;
        pattern::register(registrar)?;
        shape_match::register(registrar)?;
        caliper::register(registrar)?;
        fitting::register(registrar)?;
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::path::Path;

    use ov_core::{
        CancellationToken, ExecContext, NodeError, NodeTypeId, PortId, Registry, Type, Value,
    };

    use crate::StdExtension;

    /// Executes one registered node in isolation and returns its outputs.
    /// Inputs that are not given take the definition's default, as they do
    /// in a workflow.
    pub fn run_node(
        node_type: &'static str,
        inputs: &[(&'static str, Value)],
    ) -> Result<Vec<(PortId, Value)>, NodeError> {
        run_node_typed(node_type, inputs, &[])
    }

    /// Like [`run_node`], with relative paths resolved against `base`.
    pub fn run_node_in(
        node_type: &'static str,
        inputs: &[(&'static str, Value)],
        base: &Path,
    ) -> Result<Vec<(PortId, Value)>, NodeError> {
        run_node_with(node_type, inputs, &[], base, &CancellationToken::new())
    }

    /// Like [`run_node`], for a generic node whose output types the engine
    /// would have resolved.
    pub fn run_node_typed(
        node_type: &'static str,
        inputs: &[(&'static str, Value)],
        output_types: &[(&'static str, Type)],
    ) -> Result<Vec<(PortId, Value)>, NodeError> {
        run_node_with(
            node_type,
            inputs,
            output_types,
            Path::new("."),
            &CancellationToken::new(),
        )
    }

    /// Like [`run_node`], with the run already cancelled.
    pub fn run_node_cancelled(
        node_type: &'static str,
        inputs: &[(&'static str, Value)],
    ) -> Result<Vec<(PortId, Value)>, NodeError> {
        let cancel = CancellationToken::new();
        cancel.cancel();
        run_node_with(node_type, inputs, &[], Path::new("."), &cancel)
    }

    fn run_node_with(
        node_type: &'static str,
        inputs: &[(&'static str, Value)],
        output_types: &[(&'static str, Type)],
        base: &Path,
        cancel: &CancellationToken,
    ) -> Result<Vec<(PortId, Value)>, NodeError> {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&StdExtension).unwrap();
        let registered = registry.node(&NodeTypeId::from_static(node_type)).unwrap();
        let mut node = registered.factory.create()?;
        let mut values: Vec<(PortId, Value)> = inputs
            .iter()
            .map(|(port, value)| (PortId::from_static(port), value.clone()))
            .collect();
        for input in &registered.definition.inputs {
            if values.iter().any(|(port, _)| port == &input.id) {
                continue;
            }
            if let Some(default) = &input.default {
                let value = registry.value_from_literal(default, &input.ty).unwrap();
                values.push((input.id.clone(), value));
            }
        }
        let mut types: Vec<(PortId, Type)> = registered
            .definition
            .outputs
            .iter()
            .filter(|output| output.ty.is_concrete())
            .map(|output| (output.id.clone(), output.ty.clone()))
            .collect();
        types.extend(
            output_types
                .iter()
                .map(|(port, ty)| (PortId::from_static(port), ty.clone())),
        );
        let mut outputs = Vec::new();
        let overlays = registry.overlay_resolver();
        let mut ctx = ExecContext::new(&values, &mut outputs, cancel, base)
            .with_output_types(&types)
            .with_overlays(&overlays);
        node.execute(&mut ctx)?;
        Ok(outputs)
    }

    pub fn output(outputs: &[(PortId, Value)], port: &str) -> Value {
        outputs
            .iter()
            .find(|(id, _)| id.as_str() == port)
            .map(|(_, value)| value.clone())
            .unwrap()
    }
}
