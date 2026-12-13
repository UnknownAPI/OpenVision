//! Results that need not be computed again (ADR 0075).
//!
//! A step is known by a key made of what it *is* (node type, the extension
//! and its version, resolved types, for a structured operation everything in
//! its subgraphs), the keys of what it is *given*, and how much diagnostic
//! output was asked for. Two steps with one key compute the same values, so
//! what one left here the other may use.
//!
//! What is never kept: the result of a node that keeps state, has effects, or
//! depends on something it does not name. Files are no part of a key. A node
//! names every file it reads to its context; they are written down with the
//! result and compared before it is used again.
//!
//! A cache belongs to whoever runs workflows (an editing session, an
//! optimisation study), not to a run. It holds at most a number of bytes; what
//! was used longest ago goes first. Every step says whether its result was
//! taken from here, and if not, why ([`CacheOutcome`]).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use ov_core::{Capabilities, ContentKey, KeyBuilder, MemoryReport, PortId, Value};
use serde::Serialize;

use crate::execute::NestedRun;

/// Why a step was run, or that it was not.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum CacheOutcome {
    /// Its result was here: the step did not run.
    Reused,
    /// Nothing it is given changes while the loop around it runs: it ran in
    /// the first iteration and not again. This needs no cache.
    Invariant,
    /// Nothing was computed at this place before.
    First,
    /// What these inputs receive is not what it was.
    InputChanged { ports: Vec<PortId> },
    /// The step itself is another one: its type, a setting that is not an
    /// input, the subgraph it runs, an extension's version.
    StepChanged,
    /// A file it read is not what it was.
    FileChanged { file: PathBuf },
    /// It was here and had to make room.
    Forgotten,
    /// Its result is not kept.
    NotKept { reason: NotKept },
}

/// Why the result of a step is not kept.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NotKept {
    /// It has effects: they have to happen.
    Effects,
    /// It keeps state between runs.
    State,
    /// It depends on something it does not name.
    NotDeterministic,
    /// Something it was given cannot be recognised: a value of an extension
    /// from outside the run.
    UnknownInput,
    /// Computing it again costs less than looking it up.
    Cheap,
    /// It is larger than half of the cache.
    TooLarge,
    /// A file it read was written while it ran, or a moment before.
    FileInMotion,
}

impl NotKept {
    /// Why no result of a node with these capabilities is kept; `None`: it may
    /// be.
    pub(crate) fn by_nature(capabilities: Capabilities) -> Option<Self> {
        if capabilities.side_effects {
            Some(NotKept::Effects)
        } else if capabilities.stateful {
            Some(NotKept::State)
        } else if !capabilities.deterministic && !capabilities.reads_files {
            Some(NotKept::NotDeterministic)
        } else {
            None
        }
    }
}

/// What a file was when it was read.
#[derive(Clone, Debug, PartialEq, Eq)]
struct FileStamp {
    length: u64,
    modified: Option<SystemTime>,
    created: Option<SystemTime>,
    /// Which file it is, and when the system last noted a change of it. A
    /// program can put back when a file was modified, but not this.
    #[cfg(unix)]
    noted: (u64, u64, i64, i64),
}

impl FileStamp {
    /// When something last happened to the file.
    fn times(&self) -> impl Iterator<Item = SystemTime> {
        #[cfg(unix)]
        let noted = u64::try_from(self.noted.2)
            .ok()
            .and_then(|seconds| SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(seconds)));
        #[cfg(not(unix))]
        let noted = None;
        [self.modified, self.created, noted].into_iter().flatten()
    }
}

fn stamp(path: &Path) -> Option<FileStamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some(FileStamp {
        length: meta.len(),
        modified: meta.modified().ok(),
        created: meta.created().ok(),
        #[cfg(unix)]
        noted: {
            use std::os::unix::fs::MetadataExt;
            (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
        },
    })
}

/// File systems tell times in steps of up to two seconds: a file changed
/// within this time of being read may look unchanged.
const MOTION: Duration = Duration::from_secs(2);

