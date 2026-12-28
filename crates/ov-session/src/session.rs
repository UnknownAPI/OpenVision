//! The editing session: one open workflow document and everything an editor
//! does with it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ov_core::mapping::MappingValue;
use ov_core::{
    CancellationToken, Diagnostic, ExtensionId, ExtensionManifest, FunctionDefinition, Image,
    InterfaceId, Literal, NodeDefinition, NodeId, NodeTypeId, Overlay, Placement, PortId, Registry,
    Resources, SubgraphId, Type, TypeDefinition, TypeId, TypeKind, Value, ValueSummary, VariableId,
    struct_fields_node_id, struct_make_node_id,
};
use ov_engine::{
    Binding, BodyChoices, Budget, Collected, ExecutionReport, Executor, GraphAnalysis, NodeReport,
    NodeTypes, OperationBody, PausePoint, Recorded, Recording, RecordingPolicy, RunOptions,
    TraceOptions, VariableScope, Workflow, WorkflowFileError, backup_path, binding_dependencies,
    compile, expression_language, expression_position,
};
use serde::{Deserialize, Serialize};

use crate::compare::{Change, DocumentChanges, compare_workflows, document_changes};
use crate::difference::{KeptRun, Reach, RunDifference, compare_runs};
use crate::edit::{self, EditCommand, EditError, Position};
use crate::images::{ImageHandle, ImageInfo, ImageStore, MAX_RASTER_BYTES, MAX_RASTER_OVERLAYS};
use crate::layout::{
    CanvasComment, Layout, LayoutLoad, NodeGroup, NodeLayout, Viewport, layout_path,
};
use crate::spatial::{MappingUse, OutputRef};

/// Number of undo steps kept.
pub const UNDO_LIMIT: usize = 200;

/// Everything registered with the backend, for a frontend to render from.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Catalog {
    pub extensions: Vec<ExtensionManifest>,
    pub types: Vec<TypeDefinition>,
    pub nodes: Vec<CatalogNode>,
    /// Functions that expressions can call, one entry per signature.
    pub functions: Vec<CatalogFunction>,
    /// The operators, literal and reference forms, keywords and limits of
    /// the expression language. Functions are in `functions`.
    pub expression_language: ov_engine::ExpressionLanguage,
    /// The structured operations a node can be instead of an instance of a
    /// registered type. They are part of the engine, not of an extension.
    pub operations: Vec<CatalogOperation>,
    /// Operations extensions offer to programs and agents
    /// (`Registrar::register_agent_tool`): pure, JSON in and out.
    pub agent_tools: Vec<ov_core::AgentToolDescription>,
    /// Optional capabilities extensions declared (a native library, an
    /// inference backend …), available or not, with the node types that
    /// come with each.
    pub capabilities: Vec<CatalogCapability>,
    /// Inference backends (ADR 0047), with their availability and devices
    /// as discovered when the catalog was made.
    pub backends: Vec<ov_core::BackendReport>,
    /// Resource formats (ADR 0042) with the type they save and, when they
    /// have one, the source files they are created from (ADR 0057).
    pub resource_formats: Vec<CatalogResourceFormat>,
    /// What extensions add to datasets and evaluation
    /// (`Registrar::register_data`): formats, checks, metrics …
    pub data: Vec<ov_core::data::DataContributionDescription>,
}

/// A resource format with the type it saves.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CatalogResourceFormat {
    #[serde(rename = "type")]
    pub ty: ov_core::TypeId,
    #[serde(flatten)]
    pub format: ov_core::ResourceFormat,
}

/// A declared capability with the extension that declared it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CatalogCapability {
    #[serde(flatten)]
    pub capability: ov_core::ExtensionCapability,
    pub extension: ov_core::ExtensionId,
}

/// A kind of structured operation, by the key it has in a workflow file.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CatalogOperation {
    #[serde(flatten)]
    pub operation: ov_engine::OperationDescription,
    /// Whether [`EditCommand::AddOperation`] can create one together with
    /// empty subgraphs for it to run.
    pub scaffold: bool,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CatalogFunction {
    pub definition: FunctionDefinition,
    /// The signature as text, e.g. `clamp(x: t, low: t, high: t) -> t`.
    pub signature: String,
    /// The extension that registered the function.
    pub extension: ExtensionId,
}

/// The place an expression is (or would be) written in.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ExpressionTarget {
    /// The binding of an input port.
    Input { node: NodeId, port: PortId },
    /// The source of an execution variable.
    Variable { variable: VariableId },
}

/// A problem with an expression, positioned for a text editor.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ExpressionProblem {
    pub code: String,
    pub message: String,
    /// The affected text in UTF-16 code units, the unit of a JavaScript
    /// string. Absent if the problem concerns the expression as a whole.
    pub start: Option<u32>,
    pub end: Option<u32>,
    /// One-based line and column (in characters) of `start`.
    pub line: Option<u32>,
    pub column: Option<u32>,
}

/// What the compiler makes of an expression in a given place, without the
/// document being changed.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ExpressionCheck {
    /// No problem was found: binding the expression leaves the place valid.
    pub valid: bool,
    /// The type of the expression, if it type-checks.
    pub ty: Option<Type>,
    /// The type the place requires, if it is known.
    pub expected: Option<Type>,
    pub problems: Vec<ExpressionProblem>,
    /// What the expression reads.
    pub variables: Vec<VariableId>,
    pub inputs: Vec<InterfaceId>,
    pub nodes: Vec<NodeId>,
}

/// An expression typed against the values of the last run
/// ([`Session::evaluate_expression`]): its type and value, or a problem
/// with a stable code. Nothing runs and nothing changes.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ExpressionAnswer {
    pub expression: String,
    /// The revision of the document the values were computed from; absent
    /// when there was no run (`no-run`).
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub revision: Option<u64>,
    /// The type of the expression, if it type-checks.
    pub ty: Option<Type>,
    pub value: Option<ValueSummary>,
    pub problem: Option<ExpressionProblem>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CatalogNode {
    pub definition: NodeDefinition,
    /// The extension that registered the node.
    pub extension: ExtensionId,
    /// The structure this node only puts together or takes apart: there are
    /// two for every one, and a library may list them by themselves.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub structure: Option<TypeId>,
}

/// A complete snapshot of the open document. Every operation that can change
/// the document returns one, so a frontend never has to patch its own copy.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DocumentState {
    /// File the workflow was opened from or last saved to.
    pub path: Option<String>,
    /// Counts semantic changes since the session started. Run results record
    /// the revision they were computed from.
    pub revision: u64,
    /// The last revision that can have changed what a run gives. Names,
    /// descriptions and the arrangement of inputs and outputs do not: a run
    /// of this revision or a later one is up to date.
    pub results_revision: u64,
    /// The workflow differs from what is on disk.
    pub dirty: bool,
    /// Counts changes of what a run takes besides the workflow (run inputs,
    /// run variables, resources). A run of another value is out of date.
    pub inputs_revision: u64,
    /// Whether a frontend may recompute the document by itself after a
    /// change ([`crate::recompute_policy`]).
    pub recompute: crate::RecomputePolicy,
    /// The layout differs from what is on disk.
    pub layout_dirty: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub workflow: Workflow,
    pub layout: Layout,
    /// Result of validating the current workflow.
    pub diagnostics: Vec<Diagnostic>,
    /// The concrete types of every node's ports and type parameters, as
    /// resolved by the compiler. Frontends display these; they never infer
    /// types themselves.
    pub node_types: BTreeMap<NodeId, NodeTypes>,
    /// The type of the source expression of every variable computed by an
    /// expression that type-checks.
    pub variable_expressions: BTreeMap<VariableId, Type>,
    /// The ports of every node of the workflow's own graph that is a
    /// structured operation. Such a node has no entry in the catalog: its
    /// ports follow from the subgraphs it runs. Frontends draw it from
    /// this definition exactly as they draw a registered node from its.
    pub definitions: BTreeMap<NodeId, NodeDefinition>,
    /// The subgraphs each of those nodes can run, with the role each has
    /// for the node (`then`, `else`, `case 0`, …).
    pub bodies: BTreeMap<NodeId, Vec<OperationBody>>,
    /// What an editor may change about those subgraphs: roles that can be
    /// added or left empty, and the type of case values (`set_body`).
    pub body_choices: BTreeMap<NodeId, BodyChoices>,
    /// Every input and output of the workflow in the order and the sections
    /// they are shown in (`arrange_interface`).
    pub interface: ov_engine::Interface,
    /// `node_types`, `variable_expressions`, `definitions`, `bodies` and
    /// `interface` of every subgraph.
    pub subgraphs: BTreeMap<SubgraphId, GraphAnalysis>,
    /// Every subgraph as a reusable function: where it is used and what it
    /// depends on ([`crate::function_index`]).
    pub functions: BTreeMap<SubgraphId, crate::FunctionSummary>,
    /// Set when the file was written in an older format version and has
    /// been upgraded in memory. Saving writes the current version and keeps
    /// the original as a backup next to it.
    pub migrated_from: Option<u32>,
    /// True when validation found no errors, i.e. the workflow can run.
    pub valid: bool,
    /// Set when a layout file existed but could not be used.
    pub layout_warning: Option<String>,
    /// Nodes of the workflow's own graph whose results in the last run are
    /// from before a change that can reach them. The others show what a run
    /// would give them now. Empty when nothing ran.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<NodeId>>", optional))]
    pub waiting: Vec<NodeId>,
}

/// One port of one node.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PortRef {
    pub node: NodeId,
    pub port: PortId,
}

/// Which side of a node a port is on.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortDirection {
    Input,
    Output,
}

/// A change to editor-only state. Never affects the workflow, its revision
/// or the undo history.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum LayoutUpdate {
    MoveNodes {
        positions: BTreeMap<NodeId, Position>,
    },
    SetViewport {
        viewport: Viewport,
    },
    SetCollapsed {
        node: NodeId,
        collapsed: bool,
    },
    /// Sets (or with `null` clears) the value the editor supplies for a
    /// workflow input when running.
    SetRunInput {
        id: InterfaceId,
        value: Option<Literal>,
    },
    /// Sets (or with `null` clears) the value the editor supplies for a
    /// configuration variable when running. The workflow keeps its default.
    SetRunVariable {
        id: VariableId,
        value: Option<Literal>,
    },
    /// Creates, replaces or (with `null`) removes a visual group of nodes.
    /// Nodes the graph does not have are left out; a group with no node
    /// left is removed. Never changes the workflow.
    SetGroup {
        id: String,
        group: Option<NodeGroup>,
    },
    /// Creates, replaces or (with `null`) removes a note on the canvas. A
    /// comment without text is removed. Never changes the workflow.
    SetComment {
        id: String,
        comment: Option<CanvasComment>,
    },
    /// Applies `MoveNodes`, `SetViewport`, `SetCollapsed`, `SetGroup` or
    /// `SetComment` to the canvas of a subgraph. Other updates are ignored.
    Within {
        subgraph: SubgraphId,
        update: Box<LayoutUpdate>,
    },
}

impl LayoutUpdate {
    /// Whether the change is a step of the undo history.
    fn is_recorded(&self) -> bool {
        match self {
            LayoutUpdate::MoveNodes { .. }
            | LayoutUpdate::SetCollapsed { .. }
            | LayoutUpdate::SetGroup { .. }
            | LayoutUpdate::SetComment { .. } => true,
            LayoutUpdate::Within { update, .. } => update.is_recorded(),
            LayoutUpdate::SetViewport { .. }
            | LayoutUpdate::SetRunInput { .. }
            | LayoutUpdate::SetRunVariable { .. } => false,
        }
    }
}

/// A step of the undo history: what the document or the layout was.
#[derive(Clone, Debug)]
enum Step {
    Document(Box<Workflow>),
    /// A document edit for which nodes made room: where they were before.
    Moved(Box<Workflow>, Vec<Standing>),
    Layout(Box<Layout>),
}

/// A node of a graph and its place there.
type Standing = (Option<SubgraphId>, NodeId, NodeLayout);

/// One output value of an executed node.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OutputView {
    pub port: PortId,
    pub value: ValueSummary,
    /// Present when the value is an image; fetch pixels with the handle.
    pub image: Option<ImageInfo>,
    /// How the value is drawn over an image of its frame
    /// (`Registry::overlays_of`): empty for a value without overlays.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Overlay>>", optional))]
    pub overlays: Vec<Overlay>,
    /// For each overlay, the index of the list item it was drawn from
    /// (`Registry::overlay_items`): a result row and its overlay are
    /// linked by it (ADR 0059). Empty when the value is no list of drawn
    /// items.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Option<u32>>>", optional))]
    pub overlay_items: Vec<Option<u32>>,
    /// The diagnostic plots of the value, fetched one at a time with
    /// `Session::output_plot` by the node's path (ADR 0043); listed for
    /// outputs of a finished run, inside subgraph runs too.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<ov_core::PlotEntry>>", optional))]
    pub plots: Vec<ov_core::PlotEntry>,
    /// Why the overlays could not be drawn, if a draw function failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub overlay_error: Option<String>,
    /// Present when the value is a pose (its type registered a placement,
    /// `Registry::placement_of`): it places frame `from` in frame `to`, so
    /// values of `from` can be drawn and edited over images of `to`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub placement: Option<Placement>,
    /// The poses among the items of a list (in order, at most
    /// [`MAX_ITEM_PLACEMENTS`]), as `placement` for one value: the
    /// matches of a pattern search, each placing the model's frame.
    /// An optional value's pose is its `placement`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<ItemPlacement>>", optional))]
    pub placements: Vec<ItemPlacement>,
    /// Present when the value can be saved as files (its type registered a
    /// resource format, ADR 0042): the format's identity. The session
    /// keeps the value until the next run, for [`Session::export_output`].
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub resource: Option<String>,
    /// Images inside the value (an optional image, a list or struct that
    /// holds images), each with its typed path, in order, at most
    /// [`MAX_ITEM_IMAGES`]; a plain image is `image`. Pixels are fetched by
    /// handle like any image of the run.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<ItemImage>>", optional))]
    pub images: Vec<ItemImage>,
    /// Images inside the value beyond [`MAX_ITEM_IMAGES`], not listed.
    #[serde(skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
    pub images_omitted: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// At most this many images inside one output value are listed.
pub const MAX_ITEM_IMAGES: usize = 64;

/// An image inside an output value, and where it is: `?` the content of an
/// optional, `[i]` item `i` of a list, `.name` a struct field, in order
/// (`?.mask`, `[2].image`).
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ItemImage {
    pub path: String,
    pub image: ImageInfo,
}

/// A node that loads a resource file, and what checking the file gives
/// now ([`Session::resource_uses`]).
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ResourceUse {
    /// The subgraph the node is in; none: the workflow's own graph.
    #[cfg_attr(feature = "ts", ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subgraph: Option<SubgraphId>,
    pub node: NodeId,
    pub node_type: ov_core::NodeTypeId,
    /// The path the node reads, when it is a constant.
    pub path: Option<String>,
    /// The file's description, when it could be read and checked.
    pub info: Option<ov_engine::ResourceInfo>,
    /// Why it could not.
    pub error: Option<ov_core::ResourceError>,
    pub pins: Vec<ResourcePinState>,
}

/// A pinned input of a loader node and the value the file gives it now.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ResourcePinState {
    pub port: PortId,
    /// What the workflow pins; none: not pinned (any is accepted).
    pub pinned: Option<String>,
    /// What the file holds.
    pub actual: Option<String>,
    pub matches: bool,
}

/// What referencing a saved resource from the document takes
/// ([`Session::reference_resource`]): the file as checked, and the
/// commands that add its loader node with the path, to be applied as one
/// change.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Serialize)]
pub struct ResourceReference {
    pub info: ov_engine::ResourceInfo,
    /// The loader node the commands add.
    pub node: NodeId,
    /// The path the node reads, relative to the workflow's folder when the
    /// file is inside it.
    pub path: String,
    pub commands: Vec<EditCommand>,
}

/// A run waiting in the debugger, as presented to a frontend
/// ([`Session::pause_view`], `docs/debugging.md`).
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Serialize)]
pub struct PauseView {
    /// Counts the pauses of the run, from 1.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub sequence: u64,
    /// The subgraph runs the node is inside, outermost first; empty for a
    /// node of the workflow's graph.
    pub frames: Vec<ov_engine::DebugFrame>,
    pub node: NodeId,
    pub when: ov_engine::BreakWhen,
    pub reason: ov_engine::PauseReason,
    /// Outputs of the nodes of the paused node's graph that have run.
    pub node_outputs: BTreeMap<NodeId, Vec<OutputView>>,
    /// Variables of that graph that hold a value.
    pub variables: Vec<PausedVariable>,
    /// The graphs around the paused one, outermost first (one per frame):
    /// their outputs and variables as they were when they ran the subgraph.
    pub around: Vec<PausedGraph>,
    /// What is watched, in the order asked for.
    pub watches: Vec<WatchView>,
    /// Why the node failed, when the run pauses because of that.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub error: Option<ov_core::NodeError>,
    /// The breakpoint's condition could not be evaluated, and why.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub problem: Option<String>,
}

/// The value of a watched expression while the run is paused.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize)]
pub struct WatchView {
    pub expression: String,
    /// Number of subgraph runs around the graph it was computed in.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub depth: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub value: Option<ValueSummary>,
    /// Why there is no value.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub problem: Option<String>,
}

impl From<ov_engine::Watched> for WatchView {
    fn from(watched: ov_engine::Watched) -> Self {
        let (value, problem) = match watched.value {
            Ok(value) => (Some(value.summary()), None),
            Err(why) => (None, Some(why)),
        };
        Self {
            expression: watched.expression,
            depth: watched.depth,
            value,
            problem,
        }
    }
}

