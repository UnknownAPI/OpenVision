//! Long work of this window that belongs to no dataset: a profile, a
//! recording, a batch, a calibration. They are tasks like those of a dataset
//! (docs/tasks.md), known for as long as the program runs.

use std::path::Path;

use ov_core::CancellationToken;
use ov_data::Author;
use ov_session::ErrorView;
use ov_tasks::{Limits, Priority, Running, TaskRecord, TaskSpec, Tasks};
use serde_json::Value;
use tauri::State;

use crate::CommandResult;
use crate::studio::StudioState;

pub struct WindowTasks(Tasks);

impl WindowTasks {
    pub fn new() -> Self {
        // Somebody waits for each of them, and what may run beside what is
        // decided where it is begun: none has to queue here.
        let limits = Limits {
            interactive: 64,
            ..Limits::default()
        };
        Self(Tasks::new("openvision-studio", limits))
    }

    /// The tasks themselves, for work that is shown as it goes on (the
    /// assistant's).
    pub fn tasks(&self) -> Tasks {
        self.0.clone()
    }

    /// Those that have not ended, for the question before the window closes.
    pub fn active(&self) -> Vec<String> {
        let all = self.0.list().into_iter();
        all.filter(|t| !t.status.is_over())
            .map(|t| t.spec.title)
            .collect()
    }

    /// Does `work` as a task that is seen and can be stopped by `cancel`.
    /// `result` says where what it makes is found.
    pub fn during<R>(
        &self,
        what: (&str, String),
        subject: Option<&Path>,
        result: Value,
        cancel: &CancellationToken,
        work: impl FnOnce(&Running<'_>) -> CommandResult<R>,
    ) -> CommandResult<R> {
        let by = Author::person(&crate::data::data_author());
        let mut spec = TaskSpec::new(what.0, what.1, by);
        spec.priority = Priority::Interactive;
        if let Some(subject) = subject {
            spec = spec.about(subject.to_string_lossy());
        }
        let mut answer = None;
        let ended = self.0.run_with(spec, cancel.clone(), |running| {
            if !result.is_null() {
                running.result(result);
            }
            let done = work(running);
            let state = match &done {
                Ok(_) => Ok(()),
                Err(_) if cancel.is_cancelled() => ov_data::error("cancelled", "it was stopped"),
                Err(e) => ov_data::error(&e.kind, &e.message),
            };
            answer = Some(done);
            state
        });
        answer.unwrap_or_else(|| {
            let why = ended.err();
            Err(ErrorView {
                kind: why
                    .as_ref()
                    .map_or_else(|| "internal".into(), |e| e.code.clone()),
                message: why.map_or_else(String::new, |e| e.message),
                diagnostics: Vec::new(),
            })
        })
    }
}

#[tauri::command(async)]
pub fn window_tasks(
    state: State<'_, WindowTasks>,
    studio: State<'_, StudioState>,
) -> Vec<TaskRecord> {
    let mut all = state.0.list();
    // The studio counts its steps itself.
    if let Some((done, of)) = studio.progress() {
        let calibrating =
            |t: &&mut TaskRecord| t.spec.kind.starts_with("calibration.") && !t.status.is_over();
        if let Some(task) = all.iter_mut().find(calibrating) {
            (task.progress.done, task.progress.of) = (done.into(), of.into());
        }
    }
    all
}

/// Asks one to stop. It may still have to end a step.
#[tauri::command(async)]
pub fn window_task_cancel(
    state: State<'_, WindowTasks>,
    task: String,
) -> CommandResult<TaskRecord> {
    state.0.cancel(&task).map_err(|e| ErrorView {
        kind: e.code,
        message: e.message,
        diagnostics: Vec::new(),
    })
}
