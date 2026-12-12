//! A dataset on disk: its draft, its frozen versions, its history.
//!
//! ```text
//! dataset.ovset.json      identity and storage
//! objects/ab/<sha256>.*   images, sample shards, manifests: never changed
//! versions/v0001.json     frozen versions, each naming its manifest
//! draft/base.json         what the draft began from
//! draft/journal.jsonl     every change since, appended
//! history/v0001.jsonl     the journal that led to a version
//! cache/                  thumbnails and index; can be deleted
//! ```
//!
//! A change is written to the journal before it is visible. A line that a
//! crash cut short is not a change.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use ov_core::Registry;
use ov_core::data::{AnnotationId, DataError, ObjectStore, Sample, SampleId};
use serde::{Deserialize, Serialize};

use crate::files::{
    FolderStore, Result, WriteLock, digest, error, io, json, now, parse, pretty, read, read_json,
    replace, unique,
};
use crate::manifest::{
    Author, Entry, EntryKind, Header, MAIN_FILE, MainFile, Manifest, Partition, STORE_FORMAT,
    STORE_FORMAT_VERSION, StorageChoice, VersionRecord,
};
use crate::snapshot::{Reader, Snapshot, Watch, number};

/// Changes that can be undone.
pub const UNDO_LIMIT: usize = 500;
/// How long a change waits for another program to finish writing.
const PATIENCE: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BaseFile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    manifest: String,
}

type Overlay = BTreeMap<u64, Option<Arc<Sample>>>;

/// What was there before a change: `None` for a sample the draft had not
/// changed yet, whatever the base says about it.
struct Step {
    summary: String,
    header: Arc<Header>,
    samples: Vec<(u64, Option<Option<Arc<Sample>>>)>,
    count: u64,
}

/// A change that was carried out.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Applied {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub revision: u64,
    pub summary: String,
    /// Samples added, changed or removed.
    pub samples: Vec<SampleId>,
    /// Annotations made, in the order they were asked for.
    pub annotations: Vec<AnnotationId>,
}

/// A change of a sample as the history tells it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export_to = "data/"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SampleChange {
    pub at: String,
    pub by: Author,
    pub kind: EntryKind,
    pub summary: String,
    /// The version the change went into; `None` while it is a draft.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub version: Option<String>,
    /// The sample afterwards; `None`: removed.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sample: Option<Sample>,
}

/// What [`Dataset::create`] needs to know.
#[derive(Clone, Debug, Default)]
pub struct NewDataset {
    pub name: String,
    pub description: String,
    pub license: String,
    /// An object store an extension registered, instead of the folder.
    pub storage: Option<StorageChoice>,
}

/// Numbers of samples and annotations stay below this, also imported ones.
const MAX_NUMBER: u64 = 1 << 40;

/// A change being made: nothing of it exists until it is committed.
pub(crate) struct Transaction {
    pub(crate) draft: Snapshot,
    pub(crate) header: Header,
    pub(crate) samples: BTreeMap<u64, Option<Sample>>,
    pub(crate) annotations: Vec<AnnotationId>,
    /// Numbers an import brought with it.
    claimed: BTreeSet<u64>,
    pub(crate) at: String,
    pub(crate) by: Author,
}

impl Transaction {
    /// A sample for changing. Its revision is raised once per transaction.
    pub(crate) fn sample(&mut self, id: &SampleId) -> Result<&mut Sample> {
        use std::collections::btree_map::Entry;
        let n = number(id)?;
        let gone = || DataError::new("unknown-sample", format!("there is no sample `{id}`"));
        match self.samples.entry(n) {
            Entry::Occupied(e) => e.into_mut().as_mut().ok_or_else(gone),
            Entry::Vacant(e) => {
                let mut sample = (*self.draft.get(id)?).clone();
                sample.revision += 1;
                e.insert(Some(sample)).as_mut().ok_or_else(gone)
            }
        }
    }

    /// A sample as it is in the middle of the transaction.
    pub(crate) fn look(&self, id: &SampleId) -> Result<Sample> {
        match self.samples.get(&number(id)?) {
            Some(Some(s)) => Ok(s.clone()),
            Some(None) => error("unknown-sample", format!("`{id}` was removed")),
            None => Ok((*self.draft.get(id)?).clone()),
        }
    }

