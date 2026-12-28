//! The document looked at more closely: previews of values not taken over,
//! a profile, a recording, changes that come as a patch. And the operations
//! on files that `ov` and agents have too.

use std::path::{Path, PathBuf};

use ov_core::{CancellationToken, threads};
use ov_data::Watch;
use ov_engine::EffectPolicy;
use ov_session::{
    DocumentState, ErrorView, Experiment, ExpressionAnswer, LastChange, Patch, PreviewRequest,
    PreviewView, RunJob, RunRequest, Session, SessionError,
};
use ov_workbench::{Downloads, ExperimentView, ProfileView, RecordingView, Request, Workbench};
use serde_json::{Value, json};
use tauri::State;

use crate::data::DataState;
use crate::documents::{Doc, Document};
use crate::tasks::WindowTasks;
use crate::{CommandResult, view};

/// Runs of a profile before the one that is measured.
const WARMUP: u32 = 2;
/// Nodes a profile names.
const NODES: usize = 200;

fn failed(kind: &str, message: impl Into<String>) -> ErrorView {
    ErrorView {
        kind: kind.to_owned(),
        message: message.into(),
        diagnostics: Vec::new(),
    }
}

/// Shows what the document would do with other values; it stays as it is.
/// The session is locked to prepare and to present, not while it computes,
/// and one that a later one overtook is refused.
#[tauri::command(async)]
pub fn preview(state: Doc, request: PreviewRequest) -> CommandResult<PreviewView> {
    let job = state.session().begin_preview(&request).map_err(view)?;
    let outcome = threads::urgent(|| job.execute()).map_err(view)?;
    state.session().finish_preview(outcome).map_err(view)
}

#[tauri::command(async)]
pub fn cancel_preview(state: Doc) {
    state.session().end_previews();
}

/// What the last change did to the results, with those from before it; nothing
/// runs for it. `None` when there is nothing to compare, or the document moved
/// on while it was compared, which happens without holding the session.
#[tauri::command(async)]
pub fn last_change(state: Doc) -> Option<LastChange> {
    let job = state.session().begin_last_change()?;
    job.compare()
}

/// Applies a patch as one change that can be undone. One made for another
/// content is refused.
#[tauri::command(async)]
pub fn apply_patch(state: Doc, patch: Patch) -> CommandResult<DocumentState> {
    let mut session = state.session();
    let applied = session.apply_patch(&patch);
    applied.map_err(|e| failed("patch", e.to_string()))?;
    Ok(session.state())
}

/// Keeps what is not saved in the document as an experiment in a new file.
/// The document stays as it is.
#[tauri::command(async)]
pub fn set_aside(state: Doc, name: String, to: String) -> CommandResult<ExperimentView> {
    let path = Path::new(&to);
    if path.exists() {
        return Err(failed("file_exists", format!("`{to}` exists already")));
    }
    let experiment = Experiment::set_aside(&state.session(), name);
    let saved = experiment.save(path);
    saved.map_err(|e| failed("io", format!("cannot write `{to}`: {e}")))?;
    ExperimentView::of(&experiment).map_err(|e| failed(&e.code, e.message))
}

/// Writes the document, the copy of an experiment, back into its experiment
/// file. A document that is no such copy is refused: its workflow file is
/// saved as any other.
#[tauri::command(async)]
pub fn keep_experiment_copy(state: Doc) -> CommandResult<DocumentState> {
    let Some(file) = state.experiment().map(Path::to_path_buf) else {
        return Err(failed(
            "not_an_experiment",
            "this document is no experiment",
        ));
    };
    let mut session = state.session();
    let kept = Experiment::keep_copy(&file, &mut session);
    kept.map_err(|e| failed("io", format!("cannot write `{}`: {e}", file.display())))?;
    Ok(session.state())
}

/// Types and computes an expression over the values of the document's last
/// run. Nothing runs and nothing changes.
#[tauri::command(async)]
pub fn evaluate_expression(state: Doc, text: String) -> ExpressionAnswer {
    state.session().evaluate_expression(&text)
}

