//! OpenVision Studio — the Tauri shell.
//!
//! This crate is an adapter and nothing more: every command locks the
//! [`Session`], forwards to it and returns what it returns. Validation,
//! editing rules and execution live in `ov-session` and `ov-engine`, where
//! they are tested without a window.

mod assistant;
pub mod check;
mod data;
mod documents;
mod learning;
mod studio;
mod tasks;
mod workbench;

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use documents::{AppState, BatchRun, DebugRun, Doc};
use ov_core::{
    CancellationToken, Literal, NodeId, NodeTypeId, Overlay, Placement, PortId, Registry,
    SubgraphId, Type,
};
use ov_session::{
    Assumption, BatchProgress, BatchReport, BatchRequest, Breakpoint, CalibrationQuery, Carry,
    Catalog, Conversion, DatasetEdit, DatasetView, DebugCommand, DebugControl, DebugSettings,
    DiskStatus, DocumentChanges, DocumentState, EditCommand, ErrorView, ExpressionCheck,
    ExpressionTarget, Fragment, Histogram, ImageHandle, ImageRelation, ImageRequest,
    InsertionOffer, LayoutUpdate, MeasureShape, Measurement, OpenDataset, OutputRef, PauseView,
    PictureSpace, PinnedImage, PixelRect, PlacementCandidate, PortDirection, PortRef, Position,
    Profile, Reach, RunProgressView, RunView, SampleId, Session, SessionError, ShapeValue, Size,
    WatchView, WireEnd, encode_preview, encode_region, parse_image_request,
};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::http::{Response, StatusCode, header};
use tauri::{Emitter, Manager, State, WindowEvent};
use tauri_plugin_dialog::{
    DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult,
};

/// Name of the URI scheme that serves image previews as binary data.
const IMAGE_SCHEME: &str = "ovimage";

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

type CommandResult<T> = Result<T, ErrorView>;

fn view(error: SessionError) -> ErrorView {
    ErrorView::from(&error)
}

// Every command is `async` in Tauri's sense — it runs on a worker thread —
// so that file access and workflow execution never block the UI thread.

#[tauri::command(async)]
fn get_catalog(state: Doc) -> Catalog {
    state.session().catalog()
}

#[tauri::command(async)]
fn get_document(state: Doc) -> DocumentState {
    state.session().state()
}

#[tauri::command(async)]
fn new_document(state: Doc) -> DocumentState {
    let mut session = state.session();
    session.new_document();
    session.state()
}

#[tauri::command(async)]
fn open_document(state: Doc, path: String) -> CommandResult<DocumentState> {
    let mut session = state.session();
    session.open(Path::new(&path)).map_err(view)?;
    Ok(session.state())
}

/// Starts a workflow from a template: `template` is read, never written, and
/// its content is saved as the new file `target`, which becomes the document.
#[tauri::command(async)]
fn new_from_template(state: Doc, template: String, target: String) -> CommandResult<DocumentState> {
    let mut session = state.session();
    session
        .new_from_template(Path::new(&template), Path::new(&target))
        .map_err(view)?;
    Ok(session.state())
}

/// Saves the document. An ordinary save is refused (`externally_modified`)
/// when another program changed the file; `overwrite` is the person's
/// explicit decision to replace it anyway.
#[tauri::command(async)]
fn save_document(
    state: Doc,
    path: Option<String>,
    overwrite: Option<bool>,
) -> CommandResult<DocumentState> {
    let mut session = state.session();
    let path = path.as_deref().map(Path::new);
    if overwrite.unwrap_or(false) {
        session.save_overwriting(path).map_err(view)?;
    } else {
        session.save(path).map_err(view)?;
    }
    Ok(session.state())
}

#[tauri::command(async)]
fn disk_status(state: Doc) -> CommandResult<DiskStatus> {
    state.session().disk_status().map_err(view)
}

/// Replaces the document with its file as one change that undo reverts.
#[tauri::command(async)]
fn reload_document(state: Doc) -> CommandResult<DocumentState> {
    let mut session = state.session();
    session.reload().map_err(view)?;
    Ok(session.state())
}

#[tauri::command(async)]
fn apply_edit(
    state: Doc,
    command: EditCommand,
    expected_revision: Option<u64>,
) -> CommandResult<DocumentState> {
    let mut session = state.session();
    // The window sends the revision of the document it shows, so that an
    // edit made from an outdated view is refused instead of applied.
    session
        .transact(expected_revision, vec![command])
        .map_err(view)?;
    Ok(session.state())
}

#[tauri::command(async)]
fn apply_edits(
    state: Doc,
    commands: Vec<EditCommand>,
    expected_revision: Option<u64>,
) -> CommandResult<DocumentState> {
    let mut session = state.session();
    // Several commands that make one change for the person: one revision,
    // one undo step, or nothing.
    session
        .transact(expected_revision, commands)
        .map_err(view)?;
    Ok(session.state())
}

/// Where the node `command` adds could be connected (`Session::insertion_offer`).
#[tauri::command(async)]
fn insertion_offer(state: Doc, command: EditCommand) -> CommandResult<InsertionOffer> {
    state
        .session()
        .insertion_offer(command)
        .map_err(|e| view(e.into()))
}

/// What differs from the saved file, or from another (`Session::changes`).
#[tauri::command(async)]
fn document_changes(state: Doc, with: Option<PathBuf>) -> CommandResult<DocumentChanges> {
    state.session().changes(with.as_deref()).map_err(view)
}

/// The node types that may come after `node` (`Session::followers`).
#[tauri::command(async)]
fn followers(state: Doc, subgraph: Option<SubgraphId>, node: NodeId) -> Vec<NodeTypeId> {
    state.session().followers(subgraph.as_ref(), &node)
}

/// What could stand at the open end of a connection (`Session::wire_ends`).
#[tauri::command(async)]
fn wire_ends(
    state: Doc,
    subgraph: Option<SubgraphId>,
    node: NodeId,
    port: PortId,
    direction: PortDirection,
) -> Vec<WireEnd> {
    let session = state.session();
    session.wire_ends(subgraph.as_ref(), &node, &port, direction)
}

/// What makes `from` fit `to` (`Session::conversions`).
#[tauri::command(async)]
fn conversions(
    state: Doc,
    subgraph: Option<SubgraphId>,
    from: PortRef,
    to: PortRef,
) -> Vec<Conversion> {
    let session = state.session();
    session.conversions(subgraph.as_ref(), &from, &to)
}

/// What `node` reads and what reads it, all the way (`Session::reach`).
#[tauri::command(async)]
fn reach(state: Doc, subgraph: Option<SubgraphId>, node: NodeId) -> Reach {
    state.session().reach(subgraph.as_ref(), &node)
}

/// The nodes of a graph in order, as a proposal (`Session::arrangement`).
#[tauri::command(async)]
fn arrangement(
    state: Doc,
    subgraph: Option<SubgraphId>,
    sizes: BTreeMap<NodeId, Size>,
) -> BTreeMap<NodeId, Position> {
    state.session().arrangement(subgraph.as_ref(), &sizes)
}

