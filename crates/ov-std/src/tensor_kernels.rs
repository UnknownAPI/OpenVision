//! Backend-independent tensor arithmetic (ADR 0046, docs/tensors.md).
//!
//! Rules: binary operations need equal element types (a cast is an
//! explicit node); shapes broadcast as in NumPy; integer arithmetic is
//! checked (`integer-overflow`, `division-by-zero`); floats follow IEEE 754;
//! `f16` and `bf16` compute in `f32` and round once.

use ov_core::tensor::{
    Element, ElementType, HostData, Tensor, TensorError, bf16_to_f32, broadcast_shapes,
    contiguous_strides, f16_to_f32, f32_to_bf16, f32_to_f16, resolve_axis, strided_indices,
    strided_lines,
};
use ov_core::{CancellationToken, NodeError};

pub fn terr(e: TensorError) -> NodeError {
    NodeError::invalid_input(e.to_string()).with_code(e.code())
}

fn unsupported(op: &str, element: ElementType) -> NodeError {
    NodeError::invalid_input(format!("`{op}` is not defined for {element} tensors"))
        .with_code("unsupported-element-type")
}

/// The tensor with its elements on the host (device tensors are copied).
pub fn on_host(t: &Tensor) -> Result<Tensor, NodeError> {
    if t.device().is_some() {
        t.contiguous().map_err(terr)
    } else {
        Ok(t.clone())
    }
}

fn host(t: &Tensor) -> Result<&HostData, NodeError> {
    match t.storage() {
        ov_core::Storage::Host(d) => Ok(d),
        ov_core::Storage::Device(_) => Err(NodeError::internal(
            "a tensor kernel received a device tensor (call on_host first)",
        )),
    }
}

/// Checks the cancellation token every 2^16 elements.
struct Ticker<'a> {
    cancel: &'a CancellationToken,
    n: usize,
}

impl Ticker<'_> {
    fn tick(&mut self) -> Result<(), NodeError> {
        self.n += 1;
        if self.n & 0xffff == 0 && self.cancel.is_cancelled() {
            return Err(NodeError::cancelled());
        }
        Ok(())
    }

    /// Before `n` elements worked on in one go.
    fn skip(&mut self, n: usize) -> Result<(), NodeError> {
        let before = self.n >> 16;
        self.n += n;
        if self.n >> 16 != before && self.cancel.is_cancelled() {
            return Err(NodeError::cancelled());
        }
        Ok(())
    }
}

/// Arithmetic of one element type.
pub trait Num: Copy + PartialOrd + Send + Sync + 'static {
    fn add(self, o: Self) -> Option<Self>;
    fn sub(self, o: Self) -> Option<Self>;
    fn mul(self, o: Self) -> Option<Self>;
    /// `Err(code)` for a division by zero or an overflow.
    fn div(self, o: Self) -> Result<Self, &'static str>;
    fn abs(self) -> Option<Self>;
    fn is_nan(self) -> bool;
}

macro_rules! int_num {
    ($($t:ty),*) => {$(
        impl Num for $t {
            fn add(self, o: Self) -> Option<Self> { self.checked_add(o) }
            fn sub(self, o: Self) -> Option<Self> { self.checked_sub(o) }
            fn mul(self, o: Self) -> Option<Self> { self.checked_mul(o) }
            fn div(self, o: Self) -> Result<Self, &'static str> {
                if o == 0 { return Err("division-by-zero"); }
                self.checked_div(o).ok_or("integer-overflow")
            }
            #[allow(unused_comparisons)]
            fn abs(self) -> Option<Self> {
                if self < 0 { (0 as $t).checked_sub(self) } else { Some(self) }
            }
            fn is_nan(self) -> bool { false }
        }
    )*};
}
int_num!(u8, i8, u16, i16, u32, i32, u64, i64);

macro_rules! float_num {
    ($($t:ty),*) => {$(
        impl Num for $t {
            fn add(self, o: Self) -> Option<Self> { Some(self + o) }
            fn sub(self, o: Self) -> Option<Self> { Some(self - o) }
            fn mul(self, o: Self) -> Option<Self> { Some(self * o) }
            fn div(self, o: Self) -> Result<Self, &'static str> { Ok(self / o) }
            fn abs(self) -> Option<Self> { Some(<$t>::abs(self)) }
            fn is_nan(self) -> bool { <$t>::is_nan(self) }
        }
    )*};
}
float_num!(f32, f64);

/// An elementwise operation of two tensors of one element type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Minimum,
    Maximum,
}

impl BinaryOp {
    pub fn name(self) -> &'static str {
        match self {
            BinaryOp::Add => "add",
            BinaryOp::Subtract => "subtract",
            BinaryOp::Multiply => "multiply",
            BinaryOp::Divide => "divide",
            BinaryOp::Minimum => "minimum",
            BinaryOp::Maximum => "maximum",
        }
    }

    fn apply<T: Num>(self, a: T, b: T) -> Result<T, &'static str> {
        let overflow = "integer-overflow";
        match self {
            BinaryOp::Add => a.add(b).ok_or(overflow),
            BinaryOp::Subtract => a.sub(b).ok_or(overflow),
            BinaryOp::Multiply => a.mul(b).ok_or(overflow),
            BinaryOp::Divide => a.div(b),
            // NaN propagates (IEEE 754-2019 minimum/maximum).
            BinaryOp::Minimum => Ok(if a.is_nan() || b.is_nan() {
                if a.is_nan() { a } else { b }
            } else if b < a {
                b
            } else {
                a
            }),
            BinaryOp::Maximum => Ok(if a.is_nan() || b.is_nan() {
                if a.is_nan() { a } else { b }
            } else if b > a {
                b
            } else {
                a
            }),
        }
    }
}

fn arith_error(code: &'static str, op: &str) -> NodeError {
    let what = match code {
        "division-by-zero" => "an integer division by zero",
        _ => "an integer result outside the element type's range",
    };
    NodeError::invalid_input(format!("`{op}` produced {what}")).with_code(code)
}

/// Both tensors broadcast to their common shape, as views on the host.
pub fn broadcast_pair(a: &Tensor, b: &Tensor) -> Result<(Tensor, Tensor), NodeError> {
    let shape = broadcast_shapes(a.shape(), b.shape()).map_err(terr)?;
    let a = on_host(a)?.broadcast_to(&shape).map_err(terr)?;
    let b = on_host(b)?.broadcast_to(&shape).map_err(terr)?;
    Ok((a, b))
}

