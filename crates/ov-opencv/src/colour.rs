//! Statistics per channel and colour corrections (M6-I): channel
//! statistics within a mask, a threshold whose level is chosen within a
//! mask, lookup tables, gray-world white balance and colour distance.
//!
//! Like every OpenCV node, results keep the input's size, frame and
//! source; a mask must have the image's size and placement
//! (`size-mismatch`, `frame-mismatch`).

use opencv::core::{self, Mat, MatTraitConst, MatTraitConstManual, Scalar, Vector, VectorToVec};
use opencv::imgproc;
use ov_core::{
    EnumVariant, ExecContext, Image, InputDefinition, Literal, NodeDefinition, NodeError,
    NodeTypeId, OutputDefinition, PixelFormat, PortId, Registrar, Type, TypeDefinition, TypeId,
    Value, VariantId, core_types, parse_color, stateless,
};

use crate::channels::require_same_placement;
use crate::interop::{image_from_mat, lend_pointwise, opencv_error, require_format};

const STATISTICS: &str = "OpenCV/Statistics";
const THRESHOLDING: &str = "OpenCV/Thresholding";
const COLOUR: &str = "OpenCV/Colour";
const MASK_METHOD: TypeId = TypeId::from_static("opencv.mask_threshold_method");
const DISTANCE_SPACE: TypeId = TypeId::from_static("opencv.colour_distance_space");

fn input(id: &'static str, name: &str, ty: impl Into<Type>) -> InputDefinition {
    InputDefinition::new(PortId::from_static(id), name, ty)
}

fn output(id: &'static str, name: &str, ty: impl Into<Type>) -> OutputDefinition {
    OutputDefinition::new(PortId::from_static(id), name, ty)
}

fn optional_mask() -> InputDefinition {
    input("mask", "Mask", Type::optional(core_types::IMAGE.into())).with_default(Literal::Null)
}

fn floats(values: impl IntoIterator<Item = f64>) -> Result<Value, NodeError> {
    Value::list(
        core_types::FLOAT.into(),
        values.into_iter().map(Value::Float).collect(),
    )
    .map_err(|e| NodeError::internal(e.to_string()))
}

/// The mask on `port` (gray8, the image's size and placement), if one is
/// given.
fn mask_of(
    ctx: &ExecContext<'_>,
    port: &str,
    image: &Image,
    node: &str,
) -> Result<Option<Image>, NodeError> {
    let value = match ctx.input_value(port)? {
        Value::Optional(o) => o.value().cloned(),
        other => Some(other.clone()),
    };
    match value {
        Some(Value::Image(mask)) => {
            require_format(&mask, &[PixelFormat::Gray8], &format!("{node} ({port})"))?;
            require_same_placement(image, &mask, node, port)?;
            Ok(Some(mask))
        }
        _ => Ok(None),
    }
}

/// Runs `work` with the image and the mask lent (an empty matrix without
/// a mask).
fn with_mask<R>(
    image: &Image,
    mask: Option<&Image>,
    work: impl FnOnce(&Mat, &Mat) -> Result<R, NodeError>,
) -> Result<R, NodeError> {
    lend_pointwise(image, |src, _| {
        let src = src.try_clone().map_err(opencv_error)?;
        match mask {
            Some(mask) => lend_pointwise(mask, |m, _| {
                let m = m.try_clone().map_err(opencv_error)?;
                work(&src, &m)
            }),
            None => work(&src, &Mat::default()),
        }
    })
}

fn empty_mask(node: &str) -> NodeError {
    NodeError::invalid_input(format!("{node}: the mask selects no pixel")).with_code("empty-mask")
}

fn channel_statistics(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let node = "Channel Statistics";
    let image: Image = ctx.input("image")?;
    require_format(
        &image,
        &[
            PixelFormat::Gray8,
            PixelFormat::Gray16,
            PixelFormat::Gray32F,
            PixelFormat::Rgb8,
            PixelFormat::Rgba8,
        ],
        node,
    )?;
    let mask = mask_of(ctx, "mask", &image, node)?;
    let (means, deviations, count) = with_mask(&image, mask.as_ref(), |src, m| {
        let count = if m.empty() {
            i64::from(src.rows()) * i64::from(src.cols())
        } else {
            i64::from(core::count_non_zero(m).map_err(opencv_error)?)
        };
        let mut mean = Vector::<f64>::new();
        let mut deviation = Vector::<f64>::new();
        core::mean_std_dev(src, &mut mean, &mut deviation, m).map_err(opencv_error)?;
        Ok((mean.to_vec(), deviation.to_vec(), count))
    })?;
    if count == 0 {
        return Err(empty_mask(node));
    }
    let channels = image.format().channels();
    ctx.set_output("means", floats(means.into_iter().take(channels))?)?;
    ctx.set_output("std_devs", floats(deviations.into_iter().take(channels))?)?;
    ctx.set_output("count", Value::Int(count))
}