/// The values of a graph around the paused one ([`PauseView::around`]).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize)]
pub struct PausedGraph {
    pub node_outputs: BTreeMap<NodeId, Vec<OutputView>>,
    pub variables: Vec<PausedVariable>,
}

/// The value of a variable while the run is paused.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize)]
pub struct PausedVariable {
    pub variable: VariableId,
    pub value: ValueSummary,
}

/// One pose of the last run, as a person or agent chooses it to relate two
/// images ([`Session::relate_images_through`]): output `port` of `node`,
/// or item `index` of that list output.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacementRef {
    pub node: NodeId,
    pub port: PortId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub index: Option<u32>,
}

/// Most poses listed for the items of one output.
pub const MAX_ITEM_PLACEMENTS: usize = 256;

/// The pose of item `index` of a list output.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ItemPlacement {
    pub index: u32,
    pub placement: Placement,
}

/// A run output that could place values of one frame over an image of
/// another ([`Session::placements_for`]).
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlacementCandidate {
    pub node: NodeId,
    pub port: PortId,
    /// The item of a list output (a match among several), `None` for the
    /// output's own value.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub index: Option<u32>,
    pub placement: Placement,
    /// Why this placement cannot be used for the image (`stale-fixture`:
    /// found in another acquisition); `None` when it fits.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub problem: Option<Diagnostic>,
}

/// The result of a run, as presented to a frontend.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Serialize)]
pub struct RunView {
    /// Document revision the run was computed from. If it differs from the
    /// document's current revision the results are out of date.
    pub revision: u64,
    /// [`DocumentState::inputs_revision`] the run was computed with.
    pub inputs_revision: u64,
    pub report: ExecutionReport,
    /// Output values of every successfully executed node, including
    /// unpublished intermediate ones.
    pub node_outputs: BTreeMap<NodeId, Vec<OutputView>>,
    /// Output values of nodes inside subgraph runs that the report kept,
    /// keyed by their path through [`NodeReport::nested`]: node id and
    /// index into `nested`, alternating, then the node id, joined by `/`
    /// (`call/0/threshold`, `rows/2/cells/0/add`).
    pub nested_outputs: BTreeMap<String, Vec<OutputView>>,
}

/// The result before the last change is kept up to this size, counted once
/// per buffer. Most of it is shared with the results kept for using again.
pub const MAX_BEFORE_BYTES: u64 = 512 << 20;

/// What the document gave before its last change ([`Session::result_before`]).
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Serialize)]
pub struct ResultBefore {
    /// Without the values inside subgraph runs: those are not kept.
    pub run: RunView,
    /// Values there was no room to keep: described, not shown.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(
        feature = "ts",
        ts(
            as = "Option<BTreeMap<NodeId, BTreeMap<PortId, ov_engine::RecordedValue>>>",
            optional
        )
    )]
    pub left_out: BTreeMap<NodeId, BTreeMap<PortId, ov_engine::RecordedValue>>,
}

/// The last change that can change results: what it was, and what the document
/// gave before and gives after it ([`Session::begin_last_change`]).
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, Serialize)]
pub struct LastChange {
    /// Of the run after it. An answer for another run than the one that is
    /// shown is of no use.
    pub revision: u64,
    pub inputs_revision: u64,
    pub changes: Vec<Change>,
    pub before: ResultBefore,
    pub difference: RunDifference,
}

/// A comparison that can be made without the session.
pub struct LastChangeJob {
    changes: Vec<Change>,
    before: ResultBefore,
    runs: (Arc<KeptRun>, Arc<KeptRun>),
    cancel: CancellationToken,
}