/// One change for which other nodes make room (`Session::transact_moving`).
#[tauri::command(async)]
fn apply_edits_moving(
    state: Doc,
    commands: Vec<EditCommand>,
    expected_revision: Option<u64>,
    subgraph: Option<SubgraphId>,
    moves: BTreeMap<NodeId, Position>,
) -> CommandResult<DocumentState> {
    let mut session = state.session();
    session
        .transact_moving(expected_revision, commands, subgraph.as_ref(), moves)
        .map_err(view)?;
    Ok(session.state())
}

#[tauri::command(async)]
fn connection_candidates(
    state: Doc,
    subgraph: Option<SubgraphId>,
    node: NodeId,
    port: PortId,
    direction: PortDirection,
) -> Vec<PortRef> {
    // Worked out on a copy: an edit sent meanwhile (the connection itself,
    // when the hand is quick) does not wait for the answer.
    let query = state.session().candidate_query();
    query.candidates(subgraph.as_ref(), &node, &port, direction)
}

#[tauri::command(async)]
fn check_expression(
    state: Doc,
    subgraph: Option<SubgraphId>,
    target: ExpressionTarget,
    text: String,
) -> CommandResult<ExpressionCheck> {
    state
        .session()
        .check_expression_in(subgraph.as_ref(), &target, &text)
        .map_err(view)
}

#[tauri::command(async)]
fn literal_overlays(
    state: Doc,
    ty: Type,
    literal: Literal,
    placement: Option<Placement>,
) -> CommandResult<Vec<Overlay>> {
    state
        .session()
        .literal_overlays(&ty, &literal, placement.as_ref())
        .map_err(view)
}

#[tauri::command(async)]
fn placements_for(
    state: Doc,
    image: ImageHandle,
    frame: String,
) -> CommandResult<Vec<PlacementCandidate>> {
    state.session().placements_for(image, &frame).map_err(view)
}

#[tauri::command(async)]
fn move_handle(
    state: Doc,
    ty: Type,
    literal: Literal,
    handle: String,
    x: f64,
    y: f64,
    placement: Option<Placement>,
) -> CommandResult<Literal> {
    state
        .session()
        .move_handle(&ty, &literal, &handle, x, y, placement.as_ref())
        .map_err(view)
}

/// The constant moved as a whole (`Session::move_shape`); changes nothing.
#[tauri::command(async)]
fn move_shape(
    state: Doc,
    ty: Type,
    literal: Literal,
    from: [f64; 2],
    to: [f64; 2],
    placement: Option<Placement>,
) -> CommandResult<Literal> {
    state
        .session()
        .move_shape(&ty, &literal, from, to, placement.as_ref())
        .map_err(view)
}

/// The constant without a vertex (`Session::remove_handle`); changes nothing.
#[tauri::command(async)]
fn remove_handle(state: Doc, ty: Type, literal: Literal, handle: String) -> CommandResult<Literal> {
    state
        .session()
        .remove_handle(&ty, &literal, &handle)
        .map_err(view)
}

/// The literal of a value created by pointing at an image of `frame`
/// (`Session::create_geometry`); changes nothing.
#[tauri::command(async)]
fn create_geometry(
    state: Doc,
    ty: Type,
    frame: String,
    points: Vec<[f64; 2]>,
    placement: Option<Placement>,
) -> CommandResult<Literal> {
    state
        .session()
        .create_geometry(&ty, &frame, &points, placement.as_ref())
        .map_err(view)
}

/// The values a shape drawn on an image can be used as (`Session::shape_values`).
#[tauri::command(async)]
fn shape_values(
    state: Doc,
    image: ImageHandle,
    shape: MeasureShape,
) -> CommandResult<Vec<ShapeValue>> {
    state.session().shape_values(image, &shape).map_err(view)
}

/// What a shape of any picture is as the value of an input (`Session::place_shape`).
#[tauri::command(async)]
fn place_shape(
    state: Doc,
    subgraph: Option<SubgraphId>,
    node: NodeId,
    port: PortId,
    shape: ShapeValue,
    from: PictureSpace,
    assume: Option<Assumption>,
) -> CommandResult<Carry> {
    state
        .session()
        .place_shape(subgraph.as_ref(), (&node, &port), &shape, &from, assume)
        .map_err(view)
}

#[tauri::command(async)]
fn image_histogram(
    state: Doc,
    image: ImageHandle,
    region: Option<PixelRect>,
) -> CommandResult<Histogram> {
    state.session().image_histogram(image, region).map_err(view)
}

#[tauri::command(async)]
fn image_profile(
    state: Doc,
    image: ImageHandle,
    from: [f64; 2],
    to: [f64; 2],
) -> CommandResult<Profile> {
    state.session().image_profile(image, from, to).map_err(view)
}

/// Plot `index` of an output of the last run (ADR 0043).
#[tauri::command(async)]
fn output_plot(
    state: Doc,
    // The node's path: its id, or `call/0/node` inside subgraph runs.
    node: String,
    port: PortId,
    index: u32,
) -> CommandResult<ov_core::Plot> {
    state
        .session()
        .output_plot(&node, &port, index)
        .map_err(view)
}

/// A bounded look into a tensor output of the last run (ADR 0056).
#[tauri::command(async)]
fn tensor_window(
    state: Doc,
    // The node's path: its id, or `call/0/node` inside subgraph runs.
    node: String,
    port: PortId,
    index: Vec<usize>,
    offset: usize,
    limit: usize,
) -> CommandResult<ov_core::TensorWindow> {
    state
        .session()
        .tensor_window(&node, &port, &index, offset, limit)
        .map_err(view)
}

/// A two-axis selection of a tensor output as a picture (ADR 0059).
#[tauri::command(async)]
fn tensor_feature_map(
    state: Doc,
    // The node's path: its id, or `call/0/node` inside subgraph runs.
    node: String,
    port: PortId,
    index: Vec<usize>,
    max_side: usize,
) -> CommandResult<ov_core::FeatureMap> {
    state
        .session()
        .tensor_feature_map(&node, &port, &index, max_side)
        .map_err(view)
}

#[tauri::command(async)]
fn relate_images(
    state: Doc,
    a: ImageHandle,
    b: ImageHandle,
    through: Option<ov_session::PlacementRef>,
) -> CommandResult<ImageRelation> {
    let session = state.session();
    match through {
        None => session.relate_images(a, b),
        Some(through) => {
            session.relate_images_through(a, b, &through.node, &through.port, through.index)
        }
    }
    .map_err(view)
}

#[tauri::command(async)]
fn sample_values(
    state: Doc,
    image: ImageHandle,
    x: u32,
    y: u32,
) -> CommandResult<Option<Vec<f64>>> {
    state.session().sample_values(image, x, y).map_err(view)
}

#[tauri::command(async)]
fn image_calibration(state: Doc, image: ImageHandle) -> CommandResult<CalibrationQuery> {
    state.session().image_calibration(image).map_err(view)
}

