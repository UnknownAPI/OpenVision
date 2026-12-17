//! Typed tensors (ADR 0046): numbers of one element type in a shape,
//! shared and immutable like images, distinct from them.
//!
//! Host storage is one typed buffer per element type; device storage is an
//! opaque buffer owned by a backend. Views (reshape, permute, slice,
//! squeeze, broadcast) share the buffer and change shape, strides (in
//! elements, never negative) and offset only. Every construction checks
//! rank, size and that the view stays inside its buffer, so malformed
//! metadata can never lead to an out-of-bounds read.

use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::core_types;
use crate::id::TypeId;
use crate::image::ImageSpatial;

/// The largest rank a tensor may have.
pub const MAX_RANK: usize = 16;
/// The largest number of elements, and of bytes, of one tensor: 4 GiB.
pub const MAX_BYTES: u64 = 4 * 1024 * 1024 * 1024;
/// How many leading elements a summary shows.
pub const SUMMARY_PREVIEW: usize = 8;
/// The most elements one [`Tensor::window`] returns.
pub const MAX_WINDOW: usize = 4096;

/// The type of a tensor's elements.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ElementType {
    Bool,
    U8,
    I8,
    U16,
    I16,
    U32,
    I32,
    U64,
    I64,
    F16,
    Bf16,
    F32,
    F64,
}

impl ElementType {
    /// Every element type, in declaration order.
    pub const ALL: [ElementType; 13] = [
        ElementType::Bool,
        ElementType::U8,
        ElementType::I8,
        ElementType::U16,
        ElementType::I16,
        ElementType::U32,
        ElementType::I32,
        ElementType::U64,
        ElementType::I64,
        ElementType::F16,
        ElementType::Bf16,
        ElementType::F32,
        ElementType::F64,
    ];

    /// The stable name (`f32`), also the enum variant of `std.tensor.element`.
    pub const fn name(self) -> &'static str {
        match self {
            ElementType::Bool => "bool",
            ElementType::U8 => "u8",
            ElementType::I8 => "i8",
            ElementType::U16 => "u16",
            ElementType::I16 => "i16",
            ElementType::U32 => "u32",
            ElementType::I32 => "i32",
            ElementType::U64 => "u64",
            ElementType::I64 => "i64",
            ElementType::F16 => "f16",
            ElementType::Bf16 => "bf16",
            ElementType::F32 => "f32",
            ElementType::F64 => "f64",
        }
    }

    /// The element type called `name`.
    pub fn parse(name: &str) -> Option<ElementType> {
        Self::ALL.into_iter().find(|e| e.name() == name)
    }

    /// Bytes per element.
    pub const fn size(self) -> usize {
        match self {
            ElementType::Bool | ElementType::U8 | ElementType::I8 => 1,
            ElementType::U16 | ElementType::I16 | ElementType::F16 | ElementType::Bf16 => 2,
            ElementType::U32 | ElementType::I32 | ElementType::F32 => 4,
            ElementType::U64 | ElementType::I64 | ElementType::F64 => 8,
        }
    }

    pub const fn is_float(self) -> bool {
        matches!(
            self,
            ElementType::F16 | ElementType::Bf16 | ElementType::F32 | ElementType::F64
        )
    }

    pub const fn is_integer(self) -> bool {
        !self.is_float() && !matches!(self, ElementType::Bool)
    }

    pub const fn is_signed(self) -> bool {
        matches!(
            self,
            ElementType::I8 | ElementType::I16 | ElementType::I32 | ElementType::I64
        ) || self.is_float()
    }

    /// The range of an integer type as `(min, max)` in `i128`.
    pub const fn integer_range(self) -> Option<(i128, i128)> {
        Some(match self {
            ElementType::U8 => (0, u8::MAX as i128),
            ElementType::I8 => (i8::MIN as i128, i8::MAX as i128),
            ElementType::U16 => (0, u16::MAX as i128),
            ElementType::I16 => (i16::MIN as i128, i16::MAX as i128),
            ElementType::U32 => (0, u32::MAX as i128),
            ElementType::I32 => (i32::MIN as i128, i32::MAX as i128),
            ElementType::U64 => (0, u64::MAX as i128),
            ElementType::I64 => (i64::MIN as i128, i64::MAX as i128),
            _ => return None,
        })
    }
}

impl fmt::Display for ElementType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Converts an IEEE 754 half-precision bit pattern to `f32` (exact).
pub fn f16_to_f32(bits: u16) -> f32 {
    let sign = u32::from(bits >> 15) << 31;
    let exponent = u32::from((bits >> 10) & 0x1f);
    let mantissa = u32::from(bits & 0x3ff);
    let value = match (exponent, mantissa) {
        (0, 0) => sign,
        (0, m) => {
            // Subnormal: normalise.
            let shift = m.leading_zeros() - 21;
            let m = (m << shift) & 0x3ff;
            sign | ((113 - shift) << 23) | (m << 13)
        }
        (0x1f, 0) => sign | 0x7f80_0000,
        (0x1f, m) => sign | 0x7fc0_0000 | (m << 13),
        (e, m) => sign | ((e + 112) << 23) | (m << 13),
    };
    f32::from_bits(value)
}

/// Rounds `f32` to the nearest half-precision value, ties to even;
/// overflow becomes infinity, NaN stays NaN.
pub fn f32_to_f16(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exponent = ((bits >> 23) & 0xff) as i32;
    let mantissa = bits & 0x7f_ffff;
    if exponent == 0xff {
        return sign | if mantissa == 0 { 0x7c00 } else { 0x7e00 };
    }
    let e = exponent - 127 + 15;
    if e >= 0x1f {
        return sign | 0x7c00;
    }
    if e <= 0 {
        if e < -10 {
            return sign;
        }
        let m = mantissa | 0x80_0000;
        let shift = (14 - e) as u32;
        let half = m >> shift;
        let rest = m & ((1 << shift) - 1);
        let midpoint = 1 << (shift - 1);
        let rounded = if rest > midpoint || (rest == midpoint && half & 1 == 1) {
            half + 1
        } else {
            half
        };
        return sign | rounded as u16;
    }
    let half = ((e as u32) << 10) | (mantissa >> 13);
    let rest = mantissa & 0x1fff;
    let rounded = if rest > 0x1000 || (rest == 0x1000 && half & 1 == 1) {
        half + 1
    } else {
        half
    };
    // A carry into the exponent is correct, including to infinity.
    sign | rounded as u16
}

/// Converts a bfloat16 bit pattern to `f32` (exact).
pub fn bf16_to_f32(bits: u16) -> f32 {
    f32::from_bits(u32::from(bits) << 16)
}

/// Rounds `f32` to the nearest bfloat16 value, ties to even; NaN stays NaN.
pub fn f32_to_bf16(value: f32) -> u16 {
    let bits = value.to_bits();
    if value.is_nan() {
        return ((bits >> 16) as u16) | 0x0040;
    }
    let rounding = 0x7fff + ((bits >> 16) & 1);
    (bits.wrapping_add(rounding) >> 16) as u16
}

/// One element, as read from a tensor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Element {
    Bool(bool),
    Int(i64),
    /// An unsigned 64-bit value (only `u64` tensors produce it).
    UInt(u64),
    Float(f64),
}

impl Element {
    /// The value as a float (`u64` and `i64` above 2^53 round).
    pub fn as_f64(self) -> f64 {
        match self {
            Element::Bool(b) => f64::from(u8::from(b)),
            Element::Int(v) => v as f64,
            Element::UInt(v) => v as f64,
            Element::Float(v) => v,
        }
    }
}

/// A contiguous typed host buffer. `Arc<Vec<T>>` rather than `Arc<[T]>`:
/// a finished `Vec` is shared without being copied again.
#[derive(Clone, Debug)]
pub enum HostData {
    Bool(Arc<Vec<bool>>),
    U8(Arc<Vec<u8>>),
    I8(Arc<Vec<i8>>),
    U16(Arc<Vec<u16>>),
    I16(Arc<Vec<i16>>),
    U32(Arc<Vec<u32>>),
    I32(Arc<Vec<i32>>),
    U64(Arc<Vec<u64>>),
    I64(Arc<Vec<i64>>),
    /// Half-precision bit patterns.
    F16(Arc<Vec<u16>>),
    /// bfloat16 bit patterns.
    Bf16(Arc<Vec<u16>>),
    F32(Arc<Vec<f32>>),
    F64(Arc<Vec<f64>>),
}

/// Applies `$body` to the buffer of every variant, bound as `$v`.
macro_rules! each_host {
    ($data:expr, $v:ident => $body:expr) => {
        match $data {
            HostData::Bool($v) => $body,
            HostData::U8($v) => $body,
            HostData::I8($v) => $body,
            HostData::U16($v) => $body,
            HostData::I16($v) => $body,
            HostData::U32($v) => $body,
            HostData::I32($v) => $body,
            HostData::U64($v) => $body,
            HostData::I64($v) => $body,
            HostData::F16($v) => $body,
            HostData::Bf16($v) => $body,
            HostData::F32($v) => $body,
            HostData::F64($v) => $body,
        }
    };
}

/// Builds a [`HostData`] of the same variant from `$v`, the variant's
/// buffer, through `$body` returning a `Vec` of the same element type.
macro_rules! map_host {
    ($data:expr, $v:ident => $body:expr) => {
        match $data {
            HostData::Bool($v) => HostData::Bool($body.into()),
            HostData::U8($v) => HostData::U8($body.into()),
            HostData::I8($v) => HostData::I8($body.into()),
            HostData::U16($v) => HostData::U16($body.into()),
            HostData::I16($v) => HostData::I16($body.into()),
            HostData::U32($v) => HostData::U32($body.into()),
            HostData::I32($v) => HostData::I32($body.into()),
            HostData::U64($v) => HostData::U64($body.into()),
            HostData::I64($v) => HostData::I64($body.into()),
            HostData::F16($v) => HostData::F16($body.into()),
            HostData::Bf16($v) => HostData::Bf16($body.into()),
            HostData::F32($v) => HostData::F32($body.into()),
            HostData::F64($v) => HostData::F64($body.into()),
        }
    };
}

impl HostData {
    /// Identifies the buffer: equal for tensors that share it.
    pub(crate) fn address(&self) -> usize {
        each_host!(self, v => Arc::as_ptr(v) as usize)
    }
    pub fn element(&self) -> ElementType {
        match self {
            HostData::Bool(_) => ElementType::Bool,
            HostData::U8(_) => ElementType::U8,
            HostData::I8(_) => ElementType::I8,
            HostData::U16(_) => ElementType::U16,
            HostData::I16(_) => ElementType::I16,
            HostData::U32(_) => ElementType::U32,
            HostData::I32(_) => ElementType::I32,
            HostData::U64(_) => ElementType::U64,
            HostData::I64(_) => ElementType::I64,
            HostData::F16(_) => ElementType::F16,
            HostData::Bf16(_) => ElementType::Bf16,
            HostData::F32(_) => ElementType::F32,
            HostData::F64(_) => ElementType::F64,
        }
    }