/// Runs the document a few times to see where its time goes. Nodes with
/// effects do not run: nothing may happen several times for a measurement.
#[tauri::command(async)]
pub fn profile_workflow(state: Doc, tasks: State<'_, WindowTasks>) -> CommandResult<ProfileView> {
    let cancel = CancellationToken::new();
    let request = RunRequest {
        effects: EffectPolicy::Refuse,
        cancel: Some(cancel.clone()),
        ..RunRequest::default()
    };
    let prepared = state.session().prepared(&request).map_err(view)?;
    let (name, file) = named(&state.session());
    let what = ("workflow.profile", format!("Where the time of {name} goes"));
    tasks.during(
        what,
        file.as_deref(),
        json!({"timings": true}),
        &cancel,
        |running| {
            let measured = running.watch(|watch| ProfileView::of(prepared, WARMUP, NODES, watch));
            measured.map_err(|e| failed(&e.code, e.message))
        },
    )
}

/// Runs the document once and keeps what happened in a new folder.
#[tauri::command(async)]
pub fn record_workflow(
    state: Doc,
    tasks: State<'_, WindowTasks>,
    to: String,
) -> CommandResult<RecordingView> {
    let cancel = CancellationToken::new();
    let request = RunRequest {
        cancel: Some(cancel.clone()),
        record: Some(Default::default()),
        ..RunRequest::default()
    };
    let job = state.session().begin_run_with(&request).map_err(view)?;
    let (name, file) = named(&state.session());
    let what = ("workflow.record", format!("Recording of {name}"));
    tasks.during(
        what,
        file.as_deref(),
        json!({"recording": &to}),
        &cancel,
        |_| keep(&state, job, &to, &cancel),
    )
}

/// The document as people call it, and its file.
fn named(session: &Session) -> (String, Option<PathBuf>) {
    let file = session.path().map(Path::to_path_buf);
    let name = file.as_deref().and_then(Path::file_name);
    let name = name.map_or_else(
        || "a new workflow".into(),
        |n| n.to_string_lossy().into_owned(),
    );
    (name, file)
}

fn keep(
    state: &Document,
    job: RunJob,
    to: &str,
    cancel: &CancellationToken,
) -> CommandResult<RecordingView> {
    let mut outcome = threads::urgent(|| job.execute());
    let recording = outcome.recording();
    // The run is shown like any other; one that a later run overtook is kept
    // all the same.
    match state.session().finish_run(outcome) {
        Ok(_) | Err(SessionError::Superseded) => {}
        Err(error) => return Err(view(error)),
    }
    let Some(recording) = recording else {
        return Err(failed("internal", "the run was not recorded"));
    };
    // A run that was stopped is no evidence of anything: nothing is kept.
    if cancel.is_cancelled() {
        return Err(failed(
            "cancelled",
            "the recording was stopped; nothing was kept",
        ));
    }
    let saved = recording.save(Path::new(to));
    saved.map_err(|e| failed("io", format!("cannot write `{to}`: {e}")))?;
    Ok(RecordingView::of(&recording))
}

/// An operation on files, as `ov` and agents have it. One that takes long is
/// a task: it is seen and stopped through the same operations.
#[tauri::command(async)]
pub fn workbench_ask(state: State<'_, DataState>, request: Request) -> CommandResult<Value> {
    let cancel = CancellationToken::new();
    let watch = Watch {
        cancel: &cancel,
        progress: &|_, _| {},
    };
    let mut bench = Workbench::new(state.registry());
    // The models offered for fetching come from another manifest where one is
    // named (the scenarios of the window serve theirs from a local folder).
    if let Some(file) = std::env::var_os("OV_PRETRAINED_MANIFEST") {
        let text = std::fs::read_to_string(&file)
            .map_err(|e| failed("io", format!("cannot read OV_PRETRAINED_MANIFEST: {e}")))?;
        let offered = Downloads::from_json(&text).map_err(|e| failed(&e.code, e.message))?;
        bench = bench.offering(offered);
    }
    let answer = bench.ask(request, &watch);
    answer.map_err(|e| failed(&e.code, e.message))
}
