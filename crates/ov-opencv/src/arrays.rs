//! Operations between images and arrays: rows or columns reduced to a list
//! of numbers, correlation with a kernel given as a `std.matrix`, and
//! inpainting, whose mask has another format than its image.

use opencv::core::{self, Mat, Point};
use opencv::prelude::*;
use opencv::{imgproc, photo};
use ov_core::{
    EnumVariant, ExecContext, HostData, Image, InputDefinition, Literal, NodeDefinition, NodeError,
    NodeTypeId, OutputDefinition, PixelFormat, PortId, Registrar, Tensor, Type, TypeDefinition,
    TypeId, Value, VariantId, core_types, stateless,
};

use crate::adapter::{float_param, invalid, unknown_variant};
use crate::interop::{image_from_mat, lend, lend_pointwise, opencv_error, require_format};

const MATRIX: TypeId = TypeId::from_static("std.matrix");
const BORDER: TypeId = TypeId::from_static("opencv.border");
const PROFILE: TypeId = TypeId::from_static("opencv.profile");
const REDUCTION: TypeId = TypeId::from_static("opencv.reduction");
const INPAINTING: TypeId = TypeId::from_static("opencv.inpainting");

/// The largest side of a kernel.
const MAX_KERNEL: usize = 101;

fn choice(ctx: &ExecContext<'_>, port: &str) -> Result<String, NodeError> {
    match ctx.input_value(port)? {
        Value::Enum(e) => Ok(e.variant().as_str().to_owned()),
        _ => Err(NodeError::internal(format!("`{port}` is no choice"))),
    }
}

fn reduce(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    require_format(
        &image,
        &[
            PixelFormat::Gray8,
            PixelFormat::Gray16,
            PixelFormat::Gray32F,
        ],
        "Reduce",
    )?;
    let dim = match choice(ctx, "along")?.as_str() {
        "columns" => 0,
        "rows" => 1,
        other => return Err(unknown_variant("along", other)),
    };
    let (kind, sums) = match choice(ctx, "reduction")?.as_str() {
        "mean" => (core::REDUCE_AVG, true),
        "sum" => (core::REDUCE_SUM, true),
        "minimum" => (core::REDUCE_MIN, false),
        "maximum" => (core::REDUCE_MAX, false),
        other => return Err(unknown_variant("reduction", other)),
    };
    let values = lend_pointwise(&image, |src, _| {
        let mut line = Mat::default();
        // Sums in double precision; extremes keep the format of the image.
        let depth = if sums { core::CV_64F } else { -1 };
        core::reduce(src, &mut line, dim, kind, depth).map_err(opencv_error)?;
        let mut wide = Mat::default();
        line.convert_to_def(&mut wide, core::CV_64F)
            .map_err(opencv_error)?;
        Ok(wide.data_typed::<f64>().map_err(opencv_error)?.to_vec())
    })?;
    let list = Value::list(
        core_types::FLOAT.into(),
        values.into_iter().map(Value::Float).collect::<Vec<_>>(),
    )
    .map_err(|e| NodeError::internal(e.to_string()))?;
    ctx.set_output("values", list)
}

/// The numbers of a matrix, row by row, with its rows and columns.
fn kernel(ctx: &ExecContext<'_>) -> Result<(usize, usize, Vec<f64>), NodeError> {
    let value = ctx.input_value("kernel")?;
    let Some(Value::Tensor(t)) = value.as_struct().and_then(|s| s.field("elements")) else {
        return Err(NodeError::internal("a matrix has an `elements` tensor"));
    };
    let [rows, columns] = *t.shape() else {
        return Err(NodeError::internal("a matrix has two dimensions"));
    };
    if rows % 2 == 0 || columns % 2 == 0 || rows > MAX_KERNEL || columns > MAX_KERNEL {
        return Err(invalid(
            "invalid-kernel-size",
            format!(
                "a kernel has odd sides up to {MAX_KERNEL}, so that it has a middle, not \
                 {rows} × {columns}"
            ),
        ));
    }
    let numbers: Vec<f64> = t
        .head(t.len())
        .map_err(|e| NodeError::processing(e.to_string()))?
        .into_iter()
        .map(ov_core::Element::as_f64)
        .collect();
    if numbers.iter().any(|v| !v.is_finite()) {
        return Err(invalid(
            "invalid-matrix",
            "the kernel holds a number that is not finite".into(),
        ));
    }
    Ok((rows, columns, numbers))
}

