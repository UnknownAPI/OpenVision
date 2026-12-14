//! How the services make an operation that takes long a task: one line where
//! the work is done, so that it is one wherever it was asked for.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use ov_data::{Author, Result, Watch};
use serde_json::Value;

use crate::{Inner, Limits, TaskNeeds, TaskSpec, Tasks};

/// Where the records of a dataset or project are.
pub fn task_folder(root: &Path) -> PathBuf {
    root.join(".openvision").join("tasks")
}

/// What an operation that takes long is, for its record.
pub struct Long<'a> {
    /// The operation, stable: `optimization.run`.
    pub kind: &'a str,
    /// For people: what is done to what.
    pub title: String,
    pub by: &'a Author,
    /// What has few places: a training backend, a device.
    pub backend: Option<String>,
    /// What it waits for in a queue of its own
    /// ([`TaskNeeds::own_queue`](crate::TaskNeeds::own_queue)), if it has one.
    pub own_queue: Option<&'a str>,
    /// Where what it makes is found: `{"optimization": "o0001"}`.
    pub result: Value,
}

/// The tasks of each folder this program works in, while it does: what it
/// runs at once counts together, whichever service began it.
static OPEN: Mutex<BTreeMap<PathBuf, Weak<Inner>>> = Mutex::new(BTreeMap::new());

fn program() -> String {
    (std::env::current_exe().ok())
        .and_then(|path| Some(path.file_stem()?.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "openvision".to_owned())
}

impl Tasks {
    /// The tasks of a dataset or project: the same for everyone in this
    /// program who asks while one of them has them.
    pub fn of(root: &Path) -> Result<Self> {
        let folder = task_folder(root);
        let key = std::path::absolute(&folder).unwrap_or_else(|_| folder.clone());
        let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
        open.retain(|_, tasks| tasks.strong_count() > 0);
        if let Some(inner) = open.get(&key).and_then(Weak::upgrade) {
            return Ok(Self(inner));
        }
        let tasks = Self::kept_in(&program(), Limits::default(), &folder)?;
        open.insert(key, Arc::downgrade(&tasks.0));
        Ok(tasks)
    }

    /// The same for who only looks: nothing is made where there are none.
    pub fn existing(root: &Path) -> Result<Option<Self>> {
        if task_folder(root).is_dir() {
            Self::of(root).map(Some)
        } else {
            Ok(None)
        }
    }
}

/// Does `work` as a task of the folder `root`, which others see and can stop.
/// Where no record can be written it is done all the same: the work is what
/// was asked for.
pub fn tracked<R>(
    root: &Path,
    long: Long<'_>,
    watch: &Watch<'_>,
    work: impl FnOnce(&Watch<'_>) -> Result<R>,
) -> Result<R> {
    let Ok(tasks) = Tasks::of(root) else {
        return work(watch);
    };
    let spec = TaskSpec::new(long.kind, long.title, long.by.clone())
        .about(root.to_string_lossy())
        .with_needs(TaskNeeds {
            backend: long.backend,
            own_queue: long.own_queue.is_some(),
            ..TaskNeeds::default()
        });
    tasks.run_with(spec, watch.cancel.clone(), |running| {
        if !long.result.is_null() {
            running.result(long.result);
        }
        if let Some(turn) = long.own_queue {
            running.waiting(turn);
        }
        work(&Watch {
            cancel: running.cancel(),
            progress: &|done, of| {
                running.progress(done, of);
                (watch.progress)(done, of);
            },
        })
    })
}
