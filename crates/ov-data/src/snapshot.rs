//! The samples of a version or of the draft, read a shard at a time.
//!
//! A [`Snapshot`] is cheap to clone and does not change: a long evaluation
//! or export reads it while the draft is edited further.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use ov_core::CancellationToken;
use ov_core::data::{DataError, ImageRef, ImageStorage, ObjectStore, Sample, SampleId};

use crate::files::{Result, digest, error, json, parse, read, replace};
use crate::manifest::{Header, Manifest, SHARD_SAMPLES, ShardRef};
use crate::query::Row;

/// Shards of samples kept in memory, 512 samples each.
const CACHED_SHARDS: usize = 64;
/// Shards of rows kept in memory.
const CACHED_ROWS: usize = 512;

/// How a long operation is watched and stopped.
pub struct Watch<'a> {
    pub cancel: &'a CancellationToken,
    /// How much is done, and of how much.
    pub progress: &'a (dyn Fn(u64, u64) + Sync),
}

impl Watch<'_> {
    /// Reports progress; an error once the operation was cancelled.
    pub fn step(&self, done: u64, total: u64) -> Result<()> {
        (self.progress)(done, total);
        if self.cancel.is_cancelled() {
            return error("cancelled", "it was cancelled; nothing was changed");
        }
        Ok(())
    }
}

