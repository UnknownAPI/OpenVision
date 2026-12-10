//! Inspection tools built from reusable operations (M6-H): golden-image
//! comparison. See docs/inspection-tools.md.
//!
//! The tools report evidence — difference images, defect masks, defect
//! regions as `std.blob`, statistics and a status — never a single pass or
//! fail: the workflow decides with its own tolerances. When the comparison
//! cannot be made (no registration, too little overlap) the evidence is
//! absent and the status says why; a rejected part and an invalid
//! inspection stay distinguishable.

use ov_core::{
    Affine2, EnumVariant, ExecContext, FieldDefinition, FieldId, Image, InputDefinition, Literal,
    NodeDefinition, NodeError, NodeTypeId, OutputDefinition, PixelFormat, PortId, Registrar,
    RegistryError, Type, TypeDefinition, TypeId, Value, VariantId, core_types, stateless,
};

use crate::frames::Tf;
use crate::pattern::{f, optional};
use crate::segmentation::{BLOB, Connectivity, analyze, blob_value, label_components};

const CATEGORY: &str = "Inspection";

pub const GOLDEN_STATUS: TypeId = TypeId::from_static("std.golden_status");
pub const GOLDEN_STATISTICS: TypeId = TypeId::from_static("std.golden_statistics");
pub const REGISTRATION: TypeId = TypeId::from_static("std.golden_registration");
pub const BRIGHTNESS: TypeId = TypeId::from_static("std.golden_brightness");
pub const DEVIATION: TypeId = TypeId::from_static("std.deviation_polarity");

/// Gray levels the difference is stored with: |difference| saturates at 255.
const MAX_LEVEL: f64 = 255.0;

fn gray(image: &Image, what: &str) -> Result<(), NodeError> {
    if image.format() == PixelFormat::Gray8 {
        return Ok(());
    }
    Err(NodeError::invalid_input(format!(
        "{what} must be gray8, not {}; convert it first",
        image.format()
    ))
    .with_code("unsupported-format"))
}

/// Reference pixel → image pixel, through the frames: the reference's own
/// placement, the alignment (reference frame → image frame) and the
/// image's placement.
fn reference_to_image(
    image: &Image,
    reference: &Image,
    alignment: Option<&Tf>,
) -> Result<Affine2, NodeError> {
    let into_image_frame = match alignment {
        Some(t) => {
            if t.from != reference.frame() || t.to != image.frame() {
                return Err(NodeError::invalid_input(format!(
                    "the alignment maps `{}` to `{}`, but the reference is in `{}` and the \
                     image in `{}`",
                    t.from,
                    t.to,
                    reference.frame(),
                    image.frame()
                ))
                .with_code("frame-mismatch"));
            }
            Affine2::similarity(t.scale, t.theta, t.x, t.y)
        }
        None => {
            if reference.frame() != image.frame() {
                return Err(NodeError::invalid_input(format!(
                    "the reference is in frame `{}` and the image in `{}`: give an alignment",
                    reference.frame(),
                    image.frame()
                ))
                .with_code("frame-mismatch"));
            }
            Affine2::IDENTITY
        }
    };
    let image_from_frame = image.spatial().to_frame.inverse().ok_or_else(|| {
        NodeError::invalid_input("the image's pixel mapping cannot be inverted")
            .with_code("pixel-mapping-unsupported")
    })?;
    let m = reference
        .spatial()
        .to_frame
        .then(&into_image_frame)
        .then(&image_from_frame);
    if !m.is_finite() || m.determinant().abs() < 1e-12 {
        return Err(
            NodeError::invalid_input("the alignment is degenerate").with_code("invalid-transform")
        );
    }
    Ok(m)
}

/// Bilinear sample at pixel coordinates (pixel (i, j) covers [i, i+1) ×
/// [j, j+1)); `None` where the four neighbours are not all inside.
fn bilinear(image: &Image, x: f64, y: f64) -> Option<f64> {
    let (u, v) = (x - 0.5, y - 0.5);
    let (i, j) = (u.floor(), v.floor());
    let (w, h) = (f64::from(image.width()), f64::from(image.height()));
    // Pixel centres within half a pixel of the border are clamped.
    if !(-0.5..=w - 0.5).contains(&u) || !(-0.5..=h - 0.5).contains(&v) {
        return None;
    }
    let (fx, fy) = (u - i, v - j);
    let clamp = |k: f64, n: f64| k.clamp(0.0, n - 1.0) as usize;
    let (x0, x1) = (clamp(i, w), clamp(i + 1.0, w));
    let (y0, y1) = (clamp(j, h), clamp(j + 1.0, h));
    let (r0, r1) = (image.row(y0), image.row(y1));
    let p = |row: &[u8], x: usize| f64::from(row[x]);
    let top = p(r0, x0) * (1.0 - fx) + p(r0, x1) * fx;
    let bottom = p(r1, x0) * (1.0 - fx) + p(r1, x1) * fx;
    Some(top * (1.0 - fy) + bottom * fy)
}