/// An oriented wave under a Gaussian, as a kernel for Convolve.
fn gabor(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let size: i64 = ctx.input("size")?;
    if size % 2 == 0 || !(3..=MAX_KERNEL as i64).contains(&size) {
        return Err(invalid(
            "invalid-kernel-size",
            format!("the size is odd, from 3 to {MAX_KERNEL}, not {size}"),
        ));
    }
    let n = size as usize;
    let degrees = std::f64::consts::PI / 180.0;
    let direction =
        float_param(ctx, "direction", "Direction", Some(-360.0), Some(360.0))? * degrees;
    let phase = float_param(ctx, "phase", "Phase", Some(-360.0), Some(360.0))? * degrees;
    let made = imgproc::get_gabor_kernel(
        core::Size::new(size as i32, size as i32),
        float_param(ctx, "sigma", "Sigma", Some(0.1), Some(100.0))?,
        direction,
        float_param(ctx, "wavelength", "Wavelength", Some(2.0), Some(200.0))?,
        float_param(ctx, "aspect", "Aspect", Some(0.01), Some(10.0))?,
        phase,
        core::CV_64F,
    )
    .map_err(opencv_error)?;
    let mut numbers = made.data_typed::<f64>().map_err(opencv_error)?.to_vec();
    // OpenCV fills the kernel from its last element to the first.
    numbers.reverse();
    if ctx.input::<bool>("zero_mean")? {
        let mean = numbers.iter().sum::<f64>() / numbers.len() as f64;
        numbers.iter_mut().for_each(|v| *v -= mean);
    }
    let elements = Tensor::from_host(&[n, n], HostData::from(numbers))
        .map_err(|e| NodeError::internal(e.to_string()))?;
    let matrix = ctx.structure(&MATRIX, [("elements", Value::Tensor(elements))])?;
    ctx.set_output("kernel", matrix)
}

fn convolve(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    require_format(
        &image,
        &[
            PixelFormat::Gray8,
            PixelFormat::Gray16,
            PixelFormat::Gray32F,
            PixelFormat::Rgb8,
        ],
        "Convolve",
    )?;
    let (rows, columns, mut numbers) = kernel(ctx)?;
    if ctx.input::<bool>("flip")? {
        numbers.reverse();
    }
    let signed: bool = ctx.input("signed")?;
    if signed && image.format() == PixelFormat::Rgb8 {
        return Err(invalid(
            "unsupported-pixel-format",
            "a signed result has one channel; extract a channel or convert to gray first".into(),
        ));
    }
    let border = match choice(ctx, "border")?.as_str() {
        "reflect_101" => core::BORDER_REFLECT_101,
        "reflect" => core::BORDER_REFLECT,
        "replicate" => core::BORDER_REPLICATE,
        "constant" => core::BORDER_CONSTANT,
        other => return Err(unknown_variant("border", other)),
    };
    let (depth, format) = if signed {
        (core::CV_32F, PixelFormat::Gray32F)
    } else {
        (-1, image.format())
    };
    let output = lend(&image, |src, _| {
        let flat = Mat::from_slice(&numbers).map_err(opencv_error)?;
        let weights = flat.reshape(1, rows as i32).map_err(opencv_error)?;
        debug_assert_eq!(weights.cols() as usize, columns);
        let mut dst = Mat::default();
        imgproc::filter_2d(
            src,
            &mut dst,
            depth,
            &weights,
            Point::new(-1, -1),
            0.0,
            border,
        )
        .map_err(opencv_error)?;
        image_from_mat(&dst, format)
    })?;
    ctx.set_output("image", output.derived_from(&image))
}