fn same_element(a: &Tensor, b: &Tensor) -> Result<(), NodeError> {
    if a.element() != b.element() {
        return Err(terr(TensorError::ElementTypeMismatch {
            expected: a.element(),
            found: b.element(),
        }));
    }
    Ok(())
}

fn zip_map<T: Num, U>(
    a: &Tensor,
    x: &[T],
    b: &Tensor,
    y: &[T],
    ticker: &mut Ticker<'_>,
    mut f: impl FnMut(T, T) -> Result<U, NodeError>,
) -> Result<Vec<U>, NodeError> {
    let mut out = Vec::with_capacity(a.len());
    // Fast path: both contiguous with the same shape.
    if a.is_contiguous() && b.is_contiguous() && a.shape() == b.shape() {
        let xs = &x[a.offset()..a.offset() + a.len()];
        let ys = &y[b.offset()..b.offset() + b.len()];
        for (xs, ys) in xs.chunks(1 << 16).zip(ys.chunks(1 << 16)) {
            ticker.skip(xs.len())?;
            for (&p, &q) in xs.iter().zip(ys) {
                out.push(f(p, q)?);
            }
        }
        return Ok(out);
    }
    let left = strided_lines(a.shape(), a.strides(), a.offset());
    let right = strided_lines(b.shape(), b.strides(), b.offset());
    for (i, j) in left.starts.zip(right.starts) {
        ticker.skip(left.length)?;
        if left.stride == 1 && right.stride == 0 && left.length > 0 {
            // A line of one side against one number of the other.
            let q = y[j];
            for &p in &x[i..i + left.length] {
                out.push(f(p, q)?);
            }
        } else {
            for k in 0..left.length {
                out.push(f(x[i + k * left.stride], y[j + k * right.stride])?);
            }
        }
    }
    Ok(out)
}

/// Converts a half-precision tensor to `f32` (contiguous, same shape).
fn widen_half(t: &Tensor) -> Result<Tensor, NodeError> {
    let data = t.host_data().map_err(terr)?;
    let v: Vec<f32> = match &data {
        HostData::F16(v) => v.iter().map(|&b| f16_to_f32(b)).collect(),
        HostData::Bf16(v) => v.iter().map(|&b| bf16_to_f32(b)).collect(),
        _ => return Ok(t.clone()),
    };
    Tensor::from_host(t.shape(), v.into()).map_err(terr)
}

/// Rounds `f32` values to `element` (`f16`, `bf16` or `f32`).
fn narrow(element: ElementType, v: Vec<f32>) -> HostData {
    match element {
        ElementType::F16 => HostData::F16(v.into_iter().map(f32_to_f16).collect::<Vec<_>>().into()),
        ElementType::Bf16 => {
            HostData::Bf16(v.into_iter().map(f32_to_bf16).collect::<Vec<_>>().into())
        }
        _ => v.into(),
    }
}

/// `f64` values as `element`, rounded once (floats only).
pub fn floats_as(element: ElementType, v: Vec<f64>) -> HostData {
    match element {
        ElementType::F64 => v.into(),
        e => narrow(e, v.into_iter().map(|x| x as f32).collect()),
    }
}

/// `a op b` elementwise with broadcasting.
pub fn binary(
    op: BinaryOp,
    a: &Tensor,
    b: &Tensor,
    cancel: &CancellationToken,
) -> Result<Tensor, NodeError> {
    same_element(a, b)?;
    let element = a.element();
    let (a, b) = if matches!(element, ElementType::F16 | ElementType::Bf16) {
        (widen_half(&on_host(a)?)?, widen_half(&on_host(b)?)?)
    } else {
        (a.clone(), b.clone())
    };
    let (a, b) = broadcast_pair(&a, &b)?;
    let shape = a.shape().to_vec();
    let mut ticker = Ticker { cancel, n: 0 };
    macro_rules! run {
        ($x:expr, $y:expr) => {
            zip_map(&a, $x, &b, $y, &mut ticker, |p, q| {
                op.apply(p, q).map_err(|c| arith_error(c, op.name()))
            })?
        };
    }
    let data: HostData = match (host(&a)?, host(&b)?) {
        (HostData::U8(x), HostData::U8(y)) => run!(x, y).into(),
        (HostData::I8(x), HostData::I8(y)) => run!(x, y).into(),
        (HostData::U16(x), HostData::U16(y)) => run!(x, y).into(),
        (HostData::I16(x), HostData::I16(y)) => run!(x, y).into(),
        (HostData::U32(x), HostData::U32(y)) => run!(x, y).into(),
        (HostData::I32(x), HostData::I32(y)) => run!(x, y).into(),
        (HostData::U64(x), HostData::U64(y)) => run!(x, y).into(),
        (HostData::I64(x), HostData::I64(y)) => run!(x, y).into(),
        (HostData::F32(x), HostData::F32(y)) => narrow(element, run!(x, y)),
        (HostData::F64(x), HostData::F64(y)) => run!(x, y).into(),
        _ => return Err(unsupported(op.name(), element)),
    };
    Tensor::from_host(&shape, data).map_err(terr)
}

/// A comparison of two tensors, elementwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comparison {
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

impl Comparison {
    pub fn parse(s: &str) -> Comparison {
        match s {
            "not_equal" => Comparison::NotEqual,
            "less" => Comparison::Less,
            "less_equal" => Comparison::LessEqual,
            "greater" => Comparison::Greater,
            "greater_equal" => Comparison::GreaterEqual,
            _ => Comparison::Equal,
        }
    }

    /// IEEE semantics: every comparison with NaN is false except `!=`.
    fn test<T: PartialOrd>(self, a: T, b: T) -> bool {
        match self {
            Comparison::Equal => a == b,
            Comparison::NotEqual => a != b,
            Comparison::Less => a < b,
            Comparison::LessEqual => a <= b,
            Comparison::Greater => a > b,
            Comparison::GreaterEqual => a >= b,
        }
    }
}

