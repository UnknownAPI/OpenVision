//! The OpenVision standard node library.
//!
//! A regular extension: it depends only on `ov-core` and registers its nodes
//! through the same [`Extension`] contract available to third parties.

mod image;
mod logic;
mod math;

use ov_core::{
    Extension, ExtensionId, ExtensionManifest, Registrar, RegistryError, SDK_VERSION, Version,
};

pub struct StdExtension;

impl Extension for StdExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("openvision.std"),
            name: "OpenVision Standard Library".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: "Arithmetic, logic and basic image-processing nodes.".into(),
        }
    }

    fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
        math::register(registrar);
        logic::register(registrar);
        image::register(registrar);
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::path::Path;

    use ov_core::{CancellationToken, ExecContext, NodeError, NodeTypeId, PortId, Registry, Value};

    use crate::StdExtension;

    /// Executes one registered node in isolation and returns its outputs.
    pub fn run_node(
        node_type: &'static str,
        inputs: &[(&'static str, Value)],
    ) -> Result<Vec<(PortId, Value)>, NodeError> {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&StdExtension).unwrap();
        let registered = registry.node(&NodeTypeId::from_static(node_type)).unwrap();
        let mut node = registered.factory.create()?;
        let inputs: Vec<(PortId, Value)> = inputs
            .iter()
            .map(|(port, value)| (PortId::from_static(port), value.clone()))
            .collect();
        let mut outputs = Vec::new();
        let cancel = CancellationToken::new();
        let mut ctx = ExecContext::new(&inputs, &mut outputs, &cancel, Path::new("."));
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
