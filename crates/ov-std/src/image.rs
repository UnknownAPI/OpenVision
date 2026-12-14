//! Basic image nodes: loading, grayscale conversion, thresholding, counting,
//! cropping, and the spatial metadata of images (frame, origin, source).
//! Operations that keep every pixel in place pass the metadata on
//! ([`Image::derived_from`]); a crop moves the origin.

use std::sync::Arc;

use image::DynamicImage;
use ov_core::{
    Capabilities, DEFAULT_IMAGE_FRAME, EnumVariant, ExecContext, Image, InputDefinition, Literal,
    NodeDefinition, NodeError, NodeTypeId, OutputDefinition, PixelFormat, PortId, Registrar,
    TypeDefinition, TypeId, Value, VariantId, core_types, stateless,
};

use crate::geometry::{P, POINT, RECTANGLE, as_p, check_frame_name, frame_of, number, part, point};

const IMAGE: PortId = PortId::from_static("image");
/// How `std.image.threshold` maps pixels on either side of the level.
pub const THRESHOLD_MODE: TypeId = TypeId::from_static("std.image.threshold_mode");
const CATEGORY: &str = "Image";

fn image_error(error: ov_core::ImageError) -> NodeError {
    NodeError::internal(error.to_string())
}

fn require_gray(image: &Image, node: &str) -> Result<(), NodeError> {
    if image.format() == PixelFormat::Gray8 {
        Ok(())
    } else {
        Err(NodeError::invalid_input(format!(
            "{node} requires a gray8 image but received {}; convert it to grayscale first",
            image.format()
        )))
    }
}

/// Reads an image file. 8-bit gray, RGB and RGBA files keep their layout;
/// with `keep_depth`, so do 16-bit gray files (as `gray16`); every other
/// pixel type (16-bit colour, float, gray+alpha) is converted to 8-bit RGB
/// by the decoder.
fn load(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let path: Arc<str> = ctx.input("path")?;
    let keep_depth: bool = ctx.input("keep_depth")?;
    let full_path = ctx.resolve_path(&path);
    let image = read_image_with(&full_path, keep_depth)?;
    let frame = input_frame_name(ctx, "frame")?;
    let image = if &*frame == DEFAULT_IMAGE_FRAME {
        image
    } else {
        image.with_frame(frame)
    };
    ctx.set_output("image", image)
}

/// Reads an image file as `std.image.load` does (8-bit gray, RGB and RGBA
/// keep their layout; other pixel types become 8-bit RGB), in the default
/// frame. Hosts use it for what is not a run, such as dataset thumbnails.
/// Errors carry the codes `image-not-found` and `image-unreadable`.
pub fn read_image(full_path: &std::path::Path) -> Result<Image, NodeError> {
    read_image_with(full_path, false)
}

/// Like [`read_image`]; with `keep_depth` a 16-bit gray file is read as
/// `gray16` with its values unchanged instead of being converted to 8 bits.
pub fn read_image_with(full_path: &std::path::Path, keep_depth: bool) -> Result<Image, NodeError> {
    let decoded = image::open(full_path).map_err(|e| {
        let missing = matches!(&e, image::ImageError::IoError(io) if io.kind() == std::io::ErrorKind::NotFound);
        NodeError::io(format!("cannot load image `{}`: {e}", full_path.display())).with_code(
            if missing {
                "image-not-found"
            } else {
                "image-unreadable"
            },
        )
    })?;
    let (width, height) = (decoded.width(), decoded.height());
    let (format, data) = match decoded {
        DynamicImage::ImageLuma8(buffer) => (PixelFormat::Gray8, buffer.into_raw()),
        DynamicImage::ImageRgb8(buffer) => (PixelFormat::Rgb8, buffer.into_raw()),
        DynamicImage::ImageRgba8(buffer) => (PixelFormat::Rgba8, buffer.into_raw()),
        DynamicImage::ImageLuma16(buffer) if keep_depth => (
            PixelFormat::Gray16,
            buffer
                .into_raw()
                .into_iter()
                .flat_map(u16::to_le_bytes)
                .collect(),
        ),
        other => (PixelFormat::Rgb8, other.to_rgb8().into_raw()),
    };
    Image::from_vec(width, height, format, data).map_err(image_error)
}

fn input_frame_name(ctx: &ExecContext<'_>, port: &str) -> Result<Arc<str>, NodeError> {
    let frame: Arc<str> = ctx.input(port)?;
    check_frame_name(&frame)
        .map_err(|e| NodeError::invalid_input(e).with_code("invalid-frame-name"))?;
    Ok(frame)
}