    pub(crate) fn add(&mut self, mut sample: Sample) -> SampleId {
        let n = self.header.next_sample;
        self.header.next_sample += 1;
        sample.id = SampleId::numbered(n);
        sample.revision = 1;
        sample.added = self.at.clone();
        let id = sample.id.clone();
        self.samples.insert(n, Some(sample));
        id
    }

    /// Adds a sample that brings its identity.
    pub(crate) fn put(&mut self, id: SampleId, mut sample: Sample) -> SampleId {
        match id.number() {
            Some(n) if n < MAX_NUMBER && !self.samples.contains_key(&n) => {
                let id = SampleId::numbered(n);
                sample.id = id.clone();
                sample.revision = 1;
                sample.added.clone_from(&self.at);
                self.header.next_sample = self.header.next_sample.max(n + 1);
                self.samples.insert(n, Some(sample));
                id
            }
            _ => self.add(sample),
        }
    }

    /// Whether an annotation can keep the number it brings.
    pub(crate) fn claim_annotation(&mut self, n: u64) -> bool {
        if n == 0 || n >= MAX_NUMBER || !self.claimed.insert(n) {
            return false;
        }
        self.header.next_annotation = self.header.next_annotation.max(n + 1);
        true
    }

    pub(crate) fn remove(&mut self, id: &SampleId) -> Result<()> {
        self.look(id)?;
        self.samples.insert(number(id)?, None);
        Ok(())
    }

    pub(crate) fn annotation_id(&mut self) -> AnnotationId {
        let id = AnnotationId::numbered(self.header.next_annotation);
        self.header.next_annotation += 1;
        self.annotations.push(id.clone());
        id
    }
}

/// An open dataset. Reading goes through [`Dataset::draft`] and
/// [`Dataset::version`]; every change through [`Dataset::apply`] and the
/// operations built on it.
pub struct Dataset {
    root: PathBuf,
    main: MainFile,
    reader: Arc<Reader>,
    registry: Arc<Registry>,
    versions: Vec<VersionRecord>,
    base: BaseFile,
    draft: Snapshot,
    /// Bytes of the journal this state includes.
    journal: u64,
    revision: u64,
    undo: VecDeque<Step>,
    redo: Vec<Step>,
    /// What opening found and repaired.
    pub notices: Vec<String>,
}

impl std::fmt::Debug for Dataset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Dataset({} at {})", self.main.id, self.root.display())
    }
}

/// The folder of a dataset, given its folder or its main file.
pub fn folder_of(path: &Path) -> PathBuf {
    if path.file_name().is_some_and(|n| n == MAIN_FILE) {
        match path.parent() {
            Some(p) if p.as_os_str().is_empty() => PathBuf::from("."),
            Some(p) => p.to_path_buf(),
            None => path.to_path_buf(),
        }
    } else {
        path.to_path_buf()
    }
}

/// Whether there is a dataset at `path` (its folder or main file).
pub fn is_dataset(path: &Path) -> bool {
    folder_of(path).join(MAIN_FILE).is_file()
}

/// Locks and recorded uses of partitions are not undone with a change:
/// taking them back is a decision of its own.
fn keep_governance(now: &Header, restored: &mut Header) {
    for partition in &now.partitions {
        match restored
            .partitions
            .iter_mut()
            .find(|p| p.id == partition.id)
        {
            Some(p) => {
                p.locked = partition.locked;
                p.locks.clone_from(&partition.locks);
                p.uses.clone_from(&partition.uses);
            }
            None if partition.locked || !partition.uses.is_empty() => {
                restored.partitions.push(partition.clone());
            }
            None => {}
        }
    }
}

fn open_objects(
    root: &Path,
    storage: Option<&StorageChoice>,
    registry: &Registry,
) -> Result<Arc<dyn ObjectStore>> {
    match storage {
        None => Ok(Arc::new(FolderStore::new(root.join("objects")))),
        Some(choice) => registry
            .data()
            .find("storage", &choice.id)?
            .open_storage(root, &choice.parameters),
    }
}