/// A bool tensor: `a cmp b` elementwise with broadcasting.
pub fn compare(
    cmp: Comparison,
    a: &Tensor,
    b: &Tensor,
    cancel: &CancellationToken,
) -> Result<Tensor, NodeError> {
    same_element(a, b)?;
    let element = a.element();
    let (a, b) = if matches!(element, ElementType::F16 | ElementType::Bf16) {
        (widen_half(&on_host(a)?)?, widen_half(&on_host(b)?)?)
    } else {
        (a.clone(), b.clone())
    };
    let (a, b) = broadcast_pair(&a, &b)?;
    let shape = a.shape().to_vec();
    let mut ticker = Ticker { cancel, n: 0 };
    macro_rules! run {
        ($x:expr, $y:expr) => {
            zip_map(&a, $x, &b, $y, &mut ticker, |p, q| Ok(cmp.test(p, q)))?
        };
    }
    let out: Vec<bool> = match (host(&a)?, host(&b)?) {
        (HostData::U8(x), HostData::U8(y)) => run!(x, y),
        (HostData::I8(x), HostData::I8(y)) => run!(x, y),
        (HostData::U16(x), HostData::U16(y)) => run!(x, y),
        (HostData::I16(x), HostData::I16(y)) => run!(x, y),
        (HostData::U32(x), HostData::U32(y)) => run!(x, y),
        (HostData::I32(x), HostData::I32(y)) => run!(x, y),
        (HostData::U64(x), HostData::U64(y)) => run!(x, y),
        (HostData::I64(x), HostData::I64(y)) => run!(x, y),
        (HostData::F32(x), HostData::F32(y)) => run!(x, y),
        (HostData::F64(x), HostData::F64(y)) => run!(x, y),
        (HostData::Bool(x), HostData::Bool(y)) => {
            if !matches!(cmp, Comparison::Equal | Comparison::NotEqual) {
                return Err(unsupported("ordering", ElementType::Bool));
            }
            a.buffer_indices()
                .zip(b.buffer_indices())
                .map(|(i, j)| cmp.test(x[i], y[j]))
                .collect()
        }
        _ => return Err(unsupported("compare", element)),
    };
    Tensor::from_host(&shape, out.into()).map_err(terr)
}

/// `condition ? a : b` elementwise with broadcasting of all three.
pub fn select(condition: &Tensor, a: &Tensor, b: &Tensor) -> Result<Tensor, NodeError> {
    if condition.element() != ElementType::Bool {
        return Err(terr(TensorError::ElementTypeMismatch {
            expected: ElementType::Bool,
            found: condition.element(),
        }));
    }
    same_element(a, b)?;
    let shape = broadcast_shapes(condition.shape(), a.shape())
        .and_then(|s| broadcast_shapes(&s, b.shape()))
        .map_err(terr)?;
    let c = on_host(condition)?.broadcast_to(&shape).map_err(terr)?;
    let a = on_host(a)?.broadcast_to(&shape).map_err(terr)?;
    let b = on_host(b)?.broadcast_to(&shape).map_err(terr)?;
    let HostData::Bool(cv) = host(&c)? else {
        return Err(unsupported("select", c.element()));
    };
    // The index of every element in a or b, chosen by the condition; then
    // a gather from the chosen side keeps the element type exact.
    let picks: Vec<(bool, usize)> = c
        .buffer_indices()
        .zip(a.buffer_indices().zip(b.buffer_indices()))
        .map(|(ci, (ai, bi))| if cv[ci] { (true, ai) } else { (false, bi) })
        .collect();
    let (ad, bd) = (host(&a)?, host(&b)?);
    macro_rules! pick {
        ($x:expr, $y:expr) => {
            picks
                .iter()
                .map(|&(left, i)| if left { $x[i] } else { $y[i] })
                .collect::<Vec<_>>()
                .into()
        };
    }
    let data = match (ad, bd) {
        (HostData::Bool(x), HostData::Bool(y)) => HostData::Bool(pick!(x, y)),
        (HostData::U8(x), HostData::U8(y)) => HostData::U8(pick!(x, y)),
        (HostData::I8(x), HostData::I8(y)) => HostData::I8(pick!(x, y)),
        (HostData::U16(x), HostData::U16(y)) => HostData::U16(pick!(x, y)),
        (HostData::I16(x), HostData::I16(y)) => HostData::I16(pick!(x, y)),
        (HostData::U32(x), HostData::U32(y)) => HostData::U32(pick!(x, y)),
        (HostData::I32(x), HostData::I32(y)) => HostData::I32(pick!(x, y)),
        (HostData::U64(x), HostData::U64(y)) => HostData::U64(pick!(x, y)),
        (HostData::I64(x), HostData::I64(y)) => HostData::I64(pick!(x, y)),
        (HostData::F16(x), HostData::F16(y)) => HostData::F16(pick!(x, y)),
        (HostData::Bf16(x), HostData::Bf16(y)) => HostData::Bf16(pick!(x, y)),
        (HostData::F32(x), HostData::F32(y)) => HostData::F32(pick!(x, y)),
        (HostData::F64(x), HostData::F64(y)) => HostData::F64(pick!(x, y)),
        _ => return Err(unsupported("select", a.element())),
    };
    Tensor::from_host(&shape, data).map_err(terr)
}

/// Applies `f` to every element of a float tensor (computed in `f64` for
/// `f64`, in `f32` otherwise) and keeps the element type.
pub fn map_float(
    op: &str,
    t: &Tensor,
    cancel: &CancellationToken,
    f32f: impl Fn(f32) -> f32,
    f64f: impl Fn(f64) -> f64,
) -> Result<Tensor, NodeError> {
    let element = t.element();
    if !element.is_float() {
        return Err(NodeError::invalid_input(format!(
            "`{op}` needs a float tensor, not {element}; cast it first"
        ))
        .with_code("unsupported-element-type"));
    }
    let t = widen_half(&on_host(t)?)?;
    let mut ticker = Ticker { cancel, n: 0 };
    let data = match host(&t)? {
        HostData::F32(v) => {
            let mut out = Vec::with_capacity(t.len());
            if t.is_contiguous() {
                for chunk in v[t.offset()..t.offset() + t.len()].chunks(1 << 16) {
                    ticker.n = (1 << 16) - 1;
                    ticker.tick()?;
                    out.extend(chunk.iter().map(|&x| f32f(x)));
                }
            } else {
                for i in t.buffer_indices() {
                    ticker.tick()?;
                    out.push(f32f(v[i]));
                }
            }
            narrow(element, out)
        }
        HostData::F64(v) => {
            let mut out = Vec::with_capacity(t.len());
            for i in t.buffer_indices() {
                ticker.tick()?;
                out.push(f64f(v[i]));
            }
            out.into()
        }
        _ => return Err(unsupported(op, element)),
    };
    keep_placement(t.shape(), data, &t)
}

