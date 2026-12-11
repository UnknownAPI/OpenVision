//! `openvision.onnx`: ONNX model inference through Microsoft ONNX Runtime
//! (ADR 0048). Optional: built without the `runtime` feature, the
//! extension declares its capability unavailable and registers no
//! backend; nothing native is linked or loaded in either build.

use ov_core::{
    Extension, ExtensionCapability, ExtensionId, ExtensionManifest, Registrar, RegistryError,
    SDK_VERSION, Version,
};

#[cfg(feature = "runtime")]
pub mod backend;
pub mod fixtures;
pub mod proto;

/// The capability this extension declares in every build.
pub const CAPABILITY: &str = "onnxruntime";

pub struct OnnxExtension;

/// Whether a plugin execution provider (ADR 0060) will be registered when
/// ONNX Runtime is loaded: one is named by its variable or lies beside the
/// executable, and plugins are not disabled. A plugin is native code that
/// may write to the process's standard output: a host whose standard
/// output carries a protocol isolates it (`ov --json`) or disables plugins
/// (`ov-mcp`). Loads nothing.
pub fn plugins_configured() -> bool {
    #[cfg(feature = "runtime")]
    {
        backend::plugins_configured()
    }
    #[cfg(not(feature = "runtime"))]
    {
        false
    }
}

/// Registers no plugin execution provider in this process; called before
/// ONNX Runtime is loaded. CPU inference is unaffected.
pub fn disable_plugins() {
    #[cfg(feature = "runtime")]
    backend::disable_plugins();
}

impl Extension for OnnxExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("openvision.onnx"),
            name: "OpenVision ONNX Runtime".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: "Runs ONNX models with Microsoft ONNX Runtime (MIT), loaded at run time."
                .into(),
        }
    }

    fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
        #[cfg(feature = "runtime")]
        {
            registrar.declare_capability(ExtensionCapability::available(
                CAPABILITY,
                "ONNX Runtime",
                "built in; the library is loaded at first use from OV_ONNXRUNTIME, \
                 ORT_DYLIB_PATH or beside the executable (`ov backends` shows whether it loads)",
            ));
            registrar.register_inference_backend(std::sync::Arc::new(backend::OnnxBackend));
        }
        #[cfg(not(feature = "runtime"))]
        registrar.declare_capability(ExtensionCapability::unavailable(
            CAPABILITY,
            "ONNX Runtime",
            "this build has no ONNX Runtime support; build the application with `--features onnx`",
        ));
        Ok(())
    }
}
