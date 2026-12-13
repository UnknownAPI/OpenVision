//! Training on another computer (ADR 0070): the same backend contract over
//! a connection, with the files a job needs and those it makes.
//!
//! Both ends speak to this computer only. Whoever wants another one makes a
//! tunnel (`ssh -L 7001:127.0.0.1:7001 server`), which brings the
//! encryption and the proof of who is there that this protocol does not
//! have. A token keeps other programs of the same computer out.
//!
//! Nothing is sent because a job was started. A person allows every
//! transfer beforehand ([`crate::transfer`]), and the files are named by
//! their checksums, so that what is sent is what was allowed.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ov_core::data::DataError;
use ov_core::training::{
    Architecture, ChosenInitialization, ExportJob, ExportedModel, PreparedData, PreparedSample,
    PreparedSet, TrainingBackend, TrainingBackendDescription, TrainingCheck, TrainingEnvironment,
    TrainingEvent, TrainingHost, TrainingJob, TrainingOutcome, contained,
};
use ov_core::{
    Extension, ExtensionId, ExtensionManifest, Image, Registrar, RegistryError, SDK_VERSION,
    Tensor, Version,
};
use ov_data::{Result, decode_image, digest, error, read, read_json};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

/// Name and version of the protocol, said by both ends first.
pub const PROTOCOL: &str = "openvision.remote-training/1";
/// The longest message. Files are sent in pieces beside it.
const MOST_MESSAGE: u32 = 64 << 20;
/// The largest file either end takes.
const MOST_FILE: u64 = 16 << 30;
const MOST_FILES: usize = 1_000_000;
const PIECE: usize = 1 << 20;
/// Somebody who says nothing for so long is gone. The other end says at
/// least every few seconds that it is there.
const SILENCE: Duration = Duration::from_secs(60);
const BEAT: Duration = Duration::from_secs(5);

/// Where a remote backend is, from a file only its owner writes.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoteFile {
    /// `openvision.remote.workstation`.
    pub id: String,
    pub name: String,
    /// `127.0.0.1:7001`, the near end of a tunnel.
    pub address: String,
    /// A file with the token, from the folder of this file.
    pub token_file: String,
    /// What people are told about where their pictures go.
    pub place: String,
}

/// A backend of another computer.
pub struct Remote {
    file: RemoteFile,
    address: SocketAddr,
    token: String,
    known: Mutex<Option<(TrainingEnvironment, Vec<Architecture>)>>,
}

fn io(e: std::io::Error) -> DataError {
    use std::io::ErrorKind as K;
    match e.kind() {
        K::WouldBlock | K::TimedOut => {
            DataError::new("remote-silent", "the other end does not answer any more")
        }
        _ => DataError::new("remote-failed", format!("the connection failed: {e}")),
    }
}

fn near(address: &str) -> Result<SocketAddr> {
    let parsed: SocketAddr = address.parse().map_err(|_| {
        DataError::new(
            "invalid-address",
            format!("`{address}` is not an address like 127.0.0.1:7001"),
        )
    })?;
    if !parsed.ip().is_loopback() {
        return error(
            "remote-not-local",
            format!(
                "`{address}` is another computer: make a tunnel to it, as `ssh -L` does, and name \
                 its near end"
            ),
        );
    }
    Ok(parsed)
}

fn token(file: &Path) -> Result<String> {
    let text = String::from_utf8_lossy(&read(file)?).trim().to_owned();
    if text.len() < 32 {
        return error(
            "invalid-token",
            format!(
                "`{}` has no token of at least 32 characters",
                file.display()
            ),
        );
    }
    Ok(text)
}

/// Compares without telling by the time it takes where they differ.
fn same(a: &str, b: &str) -> bool {
    let (a, b) = (digest(a.as_bytes()), digest(b.as_bytes()));
    a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

/// A file of a job, from the folder it belongs in.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct Sent {
    /// `data`, `weights`, `resume`, `checkpoint`, `source` or `out`.
    part: String,
    path: String,
    sha256: String,
    bytes: u64,
}