fn inpaint(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    let mask: Image = ctx.input("mask")?;
    require_format(
        &image,
        &[PixelFormat::Gray8, PixelFormat::Rgb8],
        "Inpaint (image)",
    )?;
    require_format(&mask, &[PixelFormat::Gray8], "Inpaint (mask)")?;
    crate::channels::require_same_placement(&image, &mask, "Inpaint", "the mask")?;
    let radius = float_param(ctx, "radius", "Radius", Some(1.0), Some(100.0))?;
    let method = match choice(ctx, "method")?.as_str() {
        "telea" => photo::INPAINT_TELEA,
        "navier_stokes" => photo::INPAINT_NS,
        other => return Err(unknown_variant("method", other)),
    };
    let output = lend(&image, |src, _| {
        lend(&mask, |mask, _| {
            let mut dst = Mat::default();
            photo::inpaint(src, mask, &mut dst, radius, method).map_err(opencv_error)?;
            image_from_mat(&dst, image.format())
        })
    })?;
    ctx.set_output("image", output.derived_from(&image))
}

// ------------------------------------------------- registration

fn variant(id: &'static str, name: &str, about: &str) -> EnumVariant {
    EnumVariant::new(VariantId::from_static(id), name).with_description(about)
}

fn input(id: &'static str, name: &str, ty: impl Into<Type>, about: &str) -> InputDefinition {
    InputDefinition::new(PortId::from_static(id), name, ty).with_description(about)
}

fn output(id: &'static str, name: &str, ty: impl Into<Type>, about: &str) -> OutputDefinition {
    OutputDefinition::new(PortId::from_static(id), name, ty).with_description(about)
}

fn word(s: &str) -> Literal {
    Literal::String(s.into())
}