fn set_frame(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let input: Image = ctx.input("image")?;
    let frame = input_frame_name(ctx, "frame")?;
    ctx.set_output("image", input.with_frame(frame))
}

fn placement(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let input: Image = ctx.input("image")?;
    let spatial = input.spatial().clone();
    ctx.set_output("frame", Value::String(spatial.frame.clone()))?;
    ctx.set_output(
        "origin",
        point(
            P {
                x: spatial.origin().0,
                y: spatial.origin().1,
            },
            &spatial.frame,
        )?,
    )?;
    let source = i64::try_from(input.source())
        .map_err(|_| NodeError::internal("the image source exceeds the integer range"))?;
    ctx.set_output("source", source)
}

/// The pixel range `[start, end)` an interval `[low, high)` of frame
/// coordinates covers, clipped to `0..size`; pixels count when their centre
/// is inside.
pub(crate) fn pixel_span(low: f64, high: f64, origin: f64, size: u32) -> (u32, u32) {
    let first = (low - origin - 0.5).ceil().max(0.0);
    let last = (high - origin - 0.5).ceil().min(f64::from(size));
    if last <= first {
        (0, 0)
    } else {
        (first as u32, last as u32)
    }
}

fn crop(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let input: Image = ctx.input("image")?;
    let rectangle = ctx.input_value("rectangle")?;
    let frame = frame_of(rectangle).unwrap_or(DEFAULT_IMAGE_FRAME);
    if frame != input.frame() {
        return Err(NodeError::invalid_input(format!(
            "the rectangle is in frame `{frame}` but the image is in `{}`; place it in the \
             image frame first",
            input.frame()
        ))
        .with_code("frame-mismatch"));
    }
    let center = as_p(part(rectangle, "center")?)?;
    let num = |name: &str| number(rectangle, name).map_err(NodeError::internal);
    let (half_w, half_h) = (num("width")? / 2.0, num("height")? / 2.0);
    let spatial = input.spatial().clone();
    // The rectangle in pixel coordinates: exact while the pixel axes stay
    // parallel to the frame's (translation, scale, flips).
    let inverse = match spatial.to_frame.inverse() {
        Some(inverse) if spatial.to_frame.is_axis_aligned() => inverse,
        _ => {
            return Err(NodeError::invalid_input(format!(
                "the image's pixels are rotated or sheared in frame `{}`, so an axis-aligned                  rectangle of the frame is not a rectangle of pixels",
                spatial.frame
            ))
            .with_code("pixel-mapping-unsupported"));
        }
    };
    let (ax, ay) = inverse.apply(center.x - half_w, center.y - half_h);
    let (bx, by) = inverse.apply(center.x + half_w, center.y + half_h);
    let (x0, x1) = pixel_span(ax.min(bx), ax.max(bx), 0.0, input.width());
    let (y0, y1) = pixel_span(ay.min(by), ay.max(by), 0.0, input.height());
    if x1 == x0 || y1 == y0 {
        return Err(NodeError::invalid_input(format!(
            "the rectangle covers no pixel of the {}×{} image",
            input.width(),
            input.height()
        ))
        .with_code("roi-outside-image"));
    }
    // The pixels of the part, not a copy of them, unless it is so small that it
    // would keep a large image in memory.
    let cropped = input
        .part(x0, y0, x1 - x0, y1 - y0)
        .ok_or_else(|| NodeError::internal("the part is inside the image"))?;
    ctx.set_output("image", cropped)
}

/// ITU-R BT.601 luma with 8-bit fixed-point weights (77, 150, 29) / 256.
fn to_grayscale(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let input: Image = ctx.input("image")?;
    if !input.format().is_8bit() {
        return Err(NodeError::invalid_input(format!(
            "the image is {}, already one channel of another depth; it has no colours to convert",
            input.format()
        ))
        .with_code("unsupported-format"));
    }
    let channels = input.format().bytes_per_pixel();
    if input.format() == PixelFormat::Gray8 {
        // Already grayscale: share the buffer instead of copying it.
        return ctx.set_output("image", input);
    }
    let mut data = Vec::with_capacity(input.pixel_count());
    for row in input.rows() {
        data.extend(row.chunks_exact(channels).map(|pixel| {
            let luma =
                77 * u32::from(pixel[0]) + 150 * u32::from(pixel[1]) + 29 * u32::from(pixel[2]);
            ((luma + 128) >> 8) as u8
        }));
    }
    let output = Image::from_vec(input.width(), input.height(), PixelFormat::Gray8, data)
        .map_err(image_error)?
        .derived_from(&input);
    ctx.set_output("image", output)
}

