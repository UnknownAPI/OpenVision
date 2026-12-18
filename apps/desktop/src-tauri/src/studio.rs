//! The Calibration Studio's commands: an adapter of `ov-calib-studio`, the
//! service the command line and agents use too. Long tasks run without
//! holding the studio, report how far they are and can be cancelled.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ov_calib_studio::{
    About, CalibrationComparison, Correction, Decider, MeasureRequest, Method, PlaneMeasurement,
    Progress, Runner, SavedCalibration, Studio, StudioCommand, StudioError, StudioLayer,
    StudioView, Task, TransformDirection, TransformedPoint, check_image, compare, mark_calibration,
    measure_on, methods, read_calibration, transform,
};
use ov_core::{CancellationToken, Image, Plot, Registry};
use ov_engine::Overwrite;
use ov_session::{ErrorView, ImageHandle, ImageInfo, ImageStore};
use serde::Serialize;
use tauri::State;

use crate::tasks::WindowTasks;

/// The calibration project open in the studio, if any, and what the window
/// shows of it.
pub struct StudioState {
    registry: Arc<Registry>,
    studio: Mutex<Option<Studio>>,
    task: Mutex<Option<(CancellationToken, Arc<Progress>)>>,
    /// The image shown, under a handle of its own. Only the last one is
    /// kept: the studio keeps the decoded originals.
    images: Mutex<ImageStore>,
}

