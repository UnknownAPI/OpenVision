//! Work that takes long, in one place (ADR 0080).
//!
//! Trainings, searches, studies, imports and previews are functions that
//! take a [`Watch`]: they say how far they are and stop when asked. [`Tasks`]
//! gives such work one identity and one lifecycle, decides what runs at the
//! same time, and tells anybody who asks. It knows nothing about the work.
//!
//! What it does not do: it runs nothing after the program has ended, holds
//! nothing that cannot hold itself, and stops nothing that does not look at
//! its token. [`TaskStatus::Cancelling`] lasts until the work has stopped.
//!
//! With a folder ([`Tasks::kept_in`]) records outlive the program, and every
//! program that uses the folder sees the tasks of the others and can ask
//! them to stop.

mod latest;
mod record;
mod store;
mod track;

use std::collections::{BTreeMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use ov_core::data::DataError;
use ov_core::{CancellationToken, threads};
use ov_data::{Result, Watch, error, now};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use latest::{Latest, LatestCounts};
pub use record::{
    Priority, Program, TaskFailure, TaskNeeds, TaskProgress, TaskRecord, TaskSpec, TaskStatus,
};
use store::Store;
pub use track::{Long, task_folder, tracked};

/// What may run at the same time.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "tasks/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    /// Tasks nobody waits for, and normal ones.
    pub at_once: u32,
    /// Interactive ones, beside the others.
    pub interactive: u32,
    /// Memory all running tasks may need together, in MiB, as far as they
    /// say; 0: no limit.
    pub memory_mb: u32,
    /// Places of a backend that is not in `backends`.
    pub per_backend: u32,
    pub backends: BTreeMap<String, u32>,
    /// Tasks that may wait; more are refused.
    pub waiting: u32,
    /// Records of tasks that are over.
    pub kept: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            at_once: 2,
            interactive: 2,
            memory_mb: 0,
            per_backend: 1,
            backends: BTreeMap::new(),
            waiting: 1000,
            kept: 200,
        }
    }
}

type Job = Box<dyn FnOnce(&Running<'_>) -> Result<Value> + Send>;

struct Entry {
    record: TaskRecord,
    cancel: CancellationToken,
    /// What a thread of its own does; `None` when the caller does it.
    job: Option<Job>,
    began: Option<Instant>,
    answer: Option<Result<Value>>,
    /// When the record was last written to the store.
    kept: Option<Instant>,
}

#[derive(Default)]
struct State {
    entries: BTreeMap<u64, Entry>,
    /// Those that are over, in the order they ended.
    over: VecDeque<u64>,
    given: u64,
    closing: bool,
}

struct Inner {
    limits: Limits,
    program: Program,
    store: Option<Store>,
    state: Mutex<State>,
    changed: Condvar,
}

/// The tasks of a program. Cheap to clone; all clones are the same.
#[derive(Clone)]
pub struct Tasks(Arc<Inner>);

/// What the work of a task knows about its task.
pub struct Running<'a> {
    tasks: &'a Tasks,
    number: u64,
    cancel: CancellationToken,
}

impl Running<'_> {
    pub fn id(&self) -> String {
        id_of(self.number)
    }

    pub fn cancel(&self) -> &CancellationToken {
        &self.cancel
    }

    /// Does something that says how far it is and stops when asked.
    pub fn watch<R>(&self, work: impl FnOnce(&Watch<'_>) -> R) -> R {
        work(&Watch {
            cancel: &self.cancel,
            progress: &|done, of| self.progress(done, of),
        })
    }

    pub fn progress(&self, done: u64, of: u64) {
        self.tasks.update(self.number, |r| {
            if matches!(r.status, TaskStatus::Preparing | TaskStatus::Waiting) {
                r.status = TaskStatus::Running;
            }
            (r.progress.done, r.progress.of) = (done, of);
        });
    }

    /// What it does now.
    pub fn stage(&self, stage: impl Into<String>) {
        let stage = stage.into();
        self.tasks.update(self.number, |r| {
            if matches!(r.status, TaskStatus::Preparing | TaskStatus::Waiting) {
                r.status = TaskStatus::Running;
            }
            r.progress.stage = Some(stage);
        });
    }

    /// It waits for something outside: an answer, a device.
    pub fn waiting(&self, what: impl Into<String>) {
        let what = what.into();
        self.tasks.update(self.number, |r| {
            if r.status != TaskStatus::Cancelling {
                r.status = TaskStatus::Waiting;
            }
            r.progress.stage = Some(what);
        });
    }

    /// Where what it made is found: `{"optimization": "o0001"}`. It stays in
    /// the record, also when the work fails after that.
    pub fn result(&self, reference: Value) {
        self.tasks
            .update(self.number, |r| r.result = Some(reference));
    }
}