impl LastChangeJob {
    /// `None` when the document has been changed, or has run, meanwhile.
    pub fn compare(self) -> Option<LastChange> {
        let (before, after) = &self.runs;
        let difference = compare_runs(before, after, &Reach::default(), &self.cancel)?;
        // The images of the result before are gone, too.
        (!self.cancel.is_cancelled()).then_some(LastChange {
            revision: after.revision,
            inputs_revision: after.inputs_revision,
            changes: self.changes,
            before: self.before,
            difference,
        })
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error(transparent)]
    WorkflowFile(#[from] WorkflowFileError),
    #[error(transparent)]
    Edit(#[from] EditError),
    #[error("the workflow has errors and cannot run")]
    Invalid { diagnostics: Vec<Diagnostic> },
    #[error("run input `{id}`: {message}")]
    RunInput { id: InterfaceId, message: String },
    #[error("run value of variable `{id}`: {message}")]
    RunVariable { id: VariableId, message: String },
    #[error(transparent)]
    Instantiate(#[from] ov_engine::InstantiateError),
    #[error("the workflow has never been saved; a file path is required")]
    NoPath,
    #[error(transparent)]
    Dataset(#[from] crate::dataset::DatasetError),
    #[error("batch: {0}")]
    Batch(String),
    #[error("cannot write layout `{path}`: {message}")]
    LayoutWrite { path: PathBuf, message: String },
    #[error("the document is at revision {actual}, not {expected}: it changed since it was read")]
    StaleRevision { expected: u64, actual: u64 },
    #[error("nothing to undo")]
    NothingToUndo,
    #[error("nothing to redo")]
    NothingToRedo,
    #[error("image handle {} is stale or unknown; images are only available for the most recent run", .0.0)]
    StaleImage(ImageHandle),
    #[error("a newer run, or another document, replaced this run; its results were discarded")]
    Superseded,
    #[error(
        "{} was changed by another program since it was opened or saved here; \
         reload it, or overwrite it explicitly",
        path.display()
    )]
    ExternallyModified {
        path: PathBuf,
        /// The hash of the file when this session last read or wrote it.
        expected: Option<String>,
        /// Its hash now.
        actual: String,
    },
    #[error("cannot read {}: {message}", path.display())]
    DiskRead { path: PathBuf, message: String },
    /// A value could not be drawn or a handle not moved.
    #[error("{0}")]
    Overlay(String),
    /// A placement does not fit what it was applied to: `frame-mismatch`
    /// (a shape is not in the frame the placement starts in) or
    /// `stale-fixture` (the placement was found in another acquisition).
    #[error("{message}")]
    Placement { code: &'static str, message: String },
    /// A histogram or profile could not be computed.
    #[error(transparent)]
    Analysis(#[from] crate::analysis::AnalysisError),
    /// A measurement could not be made.
    #[error(transparent)]
    Measure(#[from] crate::spatial::MeasureError),
    /// An image could not be pinned (`pin-limit`).
    #[error(transparent)]
    Pin(#[from] crate::images::PinError),
    /// A new file would replace one that exists (a workflow from a template).
    #[error("{} exists already; choose another file", .0.display())]
    FileExists(PathBuf),
    /// A resource could not be saved, read or referenced (ADR 0042); its
    /// code is in the error view's diagnostics.
    #[error("{}", .0.message)]
    Resource(ov_core::ResourceError),
    /// A plot could not be shown (ADR 0043): `plot-unavailable` (no such
    /// plot in the last run) or `plot-failed` (its function failed).
    #[error("{message}")]
    Plot { code: &'static str, message: String },
    /// A preview cannot be shown (ADR 0079): `preview-not-approximable`,
    /// `preview-without-node`, `preview-not-limitable`,
    /// `preview-not-comparable` or `unknown-node`.
    #[error("{message}")]
    Preview { code: &'static str, message: String },
    /// Two results cannot be compared (ADR 0087): `no-result-before` or
    /// `no-current-result`.
    #[error("{message}")]
    Comparison { code: &'static str, message: String },
    /// `tensor-unavailable` (no tensor output of that name in the last
    /// run) or a tensor error's code (a bad index).
    #[error("{message}")]
    Tensor { code: &'static str, message: String },
}

/// A serializable error for frontends: a stable `kind`, a message for the
/// user, and diagnostics where the error has them.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ErrorView {
    pub kind: String,
    pub message: String,
    pub diagnostics: Vec<Diagnostic>,
}

impl From<&SessionError> for ErrorView {
    fn from(error: &SessionError) -> Self {
        let kind = match error {
            SessionError::WorkflowFile(_) => "workflow_file",
            SessionError::Edit(_) => "edit",
            SessionError::Invalid { .. } => "invalid_workflow",
            SessionError::RunInput { .. } => "run_input",
            SessionError::RunVariable { .. } => "run_variable",
            SessionError::Instantiate(_) => "instantiate",
            SessionError::NoPath => "no_path",
            SessionError::Dataset(_) => "dataset",
            SessionError::Batch(_) => "batch",
            SessionError::LayoutWrite { .. } => "layout_write",
            SessionError::StaleRevision { .. } => "stale_revision",
            SessionError::NothingToUndo => "nothing_to_undo",
            SessionError::NothingToRedo => "nothing_to_redo",
            SessionError::StaleImage(_) => "stale_image",
            SessionError::Superseded => "superseded",
            SessionError::ExternallyModified { .. } => "externally_modified",
            SessionError::DiskRead { .. } => "disk_read",
            SessionError::Overlay(_) => "overlay",
            SessionError::Placement { .. } => "placement",
            SessionError::Analysis(_) => "analysis",
            SessionError::Measure(_) => "measure",
            SessionError::Pin(_) => "pin_limit",
            SessionError::FileExists(_) => "file_exists",
            SessionError::Resource(_) => "resource",
            SessionError::Plot { .. } => "plot",
            SessionError::Tensor { .. } => "tensor",
            SessionError::Preview { .. } => "preview",
            SessionError::Comparison { .. } => "comparison",
        };
        let diagnostics = match error {
            SessionError::Invalid { diagnostics } => diagnostics.clone(),
            SessionError::Placement { code, message }
            | SessionError::Plot { code, message }
            | SessionError::Preview { code, message }
            | SessionError::Comparison { code, message }
            | SessionError::Tensor { code, message } => {
                vec![Diagnostic::error(code, message.clone())]
            }
            SessionError::Analysis(analysis) => {
                vec![Diagnostic::error(analysis.code(), analysis.to_string())]
            }
            SessionError::Dataset(dataset) => {
                vec![Diagnostic::error(dataset.code(), dataset.to_string())]
            }
            SessionError::Measure(measure) => {
                vec![Diagnostic::error(measure.code(), measure.to_string())]
            }
            SessionError::Resource(resource) => {
                vec![Diagnostic::error(resource.code, resource.message.clone())]
            }
            _ => Vec::new(),
        };
        Self {
            kind: kind.to_owned(),
            message: error.to_string(),
            diagnostics,
        }
    }
}

/// Overlays of frame `placement.from` drawn in frame `placement.to`. An
/// overlay of any other frame is a `frame-mismatch`: a placement never
/// moves a shape it does not start from.
pub fn place_overlays(
    overlays: &[Overlay],
    placement: &Placement,
) -> Result<Vec<Overlay>, SessionError> {
    overlays
        .iter()
        .map(|overlay| {
            if overlay.frame != placement.from {
                return Err(SessionError::Placement {
                    code: "frame-mismatch",
                    message: format!(
                        "the shape is in frame `{}`; the placement maps `{}` to `{}`",
                        overlay.frame, placement.from, placement.to
                    ),
                });
            }
            placement
                .place(overlay)
                .map_err(|message| SessionError::Placement {
                    code: "frame-mismatch",
                    message,
                })
        })
        .collect()
}

/// A change that has been worked out on a copy of the workflow and has not
/// taken effect.
pub(crate) struct Prepared {
    pub workflow: Workflow,
    pub effects: Vec<edit::EditEffect>,
}

impl Prepared {
    /// Applies one more command; returns what it did.
    pub fn apply(
        &mut self,
        registry: &Registry,
        command: EditCommand,
    ) -> Result<&edit::EditEffect, EditError> {
        let effect = edit::apply(&mut self.workflow, registry, command)?;
        self.effects.push(effect);
        // Just pushed.
        self.effects.last().ok_or(EditError::NotAGraphCommand)
    }
}

/// Whether the file of a document is still what the session read or wrote.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DiskStatus {
    /// The document has no file yet.
    Unsaved,
    Unchanged,
    /// Another program changed the file; `actual` is the hash of its bytes
    /// now (`fnv1a64:…`).
    Modified {
        actual: String,
    },
    /// The file no longer exists. Saving creates it again.
    Missing,
}

/// How far the run in progress has come. Counts of what has happened; a
/// run does not know how much is left, so there is no percentage.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct RunProgressView {
    /// Nodes that have started executing, at every depth.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub operations: u64,
    /// Loop iterations that have started.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub iterations: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub elapsed_ms: u64,
    /// Whether cancellation has been requested.
    pub cancelling: bool,
}

/// A run that has been prepared but not executed. It owns everything it
/// needs, so [`RunJob::execute`] can be called on another thread without
/// holding the session.
pub struct RunJob {
    document: u64,
    revision: u64,
    inputs_revision: u64,
    /// Which run of the session this is; only the latest one is stored.
    sequence: u64,
    executor: Executor,
    inputs: BTreeMap<InterfaceId, Value>,
    options: RunOptions,
    record: Option<(Workflow, Arc<Registry>, RecordingPolicy)>,
}

/// What a run was given: its inputs and configuration variables.
type Given = (Vec<(InterfaceId, Value)>, Vec<(VariableId, Value)>);

/// The raw result of [`RunJob::execute`], to be handed back to
/// [`Session::finish_run`].
pub struct RunOutcome {
    document: u64,
    revision: u64,
    inputs_revision: u64,
    sequence: u64,
    report: ExecutionReport,
    outputs: Vec<(NodeId, PortId, Value)>,
    /// What the run was given: inputs and configuration variables.
    given: Given,
    recording: Option<Recording>,
}

impl RunOutcome {
    /// What happened, if [`RunRequest::record`] asked for it: a person may
    /// keep it whatever becomes of the outcome.
    pub fn recording(&mut self) -> Option<Recording> {
        self.recording.take()
    }

    pub fn report(&self) -> &ExecutionReport {
        &self.report
    }

    pub(crate) fn node_facts(&self) -> BTreeMap<NodeId, crate::difference::NodeFacts> {
        crate::difference::node_facts(&self.report, &self.outputs)
    }
}

impl RunJob {
    /// Executes the workflow with the engine. Blocks until it finishes.
    pub fn execute(mut self) -> RunOutcome {
        let mut collector = Collected::default();
        let report = self
            .executor
            .run_observed(&self.inputs, &self.options, &mut collector);
        let recording = self.record.map(|(workflow, registry, policy)| {
            let run = Recorded {
                workflow: &workflow,
                revision: Some(self.revision),
                registry: &registry,
                inputs: &self.inputs,
                options: &self.options,
                report: &report,
                values: &collector.0,
            };
            Recording::of(&run, policy)
        });
        let given = (
            self.inputs.into_iter().collect(),
            (self.options.variables.iter())
                .map(|(id, value)| (id.clone(), value.clone()))
                .collect(),
        );
        RunOutcome {
            document: self.document,
            revision: self.revision,
            inputs_revision: self.inputs_revision,
            sequence: self.sequence,
            report,
            outputs: collector.0,
            given,
            recording,
        }
    }
}

/// Values for one run that are not part of the document
/// ([`Session::begin_run_with`]).
#[derive(Clone, Debug, Default)]
pub struct RunRequest {
    /// Run inputs, decoded against the declared types; they take precedence
    /// over the layout's run inputs.
    pub inputs: BTreeMap<InterfaceId, Literal>,
    /// Values of configuration variables for this run.
    pub variables: BTreeMap<VariableId, Literal>,
    pub budget: Budget,
    /// Stops the run when cancelled; a new token when absent.
    pub cancel: Option<CancellationToken>,
    /// Runs under a debugger: breakpoints, pause and stepping
    /// (`docs/debugging.md`).
    pub debug: Option<Arc<ov_engine::DebugControl>>,
    /// How much diagnostic output nodes produce (ADR 0045): `Full` by
    /// default, as an editor shows everything.
    pub diagnostics: ov_core::DiagnosticLevel,
    /// Uses what earlier runs of this session computed where nothing it
    /// depends on has changed (ADR 0075). The results are the same; nodes
    /// with effects or state always run.
    pub reuse: bool,
    /// Only these nodes and what they depend on run; `None`: all.
    pub target: Option<std::collections::BTreeSet<NodeId>>,
    /// Whether nodes with effects run.
    pub effects: ov_engine::EffectPolicy,
    /// How many steps may run at the same time; 0: as many as the process
    /// has threads for.
    pub threads: usize,
    /// Keeps what happens ([`RunOutcome::recording`], ADR 0078).
    pub record: Option<RecordingPolicy>,
}

/// How much the results a session keeps for [`RunRequest::reuse`] may hold.
const REUSE_LIMIT: u64 = 512 << 20;

/// One open workflow document with its layout, history and last run.
///
/// The session owns the authoritative [`Workflow`]. It has no dependency on
/// any GUI toolkit; a desktop shell, a test or a script drive it the same way.
pub struct Session {
    registry: Arc<Registry>,
    workflow: Workflow,
    /// The workflow as it is on disk (or the empty workflow if never saved).
    baseline: Workflow,
    layout: Layout,
    layout_baseline: Layout,
    layout_warning: Option<String>,
    /// Format version of the file the document was read from, if older than
    /// the current one and not saved since.
    migrated_from: Option<u32>,
    path: Option<PathBuf>,
    /// The folder relative files are found in, for a copy that has no file
    /// of its own ([`Session::fork`]).
    origin: Option<PathBuf>,
    /// Hash of the bytes of the workflow file as this session last read or
    /// wrote them (`ov_engine::file_hash`). A save compares it with the
    /// file first, so that a change made by another program is not
    /// silently overwritten.
    disk_hash: Option<String>,
    revision: u64,
    /// See [`DocumentState::results_revision`].
    results_revision: u64,
    /// Incremented whenever a different document becomes current.
    document: u64,
    /// One history for the person: document edits and deliberate layout
    /// changes (moves, collapsing, groups, comments), most recent last.
    undo: Vec<Step>,
    redo: Vec<Step>,
    images: ImageStore,
    /// Handles of the images of the last [`PauseView`].
    pause_images: Vec<ImageHandle>,
    /// Raster overlays stored for the current run or pause (count, bytes):
    /// bounded by [`MAX_RASTER_OVERLAYS`] and [`MAX_RASTER_BYTES`].
    raster_budget: (usize, usize),
    last_run: Option<RunView>,
    /// What the last run made and was given, for expressions typed against
    /// it ([`Session::evaluate_expression`]). Released with its results.
    last: Option<Arc<KeptRun>>,
    /// What the document gave before the last change that can change results
    /// ([`Session::result_before`]), at most `before_bytes` of it.
    before: Option<Arc<KeptRun>>,
    before_bytes: u64,
    /// The result before as it was shown, and its images.
    before_view: Option<ResultBefore>,
    before_images: Vec<ImageHandle>,
    /// What the last change that can change results was.
    before_changes: Vec<Change>,
    /// Stops the comparison in progress ([`LastChangeJob`]).
    comparing: CancellationToken,
    /// The workflow the latest run was begun with, and the one the last run
    /// that ended is of.
    begun: Option<Workflow>,
    ran: Option<Workflow>,
    /// Values of the last run that can be saved as files (a resource format
    /// is registered for their type), by node and port. Released with the
    /// run's other results.
    exportable: BTreeMap<(String, PortId), Value>,
    /// Outputs of the last run that have plots (ADR 0043), kept until the
    /// next run finishes so that plots are computed when asked for.
    plottable: BTreeMap<(String, PortId), Value>,
    /// Outputs of the last run that map an image's frame to a physical
    /// plane: what shapes drawn on its images can be measured through.
    mappings: BTreeMap<(String, PortId), MappingValue>,
    cancel: Option<CancellationToken>,
    /// The counters of the run in progress.
    progress: Option<(std::time::Instant, Arc<ov_engine::RunProgress>)>,
    resources: Resources,
    inputs_revision: u64,
    /// The number of runs begun; a run that is not the latest is obsolete.
    runs_begun: u64,
    /// What runs computed, for those that may use it again.
    cache: Arc<ov_engine::Cache>,
    /// The number of previews begun, what stops the latest, and the images
    /// shown for it.
    previews_begun: u64,
    preview_cancel: Option<CancellationToken>,
    preview_images: Vec<ImageHandle>,
}

impl Session {
    /// What the results kept for [`RunRequest::reuse`] hold and did so far.
    pub fn reuse_statistics(&self) -> ov_engine::CacheStatistics {
        self.cache.statistics()
    }

    /// Forgets the results of earlier runs.
    pub fn forget_results(&self) {
        self.cache.clear();
    }

    /// The document as a save writes it: with `requires` brought up to date
    /// from the registry (see [`ov_engine::requirements`]). For writers
    /// that do not go through [`Session::save`].
    pub fn workflow_to_save(&self) -> Workflow {
        let mut workflow = self.workflow.clone();
        workflow.requires = ov_engine::requirements::requirements(&workflow, &self.registry);
        workflow
    }

    /// Starts with a new, empty, unsaved workflow.
    pub fn new(registry: Arc<Registry>) -> Self {
        let workflow = Workflow::new("Untitled");
        Self {
            registry,
            baseline: workflow.clone(),
            workflow,
            layout: Layout::default(),
            layout_baseline: Layout::default(),
            layout_warning: None,
            migrated_from: None,
            path: None,
            origin: None,
            disk_hash: None,
            revision: 0,
            results_revision: 0,
            document: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            images: ImageStore::default(),
            pause_images: Vec::new(),
            raster_budget: (0, 0),
            last_run: None,
            last: None,
            before: None,
            before_bytes: MAX_BEFORE_BYTES,
            before_view: None,
            before_images: Vec::new(),
            before_changes: Vec::new(),
            comparing: CancellationToken::new(),
            begun: None,
            ran: None,
            exportable: BTreeMap::new(),
            plottable: BTreeMap::new(),
            mappings: BTreeMap::new(),
            cancel: None,
            progress: None,
            resources: Resources::new(),
            inputs_revision: 0,
            runs_begun: 0,
            cache: Arc::new(ov_engine::Cache::new(REUSE_LIMIT)),
            previews_begun: 0,
            preview_cancel: None,
            preview_images: Vec::new(),
        }
    }

    /// A copy of the document to work on without touching this one: the same
    /// workflow, run values and extensions, files found in the same folder,
    /// and results computed here are used again there. It has no file, so
    /// saving it cannot replace this one's, and none of the resources nodes
    /// with effects act on.
    pub fn fork(&self) -> Self {
        let mut fork = Self::new(Arc::clone(&self.registry));
        fork.workflow = self.workflow.clone();
        fork.baseline = self.workflow.clone();
        fork.layout = self.layout.clone();
        fork.layout_baseline = self.layout.clone();
        fork.origin = self.folder().map(Path::to_path_buf);
        fork.cache = Arc::clone(&self.cache);
        fork
    }

    /// A document that is not in a file: what it refers to is found in
    /// `folder`.
    pub(crate) fn of_workflow(
        registry: Arc<Registry>,
        workflow: Workflow,
        folder: Option<PathBuf>,
    ) -> Self {
        let mut session = Self::new(registry);
        session.baseline = workflow.clone();
        session.workflow = workflow;
        session.origin = folder;
        session
    }

    /// The values runs of this copy are given, as part of what it was
    /// opened with: nothing is unsaved because of them.
    pub(crate) fn start_with_values(
        &mut self,
        inputs: BTreeMap<InterfaceId, Literal>,
        variables: BTreeMap<VariableId, Literal>,
    ) {
        self.layout.run_inputs = inputs;
        self.layout.run_variables = variables;
        self.layout_baseline = self.layout.pruned_for(&self.workflow);
        self.inputs_revision += 1;
    }

    /// What is shown is kept somewhere other than a workflow file (the copy
    /// of an experiment): nothing is unsaved any more.
    pub(crate) fn mark_kept(&mut self) {
        self.baseline = self.workflow.clone();
        self.layout_baseline = self.layout.pruned_for(&self.workflow);
    }

    /// Puts another workflow in place of the document's, in a copy.
    pub(crate) fn put_workflow(&mut self, workflow: Workflow) {
        self.workflow = workflow;
        self.revision += 1;
        self.results_revision = self.revision;
    }

    pub(crate) fn resources(&self) -> Resources {
        self.resources.clone()
    }

    /// Where relative files of the document are found.
    pub(crate) fn folder(&self) -> Option<&Path> {
        (self.path.as_deref())
            .and_then(Path::parent)
            .or(self.origin.as_deref())
    }

    /// What the nodes of every run started from this session can act on
    /// outside the workflow. The application decides this, not the
    /// document: a workflow cannot reach what was not provided here.
    pub fn set_resources(&mut self, resources: Resources) {
        self.resources = resources;
        self.inputs_revision += 1;
    }

    /// Gives images handles that follow `first`, for a host that keeps several
    /// sessions and tells their images apart by the handle alone.
    pub fn number_images_from(&mut self, first: u64) {
        self.images.number_from(first);
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    /// All registered extensions, types and node definitions.
    pub fn catalog(&self) -> Catalog {
        let structures: BTreeMap<NodeTypeId, &TypeId> = (self.registry.types())
            .filter(|ty| matches!(ty.kind, TypeKind::Struct { .. }))
            .flat_map(|ty| {
                let nodes = [struct_make_node_id(ty), struct_fields_node_id(ty)];
                nodes.into_iter().flatten().map(move |node| (node, &ty.id))
            })
            .collect();
        Catalog {
            extensions: self.registry.extensions().cloned().collect(),
            types: self.registry.types().cloned().collect(),
            nodes: self
                .registry
                .nodes()
                .map(|node| CatalogNode {
                    definition: node.definition.clone(),
                    extension: node.extension.clone(),
                    structure: (structures.get(&node.definition.id)).map(|ty| (*ty).clone()),
                })
                .collect(),
            functions: self
                .registry
                .functions()
                .map(|function| CatalogFunction {
                    signature: function.definition.signature(),
                    definition: function.definition.clone(),
                    extension: function.extension.clone(),
                })
                .collect(),
            expression_language: expression_language(),
            operations: edit::operations(),
            agent_tools: self.registry.agent_tools().collect(),
            capabilities: self
                .registry
                .declared_capabilities()
                .map(|(extension, capability)| CatalogCapability {
                    capability: capability.clone(),
                    extension: extension.clone(),
                })
                .collect(),
            backends: self.registry.inference_backends().reports(),
            resource_formats: self
                .registry
                .resource_formats()
                .map(|f| CatalogResourceFormat {
                    ty: f.ty.clone(),
                    format: f.format.clone(),
                })
                .collect(),
            data: self.registry.data().describe(),
        }
    }

    /// Checks `text` as the expression of `target` with the real compiler,
    /// on a copy of the workflow. Editors call this while the user types;
    /// they do not parse or type expressions themselves.
    pub fn check_expression(
        &self,
        target: &ExpressionTarget,
        text: &str,
    ) -> Result<ExpressionCheck, SessionError> {
        self.check_expression_in(None, target, text)
    }

    /// Like [`Session::check_expression`], for a place in the graph of a
    /// subgraph (`None`: the workflow's own graph).
    pub fn check_expression_in(
        &self,
        subgraph: Option<&SubgraphId>,
        target: &ExpressionTarget,
        text: &str,
    ) -> Result<ExpressionCheck, SessionError> {
        let graph = self.workflow.graph_of(subgraph).ok_or_else(|| {
            EditError::UnknownSubgraph(
                subgraph
                    .cloned()
                    .unwrap_or_else(|| SubgraphId::from_static("unknown")),
            )
        })?;
        let binding = Binding::Expression(text.to_owned());
        let command = match target {
            ExpressionTarget::Input { node, port } => EditCommand::SetBinding {
                node: node.clone(),
                port: port.clone(),
                binding: Some(binding.clone()),
            },
            ExpressionTarget::Variable { variable } => {
                let mut declaration = graph
                    .variables
                    .get(variable)
                    .cloned()
                    .ok_or_else(|| EditError::UnknownVariable(variable.clone()))?;
                declaration.source = Some(binding.clone());
                EditCommand::SetVariable {
                    id: variable.clone(),
                    variable: declaration,
                }
            }
        };
        let mut trial = self.workflow.clone();
        edit::apply(&mut trial, &self.registry, scoped(subgraph, command))?;
        let compiled = compile(&trial, &self.registry);
        let before = compile(&self.workflow, &self.registry).diagnostics;
        let (node_types, variable_expressions) = match subgraph {
            None => (&compiled.node_types, &compiled.variable_expressions),
            Some(id) => match compiled.subgraphs.get(id) {
                Some(analysis) => (&analysis.node_types, &analysis.variable_expressions),
                None => (&compiled.node_types, &compiled.variable_expressions),
            },
        };

        let here = |diagnostic: &Diagnostic| {
            diagnostic.location.subgraph.as_ref() == subgraph
                && match target {
                    ExpressionTarget::Input { node, port } => {
                        diagnostic.location.node.as_ref() == Some(node)
                            && diagnostic.location.port.as_ref() == Some(port)
                    }
                    ExpressionTarget::Variable { variable } => {
                        diagnostic.location.variable.as_ref() == Some(variable)
                    }
                }
        };
        // A cycle is reported at one of its members, not necessarily here.
        let caused = |diagnostic: &Diagnostic| {
            matches!(diagnostic.code, "cycle" | "variable-cycle") && !before.contains(diagnostic)
        };
        let problems: Vec<ExpressionProblem> = compiled
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.is_error() && (here(diagnostic) || caused(diagnostic)))
            .map(|diagnostic| expression_problem(diagnostic, text))
            .collect();
        let (ty, expected) = match target {
            ExpressionTarget::Input { node, port } => {
                let types = node_types.get(node);
                (
                    types.and_then(|types| types.expressions.get(port).cloned()),
                    types.and_then(|types| types.inputs.get(port).cloned()),
                )
            }
            ExpressionTarget::Variable { variable } => (
                variable_expressions.get(variable).cloned(),
                graph.variables.get(variable).map(|decl| decl.ty.clone()),
            ),
        };
        let read = binding_dependencies(&binding);
        Ok(ExpressionCheck {
            valid: problems.is_empty(),
            ty,
            expected,
            problems,
            variables: read.variables.into_iter().collect(),
            inputs: read.inputs.into_iter().collect(),
            nodes: read.nodes.into_iter().collect(),
        })
    }

    pub fn workflow(&self) -> &Workflow {
        &self.workflow
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn is_dirty(&self) -> bool {
        self.workflow != self.baseline
    }

    pub fn is_layout_dirty(&self) -> bool {
        self.layout.pruned_for(&self.workflow) != self.layout_baseline
    }

    /// Whether closing now would lose work: a change of the workflow, or of a
    /// saved one's layout. What part of the canvas is in view is not work.
    pub fn has_unsaved_work(&self) -> bool {
        let without_view = |layout: &Layout| {
            let mut layout = layout.clone();
            layout.viewport = Default::default();
            for graph in layout.subgraphs.values_mut() {
                graph.viewport = Default::default();
            }
            layout
        };
        self.is_dirty()
            || (self.path.is_some()
                && without_view(&self.layout.pruned_for(&self.workflow))
                    != without_view(&self.layout_baseline))
    }

    /// Validates the current workflow.
    pub fn diagnostics(&self) -> Vec<Diagnostic> {
        compile(&self.workflow, &self.registry).diagnostics
    }

    /// The ports a connection starting at the given port could end at
    /// without making the node at its receiving end invalid.
    ///
    /// Each candidate is judged as the real compiler judges it on a copy of
    /// the workflow, so the answer accounts for implicit conversions, generic
    /// inference, capability constraints and cycles exactly as validation
    /// will; pairs alike are compiled once ([`crate::candidates`]). Frontends use it for feedback while a connection is dragged;
    /// they do not judge compatibility themselves.
    pub fn connection_candidates(
        &self,
        node: &NodeId,
        port: &PortId,
        direction: PortDirection,
    ) -> Vec<PortRef> {
        self.connection_candidates_in(None, node, port, direction)
    }

    /// Like [`Session::connection_candidates`], for the graph of a subgraph
    /// (`None`: the workflow's own graph).
    pub fn connection_candidates_in(
        &self,
        subgraph: Option<&SubgraphId>,
        node: &NodeId,
        port: &PortId,
        direction: PortDirection,
    ) -> Vec<PortRef> {
        crate::candidates::candidates(
            &self.workflow,
            &self.registry,
            subgraph,
            node,
            port,
            direction,
        )
    }

    /// A copy of the workflow to ask [`Session::connection_candidates_in`]
    /// with, so that the session can be edited while the answer is worked out.
    pub fn candidate_query(&self) -> crate::candidates::CandidateQuery {
        crate::candidates::CandidateQuery::new(self.workflow.clone(), Arc::clone(&self.registry))
    }

    /// A full snapshot for a frontend.
    pub fn state(&self) -> DocumentState {
        let compiled = compile(&self.workflow, &self.registry);
        let diagnostics = compiled.diagnostics;
        DocumentState {
            node_types: compiled.node_types,
            variable_expressions: compiled.variable_expressions,
            definitions: compiled.definitions,
            bodies: compiled.bodies,
            body_choices: compiled.body_choices,
            interface: compiled.interface,
            subgraphs: compiled.subgraphs,
            functions: crate::function_index(&self.workflow),
            migrated_from: self.migrated_from,
            path: self.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
            revision: self.revision,
            results_revision: self.results_revision,
            inputs_revision: self.inputs_revision,
            recompute: crate::recompute_policy(&self.workflow, &self.registry),
            dirty: self.is_dirty(),
            layout_dirty: self.is_layout_dirty(),
            can_undo: !self.undo.is_empty(),
            can_redo: !self.redo.is_empty(),
            valid: !diagnostics.iter().any(Diagnostic::is_error),
            diagnostics,
            workflow: self.workflow.clone(),
            layout: self.layout.clone(),
            layout_warning: self.layout_warning.clone(),
            waiting: self.waiting(),
        }
    }

    /// Nodes the changes since the last run can reach.
    fn waiting(&self) -> Vec<NodeId> {
        let (Some(last), Some(ran)) = (&self.last, &self.ran) else {
            return Vec::new();
        };
        let nodes = self.workflow.nodes.keys();
        // Other run values may reach any node.
        if last.inputs_revision != self.inputs_revision {
            return nodes.cloned().collect();
        }
        if last.revision >= self.results_revision {
            return Vec::new();
        }
        let affected = crate::patch::summarize(ran, &self.workflow).affected;
        nodes
            .filter(|id| affected.iter().any(|path| path == id.as_str()))
            .cloned()
            .collect()
    }

    /// Replaces the current document. Unsaved changes are discarded; callers
    /// decide whether to ask the user first.
    fn replace_document(&mut self, workflow: Workflow, layout: Layout, path: Option<PathBuf>) {
        self.baseline = workflow.clone();
        self.workflow = workflow;
        self.layout_baseline = layout.pruned_for(&self.workflow);
        self.layout = layout;
        self.path = path;
        self.origin = None;
        self.revision += 1;
        self.results_revision = self.revision;
        self.document += 1;
        self.undo.clear();
        self.redo.clear();
        // Pinned images belong to the document's work: they go with it.
        self.images.clear_all();
        self.last_run = None;
        self.last = None;
        self.before = None;
        self.before_view = None;
        self.before_images.clear();
        self.before_changes.clear();
        self.comparing.cancel();
        self.begun = None;
        self.ran = None;
        self.exportable.clear();
        self.plottable.clear();
        self.mappings.clear();
        if let Some(cancel) = self.cancel.take() {
            cancel.cancel();
        }
        self.preview_images.clear();
        self.end_previews();
    }

    /// Discards the current document and starts an empty one.
    pub fn new_document(&mut self) {
        self.layout_warning = None;
        self.migrated_from = None;
        self.disk_hash = None;
        self.replace_document(Workflow::new("Untitled"), Layout::default(), None);
    }

    /// Closing leaves the session with an empty document; images and results
    /// of the closed document are released.
    pub fn close_document(&mut self) {
        self.new_document();
    }

    /// Opens a workflow file and its layout sidecar. If the workflow cannot
    /// be loaded the current document stays open and untouched. A missing or
    /// unusable layout is replaced by a generated one.
    pub fn open(&mut self, path: &Path) -> Result<(), SessionError> {
        let text = std::fs::read_to_string(path).map_err(|source| WorkflowFileError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        let (workflow, migration) = Workflow::from_json_migrating(&text)?;
        let hash = ov_engine::fnv1a64(text.as_bytes());
        let (mut layout, warning, on_disk) = match Layout::load(&layout_path(path)) {
            LayoutLoad::Loaded(layout) => (layout.clone(), None, Some(layout)),
            LayoutLoad::Missing => (Layout::default(), None, None),
            LayoutLoad::Unusable(reason) => (
                Layout::default(),
                Some(format!(
                    "The layout file could not be used ({reason}). Node positions were generated; saving will replace the file."
                )),
                None,
            ),
        };
        layout.place_missing_nodes(&workflow, &|node| {
            defined_ports(&self.registry, &workflow, node)
        });
        self.layout_warning = warning;
        self.migrated_from = migration.map(|migration| migration.from);
        self.replace_document(workflow, layout, Some(path.to_path_buf()));
        self.disk_hash = Some(hash);
        // Generated positions are not on disk yet: report the layout as
        // unsaved unless the file already matched.
        self.layout_baseline = match on_disk {
            Some(layout) => layout.pruned_for(&self.workflow),
            None => Layout::default(),
        };
        Ok(())
    }

    /// The workflow as it was last read or written.
    pub fn saved_workflow(&self) -> &Workflow {
        &self.baseline
    }

    /// What the document has that it had not when it was last read or
    /// written, or that the workflow file `with` has not; and the command
    /// that takes each change back. Changes nothing.
    pub fn changes(&self, with: Option<&Path>) -> Result<DocumentChanges, SessionError> {
        let here = self.layout.pruned_for(&self.workflow);
        let mut changes = match with {
            None => document_changes(
                (&self.baseline, &self.layout_baseline),
                (&self.workflow, &here),
                &self.registry,
            ),
            Some(path) => {
                let text =
                    std::fs::read_to_string(path).map_err(|source| WorkflowFileError::Read {
                        path: path.to_path_buf(),
                        source,
                    })?;
                let (workflow, _) = Workflow::from_json_migrating(&text)?;
                let layout = match Layout::load(&layout_path(path)) {
                    LayoutLoad::Loaded(layout) => layout.pruned_for(&workflow),
                    // Nothing is said of a canvas that is not known.
                    LayoutLoad::Missing | LayoutLoad::Unusable(_) => here.clone(),
                };
                document_changes(
                    (&workflow, &layout),
                    (&self.workflow, &here),
                    &self.registry,
                )
            }
        };
        changes.revision = self.revision;
        changes.with = (with.or(self.path())).map(|path| path.display().to_string());
        Ok(changes)
    }

    /// Starts a workflow from a template: the workflow file `template` (and
    /// its layout sidecar, if any) is read, never written, and its content
    /// is saved as `target`, a file that must not exist yet, which becomes
    /// the open document. Identifiers are those of the template; relative
    /// paths in it now resolve against `target`'s folder. An older template
    /// is migrated in memory and the new file is in the current format.
    ///
    /// Nothing changes when the template cannot be read or `target`
    /// exists (`file_exists`). If writing `target` fails, the template's
    /// content stays open as an unsaved document.
    pub fn new_from_template(
        &mut self,
        template: &Path,
        target: &Path,
    ) -> Result<(), SessionError> {
        if target.exists() {
            return Err(SessionError::FileExists(target.to_path_buf()));
        }
        let text = std::fs::read_to_string(template).map_err(|source| WorkflowFileError::Read {
            path: template.to_path_buf(),
            source,
        })?;
        let (workflow, _) = Workflow::from_json_migrating(&text)?;
        let mut layout = match Layout::load(&layout_path(template)) {
            LayoutLoad::Loaded(layout) => layout,
            LayoutLoad::Missing | LayoutLoad::Unusable(_) => Layout::default(),
        };
        layout.place_missing_nodes(&workflow, &|node| {
            defined_ports(&self.registry, &workflow, node)
        });
        self.layout_warning = None;
        self.migrated_from = None;
        self.disk_hash = None;
        self.replace_document(workflow, layout, None);
        self.layout_baseline = Layout::default();
        self.save(Some(target))
    }

    /// Saves the workflow and its layout. With `path`, saves under a new
    /// name ("save as"). Each file is written only if its content changed or
    /// it does not exist, so layout-only changes never touch the workflow
    /// file.
    ///
    /// Saving to the document's own file is refused with
    /// [`SessionError::ExternallyModified`] when the file is no longer
    /// what this session read or wrote; see [`Session::save_overwriting`].
    pub fn save(&mut self, path: Option<&Path>) -> Result<(), SessionError> {
        self.save_with(path, false)
    }

    /// Saves like [`Session::save`] but replaces the file even if another
    /// program changed it. Only for when the person or program has decided
    /// that their version wins.
    pub fn save_overwriting(&mut self, path: Option<&Path>) -> Result<(), SessionError> {
        self.save_with(path, true)
    }

    fn save_with(&mut self, path: Option<&Path>, overwrite: bool) -> Result<(), SessionError> {
        let target = match (path, &self.path) {
            (Some(path), _) => path.to_path_buf(),
            (None, Some(path)) => path.clone(),
            (None, None) => return Err(SessionError::NoPath),
        };
        let relocated = self.path.as_deref() != Some(target.as_path());
        if !relocated && !overwrite {
            // Checked as late as possible, but not atomically with the
            // write: a change made between this check and the rename
            // below is lost (docs/transactions.md, "Files changed by
            // other programs").
            if let DiskStatus::Modified { actual } = self.disk_status_of(&target)? {
                return Err(SessionError::ExternallyModified {
                    path: target,
                    expected: self.disk_hash.clone(),
                    actual,
                });
            }
        }

        if let (Some(version), false) = (self.migrated_from, relocated) {
            // The file on disk is in an older format. Keep it: the first
            // save after a migration never destroys the original.
            let backup = backup_path(&target, version);
            if target.exists() && !backup.exists() {
                std::fs::copy(&target, &backup).map_err(|source| WorkflowFileError::Write {
                    path: backup.clone(),
                    source,
                })?;
            }
        }
        let rewritten = relocated
            || self.is_dirty()
            || self.migrated_from.is_some()
            || !target.exists()
            || (overwrite && self.disk_status_of(&target)? != DiskStatus::Unchanged);
        if rewritten {
            self.workflow.requires =
                ov_engine::requirements::requirements(&self.workflow, &self.registry);
            let text = self.workflow.to_json()?;
            ov_engine::write_replacing(&target, &text).map_err(|source| {
                WorkflowFileError::Write {
                    path: target.clone(),
                    source,
                }
            })?;
            self.disk_hash = Some(ov_engine::fnv1a64(text.as_bytes()));
        }
        self.migrated_from = None;
        self.baseline = self.workflow.clone();
        self.path = Some(target.clone());

        let layout_file = layout_path(&target);
        let layout = self.layout.pruned_for(&self.workflow);
        if relocated || layout != self.layout_baseline || !layout_file.exists() {
            let write_error = |message: String| SessionError::LayoutWrite {
                path: layout_file.clone(),
                message,
            };
            let text = layout.to_json().map_err(|e| write_error(e.to_string()))?;
            std::fs::write(&layout_file, text).map_err(|e| write_error(e.to_string()))?;
        }
        self.layout_baseline = layout;
        self.layout_warning = None;
        Ok(())
    }

    /// Whether the document's file is still what this session last read or
    /// wrote. A program that changed it (`ov patch`, an editor, a version
    /// control checkout) makes it `Modified`; the desktop asks on focus and
    /// before saving.
    pub fn disk_status(&self) -> Result<DiskStatus, SessionError> {
        match &self.path {
            Some(path) => self.disk_status_of(path),
            None => Ok(DiskStatus::Unsaved),
        }
    }

    fn disk_status_of(&self, path: &Path) -> Result<DiskStatus, SessionError> {
        let actual = ov_engine::file_hash(path).map_err(|error| SessionError::DiskRead {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;
        Ok(match actual {
            None => DiskStatus::Missing,
            Some(actual) if Some(&actual) == self.disk_hash.as_ref() => DiskStatus::Unchanged,
            Some(actual) => DiskStatus::Modified { actual },
        })
    }

    /// Replaces the workflow with what its file says now, as one change
    /// that can be undone: undo brings back the version that was shown,
    /// including edits that were not saved, so reloading loses nothing.
    /// The layout is kept; nodes it does not know get positions. Returns
    /// whether the workflow changed.
    pub fn reload(&mut self) -> Result<bool, SessionError> {
        let path = self.path.clone().ok_or(SessionError::NoPath)?;
        let text = std::fs::read_to_string(&path).map_err(|source| WorkflowFileError::Read {
            path: path.clone(),
            source,
        })?;
        let (workflow, migration) = Workflow::from_json_migrating(&text)?;
        self.disk_hash = Some(ov_engine::fnv1a64(text.as_bytes()));
        self.migrated_from = migration.map(|migration| migration.from);
        self.baseline = workflow.clone();
        let registry = self.registry.clone();
        self.layout
            .place_missing_nodes(&workflow, &|node| defined_ports(&registry, &workflow, node));
        if workflow == self.workflow {
            return Ok(false);
        }
        let previous = std::mem::replace(&mut self.workflow, workflow);
        self.changed_from(&previous);
        self.undo.push(Step::Document(Box::new(previous)));
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
        Ok(true)
    }

    /// Applies one edit command. On success the revision increases and the
    /// previous workflow becomes an undo step; a command that changes nothing
    /// leaves revision and history alone. On error nothing changes.
    pub fn apply(&mut self, command: EditCommand) -> Result<(), SessionError> {
        self.transact(None, vec![command])
    }

    /// Applies several edit commands as one change: either all of them take
    /// effect, as a single revision and a single undo step, or — if any is
    /// rejected — none does. Each command sees the result of those before
    /// it, so a batch can add a node and then connect it.
    ///
    /// With `expected_revision`, the batch is refused (`StaleRevision`)
    /// unless the document is still at that revision. A client that works
    /// from a state it read earlier, such as an automated agent editing
    /// alongside a person, passes the revision of that state so that it
    /// never edits a document it has not seen.
    pub fn transact(
        &mut self,
        expected_revision: Option<u64>,
        commands: Vec<EditCommand>,
    ) -> Result<(), SessionError> {
        if let Some(expected) = expected_revision {
            if expected != self.revision {
                return Err(SessionError::StaleRevision {
                    expected,
                    actual: self.revision,
                });
            }
        }
        let prepared = self.prepare(commands)?;
        self.commit(prepared);
        Ok(())
    }

    /// Like [`Session::transact`], for a change other nodes make room for:
    /// `moves` gives those of the graph of `subgraph` another place, in the
    /// same undo step. Where a node that the batch adds stands is in its
    /// command.
    pub fn transact_moving(
        &mut self,
        expected_revision: Option<u64>,
        commands: Vec<EditCommand>,
        subgraph: Option<&SubgraphId>,
        moves: BTreeMap<NodeId, Position>,
    ) -> Result<(), SessionError> {
        let steps = self.revision;
        self.transact(expected_revision, commands)?;
        if moves.is_empty() || self.revision == steps {
            return Ok(());
        }
        let placed = self.layout.nodes_of(subgraph);
        let places = moves
            .into_iter()
            .filter_map(|(node, position)| {
                let before = placed.and_then(|nodes| nodes.get(&node))?;
                let place = NodeLayout {
                    collapsed: before.collapsed,
                    ..to_node_layout(position)
                };
                Some((subgraph.cloned(), node, place))
            })
            .collect();
        let before = self.stand(places);
        // The edit is the last step, whatever it was made of.
        if let Some(Step::Document(workflow)) = self.undo.pop() {
            self.undo.push(Step::Moved(workflow, before));
        }
        Ok(())
    }

    /// Gives nodes their places and returns those they had.
    fn stand(&mut self, places: Vec<Standing>) -> Vec<Standing> {
        let layout = &mut self.layout;
        places
            .into_iter()
            .filter_map(|(subgraph, node, place)| {
                let nodes = layout.nodes_mut(subgraph.as_ref());
                let before = nodes.insert(node.clone(), place)?;
                Some((subgraph, node, before))
            })
            .collect()
    }

    /// Applies commands to a copy of the workflow. Nothing of the session
    /// changes; the result takes effect through [`Session::commit`].
    pub(crate) fn prepare(&self, commands: Vec<EditCommand>) -> Result<Prepared, EditError> {
        let mut prepared = Prepared {
            workflow: self.workflow.clone(),
            effects: Vec::new(),
        };
        for command in commands {
            prepared.apply(&self.registry, command)?;
        }
        Ok(prepared)
    }

    /// Makes a prepared change the state of the document: one revision and
    /// one undo step. Returns whether the workflow changed.
    pub(crate) fn commit(&mut self, prepared: Prepared) -> bool {
        let Prepared {
            workflow: edited,
            effects,
        } = prepared;
        for effect in effects {
            // The old entries stay, so that an undo finds them; what names
            // nothing is not written to the file.
            if let Some((None, from, to)) = effect.renamed {
                if let Some(value) = self.layout.run_variables.get(&from).cloned() {
                    self.layout.run_variables.insert(to, value);
                }
            }
            if let Some((from, to)) = effect.renamed_input {
                if let Some(value) = self.layout.run_inputs.get(&from).cloned() {
                    self.layout.run_inputs.insert(to, value);
                }
            }
            // A renamed node keeps its place and its groups; the old entries
            // stay for an undo.
            if let Some((subgraph, from, to)) = &effect.renamed_node {
                let nodes = self.layout.nodes_mut(subgraph.as_ref());
                if let Some(place) = nodes.get(from).copied() {
                    nodes.insert(to.clone(), place);
                }
                if subgraph.is_none() {
                    for group in self.layout.groups.values_mut() {
                        if group.nodes.contains(from) {
                            group.nodes.insert(to.clone());
                        }
                    }
                }
            }
            let Some((subgraph, node, position)) = effect.added else {
                continue;
            };
            let exists = edited
                .graph_of(subgraph.as_ref())
                .is_some_and(|graph| graph.nodes.contains_key(&node));
            if !exists {
                continue;
            }
            // Extracted nodes keep their arrangement in the new subgraph,
            // and the call takes the place of the topmost of them. Their
            // old entries stay, so that an undo finds them where they were.
            let mut taken_over = None;
            if let Some((target, nodes)) = &effect.extracted {
                let placed: Vec<(NodeId, NodeLayout)> = self
                    .layout
                    .nodes_of(subgraph.as_ref())
                    .map(|layout| {
                        nodes
                            .iter()
                            .filter_map(|id| Some((id.clone(), *layout.get(id)?)))
                            .collect()
                    })
                    .unwrap_or_default();
                let left = placed.iter().map(|(_, node)| node.x).min();
                let top = placed.iter().map(|(_, node)| node.y).min();
                if let (Some(left), Some(top)) = (left, top) {
                    let inside = self.layout.nodes_mut(Some(target));
                    for (id, node) in placed {
                        inside.insert(
                            id,
                            NodeLayout {
                                x: node.x.saturating_sub(left),
                                y: node.y.saturating_sub(top),
                                collapsed: node.collapsed,
                            },
                        );
                    }
                    taken_over = Some(NodeLayout {
                        x: left,
                        y: top,
                        collapsed: false,
                    });
                }
            }
            // Nodes added without a position go below everything placed so
            // far, including the nodes this batch has just placed.
            let placed = match (position, taken_over) {
                (Some(position), _) => to_node_layout(position),
                (None, Some(place)) => place,
                (None, None) => self.free_position(&edited, subgraph.as_ref()),
            };
            self.layout
                .nodes_mut(subgraph.as_ref())
                .insert(node, placed);
        }
        if edited == self.workflow {
            return false;
        }
        let previous = std::mem::replace(&mut self.workflow, edited);
        self.changed_from(&previous);
        self.undo.push(Step::Document(Box::new(previous)));
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
        true
    }

    /// A position below everything already placed.
    fn free_position(&self, workflow: &Workflow, subgraph: Option<&SubgraphId>) -> NodeLayout {
        let lowest = match (self.layout.nodes_of(subgraph), workflow.graph_of(subgraph)) {
            (Some(placed), Some(graph)) => placed
                .iter()
                .filter_map(|(id, node)| {
                    let instance = graph.nodes.get(id)?;
                    let height = crate::layout::row_height(
                        instance,
                        defined_ports(&self.registry, workflow, instance),
                    );
                    Some(node.y.saturating_add(height))
                })
                .max(),
            _ => None,
        };
        NodeLayout {
            x: 0,
            y: lowest.unwrap_or(0),
            collapsed: false,
        }
    }

    /// Reverts the most recent change: a document edit, or a deliberate
    /// layout change (moving nodes, collapsing one, a group, a comment).
    /// Undoing an edit keeps node positions, so an undone removal reappears
    /// where it was; only a document step changes the revision.
    pub fn undo(&mut self) -> Result<(), SessionError> {
        let previous = self.undo.pop().ok_or(SessionError::NothingToUndo)?;
        let current = self.swap(previous);
        self.redo.push(current);
        Ok(())
    }

    pub fn redo(&mut self) -> Result<(), SessionError> {
        let next = self.redo.pop().ok_or(SessionError::NothingToRedo)?;
        let current = self.swap(next);
        self.undo.push(current);
        Ok(())
    }

    /// Counts the change from `previous` to the workflow as it is now.
    fn changed_from(&mut self, previous: &Workflow) {
        self.revision += 1;
        if !computes_the_same(previous, &self.workflow) {
            // Only what the document gave as it was a moment ago is the
            // result before this change.
            let current = self
                .current_run()
                .map(|last| match last.within(self.before_bytes) {
                    Some(bounded) => Arc::new(bounded),
                    None => Arc::clone(last),
                });
            self.forget_before();
            if current.is_some() {
                self.before_changes =
                    compare_workflows(previous, &self.workflow, None, &self.registry).changes;
            }
            self.before = current;
            self.results_revision = self.revision;
        }
    }

    fn forget_before(&mut self) {
        self.comparing.cancel();
        self.before_changes.clear();
        self.before = None;
        self.before_view = None;
        for handle in std::mem::take(&mut self.before_images) {
            self.images.remove(handle);
        }
    }

    /// How many bytes of the result before are kept at most
    /// ([`MAX_BEFORE_BYTES`] unless something else is said), from the next
    /// change on.
    pub fn limit_result_before(&mut self, bytes: u64) {
        self.before_bytes = bytes;
    }

    /// What the document gave before the last change that can change results
    /// (an edit, an undo, a redo), to look at beside what it gives now.
    /// Nothing runs for it. `None` when there is none: the document had not
    /// run as it was then, or has run with other inputs since.
    ///
    /// Its images have handles of their own until the next change or run;
    /// after a run, asking again gives new ones.
    pub fn result_before(&mut self) -> Option<ResultBefore> {
        let before = Arc::clone(self.before.as_ref()?);
        if self.before_view.is_none() {
            let (node_outputs, images) = self.outputs_apart(before.values.outputs.clone());
            self.before_images = images;
            self.before_view = Some(ResultBefore {
                run: RunView {
                    revision: before.revision,
                    inputs_revision: before.inputs_revision,
                    report: before.report.clone(),
                    node_outputs,
                    nested_outputs: BTreeMap::new(),
                },
                left_out: before.left_out.clone(),
            });
        }
        self.before_view.clone()
    }

    /// The last run compared with the result before the last change.
    pub fn difference_from_before(&self) -> Result<RunDifference, SessionError> {
        let refused = |code, message: &str| SessionError::Comparison {
            code,
            message: message.to_owned(),
        };
        let before = (self.before.as_ref()).ok_or_else(|| {
            refused(
                "no-result-before",
                "there is no result from before the last change: the document had not run as it \
                 was then, or has run with other inputs since",
            )
        })?;
        let last = self.current_run().ok_or_else(|| {
            refused(
                "no-current-result",
                "the document has not run since the last change",
            )
        })?;
        compare_runs(before, last, &Reach::default(), &CancellationToken::new())
            .ok_or(SessionError::Superseded)
    }

    /// The last change with both results, to be compared without holding the
    /// session. `None` when there is no result before or none after: that is
    /// no error for one who looks after every run. Nothing runs for it.
    pub fn begin_last_change(&mut self) -> Option<LastChangeJob> {
        let last = Arc::clone(self.current_run()?);
        let kept = Arc::clone(self.before.as_ref()?);
        let before = self.result_before()?;
        self.comparing.cancel();
        self.comparing = CancellationToken::new();
        Some(LastChangeJob {
            changes: self.before_changes.clone(),
            before,
            runs: (kept, last),
            cancel: self.comparing.clone(),
        })
    }

    /// The last run compared with that of `before`: another version of the
    /// workflow, or the same with other values.
    pub fn difference_from(&self, before: &Session) -> Result<RunDifference, SessionError> {
        let (Some(first), Some(second)) = (before.current_run(), self.current_run()) else {
            return Err(SessionError::Comparison {
                code: "no-current-result",
                message: "both have to have run as they are now".to_owned(),
            });
        };
        compare_runs(first, second, &Reach::default(), &CancellationToken::new())
            .ok_or(SessionError::Superseded)
    }

    /// The last run, if it is one of the document as it is now.
    pub(crate) fn current_run(&self) -> Option<&Arc<KeptRun>> {
        (self.last.as_ref()).filter(|last| last.revision >= self.results_revision)
    }

    /// Puts `step` in place and returns what it replaced.
    fn swap(&mut self, step: Step) -> Step {
        match step {
            Step::Document(workflow) => {
                let current = std::mem::replace(&mut self.workflow, *workflow);
                self.changed_from(&current);
                Step::Document(Box::new(current))
            }
            Step::Moved(workflow, places) => {
                let back = self.stand(places);
                let current = std::mem::replace(&mut self.workflow, *workflow);
                self.changed_from(&current);
                Step::Moved(Box::new(current), back)
            }
            Step::Layout(layout) => {
                Step::Layout(Box::new(std::mem::replace(&mut self.layout, *layout)))
            }
        }
    }

    /// Applies an editor-only change. Entries for unknown nodes are ignored.
    /// Moving nodes, collapsing one, groups and comments are steps of the
    /// undo history; the viewport and run values are not.
    pub fn update_layout(&mut self, update: LayoutUpdate) {
        let recorded = update.is_recorded();
        let before = recorded.then(|| self.layout.clone());
        self.update_layout_in(None, update);
        if let Some(before) = before
            && before != self.layout
        {
            self.undo.push(Step::Layout(Box::new(before)));
            if self.undo.len() > UNDO_LIMIT {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
    }

    fn update_layout_in(&mut self, subgraph: Option<&SubgraphId>, update: LayoutUpdate) {
        let Some(graph) = self.workflow.graph_of(subgraph) else {
            return;
        };
        match update {
            LayoutUpdate::Within { subgraph, update } => {
                if !matches!(
                    *update,
                    LayoutUpdate::MoveNodes { .. }
                        | LayoutUpdate::SetViewport { .. }
                        | LayoutUpdate::SetCollapsed { .. }
                        | LayoutUpdate::SetGroup { .. }
                        | LayoutUpdate::SetComment { .. }
                ) {
                    return;
                }
                self.update_layout_in(Some(&subgraph), *update);
            }
            LayoutUpdate::MoveNodes { positions } => {
                let placed = self.layout.nodes_mut(subgraph);
                for (node, position) in positions {
                    if !graph.nodes.contains_key(&node) {
                        continue;
                    }
                    let collapsed = placed.get(&node).is_some_and(|n| n.collapsed);
                    placed.insert(
                        node,
                        NodeLayout {
                            collapsed,
                            ..to_node_layout(position)
                        },
                    );
                }
            }
            LayoutUpdate::SetViewport { viewport } => match subgraph {
                None => self.layout.viewport = viewport.normalized(),
                Some(id) => {
                    self.layout
                        .subgraphs
                        .entry(id.clone())
                        .or_default()
                        .viewport = viewport.normalized();
                }
            },
            LayoutUpdate::SetCollapsed { node, collapsed } => {
                if let Some(entry) = self.layout.nodes_mut(subgraph).get_mut(&node) {
                    entry.collapsed = collapsed;
                }
            }
            LayoutUpdate::SetGroup { id, group } => {
                let kept = group.and_then(|g| g.kept(|n| graph.nodes.contains_key(n)));
                let groups = self.layout.groups_mut(subgraph);
                match kept {
                    Some(group) if !id.is_empty() => {
                        groups.insert(id, group);
                    }
                    _ => {
                        groups.remove(&id);
                    }
                }
            }
            LayoutUpdate::SetComment { id, comment } => {
                let kept = comment.and_then(|c| c.kept());
                let comments = self.layout.comments_mut(subgraph);
                match kept {
                    Some(comment) if !id.is_empty() => {
                        comments.insert(id, comment);
                    }
                    _ => {
                        comments.remove(&id);
                    }
                }
            }
            LayoutUpdate::SetRunInput { id, value } => {
                self.inputs_revision += 1;
                match value {
                    Some(value) => {
                        self.layout.run_inputs.insert(id, value);
                    }
                    None => {
                        self.layout.run_inputs.remove(&id);
                    }
                }
            }
            LayoutUpdate::SetRunVariable { id, value } => {
                self.inputs_revision += 1;
                match value {
                    Some(value) => {
                        self.layout.run_variables.insert(id, value);
                    }
                    None => {
                        self.layout.run_variables.remove(&id);
                    }
                }
            }
        }
    }

    /// Compiles the current workflow and prepares a run using the layout's
    /// run inputs and run variables. Relative paths resolve against the workflow's directory.
    /// Fails if the workflow has errors or a run input does not fit its
    /// declared type.
    pub fn begin_run(&mut self) -> Result<RunJob, SessionError> {
        self.begin_run_with(&RunRequest::default())
    }

    /// Like [`Session::begin_run`], with values for this run only: inputs
    /// and configuration variables of `request` take precedence over the
    /// layout's, the run is limited by `request.budget` and stopped by
    /// `request.cancel` when one is given. Used by programs and agents that
    /// run a document without changing what the editor shows as run inputs.
    pub fn begin_run_with(&mut self, request: &RunRequest) -> Result<RunJob, SessionError> {
        let (executor, inputs, options) = self.prepare_run(request)?;
        // A newer run makes the one in progress obsolete: it is stopped,
        // and its result is not stored (`finish_run`).
        if let Some(previous) = self.cancel.take() {
            previous.cancel();
        }
        self.runs_begun += 1;
        self.begun = Some(self.workflow.clone());
        self.cancel = Some(options.cancel.clone());
        self.progress = options
            .progress
            .as_ref()
            .map(|progress| (std::time::Instant::now(), Arc::clone(progress)));
        Ok(RunJob {
            document: self.document,
            revision: self.revision,
            inputs_revision: self.inputs_revision,
            sequence: self.runs_begun,
            executor,
            inputs,
            options,
            record: (request.record.clone())
                .map(|policy| (self.workflow.clone(), Arc::clone(&self.registry), policy)),
        })
    }

    /// Everything a run needs, without marking a run as in progress: the
    /// executor of the compiled plan, the decoded inputs and the options.
    /// The same for who runs it without the session: a benchmark, a profile.
    pub fn prepared(
        &self,
        request: &RunRequest,
    ) -> Result<(Executor, BTreeMap<InterfaceId, Value>, RunOptions), SessionError> {
        self.prepare_run(request)
    }

    pub(crate) fn prepare_run(
        &self,
        request: &RunRequest,
    ) -> Result<(Executor, BTreeMap<InterfaceId, Value>, RunOptions), SessionError> {
        self.prepare_run_of(&self.workflow, request)
    }

    /// The same for `workflow`, a changed copy of the document.
    pub(crate) fn prepare_run_of(
        &self,
        workflow: &Workflow,
        request: &RunRequest,
    ) -> Result<(Executor, BTreeMap<InterfaceId, Value>, RunOptions), SessionError> {
        let compiled = compile(workflow, &self.registry);
        let Some(plan) = compiled.plan else {
            return Err(SessionError::Invalid {
                diagnostics: compiled.diagnostics,
            });
        };
        for id in request.inputs.keys() {
            if !workflow.inputs.contains_key(id) {
                return Err(SessionError::RunInput {
                    id: id.clone(),
                    message: "the workflow declares no such input".into(),
                });
            }
        }
        for id in request.variables.keys() {
            let configurable = workflow
                .variables
                .get(id)
                .is_some_and(|variable| variable.scope == VariableScope::Configuration);
            if !configurable {
                return Err(SessionError::RunVariable {
                    id: id.clone(),
                    message: "the workflow declares no configuration variable of that name".into(),
                });
            }
        }
        let mut run_inputs = self.layout.run_inputs.clone();
        run_inputs.extend(request.inputs.clone());
        let mut run_variables = self.layout.run_variables.clone();
        run_variables.extend(request.variables.clone());
        let mut inputs = BTreeMap::new();
        for (id, literal) in &run_inputs {
            let Some(declaration) = workflow.inputs.get(id) else {
                continue;
            };
            let value = self
                .registry
                .value_from_literal(literal, &declaration.ty)
                .map_err(|e| SessionError::RunInput {
                    id: id.clone(),
                    message: e.to_string(),
                })?;
            inputs.insert(id.clone(), value);
        }
        let mut variables = BTreeMap::new();
        for (id, literal) in &run_variables {
            // A value left over for a variable that no longer exists or is
            // no longer configurable is not the user's current intent.
            let Some(declaration) = workflow
                .variables
                .get(id)
                .filter(|variable| variable.scope == VariableScope::Configuration)
            else {
                continue;
            };
            let value = self
                .registry
                .value_from_literal(literal, &declaration.ty)
                .map_err(|e| SessionError::RunVariable {
                    id: id.clone(),
                    message: e.to_string(),
                })?;
            variables.insert(id.clone(), value);
        }
        let cancel = request.cancel.clone().unwrap_or_default();
        let progress = Arc::new(ov_engine::RunProgress::default());
        let base_dir = self.folder().map(Path::to_path_buf).unwrap_or_default();
        Ok((
            Executor::new(plan)?,
            inputs,
            RunOptions {
                base_dir,
                cancel,
                variables,
                budget: request.budget.clone(),
                // An editor shows values inside subgraphs as well.
                trace: TraceOptions {
                    level: ov_engine::TraceLevel::Debug,
                    keep_nested_values: true,
                    ..TraceOptions::default()
                },
                resources: self.resources.clone(),
                progress: Some(progress),
                debug: request.debug.clone(),
                diagnostics: request.diagnostics,
                threads: request.threads,
                cache: request.reuse.then(|| Arc::clone(&self.cache)),
                tentative: false,
                target: request.target.clone(),
                effects: request.effects,
                probe: None,
            },
        ))
    }

    /// Stores the outcome of a run as the session's last run. Images of the
    /// previous run are released first; images of this run get new handles.
    pub fn finish_run(&mut self, outcome: RunOutcome) -> Result<RunView, SessionError> {
        // A result of another document, or of a run begun before the
        // latest one, never replaces the current result.
        if outcome.document != self.document || outcome.sequence != self.runs_begun {
            return Err(SessionError::Superseded);
        }
        self.cancel = None;
        self.progress = None;
        self.images.clear();
        self.pause_images.clear();
        self.raster_budget = (0, 0);
        self.exportable.clear();
        self.plottable.clear();
        self.mappings.clear();
        self.ran = self.begun.take();
        // The store was emptied above; what was before gets new handles.
        self.comparing.cancel();
        self.before_view = None;
        self.before_images.clear();
        let (inputs, variables) = outcome.given;
        let values = ov_engine::FrameValues {
            outputs: outcome.outputs.clone(),
            variables,
            inputs,
        };
        // With other inputs a difference would not be one of the change.
        if (self.before.as_ref()).is_some_and(|before| !before.same_given(&values)) {
            self.before = None;
        }
        let mut node_outputs: BTreeMap<NodeId, Vec<OutputView>> = BTreeMap::new();
        for (node, port, value) in outcome.outputs {
            let mut view = self.output_view(port.clone(), &value);
            view.plots = self.registry.plot_entries(&value);
            if !view.plots.is_empty() {
                self.plottable
                    .insert((node.to_string(), port.clone()), value.clone());
            }
            self.keep_mapping(node.to_string(), &port, &value);
            if view.resource.is_some() {
                self.exportable.insert((node.to_string(), port), value);
            }
            node_outputs.entry(node).or_default().push(view);
        }
        let mut report = outcome.report;
        let mut nested_outputs = BTreeMap::new();
        for node in &mut report.nodes {
            self.collect_nested(node, String::new(), &mut nested_outputs);
        }
        self.last = Some(Arc::new(KeptRun::new(
            outcome.revision,
            outcome.inputs_revision,
            report.clone(),
            values,
        )));
        let view = RunView {
            revision: outcome.revision,
            inputs_revision: outcome.inputs_revision,
            report,
            node_outputs,
            nested_outputs,
        };
        self.last_run = Some(view.clone());
        Ok(view)
    }

    /// Presents a paused debug run. Images of the previous pause view are
    /// released; those of this one get handles until the next pause or run.
    pub fn pause_view(&mut self, point: PausePoint) -> PauseView {
        for handle in std::mem::take(&mut self.pause_images) {
            self.images.remove(handle);
        }
        self.raster_budget = (0, 0);
        let (node_outputs, variables) = self.paused_graph(point.values);
        let around = point
            .around
            .into_iter()
            .map(|values| {
                let (node_outputs, variables) = self.paused_graph(values);
                PausedGraph {
                    node_outputs,
                    variables,
                }
            })
            .collect();
        PauseView {
            sequence: point.sequence,
            frames: point.frames,
            node: point.node,
            when: point.when,
            reason: point.reason,
            node_outputs,
            variables,
            around,
            watches: point.watches.into_iter().map(WatchView::from).collect(),
            error: point.error,
            problem: point.problem,
        }
    }

    /// A new preview replaces the one before: that is asked to stop.
    pub(crate) fn next_preview(&mut self, cancel: CancellationToken) -> (u64, u64) {
        if let Some(previous) = self.preview_cancel.replace(cancel) {
            previous.cancel();
        }
        self.previews_begun += 1;
        (self.document, self.previews_begun)
    }

    pub(crate) fn is_latest_preview(&self, document: u64, sequence: u64) -> bool {
        document == self.document && sequence == self.previews_begun
    }

    /// Stops the preview in progress, if there is one, and releases what
    /// was shown for the last.
    pub fn end_previews(&mut self) {
        if let Some(cancel) = self.preview_cancel.take() {
            cancel.cancel();
        }
        self.previews_begun += 1;
        for handle in std::mem::take(&mut self.preview_images) {
            self.images.remove(handle);
        }
    }

    /// Views of what a preview made; images are kept until the next one.
    pub(crate) fn preview_outputs(
        &mut self,
        values: Vec<(NodeId, PortId, Value)>,
    ) -> BTreeMap<NodeId, Vec<OutputView>> {
        for handle in std::mem::take(&mut self.preview_images) {
            self.images.remove(handle);
        }
        let (views, images) = self.outputs_apart(values);
        self.preview_images = images;
        views
    }

    /// Views of values that are no part of the last run, with the handles of
    /// their images.
    fn outputs_apart(
        &mut self,
        values: Vec<(NodeId, PortId, Value)>,
    ) -> (BTreeMap<NodeId, Vec<OutputView>>, Vec<ImageHandle>) {
        let before = std::mem::take(&mut self.pause_images);
        // The rasters of the last run are counted apart from these.
        let budget = std::mem::take(&mut self.raster_budget);
        let (views, _) = self.paused_graph(ov_engine::FrameValues {
            outputs: values,
            ..ov_engine::FrameValues::default()
        });
        self.raster_budget = budget;
        let images = std::mem::replace(&mut self.pause_images, before);
        (views, images)
    }

    pub fn shared_registry(&self) -> Arc<Registry> {
        Arc::clone(&self.registry)
    }

    /// Views of a paused graph's values; images are kept until the next pause.
    fn paused_graph(
        &mut self,
        ov_engine::FrameValues {
            outputs: values,
            variables,
            ..
        }: ov_engine::FrameValues,
    ) -> (BTreeMap<NodeId, Vec<OutputView>>, Vec<PausedVariable>) {
        let mut node_outputs: BTreeMap<NodeId, Vec<OutputView>> = BTreeMap::new();
        for (node, port, value) in values {
            let view = self.output_view(port, &value);
            if let Some(image) = &view.image {
                self.pause_images.push(image.handle);
            }
            self.pause_images
                .extend(view.images.iter().map(|i| i.image.handle));
            for raster in view.overlays.iter().flat_map(|o| &o.rasters) {
                self.pause_images.extend(
                    raster
                        .values
                        .iter()
                        .chain(&raster.display)
                        .map(|h| ImageHandle(*h)),
                );
            }
            node_outputs.entry(node).or_default().push(view);
        }
        let variables = variables
            .into_iter()
            .map(|(variable, value)| PausedVariable {
                variable,
                value: value.summary(),
            })
            .collect();
        (node_outputs, variables)
    }

    fn output_view(&mut self, port: PortId, value: &Value) -> OutputView {
        let image = match value {
            Value::Image(image) => Some(self.images.insert(image.clone())),
            _ => None,
        };
        let (mut overlays, overlay_items, overlay_error) = match self.registry.overlay_items(value)
        {
            Ok(drawn) => {
                let items: Vec<Option<u32>> =
                    drawn.iter().map(|(i, _)| i.map(|i| i as u32)).collect();
                let items = if items.iter().any(Option::is_some) {
                    items
                } else {
                    Vec::new()
                };
                (
                    drawn.into_iter().map(|(_, o)| o).collect::<Vec<_>>(),
                    items,
                    None,
                )
            }
            Err(error) => (Vec::new(), Vec::new(), Some(error)),
        };
        for raster in overlays.iter_mut().flat_map(|o| o.rasters.iter_mut()) {
            self.store_raster(raster);
        }
        // A placement that cannot be worked out is reported like an
        // overlay that cannot be drawn.
        let own = match value {
            Value::Optional(optional) => {
                optional.value().and_then(|v| self.registry.placement_of(v))
            }
            _ => self.registry.placement_of(value),
        };
        let (placement, mut overlay_error) = match own {
            Some(Ok(placement)) => (Some(placement), overlay_error),
            Some(Err(error)) => (None, overlay_error.or(Some(error))),
            None => (None, overlay_error),
        };
        let mut placements = Vec::new();
        if let Some(list) = value.as_list() {
            for (index, item) in list.items().iter().enumerate().take(MAX_ITEM_PLACEMENTS) {
                match self.registry.placement_of(item) {
                    Some(Ok(placement)) => placements.push(ItemPlacement {
                        index: index as u32,
                        placement,
                    }),
                    Some(Err(error)) => {
                        overlay_error.get_or_insert(error);
                    }
                    None => {}
                }
            }
        }
        let resource = value
            .value_type()
            .id()
            .and_then(|id| self.registry.resource_format(id))
            .map(|f| f.format.format.clone());
        let mut images = Vec::new();
        let mut images_omitted = 0u32;
        if !matches!(value, Value::Image(_)) {
            self.item_images(value, String::new(), &mut images, &mut images_omitted);
        }
        OutputView {
            port,
            value: value.summary(),
            image,
            images,
            images_omitted,
            overlays,
            overlay_items,
            plots: Vec::new(),
            overlay_error,
            placement,
            placements,
            resource,
        }
    }

    /// The images inside `value` (whose path so far is `path`): optional
    /// contents, list items and struct fields, depth first, at most
    /// [`MAX_ITEM_IMAGES`] listed and the rest counted.
    fn item_images(
        &mut self,
        value: &Value,
        path: String,
        found: &mut Vec<ItemImage>,
        omitted: &mut u32,
    ) {
        match value {
            Value::Image(image) if !path.is_empty() => {
                if found.len() < MAX_ITEM_IMAGES {
                    let image = self.images.insert(image.clone());
                    found.push(ItemImage { path, image });
                } else {
                    *omitted = omitted.saturating_add(1);
                }
            }
            Value::Optional(optional) => {
                if let Some(inner) = optional.value() {
                    self.item_images(inner, format!("{path}?"), found, omitted);
                }
            }
            Value::List(list) => {
                for (i, item) in list.items().iter().enumerate() {
                    self.item_images(item, format!("{path}[{i}]"), found, omitted);
                }
            }
            Value::Struct(s) => {
                for (field, inner) in s.fields() {
                    self.item_images(inner, format!("{path}.{field}"), found, omitted);
                }
            }
            _ => {}
        }
    }

    /// Stores a raster overlay's values and its coloured raster with the
    /// images of this run (or pause), so frontends fetch them as binary
    /// like any image and they are released with the run. Over the run's
    /// budget, or invalid, it is not stored and says why (`problem`): it
    /// is listed, never silently dropped.
    fn store_raster(&mut self, raster: &mut ov_core::RasterOverlay) {
        let Some(image) = raster.image.take() else {
            raster
                .problem
                .get_or_insert_with(|| "the raster has no image".into());
            return;
        };
        if let Some(problem) = raster.problem() {
            raster.problem = Some(format!("invalid-raster-overlay: {problem}"));
            return;
        }
        let bytes = image.pixel_count() * (image.format().bytes_per_pixel() + 4);
        let (count, used) = self.raster_budget;
        if count >= MAX_RASTER_OVERLAYS || used + bytes > MAX_RASTER_BYTES {
            raster.problem = Some(format!(
                "raster-overlay-limit: a run shows at most {MAX_RASTER_OVERLAYS} raster overlays and {} MiB of them",
                MAX_RASTER_BYTES >> 20
            ));
            return;
        }
        raster.image = Some(image.clone());
        let Some(display) = raster.colorize() else {
            raster.problem = Some("the raster could not be coloured".into());
            raster.image = None;
            return;
        };
        raster.image = None;
        self.raster_budget = (count + 1, used + bytes);
        raster.values = Some(self.images.insert(image).handle.0);
        raster.display = Some(self.images.insert(display).handle.0);
    }

    /// Exact values of an image (a raster overlay's values, a float field)
    /// at pixel `(x, y)`: one number per channel, NaN for no value. `None`
    /// outside the image.
    pub fn sample_values(
        &self,
        handle: ImageHandle,
        x: u32,
        y: u32,
    ) -> Result<Option<Vec<f64>>, SessionError> {
        Ok(crate::images::sample_values(&self.image(handle)?, x, y))
    }

    /// Moves the values kept in the subgraph runs of `node` (whose path
    /// so far is `prefix`) into `found`.
    fn collect_nested(
        &mut self,
        node: &mut NodeReport,
        prefix: String,
        found: &mut BTreeMap<String, Vec<OutputView>>,
    ) {
        let path = format!("{prefix}{}", node.node);
        let values = std::mem::take(&mut node.values);
        if !values.is_empty() {
            let mut views = Vec::with_capacity(values.len());
            for (port, value) in values {
                // Plots and saving reach nested values by path, as top-level
                // ones by id (D2): `call/0/hole`.
                let mut view = self.output_view(port.clone(), &value);
                view.plots = self.registry.plot_entries(&value);
                if !view.plots.is_empty() {
                    self.plottable
                        .insert((path.clone(), port.clone()), value.clone());
                }
                self.keep_mapping(path.clone(), &port, &value);
                if view.resource.is_some() {
                    self.exportable.insert((path.clone(), port), value);
                }
                views.push(view);
            }
            found.insert(path.clone(), views);
        }
        for (index, run) in node.nested.iter_mut().enumerate() {
            for inner in &mut run.nodes {
                self.collect_nested(inner, format!("{path}/{index}/"), found);
            }
        }
    }

    /// How a constant of type `ty` is drawn over an image of its frame or,
    /// with a `placement`, over an image of the frame it places the
    /// constant's frame in. Empty when the type has no overlay.
    pub fn literal_overlays(
        &self,
        ty: &Type,
        literal: &Literal,
        placement: Option<&Placement>,
    ) -> Result<Vec<Overlay>, SessionError> {
        let value = self
            .registry
            .value_from_literal(literal, ty)
            .map_err(|e| SessionError::Overlay(e.to_string()))?;
        let overlays = self
            .registry
            .overlays_of(&value)
            .map_err(SessionError::Overlay)?;
        match placement {
            Some(placement) => place_overlays(&overlays, placement),
            None => Ok(overlays),
        }
    }

    /// The constant `literal` of type `ty` with handle `handle` of its
    /// overlay moved to (x, y) in its frame or, with a `placement`, to
    /// (x, y) in the frame the placement maps to: the point is mapped back
    /// first, so the constant stays in its own frame. Changes nothing: the
    /// caller applies the result with an [`EditCommand`], which is what
    /// makes the change undoable.
    pub fn move_handle(
        &self,
        ty: &Type,
        literal: &Literal,
        handle: &str,
        x: f64,
        y: f64,
        placement: Option<&Placement>,
    ) -> Result<Literal, SessionError> {
        let value = self
            .registry
            .value_from_literal(literal, ty)
            .map_err(|e| SessionError::Overlay(e.to_string()))?;
        let (x, y) = match placement {
            Some(placement) => {
                // The handle's frame must be the one the placement starts in.
                let overlays = self
                    .registry
                    .overlays_of(&value)
                    .map_err(SessionError::Overlay)?;
                place_overlays(&overlays, placement)?;
                placement.unapply(x, y)
            }
            None => (x, y),
        };
        let moved = self
            .registry
            .move_handle(&value, handle, x, y)
            .map_err(SessionError::Overlay)?;
        self.registry
            .literal_from_value(&moved)
            .ok_or_else(|| SessionError::Overlay("the moved value has no literal form".into()))
    }

    /// The constant `literal` of type `ty` moved as a whole, from under the
    /// point `from` to under the point `to`: points of its frame or, with a
    /// `placement`, of the frame the placement maps to. Changes nothing, as
    /// [`Session::move_handle`].
    pub fn move_shape(
        &self,
        ty: &Type,
        literal: &Literal,
        from: [f64; 2],
        to: [f64; 2],
        placement: Option<&Placement>,
    ) -> Result<Literal, SessionError> {
        let value = self
            .registry
            .value_from_literal(literal, ty)
            .map_err(|e| SessionError::Overlay(e.to_string()))?;
        let ((x0, y0), (x1, y1)) = match placement {
            Some(placement) => {
                let overlays = self
                    .registry
                    .overlays_of(&value)
                    .map_err(SessionError::Overlay)?;
                place_overlays(&overlays, placement)?;
                (
                    placement.unapply(from[0], from[1]),
                    placement.unapply(to[0], to[1]),
                )
            }
            None => ((from[0], from[1]), (to[0], to[1])),
        };
        let moved = self
            .registry
            .move_value(&value, x1 - x0, y1 - y0)
            .map_err(SessionError::Overlay)?;
        self.registry
            .literal_from_value(&moved)
            .ok_or_else(|| SessionError::Overlay("the moved value has no literal form".into()))
    }

    /// The constant `literal` of type `ty` without what handle `handle` of
    /// its overlay stands for: a polygon without that vertex. Changes
    /// nothing, as [`Session::move_handle`].
    pub fn remove_handle(
        &self,
        ty: &Type,
        literal: &Literal,
        handle: &str,
    ) -> Result<Literal, SessionError> {
        let value = self
            .registry
            .value_from_literal(literal, ty)
            .map_err(|e| SessionError::Overlay(e.to_string()))?;
        let left = self
            .registry
            .remove_handle(&value, handle)
            .map_err(SessionError::Overlay)?;
        self.registry
            .literal_from_value(&left)
            .ok_or_else(|| SessionError::Overlay("what is left has no literal form".into()))
    }

    /// Creates a value of type `ty` from the points of its creation
    /// gesture (`TypeDefinition::creation`), given in frame `frame` of the
    /// image pointed at. With a placement, the points are in the image's
    /// frame (`placement.to`) and the value is created in `placement.from`:
    /// a region of the part frame drawn over the camera image. Changes
    /// nothing; the frontend applies the literal as one edit.
    pub fn create_geometry(
        &self,
        ty: &Type,
        frame: &str,
        points: &[[f64; 2]],
        placement: Option<&Placement>,
    ) -> Result<Literal, SessionError> {
        let Some(id) = ty.id() else {
            return Err(SessionError::Overlay(format!(
                "values of `{ty}` cannot be created by pointing"
            )));
        };
        let (frame, points) = match placement {
            Some(placement) => {
                if placement.to != frame {
                    return Err(SessionError::Overlay(format!(
                        "the placement draws `{}` over images of `{}`, not of `{frame}`",
                        placement.from, placement.to
                    )));
                }
                let points = points
                    .iter()
                    .map(|[x, y]| {
                        let (x, y) = placement.unapply(*x, *y);
                        [x, y]
                    })
                    .collect();
                (placement.from.as_str(), points)
            }
            None => (frame, points.to_vec()),
        };
        let created = self
            .registry
            .create_value(id, frame, &points)
            .map_err(SessionError::Overlay)?;
        self.registry
            .literal_from_value(&created)
            .ok_or_else(|| SessionError::Overlay("the created value has no literal form".into()))
    }

    /// The outputs of the last run (top level) that place frame `frame` in
    /// the frame of image `image`: the poses a value of `frame` can be
    /// drawn and edited through over that image. A candidate found in
    /// another acquisition is listed with a `stale-fixture` problem rather
    /// than left out, so a frontend can say why it is not used.
    pub fn placements_for(
        &self,
        image: ImageHandle,
        frame: &str,
    ) -> Result<Vec<PlacementCandidate>, SessionError> {
        let pixels = self
            .images
            .get(image)
            .ok_or(SessionError::StaleImage(image))?;
        let mut found = Vec::new();
        for mut candidate in self.run_placements() {
            let placement = &candidate.placement;
            if placement.from != frame || placement.to != pixels.frame() {
                continue;
            }
            candidate.problem = placement
                .source
                .filter(|source| *source != pixels.source())
                .map(|_| {
                    Diagnostic::error(
                        "stale-fixture",
                        format!(
                            "`{}` was found in another acquisition than this image",
                            candidate.label()
                        ),
                    )
                });
            found.push(candidate);
        }
        Ok(found)
    }

    /// Every pose of the last run: the outputs that are poses and the
    /// poses among the items of list outputs, without problems.
    fn run_placements(&self) -> Vec<PlacementCandidate> {
        let mut found = Vec::new();
        let Some(run) = &self.last_run else {
            return found;
        };
        for (node, outputs) in &run.node_outputs {
            for output in outputs {
                let candidate = |index, placement: &Placement| PlacementCandidate {
                    node: node.clone(),
                    port: output.port.clone(),
                    index,
                    placement: placement.clone(),
                    problem: None,
                };
                if let Some(placement) = &output.placement {
                    found.push(candidate(None, placement));
                }
                for item in &output.placements {
                    found.push(candidate(Some(item.index), &item.placement));
                }
            }
        }
        found
    }

    /// Prepares, executes and stores a run on the calling thread.
    pub fn run(&mut self) -> Result<RunView, SessionError> {
        let job = self.begin_run()?;
        self.finish_run(job.execute())
    }

    /// Requests cancellation of the run in progress, if any.
    /// The progress of the run that [`Session::begin_run`] prepared and
    /// [`Session::finish_run`] has not stored yet; `None` when no run is
    /// in progress.
    pub fn run_progress(&self) -> Option<RunProgressView> {
        let (started, progress) = self.progress.as_ref()?;
        Some(RunProgressView {
            operations: progress.operations(),
            iterations: progress.iterations(),
            elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            cancelling: self
                .cancel
                .as_ref()
                .is_some_and(CancellationToken::is_cancelled),
        })
    }

    pub fn cancel_run(&self) {
        if let Some(cancel) = &self.cancel {
            cancel.cancel();
        }
    }

    pub fn last_run(&self) -> Option<&RunView> {
        self.last_run.as_ref()
    }

    /// Types and computes `text` with the expression language over what the
    /// last run made and was given: `$node.port`, inputs and configuration
    /// variables. Only those values can be read; nothing runs and the
    /// document stays as it is.
    pub fn evaluate_expression(&self, text: &str) -> ExpressionAnswer {
        let text = text.trim();
        let mut answer = ExpressionAnswer {
            expression: text.to_owned(),
            revision: None,
            ty: None,
            value: None,
            problem: None,
        };
        let (Some(last), Some(run)) = (&self.last, &self.last_run) else {
            answer.problem = Some(ExpressionProblem {
                code: "no-run".to_owned(),
                message: "there are no values yet: run the workflow first".to_owned(),
                start: None,
                end: None,
                line: None,
                column: None,
            });
            return answer;
        };
        answer.revision = Some(run.revision);
        // Inputs that were not given had their defaults.
        let mut values = last.values.clone();
        for (id, declaration) in &self.workflow.inputs {
            if values.inputs.iter().any(|(given, _)| given == id) {
                continue;
            }
            let default = (declaration.default.as_ref()).and_then(|literal| {
                (self.registry.value_from_literal(literal, &declaration.ty)).ok()
            });
            if let Some(value) = default {
                values.inputs.push((id.clone(), value));
            }
        }
        let evaluated = ov_engine::evaluate_over(text, &values, &self.registry);
        answer.ty = evaluated.ty;
        match evaluated.value {
            Ok(value) => answer.value = Some(value.summary()),
            Err(problem) => {
                let mut diagnostic = Diagnostic::error(problem.code, problem.message);
                diagnostic.location.span = problem.span;
                answer.problem = Some(expression_problem(&diagnostic, text));
            }
        }
        answer
    }

    /// A path as the document's files are found: relative to the workflow's
    /// folder (or the working folder for a document never saved).
    fn document_path(&self, path: &Path) -> PathBuf {
        match self.folder() {
            Some(folder) if path.is_relative() => folder.join(path),
            _ => path.to_path_buf(),
        }
    }

    /// Saves output `port` of node `node` from the last run as resource
    /// files at `path` (ADR 0042, `ov_engine::export_resource`): the same
    /// operation as `ov resource export` and the MCP tool. The value must
    /// still be held: it is released when the next run finishes or the
    /// document changes (`resource-unavailable`).
    pub fn export_output(
        &self,
        node: &str,
        port: &PortId,
        path: &Path,
        overwrite: ov_engine::Overwrite,
    ) -> Result<ov_engine::ResourceInfo, SessionError> {
        let Some(value) = self.exportable.get(&(node.to_owned(), port.clone())) else {
            let why = if self.last_run.is_none() {
                "no run has produced it"
            } else {
                "the last run did not produce a value there that can be saved; results are \
                 released when the next run finishes"
            };
            return Err(SessionError::Resource(ov_core::ResourceError::new(
                "resource-unavailable",
                format!("output `{port}` of `{node}` is not available to save: {why}"),
            )));
        };
        ov_engine::export_resource(&self.registry, value, &self.document_path(path), overwrite)
            .map_err(SessionError::Resource)
    }

    /// Plot `index` of output `port` of `node` of the last run (its
    /// `OutputView::plots`), bounded for display (ADR 0043). `node` is the
    /// node's path: its id at the top level, inside subgraph runs the steps
    /// that lead there (`call/0/hole`, the keys of
    /// `RunView::nested_outputs`). The value itself is unchanged; a
    /// decimated series says how long it is.
    pub fn output_plot(
        &self,
        node: &str,
        port: &PortId,
        index: u32,
    ) -> Result<ov_core::Plot, SessionError> {
        let Some(value) = self.plottable.get(&(node.to_owned(), port.clone())) else {
            return Err(SessionError::Plot {
                code: "plot-unavailable",
                message: format!(
                    "output `{port}` of `{node}` has no plot in the last run; results are \
                     released when the next run finishes"
                ),
            });
        };
        let entries = self.registry.plot_entries(value);
        if index as usize >= entries.len() {
            return Err(SessionError::Plot {
                code: "plot-unavailable",
                message: format!(
                    "output `{port}` of `{node}` has {} plots, none at {index}",
                    entries.len()
                ),
            });
        }
        self.registry
            .plot_of(value, index)
            .map_err(|message| SessionError::Plot {
                code: "plot-failed",
                message,
            })
    }

    /// A bounded look into tensor output `port` of `node` of the last run
    /// ([`ov_core::Tensor::window`]): leading axes fixed at `index`,
    /// statistics of the rest and at most `limit` elements from `offset`.
    /// Computed on request; the run keeps no copy.
    pub fn tensor_window(
        &self,
        node: &str,
        port: &PortId,
        index: &[usize],
        offset: usize,
        limit: usize,
    ) -> Result<ov_core::TensorWindow, SessionError> {
        let Some(Value::Tensor(tensor)) = self.exportable.get(&(node.to_owned(), port.clone()))
        else {
            return Err(SessionError::Tensor {
                code: "tensor-unavailable",
                message: format!(
                    "output `{port}` of `{node}` is not a tensor of the last run; results are \
                     released when the next run finishes"
                ),
            });
        };
        tensor
            .window(index, offset, limit)
            .map_err(|e| SessionError::Tensor {
                code: e.code(),
                message: e.to_string(),
            })
    }

    /// The selection `index` of a tensor output of the last run as a
    /// picture of at most `max_side` cells a side when two axes remain
    /// (ADR 0059): only the selection is read, nothing is kept.
    pub fn tensor_feature_map(
        &self,
        node: &str,
        port: &PortId,
        index: &[usize],
        max_side: usize,
    ) -> Result<ov_core::FeatureMap, SessionError> {
        let Some(Value::Tensor(tensor)) = self.exportable.get(&(node.to_owned(), port.clone()))
        else {
            return Err(SessionError::Tensor {
                code: "tensor-unavailable",
                message: format!(
                    "output `{port}` of `{node}` is not a tensor of the last run; results are \
                     released when the next run finishes"
                ),
            });
        };
        tensor
            .feature_map(index, max_side)
            .map_err(|e| SessionError::Tensor {
                code: e.code(),
                message: e.to_string(),
            })
    }

    /// What creating a resource of `format` from the source file `source`
    /// with `options` would give (ADR 0057); nothing is written.
    pub fn preview_resource(
        &self,
        format: &str,
        source: &Path,
        options: &serde_json::Value,
    ) -> Result<ov_core::ResourceSummary, SessionError> {
        ov_engine::preview_resource(&self.registry, format, &self.document_path(source), options)
            .map_err(SessionError::Resource)
    }

    /// Creates a resource from a source file of another kind (a model file
    /// becoming a model resource, ADR 0057) and saves it at `path`, which
    /// ends with its format's suffix. The document is not changed:
    /// referencing the new file is [`Session::reference_resource`].
    pub fn create_resource(
        &self,
        source: &Path,
        options: &serde_json::Value,
        path: &Path,
        overwrite: ov_engine::Overwrite,
    ) -> Result<ov_engine::ResourceInfo, SessionError> {
        ov_engine::create_resource(
            &self.registry,
            &self.document_path(source),
            options,
            &self.document_path(path),
            overwrite,
        )
        .map_err(SessionError::Resource)
    }

    /// Writes the starter workflow of the resource at `resource` to `to`
    /// (SDK 0.11, ADR 0058): an ordinary workflow that tries the resource
    /// on its own (for a model: preprocessing, inference and its decoder),
    /// naming the resource relative to `to`. It is checked against the
    /// registry first; an existing `to` is replaced only with
    /// [`ov_engine::Overwrite::Replace`]. The document is not changed.
    ///
    /// Codes: `workflow-exists`, `invalid-starter` and those of
    /// [`ov_engine::starter_workflow`].
    pub fn create_starter(
        &self,
        resource: &Path,
        to: &Path,
        overwrite: ov_engine::Overwrite,
    ) -> Result<PathBuf, SessionError> {
        ov_engine::create_starter(
            &self.registry,
            &self.document_path(resource),
            &self.document_path(to),
            overwrite,
        )
        .map_err(SessionError::Resource)
    }

    /// Reads and checks a resource file completely and describes it.
    pub fn inspect_resource(&self, path: &Path) -> Result<ov_engine::ResourceInfo, SessionError> {
        ov_engine::inspect_resource(&self.registry, &self.document_path(path))
            .map_err(SessionError::Resource)
    }

    /// What referencing a resource file from the document takes: the file
    /// is checked first, then the commands that add its format's loader
    /// node reading that path are returned, for the frontend to apply as
    /// one change. Nothing is changed here. `no-resource-loader` when the
    /// format names no loader node.
    pub fn reference_resource(&self, path: &Path) -> Result<ResourceReference, SessionError> {
        let full = self.document_path(path);
        let info =
            ov_engine::inspect_resource(&self.registry, &full).map_err(SessionError::Resource)?;
        let Some(loader) = info.format.loader.clone() else {
            return Err(SessionError::Resource(ov_core::ResourceError::new(
                "no-resource-loader",
                format!(
                    "{} files have no loader node to reference them",
                    info.format.format
                ),
            )));
        };
        let folder = self.folder();
        let shown = match folder.and_then(|f| full.strip_prefix(f).ok()) {
            Some(relative) => relative.to_string_lossy().replace('\\', "/"),
            None => full.to_string_lossy().into_owned(),
        };
        let stem: String = info
            .summary
            .name
            .clone()
            .unwrap_or_else(|| "resource".into())
            .to_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let base = format!("{}_model", stem.trim_matches('_'));
        let base = if base.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit()) {
            base
        } else {
            format!("r{base}")
        };
        let taken = |id: &str| self.workflow.nodes.keys().any(|n| n.as_str() == id);
        let mut candidate = base.clone();
        let mut n = 2;
        while taken(&candidate) {
            candidate = format!("{base}_{n}");
            n += 1;
        }
        let node = NodeId::new(candidate).map_err(|e| {
            SessionError::Resource(ov_core::ResourceError::new(
                "invalid-resource-name",
                e.to_string(),
            ))
        })?;
        let mut commands = vec![EditCommand::AddNode {
            node_type: loader.node.clone(),
            id: Some(node.clone()),
            position: None,
        }];
        commands.extend(Self::loader_bindings(&loader, &node, &shown, &info));
        Ok(ResourceReference {
            info,
            node,
            path: shown,
            commands,
        })
    }

    /// The inputs a loader node gets for the resource file `shown`: the
    /// path, and each pinned input from the file's summary.
    fn loader_bindings(
        loader: &ov_core::ResourceLoader,
        node: &NodeId,
        shown: &str,
        info: &ov_engine::ResourceInfo,
    ) -> Vec<EditCommand> {
        let mut commands = vec![EditCommand::SetBinding {
            node: node.clone(),
            port: loader.path.clone(),
            binding: Some(Binding::Const(Literal::String(shown.to_owned()))),
        }];
        for pin in &loader.pins {
            if let Some(value) = pin.value(&info.summary) {
                commands.push(EditCommand::SetBinding {
                    node: node.clone(),
                    port: pin.port.clone(),
                    binding: Some(Binding::Const(Literal::String(value))),
                });
            }
        }
        commands
    }

    /// Every node of the document (subgraphs included) that loads a
    /// resource file through its format's loader, with what checking that
    /// file gives now (ADR 0057): its description, or why it cannot be
    /// used (`resource-not-found`, `checksum-mismatch` …), and whether
    /// the pinned inputs still match it. Reads files; changes nothing.
    pub fn resource_uses(&self) -> Vec<ResourceUse> {
        let loaders: Vec<ov_core::ResourceLoader> = self
            .registry
            .resource_formats()
            .filter_map(|f| f.format.loader.clone())
            .collect();
        let mut graphs: Vec<(
            Option<SubgraphId>,
            &BTreeMap<NodeId, ov_engine::NodeInstance>,
        )> = vec![(None, &self.workflow.nodes)];
        for (id, subgraph) in &self.workflow.subgraphs {
            graphs.push((Some(id.clone()), &subgraph.nodes));
        }
        let text =
            |instance: &ov_engine::NodeInstance, port: &PortId| match instance.inputs.get(port) {
                Some(Binding::Const(Literal::String(s))) => Some(s.clone()),
                _ => None,
            };
        let mut uses = Vec::new();
        for (subgraph, nodes) in graphs {
            for (node, instance) in nodes {
                let ov_engine::NodeKind::Node { ty, .. } = &instance.kind else {
                    continue;
                };
                let Some(loader) = loaders.iter().find(|l| &l.node == ty) else {
                    continue;
                };
                let path = text(instance, &loader.path);
                let checked = path.as_deref().map(|p| {
                    ov_engine::inspect_resource(&self.registry, &self.document_path(Path::new(p)))
                });
                let (info, error) = match checked {
                    Some(Ok(info)) => (Some(info), None),
                    Some(Err(e)) => (None, Some(e)),
                    None => (None, None),
                };
                let pins = loader
                    .pins
                    .iter()
                    .map(|pin| {
                        let pinned = text(instance, &pin.port).filter(|v| !v.is_empty());
                        let actual = info.as_ref().and_then(|i| pin.value(&i.summary));
                        ResourcePinState {
                            port: pin.port.clone(),
                            matches: match (&pinned, &actual) {
                                (Some(p), Some(a)) => p == a,
                                (None, _) => true,
                                (Some(_), None) => false,
                            },
                            pinned,
                            actual,
                        }
                    })
                    .collect();
                uses.push(ResourceUse {
                    subgraph: subgraph.clone(),
                    node: node.clone(),
                    node_type: ty.clone(),
                    path,
                    info,
                    error,
                    pins,
                });
            }
        }
        uses
    }

    /// What replacing the resource file a loader node reads takes (ADR
    /// 0057): the new file is checked and must be of the format the node
    /// loads; the commands set the path and the pinned inputs, for the
    /// frontend to apply as one change. Nothing is changed here.
    pub fn replace_resource(
        &self,
        subgraph: Option<&SubgraphId>,
        node: &NodeId,
        path: &Path,
    ) -> Result<ResourceReference, SessionError> {
        let fail = |code: &'static str, message: String| {
            SessionError::Resource(ov_core::ResourceError::new(code, message))
        };
        let nodes = match subgraph {
            None => &self.workflow.nodes,
            Some(id) => {
                &self
                    .workflow
                    .subgraphs
                    .get(id)
                    .ok_or_else(|| fail("unknown-subgraph", format!("no subgraph `{id}`")))?
                    .nodes
            }
        };
        let instance = nodes
            .get(node)
            .ok_or_else(|| fail("unknown-node", format!("no node `{node}`")))?;
        let ov_engine::NodeKind::Node { ty, .. } = &instance.kind else {
            return Err(fail(
                "not-a-resource-loader",
                format!("`{node}` loads no resource file"),
            ));
        };
        let full = self.document_path(path);
        let info =
            ov_engine::inspect_resource(&self.registry, &full).map_err(SessionError::Resource)?;
        let loader = info
            .format
            .loader
            .clone()
            .filter(|l| &l.node == ty)
            .ok_or_else(|| {
                fail(
                    "wrong-resource-format",
                    format!(
                        "`{node}` is a `{ty}`, which does not load {} files",
                        info.format.format
                    ),
                )
            })?;
        let folder = self.folder();
        let shown = match folder.and_then(|f| full.strip_prefix(f).ok()) {
            Some(relative) => relative.to_string_lossy().replace('\\', "/"),
            None => full.to_string_lossy().into_owned(),
        };
        let commands = Self::loader_bindings(&loader, node, &shown, &info)
            .into_iter()
            .map(|command| match subgraph {
                None => command,
                Some(id) => EditCommand::Within {
                    subgraph: id.clone(),
                    command: Box::new(command),
                },
            })
            .collect();
        Ok(ResourceReference {
            info,
            node: node.clone(),
            path: shown,
            commands,
        })
    }

    /// The image behind a handle from the most recent run. Cloning the
    /// returned image does not copy pixels.
    pub fn image(&self, handle: ImageHandle) -> Result<Image, SessionError> {
        self.images
            .get(handle)
            .cloned()
            .ok_or(SessionError::StaleImage(handle))
    }

    /// The histograms of an image of the last run over a rectangle of its
    /// pixels (the whole image when `None`), from the source pixels.
    pub fn image_histogram(
        &self,
        handle: ImageHandle,
        region: Option<crate::analysis::PixelRect>,
    ) -> Result<crate::analysis::Histogram, SessionError> {
        Ok(crate::analysis::histogram(&self.image(handle)?, region)?)
    }

    /// The values of an image of the last run along a segment, in pixel
    /// coordinates, from the source pixels.
    pub fn image_profile(
        &self,
        handle: ImageHandle,
        from: [f64; 2],
        to: [f64; 2],
    ) -> Result<crate::analysis::Profile, SessionError> {
        Ok(crate::analysis::profile(&self.image(handle)?, from, to)?)
    }

    /// The metadata of an image of the last run or a pinned one.
    pub fn image_info(
        &self,
        handle: ImageHandle,
    ) -> Result<crate::images::ImageInfo, SessionError> {
        Ok(crate::images::ImageInfo::of(handle, &self.image(handle)?))
    }

    /// How image `a` relates to image `b` in space (linked views): see
    /// [`crate::spatial::relate`].
    ///
    /// Images that are not related through their pixels or a shared frame
    /// may be related through a pose of the last run that places one
    /// image's frame in the other's and was found in the acquisition it
    /// maps into (a pattern match: model frame → searched image). When
    /// every such pose relates them the same way, the relation is `placed`
    /// through it (`via`); when they disagree (several matches), the images
    /// stay unrelated with `ambiguous-placement` and the `candidates`, of
    /// which one is chosen with [`Session::relate_images_through`].
    pub fn relate_images(
        &self,
        a: ImageHandle,
        b: ImageHandle,
    ) -> Result<crate::spatial::ImageRelation, SessionError> {
        use crate::spatial::{RelationKind, relate, relate_through, unrelated};
        let (ia, ib) = (self.image_info(a)?, self.image_info(b)?);
        let mut relation = relate(&ia, &ib);
        let unregistered = relation.problem.as_ref().is_some_and(|p| {
            matches!(
                p.code.as_str(),
                "images-not-registered" | "no-frame-relationship"
            )
        });
        if relation.kind != RelationKind::Unrelated || !unregistered {
            return Ok(relation);
        }
        let (fitting, stale) = self.placements_between(&ia, &ib);
        let Some((first, map)) = fitting.first().cloned() else {
            relation.candidates = stale;
            return Ok(relation);
        };
        let agree = fitting.iter().all(|(_, other)| same_map(&map, other));
        let mut distinct: Vec<ov_core::Affine2> = Vec::new();
        for (_, other) in &fitting {
            if !distinct.iter().any(|seen| same_map(seen, other)) {
                distinct.push(*other);
            }
        }
        let candidates: Vec<_> = fitting.into_iter().map(|(c, _)| c).collect();
        if agree {
            let mut placed = relate_through(&ia, &ib, &first.placement);
            placed.via = Some(first);
            placed.candidates = candidates;
            return Ok(placed);
        }
        let mut ambiguous = unrelated(
            "ambiguous-placement",
            format!(
                "the last run relates these images in {} different ways ({} poses: {}): choose one",
                distinct.len(),
                candidates.len(),
                candidates
                    .iter()
                    .take(4)
                    .map(PlacementCandidate::label)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        );
        ambiguous.candidates = candidates;
        Ok(ambiguous)
    }

    /// How image `a` relates to image `b` through one pose of the last run:
    /// output `port` of `node`, or item `index` of it. The pose must place
    /// one image's frame in the other's and have been found in the
    /// acquisition it maps into; otherwise the relation is `unrelated` with
    /// the reason (`unknown-placement`, `placement-not-between-images`,
    /// `stale-fixture`, `invalid-placement`).
    /// The poses of the last run between the frames of `a` and `b`: those
    /// that relate them (with the pixel map they give) and those found in
    /// another acquisition (with `stale-fixture`).
    fn placements_between(
        &self,
        a: &ImageInfo,
        b: &ImageInfo,
    ) -> (
        Vec<(PlacementCandidate, ov_core::Affine2)>,
        Vec<PlacementCandidate>,
    ) {
        use crate::spatial::{placement_fits, relate_through};
        let (mut fitting, mut stale) = (Vec::new(), Vec::new());
        for mut candidate in self.run_placements() {
            match placement_fits(a, b, &candidate.placement) {
                None => {}
                Some(Ok(())) => {
                    if let Some(map) = relate_through(a, b, &candidate.placement).a_to_b {
                        fitting.push((candidate, map));
                    }
                }
                Some(Err(problem)) => {
                    candidate.problem = Some(Diagnostic::error("stale-fixture", problem.message));
                    stale.push(candidate);
                }
            }
        }
        (fitting, stale)
    }

    pub fn relate_images_through(
        &self,
        a: ImageHandle,
        b: ImageHandle,
        node: &NodeId,
        port: &PortId,
        index: Option<u32>,
    ) -> Result<crate::spatial::ImageRelation, SessionError> {
        let (ia, ib) = (self.image_info(a)?, self.image_info(b)?);
        let Some(candidate) = self
            .run_placements()
            .into_iter()
            .find(|c| &c.node == node && &c.port == port && c.index == index)
        else {
            return Ok(crate::spatial::unrelated(
                "unknown-placement",
                format!(
                    "the last run has no pose at `{node}.{port}`{}",
                    index.map(|i| format!("[{i}]")).unwrap_or_default()
                ),
            ));
        };
        let mut relation = crate::spatial::relate_through(&ia, &ib, &candidate.placement);
        if relation.problem.is_none() {
            relation.via = Some(candidate);
            // The others to choose from, as `relate_images` lists them.
            relation.candidates = self
                .placements_between(&ia, &ib)
                .0
                .into_iter()
                .map(|(c, _)| c)
                .collect();
        }
        Ok(relation)
    }

    fn keep_mapping(&mut self, node: String, port: &PortId, value: &Value) {
        if let Some(m) = MappingValue::of(value, &self.registry)
            && m.info().metres_per_unit.is_some()
        {
            self.mappings.insert((node, port.clone()), m);
        }
    }

    /// What can be measured physically in an image, by its own scale
    /// ([`crate::spatial::calibration_of`]) and through the calibrated
    /// mappings of the last run.
    pub fn image_calibration(
        &self,
        handle: ImageHandle,
    ) -> Result<crate::spatial::CalibrationQuery, SessionError> {
        let info = self.image_info(handle)?;
        let mut query = crate::spatial::calibration_of(&info, &self.registry);
        query.mappings = self
            .mappings
            .iter()
            .filter_map(|((node, port), m)| crate::spatial::mapping_use(&info, node, port, m))
            .collect();
        Ok(query)
    }

    /// The values that are exactly a shape drawn on an image, one for each
    /// type that has one, in the frame of the image: what a measured shape can
    /// be used as. A type has one when a value it creates from the points of
    /// the shape is drawn as that shape and nothing else, so nothing is
    /// approximated and no scale is made up. The shape is in pixels of the
    /// image, the values are in its frame: of a crop or a resized image those
    /// are other numbers. Changes nothing.
    pub fn shape_values(
        &self,
        handle: ImageHandle,
        shape: &crate::spatial::MeasureShape,
    ) -> Result<Vec<crate::spatial::ShapeValue>, SessionError> {
        let info = self.image_info(handle)?;
        let frame = info.frame.clone();
        let given = shape.given();
        let values = self.registry.types().filter_map(|ty| {
            given.iter().find_map(|points| {
                let value = self.registry.create_value(&ty.id, &frame, points).ok()?;
                let overlays = self.registry.overlays_of(&value).ok()?;
                let [overlay] = overlays.as_slice() else {
                    return None;
                };
                let is_it = overlay.frame == frame && shape.is_drawn_by(overlay);
                let value = is_it.then(|| self.registry.literal_from_value(&value))??;
                let in_pixels = crate::spatial::ShapeValue {
                    ty: ty.id.clone(),
                    value,
                };
                crate::carry::from_pixels(&self.registry, in_pixels, &info)
            })
        });
        Ok(values.collect())
    }

    /// What a shape drawn on the picture `from` is as the value of an input:
    /// on the images its node read in the last run, else on those in the
    /// frame the input has a constant of, else on any of the run. Pictures
    /// of other runs, workflows and datasets are told apart by what they
    /// show; what is not known is said with what may be assumed
    /// ([`crate::Carry`]). Changes nothing.
    pub fn place_shape(
        &self,
        subgraph: Option<&SubgraphId>,
        (node, port): (&NodeId, &PortId),
        shape: &crate::spatial::ShapeValue,
        from: &crate::carry::PictureSpace,
        assume: Option<crate::carry::Assumption>,
    ) -> Result<crate::carry::Carry, SessionError> {
        use crate::carry::{Assumption, Carry, PictureSpace, carry_related, carry_shape, frame_of};
        let workflow = self.workflow();
        let instance = workflow
            .graph_of(subgraph)
            .and_then(|graph| graph.nodes.get(node))
            .ok_or_else(|| SessionError::Overlay(format!("there is no node `{node}`")))?;
        let all: Vec<&ImageInfo> = self
            .last_run
            .iter()
            .flat_map(|run| run.node_outputs.values().chain(run.nested_outputs.values()))
            .flatten()
            .filter_map(|output| output.image.as_ref())
            .collect();
        // Only what a node of the workflow itself reads is in one run once.
        let read: Vec<&ImageInfo> = instance
            .inputs
            .values()
            .filter_map(|binding| match binding {
                Binding::Connection { node, port } if subgraph.is_none() => self
                    .last_run
                    .as_ref()?
                    .node_outputs
                    .get(node)?
                    .iter()
                    .find(|output| &output.port == port)?
                    .image
                    .as_ref(),
                _ => None,
            })
            .collect();
        let now = match instance.inputs.get(port) {
            Some(Binding::Const(value)) => frame_of(
                &self.registry,
                &crate::spatial::ShapeValue {
                    ty: shape.ty.clone(),
                    value: value.clone(),
                },
            )
            .ok(),
            _ => None,
        };
        let fitting: Vec<&ImageInfo> = if read.is_empty() {
            let of_frame = |info: &&ImageInfo| now.as_ref() == Some(&info.frame);
            let same: Vec<_> = all.iter().copied().filter(of_frame).collect();
            if same.is_empty() { all.clone() } else { same }
        } else {
            read
        };
        // The picture itself, when it is one of this run.
        let here = all.iter().find(|info| PictureSpace::from(**info) == *from);
        let mut first = None;
        for target in fitting {
            let to = PictureSpace::from(target);
            let carry = match here {
                Some(here) => {
                    let relation = self.relate_images(here.handle, target.handle)?;
                    carry_related(&self.registry, shape, from, &to, &relation, assume)
                }
                None => carry_shape(&self.registry, shape, from, &to, assume),
            };
            if carry.shape.is_some() && carry.assumed.is_none() {
                return Ok(carry);
            }
            first.get_or_insert(carry);
        }
        if let Some(carry) = first {
            return Ok(carry);
        }
        let assumed = assume.filter(|a| *a == Assumption::SameFrame);
        Ok(Carry {
            relation: crate::spatial::RelationKind::Unrelated,
            assumed,
            shape: assumed.map(|_| shape.clone()),
            moved: false,
            pixels: None,
            problem: Some(crate::spatial::RelationProblem {
                code: "no-picture-to-compare".into(),
                message: "the workflow has no picture to compare with: run it once, and it is \
                          known whether the shape belongs there"
                    .into(),
            }),
            choices: if assumed.is_some() {
                Vec::new()
            } else {
                vec![Assumption::SameFrame]
            },
        })
    }

    /// Measures a shape drawn on an image, in pixels and where possible in
    /// a physical unit: by the image's own scale ([`crate::spatial::measure`])
    /// or `through` a mapping of the last run
    /// ([`crate::spatial::measure_through`]). Exploratory: the workflow is
    /// not changed.
    pub fn measure_image(
        &self,
        handle: ImageHandle,
        shape: &crate::spatial::MeasureShape,
        unit: Option<&str>,
        through: Option<&OutputRef>,
    ) -> Result<crate::spatial::Measurement, SessionError> {
        let info = self.image_info(handle)?;
        let Some(OutputRef { node, port }) = through else {
            return Ok(crate::spatial::measure(&info, &self.registry, shape, unit)?);
        };
        let unavailable = |message: String| SessionError::Placement {
            code: "mapping-unavailable",
            message,
        };
        let m = self
            .mappings
            .get(&(node.clone(), port.clone()))
            .ok_or_else(|| {
                unavailable(format!(
                    "output `{port}` of `{node}` is no calibrated mapping of the last run"
                ))
            })?;
        match crate::spatial::mapping_use(&info, node, port, m) {
            None => Err(unavailable(format!(
                "`{node}` maps frame `{}`, the image is in `{}`",
                m.info().from,
                info.frame
            ))),
            Some(MappingUse {
                problem: Some(p), ..
            }) => Err(SessionError::Placement {
                code: "incompatible-calibration",
                message: p.message,
            }),
            Some(_) => Ok(crate::spatial::measure_through(
                &info,
                &self.registry,
                shape,
                unit,
                m,
            )?),
        }
    }

    /// Keeps an image of the last run across runs, under a new handle (no
    /// pixels are copied). Bounded: see `MAX_PINNED_IMAGES` and
    /// `MAX_PINNED_BYTES`. Pins are released with the document.
    pub fn pin_image(
        &mut self,
        handle: ImageHandle,
        label: String,
    ) -> Result<crate::images::PinnedImage, SessionError> {
        match self.images.pin(handle, label) {
            Some(result) => Ok(result?),
            None => Err(SessionError::StaleImage(handle)),
        }
    }

    /// Releases a pinned image.
    pub fn unpin_image(&mut self, handle: ImageHandle) -> Result<(), SessionError> {
        if self.images.unpin(handle) {
            Ok(())
        } else {
            Err(SessionError::StaleImage(handle))
        }
    }

    /// The pinned images, oldest first.
    pub fn pinned_images(&self) -> Vec<crate::images::PinnedImage> {
        self.images.pinned()
    }

    /// Number of images currently kept alive for the frontend.
    pub fn retained_images(&self) -> usize {
        self.images.len()
    }
}

/// `command` as it applies to the graph of `subgraph`.
fn scoped(subgraph: Option<&SubgraphId>, command: EditCommand) -> EditCommand {
    match subgraph {
        None => command,
        Some(subgraph) => EditCommand::Within {
            subgraph: subgraph.clone(),
            command: Box::new(command),
        },
    }
}

fn to_node_layout(position: Position) -> NodeLayout {
    let clamp = |value: f64| {
        if value.is_finite() {
            value
                .round()
                .clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
        } else {
            0
        }
    };
    NodeLayout {
        x: clamp(position.x),
        y: clamp(position.y),
        collapsed: false,
    }
}

/// Positions a diagnostic of an expression for a text editor.
fn expression_problem(diagnostic: &Diagnostic, text: &str) -> ExpressionProblem {
    let utf16 = |offset: usize| {
        let prefix = text.get(..offset.min(text.len())).unwrap_or(text);
        u32::try_from(prefix.encode_utf16().count()).unwrap_or(u32::MAX)
    };
    let span = diagnostic.location.span;
    let position = span.map(|span| expression_position(text, span.start));
    let narrow = |value: usize| u32::try_from(value).unwrap_or(u32::MAX);
    ExpressionProblem {
        code: diagnostic.code.to_owned(),
        message: diagnostic.message.clone(),
        start: span.map(|span| utf16(span.start)),
        end: span.map(|span| utf16(span.end)),
        line: position.map(|(line, _)| narrow(line)),
        column: position.map(|(_, column)| narrow(column)),
    }
}

/// The ports a node is drawn with: those of its registered definition or,
/// for a structured operation, of the definition derived from the
/// subgraphs it runs (0 for an unknown type or a missing subgraph).
fn defined_ports(
    registry: &Registry,
    workflow: &Workflow,
    node: &ov_engine::NodeInstance,
) -> usize {
    let ports = |d: &ov_core::NodeDefinition| d.inputs.len() + d.outputs.len();
    match &node.kind {
        ov_engine::NodeKind::Node { ty, .. } => {
            registry.node(ty).map_or(0, |n| ports(&n.definition))
        }
        kind => ov_engine::operation_definition(
            &workflow.subgraphs,
            &workflow.variables,
            registry,
            kind,
        )
        .map_or(0, |d| ports(&d)),
    }
}

impl PlacementCandidate {
    /// `node.port`, or `node.port[index]` for an item of a list.
    pub fn label(&self) -> String {
        match self.index {
            Some(index) => format!("{}.{}[{index}]", self.node, self.port),
            None => format!("{}.{}", self.node, self.port),
        }
    }
}

/// Whether two workflows differ at most in what only people read.
fn computes_the_same(a: &Workflow, b: &Workflow) -> bool {
    let bare = |w: &Workflow| {
        let mut w = w.clone();
        w.name.clear();
        w.description.clear();
        w.interface = ov_engine::Interface::default();
        w.inputs.values_mut().for_each(|i| i.description.clear());
        for s in w.subgraphs.values_mut() {
            s.name.clear();
            s.description.clear();
            s.category.clear();
            s.interface = ov_engine::Interface::default();
            s.inputs.values_mut().for_each(|i| i.description.clear());
        }
        w
    };
    bare(a) == bare(b)
}

/// Two pixel maps that agree to well under a pixel.
pub(crate) fn same_map(a: &ov_core::Affine2, b: &ov_core::Affine2) -> bool {
    let linear = [(a.a, b.a), (a.b, b.b), (a.c, b.c), (a.d, b.d)];
    linear
        .iter()
        .all(|(x, y)| (x - y).abs() <= 1e-9 * (1.0 + x.abs()))
        && [(a.tx, b.tx), (a.ty, b.ty)]
            .iter()
            .all(|(x, y)| (x - y).abs() <= 1e-6 * (1.0 + x.abs()))
}
