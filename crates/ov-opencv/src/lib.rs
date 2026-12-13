//! OpenCV-backed nodes for OpenVision.
//!
//! An ordinary extension: it depends on `ov-core` only (and, with the
//! `native` feature, on the `opencv` crate) and registers its nodes through
//! the same [`Extension`] contract as the standard library. The engine knows
//! nothing about OpenCV.
//!
//! Without the `native` feature the extension registers no nodes. It always
//! declares the capability `opencv` (available or not, with the node types
//! it brings), so a workflow that uses an OpenCV node in a build without it
//! is reported with `capability-unavailable` and kept unchanged. See
//! `docs/opencv.md` for building with OpenCV and `docs/adr/0034-opencv-integration.md`
//! for the decision.

#[cfg(feature = "native")]
mod adapter;
#[cfg(feature = "native")]
mod arrays;
#[cfg(feature = "native")]
mod calibration;
#[cfg(feature = "native")]
mod channels;
#[cfg(feature = "native")]
mod colour;
#[cfg(feature = "native")]
mod contours;
#[cfg(feature = "native")]
mod features;
#[cfg(feature = "native")]
mod flann;
#[cfg(feature = "native")]
mod frequency;
#[cfg(feature = "native")]
mod pattern;
#[cfg(feature = "native")]
mod regions;
#[cfg(feature = "native")]
mod stateful;
#[cfg(feature = "native")]
mod warp;
// Written by tools/codegen.rs from nodes.json (docs/opencv-node-generation.md).
#[rustfmt::skip]
mod generated;
#[cfg(feature = "native")]
pub mod interop;
#[cfg(feature = "native")]
mod native;

use ov_core::{
    Extension, ExtensionCapability, ExtensionId, ExtensionManifest, NodeTypeId, Registrar,
    RegistryError, SDK_VERSION, Version,
};

/// The id of this extension.
pub const EXTENSION_ID: &str = "openvision.opencv";

/// The id of the capability every OpenCV node needs.
pub const CAPABILITY_ID: &str = "opencv";

/// Every node type of the extension (generated from `nodes.json` and the
/// custom adapters of `coverage.json`), registered when OpenCV is available
/// and declared unavailable otherwise. A test checks it against the
/// registered nodes.
pub use generated::NODE_TYPES;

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

    /// Contour and component nodes produce the standard library's shared
    /// segmentation and geometry types (ADR 0038), the target detectors the
    /// calibration types (ADR 0063).
    fn requires(&self) -> Vec<ExtensionId> {
        vec![
            ExtensionId::from_static("openvision.std"),
            ExtensionId::from_static("openvision.calibration"),
        ]
    }

    fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
        #[cfg(feature = "native")]
        {
            native::register(registrar);
            calibration::register(registrar);
            arrays::register(registrar);
            contours::register(registrar);
            channels::register(registrar);
            colour::register(registrar);
            frequency::register(registrar);
            regions::register(registrar);
            stateful::register(registrar);
            features::register(registrar);
            flann::register(registrar);
            pattern::register(registrar);
            warp::register(registrar);
            generated::register(registrar);
            reduced_previews(registrar);
        }
        let capability = match backend() {
            Some(version) => {
                ExtensionCapability::available(CAPABILITY_ID, "OpenCV", format!("OpenCV {version}"))
            }
            None => ExtensionCapability::unavailable(
                CAPABILITY_ID,
                "OpenCV",
                "this build of OpenVision was made without OpenCV; use a build with the \
                 `opencv` feature (docs/opencv.md)",
            ),
        };
        registrar.declare_capability(
            capability.with_node_types(NODE_TYPES.iter().map(|id| NodeTypeId::from_static(id))),
        );
        Ok(())
    }
}

/// Filters whose windows are given in pixels can be shown on a smaller
/// picture while somebody tries them (ADR 0079).
#[cfg(feature = "native")]
fn reduced_previews(registrar: &mut Registrar) {
    use ov_core::{PortId, preview::ScaledInputs};
    let ports = |ids: &[&'static str]| -> Vec<PortId> {
        ids.iter().copied().map(PortId::from_static).collect()
    };
    let filters: [(&str, &[&'static str], &[&'static str]); 7] = [
        (
            "opencv.imgproc.gaussian_blur",
            &["kernel_size", "sigma"],
            &[],
        ),
        ("opencv.imgproc.median_blur", &["kernel_size"], &[]),
        ("opencv.imgproc.box_blur", &["kernel_size"], &[]),
        ("opencv.imgproc.threshold", &[], &[]),
        ("opencv.imgproc.erode", &["kernel_size"], &["image"]),
        ("opencv.imgproc.dilate", &["kernel_size"], &["image"]),
        ("opencv.imgproc.morphology", &["kernel_size"], &["image"]),
    ];
    for (node, lengths, masks) in filters {
        registrar.register_reduced_preview(
            NodeTypeId::from_static(node),
            std::sync::Arc::new(ScaledInputs {
                lengths: ports(lengths),
                areas: Vec::new(),
                masks: ports(masks),
            }),
        );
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
        registry.load(&ov_std::StdExtension).unwrap();
        registry.load(&ov_calib::CalibrationExtension).unwrap();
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

    #[test]
    fn the_opencv_capability_is_declared_in_every_build() {
        let mut registry = Registry::with_core().unwrap();
        registry.load(&ov_std::StdExtension).unwrap();
        registry.load(&ov_calib::CalibrationExtension).unwrap();
        registry.load(&OpenCvExtension).unwrap();
        let declared = registry.capabilities_of(&ExtensionId::from_static(EXTENSION_ID));
        assert_eq!(declared.len(), 1);
        assert_eq!(declared[0].id, CAPABILITY_ID);
        assert_eq!(declared[0].available, backend().is_some());
        assert_eq!(declared[0].node_types.len(), NODE_TYPES.len());
        let canny = NodeTypeId::from_static("opencv.imgproc.canny");
        assert_eq!(
            registry.unavailable_node(&canny).is_some(),
            backend().is_none()
        );
        assert_eq!(registry.node(&canny).is_some(), backend().is_some());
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
            "awaiting type",
            "platform-specific",
            "unavailable",
            "excluded",
        ];
        for entry in inventory["operations"].as_array().unwrap() {
            let status = entry["status"].as_str().unwrap();
            assert!(statuses.contains(&status), "{entry}");
        }
        // Every node of the merged report (generated and custom adapters).
        let report: ov_core::serde_json::Value =
            ov_core::serde_json::from_str(include_str!("../coverage-report.json")).unwrap();
        let mut supported = BTreeSet::new();
        for module in report["modules"].as_object().unwrap().values() {
            let functions = module["function_status"].as_object().unwrap().values();
            let classes = module["class_status"]
                .as_object()
                .into_iter()
                .flat_map(|c| c.values());
            for entry in functions.chain(classes) {
                for node in entry["nodes"].as_array().into_iter().flatten() {
                    supported.insert(node.as_str().unwrap().to_owned());
                }
            }
        }
        let listed: BTreeSet<String> = NODE_TYPES.iter().map(|id| (*id).to_owned()).collect();
        assert_eq!(listed, supported);
        let mut registry = Registry::with_core().unwrap();
        registry.load(&ov_std::StdExtension).unwrap();
        registry.load(&ov_calib::CalibrationExtension).unwrap();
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
