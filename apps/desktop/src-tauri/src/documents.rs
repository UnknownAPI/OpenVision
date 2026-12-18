//! The documents open in the window. Each has its own session, with its undo
//! steps, runs and images, and what is open beside it; nothing of one is seen
//! in another. A command names the document it is for (`document`).

use std::collections::BTreeMap;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ov_core::{Registry, Resources};
use ov_session::{BatchProgress, DebugControl, ErrorView, ImageHandle, OpenDataset, PauseView};
use ov_session::{Experiment, Session};
use tauri::ipc::{CommandArg, CommandItem, InvokeBody, InvokeError};
use tauri::{Runtime, State};

use crate::lock;
use ov_core::CancellationToken;

/// Handles of one document's images: those of document `n` follow `n` times
/// this, so that a handle says by itself whose image it is.
const IMAGES_EACH: u64 = 1 << 32;

pub struct DebugRun {
    pub control: Arc<DebugControl>,
    /// The view of the current pause, so that polling it does not give
    /// its images new handles each time.
    pub shown: Option<PauseView>,
}

pub struct BatchRun {
    pub cancel: CancellationToken,
    pub progress: Arc<Mutex<BatchProgress>>,
}

/// One open document and what belongs to it.
pub struct Document {
    /// Shared with the assistant's tools, which act on what the person
    /// sees (`ov_agent::AgentService::adopt`).
    session: Arc<Mutex<Session>>,
    /// The dataset open beside the document, if any.
    dataset: Mutex<Option<OpenDataset>>,
    /// The batch in progress: its cancellation and the results so far.
    batch: Mutex<Option<BatchRun>>,
    /// The debug run in progress, if any.
    debug: Mutex<Option<DebugRun>>,
    /// The experiment file whose copy this document is, if it is one: what
    /// keeping it writes, and never a workflow file.
    experiment: Option<PathBuf>,
}

impl Document {
    pub fn new(session: Session, dataset: Option<OpenDataset>) -> Self {
        Self {
            session: Arc::new(Mutex::new(session)),
            dataset: Mutex::new(dataset),
            batch: Mutex::new(None),
            debug: Mutex::new(None),
            experiment: None,
        }
    }

    /// The experiment file this document is the copy of.
    pub fn experiment(&self) -> Option<&Path> {
        self.experiment.as_deref()
    }

    /// A panic while the lock was held must not make the application
    /// unusable; the session's own operations are all-or-nothing.
    pub fn session(&self) -> MutexGuard<'_, Session> {
        lock(&self.session)
    }

    /// The session itself, for the assistant to adopt.
    pub fn shared(&self) -> Arc<Mutex<Session>> {
        Arc::clone(&self.session)
    }

    pub fn dataset(&self) -> MutexGuard<'_, Option<OpenDataset>> {
        lock(&self.dataset)
    }

    pub fn batch(&self) -> MutexGuard<'_, Option<BatchRun>> {
        lock(&self.batch)
    }

    pub fn debug(&self) -> MutexGuard<'_, Option<DebugRun>> {
        lock(&self.debug)
    }

    /// Ends what still computes for a document that goes away.
    fn stop(&self) {
        let mut session = self.session();
        session.cancel_run();
        session.end_previews();
        drop(session);
        if let Some(batch) = self.batch().as_ref() {
            batch.cancel.cancel();
        }
    }
}

struct Open {
    documents: BTreeMap<u32, Arc<Document>>,
    next: u32,
}

/// Every open document, by a number that is never given twice.
pub struct AppState {
    registry: Arc<Registry>,
    resources: Resources,
    open: Mutex<Open>,
}

impl AppState {
    pub fn new(registry: Arc<Registry>, resources: Resources) -> Self {
        let open = Mutex::new(Open {
            documents: BTreeMap::new(),
            next: 0,
        });
        Self {
            registry,
            resources,
            open,
        }
    }

    fn open(&self) -> MutexGuard<'_, Open> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds an empty document and returns its number.
    pub fn add(&self) -> u32 {
        let mut session = Session::new(Arc::clone(&self.registry));
        session.set_resources(self.resources.clone());
        self.insert(session, None)
    }

