//! OpenVision core contracts.
//!
//! This crate is the public SDK: stable identifiers, the value and image
//! representations, node definitions and the extension registration
//! mechanism. It contains no workflow, scheduling or UI logic and depends on
//! nothing else in the workspace. See `docs/extension-sdk.md`.

pub mod cancel;
pub mod core_types;
pub mod diagnostics;
pub mod function;
pub mod id;
pub mod image;
pub mod node;
pub mod registry;
pub mod resources;
pub mod structs;
pub mod types;
pub mod value;

pub use cancel::CancellationToken;
pub use diagnostics::{Diagnostic, Location, Severity, TextSpan};
pub use function::{
    FunctionDefinition, FunctionError, FunctionImpl, FunctionParameter, RegisteredFunction,
};
pub use id::{
    ExtensionId, FieldId, FunctionId, IdError, InterfaceId, NodeId, NodeTypeId, PortId, SubgraphId,
    TypeId, TypeVarId, VariableId, VariantId,
};
pub use image::{Image, ImageError, PixelFormat};
pub use node::{
    Capabilities, ErrorFrame, ExecContext, InputDefinition, Node, NodeDefinition, NodeError,
    NodeErrorKind, NodeFactory, OutputDefinition, stateless,
};
pub use registry::{
    CoerceError, Compatibility, Conversion, Extension, ExtensionManifest, LiteralError,
    RegisteredNode, Registrar, Registry, RegistryError, SDK_VERSION, TypeError, ValueCheck,
    Version,
};
pub use resources::Resources;
pub use structs::{STRUCT_VALUE_PORT, struct_fields_node_id, struct_make_node_id};
pub use types::{
    Capability, EnumVariant, FieldDefinition, MAX_TYPE_DEPTH, ScalarRepr, Type, TypeCapabilities,
    TypeDefinition, TypeKind, TypeParameter,
};
pub use value::{
    CompositeSummary, CustomValue, EnumValue, FromValue, ListValue, Literal, OptionalValue,
    SUMMARY_LIST_LIMIT, Scalar, StructValue, SummaryField, Value, ValueError, ValueSummary,
};