pub(crate) fn sound(path: &str) -> bool {
    !path.is_empty()
        && !path.contains([':', '\\'])
        && Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}

/// Messages and files over a connection.
struct Wire {
    reader: BufReader<TcpStream>,
    writer: Arc<Mutex<TcpStream>>,
}

impl Wire {
    fn new(stream: TcpStream) -> Result<Self> {
        stream.set_read_timeout(Some(SILENCE)).map_err(io)?;
        stream.set_write_timeout(Some(SILENCE)).map_err(io)?;
        stream.set_nodelay(true).map_err(io)?;
        let writer = stream.try_clone().map_err(io)?;
        Ok(Self {
            reader: BufReader::new(stream),
            writer: Arc::new(Mutex::new(writer)),
        })
    }

    fn say(&self, message: &Json) -> Result<()> {
        say(&self.writer, message)
    }

    fn hear(&mut self) -> Result<Json> {
        let mut size = [0; 4];
        self.reader.read_exact(&mut size).map_err(io)?;
        let size = u32::from_le_bytes(size);
        if size > MOST_MESSAGE {
            return error("invalid-answer", "a message is longer than allowed");
        }
        let mut bytes = vec![0; size as usize];
        self.reader.read_exact(&mut bytes).map_err(io)?;
        serde_json::from_slice(&bytes)
            .map_err(|_| DataError::new("invalid-answer", "a message is not JSON"))
    }

    fn give(&self, file: &Path, about: &Sent, host: &dyn TrainingHost) -> Result<()> {
        let mut from = std::fs::File::open(file)
            .map_err(|e| DataError::new("io", format!("`{}`: {e}", file.display())))?;
        let mut to = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let mut left = about.bytes;
        let mut piece = vec![0; PIECE];
        while left > 0 {
            if host.cancelled() {
                return error("cancelled", "cancelled while files were sent");
            }
            let n = piece.len().min(left as usize);
            from.read_exact(&mut piece[..n]).map_err(|_| {
                DataError::new("file-changed", format!("`{}` was changed", about.path))
            })?;
            to.write_all(&piece[..n]).map_err(io)?;
            left -= n as u64;
        }
        Ok(())
    }

    /// Reads a file and puts it in its place when it is what was announced.
    fn take(&mut self, file: &Path, about: &Sent) -> Result<()> {
        let problem =
            |e: std::io::Error| DataError::new("io", format!("`{}`: {e}", file.display()));
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent).map_err(problem)?;
        }
        let part = file.with_extension("partial");
        let mut to = std::fs::File::create(&part).map_err(problem)?;
        let copied = std::io::copy(&mut self.reader.by_ref().take(about.bytes), &mut to);
        let copied = copied.map_err(io)?;
        drop(to);
        if copied != about.bytes || digest(&read(&part)?) != about.sha256 {
            let _ = std::fs::remove_file(&part);
            return error(
                "file-changed",
                format!("`{}` did not arrive as it was sent", about.path),
            );
        }
        std::fs::rename(&part, file).map_err(problem)
    }
}

fn say(writer: &Mutex<TcpStream>, message: &Json) -> Result<()> {
    put(
        &mut writer.lock().unwrap_or_else(PoisonError::into_inner),
        message,
    )
}

fn put(writer: &mut TcpStream, message: &Json) -> Result<()> {
    let bytes =
        serde_json::to_vec(message).map_err(|e| DataError::new("internal", e.to_string()))?;
    let size = (bytes.len() as u32).to_le_bytes();
    writer.write_all(&size).map_err(io)?;
    writer.write_all(&bytes).map_err(io)?;
    writer.flush().map_err(io)
}