fn id_of(number: u64) -> String {
    format!("k{number:04}")
}

fn number_of(id: &str) -> Option<u64> {
    let digits = id.strip_prefix('k')?;
    digits.bytes().all(|b| b.is_ascii_digit()).then_some(())?;
    digits.parse().ok()
}

fn unknown<T>(id: &str) -> Result<T> {
    error("unknown-task", format!("there is no task `{id}`"))
}

impl Tasks {
    /// Tasks of this process that are forgotten when it ends. `program`: how
    /// it is called in records.
    pub fn new(program: &str, limits: Limits) -> Self {
        Self::make(program, limits, None)
    }

    /// The same with records in a folder, which other programs may use too.
    pub fn kept_in(program: &str, limits: Limits, folder: &Path) -> Result<Self> {
        let store = Store::open(folder, limits.kept as usize)?;
        Ok(Self::make(program, limits, Some(store)))
    }

    fn make(program: &str, limits: Limits, store: Option<Store>) -> Self {
        let program = Program {
            name: program.to_owned(),
            process: std::process::id(),
        };
        let keeps = store.is_some();
        let inner = Arc::new(Inner {
            limits,
            program,
            store,
            state: Mutex::default(),
            changed: Condvar::new(),
        });
        if keeps {
            let weak = Arc::downgrade(&inner);
            let started = std::thread::Builder::new()
                .name("openvision-tasks".to_owned())
                .spawn(move || listen(&weak));
            // Without it other programs take its tasks for interrupted ones.
            drop(started);
        }
        Self(inner)
    }