#[tauri::command(async)]
fn measure_image(
    state: Doc,
    image: ImageHandle,
    shape: MeasureShape,
    unit: Option<String>,
    through: Option<OutputRef>,
) -> CommandResult<Measurement> {
    state
        .session()
        .measure_image(image, &shape, unit.as_deref(), through.as_ref())
        .map_err(view)
}

#[tauri::command(async)]
fn pin_image(state: Doc, image: ImageHandle, label: String) -> CommandResult<PinnedImage> {
    state.session().pin_image(image, label).map_err(view)
}

/// Saves an output of the last run as resource files (ADR 0042); existing
/// files are replaced only with `overwrite`.
#[tauri::command(async)]
fn export_output(
    state: Doc,
    // The node's path: its id, or `call/0/node` inside subgraph runs.
    node: String,
    port: PortId,
    path: String,
    overwrite: bool,
) -> CommandResult<ov_session::ResourceInfo> {
    let policy = if overwrite {
        ov_session::Overwrite::Replace
    } else {
        ov_session::Overwrite::Refuse
    };
    state
        .session()
        .export_output(&node, &port, std::path::Path::new(&path), policy)
        .map_err(view)
}

/// Reads and checks a resource file and describes it.
#[tauri::command(async)]
fn inspect_resource(state: Doc, path: String) -> CommandResult<ov_session::ResourceInfo> {
    state
        .session()
        .inspect_resource(std::path::Path::new(&path))
        .map_err(view)
}

/// The commands that reference a resource file from the document; the
/// frontend applies them as one change.
/// What creating a resource from a source file would give (ADR 0057);
/// nothing is written.
#[tauri::command(async)]
fn preview_resource(
    state: Doc,
    format: String,
    source: String,
    options: serde_json::Value,
) -> CommandResult<ov_core::ResourceSummary> {
    state
        .session()
        .preview_resource(&format, std::path::Path::new(&source), &options)
        .map_err(view)
}

/// Creates a resource from a source file and saves it (ADR 0057);
/// existing files are replaced only with `overwrite`.
#[tauri::command(async)]
fn create_resource(
    state: Doc,
    source: String,
    options: serde_json::Value,
    path: String,
    overwrite: bool,
) -> CommandResult<ov_session::ResourceInfo> {
    let policy = if overwrite {
        ov_session::Overwrite::Replace
    } else {
        ov_session::Overwrite::Refuse
    };
    state
        .session()
        .create_resource(
            std::path::Path::new(&source),
            &options,
            std::path::Path::new(&path),
            policy,
        )
        .map_err(view)
}

/// Writes the starter workflow of a resource file (ADR 0058) and returns
/// its path; an existing workflow is replaced only with `overwrite`.
#[tauri::command(async)]
fn create_starter(
    state: Doc,
    resource: String,
    to: String,
    overwrite: bool,
) -> CommandResult<String> {
    let policy = if overwrite {
        ov_session::Overwrite::Replace
    } else {
        ov_session::Overwrite::Refuse
    };
    state
        .session()
        .create_starter(
            std::path::Path::new(&resource),
            std::path::Path::new(&to),
            policy,
        )
        .map(|p| p.display().to_string())
        .map_err(view)
}

/// The resource files the document's loader nodes read, checked now.
#[tauri::command(async)]
fn resource_uses(state: Doc) -> CommandResult<Vec<ov_session::ResourceUse>> {
    Ok(state.session().resource_uses())
}

/// The commands that make a loader node read another resource file (not
/// applied).
#[tauri::command(async)]
fn replace_resource(
    state: Doc,
    subgraph: Option<SubgraphId>,
    node: NodeId,
    path: String,
) -> CommandResult<ov_session::ResourceReference> {
    state
        .session()
        .replace_resource(subgraph.as_ref(), &node, std::path::Path::new(&path))
        .map_err(view)
}

#[tauri::command(async)]
fn reference_resource(state: Doc, path: String) -> CommandResult<ov_session::ResourceReference> {
    state
        .session()
        .reference_resource(std::path::Path::new(&path))
        .map_err(view)
}

#[tauri::command(async)]
fn unpin_image(state: Doc, image: ImageHandle) -> CommandResult<()> {
    state.session().unpin_image(image).map_err(view)
}

#[tauri::command(async)]
fn pinned_images(state: Doc) -> Vec<PinnedImage> {
    state.session().pinned_images()
}

/// Run overlays of another frame, drawn over an image through a placement
/// the run found (`placements_for`). Stateless.
#[tauri::command(async)]
fn place_overlays(overlays: Vec<Overlay>, placement: Placement) -> CommandResult<Vec<Overlay>> {
    ov_session::place_overlays(&overlays, &placement).map_err(view)
}

#[tauri::command(async)]
fn copy_nodes(
    state: Doc,
    subgraph: Option<SubgraphId>,
    nodes: Vec<NodeId>,
) -> CommandResult<Fragment> {
    state
        .session()
        .copy_nodes(subgraph.as_ref(), &nodes)
        .map_err(view)
}

#[tauri::command(async)]
fn paste_commands(
    state: Doc,
    subgraph: Option<SubgraphId>,
    fragment: Fragment,
    offset: Position,
) -> CommandResult<Vec<EditCommand>> {
    state
        .session()
        .paste_commands(subgraph.as_ref(), &fragment, offset)
        .map_err(view)
}

#[tauri::command(async)]
fn undo(state: Doc) -> CommandResult<DocumentState> {
    let mut session = state.session();
    session.undo().map_err(view)?;
    Ok(session.state())
}

#[tauri::command(async)]
fn redo(state: Doc) -> CommandResult<DocumentState> {
    let mut session = state.session();
    session.redo().map_err(view)?;
    Ok(session.state())
}

#[tauri::command(async)]
fn update_layout(state: Doc, update: LayoutUpdate) -> DocumentState {
    let mut session = state.session();
    session.update_layout(update);
    session.state()
}

/// Runs the workflow with the engine. The session is locked only to prepare
/// the run and to store its result, not while nodes execute, so the UI can
/// keep editing, and can cancel. With `reuse` what did not change since an
/// earlier run is not computed again; the report says so for each node.
#[tauri::command(async)]
fn run_workflow(state: Doc, reuse: bool) -> CommandResult<RunView> {
    let request = ov_session::RunRequest {
        reuse,
        ..Default::default()
    };
    let job = state.session().begin_run_with(&request).map_err(view)?;
    let outcome = ov_core::threads::urgent(|| job.execute());
    state.session().finish_run(outcome).map_err(view)
}

