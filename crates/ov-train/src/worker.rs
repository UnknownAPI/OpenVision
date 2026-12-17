//! Training in another process (ADR 0070): a manifest says how a worker is
//! started, and lines of JSON on its standard input and output what is asked
//! and answered (docs/training-worker.md).
//!
//! A worker is started for every job and ends with it. It gets a named
//! environment and nothing else of this program's; it is not a sandbox: it
//! can read and write what the user can.

use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use ov_core::data::DataError;
use ov_core::training::{
    Architecture, ExportJob, ExportedModel, PreparedData, TrainingBackend,
    TrainingBackendDescription, TrainingCheck, TrainingEnvironment, TrainingEvent, TrainingHost,
    TrainingJob, TrainingOutcome,
};
use ov_core::{
    Extension, ExtensionId, ExtensionManifest, Registrar, RegistryError, SDK_VERSION, Version,
};
use ov_data::{Result, error, read_json};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

pub const MANIFEST_FILE: &str = "openvision-worker.json";
const MANIFEST_FORMAT: &str = "openvision.training-worker";
pub const PROTOCOL: u32 = 1;
/// The longest line either side writes.
const MAX_LINE: u64 = 1 << 20;
/// Of the standard error output, for the message about a worker that died.
const KEPT_LINES: usize = 40;
/// How long a worker may take to say hello: a first start reads its whole
/// environment from the disk.
const HELLO: Duration = Duration::from_secs(120);
/// How long it may take to end after it was told to.
const GRACE: Duration = Duration::from_secs(30);
const TICK: Duration = Duration::from_millis(100);

/// One way to install what a worker needs.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "training/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setup {
    pub id: String,
    pub title: String,
    /// Run in the folder of the worker.
    pub command: Vec<String>,
    /// What has to be there before.
    pub needs: String,
    /// Where files are downloaded from.
    pub sources: Vec<String>,
    /// About how much is downloaded and stays on the disk.
    pub download_mb: u32,
    pub disk_mb: u32,
}

/// The file `openvision-worker.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub format: String,
    pub format_version: u32,
    pub protocol: u32,
    /// Of the backend, and of the extension it comes as.
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub licence: String,
    pub remote: bool,
    pub resumes: bool,
    #[serde(default)]
    pub limitations: Vec<String>,
    pub command: Commands,
    /// Environment variables a worker gets from this program's, besides
    /// those a program cannot start without.
    #[serde(default)]
    pub environment: Vec<String>,
    /// The file that lists its architectures, so that they can be looked at
    /// before its environment is installed.
    pub architectures: String,
    #[serde(default)]
    pub setup: Vec<Setup>,
}

/// The program and its arguments, from the folder of the manifest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Commands {
    pub windows: Vec<String>,
    pub unix: Vec<String>,
}

#[derive(Deserialize)]
struct Architectures {
    architectures: Vec<Architecture>,
}

/// A worker as a training backend.
pub struct Worker {
    folder: PathBuf,
    manifest: Manifest,
    architectures: Vec<Architecture>,
    environment: Mutex<Option<TrainingEnvironment>>,
}

impl Worker {
    pub fn open(manifest: &Path) -> Result<Self> {
        let folder = manifest.parent().unwrap_or(Path::new(".")).to_path_buf();
        let manifest: Manifest = read_json(manifest)?;
        if manifest.format != MANIFEST_FORMAT || manifest.format_version != 1 {
            return error(
                "unsupported-worker",
                format!("not a `{MANIFEST_FORMAT}` file of version 1"),
            );
        }
        if manifest.protocol != PROTOCOL {
            return error(
                "unsupported-protocol",
                format!(
                    "`{}` speaks version {} of the protocol, OpenVision version {PROTOCOL}",
                    manifest.id, manifest.protocol
                ),
            );
        }
        let Architectures { architectures } = read_json(&folder.join(&manifest.architectures))?;
        Ok(Self {
            folder,
            manifest,
            architectures,
            environment: Mutex::new(None),
        })
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Looks at the environment again the next time it is asked for.
    pub fn changed(&self) {
        *self.kept() = None;
    }

    fn kept(&self) -> std::sync::MutexGuard<'_, Option<TrainingEnvironment>> {
        (self.environment.lock()).unwrap_or_else(PoisonError::into_inner)
    }

