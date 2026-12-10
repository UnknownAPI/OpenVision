//! Channels and colour spaces (M6-D): split, merge and conversions between
//! RGB and HSV, HLS, Lab and YCrCb.
//!
//! OpenVision images have no BGR or HSV pixel format: a colour image is
//! `rgb8` or `rgba8`, red first. A colour space other than RGB is returned
//! as one `gray32f` field per channel, named, with the value ranges of
//! OpenCV's floating-point conversions (documented per node): never packed
//! into an `rgb8` image whose channels would silently mean something else,
//! and never quantised to 8 bits (OpenCV's 8-bit HSV halves the hue).
//! Conversions back to RGB saturate to 0–255 and round; the node says so.

use opencv::core::{self, Mat, MatTraitConst, Vector};
use opencv::imgproc;
use ov_core::{
    ExecContext, Image, InputDefinition, Literal, NodeDefinition, NodeError, NodeTypeId,
    OutputDefinition, PixelFormat, PortId, Registrar, Type, Value, core_types, stateless,
};

use crate::interop::{image_from_mat, lend_pointwise, opencv_error, require_format};

const CATEGORY: &str = "OpenCV/Colour";

fn input(id: &'static str, name: &str, ty: impl Into<Type>) -> InputDefinition {
    InputDefinition::new(PortId::from_static(id), name, ty)
}

fn output(id: &'static str, name: &str, ty: impl Into<Type>) -> OutputDefinition {
    OutputDefinition::new(PortId::from_static(id), name, ty)
}

/// Requires `other` to have the size and placement of `first`.
pub(crate) fn require_same_placement(
    first: &Image,
    other: &Image,
    node: &str,
    port: &str,
) -> Result<(), NodeError> {
    if (first.width(), first.height()) != (other.width(), other.height()) {
        return Err(NodeError::invalid_input(format!(
            "{node}: {port} is {}×{}, the first image {}×{}",
            other.width(),
            other.height(),
            first.width(),
            first.height()
        ))
        .with_code("size-mismatch"));
    }
    if first.spatial().frame != other.spatial().frame
        || first.spatial().to_frame != other.spatial().to_frame
    {
        return Err(NodeError::invalid_input(format!(
            "{node}: {port} is placed differently from the first image (frame `{}` and `{}`)",
            first.frame(),
            other.frame()
        ))
        .with_code("frame-mismatch"));
    }
    Ok(())
}

fn optional_image(ctx: &ExecContext<'_>, port: &str) -> Result<Option<Image>, NodeError> {
    Ok(match ctx.input_value(port)? {
        Value::Optional(o) => match o.value() {
            Some(Value::Image(i)) => Some(i.clone()),
            _ => None,
        },
        Value::Image(i) => Some(i.clone()),
        _ => None,
    })
}

fn split_channels(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    require_format(
        &image,
        &[PixelFormat::Rgb8, PixelFormat::Rgba8],
        "Split Channels",
    )?;
    let planes = lend_pointwise(&image, |src, _| {
        let mut planes = Vector::<Mat>::new();
        core::split(src, &mut planes).map_err(opencv_error)?;
        planes
            .iter()
            .map(|plane| image_from_mat(&plane, PixelFormat::Gray8))
            .collect::<Result<Vec<_>, _>>()
    })?;
    let mut planes = planes.into_iter().map(|p| p.derived_from(&image));
    for port in ["red", "green", "blue"] {
        let plane = planes
            .next()
            .ok_or_else(|| NodeError::internal("OpenCV returned too few channels"))?;
        ctx.set_output(port, plane)?;
    }
    let alpha = match planes.next() {
        Some(alpha) => Value::some(Value::Image(alpha)),
        None => Value::none(core_types::IMAGE.into()),
    };
    ctx.set_output("alpha", alpha)
}

