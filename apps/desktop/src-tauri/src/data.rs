//! The Dataset Studio's commands: an adapter of the dataset and evaluation
//! service of `ov-eval` and the training service of `ov-train`, the ones
//! the command line and agents use. What can be asked is in the services'
//! tables of operations; this adds pictures, progress and cancelling, and
//! no knowledge of datasets or models.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ov_core::data::{DataError, SampleId};
use ov_core::{CancellationToken, Image, Registry};
use ov_data::{Author, RunHost, Watch};
use ov_eval::service::{DatasetEntry, Desk, Request};
use ov_eval::{DrawRequest, Drawing};
use ov_session::{ErrorView, ImageHandle, ImageInfo, ImageStore};
use ov_train::service::{Installed, TrainingDesk};
use serde::Serialize;
use serde_json::Value;
use tauri::State;

#[derive(Default)]
struct Task {
    cancel: CancellationToken,
    done: AtomicU64,
    total: AtomicU64,
}

/// What a window shows of the open datasets.
pub struct DataState {
    desk: Desk,
    /// Ends its trainings when the window closes.
    training: TrainingDesk,
    /// Long operations by the number the window gave them.
    tasks: Mutex<BTreeMap<u32, Arc<Task>>>,
    images: Mutex<Shown>,
}

/// The pictures on screen. A view has one image and one picture of areas;
/// its handles live until it shows another.
#[derive(Default)]
struct Shown {
    store: ImageStore,
    views: BTreeMap<String, Pane>,
}

#[derive(Default)]
struct Pane {
    /// What the image is of, and the image.
    image: Option<(String, ImageInfo)>,
    areas: Option<ImageInfo>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl DataState {
    pub(crate) fn registry(&self) -> Arc<Registry> {
        self.desk.registry().clone()
    }

    pub fn new(registry: Arc<Registry>, host: RunHost, installed: Installed) -> Self {
        Self {
            desk: Desk::new(registry, host),
            training: TrainingDesk::new(installed),
            tasks: Mutex::default(),
            images: Mutex::default(),
        }
    }

    /// Whether something a person began on a dataset has not ended.
    pub fn working(&self) -> Option<String> {
        let any = !lock(&self.tasks).is_empty();
        any.then(|| "work on a dataset".to_owned())
    }

    pub fn image(&self, handle: ImageHandle) -> Option<Image> {
        lock(&self.images).store.get(handle).cloned()
    }
}

/// The error as every command answers it; its kind is the stable code.
fn view(e: DataError) -> ErrorView {
    ErrorView {
        kind: e.code.to_string(),
        message: e.message,
        diagnostics: Vec::new(),
    }
}

type Answer<T> = Result<T, ErrorView>;

/// Whom changes are recorded as unless the person says otherwise.
#[tauri::command(async)]
pub fn data_author() -> String {
    ["OV_AUTHOR", "USERNAME", "USER"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|v| !v.trim().is_empty()))
        .unwrap_or_default()
}

/// Carries out an operation of the service. With `task`, how far it is can
/// be asked and it can be cancelled under that number.
#[tauri::command(async)]
pub fn data_ask(
    state: State<'_, DataState>,
    path: String,
    version: Option<String>,
    request: Request,
    by: String,
    task: Option<u32>,
) -> Answer<Value> {
    let (place, version) = (Path::new(&path), version.as_deref());
    work(&state, by, task, |by, watch| {
        state.desk.ask(place, version, request, by, watch)
    })
}

/// The same for an operation on training.
#[tauri::command(async)]
pub fn train_ask(
    state: State<'_, DataState>,
    path: String,
    request: ov_train::service::Request,
    by: String,
    task: Option<u32>,
) -> Answer<Value> {
    work(&state, by, task, |by, watch| {
        (state.training).ask(&state.desk, Path::new(&path), request, by, watch)
    })
}

/// The same for an operation on optimizations.
#[tauri::command(async)]
pub fn optimize_ask(
    state: State<'_, DataState>,
    path: String,
    request: ov_optimize::service::Request,
    by: String,
    task: Option<u32>,
) -> Answer<Value> {
    work(&state, by, task, |by, watch| {
        ov_optimize::service::ask(&state.desk, Path::new(&path), request, by, watch)
    })
}

