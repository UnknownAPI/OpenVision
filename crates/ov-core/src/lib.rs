//! OpenVision core contracts.
//!
//! This crate is the public SDK: stable identifiers, the value and image
//! representations, node definitions and the extension registration
//! mechanism. It contains no workflow, scheduling or UI logic and depends on
//! nothing else in the workspace. See `docs/extension-sdk.md`.

pub mod agent_tool;
pub mod cancel;
pub mod checksum;
pub mod core_types;
pub mod data;
pub mod diagnostics;
pub mod function;
pub mod id;
pub mod identity;
pub mod image;
pub mod imaging;
pub mod inference;
pub mod learning;
pub mod mapping;
pub mod mask;
pub mod memo;
pub mod memory;
pub mod node;
pub mod overlay;
pub mod persistence;
pub mod plot;
pub mod preview;
pub mod quantity;
pub mod raster;
pub mod registry;
pub mod remap;
pub mod render;
pub mod resources;
pub mod search;
pub mod selection;
pub mod structs;
pub mod tensor;
pub mod tensor_file;
pub mod threads;
pub mod training;
pub mod types;
pub mod value;

pub use agent_tool::{AgentToolDefinition, AgentToolDescription, AgentToolFn};
pub use cancel::CancellationToken;
pub use diagnostics::{Diagnostic, Location, MissingRequirement, Severity, TextSpan};
pub use function::{
    FunctionDefinition, FunctionError, FunctionImpl, FunctionParameter, RegisteredFunction,
};
pub use id::{
    ExtensionId, FieldId, FunctionId, IdError, InterfaceId, NodeId, NodeTypeId, PortId, SubgraphId,
    TypeId, TypeVarId, UnitId, VariableId, VariantId,
};
pub use identity::{ContentKey, KeyBuilder, content_key, file_key};
pub use image::{
    Affine2, DEFAULT_IMAGE_FRAME, Image, ImageCalibration, ImageError, ImageSpatial, PixelFormat,
};
pub use inference::{
    Availability, BackendDescription, BackendReport, Cancellation, DeviceChoice, DeviceDescription,
    DeviceKind, DevicePolicy, Dim, ExecutionInfo, InferenceBackend, InferenceBackends,
    InferenceError, InferenceSession, ModelArtifact, ModelFormatSupport, ModelSchema,
    RegisteredBackend, SessionOptions, TensorSpec, choose_device,
};
pub use mapping::{
    Conic, MAPPING, MappingClass, MappingError, MappingInfo, MappingReference, MappingValue,
    MatrixMapping, PlaneMapping,
};
pub use mask::{MAX_MASK_SIDE, Mask, MaskError, MaskOp, Span};
pub use memo::Memo;
pub use memory::{Copies, CopyKind, MemoryKind, MemoryReport, MemoryUse};
pub use node::{
    AppliesWhen, Capabilities, DiagnosticLevel, ErrorFrame, ExecContext, InputDefinition, Node,
    NodeDefinition, NodeError, NodeErrorKind, NodeFactory, NumberRange, OutputDefinition,
    stateless,
};
pub use overlay::{
    AreaFn, ComposeFn, Composition, CreateFn, DrawFn, FromAreaFn, Gesture, Handle, HandleRole,
    LineStyle, MapFn, MoveFn, Overlay, OverlayDefinition, OverlayResolver, OverlayStyle,
    OverlaySupport, PartsFn, PlaceFn, Placement, RemoveFn, Shape, ShapeMap,
};
pub use persistence::{
    CompanionFiles, MAX_SUMMARY_ROWS, ReadResource, ResourceCodec, ResourceDifference,
    ResourceError, ResourceFile, ResourceFormat, ResourceFormatDefinition, ResourceLoader,
    ResourcePin, ResourceSource, ResourceSourceDescription, ResourceSummary, SourcePreset,
    SourceRequest, StarterRequest, SummaryTable, read_resource,
};
pub use plot::{
    MAX_PLOT_POINTS, MAX_PLOTS, MarkerState, Plot, PlotAxis, PlotDefinition, PlotEntry, PlotLevel,
    PlotMarker, PlotPlacement, PlotSeries, PlotSide, SeriesKind,
};
pub use quantity::{
    QUANTITY_NUMBER_PORT, QUANTITY_UNIT_PORT, QUANTITY_VALUE_PORT, quantity_convert_node_id,
    quantity_from_number_node_id, quantity_to_number_node_id, quantity_unit_type_id,
};
pub use raster::{
    ColorMap, GradientStop, PaletteEntry, RasterInterpolation, RasterKind, RasterOverlay, Rgba,
    parse_color,
};
pub use registry::{
    CoerceError, Compatibility, Conversion, Extension, ExtensionCapability, ExtensionManifest,
    Invariant, InvariantFn, LiteralError, MAX_OVERLAYS, RegisteredNode, Registrar, Registry,
    RegistryError, SDK_VERSION, TypeError, UnavailableNode, ValueCheck, Version,
};
pub use remap::{RemapCache, RemapGrid, RemapTable};
pub use render::{Rendered, render_overlays};
pub use resources::Resources;
/// The JSON library of agent tools, so extensions need no dependency of their own.
pub use serde_json;
pub use structs::{
    STRUCT_VALUE_PORT, StructureDefaults, struct_fields_node_id, struct_make_node_id,
};
pub use tensor::{
    DeviceTensor, Element, ElementType, FeatureMap, HISTOGRAM_BINS, HostData, HostSlice,
    MAX_FEATURE_MAP_SIDE, MAX_WINDOW, Quantization, Storage, Tensor, TensorError, TensorHistogram,
    TensorPlacement, TensorStatistics, TensorSummary, TensorWindow, broadcast_shapes,
    contiguous_strides, resolve_axis, strided_indices, strided_lines,
};
pub use types::{
    BaseDimension, Capability, Dimension, EnumVariant, FieldDefinition, MAX_TYPE_DEPTH, ScalarRepr,
    Type, TypeCapabilities, TypeDefinition, TypeKind, TypeParameter, UnitDefinition,
};
pub use value::{
    CompositeSummary, CustomValue, EnumValue, FromValue, ListValue, Literal, OptionalValue,
    PackedField, PackedStructs, QuantityValue, SUMMARY_LIST_LIMIT, Scalar, StructValue,
    SummaryField, Value, ValueError, ValueSummary,
};