impl StudioState {
    /// Whether the project open in the studio has changes that are not saved.
    pub fn unsaved(&self) -> bool {
        lock(&self.studio).as_ref().is_some_and(|studio| {
            let view = studio.view();
            view.modified && !view.views.is_empty()
        })
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl StudioState {
    pub fn new(registry: Arc<Registry>) -> Self {
        Self {
            registry,
            studio: Mutex::new(None),
            task: Mutex::new(None),
            images: Mutex::new(ImageStore::default()),
        }
    }

    pub fn progress(&self) -> Option<(u32, u32)> {
        lock(&self.task).as_ref().map(|(_, p)| p.get())
    }

    pub fn image(&self, handle: ImageHandle) -> Option<Image> {
        lock(&self.images).get(handle).cloned()
    }

    fn runner(&self) -> Runner {
        Runner::new(self.registry.clone(), Path::new("."))
    }

    fn with<T>(
        &self,
        f: impl FnOnce(&mut Studio) -> Result<T, StudioError>,
    ) -> Result<T, ErrorView> {
        let mut s = lock(&self.studio);
        let s = s.as_mut().ok_or_else(|| {
            view(StudioError::new(
                "no-project",
                "no calibration project is open",
            ))
        })?;
        f(s).map_err(view)
    }
}

/// The error as every command answers it; its kind is the stable code.
fn view(e: StudioError) -> ErrorView {
    ErrorView {
        kind: e.code,
        message: e.message,
        diagnostics: Vec::new(),
    }
}

fn mode(overwrite: bool) -> Overwrite {
    if overwrite {
        Overwrite::Replace
    } else {
        Overwrite::Refuse
    }
}

type Answer<T> = Result<T, ErrorView>;

#[tauri::command(async)]
pub fn studio_methods(state: State<'_, StudioState>) -> Vec<Method> {
    methods(&state.registry)
}

#[tauri::command(async)]
pub fn studio_state(state: State<'_, StudioState>) -> Option<StudioView> {
    lock(&state.studio).as_ref().map(Studio::view)
}

/// Opens a project file, or an empty project.
#[tauri::command(async)]
pub fn studio_open(state: State<'_, StudioState>, path: Option<String>) -> Answer<StudioView> {
    let s = match path {
        Some(p) => Studio::open(state.registry.clone(), Path::new(&p)).map_err(view)?,
        None => Studio::new(state.registry.clone()),
    };
    let shown = s.view();
    *lock(&state.studio) = Some(s);
    lock(&state.images).clear();
    Ok(shown)
}

#[tauri::command(async)]
pub fn studio_close(state: State<'_, StudioState>) {
    if let Some((cancel, _)) = &*lock(&state.task) {
        cancel.cancel();
    }
    *lock(&state.studio) = None;
    lock(&state.images).clear();
}

#[tauri::command(async)]
pub fn studio_edit(
    state: State<'_, StudioState>,
    commands: Vec<StudioCommand>,
    expected: u64,
) -> Answer<StudioView> {
    state.with(|s| s.apply_all(&commands, expected, false))
}

#[tauri::command(async)]
pub fn studio_undo(state: State<'_, StudioState>) -> Answer<StudioView> {
    state.with(Studio::undo)
}

#[tauri::command(async)]
pub fn studio_redo(state: State<'_, StudioState>) -> Answer<StudioView> {
    state.with(Studio::redo)
}

/// What a task gave.
#[derive(Serialize)]
pub struct TaskDone {
    view: StudioView,
    /// Images that could not be used, with the reason.
    problems: Vec<(String, StudioError)>,
}

#[tauri::command(async)]
pub fn studio_run(
    state: State<'_, StudioState>,
    tasks: State<'_, WindowTasks>,
    task: Task,
) -> Answer<TaskDone> {
    let cancel = CancellationToken::new();
    let what = match &task {
        Task::AddViews { images, .. } => format!("{} pictures of the target", images.len()),
        Task::Detect { .. } => "Looking for the target".to_owned(),
        Task::Estimate => "Calibration".to_owned(),
    };
    let found = serde_json::json!({"calibration": true});
    tasks.during(("calibration.run", what), None, found, &cancel, |_| {
        run_task(&state, task, cancel.clone())
    })
}

fn run_task(state: &StudioState, task: Task, cancel: CancellationToken) -> Answer<TaskDone> {
    let progress = Arc::new(Progress::default());
    {
        let mut running = lock(&state.task);
        if running.is_some() {
            return Err(view(StudioError::new(
                "task-running",
                "another task of the studio is still running",
            )));
        }
        *running = Some((cancel.clone(), progress.clone()));
    }
    let done = state
        .with(|s| Ok(s.prepare(task)))
        .and_then(|p| p.run(&cancel, &progress).map_err(view));
    *lock(&state.task) = None;
    let mut done = done?;
    let problems = std::mem::take(&mut done.problems);
    let view = state.with(|s| s.commit(done))?;
    Ok(TaskDone { view, problems })
}

/// Steps done and in all of the task that runs; none when none does.
#[tauri::command(async)]
pub fn studio_progress(state: State<'_, StudioState>) -> Option<(u32, u32)> {
    state.progress()
}

#[tauri::command(async)]
pub fn studio_cancel(state: State<'_, StudioState>) {
    if let Some((cancel, _)) = &*lock(&state.task) {
        cancel.cancel();
    }
}

/// An image of a view and what is drawn over it.
#[derive(Serialize)]
pub struct ShownView {
    info: ImageInfo,
    /// Only over the original image: the overlays are in its frame.
    layers: Vec<StudioLayer>,
}

/// The picture of a view, or what a correction makes of it. Its pixels are
/// fetched like a run's, under `studio/<handle>`.
#[tauri::command(async)]
pub fn studio_show(
    state: State<'_, StudioState>,
    view: String,
    what: Option<Correction>,
) -> Answer<ShownView> {
    let cancel = CancellationToken::new();
    let (image, layers) = state.with(|s| match what {
        None => Ok((s.image(&view, &cancel)?, s.layers(&view)?)),
        Some(c) => Ok((s.corrected(&view, c, &cancel)?, Vec::new())),
    })?;
    let mut images = lock(&state.images);
    images.clear();
    Ok(ShownView {
        info: images.insert(image),
        layers,
    })
}

#[tauri::command(async)]
pub fn studio_plots(state: State<'_, StudioState>) -> Answer<Vec<Plot>> {
    state.with(|s| Ok(s.plots()))
}

fn no_calibration() -> StudioError {
    StudioError::new("no-calibration", "compute the calibration first")
}

#[tauri::command(async)]
pub fn studio_measure(
    state: State<'_, StudioState>,
    request: MeasureRequest,
) -> Answer<PlaneMeasurement> {
    let cancel = CancellationToken::new();
    state.with(|s| {
        let c = s.calibration().ok_or_else(no_calibration)?;
        measure_on(c, &request, &cancel)
    })
}

/// Where positions of the image lie on the plane: the readout under the
/// pointer.
#[tauri::command(async)]
pub fn studio_transform(
    state: State<'_, StudioState>,
    points: Vec<[f64; 2]>,
) -> Answer<Vec<TransformedPoint>> {
    state.with(|s| {
        let c = s.calibration().ok_or_else(no_calibration)?;
        transform(c, &points, TransformDirection::default(), false)
    })
}

#[tauri::command(async)]
pub fn studio_save(
    state: State<'_, StudioState>,
    path: String,
    overwrite: bool,
) -> Answer<StudioView> {
    state.with(|s| s.save(Path::new(&path), mode(overwrite)))
}

#[tauri::command(async)]
pub fn studio_save_target(
    state: State<'_, StudioState>,
    path: String,
    overwrite: bool,
) -> Answer<()> {
    state.with(|s| s.save_target(Path::new(&path), mode(overwrite)))
}

#[tauri::command(async)]
pub fn studio_save_calibration(
    state: State<'_, StudioState>,
    path: String,
    about: About,
    overwrite: bool,
) -> Answer<(SavedCalibration, StudioView)> {
    state.with(|s| {
        let saved = s.save_calibration(Path::new(&path), &about, mode(overwrite))?;
        Ok((saved, s.view()))
    })
}

// ------------------------------------------------------ calibration files

#[tauri::command(async)]
pub fn calibration_compare(
    state: State<'_, StudioState>,
    first: String,
    second: String,
) -> Answer<CalibrationComparison> {
    let read = |p: &str| read_calibration(&state.registry, Path::new(p)).map_err(view);
    Ok(compare(&read(&first)?, &read(&second)?))
}

/// Approves, invalidates or marks a calibration file, with a note.
#[tauri::command(async)]
pub fn calibration_mark(
    state: State<'_, StudioState>,
    path: String,
    status: String,
    note: String,
) -> Answer<SavedCalibration> {
    mark_calibration(
        &state.runner(),
        Path::new(&path),
        &status,
        &note,
        Decider::Person,
    )
    .map_err(view)
}

/// Why an image cannot belong to a calibration; empty when nothing speaks
/// against it.
#[tauri::command(async)]
pub fn calibration_check(
    state: State<'_, StudioState>,
    path: String,
    image: String,
) -> Answer<Vec<String>> {
    let c = read_calibration(&state.registry, Path::new(&path)).map_err(view)?;
    let cancel = CancellationToken::new();
    let problem = check_image(&state.runner(), &c, Path::new(&image), &cancel).map_err(view)?;
    let withdrawn =
        (c.status.id() == "invalidated").then(|| format!("invalidated: {}", c.status_note));
    Ok(withdrawn.into_iter().chain(problem).collect())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use ov_calib_studio::scenes::{SceneSet, write_scenes};

    fn never() -> CancellationToken {
        CancellationToken::new()
    }

    #[test]
    fn a_task_runs_beside_the_studio_and_only_one_at_a_time() {
        let registry = Arc::new(crate::build_registry(&Default::default()).unwrap());
        let state = StudioState::new(registry.clone());
        let folder = std::env::temp_dir().join(format!("ov-desktop-studio-{}", std::process::id()));
        let cancel = CancellationToken::new();
        write_scenes(
            &registry,
            &folder,
            SceneSet::Plane,
            [480, 360],
            0.0,
            &cancel,
        )
        .unwrap();
        let add = || Task::AddViews {
            images: vec![folder.join("plane.png")],
            validation: false,
        };
        let e = run_task(&state, add(), never()).err().unwrap();
        assert_eq!(e.kind, "no-project");
        assert!(lock(&state.task).is_none(), "a failed task is over");

        *lock(&state.studio) = Some(Studio::new(registry));
        state
            .with(|s| {
                let load = StudioCommand::LoadTarget {
                    path: folder.join("board.ovtarget.json"),
                };
                s.apply(&load, 0)
            })
            .unwrap();
        *lock(&state.task) = Some((cancel, Arc::default()));
        assert_eq!(
            run_task(&state, add(), never()).err().unwrap().kind,
            "task-running"
        );
        *lock(&state.task) = None;
        let done = run_task(&state, add(), never()).unwrap();
        assert_eq!(done.view.views[0].status, "ok");
        assert!(done.problems.is_empty());
        let _ = std::fs::remove_dir_all(&folder);
    }
}