fn threshold(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let input: Image = ctx.input("image")?;
    let level: i64 = ctx.input("threshold")?;
    require_gray(&input, "Threshold")?;
    let level = u8::try_from(level).map_err(|_| {
        NodeError::invalid_input(format!("threshold must be within 0..=255 but is {level}"))
    })?;
    // One loop per mode, so that each can work on many pixels at once.
    fn mapped(input: &Image, map: impl Fn(u8) -> u8) -> Vec<u8> {
        let mut data = Vec::with_capacity(input.pixel_count());
        for row in input.rows() {
            data.extend(row.iter().map(|&p| map(p)));
        }
        data
    }
    let data = match ctx.input_variant("mode")? {
        "binary" => mapped(&input, |p| if p > level { 255 } else { 0 }),
        "binary_inverse" => mapped(&input, |p| if p > level { 0 } else { 255 }),
        "truncate" => mapped(&input, |p| p.min(level)),
        "to_zero" => mapped(&input, |p| if p > level { p } else { 0 }),
        other => {
            return Err(NodeError::internal(format!(
                "unknown threshold mode `{other}`"
            )));
        }
    };
    let output = Image::from_vec(input.width(), input.height(), PixelFormat::Gray8, data)
        .map_err(image_error)?
        .derived_from(&input);
    ctx.set_output("image", output)
}

fn count_nonzero(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let input: Image = ctx.input("image")?;
    require_gray(&input, "Count Foreground Pixels")?;
    let count: usize = input
        .rows()
        .map(|row| row.iter().filter(|&&p| p != 0).count())
        .sum();
    let to_int = |n: usize| {
        i64::try_from(n).map_err(|_| NodeError::internal("pixel count exceeds the integer range"))
    };
    ctx.set_output("count", to_int(count)?)?;
    ctx.set_output("total", to_int(input.pixel_count())?)
}

/// What an image is (G1 of the real-world showcase): its size, format and
/// frame, so that a workflow can, e.g., resize a mask back to its source.
fn info(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let input: Image = ctx.input("image")?;
    let (x, y) = input.spatial().origin();
    ctx.set_output("width", i64::from(input.width()))?;
    ctx.set_output("height", i64::from(input.height()))?;
    ctx.set_output("format", Value::from(input.format().to_string().as_str()))?;
    ctx.set_output(
        "channels",
        match input.format() {
            PixelFormat::Rgb8 => 3i64,
            PixelFormat::Rgba8 => 4,
            _ => 1,
        },
    )?;
    ctx.set_output("frame", Value::from(input.frame()))?;
    ctx.set_output("origin", point(P { x, y }, input.frame())?)
}

/// An optional finite limit of `to_gray8`.
fn limit(ctx: &ExecContext<'_>, port: &str) -> Result<Option<f64>, NodeError> {
    let value = match ctx.input_value(port)? {
        Value::Optional(o) => o.value(),
        v => Some(v),
    };
    match value {
        None => Ok(None),
        Some(Value::Float(v)) if v.is_finite() => Ok(Some(*v)),
        Some(Value::Int(v)) => Ok(Some(*v as f64)),
        Some(_) => Err(
            NodeError::invalid_input(format!("{port} must be a finite number"))
                .with_code("value-out-of-range"),
        ),
    }
}