struct Settings {
    tolerance: f64,
    min_area: u64,
    min_coverage: f64,
    match_mean: bool,
    polarity: Polarity,
}

#[derive(Clone, Copy, PartialEq)]
enum Polarity {
    Either,
    Brighter,
    Darker,
}

/// The comparison of one image with the reference, before thresholding.
struct Comparison {
    /// Image minus reference at every compared pixel; NaN elsewhere.
    signed: Vec<f64>,
    compared: u64,
    /// Pixels the care mask selects (compared or not).
    cared: u64,
    offset: f64,
}

fn compare(
    image: &Image,
    reference: &Image,
    care: Option<&Image>,
    m: &Affine2,
    match_mean: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<Comparison, NodeError> {
    let inverse = m.inverse().ok_or_else(|| {
        NodeError::invalid_input("the alignment is degenerate").with_code("invalid-transform")
    })?;
    let (w, h) = (image.width() as usize, image.height() as usize);
    let mut signed = vec![f64::NAN; w * h];
    let (mut compared, mut sum) = (0u64, 0.0);
    for y in 0..h {
        if y % 64 == 0 && cancelled() {
            return Err(NodeError::cancelled());
        }
        let row = image.row(y);
        for x in 0..w {
            let (rx, ry) = inverse.apply(x as f64 + 0.5, y as f64 + 0.5);
            if let Some(care) = care {
                let (cx, cy) = (rx.floor(), ry.floor());
                let inside = cx >= 0.0
                    && cy >= 0.0
                    && cx < f64::from(care.width())
                    && cy < f64::from(care.height());
                if !inside || care.row(cy as usize)[cx as usize] == 0 {
                    continue;
                }
            }
            if let Some(r) = bilinear(reference, rx, ry) {
                let d = f64::from(row[x]) - r;
                signed[y * w + x] = d;
                compared += 1;
                sum += d;
            }
        }
    }
    // The pixels the care mask selects, counted in the reference's grid
    // and scaled to the image's (area ratio of the mapping).
    let cared = match care {
        Some(care) => {
            let n = care
                .rows()
                .map(|r| r.iter().filter(|&&v| v != 0).count() as f64)
                .sum::<f64>();
            (n * m.determinant().abs()).round() as u64
        }
        None => {
            (f64::from(reference.width()) * f64::from(reference.height()) * m.determinant().abs())
                .round() as u64
        }
    };
    let offset = if match_mean && compared > 0 {
        sum / compared as f64
    } else {
        0.0
    };
    Ok(Comparison {
        signed,
        compared,
        cared,
        offset,
    })
}

fn read_settings(ctx: &ExecContext<'_>) -> Result<Settings, NodeError> {
    let tolerance: f64 = ctx.input("tolerance")?;
    let min_area: i64 = ctx.input("min_area")?;
    let min_coverage: f64 = ctx.input("min_coverage")?;
    if !(tolerance.is_finite() && (0.0..MAX_LEVEL).contains(&tolerance))
        || min_area < 1
        || !(0.0..=1.0).contains(&min_coverage)
    {
        return Err(NodeError::invalid_input(
            "Tolerance must be 0 to 255, Minimum Area at least 1, Minimum Coverage 0 to 1",
        )
        .with_code("value-out-of-range"));
    }
    let polarity = match ctx.input_variant("polarity")? {
        "brighter" => Polarity::Brighter,
        "darker" => Polarity::Darker,
        _ => Polarity::Either,
    };
    Ok(Settings {
        tolerance,
        min_area: min_area as u64,
        min_coverage,
        match_mean: ctx.input_variant("brightness")? == "match_mean",
        polarity,
    })
}

fn status(variant: &'static str) -> Value {
    Value::enumeration(GOLDEN_STATUS, VariantId::from_static(variant))
}

fn absent_outputs(ctx: &mut ExecContext<'_>, why: &'static str) -> Result<(), NodeError> {
    ctx.set_output("status", status(why))?;
    ctx.set_output("compared", Value::Bool(false))?;
    ctx.set_output("difference", Value::none(core_types::IMAGE.into()))?;
    ctx.set_output("defects", Value::none(core_types::IMAGE.into()))?;
    ctx.set_output(
        "regions",
        Value::list(BLOB.into(), vec![]).map_err(|e| NodeError::internal(e.to_string()))?,
    )?;
    ctx.set_output("statistics", Value::none(GOLDEN_STATISTICS.into()))
}

fn golden(ctx: &mut ExecContext<'_>) -> Result<(), NodeError> {
    let image: Image = ctx.input("image")?;
    let reference: Image = ctx.input("reference")?;
    gray(&image, "the image")?;
    gray(&reference, "the reference")?;
    let care = match optional(ctx.input_value("care")?) {
        Some(Value::Image(care)) => {
            gray(care, "the care mask")?;
            if (care.width(), care.height()) != (reference.width(), reference.height()) {
                return Err(NodeError::invalid_input(
                    "the care mask must have the reference's size",
                )
                .with_code("size-mismatch"));
            }
            Some(care.clone())
        }
        _ => None,
    };
    let settings = read_settings(ctx)?;
    let alignment = match ctx.input_variant("registration")? {
        "transform" => match optional(ctx.input_value("alignment")?) {
            Some(value) => Some(Tf::read(value).map_err(NodeError::internal)?),
            // Registration asked for and not found: no comparison.
            None => return absent_outputs(ctx, "registration_failed"),
        },
        _ => None,
    };
    let m = reference_to_image(&image, &reference, alignment.as_ref())?;
    let cancel = ctx.cancellation().clone();
    let c = compare(
        &image,
        &reference,
        care.as_ref(),
        &m,
        settings.match_mean,
        &|| cancel.is_cancelled(),
    )?;
    let coverage = if c.cared == 0 {
        0.0
    } else {
        (c.compared as f64 / c.cared as f64).min(1.0)
    };
    if c.compared == 0 || coverage < settings.min_coverage {
        return absent_outputs(ctx, "insufficient_overlap");
    }
    let (w, h) = (image.width(), image.height());
    let mut difference = Vec::with_capacity(c.signed.len());
    let mut mask = Vec::with_capacity(c.signed.len());
    let (mut abs_sum, mut max) = (0.0f64, 0.0f64);
    for &d in &c.signed {
        if d.is_nan() {
            difference.push(0);
            mask.push(0);
            continue;
        }
        let d = d - c.offset;
        abs_sum += d.abs();
        max = max.max(d.abs());
        difference.push(d.abs().round().min(MAX_LEVEL) as u8);
        let deviates = match settings.polarity {
            Polarity::Either => d.abs() > settings.tolerance,
            Polarity::Brighter => d > settings.tolerance,
            Polarity::Darker => -d > settings.tolerance,
        };
        mask.push(if deviates { 255 } else { 0 });
    }
    let image_error = |e: ov_core::ImageError| NodeError::internal(e.to_string());
    let difference = Image::from_vec(w, h, PixelFormat::Gray8, difference)
        .map_err(image_error)?
        .derived_from(&image);
    let raw = Image::from_vec(w, h, PixelFormat::Gray8, mask)
        .map_err(image_error)?
        .derived_from(&image);
    // Regions smaller than Minimum Area are noise: out of the regions and
    // the mask.
    let labels = label_components(&raw, Connectivity::Eight)?;
    let blobs = analyze(&labels, &raw, Some(&difference), Connectivity::Eight)?;
    let mut keep = vec![false; labels.count.max(0) as usize + 1];
    let mut regions = Vec::new();
    let (mut defect_pixels, mut largest) = (0u64, 0u64);
    for blob in &blobs {
        if blob.pixel_count >= settings.min_area {
            keep[blob.label as usize] = true;
            defect_pixels += blob.pixel_count;
            largest = largest.max(blob.pixel_count);
            regions.push(blob_value(blob, image.frame())?);
        }
    }
    let kept: Vec<u8> = labels
        .values
        .iter()
        .map(|&l| if l > 0 && keep[l as usize] { 255 } else { 0 })
        .collect();
    let defects = Image::from_vec(w, h, PixelFormat::Gray8, kept)
        .map_err(image_error)?
        .derived_from(&image);
    let count = regions.len();
    let statistics = Value::structure(
        GOLDEN_STATISTICS,
        vec![
            f("compared_pixels", Value::Int(c.compared as i64)),
            f("coverage", Value::Float(coverage)),
            f("mean_difference", Value::Float(abs_sum / c.compared as f64)),
            f("max_difference", Value::Float(max)),
            f("brightness_offset", Value::Float(c.offset)),
            f("defect_pixels", Value::Int(defect_pixels as i64)),
            f("defect_count", Value::Int(count as i64)),
            f("largest_defect", Value::Int(largest as i64)),
        ],
    );
    ctx.set_output("status", status("compared"))?;
    ctx.set_output("compared", Value::Bool(true))?;
    ctx.set_output("difference", Value::some(Value::Image(difference)))?;
    ctx.set_output("defects", Value::some(Value::Image(defects)))?;
    ctx.set_output(
        "regions",
        Value::list(BLOB.into(), regions).map_err(|e| NodeError::internal(e.to_string()))?,
    )?;
    ctx.set_output("statistics", Value::some(statistics))
}

// ------------------------------------------------------------ registration

fn def(id: &'static str, name: &str, ty: impl Into<Type>, description: &str) -> FieldDefinition {
    FieldDefinition::new(FieldId::from_static(id), name, ty).with_description(description)
}

fn input(id: &'static str, name: &str, ty: impl Into<Type>) -> InputDefinition {
    InputDefinition::new(PortId::from_static(id), name, ty)
}

fn output(id: &'static str, name: &str, ty: impl Into<Type>) -> OutputDefinition {
    OutputDefinition::new(PortId::from_static(id), name, ty)
}

fn variant(id: &'static str, name: &str, description: &str) -> EnumVariant {
    EnumVariant::new(VariantId::from_static(id), name).with_description(description)
}

fn enum_in(id: &'static str, name: &str, ty: TypeId, default: &str) -> InputDefinition {
    input(id, name, ty).with_default(Literal::String(default.into()))
}

pub fn register(r: &mut Registrar) -> Result<(), RegistryError> {
    r.register_type(TypeDefinition::enumeration(
        GOLDEN_STATUS,
        "Comparison Status",
        "Whether a comparison with a reference was made, and why not. Without `compared` \
         there is no evidence: the inspection could not be made, which is not a good part.",
        vec![
            variant("compared", "Compared", "The evidence is complete."),
            variant(
                "registration_failed",
                "Registration Failed",
                "Registration was asked for and there is no alignment (the locating step \
                 found nothing).",
            ),
            variant(
                "insufficient_overlap",
                "Insufficient Overlap",
                "Less of the reference (or of its care mask) lies on the image than Minimum \
                 Coverage.",
            ),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        REGISTRATION,
        "Registration",
        "How the reference is placed on the image.",
        vec![
            variant(
                "same_frame",
                "Same Frame",
                "Both images are in one frame; their own placements relate them.",
            ),
            variant(
                "transform",
                "Alignment",
                "Through Alignment (reference frame → image frame), e.g. a pattern match's \
                 pose. No alignment: Registration Failed.",
            ),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        BRIGHTNESS,
        "Brightness",
        "How global brightness changes are treated.",
        vec![
            variant("absolute", "Absolute", "Gray levels as they are."),
            variant(
                "match_mean",
                "Match Mean",
                "The mean difference over the compared pixels is subtracted first.",
            ),
        ],
    ));
    r.register_type(TypeDefinition::enumeration(
        DEVIATION,
        "Deviation",
        "Which deviations from the reference count.",
        vec![
            variant("either", "Either", "Brighter or darker."),
            variant(
                "brighter",
                "Brighter",
                "The image brighter than the reference.",
            ),
            variant("darker", "Darker", "The image darker than the reference."),
        ],
    ));
    r.register_type(TypeDefinition::structure(
        GOLDEN_STATISTICS,
        "Comparison Statistics",
        "Statistics of a comparison with a reference, over the compared pixels.",
        vec![
            def(
                "compared_pixels",
                "Compared Pixels",
                core_types::INT,
                "Image pixels with a reference value (inside the reference and its care mask).",
            ),
            def(
                "coverage",
                "Coverage",
                core_types::FLOAT,
                "Compared pixels over the pixels the reference (or its care mask) covers, 0 to 1.",
            ),
            def(
                "mean_difference",
                "Mean Difference",
                core_types::FLOAT,
                "Mean absolute difference, gray levels, after brightness matching.",
            ),
            def(
                "max_difference",
                "Maximum Difference",
                core_types::FLOAT,
                "Largest absolute difference, gray levels.",
            ),
            def(
                "brightness_offset",
                "Brightness Offset",
                core_types::FLOAT,
                "The mean difference subtracted (Match Mean), else 0.",
            ),
            def(
                "defect_pixels",
                "Defect Pixels",
                core_types::INT,
                "Pixels of the defect regions.",
            ),
            def(
                "defect_count",
                "Defect Count",
                core_types::INT,
                "Defect regions of at least Minimum Area.",
            ),
            def(
                "largest_defect",
                "Largest Defect",
                core_types::INT,
                "Pixels of the largest defect region, 0 without one.",
            ),
        ],
    ));
    let node = NodeDefinition::new(
        NodeTypeId::from_static("std.inspect.golden"),
        "Compare with Golden Image",
    )
    .with_description(
        "Compares a gray8 image with a reference (golden) image placed on it — in the same \
         frame, or through an alignment such as a pattern match's pose — pixel by pixel \
         (bilinear). Outputs the absolute difference image, the defect mask (deviations \
         beyond Tolerance, regions of at least Minimum Area), the defect regions as blobs with \
         their difference statistics, and comparison statistics. No pass or fail: decide with \
         the statistics or the regions. Without an alignment when one is asked for, or with \
         too little overlap, there is no evidence and Status says why. Codes: \
         `unsupported-format`, `size-mismatch`, `frame-mismatch`, `invalid-transform`, \
         `pixel-mapping-unsupported`, `value-out-of-range`.",
    )
    .with_category(CATEGORY)
    .with_input(input("image", "Image", core_types::IMAGE))
    .with_input(
        input("reference", "Reference", core_types::IMAGE)
            .with_description("The golden image, gray8; its own frame and placement."),
    )
    .with_input(enum_in(
        "registration",
        "Registration",
        REGISTRATION,
        "same_frame",
    ))
    .with_input(
        input(
            "alignment",
            "Alignment",
            Type::optional(crate::frames::TRANSFORM.into()),
        )
        .with_default(Literal::Null)
        .with_description("Reference frame → image frame, for Registration Alignment."),
    )
    .with_input(
        input(
            "care",
            "Care Mask",
            Type::optional(core_types::IMAGE.into()),
        )
        .with_default(Literal::Null)
        .with_description(
            "gray8, the reference's size: non-zero pixels of the reference are compared.",
        )
        .advanced(),
    )
    .with_input(
        input("tolerance", "Tolerance", core_types::FLOAT)
            .with_default(Literal::Float(40.0))
            .with_description("A deviation beyond this many gray levels is a defect pixel."),
    )
    .with_input(enum_in("polarity", "Deviation", DEVIATION, "either"))
    .with_input(
        input("min_area", "Minimum Area", core_types::INT)
            .with_default(Literal::Int(5))
            .with_description("Smaller defect regions (pixels) are left out as noise."),
    )
    .with_input(enum_in("brightness", "Brightness", BRIGHTNESS, "absolute").advanced())
    .with_input(
        input("min_coverage", "Minimum Coverage", core_types::FLOAT)
            .with_default(Literal::Float(0.9))
            .with_description(
                "Least share of the reference (care mask) that must lie on the image.",
            )
            .advanced(),
    )
    .with_output(output("status", "Status", GOLDEN_STATUS))
    .with_output(output("compared", "Compared", core_types::BOOL))
    .with_output(output(
        "difference",
        "Difference",
        Type::optional(core_types::IMAGE.into()),
    ))
    .with_output(output(
        "defects",
        "Defect Mask",
        Type::optional(core_types::IMAGE.into()),
    ))
    .with_output(output("regions", "Defect Regions", Type::list(BLOB.into())))
    .with_output(output(
        "statistics",
        "Statistics",
        Type::optional(GOLDEN_STATISTICS.into()),
    ));
    r.register_node(node, stateless(golden));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{render, run_node};

    type Outputs = Vec<(PortId, Value)>;

    fn out<'a>(o: &'a Outputs, port: &str) -> &'a Value {
        &o.iter().find(|(p, _)| p.as_str() == port).unwrap().1
    }

    fn state(o: &Outputs) -> String {
        out(o, "status")
            .as_enum()
            .unwrap()
            .variant()
            .as_str()
            .to_owned()
    }

    fn stat(o: &Outputs, name: &str) -> f64 {
        match optional(out(o, "statistics"))
            .and_then(|s| s.as_struct())
            .and_then(|s| s.field(name))
        {
            Some(Value::Int(v)) => *v as f64,
            Some(Value::Float(v)) => *v,
            other => panic!("{name}: {other:?}"),
        }
    }

    fn variant_of(ty: TypeId, id: &'static str) -> Value {
        Value::enumeration(ty, VariantId::from_static(id))
    }

    /// A part: a bright rectangle with a dark hole, at an offset.
    fn part(dx: f64, dy: f64, flaw: Option<(f64, f64, f64)>, gain: f64) -> Image {
        render(120, 100, 30.0 * gain, 200.0 * gain, move |x, y| {
            let (u, v) = (x - dx, y - dy);
            let body = (20.0..90.0).contains(&u) && (20.0..70.0).contains(&v);
            let hole = (u - 55.0).hypot(v - 45.0) < 10.0;
            let flawed = flaw.is_some_and(|(fx, fy, r)| (u - fx).hypot(v - fy) < r);
            body && !hole && !flawed
        })
    }

    fn compare_with(image: &Image, reference: &Image, extra: &[(&'static str, Value)]) -> Outputs {
        let mut inputs = vec![
            ("image", Value::Image(image.clone())),
            ("reference", Value::Image(reference.clone())),
        ];
        inputs.extend(extra.iter().cloned());
        run_node("std.inspect.golden", &inputs).unwrap()
    }

    fn shift(x: f64, y: f64) -> Value {
        Tf {
            from: "image".into(),
            to: "image".into(),
            x,
            y,
            theta: 0.0,
            scale: 1.0,
        }
        .value()
        .unwrap()
    }

    #[test]
    fn a_good_part_has_no_defects_and_a_flaw_is_one_region() {
        let golden = part(0.0, 0.0, None, 1.0);
        let good = compare_with(&part(0.0, 0.0, None, 1.0), &golden, &[]);
        assert_eq!(state(&good), "compared");
        assert_eq!(stat(&good, "defect_count"), 0.0);
        assert_eq!(stat(&good, "max_difference"), 0.0);
        assert!((stat(&good, "coverage") - 1.0).abs() < 1e-9);
        // A dark spot of radius 4 on the body at (35, 30).
        let bad = compare_with(&part(0.0, 0.0, Some((35.0, 30.0, 4.0)), 1.0), &golden, &[]);
        assert_eq!(stat(&bad, "defect_count"), 1.0);
        let pixels = stat(&bad, "defect_pixels");
        assert!((40.0..60.0).contains(&pixels), "{pixels}: π·4² ≈ 50");
        let regions = out(&bad, "regions").as_list().unwrap();
        let centroid = regions.items()[0]
            .as_struct()
            .and_then(|b| b.field("centroid"))
            .unwrap()
            .clone();
        let c = crate::geometry::as_p(&centroid).unwrap();
        assert!(
            (c.x - 35.0).abs() < 0.6 && (c.y - 30.0).abs() < 0.6,
            "{c:?}"
        );
        // The evidence is there for the workflow: difference and mask.
        let Some(Value::Image(mask)) = optional(out(&bad, "defects")) else {
            panic!("no mask")
        };
        let on: usize = mask
            .rows()
            .map(|r| r.iter().filter(|&&v| v == 255).count())
            .sum();
        assert_eq!(on as f64, pixels);
        assert!(matches!(out(&bad, "compared"), Value::Bool(true)));
    }

    #[test]
    fn a_shifted_part_is_compared_through_its_alignment() {
        let golden = part(0.0, 0.0, None, 1.0);
        let moved = part(6.0, -3.0, None, 1.0);
        // Without registration the edges are all defects.
        let unaligned = compare_with(&moved, &golden, &[]);
        assert!(stat(&unaligned, "defect_count") > 0.0);
        let aligned = compare_with(
            &moved,
            &golden,
            &[
                ("registration", variant_of(REGISTRATION, "transform")),
                ("alignment", Value::some(shift(6.0, -3.0))),
            ],
        );
        assert_eq!(stat(&aligned, "defect_count"), 0.0);
        // Coverage: the shifted reference leaves the image on no side here.
        assert!(stat(&aligned, "coverage") > 0.9);
        // Registration asked for and not found: no evidence, a status.
        let failed = compare_with(
            &moved,
            &golden,
            &[("registration", variant_of(REGISTRATION, "transform"))],
        );
        assert_eq!(state(&failed), "registration_failed");
        assert!(optional(out(&failed, "statistics")).is_none());
        assert!(optional(out(&failed, "defects")).is_none());
        assert!(matches!(out(&failed, "compared"), Value::Bool(false)));
        // An alignment that puts most of the reference off the image.
        let off = compare_with(
            &moved,
            &golden,
            &[
                ("registration", variant_of(REGISTRATION, "transform")),
                ("alignment", Value::some(shift(80.0, 0.0))),
            ],
        );
        assert_eq!(state(&off), "insufficient_overlap");
    }

    #[test]
    fn brightness_matching_and_polarity() {
        let golden = part(0.0, 0.0, None, 1.0);
        // 10 % brighter everywhere: 20 levels on the body, 3 on the background.
        let brighter = part(0.0, 0.0, Some((35.0, 30.0, 4.0)), 1.1);
        let absolute = compare_with(&brighter, &golden, &[("tolerance", Value::Float(15.0))]);
        assert!(
            stat(&absolute, "defect_pixels") > 1000.0,
            "the whole body deviates"
        );
        let matched = compare_with(
            &brighter,
            &golden,
            &[
                ("tolerance", Value::Float(15.0)),
                ("brightness", variant_of(BRIGHTNESS, "match_mean")),
            ],
        );
        assert_eq!(stat(&matched, "defect_count"), 1.0, "only the spot");
        assert!(stat(&matched, "brightness_offset") > 0.0);
        // The spot is darker than the reference: not a brighter defect.
        let spot = part(0.0, 0.0, Some((35.0, 30.0, 4.0)), 1.0);
        let only_brighter = compare_with(
            &spot,
            &golden,
            &[("polarity", variant_of(DEVIATION, "brighter"))],
        );
        assert_eq!(stat(&only_brighter, "defect_count"), 0.0);
        let only_darker = compare_with(
            &spot,
            &golden,
            &[("polarity", variant_of(DEVIATION, "darker"))],
        );
        assert_eq!(stat(&only_darker, "defect_count"), 1.0);
    }

    #[test]
    fn the_care_mask_and_minimum_area_limit_the_defects() {
        let golden = part(0.0, 0.0, None, 1.0);
        let spot = part(0.0, 0.0, Some((35.0, 30.0, 4.0)), 1.0);
        // Care only for the right half: the spot is on the left.
        let care = render(120, 100, 0.0, 255.0, |x, _| x >= 60.0);
        let o = compare_with(&spot, &golden, &[("care", Value::some(Value::Image(care)))]);
        assert_eq!(stat(&o, "defect_count"), 0.0);
        assert!((stat(&o, "coverage") - 1.0).abs() < 1e-9);
        assert!((stat(&o, "compared_pixels") - 60.0 * 100.0).abs() < 1.0);
        let big = compare_with(&spot, &golden, &[("min_area", Value::Int(100))]);
        assert_eq!(stat(&big, "defect_count"), 0.0);
        assert_eq!(state(&big), "compared");
    }

    #[test]
    fn wrong_inputs_are_refused_with_codes() {
        let golden = part(0.0, 0.0, None, 1.0);
        let placed = golden.with_frame("stage");
        let e = run_node(
            "std.inspect.golden",
            &[
                ("image", Value::Image(placed)),
                ("reference", Value::Image(golden.clone())),
            ],
        )
        .unwrap_err();
        assert_eq!(e.code.as_deref(), Some("frame-mismatch"));
        let e = run_node(
            "std.inspect.golden",
            &[
                ("image", Value::Image(golden.clone())),
                ("reference", Value::Image(golden.clone())),
                ("tolerance", Value::Float(-1.0)),
            ],
        )
        .unwrap_err();
        assert_eq!(e.code.as_deref(), Some("value-out-of-range"));
        let small = render(10, 10, 0.0, 255.0, |_, _| true);
        let e = run_node(
            "std.inspect.golden",
            &[
                ("image", Value::Image(golden.clone())),
                ("reference", Value::Image(golden)),
                ("care", Value::some(Value::Image(small))),
            ],
        )
        .unwrap_err();
        assert_eq!(e.code.as_deref(), Some("size-mismatch"));
    }
}