pub fn register(r: &mut Registrar) {
    r.register_type(TypeDefinition::enumeration(
        PROFILE,
        "Profile Direction",
        "Which lines of an image are reduced to one number each.",
        vec![
            variant(
                "columns",
                "Columns",
                "One number per column, left to right.",
            ),
            variant("rows", "Rows", "One number per row, top to bottom."),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        REDUCTION,
        "Reduction",
        "How the pixels of a line become one number.",
        vec![
            variant("mean", "Mean", "Their mean."),
            variant("sum", "Sum", "Their sum."),
            variant("minimum", "Minimum", "The darkest."),
            variant("maximum", "Maximum", "The lightest."),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        INPAINTING,
        "Inpainting Method",
        "How missing pixels are filled in.",
        vec![
            variant(
                "telea",
                "Telea",
                "From the rim inwards, by weighted means of known pixels (INPAINT_TELEA).",
            ),
            variant(
                "navier_stokes",
                "Navier-Stokes",
                "Continues lines of equal brightness (INPAINT_NS).",
            ),
        ],
    ));
    r.register_node(
        NodeDefinition::new(NodeTypeId::from_static("opencv.core.reduce"), "Reduce")
            .with_description(
                "Every column or every row of an image as one number: mean, sum, minimum or \
                 maximum (OpenCV `cv::reduce`). Value i belongs to the column or row i of the \
                 pixels, whose centre is at i + 0.5 in an image that is not a crop.",
            )
            .with_category("OpenCV/Statistics")
            .with_input(input(
                "image",
                "Image",
                core_types::IMAGE,
                "A gray8, gray16 or gray32f image.",
            ))
            .with_input(
                input(
                    "along",
                    "Along",
                    PROFILE,
                    "One number per column or per row.",
                )
                .with_default(word("columns")),
            )
            .with_input(
                input("reduction", "Reduction", REDUCTION, "How.").with_default(word("mean")),
            )
            .with_output(output(
                "values",
                "Values",
                Type::list(core_types::FLOAT.into()),
                "One per column or row, in the units of the image.",
            )),
        stateless(reduce),
    );
    let number = |id: &'static str, name: &str, text: &str, default: f64, low: f64, high: f64| {
        input(id, name, core_types::FLOAT, text)
            .with_default(Literal::Float(default))
            .with_range(Some(low), Some(high))
    };
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("opencv.imgproc.gabor_kernel"),
            "Gabor Kernel",
        )
        .with_description(
            "A wave of one direction and wavelength that fades out from the middle (OpenCV \
             `cv::getGaborKernel`), as a kernel for Convolve with Signed on. It answers to \
             lines and textures of that direction: brushed metal, fabric, scratches.",
        )
        .with_category("OpenCV/Filtering")
        .with_input(
            input(
                "size",
                "Size",
                core_types::INT,
                "Rows and columns, odd; about six times Sigma holds the whole wave.",
            )
            .with_default(Literal::Int(21))
            .with_range(Some(3.0), Some(101.0)),
        )
        .with_input(number(
            "direction",
            "Direction",
            "Degrees from the x axis towards the y axis in which the wave runs; the lines it \
             answers to are perpendicular to it.",
            0.0,
            -360.0,
            360.0,
        ))
        .with_input(number(
            "wavelength",
            "Wavelength",
            "From crest to crest in pixels.",
            8.0,
            2.0,
            200.0,
        ))
        .with_input(number(
            "sigma",
            "Sigma",
            "The deviation of the Gaussian along the wave in pixels.",
            3.5,
            0.1,
            100.0,
        ))
        .with_input(
            number(
                "aspect",
                "Aspect",
                "How much narrower the Gaussian is across the wave: below 1 longer lines.",
                0.5,
                0.01,
                10.0,
            )
            .advanced(),
        )
        .with_input(
            number(
                "phase",
                "Phase",
                "Degrees. 0: a light line on a dark ground; 90: an edge.",
                0.0,
                -360.0,
                360.0,
            )
            .advanced(),
        )
        .with_input(
            input(
                "zero_mean",
                "Zero Mean",
                core_types::BOOL,
                "Subtract the mean of the weights, so that a uniform image gives 0.",
            )
            .with_default(Literal::Bool(true))
            .advanced(),
        )
        .with_output(output("kernel", "Kernel", MATRIX, "For Convolve.")),
        stateless(gabor),
    );
    r.register_node(
        NodeDefinition::new(
            NodeTypeId::from_static("opencv.imgproc.convolve"),
            "Convolve",
        )
        .with_description(
            "Weights the neighbours of every pixel with the elements of a matrix and adds \
                 them up (OpenCV `cv::filter2D`). The kernel is laid on as written (correlation); \
                 Flip turns it by 180°, which is convolution. Without Signed the result has the \
                 format of the image and is cut off at its limits.",
        )
        .with_category("OpenCV/Filtering")
        .with_input(input(
            "image",
            "Image",
            core_types::IMAGE,
            "A gray8, gray16, gray32f or rgb8 image.",
        ))
        .with_input(input(
            "kernel",
            "Kernel",
            MATRIX,
            "The weights, with odd sides up to 101.",
        ))
        .with_input(
            input(
                "signed",
                "Signed",
                core_types::BOOL,
                "Give gray32f, so that negative and large sums are kept.",
            )
            .with_default(Literal::Bool(false)),
        )
        .with_input(
            input(
                "flip",
                "Flip",
                core_types::BOOL,
                "Convolution instead of correlation.",
            )
            .with_default(Literal::Bool(false))
            .advanced(),
        )
        .with_input(
            input(
                "border",
                "Border",
                BORDER,
                "How pixels outside the image are taken.",
            )
            .with_default(word("reflect_101"))
            .advanced(),
        )
        .with_output(output(
            "image",
            "Image",
            core_types::IMAGE,
            "Where the input is.",
        )),
        stateless(convolve),
    );
    r.register_node(
        NodeDefinition::new(NodeTypeId::from_static("opencv.photo.inpaint"), "Inpaint")
            .with_description(
                "Fills the pixels a mask marks from their surroundings (OpenCV `cv::inpaint`), \
                 for instance to take a reflection or a printed mark out before a comparison. \
                 What it puts there is made up: never measure or judge it.",
            )
            .with_category("OpenCV/Photo")
            .with_input(input(
                "image",
                "Image",
                core_types::IMAGE,
                "A gray8 or rgb8 image.",
            ))
            .with_input(input(
                "mask",
                "Mask",
                core_types::IMAGE,
                "gray8, as large as the image: what is not 0 is filled.",
            ))
            .with_input(
                input(
                    "radius",
                    "Radius",
                    core_types::FLOAT,
                    "How far around a missing pixel others count, in pixels.",
                )
                .with_default(Literal::Float(3.0))
                .with_range(Some(1.0), Some(100.0)),
            )
            .with_input(input("method", "Method", INPAINTING, "How.").with_default(word("telea")))
            .with_output(output(
                "image",
                "Image",
                core_types::IMAGE,
                "Where the input is; pixels outside the mask are unchanged.",
            )),
        stateless(inpaint),
    );
}
