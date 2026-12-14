//! Tensor nodes (ADR 0046, docs/tensors.md): construction, conversion to
//! and from images, shape operations (views where possible), arithmetic,
//! reductions, inference-related operations, inspection, and the
//! `openvision.tensor` file format.

use std::sync::Arc;

use ov_core::tensor::{Element, ElementType, HostData, Tensor, TensorPlacement};
use ov_core::{
    EnumVariant, ExecContext, Image, InputDefinition, Literal, NodeDefinition, NodeError,
    NodeTypeId, OutputDefinition, PixelFormat, PortId, Registrar, Type, TypeDefinition, TypeId,
    Value, VariantId, core_types, stateless,
};

use crate::tensor_kernels::{
    self as k, BinaryOp, Comparison, Reduction, keep_placement, on_host, terr,
};

const CATEGORY: &str = "Tensor";
/// The element type of a tensor, as an enum for node inputs.
pub const ELEMENT: TypeId = TypeId::from_static("std.tensor.element");
/// How an image's pixels are laid out in a tensor.
pub const LAYOUT: TypeId = TypeId::from_static("std.tensor.layout");
pub const REDUCTION: TypeId = TypeId::from_static("std.tensor.reduction");
pub const COMPARISON: TypeId = TypeId::from_static("std.tensor.comparison");
pub const OPERATION: TypeId = TypeId::from_static("std.tensor.operation");

/// The largest list `std.tensor.to_list` returns unless asked for more.
const DEFAULT_LIST_LIMIT: i64 = 10_000;

fn tensor_ty() -> Type {
    core_types::TENSOR.into()
}
fn int_list() -> Type {
    Type::list(core_types::INT.into())
}
fn float_list() -> Type {
    Type::list(core_types::FLOAT.into())
}

fn input(id: &'static str, name: &str, ty: impl Into<Type>, description: &str) -> InputDefinition {
    InputDefinition::new(PortId::from_static(id), name, ty).with_description(description)
}
fn output(
    id: &'static str,
    name: &str,
    ty: impl Into<Type>,
    description: &str,
) -> OutputDefinition {
    OutputDefinition::new(PortId::from_static(id), name, ty).with_description(description)
}
fn tensor_in() -> InputDefinition {
    input("tensor", "Tensor", tensor_ty(), "The tensor to read.")
}
fn tensor_out(description: &str) -> OutputDefinition {
    output("tensor", "Tensor", tensor_ty(), description)
}

fn ints(ctx: &ExecContext<'_>, port: &str) -> Result<Vec<i64>, NodeError> {
    match ctx.input_value(port)? {
        Value::List(list) => list
            .items()
            .iter()
            .map(|v| match v {
                Value::Int(i) => Ok(*i),
                other => Err(NodeError::invalid_input(format!(
                    "`{port}` holds `{}`, not integers",
                    other.value_type()
                ))),
            })
            .collect(),
        other => Err(NodeError::invalid_input(format!(
            "`{port}` is `{}`, not a list of integers",
            other.value_type()
        ))),
    }
}

fn floats(ctx: &ExecContext<'_>, port: &str) -> Result<Vec<f64>, NodeError> {
    match ctx.input_value(port)? {
        Value::List(list) => list
            .items()
            .iter()
            .map(|v| match v {
                Value::Float(f) => Ok(*f),
                Value::Int(i) => Ok(*i as f64),
                other => Err(NodeError::invalid_input(format!(
                    "`{port}` holds `{}`, not numbers",
                    other.value_type()
                ))),
            })
            .collect(),
        other => Err(NodeError::invalid_input(format!(
            "`{port}` is `{}`, not a list of numbers",
            other.value_type()
        ))),
    }
}

fn tensors(ctx: &ExecContext<'_>, port: &str) -> Result<Vec<Tensor>, NodeError> {
    match ctx.input_value(port)? {
        Value::List(list) => list
            .items()
            .iter()
            .map(|v| match v {
                Value::Tensor(t) => Ok(t.clone()),
                other => Err(NodeError::invalid_input(format!(
                    "`{port}` holds `{}`, not tensors",
                    other.value_type()
                ))),
            })
            .collect(),
        other => Err(NodeError::invalid_input(format!(
            "`{port}` is `{}`, not a list of tensors",
            other.value_type()
        ))),
    }
}

fn dims(values: &[i64]) -> Result<Vec<usize>, NodeError> {
    values
        .iter()
        .map(|&d| {
            usize::try_from(d).map_err(|_| {
                NodeError::invalid_input(format!("dimension {d} is negative"))
                    .with_code("invalid-shape")
            })
        })
        .collect()
}

fn element_input(ctx: &ExecContext<'_>, port: &str) -> Result<ElementType, NodeError> {
    let name = ctx.input_variant(port)?;
    ElementType::parse(name)
        .ok_or_else(|| NodeError::invalid_input(format!("unknown element type `{name}`")))
}

fn tensor(ctx: &ExecContext<'_>) -> Result<Tensor, NodeError> {
    ctx.input("tensor")
}

/// `values` as `element`, each checked to be representable exactly: an
/// integer type needs integral values in range, bool needs 0 or 1.
fn host_from_floats(element: ElementType, values: &[f64]) -> Result<HostData, NodeError> {
    let bad = |v: f64| {
        NodeError::invalid_input(format!("{v} is not a value of {element}"))
            .with_code("out-of-range")
    };
    if element == ElementType::Bool {
        return values
            .iter()
            .map(|&v| match v {
                0.0 => Ok(false),
                1.0 => Ok(true),
                _ => Err(bad(v)),
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Into::into);
    }
    if let Some((lo, hi)) = element.integer_range() {
        let checked: Vec<i128> = values
            .iter()
            .map(|&v| {
                if v.fract() != 0.0 || !v.is_finite() || v < lo as f64 || v > hi as f64 {
                    Err(bad(v))
                } else {
                    Ok(v as i128)
                }
            })
            .collect::<Result<_, _>>()?;
        macro_rules! to {
            ($t:ty) => {
                checked
                    .into_iter()
                    .map(|v| v as $t)
                    .collect::<Vec<$t>>()
                    .into()
            };
        }
        return Ok(match element {
            ElementType::U8 => to!(u8),
            ElementType::I8 => to!(i8),
            ElementType::U16 => to!(u16),
            ElementType::I16 => to!(i16),
            ElementType::U32 => to!(u32),
            ElementType::I32 => to!(i32),
            ElementType::U64 => to!(u64),
            _ => to!(i64),
        });
    }
    Ok(k::floats_as(element, values.to_vec()))
}

fn from_values(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let values = floats(ctx, "values")?;
    let shape = dims(&ints(ctx, "shape")?)?;
    let element = element_input(ctx, "element")?;
    let data = host_from_floats(element, &values)?;
    ctx.set_output("tensor", Tensor::from_host(&shape, data).map_err(terr)?)
}

fn from_ints(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let values = ints(ctx, "values")?;
    let shape = dims(&ints(ctx, "shape")?)?;
    let element = element_input(ctx, "element")?;
    let data: HostData = match element {
        ElementType::I64 => values.into(),
        ElementType::U64 => values
            .iter()
            .map(|&v| {
                u64::try_from(v).map_err(|_| {
                    NodeError::invalid_input(format!("{v} is not a value of u64"))
                        .with_code("out-of-range")
                })
            })
            .collect::<Result<Vec<_>, _>>()?
            .into(),
        e if e.is_integer() => {
            let floats: Vec<f64> = values.iter().map(|&v| v as f64).collect();
            host_from_floats(e, &floats)?
        }
        e => {
            return Err(NodeError::invalid_input(format!(
                "From Integers builds integer tensors; use From Values for {e}"
            ))
            .with_code("unsupported-element-type"));
        }
    };
    ctx.set_output("tensor", Tensor::from_host(&shape, data).map_err(terr)?)
}

fn full(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let shape = dims(&ints(ctx, "shape")?)?;
    let element = element_input(ctx, "element")?;
    let value: f64 = ctx.input("value")?;
    let n = ov_core::tensor::element_count(&shape, element).map_err(terr)?;
    let one = host_from_floats(element, &[value])?;
    let data = one.gather(std::iter::repeat_n(0, n));
    ctx.set_output("tensor", Tensor::from_host(&shape, data).map_err(terr)?)
}

fn range(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let start: f64 = ctx.input("start")?;
    let end: f64 = ctx.input("end")?;
    let step: f64 = ctx.input("step")?;
    let element = element_input(ctx, "element")?;
    if step == 0.0 || !step.is_finite() || !start.is_finite() || !end.is_finite() {
        return Err(
            NodeError::invalid_input("start, end and step must be finite, step not 0")
                .with_code("invalid-range"),
        );
    }
    let count = ((end - start) / step).ceil().max(0.0);
    if count > ov_core::tensor::MAX_BYTES as f64 {
        return Err(terr(ov_core::TensorError::TooLarge));
    }
    let values: Vec<f64> = (0..count as usize)
        .map(|i| start + i as f64 * step)
        .collect();
    let data = host_from_floats(element, &values)?;
    ctx.set_output(
        "tensor",
        Tensor::from_host(&[values.len()], data).map_err(terr)?,
    )
}

/// The image's pixels as a tensor `[height, width, channels]` (`hwc`) or
/// `[channels, height, width]` (`chw`), optionally with a leading batch
/// axis of 1. No normalisation, no cast, channels in the image's order.
pub fn tensor_from_image(image: &Image, chw: bool, batch: bool) -> Result<Tensor, NodeError> {
    let (w, h) = (image.width() as usize, image.height() as usize);
    let c = image.format().channels();
    let bpp = image.format().bytes_per_pixel();
    let row_bytes = w * bpp;
    ov_core::memory::copied(ov_core::memory::CopyKind::ImageToTensor, h * row_bytes);
    let rows = (0..h).map(|y| &image.row(y)[..row_bytes]);
    let data: HostData = match image.format() {
        PixelFormat::Gray8 | PixelFormat::Rgb8 | PixelFormat::Rgba8 => {
            let mut v = Vec::with_capacity(w * h * c);
            rows.for_each(|r| v.extend_from_slice(r));
            v.into()
        }
        PixelFormat::Gray16 => {
            let mut v = Vec::with_capacity(w * h);
            rows.for_each(|r| {
                v.extend(r.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])))
            });
            v.into()
        }
        PixelFormat::Gray32S => {
            let mut v = Vec::with_capacity(w * h);
            rows.for_each(|r| {
                v.extend(
                    r.chunks_exact(4)
                        .map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]])),
                )
            });
            v.into()
        }
        PixelFormat::Gray32F => {
            let mut v = Vec::with_capacity(w * h);
            rows.for_each(|r| {
                v.extend(
                    r.chunks_exact(4)
                        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
                )
            });
            v.into()
        }
    };
    let hwc = Tensor::from_host(&[h, w, c], data)
        .and_then(|t| t.with_axis_names(vec!["height".into(), "width".into(), "channel".into()]))
        .and_then(|t| {
            t.with_placement(TensorPlacement {
                spatial: image.spatial().clone(),
                source: Some(image.source()),
                height_axis: 0,
                width_axis: 1,
            })
        })
        .map_err(terr)?;
    let mut t = if chw {
        // One planar pass instead of a generic strided gather.
        let planar = match hwc.as_host_slice() {
            Some(ov_core::HostSlice::U8(v)) => Some(planes(v, c).into()),
            Some(ov_core::HostSlice::U16(v)) => Some(planes(v, c).into()),
            Some(ov_core::HostSlice::I32(v)) => Some(planes(v, c).into()),
            Some(ov_core::HostSlice::F32(v)) => Some(planes(v, c).into()),
            _ => None,
        };
        let chw = match planar {
            Some(data) => Tensor::from_host(&[c, h, w], data),
            None => hwc.permute(&[2, 0, 1]).and_then(|t| t.contiguous()),
        };
        chw.and_then(|t| t.with_axis_names(vec!["channel".into(), "height".into(), "width".into()]))
            .and_then(|t| {
                t.with_placement(TensorPlacement {
                    spatial: image.spatial().clone(),
                    source: Some(image.source()),
                    height_axis: 1,
                    width_axis: 2,
                })
            })
            .map_err(terr)?
    } else {
        hwc
    };
    if batch {
        t = t.unsqueeze(0).map_err(terr)?;
        let mut names: Vec<Arc<str>> = t.axis_names().map(<[_]>::to_vec).unwrap_or_default();
        if let Some(first) = names.first_mut() {
            *first = "batch".into();
        }
        t = t.with_axis_names(names).map_err(terr)?;
    }
    Ok(t)
}