fn merge_channels(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let red: Image = ctx.input("red")?;
    let green: Image = ctx.input("green")?;
    let blue: Image = ctx.input("blue")?;
    let alpha = optional_image(ctx, "alpha")?;
    let node = "Merge Channels";
    let mut planes = vec![("red", &red), ("green", &green), ("blue", &blue)];
    if let Some(alpha) = &alpha {
        planes.push(("alpha", alpha));
    }
    for (port, plane) in &planes {
        require_format(plane, &[PixelFormat::Gray8], &format!("{node} ({port})"))?;
        require_same_placement(&red, plane, node, port)?;
    }
    let format = if alpha.is_some() {
        PixelFormat::Rgba8
    } else {
        PixelFormat::Rgb8
    };
    // Lend each plane in turn; the matrices are copied into the vector
    // OpenCV merges (headers only for views), all within the borrows.
    let merged = lend_pointwise(&red, |r, _| {
        lend_pointwise(&green, |g, _| {
            lend_pointwise(&blue, |b, _| {
                let mut list = Vector::<Mat>::new();
                for m in [r, g, b] {
                    list.push(m.try_clone().map_err(opencv_error)?);
                }
                let mut dst = Mat::default();
                match &alpha {
                    Some(alpha) => lend_pointwise(alpha, |a, _| {
                        list.push(a.try_clone().map_err(opencv_error)?);
                        core::merge(&list, &mut dst).map_err(opencv_error)
                    })?,
                    None => core::merge(&list, &mut dst).map_err(opencv_error)?,
                }
                image_from_mat(&dst, format)
            })
        })
    })?;
    ctx.set_output("image", merged.derived_from(&red))
}