fn fault(message: &Json) -> DataError {
    let text = |k: &str| message[k].as_str().unwrap_or_default().to_owned();
    let code = match text("code") {
        c if c.is_empty() => "remote-failed".into(),
        c => c,
    };
    DataError::new(&code, text("message"))
}

/// Every file below a folder.
fn files_of(part: &str, folder: &Path) -> Result<Vec<Sent>> {
    fn walk(root: &Path, at: &Path, all: &mut Vec<PathBuf>) -> std::io::Result<()> {
        for entry in std::fs::read_dir(at)? {
            let path = entry?.path();
            if path.is_dir() {
                walk(root, &path, all)?;
            } else if let Ok(inner) = path.strip_prefix(root) {
                all.push(inner.to_path_buf());
            }
        }
        Ok(())
    }
    let mut all = Vec::new();
    walk(folder, folder, &mut all)
        .map_err(|e| DataError::new("io", format!("`{}`: {e}", folder.display())))?;
    all.sort();
    (all.into_iter())
        .map(|path| sent(part, &folder.join(&path), &path.to_string_lossy()))
        .collect()
}

fn sent(part: &str, file: &Path, path: &str) -> Result<Sent> {
    let bytes = read(file)?;
    Ok(Sent {
        part: part.into(),
        path: path.replace('\\', "/"),
        sha256: digest(&bytes),
        bytes: bytes.len() as u64,
    })
}

/// A job with the files it names, and where they are here.
#[derive(Default)]
struct Luggage {
    files: Vec<Sent>,
    places: BTreeMap<(String, String), PathBuf>,
}

impl Luggage {
    fn pack(&mut self, part: &str, named: &mut String) -> Result<()> {
        let path = PathBuf::from(&*named);
        let name =
            (path.file_name()).map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let about = sent(part, &path, &name)?;
        (self.places).insert((part.into(), about.path.clone()), path);
        *named = about.path.clone();
        self.files.push(about);
        Ok(())
    }

    /// Every file of a folder, which the other end finds as a folder again.
    fn pack_folder(&mut self, part: &str, named: &mut String) -> Result<()> {
        let folder = PathBuf::from(&*named);
        for about in files_of(part, &folder)? {
            let place = folder.join(&about.path);
            (self.places).insert((about.part.clone(), about.path.clone()), place);
            self.files.push(about);
        }
        *named = String::new();
        Ok(())
    }

    /// Replaces the paths of a job by names, and lists the files.
    fn job(&mut self, job: &mut TrainingJob) -> Result<()> {
        self.pack_folder("data", &mut job.data)?;
        job.out = String::new();
        if let Some(w) = &mut job.initialization.weights {
            self.pack("weights", &mut w.file)?;
        }
        if let Some(w) = &mut job.resume {
            self.pack("resume", &mut w.file)?;
        }
        Ok(())
    }
}

impl Remote {
    pub fn new(file: RemoteFile, folder: &Path) -> Result<Self> {
        Ok(Self {
            address: near(&file.address)?,
            token: token(&folder.join(&file.token_file))?,
            known: Mutex::default(),
            file,
        })
    }

    pub fn open(file: &Path) -> Result<Self> {
        let about: RemoteFile = read_json(file)?;
        Self::new(about, file.parent().unwrap_or(Path::new(".")))
    }

    fn connect(&self, operation: &str) -> Result<Wire> {
        let stream = TcpStream::connect_timeout(&self.address, Duration::from_secs(5));
        let stream = stream.map_err(|e| {
            DataError::new(
                "remote-unreachable",
                format!(
                    "`{}` does not answer at {}: {e}",
                    self.file.id, self.address
                ),
            )
        })?;
        let mut wire = Wire::new(stream)?;
        wire.say(&json!({"protocol": PROTOCOL, "token": self.token, "op": operation}))?;
        let answer = wire.hear()?;
        if answer["type"] == "failed" {
            return Err(fault(&answer));
        }
        if answer["protocol"] != PROTOCOL {
            return error(
                "unsupported-protocol",
                "the other end speaks another version of the protocol",
            );
        }
        Ok(wire)
    }