impl Dataset {
    /// Makes a dataset in a folder that has none.
    pub fn create(path: &Path, new: NewDataset, registry: Arc<Registry>) -> Result<Self> {
        let root = folder_of(path);
        if new.name.trim().is_empty() {
            return error("invalid-name", "a dataset needs a name");
        }
        std::fs::create_dir_all(&root).map_err(io(&root, "create"))?;
        let used = std::fs::read_dir(&root)
            .map_err(io(&root, "read"))?
            .next()
            .is_some();
        if used {
            return error(
                "folder-not-empty",
                format!(
                    "a dataset is created in an empty folder; `{}` is not",
                    root.display()
                ),
            );
        }
        let created = now();
        let seed = format!(
            "{created} {} {} {} {}",
            std::process::id(),
            unique(),
            root.display(),
            new.name
        );
        let main = MainFile {
            format: STORE_FORMAT.into(),
            format_version: STORE_FORMAT_VERSION,
            id: format!("ds-{}", &digest(seed.as_bytes())[..20]),
            created,
            branched_from: None,
            storage: new.storage,
        };
        let objects = open_objects(&root, main.storage.as_ref(), &registry)?;
        let manifest = Manifest {
            header: Header {
                name: new.name,
                description: new.description,
                license: new.license,
                partitions: Partition::usual(),
                next_sample: 1,
                next_annotation: 1,
                ..Header::default()
            },
            shards: Vec::new(),
        };
        let bytes = json(&manifest)?;
        let sha256 = digest(&bytes);
        objects.write(&sha256, "json", &bytes)?;
        replace(
            &root.join("draft").join("base.json"),
            &pretty(&BaseFile {
                version: None,
                manifest: sha256,
            })?,
        )?;
        replace(&root.join("draft").join("journal.jsonl"), b"")?;
        // Last: a folder without it is no dataset.
        replace(&root.join(MAIN_FILE), &pretty(&main)?)?;
        Self::open(&root, registry)
    }

    pub fn open(path: &Path, registry: Arc<Registry>) -> Result<Self> {
        let root = folder_of(path);
        let file = root.join(MAIN_FILE);
        if !file.is_file() {
            return error(
                "dataset-not-found",
                format!(
                    "`{}` is not a dataset: it has no {MAIN_FILE}",
                    root.display()
                ),
            );
        }
        let bytes = read(&file)?;
        let value: serde_json::Value = parse(&bytes, MAIN_FILE)?;
        let version = value["format_version"].as_u64().unwrap_or(0);
        if value["format"] != STORE_FORMAT {
            return error("invalid-file", format!("{MAIN_FILE} is not a dataset"));
        }
        if version != u64::from(STORE_FORMAT_VERSION) {
            return error(
                "unsupported-format-version",
                format!(
                    "the dataset has format version {version}; this program reads version \
                     {STORE_FORMAT_VERSION}"
                ),
            );
        }
        let main: MainFile = parse(&bytes, MAIN_FILE)?;
        let objects = open_objects(&root, main.storage.as_ref(), &registry)?;
        let reader = Arc::new(Reader::new(root.clone(), objects));
        let mut dataset = Self {
            draft: Snapshot::of(reader.clone(), Manifest::default(), None),
            root,
            main,
            reader,
            registry,
            versions: Vec::new(),
            base: BaseFile::default(),
            journal: 0,
            revision: 0,
            undo: VecDeque::new(),
            redo: Vec::new(),
            notices: Vec::new(),
        };
        dataset.load()?;
        Ok(dataset)
    }

    fn base_file(&self) -> PathBuf {
        self.root.join("draft").join("base.json")
    }

    fn journal_file(&self) -> PathBuf {
        self.root.join("draft").join("journal.jsonl")
    }