    fn missing(&self) -> DataError {
        let how = match self.manifest.setup.first() {
            Some(s) => format!(
                "`ov train setup {}` installs it into `{}` ({}, {} MB to download)",
                self.manifest.id,
                self.folder.display(),
                s.title.to_lowercase(),
                s.download_mb
            ),
            None => format!("see `{}`", self.folder.display()),
        };
        DataError::new(
            "environment-missing",
            format!(
                "the environment of `{}` is not installed: {how}",
                self.manifest.id
            ),
        )
    }

    fn start(&self) -> Result<Process> {
        let command = if cfg!(windows) {
            &self.manifest.command.windows
        } else {
            &self.manifest.command.unix
        };
        let Some((program, arguments)) = command.split_first() else {
            return error("unsupported-worker", "the manifest names no program");
        };
        let program = self.folder.join(program);
        if !program.is_file() {
            return Err(self.missing());
        }
        Process::start(
            &self.manifest.id,
            &program,
            arguments,
            &self.folder,
            &self.manifest.environment,
        )
    }

    /// One request to a process of its own.
    fn ask<T: DeserializeOwned>(
        &self,
        kind: &str,
        job: Option<Json>,
        host: &dyn TrainingHost,
    ) -> Result<T> {
        let mut process = self.start()?;
        process.hello(host)?;
        let mut request = json!({"type": kind, "id": 1});
        if let Some(job) = job {
            request["job"] = job;
        }
        let answer = process.ask(&request, host, None)?;
        process.end();
        serde_json::from_value(answer).map_err(|e| {
            DataError::new(
                "invalid-answer",
                format!(
                    "the answer of `{}` to `{kind}` is not readable: {e}",
                    self.manifest.id
                ),
            )
        })
    }
}

fn as_json(job: &impl Serialize) -> Result<Option<Json>> {
    let job = serde_json::to_value(job);
    job.map(Some)
        .map_err(|e| DataError::new("internal", e.to_string()))
}

/// Nobody listens and nobody cancels.
struct Alone;

impl TrainingHost for Alone {
    fn event(&self, _: TrainingEvent) {}
    fn cancelled(&self) -> bool {
        false
    }
}

impl TrainingBackend for Worker {
    fn describe(&self) -> TrainingBackendDescription {
        let m = &self.manifest;
        TrainingBackendDescription {
            id: m.id.clone(),
            name: m.name.clone(),
            version: m.version.clone(),
            description: m.description.clone(),
            licence: m.licence.clone(),
            remote: m.remote,
            resumes: m.resumes,
            limitations: m.limitations.clone(),
        }
    }

    fn environment(&self) -> Result<TrainingEnvironment> {
        let mut kept = self.kept();
        if let Some(e) = &*kept {
            return Ok(e.clone());
        }
        let found: TrainingEnvironment = self.ask("environment", None, &Alone)?;
        *kept = Some(found.clone());
        Ok(found)
    }

    fn architectures(&self) -> Result<Vec<Architecture>> {
        Ok(self.architectures.clone())
    }

    fn check(
        &self,
        job: &TrainingJob,
        _: &dyn PreparedData,
        host: &dyn TrainingHost,
    ) -> Result<TrainingCheck> {
        self.ask("check", as_json(job)?, host)
    }

    fn train(
        &self,
        job: &TrainingJob,
        _: &dyn PreparedData,
        host: &dyn TrainingHost,
    ) -> Result<TrainingOutcome> {
        self.ask("train", as_json(job)?, host)
    }

    fn export(
        &self,
        job: &ExportJob,
        _: &dyn PreparedData,
        host: &dyn TrainingHost,
    ) -> Result<ExportedModel> {
        self.ask("export", as_json(job)?, host)
    }
}

/// What a program cannot start without, or finds its temporary files with.
const ALWAYS: [&str; 14] = [
    "PATH",
    "PATHEXT",
    "SYSTEMROOT",
    "SYSTEMDRIVE",
    "WINDIR",
    "COMSPEC",
    "TEMP",
    "TMP",
    "TMPDIR",
    "HOME",
    "USERPROFILE",
    "LANG",
    "NUMBER_OF_PROCESSORS",
    "PROCESSOR_ARCHITECTURE",
];

enum Line {
    Text(String),
    TooLong,
}

struct Process {
    id: String,
    child: Child,
    requests: Option<ChildStdin>,
    lines: Receiver<Line>,
    /// The last lines of its standard error output.
    errors: Arc<Mutex<VecDeque<String>>>,
    cancelled: bool,
}