/// Interleaved pixels (`c` channels each) as planes, channel by channel.
fn planes<T: Copy + Default>(interleaved: &[T], c: usize) -> Vec<T> {
    let n = interleaved.len() / c.max(1);
    let mut out = vec![T::default(); interleaved.len()];
    for (k, plane) in out.chunks_exact_mut(n.max(1)).enumerate() {
        for (dst, src) in plane.iter_mut().zip(interleaved.iter().skip(k).step_by(c)) {
            *dst = *src;
        }
    }
    out
}

/// A tensor laid out as `layout` (with an optional leading batch axis of 1)
/// back to an image, where a pixel format holds its element type and
/// channel count exactly. The placement, if any, is restored.
pub fn image_from_tensor(t: &Tensor, chw: bool) -> Result<Image, NodeError> {
    let unsupported =
        |why: String| NodeError::invalid_input(why).with_code("unsupported-conversion");
    let mut t = on_host(t)?;
    if t.rank() == 4 {
        if t.shape()[0] != 1 {
            return Err(unsupported(format!(
                "a batch of {} cannot become one image; slice one item first",
                t.shape()[0]
            )));
        }
        t = t.squeeze(&[0]).map_err(terr)?;
    }
    if t.rank() == 2 {
        t = t.unsqueeze(if chw { 0 } else { 2 }).map_err(terr)?;
    }
    if t.rank() != 3 {
        return Err(unsupported(format!(
            "an image needs a tensor of rank 2, 3 or 4 (batch 1), not {:?}",
            t.shape()
        )));
    }
    let hwc = if chw {
        t.permute(&[1, 2, 0]).map_err(terr)?
    } else {
        t.clone()
    };
    let (h, w, c) = (hwc.shape()[0], hwc.shape()[1], hwc.shape()[2]);
    let format = match (hwc.element(), c) {
        (ElementType::U8, 1) => PixelFormat::Gray8,
        (ElementType::U8, 3) => PixelFormat::Rgb8,
        (ElementType::U8, 4) => PixelFormat::Rgba8,
        (ElementType::U16, 1) => PixelFormat::Gray16,
        (ElementType::I32, 1) => PixelFormat::Gray32S,
        (ElementType::F32, 1) => PixelFormat::Gray32F,
        (e, c) => {
            return Err(unsupported(format!(
                "no pixel format holds {c} channel(s) of {e}: images are u8 with 1, 3 or 4 \
                 channels, or one channel of u16, i32 or f32 — cast or select channels first"
            )));
        }
    };
    if w > u32::MAX as usize || h > u32::MAX as usize || w == 0 || h == 0 {
        return Err(unsupported(format!("{w}×{h} is not an image size")));
    }
    let data = hwc.host_data().map_err(terr)?;
    let bytes: Vec<u8> = match data {
        HostData::U8(v) => v.to_vec(),
        HostData::U16(v) => v.iter().flat_map(|x| x.to_le_bytes()).collect(),
        HostData::I32(v) => v.iter().flat_map(|x| x.to_le_bytes()).collect(),
        HostData::F32(v) => v.iter().flat_map(|x| x.to_le_bytes()).collect(),
        _ => return Err(unsupported("unexpected element type".into())),
    };
    ov_core::memory::copied(ov_core::memory::CopyKind::TensorToImage, bytes.len());
    let mut image = Image::from_vec(w as u32, h as u32, format, bytes)
        .map_err(|e| NodeError::internal(e.to_string()))?;
    if let Some(p) = hwc.placement()
        && p.height_axis == 0
        && p.width_axis == 1
    {
        image = image.with_spatial(p.spatial.clone());
        if let Some(source) = p.source {
            image = image.with_source(source);
        }
    }
    Ok(image)
}

fn from_image(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    let chw = ctx.input_variant("layout")? == "chw";
    let batch: bool = ctx.input("batch")?;
    ctx.set_output("tensor", tensor_from_image(&image, chw, batch)?)
}

fn to_image(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let t = tensor(ctx)?;
    let chw = ctx.input_variant("layout")? == "chw";
    ctx.set_output("image", image_from_tensor(&t, chw)?)
}

fn reshape(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let shape = ints(ctx, "shape")?;
    let t = on_host(&tensor(ctx)?)?;
    ctx.set_output("tensor", t.reshape(&shape).map_err(terr)?)
}

fn permute(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let t = tensor(ctx)?;
    let order: Vec<usize> = ints(ctx, "order")?
        .into_iter()
        .map(|a| ov_core::resolve_axis(a, t.rank()).map_err(terr))
        .collect::<Result<_, _>>()?;
    let t = on_host(&t)?;
    ctx.set_output("tensor", t.permute(&order).map_err(terr)?)
}

fn squeeze(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let axes = ints(ctx, "axes")?;
    let t = on_host(&tensor(ctx)?)?;
    ctx.set_output("tensor", t.squeeze(&axes).map_err(terr)?)
}

fn unsqueeze(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let axis: i64 = ctx.input("axis")?;
    let t = on_host(&tensor(ctx)?)?;
    ctx.set_output("tensor", t.unsqueeze(axis).map_err(terr)?)
}

fn slice(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let axis: i64 = ctx.input("axis")?;
    let start: i64 = ctx.input("start")?;
    let end: i64 = ctx.input("end")?;
    let step: i64 = ctx.input("step")?;
    let t = on_host(&tensor(ctx)?)?;
    ctx.set_output("tensor", t.slice(axis, start, end, step).map_err(terr)?)
}

fn broadcast(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let shape = dims(&ints(ctx, "shape")?)?;
    let t = on_host(&tensor(ctx)?)?;
    ctx.set_output("tensor", t.broadcast_to(&shape).map_err(terr)?)
}

fn concatenate(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let list = tensors(ctx, "tensors")?;
    let axis: i64 = ctx.input("axis")?;
    ctx.set_output("tensor", k::concatenate(&list, axis)?)
}

fn stack(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let list = tensors(ctx, "tensors")?;
    let axis: i64 = ctx.input("axis")?;
    ctx.set_output("tensor", k::stack(&list, axis)?)
}

fn gather(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let t = on_host(&tensor(ctx)?)?;
    let axis: i64 = ctx.input("axis")?;
    let indices = ints(ctx, "indices")?;
    ctx.set_output("tensor", k::gather(&t, axis, &indices)?)
}

fn split(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let t = on_host(&tensor(ctx)?)?;
    let axis: i64 = ctx.input("axis")?;
    let sizes = ints(ctx, "sizes")?;
    let parts = k::split(&t, axis, &sizes)?;
    let list = Value::list(tensor_ty(), parts.into_iter().map(Value::Tensor).collect())
        .map_err(|e| NodeError::internal(e.to_string()))?;
    ctx.set_output("tensors", list)
}

fn cast(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let t = tensor(ctx)?;
    let element = element_input(ctx, "element")?;
    let saturate: bool = ctx.input("saturate")?;
    let out = k::cast(&t, element, saturate, ctx.cancellation())?;
    ctx.set_output("tensor", out)
}

fn binary(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let op = match ctx.input_variant("operation")? {
        "subtract" => BinaryOp::Subtract,
        "multiply" => BinaryOp::Multiply,
        "divide" => BinaryOp::Divide,
        "minimum" => BinaryOp::Minimum,
        "maximum" => BinaryOp::Maximum,
        _ => BinaryOp::Add,
    };
    let a: Tensor = ctx.input("a")?;
    let b: Tensor = ctx.input("b")?;
    let mut out = k::binary(op, &a, &b, ctx.cancellation())?;
    // An elementwise result of a placed tensor of the same shape keeps
    // its placement.
    if out.shape() == a.shape()
        && let Some(p) = a.placement()
    {
        out = out.with_placement(p.clone()).map_err(terr)?;
    }
    ctx.set_output("tensor", out)
}

fn compare(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let cmp = Comparison::parse(ctx.input_variant("comparison")?);
    let a: Tensor = ctx.input("a")?;
    let b: Tensor = ctx.input("b")?;
    ctx.set_output("tensor", k::compare(cmp, &a, &b, ctx.cancellation())?)
}

fn select(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let c: Tensor = ctx.input("condition")?;
    let a: Tensor = ctx.input("a")?;
    let b: Tensor = ctx.input("b")?;
    ctx.set_output("tensor", k::select(&c, &a, &b)?)
}

fn threshold(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let t = on_host(&tensor(ctx)?)?;
    let level: f64 = ctx.input("threshold")?;
    let inclusive: bool = ctx.input("inclusive")?;
    if t.element() == ElementType::Bool {
        return Err(NodeError::invalid_input("a bool tensor has no threshold")
            .with_code("unsupported-element-type"));
    }
    let data = match t.storage() {
        ov_core::Storage::Host(d) => d,
        ov_core::Storage::Device(_) => return Err(NodeError::internal("device tensor")),
    };
    let out: Vec<bool> = t
        .buffer_indices()
        .map(|i| {
            let v = data.get(i).map(Element::as_f64).unwrap_or(f64::NAN);
            if inclusive { v >= level } else { v > level }
        })
        .collect();
    ctx.set_output("tensor", keep_placement(t.shape(), out.into(), &t)?)
}