/// One channel of any depth to gray8 (G2): [low, high] onto 0..=255,
/// rounded and clamped; without limits the image's own finite min and
/// max. NaN becomes 0 and is counted, never hidden.
fn to_gray8(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let input: Image = ctx.input("image")?;
    if matches!(input.format(), PixelFormat::Rgb8 | PixelFormat::Rgba8) {
        return Err(NodeError::invalid_input(format!(
            "the image is {}; convert colours with Convert to Grayscale",
            input.format()
        ))
        .with_code("unsupported-format"));
    }
    let (w, h) = (input.width(), input.height());
    let at = |x: u32, y: u32| input.scalar_at(x, y).unwrap_or(f64::NAN);
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    let (low, high) = (limit(ctx, "low")?, limit(ctx, "high")?);
    if low.is_none() || high.is_none() {
        for y in 0..h {
            for x in 0..w {
                let v = at(x, y);
                if v.is_finite() {
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
            }
        }
        if lo > hi {
            (lo, hi) = (0.0, 0.0);
        }
    }
    let (low, high) = (low.unwrap_or(lo), high.unwrap_or(hi));
    if high < low {
        return Err(
            NodeError::invalid_input(format!("High ({high}) is below Low ({low})"))
                .with_code("value-out-of-range"),
        );
    }
    let span = high - low;
    let mut nan = 0i64;
    let mut data = Vec::with_capacity(input.pixel_count());
    for y in 0..h {
        for x in 0..w {
            let v = at(x, y);
            data.push(if v.is_nan() {
                nan += 1;
                0
            } else if span > 0.0 {
                ((v - low) / span * 255.0).round().clamp(0.0, 255.0) as u8
            } else if v > low {
                255
            } else {
                0
            });
        }
    }
    let output = Image::from_vec(w, h, PixelFormat::Gray8, data)
        .map_err(image_error)?
        .derived_from(&input);
    ctx.set_output("image", output)?;
    ctx.set_output("low", low)?;
    ctx.set_output("high", high)?;
    ctx.set_output("nan", nan)
}

pub fn register(registrar: &mut Registrar) {
    let variant = |id: &'static str, name: &str, description: &str| {
        EnumVariant::new(VariantId::from_static(id), name).with_description(description)
    };
    registrar.register_type(TypeDefinition::enumeration(
        THRESHOLD_MODE,
        "Threshold Mode",
        "What a threshold does with the pixels above and below the level.",
        vec![
            variant("binary", "Binary", "Above the level 255, otherwise 0."),
            variant(
                "binary_inverse",
                "Binary Inverse",
                "Above the level 0, otherwise 255.",
            ),
            variant(
                "truncate",
                "Truncate",
                "Above the level the level itself, otherwise unchanged.",
            ),
            variant(
                "to_zero",
                "To Zero",
                "Above the level unchanged, otherwise 0.",
            ),
        ],
    ));
    registrar.register_node(
        NodeDefinition::new(NodeTypeId::from_static("std.image.load"), "Load Image")
            .with_description(
                "Loads a PNG, JPEG, BMP or PNM file. Relative paths resolve against the run's base directory. Fails with `image-not-found` when the file does not exist and `image-unreadable` when it cannot be read or decoded.",
            )
            .with_category(CATEGORY)
            .with_input(
                InputDefinition::new(PortId::from_static("path"), "Path", core_types::STRING)
                    .naming_file(&[
                        ".png", ".jpg", ".jpeg", ".bmp", ".pnm", ".pgm", ".ppm", ".pbm",
                    ])
                    .with_description("File to load."),
            )
            .with_input(
                InputDefinition::new(PortId::from_static("frame"), "Frame", core_types::STRING)
                    .with_default(Literal::String(DEFAULT_IMAGE_FRAME.into()))
                    .with_description(
                        "The coordinate frame of the pixel coordinates. Each loaded image is \
                         its own source for fixtures.",
                    ),
            )
            .with_input(
                InputDefinition::new(
                    PortId::from_static("keep_depth"),
                    "Keep 16-bit Depth",
                    core_types::BOOL,
                )
                .with_default(Literal::Bool(false))
                .with_description(
                    "Read a 16-bit grayscale file as a gray16 image with its values unchanged. \
                     Off: it is converted to 8-bit RGB, as other non-8-bit files are.",
                ),
            )
            .with_output(OutputDefinition::new(IMAGE, "Image", core_types::IMAGE))
            // Reads the file system: results depend on the file.
            .with_capabilities(Capabilities::READS_FILES),
        stateless(load),
    );
    registrar.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.image.to_grayscale"),
            "Convert to Grayscale",
        )
        .with_description(
            "Converts RGB or RGBA to 8-bit grayscale (BT.601 luma). Alpha is ignored. Frame, \
             origin and source are kept.",
        )
        .with_category(CATEGORY)
        .with_input(InputDefinition::new(IMAGE, "Image", core_types::IMAGE))
        .with_output(OutputDefinition::new(IMAGE, "Image", core_types::IMAGE)),
        stateless(to_grayscale),
    );
    // What they do to a pixel needs no other: a smaller picture shows it.
    for node in ["std.image.to_grayscale", "std.image.threshold"] {
        registrar.register_reduced_preview(
            NodeTypeId::from_static(node),
            std::sync::Arc::new(ov_core::preview::ScaledInputs::default()),
        );
    }
    registrar.register_node(
        NodeDefinition::new(NodeTypeId::from_static("std.image.threshold"), "Threshold")
            .with_description(
                "Compares every pixel of a grayscale image with a level. In the default mode pixels above the level become 255 and all others 0. Frame, origin and source are kept.",
            )
            .with_category(CATEGORY)
            .with_input(InputDefinition::new(IMAGE, "Image", core_types::IMAGE))
            .with_input(
                InputDefinition::new(
                    PortId::from_static("threshold"),
                    "Threshold",
                    core_types::INT,
                )
                .with_default(Literal::Int(128))
                .with_description("Gray level, 0 to 255."),
            )
            .with_input(
                InputDefinition::new(PortId::from_static("mode"), "Mode", THRESHOLD_MODE)
                    .with_default(Literal::String("binary".into()))
                    .with_description("How pixels on either side of the level are mapped."),
            )
            .with_output(OutputDefinition::new(IMAGE, "Mask", core_types::IMAGE)),
        stateless(threshold),
    );
    registrar.register_node(
        NodeDefinition::new(NodeTypeId::from_static("std.image.info"), "Image Info")
            .with_description(
                "What an image is: its size in pixels, pixel format, channels, frame, and the \
                 position of its top-left pixel corner in that frame (its origin).",
            )
            .with_category(CATEGORY)
            .with_input(InputDefinition::new(IMAGE, "Image", core_types::IMAGE))
            .with_output(
                OutputDefinition::new(PortId::from_static("width"), "Width", core_types::INT)
                    .with_description("Pixels per row."),
            )
            .with_output(
                OutputDefinition::new(PortId::from_static("height"), "Height", core_types::INT)
                    .with_description("Rows."),
            )
            .with_output(
                OutputDefinition::new(PortId::from_static("format"), "Format", core_types::STRING)
                    .with_description("gray8, gray16, gray32s, gray32f, rgb8 or rgba8."),
            )
            .with_output(
                OutputDefinition::new(PortId::from_static("channels"), "Channels", core_types::INT)
                    .with_description("1, 3 or 4."),
            )
            .with_output(
                OutputDefinition::new(PortId::from_static("frame"), "Frame", core_types::STRING)
                    .with_description("The coordinate frame of its pixels."),
            )
            .with_output(
                OutputDefinition::new(PortId::from_static("origin"), "Origin", POINT)
                    .with_description("Where pixel (0, 0)'s top-left corner is in the frame."),
            ),
        stateless(info),
    );
    registrar.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.image.to_gray8"),
            "Convert to 8-bit",
        )
        .with_description(
            "Maps a one-channel image of any depth (gray16, gray32s, gray32f, gray8) onto \
                 gray8: Low becomes 0, High 255, values between are scaled and rounded, values \
                 outside are clamped. Without Low or High, the image's own smallest or largest \
                 finite value; the limits used are outputs. NaN becomes 0 and is counted. Frame, \
                 origin and source are kept. Colour images are refused (`unsupported-format`).",
        )
        .with_category(CATEGORY)
        .with_input(InputDefinition::new(IMAGE, "Image", core_types::IMAGE))
        .with_input(
            InputDefinition::new(
                PortId::from_static("low"),
                "Low",
                ov_core::Type::optional(core_types::FLOAT.into()),
            )
            .with_default(Literal::Null)
            .with_description("The value that becomes 0; none: the image's smallest finite value."),
        )
        .with_input(
            InputDefinition::new(
                PortId::from_static("high"),
                "High",
                ov_core::Type::optional(core_types::FLOAT.into()),
            )
            .with_default(Literal::Null)
            .with_description(
                "The value that becomes 255; none: the image's largest finite value.",
            ),
        )
        .with_output(OutputDefinition::new(IMAGE, "Image", core_types::IMAGE))
        .with_output(
            OutputDefinition::new(PortId::from_static("low"), "Low", core_types::FLOAT)
                .with_description("The value mapped to 0."),
        )
        .with_output(
            OutputDefinition::new(PortId::from_static("high"), "High", core_types::FLOAT)
                .with_description("The value mapped to 255."),
        )
        .with_output(
            OutputDefinition::new(PortId::from_static("nan"), "NaN Pixels", core_types::INT)
                .with_description("Pixels that were NaN (written as 0)."),
        ),
        stateless(to_gray8),
    );
    registrar.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.image.count_nonzero"),
            "Count Foreground Pixels",
        )
        .with_description("Counts the non-zero pixels of a grayscale image.")
        .with_category(CATEGORY)
        .with_input(InputDefinition::new(IMAGE, "Image", core_types::IMAGE))
        .with_output(
            OutputDefinition::new(PortId::from_static("count"), "Count", core_types::INT)
                .with_description("Number of non-zero pixels."),
        )
        .with_output(
            OutputDefinition::new(PortId::from_static("total"), "Total", core_types::INT)
                .with_description("Number of pixels in the image."),
        ),
        stateless(count_nonzero),
    );
    registrar.register_node(
        NodeDefinition::new(NodeTypeId::from_static("std.image.crop"), "Crop Image")
            .with_description(
                "The pixels whose centres lie inside an axis-aligned rectangle given in the \
                 image's frame, clipped to the image. The crop keeps the frame and source and \
                 records its offset as its origin, so positions found in it are in the \
                 frame's coordinates. Fails with `roi-outside-image` when no pixel is \
                 covered and `frame-mismatch` when the rectangle is in another frame.",
            )
            .with_category(CATEGORY)
            .with_input(InputDefinition::new(IMAGE, "Image", core_types::IMAGE))
            .with_input(InputDefinition::new(
                PortId::from_static("rectangle"),
                "Rectangle",
                RECTANGLE,
            ))
            .with_output(OutputDefinition::new(IMAGE, "Image", core_types::IMAGE)),
        stateless(crop),
    );
    registrar.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.image.set_frame"),
            "Set Image Frame",
        )
        .with_description(
            "The same pixels (shared, not copied) declared to be in another coordinate \
                 frame, for example the name of the camera that took them. Origin and source \
                 are kept.",
        )
        .with_category(CATEGORY)
        .with_input(InputDefinition::new(IMAGE, "Image", core_types::IMAGE))
        .with_input(InputDefinition::new(
            PortId::from_static("frame"),
            "Frame",
            core_types::STRING,
        ))
        .with_output(OutputDefinition::new(IMAGE, "Image", core_types::IMAGE)),
        stateless(set_frame),
    );
    registrar.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("std.image.placement"),
            "Image Placement",
        )
        .with_description(
            "Where an image is: the frame of its pixel coordinates, the position of the \
                 corner of pixel (0, 0) in it, and the source (the identity of the \
                 acquisition the pixels came from, shared by images derived from it).",
        )
        .with_category(CATEGORY)
        .with_input(InputDefinition::new(IMAGE, "Image", core_types::IMAGE))
        .with_output(OutputDefinition::new(
            PortId::from_static("frame"),
            "Frame",
            core_types::STRING,
        ))
        .with_output(OutputDefinition::new(
            PortId::from_static("origin"),
            "Origin",
            POINT,
        ))
        .with_output(OutputDefinition::new(
            PortId::from_static("source"),
            "Source",
            core_types::INT,
        )),
        stateless(placement),
    );
}