/// Otsu's level over a histogram: the `t` maximising the between-class
/// variance of `≤ t` and `> t`.
fn otsu(histogram: &[u64; 256]) -> f64 {
    let total: u64 = histogram.iter().sum();
    let sum: f64 = histogram
        .iter()
        .enumerate()
        .map(|(v, &n)| v as f64 * n as f64)
        .sum();
    let (mut below, mut below_sum) = (0u64, 0.0);
    let (mut best, mut level) = (-1.0, 0.0);
    for (t, &n) in histogram.iter().enumerate() {
        below += n;
        below_sum += t as f64 * n as f64;
        let above = total - below;
        if below == 0 || above == 0 {
            continue;
        }
        let (w0, w1) = (below as f64, above as f64);
        let (m0, m1) = (below_sum / w0, (sum - below_sum) / w1);
        let variance = w0 * w1 * (m0 - m1) * (m0 - m1);
        if variance > best {
            best = variance;
            level = t as f64;
        }
    }
    level
}

fn masked_threshold(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let node = "Threshold in Mask";
    let image: Image = ctx.input("image")?;
    require_format(&image, &[PixelFormat::Gray8], node)?;
    let mask = mask_of(ctx, "mask", &image, node)?
        .ok_or_else(|| NodeError::invalid_input(format!("{node}: a mask is required")))?;
    let otsu_level = ctx.input_variant("method")? == "otsu";
    let fixed: f64 = ctx.input("threshold")?;
    let invert: bool = ctx.input("invert")?;
    if !otsu_level && !fixed.is_finite() {
        return Err(NodeError::invalid_input(format!(
            "{node}: the threshold must be a finite number, not {fixed}"
        ))
        .with_code("invalid-threshold"));
    }
    let (result, level) = with_mask(&image, Some(&mask), |src, m| {
        let mut histogram = [0u64; 256];
        for y in 0..src.rows() {
            let (row, inside) = (
                src.at_row::<u8>(y).map_err(opencv_error)?,
                m.at_row::<u8>(y).map_err(opencv_error)?,
            );
            for (&v, &k) in row.iter().zip(inside) {
                if k != 0 {
                    histogram[usize::from(v)] += 1;
                }
            }
        }
        if histogram.iter().all(|&n| n == 0) {
            return Err(empty_mask(node));
        }
        let level = if otsu_level { otsu(&histogram) } else { fixed };
        let kind = if invert {
            imgproc::THRESH_BINARY_INV
        } else {
            imgproc::THRESH_BINARY
        };
        let mut above = Mat::default();
        imgproc::threshold(src, &mut above, level, 255.0, kind).map_err(opencv_error)?;
        let mut dst = Mat::default();
        core::bitwise_and(&above, m, &mut dst, &core::no_array()).map_err(opencv_error)?;
        Ok((image_from_mat(&dst, PixelFormat::Gray8)?, level))
    })?;
    ctx.set_output("mask", result.derived_from(&image))?;
    ctx.set_output("threshold", Value::Float(level))
}

fn lookup_table(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let node = "Lookup Table";
    let image: Image = ctx.input("image")?;
    require_format(
        &image,
        &[PixelFormat::Gray8, PixelFormat::Rgb8, PixelFormat::Rgba8],
        node,
    )?;
    let invalid =
        |why: String| NodeError::invalid_input(format!("{node}: {why}")).with_code("invalid-table");
    let table = match ctx.input_value("table")? {
        Value::List(list) => list
            .items()
            .iter()
            .map(|v| match v {
                Value::Int(i) => {
                    u8::try_from(*i).map_err(|_| invalid(format!("{i} is outside 0–255")))
                }
                _ => Err(invalid("entries must be integers".into())),
            })
            .collect::<Result<Vec<u8>, _>>()?,
        _ => return Err(invalid("the table must be a list".into())),
    };
    if table.len() != 256 {
        return Err(invalid(format!(
            "the table has {} entries, 256 are needed",
            table.len()
        )));
    }
    let format = image.format();
    let result = lend_pointwise(&image, |src, _| {
        let lut = Mat::from_slice(&table).map_err(opencv_error)?;
        let mut dst = Mat::default();
        core::lut(src, &lut, &mut dst).map_err(opencv_error)?;
        image_from_mat(&dst, format)
    })?;
    ctx.set_output("image", result.derived_from(&image))
}

