//! The tasks of a dataset or project as the service lists them.

use ov_tasks::{TaskRecord, TaskStatus};
use serde::Serialize;

/// The tasks of a folder.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "workbench/"))]
#[derive(Clone, Debug, Serialize)]
pub struct TaskList {
    /// The newest first.
    pub tasks: Vec<TaskRecord>,
    pub active: usize,
    pub waiting: usize,
}

impl TaskList {
    pub fn of(tasks: Vec<TaskRecord>, only: Option<TaskStatus>) -> Self {
        Self {
            active: tasks.iter().filter(|t| t.status.is_active()).count(),
            waiting: (tasks.iter())
                .filter(|t| t.status == TaskStatus::Queued)
                .count(),
            tasks: (tasks.into_iter())
                .filter(|t| only.is_none_or(|status| t.status == status))
                .collect(),
        }
    }
}