#[cfg(test)]
mod tests {
    use ov_core::NodeErrorKind;

    use super::*;
    use crate::test_support::{output, run_node};

    fn image(format: PixelFormat, width: u32, height: u32, data: Vec<u8>) -> Value {
        Value::Image(Image::from_vec(width, height, format, data).unwrap())
    }

    fn as_image(value: Value) -> Image {
        match value {
            Value::Image(image) => image,
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn grayscale_uses_bt601_weights() {
        let rgb = image(
            PixelFormat::Rgb8,
            4,
            1,
            vec![255, 255, 255, 255, 0, 0, 0, 255, 0, 0, 0, 255],
        );
        let outputs = run_node("std.image.to_grayscale", &[("image", rgb)]).unwrap();
        let gray = as_image(output(&outputs, "image"));
        assert_eq!(gray.format(), PixelFormat::Gray8);
        assert_eq!(gray.data(), &[255, 77, 149, 29]);
    }

    #[test]
    fn grayscale_of_gray_shares_the_buffer() {
        let source = Image::from_vec(2, 1, PixelFormat::Gray8, vec![1, 2]).unwrap();
        let outputs = run_node(
            "std.image.to_grayscale",
            &[("image", Value::Image(source.clone()))],
        )
        .unwrap();
        assert!(as_image(output(&outputs, "image")).shares_buffer_with(&source));
    }

    #[test]
    fn a_crop_shares_the_pixels_of_a_part_worth_it() {
        let source = Image::from_vec(
            40,
            40,
            PixelFormat::Gray8,
            (0..1600).map(|i| i as u8).collect(),
        )
        .unwrap();
        let crop = |size: f64| {
            let center = point(P { x: 20.0, y: 20.0 }, source.frame()).unwrap();
            let rectangle = Value::structure(
                crate::geometry::RECTANGLE,
                vec![
                    (ov_core::FieldId::from_static("center"), center),
                    (ov_core::FieldId::from_static("width"), Value::Float(size)),
                    (ov_core::FieldId::from_static("height"), Value::Float(size)),
                ],
            );
            let inputs = [("image", source.clone().into()), ("rectangle", rectangle)];
            as_image(output(
                &run_node("std.image.crop", &inputs).unwrap(),
                "image",
            ))
        };
        let large = crop(20.0);
        assert!(large.shares_buffer_with(&source));
        assert!(!large.is_contiguous());
        assert_eq!((large.width(), large.row(0)[0]), (20, source.row(10)[10]));
        assert_eq!(large.contiguous().data().len(), 400);
        // Two bytes must not keep 1600.
        assert!(!crop(2.0).shares_buffer_with(&source));
    }

    #[test]
    fn threshold_is_strictly_greater_than() {
        let gray = image(PixelFormat::Gray8, 3, 1, vec![127, 128, 129]);
        let outputs = run_node(
            "std.image.threshold",
            &[("image", gray), ("threshold", Value::Int(128))],
        )
        .unwrap();
        assert_eq!(as_image(output(&outputs, "image")).data(), &[0, 0, 255]);
    }

    #[test]
    fn threshold_modes_map_pixels_as_documented() {
        let run = |mode: &'static str| {
            let gray = image(PixelFormat::Gray8, 3, 1, vec![100, 128, 200]);
            let outputs = run_node(
                "std.image.threshold",
                &[
                    ("image", gray),
                    ("threshold", Value::Int(128)),
                    (
                        "mode",
                        Value::enumeration(THRESHOLD_MODE, VariantId::from_static(mode)),
                    ),
                ],
            )
            .unwrap();
            as_image(output(&outputs, "image")).data().to_vec()
        };
        assert_eq!(run("binary"), [0, 0, 255]);
        assert_eq!(run("binary_inverse"), [255, 255, 0]);
        assert_eq!(run("truncate"), [100, 128, 128]);
        assert_eq!(run("to_zero"), [0, 0, 200]);
    }

    #[test]
    fn threshold_rejects_colour_images_and_bad_levels() {
        let rgb = image(PixelFormat::Rgb8, 1, 1, vec![0, 0, 0]);
        let error = run_node(
            "std.image.threshold",
            &[("image", rgb), ("threshold", Value::Int(1))],
        )
        .unwrap_err();
        assert_eq!(error.kind, NodeErrorKind::InvalidInput);

        let gray = image(PixelFormat::Gray8, 1, 1, vec![0]);
        let error = run_node(
            "std.image.threshold",
            &[("image", gray), ("threshold", Value::Int(256))],
        )
        .unwrap_err();
        assert_eq!(error.kind, NodeErrorKind::InvalidInput);
    }

    #[test]
    fn a_16_bit_png_keeps_its_values_only_when_asked() {
        let dir = std::env::temp_dir().join(format!("ov-gray16-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("deep.png");
        image::ImageBuffer::<image::Luma<u16>, Vec<u16>>::from_raw(2, 1, vec![300, 65535])
            .unwrap()
            .save(&path)
            .unwrap();
        let deep = read_image_with(&path, true).unwrap();
        assert_eq!(deep.format(), PixelFormat::Gray16);
        assert_eq!(
            (deep.u16_at(0, 0), deep.u16_at(1, 0)),
            (Some(300), Some(65535))
        );
        // Without keep_depth the decoder converts it, as before.
        assert_eq!(read_image(&path).unwrap().format(), PixelFormat::Rgb8);
        let error =
            run_node("std.image.to_grayscale", &[("image", Value::Image(deep))]).unwrap_err();
        assert_eq!(error.code.as_deref(), Some("unsupported-format"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn info_gives_size_format_frame_and_origin() {
        let image = Image::from_vec(3, 2, PixelFormat::Rgb8, vec![0; 18])
            .unwrap()
            .with_spatial(ov_core::ImageSpatial::at("board", -5.0, 7.5));
        let o = run_node("std.image.info", &[("image", Value::Image(image))]).unwrap();
        assert!(matches!(output(&o, "width"), Value::Int(3)));
        assert!(matches!(output(&o, "height"), Value::Int(2)));
        assert!(matches!(output(&o, "channels"), Value::Int(3)));
        assert_eq!(output(&o, "format").to_string(), "\"rgb8\"");
        assert_eq!(output(&o, "frame").to_string(), "\"board\"");
        let origin = output(&o, "origin");
        let field = |k: &str| match origin.as_struct().unwrap().field(k).unwrap() {
            Value::Float(v) => *v,
            other => panic!("{other:?}"),
        };
        assert_eq!((field("x"), field("y")), (-5.0, 7.5));
    }

    /// G2 of the real-world showcase: an anomaly map (gray32f) becomes a
    /// gray8 image that the 8-bit nodes accept.
    #[test]
    fn a_float_image_becomes_gray8_by_its_limits() {
        let values: [f32; 4] = [0.0, 0.25, 1.0, f32::NAN];
        let data: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        let image = Image::from_vec(4, 1, PixelFormat::Gray32F, data)
            .unwrap()
            .with_frame("map");
        let pixels = |o: &Vec<(PortId, Value)>| match output(o, "image") {
            Value::Image(i) => (i.format(), i.frame().to_owned(), i.row(0).to_vec()),
            other => panic!("{other:?}"),
        };
        // Its own range: 0 → 0, 1 → 255; NaN → 0, counted.
        let o = run_node(
            "std.image.to_gray8",
            &[("image", Value::Image(image.clone()))],
        )
        .unwrap();
        assert_eq!(
            pixels(&o),
            (PixelFormat::Gray8, "map".to_owned(), vec![0, 64, 255, 0])
        );
        assert!(matches!(output(&o, "nan"), Value::Int(1)));
        assert!(matches!(output(&o, "high"), Value::Float(h) if h == 1.0));
        // Explicit limits: 0.25 and above is white.
        let o = run_node(
            "std.image.to_gray8",
            &[
                ("image", Value::Image(image.clone())),
                ("low", Value::some(Value::Float(0.0))),
                ("high", Value::some(Value::Float(0.25))),
            ],
        )
        .unwrap();
        assert_eq!(pixels(&o).2, vec![0, 255, 255, 0]);
        // Limits the wrong way round are refused; colour is refused.
        let error = run_node(
            "std.image.to_gray8",
            &[
                ("image", Value::Image(image)),
                ("low", Value::some(Value::Float(1.0))),
                ("high", Value::some(Value::Float(0.0))),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code.as_deref(), Some("value-out-of-range"));
        let rgb = Image::from_vec(1, 1, PixelFormat::Rgb8, vec![1, 2, 3]).unwrap();
        let error = run_node("std.image.to_gray8", &[("image", Value::Image(rgb))]).unwrap_err();
        assert_eq!(error.code.as_deref(), Some("unsupported-format"));
        // Infinities do not move the limits; they are clamped to 0 and 255.
        let values: [f32; 4] = [f32::NEG_INFINITY, 2.0, 4.0, f32::INFINITY];
        let data: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        let infinite = Image::from_vec(4, 1, PixelFormat::Gray32F, data).unwrap();
        let o = run_node("std.image.to_gray8", &[("image", Value::Image(infinite))]).unwrap();
        assert_eq!(pixels(&o).2, vec![0, 0, 255, 255]);
        assert!(matches!(output(&o, "low"), Value::Float(l) if l == 2.0));
        assert!(matches!(output(&o, "nan"), Value::Int(0)));
        // gray16 by its full range.
        let deep = Image::from_vec(
            2,
            1,
            PixelFormat::Gray16,
            [0u16, 65535].iter().flat_map(|v| v.to_le_bytes()).collect(),
        )
        .unwrap();
        let o = run_node(
            "std.image.to_gray8",
            &[
                ("image", Value::Image(deep)),
                ("low", Value::some(Value::Float(0.0))),
                ("high", Value::some(Value::Float(65535.0))),
            ],
        )
        .unwrap();
        assert_eq!(pixels(&o).2, vec![0, 255]);
    }

    #[test]
    fn counts_nonzero_pixels_ignoring_row_padding() {
        let padded =
            Image::from_vec_with_stride(2, 2, PixelFormat::Gray8, 3, vec![0, 255, 99, 7, 0, 99])
                .unwrap();
        let outputs = run_node(
            "std.image.count_nonzero",
            &[("image", Value::Image(padded))],
        )
        .unwrap();
        assert!(matches!(output(&outputs, "count"), Value::Int(2)));
        assert!(matches!(output(&outputs, "total"), Value::Int(4)));
    }

    #[test]
    fn loading_a_missing_or_broken_file_is_an_io_error_with_a_code() {
        let error = run_node(
            "std.image.load",
            &[("path", Value::from("does-not-exist.png"))],
        )
        .unwrap_err();
        assert_eq!(error.kind, NodeErrorKind::Io);
        assert_eq!(error.code.as_deref(), Some("image-not-found"));

        // A file that exists but is no image says so with its own code.
        let path =
            std::env::temp_dir().join(format!("ov-std-not-an-image-{}.pgm", std::process::id()));
        std::fs::write(&path, b"P5\n4 4\n255\n").unwrap();
        let error = run_node(
            "std.image.load",
            &[("path", Value::from(path.to_string_lossy().as_ref()))],
        )
        .unwrap_err();
        let _ = std::fs::remove_file(&path);
        assert_eq!(error.kind, NodeErrorKind::Io);
        assert_eq!(error.code.as_deref(), Some("image-unreadable"));
    }
}