fn white_balance(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let node = "White Balance";
    let image: Image = ctx.input("image")?;
    require_format(&image, &[PixelFormat::Rgb8], node)?;
    let reference = mask_of(ctx, "reference", &image, node)?;
    let (result, gains) = with_mask(&image, reference.as_ref(), |src, m| {
        if !m.empty() && core::count_non_zero(m).map_err(opencv_error)? == 0 {
            return Err(empty_mask(node));
        }
        let mean = core::mean(src, m).map_err(opencv_error)?;
        let means = [mean[0], mean[1], mean[2]];
        if means.iter().any(|&v| v <= 0.0) {
            return Err(NodeError::invalid_input(format!(
                "{node}: a channel of the reference is black ({means:?}): no gain balances it"
            ))
            .with_code("dark-reference"));
        }
        let grey = means.iter().sum::<f64>() / 3.0;
        let gains = means.map(|v| grey / v);
        let mut dst = Mat::default();
        core::multiply(
            src,
            &Scalar::new(gains[0], gains[1], gains[2], 1.0),
            &mut dst,
            1.0,
            -1,
        )
        .map_err(opencv_error)?;
        Ok((image_from_mat(&dst, PixelFormat::Rgb8)?, gains))
    })?;
    ctx.set_output("image", result.derived_from(&image))?;
    ctx.set_output("gains", floats(gains)?)
}

fn colour_distance(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let node = "Colour Distance";
    let image: Image = ctx.input("image")?;
    require_format(&image, &[PixelFormat::Rgb8], node)?;
    let text: std::sync::Arc<str> = ctx.input("colour")?;
    let [r, g, b, _] = parse_color(&text).map_err(|why| {
        NodeError::invalid_input(format!("{node}: {why}")).with_code("invalid-colour")
    })?;
    let lab = ctx.input_variant("space")? == "lab";
    let distance = lend_pointwise(&image, |src, _| {
        // Lab from 0–1 floats (L 0–100); RGB in 0–255 units.
        let scale = if lab { 1.0 / 255.0 } else { 1.0 };
        let mut float = Mat::default();
        src.convert_to(&mut float, core::CV_32FC3, scale, 0.0)
            .map_err(opencv_error)?;
        let reference = Mat::new_rows_cols_with_default(
            1,
            1,
            core::CV_32FC3,
            Scalar::new(
                f64::from(r) * scale,
                f64::from(g) * scale,
                f64::from(b) * scale,
                0.0,
            ),
        )
        .map_err(opencv_error)?;
        let (pixels, reference) = if lab {
            let mut p = Mat::default();
            imgproc::cvt_color_def(&float, &mut p, imgproc::COLOR_RGB2Lab).map_err(opencv_error)?;
            let mut q = Mat::default();
            imgproc::cvt_color_def(&reference, &mut q, imgproc::COLOR_RGB2Lab)
                .map_err(opencv_error)?;
            (p, q)
        } else {
            (float, reference)
        };
        let at = *reference.at_2d::<core::Vec3f>(0, 0).map_err(opencv_error)?;
        let mut difference = Mat::default();
        core::subtract(
            &pixels,
            &Scalar::new(f64::from(at[0]), f64::from(at[1]), f64::from(at[2]), 0.0),
            &mut difference,
            &core::no_array(),
            -1,
        )
        .map_err(opencv_error)?;
        let mut planes = Vector::<Mat>::new();
        core::split(&difference, &mut planes).map_err(opencv_error)?;
        let plane = |i: usize| planes.get(i).map_err(opencv_error);
        let mut two = Mat::default();
        core::magnitude(&plane(0)?, &plane(1)?, &mut two).map_err(opencv_error)?;
        let mut three = Mat::default();
        core::magnitude(&two, &plane(2)?, &mut three).map_err(opencv_error)?;
        image_from_mat(&three, PixelFormat::Gray32F)
    })?;
    ctx.set_output("distance", distance.derived_from(&image))
}

