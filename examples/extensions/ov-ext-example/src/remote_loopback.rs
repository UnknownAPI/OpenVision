//! The remote inference contract (SDK 0.9, ADR 0055) over a loopback: a
//! [`RemoteServer`] in this process answers a [`RemoteBackend`], serving
//! the reference backend. It proves the contract with `ov-core` alone; it
//! sends nothing over a network and nothing registers it by default.

use std::sync::Arc;
use std::time::Duration;

use ov_core::inference::remote::{
    RemoteBackend, RemoteConfig, RemoteServer, RemoteTransport, TransportError,
};
use ov_core::{
    CancellationToken, Extension, ExtensionId, ExtensionManifest, InferenceError, ModelArtifact,
    Registrar, RegistryError, SDK_VERSION, Version,
};

use crate::reference_backend::{FORMAT, ReferenceBackend};

/// The identifier of the loopback backend.
pub const BACKEND: &str = "example.remote_loopback";

/// Hands each request to a server in this process.
pub struct Loopback {
    server: RemoteServer,
}

impl RemoteTransport for Loopback {
    fn call(
        &self,
        request: Vec<u8>,
        _timeout: Duration,
        cancel: &CancellationToken,
    ) -> Result<Vec<u8>, TransportError> {
        if cancel.is_cancelled() {
            return Err(TransportError::Cancelled);
        }
        Ok(self.server.handle(&request, cancel))
    }
}

/// A remote backend whose server holds `models` and runs them with the
/// reference backend.
pub fn loopback_backend(models: Vec<ModelArtifact>) -> Result<RemoteBackend, InferenceError> {
    RemoteBackend::new(
        RemoteConfig {
            id: BACKEND.into(),
            endpoint: "loopback (this process)".into(),
            formats: vec![FORMAT.into()],
            credential: None,
            timeout: Duration::from_secs(10),
            max_request_bytes: 16 << 20,
            max_response_bytes: 16 << 20,
            // Nothing leaves the process; a real host asks the person.
            data_sharing_acknowledged: true,
        },
        Arc::new(Loopback {
            server: RemoteServer::new(Arc::new(ReferenceBackend), models),
        }),
    )
}

/// Registers [`loopback_backend`]; loaded explicitly by a host or test,
/// never by [`crate::ExampleExtension`].
pub struct RemoteLoopbackExtension {
    pub models: Vec<ModelArtifact>,
}

impl Extension for RemoteLoopbackExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("example.remote_loopback"),
            name: "Example Remote Loopback".into(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: "The remote inference contract over a loopback in this process.".into(),
        }
    }

    fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
        let backend =
            loopback_backend(self.models.clone()).map_err(|e| RegistryError::InvalidBackend {
                backend: BACKEND.into(),
                reason: e.to_string(),
            })?;
        registrar.register_inference_backend(Arc::new(backend));
        Ok(())
    }
}
