//! What values hold in memory, and which data was copied (ADR 0076).
//!
//! Values share their data: an image handed to ten nodes is one buffer. A
//! [`MemoryReport`] therefore says both what the values would need if nothing
//! were shared (*logical*) and what is there (*backing*), with every buffer
//! counted once however many values point to it.
//!
//! Copies are counted where this crate and the adapters make them, per thread,
//! so that a run can say which step copied how much.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::tensor::{HostData, Storage};
use crate::value::{ListValue, Value};

/// What a block of memory holds.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryKind {
    Image,
    Tensor,
    /// Lists, structures and texts.
    Structure,
    /// Values of extensions: models, maps, drawings.
    Extension,
}

impl MemoryKind {
    pub const ALL: [MemoryKind; 4] = [
        MemoryKind::Image,
        MemoryKind::Tensor,
        MemoryKind::Structure,
        MemoryKind::Extension,
    ];
}

/// Bytes of one kind.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryUse {
    /// What the values would need if nothing were shared.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub logical_bytes: u64,
    /// What is in memory: every buffer once.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub backing_bytes: u64,
}

/// Adds up the memory of values ([`MemoryReport::add`]).
#[derive(Clone, Debug, Default)]
pub struct MemoryReport {
    uses: [MemoryUse; 4],
    seen: BTreeMap<usize, u64>,
    /// Values of extensions that do not say what they hold.
    pub unmeasured: u64,
}

impl MemoryReport {
    pub fn new() -> Self {
        Self::default()
    }

    /// Counts a block of memory. `address` identifies it: the same block
    /// counts once, however many values point to it. Returns whether it was
    /// new, so that a caller need not look into a block twice.
    pub fn block(&mut self, kind: MemoryKind, address: usize, bytes: u64) -> bool {
        self.view(kind, address, bytes, bytes)
    }

    /// Like [`MemoryReport::block`] for a value that shows `logical` bytes of
    /// a block of `backing` bytes.
    pub fn view(&mut self, kind: MemoryKind, address: usize, logical: u64, backing: u64) -> bool {
        let entry = &mut self.uses[kind as usize];
        entry.logical_bytes += logical;
        let new = self.seen.insert(address, backing).is_none();
        if new {
            entry.backing_bytes += backing;
        }
        new
    }

    /// Every block seen, with its size.
    pub fn blocks(&self) -> impl Iterator<Item = (usize, u64)> + '_ {
        self.seen.iter().map(|(address, bytes)| (*address, *bytes))
    }

    pub fn of(&self, kind: MemoryKind) -> MemoryUse {
        self.uses[kind as usize]
    }

    pub fn total(&self) -> MemoryUse {
        self.uses
            .iter()
            .fold(MemoryUse::default(), |a, b| MemoryUse {
                logical_bytes: a.logical_bytes + b.logical_bytes,
                backing_bytes: a.backing_bytes + b.backing_bytes,
            })
    }

    /// Counts everything `value` points to.
    pub fn add(&mut self, value: &Value) {
        let size = std::mem::size_of::<Value>() as u64;
        match value {
            Value::Bool(_) | Value::Int(_) | Value::Float(_) => {}
            Value::String(text) => {
                self.block(
                    MemoryKind::Structure,
                    Arc::as_ptr(text).cast::<u8>() as usize,
                    text.len() as u64,
                );
            }
            Value::Enum(v) => {
                self.block(MemoryKind::Structure, Arc::as_ptr(v) as usize, 64);
            }
            Value::Quantity(v) => {
                self.block(MemoryKind::Structure, Arc::as_ptr(v) as usize, 48);
            }
            Value::Optional(v) => {
                if self.block(MemoryKind::Structure, Arc::as_ptr(v) as usize, size + 32) {
                    if let Some(inner) = v.value() {
                        self.add(inner);
                    }
                }
            }
            Value::List(list) => self.list(list),
            Value::Struct(v) => {
                let fields = v.fields();
                let each = std::mem::size_of_val(fields) as u64;
                if self.block(MemoryKind::Structure, Arc::as_ptr(v) as usize, each + 48) {
                    for (_, field) in fields {
                        self.add(field);
                    }
                }
            }
            Value::Image(image) => {
                let shown = image.row_bytes() as u64 * u64::from(image.height());
                let (address, backing) = image.backing();
                self.view(MemoryKind::Image, address, shown, backing);
            }
            Value::Tensor(tensor) => {
                let (address, backing) = match tensor.storage() {
                    Storage::Host(data) => (data.address(), host_bytes(data)),
                    // On a device: nothing of it is in the host's memory.
                    Storage::Device(buffer) => (Arc::as_ptr(buffer).cast::<u8>() as usize, 0),
                };
                self.view(MemoryKind::Tensor, address, tensor.byte_len(), backing);
            }
            Value::Custom(custom) => {
                if !custom.memory(self) {
                    self.unmeasured += 1;
                }
            }
        }
    }

    fn list(&mut self, list: &Arc<ListValue>) {
        let address = Arc::as_ptr(list) as usize;
        let size = std::mem::size_of::<Value>() as u64;
        let packed = list.packed_bytes();
        let built = list.built_items();
        let bytes = packed.unwrap_or(0) + built.map_or(0, |items| items.len() as u64 * size);
        if self.block(MemoryKind::Structure, address, bytes + 48) {
            for item in built.unwrap_or_default() {
                self.add(item);
            }
        }
    }
}