    /// Reads versions, base and journal anew.
    fn load(&mut self) -> Result<()> {
        self.notices.clear();
        self.versions.clear();
        let folder = self.root.join("versions");
        if folder.is_dir() {
            let mut files: Vec<PathBuf> = std::fs::read_dir(&folder)
                .map_err(io(&folder, "read"))?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|e| e == "json"))
                .collect();
            files.sort();
            for file in files {
                self.versions.push(read_json(&file)?);
            }
        }
        self.base = read_json(&self.base_file())?;
        let manifest = self.reader.manifest(&self.base.manifest)?;
        self.draft = Snapshot::of(self.reader.clone(), manifest, None);
        self.undo.clear();
        self.redo.clear();
        self.journal = 0;
        self.revision = 0;
        let journal = match std::fs::read(self.journal_file()) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(io(&self.journal_file(), "read")(e)),
        };
        for line in journal.split_inclusive(|b| *b == b'\n') {
            let Some(text) = line.strip_suffix(b"\n") else {
                self.notices.push(
                    "the last change was not completely written and is not part of the draft"
                        .into(),
                );
                break;
            };
            let entry: Entry = parse(text, "draft/journal.jsonl")?;
            self.enter(entry)?;
            self.journal += line.len() as u64;
        }
        Ok(())
    }

    /// Makes the state after `entry` the current one.
    fn enter(&mut self, entry: Entry) -> Result<()> {
        self.revision += 1;
        match entry.kind {
            EntryKind::Undo | EntryKind::Redo => {
                let undo = entry.kind == EntryKind::Undo;
                let step = if undo {
                    self.undo.pop_back()
                } else {
                    self.redo.pop()
                };
                let Some(step) = step else {
                    return error(
                        "invalid-file",
                        "the journal undoes a change it does not have",
                    );
                };
                let back = self.swap(step);
                if undo {
                    self.redo.push(back);
                } else {
                    self.undo.push_back(back);
                }
            }
            EntryKind::Change => {
                let before_count = self.draft.count;
                let mut before = Vec::new();
                let mut header = match entry.header {
                    Some(h) => *h,
                    None => self.draft.header().clone(),
                };
                header.next_sample = entry.next_sample;
                header.next_annotation = entry.next_annotation;
                let puts = entry
                    .samples
                    .into_iter()
                    .map(|s| Ok((number(&s.id)?, Some(Arc::new(s)))));
                let gone = entry.removed.iter().map(|id| Ok((number(id)?, None)));
                let changes = puts.chain(gone).collect::<Result<Vec<_>>>()?;
                // New samples are known by their number; only others can
                // be in the base.
                let known = self.draft.header().next_sample;
                for (n, change) in changes {
                    let existed = n < known && self.draft.find(n)?.is_some();
                    let exists = change.is_some();
                    let overlay = Arc::make_mut(&mut self.draft.overlay);
                    before.push((n, overlay.insert(n, change)));
                    self.draft.count =
                        (self.draft.count + u64::from(exists)).saturating_sub(u64::from(existed));
                }
                let header = std::mem::replace(&mut self.draft.header, Arc::new(header));
                self.undo.push_back(Step {
                    summary: entry.summary,
                    header,
                    samples: before,
                    count: before_count,
                });
                if self.undo.len() > UNDO_LIMIT {
                    self.undo.pop_front();
                }
                self.redo.clear();
            }
        }
        Ok(())
    }

    /// Puts back what `step` holds and returns what that replaced. The
    /// numbers for new samples and annotations do not go back: an
    /// identifier is never given twice.
    fn swap(&mut self, step: Step) -> Step {
        let mut header = (*step.header).clone();
        header.next_sample = self.draft.header.next_sample;
        header.next_annotation = self.draft.header.next_annotation;
        keep_governance(&self.draft.header, &mut header);
        let overlay: &mut Overlay = Arc::make_mut(&mut self.draft.overlay);
        let samples = step
            .samples
            .into_iter()
            .rev()
            .map(|(n, before)| {
                let now = match before {
                    Some(change) => overlay.insert(n, change),
                    None => overlay.remove(&n),
                };
                (n, now)
            })
            .collect();
        Step {
            summary: step.summary,
            header: std::mem::replace(&mut self.draft.header, Arc::new(header)),
            samples,
            count: std::mem::replace(&mut self.draft.count, step.count),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The dataset's identity.
    pub fn id(&self) -> &str {
        &self.main.id
    }

    pub fn main(&self) -> &MainFile {
        &self.main
    }

    pub fn registry(&self) -> &Arc<Registry> {
        &self.registry
    }

    pub fn versions(&self) -> &[VersionRecord] {
        &self.versions
    }

    /// The version the draft began from.
    pub fn base_version(&self) -> Option<&str> {
        self.base.version.as_deref()
    }

    /// Raised by every change of the draft, undo included; starts again
    /// after a freeze.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Whether the draft differs from the version it began from.
    pub fn changed(&self) -> bool {
        self.base.version.is_none() || self.journal > 0
    }

    /// What undo and redo would take back or repeat.
    pub fn undoable(&self) -> (Option<&str>, Option<&str>) {
        (
            self.undo.back().map(|s| s.summary.as_str()),
            self.redo.last().map(|s| s.summary.as_str()),
        )
    }

    /// The draft as it is now; it stays so while the dataset changes.
    pub fn draft(&self) -> Snapshot {
        self.draft.clone()
    }

    pub fn record(&self, version: &str) -> Result<&VersionRecord> {
        self.versions
            .iter()
            .find(|v| v.id == version)
            .ok_or_else(|| {
                DataError::new(
                    "unknown-version",
                    format!("the dataset has no version `{version}`"),
                )
            })
    }

    /// A frozen version.
    pub fn version(&self, version: &str) -> Result<Snapshot> {
        let record = self.record(version)?;
        let manifest = self.reader.manifest(&record.manifest)?;
        Ok(Snapshot::of(
            self.reader.clone(),
            manifest,
            Some(version.to_owned()),
        ))
    }

    /// `draft`, `latest` or a version's name.
    pub fn snapshot(&self, version: Option<&str>) -> Result<Snapshot> {
        match version {
            None | Some("draft") => Ok(self.draft()),
            Some("latest") => match self.versions.last() {
                Some(v) => self.version(&v.id),
                None => error("no-version", "the dataset has no frozen version yet"),
            },
            Some(v) => self.version(v),
        }
    }

    /// Whether another program changed the dataset since it was read.
    pub fn outdated(&self) -> Result<bool> {
        let base: BaseFile = read_json(&self.base_file())?;
        let length = std::fs::metadata(self.journal_file()).map_or(0, |m| m.len());
        Ok(base != self.base || length < self.journal || {
            // A line cut short is no change of somebody else's.
            length > self.journal && self.notices.is_empty()
        })
    }

    /// Reads the dataset anew when another program changed it.
    pub fn refresh(&mut self) -> Result<bool> {
        let outdated = self.outdated()?;
        if outdated {
            self.load()?;
        }
        Ok(outdated)
    }

    pub(crate) fn begin(&self, by: &Author) -> Transaction {
        Transaction {
            header: self.draft.header().clone(),
            draft: self.draft(),
            samples: BTreeMap::new(),
            annotations: Vec::new(),
            claimed: BTreeSet::new(),
            at: now(),
            by: by.clone(),
        }
    }

    pub(crate) fn expect(&self, revision: Option<u64>) -> Result<()> {
        match revision {
            Some(r) if r != self.revision => error(
                "revision-conflict",
                format!(
                    "the draft is at revision {}, not {r}: look at it again",
                    self.revision
                ),
            ),
            _ => Ok(()),
        }
    }

    fn locked(&self) -> Result<WriteLock> {
        WriteLock::take(self.root.join("draft").join("lock"), PATIENCE)
    }

    fn unchanged_outside(&mut self) -> Result<()> {
        if self.refresh()? {
            return error(
                "externally-changed",
                "another program changed the dataset; it was read again and your change was \
                 not made",
            );
        }
        Ok(())
    }

    fn append(&mut self, entry: &Entry) -> Result<()> {
        let mut line = json(entry)?;
        line.push(b'\n');
        let path = self.journal_file();
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(io(&path, "open"))?;
        // Drops what a crash left of an unfinished line.
        file.set_len(self.journal).map_err(io(&path, "write"))?;
        use std::io::Seek;
        file.seek(std::io::SeekFrom::Start(self.journal))
            .map_err(io(&path, "write"))?;
        file.write_all(&line).map_err(io(&path, "write"))?;
        file.sync_data().map_err(io(&path, "write"))?;
        self.journal += line.len() as u64;
        self.notices.clear();
        Ok(())
    }

    /// Writes a transaction down and makes it the draft, all of it or
    /// nothing. One that changes nothing is not written.
    pub(crate) fn commit(&mut self, tx: Transaction, summary: String) -> Result<Applied> {
        let _lock = self.locked()?;
        self.unchanged_outside()?;
        let old = self.draft.header();
        let same_header = {
            let mut header = tx.header.clone();
            header.next_sample = old.next_sample;
            header.next_annotation = old.next_annotation;
            &header == old
        };
        let mut samples = Vec::new();
        let mut removed = Vec::new();
        let mut touched = Vec::new();
        for (n, change) in tx.samples {
            let id = SampleId::numbered(n);
            let before = if n < old.next_sample {
                self.draft.find(n)?
            } else {
                None
            };
            match (before, change) {
                (None, None) => continue,
                (Some(before), Some(after)) => {
                    let mut same = after.clone();
                    same.revision = before.revision;
                    if same == *before {
                        continue;
                    }
                    samples.push(after);
                }
                (None, Some(after)) => samples.push(after),
                (Some(_), None) => removed.push(id.clone()),
            }
            touched.push(id);
        }
        if same_header && touched.is_empty() {
            return Ok(Applied {
                revision: self.revision,
                summary: "nothing changed".into(),
                ..Applied::default()
            });
        }
        let entry = Entry {
            kind: EntryKind::Change,
            at: tx.at,
            by: tx.by,
            summary: summary.clone(),
            next_sample: tx.header.next_sample,
            next_annotation: tx.header.next_annotation,
            header: (!same_header).then(|| Box::new(tx.header)),
            samples,
            removed,
        };
        self.append(&entry)?;
        self.enter(entry)?;
        Ok(Applied {
            revision: self.revision,
            summary,
            samples: touched,
            annotations: tx.annotations,
        })
    }

    fn step(&mut self, kind: EntryKind, by: &Author) -> Result<Applied> {
        let _lock = self.locked()?;
        self.unchanged_outside()?;
        let undo = kind == EntryKind::Undo;
        let step = if undo {
            self.undo.back()
        } else {
            self.redo.last()
        };
        let Some(step) = step else {
            let what = if undo { "undo" } else { "redo" };
            return error(
                &format!("nothing-to-{what}"),
                format!("there is nothing to {what}"),
            );
        };
        if by.agent {
            return error(
                "person-required",
                "undo and redo belong to the person editing; make a new change instead",
            );
        }
        let mut touched = Vec::new();
        for (n, before) in &step.samples {
            let target = match before {
                Some(change) => change.clone(),
                None => self.draft.base(*n)?,
            };
            crate::edit::guard(
                self.draft.find(*n)?.as_deref(),
                target.as_deref(),
                &self.draft.header.partitions,
                by,
            )?;
            touched.push(SampleId::numbered(*n));
        }
        let summary = format!("{}: {}", if undo { "undo" } else { "redo" }, step.summary);
        let entry = Entry {
            kind,
            at: now(),
            by: by.clone(),
            summary: summary.clone(),
            next_sample: self.draft.header.next_sample,
            next_annotation: self.draft.header.next_annotation,
            ..Entry::default()
        };
        self.append(&entry)?;
        self.enter(entry)?;
        Ok(Applied {
            revision: self.revision,
            summary,
            samples: touched,
            annotations: Vec::new(),
        })
    }

    pub fn undo(&mut self, by: &Author) -> Result<Applied> {
        self.step(EntryKind::Undo, by)
    }

    pub fn redo(&mut self, by: &Author) -> Result<Applied> {
        self.step(EntryKind::Redo, by)
    }

    /// Makes the draft an immutable version and begins a new draft from
    /// it. Samples that did not change are stored once for all versions.
    pub(crate) fn seal(
        &mut self,
        message: &str,
        by: &Author,
        watch: &Watch<'_>,
    ) -> Result<VersionRecord> {
        if message.trim().is_empty() {
            return error("invalid-name", "say what the version is");
        }
        let _lock = self.locked()?;
        self.unchanged_outside()?;
        if !self.changed() {
            return error(
                "nothing-to-freeze",
                "the draft is the version it began from; nothing changed",
            );
        }
        let (mut annotations, mut linked) = (0u64, 0u64);
        self.draft.for_each_row(watch, |row| {
            annotations += row.annotations.len() as u64;
            linked += u64::from(row.linked);
            Ok(())
        })?;
        let shards = self.draft.write_shards(watch)?;
        let manifest = Manifest {
            header: self.draft.header().clone(),
            shards,
        };
        let bytes = json(&manifest)?;
        let sha256 = digest(&bytes);
        self.reader.objects().write(&sha256, "json", &bytes)?;
        let id = format!("v{:04}", self.versions.len() + 1);
        let record = VersionRecord {
            id: id.clone(),
            dataset: self.main.id.clone(),
            created: now(),
            author: by.name.clone(),
            message: message.trim().to_owned(),
            parent: self.base.version.clone(),
            manifest: sha256.clone(),
            samples: self.draft.len(),
            annotations,
            linked,
        };
        let path = self.root.join("versions").join(format!("{id}.json"));
        if path.exists() {
            return error(
                "externally-changed",
                format!("version `{id}` exists already"),
            );
        }
        replace(&path, &pretty(&record)?)?;
        let base = BaseFile {
            version: Some(id.clone()),
            manifest: sha256,
        };
        replace(&self.base_file(), &pretty(&base)?)?;
        // A crash before this leaves changes the version has already; they
        // say what is there, so reading them again changes nothing.
        let history = self.root.join("history").join(format!("{id}.jsonl"));
        if let Some(folder) = history.parent() {
            std::fs::create_dir_all(folder).map_err(io(folder, "create"))?;
        }
        std::fs::rename(self.journal_file(), &history).map_err(io(&history, "write"))?;
        replace(&self.journal_file(), b"")?;
        self.load()?;
        Ok(record)
    }

    /// Begins the draft again from a version. Changes that were not frozen
    /// are lost, so this is refused unless `discard` says so.
    pub fn restart_from(&mut self, version: &str, discard: bool, by: &Author) -> Result<()> {
        if by.agent {
            return error("person-required", "only a person discards a draft");
        }
        let _lock = self.locked()?;
        self.unchanged_outside()?;
        let record = self.record(version)?.clone();
        if self.changed() && !discard {
            return error(
                "draft-changed",
                "the draft has changes that no version has; freeze it, or discard them \
                 explicitly",
            );
        }
        // Identifiers given in the abandoned draft are not given again.
        let (next_sample, next_annotation) = (
            self.draft.header.next_sample,
            self.draft.header.next_annotation,
        );
        let old = std::fs::read(self.journal_file()).unwrap_or_default();
        if !old.is_empty() {
            let kept = self
                .root
                .join("history")
                .join(format!("discarded-{}.jsonl", now().replace(':', "")));
            replace(&kept, &old)?;
        }
        replace(&self.journal_file(), b"")?;
        replace(
            &self.base_file(),
            &pretty(&BaseFile {
                version: Some(record.id),
                manifest: record.manifest,
            })?,
        )?;
        self.load()?;
        let header = self.draft.header();
        if next_sample > header.next_sample || next_annotation > header.next_annotation {
            let entry = Entry {
                at: now(),
                by: by.clone(),
                summary: format!("began again from {version}"),
                next_sample: next_sample.max(header.next_sample),
                next_annotation: next_annotation.max(header.next_annotation),
                ..Entry::default()
            };
            self.append(&entry)?;
            self.enter(entry)?;
            self.undo.clear();
        }
        Ok(())
    }

    /// Makes a version the beginning of another dataset, with an identity
    /// of its own that says where it comes from.
    pub fn branch(&self, version: &str, target: &Path, name: &str) -> Result<Dataset> {
        let record = self.record(version)?.clone();
        let manifest = self.reader.manifest(&record.manifest)?;
        let new = Dataset::create(
            target,
            NewDataset {
                name: name.to_owned(),
                ..NewDataset::default()
            },
            self.registry.clone(),
        )?;
        let objects = new.reader.objects().clone();
        let share = |sha256: &str, extension: &str| -> Result<()> {
            if objects.contains(sha256, extension) {
                return Ok(());
            }
            // The same bytes on the same disk are stored once.
            if new.main.storage.is_none() {
                let to = FolderStore::new(new.root.join("objects")).place(sha256, extension)?;
                if let (Ok(from), Some(folder)) =
                    (self.reader.objects().file(sha256, extension), to.parent())
                {
                    std::fs::create_dir_all(folder).map_err(io(folder, "create"))?;
                    if std::fs::hard_link(&from, &to).is_ok() {
                        return Ok(());
                    }
                }
            }
            objects.write(
                sha256,
                extension,
                &self.reader.objects().read(sha256, extension)?,
            )
        };
        let mut relinked = false;
        let snapshot = Snapshot::of(self.reader.clone(), manifest.clone(), None);
        crate::snapshot::unwatched(|watch| {
            snapshot.for_each(watch, |sample| {
                for image in &sample.images {
                    match &image.storage {
                        ov_core::data::ImageStorage::Managed => {
                            share(&image.sha256, &image.extension)?;
                        }
                        ov_core::data::ImageStorage::Linked { path } => {
                            relinked |= !Path::new(path).is_absolute();
                        }
                    }
                }
                sample
                    .resources
                    .iter()
                    .try_for_each(|r| share(&r.sha256, &r.extension))
            })
        })?;
        for shard in &manifest.shards {
            share(&shard.sha256, "json")?;
        }
        share(&record.manifest, "json")?;
        let mut header = manifest.header.clone();
        header.name = name.to_owned();
        let begin = Manifest {
            header,
            shards: manifest.shards,
        };
        let bytes = json(&begin)?;
        let sha256 = digest(&bytes);
        objects.write(&sha256, "json", &bytes)?;
        replace(
            &new.base_file(),
            &pretty(&BaseFile {
                version: None,
                manifest: sha256,
            })?,
        )?;
        let mut main = new.main.clone();
        main.branched_from = Some(record.link(&self.draft.header.name));
        replace(&new.root.join(MAIN_FILE), &pretty(&main)?)?;
        let mut branch = Dataset::open(&new.root, self.registry.clone())?;
        if relinked {
            branch.relink(&self.root)?;
        }
        Ok(branch)
    }

    /// Linked paths relative to `from` made absolute.
    fn relink(&mut self, from: &Path) -> Result<()> {
        let from = std::path::absolute(from).map_err(io(from, "resolve"))?;
        let mut tx = self.begin(&Author::person(""));
        let mut moved = Vec::new();
        crate::snapshot::unwatched(|watch| {
            self.draft.for_each(watch, |sample| {
                if sample.images.iter().any(|i| {
                    matches!(&i.storage, ov_core::data::ImageStorage::Linked { path }
                        if !Path::new(path).is_absolute())
                }) {
                    moved.push(sample.id.clone());
                }
                Ok(())
            })
        })?;
        for id in moved {
            for image in &mut tx.sample(&id)?.images {
                if let ov_core::data::ImageStorage::Linked { path } = &mut image.storage {
                    *path = from.join(&*path).to_string_lossy().replace('\\', "/");
                }
            }
        }
        self.commit(tx, "linked images found from the new folder".into())
            .map(|_| ())
    }

    /// Every recorded change of a sample, oldest first.
    pub fn history(&self, id: &SampleId) -> Result<Vec<SampleChange>> {
        let mut changes = Vec::new();
        let mut files: Vec<(PathBuf, Option<String>)> = self
            .versions
            .iter()
            .map(|v| {
                (
                    self.root.join("history").join(format!("{}.jsonl", v.id)),
                    Some(v.id.clone()),
                )
            })
            .collect();
        files.push((self.journal_file(), None));
        let mark = format!("\"{id}\"");
        for (file, version) in files {
            // A history can be deleted to save space; what it told is gone.
            let Ok(bytes) = std::fs::read(&file) else {
                continue;
            };
            for line in bytes
                .split(|b| *b == b'\n')
                .filter(|l| std::str::from_utf8(l).is_ok_and(|l| l.contains(&mark)))
            {
                let entry: Entry = parse(line, &file.display().to_string())?;
                let removed = entry.removed.contains(id);
                let sample = entry.samples.into_iter().find(|s| &s.id == id);
                if removed || sample.is_some() {
                    changes.push(SampleChange {
                        at: entry.at,
                        by: entry.by,
                        kind: entry.kind,
                        summary: entry.summary,
                        version: version.clone(),
                        sample,
                    });
                }
            }
        }
        Ok(changes)
    }
}