/// The files a step read, as they are now.
#[derive(Clone, Debug, Default)]
pub(crate) struct Files {
    stamps: Vec<(PathBuf, Option<FileStamp>)>,
    /// None of them was written while the step ran or a moment before.
    quiet: bool,
}

impl Files {
    /// `began` is when the step that named them started.
    pub fn take(files: impl IntoIterator<Item = PathBuf>, began: SystemTime) -> Self {
        let stamps: Vec<_> = files
            .into_iter()
            .map(|file| {
                let now = stamp(&file);
                (file, now)
            })
            .collect();
        let quiet = stamps.iter().all(|(_, now)| {
            now.as_ref()
                .is_some_and(|now| now.times().all(|time| time + MOTION < began))
        });
        Self { stamps, quiet }
    }

    pub fn paths(&self) -> impl Iterator<Item = &PathBuf> {
        self.stamps.iter().map(|(path, _)| path)
    }

    /// The key the outputs of a step are known by: that of the step when it
    /// read no file, else one that also says what the files were. Files that
    /// may have changed unnoticed give a key that never comes again.
    pub fn key(&self, step: &ContentKey) -> ContentKey {
        static NEVER_AGAIN: AtomicU64 = AtomicU64::new(0);
        if self.stamps.is_empty() {
            return *step;
        }
        let mut builder = KeyBuilder::new("files");
        builder.key(step);
        if !self.quiet {
            builder.number(NEVER_AGAIN.fetch_add(1, Ordering::Relaxed));
        }
        for (path, stamp) in &self.stamps {
            builder
                .text(&path.to_string_lossy())
                .text(&format!("{stamp:?}"));
        }
        builder.finish()
    }
}

/// Results cheaper than this are not kept.
pub(crate) const CHEAP: Duration = Duration::from_micros(50);

/// What a step left.
#[derive(Clone, Debug)]
pub(crate) struct Kept {
    pub outputs: Vec<(PortId, Value)>,
    pub nested: Vec<NestedRun>,
    pub nested_omitted: u64,
    pub omitted_diagnostics: Vec<PortId>,
    /// What it cost to compute.
    pub cost: Duration,
}

struct Entry {
    kept: Kept,
    files: Files,
    /// The memory it holds: address and size of every block.
    blocks: Vec<(usize, u64)>,
    used: u64,
}

/// What was computed last at one place of one workflow.
#[derive(Clone)]
struct Place {
    key: Option<ContentKey>,
    step: ContentKey,
    inputs: Vec<(PortId, Option<ContentKey>)>,
}

#[derive(Default)]
struct State {
    entries: HashMap<ContentKey, Entry>,
    /// Entries by when they were used last.
    by_use: BTreeMap<u64, ContentKey>,
    clock: u64,
    /// How many entries hold a block, and its size.
    held: HashMap<usize, (u32, u64)>,
    bytes: u64,
    places: HashMap<String, Place>,
    statistics: CacheStatistics,
}

/// What a cache did so far.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct CacheStatistics {
    /// Steps whose result was taken from the cache.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub reused: u64,
    /// Steps that could have been taken and had to run.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub missed: u64,
    /// Results that had to make room.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub evicted: u64,
    /// Results dropped because a file changed.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub invalidated: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub entries: u64,
    /// Memory the entries hold, every shared buffer once.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub limit_bytes: u64,
    /// Time the reused results took to compute when they were.
    #[serde(rename = "saved_ns")]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub saved_ns: u64,
}

/// A bounded store of step results, shared by the runs it is given to
/// ([`crate::RunOptions::cache`]).
pub struct Cache {
    state: Mutex<State>,
    limit: u64,
}

impl std::fmt::Debug for Cache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cache")
            .field("statistics", &self.statistics())
            .finish()
    }
}

/// The most places whose last key is remembered, to say why a step ran.
const MAX_PLACES: usize = 20_000;

/// A question the cache had no answer to: why not, and under which key the
/// answer is to be kept.
pub(crate) struct Ticket {
    pub key: Option<ContentKey>,
    outcome: CacheOutcome,
}