impl Process {
    fn start(
        id: &str,
        program: &Path,
        arguments: &[String],
        folder: &Path,
        variables: &[String],
    ) -> Result<Self> {
        let named = |name: &str| {
            let same = |v: &str| v.eq_ignore_ascii_case(name);
            ALWAYS.iter().any(|v| same(v)) || variables.iter().any(|v| same(v))
        };
        let mut command = Command::new(program);
        command
            .args(arguments)
            .current_dir(folder)
            .env_clear()
            .envs(std::env::vars_os().filter(|(name, _)| name.to_str().is_some_and(named)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // No console window beside the desktop application.
            command.creation_flags(0x0800_0000);
        }
        let failed = |e: std::io::Error| {
            DataError::new("worker-failed", format!("`{id}` cannot be started: {e}"))
        };
        let mut child = command.spawn().map_err(failed)?;
        let (Some(requests), Some(output), Some(problems)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return error("internal", "the worker has no pipes");
        };
        // Bounded: a worker that talks faster than anybody listens waits.
        let (send, lines) = sync_channel(256);
        std::thread::spawn(move || {
            let mut reader = BufReader::new(output);
            while let Some(line) = bounded(&mut reader) {
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        let errors = Arc::new(Mutex::new(VecDeque::new()));
        let kept = errors.clone();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(problems);
            while let Some(line) = bounded(&mut reader) {
                let Line::Text(line) = line else { continue };
                let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
                if kept.len() == KEPT_LINES {
                    kept.pop_front();
                }
                kept.push_back(line.chars().take(500).collect());
            }
        });
        Ok(Self {
            id: id.into(),
            child,
            requests: Some(requests),
            lines,
            errors,
            cancelled: false,
        })
    }

    fn hello(&mut self, host: &dyn TrainingHost) -> Result<()> {
        let hello = json!({"type": "hello", "id": 0, "protocol": PROTOCOL});
        let answer = self.ask(&hello, host, Some(HELLO))?;
        if answer["protocol"] != PROTOCOL {
            return error(
                "unsupported-protocol",
                format!("`{}` speaks another version of the protocol", self.id),
            );
        }
        Ok(())
    }

    fn write(&mut self, message: &Json) -> std::io::Result<()> {
        let Some(requests) = &mut self.requests else {
            return Ok(());
        };
        requests.write_all(format!("{message}\n").as_bytes())?;
        requests.flush()
    }

    /// Asks and waits for the answer; what is said in between goes to the
    /// host.
    fn ask(
        &mut self,
        request: &Json,
        host: &dyn TrainingHost,
        within: Option<Duration>,
    ) -> Result<Json> {
        if self.write(request).is_err() {
            return Err(self.died());
        }
        let begun = Instant::now();
        let mut told: Option<Instant> = None;
        loop {
            if told.is_none() && host.cancelled() {
                told = Some(Instant::now());
                self.cancelled = true;
                // A worker that does not listen is ended below.
                let _ = self.write(&json!({"type": "cancel"}));
            }
            if told.is_some_and(|t| t.elapsed() > GRACE) {
                self.kill();
                return error("cancelled", "cancelled; the worker had to be ended");
            }
            if within.is_some_and(|w| begun.elapsed() > w) {
                self.kill();
                return error(
                    "worker-failed",
                    format!("`{}` does not answer{}", self.id, self.said()),
                );
            }
            let line = match self.lines.recv_timeout(TICK) {
                Ok(Line::Text(line)) => line,
                Ok(Line::TooLong) => {
                    self.kill();
                    return error(
                        "invalid-answer",
                        format!("`{}` wrote a line of more than {MAX_LINE} bytes", self.id),
                    );
                }
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return Err(self.died()),
            };
            let Ok(message) = serde_json::from_str::<Json>(&line) else {
                self.kill();
                return error(
                    "invalid-answer",
                    format!("`{}` wrote something that is not JSON", self.id),
                );
            };
            match message["type"].as_str().unwrap_or_default() {
                "done" if message["id"] == request["id"] => return Ok(message["result"].clone()),
                "cancelled" => return error("cancelled", "cancelled"),
                "failed" => {
                    let text = |k: &str| message["error"][k].as_str().unwrap_or_default();
                    let code = match text("code") {
                        "" => "worker-error",
                        code => code,
                    };
                    return error(code, text("message"));
                }
                _ => host.event(serde_json::from_value(message).unwrap_or_else(|e| {
                    let shown: String = line.chars().take(200).collect();
                    TrainingEvent::Log {
                        level: "warning".into(),
                        text: format!("an event that is not known: {e}: {shown}"),
                    }
                })),
            }
        }
    }

    /// What it said last, for a message.
    fn said(&self) -> String {
        let kept = self.errors.lock().unwrap_or_else(PoisonError::into_inner);
        let last: Vec<&str> = kept.iter().rev().take(6).map(String::as_str).collect();
        if last.is_empty() {
            return String::new();
        }
        let last: Vec<&str> = last.into_iter().rev().collect();
        format!(": {}", last.join(" | "))
    }

    fn died(&mut self) -> DataError {
        let ended = self.wait(Duration::from_secs(5));
        let how = match ended {
            Some(status) => format!("ended with {status}"),
            None => {
                self.kill();
                "closed its output".into()
            }
        };
        // Its last words come through another thread.
        std::thread::sleep(Duration::from_millis(50));
        DataError::new(
            if self.cancelled {
                "cancelled"
            } else {
                "worker-ended"
            },
            format!(
                "`{}` {how} in the middle of its work{}",
                self.id,
                self.said()
            ),
        )
    }

    fn wait(&mut self, at_most: Duration) -> Option<std::process::ExitStatus> {
        let begun = Instant::now();
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => return Some(status),
                Ok(None) if begun.elapsed() < at_most => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                _ => return None,
            }
        }
    }

    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    /// A worker ends when nobody can ask it anything any more.
    fn end(&mut self) {
        self.requests = None;
        if self.wait(Duration::from_secs(10)).is_none() {
            self.kill();
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.requests = None;
        if self.wait(Duration::from_millis(500)).is_none() {
            self.kill();
        }
    }
}

/// A line without its end; `None` at the end. A line that is too long is
/// read to its end and not kept.
fn bounded(reader: &mut impl BufRead) -> Option<Line> {
    let mut bytes = Vec::new();
    let n = reader
        .by_ref()
        .take(MAX_LINE)
        .read_until(b'\n', &mut bytes)
        .ok()?;
    if n == 0 {
        return None;
    }
    if n as u64 == MAX_LINE && bytes.last() != Some(&b'\n') {
        loop {
            let mut rest = Vec::new();
            let n = reader
                .by_ref()
                .take(MAX_LINE)
                .read_until(b'\n', &mut rest)
                .ok()?;
            if n == 0 || rest.last() == Some(&b'\n') {
                return Some(Line::TooLong);
            }
        }
    }
    let text = String::from_utf8_lossy(&bytes);
    Some(Line::Text(text.trim_end().to_owned()))
}

/// The workers of this installation: those named by `OV_TRAINING_WORKERS`
/// (folders or manifests, separated as in `PATH`), and those in a folder
/// `training` beside the program or above it. Never of the current folder,
/// a dataset or a workflow: opening a file must not bring a program with it.
pub fn workers() -> Vec<Worker> {
    let mut found = BTreeMap::new();
    for manifest in manifests() {
        match Worker::open(&manifest) {
            Ok(w) => {
                found.entry(w.manifest.id.clone()).or_insert(w);
            }
            Err(e) => eprintln!("training worker `{}`: {e}", manifest.display()),
        }
    }
    found.into_values().collect()
}

fn manifests() -> Vec<PathBuf> {
    let mut all = Vec::new();
    for path in std::env::var_os("OV_TRAINING_WORKERS")
        .iter()
        .flat_map(std::env::split_paths)
        .filter(|p| !p.as_os_str().is_empty())
    {
        if path.is_dir() {
            all.push(path.join(MANIFEST_FILE));
        } else {
            all.push(path);
        }
    }
    let program = std::env::current_exe().ok();
    let program = program.as_deref().and_then(Path::parent);
    for folder in program.into_iter().flat_map(Path::ancestors).take(6) {
        let Ok(entries) = std::fs::read_dir(folder.join("training")) else {
            continue;
        };
        let mut here: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path().join(MANIFEST_FILE))
            .filter(|p| p.is_file())
            .collect();
        here.sort();
        all.extend(here);
    }
    all
}

/// Registers one worker, the way any extension registers a backend.
pub struct WorkerExtension(Arc<Worker>);

impl WorkerExtension {
    pub fn new(worker: Arc<Worker>) -> Self {
        Self(worker)
    }
}

impl Extension for WorkerExtension {
    fn manifest(&self) -> ExtensionManifest {
        let m = &self.0.manifest;
        ExtensionManifest {
            id: ExtensionId::new(m.id.as_str())
                .unwrap_or_else(|_| ExtensionId::from_static("openvision.worker")),
            name: m.name.clone(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: m.licence.clone(),
            description: m.description.clone(),
        }
    }

    fn register(&self, registrar: &mut Registrar) -> std::result::Result<(), RegistryError> {
        registrar.register_training_backend(self.0.clone());
        Ok(())
    }
}
