//! Learning in the window (docs/learning.md): the pictures of
//! demonstrations, the steps of a tutorial in the open document, and the
//! folder examples are worked on in. What is said is in
//! `ov_session::learn`, asked through the workbench.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use ov_core::{Image, NodeTypeId};
use ov_session::{Copied, ErrorView, ImageHandle, ImageInfo, ImageStore, learn};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::CommandResult;
use crate::documents::Doc;

/// The pictures of the demonstration one looks at.
#[derive(Default)]
pub struct Demonstrations(Mutex<Shown>);

/// The last few stay: the window may still be drawing one of them.
const KEPT: usize = 6;

#[derive(Default)]
struct Shown {
    store: ImageStore,
    /// The oldest first.
    order: VecDeque<ImageHandle>,
}

impl Shown {
    fn insert(&mut self, image: Image) -> ImageInfo {
        let info = self.store.insert(image);
        self.order.push_back(info.handle);
        if self.order.len() > KEPT
            && let Some(oldest) = self.order.pop_front()
        {
            self.store.remove(oldest);
        }
        info
    }
}

impl Demonstrations {
    pub fn image(&self, handle: ImageHandle) -> Option<Image> {
        let images = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        images.store.get(handle).cloned()
    }
}

#[derive(Serialize)]
pub struct Demonstration {
    before: ImageInfo,
    after: ImageInfo,
    values: BTreeMap<String, String>,
}

fn refused(e: learn::LearnError) -> ErrorView {
    ErrorView {
        kind: e.code().into(),
        message: e.to_string(),
        diagnostics: Vec::new(),
    }
}

#[tauri::command(async)]
pub fn demonstrate(
    state: Doc,
    shown: State<'_, Demonstrations>,
    id: String,
    value: f64,
) -> Result<Demonstration, ErrorView> {
    let registry = state.session().shared_registry();
    let made = learn::demonstrate(&registry, &id, value).map_err(refused)?;
    let mut images = shown.0.lock().unwrap_or_else(PoisonError::into_inner);
    Ok(Demonstration {
        before: images.insert(made.before),
        after: images.insert(made.after),
        values: made.values,
    })
}

/// Which steps of a tutorial are done in the open document; `shown` is the
/// type of the node one looks at.
#[tauri::command(async)]
pub fn steps_reached(
    state: Doc,
    id: String,
    shown: Option<NodeTypeId>,
) -> Result<learn::Reached, ErrorView> {
    let session = state.session();
    session.steps_reached(&id, shown.as_ref()).map_err(refused)
}

/// Puts an example or tutorial into a folder of this program, to be worked
/// on there. With `fresh`, into a new one; what was done before stays.
#[tauri::command(async)]
pub fn begin_example(app: AppHandle, state: Doc, id: String, fresh: bool) -> CommandResult<Copied> {
    let registry = state.session().shared_registry();
    let failed = |message: String| ErrorView {
        kind: "io".into(),
        message,
        diagnostics: Vec::new(),
    };
    let base = app.path().app_local_data_dir();
    let base = base.map_err(|e| failed(e.to_string()))?.join("learning");
    let name = id.rsplit('.').next().unwrap_or("example");
    let numbered = |n: u32| -> PathBuf {
        match n {
            0 => base.join(name),
            n => base.join(format!("{name}-{}", n + 1)),
        }
    };
    let there = (0..1000).take_while(|n| numbered(*n).exists()).count() as u32;
    let at = if fresh {
        there
    } else {
        there.saturating_sub(1)
    };
    learn::copy(&registry, &id, &numbered(at)).map_err(refused)
}