    pub fn len(&self) -> usize {
        each_host!(self, v => v.len())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether both buffers hold the same bits: `-0.0` is not `0.0`, and a
    /// NaN equals itself.
    pub fn same_bits(&self, other: &HostData) -> bool {
        fn same<T>(a: &Arc<Vec<T>>, b: &Arc<Vec<T>>, equal: impl Fn(&T, &T) -> bool) -> bool {
            Arc::ptr_eq(a, b)
                || (a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| equal(x, y)))
        }
        match (self, other) {
            (HostData::Bool(a), HostData::Bool(b)) => same(a, b, |x, y| x == y),
            (HostData::U8(a), HostData::U8(b)) => same(a, b, |x, y| x == y),
            (HostData::I8(a), HostData::I8(b)) => same(a, b, |x, y| x == y),
            (HostData::U16(a), HostData::U16(b))
            | (HostData::F16(a), HostData::F16(b))
            | (HostData::Bf16(a), HostData::Bf16(b)) => same(a, b, |x, y| x == y),
            (HostData::I16(a), HostData::I16(b)) => same(a, b, |x, y| x == y),
            (HostData::U32(a), HostData::U32(b)) => same(a, b, |x, y| x == y),
            (HostData::I32(a), HostData::I32(b)) => same(a, b, |x, y| x == y),
            (HostData::U64(a), HostData::U64(b)) => same(a, b, |x, y| x == y),
            (HostData::I64(a), HostData::I64(b)) => same(a, b, |x, y| x == y),
            (HostData::F32(a), HostData::F32(b)) => same(a, b, |x, y| x.to_bits() == y.to_bits()),
            (HostData::F64(a), HostData::F64(b)) => same(a, b, |x, y| x.to_bits() == y.to_bits()),
            _ => false,
        }
    }

    /// Element `i` of the buffer. Panics never: `None` past the end.
    pub fn get(&self, i: usize) -> Option<Element> {
        Some(match self {
            HostData::Bool(v) => Element::Bool(*v.get(i)?),
            HostData::U8(v) => Element::Int(i64::from(*v.get(i)?)),
            HostData::I8(v) => Element::Int(i64::from(*v.get(i)?)),
            HostData::U16(v) => Element::Int(i64::from(*v.get(i)?)),
            HostData::I16(v) => Element::Int(i64::from(*v.get(i)?)),
            HostData::U32(v) => Element::Int(i64::from(*v.get(i)?)),
            HostData::I32(v) => Element::Int(i64::from(*v.get(i)?)),
            HostData::U64(v) => Element::UInt(*v.get(i)?),
            HostData::I64(v) => Element::Int(*v.get(i)?),
            HostData::F16(v) => Element::Float(f64::from(f16_to_f32(*v.get(i)?))),
            HostData::Bf16(v) => Element::Float(f64::from(bf16_to_f32(*v.get(i)?))),
            HostData::F32(v) => Element::Float(f64::from(*v.get(i)?)),
            HostData::F64(v) => Element::Float(*v.get(i)?),
        })
    }

    /// The elements at `indices`, in order, as a new buffer.
    pub fn gather(&self, indices: impl Iterator<Item = usize> + Clone) -> HostData {
        map_host!(self, v => indices.clone().map(|i| v[i]).collect::<Vec<_>>())
    }

    /// The elements of every line, in order, as a new buffer.
    fn gather_lines(&self, lines: Lines<'_>) -> HostData {
        map_host!(self, v => {
            let Lines { starts, length, stride, count } = lines.clone();
            let mut out = Vec::with_capacity(count);
            for start in starts {
                if stride == 1 {
                    out.extend_from_slice(&v[start..start + length]);
                } else {
                    out.extend((0..length).map(|k| v[start + k * stride]));
                }
            }
            out
        })
    }

    /// `n` zeros (false for bool).
    pub fn zeros(element: ElementType, n: usize) -> HostData {
        match element {
            ElementType::Bool => HostData::Bool(vec![false; n].into()),
            ElementType::U8 => HostData::U8(vec![0; n].into()),
            ElementType::I8 => HostData::I8(vec![0; n].into()),
            ElementType::U16 => HostData::U16(vec![0; n].into()),
            ElementType::I16 => HostData::I16(vec![0; n].into()),
            ElementType::U32 => HostData::U32(vec![0; n].into()),
            ElementType::I32 => HostData::I32(vec![0; n].into()),
            ElementType::U64 => HostData::U64(vec![0; n].into()),
            ElementType::I64 => HostData::I64(vec![0; n].into()),
            ElementType::F16 => HostData::F16(vec![0; n].into()),
            ElementType::Bf16 => HostData::Bf16(vec![0; n].into()),
            ElementType::F32 => HostData::F32(vec![0.0; n].into()),
            ElementType::F64 => HostData::F64(vec![0.0; n].into()),
        }
    }