    fn look(&self) -> Result<(TrainingEnvironment, Vec<Architecture>)> {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(k) = &*known {
            return Ok(k.clone());
        }
        let answer = self.connect("describe")?.hear()?;
        if answer["type"] == "failed" {
            return Err(fault(&answer));
        }
        let found = (
            part(&answer, "environment")?,
            part(&answer, "architectures")?,
        );
        *known = Some(found.clone());
        Ok(found)
    }

    /// Sends a job with the files that are not there yet, passes on what is
    /// said, and takes the files it made into `out`.
    fn work(
        &self,
        operation: &str,
        job: &Json,
        luggage: &Luggage,
        out: &Path,
        host: &dyn TrainingHost,
    ) -> Result<Json> {
        let mut wire = self.connect(operation)?;
        wire.say(&json!({"job": job, "files": luggage.files}))?;
        let answer = wire.hear()?;
        if answer["type"] == "failed" {
            return Err(fault(&answer));
        }
        let wanted: Vec<usize> = part(&answer, "wanted")?;
        let total: u64 = (wanted.iter())
            .filter_map(|i| luggage.files.get(*i))
            .map(|f| f.bytes)
            .sum();
        let mut done = 0;
        for i in wanted {
            // Only what was announced is ever sent.
            let Some(about) = luggage.files.get(i) else {
                return error("invalid-answer", "a file was asked for that is not there");
            };
            let key = (about.part.clone(), about.path.clone());
            let Some(place) = luggage.places.get(&key) else {
                return error("internal", "a file has no place");
            };
            wire.give(place, about, host)?;
            done += about.bytes;
            host.event(TrainingEvent::Progress {
                stage: "sending".into(),
                epoch: None,
                epochs: None,
                done,
                of: total,
            });
        }
        // Says that somebody is here, and when they want it to stop.
        let over = AtomicBool::new(false);
        let writer = wire.writer.clone();
        let result = std::thread::scope(|scope| {
            let talker = scope.spawn(|| {
                let mut told = false;
                let mut last = std::time::Instant::now();
                while !over.load(Ordering::Relaxed) {
                    if !told && host.cancelled() {
                        told = say(&writer, &json!({"type": "cancel"})).is_ok();
                    }
                    if last.elapsed() > BEAT {
                        last = std::time::Instant::now();
                        if say(&writer, &json!({"type": "here"})).is_err() {
                            break;
                        }
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            });
            // A training brings its checkpoints. What else is in the folder of
            // an experiment is written by this computer only.
            let takes = |path: &str| operation != "train" || path.starts_with("checkpoints/");
            let result = listen(&mut wire, out, &takes, host);
            over.store(true, Ordering::Relaxed);
            let _ = talker.join();
            result
        })?;
        Ok(result)
    }
}

fn part<T: serde::de::DeserializeOwned>(answer: &Json, name: &str) -> Result<T> {
    serde_json::from_value(answer[name].clone())
        .map_err(|e| DataError::new("invalid-answer", format!("`{name}`: {e}")))
}

fn listen(
    wire: &mut Wire,
    out: &Path,
    takes: &dyn Fn(&str) -> bool,
    host: &dyn TrainingHost,
) -> Result<Json> {
    loop {
        let message = wire.hear()?;
        match message["type"].as_str().unwrap_or_default() {
            "here" => {}
            kind @ ("failed" | "done") => {
                // A training that was stopped leaves its checkpoints, too.
                let files: Vec<Sent> = match &message["files"] {
                    Json::Null => Vec::new(),
                    _ => part(&message, "files")?,
                };
                if files.len() > MOST_FILES {
                    return error("invalid-answer", "too many files came back");
                }
                for about in &files {
                    if !sound(&about.path) || !takes(&about.path) || about.bytes > MOST_FILE {
                        return error(
                            "invalid-answer",
                            format!("`{}` is not a file of the result", about.path),
                        );
                    }
                    wire.take(&out.join(&about.path), about)?;
                }
                if kind == "failed" {
                    return Err(fault(&message));
                }
                return Ok(message["result"].clone());
            }
            _ => {
                if let Ok(event) = serde_json::from_value::<TrainingEvent>(message) {
                    host.event(event);
                }
            }
        }
    }
}

fn as_json(value: &impl Serialize) -> Result<Json> {
    serde_json::to_value(value).map_err(|e| DataError::new("internal", e.to_string()))
}

impl TrainingBackend for Remote {
    fn describe(&self) -> TrainingBackendDescription {
        TrainingBackendDescription {
            id: self.file.id.clone(),
            name: self.file.name.clone(),
            version: "1".into(),
            description: format!(
                "Trains on another computer: {}. The prepared pictures of an experiment are sent \
                 there after a person has allowed it.",
                self.file.place
            ),
            licence: "As of the backend there.".into(),
            remote: true,
            resumes: true,
            limitations: vec![
                "The connection itself is not encrypted: it is made through a tunnel.".into(),
                "What the other computer does with the pictures cannot be checked here.".into(),
            ],
        }
    }

    fn environment(&self) -> Result<TrainingEnvironment> {
        // Asked again: a tunnel may be gone.
        *self.known.lock().unwrap_or_else(PoisonError::into_inner) = None;
        Ok(self.look()?.0)
    }

    fn architectures(&self) -> Result<Vec<Architecture>> {
        Ok(self.look()?.1)
    }

    fn check(
        &self,
        job: &TrainingJob,
        _: &dyn PreparedData,
        host: &dyn TrainingHost,
    ) -> Result<TrainingCheck> {
        let (mut job, mut luggage) = (job.clone(), Luggage::default());
        let out = PathBuf::from(&job.out);
        luggage.job(&mut job)?;
        let result = self.work("check", &as_json(&job)?, &luggage, &out, host)?;
        part(&json!({"check": result}), "check")
    }

    fn train(
        &self,
        job: &TrainingJob,
        _: &dyn PreparedData,
        host: &dyn TrainingHost,
    ) -> Result<TrainingOutcome> {
        let (mut job, mut luggage) = (job.clone(), Luggage::default());
        let out = PathBuf::from(&job.out);
        luggage.job(&mut job)?;
        let result = self.work("train", &as_json(&job)?, &luggage, &out, host)?;
        part(&json!({"outcome": result}), "outcome")
    }

    fn export(
        &self,
        job: &ExportJob,
        _: &dyn PreparedData,
        host: &dyn TrainingHost,
    ) -> Result<ExportedModel> {
        let (mut job, mut luggage) = (job.clone(), Luggage::default());
        let out = PathBuf::from(&job.job.out);
        luggage.job(&mut job.job)?;
        luggage.pack("checkpoint", &mut job.checkpoint.file)?;
        if let Some(source) = &mut job.source {
            luggage.pack_folder("source", source)?;
        }
        let result = self.work("export", &as_json(&job)?, &luggage, &out, host)?;
        part(&json!({"model": result}), "model")
    }
}

/// Offers one backend of this computer to whoever has the token.
pub struct Server {
    listener: TcpListener,
    token: String,
    backend: Arc<dyn TrainingBackend>,
    id: String,
    /// What arrived, by its checksum, and the folders of jobs.
    store: PathBuf,
}

/// Prepared data as it arrived.
struct Arrived {
    folder: PathBuf,
    about: PreparedSet,
    preprocessing: ov_ai::preprocess::Preprocessing,
}

impl Arrived {
    fn open(folder: &Path) -> Result<Self> {
        let about: PreparedSet = read_json(&folder.join(ov_core::training::PREPARED_FILE))?;
        Ok(Self {
            preprocessing: crate::prepare::as_prepared(&about)?,
            folder: folder.to_path_buf(),
            about,
        })
    }
}

impl PreparedData for Arrived {
    fn folder(&self) -> &Path {
        &self.folder
    }

    fn about(&self) -> &PreparedSet {
        &self.about
    }

    fn picture(&self, path: &str) -> Result<Image> {
        if !sound(path) {
            return error("file-missing", format!("there is no prepared `{path}`"));
        }
        decode_image(&read(&self.folder.join(path))?, path)
    }

    fn tensor(&self, sample: &PreparedSample) -> Result<Tensor> {
        (self.preprocessing.tensor(&self.picture(&sample.image)?))
            .map_err(|e| DataError::new("preprocessing-failed", e.message))
    }
}

/// What a job says on its way back.
struct Teller<'a> {
    writer: &'a Mutex<TcpStream>,
    stop: &'a AtomicBool,
}

impl TrainingHost for Teller<'_> {
    fn event(&self, event: TrainingEvent) {
        if let Ok(message) = as_json(&event) {
            if say(self.writer, &message).is_err() {
                self.stop.store(true, Ordering::Relaxed);
            }
        }
    }