/// A new contiguous tensor of `shape` with `data`, keeping the axis names
/// and placement of `like` (an elementwise result of it).
pub fn keep_placement(shape: &[usize], data: HostData, like: &Tensor) -> Result<Tensor, NodeError> {
    let mut out = Tensor::from_host(shape, data).map_err(terr)?;
    if let Some(names) = like.axis_names() {
        out = out.with_axis_names(names.to_vec()).map_err(terr)?;
    }
    if let Some(p) = like.placement() {
        out = out.with_placement(p.clone()).map_err(terr)?;
    }
    Ok(out)
}

/// `|x|`, checked for integers (`i8::MIN` overflows).
pub fn abs(t: &Tensor, cancel: &CancellationToken) -> Result<Tensor, NodeError> {
    if t.element().is_float() {
        return map_float("abs", t, cancel, f32::abs, f64::abs);
    }
    let t = on_host(t)?;
    macro_rules! run {
        ($v:expr) => {
            t.buffer_indices()
                .map(|i| Num::abs($v[i]).ok_or_else(|| arith_error("integer-overflow", "abs")))
                .collect::<Result<Vec<_>, _>>()?
                .into()
        };
    }
    let data: HostData = match host(&t)? {
        HostData::U8(v) => run!(v),
        HostData::I8(v) => run!(v),
        HostData::U16(v) => run!(v),
        HostData::I16(v) => run!(v),
        HostData::U32(v) => run!(v),
        HostData::I32(v) => run!(v),
        HostData::U64(v) => run!(v),
        HostData::I64(v) => run!(v),
        _ => return Err(unsupported("abs", t.element())),
    };
    keep_placement(t.shape(), data, &t)
}

/// Converts every element to `target`. Float to integer rounds to nearest,
/// ties to even. Out-of-range values (and infinities) are an error
/// (`out-of-range`) unless `saturate`; NaN to an integer type is always
/// an error. To `bool` is refused: compare instead.
pub fn cast(
    t: &Tensor,
    target: ElementType,
    saturate: bool,
    cancel: &CancellationToken,
) -> Result<Tensor, NodeError> {
    if t.element() == target {
        return Ok(t.clone());
    }
    if target == ElementType::Bool {
        return Err(NodeError::invalid_input(
            "a cast to bool is not defined: use a comparison or a threshold",
        )
        .with_code("unsupported-element-type"));
    }
    let t = on_host(t)?;
    let data_ref = host(&t)?;
    // Fast path: contiguous u8 to f32 (the usual image preprocessing).
    if let (HostData::U8(v), ElementType::F32) = (data_ref, target)
        && t.is_contiguous()
    {
        let out: Vec<f32> = v[t.offset()..t.offset() + t.len()]
            .iter()
            .map(|&b| f32::from(b))
            .collect();
        return keep_placement(t.shape(), out.into(), &t);
    }
    let out_of_range = |e: Element| {
        NodeError::invalid_input(format!(
            "{} does not fit in {target}; pass saturate to clamp it",
            match e {
                Element::Float(f) => f.to_string(),
                Element::Int(i) => i.to_string(),
                Element::UInt(u) => u.to_string(),
                Element::Bool(b) => b.to_string(),
            }
        ))
        .with_code("out-of-range")
    };
    let mut ticker = Ticker { cancel, n: 0 };
    let n = t.len();
    let data: HostData = if let Some((lo, hi)) = target.integer_range() {
        // One element to an integer of the target's range, checked.
        let to_int = |e: Element| -> Result<i128, NodeError> {
            let v: i128 = match e {
                Element::Bool(b) => i128::from(b),
                Element::Int(v) => i128::from(v),
                Element::UInt(v) => i128::from(v),
                Element::Float(f) if f.is_nan() => {
                    return Err(
                        NodeError::invalid_input(format!("NaN has no value in {target}"))
                            .with_code("out-of-range"),
                    );
                }
                Element::Float(f) => {
                    let r = f.round_ties_even();
                    if r < lo as f64 {
                        lo - 1
                    } else if r > hi as f64 {
                        hi + 1
                    } else {
                        r as i128
                    }
                }
            };
            if v < lo || v > hi {
                if !saturate {
                    return Err(out_of_range(e));
                }
                return Ok(v.clamp(lo, hi));
            }
            Ok(v)
        };
        macro_rules! ints {
            ($t:ty) => {{
                let mut out: Vec<$t> = Vec::with_capacity(n);
                for i in t.buffer_indices() {
                    ticker.tick()?;
                    let e = data_ref.get(i).unwrap_or(Element::Int(0));
                    out.push(to_int(e)? as $t);
                }
                out.into()
            }};
        }
        match target {
            ElementType::U8 => ints!(u8),
            ElementType::I8 => ints!(i8),
            ElementType::U16 => ints!(u16),
            ElementType::I16 => ints!(i16),
            ElementType::U32 => ints!(u32),
            ElementType::I32 => ints!(i32),
            ElementType::U64 => ints!(u64),
            _ => ints!(i64),
        }
    } else {
        // bf16 rounds to infinity just above its largest finite value.
        let limit = match target {
            ElementType::F16 => 65504.0,
            ElementType::Bf16 => f64::from(bf16_to_f32(0x7f7f)),
            ElementType::F32 => f64::from(f32::MAX),
            _ => f64::MAX,
        };
        let to_float = |e: Element| -> Result<f64, NodeError> {
            let v = e.as_f64();
            let overflows = v.is_finite()
                && match target {
                    ElementType::F16 => f16_to_f32(f32_to_f16(v as f32)).is_infinite(),
                    ElementType::Bf16 => bf16_to_f32(f32_to_bf16(v as f32)).is_infinite(),
                    ElementType::F32 => (v as f32).is_infinite(),
                    _ => false,
                };
            if overflows {
                if !saturate {
                    return Err(out_of_range(e));
                }
                return Ok(limit.copysign(v));
            }
            Ok(v)
        };
        if target == ElementType::F64 {
            let mut out: Vec<f64> = Vec::with_capacity(n);
            for i in t.buffer_indices() {
                ticker.tick()?;
                out.push(to_float(data_ref.get(i).unwrap_or(Element::Float(0.0)))?);
            }
            out.into()
        } else {
            let mut out: Vec<f32> = Vec::with_capacity(n);
            for i in t.buffer_indices() {
                ticker.tick()?;
                out.push(to_float(data_ref.get(i).unwrap_or(Element::Float(0.0)))? as f32);
            }
            narrow(target, out)
        }
    };
    keep_placement(t.shape(), data, &t)
}