/// Runs `work` without anybody watching.
pub fn unwatched<T>(work: impl FnOnce(&Watch<'_>) -> T) -> T {
    work(&Watch {
        cancel: &CancellationToken::new(),
        progress: &|_, _| {},
    })
}

/// The most recently used values, at most `most` of them.
#[derive(Debug)]
struct Cache<V> {
    most: usize,
    clock: u64,
    held: BTreeMap<String, (u64, V)>,
}

impl<V: Clone> Cache<V> {
    fn new(most: usize) -> Self {
        Self {
            most,
            clock: 0,
            held: BTreeMap::new(),
        }
    }

    fn get(&mut self, key: &str) -> Option<V> {
        self.clock += 1;
        let entry = self.held.get_mut(key)?;
        entry.0 = self.clock;
        Some(entry.1.clone())
    }

    fn put(&mut self, key: &str, value: V) {
        if self.held.len() >= self.most {
            let oldest = self
                .held
                .iter()
                .min_by_key(|(_, (used, _))| *used)
                .map(|(k, _)| k.clone());
            if let Some(oldest) = oldest {
                self.held.remove(&oldest);
            }
        }
        self.clock += 1;
        self.held.insert(key.to_owned(), (self.clock, value));
    }
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

type Shard = Arc<Vec<Arc<Sample>>>;
type Rows = Arc<Vec<Row>>;

/// Reads the objects of a dataset, with bounded caches.
#[derive(Debug)]
pub struct Reader {
    root: PathBuf,
    objects: Arc<dyn ObjectStore>,
    shards: Mutex<Cache<Shard>>,
    rows: Mutex<Cache<Rows>>,
    roots: OnceLock<Vec<PathBuf>>,
}

impl Reader {
    pub(crate) fn new(root: PathBuf, objects: Arc<dyn ObjectStore>) -> Self {
        Self {
            root,
            objects,
            shards: Mutex::new(Cache::new(CACHED_SHARDS)),
            rows: Mutex::new(Cache::new(CACHED_ROWS)),
            roots: OnceLock::new(),
        }
    }

    /// From now on, linked images are read only from inside these folders
    /// (canonical paths); without any, from anywhere. A dataset is a file
    /// from somebody else: what it links to is not a permission to read it.
    pub fn confine(&self, roots: &[PathBuf]) {
        if !roots.is_empty() {
            let _ = self.roots.set(roots.to_vec());
        }
    }

    pub fn objects(&self) -> &Arc<dyn ObjectStore> {
        &self.objects
    }

    pub(crate) fn manifest(&self, sha256: &str) -> Result<Manifest> {
        parse(&self.objects.read(sha256, "json")?, "manifest")
    }

    fn shard(&self, shard: &ShardRef) -> Result<Shard> {
        if let Some(found) = lock(&self.shards).get(&shard.sha256) {
            return Ok(found);
        }
        let samples: Vec<Arc<Sample>> =
            parse::<Vec<Sample>>(&self.objects.read(&shard.sha256, "json")?, "samples")?
                .into_iter()
                .map(Arc::new)
                .collect();
        let samples = Arc::new(samples);
        lock(&self.shards).put(&shard.sha256, samples.clone());
        Ok(samples)
    }

    /// The rows of a shard, from the index when it has them. The index is
    /// disposable: named by the shard's checksum, it is never out of date,
    /// and what is missing or unreadable is made again.
    fn shard_rows(&self, shard: &ShardRef) -> Result<Rows> {
        if let Some(found) = lock(&self.rows).get(&shard.sha256) {
            return Ok(found);
        }
        let file = self.root.join("cache").join("index").join(format!(
            "{}.{}.json",
            shard.sha256,
            Row::LAYOUT
        ));
        let kept = read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Vec<Row>>(&bytes).ok())
            .filter(|rows| rows.len() as u64 == shard.samples);
        let rows = match kept {
            Some(rows) => rows,
            None => {
                let rows: Vec<Row> = self.shard(shard)?.iter().map(|s| Row::of(s)).collect();
                // A folder that cannot be written still can be read.
                let _ = replace(&file, &json(&rows)?);
                rows
            }
        };
        let rows = Arc::new(rows);
        lock(&self.rows).put(&shard.sha256, rows.clone());
        Ok(rows)
    }

    /// The file of an image, for reading. A linked file must still be what
    /// it was when it was recorded.
    pub fn image_file(&self, image: &ImageRef) -> Result<PathBuf> {
        match &image.storage {
            ImageStorage::Managed => self.objects.file(&image.sha256, &image.extension),
            ImageStorage::Linked { path } => {
                let file = self.linked(path);
                let size = std::fs::metadata(&file)
                    .map_err(|_| {
                        DataError::new(
                            "resource-missing",
                            format!("the linked image `{}` is missing", file.display()),
                        )
                    })?
                    .len();
                if let Some(roots) = self.roots.get() {
                    let place = file.canonicalize().unwrap_or_default();
                    if !roots.iter().any(|r| place.starts_with(r)) {
                        return error(
                            "path-not-allowed",
                            "the linked image lies outside the folders this program may read",
                        );
                    }
                }
                if size != image.bytes {
                    return changed(&file);
                }
                Ok(file)
            }
        }
    }

    /// Checks that an image is what it was, bit by bit.
    pub fn verify_image(&self, image: &ImageRef) -> Result<PathBuf> {
        let file = self.image_file(image)?;
        if digest(&read(&file)?) != image.sha256 {
            return match image.storage {
                ImageStorage::Managed => error(
                    "resource-corrupted",
                    format!("`{}` is not what it was", file.display()),
                ),
                ImageStorage::Linked { .. } => changed(&file),
            };
        }
        Ok(file)
    }

    /// A linked file: relative to the dataset's folder, or absolute.
    pub(crate) fn linked(&self, path: &str) -> PathBuf {
        self.root.join(path)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
}

fn changed<T>(file: &Path) -> Result<T> {
    error(
        "resource-changed",
        format!(
            "the linked image `{}` is not the one that was recorded; import it again as a new \
             sample or put the original back",
            file.display()
        ),
    )
}

/// The samples of a version or of the draft.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub(crate) reader: Arc<Reader>,
    pub(crate) header: Arc<Header>,
    pub(crate) shards: Arc<Vec<ShardRef>>,
    /// Changes over the shards, by sample number; `None`: removed.
    pub(crate) overlay: Arc<BTreeMap<u64, Option<Arc<Sample>>>>,
    /// `v0003`, or `None` for the draft.
    pub(crate) version: Option<String>,
    pub(crate) count: u64,
}

pub(crate) fn number(id: &SampleId) -> Result<u64> {
    id.number().ok_or_else(|| unknown(id))
}

fn unknown(id: &SampleId) -> DataError {
    DataError::new("unknown-sample", format!("there is no sample `{id}`"))
}

impl Snapshot {
    pub(crate) fn of(reader: Arc<Reader>, manifest: Manifest, version: Option<String>) -> Self {
        Self {
            reader,
            count: manifest.shards.iter().map(|s| s.samples).sum(),
            header: Arc::new(manifest.header),
            shards: Arc::new(manifest.shards),
            overlay: Arc::default(),
            version,
        }
    }

    pub fn header(&self) -> &Header {
        &self.header
    }

    pub fn reader(&self) -> &Reader {
        &self.reader
    }

    /// `v0003`, or `None` for the draft.
    pub fn version(&self) -> Option<&str> {
        self.version.as_deref()
    }

    pub fn len(&self) -> u64 {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub(crate) fn base(&self, number: u64) -> Result<Option<Arc<Sample>>> {
        let Ok(at) = self
            .shards
            .binary_search_by_key(&(number / SHARD_SAMPLES), |s| s.number)
        else {
            return Ok(None);
        };
        let shard = self.reader.shard(&self.shards[at])?;
        Ok(shard
            .binary_search_by_key(&Some(number), |s| s.id.number())
            .ok()
            .map(|i| shard[i].clone()))
    }

    pub(crate) fn find(&self, number: u64) -> Result<Option<Arc<Sample>>> {
        match self.overlay.get(&number) {
            Some(change) => Ok(change.clone()),
            None => self.base(number),
        }
    }

    pub fn get(&self, id: &SampleId) -> Result<Arc<Sample>> {
        self.find(number(id)?)?.ok_or_else(|| unknown(id))
    }

    /// The numbers of the shards there are samples or changes for.
    pub(crate) fn ranges(&self) -> Vec<u64> {
        let mut all: Vec<u64> = self
            .overlay
            .keys()
            .map(|n| n / SHARD_SAMPLES)
            .chain(self.shards.iter().map(|s| s.number))
            .collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    fn changes(&self, range: u64) -> impl Iterator<Item = (&u64, &Option<Arc<Sample>>)> {
        let first = range * SHARD_SAMPLES;
        self.overlay.range(first..first + SHARD_SAMPLES)
    }

    /// Merges what a shard holds with the draft's changes of its range.
    fn merged<T: Clone>(
        &self,
        range: u64,
        load: impl FnOnce(&ShardRef) -> Result<Arc<Vec<T>>>,
        id: impl Fn(&T) -> Option<u64>,
        of: impl Fn(&Arc<Sample>) -> T,
    ) -> Result<Vec<T>> {
        let base = match self.shards.binary_search_by_key(&range, |s| s.number) {
            Ok(at) => load(&self.shards[at])?,
            Err(_) => Arc::default(),
        };
        let mut all: BTreeMap<u64, Option<T>> = self
            .changes(range)
            .map(|(n, change)| (*n, change.as_ref().map(&of)))
            .collect();
        if all.is_empty() {
            return Ok(base.to_vec());
        }
        for item in base.iter() {
            if let Some(n) = id(item) {
                all.entry(n).or_insert_with(|| Some(item.clone()));
            }
        }
        Ok(all.into_values().flatten().collect())
    }

    /// The samples of a range when both snapshots store it once.
    pub(crate) fn shared(&self, other: &Snapshot, range: u64) -> Option<u64> {
        let stored = |s: &Snapshot| {
            let at = s.shards.binary_search_by_key(&range, |r| r.number).ok()?;
            s.changes(range)
                .next()
                .is_none()
                .then(|| s.shards[at].clone())
        };
        let mine = stored(self)?;
        (stored(other)?.sha256 == mine.sha256).then_some(mine.samples)
    }

    pub(crate) fn part(&self, range: u64) -> Result<Vec<Arc<Sample>>> {
        self.merged(
            range,
            |s| self.reader.shard(s),
            |s| s.id.number(),
            Arc::clone,
        )
    }

    /// Calls `each` for every sample in the order of their numbers, a shard
    /// in memory at a time.
    pub fn for_each(
        &self,
        watch: &Watch<'_>,
        mut each: impl FnMut(&Arc<Sample>) -> Result<()>,
    ) -> Result<()> {
        let mut done = 0;
        for range in self.ranges() {
            watch.step(done, self.count)?;
            for sample in self.part(range)? {
                each(&sample)?;
                done += 1;
            }
        }
        watch.step(done, self.count)
    }

    /// Calls `each` for the row of every sample, without reading samples
    /// that are indexed.
    pub(crate) fn for_each_row(
        &self,
        watch: &Watch<'_>,
        mut each: impl FnMut(&Row) -> Result<()>,
    ) -> Result<()> {
        let mut done = 0;
        for range in self.ranges() {
            watch.step(done, self.count)?;
            let changed = self.changes(range).next().is_some();
            if !changed {
                if let Ok(at) = self.shards.binary_search_by_key(&range, |s| s.number) {
                    let rows = self.reader.shard_rows(&self.shards[at])?;
                    rows.iter().try_for_each(&mut each)?;
                    done += rows.len() as u64;
                }
                continue;
            }
            let rows = self.merged(
                range,
                |s| self.reader.shard_rows(s),
                |r| r.id.number(),
                |s| Row::of(s),
            )?;
            rows.iter().try_for_each(&mut each)?;
            done += rows.len() as u64;
        }
        watch.step(done, self.count)
    }

    /// The shards of this snapshot as they are stored in a version; those
    /// without changes are the objects there are already.
    pub(crate) fn write_shards(&self, watch: &Watch<'_>) -> Result<Vec<ShardRef>> {
        let mut shards = Vec::new();
        let ranges = self.ranges();
        let total = ranges.len() as u64;
        for (i, range) in ranges.into_iter().enumerate() {
            watch.step(i as u64, total)?;
            if self.changes(range).next().is_none() {
                if let Ok(at) = self.shards.binary_search_by_key(&range, |s| s.number) {
                    shards.push(self.shards[at].clone());
                }
                continue;
            }
            let samples = self.part(range)?;
            if samples.is_empty() {
                continue;
            }
            let all: Vec<&Sample> = samples.iter().map(Arc::as_ref).collect();
            let bytes = json(&all)?;
            let sha256 = digest(&bytes);
            self.reader.objects.write(&sha256, "json", &bytes)?;
            shards.push(ShardRef {
                number: range,
                sha256,
                samples: samples.len() as u64,
            });
        }
        Ok(shards)
    }
}