    fn cancelled(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

impl Server {
    /// `address` is of this computer; port 0 takes a free one.
    pub fn new(
        address: &str,
        token_file: &Path,
        backend: Arc<dyn TrainingBackend>,
        store: &Path,
    ) -> Result<Self> {
        std::fs::create_dir_all(store)
            .map_err(|e| DataError::new("io", format!("`{}`: {e}", store.display())))?;
        let id = contained("?", || Ok(backend.describe()))?.id;
        Ok(Self {
            listener: TcpListener::bind(near(address)?).map_err(io)?,
            token: token(token_file)?,
            backend,
            id,
            store: std::path::absolute(store).unwrap_or_else(|_| store.to_path_buf()),
        })
    }

    pub fn address(&self) -> Result<SocketAddr> {
        self.listener.local_addr().map_err(io)
    }

    /// Answers one after the other until `stop` says so. `told` hears what
    /// was asked and how it went.
    pub fn run(&self, stop: &dyn Fn() -> bool, told: &dyn Fn(&str)) -> Result<()> {
        self.listener.set_nonblocking(true).map_err(io)?;
        while !stop() {
            let stream = match self.listener.accept() {
                Ok((stream, _)) => stream,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                }
                Err(e) => return Err(io(e)),
            };
            stream.set_nonblocking(false).map_err(io)?;
            let done = Wire::new(stream).and_then(|mut wire| {
                let done = self.answer(&mut wire, told);
                if let Err(e) = &done {
                    let failed = json!({"type": "failed", "code": e.code, "message": e.message});
                    let _ = wire.say(&failed);
                }
                done
            });
            match done {
                Ok(()) => told("done"),
                Err(e) => told(&format!("{}: {}", e.code, e.message)),
            }
        }
        Ok(())
    }

    fn answer(&self, wire: &mut Wire, told: &dyn Fn(&str)) -> Result<()> {
        let hello = wire.hear()?;
        if hello["protocol"] != PROTOCOL {
            return error("unsupported-protocol", "this end speaks another protocol");
        }
        if !same(hello["token"].as_str().unwrap_or_default(), &self.token) {
            return error("wrong-token", "the token is not the one of this server");
        }
        wire.say(&json!({"type": "hello", "protocol": PROTOCOL}))?;
        let operation = hello["op"].as_str().unwrap_or_default().to_owned();
        told(&operation);
        match operation.as_str() {
            "describe" => {
                let environment = contained(&self.id, || self.backend.environment())?;
                let architectures = contained(&self.id, || self.backend.architectures())?;
                wire.say(&json!({"environment": environment, "architectures": architectures}))
            }
            "check" | "train" | "export" => self.work(wire, &operation),
            other => error("unknown-operation", format!("`{other}` is not known")),
        }
    }

    fn work(&self, wire: &mut Wire, operation: &str) -> Result<()> {
        let request = wire.hear()?;
        let files: Vec<Sent> = part(&request, "files")?;
        if files.len() > MOST_FILES {
            return error("invalid-answer", "too many files");
        }
        for f in &files {
            let hex = f.sha256.len() == 64 && f.sha256.bytes().all(|b| b.is_ascii_hexdigit());
            let parts = ["data", "weights", "resume", "checkpoint", "source"];
            if !sound(&f.path) || !hex || f.bytes > MOST_FILE || !parts.contains(&f.part.as_str()) {
                return error("invalid-answer", format!("`{}` is not taken", f.path));
            }
        }
        // What is here already is not sent again.
        let held = self.store.join("files");
        let place = |f: &Sent| held.join(&f.sha256[..2]).join(&f.sha256);
        let mut asked = BTreeSet::new();
        let wanted: Vec<usize> = (files.iter().enumerate())
            .filter(|(_, f)| !place(f).is_file() && asked.insert(f.sha256.clone()))
            .map(|(i, _)| i)
            .collect();
        wire.say(&json!({"wanted": wanted}))?;
        for i in wanted {
            wire.take(&place(&files[i]), &files[i])?;
        }
        let folder = JobFolder::new(&self.store)?;
        for f in &files {
            let to = folder.0.join(&f.part).join(&f.path);
            let failed = |e: std::io::Error| DataError::new("io", format!("`{}`: {e}", f.path));
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent).map_err(failed)?;
            }
            // A copy where links are not possible.
            if std::fs::hard_link(place(f), &to).is_err() {
                std::fs::copy(place(f), &to).map_err(failed)?;
            }
        }
        let out = folder.0.join("out");
        std::fs::create_dir_all(&out).map_err(io)?;
        let data = Arrived::open(&folder.0.join("data"))?;
        let stop = AtomicBool::new(false);
        let over = AtomicBool::new(false);
        let writer = wire.writer.clone();
        std::thread::scope(|scope| {
            // Says that the work goes on, and hears when it should not.
            scope.spawn(|| {
                let mut last = std::time::Instant::now();
                while !over.load(Ordering::Relaxed) {
                    if last.elapsed() > BEAT {
                        last = std::time::Instant::now();
                        if say(&writer, &json!({"type": "here"})).is_err() {
                            stop.store(true, Ordering::Relaxed);
                        }
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            });
            let ears = scope.spawn(|| {
                // Whoever goes away does not want it any more.
                while let Ok(message) = wire.hear() {
                    if message["type"] == "cancel" {
                        stop.store(true, Ordering::Relaxed);
                    } else if message["type"] == "bye" {
                        return;
                    }
                }
                stop.store(true, Ordering::Relaxed);
            });
            let host = Teller {
                writer: &writer,
                stop: &stop,
            };
            let result = self.carry_out(operation, &request["job"], &folder.0, &data, &host);
            let files = files_of("out", &out);
            let sent = files.and_then(|files| {
                let mut answer = match &result {
                    Ok(result) => json!({"type": "done", "result": result}),
                    Err(e) => json!({"type": "failed", "code": e.code, "message": e.message}),
                };
                answer["files"] = as_json(&files)?;
                // Nothing may be said between the files.
                let mut stream = writer.lock().unwrap_or_else(PoisonError::into_inner);
                put(&mut stream, &answer)?;
                for f in &files {
                    give(&mut stream, &out.join(&f.path), f)?;
                }
                Ok(())
            });
            let sent = result.map(|_| ()).and(sent);
            over.store(true, Ordering::Relaxed);
            let stream = writer.lock().unwrap_or_else(PoisonError::into_inner);
            let _ = stream.shutdown(std::net::Shutdown::Write);
            drop(stream);
            let _ = ears.join();
            sent
        })
    }

    fn carry_out(
        &self,
        operation: &str,
        job: &Json,
        folder: &Path,
        data: &Arrived,
        host: &dyn TrainingHost,
    ) -> Result<Json> {
        let text = |p: PathBuf| p.to_string_lossy().into_owned();
        let settle = |job: &mut TrainingJob| -> Result<()> {
            job.data = text(folder.join("data"));
            job.out = text(folder.join("out"));
            let ChosenInitialization { weights, .. } = &mut job.initialization;
            for (part, file) in [("weights", weights), ("resume", &mut job.resume)] {
                if let Some(w) = file {
                    w.file = named(folder, part, &w.file)?;
                }
            }
            Ok(())
        };
        if operation == "export" {
            let mut job: ExportJob = part(&json!({"job": job}), "job")?;
            settle(&mut job.job)?;
            job.checkpoint.file = named(folder, "checkpoint", &job.checkpoint.file)?;
            if let Some(source) = &mut job.source {
                *source = text(folder.join("source"));
            }
            return as_json(&contained(&self.id, || {
                self.backend.export(&job, data, host)
            })?);
        }
        let mut job: TrainingJob = part(&json!({"job": job}), "job")?;
        settle(&mut job)?;
        if operation == "check" {
            return as_json(&contained(&self.id, || {
                self.backend.check(&job, data, host)
            })?);
        }
        as_json(&contained(&self.id, || {
            self.backend.train(&job, data, host)
        })?)
    }
}

fn give(writer: &mut TcpStream, file: &Path, about: &Sent) -> Result<()> {
    let bytes = read(file)?;
    if bytes.len() as u64 != about.bytes {
        return error("file-changed", format!("`{}` was changed", about.path));
    }
    writer.write_all(&bytes).map_err(io)
}

fn named(folder: &Path, part: &str, name: &str) -> Result<String> {
    let path = folder.join(part).join(name);
    if !sound(name) || !path.is_file() {
        return error("file-missing", format!("`{name}` was not sent"));
    }
    Ok(path.to_string_lossy().into_owned())
}

/// The folder of one job, gone with it.
struct JobFolder(PathBuf);

impl JobFolder {
    fn new(store: &Path) -> Result<Self> {
        let mut n = 0;
        loop {
            n += 1;
            let path = store.join(format!("job-{}-{n}", std::process::id()));
            match std::fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(DataError::new("io", e.to_string())),
            }
        }
    }
}