    pub fn insert(&self, session: Session, dataset: Option<OpenDataset>) -> u32 {
        self.insert_document(Document::new(session, dataset))
    }

    /// Adds the copy of the experiment in `file` as a document of its own
    /// (`Experiment::edit_copy`): it gets no resources, so nodes with effects
    /// act on nothing. One that is open already is not opened twice.
    pub fn insert_experiment(&self, file: &Path) -> std::io::Result<u32> {
        if let Some(id) = self.of_file(file) {
            return Ok(id);
        }
        let session = Experiment::edit_copy(file, Arc::clone(&self.registry))?;
        let mut document = Document::new(session, None);
        document.experiment = Some(file.to_path_buf());
        Ok(self.insert_document(document))
    }

    fn insert_document(&self, document: Document) -> u32 {
        let mut open = self.open();
        let id = open.next;
        open.next += 1;
        let images = u64::from(id) * IMAGES_EACH;
        document.session().number_images_from(images);
        let document = Arc::new(document);
        open.documents.insert(id, document);
        id
    }

    pub fn ids(&self) -> Vec<u32> {
        self.open().documents.keys().copied().collect()
    }

    pub fn all(&self) -> Vec<Arc<Document>> {
        self.open().documents.values().cloned().collect()
    }

    pub fn get(&self, id: u32) -> Option<Arc<Document>> {
        self.open().documents.get(&id).cloned()
    }

    /// The document a command is for; one that names none means the oldest.
    fn named(&self, id: Option<u32>) -> Option<Arc<Document>> {
        match id {
            Some(id) => self.get(id),
            None => self.open().documents.values().next().cloned(),
        }
    }

    /// The document whose image `handle` is.
    pub fn of_image(&self, handle: ImageHandle) -> Option<Arc<Document>> {
        self.get(u32::try_from(handle.0 / IMAGES_EACH).ok()?)
    }

    /// The open document whose file is `path`, however the path is written.
    pub fn of_file(&self, path: &Path) -> Option<u32> {
        let wanted = resolved(path);
        let documents: Vec<_> = {
            let open = self.open();
            (open
                .documents
                .iter()
                .map(|(id, document)| (*id, Arc::clone(document))))
            .collect()
        };
        documents.into_iter().find_map(|(id, document)| {
            let same = document.experiment().is_some_and(|p| resolved(p) == wanted)
                || document
                    .session()
                    .path()
                    .is_some_and(|p| resolved(p) == wanted);
            same.then_some(id)
        })
    }

    /// Closes a document: what it still computes is stopped. False when there
    /// is none of that number.
    pub fn close(&self, id: u32) -> bool {
        let closed = self.open().documents.remove(&id);
        if let Some(document) = &closed {
            document.stop();
        }
        closed.is_some()
    }
}

