//! OpenVision Studio — the Tauri shell.
//!
//! This crate is an adapter and nothing more: every command locks the
//! [`Session`], forwards to it and returns what it returns. Validation,
//! editing rules and execution live in `ov-session` and `ov-engine`, where
//! they are tested without a window.

pub mod check;
mod data;
mod studio;
mod workbench;

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ov_core::{
    CancellationToken, Literal, NodeId, Overlay, Placement, PortId, Registry, SubgraphId, Type,
};
use ov_session::{
    BatchProgress, BatchReport, BatchRequest, Breakpoint, CalibrationQuery, Catalog, DatasetEdit,
    DatasetView, DebugCommand, DebugControl, DebugSettings, DiskStatus, DocumentState, EditCommand,
    ErrorView, ExpressionCheck, ExpressionTarget, Fragment, Histogram, ImageHandle, ImageRelation,
    ImageRequest, LayoutUpdate, MeasureShape, Measurement, OpenDataset, OutputRef, PauseView,
    PinnedImage, PixelRect, PlacementCandidate, PortDirection, PortRef, Position, Profile,
    RunProgressView, RunView, SampleId, Session, SessionError, WatchView, encode_preview,
    encode_region, parse_image_request,
};
use tauri::http::{Response, StatusCode, header};
use tauri::{Manager, State, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

/// Name of the URI scheme that serves image previews as binary data.
const IMAGE_SCHEME: &str = "ovimage";

struct AppState {
    session: Mutex<Session>,
    /// The dataset open beside the document, if any.
    dataset: Mutex<Option<OpenDataset>>,
    /// The batch in progress: its cancellation and the results so far.
    batch: Mutex<Option<BatchRun>>,
    /// The debug run in progress, if any.
    debug: Mutex<Option<DebugRun>>,
}

struct DebugRun {
    control: Arc<DebugControl>,
    /// The view of the current pause, so that polling it does not give
    /// its images new handles each time.
    shown: Option<PauseView>,
}

struct BatchRun {
    cancel: CancellationToken,
    progress: Arc<Mutex<BatchProgress>>,
}

impl AppState {
    fn new(session: Session, dataset: Option<OpenDataset>) -> Self {
        Self {
            session: Mutex::new(session),
            dataset: Mutex::new(dataset),
            batch: Mutex::new(None),
            debug: Mutex::new(None),
        }
    }

    /// A panic while the lock was held must not make the application
    /// unusable; the session's own operations are all-or-nothing.
    fn session(&self) -> MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn dataset(&self) -> MutexGuard<'_, Option<OpenDataset>> {
        self.dataset.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn batch(&self) -> MutexGuard<'_, Option<BatchRun>> {
        self.batch.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn debug(&self) -> MutexGuard<'_, Option<DebugRun>> {
        self.debug.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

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
fn get_catalog(state: State<'_, AppState>) -> Catalog {
    state.session().catalog()
}

#[tauri::command(async)]
fn get_document(state: State<'_, AppState>) -> DocumentState {
    state.session().state()
}

#[tauri::command(async)]
fn new_document(state: State<'_, AppState>) -> DocumentState {
    let mut session = state.session();
    session.new_document();
    session.state()
}

#[tauri::command(async)]
fn open_document(state: State<'_, AppState>, path: String) -> CommandResult<DocumentState> {
    let mut session = state.session();
    session.open(Path::new(&path)).map_err(view)?;
    Ok(session.state())
}

/// Starts a workflow from a template: `template` is read, never written, and
/// its content is saved as the new file `target`, which becomes the document.
#[tauri::command(async)]
fn new_from_template(
    state: State<'_, AppState>,
    template: String,
    target: String,
) -> CommandResult<DocumentState> {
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
    state: State<'_, AppState>,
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
fn disk_status(state: State<'_, AppState>) -> CommandResult<DiskStatus> {
    state.session().disk_status().map_err(view)
}

/// Replaces the document with its file as one change that undo reverts.
#[tauri::command(async)]
fn reload_document(state: State<'_, AppState>) -> CommandResult<DocumentState> {
    let mut session = state.session();
    session.reload().map_err(view)?;
    Ok(session.state())
}

#[tauri::command(async)]
fn apply_edit(
    state: State<'_, AppState>,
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
    state: State<'_, AppState>,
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

#[tauri::command(async)]
fn connection_candidates(
    state: State<'_, AppState>,
    subgraph: Option<SubgraphId>,
    node: NodeId,
    port: PortId,
    direction: PortDirection,
) -> Vec<PortRef> {
    state
        .session()
        .connection_candidates_in(subgraph.as_ref(), &node, &port, direction)
}

#[tauri::command(async)]
fn check_expression(
    state: State<'_, AppState>,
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
    state: State<'_, AppState>,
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
    state: State<'_, AppState>,
    image: ImageHandle,
    frame: String,
) -> CommandResult<Vec<PlacementCandidate>> {
    state.session().placements_for(image, &frame).map_err(view)
}

#[tauri::command(async)]
fn move_handle(
    state: State<'_, AppState>,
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

/// The literal of a value created by pointing at an image of `frame`
/// (`Session::create_geometry`); changes nothing.
#[tauri::command(async)]
fn create_geometry(
    state: State<'_, AppState>,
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

#[tauri::command(async)]
fn image_histogram(
    state: State<'_, AppState>,
    image: ImageHandle,
    region: Option<PixelRect>,
) -> CommandResult<Histogram> {
    state.session().image_histogram(image, region).map_err(view)
}

#[tauri::command(async)]
fn image_profile(
    state: State<'_, AppState>,
    image: ImageHandle,
    from: [f64; 2],
    to: [f64; 2],
) -> CommandResult<Profile> {
    state.session().image_profile(image, from, to).map_err(view)
}

/// Plot `index` of an output of the last run (ADR 0043).
#[tauri::command(async)]
fn output_plot(
    state: State<'_, AppState>,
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
    state: State<'_, AppState>,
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
    state: State<'_, AppState>,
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
    state: State<'_, AppState>,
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
    state: State<'_, AppState>,
    image: ImageHandle,
    x: u32,
    y: u32,
) -> CommandResult<Option<Vec<f64>>> {
    state.session().sample_values(image, x, y).map_err(view)
}

#[tauri::command(async)]
fn image_calibration(
    state: State<'_, AppState>,
    image: ImageHandle,
) -> CommandResult<CalibrationQuery> {
    state.session().image_calibration(image).map_err(view)
}

#[tauri::command(async)]
fn measure_image(
    state: State<'_, AppState>,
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
fn pin_image(
    state: State<'_, AppState>,
    image: ImageHandle,
    label: String,
) -> CommandResult<PinnedImage> {
    state.session().pin_image(image, label).map_err(view)
}

/// Saves an output of the last run as resource files (ADR 0042); existing
/// files are replaced only with `overwrite`.
#[tauri::command(async)]
fn export_output(
    state: State<'_, AppState>,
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
fn inspect_resource(
    state: State<'_, AppState>,
    path: String,
) -> CommandResult<ov_session::ResourceInfo> {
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
    state: State<'_, AppState>,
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
    state: State<'_, AppState>,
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
    state: State<'_, AppState>,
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
fn resource_uses(state: State<'_, AppState>) -> CommandResult<Vec<ov_session::ResourceUse>> {
    Ok(state.session().resource_uses())
}

/// The commands that make a loader node read another resource file (not
/// applied).
#[tauri::command(async)]
fn replace_resource(
    state: State<'_, AppState>,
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
fn reference_resource(
    state: State<'_, AppState>,
    path: String,
) -> CommandResult<ov_session::ResourceReference> {
    state
        .session()
        .reference_resource(std::path::Path::new(&path))
        .map_err(view)
}

#[tauri::command(async)]
fn unpin_image(state: State<'_, AppState>, image: ImageHandle) -> CommandResult<()> {
    state.session().unpin_image(image).map_err(view)
}

#[tauri::command(async)]
fn pinned_images(state: State<'_, AppState>) -> Vec<PinnedImage> {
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
    state: State<'_, AppState>,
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
    state: State<'_, AppState>,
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
fn undo(state: State<'_, AppState>) -> CommandResult<DocumentState> {
    let mut session = state.session();
    session.undo().map_err(view)?;
    Ok(session.state())
}

#[tauri::command(async)]
fn redo(state: State<'_, AppState>) -> CommandResult<DocumentState> {
    let mut session = state.session();
    session.redo().map_err(view)?;
    Ok(session.state())
}

#[tauri::command(async)]
fn update_layout(state: State<'_, AppState>, update: LayoutUpdate) -> DocumentState {
    let mut session = state.session();
    session.update_layout(update);
    session.state()
}

/// Runs the workflow with the engine. The session is locked only to prepare
/// the run and to store its result, not while nodes execute, so the UI can
/// keep editing, and can cancel. With `reuse` what did not change since an
/// earlier run is not computed again; the report says so for each node.
#[tauri::command(async)]
fn run_workflow(state: State<'_, AppState>, reuse: bool) -> CommandResult<RunView> {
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
    state: State<'_, AppState>,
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
fn debug_state(state: State<'_, AppState>) -> Option<PauseView> {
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
fn debug_command(state: State<'_, AppState>, command: DebugCommand) -> bool {
    state
        .debug()
        .as_ref()
        .is_some_and(|run| run.control.command(command))
}

/// Runs the debug run in progress on to `target` and pauses there once;
/// false when there is no debug run.
#[tauri::command(async)]
fn debug_run_to(state: State<'_, AppState>, target: Breakpoint) -> bool {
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
fn debug_settings(state: State<'_, AppState>, settings: DebugSettings) -> CommandResult<()> {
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
fn debug_evaluate(state: State<'_, AppState>, text: String) -> Option<WatchView> {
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
fn new_dataset(
    state: State<'_, AppState>,
    path: String,
    name: String,
) -> CommandResult<DatasetView> {
    let open = OpenDataset::create(Path::new(&path), &name).map_err(dataset_error)?;
    let shown = open.view();
    *state.dataset() = Some(open);
    Ok(shown)
}

#[tauri::command(async)]
fn open_dataset(state: State<'_, AppState>, path: String) -> CommandResult<DatasetView> {
    let open = OpenDataset::open(Path::new(&path)).map_err(dataset_error)?;
    let shown = open.view();
    *state.dataset() = Some(open);
    Ok(shown)
}

#[tauri::command(async)]
fn close_dataset(state: State<'_, AppState>) {
    *state.dataset() = None;
}

#[tauri::command(async)]
fn get_dataset(state: State<'_, AppState>) -> Option<DatasetView> {
    state.dataset().as_ref().map(OpenDataset::view)
}

/// Applies and saves one change to the open dataset.
#[tauri::command(async)]
fn edit_dataset(state: State<'_, AppState>, edit: DatasetEdit) -> CommandResult<DatasetView> {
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
fn run_batch(state: State<'_, AppState>, request: BatchRequest) -> CommandResult<BatchReport> {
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
    let report = job.execute(&cancel, |result| {
        lock(&progress).results.push(result.clone())
    });
    *state.batch() = None;
    Ok(report)
}

#[tauri::command(async)]
fn batch_progress(state: State<'_, AppState>) -> Option<BatchProgress> {
    state
        .batch()
        .as_ref()
        .map(|run| lock(&run.progress).clone())
}

#[tauri::command(async)]
fn cancel_batch(state: State<'_, AppState>) {
    if let Some(run) = state.batch().as_ref() {
        run.cancel.cancel();
    }
}

#[tauri::command(async)]
fn cancel_run(state: State<'_, AppState>) {
    state.session().cancel_run();
}

/// What the run in progress has done so far; `null` when none is running.
#[tauri::command(async)]
fn run_progress(state: State<'_, AppState>) -> Option<RunProgressView> {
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
fn get_last_run(state: State<'_, AppState>) -> Option<RunView> {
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
    // A dataset thumbnail: `…/sample/<id>?max=<pixels>`.
    if let Some(sample) = path.trim_start_matches('/').strip_prefix("sample/") {
        let max = query
            .unwrap_or_default()
            .split('&')
            .find_map(|pair| pair.strip_prefix("max="))
            .and_then(|max| max.parse::<u32>().ok())
            .unwrap_or(96);
        // Only the file is looked up under the lock; it is read without it.
        let file = match state.dataset().as_ref() {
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
    let request = match parse_image_request(of_studio.or(of_data).unwrap_or(path), query) {
        Ok(request) => request,
        Err(message) => {
            return respond(StatusCode::BAD_REQUEST, "text/plain", message.into_bytes());
        }
    };
    let handle = match request {
        ImageRequest::Preview { handle, .. } | ImageRequest::Region { handle, .. } => handle,
    };
    // Hold the lock only to take a reference-counted clone of the image.
    let found = match (of_studio, of_data) {
        (Some(_), _) => studio.image(handle).ok_or(SessionError::StaleImage(handle)),
        (_, Some(_)) => data.image(handle).ok_or(SessionError::StaleImage(handle)),
        _ => state.session().image(handle),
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

/// What closing the window would lose.
fn unsaved_work(session: &Session, calibration: bool) -> Vec<&'static str> {
    let mut unsaved = Vec::new();
    if session.has_unsaved_work() {
        unsaved.push("the workflow");
    }
    if calibration {
        unsaved.push("the calibration project");
    }
    unsaved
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
    session.set_resources(resources);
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

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::new(session, dataset))
        .manage(studio::StudioState::new(registry.clone()))
        .manage(data::DataState::new(registry, host, installed))
        .on_window_event(|window, event| {
            let WindowEvent::CloseRequested { api, .. } = event else {
                return;
            };
            let unsaved = unsaved_work(
                &window.state::<AppState>().session(),
                window.state::<studio::StudioState>().unsaved(),
            );
            if unsaved.is_empty() {
                return;
            }
            // Nothing is lost without a question, however the window is closed.
            api.prevent_close();
            let closing = window.clone();
            window
                .dialog()
                .message(format!(
                    "Not saved: {}. Close and lose the changes?",
                    unsaved.join(" and ")
                ))
                .title("OpenVision Studio")
                .kind(MessageDialogKind::Warning)
                .buttons(MessageDialogButtons::OkCancelCustom(
                    "Close without saving".into(),
                    "Keep working".into(),
                ))
                .show(move |close| {
                    if close {
                        let _ = closing.destroy();
                    }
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
                let answer = image_response(&state, &studio, &data, uri.path(), uri.query());
                responder.respond(answer);
            });
        })
        .invoke_handler(tauri::generate_handler![
            export_output,
            inspect_resource,
            reference_resource,
            preview_resource,
            create_resource,
            create_starter,
            resource_uses,
            replace_resource,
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
            check_expression,
            literal_overlays,
            placements_for,
            move_handle,
            create_geometry,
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
            debug_settings,
            debug_evaluate,
            workbench::preview,
            workbench::cancel_preview,
            workbench::apply_patch,
            workbench::profile_workflow,
            workbench::record_workflow,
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
        let mut session = Session::new(Arc::new(build_registry(&Default::default()).unwrap()));
        assert!(unsaved_work(&session, false).is_empty());
        assert_eq!(unsaved_work(&session, true), ["the calibration project"]);
        session
            .apply(EditCommand::AddNode {
                id: Some("sum".parse().unwrap()),
                node_type: "std.math.add".parse().unwrap(),
                position: None,
            })
            .unwrap();
        assert_eq!(unsaved_work(&session, false), ["the workflow"]);
    }

    /// A state whose session has run the example workflow once.
    fn state_after_run() -> (AppState, RunView) {
        let example = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../examples/foreground-ratio/foreground_ratio.ovflow.json");
        let mut session = Session::new(Arc::new(build_registry(&Default::default()).unwrap()));
        session.open(&example).unwrap();
        let run = session.run().unwrap();
        let state = AppState::new(session, None);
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
            &path,
            Some("x=99999&y=0&w=1&h=1"),
        );
        assert_eq!(outside.status(), StatusCode::BAD_REQUEST);
    }

    #[test]
    fn unknown_stale_and_malformed_handles_are_refused() {
        let (state, run) = state_after_run();
        let info = first_image(&run);

        let unknown = image_response(&state, &studio(), &data(), "/987654321", None);
        assert_eq!(unknown.status(), StatusCode::NOT_FOUND);

        let malformed = image_response(&state, &studio(), &data(), "/not-a-handle", None);
        assert_eq!(malformed.status(), StatusCode::BAD_REQUEST);

        // A new run releases the previous run's images: the old handle must
        // not resolve to anything, least of all to a different image.
        let again = state.session().run().unwrap();
        assert_ne!(first_image(&again).handle, info.handle);
        let stale = image_response(
            &state,
            &studio(),
            &data(),
            &format!("/{}", info.handle.0),
            None,
        );
        assert_eq!(stale.status(), StatusCode::NOT_FOUND);
        assert_eq!(state.session().retained_images(), 4);
    }

    #[test]
    fn errors_cross_the_boundary_as_structured_data() {
        let (state, _) = state_after_run();
        let error = state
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