    pub fn limits(&self) -> &Limits {
        &self.0.limits
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Does `work` on a thread of its own when it is its turn, and returns
    /// at once.
    pub fn start(
        &self,
        spec: TaskSpec,
        work: impl FnOnce(&Running<'_>) -> Result<Value> + Send + 'static,
    ) -> Result<TaskRecord> {
        let number = self.enter(spec, Some(Box::new(work)), CancellationToken::new())?;
        let record = self.lock().entries.get(&number).map(|e| e.record.clone());
        record.map_or_else(|| unknown(&id_of(number)), Ok)
    }

    /// Does `work` here when it is its turn, as a task others see and can
    /// stop.
    pub fn run_here<R>(
        &self,
        spec: TaskSpec,
        work: impl FnOnce(&Running<'_>) -> Result<R>,
    ) -> Result<R> {
        self.run_with(spec, CancellationToken::new(), work)
    }

    /// The same for a caller who has a token already: cancelling that stops
    /// the task, and cancelling the task cancels it.
    pub fn run_with<R>(
        &self,
        spec: TaskSpec,
        cancel: CancellationToken,
        work: impl FnOnce(&Running<'_>) -> Result<R>,
    ) -> Result<R> {
        let number = self.enter(spec, None, cancel.clone())?;
        let mut state = self.lock();
        let cancel = loop {
            let waits = (state.entries.get(&number)).is_some_and(|e| !e.record.status.is_active());
            if waits && cancel.is_cancelled() {
                self.become_status(&mut state, number, TaskStatus::Cancelled);
            }
            match state.entries.get(&number) {
                Some(e) if e.record.status.is_active() => break e.cancel.clone(),
                Some(e) if !e.record.status.is_over() => {}
                _ => return error("cancelled", "it was cancelled before it began"),
            }
            // The token is looked at now and then: nobody tells of it.
            let wait = (self.0.changed).wait_timeout(state, Duration::from_millis(100));
            state = wait.unwrap_or_else(PoisonError::into_inner).0;
        };
        drop(state);
        self.perform(number, cancel, work).1
    }

    fn enter(&self, spec: TaskSpec, job: Option<Job>, cancel: CancellationToken) -> Result<u64> {
        let limits = &self.0.limits;
        if limits.memory_mb > 0 && spec.needs.memory_mb > limits.memory_mb {
            return error(
                "over-budget",
                format!(
                    "`{}` needs {} MiB; tasks may use {}",
                    spec.title, spec.needs.memory_mb, limits.memory_mb
                ),
            );
        }
        let mut state = self.lock();
        if state.closing {
            return error("shutting-down", "the program ends and takes no new tasks");
        }
        let waiting = (state.entries.values())
            .filter(|e| e.record.status == TaskStatus::Queued)
            .count();
        if waiting >= limits.waiting as usize {
            return error("queue-full", format!("{waiting} tasks wait already"));
        }
        let number = match &self.0.store {
            Some(store) => store.take()?,
            None => state.given + 1,
        };
        state.given = number;
        let record = TaskRecord {
            id: id_of(number),
            spec,
            status: TaskStatus::Created,
            program: self.0.program.clone(),
            created: now(),
            started: None,
            ended: None,
            seconds: 0.0,
            cancel_requested: None,
            progress: TaskProgress::default(),
            waits_for: None,
            failure: None,
            result: None,
        };
        let entry = Entry {
            record,
            cancel,
            job,
            began: None,
            answer: None,
            kept: None,
        };
        state.entries.insert(number, entry);
        self.become_status(&mut state, number, TaskStatus::Queued);
        self.schedule(&mut state);
        Ok(number)
    }

    fn become_status(&self, state: &mut State, number: u64, status: TaskStatus) {
        let Some(entry) = state.entries.get_mut(&number) else {
            return;
        };
        let record = &mut entry.record;
        if record.status.is_over() {
            return;
        }
        record.status = status;
        if status == TaskStatus::Preparing {
            record.started = Some(now());
            record.waits_for = None;
            entry.began = Some(Instant::now());
        }
        if status.is_over() {
            record.ended = Some(now());
            record.seconds = entry.began.map_or(0.0, |b| b.elapsed().as_secs_f64());
            record.waits_for = None;
            entry.job = None;
            state.over.push_back(number);
        }
        self.keep(state, number, true);
        while state.over.len() > self.0.limits.kept as usize {
            if let Some(oldest) = state.over.pop_front() {
                state.entries.remove(&oldest);
            }
        }
        self.0.changed.notify_all();
    }

    fn keep(&self, state: &mut State, number: u64, must: bool) {
        let (Some(store), Some(entry)) = (&self.0.store, state.entries.get_mut(&number)) else {
            return;
        };
        let due = entry
            .kept
            .is_none_or(|t| t.elapsed() > Duration::from_secs(1));
        if must || due {
            entry.kept = Some(Instant::now());
            store.write(&seen(entry));
        }
    }

    fn update(&self, number: u64, with: impl FnOnce(&mut TaskRecord)) {
        let mut state = self.lock();
        let Some(entry) = state.entries.get_mut(&number) else {
            return;
        };
        if entry.record.status.is_over() {
            return;
        }
        let before = entry.record.status;
        with(&mut entry.record);
        // Whatever the work says: somebody asked it to stop.
        if before == TaskStatus::Cancelling {
            entry.record.status = before;
        }
        self.keep(&mut state, number, false);
        self.0.changed.notify_all();
    }

    /// Starts what can start: the most urgent first, then the first come.
    /// One that does not fit yet lets others pass that need nothing it
    /// waits for.
    fn schedule(&self, state: &mut State) {
        let limits = &self.0.limits;
        let mut queue: Vec<(Priority, u64)> = (state.entries.iter())
            .filter(|(_, e)| e.record.status == TaskStatus::Queued)
            .map(|(n, e)| (e.record.spec.priority, *n))
            .collect();
        queue.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut memory_wanted = false;
        for (priority, number) in queue {
            let active = || {
                (state.entries.values())
                    .filter(|e| e.record.status.is_active())
                    .filter(|e| {
                        !(e.record.spec.needs.own_queue && e.record.status == TaskStatus::Waiting)
                    })
                    .map(|e| &e.record)
            };
            let Some(needs) = (state.entries.get(&number)).map(|e| e.record.spec.needs.clone())
            else {
                continue;
            };
            let same_lane =
                |p: Priority| (p == Priority::Interactive) == (priority == Priority::Interactive);
            let lane = active().filter(|r| same_lane(r.spec.priority)).count();
            let places = if priority == Priority::Interactive {
                limits.interactive
            } else {
                limits.at_once
            };
            let memory: u32 = active().map(|r| r.spec.needs.memory_mb).sum();
            let alone = |r: &&TaskRecord| {
                needs.alone_on.is_some() && r.spec.needs.alone_on == needs.alone_on
            };
            let backend =
                |r: &&TaskRecord| needs.backend.is_some() && r.spec.needs.backend == needs.backend;
            let places_of = |b: &String| limits.backends.get(b).copied();
            let backend_places = (needs.backend.as_ref())
                .and_then(places_of)
                .unwrap_or(limits.per_backend);
            let waits_for = if needs.own_queue {
                None
            } else if lane >= places.max(1) as usize {
                Some(format!("{lane} other tasks run"))
            } else if let Some(other) = active().find(alone) {
                Some(format!("task {} works on the same", other.id))
            } else if active().filter(backend).count() >= backend_places.max(1) as usize {
                Some("the backend is busy".to_owned())
            } else if needs.memory_mb > 0
                && limits.memory_mb > 0
                && (memory_wanted || memory + needs.memory_mb > limits.memory_mb)
            {
                // Smaller ones do not keep it waiting for ever.
                memory_wanted = true;
                Some("there is not enough memory beside the tasks that run".to_owned())
            } else {
                None
            };
            let Some(entry) = state.entries.get_mut(&number) else {
                continue;
            };
            if waits_for.is_some() {
                entry.record.waits_for = waits_for;
                continue;
            }
            let (job, cancel) = (entry.job.take(), entry.cancel.clone());
            self.become_status(state, number, TaskStatus::Preparing);
            if let Some(job) = job {
                let tasks = self.clone();
                let work = move || {
                    let (_, answer) = tasks.perform(number, cancel, job);
                    if let Some(e) = tasks.lock().entries.get_mut(&number) {
                        e.answer = Some(answer);
                    }
                    tasks.0.changed.notify_all();
                };
                let started = std::thread::Builder::new()
                    .name(format!("openvision-{}", id_of(number)))
                    .spawn(work);
                if let Err(e) = started {
                    if let Some(entry) = state.entries.get_mut(&number) {
                        entry.record.failure = Some(TaskFailure {
                            code: "io".into(),
                            message: format!("the system gives no thread: {e}"),
                        });
                    }
                    self.become_status(state, number, TaskStatus::Failed);
                }
            }
        }
    }

    /// The work itself, and how it ended.
    fn perform<R>(
        &self,
        number: u64,
        cancel: CancellationToken,
        work: impl FnOnce(&Running<'_>) -> Result<R>,
    ) -> (TaskStatus, Result<R>) {
        let priority = (self.lock().entries.get(&number)).map(|e| e.record.spec.priority);
        let running = Running {
            tasks: self,
            number,
            cancel,
        };
        let done = catch_unwind(AssertUnwindSafe(|| {
            if priority == Some(Priority::Interactive) {
                threads::urgent(|| work(&running))
            } else {
                work(&running)
            }
        }));
        let done = done.unwrap_or_else(|_| {
            error(
                "task-panicked",
                "the work ended by a programming error; what it wrote before stays",
            )
        });
        let status = match &done {
            // Also when it was asked to stop: it was done before it noticed.
            Ok(_) => TaskStatus::Completed,
            Err(e) if e.code == "cancelled" => TaskStatus::Cancelled,
            Err(_) => TaskStatus::Failed,
        };
        let mut state = self.lock();
        if let (Err(e), Some(entry)) = (&done, state.entries.get_mut(&number)) {
            if status == TaskStatus::Failed {
                entry.record.failure = Some(e.clone().into());
            }
        }
        self.become_status(&mut state, number, status);
        self.schedule(&mut state);
        (status, done)
    }

    /// The tasks there are, the newest first: those of this program, and with
    /// a folder those of the others.
    pub fn list(&self) -> Vec<TaskRecord> {
        let mut all: BTreeMap<u64, TaskRecord> = BTreeMap::new();
        if let Some(store) = &self.0.store {
            for record in store.read_all() {
                if let Some(n) = number_of(&record.id) {
                    all.insert(n, record);
                }
            }
        }
        for (n, e) in &self.lock().entries {
            all.insert(*n, seen(e));
        }
        all.into_values().rev().collect()
    }

    pub fn get(&self, id: &str) -> Result<TaskRecord> {
        let Some(number) = number_of(id) else {
            return unknown(id);
        };
        if let Some(e) = self.lock().entries.get(&number) {
            return Ok(seen(e));
        }
        match self.0.store.as_ref().and_then(|s| s.read(number)) {
            Some(record) => Ok(record),
            None => unknown(id),
        }
    }

    /// Asks a task to stop. One that waits never begins; one that runs stops
    /// when it looks, and until then it is [`TaskStatus::Cancelling`].
    pub fn cancel(&self, id: &str) -> Result<TaskRecord> {
        let Some(number) = number_of(id) else {
            return unknown(id);
        };
        let mut state = self.lock();
        if let Some(entry) = state.entries.get_mut(&number) {
            let status = entry.record.status;
            if status.is_over() {
                return Ok(entry.record.clone());
            }
            entry.record.cancel_requested.get_or_insert_with(now);
            entry.cancel.cancel();
            let next = if status.is_active() {
                TaskStatus::Cancelling
            } else {
                TaskStatus::Cancelled
            };
            self.become_status(&mut state, number, next);
            self.schedule(&mut state);
            drop(state);
            return self.get(id);
        }
        drop(state);
        // Of another program: it looks for this.
        let record = self.get(id)?;
        if let (false, Some(store)) = (record.status.is_over(), &self.0.store) {
            store.ask_to_stop(number)?;
        }
        Ok(record)
    }

    /// Waits until a task is over, at most as long as said, and gives what is
    /// known then.
    pub fn wait(&self, id: &str, most: Duration) -> Result<TaskRecord> {
        let until = Instant::now() + most;
        loop {
            let record = self.get(id)?;
            let left = until.saturating_duration_since(Instant::now());
            if record.status.is_over() || left.is_zero() {
                return Ok(record);
            }
            let state = self.lock();
            // Another program's changes are not signalled here.
            let step = left.min(Duration::from_millis(100));
            drop(self.0.changed.wait_timeout(state, step));
        }
    }

    /// What the work of [`Tasks::start`] answered, once; `None` while it
    /// runs and after it was taken.
    pub fn answer(&self, id: &str) -> Option<Result<Value>> {
        let number = number_of(id)?;
        self.lock().entries.get_mut(&number)?.answer.take()
    }

    /// Takes no more tasks, asks all to stop and waits for them, at most as
    /// long as said. What has not stopped by then is recorded as interrupted;
    /// true when there is none.
    pub fn shut_down(&self, most: Duration) -> bool {
        let running: Vec<u64> = {
            let mut state = self.lock();
            state.closing = true;
            let open = state.entries.iter();
            open.filter(|(_, e)| !e.record.status.is_over())
                .map(|(n, _)| *n)
                .collect()
        };
        for n in &running {
            let _ = self.cancel(&id_of(*n));
        }
        let until = Instant::now() + most;
        let mut state = self.lock();
        loop {
            let open: Vec<u64> = (state.entries.iter())
                .filter(|(_, e)| !e.record.status.is_over())
                .map(|(n, _)| *n)
                .collect();
            let left = until.saturating_duration_since(Instant::now());
            if open.is_empty() {
                return true;
            }
            if left.is_zero() {
                for n in open {
                    self.become_status(&mut state, n, TaskStatus::Interrupted);
                }
                return false;
            }
            state = (self.0.changed)
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

/// A record as it is now.
fn seen(entry: &Entry) -> TaskRecord {
    let mut record = entry.record.clone();
    if let (Some(began), false) = (entry.began, record.status.is_over()) {
        record.seconds = began.elapsed().as_secs_f64();
    }
    record
}

/// Says that this program lives, and hears when another one asks for a stop.
fn listen(inner: &Weak<Inner>) {
    loop {
        {
            let Some(inner) = inner.upgrade() else { return };
            let tasks = Tasks(inner);
            let Some(store) = &tasks.0.store else { return };
            store.alive(&tasks.0.program);
            for number in store.asked_to_stop() {
                let ours = tasks.lock().entries.contains_key(&number);
                if ours {
                    let _ = tasks.cancel(&id_of(number));
                    store.heard(number);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

impl std::fmt::Debug for Tasks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tasks")
            .field("program", &self.0.program)
            .field("tasks", &self.lock().entries.len())
            .finish()
    }
}

impl From<TaskFailure> for DataError {
    fn from(f: TaskFailure) -> Self {
        DataError::new(&f.code, f.message)
    }
}