/// A reduction over some axes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reduction {
    Sum,
    Mean,
    Min,
    Max,
    StdDev,
}

impl Reduction {
    pub fn parse(s: &str) -> Reduction {
        match s {
            "mean" => Reduction::Mean,
            "min" => Reduction::Min,
            "max" => Reduction::Max,
            "std_dev" => Reduction::StdDev,
            _ => Reduction::Sum,
        }
    }
}

/// Which axes are reduced, the output with every axis (reduced ones of
/// length 1) and the output shape returned.
type ReducedShape = (Vec<bool>, Vec<usize>, Vec<usize>);

/// The axes to reduce (all when `axes` is empty) and the output shape.
fn reduced_shape(t: &Tensor, axes: &[i64], keep_dims: bool) -> Result<ReducedShape, NodeError> {
    let rank = t.rank();
    let mut reduce = vec![axes.is_empty(); rank];
    for &a in axes {
        let a = resolve_axis(a, rank).map_err(terr)?;
        if std::mem::replace(&mut reduce[a], true) {
            return Err(
                NodeError::invalid_input(format!("axis {a} is listed twice"))
                    .with_code("invalid-axis"),
            );
        }
    }
    // Output with every axis (reduced ones of length 1) for indexing, and
    // the shape returned.
    let full: Vec<usize> = t
        .shape()
        .iter()
        .zip(&reduce)
        .map(|(&d, &r)| if r { 1 } else { d })
        .collect();
    let shape = if keep_dims {
        full.clone()
    } else {
        t.shape()
            .iter()
            .zip(&reduce)
            .filter(|(_, r)| !**r)
            .map(|(&d, _)| d)
            .collect()
    };
    Ok((reduce, full, shape))
}

/// Calls `f(value, output index)` for every element of `t` in C order,
/// with the value read as `f64` (integers above 2^53 round; exact integer
/// sums use [`for_each_int`]).
fn for_each_float(
    t: &Tensor,
    data: &HostData,
    full: &[usize],
    reduce: &[bool],
    ticker: &mut Ticker<'_>,
    mut f: impl FnMut(f64, usize),
) -> Result<(), NodeError> {
    let out_strides: Vec<usize> = contiguous_strides(full)
        .iter()
        .zip(reduce)
        .map(|(&s, &r)| if r { 0 } else { s })
        .collect();
    let from = strided_lines(t.shape(), t.strides(), t.offset());
    let to = strided_lines(t.shape(), &out_strides, 0);
    macro_rules! run {
        ($v:expr) => {
            run!($v, |x| x as f64)
        };
        ($v:expr, $read:expr) => {
            for (i, o) in from.starts.zip(to.starts) {
                ticker.skip(from.length)?;
                for k in 0..from.length {
                    f($read($v[i + k * from.stride]), o + k * to.stride);
                }
            }
        };
    }
    match data {
        HostData::F32(v) => run!(v),
        HostData::F64(v) => run!(v),
        HostData::U8(v) => run!(v),
        HostData::I8(v) => run!(v),
        HostData::U16(v) => run!(v),
        HostData::I16(v) => run!(v),
        HostData::U32(v) => run!(v),
        HostData::I32(v) => run!(v),
        HostData::U64(v) => run!(v),
        HostData::I64(v) => run!(v),
        HostData::F16(v) => run!(v, |x| f64::from(f16_to_f32(x))),
        HostData::Bf16(v) => run!(v, |x| f64::from(bf16_to_f32(x))),
        HostData::Bool(_) => return Err(unsupported("reduce", ElementType::Bool)),
    }
    Ok(())
}

/// Like [`for_each_float`] with exact integer values.
fn for_each_int(
    t: &Tensor,
    data: &HostData,
    full: &[usize],
    reduce: &[bool],
    ticker: &mut Ticker<'_>,
    mut f: impl FnMut(i128, usize),
) -> Result<(), NodeError> {
    let out_strides: Vec<usize> = contiguous_strides(full)
        .iter()
        .zip(reduce)
        .map(|(&s, &r)| if r { 0 } else { s })
        .collect();
    let from = strided_lines(t.shape(), t.strides(), t.offset());
    let to = strided_lines(t.shape(), &out_strides, 0);
    macro_rules! run {
        ($v:expr) => {
            for (i, o) in from.starts.zip(to.starts) {
                ticker.skip(from.length)?;
                for k in 0..from.length {
                    f(i128::from($v[i + k * from.stride]), o + k * to.stride);
                }
            }
        };
    }
    match data {
        HostData::U8(v) => run!(v),
        HostData::I8(v) => run!(v),
        HostData::U16(v) => run!(v),
        HostData::I16(v) => run!(v),
        HostData::U32(v) => run!(v),
        HostData::I32(v) => run!(v),
        HostData::U64(v) => run!(v),
        HostData::I64(v) => run!(v),
        _ => return Err(unsupported("integer reduction", t.element())),
    }
    Ok(())
}

