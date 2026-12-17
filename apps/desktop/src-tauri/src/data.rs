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
    /// The order in which the window asked for what is shown.
    turn: u64,
    /// Pictures of requests that ended after a later one: the window may
    /// still load them, so they are let go with the next picture shown.
    late: Vec<ImageHandle>,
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
    data_close_state(&state, &path);
}

fn data_close_state(state: &DataState, path: &str) {
    state.desk.close(Path::new(path));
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
    turn: u64,
) -> Answer<ShownSample> {
    show(&state, &path, version.as_deref(), &of, &hidden, pane, turn)
}

fn show(
    state: &DataState,
    path: &str,
    version: Option<&str>,
    of: &DrawRequest,
    hidden: &BTreeSet<String>,
    pane: String,
    turn: u64,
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
    // The window shows the answer it asked for last, whichever ends last:
    // an earlier request ending after a later one replaces nothing.
    if images
        .views
        .get(&pane)
        .is_some_and(|shown| shown.turn > turn)
    {
        let image = match (known, read) {
            (Some(info), _) => info,
            (None, Some(pixels)) => images.store.insert(pixels),
            (None, None) => {
                return Err(view(DataError::new(
                    "internal",
                    "there is no picture to show",
                )));
            }
        };
        let areas = areas.map(|a| images.store.insert(a));
        let late = [Some(image.handle), areas.as_ref().map(|a| a.handle)];
        if let Some(shown) = images.views.get_mut(&pane) {
            shown.late.extend(
                late.into_iter()
                    .flatten()
                    .filter(|h| shown.image.as_ref().is_none_or(|(_, i)| i.handle != *h)),
            );
        }
        return Ok(ShownSample {
            image,
            areas,
            drawing,
        });
    }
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
    for handle in before.late {
        if handle != image.handle {
            images.store.remove(handle);
        }
    }
    let entry = Pane {
        image: Some((picture, image.clone())),
        areas: areas.clone(),
        turn,
        late: Vec::new(),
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
        let turns = std::sync::atomic::AtomicU64::new(0);
        let ask = || turns.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        let look_at = |hidden: &[&str], turn: u64| {
            let hidden = hidden.iter().map(ToString::to_string).collect();
            show(&state, &path, None, &of, &hidden, "main".into(), turn).unwrap()
        };
        let look = |hidden: &[&str]| look_at(hidden, ask());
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
            let (first, second) = (ask(), ask());
            let [a, b] = std::thread::scope(|s| {
                let one = s.spawn(|| look_at(&[], first));
                let two = s.spawn(|| look_at(&[], second));
                [one.join().unwrap(), two.join().unwrap()]
            });
            assert!(state.image(a.image.handle).is_some());
            assert!(state.image(b.image.handle).is_some());
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// What the window keeps of pictures: one per view and nothing more,
    /// however fast samples are switched or requests overlap; and a view
    /// closed and opened again shows its picture with a handle that answers.
    #[test]
    fn pictures_are_let_go_exactly_when_nothing_shows_them() {
        let root = std::env::temp_dir().join(format!("ov-data-images-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("in")).unwrap();
        for (i, byte) in b"abcd".iter().copied().enumerate() {
            let mut pgm = b"P5\n4 2\n255\n".to_vec();
            pgm.extend([byte; 8]);
            std::fs::write(root.join(format!("in/{i}.pgm")), pgm).unwrap();
        }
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
        let turns = std::sync::atomic::AtomicU64::new(0);
        let ask = || turns.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        let look_at = |sample: usize, pane: &str, turn: u64| {
            let of = serde_json::from_value(
                json!({"of": "sample", "sample": format!("s{:06}", sample + 1)}),
            )
            .unwrap();
            show(
                &state,
                &path,
                None,
                &of,
                &BTreeSet::new(),
                pane.into(),
                turn,
            )
            .unwrap()
        };
        let look = |sample: usize, pane: &str| look_at(sample, pane, ask());
        let kept = || lock(&state.images).store.len();
        let value = |shown: &ShownSample| state.image(shown.image.handle).map(|i| i.row(0)[0]);

        // Switching quickly: the picture before is let go, the one shown answers.
        let mut before: Option<ShownSample> = None;
        for round in 0..40 {
            let sample = round % 4;
            let now = look(sample, "main");
            assert_eq!(value(&now), Some(b"abcd"[sample]), "round {round}");
            if let Some(before) = &before {
                if before.image.handle != now.image.handle {
                    assert!(
                        state.image(before.image.handle).is_none(),
                        "round {round}: the picture before is kept"
                    );
                }
            }
            assert_eq!(kept(), 1, "round {round}");
            before = Some(now);
        }

        // Two views: each keeps its own.
        let other = look(2, "side");
        assert_eq!(kept(), 2);
        assert_eq!(value(&other), Some(b'c'));

        // Requests for different samples overlapping in one view, ending in
        // either order: the one asked last is what the view shows. The
        // earlier one, if it ended last, can still be loaded until the next
        // picture is shown; if it ended first it was replaced as usual.
        for round in 0..20 {
            let (first, second) = (ask(), ask());
            let [a, b] = std::thread::scope(|s| {
                let one = s.spawn(|| look_at(0, "main", first));
                let two = s.spawn(|| look_at(1, "main", second));
                [one.join().unwrap(), two.join().unwrap()]
            });
            assert_eq!(
                value(&b),
                Some(b'b'),
                "round {round}: the answer asked for last"
            );
            assert!(
                matches!(value(&a), None | Some(b'a')),
                "round {round}: an earlier answer is let go or right"
            );
            assert!(kept() <= 3, "round {round}: main, a late answer and side");
            let shown = lock(&state.images)
                .views
                .get("main")
                .and_then(|p| p.image.as_ref().map(|(_, i)| i.handle));
            assert_eq!(
                shown,
                Some(b.image.handle),
                "round {round}: the view shows the last asked"
            );
            let next = look(2, "main");
            assert!(
                value(&a).is_none() && value(&b).is_none(),
                "round {round}: let go with the next picture"
            );
            assert_eq!(value(&next), Some(b'c'));
            assert_eq!(kept(), 2, "round {round}: main and side, nothing more");
        }
        assert_eq!(value(&other), Some(b'c'), "the other view is not touched");

        // Closed: nothing is kept. Opened again: a picture that answers.
        data_close_state(&state, &path);
        assert_eq!(kept(), 0);
        assert!(state.image(other.image.handle).is_none());
        let again = look(3, "main");
        assert_eq!(value(&again), Some(b'd'));
        assert_eq!(kept(), 1);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