/// Runs the workflow under the debugger (`docs/debugging.md`): the one
/// real run, paused where `settings` say. Returns when the run ends;
/// meanwhile `debug_state` shows where it waits, `debug_command` moves it
/// on and `cancel_run` stops it.
#[tauri::command(async)]
fn debug_workflow(
    state: Doc,
    data: State<'_, data::DataState>,
    settings: DebugSettings,
    run_to: Option<Breakpoint>,
) -> CommandResult<RunView> {
    let control = DebugControl::with(settings, data.registry()).map_err(no_expression)?;
    if let Some(target) = run_to {
        control.run_to(target);
    }
    let job = state
        .session()
        .begin_run_with(&ov_session::RunRequest {
            debug: Some(Arc::clone(&control)),
            ..Default::default()
        })
        .map_err(view)?;
    *state.debug() = Some(DebugRun {
        control: Arc::clone(&control),
        shown: None,
    });
    let outcome = job.execute();
    {
        // A newer debug run replaced this one's control: leave it alone.
        let mut debug = state.debug();
        if debug
            .as_ref()
            .is_some_and(|run| Arc::ptr_eq(&run.control, &control))
        {
            *debug = None;
        }
    }
    state.session().finish_run(outcome).map_err(view)
}

/// Where the debug run waits, with the values of its graph; `None` while
/// it runs or when there is none.
#[tauri::command(async)]
fn debug_state(state: Doc) -> Option<PauseView> {
    let mut debug = state.debug();
    let run = debug.as_mut()?;
    let Some(point) = run.control.paused() else {
        run.shown = None;
        return None;
    };
    if let Some(shown) = run.shown.as_ref().filter(|s| s.sequence == point.sequence) {
        return Some(shown.clone());
    }
    let shown = state.session().pause_view(point);
    run.shown = Some(shown.clone());
    Some(shown)
}

/// Continues, steps or pauses the debug run; false when the command does
/// not apply (no debug run, or a step while it is running).
#[tauri::command(async)]
fn debug_command(state: Doc, command: DebugCommand) -> bool {
    state
        .debug()
        .as_ref()
        .is_some_and(|run| run.control.command(command))
}

/// Runs the debug run in progress on to `target` and pauses there once;
/// false when there is no debug run.
#[tauri::command(async)]
fn debug_run_to(state: Doc, target: Breakpoint) -> bool {
    match state.debug().as_ref() {
        Some(run) => {
            run.control.run_to(target);
            true
        }
        None => false,
    }
}

/// Replaces what the debug run in progress, if any, stops at and shows. A
/// run that waits shows the new watches at once.
#[tauri::command(async)]
fn debug_settings(state: Doc, settings: DebugSettings) -> CommandResult<()> {
    settings.check().map_err(no_expression)?;
    let mut debug = state.debug();
    if let Some(run) = debug.as_mut() {
        run.control.set_breakpoints(settings.breakpoints);
        run.control.set_events(settings.events);
        (run.control.set_watches(settings.watches)).map_err(no_expression)?;
        run.shown = None;
    }
    Ok(())
}

/// Computes an expression where the debug run waits; `None` when it does not.
#[tauri::command(async)]
fn debug_evaluate(state: Doc, text: String) -> Option<WatchView> {
    let control = state.debug().as_ref().map(|run| run.control.clone())?;
    control.evaluate(&text).map(WatchView::from)
}

fn no_expression(message: String) -> ErrorView {
    ErrorView {
        kind: "debug".to_owned(),
        message,
        diagnostics: Vec::new(),
    }
}

fn dataset_error(error: ov_session::DatasetError) -> ErrorView {
    view(SessionError::Dataset(error))
}

/// Creates a dataset manifest and opens it; an existing file is not replaced.
#[tauri::command(async)]
fn new_dataset(state: Doc, path: String, name: String) -> CommandResult<DatasetView> {
    let open = OpenDataset::create(Path::new(&path), &name).map_err(dataset_error)?;
    let shown = open.view();
    *state.dataset() = Some(open);
    Ok(shown)
}

#[tauri::command(async)]
fn open_dataset(state: Doc, path: String) -> CommandResult<DatasetView> {
    let open = OpenDataset::open(Path::new(&path)).map_err(dataset_error)?;
    let shown = open.view();
    *state.dataset() = Some(open);
    Ok(shown)
}

#[tauri::command(async)]
fn close_dataset(state: Doc) {
    *state.dataset() = None;
}

#[tauri::command(async)]
fn get_dataset(state: Doc) -> Option<DatasetView> {
    state.dataset().as_ref().map(OpenDataset::view)
}

/// Applies and saves one change to the open dataset.
#[tauri::command(async)]
fn edit_dataset(state: Doc, edit: DatasetEdit) -> CommandResult<DatasetView> {
    let mut dataset = state.dataset();
    let Some(open) = dataset.as_mut() else {
        return Err(view(SessionError::Batch("no dataset is open".into())));
    };
    open.edit(edit).map_err(dataset_error)?;
    Ok(open.view())
}

/// Runs the document's workflow over samples of the open dataset. The
/// session is locked only to prepare the batch; results are polled with
/// `batch_progress` and the batch stopped with `cancel_batch`.
#[tauri::command(async)]
fn run_batch(
    state: Doc,
    tasks: State<'_, tasks::WindowTasks>,
    request: BatchRequest,
) -> CommandResult<BatchReport> {
    let job = {
        let dataset = state.dataset();
        let Some(open) = dataset.as_ref() else {
            return Err(view(SessionError::Batch("no dataset is open".into())));
        };
        state
            .session()
            .begin_batch(open.dataset(), &open.folder(), &request, Default::default())
            .map_err(view)?
    };
    let cancel = CancellationToken::new();
    let progress = Arc::new(Mutex::new(BatchProgress {
        total: u32::try_from(job.len()).unwrap_or(u32::MAX),
        results: Vec::new(),
    }));
    *state.batch() = Some(BatchRun {
        cancel: cancel.clone(),
        progress: Arc::clone(&progress),
    });
    let file = state.session().path().map(Path::to_path_buf);
    let of = job.len() as u64;
    let what = ("workflow.batch", format!("{of} samples of the dataset"));
    let found = serde_json::json!({"batch": true});
    let report = tasks.during(what, file.as_deref(), found, &cancel, |running| {
        running.progress(0, of);
        Ok(job.execute(&cancel, |result| {
            let mut progress = lock(&progress);
            progress.results.push(result.clone());
            running.progress(progress.results.len() as u64, of);
        }))
    });
    *state.batch() = None;
    report
}

#[tauri::command(async)]
fn batch_progress(state: Doc) -> Option<BatchProgress> {
    state
        .batch()
        .as_ref()
        .map(|run| lock(&run.progress).clone())
}

#[tauri::command(async)]
fn cancel_batch(state: Doc) {
    if let Some(run) = state.batch().as_ref() {
        run.cancel.cancel();
    }
}

#[tauri::command(async)]
fn cancel_run(state: Doc) {
    state.session().cancel_run();
}

/// What the run in progress has done so far; `null` when none is running.
#[tauri::command(async)]
fn run_progress(state: Doc) -> Option<RunProgressView> {
    state.session().run_progress()
}

/// Whether the frontend installs its read-only test interface
/// (`window.__openvisionTest`, see `src/lib/viewer/probe.ts`): only in a
/// debug build started for the end-to-end scenarios, i.e. with
/// `OV_E2E_DEVTOOLS_PORT` set. Release builds always answer `false`.
#[tauri::command]
fn test_interface() -> bool {
    cfg!(debug_assertions) && std::env::var_os("OV_E2E_DEVTOOLS_PORT").is_some()
}

