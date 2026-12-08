//! OpenVision core contracts.
//!
//! This crate is the public SDK: stable identifiers, the value and image
//! representations, node definitions and the extension registration
//! mechanism. It contains no workflow, scheduling or UI logic and depends on
//! nothing else in the workspace. See `docs/extension-sdk.md`.

pub mod cancel;
pub mod core_types;
pub mod diagnostics;
pub mod id;
pub mod image;
pub mod node;
pub mod registry;
pub mod value;

pub use cancel::CancellationToken;
pub use diagnostics::{Diagnostic, Location, Severity};
pub use id::{ExtensionId, IdError, InterfaceId, NodeId, NodeTypeId, PortId, TypeId};
pub use image::{Image, ImageError, PixelFormat};
pub use node::{
    Capabilities, ExecContext, InputDefinition, Node, NodeDefinition, NodeError, NodeErrorKind,
    NodeFactory, OutputDefinition, stateless,
};
pub use registry::{
    CoerceError, Compatibility, Conversion, Extension, ExtensionManifest, RegisteredNode,
    Registrar, Registry, RegistryError, SDK_VERSION, TypeDefinition, Version,
};
pub use value::{CustomValue, FromValue, Literal, Value, ValueSummary};