fn abs(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let t = tensor(ctx)?;
    ctx.set_output("tensor", k::abs(&t, ctx.cancellation())?)
}

fn scale_offset(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let t = tensor(ctx)?;
    let scale: f64 = ctx.input("scale")?;
    let offset: f64 = ctx.input("offset")?;
    let (s32, o32) = (scale as f32, offset as f32);
    let out = k::map_float(
        "scale and offset",
        &t,
        ctx.cancellation(),
        |x| x * s32 + o32,
        |x| x * scale + offset,
    )?;
    ctx.set_output("tensor", out)
}

fn clamp(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let t = tensor(ctx)?;
    let lo: f64 = ctx.input("min")?;
    let hi: f64 = ctx.input("max")?;
    if lo.is_nan() || hi.is_nan() || lo > hi {
        return Err(NodeError::invalid_input("min must not exceed max").with_code("invalid-range"));
    }
    if t.element().is_float() {
        let (l32, h32) = (lo as f32, hi as f32);
        let out = k::map_float(
            "clamp",
            &t,
            ctx.cancellation(),
            |x| if x.is_nan() { x } else { x.clamp(l32, h32) },
            |x| if x.is_nan() { x } else { x.clamp(lo, hi) },
        )?;
        return ctx.set_output("tensor", out);
    }
    // Integers: clamp through the bounds as tensors of the same type, so
    // the bounds must be representable (checked by `host_from_floats`).
    let lo_t =
        Tensor::from_host(&[], host_from_floats(t.element(), &[lo.ceil()])?).map_err(terr)?;
    let hi_t =
        Tensor::from_host(&[], host_from_floats(t.element(), &[hi.floor()])?).map_err(terr)?;
    let out = k::binary(BinaryOp::Maximum, &t, &lo_t, ctx.cancellation())
        .and_then(|x| k::binary(BinaryOp::Minimum, &x, &hi_t, ctx.cancellation()))?;
    let out = keep_placement(out.shape(), out.host_data().map_err(terr)?, &t)?;
    ctx.set_output("tensor", out)
}

fn normalize(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let t = on_host(&tensor(ctx)?)?;
    let mean = floats(ctx, "mean")?;
    let std = floats(ctx, "std")?;
    let axis: i64 = ctx.input("axis")?;
    if !t.element().is_float() {
        return Err(NodeError::invalid_input(format!(
            "normalise needs a float tensor, not {}; cast it first",
            t.element()
        ))
        .with_code("unsupported-element-type"));
    }
    let axis = ov_core::resolve_axis(axis, t.rank()).map_err(terr)?;
    let len = t.shape()[axis];
    let per_axis = |v: &[f64], name: &str| -> Result<Vec<f64>, NodeError> {
        match v.len() {
            1 => Ok(vec![v[0]; len]),
            n if n == len => Ok(v.to_vec()),
            n => Err(NodeError::invalid_input(format!(
                "{n} {name} values for an axis of length {len} (give 1 or {len})"
            ))
            .with_code("shape-mismatch")),
        }
    };
    let mean = per_axis(&mean, "mean")?;
    let std = per_axis(&std, "standard deviation")?;
    if std.iter().any(|s| !s.is_finite() || *s == 0.0) {
        return Err(
            NodeError::invalid_input("standard deviations must be finite and non-zero")
                .with_code("invalid-range"),
        );
    }
    // A [len] tensor along `axis`, broadcast against `t`.
    let mut shape = vec![1usize; t.rank()];
    shape[axis] = len;
    let make = |v: Vec<f64>| Tensor::from_host(&shape, k::floats_as(t.element(), v)).map_err(terr);
    let mean_t = make(mean)?;
    let std_t = make(std)?;
    let out = k::binary(BinaryOp::Subtract, &t, &mean_t, ctx.cancellation())
        .and_then(|x| k::binary(BinaryOp::Divide, &x, &std_t, ctx.cancellation()))?;
    let out = keep_placement(out.shape(), out.host_data().map_err(terr)?, &t)?;
    ctx.set_output("tensor", out)
}

fn sigmoid(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let t = tensor(ctx)?;
    let out = k::map_float(
        "sigmoid",
        &t,
        ctx.cancellation(),
        |x| 1.0 / (1.0 + (-x).exp()),
        |x| 1.0 / (1.0 + (-x).exp()),
    )?;
    ctx.set_output("tensor", out)
}

fn softmax(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let t = tensor(ctx)?;
    let axis: i64 = ctx.input("axis")?;
    ctx.set_output("tensor", k::softmax(&t, axis)?)
}

fn reduce(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let t = tensor(ctx)?;
    let op = Reduction::parse(ctx.input_variant("reduction")?);
    let axes = ints(ctx, "axes")?;
    let keep: bool = ctx.input("keep_dims")?;
    ctx.set_output(
        "tensor",
        k::reduce(&t, op, &axes, keep, ctx.cancellation())?,
    )
}

fn arg_extreme(ctx: &mut ExecContext<'_>, largest: bool) -> Result<(), NodeError> {
    let t = tensor(ctx)?;
    let axis: i64 = ctx.input("axis")?;
    let keep: bool = ctx.input("keep_dims")?;
    ctx.set_output("tensor", k::arg_extreme(&t, axis, largest, keep)?)
}

fn top_k(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let t = tensor(ctx)?;
    let axis: i64 = ctx.input("axis")?;
    let count: i64 = ctx.input("k")?;
    let largest: bool = ctx.input("largest")?;
    let count = usize::try_from(count)
        .map_err(|_| NodeError::invalid_input("k must not be negative").with_code("invalid-k"))?;
    let (values, indices) = k::top_k(&t, axis, count, largest)?;
    ctx.set_output("values", values)?;
    ctx.set_output("indices", indices)
}

fn dequantize(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let t = tensor(ctx)?;
    let scale: f64 = ctx.input("scale")?;
    let zero: i64 = ctx.input("zero_point")?;
    ctx.set_output("tensor", k::dequantize(&t, scale, zero)?)
}

fn quantize(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let t = tensor(ctx)?;
    let scale: f64 = ctx.input("scale")?;
    let zero: i64 = ctx.input("zero_point")?;
    let element = element_input(ctx, "element")?;
    ctx.set_output("tensor", k::quantize(&t, scale, zero, element)?)
}

fn shape(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let t = tensor(ctx)?;
    let dims = t.shape().iter().map(|&d| Value::Int(d as i64)).collect();
    let list = Value::list(core_types::INT.into(), dims)
        .map_err(|e| NodeError::internal(e.to_string()))?;
    ctx.set_output("shape", list)?;
    ctx.set_output("rank", Value::Int(t.rank() as i64))?;
    ctx.set_output("count", Value::Int(t.len() as i64))?;
    ctx.set_output(
        "element",
        Value::enumeration(ELEMENT, VariantId::from_static(t.element().name())),
    )
}

fn statistics(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let t = tensor(ctx)?;
    let s = t.statistics().map_err(terr)?;
    let f = |v: Option<f64>| Value::Float(v.unwrap_or(f64::NAN));
    ctx.set_output("min", f(s.min))?;
    ctx.set_output("max", f(s.max))?;
    ctx.set_output("mean", f(s.mean))?;
    ctx.set_output("std_dev", f(s.std_dev))?;
    ctx.set_output("nan", Value::Int(s.nan as i64))?;
    ctx.set_output("infinite", Value::Int(s.infinite as i64))
}

fn element_at(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let t = on_host(&tensor(ctx)?)?;
    let index = dims(&ints(ctx, "index")?).map_err(|e| e.with_code("invalid-index"))?;
    let e = t.get(&index).map_err(terr)?;
    ctx.set_output("value", Value::Float(e.as_f64()))
}

fn to_list(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let t = on_host(&tensor(ctx)?)?;
    let limit: i64 = ctx.input("limit")?;
    if t.len() as i64 > limit {
        return Err(NodeError::invalid_input(format!(
            "{} elements exceed the limit of {limit}; slice the tensor or raise the limit",
            t.len()
        ))
        .with_code("too-many-elements"));
    }
    let items = t
        .head(t.len())
        .map_err(terr)?
        .into_iter()
        .map(|e| Value::Float(e.as_f64()))
        .collect();
    let list = Value::list(core_types::FLOAT.into(), items)
        .map_err(|e| NodeError::internal(e.to_string()))?;
    ctx.set_output("values", list)
}

// ---------------------------------------------------------------------
// ---------------------------------------------------------------------

fn variant(id: &'static str, name: &str, description: &str) -> EnumVariant {
    EnumVariant::new(VariantId::from_static(id), name).with_description(description)
}

fn enum_in(
    id: &'static str,
    name: &str,
    ty: TypeId,
    default: &str,
    description: &str,
) -> InputDefinition {
    input(id, name, ty, description).with_default(Literal::String(default.into()))
}

fn axis_in(default: i64, description: &str) -> InputDefinition {
    input("axis", "Axis", core_types::INT, description).with_default(Literal::Int(default))
}