/// The next scripted answer to a file dialog, for the end-to-end scenarios:
/// only in a debug build started with `OV_E2E_DEVTOOLS_PORT` and
/// `OV_E2E_DIALOG_ANSWERS` (a file holding a JSON array of answers: a path,
/// a list of paths or null for a cancelled dialog). The first answer is
/// taken from the file. `None` when no answer is scripted: the frontend
/// then shows the real dialog.
#[tauri::command]
fn e2e_dialog_answer() -> Option<serde_json::Value> {
    if !test_interface() {
        return None;
    }
    let file = std::env::var_os("OV_E2E_DIALOG_ANSWERS")?;
    let text = std::fs::read_to_string(&file).ok()?;
    let mut answers: Vec<serde_json::Value> = serde_json::from_str(&text).ok()?;
    if answers.is_empty() {
        return None;
    }
    let answer = answers.remove(0);
    std::fs::write(&file, serde_json::to_string(&answers).ok()?).ok()?;
    Some(serde_json::json!({ "answer": answer }))
}

#[tauri::command(async)]
fn get_last_run(state: Doc) -> Option<RunView> {
    state.session().last_run().cloned()
}

/// Answers `ovimage://localhost/<handle>?max=<pixels>` with the binary
/// preview described in `ov_session::encode_preview`, and
/// `…/<handle>?x=&y=&w=&h=&level=` with a region (`ov_session::encode_region`).
///
/// `…/studio/<handle>` answers the same for the image the Calibration
/// Studio shows, `…/data/<handle>` for those of the Dataset Studio.
fn image_response(
    state: &AppState,
    studio: &studio::StudioState,
    data: &data::DataState,
    learned: &learning::Demonstrations,
    path: &str,
    query: Option<&str>,
) -> Response<Cow<'static, [u8]>> {
    let respond = |status: StatusCode, content_type: &str, body: Vec<u8>| {
        Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, content_type)
            // The web view's origin differs from the scheme's; previews are
            // not secret from our own frontend.
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            // Handles are scoped to one run: never serve a cached image.
            .header(header::CACHE_CONTROL, "no-store")
            .body(Cow::Owned(body))
            .unwrap_or_else(|_| Response::new(Cow::Borrowed(&[][..])))
    };
    // A dataset thumbnail: `…/sample/<id>?max=<pixels>&document=<number>`.
    if let Some(sample) = path.trim_start_matches('/').strip_prefix("sample/") {
        let asked = |name: &str| {
            let mut pairs = query.unwrap_or_default().split('&');
            pairs.find_map(|pair| pair.strip_prefix(name)?.parse::<u32>().ok())
        };
        let max = asked("max=").unwrap_or(96);
        let document = state.get(asked("document=").unwrap_or(0));
        // Only the file is looked up under the lock; it is read without it.
        let dataset = document.as_ref().map(|document| document.dataset());
        let file = match dataset.as_ref().and_then(|dataset| dataset.as_ref()) {
            Some(open) => open.sample_file(&SampleId(sample.to_string())),
            None => {
                return respond(
                    StatusCode::NOT_FOUND,
                    "text/plain",
                    b"no dataset is open".to_vec(),
                );
            }
        };
        let read = |path: &Path| ov_std::read_image(path).map_err(|e| e.to_string());
        return match file.and_then(|file| ov_session::thumbnail(&file, max, &read)) {
            Ok(body) => respond(StatusCode::OK, "application/octet-stream", body),
            Err(error) => respond(
                StatusCode::NOT_FOUND,
                "text/plain",
                error.to_string().into_bytes(),
            ),
        };
    }
    let plain = path.trim_start_matches('/');
    let of_studio = plain.strip_prefix("studio/");
    let of_data = plain.strip_prefix("data/");
    let of_learning = plain.strip_prefix("learning/");
    let request =
        match parse_image_request(of_studio.or(of_data).or(of_learning).unwrap_or(path), query) {
            Ok(request) => request,
            Err(message) => {
                return respond(StatusCode::BAD_REQUEST, "text/plain", message.into_bytes());
            }
        };
    let handle = match request {
        ImageRequest::Preview { handle, .. } | ImageRequest::Region { handle, .. } => handle,
    };
    // Hold the lock only to take a reference-counted clone of the image.
    let found = match (of_studio, of_data, of_learning) {
        (Some(_), _, _) => studio.image(handle).ok_or(SessionError::StaleImage(handle)),
        (_, Some(_), _) => data.image(handle).ok_or(SessionError::StaleImage(handle)),
        (_, _, Some(_)) => learned
            .image(handle)
            .ok_or(SessionError::StaleImage(handle)),
        _ => match state.of_image(handle) {
            Some(document) => document.session().image(handle),
            None => Err(SessionError::StaleImage(handle)),
        },
    };
    let image = match found {
        Ok(image) => image,
        Err(error) => {
            return respond(
                StatusCode::NOT_FOUND,
                "text/plain",
                error.to_string().into_bytes(),
            );
        }
    };
    let body = match request {
        ImageRequest::Preview { max_dimension, .. } => Ok(encode_preview(&image, max_dimension)),
        ImageRequest::Region { region, .. } => encode_region(&image, &region),
    };
    match body {
        Ok(body) => respond(StatusCode::OK, "application/octet-stream", body),
        Err(error) => respond(
            StatusCode::BAD_REQUEST,
            "text/plain",
            error.to_string().into_bytes(),
        ),
    }
}

/// The registry of statically linked extensions. Like the CLI's, this is a
/// composition root: the only place in the application naming extensions.
fn build_registry(
    installed: &ov_train::service::Installed,
) -> Result<Registry, ov_core::RegistryError> {
    let mut registry = Registry::with_core()?;
    registry.load(&ov_std::StdExtension)?;
    registry.load(&ov_ext_example::ExampleExtension)?;
    registry.load(&ov_ext_example::ExampleSpatialExtension)?;
    registry.load(&ov_calib::CalibrationExtension)?;
    registry.load(&ov_opencv::OpenCvExtension)?;
    registry.load(&ov_codes::CodesExtension)?;
    registry.load(&ov_learn::LearnExtension)?;
    registry.load(&ov_ai::AiExtension)?;
    registry.load(&ov_ext_example::ExampleCalibrationExtension)?;
    registry.load(&ov_onnx::OnnxExtension)?;
    registry.load(&ov_data::DataExtension)?;
    registry.load(&ov_eval::EvalExtension)?;
    registry.load(&ov_optimize::OptimizeExtension)?;
    registry.load(&ov_train::TrainExtension)?;
    registry.load(&ov_ext_example::ExampleDataExtension)?;
    installed.load(&mut registry)?;
    Ok(registry)
}

