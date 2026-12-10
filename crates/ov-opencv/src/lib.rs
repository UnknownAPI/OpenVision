//! OpenCV-backed nodes for OpenVision.
//!
//! An ordinary extension: it depends on `ov-core` only (and, with the
//! `native` feature, on the `opencv` crate) and registers its nodes through
//! the same [`Extension`] contract as the standard library. The engine knows
//! nothing about OpenCV.
//!
//! Without the `native` feature the extension registers no nodes, and its
//! manifest and [`backend`] say so: a workflow that uses an OpenCV node then
//! reports the node type as unknown and is kept unchanged. See
//! `docs/opencv.md` for building with OpenCV and `docs/adr/0034-opencv-integration.md`
//! for the decision.

#[cfg(feature = "native")]
mod native;

use ov_core::{
    Extension, ExtensionId, ExtensionManifest, Registrar, RegistryError, SDK_VERSION, Version,
};

/// The id of this extension.
pub const EXTENSION_ID: &str = "openvision.opencv";

/// The OpenCV library this build calls, e.g. `"4.14.0"`, or `None` when it
/// was built without the `native` feature.
pub fn backend() -> Option<String> {
    #[cfg(feature = "native")]
    {
        Some(native::version())
    }
    #[cfg(not(feature = "native"))]
    {
        None
    }
}

/// OpenCV's operations as OpenVision nodes.
pub struct OpenCvExtension;

impl Extension for OpenCvExtension {
    fn manifest(&self) -> ExtensionManifest {
        let backend = match backend() {
            Some(version) => format!("Calls OpenCV {version}."),
            None => "Built without OpenCV: registers no nodes. Build with the `opencv` feature \
                     (docs/opencv.md) to use them."
                .to_string(),
        };
        ExtensionManifest {
            id: ExtensionId::from_static(EXTENSION_ID),
            name: "OpenCV".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: format!(
                "Image-processing and analysis nodes backed by the OpenCV library (Apache-2.0). \
                 {backend}"
            ),
        }
    }

    fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
        #[cfg(feature = "native")]
        native::register(registrar);
        #[cfg(not(feature = "native"))]
        let _ = registrar;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use ov_core::Registry;

    #[test]
    fn the_extension_loads_and_says_which_backend_it_calls() {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&OpenCvExtension).unwrap();
        let manifest = OpenCvExtension.manifest();
        assert_eq!(manifest.id.as_str(), EXTENSION_ID);
        match backend() {
            Some(version) => {
                assert!(version.starts_with("4."), "{version}");
                assert!(manifest.description.contains(&version));
            }
            None => assert!(manifest.description.contains("registers no nodes")),
        }
    }

    /// Every supported entry of the coverage inventory is a registered node
    /// of this extension and every registered node is in the inventory, for
    /// the OpenCV version linked.
    #[test]
    fn the_inventory_matches_the_registered_nodes() {
        use std::collections::BTreeSet;
        let inventory: ov_core::serde_json::Value =
            ov_core::serde_json::from_str(include_str!("../coverage.json")).unwrap();
        assert_eq!(inventory["format"], "openvision.opencv-coverage");
        let statuses = [
            "supported",
            "generated",
            "custom adapter",
            "partial",
            "planned",
            "platform-specific",
            "unavailable",
            "excluded",
        ];
        let mut supported = BTreeSet::new();
        for entry in inventory["operations"].as_array().unwrap() {
            let status = entry["status"].as_str().unwrap();
            assert!(statuses.contains(&status), "{entry}");
            if status == "supported" || status == "generated" {
                supported.insert(entry["node"].as_str().unwrap().to_owned());
            }
        }
        let mut registry = Registry::with_core().unwrap();
        registry.load(&OpenCvExtension).unwrap();
        let registered: BTreeSet<String> = registry
            .nodes()
            .map(|node| node.definition.id.to_string())
            .filter(|id| id.starts_with("opencv."))
            .collect();
        match backend() {
            Some(version) => {
                assert_eq!(inventory["opencv"].as_str(), Some(version.as_str()));
                assert_eq!(registered, supported);
            }
            None => assert!(registered.is_empty()),
        }
    }
}