pub(crate) fn register(r: &mut Registrar) -> Result<(), ov_core::RegistryError> {
    r.register_type(TypeDefinition::enumeration(
        ELEMENT,
        "Element Type",
        "The type of a tensor's elements.",
        vec![
            variant("bool", "bool", "True or false."),
            variant("u8", "u8", "Unsigned 8-bit integer (0 to 255)."),
            variant("i8", "i8", "Signed 8-bit integer (−128 to 127)."),
            variant("u16", "u16", "Unsigned 16-bit integer."),
            variant("i16", "i16", "Signed 16-bit integer."),
            variant("u32", "u32", "Unsigned 32-bit integer."),
            variant("i32", "i32", "Signed 32-bit integer."),
            variant("u64", "u64", "Unsigned 64-bit integer."),
            variant("i64", "i64", "Signed 64-bit integer."),
            variant("f16", "f16", "IEEE 754 half precision."),
            variant(
                "bf16",
                "bf16",
                "bfloat16: the range of f32 with 8 significant bits.",
            ),
            variant("f32", "f32", "IEEE 754 single precision."),
            variant("f64", "f64", "IEEE 754 double precision."),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        LAYOUT,
        "Image Layout",
        "How an image's pixels are laid out as a tensor.",
        vec![
            variant(
                "hwc",
                "HWC",
                "[height, width, channel] (interleaved, as images store pixels).",
            ),
            variant(
                "chw",
                "CHW",
                "[channel, height, width] (planar, as many networks expect).",
            ),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        REDUCTION,
        "Reduction",
        "How the elements along the reduced axes are combined.",
        vec![
            variant(
                "sum",
                "Sum",
                "The sum; integers as checked i64 (u64 for u64).",
            ),
            variant("mean", "Mean", "The mean; f64 for integer tensors."),
            variant("min", "Minimum", "The smallest element; NaN if any is NaN."),
            variant("max", "Maximum", "The largest element; NaN if any is NaN."),
            variant(
                "std_dev",
                "Standard Deviation",
                "Population standard deviation; f64 for integers.",
            ),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        COMPARISON,
        "Comparison",
        "How two elements are compared. Comparisons with NaN are false, except not equal.",
        vec![
            variant("equal", "=", "Equal."),
            variant("not_equal", "≠", "Not equal."),
            variant("less", "<", "Less than."),
            variant("less_equal", "≤", "Less than or equal."),
            variant("greater", ">", "Greater than."),
            variant("greater_equal", "≥", "Greater than or equal."),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        OPERATION,
        "Elementwise Operation",
        "An elementwise operation of two tensors of one element type.",
        vec![
            variant("add", "Add", "a + b; checked for integers."),
            variant("subtract", "Subtract", "a − b; checked for integers."),
            variant("multiply", "Multiply", "a × b; checked for integers."),
            variant(
                "divide",
                "Divide",
                "a ÷ b; integers truncate toward zero, ÷ 0 is an error.",
            ),
            variant("minimum", "Minimum", "The smaller; NaN propagates."),
            variant("maximum", "Maximum", "The larger; NaN propagates."),
        ],
    ));

    let shape_in = |description: &str| input("shape", "Shape", int_list(), description);
    let element_in = |default: &str| {
        enum_in(
            "element",
            "Element Type",
            ELEMENT,
            default,
            "The element type of the result.",
        )
    };
    let node = |id: &'static str, name: &str, description: &str| {
        NodeDefinition::new(NodeTypeId::from_static(id), name)
            .with_description(description)
            .with_category(CATEGORY)
    };

    r.register_node(
        node(
            "std.tensor.from_values",
            "Tensor from Values",
            "A tensor of the given shape from numbers in C order (last axis fastest). Each \
             value must be exactly representable in the element type: integral and in range \
             for integers, 0 or 1 for bool (`out-of-range`); floats round once. A count \
             that differs from the shape is `shape-mismatch`.",
        )
        .with_input(input(
            "values",
            "Values",
            float_list(),
            "The elements, in C order.",
        ))
        .with_input(shape_in("The length of each axis; empty for a scalar."))
        .with_input(element_in("f32"))
        .with_output(tensor_out("The new tensor.")),
        stateless(from_values),
    );
    r.register_node(
        node(
            "std.tensor.from_integers",
            "Tensor from Integers",
            "An integer tensor from exact 64-bit integers in C order; each must be in the \
             element type's range (`out-of-range`).",
        )
        .with_input(input(
            "values",
            "Values",
            int_list(),
            "The elements, in C order.",
        ))
        .with_input(shape_in("The length of each axis; empty for a scalar."))
        .with_input(element_in("i64"))
        .with_output(tensor_out("The new tensor.")),
        stateless(from_ints),
    );
    r.register_node(
        node(
            "std.tensor.full",
            "Filled Tensor",
            "A tensor of one shape with every element equal to Value (0 by default: zeros).",
        )
        .with_input(shape_in("The length of each axis."))
        .with_input(element_in("f32"))
        .with_input(
            input(
                "value",
                "Value",
                core_types::FLOAT,
                "Every element's value; must be representable.",
            )
            .with_default(Literal::Float(0.0)),
        )
        .with_output(tensor_out("The new tensor.")),
        stateless(full),
    );
    r.register_node(
        node(
            "std.tensor.range",
            "Tensor Range",
            "The one-axis tensor start, start + step, … before end.",
        )
        .with_input(
            input("start", "Start", core_types::FLOAT, "The first value.")
                .with_default(Literal::Float(0.0)),
        )
        .with_input(input(
            "end",
            "End",
            core_types::FLOAT,
            "The bound, not included.",
        ))
        .with_input(
            input("step", "Step", core_types::FLOAT, "Not 0.").with_default(Literal::Float(1.0)),
        )
        .with_input(element_in("f32"))
        .with_output(tensor_out("The values.")),
        stateless(range),
    );
    r.register_node(
        node(
            "std.tensor.from_image",
            "Image to Tensor",
            "The image's pixels as a tensor: HWC [height, width, channel] or CHW [channel, \
             height, width], with a leading batch axis of 1 if asked. Element types: gray8, \
             rgb8 and rgba8 → u8; gray16 → u16; gray32s → i32; gray32f → f32. Channels keep \
             their order (red first) and alpha is kept; nothing is normalised or cast. The \
             tensor keeps the image's frame and source for the way back.",
        )
        .with_input(input(
            "image",
            "Image",
            core_types::IMAGE,
            "The image to convert.",
        ))
        .with_input(enum_in(
            "layout",
            "Layout",
            LAYOUT,
            "hwc",
            "Interleaved (HWC) or planar (CHW).",
        ))
        .with_input(
            input(
                "batch",
                "Batch Axis",
                core_types::BOOL,
                "Prepend an axis of length 1.",
            )
            .with_default(Literal::Bool(false)),
        )
        .with_output(tensor_out("The pixels.")),
        stateless(from_image),
    );
    r.register_node(
        node(
            "std.tensor.to_image",
            "Tensor to Image",
            "A tensor laid out as HWC or CHW (rank 2 for one channel, rank 4 with a batch \
             of 1) as an image, where a pixel format holds it exactly: u8 with 1, 3 or 4 \
             channels, or one channel of u16, i32 or f32. Anything else is \
             `unsupported-conversion`: cast or select channels first. A tensor made from an \
             image (or computed elementwise from one) is placed in the image's frame again.",
        )
        .with_input(tensor_in())
        .with_input(enum_in(
            "layout",
            "Layout",
            LAYOUT,
            "hwc",
            "How the tensor is laid out.",
        ))
        .with_output(output("image", "Image", core_types::IMAGE, "The image.")),
        stateless(to_image),
    );
    r.register_node(
        node(
            "std.tensor.reshape",
            "Reshape Tensor",
            "The same elements in another shape (C order); one dimension may be −1 and is \
             inferred. Shares the elements when they are contiguous.",
        )
        .with_input(tensor_in())
        .with_input(shape_in("The new shape; one entry may be −1."))
        .with_output(tensor_out("The reshaped tensor.")),
        stateless(reshape),
    );
    r.register_node(
        node(
            "std.tensor.permute",
            "Permute Axes",
            "Reorders the axes: result axis i is input axis order[i] ([2, 0, 1] turns HWC \
             into CHW). A view: nothing is copied.",
        )
        .with_input(tensor_in())
        .with_input(input(
            "order",
            "Order",
            int_list(),
            "A permutation of the axes (negative from the end).",
        ))
        .with_output(tensor_out("The view.")),
        stateless(permute),
    );
    r.register_node(
        node(
            "std.tensor.squeeze",
            "Squeeze Tensor",
            "Removes axes of length 1: the listed ones (an error if one is longer), or all \
             of them when the list is empty. A view.",
        )
        .with_input(tensor_in())
        .with_input(
            input(
                "axes",
                "Axes",
                int_list(),
                "The axes to remove; empty: every axis of length 1.",
            )
            .with_default(Literal::List(vec![])),
        )
        .with_output(tensor_out("The view.")),
        stateless(squeeze),
    );
    r.register_node(
        node(
            "std.tensor.unsqueeze",
            "Unsqueeze Tensor",
            "Inserts an axis of length 1 at Axis of the result (0 = first, −1 = last). A view.",
        )
        .with_input(tensor_in())
        .with_input(axis_in(0, "Where the new axis goes."))
        .with_output(tensor_out("The view.")),
        stateless(unsqueeze),
    );
    r.register_node(
        node(
            "std.tensor.slice",
            "Slice Tensor",
            "Elements start, start + step, … before end along one axis; negative bounds count \
             from the end and bounds beyond the axis are clamped (as in Python); the step is \
             at least 1. A view. Slicing an image's height or width drops its placement.",
        )
        .with_input(tensor_in())
        .with_input(axis_in(0, "The axis to slice."))
        .with_input(
            input("start", "Start", core_types::INT, "The first index.")
                .with_default(Literal::Int(0)),
        )
        .with_input(input(
            "end",
            "End",
            core_types::INT,
            "The bound, not included.",
        ))
        .with_input(
            input("step", "Step", core_types::INT, "At least 1.").with_default(Literal::Int(1)),
        )
        .with_output(tensor_out("The view.")),
        stateless(slice),
    );
    r.register_node(
        node(
            "std.tensor.broadcast",
            "Broadcast Tensor",
            "A view of the tensor repeated to a larger shape by NumPy's rules (axes of length \
             1 repeat). Nothing is copied.",
        )
        .with_input(tensor_in())
        .with_input(shape_in("The target shape."))
        .with_output(tensor_out("The view.")),
        stateless(broadcast),
    );
    r.register_node(
        node(
            "std.tensor.concatenate",
            "Concatenate Tensors",
            "Joins tensors of one element type along an existing axis; the other axes must \
             agree.",
        )
        .with_input(input(
            "tensors",
            "Tensors",
            Type::list(tensor_ty()),
            "The tensors, in order.",
        ))
        .with_input(axis_in(0, "The axis to join along."))
        .with_output(tensor_out("The joined tensor.")),
        stateless(concatenate),
    );
    r.register_node(
        node(
            "std.tensor.stack",
            "Stack Tensors",
            "Joins tensors of one shape and element type along a new axis (a batch, say).",
        )
        .with_input(input(
            "tensors",
            "Tensors",
            Type::list(tensor_ty()),
            "The tensors, in order.",
        ))
        .with_input(axis_in(0, "Where the new axis goes."))
        .with_output(tensor_out("The stacked tensor.")),
        stateless(stack),
    );
    r.register_node(
        node(
            "std.tensor.gather",
            "Gather Slices",
            "The slices at the given indices along an axis, in that order (channel selection \
             or reordering: [2, 1, 0] along the channel axis).",
        )
        .with_input(tensor_in())
        .with_input(axis_in(0, "The axis to pick from."))
        .with_input(input(
            "indices",
            "Indices",
            int_list(),
            "Positions along the axis; negative from the end.",
        ))
        .with_output(tensor_out("The gathered tensor.")),
        stateless(gather),
    );
    r.register_node(
        node(
            "std.tensor.split",
            "Split Tensor",
            "Cuts a tensor along an axis into parts of the given sizes, which add up to the \
             axis length. The parts are views.",
        )
        .with_input(tensor_in())
        .with_input(axis_in(0, "The axis to cut."))
        .with_input(input(
            "sizes",
            "Sizes",
            int_list(),
            "The length of each part.",
        ))
        .with_output(output(
            "tensors",
            "Tensors",
            Type::list(tensor_ty()),
            "The parts, in order.",
        )),
        stateless(split),
    );
    r.register_node(
        node(
            "std.tensor.cast",
            "Cast Tensor",
            "Converts every element to another type. Float to integer rounds to nearest, ties \
             to even. A value outside the target's range (or an infinity) is `out-of-range` \
             unless Saturate clamps it; NaN to an integer is always `out-of-range`. Casting \
             to bool is refused: compare instead.",
        )
        .with_input(tensor_in())
        .with_input(element_in("f32"))
        .with_input(
            input(
                "saturate",
                "Saturate",
                core_types::BOOL,
                "Clamp out-of-range values instead of failing.",
            )
            .with_default(Literal::Bool(false)),
        )
        .with_output(tensor_out("The converted tensor.")),
        stateless(cast),
    );
    r.register_node(
        node(
            "std.tensor.elementwise",
            "Elementwise",
            "Adds, subtracts, multiplies, divides, or takes the minimum or maximum of two \
             tensors of the same element type (`element-type-mismatch` otherwise: cast \
             first), broadcast by NumPy's rules. Integer arithmetic is checked \
             (`integer-overflow`, `division-by-zero`); floats follow IEEE 754.",
        )
        .with_input(enum_in(
            "operation",
            "Operation",
            OPERATION,
            "add",
            "What to compute.",
        ))
        .with_input(input("a", "A", tensor_ty(), "The left operand."))
        .with_input(input("b", "B", tensor_ty(), "The right operand."))
        .with_output(tensor_out("The result.")),
        stateless(binary),
    );
    r.register_node(
        node(
            "std.tensor.compare",
            "Compare Tensors",
            "A bool tensor: a compared with b elementwise (same element type, broadcast). \
             Comparisons with NaN are false, except not equal.",
        )
        .with_input(enum_in(
            "comparison",
            "Comparison",
            COMPARISON,
            "greater",
            "The comparison.",
        ))
        .with_input(input("a", "A", tensor_ty(), "The left operand."))
        .with_input(input("b", "B", tensor_ty(), "The right operand."))
        .with_output(tensor_out("True where the comparison holds.")),
        stateless(compare),
    );
    r.register_node(
        node(
            "std.tensor.select",
            "Select Elements",
            "Elementwise condition ? a : b, with the condition a bool tensor and a and b of \
             one element type, all broadcast together.",
        )
        .with_input(input(
            "condition",
            "Condition",
            tensor_ty(),
            "A bool tensor.",
        ))
        .with_input(input(
            "a",
            "If True",
            tensor_ty(),
            "Where the condition holds.",
        ))
        .with_input(input("b", "If False", tensor_ty(), "Elsewhere."))
        .with_output(tensor_out("The selected elements.")),
        stateless(select),
    );
    r.register_node(
        node(
            "std.tensor.threshold",
            "Threshold Tensor",
            "A bool tensor: element ≥ Threshold (or > when not inclusive). NaN is false.",
        )
        .with_input(tensor_in())
        .with_input(input(
            "threshold",
            "Threshold",
            core_types::FLOAT,
            "The level.",
        ))
        .with_input(
            input(
                "inclusive",
                "Inclusive",
                core_types::BOOL,
                "Whether the level itself passes.",
            )
            .with_default(Literal::Bool(true)),
        )
        .with_output(tensor_out("True where the element passes.")),
        stateless(threshold),
    );
    r.register_node(
        node(
            "std.tensor.abs",
            "Absolute Value",
            "|x| elementwise; checked for integers (|−128| is not an i8).",
        )
        .with_input(tensor_in())
        .with_output(tensor_out("The absolute values.")),
        stateless(abs),
    );
    r.register_node(
        node(
            "std.tensor.scale_offset",
            "Scale and Offset",
            "x × Scale + Offset for every element of a float tensor (1/255 maps u8 values, \
             cast to f32, onto 0 to 1).",
        )
        .with_input(tensor_in())
        .with_input(
            input("scale", "Scale", core_types::FLOAT, "The factor.")
                .with_default(Literal::Float(1.0)),
        )
        .with_input(
            input(
                "offset",
                "Offset",
                core_types::FLOAT,
                "Added after scaling.",
            )
            .with_default(Literal::Float(0.0)),
        )
        .with_output(tensor_out("The scaled tensor.")),
        stateless(scale_offset),
    );
    r.register_node(
        node(
            "std.tensor.clamp",
            "Clamp Tensor",
            "Limits every element to [Min, Max]; NaN stays NaN. For an integer tensor the \
             bounds are rounded inwards and must be representable.",
        )
        .with_input(tensor_in())
        .with_input(input("min", "Min", core_types::FLOAT, "The lower bound."))
        .with_input(input("max", "Max", core_types::FLOAT, "The upper bound."))
        .with_output(tensor_out("The clamped tensor.")),
        stateless(clamp),
    );
    r.register_node(
        node(
            "std.tensor.normalize",
            "Normalise Tensor",
            "(x − mean) ÷ std per position along Axis (per channel: the channel axis), for a \
             float tensor. Give one value for all, or one per position along the axis. The \
             statistics are the model's convention: nothing is assumed.",
        )
        .with_input(tensor_in())
        .with_input(input(
            "mean",
            "Mean",
            float_list(),
            "One value, or one per position along the axis.",
        ))
        .with_input(input(
            "std",
            "Standard Deviation",
            float_list(),
            "Non-zero; one, or one per position.",
        ))
        .with_input(axis_in(-1, "The channel axis (−1: last, as in HWC)."))
        .with_output(tensor_out("The normalised tensor.")),
        stateless(normalize),
    );
    r.register_node(
        node(
            "std.tensor.sigmoid",
            "Sigmoid",
            "1 ÷ (1 + e^−x) for every element of a float tensor.",
        )
        .with_input(tensor_in())
        .with_output(tensor_out("Values in [0, 1].")),
        stateless(sigmoid),
    );
    r.register_node(
        node(
            "std.tensor.softmax",
            "Softmax",
            "exp(x) ÷ Σ exp(x) along an axis of a float tensor (computed in f64 with the \
             maximum subtracted). Turns scores into values that sum to 1; they are only \
             probabilities if the model was trained and calibrated for it.",
        )
        .with_input(tensor_in())
        .with_input(axis_in(-1, "The axis to normalise along."))
        .with_output(tensor_out("Values that sum to 1 along the axis.")),
        stateless(softmax),
    );
    r.register_node(
        node(
            "std.tensor.reduce",
            "Reduce Tensor",
            "Combines the elements along the listed axes (all when empty): sum, mean, \
             minimum, maximum or standard deviation. Sums of integers are checked i64 (u64 \
             for u64); means and deviations of integers are f64; floats accumulate in f64 \
             and keep their type. The minimum or maximum of nothing is `empty-reduction`.",
        )
        .with_input(tensor_in())
        .with_input(enum_in(
            "reduction",
            "Reduction",
            REDUCTION,
            "sum",
            "How to combine.",
        ))
        .with_input(
            input(
                "axes",
                "Axes",
                int_list(),
                "The axes to reduce; empty: all.",
            )
            .with_default(Literal::List(vec![])),
        )
        .with_input(
            input(
                "keep_dims",
                "Keep Axes",
                core_types::BOOL,
                "Keep reduced axes with length 1.",
            )
            .with_default(Literal::Bool(false)),
        )
        .with_output(tensor_out("The reduced tensor.")),
        stateless(reduce),
    );
    for (id, name, largest) in [
        ("std.tensor.argmax", "Argmax", true),
        ("std.tensor.argmin", "Argmin", false),
    ] {
        let description = format!(
            "The index (i64) of the {} element along an axis; the first on ties; a NaN is \
             chosen first, as in NumPy.",
            if largest { "largest" } else { "smallest" }
        );
        let definition = NodeDefinition::new(NodeTypeId::from_static(id), name)
            .with_description(description)
            .with_category(CATEGORY)
            .with_input(tensor_in())
            .with_input(axis_in(-1, "The axis to search."))
            .with_input(
                input(
                    "keep_dims",
                    "Keep Axis",
                    core_types::BOOL,
                    "Keep the axis with length 1.",
                )
                .with_default(Literal::Bool(false)),
            )
            .with_output(tensor_out("The indices."));
        if largest {
            r.register_node(definition, stateless(|ctx| arg_extreme(ctx, true)));
        } else {
            r.register_node(definition, stateless(|ctx| arg_extreme(ctx, false)));
        }
    }
    r.register_node(
        node(
            "std.tensor.top_k",
            "Top K",
            "The K largest (or smallest) elements along an axis, sorted, with their indices \
             (i64). Ties keep the lower index first; NaN ranks above every number.",
        )
        .with_input(tensor_in())
        .with_input(axis_in(-1, "The axis to search."))
        .with_input(input(
            "k",
            "K",
            core_types::INT,
            "How many; at most the axis length.",
        ))
        .with_input(
            input(
                "largest",
                "Largest",
                core_types::BOOL,
                "The largest (true) or smallest.",
            )
            .with_default(Literal::Bool(true)),
        )
        .with_output(output(
            "values",
            "Values",
            tensor_ty(),
            "The selected elements.",
        ))
        .with_output(output(
            "indices",
            "Indices",
            tensor_ty(),
            "Their positions along the axis.",
        )),
        stateless(top_k),
    );
    r.register_node(
        node(
            "std.tensor.dequantize",
            "Dequantise Tensor",
            "Scale × (stored − Zero Point) as f32, for an integer tensor of a quantised model.",
        )
        .with_input(tensor_in())
        .with_input(input(
            "scale",
            "Scale",
            core_types::FLOAT,
            "Finite and positive.",
        ))
        .with_input(
            input(
                "zero_point",
                "Zero Point",
                core_types::INT,
                "The stored value of 0.",
            )
            .with_default(Literal::Int(0)),
        )
        .with_output(tensor_out("Real values (f32).")),
        stateless(dequantize),
    );
    r.register_node(
        node(
            "std.tensor.quantize",
            "Quantise Tensor",
            "round(x ÷ Scale) + Zero Point (ties to even), saturated to u8 or i8, for a float \
             tensor. The result records its scale and zero point. NaN is `out-of-range`.",
        )
        .with_input(tensor_in())
        .with_input(input(
            "scale",
            "Scale",
            core_types::FLOAT,
            "Finite and positive.",
        ))
        .with_input(
            input(
                "zero_point",
                "Zero Point",
                core_types::INT,
                "The stored value of 0.",
            )
            .with_default(Literal::Int(0)),
        )
        .with_input(element_in("u8"))
        .with_output(tensor_out("The quantised tensor.")),
        stateless(quantize),
    );
    r.register_node(
        node(
            "std.tensor.shape",
            "Tensor Shape",
            "The tensor's shape, rank, element count and element type.",
        )
        .with_input(tensor_in())
        .with_output(output(
            "shape",
            "Shape",
            int_list(),
            "The length of each axis.",
        ))
        .with_output(output(
            "rank",
            "Rank",
            core_types::INT,
            "The number of axes.",
        ))
        .with_output(output(
            "count",
            "Count",
            core_types::INT,
            "The number of elements.",
        ))
        .with_output(output(
            "element",
            "Element Type",
            ELEMENT,
            "The element type.",
        )),
        stateless(shape),
    );
    r.register_node(
        node(
            "std.tensor.statistics",
            "Tensor Statistics",
            "Minimum and maximum (NaN excluded, infinities included), mean and population \
             standard deviation of the finite elements, and the counts of NaN and infinite \
             elements. Reads every element; NaN where undefined.",
        )
        .with_input(tensor_in())
        .with_output(output(
            "min",
            "Min",
            core_types::FLOAT,
            "The smallest element.",
        ))
        .with_output(output(
            "max",
            "Max",
            core_types::FLOAT,
            "The largest element.",
        ))
        .with_output(output(
            "mean",
            "Mean",
            core_types::FLOAT,
            "Of the finite elements.",
        ))
        .with_output(output(
            "std_dev",
            "Standard Deviation",
            core_types::FLOAT,
            "Of the finite elements.",
        ))
        .with_output(output(
            "nan",
            "NaN Count",
            core_types::INT,
            "Elements that are NaN.",
        ))
        .with_output(output(
            "infinite",
            "Infinite Count",
            core_types::INT,
            "Elements that are ±∞.",
        )),
        stateless(statistics),
    );
    r.register_node(
        node(
            "std.tensor.element_at",
            "Tensor Element",
            "The element at an index (one entry per axis) as a float; 64-bit integers beyond \
             2^53 are rounded.",
        )
        .with_input(tensor_in())
        .with_input(input(
            "index",
            "Index",
            int_list(),
            "One position per axis.",
        ))
        .with_output(output("value", "Value", core_types::FLOAT, "The element.")),
        stateless(element_at),
    );
    r.register_node(
        node(
            "std.tensor.to_list",
            "Tensor to List",
            "Every element in C order as a list of floats, for small tensors (class scores, \
             a box). More elements than Limit is `too-many-elements`.",
        )
        .with_input(tensor_in())
        .with_input(
            input(
                "limit",
                "Limit",
                core_types::INT,
                "The most elements returned.",
            )
            .with_default(Literal::Int(DEFAULT_LIST_LIMIT)),
        )
        .with_output(output("values", "Values", float_list(), "The elements.")),
        stateless(to_list),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{output, run_node, run_node_in};

    fn t(shape: &[usize], data: impl Into<HostData>) -> Value {
        Value::Tensor(Tensor::from_host(shape, data.into()).unwrap())
    }
    fn tensor_of(v: &Value) -> Tensor {
        match v {
            Value::Tensor(t) => t.clone(),
            other => panic!("{other:?}"),
        }
    }
    fn run(node: &'static str, inputs: &[(&'static str, Value)]) -> Tensor {
        tensor_of(&output(&run_node(node, inputs).unwrap(), "tensor"))
    }
    fn fail(node: &'static str, inputs: &[(&'static str, Value)]) -> String {
        run_node(node, inputs).unwrap_err().code.unwrap_or_default()
    }
    fn values(t: &Tensor) -> Vec<f64> {
        t.head(usize::MAX)
            .unwrap()
            .into_iter()
            .map(Element::as_f64)
            .collect()
    }
    fn ints(v: &[i64]) -> Value {
        Value::list(
            core_types::INT.into(),
            v.iter().map(|&i| Value::Int(i)).collect(),
        )
        .unwrap()
    }
    fn floats(v: &[f64]) -> Value {
        Value::list(
            core_types::FLOAT.into(),
            v.iter().map(|&f| Value::Float(f)).collect(),
        )
        .unwrap()
    }
    fn en(ty: TypeId, name: &'static str) -> Value {
        Value::enumeration(ty, VariantId::new(name).unwrap())
    }
    fn op(name: &'static str, a: Value, b: Value) -> Result<Tensor, String> {
        run_node(
            "std.tensor.elementwise",
            &[("operation", en(OPERATION, name)), ("a", a), ("b", b)],
        )
        .map(|o| tensor_of(&output(&o, "tensor")))
        .map_err(|e| e.code.unwrap_or_default())
    }

    #[test]
    fn what_changing_between_pictures_and_tensors_copies_is_counted() {
        use ov_core::memory::{CopyKind, copies_of_thread};
        let image = Image::from_vec(5, 4, PixelFormat::Rgb8, vec![7; 60]).unwrap();
        let before = copies_of_thread();
        let t = tensor_from_image(&image, true, true).unwrap();
        image_from_tensor(&t, true).unwrap();
        let made = copies_of_thread().since(&before);
        assert_eq!(made.of(CopyKind::ImageToTensor), 60);
        assert_eq!(made.of(CopyKind::TensorToImage), 60);
        // Written out in the order of its axes only where it is not already.
        let before = copies_of_thread();
        let plain = Tensor::from_host(&[2, 3], vec![1.0f32; 6].into()).unwrap();
        plain.contiguous().unwrap();
        assert_eq!(copies_of_thread().since(&before).total(), 0);
        plain.permute(&[1, 0]).unwrap().contiguous().unwrap();
        assert_eq!(
            copies_of_thread().since(&before).of(CopyKind::Materialized),
            24
        );
    }

    #[test]
    fn images_become_tensors_and_back_with_their_frame() {
        // A 2×2 RGB image: pixel (x, y) = (10x + y, 100 + x, 200 + y).
        let mut px = Vec::new();
        for y in 0..2u8 {
            for x in 0..2u8 {
                px.extend_from_slice(&[10 * x + y, 100 + x, 200 + y]);
            }
        }
        let image = Image::from_vec(2, 2, PixelFormat::Rgb8, px)
            .unwrap()
            .with_spatial(ov_core::ImageSpatial::at("part", 5.0, 7.0));
        let hwc = run(
            "std.tensor.from_image",
            &[("image", Value::Image(image.clone()))],
        );
        assert_eq!(hwc.shape(), &[2, 2, 3]);
        assert_eq!(hwc.element(), ElementType::U8);
        // [y=0][x=1] = (10, 101, 200).
        assert_eq!(
            values(&hwc.slice(0, 0, 1, 1).unwrap().slice(1, 1, 2, 1).unwrap()),
            [10.0, 101.0, 200.0]
        );
        let chw = run(
            "std.tensor.from_image",
            &[
                ("image", Value::Image(image.clone())),
                ("layout", en(LAYOUT, "chw")),
                ("batch", Value::Bool(true)),
            ],
        );
        assert_eq!(chw.shape(), &[1, 3, 2, 2]);
        // Red plane in C order: (0,0)=0, (1,0)=10, (0,1)=1, (1,1)=11.
        assert_eq!(values(&chw)[..4], [0.0, 10.0, 1.0, 11.0]);
        assert_eq!(chw.axis_names().unwrap()[0].as_ref(), "batch");
        for (tensor, layout) in [(hwc, "hwc"), (chw, "chw")] {
            let back = output(
                &run_node(
                    "std.tensor.to_image",
                    &[
                        ("tensor", Value::Tensor(tensor)),
                        ("layout", en(LAYOUT, layout)),
                    ],
                )
                .unwrap(),
                "image",
            );
            let Value::Image(back) = back else { panic!() };
            assert_eq!(back.format(), PixelFormat::Rgb8);
            assert_eq!(back.row(1), image.row(1));
            assert_eq!(back.frame(), "part");
            assert_eq!(back.spatial().origin(), (5.0, 7.0));
            assert_eq!(back.source(), image.source(), "same acquisition");
        }
        // gray32f and gray16 keep their values.
        let f = Image::from_vec(
            2,
            1,
            PixelFormat::Gray32F,
            [1.5f32, -2.0]
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect(),
        )
        .unwrap();
        let ft = run("std.tensor.from_image", &[("image", Value::Image(f))]);
        assert_eq!(
            (ft.element(), values(&ft)),
            (ElementType::F32, vec![1.5, -2.0])
        );
        let g =
            Image::from_vec(1, 1, PixelFormat::Gray16, 40000u16.to_le_bytes().to_vec()).unwrap();
        assert_eq!(
            values(&run("std.tensor.from_image", &[("image", Value::Image(g))])),
            [40000.0]
        );
        // No pixel format for three f32 channels.
        assert_eq!(
            fail(
                "std.tensor.to_image",
                &[("tensor", t(&[2, 2, 3], vec![0f32; 12]))]
            ),
            "unsupported-conversion"
        );
        assert_eq!(
            fail(
                "std.tensor.to_image",
                &[("tensor", t(&[2, 1, 1, 1], vec![0u8; 2]))]
            ),
            "unsupported-conversion"
        );
    }

    #[test]
    fn construction_checks_every_value() {
        let x = run(
            "std.tensor.from_values",
            &[
                ("values", floats(&[1.0, 2.5, -3.0, 4.0])),
                ("shape", ints(&[2, 2])),
            ],
        );
        assert_eq!(
            (x.element(), x.shape()),
            (ElementType::F32, &[2usize, 2][..])
        );
        let code = |vals: &[f64], el: &'static str| {
            fail(
                "std.tensor.from_values",
                &[
                    ("values", floats(vals)),
                    ("shape", ints(&[vals.len() as i64])),
                    ("element", en(ELEMENT, el)),
                ],
            )
        };
        assert_eq!(code(&[2.5], "i32"), "out-of-range");
        assert_eq!(code(&[256.0], "u8"), "out-of-range");
        assert_eq!(code(&[2.0], "bool"), "out-of-range");
        assert_eq!(
            fail(
                "std.tensor.from_values",
                &[
                    ("values", floats(&[1.0, 2.0, 3.0])),
                    ("shape", ints(&[2, 2]))
                ]
            ),
            "shape-mismatch"
        );
        let big = run(
            "std.tensor.from_integers",
            &[("values", ints(&[i64::MAX, -1])), ("shape", ints(&[2]))],
        );
        assert_eq!(big.get(&[0]).unwrap(), Element::Int(i64::MAX), "exact");
        assert_eq!(
            fail(
                "std.tensor.from_integers",
                &[
                    ("values", ints(&[-1])),
                    ("shape", ints(&[1])),
                    ("element", en(ELEMENT, "u64"))
                ]
            ),
            "out-of-range"
        );
        let f = run(
            "std.tensor.full",
            &[
                ("shape", ints(&[2, 3])),
                ("element", en(ELEMENT, "i16")),
                ("value", Value::Float(-7.0)),
            ],
        );
        assert_eq!(values(&f), [-7.0; 6]);
        let r = run(
            "std.tensor.range",
            &[("end", Value::Float(1.0)), ("step", Value::Float(0.25))],
        );
        assert_eq!(values(&r), [0.0, 0.25, 0.5, 0.75]);
    }

    #[test]
    fn arithmetic_broadcasts_and_checks_integers() {
        // [[1, 2, 3], [4, 5, 6]] + [10, 20, 30] = [[11, 22, 33], [14, 25, 36]].
        let sum = op(
            "add",
            t(&[2, 3], vec![1i32, 2, 3, 4, 5, 6]),
            t(&[3], vec![10i32, 20, 30]),
        )
        .unwrap();
        assert_eq!(values(&sum), [11.0, 22.0, 33.0, 14.0, 25.0, 36.0]);
        // A column [2, 1] against a row [3]: an outer product.
        let outer = op(
            "multiply",
            t(&[2, 1], vec![2.0f64, 3.0]),
            t(&[3], vec![1.0f64, 10.0, 100.0]),
        )
        .unwrap();
        assert_eq!(outer.shape(), &[2, 3]);
        assert_eq!(values(&outer), [2.0, 20.0, 200.0, 3.0, 30.0, 300.0]);
        assert_eq!(
            op("add", t(&[1], vec![200u8]), t(&[1], vec![100u8])).unwrap_err(),
            "integer-overflow"
        );
        assert_eq!(
            op("subtract", t(&[1], vec![1u8]), t(&[1], vec![2u8])).unwrap_err(),
            "integer-overflow"
        );
        assert_eq!(
            op("divide", t(&[1], vec![7i32]), t(&[1], vec![0i32])).unwrap_err(),
            "division-by-zero"
        );
        assert_eq!(
            op("divide", t(&[1], vec![i64::MIN]), t(&[1], vec![-1i64])).unwrap_err(),
            "integer-overflow"
        );
        // −7 ÷ 2 truncates toward zero.
        assert_eq!(
            values(&op("divide", t(&[1], vec![-7i32]), t(&[1], vec![2i32])).unwrap()),
            [-3.0]
        );
        assert_eq!(
            op("add", t(&[1], vec![1u8]), t(&[1], vec![1.0f32])).unwrap_err(),
            "element-type-mismatch"
        );
        assert_eq!(
            op("add", t(&[2], vec![1.0f32, 2.0]), t(&[3], vec![1.0f32; 3])).unwrap_err(),
            "invalid-broadcast"
        );
        // Float division by zero is IEEE: infinity; NaN propagates through max.
        assert_eq!(
            values(&op("divide", t(&[1], vec![1.0f32]), t(&[1], vec![0.0f32])).unwrap()),
            [f64::INFINITY]
        );
        assert!(
            values(&op("maximum", t(&[1], vec![f32::NAN]), t(&[1], vec![1.0f32])).unwrap())[0]
                .is_nan()
        );
        // f16: 1 + 2^-11 rounds (ties to even) to 1; 1 + 2^-10 is exact.
        let half = |v: f32| HostData::F16(vec![ov_core::tensor::f32_to_f16(v)].into());
        let s = op("add", t(&[1], half(1.0)), t(&[1], half(2f32.powi(-11)))).unwrap();
        assert_eq!((s.element(), values(&s)), (ElementType::F16, vec![1.0]));
        let s = op("add", t(&[1], half(1.0)), t(&[1], half(2f32.powi(-10)))).unwrap();
        assert_eq!(values(&s), [1.0 + 2f64.powi(-10)]);
    }

    #[test]
    fn comparisons_selection_and_thresholds() {
        let a = t(&[4], vec![1.0f32, f32::NAN, 3.0, 4.0]);
        let b = t(&[], vec![3.0f32]);
        let cmp = |c: &'static str| {
            values(&run(
                "std.tensor.compare",
                &[
                    ("comparison", en(COMPARISON, c)),
                    ("a", a.clone()),
                    ("b", b.clone()),
                ],
            ))
        };
        assert_eq!(cmp("greater_equal"), [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(cmp("not_equal"), [1.0, 1.0, 0.0, 1.0], "NaN ≠ 3 is true");
        assert_eq!(cmp("less"), [1.0, 0.0, 0.0, 0.0]);
        let cond = t(&[3], vec![true, false, true]);
        let s = run(
            "std.tensor.select",
            &[
                ("condition", cond),
                ("a", t(&[3], vec![1i64, 2, 3])),
                ("b", t(&[], vec![0i64])),
            ],
        );
        assert_eq!(values(&s), [1.0, 0.0, 3.0]);
        let th = run(
            "std.tensor.threshold",
            &[
                ("tensor", a),
                ("threshold", Value::Float(3.0)),
                ("inclusive", Value::Bool(false)),
            ],
        );
        assert_eq!(values(&th), [0.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn casts_round_to_even_and_refuse_or_saturate() {
        let cast = |v: Value, el: &'static str, sat: bool| {
            run_node(
                "std.tensor.cast",
                &[
                    ("tensor", v),
                    ("element", en(ELEMENT, el)),
                    ("saturate", Value::Bool(sat)),
                ],
            )
            .map(|o| values(&tensor_of(&output(&o, "tensor"))))
            .map_err(|e| e.code.unwrap_or_default())
        };
        assert_eq!(
            cast(t(&[4], vec![2.5f32, 3.5, -0.5, 254.6]), "u8", false).unwrap(),
            [2.0, 4.0, 0.0, 255.0]
        );
        assert_eq!(
            cast(t(&[1], vec![-1.0f32]), "u8", false).unwrap_err(),
            "out-of-range"
        );
        assert_eq!(
            cast(t(&[2], vec![-1.0f32, 300.0]), "u8", true).unwrap(),
            [0.0, 255.0]
        );
        assert_eq!(
            cast(t(&[1], vec![f32::NAN]), "i32", true).unwrap_err(),
            "out-of-range"
        );
        assert_eq!(
            cast(t(&[1], vec![f32::INFINITY]), "i32", false).unwrap_err(),
            "out-of-range"
        );
        assert_eq!(
            cast(t(&[1], vec![300i32]), "i8", false).unwrap_err(),
            "out-of-range"
        );
        assert_eq!(cast(t(&[1], vec![300i32]), "i8", true).unwrap(), [127.0]);
        assert_eq!(
            cast(t(&[1], vec![1e39f64]), "f32", false).unwrap_err(),
            "out-of-range"
        );
        assert_eq!(
            cast(t(&[1], vec![1e39f64]), "f32", true).unwrap(),
            [f64::from(f32::MAX)]
        );
        assert_eq!(
            cast(t(&[1], vec![70000.0f32]), "f16", true).unwrap(),
            [65504.0]
        );
        assert_eq!(
            cast(t(&[1], vec![f64::INFINITY]), "f32", false).unwrap(),
            [f64::INFINITY],
            "∞ stays ∞"
        );
        assert_eq!(
            cast(t(&[3], vec![0u8, 128, 255]), "f32", false).unwrap(),
            [0.0, 128.0, 255.0]
        );
        assert_eq!(
            cast(t(&[1], vec![1u8]), "bool", false).unwrap_err(),
            "unsupported-element-type"
        );
        assert_eq!(
            cast(t(&[2], vec![true, false]), "u8", false).unwrap(),
            [1.0, 0.0]
        );
    }

    #[test]
    fn reductions_follow_their_documented_types() {
        let reduce = |v: Value, r: &'static str, axes: &[i64]| {
            run_node(
                "std.tensor.reduce",
                &[
                    ("tensor", v),
                    ("reduction", en(REDUCTION, r)),
                    ("axes", ints(axes)),
                ],
            )
            .map(|o| tensor_of(&output(&o, "tensor")))
            .map_err(|e| e.code.unwrap_or_default())
        };
        // u8 sums do not wrap: 255 + 255 = 510 as i64.
        let s = reduce(t(&[2], vec![255u8, 255]), "sum", &[]).unwrap();
        assert_eq!(
            (s.element(), s.shape(), values(&s)),
            (ElementType::I64, &[][..], vec![510.0])
        );
        // [[1, 2, 3], [4, 5, 6]]: sums over axis 1 = [6, 15], over axis 0 = [5, 7, 9].
        let m = t(&[2, 3], vec![1i32, 2, 3, 4, 5, 6]);
        assert_eq!(
            values(&reduce(m.clone(), "sum", &[1]).unwrap()),
            [6.0, 15.0]
        );
        assert_eq!(
            values(&reduce(m.clone(), "sum", &[0]).unwrap()),
            [5.0, 7.0, 9.0]
        );
        let mean = reduce(m.clone(), "mean", &[]).unwrap();
        assert_eq!(
            (mean.element(), values(&mean)),
            (ElementType::F64, vec![3.5])
        );
        assert_eq!(
            values(&reduce(m.clone(), "max", &[-1]).unwrap()),
            [3.0, 6.0]
        );
        // Population standard deviation of 1..6: sqrt(35/12).
        let sd = values(&reduce(m, "std_dev", &[]).unwrap())[0];
        assert!((sd - (35.0f64 / 12.0).sqrt()).abs() < 1e-12);
        assert!(values(&reduce(t(&[2], vec![1.0f32, f32::NAN]), "max", &[]).unwrap())[0].is_nan());
        assert_eq!(
            reduce(t(&[0], Vec::<f32>::new()), "min", &[]).unwrap_err(),
            "empty-reduction"
        );
        assert_eq!(
            values(&reduce(t(&[0], Vec::<f32>::new()), "sum", &[]).unwrap()),
            [0.0]
        );
        assert_eq!(
            reduce(t(&[1], vec![i64::MAX]).clone(), "sum", &[])
                .map(|t| values(&t))
                .unwrap(),
            [i64::MAX as f64]
        );
        assert_eq!(
            reduce(t(&[2], vec![i64::MAX, 1]), "sum", &[]).unwrap_err(),
            "integer-overflow"
        );
        assert_eq!(
            reduce(t(&[2], vec![1.0f32, 2.0]), "sum", &[0, 0]).unwrap_err(),
            "invalid-axis"
        );
        let keep = run_node(
            "std.tensor.reduce",
            &[
                ("tensor", t(&[2, 3], vec![0f32; 6])),
                ("axes", ints(&[1])),
                ("keep_dims", Value::Bool(true)),
            ],
        )
        .unwrap();
        assert_eq!(tensor_of(&output(&keep, "tensor")).shape(), &[2, 1]);
    }

    #[test]
    fn argmax_top_k_softmax_and_sigmoid() {
        let scores = t(&[2, 3], vec![0.1f32, 0.7, 0.7, 5.0, 1.0, -2.0]);
        let am = run("std.tensor.argmax", &[("tensor", scores.clone())]);
        assert_eq!(
            (am.element(), values(&am)),
            (ElementType::I64, vec![1.0, 0.0]),
            "first on ties"
        );
        assert_eq!(
            values(&run("std.tensor.argmin", &[("tensor", scores.clone())])),
            [0.0, 2.0]
        );
        assert_eq!(
            values(&run(
                "std.tensor.argmax",
                &[("tensor", t(&[3], vec![1.0f32, f32::NAN, 9.0]))]
            )),
            [1.0]
        );
        let top = run_node(
            "std.tensor.top_k",
            &[("tensor", scores.clone()), ("k", Value::Int(2))],
        )
        .unwrap();
        assert_eq!(
            values(&tensor_of(&output(&top, "values"))),
            [0.7f32 as f64, 0.7f32 as f64, 5.0, 1.0]
        );
        assert_eq!(
            values(&tensor_of(&output(&top, "indices"))),
            [1.0, 2.0, 0.0, 1.0]
        );
        // Along axis 0 the largest of each column: [5, 1, 0.7] at rows [1, 1, 0].
        let top = run_node(
            "std.tensor.top_k",
            &[
                ("tensor", scores),
                ("k", Value::Int(1)),
                ("axis", Value::Int(0)),
            ],
        )
        .unwrap();
        let v = tensor_of(&output(&top, "values"));
        assert_eq!(v.shape(), &[1, 3]);
        assert_eq!(values(&v), [5.0, 1.0, 0.7f32 as f64]);
        assert_eq!(
            values(&tensor_of(&output(&top, "indices"))),
            [1.0, 1.0, 0.0]
        );
        // softmax([1, 2, 3]) = e^k / (e + e² + e³): 0.0900306, 0.2447285, 0.6652410.
        let sm = run(
            "std.tensor.softmax",
            &[("tensor", t(&[3], vec![1.0f64, 2.0, 3.0]))],
        );
        let expected = [
            0.090_030_573_170_380_46,
            0.244_728_471_054_797_64,
            0.665_240_955_774_821_9,
        ];
        for (a, b) in values(&sm).iter().zip(expected) {
            assert!((a - b).abs() < 1e-15, "{a} vs {b}");
        }
        // Large logits do not overflow (the maximum is subtracted).
        let big = run(
            "std.tensor.softmax",
            &[("tensor", t(&[2], vec![1000.0f32, 1000.0]))],
        );
        assert_eq!(values(&big), [0.5, 0.5]);
        let sg = run(
            "std.tensor.sigmoid",
            &[("tensor", t(&[2], vec![0.0f32, 2.0]))],
        );
        assert_eq!(values(&sg)[0], 0.5);
        assert!((values(&sg)[1] - 0.880_797_077_977_882_3).abs() < 1e-7);
        assert_eq!(
            fail("std.tensor.softmax", &[("tensor", t(&[2], vec![1u8, 2]))]),
            "unsupported-element-type"
        );
    }

    #[test]
    fn shape_operations_are_views_where_possible() {
        let x = t(&[2, 3], vec![1i32, 2, 3, 4, 5, 6]);
        let tr = run(
            "std.tensor.permute",
            &[("tensor", x.clone()), ("order", ints(&[1, 0]))],
        );
        assert_eq!(values(&tr), [1.0, 4.0, 2.0, 5.0, 3.0, 6.0]);
        assert!(tr.shares_buffer_with(&tensor_of(&x)));
        let r = run(
            "std.tensor.reshape",
            &[("tensor", x.clone()), ("shape", ints(&[3, -1]))],
        );
        assert_eq!(r.shape(), &[3, 2]);
        let sl = run(
            "std.tensor.slice",
            &[
                ("tensor", x.clone()),
                ("axis", Value::Int(1)),
                ("start", Value::Int(-2)),
                ("end", Value::Int(99)),
            ],
        );
        assert_eq!(values(&sl), [2.0, 3.0, 5.0, 6.0]);
        let list = |v: Vec<Value>| Value::list(tensor_ty(), v).unwrap();
        let c = run(
            "std.tensor.concatenate",
            &[
                ("tensors", list(vec![x.clone(), x.clone()])),
                ("axis", Value::Int(1)),
            ],
        );
        assert_eq!(c.shape(), &[2, 6]);
        assert_eq!(values(&c)[..6], [1.0, 2.0, 3.0, 1.0, 2.0, 3.0]);
        let s = run(
            "std.tensor.stack",
            &[("tensors", list(vec![x.clone(), x.clone()]))],
        );
        assert_eq!(s.shape(), &[2, 2, 3]);
        assert_eq!(
            fail(
                "std.tensor.stack",
                &[("tensors", list(vec![x.clone(), t(&[3], vec![1i32, 2, 3])]))]
            ),
            "shape-mismatch"
        );
        // BGR from RGB: gather the channel axis in reverse.
        let g = run(
            "std.tensor.gather",
            &[
                ("tensor", x.clone()),
                ("axis", Value::Int(1)),
                ("indices", ints(&[2, 1, 0])),
            ],
        );
        assert_eq!(values(&g), [3.0, 2.0, 1.0, 6.0, 5.0, 4.0]);
        let parts = run_node(
            "std.tensor.split",
            &[
                ("tensor", x.clone()),
                ("axis", Value::Int(1)),
                ("sizes", ints(&[1, 2])),
            ],
        )
        .unwrap();
        let Value::List(parts) = output(&parts, "tensors") else {
            panic!()
        };
        assert_eq!(values(&tensor_of(&parts.items()[1])), [2.0, 3.0, 5.0, 6.0]);
        assert_eq!(
            fail("std.tensor.split", &[("tensor", x), ("sizes", ints(&[1]))]),
            "invalid-split"
        );
    }

    #[test]
    fn normalisation_scaling_and_quantisation() {
        // HWC [1, 2, 3] in f32: (x − mean_c) ÷ std_c per channel.
        let px = t(&[1, 2, 3], vec![0.5f32, 0.5, 0.5, 1.0, 0.0, 0.25]);
        let n = run(
            "std.tensor.normalize",
            &[
                ("tensor", px),
                ("mean", floats(&[0.5, 0.25, 0.0])),
                ("std", floats(&[0.5, 0.25, 0.5])),
            ],
        );
        assert_eq!(values(&n), [0.0, 1.0, 1.0, 1.0, -1.0, 0.5]);
        assert_eq!(
            fail(
                "std.tensor.normalize",
                &[
                    ("tensor", t(&[1, 3], vec![0f32; 3])),
                    ("mean", floats(&[0.0, 0.0])),
                    ("std", floats(&[1.0]))
                ]
            ),
            "shape-mismatch"
        );
        let s = run(
            "std.tensor.scale_offset",
            &[
                ("tensor", t(&[2], vec![0.0f32, 255.0])),
                ("scale", Value::Float(1.0 / 255.0)),
            ],
        );
        assert_eq!(values(&s), [0.0, 1.0]);
        let c = run(
            "std.tensor.clamp",
            &[
                ("tensor", t(&[3], vec![-5i32, 3, 50])),
                ("min", Value::Float(0.0)),
                ("max", Value::Float(10.0)),
            ],
        );
        assert_eq!(values(&c), [0.0, 3.0, 10.0]);
        // 0.5 ÷ 0.1 + 10 = 15; 1000 saturates at 255; −0.25 → −2.5 → −2 (even) + 10 = 8.
        let q = run(
            "std.tensor.quantize",
            &[
                ("tensor", t(&[3], vec![0.5f32, 1000.0, -0.25])),
                ("scale", Value::Float(0.1)),
                ("zero_point", Value::Int(10)),
            ],
        );
        assert_eq!(values(&q), [15.0, 255.0, 8.0]);
        assert_eq!(q.quantization().unwrap().zero_points, [10]);
        let d = run(
            "std.tensor.dequantize",
            &[
                ("tensor", Value::Tensor(q)),
                ("scale", Value::Float(0.1)),
                ("zero_point", Value::Int(10)),
            ],
        );
        assert!((values(&d)[0] - 0.5).abs() < 1e-6);
        assert_eq!(
            values(&run(
                "std.tensor.abs",
                &[("tensor", t(&[2], vec![-3i8, 4]))]
            )),
            [3.0, 4.0]
        );
        assert_eq!(
            fail("std.tensor.abs", &[("tensor", t(&[1], vec![i8::MIN]))]),
            "integer-overflow"
        );
    }

    #[test]
    fn inspection_nodes_report_without_dumping() {
        let x = t(&[2, 2], vec![1.0f64, f64::NAN, -3.0, f64::INFINITY]);
        let s = run_node("std.tensor.statistics", &[("tensor", x.clone())]).unwrap();
        assert!(matches!(output(&s, "nan"), Value::Int(1)));
        assert!(matches!(output(&s, "infinite"), Value::Int(1)));
        assert!(matches!(output(&s, "mean"), Value::Float(m) if m == -1.0));
        let sh = run_node("std.tensor.shape", &[("tensor", x.clone())]).unwrap();
        assert!(matches!(output(&sh, "count"), Value::Int(4)));
        let at = run_node(
            "std.tensor.element_at",
            &[("tensor", x.clone()), ("index", ints(&[1, 0]))],
        )
        .unwrap();
        assert!(matches!(output(&at, "value"), Value::Float(v) if v == -3.0));
        assert_eq!(
            fail(
                "std.tensor.element_at",
                &[("tensor", x.clone()), ("index", ints(&[2, 0]))]
            ),
            "invalid-index"
        );
        assert_eq!(
            fail(
                "std.tensor.to_list",
                &[("tensor", x.clone()), ("limit", Value::Int(3))]
            ),
            "too-many-elements"
        );
        // The summary carries metadata and a preview, never all elements.
        let big = t(&[1000], vec![0.5f32; 1000]);
        let json = ov_core::serde_json::to_string(&big.summary()).unwrap();
        assert!(json.len() < 300, "{json}");
        assert!(json.contains("\"shape\":[1000]") && json.contains("\"element\":\"f32\""));
    }

    #[test]
    fn tensors_are_saved_and_loaded_with_a_checksum() {
        let dir = std::env::temp_dir().join(format!("ov-std-tensor-file-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let x = Tensor::from_host(&[2, 3], HostData::from(vec![1i16, -2, 3, -4, 5, -6]))
            .unwrap()
            .with_axis_names(vec!["row".into(), "column".into()])
            .unwrap();
        let format = ov_core::tensor_file::resource_format();
        for file in format
            .codec
            .encode(&Value::Tensor(x.clone()), "scores")
            .unwrap()
        {
            std::fs::write(dir.join(&file.name), &file.bytes).unwrap();
        }
        let loaded = run_node_in(
            "core.tensor.load",
            &[("path", Value::String("scores.ovtensor.json".into()))],
            &dir,
        )
        .unwrap();
        let y = tensor_of(&output(&loaded, "tensor"));
        assert_eq!((y.element(), y.shape()), (ElementType::I16, x.shape()));
        assert_eq!(values(&y), values(&x));
        assert_eq!(y.axis_names().unwrap()[1].as_ref(), "column");
        // A changed byte in the data is caught.
        let npy = dir.join("scores.npy");
        let mut bytes = std::fs::read(&npy).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        std::fs::write(&npy, bytes).unwrap();
        let err = run_node_in(
            "core.tensor.load",
            &[("path", Value::String("scores.ovtensor.json".into()))],
            &dir,
        )
        .unwrap_err();
        assert_eq!(err.code.as_deref(), Some("checksum-mismatch"));
        let err = run_node_in(
            "core.tensor.load",
            &[("path", Value::String("gone.ovtensor.json".into()))],
            &dir,
        )
        .unwrap_err();
        assert_eq!(err.code.as_deref(), Some("tensor-not-found"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