/// Starts the application. A workflow path given as the first command-line
/// argument is opened at start-up.
/// The application's context. In debug builds, `OV_E2E_DEVTOOLS_PORT`
/// opens the web view's debugging endpoint on that port for the end-to-end
/// scenarios: the browser arguments are set on the window itself, because
/// the window's own arguments are always passed to WebView2 (the
/// `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` variable alone did not open the
/// endpoint on hosted Windows runners). Release builds ignore the variable.
fn context() -> tauri::Context<tauri::Wry> {
    #[allow(unused_mut)]
    let mut context = tauri::generate_context!();
    #[cfg(debug_assertions)]
    if let Some(port) = std::env::var("OV_E2E_DEVTOOLS_PORT")
        .ok()
        .and_then(|p| p.parse::<u16>().ok())
    {
        for window in &mut context.config_mut().app.windows {
            // wry's defaults, which a value of our own replaces.
            window.additional_browser_args = Some(format!(
                "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
                 --remote-debugging-port={port}"
            ));
        }
    }
    context
}

/// Whether the window was asked if it may close, and did not answer yet.
#[derive(Default)]
struct Leaving(AtomicBool);

/// The answer to `leaving`: closes the window, or lets it be asked anew.
#[tauri::command]
fn answer_leaving(window: tauri::Window, leaving: State<'_, Leaving>, close: bool) {
    leaving.0.store(false, Ordering::Release);
    if close {
        let _ = window.destroy();
    }
}

/// How the window calls the copy of an experiment.
fn experiment_name(file: &Path) -> String {
    let name = file.file_name().map(|f| f.to_string_lossy().into_owned());
    format!("the experiment {}", name.unwrap_or_default())
}

/// What closing the window would lose.
fn unsaved_work(documents: &[Arc<documents::Document>], calibration: bool) -> Vec<String> {
    let mut unsaved = Vec::new();
    let changed = documents.iter().filter_map(|document| {
        let session = document.session();
        let name = || match (document.experiment(), session.path()) {
            (Some(experiment), _) => experiment_name(experiment),
            (None, Some(path)) => {
                (path.file_name()).map_or_else(String::new, |f| f.to_string_lossy().into_owned())
            }
            (None, None) => "a new workflow".to_owned(),
        };
        session.has_unsaved_work().then(name)
    });
    unsaved.extend(changed);
    if calibration {
        unsaved.push("the calibration project".to_owned());
    }
    unsaved
}