pub fn register(r: &mut Registrar) {
    r.register_type(TypeDefinition::enumeration(
        MASK_METHOD,
        "Threshold in Mask Method",
        "How Threshold in Mask chooses its level.",
        vec![
            EnumVariant::new(VariantId::from_static("fixed"), "Fixed")
                .with_description("The level given as Threshold."),
            EnumVariant::new(VariantId::from_static("otsu"), "Otsu")
                .with_description("Otsu's level over the pixels inside the mask only."),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        DISTANCE_SPACE,
        "Colour Distance Space",
        "The space Colour Distance measures in.",
        vec![
            EnumVariant::new(VariantId::from_static("lab"), "Lab (ΔE 1976)").with_description(
                "Euclidean distance in CIE L*a*b* (D65): ΔE*ab, about 2.3 is a just \
                 noticeable difference.",
            ),
            EnumVariant::new(VariantId::from_static("rgb"), "RGB")
                .with_description("Euclidean distance of the 0–255 RGB values."),
        ],
    ));
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("opencv.core.channel_statistics"),
            "Channel Statistics",
        )
        .with_description(
            "The mean and the population standard deviation of each channel (OpenCV \
             `cv::meanStdDev`), red first for colour images, over the whole image or the \
             non-zero pixels of a gray8 mask of the image's size and placement. Count is the \
             number of pixels used; a mask that selects none is `empty-mask`.",
        )
        .with_category(STATISTICS)
        .with_input(input("image", "Image", core_types::IMAGE))
        .with_input(optional_mask().with_description("Where to measure; the whole image if empty."))
        .with_output(output(
            "means",
            "Means",
            Type::list(core_types::FLOAT.into()),
        ))
        .with_output(output(
            "std_devs",
            "Standard Deviations",
            Type::list(core_types::FLOAT.into()),
        ))
        .with_output(output("count", "Count", core_types::INT)),
        stateless(channel_statistics),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("opencv.imgproc.masked_threshold"),
            "Threshold in Mask",
        )
        .with_description(
            "Thresholds a gray8 image only inside a gray8 mask: 255 where the mask is set and \
             the pixel is above the level (at or below it with Invert), 0 elsewhere, of the \
             input's size, frame and source. With Otsu the level is chosen from the pixels \
             inside the mask only, so a dark background outside the part does not pull it \
             (OpenCV's own Otsu sees the whole image). The level used is an output.",
        )
        .with_category(THRESHOLDING)
        .with_input(input("image", "Image", core_types::IMAGE))
        .with_input(
            input("mask", "Mask", core_types::IMAGE)
                .with_description("gray8; non-zero where the threshold applies."),
        )
        .with_input(
            input("method", "Method", MASK_METHOD).with_default(Literal::String("otsu".into())),
        )
        .with_input(
            input("threshold", "Threshold", core_types::FLOAT)
                .with_default(Literal::Float(127.0))
                .with_description("The level for Fixed; pixels strictly above it are above."),
        )
        .with_input(input("invert", "Invert", core_types::BOOL).with_default(Literal::Bool(false)))
        .with_output(output("mask", "Mask", core_types::IMAGE))
        .with_output(output("threshold", "Threshold", core_types::FLOAT)),
        stateless(masked_threshold),
    );
    r.register_node(
        NodeDefinition::new(NodeTypeId::from_static("opencv.core.lut"), "Lookup Table")
            .with_description(
                "Replaces every value v by table[v] (OpenCV `cv::LUT`) in a gray8, rgb8 or \
                 rgba8 image, each channel (alpha included) through the same table of 256 \
                 integers 0–255 (`invalid-table` otherwise). Same size, format, frame and \
                 source.",
            )
            .with_category(COLOUR)
            .with_input(input("image", "Image", core_types::IMAGE))
            .with_input(input("table", "Table", Type::list(core_types::INT.into())))
            .with_output(output("image", "Image", core_types::IMAGE)),
        stateless(lookup_table),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("opencv.imgproc.white_balance"),
            "White Balance",
        )
        .with_description(
            "Scales the channels of an rgb8 image so that the reference becomes neutral grey \
             of the same mean brightness: gray world over the whole image, or a white or grey \
             patch given as a gray8 Reference mask. The result is rounded and saturated to \
             0–255; Gains are the factors for red, green and blue. A black reference channel \
             is `dark-reference`.",
        )
        .with_category(COLOUR)
        .with_input(input("image", "Image", core_types::IMAGE))
        .with_input(
            input(
                "reference",
                "Reference",
                Type::optional(core_types::IMAGE.into()),
            )
            .with_default(Literal::Null)
            .with_description("A neutral patch; the whole image (gray world) if empty."),
        )
        .with_output(output("image", "Image", core_types::IMAGE))
        .with_output(output(
            "gains",
            "Gains",
            Type::list(core_types::FLOAT.into()),
        )),
        stateless(white_balance),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("opencv.imgproc.colour_distance"),
            "Colour Distance",
        )
        .with_description(
            "How far each pixel of an rgb8 image is from a colour (`#rrggbb` or a name; \
             `invalid-colour` otherwise), as a gray32f field of the input's size, frame and \
             source: ΔE 1976 in CIE Lab or the Euclidean distance of RGB values. Threshold it \
             for a colour mask that follows perception rather than channel ranges.",
        )
        .with_category(COLOUR)
        .with_input(input("image", "Image", core_types::IMAGE))
        .with_input(
            input("colour", "Colour", core_types::STRING)
                .with_default(Literal::String("#808080".into())),
        )
        .with_input(
            input("space", "Space", DISTANCE_SPACE).with_default(Literal::String("lab".into())),
        )
        .with_output(output("distance", "Distance", core_types::IMAGE)),
        stateless(colour_distance),
    );
}