/// A colour space: the OpenCV codes both ways and its channels.
struct Space {
    to: i32,
    from: i32,
    /// Port id, name and range description of each channel.
    channels: [(&'static str, &'static str, &'static str); 3],
}

fn space(id: &str) -> Option<Space> {
    Some(match id {
        "hsv" => Space {
            to: imgproc::COLOR_RGB2HSV,
            from: imgproc::COLOR_HSV2RGB,
            channels: [
                (
                    "hue",
                    "Hue",
                    "Hue in degrees, 0 to 360 (0 red, 120 green, 240 blue); 0 for grays.",
                ),
                ("saturation", "Saturation", "Saturation, 0 to 1."),
                ("value", "Value", "Value (the largest of R, G, B), 0 to 1."),
            ],
        },
        "hls" => Space {
            to: imgproc::COLOR_RGB2HLS,
            from: imgproc::COLOR_HLS2RGB,
            channels: [
                ("hue", "Hue", "Hue in degrees, 0 to 360; 0 for grays."),
                ("lightness", "Lightness", "Lightness, 0 to 1."),
                ("saturation", "Saturation", "Saturation, 0 to 1."),
            ],
        },
        "lab" => Space {
            to: imgproc::COLOR_RGB2Lab,
            from: imgproc::COLOR_Lab2RGB,
            channels: [
                ("lightness", "L*", "CIE L*, 0 to 100."),
                (
                    "a",
                    "a*",
                    "CIE a*, green (negative) to red (positive), about −86 to 98.",
                ),
                (
                    "b",
                    "b*",
                    "CIE b*, blue (negative) to yellow (positive), about −108 to 95.",
                ),
            ],
        },
        "ycrcb" => Space {
            to: imgproc::COLOR_RGB2YCrCb,
            from: imgproc::COLOR_YCrCb2RGB,
            channels: [
                ("luma", "Y", "Luma (BT.601 weights), 0 to 1."),
                ("cr", "Cr", "Red difference, 0 to 1 (0.5 neutral)."),
                ("cb", "Cb", "Blue difference, 0 to 1 (0.5 neutral)."),
            ],
        },
        "luv" => Space {
            to: imgproc::COLOR_RGB2Luv,
            from: imgproc::COLOR_Luv2RGB,
            channels: [
                ("lightness", "L*", "CIE L*, 0 to 100."),
                (
                    "u",
                    "u*",
                    "CIE u*, about −83 to 175 for sRGB colours (0 for grays).",
                ),
                (
                    "v",
                    "v*",
                    "CIE v*, about −134 to 107 for sRGB colours (0 for grays).",
                ),
            ],
        },
        "xyz" => Space {
            to: imgproc::COLOR_RGB2XYZ,
            from: imgproc::COLOR_XYZ2RGB,
            channels: [
                ("x", "X", "CIE X (D65), 0 to 0.9505 for white."),
                ("y", "Y", "CIE Y, relative luminance, 0 to 1."),
                ("z", "Z", "CIE Z (D65), 0 to 1.0888 for white."),
            ],
        },
        "yuv" => Space {
            to: imgproc::COLOR_RGB2YUV,
            from: imgproc::COLOR_YUV2RGB,
            channels: [
                ("luma", "Y", "Luma (BT.601 weights), 0 to 1."),
                (
                    "u",
                    "U",
                    "Blue difference 0.492 (B − Y), offset by 0.5 (neutral).",
                ),
                (
                    "v",
                    "V",
                    "Red difference 0.877 (R − Y), offset by 0.5 (neutral).",
                ),
            ],
        },
        _ => return None,
    })
}

const SPACES: [(&str, &str, &str); 7] = [
    ("hsv", "HSV", "hue, saturation, value"),
    ("hls", "HLS", "hue, lightness, saturation"),
    ("lab", "Lab", "CIE L*a*b* (sRGB, D65 white point)"),
    ("ycrcb", "YCrCb", "luma and colour differences (BT.601)"),
    ("luv", "Luv", "CIE L*u*v* (sRGB, D65 white point)"),
    (
        "xyz",
        "XYZ",
        "CIE XYZ (sRGB primaries, D65), linear in the 0–1 RGB values",
    ),
    ("yuv", "YUV", "analogue YUV (BT.601), chroma offset by 0.5"),
];

fn rgb_to(ctx: &mut ExecContext<'_>, id: &str) -> Result<(), NodeError> {
    let space = space(id).ok_or_else(|| NodeError::internal("unknown colour space"))?;
    let image: Image = ctx.input("image")?;
    require_format(&image, &[PixelFormat::Rgb8], "Colour conversion")?;
    let planes = lend_pointwise(&image, |src, _| {
        // 8-bit RGB to 0–1 floats: the floating-point conversions keep the
        // full hue resolution and give Lab in its own units.
        let mut float = Mat::default();
        src.convert_to(&mut float, core::CV_32FC3, 1.0 / 255.0, 0.0)
            .map_err(opencv_error)?;
        let mut converted = Mat::default();
        imgproc::cvt_color_def(&float, &mut converted, space.to).map_err(opencv_error)?;
        let mut planes = Vector::<Mat>::new();
        core::split(&converted, &mut planes).map_err(opencv_error)?;
        planes
            .iter()
            .map(|plane| image_from_mat(&plane, PixelFormat::Gray32F))
            .collect::<Result<Vec<_>, _>>()
    })?;
    for ((port, _, _), plane) in space.channels.iter().zip(planes) {
        ctx.set_output(port, plane.derived_from(&image))?;
    }
    Ok(())
}

fn to_rgb(ctx: &mut ExecContext<'_>, id: &str) -> Result<(), NodeError> {
    let space = space(id).ok_or_else(|| NodeError::internal("unknown colour space"))?;
    let node = "Colour conversion to RGB";
    let mut planes = Vec::new();
    for (port, _, _) in space.channels {
        let plane: Image = ctx.input(port)?;
        require_format(&plane, &[PixelFormat::Gray32F], &format!("{node} ({port})"))?;
        if let Some(first) = planes.first() {
            require_same_placement(first, &plane, node, port)?;
        }
        planes.push(plane);
    }
    let [c0, c1, c2] = [&planes[0], &planes[1], &planes[2]];
    let rgb = lend_pointwise(c0, |a, _| {
        lend_pointwise(c1, |b, _| {
            lend_pointwise(c2, |c, _| {
                let mut list = Vector::<Mat>::new();
                for m in [a, b, c] {
                    list.push(m.try_clone().map_err(opencv_error)?);
                }
                let mut merged = Mat::default();
                core::merge(&list, &mut merged).map_err(opencv_error)?;
                let mut float = Mat::default();
                imgproc::cvt_color_def(&merged, &mut float, space.from).map_err(opencv_error)?;
                // 0–1 to 0–255, rounded and saturated.
                let mut bytes = Mat::default();
                float
                    .convert_to(&mut bytes, core::CV_8UC3, 255.0, 0.0)
                    .map_err(opencv_error)?;
                image_from_mat(&bytes, PixelFormat::Rgb8)
            })
        })
    })?;
    ctx.set_output("image", rgb.derived_from(c0))
}

pub fn register(r: &mut Registrar) {
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("opencv.core.split_channels"),
            "Split Channels",
        )
        .with_description(
            "The channels of an rgb8 or rgba8 image as gray8 images, red first (OpenCV \
             `cv::split`): each of the input's size, frame and source. Alpha is empty for rgb8.",
        )
        .with_category(CATEGORY)
        .with_input(input("image", "Image", core_types::IMAGE))
        .with_output(output("red", "Red", core_types::IMAGE))
        .with_output(output("green", "Green", core_types::IMAGE))
        .with_output(output("blue", "Blue", core_types::IMAGE))
        .with_output(output(
            "alpha",
            "Alpha",
            Type::optional(core_types::IMAGE.into()),
        )),
        stateless(split_channels),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("opencv.core.merge_channels"),
            "Merge Channels",
        )
        .with_description(
            "An rgb8 image from three gray8 images, or rgba8 when Alpha is given (OpenCV \
             `cv::merge`), in the order of the ports: to reorder channels, connect them \
             differently. All of the first image's size and placement (`size-mismatch`, \
             `frame-mismatch`); the result takes Red's frame and source.",
        )
        .with_category(CATEGORY)
        .with_input(input("red", "Red", core_types::IMAGE))
        .with_input(input("green", "Green", core_types::IMAGE))
        .with_input(input("blue", "Blue", core_types::IMAGE))
        .with_input(
            input("alpha", "Alpha", Type::optional(core_types::IMAGE.into()))
                .with_default(Literal::Null)
                .with_description("Opacity, gray8; empty for an rgb8 result."),
        )
        .with_output(output("image", "Image", core_types::IMAGE)),
        stateless(merge_channels),
    );
    for (id, name, what) in SPACES {
        let Some(space) = space(id) else { continue };
        let channels = space
            .channels
            .iter()
            .map(|(_, name, range)| format!("{name}: {range}"))
            .collect::<Vec<_>>()
            .join(" ");
        let mut to = NodeDefinition::new(
            NodeTypeId::new(format!("opencv.imgproc.rgb_to_{id}"))
                .unwrap_or_else(|_| NodeTypeId::from_static("opencv.imgproc.invalid")),
            format!("RGB to {name}"),
        )
        .with_description(format!(
            "Converts an rgb8 image to {what} (OpenCV `cv::cvtColor` on 0–1 floats), one \
             gray32f field per channel of the input's size, frame and source: never packed \
             into an 8-bit image, so no hue is halved and no value clipped. {channels}"
        ))
        .with_category(CATEGORY)
        .with_input(input("image", "Image", core_types::IMAGE));
        for (port, name, range) in space.channels {
            to = to.with_output(output(port, name, core_types::IMAGE).with_description(range));
        }
        let mut from = NodeDefinition::new(
            NodeTypeId::new(format!("opencv.imgproc.{id}_to_rgb"))
                .unwrap_or_else(|_| NodeTypeId::from_static("opencv.imgproc.invalid")),
            format!("{name} to RGB"),
        )
        .with_description(format!(
            "Converts {what} back to an rgb8 image (OpenCV `cv::cvtColor`): three gray32f \
             fields of one size and placement, in the ranges RGB to {name} gives; the result \
             is rounded and saturated to 0–255 and takes the first field's frame and source. \
             {channels}"
        ))
        .with_category(CATEGORY);
        for (port, name, range) in space.channels {
            from = from.with_input(input(port, name, core_types::IMAGE).with_description(range));
        }
        from = from.with_output(output("image", "Image", core_types::IMAGE));
        r.register_node(to, stateless(move |ctx| rgb_to(ctx, id)));
        r.register_node(from, stateless(move |ctx| to_rgb(ctx, id)));
    }
}