/// Saves every workflow with unsaved work to its own file, as the window's
/// *Save* does; what could not be saved is said, with why. A file another
/// program changed is not replaced (`externally_modified`), and a new
/// workflow has no file to go to: both stay open.
fn save_all(documents: &[Arc<documents::Document>]) -> Vec<String> {
    let mut left = Vec::new();
    for document in documents {
        let mut session = document.session();
        if !session.has_unsaved_work() {
            continue;
        }
        // The copy of an experiment goes back into its experiment file.
        if let Some(experiment) = document.experiment() {
            if let Err(error) = ov_session::Experiment::keep_copy(experiment, &mut session) {
                left.push(format!("{} ({error})", experiment_name(experiment)));
            }
            continue;
        }
        let name = match session.path().and_then(Path::file_name) {
            Some(file) => file.to_string_lossy().into_owned(),
            None => "a new workflow".to_owned(),
        };
        if let Err(error) = session.save(None) {
            let why = match error {
                SessionError::NoPath => "it has no file yet".to_owned(),
                SessionError::ExternallyModified { .. } => {
                    "another program changed its file".to_owned()
                }
                other => other.to_string(),
            };
            left.push(format!("{name} ({why})"));
        }
    }
    left
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    // Work in the background leaves a thread to what a person waits for.
    ov_core::threads::set_reserved(1);
    // Looking for training workers reads their manifests and starts none.
    let installed = ov_train::service::Installed::find();
    let registry = Arc::new(build_registry(&installed)?);
    let mut session = Session::new(registry.clone());
    // The in-memory journal of the example extension, so that workflows
    // using its node with an effect can run here.
    let resources = ov_core::Resources::new().with(ov_ext_example::Journal::new());
    let host = ov_data::RunHost {
        resources: resources.clone(),
        ..Default::default()
    };
    session.set_resources(resources.clone());
    if let Some(path) = std::env::args_os().nth(1).map(PathBuf::from) {
        if let Err(error) = session.open(&path) {
            eprintln!("warning: cannot open `{}`: {error}", path.display());
        }
    }
    // A dataset given after the workflow is open in the Dataset tab.
    let dataset = std::env::args_os()
        .nth(2)
        .map(PathBuf::from)
        .and_then(|path| match OpenDataset::open(&path) {
            Ok(open) => Some(open),
            Err(error) => {
                eprintln!("warning: cannot open dataset `{}`: {error}", path.display());
                None
            }
        });

    let state = AppState::new(registry.clone(), resources);
    state.insert(session, dataset);

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(state)
        .manage(Leaving::default())
        .manage(tasks::WindowTasks::new())
        .manage(learning::Demonstrations::default())
        .manage(studio::StudioState::new(registry.clone()))
        .manage(assistant::AssistantState::new(registry.clone()))
        .manage(data::DataState::new(registry, host, installed))
        .on_window_event(|window, event| {
            if matches!(event, WindowEvent::Destroyed) {
                window.state::<assistant::AssistantState>().stop();
            }
            let WindowEvent::CloseRequested { api, .. } = event else {
                return;
            };
            let unsaved = unsaved_work(
                &window.state::<AppState>().all(),
                window.state::<studio::StudioState>().unsaved(),
            );
            // Nothing here goes on without the window (docs/tasks.md).
            let mut working = window.state::<tasks::WindowTasks>().active();
            working.extend(window.state::<data::DataState>().working());
            // The assistant's work is among the window's tasks.
            let mut why = Vec::new();
            if !unsaved.is_empty() {
                why.push(format!("Not saved: {}.", unsaved.join(" and ")));
            }
            if !working.is_empty() {
                why.push(format!("Still at work: {}. It stops.", working.join(", ")));
            }
            if why.is_empty() {
                return;
            }
            // Nothing is lost without a question, however the window is closed.
            api.prevent_close();
            // The window asks, as it asks everything. Should it not answer, the
            // next press on its cross is asked by the system.
            let asked = &window.state::<Leaving>().0;
            if !asked.swap(true, Ordering::AcqRel) {
                let question = serde_json::json!({ "unsaved": unsaved, "working": working });
                if window.emit("leaving", question).is_ok() {
                    return;
                }
            }
            let closing = window.clone();
            if unsaved.is_empty() {
                window
                    .dialog()
                    .message(format!("{} Close all the same?", why.join(" ")))
                    .title("OpenVision Studio")
                    .kind(MessageDialogKind::Warning)
                    .buttons(MessageDialogButtons::OkCancelCustom(
                        "Stop and close".into(),
                        "Keep working".into(),
                    ))
                    .show(move |close| {
                        if close {
                            let _ = closing.destroy();
                        }
                    });
                return;
            }
            // Save, Don't save, Cancel: as the window asks it.
            window
                .dialog()
                .message(format!("{} Save before closing?", why.join(" ")))
                .title("OpenVision Studio")
                .kind(MessageDialogKind::Warning)
                .buttons(MessageDialogButtons::YesNoCancelCustom(
                    "Save".into(),
                    "Don't save".into(),
                    "Cancel".into(),
                ))
                .show_with_result(move |answer| {
                    let save = match answer {
                        MessageDialogResult::Yes => true,
                        MessageDialogResult::No => false,
                        MessageDialogResult::Custom(label) if label == "Save" => true,
                        MessageDialogResult::Custom(label) if label == "Don't save" => false,
                        _ => return,
                    };
                    if !save {
                        let _ = closing.destroy();
                        return;
                    }
                    let mut left = save_all(&closing.state::<AppState>().all());
                    if closing.state::<studio::StudioState>().unsaved() {
                        left.push("the calibration project (save it in its studio)".to_owned());
                    }
                    if left.is_empty() {
                        let _ = closing.destroy();
                        return;
                    }
                    // What could not be saved stays open, and is said.
                    closing
                        .dialog()
                        .message(format!(
                            "Not saved: {}. The window stays open.",
                            left.join(", ")
                        ))
                        .title("OpenVision Studio")
                        .kind(MessageDialogKind::Warning)
                        .show(|_| {});
                });
        })
        .register_asynchronous_uri_scheme_protocol(IMAGE_SCHEME, |context, request, responder| {
            let app = context.app_handle().clone();
            // Converting pixels is CPU work: keep it off the UI thread.
            std::thread::spawn(move || {
                let state = app.state::<AppState>();
                let uri = request.uri();
                let studio = app.state::<studio::StudioState>();
                let data = app.state::<data::DataState>();
                let learned = app.state::<learning::Demonstrations>();
                let answer =
                    image_response(&state, &studio, &data, &learned, uri.path(), uri.query());
                responder.respond(answer);
            });
        })
        .invoke_handler(tauri::generate_handler![
            assistant::assistant_settings,
            assistant::assistant_configure,
            assistant::assistant_models,
            assistant::assistant_start,
            assistant::assistant_attach,
            assistant::assistant_send,
            assistant::assistant_progress,
            assistant::assistant_proceed,
            assistant::assistant_cancel,
            assistant::assistant_state,
            assistant::assistant_accept,
            assistant::assistant_try,
            assistant::assistant_policy,
            assistant::assistant_rename_conversation,
            assistant::assistant_export_to,
            assistant::assistant_set_policy,
            assistant::assistant_reject,
            assistant::assistant_decide,
            assistant::assistant_consent,
            assistant::assistant_mode,
            assistant::assistant_rename,
            assistant::assistant_conversations,
            assistant::assistant_conversation,
            assistant::assistant_delete_conversation,
            assistant::assistant_export,
            export_output,
            inspect_resource,
            reference_resource,
            preview_resource,
            create_resource,
            create_starter,
            resource_uses,
            replace_resource,
            documents::open_documents,
            documents::add_document,
            documents::document_of,
            documents::close_document,
            documents::open_experiment_copy,
            documents::document_experiment,
            get_catalog,
            get_document,
            new_document,
            open_document,
            save_document,
            apply_edit,
            apply_edits,
            disk_status,
            reload_document,
            connection_candidates,
            insertion_offer,
            document_changes,
            followers,
            wire_ends,
            conversions,
            reach,
            arrangement,
            apply_edits_moving,
            check_expression,
            literal_overlays,
            placements_for,
            move_handle,
            move_shape,
            remove_handle,
            create_geometry,
            shape_values,
            place_shape,
            image_histogram,
            image_profile,
            output_plot,
            tensor_window,
            tensor_feature_map,
            relate_images,
            image_calibration,
            sample_values,
            measure_image,
            pin_image,
            unpin_image,
            pinned_images,
            copy_nodes,
            paste_commands,
            place_overlays,
            undo,
            redo,
            update_layout,
            run_workflow,
            cancel_run,
            run_progress,
            get_last_run,
            debug_workflow,
            debug_state,
            debug_command,
            debug_run_to,
            new_from_template,
            e2e_dialog_answer,
            answer_leaving,
            debug_settings,
            debug_evaluate,
            workbench::preview,
            workbench::cancel_preview,
            workbench::apply_patch,
            workbench::profile_workflow,
            workbench::record_workflow,
            workbench::set_aside,
            workbench::keep_experiment_copy,
            workbench::evaluate_expression,
            learning::demonstrate,
            learning::steps_reached,
            learning::begin_example,
            tasks::window_tasks,
            tasks::window_task_cancel,
            workbench::workbench_ask,
            new_dataset,
            open_dataset,
            close_dataset,
            get_dataset,
            edit_dataset,
            run_batch,
            batch_progress,
            cancel_batch,
            test_interface,
            studio::studio_methods,
            studio::studio_state,
            studio::studio_open,
            studio::studio_close,
            studio::studio_edit,
            studio::studio_undo,
            studio::studio_redo,
            studio::studio_run,
            studio::studio_progress,
            studio::studio_cancel,
            studio::studio_show,
            studio::studio_plots,
            studio::studio_measure,
            studio::studio_transform,
            studio::studio_save,
            studio::studio_save_target,
            studio::studio_save_calibration,
            studio::calibration_compare,
            studio::calibration_mark,
            studio::calibration_check,
            data::data_author,
            data::data_ask,
            data::train_ask,
            data::optimize_ask,
            data::data_progress,
            data::data_cancel,
            data::data_find,
            data::data_close,
            data::data_thumbnail,
            data::data_show,
        ])
        .run(context())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use ov_session::{PREVIEW_HEADER_LEN, PREVIEW_MAGIC};

    #[test]
    fn closing_asks_only_when_something_would_be_lost() {
        let registry = Arc::new(build_registry(&Default::default()).unwrap());
        let state = AppState::new(registry, Default::default());
        state.add();
        state.add();
        assert!(unsaved_work(&state.all(), false).is_empty());
        assert_eq!(
            unsaved_work(&state.all(), true),
            ["the calibration project"]
        );
        (state.all()[1].session())
            .apply(EditCommand::AddNode {
                id: Some("sum".parse().unwrap()),
                node_type: "std.math.add".parse().unwrap(),
                position: None,
            })
            .unwrap();
        assert_eq!(unsaved_work(&state.all(), false), ["a new workflow"]);
    }

    /// *Save* of the system's question when the window does not answer: what
    /// has a file is saved, a file another program changed is not replaced,
    /// and what cannot be saved is said and stays.
    #[test]
    fn closing_with_save_saves_what_it_may_and_says_what_it_did_not() {
        let example = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../examples/foreground-ratio/foreground_ratio.ovflow.json");
        let folder = std::env::temp_dir().join(format!("ov-closing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let [mine, theirs] = ["mine", "theirs"].map(|name| {
            let file = folder.join(format!("{name}.ovflow.json"));
            std::fs::copy(&example, &file).unwrap();
            file
        });
        let registry = Arc::new(build_registry(&Default::default()).unwrap());
        let state = AppState::new(registry.clone(), Default::default());
        for file in [&mine, &theirs] {
            let mut session = Session::new(registry.clone());
            session.open(file).unwrap();
            state.insert(session, None);
        }
        state.add();
        let edit = |document: &Arc<documents::Document>, id: &str| {
            (document.session())
                .apply(EditCommand::AddNode {
                    id: Some(id.parse().unwrap()),
                    node_type: "std.math.add".parse().unwrap(),
                    position: None,
                })
                .unwrap();
        };
        let all = state.all();
        for document in &all {
            edit(document, "sum");
        }
        let changed = std::fs::read_to_string(&theirs).unwrap() + "\n";
        std::fs::write(&theirs, &changed).unwrap();
        let left = save_all(&all);
        assert_eq!(
            left,
            [
                "theirs.ovflow.json (another program changed its file)",
                "a new workflow (it has no file yet)"
            ]
        );
        assert!(std::fs::read_to_string(&mine).unwrap().contains("\"sum\""));
        assert_eq!(std::fs::read_to_string(&theirs).unwrap(), changed);
        assert_eq!(
            unsaved_work(&all, false),
            ["theirs.ovflow.json", "a new workflow"]
        );
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A state whose session has run the example workflow once.
    fn state_after_run() -> (AppState, RunView) {
        let example = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../examples/foreground-ratio/foreground_ratio.ovflow.json");
        let registry = Arc::new(build_registry(&Default::default()).unwrap());
        let mut session = Session::new(registry.clone());
        session.open(&example).unwrap();
        let state = AppState::new(registry, Default::default());
        let id = state.insert(session, None);
        let run = state.get(id).unwrap().session().run().unwrap();
        (state, run)
    }

    fn data() -> data::DataState {
        data::DataState::new(
            Arc::new(Registry::empty()),
            ov_data::RunHost::default(),
            Default::default(),
        )
    }

    fn studio() -> studio::StudioState {
        studio::StudioState::new(Arc::new(Registry::empty()))
    }

    fn first_image(run: &RunView) -> ov_session::ImageInfo {
        run.node_outputs
            .values()
            .flatten()
            .find_map(|output| output.image.clone())
            .expect("the example produces images")
    }

    #[test]
    fn the_registry_contains_the_standard_library_and_the_example_extension() {
        let registry = build_registry(&Default::default()).unwrap();
        assert!(
            registry
                .node(&ov_core::NodeTypeId::new("std.image.threshold").unwrap())
                .is_some()
        );
        assert!(
            registry
                .node(&ov_core::NodeTypeId::new("example.image.invert").unwrap())
                .is_some()
        );
    }

    #[test]
    fn an_image_is_served_as_raw_binary_with_its_header() {
        let (state, run) = state_after_run();
        let info = first_image(&run);
        let response = image_response(
            &state,
            &studio(),
            &data(),
            &learning::Demonstrations::default(),
            &format!("/{}", info.handle.0),
            None,
        );

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "application/octet-stream"
        );
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        let body = response.body();
        assert_eq!(&body[..4], &PREVIEW_MAGIC);
        // Header plus four bytes per pixel: no text encoding of any kind.
        assert_eq!(
            body.len(),
            PREVIEW_HEADER_LEN + info.width as usize * info.height as usize * 4
        );
    }

    #[test]
    fn a_preview_can_be_requested_smaller_than_the_image() {
        let (state, run) = state_after_run();
        let info = first_image(&run);
        let response = image_response(
            &state,
            &studio(),
            &data(),
            &learning::Demonstrations::default(),
            &format!("/{}", info.handle.0),
            Some("max=2"),
        );
        assert_eq!(response.status(), StatusCode::OK);
        let body = response.body();
        let field =
            |index: usize| u32::from_le_bytes(body[index * 4..index * 4 + 4].try_into().unwrap());
        assert!(
            field(2) <= 2 && field(3) <= 2,
            "preview is at most 2 pixels wide and high"
        );
        assert_eq!((field(4), field(5)), (info.width, info.height));
        assert_eq!(
            body.len(),
            PREVIEW_HEADER_LEN + (field(2) * field(3) * 4) as usize
        );
    }

    #[test]
    fn a_region_is_served_at_full_resolution_in_its_own_channels() {
        let (state, run) = state_after_run();
        let info = first_image(&run);
        let path = format!("/{}", info.handle.0);
        let response = image_response(
            &state,
            &studio(),
            &data(),
            &learning::Demonstrations::default(),
            &path,
            Some("x=0&y=0&w=2&h=1&level=0"),
        );
        assert_eq!(response.status(), StatusCode::OK);
        let body = response.body();
        assert_eq!(&body[..4], &ov_session::REGION_MAGIC);
        let field =
            |index: usize| u32::from_le_bytes(body[index * 4..index * 4 + 4].try_into().unwrap());
        let channels = field(9) as usize;
        assert_eq!(body.len(), ov_session::REGION_HEADER_LEN + 2 * channels);
        let outside = image_response(
            &state,
            &studio(),
            &data(),
            &learning::Demonstrations::default(),
            &path,
            Some("x=99999&y=0&w=1&h=1"),
        );
        assert_eq!(outside.status(), StatusCode::BAD_REQUEST);
    }

    #[test]
    fn unknown_stale_and_malformed_handles_are_refused() {
        let (state, run) = state_after_run();
        let info = first_image(&run);

        let unknown = image_response(
            &state,
            &studio(),
            &data(),
            &learning::Demonstrations::default(),
            "/987654321",
            None,
        );
        assert_eq!(unknown.status(), StatusCode::NOT_FOUND);

        let malformed = image_response(
            &state,
            &studio(),
            &data(),
            &learning::Demonstrations::default(),
            "/not-a-handle",
            None,
        );
        assert_eq!(malformed.status(), StatusCode::BAD_REQUEST);

        // A new run releases the previous run's images: the old handle must
        // not resolve to anything, least of all to a different image.
        let again = state.all()[0].session().run().unwrap();
        assert_ne!(first_image(&again).handle, info.handle);
        let stale = image_response(
            &state,
            &studio(),
            &data(),
            &learning::Demonstrations::default(),
            &format!("/{}", info.handle.0),
            None,
        );
        assert_eq!(stale.status(), StatusCode::NOT_FOUND);
        assert_eq!(state.all()[0].session().retained_images(), 4);
    }

    #[test]
    fn errors_cross_the_boundary_as_structured_data() {
        let (state, _) = state_after_run();
        let error = state.all()[0]
            .session()
            .apply(serde_json::from_str(r#"{"op": "remove_nodes", "nodes": ["nope"]}"#).unwrap())
            .map_err(view)
            .unwrap_err();
        let json = serde_json::to_value(&error).unwrap();
        assert_eq!(json["kind"], "edit");
        assert!(json["message"].as_str().unwrap().contains("nope"));
        assert!(json["diagnostics"].is_array());
    }
}