/// Sum, mean, minimum, maximum or standard deviation over `axes`.
/// Element types of the result: sum of integers → `i64` (`u64` for
/// `u64`), checked; mean and standard deviation of integers → `f64`;
/// otherwise the input's. Floats accumulate in `f64`; NaN propagates.
pub fn reduce(
    t: &Tensor,
    op: Reduction,
    axes: &[i64],
    keep_dims: bool,
    cancel: &CancellationToken,
) -> Result<Tensor, NodeError> {
    let element = t.element();
    if element == ElementType::Bool {
        return Err(unsupported("reduce", element));
    }
    let t = on_host(t)?;
    let (reduce, full, shape) = reduced_shape(&t, axes, keep_dims)?;
    let n_out: usize = full.iter().product();
    if matches!(op, Reduction::Min | Reduction::Max) && t.is_empty() && n_out > 0 {
        return Err(
            NodeError::invalid_input("the minimum or maximum of no elements is undefined")
                .with_code("empty-reduction"),
        );
    }
    let data = host(&t)?;
    let mut ticker = Ticker { cancel, n: 0 };
    let result: HostData = match op {
        Reduction::Sum | Reduction::Min | Reduction::Max if element.is_integer() => {
            let mut acc: Vec<Option<i128>> = vec![None; n_out];
            for_each_int(&t, data, &full, &reduce, &mut ticker, |v, o| {
                acc[o] = Some(match (acc[o], op) {
                    (None, _) => v,
                    (Some(a), Reduction::Sum) => a + v,
                    (Some(a), Reduction::Min) => a.min(v),
                    (Some(a), _) => a.max(v),
                });
            })?;
            let values: Vec<i128> = acc.into_iter().map(|a| a.unwrap_or(0)).collect();
            let (lo, hi) = match op {
                Reduction::Sum if element == ElementType::U64 => (0, u64::MAX as i128),
                Reduction::Sum => (i64::MIN as i128, i64::MAX as i128),
                _ => element.integer_range().unwrap_or((0, 0)),
            };
            if values.iter().any(|&v| v < lo || v > hi) {
                return Err(arith_error("integer-overflow", "sum"));
            }
            macro_rules! out {
                ($t:ty) => {
                    values
                        .into_iter()
                        .map(|v| v as $t)
                        .collect::<Vec<$t>>()
                        .into()
                };
            }
            match (op, element) {
                (Reduction::Sum, ElementType::U64) => out!(u64),
                (Reduction::Sum, _) => out!(i64),
                (_, ElementType::U8) => out!(u8),
                (_, ElementType::I8) => out!(i8),
                (_, ElementType::U16) => out!(u16),
                (_, ElementType::I16) => out!(i16),
                (_, ElementType::U32) => out!(u32),
                (_, ElementType::I32) => out!(i32),
                (_, ElementType::U64) => out!(u64),
                _ => out!(i64),
            }
        }
        Reduction::Min | Reduction::Max => {
            let mut acc = vec![f64::NAN; n_out];
            let mut seen = vec![false; n_out];
            for_each_float(&t, data, &full, &reduce, &mut ticker, |v, o| {
                if !seen[o] {
                    acc[o] = v;
                    seen[o] = true;
                } else if !acc[o].is_nan() {
                    acc[o] = if v.is_nan() {
                        v
                    } else if op == Reduction::Min {
                        acc[o].min(v)
                    } else {
                        acc[o].max(v)
                    };
                }
            })?;
            floats_as(element, acc)
        }
        Reduction::Sum => {
            let mut acc = vec![0.0; n_out];
            for_each_float(&t, data, &full, &reduce, &mut ticker, |v, o| acc[o] += v)?;
            floats_as(element, acc)
        }
        Reduction::Mean | Reduction::StdDev => {
            // Welford per output element.
            let mut count = vec![0u64; n_out];
            let mut mean = vec![0.0f64; n_out];
            let mut m2 = vec![0.0f64; n_out];
            for_each_float(&t, data, &full, &reduce, &mut ticker, |v, o| {
                count[o] += 1;
                let delta = v - mean[o];
                mean[o] += delta / count[o] as f64;
                m2[o] += delta * (v - mean[o]);
            })?;
            let values: Vec<f64> = (0..n_out)
                .map(|o| match (op, count[o]) {
                    (_, 0) => f64::NAN,
                    (Reduction::Mean, _) => mean[o],
                    (_, c) => (m2[o] / c as f64).sqrt(),
                })
                .collect();
            if element.is_integer() {
                values.into()
            } else {
                floats_as(element, values)
            }
        }
    };
    Tensor::from_host(&shape, result).map_err(terr)
}

/// For every slice along `axis`: the buffer indices of its elements in
/// order, and the slice's position in the output (the other axes, C order).
fn lanes(t: &Tensor, axis: usize) -> Vec<Vec<usize>> {
    let len = t.shape()[axis];
    let mut outer = t.shape().to_vec();
    outer[axis] = 1;
    let mut strides = t.strides().to_vec();
    strides[axis] = 0;
    strided_indices(&outer, &strides, t.offset())
        .map(|start| (0..len).map(|k| start + k * t.strides()[axis]).collect())
        .collect()
}

/// The index of the largest (or smallest) element along `axis`, as `i64`;
/// the first on ties. NaN is selected first, as NumPy does.
pub fn arg_extreme(
    t: &Tensor,
    axis: i64,
    largest: bool,
    keep_dims: bool,
) -> Result<Tensor, NodeError> {
    if t.element() == ElementType::Bool {
        return Err(unsupported("argmax", t.element()));
    }
    let t = on_host(t)?;
    let axis = resolve_axis(axis, t.rank()).map_err(terr)?;
    if t.shape()[axis] == 0 {
        return Err(
            NodeError::invalid_input("argmax of an empty axis is undefined")
                .with_code("empty-reduction"),
        );
    }
    let data = host(&t)?;
    let out: Vec<i64> = lanes(&t, axis)
        .into_iter()
        .map(|lane| {
            let mut best = 0usize;
            let mut best_v = data.get(lane[0]).map(Element::as_f64).unwrap_or(f64::NAN);
            for (k, &i) in lane.iter().enumerate().skip(1) {
                if best_v.is_nan() {
                    break;
                }
                let v = data.get(i).map(Element::as_f64).unwrap_or(f64::NAN);
                if v.is_nan() || (largest && v > best_v) || (!largest && v < best_v) {
                    best = k;
                    best_v = v;
                }
            }
            best as i64
        })
        .collect();
    let mut shape = t.shape().to_vec();
    if keep_dims {
        shape[axis] = 1;
    } else {
        shape.remove(axis);
    }
    Tensor::from_host(&shape, out.into()).map_err(terr)
}

