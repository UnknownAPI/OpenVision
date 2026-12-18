//! What is known about a task, for whoever asks: a screen, the command line
//! or an agent.

use ov_core::data::DataError;
use ov_data::Author;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Where a task is. There is no pause: nothing here can be held and go on.
/// What is stopped and can go on later (a search, a training from its
/// checkpoint) is a new task that begins where the work was.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "tasks/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Created,
    /// It waits for its turn: others run, or there is no room for it.
    Queued,
    /// It runs and gets ready: reads, compiles, loads.
    Preparing,
    Running,
    /// It runs and waits for something outside, which it names.
    Waiting,
    /// It was asked to stop and has not stopped yet.
    Cancelling,
    Cancelled,
    Completed,
    Failed,
    /// The program ended before the task did.
    Interrupted,
}

impl TaskStatus {
    /// It will not change any more.
    pub fn is_over(self) -> bool {
        matches!(
            self,
            Self::Cancelled | Self::Completed | Self::Failed | Self::Interrupted
        )
    }

    /// Its work is being done, also while it is asked to stop.
    pub fn is_active(self) -> bool {
        matches!(
            self,
            Self::Preparing | Self::Running | Self::Waiting | Self::Cancelling
        )
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Queued => "queued",
            Self::Preparing => "preparing",
            Self::Running => "running",
            Self::Waiting => "waiting",
            Self::Cancelling => "cancelling",
            Self::Cancelled => "cancelled",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Interrupted => "interrupted",
        }
    }
}

/// Who waits for whom.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "tasks/"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    /// Nobody waits for it: a search, a training.
    Background,
    #[default]
    Normal,
    /// A person waits for it now: a preview. It does not stand in the queue
    /// behind the others, and they leave processors free for it.
    Interactive,
}

/// What a task takes while it runs, as far as it is known before.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "tasks/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TaskNeeds {
    /// Memory in MiB; 0: not known, and not counted.
    #[serde(skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "ts", ts(as = "Option<u32>", optional))]
    pub memory_mb: u32,
    /// Only one task with the same key runs at once: the dataset or
    /// optimization it writes.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub alone_on: Option<String>,
    /// What has few places: a training backend, a device.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub backend: Option<String>,
    /// It waits for its turn in a queue of its own that holds for every
    /// program: it begins at once, says itself that it waits, and takes no
    /// place until it does not any more.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub own_queue: bool,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// A task as it is asked for.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "tasks/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskSpec {
    /// The operation, stable: `optimization.run`, `data.import`.
    pub kind: String,
    /// For people: what is done to what.
    pub title: String,
    /// What it is about: the folder of a dataset, a workflow file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub subject: Option<String>,
    pub by: Author,
    #[serde(default)]
    pub priority: Priority,
    #[serde(default)]
    pub needs: TaskNeeds,
}

impl TaskSpec {
    pub fn new(kind: impl Into<String>, title: impl Into<String>, by: Author) -> Self {
        Self {
            kind: kind.into(),
            title: title.into(),
            subject: None,
            by,
            priority: Priority::Normal,
            needs: TaskNeeds::default(),
        }
    }

    #[must_use]
    pub fn about(mut self, subject: impl Into<String>) -> Self {
        self.subject = Some(subject.into());
        self
    }

    #[must_use]
    pub fn with_priority(mut self, priority: Priority) -> Self {
        self.priority = priority;
        self
    }

    #[must_use]
    pub fn with_needs(mut self, needs: TaskNeeds) -> Self {
        self.needs = needs;
        self
    }
}

/// How far it is. There is no guess of the time that is left.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "tasks/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TaskProgress {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub done: u64,
    /// 0 while it is not known.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub of: u64,
    /// What it does or waits for now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub stage: Option<String>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "tasks/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TaskFailure {
    /// Stable, kebab-case.
    pub code: String,
    pub message: String,
}

impl From<DataError> for TaskFailure {
    fn from(e: DataError) -> Self {
        Self {
            code: e.code,
            message: e.message,
        }
    }
}

/// The program a task runs in.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "tasks/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Program {
    /// `openvision-studio`, `ov`, `ov-mcp`.
    pub name: String,
    pub process: u32,
}

/// A task and everything that is known about it.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "tasks/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TaskRecord {
    /// `k0001`.
    pub id: String,
    #[serde(flatten)]
    pub spec: TaskSpec,
    pub status: TaskStatus,
    pub program: Program,
    pub created: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub started: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub ended: Option<String>,
    /// How long it has run.
    #[serde(default)]
    pub seconds: f64,
    /// When somebody asked it to stop. It may have ended as if nobody had:
    /// the status says how it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub cancel_requested: Option<String>,
    #[serde(default)]
    pub progress: TaskProgress,
    /// Why it waits in the queue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub waits_for: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub failure: Option<TaskFailure>,
    /// Where what it made is, as its work says: the answer itself may be
    /// large and is given once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(type = "unknown", optional))]
    pub result: Option<Value>,
}