    /// Whether the two buffers are the same allocation.
    fn same_buffer(&self, other: &HostData) -> bool {
        match (self, other) {
            (HostData::Bool(a), HostData::Bool(b)) => Arc::ptr_eq(a, b),
            (HostData::U8(a), HostData::U8(b)) => Arc::ptr_eq(a, b),
            (HostData::I8(a), HostData::I8(b)) => Arc::ptr_eq(a, b),
            (HostData::U16(a), HostData::U16(b)) => Arc::ptr_eq(a, b),
            (HostData::I16(a), HostData::I16(b)) => Arc::ptr_eq(a, b),
            (HostData::U32(a), HostData::U32(b)) => Arc::ptr_eq(a, b),
            (HostData::I32(a), HostData::I32(b)) => Arc::ptr_eq(a, b),
            (HostData::U64(a), HostData::U64(b)) => Arc::ptr_eq(a, b),
            (HostData::I64(a), HostData::I64(b)) => Arc::ptr_eq(a, b),
            (HostData::F16(a), HostData::F16(b)) => Arc::ptr_eq(a, b),
            (HostData::Bf16(a), HostData::Bf16(b)) => Arc::ptr_eq(a, b),
            (HostData::F32(a), HostData::F32(b)) => Arc::ptr_eq(a, b),
            (HostData::F64(a), HostData::F64(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

macro_rules! host_from_vec {
    ($($t:ty => $variant:ident),*) => {$(
        impl From<Vec<$t>> for HostData {
            fn from(v: Vec<$t>) -> Self {
                HostData::$variant(v.into())
            }
        }
    )*};
}
host_from_vec!(bool => Bool, u8 => U8, i8 => I8, u16 => U16, i16 => I16, u32 => U32,
    i32 => I32, u64 => U64, i64 => I64, f32 => F32, f64 => F64);

/// A borrowed contiguous host buffer, as backends pass it on.
#[derive(Clone, Copy, Debug)]
pub enum HostSlice<'a> {
    Bool(&'a [bool]),
    U8(&'a [u8]),
    I8(&'a [i8]),
    U16(&'a [u16]),
    I16(&'a [i16]),
    U32(&'a [u32]),
    I32(&'a [i32]),
    U64(&'a [u64]),
    I64(&'a [i64]),
    F16(&'a [u16]),
    Bf16(&'a [u16]),
    F32(&'a [f32]),
    F64(&'a [f64]),
}

/// A buffer owned by an inference backend, on a device (ADR 0046). It
/// never becomes a persistent value; it is copied to the host only when a
/// caller asks.
pub trait DeviceTensor: Send + Sync + fmt::Debug {
    /// The backend that owns the buffer (`openvision.onnx`).
    fn backend(&self) -> &str;
    /// The device it lives on (`cuda:0`).
    fn device(&self) -> &str;
    /// Its size in bytes.
    fn byte_len(&self) -> u64;
    /// A host copy of all its elements, in the tensor's contiguous order.
    fn to_host(&self) -> Result<HostData, TensorError>;
}

/// Where a tensor's elements are.
#[derive(Clone, Debug)]
pub enum Storage {
    Host(HostData),
    Device(Arc<dyn DeviceTensor>),
}

/// Affine quantisation: `real = scale × (stored − zero_point)`, per tensor
/// or per slice along `axis`.
#[derive(Clone, Debug, PartialEq)]
pub struct Quantization {
    pub scales: Vec<f64>,
    pub zero_points: Vec<i64>,
    /// `None`: one scale and zero point for the whole tensor.
    pub axis: Option<usize>,
}

/// Where a tensor's spatial axes lie: the frame and transforms of the
/// image it came from, and which axes are its height and width.
#[derive(Clone, Debug)]
pub struct TensorPlacement {
    pub spatial: ImageSpatial,
    /// The acquisition the image came from ([`crate::Image::source`]).
    pub source: Option<u64>,
    pub height_axis: usize,
    pub width_axis: usize,
}

/// Why a tensor could not be made or read. `code()` is stable.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum TensorError {
    #[error("rank {rank} exceeds the limit of {MAX_RANK}")]
    RankTooLarge { rank: usize },
    #[error("the tensor would hold more than {MAX_BYTES} bytes")]
    TooLarge,
    #[error("shape {shape:?} needs {expected} elements, the data has {actual}")]
    ShapeMismatch {
        shape: Vec<usize>,
        expected: usize,
        actual: usize,
    },
    #[error("the view reaches outside its buffer")]
    OutOfBounds,
    #[error("axis {axis} does not exist in a tensor of rank {rank}")]
    InvalidAxis { axis: i64, rank: usize },
    #[error("{0}")]
    InvalidReshape(String),
    #[error("{0}")]
    InvalidIndex(String),
    #[error("shapes {a:?} and {b:?} cannot be broadcast together")]
    InvalidBroadcast { a: Vec<usize>, b: Vec<usize> },
    #[error("element type {found} where {expected} is required")]
    ElementTypeMismatch {
        expected: ElementType,
        found: ElementType,
    },
    #[error("{0}")]
    UnsupportedElementType(String),
    #[error("the tensor is on device `{device}`; copy it to the host first")]
    NotOnHost { device: String },
    #[error("{0}")]
    InvalidQuantization(String),
    #[error("{0}")]
    InvalidPlacement(String),
    #[error("not a NumPy file this reader accepts: {0}")]
    InvalidNpy(String),
    #[error("{0}")]
    Device(String),
}

impl TensorError {
    /// The stable diagnostic code (docs/execution-model.md).
    pub fn code(&self) -> &'static str {
        match self {
            TensorError::RankTooLarge { .. } => "rank-too-large",
            TensorError::TooLarge => "tensor-too-large",
            TensorError::ShapeMismatch { .. } => "shape-mismatch",
            TensorError::OutOfBounds => "out-of-bounds",
            TensorError::InvalidAxis { .. } => "invalid-axis",
            TensorError::InvalidReshape(_) => "invalid-reshape",
            TensorError::InvalidIndex(_) => "invalid-index",
            TensorError::InvalidBroadcast { .. } => "invalid-broadcast",
            TensorError::ElementTypeMismatch { .. } => "element-type-mismatch",
            TensorError::UnsupportedElementType(_) => "unsupported-element-type",
            TensorError::NotOnHost { .. } => "not-on-host",
            TensorError::InvalidQuantization(_) => "invalid-quantization",
            TensorError::InvalidPlacement(_) => "invalid-tensor-placement",
            TensorError::InvalidNpy(_) => "invalid-npy",
            TensorError::Device(_) => "device-error",
        }
    }
}

#[derive(Debug)]
struct Inner {
    element: ElementType,
    shape: Box<[usize]>,
    strides: Box<[usize]>,
    offset: usize,
    storage: Storage,
    axis_names: Option<Arc<[Arc<str>]>>,
    quantization: Option<Arc<Quantization>>,
    placement: Option<Arc<TensorPlacement>>,
}

/// An immutable, shared tensor. Cloning is cheap.
#[derive(Clone, Debug)]
pub struct Tensor(Arc<Inner>);

/// The element count of `shape`, checked against the limits.
pub fn element_count(shape: &[usize], element: ElementType) -> Result<usize, TensorError> {
    if shape.len() > MAX_RANK {
        return Err(TensorError::RankTooLarge { rank: shape.len() });
    }
    let mut n: usize = 1;
    for &d in shape {
        n = n.checked_mul(d).ok_or(TensorError::TooLarge)?;
    }
    let bytes = (n as u64)
        .checked_mul(element.size() as u64)
        .ok_or(TensorError::TooLarge)?;
    if bytes > MAX_BYTES {
        return Err(TensorError::TooLarge);
    }
    Ok(n)
}

/// Row-major (C order) strides of `shape`, in elements.
pub fn contiguous_strides(shape: &[usize]) -> Vec<usize> {
    let mut strides = vec![0; shape.len()];
    let mut step = 1usize;
    for (i, &d) in shape.iter().enumerate().rev() {
        strides[i] = step;
        step = step.saturating_mul(d.max(1));
    }
    strides
}

/// The axis `axis` (negative counts from the end) of a tensor of `rank`.
pub fn resolve_axis(axis: i64, rank: usize) -> Result<usize, TensorError> {
    let resolved = if axis < 0 { axis + rank as i64 } else { axis };
    if resolved < 0 || resolved >= rank as i64 {
        return Err(TensorError::InvalidAxis { axis, rank });
    }
    Ok(resolved as usize)
}

/// The shape both shapes broadcast to (NumPy's rules).
pub fn broadcast_shapes(a: &[usize], b: &[usize]) -> Result<Vec<usize>, TensorError> {
    let rank = a.len().max(b.len());
    let mut out = vec![0; rank];
    for i in 0..rank {
        let da = if i + a.len() >= rank {
            a[i + a.len() - rank]
        } else {
            1
        };
        let db = if i + b.len() >= rank {
            b[i + b.len() - rank]
        } else {
            1
        };
        out[i] = match (da, db) {
            (x, y) if x == y => x,
            (1, y) => y,
            (x, 1) => x,
            _ => {
                return Err(TensorError::InvalidBroadcast {
                    a: a.to_vec(),
                    b: b.to_vec(),
                });
            }
        };
    }
    Ok(out)
}

impl Tensor {
    fn build(
        element: ElementType,
        shape: Vec<usize>,
        strides: Vec<usize>,
        offset: usize,
        storage: Storage,
    ) -> Result<Tensor, TensorError> {
        element_count(&shape, element)?;
        if strides.len() != shape.len() {
            return Err(TensorError::OutOfBounds);
        }
        let buffer_len = match &storage {
            Storage::Host(data) => {
                if data.element() != element {
                    return Err(TensorError::ElementTypeMismatch {
                        expected: element,
                        found: data.element(),
                    });
                }
                data.len()
            }
            Storage::Device(device) => (device.byte_len() / element.size() as u64) as usize,
        };
        // The largest reachable index must be inside the buffer.
        if shape.iter().all(|&d| d > 0) {
            let mut last = offset;
            for (&d, &s) in shape.iter().zip(&strides) {
                last = (d - 1)
                    .checked_mul(s)
                    .and_then(|x| last.checked_add(x))
                    .ok_or(TensorError::OutOfBounds)?;
            }
            if last >= buffer_len {
                return Err(TensorError::OutOfBounds);
            }
        } else if offset > buffer_len {
            return Err(TensorError::OutOfBounds);
        }
        Ok(Tensor(Arc::new(Inner {
            element,
            shape: shape.into(),
            strides: strides.into(),
            offset,
            storage,
            axis_names: None,
            quantization: None,
            placement: None,
        })))
    }

    /// A contiguous host tensor of `shape` holding `data` in C order.
    pub fn from_host(shape: &[usize], data: HostData) -> Result<Tensor, TensorError> {
        let element = data.element();
        let n = element_count(shape, element)?;
        if n != data.len() {
            return Err(TensorError::ShapeMismatch {
                shape: shape.to_vec(),
                expected: n,
                actual: data.len(),
            });
        }
        Self::build(
            element,
            shape.to_vec(),
            contiguous_strides(shape),
            0,
            Storage::Host(data),
        )
    }

    /// A contiguous tensor whose elements live on a backend's device.
    pub fn from_device(
        element: ElementType,
        shape: &[usize],
        buffer: Arc<dyn DeviceTensor>,
    ) -> Result<Tensor, TensorError> {
        let n = element_count(shape, element)?;
        let expected = n as u64 * element.size() as u64;
        if buffer.byte_len() != expected {
            return Err(TensorError::ShapeMismatch {
                shape: shape.to_vec(),
                expected: n,
                actual: (buffer.byte_len() / element.size() as u64) as usize,
            });
        }
        Self::build(
            element,
            shape.to_vec(),
            contiguous_strides(shape),
            0,
            Storage::Device(buffer),
        )
    }

    /// A tensor of zeros (false for bool).
    pub fn zeros(element: ElementType, shape: &[usize]) -> Result<Tensor, TensorError> {
        let n = element_count(shape, element)?;
        Self::from_host(shape, HostData::zeros(element, n))
    }

    /// The same view with other metadata.
    fn with_inner(&self, edit: impl FnOnce(&mut Inner)) -> Tensor {
        let mut inner = Inner {
            element: self.0.element,
            shape: self.0.shape.clone(),
            strides: self.0.strides.clone(),
            offset: self.0.offset,
            storage: self.0.storage.clone(),
            axis_names: self.0.axis_names.clone(),
            quantization: self.0.quantization.clone(),
            placement: self.0.placement.clone(),
        };
        edit(&mut inner);
        Tensor(Arc::new(inner))
    }

    /// Names the axes (`["batch", "channel", "height", "width"]`).
    pub fn with_axis_names(&self, names: Vec<Arc<str>>) -> Result<Tensor, TensorError> {
        if names.len() != self.rank() {
            return Err(TensorError::InvalidAxis {
                axis: names.len() as i64,
                rank: self.rank(),
            });
        }
        Ok(self.with_inner(|i| i.axis_names = Some(names.into())))
    }

    /// Attaches quantisation parameters; checks their count against the axis.
    pub fn with_quantization(&self, q: Quantization) -> Result<Tensor, TensorError> {
        let expected = match q.axis {
            None => 1,
            Some(axis) => *self.0.shape.get(axis).ok_or(TensorError::InvalidAxis {
                axis: axis as i64,
                rank: self.rank(),
            })?,
        };
        if q.scales.len() != expected || q.zero_points.len() != expected {
            return Err(TensorError::InvalidQuantization(format!(
                "{expected} scales and zero points are needed, {} and {} were given",
                q.scales.len(),
                q.zero_points.len()
            )));
        }
        if q.scales.iter().any(|s| !s.is_finite() || *s <= 0.0) {
            return Err(TensorError::InvalidQuantization(
                "scales must be finite and positive".into(),
            ));
        }
        Ok(self.with_inner(|i| i.quantization = Some(Arc::new(q))))
    }

    /// Records where the spatial axes lie (from an image).
    pub fn with_placement(&self, placement: TensorPlacement) -> Result<Tensor, TensorError> {
        if placement.height_axis >= self.rank()
            || placement.width_axis >= self.rank()
            || placement.height_axis == placement.width_axis
        {
            return Err(TensorError::InvalidPlacement(format!(
                "height axis {} and width axis {} must be two different axes of a rank-{} tensor",
                placement.height_axis,
                placement.width_axis,
                self.rank()
            )));
        }
        Ok(self.with_inner(|i| i.placement = Some(Arc::new(placement))))
    }

    /// The same tensor without a placement.
    pub fn without_placement(&self) -> Tensor {
        if self.0.placement.is_none() {
            return self.clone();
        }
        self.with_inner(|i| i.placement = None)
    }

    pub fn element(&self) -> ElementType {
        self.0.element
    }
    pub fn shape(&self) -> &[usize] {
        &self.0.shape
    }
    /// Whether both are the same tensor bit for bit, in host memory. Two
    /// layouts of the same values, and anything on a device, are not said to
    /// be the same.
    pub fn same_bits(&self, other: &Tensor) -> bool {
        match (&self.0.storage, &other.0.storage) {
            (Storage::Host(a), Storage::Host(b)) => {
                self.0.shape == other.0.shape
                    && self.0.strides == other.0.strides
                    && self.0.offset == other.0.offset
                    && a.same_bits(b)
            }
            _ => false,
        }
    }

    pub fn strides(&self) -> &[usize] {
        &self.0.strides
    }
    pub fn offset(&self) -> usize {
        self.0.offset
    }
    pub fn rank(&self) -> usize {
        self.0.shape.len()
    }
    /// Number of elements.
    pub fn len(&self) -> usize {
        self.0.shape.iter().product()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Bytes of the elements in view.
    pub fn byte_len(&self) -> u64 {
        self.len() as u64 * self.0.element.size() as u64
    }
    pub fn storage(&self) -> &Storage {
        &self.0.storage
    }
    pub fn axis_names(&self) -> Option<&[Arc<str>]> {
        self.0.axis_names.as_deref()
    }
    pub fn quantization(&self) -> Option<&Quantization> {
        self.0.quantization.as_deref()
    }
    pub fn placement(&self) -> Option<&TensorPlacement> {
        self.0.placement.as_deref()
    }
    /// The device name, or `None` on the host.
    pub fn device(&self) -> Option<&str> {
        match &self.0.storage {
            Storage::Host(_) => None,
            Storage::Device(d) => Some(d.device()),
        }
    }

    /// Whether the view is in C order without gaps (offset may be non-zero).
    pub fn is_contiguous(&self) -> bool {
        let mut step = 1usize;
        for (&d, &s) in self.0.shape.iter().zip(self.0.strides.iter()).rev() {
            if d != 1 && s != step {
                return false;
            }
            step = step.saturating_mul(d);
        }
        true
    }

    /// Whether two tensors share their buffer.
    pub fn shares_buffer_with(&self, other: &Tensor) -> bool {
        match (&self.0.storage, &other.0.storage) {
            (Storage::Host(a), Storage::Host(b)) => a.same_buffer(b),
            (Storage::Device(a), Storage::Device(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }

    fn host_buffer(&self) -> Result<&HostData, TensorError> {
        match &self.0.storage {
            Storage::Host(data) => Ok(data),
            Storage::Device(d) => Err(TensorError::NotOnHost {
                device: d.device().to_string(),
            }),
        }
    }

    /// The buffer index of every element, in C order.
    pub fn buffer_indices(&self) -> BufferIndices<'_> {
        let linear = self
            .is_contiguous()
            .then(|| (self.0.offset, self.0.offset + self.len()));
        BufferIndices {
            shape: &self.0.shape,
            strides: &self.0.strides,
            position: if linear.is_some() {
                Vec::new()
            } else {
                vec![0; self.0.shape.len()]
            },
            next: if self.is_empty() {
                None
            } else {
                Some(self.0.offset)
            },
            linear: linear.map(|(_, end)| end),
        }
    }

    /// The elements as a borrowed slice, when they lie contiguously on the
    /// host. Never copies: `None` otherwise (use [`Tensor::contiguous`]).
    pub fn as_host_slice(&self) -> Option<HostSlice<'_>> {
        if !self.is_contiguous() {
            return None;
        }
        let Storage::Host(data) = &self.0.storage else {
            return None;
        };
        let range = self.0.offset..self.0.offset + self.len();
        Some(match data {
            HostData::Bool(v) => HostSlice::Bool(&v[range]),
            HostData::U8(v) => HostSlice::U8(&v[range]),
            HostData::I8(v) => HostSlice::I8(&v[range]),
            HostData::U16(v) => HostSlice::U16(&v[range]),
            HostData::I16(v) => HostSlice::I16(&v[range]),
            HostData::U32(v) => HostSlice::U32(&v[range]),
            HostData::I32(v) => HostSlice::I32(&v[range]),
            HostData::U64(v) => HostSlice::U64(&v[range]),
            HostData::I64(v) => HostSlice::I64(&v[range]),
            HostData::F16(v) => HostSlice::F16(&v[range]),
            HostData::Bf16(v) => HostSlice::Bf16(&v[range]),
            HostData::F32(v) => HostSlice::F32(&v[range]),
            HostData::F64(v) => HostSlice::F64(&v[range]),
        })
    }

    /// The elements in C order as one buffer of exactly [`Tensor::len`]
    /// elements: shared when the view is the whole buffer, else copied.
    pub fn host_data(&self) -> Result<HostData, TensorError> {
        let data = match &self.0.storage {
            Storage::Host(data) => data.clone(),
            Storage::Device(d) => {
                let host = d.to_host()?;
                if host.element() != self.0.element {
                    return Err(TensorError::Device(format!(
                        "device `{}` returned {} elements for a {} tensor",
                        d.device(),
                        host.element(),
                        self.0.element
                    )));
                }
                host
            }
        };
        if self.is_contiguous() && self.0.offset == 0 && data.len() == self.len() {
            return Ok(data);
        }
        if let Storage::Device(_) = &self.0.storage {
            // Device views are contiguous from offset 0 (from_device).
            return Ok(data.gather(self.0.offset..self.0.offset + self.len()));
        }
        Ok(data.gather_lines(strided_lines(self.shape(), self.strides(), self.offset())))
    }

    /// The elements in C order as `f64`, each as [`Element::as_f64`].
    pub fn to_f64(&self) -> Result<Vec<f64>, TensorError> {
        fn all<T: Copy>(v: &[T], as_f64: impl Fn(T) -> f64) -> Vec<f64> {
            v.iter().map(|x| as_f64(*x)).collect()
        }
        let tensor = self.contiguous()?;
        Ok(match tensor.as_host_slice() {
            Some(HostSlice::Bool(v)) => all(v, |x| f64::from(u8::from(x))),
            Some(HostSlice::U8(v)) => all(v, f64::from),
            Some(HostSlice::I8(v)) => all(v, f64::from),
            Some(HostSlice::U16(v)) => all(v, f64::from),
            Some(HostSlice::I16(v)) => all(v, f64::from),
            Some(HostSlice::U32(v)) => all(v, f64::from),
            Some(HostSlice::I32(v)) => all(v, f64::from),
            Some(HostSlice::U64(v)) => all(v, |x| x as f64),
            Some(HostSlice::I64(v)) => all(v, |x| x as f64),
            Some(HostSlice::F16(v)) => all(v, |x| f64::from(f16_to_f32(x))),
            Some(HostSlice::Bf16(v)) => all(v, |x| f64::from(bf16_to_f32(x))),
            Some(HostSlice::F32(v)) => all(v, f64::from),
            Some(HostSlice::F64(v)) => v.to_vec(),
            None => Vec::new(),
        })
    }

    /// A contiguous host tensor with the same elements and metadata.
    pub fn contiguous(&self) -> Result<Tensor, TensorError> {
        if self.is_contiguous() && self.0.offset == 0 && self.host_buffer().is_ok() {
            return Ok(self.clone());
        }
        let data = self.host_data()?;
        let shape = self.0.shape.to_vec();
        let strides = contiguous_strides(&shape);
        let t = Self::build(self.0.element, shape, strides, 0, Storage::Host(data))?;
        let bytes = usize::try_from(t.byte_len()).unwrap_or(usize::MAX);
        crate::memory::copied(crate::memory::CopyKind::Materialized, bytes);
        Ok(t.with_inner(|i| {
            i.axis_names = self.0.axis_names.clone();
            i.quantization = self.0.quantization.clone();
            i.placement = self.0.placement.clone();
        }))
    }

    /// Element at `index` (one entry per axis).
    pub fn get(&self, index: &[usize]) -> Result<Element, TensorError> {
        if index.len() != self.rank() {
            return Err(TensorError::InvalidIndex(format!(
                "{} indices for a rank-{} tensor",
                index.len(),
                self.rank()
            )));
        }
        let mut at = self.0.offset;
        for (axis, (&i, (&d, &s))) in index
            .iter()
            .zip(self.0.shape.iter().zip(self.0.strides.iter()))
            .enumerate()
        {
            if i >= d {
                return Err(TensorError::InvalidIndex(format!(
                    "index {i} on axis {axis} of length {d}"
                )));
            }
            at += i * s;
        }
        self.host_buffer()?.get(at).ok_or(TensorError::OutOfBounds)
    }

    /// Up to `n` leading elements in C order.
    pub fn head(&self, n: usize) -> Result<Vec<Element>, TensorError> {
        let data = self.host_buffer()?;
        Ok(self
            .buffer_indices()
            .take(n)
            .filter_map(|i| data.get(i))
            .collect())
    }

    fn view(
        &self,
        shape: Vec<usize>,
        strides: Vec<usize>,
        offset: usize,
    ) -> Result<Tensor, TensorError> {
        let t = Self::build(
            self.0.element,
            shape,
            strides,
            offset,
            self.0.storage.clone(),
        )?;
        // Quantisation along an axis and placements are axis-bound: views
        // that move axes drop them; callers re-attach where defined.
        let keep_q = self
            .0
            .quantization
            .as_ref()
            .filter(|q| q.axis.is_none())
            .cloned();
        Ok(t.with_inner(|i| i.quantization = keep_q))
    }

    /// The same elements in another shape. One entry may be −1 (inferred).
    /// Shares the buffer when the view is contiguous, else copies first.
    pub fn reshape(&self, shape: &[i64]) -> Result<Tensor, TensorError> {
        let total = self.len();
        let mut inferred = None;
        let mut known: usize = 1;
        let mut out = Vec::with_capacity(shape.len());
        for (i, &d) in shape.iter().enumerate() {
            if d == -1 {
                if inferred.replace(i).is_some() {
                    return Err(TensorError::InvalidReshape(
                        "at most one dimension may be -1".into(),
                    ));
                }
                out.push(0);
            } else if d < 0 {
                return Err(TensorError::InvalidReshape(format!(
                    "dimension {d} is negative"
                )));
            } else {
                known = known.checked_mul(d as usize).ok_or(TensorError::TooLarge)?;
                out.push(d as usize);
            }
        }
        if let Some(i) = inferred {
            if known == 0 || total % known != 0 {
                return Err(TensorError::InvalidReshape(format!(
                    "{total} elements cannot be shaped as {shape:?}"
                )));
            }
            out[i] = total / known;
        } else if known != total {
            return Err(TensorError::InvalidReshape(format!(
                "{total} elements cannot be shaped as {shape:?}"
            )));
        }
        let base = if self.is_contiguous() {
            self.clone()
        } else {
            self.contiguous()?
        };
        let strides = contiguous_strides(&out);
        base.view(out, strides, base.0.offset)
    }

    /// The axes in the order `order` (a permutation of `0..rank`). A view.
    pub fn permute(&self, order: &[usize]) -> Result<Tensor, TensorError> {
        let rank = self.rank();
        let mut seen = vec![false; rank];
        if order.len() != rank {
            return Err(TensorError::InvalidReshape(format!(
                "a permutation of {rank} axes is needed, {order:?} has {}",
                order.len()
            )));
        }
        for &a in order {
            if a >= rank || std::mem::replace(&mut seen[a], true) {
                return Err(TensorError::InvalidReshape(format!(
                    "{order:?} is not a permutation of the axes 0..{rank}"
                )));
            }
        }
        let shape = order.iter().map(|&a| self.0.shape[a]).collect();
        let strides = order.iter().map(|&a| self.0.strides[a]).collect();
        let t = self.view(shape, strides, self.0.offset)?;
        let names = self
            .0
            .axis_names
            .as_ref()
            .map(|n| order.iter().map(|&a| n[a].clone()).collect::<Vec<_>>());
        let placement = self.0.placement.as_ref().and_then(|p| {
            let h = order.iter().position(|&a| a == p.height_axis)?;
            let w = order.iter().position(|&a| a == p.width_axis)?;
            Some(Arc::new(TensorPlacement {
                spatial: p.spatial.clone(),
                source: p.source,
                height_axis: h,
                width_axis: w,
            }))
        });
        Ok(t.with_inner(|i| {
            i.axis_names = names.map(Into::into);
            i.placement = placement;
        }))
    }

    /// Removes axes of length 1: `axes`, or all of them when empty.
    pub fn squeeze(&self, axes: &[i64]) -> Result<Tensor, TensorError> {
        let rank = self.rank();
        let mut drop = vec![false; rank];
        if axes.is_empty() {
            for (i, &d) in self.0.shape.iter().enumerate() {
                drop[i] = d == 1;
            }
        } else {
            for &a in axes {
                let a = resolve_axis(a, rank)?;
                if self.0.shape[a] != 1 {
                    return Err(TensorError::InvalidReshape(format!(
                        "axis {a} has length {}, not 1",
                        self.0.shape[a]
                    )));
                }
                drop[a] = true;
            }
        }
        self.keep_axes(&drop)
    }

    /// Inserts an axis of length 1 at `axis` (of the result; −1 = last).
    pub fn unsqueeze(&self, axis: i64) -> Result<Tensor, TensorError> {
        let at = resolve_axis(axis, self.rank() + 1)?;
        let mut shape = self.0.shape.to_vec();
        let mut strides = self.0.strides.to_vec();
        shape.insert(at, 1);
        strides.insert(at, 0);
        let t = self.view(shape, strides, self.0.offset)?;
        let names = self.0.axis_names.as_ref().map(|n| {
            let mut n = n.to_vec();
            n.insert(at, Arc::from(""));
            n
        });
        let placement = self.0.placement.as_ref().map(|p| {
            let shift = |a: usize| if a >= at { a + 1 } else { a };
            Arc::new(TensorPlacement {
                spatial: p.spatial.clone(),
                source: p.source,
                height_axis: shift(p.height_axis),
                width_axis: shift(p.width_axis),
            })
        });
        Ok(t.with_inner(|i| {
            i.axis_names = names.map(Into::into);
            i.placement = placement;
        }))
    }

    /// Drops the axes marked in `drop` (each of length 1), keeping names and
    /// a placement whose axes survive.
    fn keep_axes(&self, drop: &[bool]) -> Result<Tensor, TensorError> {
        let mut shape = Vec::new();
        let mut strides = Vec::new();
        let mut new_index = vec![usize::MAX; drop.len()];
        for (i, &d) in drop.iter().enumerate() {
            if !d {
                new_index[i] = shape.len();
                shape.push(self.0.shape[i]);
                strides.push(self.0.strides[i]);
            }
        }
        let t = self.view(shape, strides, self.0.offset)?;
        let names = self.0.axis_names.as_ref().map(|n| {
            n.iter()
                .zip(drop)
                .filter(|(_, d)| !**d)
                .map(|(n, _)| n.clone())
                .collect::<Vec<_>>()
        });
        let placement = self.0.placement.as_ref().and_then(|p| {
            let h = new_index[p.height_axis];
            let w = new_index[p.width_axis];
            (h != usize::MAX && w != usize::MAX).then(|| {
                Arc::new(TensorPlacement {
                    spatial: p.spatial.clone(),
                    source: p.source,
                    height_axis: h,
                    width_axis: w,
                })
            })
        });
        Ok(t.with_inner(|i| {
            i.axis_names = names.map(Into::into);
            i.placement = placement;
        }))
    }

    /// Elements `start, start + step, …` before `end` along `axis`, with
    /// Python's rules for negative and out-of-range bounds; `step ≥ 1`.
    /// A view. Slicing a spatial axis drops the placement (a crop would
    /// need its offset recorded; M6.5-E).
    pub fn slice(&self, axis: i64, start: i64, end: i64, step: i64) -> Result<Tensor, TensorError> {
        let axis = resolve_axis(axis, self.rank())?;
        if step < 1 {
            return Err(TensorError::InvalidIndex(format!(
                "step {step}: only positive steps are supported"
            )));
        }
        let len = self.0.shape[axis] as i64;
        let clamp = |v: i64| {
            let v = if v < 0 { v + len } else { v };
            v.clamp(0, len)
        };
        let (s, e) = (clamp(start), clamp(end));
        let count = if e > s {
            ((e - s) + step - 1) / step
        } else {
            0
        } as usize;
        let mut shape = self.0.shape.to_vec();
        let mut strides = self.0.strides.to_vec();
        let offset = if count > 0 {
            self.0.offset + s as usize * self.0.strides[axis]
        } else {
            self.0.offset
        };
        shape[axis] = count;
        strides[axis] = self.0.strides[axis] * step as usize;
        let spatial = self
            .0
            .placement
            .as_ref()
            .is_some_and(|p| p.height_axis == axis || p.width_axis == axis);
        let t = self.view(shape, strides, offset)?;
        Ok(t.with_inner(|i| {
            i.axis_names = self.0.axis_names.clone();
            if !spatial {
                i.placement = self.0.placement.clone();
            }
        }))
    }

    /// A view of `shape` that repeats this tensor along broadcast axes
    /// (stride 0). NumPy's rules; never copies.
    pub fn broadcast_to(&self, shape: &[usize]) -> Result<Tensor, TensorError> {
        let target = broadcast_shapes(self.shape(), shape)?;
        if target != shape {
            return Err(TensorError::InvalidBroadcast {
                a: self.shape().to_vec(),
                b: shape.to_vec(),
            });
        }
        let pad = shape.len() - self.rank();
        let mut strides = vec![0; shape.len()];
        for i in 0..self.rank() {
            strides[pad + i] = if self.0.shape[i] == 1 && shape[pad + i] != 1 {
                0
            } else {
                self.0.strides[i]
            };
        }
        self.view(shape.to_vec(), strides, self.0.offset)
    }

    /// Minimum, maximum, mean, standard deviation and the counts of NaN and
    /// infinite elements. Reads every element: computed on request only.
    pub fn statistics(&self) -> Result<TensorStatistics, TensorError> {
        let data = match &self.0.storage {
            Storage::Host(_) => None,
            Storage::Device(_) => Some(self.host_data()?),
        };
        let mut stats = TensorStatistics {
            count: self.len() as u64,
            ..TensorStatistics::default()
        };
        let (mut sum, mut sum_sq, mut finite) = (0.0f64, 0.0f64, 0u64);
        let mut min = f64::INFINITY;
        let mut max = f64::NEG_INFINITY;
        let mut visit = |v: f64| {
            if v.is_nan() {
                stats.nan += 1;
            } else if v.is_infinite() {
                stats.infinite += 1;
                min = min.min(v);
                max = max.max(v);
            } else {
                finite += 1;
                sum += v;
                sum_sq += v * v;
                min = min.min(v);
                max = max.max(v);
            }
        };
        match &data {
            Some(d) => (0..d.len())
                .filter_map(|i| d.get(i))
                .for_each(|e| visit(e.as_f64())),
            None => {
                let d = self.host_buffer()?;
                self.buffer_indices()
                    .filter_map(|i| d.get(i))
                    .for_each(|e| visit(e.as_f64()));
            }
        }
        if min <= max {
            stats.min = Some(min);
            stats.max = Some(max);
        }
        if finite > 0 {
            let mean = sum / finite as f64;
            stats.mean = Some(mean);
            stats.std_dev = Some((sum_sq / finite as f64 - mean * mean).max(0.0).sqrt());
        }
        Ok(stats)
    }

    /// A bounded look into the tensor for inspectors: the leading axes
    /// fixed at `index` (a batch, a channel …), statistics of what remains,
    /// and at most `limit` (≤ [`MAX_WINDOW`]) of its elements from `offset`
    /// in C order. A device tensor is copied to the host for it, and
    /// `transferred_bytes` says how much; nothing else is copied.
    pub fn window(
        &self,
        index: &[usize],
        offset: usize,
        limit: usize,
    ) -> Result<TensorWindow, TensorError> {
        if index.len() > self.rank() {
            return Err(TensorError::InvalidIndex(format!(
                "{} leading indices for a tensor of rank {}",
                index.len(),
                self.rank()
            )));
        }
        let transferred_bytes = match &self.0.storage {
            Storage::Device(_) => self.byte_len(),
            Storage::Host(_) => 0,
        };
        let mut selection = match &self.0.storage {
            Storage::Device(_) => Tensor::from_host(self.shape(), self.host_data()?)?,
            Storage::Host(_) => self.clone(),
        };
        for (axis, &i) in index.iter().enumerate() {
            let length = self.shape()[axis];
            if i >= length {
                return Err(TensorError::InvalidIndex(format!(
                    "index {i} on axis {axis} of length {length}"
                )));
            }
            let at = i as i64;
            selection = selection.slice(0, at, at + 1, 1)?.squeeze(&[0])?;
        }
        let statistics = selection.statistics()?;
        let histogram = selection.histogram(&statistics, HISTOGRAM_BINS)?;
        let total = selection.len();
        let limit = limit.min(MAX_WINDOW);
        let start = offset.min(total);
        let end = start.saturating_add(limit).min(total);
        let flat = if selection.is_contiguous() {
            selection.reshape(&[-1])?
        } else {
            selection.contiguous()?.reshape(&[-1])?
        };
        let values = if end > start {
            flat.slice(0, start as i64, end as i64, 1)?
                .head(end - start)?
                .into_iter()
                .map(Element::as_f64)
                .collect()
        } else {
            Vec::new()
        };
        Ok(TensorWindow {
            summary: self.summary(),
            index: index.iter().map(|&i| i as u64).collect(),
            shape: selection.shape().iter().map(|&d| d as u64).collect(),
            statistics,
            offset: start as u64,
            values,
            total: total as u64,
            truncated: end < total || start > 0,
            transferred_bytes,
            strides: self.strides().iter().map(|&s| s as u64).collect(),
            storage: self.storage_name(),
            histogram,
        })
    }

    /// Where the elements are, in words: `host` (contiguous), `host view`
    /// (strided, sharing another tensor's buffer) or `device <name>`.
    pub fn storage_name(&self) -> String {
        match (&self.0.storage, self.device()) {
            (Storage::Device(_), Some(device)) => format!("device {device}"),
            (Storage::Device(_), None) => "device".into(),
            (Storage::Host(_), _) if self.is_contiguous() => "host".into(),
            (Storage::Host(_), _) => "host view".into(),
        }
    }

    /// Counts of the finite elements in `bins` equal bins between the
    /// finite minimum and maximum of `statistics` (those of this tensor);
    /// NaN and infinities are counted by the statistics, not here.
    pub fn histogram(
        &self,
        statistics: &TensorStatistics,
        bins: usize,
    ) -> Result<TensorHistogram, TensorError> {
        let data = match &self.0.storage {
            Storage::Host(_) => None,
            Storage::Device(_) => Some(self.host_data()?),
        };
        let mut low = f64::INFINITY;
        let mut high = f64::NEG_INFINITY;
        let each = |visit: &mut dyn FnMut(f64)| -> Result<(), TensorError> {
            match &data {
                Some(d) => (0..d.len())
                    .filter_map(|i| d.get(i))
                    .for_each(|e| visit(e.as_f64())),
                None => {
                    let d = self.host_buffer()?;
                    self.buffer_indices()
                        .filter_map(|i| d.get(i))
                        .for_each(|e| visit(e.as_f64()));
                }
            }
            Ok(())
        };
        // The statistics' extremes include infinities: find the finite ones.
        if statistics.infinite == 0 {
            low = statistics.min.unwrap_or(f64::INFINITY);
            high = statistics.max.unwrap_or(f64::NEG_INFINITY);
        } else {
            each(&mut |v| {
                if v.is_finite() {
                    low = low.min(v);
                    high = high.max(v);
                }
            })?;
        }
        let bins = bins.max(1);
        let mut counts = vec![0u64; bins];
        if low <= high {
            let width = (high - low) / bins as f64;
            each(&mut |v| {
                if v.is_finite() {
                    let b = if width > 0.0 {
                        ((v - low) / width) as usize
                    } else {
                        0
                    };
                    counts[b.min(bins - 1)] += 1;
                }
            })?;
        }
        Ok(TensorHistogram {
            low: (low <= high).then_some(low),
            high: (low <= high).then_some(high),
            counts,
        })
    }

    /// The selection of `index` (leading axes fixed) as a picture when two
    /// axes remain (a feature map, a score map): at most `max_side` cells a
    /// side, each the mean of the finite elements of the block it covers
    /// (`block` × `block` elements), with the finite range for colouring.
    /// Only the selection is read.
    pub fn feature_map(&self, index: &[usize], max_side: usize) -> Result<FeatureMap, TensorError> {
        if index.len() + 2 != self.rank() {
            return Err(TensorError::InvalidIndex(format!(
                "a feature map needs two axes left: {} indices for a tensor of rank {}",
                index.len(),
                self.rank()
            )));
        }
        let mut selection = match &self.0.storage {
            Storage::Device(_) => Tensor::from_host(self.shape(), self.host_data()?)?,
            Storage::Host(_) => self.clone(),
        };
        for (axis, &i) in index.iter().enumerate() {
            let length = self.shape()[axis];
            if i >= length {
                return Err(TensorError::InvalidIndex(format!(
                    "index {i} on axis {axis} of length {length}"
                )));
            }
            let at = i as i64;
            selection = selection.slice(0, at, at + 1, 1)?.squeeze(&[0])?;
        }
        let (h, w) = (selection.shape()[0], selection.shape()[1]);
        let max_side = max_side.clamp(1, MAX_FEATURE_MAP_SIDE);
        let block = h.max(w).div_ceil(max_side).max(1);
        let (rows, cols) = (h.div_ceil(block), w.div_ceil(block));
        let mut sums = vec![0.0f64; rows * cols];
        let mut counts = vec![0u32; rows * cols];
        for y in 0..h {
            for x in 0..w {
                let v = selection.get(&[y, x])?.as_f64();
                if v.is_finite() {
                    let cell = (y / block) * cols + x / block;
                    sums[cell] += v;
                    counts[cell] += 1;
                }
            }
        }
        let values: Vec<f64> = sums
            .iter()
            .zip(&counts)
            .map(|(&s, &n)| if n > 0 { s / f64::from(n) } else { f64::NAN })
            .collect();
        let finite = values.iter().copied().filter(|v| v.is_finite());
        let low = finite.clone().fold(f64::INFINITY, f64::min);
        let high = finite.fold(f64::NEG_INFINITY, f64::max);
        Ok(FeatureMap {
            index: index.iter().map(|&i| i as u64).collect(),
            height: h as u64,
            width: w as u64,
            rows: rows as u64,
            cols: cols as u64,
            block: block as u64,
            low: (low <= high).then_some(low),
            high: (low <= high).then_some(high),
            values,
        })
    }

    /// The metadata-only description used in reports.
    pub fn summary(&self) -> TensorSummary {
        let preview = match &self.0.storage {
            Storage::Host(_) => self
                .head(SUMMARY_PREVIEW)
                .unwrap_or_default()
                .into_iter()
                .map(Element::as_f64)
                .collect(),
            Storage::Device(_) => Vec::new(),
        };
        TensorSummary {
            ty: core_types::TENSOR,
            element: self.0.element,
            shape: self.0.shape.iter().map(|&d| d as u64).collect(),
            bytes: self.byte_len(),
            device: self.device().map(str::to_string),
            axes: self
                .0
                .axis_names
                .as_ref()
                .map(|n| n.iter().map(|s| s.to_string()).collect())
                .unwrap_or_default(),
            frame: self
                .0
                .placement
                .as_ref()
                .map(|p| p.spatial.frame.to_string()),
            preview,
        }
    }

    /// The tensor as a NumPy `.npy` file (format 1.0, little-endian,
    /// C order). `bf16` has no NumPy type and is refused.
    pub fn to_npy(&self) -> Result<Vec<u8>, TensorError> {
        let descr = match self.0.element {
            ElementType::Bool => "|b1",
            ElementType::U8 => "|u1",
            ElementType::I8 => "|i1",
            ElementType::U16 => "<u2",
            ElementType::I16 => "<i2",
            ElementType::U32 => "<u4",
            ElementType::I32 => "<i4",
            ElementType::U64 => "<u8",
            ElementType::I64 => "<i8",
            ElementType::F16 => "<f2",
            ElementType::F32 => "<f4",
            ElementType::F64 => "<f8",
            ElementType::Bf16 => {
                return Err(TensorError::UnsupportedElementType(
                    "bf16 has no NumPy type code; cast to f32 before exporting".into(),
                ));
            }
        };
        let shape = match self.rank() {
            0 => "()".to_string(),
            1 => format!("({},)", self.0.shape[0]),
            _ => format!(
                "({})",
                self.0
                    .shape
                    .iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        };
        let mut header =
            format!("{{'descr': '{descr}', 'fortran_order': False, 'shape': {shape}, }}");
        // Magic (6) + version (2) + length (2) + header + '\n', padded to 64.
        let unpadded = 10 + header.len() + 1;
        header.push_str(&" ".repeat((64 - unpadded % 64) % 64));
        header.push('\n');
        let data = self.host_data()?;
        let mut out = Vec::with_capacity(10 + header.len() + self.byte_len() as usize);
        out.extend_from_slice(b"\x93NUMPY\x01\x00");
        out.extend_from_slice(&(header.len() as u16).to_le_bytes());
        out.extend_from_slice(header.as_bytes());
        match &data {
            HostData::Bool(v) => out.extend(v.iter().map(|&b| u8::from(b))),
            HostData::U8(v) => out.extend_from_slice(v),
            HostData::I8(v) => out.extend(v.iter().map(|x| x.to_le_bytes()[0])),
            HostData::U16(v) | HostData::F16(v) | HostData::Bf16(v) => v
                .iter()
                .for_each(|x| out.extend_from_slice(&x.to_le_bytes())),
            HostData::I16(v) => v
                .iter()
                .for_each(|x| out.extend_from_slice(&x.to_le_bytes())),
            HostData::U32(v) => v
                .iter()
                .for_each(|x| out.extend_from_slice(&x.to_le_bytes())),
            HostData::I32(v) => v
                .iter()
                .for_each(|x| out.extend_from_slice(&x.to_le_bytes())),
            HostData::U64(v) => v
                .iter()
                .for_each(|x| out.extend_from_slice(&x.to_le_bytes())),
            HostData::I64(v) => v
                .iter()
                .for_each(|x| out.extend_from_slice(&x.to_le_bytes())),
            HostData::F32(v) => v
                .iter()
                .for_each(|x| out.extend_from_slice(&x.to_le_bytes())),
            HostData::F64(v) => v
                .iter()
                .for_each(|x| out.extend_from_slice(&x.to_le_bytes())),
        }
        Ok(out)
    }

    /// Reads a NumPy `.npy` file of format 1.0 to 3.0 in C order with a
    /// little-endian (or byte-sized) numeric or bool type. Everything else
    /// (Fortran order, big-endian, objects, strings, structured types) is
    /// refused with `invalid-npy` or `unsupported-element-type`.
    pub fn from_npy(bytes: &[u8]) -> Result<Tensor, TensorError> {
        let bad = |m: &str| TensorError::InvalidNpy(m.to_string());
        if bytes.len() < 10 || &bytes[..6] != b"\x93NUMPY" {
            return Err(bad("the magic string is missing"));
        }
        let (header_len, start) = match bytes[6] {
            1 => (
                usize::from(u16::from_le_bytes([bytes[8], bytes[9]])),
                10usize,
            ),
            2 | 3 => {
                if bytes.len() < 12 {
                    return Err(bad("truncated header"));
                }
                let n = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
                (n as usize, 12)
            }
            v => return Err(bad(&format!("format version {v} is unknown"))),
        };
        let end = start
            .checked_add(header_len)
            .ok_or_else(|| bad("header length"))?;
        let header = bytes
            .get(start..end)
            .ok_or_else(|| bad("truncated header"))?;
        let header = std::str::from_utf8(header).map_err(|_| bad("header is not text"))?;
        let field = |key: &str| -> Result<&str, TensorError> {
            let at = header
                .find(&format!("'{key}'"))
                .ok_or_else(|| bad(&format!("no '{key}' in the header")))?;
            let rest = &header[at + key.len() + 2..];
            let colon = rest.find(':').ok_or_else(|| bad("malformed header"))?;
            Ok(rest[colon + 1..].trim_start())
        };
        let descr = field("descr")?;
        let descr = descr
            .strip_prefix('\'')
            .and_then(|d| d.split('\'').next())
            .ok_or_else(|| bad("descr is not a string"))?;
        if field("fortran_order")?.starts_with("True") {
            return Err(bad("Fortran order is not supported"));
        }
        let shape_text = field("shape")?;
        let shape_text = shape_text
            .strip_prefix('(')
            .and_then(|s| s.split(')').next())
            .ok_or_else(|| bad("shape is not a tuple"))?;
        let mut shape = Vec::new();
        for part in shape_text
            .split(',')
            .map(str::trim)
            .filter(|p| !p.is_empty())
        {
            shape.push(
                part.parse::<usize>()
                    .map_err(|_| bad("shape is not numbers"))?,
            );
        }
        let element = match descr {
            "|b1" => ElementType::Bool,
            "|u1" | "<u1" => ElementType::U8,
            "|i1" | "<i1" => ElementType::I8,
            "<u2" => ElementType::U16,
            "<i2" => ElementType::I16,
            "<u4" => ElementType::U32,
            "<i4" => ElementType::I32,
            "<u8" => ElementType::U64,
            "<i8" => ElementType::I64,
            "<f2" => ElementType::F16,
            "<f4" => ElementType::F32,
            "<f8" => ElementType::F64,
            other => {
                return Err(TensorError::UnsupportedElementType(format!(
                    "NumPy type `{other}` is not supported (little-endian numbers and bool only)"
                )));
            }
        };
        let n = element_count(&shape, element)?;
        let payload = &bytes[end..];
        if payload.len() != n * element.size() {
            return Err(bad(&format!(
                "{} data bytes for {n} elements of {element}",
                payload.len()
            )));
        }
        fn read<const N: usize, T>(p: &[u8], f: impl Fn([u8; N]) -> T) -> Vec<T> {
            p.chunks_exact(N)
                .map(|c| {
                    let mut a = [0u8; N];
                    a.copy_from_slice(c);
                    f(a)
                })
                .collect()
        }
        let data = match element {
            ElementType::Bool => {
                if payload.iter().any(|&b| b > 1) {
                    return Err(bad("a bool element is neither 0 nor 1"));
                }
                HostData::Bool(payload.iter().map(|&b| b == 1).collect::<Vec<_>>().into())
            }
            ElementType::U8 => HostData::U8(payload.to_vec().into()),
            ElementType::I8 => HostData::I8(read(payload, i8::from_le_bytes).into()),
            ElementType::U16 => HostData::U16(read(payload, u16::from_le_bytes).into()),
            ElementType::I16 => HostData::I16(read(payload, i16::from_le_bytes).into()),
            ElementType::U32 => HostData::U32(read(payload, u32::from_le_bytes).into()),
            ElementType::I32 => HostData::I32(read(payload, i32::from_le_bytes).into()),
            ElementType::U64 => HostData::U64(read(payload, u64::from_le_bytes).into()),
            ElementType::I64 => HostData::I64(read(payload, i64::from_le_bytes).into()),
            ElementType::F16 => HostData::F16(read(payload, u16::from_le_bytes).into()),
            ElementType::F32 => HostData::F32(read(payload, f32::from_le_bytes).into()),
            ElementType::F64 => HostData::F64(read(payload, f64::from_le_bytes).into()),
            ElementType::Bf16 => unreachable_bf16()?,
        };
        Tensor::from_host(&shape, data)
    }
}

fn unreachable_bf16() -> Result<HostData, TensorError> {
    Err(TensorError::UnsupportedElementType(
        "bf16 cannot come from a NumPy file".into(),
    ))
}

/// The buffer indices of the elements of a view of `shape` with `strides`
/// starting at `offset`, in C order. With other strides than a tensor's
/// own (zero on some axes, say), it maps each element to an index of
/// another layout, as reductions do.
pub fn strided_indices<'a>(
    shape: &'a [usize],
    strides: &'a [usize],
    offset: usize,
) -> BufferIndices<'a> {
    BufferIndices {
        shape,
        strides,
        position: vec![0; shape.len()],
        next: if shape.contains(&0) {
            None
        } else {
            Some(offset)
        },
        linear: None,
    }
}

/// The same walk line by line: where each line along the last axis starts, with
/// the length and the stride all of them share. An inner loop over a line is
/// many times faster than asking for every element's place.
pub fn strided_lines<'a>(shape: &'a [usize], strides: &'a [usize], offset: usize) -> Lines<'a> {
    let last = shape.len().saturating_sub(1);
    Lines {
        starts: strided_indices(&shape[..last], &strides[..last], offset),
        length: shape.last().copied().unwrap_or(1),
        stride: strides.last().copied().unwrap_or(1),
        count: shape.iter().product(),
    }
}

/// The lines of a layout ([`strided_lines`]).
#[derive(Clone)]
pub struct Lines<'a> {
    pub starts: BufferIndices<'a>,
    pub length: usize,
    pub stride: usize,
    /// The elements of all lines.
    count: usize,
}

/// Iterator over the buffer indices of a tensor's elements in C order.
pub struct BufferIndices<'a> {
    shape: &'a [usize],
    strides: &'a [usize],
    position: Vec<usize>,
    next: Option<usize>,
    /// For a contiguous view: the end of its range, walked linearly.
    linear: Option<usize>,
}

impl Iterator for BufferIndices<'_> {
    type Item = usize;
    fn next(&mut self) -> Option<usize> {
        let current = self.next?;
        if let Some(end) = self.linear {
            self.next = (current + 1 < end).then_some(current + 1);
            return Some(current);
        }
        // Advance the position like an odometer.
        let mut at = current;
        let mut axis = self.shape.len();
        loop {
            if axis == 0 {
                self.next = None;
                break;
            }
            axis -= 1;
            self.position[axis] += 1;
            at += self.strides[axis];
            if self.position[axis] < self.shape[axis] {
                self.next = Some(at);
                break;
            }
            at -= self.strides[axis] * self.position[axis];
            self.position[axis] = 0;
        }
        Some(current)
    }
}

impl Clone for BufferIndices<'_> {
    fn clone(&self) -> Self {
        BufferIndices {
            shape: self.shape,
            strides: self.strides,
            position: self.position.clone(),
            next: self.next,
            linear: self.linear,
        }
    }
}

/// Statistics of a tensor's elements (as `f64`).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct TensorStatistics {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub count: u64,
    /// Smallest and largest non-NaN element (infinities included).
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// Mean and population standard deviation of the finite elements.
    pub mean: Option<f64>,
    pub std_dev: Option<f64>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub nan: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub infinite: u64,
}

/// A bounded look into a tensor ([`Tensor::window`]).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TensorWindow {
    /// The whole tensor.
    pub summary: TensorSummary,
    /// The fixed leading indices.
    #[cfg_attr(feature = "ts", ts(type = "Array<number>"))]
    pub index: Vec<u64>,
    /// The shape of what remains.
    #[cfg_attr(feature = "ts", ts(type = "Array<number>"))]
    pub shape: Vec<u64>,
    /// Of what remains, not of the whole tensor.
    pub statistics: TensorStatistics,
    /// Where `values` start, in C order within what remains.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub offset: u64,
    /// At most [`MAX_WINDOW`] elements (NaN is `null` in JSON).
    #[cfg_attr(feature = "ts", ts(type = "Array<number | null>"))]
    pub values: Vec<f64>,
    /// Elements in what remains.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub total: u64,
    /// `values` is not all of what remains.
    pub truncated: bool,
    /// Bytes copied from a device to read it; 0 on the host.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub transferred_bytes: u64,
    /// Element strides of the whole tensor, per axis (C order: the last is
    /// 1 when contiguous).
    #[cfg_attr(feature = "ts", ts(type = "Array<number>"))]
    pub strides: Vec<u64>,
    /// Where the elements are ([`Tensor::storage_name`]).
    pub storage: String,
    /// Of the finite elements of what remains ([`HISTOGRAM_BINS`] bins).
    pub histogram: TensorHistogram,
}

/// Bins of [`TensorWindow::histogram`].
pub const HISTOGRAM_BINS: usize = 32;
/// Largest side of a [`FeatureMap`], in cells.
pub const MAX_FEATURE_MAP_SIDE: usize = 256;

/// Counts of finite elements in equal bins from `low` to `high`.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TensorHistogram {
    /// Absent when no element is finite.
    pub low: Option<f64>,
    pub high: Option<f64>,
    #[cfg_attr(feature = "ts", ts(type = "Array<number>"))]
    pub counts: Vec<u64>,
}

/// A two-axis selection as a picture ([`Tensor::feature_map`]).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FeatureMap {
    /// The fixed leading indices.
    #[cfg_attr(feature = "ts", ts(type = "Array<number>"))]
    pub index: Vec<u64>,
    /// The selection's size in elements.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub height: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub width: u64,
    /// The picture's size in cells.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub rows: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub cols: u64,
    /// Elements a cell side covers.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub block: u64,
    /// The finite range of the cells.
    pub low: Option<f64>,
    pub high: Option<f64>,
    /// Row by row; a cell with no finite element is NaN (`null` in JSON).
    #[cfg_attr(feature = "ts", ts(type = "Array<number | null>"))]
    pub values: Vec<f64>,
}

/// What reports say about a tensor: metadata and a bounded preview.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TensorSummary {
    #[serde(rename = "type")]
    pub ty: TypeId,
    pub element: ElementType,
    #[cfg_attr(feature = "ts", ts(type = "Array<number>"))]
    pub shape: Vec<u64>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    /// The device holding the elements; absent on the host.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub device: Option<String>,
    /// Axis names, where known.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
    pub axes: Vec<String>,
    /// The frame of the spatial axes, for a tensor placed like an image.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub frame: Option<String>,
    /// Up to eight leading elements in C order (NaN is `null` in JSON).
    #[cfg_attr(feature = "ts", ts(type = "Array<number | null>"))]
    pub preview: Vec<f64>,
}

impl fmt::Display for Tensor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "tensor {} {:?}", self.0.element, self.0.shape)?;
        if let Some(device) = self.device() {
            write!(f, " on {device}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iota(shape: &[usize]) -> Tensor {
        let n: usize = shape.iter().product();
        Tensor::from_host(shape, HostData::from((0..n as i32).collect::<Vec<_>>())).unwrap()
    }

    fn ints(t: &Tensor) -> Vec<i64> {
        t.head(usize::MAX)
            .unwrap()
            .into_iter()
            .map(|e| match e {
                Element::Int(v) => v,
                other => panic!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn half_precision_round_trips_and_rounds_to_even() {
        for bits in [
            0u16, 0x8000, 0x3c00, 0xc000, 0x7bff, 0x0001, 0x03ff, 0x0400, 0x7c00, 0xfc00,
        ] {
            assert_eq!(f32_to_f16(f16_to_f32(bits)), bits, "{bits:#06x}");
        }
        assert_eq!(f16_to_f32(0x3c00), 1.0);
        assert_eq!(f16_to_f32(0x0001), 2f32.powi(-24));
        assert_eq!(f16_to_f32(0x7bff), 65504.0);
        assert!(f16_to_f32(0x7e00).is_nan());
        // 1 + 2^-11 lies halfway between 1 and 1 + 2^-10: ties to even (1).
        assert_eq!(f32_to_f16(1.0 + 2f32.powi(-11)), 0x3c00);
        assert_eq!(f32_to_f16(1.0 + 3.0 * 2f32.powi(-11)), 0x3c02);
        assert_eq!(f32_to_f16(65520.0), 0x7c00, "overflow is infinity");
        assert_eq!(f32_to_f16(1e-9), 0);
        assert!(f16_to_f32(f32_to_f16(f32::NAN)).is_nan());
        assert_eq!(bf16_to_f32(f32_to_bf16(1.0)), 1.0);
        assert_eq!(
            f32_to_bf16(1.0 + 2f32.powi(-8)),
            f32_to_bf16(1.0),
            "ties to even"
        );
        assert!(bf16_to_f32(f32_to_bf16(f32::NAN)).is_nan());
    }

    #[test]
    fn construction_checks_shape_rank_and_size() {
        let err = Tensor::from_host(&[2, 3], HostData::from(vec![0f32; 5])).unwrap_err();
        assert_eq!(err.code(), "shape-mismatch");
        let err = Tensor::zeros(ElementType::U8, &[1; 17]).unwrap_err();
        assert_eq!(err.code(), "rank-too-large");
        let err = Tensor::zeros(ElementType::F32, &[1 << 20, 1 << 11]).unwrap_err();
        assert_eq!(err.code(), "tensor-too-large");
        let err = Tensor::zeros(ElementType::U8, &[usize::MAX, 2]).unwrap_err();
        assert_eq!(err.code(), "tensor-too-large");
        let empty = Tensor::zeros(ElementType::F32, &[0, 3]).unwrap();
        assert_eq!(empty.len(), 0);
        assert!(empty.head(4).unwrap().is_empty());
        let scalar = Tensor::from_host(&[], HostData::from(vec![7i64])).unwrap();
        assert_eq!(scalar.get(&[]).unwrap(), Element::Int(7));
    }

    #[test]
    fn views_share_the_buffer_and_index_correctly() {
        let t = iota(&[2, 3, 4]);
        let p = t.permute(&[2, 0, 1]).unwrap();
        assert!(p.shares_buffer_with(&t));
        assert_eq!(p.shape(), &[4, 2, 3]);
        assert!(!p.is_contiguous());
        assert!(p.as_host_slice().is_none(), "never a silent copy");
        assert_eq!(p.get(&[3, 1, 2]).unwrap(), t.get(&[1, 2, 3]).unwrap());
        let s = t.slice(2, 1, 4, 2).unwrap();
        assert_eq!(s.shape(), &[2, 3, 2]);
        assert_eq!(ints(&s)[..4], [1, 3, 5, 7]);
        let s = t.slice(1, -1, 99, 1).unwrap();
        assert_eq!(ints(&s), [8, 9, 10, 11, 20, 21, 22, 23]);
        assert_eq!(t.slice(0, 2, 1, 1).unwrap().len(), 0);
        let r = t.reshape(&[6, -1]).unwrap();
        assert!(r.shares_buffer_with(&t));
        assert_eq!(r.shape(), &[6, 4]);
        assert_eq!(t.reshape(&[5, -1]).unwrap_err().code(), "invalid-reshape");
        // Reshaping a non-contiguous view copies once.
        let rp = p.reshape(&[-1]).unwrap();
        assert!(!rp.shares_buffer_with(&t));
        assert_eq!(ints(&rp)[..4], [0, 4, 8, 12]);
        let u = t.unsqueeze(0).unwrap().squeeze(&[]).unwrap();
        assert_eq!(u.shape(), &[2, 3, 4]);
        assert_eq!(t.squeeze(&[0]).unwrap_err().code(), "invalid-reshape");
        let b = iota(&[3, 1]).broadcast_to(&[2, 3, 4]).unwrap();
        assert_eq!(b.get(&[1, 2, 3]).unwrap(), Element::Int(2));
        assert_eq!(
            iota(&[3]).broadcast_to(&[4]).unwrap_err().code(),
            "invalid-broadcast"
        );
        assert_eq!(t.permute(&[0, 0, 1]).unwrap_err().code(), "invalid-reshape");
        assert_eq!(t.get(&[2, 0, 0]).unwrap_err().code(), "invalid-index");
    }

    #[test]
    fn contiguous_slices_are_borrowed_without_copy() {
        let t = Tensor::from_host(&[2, 2], HostData::from(vec![1f32, 2.0, 3.0, 4.0])).unwrap();
        let row = t.slice(0, 1, 2, 1).unwrap();
        let Some(HostSlice::F32(s)) = row.as_host_slice() else {
            panic!()
        };
        assert_eq!(s, &[3.0, 4.0]);
        let HostData::F32(d) = row.host_data().unwrap() else {
            panic!()
        };
        assert_eq!(&d[..], &[3.0, 4.0]);
    }

    #[test]
    fn a_histogram_counts_finite_elements_in_equal_bins() {
        let t = Tensor::from_host(
            &[6],
            HostData::from(vec![0.0f64, 1.0, 1.0, 4.0, f64::NAN, f64::INFINITY]),
        )
        .unwrap();
        let s = t.statistics().unwrap();
        let h = t.histogram(&s, 4).unwrap();
        // Finite range 0..4 (the infinity is left out), width 1.
        assert_eq!((h.low, h.high), (Some(0.0), Some(4.0)));
        assert_eq!(h.counts, vec![1, 2, 0, 1]);
        let w = t.window(&[], 0, 2).unwrap();
        assert_eq!(w.histogram.counts.iter().sum::<u64>(), 4);
        assert_eq!((w.strides.clone(), w.storage.as_str()), (vec![1], "host"));
    }

    #[test]
    fn a_feature_map_averages_blocks_of_the_selection_only() {
        // [2, 4, 4]: channel 1 holds 0..16; blocks of 2 × 2.
        let values: Vec<f32> = (0..32).map(|v| v as f32 - 16.0).collect();
        let t = Tensor::from_host(&[2, 4, 4], HostData::from(values)).unwrap();
        let map = t.feature_map(&[1], 2).unwrap();
        assert_eq!(
            (map.rows, map.cols, map.block, map.height, map.width),
            (2, 2, 2, 4, 4)
        );
        // Cell (0,0) averages 0, 1, 4, 5.
        assert_eq!(map.values, vec![2.5, 4.5, 10.5, 12.5]);
        assert_eq!((map.low, map.high), (Some(2.5), Some(12.5)));
        let window = t.window(&[1], 0, 4).unwrap();
        assert_eq!(window.strides, vec![16, 4, 1]);
        assert_eq!(t.feature_map(&[], 2).unwrap_err().code(), "invalid-index");
        assert_eq!(t.feature_map(&[2], 2).unwrap_err().code(), "invalid-index");
    }

    #[test]
    fn statistics_count_nan_and_infinity_apart() {
        let t = Tensor::from_host(
            &[5],
            HostData::from(vec![1.0f64, 3.0, f64::NAN, f64::INFINITY, 2.0]),
        )
        .unwrap();
        let s = t.statistics().unwrap();
        assert_eq!((s.count, s.nan, s.infinite), (5, 1, 1));
        assert_eq!(s.min, Some(1.0));
        assert_eq!(s.max, Some(f64::INFINITY));
        assert_eq!(s.mean, Some(2.0));
        assert!((s.std_dev.unwrap() - (2.0f64 / 3.0).sqrt()).abs() < 1e-12);
        let s = Tensor::zeros(ElementType::F32, &[0])
            .unwrap()
            .statistics()
            .unwrap();
        assert_eq!((s.min, s.mean), (None, None));
    }

    #[test]
    fn npy_round_trips_every_numpy_type() {
        let cases: Vec<HostData> = vec![
            vec![true, false, true].into(),
            vec![0u8, 128, 255].into(),
            vec![-128i8, 0, 127].into(),
            vec![0u16, 1, 65535].into(),
            vec![-32768i16, 0, 32767].into(),
            vec![0u32, 7, u32::MAX].into(),
            vec![i32::MIN, 0, i32::MAX].into(),
            vec![0u64, 9, u64::MAX].into(),
            vec![i64::MIN, 0, i64::MAX].into(),
            HostData::F16(vec![0x3c00, 0x8000, 0x7c00].into()),
            vec![1.5f32, -0.0, f32::INFINITY].into(),
            vec![1e300f64, -2.5, 0.0].into(),
        ];
        for data in cases {
            let t = Tensor::from_host(&[1, 3], data).unwrap();
            let bytes = t.to_npy().unwrap();
            assert_eq!(
                (bytes.len() - t.byte_len() as usize) % 64,
                0,
                "header aligned"
            );
            let back = Tensor::from_npy(&bytes).unwrap();
            assert_eq!(back.element(), t.element());
            assert_eq!(back.shape(), t.shape());
            assert_eq!(back.head(3).unwrap(), t.head(3).unwrap());
        }
        let bf = Tensor::from_host(&[1], HostData::Bf16(vec![0].into())).unwrap();
        assert_eq!(bf.to_npy().unwrap_err().code(), "unsupported-element-type");
    }

    /// An `.npy` file with `header` (the dictionary) written out by hand
    /// from the format specification, followed by `payload`.
    fn npy(header: &str, payload: &[u8]) -> Vec<u8> {
        let mut file = b"\x93NUMPY\x01\x00".to_vec();
        let mut header = header.to_string();
        while (10 + header.len() + 1) % 64 != 0 {
            header.push(' ');
        }
        header.push('\n');
        file.extend_from_slice(&(header.len() as u16).to_le_bytes());
        file.extend_from_slice(header.as_bytes());
        file.extend_from_slice(payload);
        file
    }

    #[test]
    fn npy_from_numpy_bytes_and_malformed_files() {
        // What np.save writes for np.arange(6, dtype='<f4').reshape(2, 3).
        let payload: Vec<u8> = (0..6).flat_map(|i| (i as f32).to_le_bytes()).collect();
        let file = npy(
            "{'descr': '<f4', 'fortran_order': False, 'shape': (2, 3), }",
            &payload,
        );
        let t = Tensor::from_npy(&file).unwrap();
        assert_eq!(t.shape(), &[2, 3]);
        assert_eq!(t.get(&[1, 2]).unwrap(), Element::Float(5.0));
        let code = |bytes: &[u8]| Tensor::from_npy(bytes).unwrap_err().code();
        assert_eq!(code(&file[..file.len() - 1]), "invalid-npy");
        assert_eq!(code(b"\x93NUMPY"), "invalid-npy");
        assert_eq!(code(&file[1..]), "invalid-npy");
        let fortran = npy(
            "{'descr': '<f4', 'fortran_order': True, 'shape': (2, 3), }",
            &payload,
        );
        assert_eq!(code(&fortran), "invalid-npy");
        let big_endian = npy(
            "{'descr': '>f4', 'fortran_order': False, 'shape': (2, 3), }",
            &payload,
        );
        assert_eq!(code(&big_endian), "unsupported-element-type");
        let object = npy(
            "{'descr': '|O', 'fortran_order': False, 'shape': (2, 3), }",
            &payload,
        );
        assert_eq!(code(&object), "unsupported-element-type");
        let huge = npy(
            "{'descr': '<f4', 'fortran_order': False, 'shape': (99999999999, 9), }",
            &payload,
        );
        assert_eq!(code(&huge), "tensor-too-large");
        let not_bool = npy(
            "{'descr': '|b1', 'fortran_order': False, 'shape': (2,), }",
            &[0, 2],
        );
        assert_eq!(code(&not_bool), "invalid-npy");
        let scalar = npy(
            "{'descr': '<i8', 'fortran_order': False, 'shape': (), }",
            &7i64.to_le_bytes(),
        );
        assert_eq!(
            Tensor::from_npy(&scalar).unwrap().get(&[]).unwrap(),
            Element::Int(7)
        );
    }

    #[test]
    fn placement_follows_axis_moves_and_is_dropped_by_spatial_slices() {
        let t = iota(&[4, 5, 3])
            .with_placement(TensorPlacement {
                spatial: ImageSpatial::at("part", 10.0, 20.0),
                source: Some(7),
                height_axis: 0,
                width_axis: 1,
            })
            .unwrap();
        let chw = t.permute(&[2, 0, 1]).unwrap();
        let p = chw.placement().unwrap();
        assert_eq!((p.height_axis, p.width_axis), (1, 2));
        let nchw = chw.unsqueeze(0).unwrap();
        assert_eq!(nchw.placement().unwrap().height_axis, 2);
        assert!(nchw.slice(1, 0, 1, 1).unwrap().placement().is_some());
        assert!(nchw.slice(3, 1, 3, 1).unwrap().placement().is_none());
        assert_eq!(nchw.summary().frame.as_deref(), Some("part"));
    }

    #[derive(Debug)]
    struct FakeDevice(Vec<f32>);
    impl DeviceTensor for FakeDevice {
        fn backend(&self) -> &str {
            "test"
        }
        fn device(&self) -> &str {
            "fake:0"
        }
        fn byte_len(&self) -> u64 {
            self.0.len() as u64 * 4
        }
        fn to_host(&self) -> Result<HostData, TensorError> {
            Ok(self.0.clone().into())
        }
    }

    #[test]
    fn device_tensors_are_opaque_until_copied() {
        let d = Arc::new(FakeDevice(vec![1.0, 2.0, 3.0, 4.0]));
        let t = Tensor::from_device(ElementType::F32, &[2, 2], d.clone()).unwrap();
        assert_eq!(t.device(), Some("fake:0"));
        assert_eq!(t.get(&[0, 0]).unwrap_err().code(), "not-on-host");
        assert!(t.as_host_slice().is_none());
        let s = t.summary();
        assert!(s.preview.is_empty(), "no transfer for a summary");
        assert_eq!(s.device.as_deref(), Some("fake:0"));
        let host = t.contiguous().unwrap();
        assert_eq!(host.get(&[1, 1]).unwrap(), Element::Float(4.0));
        assert_eq!(t.statistics().unwrap().max, Some(4.0));
        let err = Tensor::from_device(ElementType::F32, &[3], d).unwrap_err();
        assert_eq!(err.code(), "shape-mismatch");
    }

    #[test]
    fn a_window_fixes_leading_axes_and_returns_a_bounded_slice() {
        // [2, 3, 4]: element (b, c, i) = 100b + 10c + i.
        let mut v = Vec::new();
        for b in 0..2 {
            for c in 0..3 {
                for i in 0..4 {
                    v.push((100 * b + 10 * c + i) as f32);
                }
            }
        }
        let t = Tensor::from_host(&[2, 3, 4], HostData::from(v)).unwrap();
        // Batch 1, channel 2: 120..=123; mean 121.5.
        let w = t.window(&[1, 2], 0, 100).unwrap();
        assert_eq!(
            (w.shape.clone(), w.values.clone()),
            (vec![4], vec![120.0, 121.0, 122.0, 123.0])
        );
        assert_eq!(
            (w.statistics.min, w.statistics.max, w.statistics.mean),
            (Some(120.0), Some(123.0), Some(121.5))
        );
        assert!(!w.truncated && w.transferred_bytes == 0);
        // Batch 0: 12 elements, offset 5, limit 3 → 11, 12, 13.
        let w = t.window(&[0], 5, 3).unwrap();
        assert_eq!(
            (w.shape.clone(), w.values.clone(), w.total, w.truncated),
            (vec![3, 4], vec![11.0, 12.0, 13.0], 12, true)
        );
        // A permuted (non-contiguous) view reads in its own C order.
        let p = t.permute(&[2, 1, 0]).unwrap();
        assert_eq!(p.window(&[3, 1], 0, 10).unwrap().values, [13.0, 113.0]);
        // Never more than MAX_WINDOW, and bad indices are refused.
        let big = Tensor::zeros(ElementType::U8, &[10_000]).unwrap();
        assert_eq!(
            big.window(&[], 0, usize::MAX).unwrap().values.len(),
            MAX_WINDOW
        );
        assert_eq!(t.window(&[2], 0, 1).unwrap_err().code(), "invalid-index");
        assert_eq!(
            t.window(&[0, 0, 0, 0], 0, 1).unwrap_err().code(),
            "invalid-index"
        );
    }

    #[test]
    fn lines_visit_the_elements_in_the_order_of_the_indices() {
        let t = Tensor::from_host(
            &[3, 4, 5],
            (0..60).map(|v| v as f32).collect::<Vec<_>>().into(),
        )
        .unwrap();
        let views = [
            t.clone(),
            t.permute(&[2, 0, 1]).unwrap(),
            t.slice(1, 1, 4, 2).unwrap().permute(&[1, 2, 0]).unwrap(),
            t.slice(2, 3, 3, 1).unwrap(),
            t.slice(0, 0, 1, 1)
                .unwrap()
                .broadcast_to(&[2, 4, 5])
                .unwrap(),
            Tensor::from_host(&[], vec![7.0f32].into()).unwrap(),
        ];
        for view in views {
            let one_by_one: Vec<f64> = (view.buffer_indices())
                .map(|i| view.host_buffer().unwrap().get(i).unwrap().as_f64())
                .collect();
            assert_eq!(view.to_f64().unwrap(), one_by_one, "{:?}", view.shape());
            assert_eq!(one_by_one.len(), view.len());
        }
    }
}