fn host_bytes(data: &HostData) -> u64 {
    data.len() as u64 * data.element().size() as u64
}

/// Why data was copied.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CopyKind {
    /// A part of an image or tensor was written out as a buffer of its own.
    Materialized,
    /// Pixels were converted to another format.
    Converted,
    ImageToTensor,
    TensorToImage,
    /// Data was copied for a library or device that needs its own.
    ToBackend,
    FromBackend,
    /// A packed list was expanded into single values.
    Expanded,
}

impl CopyKind {
    pub const ALL: [CopyKind; 7] = [
        CopyKind::Materialized,
        CopyKind::Converted,
        CopyKind::ImageToTensor,
        CopyKind::TensorToImage,
        CopyKind::ToBackend,
        CopyKind::FromBackend,
        CopyKind::Expanded,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            CopyKind::Materialized => "materialized",
            CopyKind::Converted => "converted",
            CopyKind::ImageToTensor => "image_to_tensor",
            CopyKind::TensorToImage => "tensor_to_image",
            CopyKind::ToBackend => "to_backend",
            CopyKind::FromBackend => "from_backend",
            CopyKind::Expanded => "expanded",
        }
    }
}

/// Bytes copied per [`CopyKind`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Copies([u64; 7]);

impl Copies {
    pub fn of(&self, kind: CopyKind) -> u64 {
        self.0[kind as usize]
    }
    pub fn total(&self) -> u64 {
        self.0.iter().sum()
    }
    /// What was copied since `earlier` was taken.
    pub fn since(&self, earlier: &Copies) -> Copies {
        let mut difference = *self;
        for (now, before) in difference.0.iter_mut().zip(earlier.0) {
            *now = now.saturating_sub(before);
        }
        difference
    }
    pub fn plus(&self, other: &Copies) -> Copies {
        let mut sum = *self;
        for (a, b) in sum.0.iter_mut().zip(other.0) {
            *a += b;
        }
        sum
    }
    /// The kinds that occurred.
    pub fn entries(&self) -> impl Iterator<Item = (CopyKind, u64)> + '_ {
        CopyKind::ALL
            .into_iter()
            .map(|kind| (kind, self.of(kind)))
            .filter(|(_, bytes)| *bytes > 0)
    }
}

impl Serialize for Copies {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.entries().map(|(kind, bytes)| (kind.name(), bytes)))
    }
}

thread_local! {
    static COPIED: Cell<Copies> = const { Cell::new(Copies([0; 7])) };
}
static PROCESS: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];

/// Records that `bytes` were copied on this thread.
pub fn copied(kind: CopyKind, bytes: usize) {
    COPIED.with(|cell| {
        let mut copies = cell.get();
        copies.0[kind as usize] = copies.0[kind as usize].saturating_add(bytes as u64);
        cell.set(copies);
    });
    PROCESS[kind as usize].fetch_add(bytes as u64, Ordering::Relaxed);
}

/// Everything recorded on this thread so far; compare two readings with
/// [`Copies::since`].
pub fn copies_of_thread() -> Copies {
    COPIED.with(Cell::get)
}

/// Everything recorded in this process so far.
pub fn copies_of_process() -> Copies {
    let mut copies = Copies::default();
    for (sum, value) in copies.0.iter_mut().zip(&PROCESS) {
        *sum = value.load(Ordering::Relaxed);
    }
    copies
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core_types;
    use crate::image::{Image, PixelFormat};

    #[test]
    fn a_shared_buffer_counts_once() {
        let image = Image::from_vec(100, 10, PixelFormat::Gray8, vec![0; 1000]).unwrap();
        let list = Value::list(
            core_types::IMAGE.into(),
            vec![Value::Image(image.clone()); 5],
        )
        .unwrap();
        let mut report = MemoryReport::new();
        report.add(&list);
        report.add(&Value::Image(image));
        let images = report.of(MemoryKind::Image);
        assert_eq!(images.logical_bytes, 6000);
        assert_eq!(images.backing_bytes, 1000);
        // Two names of one list hold its items once.
        let before = report.of(MemoryKind::Structure).backing_bytes;
        report.add(&list);
        assert_eq!(report.of(MemoryKind::Structure).backing_bytes, before);
        assert_eq!(report.unmeasured, 0);
    }

    #[test]
    fn copies_are_counted_per_thread() {
        let before = copies_of_thread();
        copied(CopyKind::Materialized, 10);
        std::thread::spawn(|| copied(CopyKind::Materialized, 1000))
            .join()
            .unwrap();
        copied(CopyKind::Converted, 5);
        let copies = copies_of_thread().since(&before);
        assert_eq!(copies.of(CopyKind::Materialized), 10);
        assert_eq!(copies.total(), 15);
        assert!(copies_of_process().of(CopyKind::Materialized) >= 1010);
        assert_eq!(
            serde_json::to_string(&copies).unwrap(),
            r#"{"materialized":10,"converted":5}"#
        );
    }
}