/// The `k` largest (or smallest) elements along `axis`, sorted, and their
/// indices (`i64`); ties keep the lower index first; NaN ranks above
/// every number.
pub fn top_k(
    t: &Tensor,
    axis: i64,
    k: usize,
    largest: bool,
) -> Result<(Tensor, Tensor), NodeError> {
    if t.element() == ElementType::Bool {
        return Err(unsupported("top_k", t.element()));
    }
    let t = on_host(t)?;
    let axis = resolve_axis(axis, t.rank()).map_err(terr)?;
    let len = t.shape()[axis];
    if k > len {
        return Err(
            NodeError::invalid_input(format!("k = {k} exceeds the axis length {len}"))
                .with_code("invalid-k"),
        );
    }
    let data = host(&t)?;
    let key = |i: usize| data.get(i).map(Element::as_f64).unwrap_or(f64::NAN);
    let mut picked = Vec::new();
    let mut indices = Vec::new();
    for lane in lanes(&t, axis) {
        let mut order: Vec<usize> = (0..len).collect();
        order.sort_by(|&a, &b| {
            let (x, y) = (key(lane[a]), key(lane[b]));
            let ord = x.total_cmp(&y);
            let ord = match (x.is_nan(), y.is_nan()) {
                (true, true) => std::cmp::Ordering::Equal,
                (true, false) => std::cmp::Ordering::Greater,
                (false, true) => std::cmp::Ordering::Less,
                _ => ord,
            };
            if largest { ord.reverse() } else { ord }.then(a.cmp(&b))
        });
        for &o in order.iter().take(k) {
            picked.push(lane[o]);
            indices.push(o as i64);
        }
    }
    // The selected elements, gathered in the order of `lanes` with the
    // reduced axis last; moved back into place below.
    let gathered = data.gather(picked.iter().copied());
    let mut lane_shape = t.shape().to_vec();
    lane_shape.remove(axis);
    lane_shape.push(k);
    let rank = t.rank();
    let mut order: Vec<usize> = (0..rank - 1).collect();
    order.insert(axis, rank - 1);
    let values = Tensor::from_host(&lane_shape, gathered)
        .and_then(|v| v.permute(&order))
        .and_then(|v| v.contiguous())
        .map_err(terr)?;
    let indices = Tensor::from_host(&lane_shape, indices.into())
        .and_then(|v| v.permute(&order))
        .and_then(|v| v.contiguous())
        .map_err(terr)?;
    Ok((values, indices))
}

/// Softmax along `axis` (floats; computed in `f64` with the maximum
/// subtracted, rounded once).
pub fn softmax(t: &Tensor, axis: i64) -> Result<Tensor, NodeError> {
    let element = t.element();
    if !element.is_float() {
        return Err(NodeError::invalid_input(format!(
            "softmax needs a float tensor, not {element}; cast it first"
        ))
        .with_code("unsupported-element-type"));
    }
    let t = on_host(t)?;
    let axis = resolve_axis(axis, t.rank()).map_err(terr)?;
    let data = host(&t)?;
    let mut out = vec![0.0f64; t.len()];
    let out_strides = contiguous_strides(t.shape());
    let mut outer = t.shape().to_vec();
    outer[axis] = 1;
    let mut zero_axis = out_strides.clone();
    zero_axis[axis] = 0;
    let starts: Vec<usize> = strided_indices(&outer, &zero_axis, 0).collect();
    for (lane, start) in lanes(&t, axis).into_iter().zip(starts) {
        let values: Vec<f64> = lane
            .iter()
            .map(|&i| data.get(i).map(Element::as_f64).unwrap_or(f64::NAN))
            .collect();
        let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let exps: Vec<f64> = values.iter().map(|v| (v - max).exp()).collect();
        let sum: f64 = exps.iter().sum();
        for (k, e) in exps.into_iter().enumerate() {
            out[start + k * out_strides[axis]] = e / sum;
        }
    }
    Tensor::from_host(t.shape(), floats_as(element, out)).map_err(terr)
}

/// Joins tensors of one element type along an existing axis.
pub fn concatenate(tensors: &[Tensor], axis: i64) -> Result<Tensor, NodeError> {
    let first = tensors.first().ok_or_else(|| {
        NodeError::invalid_input("nothing to concatenate").with_code("empty-list")
    })?;
    let axis = resolve_axis(axis, first.rank()).map_err(terr)?;
    let mut shape = first.shape().to_vec();
    shape[axis] = 0;
    for t in tensors {
        same_element(first, t)?;
        let mut s = t.shape().to_vec();
        if s.len() != shape.len() {
            return Err(shape_mismatch(first.shape(), t.shape()));
        }
        let along = s[axis];
        s[axis] = 0;
        if s != {
            let mut f = first.shape().to_vec();
            f[axis] = 0;
            f
        } {
            return Err(shape_mismatch(first.shape(), t.shape()));
        }
        shape[axis] += along;
    }
    ov_core::tensor::element_count(&shape, first.element()).map_err(terr)?;
    // Copy block by block: the outer index (axes before `axis`) major.
    let outer: usize = shape[..axis].iter().product();
    let hosts: Vec<HostData> = tensors
        .iter()
        .map(|t| t.host_data().map_err(terr))
        .collect::<Result<_, _>>()?;
    let inner: usize = shape[axis + 1..].iter().product();
    let blocks: Vec<usize> = (tensors.iter()).map(|t| t.shape()[axis] * inner).collect();
    let data = join_blocks(&hosts, &blocks, outer, first.element())?;
    Tensor::from_host(&shape, data).map_err(terr)
}

fn shape_mismatch(a: &[usize], b: &[usize]) -> NodeError {
    NodeError::invalid_input(format!(
        "shapes {a:?} and {b:?} differ outside the joined axis"
    ))
    .with_code("shape-mismatch")
}

/// `count` times the next block of each buffer, one buffer after the other.
fn join_blocks(
    hosts: &[HostData],
    blocks: &[usize],
    count: usize,
    element: ElementType,
) -> Result<HostData, NodeError> {
    let total = blocks.iter().sum::<usize>() * count;
    macro_rules! pick {
        ($variant:ident) => {{
            let mut out = Vec::with_capacity(total);
            for n in 0..count {
                for (host, block) in hosts.iter().zip(blocks) {
                    let HostData::$variant(v) = host else {
                        return Err(unsupported("join", element));
                    };
                    out.extend_from_slice(&v[n * block..(n + 1) * block]);
                }
            }
            HostData::$variant(out.into())
        }};
    }
    Ok(match element {
        ElementType::Bool => pick!(Bool),
        ElementType::U8 => pick!(U8),
        ElementType::I8 => pick!(I8),
        ElementType::U16 => pick!(U16),
        ElementType::I16 => pick!(I16),
        ElementType::U32 => pick!(U32),
        ElementType::I32 => pick!(I32),
        ElementType::U64 => pick!(U64),
        ElementType::I64 => pick!(I64),
        ElementType::F16 => pick!(F16),
        ElementType::Bf16 => pick!(Bf16),
        ElementType::F32 => pick!(F32),
        ElementType::F64 => pick!(F64),
    })
}