fn resolved(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// The document a command is for, taken from its argument `document`.
pub struct Doc(Arc<Document>);

impl Deref for Doc {
    type Target = Document;
    fn deref(&self) -> &Document {
        &self.0
    }
}

impl<'de, R: Runtime> CommandArg<'de, R> for Doc {
    fn from_command(command: CommandItem<'de, R>) -> Result<Self, InvokeError> {
        let id = match command.message.payload() {
            InvokeBody::Json(value) => value.get("document").and_then(|id| id.as_u64()),
            InvokeBody::Raw(_) => None,
        };
        let state: State<'_, AppState> = command.message.state_ref().get();
        let found = match id.map(u32::try_from).transpose() {
            Ok(id) => state.named(id),
            Err(_) => None,
        };
        found.map(Doc).ok_or_else(|| InvokeError::from(closed()))
    }
}

fn closed() -> ErrorView {
    ErrorView {
        kind: "closed_document".to_owned(),
        message: "this document is no longer open".to_owned(),
        diagnostics: Vec::new(),
    }
}

/// The numbers of the open documents, oldest first.
#[tauri::command(async)]
pub fn open_documents(state: State<'_, AppState>) -> Vec<u32> {
    state.ids()
}

/// Opens one more document, an empty one, and says its number.
#[tauri::command(async)]
pub fn add_document(state: State<'_, AppState>) -> u32 {
    state.add()
}

/// The open document that shows the file `path`, if one does.
#[tauri::command(async)]
pub fn document_of(state: State<'_, AppState>, path: String) -> Option<u32> {
    state.of_file(Path::new(&path))
}

/// Opens the copy of the experiment in `file` as a document of its own, or
/// says the number of the one that shows it already.
#[tauri::command(async)]
pub fn open_experiment_copy(state: State<'_, AppState>, file: String) -> Result<u32, ErrorView> {
    state
        .insert_experiment(Path::new(&file))
        .map_err(|e| ErrorView {
            kind: "io".to_owned(),
            message: format!("cannot open the experiment `{file}`: {e}"),
            diagnostics: Vec::new(),
        })
}

/// The experiment file a document is the copy of, if it is one.
#[tauri::command(async)]
pub fn document_experiment(state: Doc) -> Option<String> {
    (state.experiment()).map(|p| p.to_string_lossy().into_owned())
}

/// Closes a document without a question: the window has asked.
#[tauri::command(async)]
pub fn close_document(state: State<'_, AppState>, id: u32) -> bool {
    state.close(id)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::build_registry;
    use ov_session::EditCommand;

    fn state() -> AppState {
        AppState::new(
            Arc::new(build_registry(&Default::default()).unwrap()),
            Resources::new(),
        )
    }

    fn example(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../examples")
            .join(name)
    }

    #[test]
    fn a_document_knows_nothing_of_another() {
        let state = state();
        let (first, second) = (state.add(), state.add());
        let edit = EditCommand::AddNode {
            id: Some("sum".parse().unwrap()),
            node_type: "std.math.add".parse().unwrap(),
            position: None,
        };
        state.get(first).unwrap().session().apply(edit).unwrap();
        assert!(state.get(first).unwrap().session().state().can_undo);
        let other = state.get(second).unwrap().session().state();
        assert!(!other.can_undo && other.workflow.nodes.is_empty());
    }

    #[test]
    fn an_image_is_found_in_the_document_that_made_it() {
        let state = state();
        let file = example("foreground-ratio/foreground_ratio.ovflow.json");
        let ids = [state.add(), state.add()];
        let handles = ids.map(|id| {
            let document = state.get(id).unwrap();
            let mut session = document.session();
            session.open(&file).unwrap();
            let run = session.run().unwrap();
            let mut outputs = run.node_outputs.values().flatten();
            outputs.find_map(|o| o.image.clone()).unwrap().handle
        });
        assert_ne!(handles[0], handles[1]);
        for (id, handle) in ids.into_iter().zip(handles) {
            let owner = state.of_image(handle).unwrap();
            assert!(Arc::ptr_eq(&owner, &state.get(id).unwrap()));
            assert!(owner.session().image(handle).is_ok());
        }
        // Handles cross the boundary as JavaScript numbers.
        assert!(handles[1].0 < (1 << 53));
    }

    #[test]
    fn a_file_is_found_however_its_path_is_written() {
        let state = state();
        let file = example("foreground-ratio/foreground_ratio.ovflow.json");
        assert_eq!(state.of_file(&file), None);
        let id = state.add();
        state.get(id).unwrap().session().open(&file).unwrap();
        let other = example("tensors/../foreground-ratio/foreground_ratio.ovflow.json");
        assert_eq!(state.of_file(&other), Some(id));
    }

    #[test]
    fn a_closed_document_is_gone_and_its_number_is_not_given_again() {
        let state = state();
        let (first, second) = (state.add(), state.add());
        assert!(state.close(second));
        assert!(!state.close(second));
        assert!(state.get(second).is_none());
        assert!(state.add() > second);
        assert!(state.named(Some(second)).is_none());
        assert!(Arc::ptr_eq(
            &state.named(None).unwrap(),
            &state.get(first).unwrap()
        ));
    }
}