impl Cache {
    /// A cache that holds at most `limit` bytes of results.
    pub fn new(limit: u64) -> Self {
        Self {
            state: Mutex::default(),
            limit,
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn statistics(&self) -> CacheStatistics {
        let state = self.lock();
        CacheStatistics {
            entries: state.entries.len() as u64,
            bytes: state.bytes,
            limit_bytes: self.limit,
            ..state.statistics
        }
    }

    /// Forgets every result. The statistics go on.
    pub fn clear(&self) {
        let mut state = self.lock();
        state.entries.clear();
        state.by_use.clear();
        state.held.clear();
        state.places.clear();
        state.bytes = 0;
    }

    /// Looks for the result of a step. `place` names where in the workflow it
    /// is; `key` is absent when something it was given cannot be recognised.
    pub(crate) fn look_up(
        &self,
        place: &str,
        step: ContentKey,
        inputs: Vec<(PortId, Option<ContentKey>)>,
        key: Result<ContentKey, NotKept>,
    ) -> Result<(Kept, Files), Ticket> {
        // Looking at files needs no lock.
        let files = match &key {
            Ok(key) => self
                .lock()
                .entries
                .get(key)
                .map(|entry| entry.files.clone()),
            Err(_) => None,
        };
        let changed = files.and_then(|files| {
            files
                .stamps
                .into_iter()
                .find(|(path, was)| was.is_none() || stamp(path) != *was)
                .map(|(path, _)| path)
        });
        let mut state = self.lock();
        let earlier = state.places.get(place).cloned();
        if state.places.len() >= MAX_PLACES && earlier.is_none() {
            state.places.clear();
        }
        let now = Place {
            key: key.ok(),
            step,
            inputs,
        };
        let outcome = match (&key, changed) {
            (Err(reason), _) => CacheOutcome::NotKept { reason: *reason },
            (Ok(key), Some(file)) => {
                state.remove(key);
                state.statistics.invalidated += 1;
                state.statistics.missed += 1;
                CacheOutcome::FileChanged { file }
            }
            (Ok(key), None) => {
                state.clock += 1;
                let clock = state.clock;
                if let Some(entry) = state.entries.get_mut(key) {
                    let before = std::mem::replace(&mut entry.used, clock);
                    let kept = entry.kept.clone();
                    let files = entry.files.clone();
                    state.by_use.remove(&before);
                    state.by_use.insert(clock, *key);
                    state.statistics.reused += 1;
                    state.statistics.saved_ns = (state.statistics.saved_ns)
                        .saturating_add(crate::execute::nanos(kept.cost));
                    state.places.insert(place.to_owned(), now);
                    return Ok((kept, files));
                }
                state.statistics.missed += 1;
                why(earlier.as_ref(), &now)
            }
        };
        state.places.insert(place.to_owned(), now);
        Err(Ticket {
            key: key.ok(),
            outcome,
        })
    }

    /// Keeps what a step computed, if it is worth it and fits. Returns why it
    /// ran.
    pub(crate) fn keep(
        &self,
        ticket: Ticket,
        kept: impl FnOnce() -> Kept,
        cost: Duration,
        files: Files,
    ) -> CacheOutcome {
        let Some(key) = ticket.key else {
            return ticket.outcome;
        };
        let first =
            ticket.outcome == CacheOutcome::First || ticket.outcome == CacheOutcome::Forgotten;
        let not = |reason| {
            if first {
                CacheOutcome::NotKept { reason }
            } else {
                ticket.outcome.clone()
            }
        };
        if cost < CHEAP {
            return not(NotKept::Cheap);
        }
        if !files.stamps.is_empty() && !files.quiet {
            return not(NotKept::FileInMotion);
        }
        let kept = kept();
        let mut memory = MemoryReport::new();
        for (_, value) in &kept.outputs {
            memory.add(value);
        }
        for run in &kept.nested {
            count_nested(run, &mut memory);
        }
        let blocks: Vec<(usize, u64)> = memory.blocks().collect();
        let size: u64 = blocks.iter().map(|(_, bytes)| bytes).sum();
        if size > self.limit / 2 {
            return not(NotKept::TooLarge);
        }
        let mut state = self.lock();
        state.remove(&key);
        state.clock += 1;
        let used = state.clock;
        for (address, bytes) in &blocks {
            let held = state.held.entry(*address).or_insert((0, *bytes));
            held.0 += 1;
            if held.0 == 1 {
                state.bytes += bytes;
            }
        }
        state.entries.insert(
            key,
            Entry {
                kept,
                files,
                blocks,
                used,
            },
        );
        state.by_use.insert(used, key);
        while state.bytes > self.limit {
            let Some((_, oldest)) = state.by_use.first_key_value() else {
                break;
            };
            let oldest = *oldest;
            state.remove(&oldest);
            state.statistics.evicted += 1;
        }
        ticket.outcome
    }
}

impl State {
    fn remove(&mut self, key: &ContentKey) {
        let Some(entry) = self.entries.remove(key) else {
            return;
        };
        self.by_use.remove(&entry.used);
        for (address, bytes) in entry.blocks {
            if let Some(held) = self.held.get_mut(&address) {
                held.0 -= 1;
                if held.0 == 0 {
                    self.held.remove(&address);
                    self.bytes -= bytes;
                }
            }
        }
    }
}

fn count_nested(run: &NestedRun, memory: &mut MemoryReport) {
    for node in &run.nodes {
        for (_, value) in &node.values {
            memory.add(value);
        }
        for inner in &node.nested {
            count_nested(inner, memory);
        }
    }
}

fn why(earlier: Option<&Place>, now: &Place) -> CacheOutcome {
    let Some(earlier) = earlier else {
        return CacheOutcome::First;
    };
    if earlier.key == now.key {
        return CacheOutcome::Forgotten;
    }
    let ports: Vec<PortId> = now
        .inputs
        .iter()
        .filter(|(port, key)| {
            !earlier
                .inputs
                .iter()
                .any(|(other, before)| other == port && before == key)
        })
        .map(|(port, _)| port.clone())
        .collect();
    if ports.is_empty() || earlier.step != now.step {
        CacheOutcome::StepChanged
    } else {
        CacheOutcome::InputChanged { ports }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ov_core::{Image, KeyBuilder, PixelFormat};

    fn key(text: &str) -> ContentKey {
        KeyBuilder::new(text).finish()
    }
    fn image(bytes: u32) -> Value {
        Value::Image(
            Image::from_vec(bytes, 1, PixelFormat::Gray8, vec![0; bytes as usize]).unwrap(),
        )
    }
    const COST: Duration = Duration::from_millis(1);

    fn ask(cache: &Cache, place: &str, input: &str) -> Result<(Kept, Files), Ticket> {
        let port = PortId::from_static("in");
        cache.look_up(
            place,
            key("step"),
            vec![(port, Some(key(input)))],
            Ok(key(input)),
        )
    }
    fn put(cache: &Cache, ticket: Ticket, value: Value) -> CacheOutcome {
        let kept = Kept {
            outputs: vec![(PortId::from_static("out"), value)],
            nested: Vec::new(),
            nested_omitted: 0,
            omitted_diagnostics: Vec::new(),
            cost: COST,
        };
        cache.keep(ticket, || kept, COST, Files::default())
    }

    #[test]
    fn it_holds_no_more_than_its_limit_and_drops_what_was_used_longest_ago() {
        let cache = Cache::new(2500);
        for name in ["a", "b"] {
            let Err(ticket) = ask(&cache, name, name) else {
                panic!("nothing was kept yet");
            };
            assert_eq!(put(&cache, ticket, image(1000)), CacheOutcome::First);
        }
        assert!(ask(&cache, "a", "a").is_ok());
        let Err(ticket) = ask(&cache, "c", "c") else {
            panic!("nothing was kept yet");
        };
        put(&cache, ticket, image(1000));
        let statistics = cache.statistics();
        assert_eq!((statistics.entries, statistics.bytes), (2, 2000));
        assert_eq!((statistics.evicted, statistics.reused), (1, 1));
        // `b` made room; the same question says so.
        let Err(ticket) = ask(&cache, "b", "b") else {
            panic!("it was dropped");
        };
        assert_eq!(ticket.outcome, CacheOutcome::Forgotten);
        // A result of more than half of the limit is not kept at all.
        assert_eq!(
            put(&cache, ticket, image(1300)),
            CacheOutcome::NotKept {
                reason: NotKept::TooLarge
            }
        );
        cache.clear();
        assert_eq!(cache.statistics().bytes, 0);
    }

    #[test]
    fn a_buffer_two_results_share_counts_once_and_stays_while_one_needs_it() {
        let cache = Cache::new(10_000);
        let shared = image(1000);
        for name in ["a", "b"] {
            let Err(ticket) = ask(&cache, name, name) else {
                panic!("nothing was kept yet");
            };
            put(&cache, ticket, shared.clone());
        }
        assert_eq!(cache.statistics().bytes, 1000);
        cache.lock().remove(&key("a"));
        assert_eq!(cache.statistics().bytes, 1000);
        cache.lock().remove(&key("b"));
        assert_eq!(cache.statistics().bytes, 0);
    }

    #[test]
    fn it_says_which_input_changed() {
        let cache = Cache::new(10_000);
        let Err(ticket) = ask(&cache, "p", "one") else {
            panic!("nothing was kept yet");
        };
        put(&cache, ticket, image(10));
        let Err(ticket) = ask(&cache, "p", "two") else {
            panic!("another input");
        };
        assert_eq!(
            ticket.outcome,
            CacheOutcome::InputChanged {
                ports: vec![PortId::from_static("in")]
            }
        );
        let Err(ticket) = cache.look_up("p", key("other step"), Vec::new(), Ok(key("three")))
        else {
            panic!("another step");
        };
        assert_eq!(ticket.outcome, CacheOutcome::StepChanged);
    }

    #[test]
    fn a_result_goes_when_a_file_it_read_changes() {
        let folder = std::env::temp_dir().join(format!("ov-cache-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("read.txt");
        std::fs::write(&file, "one").unwrap();
        let cache = Cache::new(10_000);
        let later = SystemTime::now() + Duration::from_secs(60);
        let keep = |ticket, began| {
            let kept = Kept {
                outputs: vec![(PortId::from_static("out"), image(10))],
                nested: Vec::new(),
                nested_omitted: 0,
                omitted_diagnostics: Vec::new(),
                cost: COST,
            };
            cache.keep(ticket, || kept, COST, Files::take([file.clone()], began))
        };
        // Written a moment ago: it may change without looking changed.
        let Err(ticket) = ask(&cache, "p", "x") else {
            panic!("nothing was kept yet");
        };
        assert_eq!(
            keep(ticket, SystemTime::now()),
            CacheOutcome::NotKept {
                reason: NotKept::FileInMotion
            }
        );
        let Err(ticket) = ask(&cache, "p", "x") else {
            panic!("nothing was kept yet");
        };
        keep(ticket, later);
        let Ok((_, files)) = ask(&cache, "p", "x") else {
            panic!("it was kept");
        };
        let step = key("step");
        assert_eq!(
            files.key(&step),
            Files::take([file.clone()], later).key(&step)
        );
        // In motion: what is made of it is never taken for something known.
        let moving = Files::take([file.clone()], SystemTime::now());
        assert_ne!(moving.key(&step), moving.key(&step));
        std::fs::write(&file, "longer").unwrap();
        let Err(ticket) = ask(&cache, "p", "x") else {
            panic!("the file changed");
        };
        assert_eq!(
            ticket.outcome,
            CacheOutcome::FileChanged { file: file.clone() }
        );
        assert_eq!(cache.statistics().invalidated, 1);
        assert_ne!(
            files.key(&step),
            Files::take([file.clone()], later).key(&step)
        );
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