/// Joins tensors of one shape along a new axis.
pub fn stack(tensors: &[Tensor], axis: i64) -> Result<Tensor, NodeError> {
    let first = tensors
        .first()
        .ok_or_else(|| NodeError::invalid_input("nothing to stack").with_code("empty-list"))?;
    let at = resolve_axis(axis, first.rank() + 1).map_err(terr)?;
    let expanded: Vec<Tensor> = tensors
        .iter()
        .map(|t| {
            if t.shape() != first.shape() {
                return Err(NodeError::invalid_input(format!(
                    "stacked tensors need one shape: {:?} and {:?}",
                    first.shape(),
                    t.shape()
                ))
                .with_code("shape-mismatch"));
            }
            t.unsqueeze(at as i64).map_err(terr)
        })
        .collect::<Result<_, _>>()?;
    concatenate(&expanded, at as i64)
}

/// The slices at `indices` along `axis`, in that order (negative indices
/// count from the end).
pub fn gather(t: &Tensor, axis: i64, indices: &[i64]) -> Result<Tensor, NodeError> {
    let axis = resolve_axis(axis, t.rank()).map_err(terr)?;
    let len = t.shape()[axis] as i64;
    let parts: Vec<Tensor> = indices
        .iter()
        .map(|&i| {
            let j = if i < 0 { i + len } else { i };
            if j < 0 || j >= len {
                return Err(NodeError::invalid_input(format!(
                    "index {i} is outside an axis of length {len}"
                ))
                .with_code("invalid-index"));
            }
            t.slice(axis as i64, j, j + 1, 1).map_err(terr)
        })
        .collect::<Result<_, _>>()?;
    if parts.is_empty() {
        let mut shape = t.shape().to_vec();
        shape[axis] = 0;
        return Tensor::zeros(t.element(), &shape).map_err(terr);
    }
    concatenate(&parts, axis as i64)
}

/// The tensor cut along `axis` into parts of `sizes` (they must add up to
/// the axis length). Views: nothing is copied.
pub fn split(t: &Tensor, axis: i64, sizes: &[i64]) -> Result<Vec<Tensor>, NodeError> {
    let axis = resolve_axis(axis, t.rank()).map_err(terr)?;
    let len = t.shape()[axis] as i64;
    if sizes.iter().any(|&s| s < 0) || sizes.iter().sum::<i64>() != len {
        return Err(NodeError::invalid_input(format!(
            "sizes {sizes:?} must be non-negative and add up to the axis length {len}"
        ))
        .with_code("invalid-split"));
    }
    let mut start = 0;
    sizes
        .iter()
        .map(|&s| {
            let part = t.slice(axis as i64, start, start + s, 1).map_err(terr);
            start += s;
            part
        })
        .collect()
}

/// `stored → scale × (stored − zero_point)` as `f32` (affine dequantisation).
pub fn dequantize(t: &Tensor, scale: f64, zero_point: i64) -> Result<Tensor, NodeError> {
    if !t.element().is_integer() {
        return Err(unsupported("dequantize", t.element()));
    }
    check_scale(scale)?;
    let t = on_host(t)?;
    let data = host(&t)?;
    let out: Vec<f32> = t
        .buffer_indices()
        .map(|i| {
            let v = match data.get(i) {
                Some(Element::Int(v)) => v as f64,
                Some(Element::UInt(v)) => v as f64,
                _ => 0.0,
            };
            (scale * (v - zero_point as f64)) as f32
        })
        .collect();
    keep_placement(t.shape(), out.into(), &t)
}

fn check_scale(scale: f64) -> Result<(), NodeError> {
    if !scale.is_finite() || scale <= 0.0 {
        return Err(
            NodeError::invalid_input("the scale must be finite and positive")
                .with_code("invalid-quantization"),
        );
    }
    Ok(())
}

/// `real → round(real / scale) + zero_point`, saturated to `target` (`u8`
/// or `i8`), ties to even; NaN is an error. The result records its scale
/// and zero point.
pub fn quantize(
    t: &Tensor,
    scale: f64,
    zero_point: i64,
    target: ElementType,
) -> Result<Tensor, NodeError> {
    if !t.element().is_float() {
        return Err(unsupported("quantize", t.element()));
    }
    check_scale(scale)?;
    let Some((lo, hi)) = target
        .integer_range()
        .filter(|_| matches!(target, ElementType::U8 | ElementType::I8))
    else {
        return Err(NodeError::invalid_input("quantize produces u8 or i8")
            .with_code("unsupported-element-type"));
    };
    if i128::from(zero_point) < lo || i128::from(zero_point) > hi {
        return Err(NodeError::invalid_input(format!(
            "zero point {zero_point} is outside {target}"
        ))
        .with_code("invalid-quantization"));
    }
    let t = on_host(t)?;
    let data = host(&t)?;
    let mut ints = Vec::with_capacity(t.len());
    for i in t.buffer_indices() {
        let v = data.get(i).map(Element::as_f64).unwrap_or(f64::NAN);
        if v.is_nan() {
            return Err(
                NodeError::invalid_input("NaN cannot be quantised").with_code("out-of-range")
            );
        }
        let q = (v / scale).round_ties_even() + zero_point as f64;
        ints.push(q.clamp(lo as f64, hi as f64) as i64);
    }
    let data: HostData = if target == ElementType::U8 {
        ints.into_iter().map(|v| v as u8).collect::<Vec<_>>().into()
    } else {
        ints.into_iter().map(|v| v as i8).collect::<Vec<_>>().into()
    };
    keep_placement(t.shape(), data, &t)?
        .with_quantization(ov_core::Quantization {
            scales: vec![scale],
            zero_points: vec![zero_point],
            axis: None,
        })
        .map_err(terr)
}