fn work(
    state: &DataState,
    by: String,
    number: Option<u32>,
    what: impl FnOnce(&Author, &Watch<'_>) -> Result<Value, DataError>,
) -> Answer<Value> {
    let task = Arc::new(Task::default());
    if let Some(n) = number {
        lock(&state.tasks).insert(n, task.clone());
    }
    let by = Author {
        name: by,
        agent: false,
    };
    let watch = Watch {
        cancel: &task.cancel,
        progress: &|done, total| {
            task.done.store(done, Ordering::Relaxed);
            task.total.store(total, Ordering::Relaxed);
        },
    };
    let answer = what(&by, &watch);
    if let Some(n) = number {
        lock(&state.tasks).remove(&n);
    }
    answer.map_err(view)
}

/// Steps done and in all; none when no such task runs.
#[tauri::command(async)]
pub fn data_progress(state: State<'_, DataState>, task: u32) -> Option<(u64, u64)> {
    let tasks = lock(&state.tasks);
    let task = tasks.get(&task)?;
    Some((
        task.done.load(Ordering::Relaxed),
        task.total.load(Ordering::Relaxed),
    ))
}

#[tauri::command(async)]
pub fn data_cancel(state: State<'_, DataState>, task: u32) {
    if let Some(task) = lock(&state.tasks).get(&task) {
        task.cancel.cancel();
    }
}

#[tauri::command(async)]
pub fn data_find(state: State<'_, DataState>, folder: String) -> Vec<DatasetEntry> {
    state.desk.find(Path::new(&folder), 3)
}

#[tauri::command(async)]
pub fn data_close(state: State<'_, DataState>, path: String) {
    state.desk.close(Path::new(&path));
    let mut images = lock(&state.images);
    images.store.clear();
    images.views.clear();
}

/// A PNG of at most `side` pixels, as bytes.
#[tauri::command(async)]
pub fn data_thumbnail(
    state: State<'_, DataState>,
    path: String,
    version: Option<String>,
    sample: SampleId,
    side: u32,
) -> Answer<tauri::ipc::Response> {
    let desk = &state.desk;
    let png = desk.thumbnail(Path::new(&path), version.as_deref(), &sample, side.min(512));
    png.map(tauri::ipc::Response::new).map_err(view)
}

/// A sample's picture and what is drawn over it.
#[derive(Serialize)]
pub struct ShownSample {
    /// Its pixels are fetched like a run's, under `data/<handle>`.
    image: ImageInfo,
    /// The pixels masks cover, in the colours of their classes.
    areas: Option<ImageInfo>,
    drawing: Drawing,
}

/// Shows a sample in one of the window's views (`pane`). Annotations and
/// classes in `hidden` are left out of the picture of areas.
#[tauri::command(async)]
pub fn data_show(
    state: State<'_, DataState>,
    path: String,
    version: Option<String>,
    of: DrawRequest,
    hidden: BTreeSet<String>,
    pane: String,
) -> Answer<ShownSample> {
    show(&state, &path, version.as_deref(), &of, &hidden, pane)
}

fn show(
    state: &DataState,
    path: &str,
    version: Option<&str>,
    of: &DrawRequest,
    hidden: &BTreeSet<String>,
    pane: String,
) -> Answer<ShownSample> {
    let (desk, place) = (&state.desk, Path::new(path));
    let drawing = desk.draw(place, version, of).map_err(view)?;
    let areas = desk
        .areas(place, version, of, &|id, class| {
            !hidden.contains(id) && !hidden.contains(class)
        })
        .map_err(view)?;
    let picture = match of {
        DrawRequest::Sample { sample, role } => format!("{path}|{version:?}|{sample}|{role:?}"),
        DrawRequest::Given { sample, .. } => format!("{path}|{version:?}|{sample}|None"),
        DrawRequest::Result {
            study,
            sample,
            level,
        } => format!("{path}|{study}|{sample}|{level}"),
    };
    let known = match lock(&state.images).views.get(&pane) {
        Some(Pane {
            image: Some((of, info)),
            ..
        }) if *of == picture => Some(info.clone()),
        _ => None,
    };
    // Editing annotations leaves the picture as it is, and its handle.
    let read = match (&known, of) {
        (Some(_), _) => None,
        (None, DrawRequest::Sample { sample, role }) => {
            Some(desk.pixels(place, version, sample, role.as_deref()))
        }
        (None, DrawRequest::Given { sample, .. }) => {
            Some(desk.pixels(place, version, sample, None))
        }
        (
            None,
            DrawRequest::Result {
                study,
                sample,
                level,
            },
        ) => Some(desk.study_pixels(place, study, sample, *level)),
    };
    let read = read.transpose().map_err(view)?;
    let mut images = lock(&state.images);
    let before = images.views.remove(&pane).unwrap_or_default();
    if let Some(covered) = before.areas {
        images.store.remove(covered.handle);
    }
    let image = match (known, read) {
        (Some(info), _) => info,
        (None, Some(pixels)) => match before.image {
            // Another request showed the same picture while this one read it
            // (a click and a double click): its handle stays, so that the
            // canvas loading it is not left with a released one.
            Some((of, old)) if of == picture => old,
            Some((_, old)) => {
                images.store.remove(old.handle);
                images.store.insert(pixels)
            }
            None => images.store.insert(pixels),
        },
        (None, None) => {
            let e = DataError::new("internal", "there is no picture to show");
            return Err(view(e));
        }
    };
    let areas = areas.map(|a| images.store.insert(a));
    let entry = Pane {
        image: Some((picture, image.clone())),
        areas: areas.clone(),
    };
    images.views.insert(pane, entry);
    Ok(ShownSample {
        image,
        areas,
        drawing,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_sample_is_shown_and_editing_it_keeps_the_picture() {
        let root = std::env::temp_dir().join(format!("ov-data-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("in")).unwrap();
        std::fs::write(root.join("in/a.pgm"), b"P5\n4 2\n255\nabcdefgh").unwrap();
        let path = root.join("set").to_string_lossy().into_owned();
        let state = DataState::new(
            Arc::new(crate::build_registry(&Installed::default()).unwrap()),
            RunHost::default(),
            Installed::default(),
        );
        let request = |v: Value| {
            let request = serde_json::from_value(v).unwrap();
            let place = Path::new(&path);
            let ask = |by: &Author, w: &Watch<'_>| state.desk.ask(place, None, request, by, w);
            work(&state, "Ada".into(), Some(1), ask).unwrap()
        };
        request(json!({"op": "create", "name": "Set"}));
        request(json!({"op": "import", "source": root.join("in").to_string_lossy()}));
        request(
            json!({"op": "edit", "edit": {"edit": "set_schema", "schema": {"version": 1,
            "classes": [{"id": "dirt", "name": "Dirt", "role": "region", "color": "#ff0000"}]}}}),
        );

        let of = serde_json::from_value(json!({"of": "sample", "sample": "s000001"})).unwrap();
        let look = |hidden: &[&str]| {
            let hidden = hidden.iter().map(ToString::to_string).collect();
            show(&state, &path, None, &of, &hidden, "main".into()).unwrap()
        };
        let first = look(&[]);
        assert_eq!((first.image.width, first.image.height), (4, 2));
        assert!(first.areas.is_none());
        request(
            json!({"op": "edit", "edit": {"edit": "draw_mask", "sample": "s000001",
            "class": "dirt", "path": [[1.5, 0.5]], "radius": 0.6}}),
        );
        let second = look(&[]);
        assert_eq!(second.image.handle, first.image.handle);
        let areas = state.image(second.areas.unwrap().handle).unwrap();
        assert_eq!(&areas.row(0)[..8], [0, 0, 0, 0, 255, 0, 0, 255]);
        // A class that is hidden is not in the picture, and the picture
        // shown before is let go.
        assert!(look(&["dirt"]).areas.is_none());
        assert!(state.image(first.image.handle).is_some());
        assert!(lock(&state.tasks).is_empty());
        // Two requests for the same picture at once (a click and a double
        // click): whatever order they end in, both handles still answer.
        for _ in 0..20 {
            lock(&state.images).views.clear();
            let [a, b] = std::thread::scope(|s| {
                let one = s.spawn(|| look(&[]));
                let two = s.spawn(|| look(&[]));
                [one.join().unwrap(), two.join().unwrap()]
            });
            assert!(state.image(a.image.handle).is_some());
            assert!(state.image(b.image.handle).is_some());
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