impl Drop for JobFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The remote backends of this installation: the files named by
/// `OV_TRAINING_REMOTES`. Nothing is connected to find them.
pub fn remotes() -> Vec<Remote> {
    let mut found = BTreeMap::new();
    let named = std::env::var_os("OV_TRAINING_REMOTES");
    for file in named.iter().flat_map(std::env::split_paths) {
        if file.as_os_str().is_empty() {
            continue;
        }
        match Remote::open(&file) {
            Ok(r) => {
                found.entry(r.file.id.clone()).or_insert(r);
            }
            Err(e) => eprintln!("remote training `{}`: {e}", file.display()),
        }
    }
    found.into_values().collect()
}

/// Registers a remote backend, the way any extension registers one.
pub struct RemoteExtension(Arc<Remote>);

impl RemoteExtension {
    pub fn new(remote: Arc<Remote>) -> Self {
        Self(remote)
    }
}

impl Extension for RemoteExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::new(self.0.file.id.as_str())
                .unwrap_or_else(|_| ExtensionId::from_static("openvision.remote")),
            name: self.0.file.name.clone(),
            version: Version::new(0, 1, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: format!("Training on another computer: {}.", self.0.file.place),
        }
    }

    fn register(&self, registrar: &mut Registrar) -> std::result::Result<(), RegistryError> {
        registrar.register_training_backend(self.0.clone());
        Ok(())
    }
}
